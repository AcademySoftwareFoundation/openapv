/*
 * Copyright (c) 2026 Samsung Electronics Co., Ltd.
 * All Rights Reserved.
 *
 * Redistribution and use in source and binary forms, with or without
 * modification, are permitted provided that the following conditions are met:
 *
 * - Redistributions of source code must retain the above copyright notice,
 *   this list of conditions and the following disclaimer.
 *
 * - Redistributions in binary form must reproduce the above copyright notice,
 *   this list of conditions and the following disclaimer in the documentation
 *   and/or other materials provided with the distribution.
 *
 * - Neither the name of the copyright owner, nor the names of its contributors
 *   may be used to endorse or promote products derived from this software
 *   without specific prior written permission.
 *
 * THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
 * AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
 * IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
 * ARE DISCLAIMED.IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE
 * LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
 * CONSEQUENTIAL DAMAGES(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
 * SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
 * INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
 * CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
 * ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
 * POSSIBILITY OF SUCH DAMAGE.
 */

use crate::oapv_blk::*;
use crate::oapv_bs::*;
use crate::oapv_def::*;
use crate::oapv_metadata::oapvm_id_to_ctx;
use crate::oapv_param::oapve_param_update;
use crate::oapv_port::*;
use crate::oapv_rc::*;
use crate::oapv_sad::*;
use crate::oapv_tbl::*;
use crate::oapv_tpool::*;
use crate::oapv_tq::*;
use crate::oapv_util::*;
use crate::oapv_vlc::*;
use core::ffi::{c_int, c_void};
use core::ptr;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::avx::{oapv_blk_avx::*, oapv_sad_avx::*, oapv_tq_avx::*};
#[cfg(target_arch = "aarch64")]
use crate::neon::{oapv_blk_neon::*, oapv_sad_neon::*, oapv_tq_neon::*};
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use crate::sse::oapv_sad_sse::*;

const SIGNATURE_APV1: u32 = 0x61507631;

// the calling thread runs one share of the work itself; a panic there must not
// leave the call while the worker threads still use the context
pub(crate) unsafe fn run_inline(entry: oapv_fn_thread_entry_t, arg: *mut c_void) -> c_int {
    match catch_unwind(AssertUnwindSafe(|| entry(arg))) {
        Ok(r) => r,
        Err(_) => {
            crate::set_panic();
            OAPV_ERR_INTERNAL_PANIC
        }
    }
}

unsafe fn pad_planes(imgb: *mut oapv_imgb_t, aw: c_int, ah: c_int, sft: impl Fn(usize) -> (c_int, c_int)) {
    let imgb = &mut *imgb;
    let imgb_w = imgb.w[0];
    let imgb_h = imgb.h[0];
    if aw == imgb_w && ah == imgb_h {
        return;
    }
    if aw != imgb_w {
        for c in 0..imgb.np as usize {
            let (sw_c, sh_c) = sft(c);
            let sw = imgb_w >> sw_c;
            let ew = aw >> sw_c;
            let th = ah >> sh_c;
            let step = (imgb.s[c] >> 1) as isize;
            let mut dst = imgb.a[c] as *mut pel;
            for _ in 0..th {
                let src = *dst.offset((sw - 1) as isize);
                for w in sw..ew {
                    *dst.offset(w as isize) = src;
                }
                dst = dst.offset(step);
            }
        }
    }
    if ah != imgb_h {
        for c in 0..imgb.np as usize {
            let (sw_c, sh_c) = sft(c);
            let sh = imgb_h >> sh_c;
            let eh = ah >> sh_c;
            let tw = aw >> sw_c;
            let step = (imgb.s[c] >> 1) as isize;
            let mut dst = (imgb.a[c] as *mut pel).offset(sh as isize * step);
            let src = dst.offset(-step);
            for _ in sh..eh {
                ptr::copy_nonoverlapping(src, dst, tw.max(0) as usize);
                dst = dst.offset(step);
            }
        }
    }
}

unsafe fn imgb_pad(imgb: *mut oapv_imgb_t, aw: c_int, ah: c_int, comp_sft: &[[c_int; 2]; N_C]) {
    pad_planes(imgb, aw, ah, |c| (comp_sft[c][0], comp_sft[c][1]));
}

unsafe fn imgb_pad_p210(imgb: *mut oapv_imgb_t, aw: c_int, ah: c_int, _comp_sft: &[[c_int; 2]; N_C]) {
    pad_planes(imgb, aw, ah, |_| (0, 0));
}

unsafe fn fi_to_finfo(fi: *const oapv_fi_t, pbu_type: c_int, group_id: c_int, finfo: *mut oapv_frm_info_t) {
    let fi = &*fi;
    let finfo = &mut *finfo;
    finfo.w = fi.frame_width as c_int;
    finfo.h = fi.frame_height as c_int;
    if fi.profile_idc == OAPV_PROFILE_444_16C12 || fi.profile_idc == OAPV_PROFILE_4444_16C12 {
        finfo.cs = cs_set(chroma_format_idc_to_color_format(fi.chroma_format_idc), 16, 0);
    } else {
        finfo.cs = cs_set(chroma_format_idc_to_color_format(fi.chroma_format_idc), fi.bit_depth, 0);
    }
    finfo.pbu_type = pbu_type;
    finfo.group_id = group_id;
    finfo.profile_idc = fi.profile_idc;
    finfo.level_idc = fi.level_idc;
    finfo.band_idc = fi.band_idc;
    finfo.chroma_format_idc = fi.chroma_format_idc;
    finfo.bit_depth = fi.bit_depth;
    finfo.capture_time_distance = fi.capture_time_distance;
    finfo.use_companding = fi.use_companding;
    // not derivable from frame_info() syntax
    finfo.tile_width_in_mbs = 0;
    finfo.tile_height_in_mbs = 0;
    finfo.tile_cols = 0;
    finfo.tile_rows = 0;
    finfo.num_tiles = 0;
    // frame_info() does not carry the fields below, so set the defaults that
    // apply when they are not signalled in the frame header
    finfo.color_description_present_flag = 0;
    finfo.color_primaries = 2;
    finfo.transfer_characteristics = 2;
    finfo.matrix_coefficients = 2;
    finfo.full_range_flag = 0;
    finfo.use_q_matrix = 0;
    for q in finfo.q_matrix.iter_mut() {
        q.fill(16);
    }
}

unsafe fn fh_to_finfo(fh: *const oapv_fh_t, pbu_type: c_int, group_id: c_int, finfo: *mut oapv_frm_info_t) {
    let fh = &*fh;
    fi_to_finfo(&fh.fi, pbu_type, group_id, finfo);
    let finfo = &mut *finfo;
    let pic_w_mb = ((fh.fi.frame_width as c_int).wrapping_add(OAPV_MB_W - 1)) >> OAPV_LOG2_MB_W;
    let pic_h_mb = ((fh.fi.frame_height as c_int).wrapping_add(OAPV_MB_H - 1)) >> OAPV_LOG2_MB_H;
    finfo.tile_width_in_mbs = fh.tile_width_in_mbs;
    finfo.tile_height_in_mbs = fh.tile_height_in_mbs;
    finfo.tile_cols = oapv_div_round_up(pic_w_mb, fh.tile_width_in_mbs);
    finfo.tile_rows = oapv_div_round_up(pic_h_mb, fh.tile_height_in_mbs);
    finfo.num_tiles = finfo.tile_cols.wrapping_mul(finfo.tile_rows);
    finfo.use_q_matrix = fh.use_q_matrix;
    for c in 0..OAPV_MAX_CC {
        for i in 0..OAPV_BLK_D {
            finfo.q_matrix[c][i] = fh.q_matrix[c][i >> OAPV_LOG2_BLK][i & ((1 << OAPV_LOG2_BLK) - 1)];
        }
    }
    finfo.color_description_present_flag = fh.color_description_present_flag;
    finfo.color_primaries = fh.color_primaries as u8;
    finfo.transfer_characteristics = fh.transfer_characteristics as u8;
    finfo.matrix_coefficients = fh.matrix_coefficients as u8;
    finfo.full_range_flag = fh.full_range_flag;
}

// the SIMD kernels clip in signed 16-bit lanes, which a bit depth of 16 does not fit
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn has_avx2() -> bool {
    (oapv_check_cpu_info_x86() >> 2) & 1 != 0
}

fn get_blk_to_pic_16(bd: c_int) -> oapv_fn_blk_to_pic_t {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if bd < 16 && has_avx2() {
        return oapv_blk_to_pic_16_avx;
    }
    #[cfg(target_arch = "aarch64")]
    if bd < 16 {
        return oapv_blk_to_pic_16_neon;
    }
    let _ = bd;
    oapv_blk_to_pic_16
}

fn get_blk_to_pic_p21x_y(bd: c_int) -> oapv_fn_blk_to_pic_t {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if bd < 16 && has_avx2() {
        return oapv_blk_to_pic_p21x_y_avx;
    }
    #[cfg(target_arch = "aarch64")]
    if bd < 16 {
        return oapv_blk_to_pic_p21x_y_neon;
    }
    let _ = bd;
    oapv_blk_to_pic_p21x_y
}

fn get_blk_to_pic_p21x_uv(bd: c_int) -> oapv_fn_blk_to_pic_t {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if bd < 16 && has_avx2() {
        return oapv_blk_to_pic_p21x_uv_avx;
    }
    #[cfg(target_arch = "aarch64")]
    if bd < 16 {
        return oapv_blk_to_pic_p21x_uv_neon;
    }
    let _ = bd;
    oapv_blk_to_pic_p21x_uv
}

unsafe fn alloc_bytes(ops: &oapv_ops_mem_t, size: usize) -> *mut c_void {
    ops_malloc(ops, size)
}

///////////////////////////////////////////////////////////////////////////////
// encoder
///////////////////////////////////////////////////////////////////////////////

unsafe fn enc_id_to_ctx(id: oapve_t) -> *mut oapve_ctx_t {
    if id.is_null() {
        return ptr::null_mut();
    }
    let ctx = id as *mut oapve_ctx_t;
    if (*ctx).magic != OAPVE_MAGIC_CODE {
        return ptr::null_mut();
    }
    ctx
}

unsafe fn enc_core_alloc(ctx: *mut oapve_ctx_t) -> *mut oapve_core_t {
    ops_alloc_zeroed::<oapve_core_t>(&(*ctx).ops_mem, 1)
}

unsafe fn enc_core_free(ctx: *mut oapve_ctx_t, core: *mut oapve_core_t) {
    ops_free(&(*ctx).ops_mem, core as *mut c_void);
}

unsafe fn enc_set_tile_info(
    ti: *mut oapve_tile_t,
    w_pel: c_int,
    h_pel: c_int,
    tile_w: c_int,
    tile_h: c_int,
    num_tile_cols: &mut c_int,
    num_tile_rows: &mut c_int,
    num_tiles: &mut c_int,
) -> c_int {
    *num_tile_cols = oapv_div_round_up(w_pel, tile_w);
    *num_tile_rows = oapv_div_round_up(h_pel, tile_h);
    *num_tiles = num_tile_cols.wrapping_mul(*num_tile_rows);
    for i in 0..*num_tiles {
        let tx = (i % *num_tile_cols) * tile_w;
        let ty = (i / *num_tile_cols) * tile_h;
        let t = &mut *ti.add(i as usize);
        t.x = tx;
        t.y = ty;
        t.w = if tx + tile_w > w_pel { w_pel - tx } else { tile_w };
        t.h = if ty + tile_h > h_pel { h_pel - ty } else { tile_h };
    }
    OAPV_OK
}

fn rdo_lambda(qp: f64) -> f64 {
    0.57 * c_pow(2.0, (qp - 12.0) / 3.0)
}

unsafe fn enc_recon(ctx: *mut oapve_ctx_t, core: &mut oapve_core_t, dst: *mut s16, src: *const s16, log2_w: c_int, log2_h: c_int, c: usize) {
    ptr::copy_nonoverlapping(src, dst, OAPV_BLK_D);
    ((*ctx).fn_dquant.unwrap())(dst, core.dq_mat[c].as_mut_ptr(), log2_w, log2_h, core.dq_shift[c] as s8);
    ((*ctx).fn_itx.unwrap())(dst, ITX_SHIFT1, ITX_SHIFT2((*ctx).bit_depth), 1 << log2_w);
}

unsafe fn enc_block(ctx: *mut oapve_ctx_t, core: *mut oapve_core_t, log2_w: c_int, log2_h: c_int, c: c_int) -> f64 {
    let core = &mut *core;
    let c = c as usize;
    let bit_depth = (*ctx).bit_depth;
    let coef = core.coef.0.as_mut_ptr();
    oapv_trans(ctx, coef, log2_w, log2_h, bit_depth);
    ((*ctx).fn_quant.unwrap())(coef, core.qp[c] as u8, core.q_mat[c].as_mut_ptr(), log2_w, log2_h, bit_depth, (*ctx).dz[c]);
    core.dc_diff = core.coef.0[0] as c_int - core.prev_dc[c];
    core.prev_dc[c] = core.coef.0[0] as c_int;
    if !(*ctx).imgb_r.is_null() {
        let rec = core.coef_rec.0.as_mut_ptr();
        enc_recon(ctx, core, rec, coef, log2_w, log2_h, c);
    }
    0.0
}

unsafe fn enc_block_rdo_medium(ctx: *mut oapve_ctx_t, core_p: *mut oapve_core_t, log2_w: c_int, log2_h: c_int, c: c_int) -> f64 {
    let bit_depth = (*ctx).bit_depth;
    let qp = (*core_p).qp[c as usize];
    let lambda = rdo_lambda(qp as f64);
    let coef = (*core_p).coef.0.as_mut_ptr();
    oapv_trans(ctx, coef, log2_w, log2_h, bit_depth);
    oapve_rdoq(core_p, coef, coef, log2_w, log2_h, c, bit_depth, lambda);
    let core = &mut *core_p;
    let c = c as usize;
    core.dc_diff = core.coef.0[0] as c_int - core.prev_dc[c];
    core.prev_dc[c] = core.coef.0[0] as c_int;
    if !(*ctx).imgb_r.is_null() {
        let rec = core.coef_rec.0.as_mut_ptr();
        enc_recon(ctx, core, rec, coef, log2_w, log2_h, c);
    }
    0.0
}

const MAP_IDX_DIFF: [c_int; 15] = [0, -1, 1, -2, 2, -3, 3, -4, 4, -5, 5, -6, 6, -7, 7];

unsafe fn enc_block_rdo_slow(ctx: *mut oapve_ctx_t, core_p: *mut oapve_core_t, log2_w: c_int, log2_h: c_int, c: c_int) -> f64 {
    let mut org = Aligned16([0 as s16; OAPV_BLK_D]);
    let mut recon = Aligned16([0 as s16; OAPV_BLK_D]);
    let mut coeff = Aligned16([0 as s16; OAPV_BLK_D]);
    let mut tmp_buf = Aligned16([0 as s32; OAPV_BLK_D]);
    let mut rec_ups = Aligned16([0 as c_int; OAPV_BLK_D]);
    let mut rec_tmp = Aligned16([0 as c_int; OAPV_BLK_D]);
    let blk_w = 1 << log2_w;
    let blk_h = 1 << log2_h;
    let bit_depth = (*ctx).bit_depth;
    let ci = c as usize;
    let qp = (*core_p).qp[ci];
    let best_coeff = (*core_p).coef.0.as_mut_ptr();
    let best_recon = (*core_p).coef_rec.0.as_mut_ptr();
    let mut zero_dist = false;
    let scanp = &oapv_tbl_scan;
    let lambda = rdo_lambda(qp as f64);
    let fn_ssd = (*ctx).fn_ssd.unwrap();
    let fn_dquant = (*ctx).fn_dquant.unwrap();
    let fn_itx = (*ctx).fn_itx.unwrap();
    let fn_itx_part = (*ctx).fn_itx_part.unwrap();
    let fn_itx_adj = (*ctx).fn_itx_adj.unwrap();
    let s2 = ITX_SHIFT2(bit_depth);

    ptr::copy_nonoverlapping(best_coeff, org.0.as_mut_ptr(), OAPV_BLK_D);
    oapv_trans(ctx, best_coeff, log2_w, log2_h, bit_depth);
    ptr::copy_nonoverlapping(best_coeff, coeff.0.as_mut_ptr(), OAPV_BLK_D);
    oapve_rdoq(core_p, coeff.0.as_mut_ptr(), coeff.0.as_mut_ptr(), log2_w, log2_h, c, bit_depth, lambda);

    let core = &mut *core_p;
    let dq_shift = core.dq_shift[ci];
    let ssd = |a: &mut Aligned16<[s16; OAPV_BLK_D]>, b: &mut Aligned16<[s16; OAPV_BLK_D]>| -> c_int {
        fn_ssd(blk_w, blk_h, a.0.as_mut_ptr() as *mut c_void, b.0.as_mut_ptr() as *mut c_void, blk_w, blk_w) as c_int
    };

    recon.0 = coeff.0;
    fn_dquant(recon.0.as_mut_ptr(), core.dq_mat[ci].as_mut_ptr(), log2_w, log2_h, dq_shift as s8);
    fn_itx_part(recon.0.as_mut_ptr(), tmp_buf.0.as_mut_ptr(), ITX_SHIFT1, 1 << log2_w);
    oapv_itx_get_wo_sft(tmp_buf.0.as_mut_ptr(), recon.0.as_mut_ptr(), rec_ups.0.as_mut_ptr(), s2, 1 << log2_h);
    let cost = ssd(&mut org, &mut recon);
    ptr::copy_nonoverlapping(coeff.0.as_ptr(), best_coeff, OAPV_BLK_D);
    if !(*ctx).imgb_r.is_null() {
        ptr::copy_nonoverlapping(recon.0.as_ptr(), best_recon, OAPV_BLK_D);
    }
    if cost == 0 {
        zero_dist = true;
    }
    let mut best_cost = cost;

    let n_itr = if c == 0 { 2 } else { 1 };
    for _ in 0..n_itr {
        if zero_dist {
            break;
        }
        for j in 0..OAPV_BLK_D {
            if zero_dist {
                break;
            }
            let mut best_idx = 0usize;
            let sj = scanp[j] as usize;
            let org_coef = coeff.0[sj];
            let mut adj_rng = if c == 0 { 13 } else { 5 };
            if org_coef == 0 {
                if c == 0 && sj < 3 {
                    adj_rng = 3;
                } else {
                    continue;
                }
            }
            let dq = core.dq_mat[ci][sj] as c_int;
            let q_step = if dq_shift > 0 { (dq + (1 << (dq_shift - 1))) >> dq_shift } else { dq << -dq_shift };
            for i in 1..adj_rng {
                if zero_dist {
                    break;
                }
                if i > 2 {
                    if best_idx == 0 {
                        continue;
                    } else if best_idx % 2 == 1 && i % 2 == 0 {
                        continue;
                    } else if best_idx % 2 == 0 && i % 2 == 1 {
                        continue;
                    }
                }
                let test_coef = oapv_clip3(-32768, 32767, org_coef as c_int + MAP_IDX_DIFF[i]) as s16;
                coeff.0[sj] = test_coef;
                let step_diff = q_step.wrapping_mul(MAP_IDX_DIFF[i]);
                fn_itx_adj(rec_ups.0.as_mut_ptr(), rec_tmp.0.as_mut_ptr(), j as c_int, step_diff, 9);
                for k in 0..OAPV_BLK_D {
                    recon.0[k] = (rec_tmp.0[k].wrapping_add(1 << (s2 - 1)) >> s2) as s16;
                }
                let cost = ssd(&mut org, &mut recon);
                if cost < best_cost {
                    rec_ups.0 = rec_tmp.0;
                    best_cost = cost;
                    *best_coeff.add(sj) = test_coef;
                    best_idx = i;
                    if cost == 0 {
                        zero_dist = true;
                    }
                } else {
                    coeff.0[sj] = (org_coef as c_int + MAP_IDX_DIFF[best_idx]) as s16;
                }
            }
        }
    }

    if !(*ctx).imgb_r.is_null() {
        ptr::copy_nonoverlapping(best_coeff, best_recon, OAPV_BLK_D);
        fn_dquant(best_recon, core.dq_mat[ci].as_mut_ptr(), log2_w, log2_h, dq_shift as s8);
        fn_itx(best_recon, ITX_SHIFT1, s2, 1 << log2_w);
    }
    core.dc_diff = *best_coeff as c_int - core.prev_dc[ci];
    core.prev_dc[ci] = *best_coeff as c_int;
    best_cost as f64
}

const OAPV_FULL_RDO_MAX_CAND: usize = 6;

#[derive(Clone, Copy, Default)]
struct CoefInfo {
    coef_pos: c_int,
    coef_org: c_int,
    coef_test: c_int,
    cost: f64,
}

fn add_coef_list(coef_list: &mut [CoefInfo; OAPV_FULL_RDO_MAX_CAND], coef_cur: CoefInfo, list_cnt: &mut usize) {
    if *list_cnt == OAPV_FULL_RDO_MAX_CAND && coef_cur.cost > coef_list[OAPV_FULL_RDO_MAX_CAND - 1].cost {
        return;
    }
    let mut curr_pos = if *list_cnt == OAPV_FULL_RDO_MAX_CAND { OAPV_FULL_RDO_MAX_CAND - 1 } else { *list_cnt };
    coef_list[curr_pos] = coef_cur;
    while curr_pos > 0 {
        if coef_list[curr_pos].cost < coef_list[curr_pos - 1].cost {
            coef_list.swap(curr_pos, curr_pos - 1);
            curr_pos -= 1;
        } else {
            break;
        }
    }
    if *list_cnt < OAPV_FULL_RDO_MAX_CAND {
        *list_cnt += 1;
    }
}

unsafe fn enc_block_rdo_placebo(ctx: *mut oapve_ctx_t, core_p: *mut oapve_core_t, log2_w: c_int, log2_h: c_int, c: c_int) -> f64 {
    let mut org = Aligned16([0 as s16; OAPV_BLK_D]);
    let mut recon = Aligned16([0 as s16; OAPV_BLK_D]);
    let mut coeff = Aligned16([0 as s16; OAPV_BLK_D]);
    let blk_w = 1 << log2_w;
    let blk_h = 1 << log2_h;
    let bit_depth = (*ctx).bit_depth;
    let ci = c as usize;
    let core = &mut *core_p;
    let qp = core.qp[ci];
    let best_coeff = core.coef.0.as_mut_ptr();
    let best_recon = core.coef_rec.0.as_mut_ptr();
    let scanp = &oapv_tbl_scan;
    let fn_ssd = (*ctx).fn_ssd.unwrap();
    let fn_dquant = (*ctx).fn_dquant.unwrap();
    let fn_itx = (*ctx).fn_itx.unwrap();
    let s2 = ITX_SHIFT2(bit_depth);
    let dq_shift = core.dq_shift[ci] as s8;
    let dq_mat = core.dq_mat[ci].as_mut_ptr();
    let ssd = |a: *mut s16, b: *mut s16| -> c_int { fn_ssd(blk_w, blk_h, a as *mut c_void, b as *mut c_void, blk_w, blk_w) as c_int };

    ptr::copy_nonoverlapping(best_coeff, org.0.as_mut_ptr(), OAPV_BLK_D);
    oapv_trans(ctx, best_coeff, log2_w, log2_h, bit_depth);
    ((*ctx).fn_quant.unwrap())(best_coeff, qp as u8, core.q_mat[ci].as_mut_ptr(), log2_w, log2_h, bit_depth, 128);
    ptr::copy_nonoverlapping(best_coeff, recon.0.as_mut_ptr(), OAPV_BLK_D);
    fn_dquant(recon.0.as_mut_ptr(), dq_mat, log2_w, log2_h, dq_shift);
    fn_itx(recon.0.as_mut_ptr(), ITX_SHIFT1, s2, 1 << log2_w);
    let mut best_cost = ssd(org.0.as_mut_ptr(), recon.0.as_mut_ptr()) as f64;
    let lambda = 0.57 * c_pow(2.0, (qp - 12) as f64 / 3.0);
    let rate_org = oapve_vlc_get_coef_rate(core_p, best_coeff, c);
    best_cost += lambda * rate_org as f64;

    for _ in 0..3 {
        let mut list_cnt = 0usize;
        let mut coef_list = [CoefInfo::default(); OAPV_FULL_RDO_MAX_CAND];
        for j in 0..OAPV_BLK_D {
            let sj = scanp[j] as usize;
            let org_coef = *best_coeff.add(sj);
            let adj_rng = if org_coef == 0 { 3 } else { 2 };
            let mut coef_cur = CoefInfo { cost: best_cost, ..Default::default() };
            for i in 1..adj_rng {
                let test_diff: c_int = if org_coef == 0 {
                    if i == 1 { 1 } else { -1 }
                } else if org_coef > 0 {
                    i
                } else {
                    -i
                };
                let test_coef = oapv_clip3(-32768, 32767, org_coef as c_int + test_diff) as s16;
                ptr::copy_nonoverlapping(best_coeff, coeff.0.as_mut_ptr(), OAPV_BLK_D);
                coeff.0[sj] = test_coef;
                let test_rate = oapve_vlc_get_coef_rate(core_p, coeff.0.as_mut_ptr(), c);
                fn_dquant(coeff.0.as_mut_ptr(), dq_mat, log2_w, log2_h, dq_shift);
                fn_itx(coeff.0.as_mut_ptr(), ITX_SHIFT1, s2, 1 << log2_w);
                let mut cost = ssd(org.0.as_mut_ptr(), coeff.0.as_mut_ptr()) as f64;
                cost += lambda * test_rate as f64;
                if cost < coef_cur.cost {
                    coef_cur.cost = cost;
                    coef_cur.coef_org = org_coef as c_int;
                    coef_cur.coef_test = test_coef as c_int;
                    coef_cur.coef_pos = sj as c_int;
                }
            }
            if coef_cur.cost < best_cost {
                add_coef_list(&mut coef_list, coef_cur, &mut list_cnt);
            }
        }
        let mut j = 1usize;
        while j < (1 << list_cnt) && j < (1 << OAPV_FULL_RDO_MAX_CAND) {
            ptr::copy_nonoverlapping(best_coeff, coeff.0.as_mut_ptr(), OAPV_BLK_D);
            for i in 0..list_cnt.min(OAPV_FULL_RDO_MAX_CAND) {
                let e = &coef_list[i];
                coeff.0[e.coef_pos as usize] = if (j >> i) & 1 != 0 { e.coef_test as s16 } else { e.coef_org as s16 };
            }
            recon.0 = coeff.0;
            fn_dquant(recon.0.as_mut_ptr(), dq_mat, log2_w, log2_h, dq_shift);
            fn_itx(recon.0.as_mut_ptr(), ITX_SHIFT1, s2, 1 << log2_w);
            let mut cost = ssd(org.0.as_mut_ptr(), recon.0.as_mut_ptr()) as f64;
            let test_rate = oapve_vlc_get_coef_rate(core_p, coeff.0.as_mut_ptr(), c);
            cost += lambda * test_rate as f64;
            if cost < best_cost {
                best_cost = cost;
                ptr::copy_nonoverlapping(coeff.0.as_ptr(), best_coeff, OAPV_BLK_D);
            }
            j += 1;
        }
    }

    if !(*ctx).imgb_r.is_null() {
        ptr::copy_nonoverlapping(best_coeff, best_recon, OAPV_BLK_D);
        fn_dquant(best_recon, dq_mat, log2_w, log2_h, dq_shift);
        fn_itx(best_recon, ITX_SHIFT1, s2, 1 << log2_w);
    }
    let core = &mut *core_p;
    core.dc_diff = *best_coeff as c_int - core.prev_dc[ci];
    core.prev_dc[ci] = *best_coeff as c_int;
    best_cost
}

unsafe fn enc_flush(ctx: *mut oapve_ctx_t) {
    let ctx = &mut *ctx;
    if ctx.threads >= 2 && !ctx.tpool.is_null() {
        for i in 0..(ctx.threads - 1) as usize {
            if !ctx.thread_id[i].is_null() {
                oapv_tpool_release(ctx.tpool, &mut ctx.thread_id[i]);
            }
        }
        oapv_tpool_deinit(ctx.tpool);
        ops_free(&ctx.ops_mem, ctx.tpool as *mut c_void);
        ctx.tpool = ptr::null_mut();
    }
    if !ctx.sync_obj.is_null() {
        oapv_tpool_sync_obj_delete(&mut ctx.sync_obj);
    }
    for i in 0..ctx.threads.clamp(0, OAPV_MAX_THREADS) as usize {
        enc_core_free(ctx, ctx.core[i]);
        ctx.core[i] = ptr::null_mut();
    }
    ops_free(&ctx.ops_mem, ctx.bs_buf as *mut c_void);
    ctx.bs_buf = ptr::null_mut();
    ops_free(&ctx.ops_mem, ctx.tile as *mut c_void);
    ctx.tile = ptr::null_mut();
    ctx.tile_cap = 0;
}

unsafe fn enc_ready_inner(ctx: *mut oapve_ctx_t) -> c_int {
    let ret = oapve_param_update(&mut *ctx);
    if ret != OAPV_OK {
        return ret;
    }
    let c = &mut *ctx;
    if !(c.threads > 0 && c.threads <= OAPV_MAX_THREADS) {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    for i in 0..c.threads as usize {
        c.core[i] = enc_core_alloc(ctx);
        if c.core[i].is_null() {
            return OAPV_ERR_OUT_OF_MEMORY;
        }
    }
    c.thread_id = [ptr::null_mut(); OAPV_MAX_THREADS as usize];
    c.sync_obj = oapv_tpool_sync_obj_create(&c.ops_mem);
    if c.sync_obj.is_null() {
        return OAPV_ERR_FAILED_SYSCALL;
    }
    if c.threads >= 2 {
        c.tpool = ops_alloc_zeroed::<oapv_tpool_t>(&c.ops_mem, 1);
        if c.tpool.is_null() {
            return OAPV_ERR_OUT_OF_MEMORY;
        }
        oapv_tpool_init(c.tpool, &c.ops_mem, c.threads - 1);
        for i in 0..(c.threads - 1) as usize {
            c.thread_id[i] = oapv_tpool_create(c.tpool, i as c_int);
            if c.thread_id[i].is_null() {
                return OAPV_ERR_FAILED_SYSCALL;
            }
        }
    }
    c.bs_buf = alloc_bytes(&c.ops_mem, c.cdesc.max_bs_buf_size as usize) as *mut u8;
    if c.bs_buf.is_null() {
        return OAPV_ERR_OUT_OF_MEMORY;
    }
    c.rc_param.alpha = OAPV_RC_ALPHA;
    c.rc_param.beta = OAPV_RC_BETA;
    for i in 0..OAPV_MAX_NUM_FRAMES {
        c.rc_param_frm[i] = oapve_rc_param_t::default();
        c.rc_param_frm[i].alpha = OAPV_RC_ALPHA;
        c.rc_param_frm[i].beta = OAPV_RC_BETA;
    }
    c.au_bs_fmt = OAPV_CFG_VAL_AU_BS_FMT_RBAU;
    for i in 0..OAPV_MAX_NUM_FRAMES {
        c.tile_size_in_fh[i] = 1;
    }
    OAPV_OK
}

unsafe fn enc_ready(ctx: *mut oapve_ctx_t) -> c_int {
    let ret = enc_ready_inner(ctx);
    if ret != OAPV_OK {
        enc_flush(ctx);
    }
    ret
}

unsafe fn enc_tile_comp(
    bs: *mut oapv_bs_t,
    tile: *mut oapve_tile_t,
    ctx: *mut oapve_ctx_t,
    core: *mut oapve_core_t,
    c: usize,
    org_s: c_int,
    org: *mut c_void,
    rec_s: c_int,
    rec: *mut c_void,
) -> c_int {
    let bs_cur = bsw_sink(bs) as *mut u8;
    if !bsw_is_align8(bs) {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    let c_sft = (*ctx).c_sft[c];
    let mb_w = OAPV_MB_W >> c_sft[0];
    let mb_h = OAPV_MB_H >> c_sft[1];
    let le = (*tile).x >> c_sft[0];
    let ri = ((*tile).w >> c_sft[0]) + le;
    let to = (*tile).y >> c_sft[1];
    let bo = ((*tile).h >> c_sft[1]) + to;
    let bit_depth = (*ctx).bit_depth;
    let from_pic = (*ctx).fn_blk_from_pic[c].unwrap();
    let to_pic = (*ctx).fn_blk_to_pic[c];
    let enc_blk = (*ctx).fn_enc_blk.unwrap();

    let mut y = to;
    while y < bo {
        let mut x = le;
        while x < ri {
            let mut j = y;
            while j < y + mb_h {
                let mut i = x;
                while i < x + mb_w {
                    let pic = ((org as *mut u8).offset(j as isize * org_s as isize) as *mut s16).offset(i as isize);
                    from_pic(
                        OAPV_BLK_W,
                        OAPV_BLK_H,
                        pic as *mut c_void,
                        i,
                        org_s,
                        (*core).coef.0.as_mut_ptr() as *mut c_void,
                        OAPV_BLK_W << 1,
                        bit_depth,
                        1 << (bit_depth - 1),
                    );
                    enc_blk(ctx, core, OAPV_LOG2_BLK_W, OAPV_LOG2_BLK_H, c as c_int);
                    oapve_vlc_dc_coef(bs, (*core).dc_diff, &mut (*core).kparam_dc[c]);
                    oapve_vlc_ac_coef(bs, (*core).coef.0.as_mut_ptr(), &mut (*core).kparam_ac[c]);
                    if !rec.is_null() {
                        let rec_t = ((rec as *mut u8).offset(j as isize * rec_s as isize) as *mut s16).offset(i as isize);
                        (to_pic.unwrap())(
                            OAPV_BLK_W,
                            OAPV_BLK_H,
                            (*core).coef_rec.0.as_mut_ptr() as *mut c_void,
                            OAPV_BLK_W << 1,
                            rec_t as *mut c_void,
                            i,
                            rec_s,
                            bit_depth,
                        );
                    }
                    i += OAPV_BLK_W;
                }
                j += OAPV_BLK_H;
            }
            x += mb_w;
        }
        y += mb_h;
    }
    while !bsw_is_align8(bs) {
        bsw_write1(bs, 0);
    }
    let bs_end = bsw_sink(bs) as *mut u8;
    if bs_end.is_null() {
        return OAPV_ERR_OUT_OF_BS_BUF;
    }
    let enc_bytes = bs_end.offset_from(bs_cur) as c_int;
    bsw_deinit(bs);
    enc_bytes
}

unsafe fn enc_tile(ctx: *mut oapve_ctx_t, core_p: *mut oapve_core_t, tile: *mut oapve_tile_t) -> c_int {
    let mut bs = oapv_bs_t::zeroed();
    bsw_init(&mut bs, (*tile).bs_buf, (*tile).bs_buf_max as c_int, None);
    let param = (*ctx).param;
    let mut qp = 0;
    if (*param).rc_type != OAPV_RC_CQP {
        oapve_rc_get_qp(ctx, tile, (*ctx).qp[Y_C], &mut qp);
    } else {
        qp = (*ctx).qp[Y_C];
    }
    (*tile).tile_size = 0;
    oapve_vlc_tile_size(&mut bs, (*tile).tile_size as c_int);
    oapve_set_tile_header(ctx, &mut (*tile).th, (*core_p).tile_idx, qp);
    oapve_vlc_tile_header(ctx, &mut bs, &mut (*tile).th);

    let num_c = (*ctx).num_c as usize;
    let bit_depth = (*ctx).bit_depth;
    let preset = (*param).preset;
    for c in 0..num_c {
        let core = &mut *core_p;
        core.qp[c] = (*tile).th.tile_qp[c];
        let qscale = oapv_quant_scale[(core.qp[c] % 6) as usize];
        let scale_multiply_16: s32 = qscale << 4;
        let mut cnt = 0;
        for y in 0..OAPV_BLK_H as usize {
            for x in 0..OAPV_BLK_W as usize {
                core.q_mat[c][cnt] = scale_multiply_16 / (*ctx).fh.q_matrix[c][y][x] as c_int;
                cnt += 1;
            }
        }
        if !(*ctx).imgb_r.is_null() || preset >= OAPV_PRESET_MEDIUM {
            core.dq_shift[c] = bit_depth - 2 - (core.qp[c] / 6);
            let dq_scale = oapv_tbl_dq_scale[(core.qp[c] % 6) as usize] as c_int;
            let mut cnt = 0;
            for y in 0..OAPV_BLK_H as usize {
                for x in 0..OAPV_BLK_W as usize {
                    core.dq_mat[c][cnt] = (dq_scale * (*ctx).fh.q_matrix[c][y][x] as c_int) as s16;
                    cnt += 1;
                }
            }
        }
        if preset == OAPV_PRESET_MEDIUM || preset == OAPV_PRESET_SLOW {
            oapve_init_rdoq(core_p, bit_depth, c as c_int);
        }
    }

    let imgb_i = &*(*ctx).imgb_i;
    let imgb_r = (*ctx).imgb_r;
    for c in 0..num_c {
        let core = &mut *core_p;
        core.kparam_dc[c] = OAPV_KPARAM_DC_MAX;
        core.kparam_ac[c] = OAPV_KPARAM_AC_MIN;
        core.prev_dc[c] = 0;
        let (org, org_s, rec, rec_s);
        if OAPV_CS_GET_FORMAT(imgb_i.cs) == OAPV_CF_PLANAR2 {
            let tc = if c > 0 { 1 } else { 0 };
            let off = if c > 1 { 1 } else { 0 };
            org = (imgb_i.a[tc] as *mut s16).wrapping_add(off);
            org_s = imgb_i.s[tc];
            if !imgb_r.is_null() {
                rec = ((*imgb_r).a[tc] as *mut s16).wrapping_add(off);
                rec_s = (*imgb_r).s[tc];
            } else {
                rec = ptr::null_mut();
                rec_s = 0;
            }
        } else {
            org = imgb_i.a[c] as *mut s16;
            org_s = imgb_i.s[c];
            if !imgb_r.is_null() {
                rec = (*imgb_r).a[c] as *mut s16;
                rec_s = (*imgb_r).s[c];
            } else {
                rec = ptr::null_mut();
                rec_s = 0;
            }
        }
        let ret = enc_tile_comp(&mut bs, tile, ctx, core_p, c, org_s, org as *mut c_void, rec_s, rec as *mut c_void);
        if OAPV_FAILED(ret) {
            return ret;
        }
        (*tile).th.tile_data_size[c] = ret as u32;
    }

    let bs_end = bsw_sink(&mut bs) as *mut u8;
    if bs_end.is_null() {
        return OAPV_ERR_OUT_OF_BS_BUF;
    }
    let remained_bs_size = bs_end.offset_from(bs.beg) as u32;
    if remained_bs_size > (*tile).bs_buf_max {
        return OAPV_ERR_OUT_OF_BS_BUF;
    }
    (*tile).bs_size = remained_bs_size as s32;

    let mut bs_th = oapv_bs_t::zeroed();
    bsw_init(&mut bs_th, (*tile).bs_buf, (*tile).bs_size, None);
    (*tile).tile_size = remained_bs_size.wrapping_sub(OAPV_TILE_SIZE_LEN as u32);
    oapve_vlc_tile_size(&mut bs_th, (*tile).tile_size as c_int);
    oapve_vlc_tile_header(ctx, &mut bs_th, &mut (*tile).th);
    bsw_deinit(&mut bs_th);
    OAPV_OK
}

unsafe fn enc_thread_tile(arg: *mut c_void) -> c_int {
    let core = arg as *mut oapve_core_t;
    let ctx = (*core).ctx;
    let tile = (*ctx).tile;
    let mut ret = OAPV_OK;
    loop {
        oapv_tpool_enter_cs((*ctx).sync_obj);
        (*core).tile_idx = (*ctx).tile_idx;
        if (*ctx).tile_idx < (*ctx).num_tiles {
            (*tile.add((*core).tile_idx as usize)).stat = ENC_TILE_STAT_ON_ENCODING;
            (*ctx).tile_idx += 1;
        }
        oapv_tpool_leave_cs((*ctx).sync_obj);
        if (*core).tile_idx == (*ctx).num_tiles {
            break;
        }
        ret = enc_tile(ctx, core, tile.add((*core).tile_idx as usize));
        if OAPV_FAILED(ret) {
            break;
        }
        oapv_tpool_enter_cs((*ctx).sync_obj);
        (*tile.add((*core).tile_idx as usize)).stat = ENC_TILE_STAT_ENCODED;
        oapv_tpool_leave_cs((*ctx).sync_obj);
    }
    ret
}

static ENC_PROFILE_SPEC: [[c_int; 5]; 16] = [
    [OAPV_PROFILE_422_10, 2, 2, 10, 10],
    [OAPV_PROFILE_422_12, 2, 2, 10, 12],
    [OAPV_PROFILE_444_10, 2, 3, 10, 10],
    [OAPV_PROFILE_444_12, 2, 3, 10, 12],
    [OAPV_PROFILE_4444_10, 2, 4, 10, 10],
    [OAPV_PROFILE_4444_12, 2, 4, 10, 12],
    [OAPV_PROFILE_400_10, 0, 0, 10, 10],
    [OAPV_PROFILE_444_16C12, 3, 3, 16, 16],
    [OAPV_PROFILE_4444_16C12, 3, 4, 16, 16],
    [OAPV_PROFILE_422_10_UNCONST, 2, 2, 10, 10],
    [OAPV_PROFILE_422_12_UNCONST, 2, 2, 10, 12],
    [OAPV_PROFILE_444_10_UNCONST, 2, 3, 10, 10],
    [OAPV_PROFILE_444_12_UNCONST, 2, 3, 10, 12],
    [OAPV_PROFILE_4444_10_UNCONST, 2, 4, 10, 10],
    [OAPV_PROFILE_4444_12_UNCONST, 2, 4, 10, 12],
    [OAPV_PROFILE_400_10_UNCONST, 0, 0, 10, 10],
];

// max valid QP for a profile, derived from its max coded bit depth
fn enc_profile_max_qp(profile_idc: c_int) -> c_int {
    match ENC_PROFILE_SPEC.iter().find(|s| s[0] == profile_idc) {
        Some(s) => MAX_QUANT(oapv_min(s[4], 12)),
        None => MAX_QUANT(10),
    }
}

fn enc_check_profile(profile_idc: c_int, cfi: c_int, bit_depth: c_int) -> c_int {
    match ENC_PROFILE_SPEC.iter().find(|s| s[0] == profile_idc) {
        Some(s) => {
            if cfi >= s[1] && cfi <= s[2] && bit_depth >= s[3] && bit_depth <= s[4] {
                OAPV_OK
            } else {
                OAPV_ERR_UNSUPPORTED_COLORSPACE
            }
        }
        None => OAPV_ERR_INVALID_PROFILE,
    }
}

unsafe fn enc_frm_prepare(ctx_p: *mut oapve_ctx_t, param_p: *mut oapve_param_t, imgb_i: *mut oapv_imgb_t, imgb_r: *mut oapv_imgb_t) -> c_int {
    let ctx = &mut *ctx_p;
    let param = &*param_p;
    let ii = &mut *imgb_i;

    if param.w != ii.w[0] {
        return OAPV_ERR_INVALID_WIDTH;
    }
    if param.h != ii.h[0] {
        return OAPV_ERR_INVALID_HEIGHT;
    }
    if param.use_q_matrix != 0 && param.q_matrix.iter().any(|m| m.contains(&0)) {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    if OAPV_CS_GET_FORMAT(ii.cs) == OAPV_CF_YCBCR422 && (ii.w[0] & 0x1) != 0 {
        return OAPV_ERR_INVALID_WIDTH;
    }

    ctx.fn_enc_blk = Some(if param.preset == OAPV_PRESET_PLACEBO {
        enc_block_rdo_placebo
    } else if param.preset == OAPV_PRESET_SLOW {
        enc_block_rdo_slow
    } else if param.preset == OAPV_PRESET_MEDIUM {
        enc_block_rdo_medium
    } else {
        enc_block
    });

    ctx.w = oapv_div_round_up(param.w, OAPV_MB_W) * OAPV_MB_W;
    ctx.h = oapv_div_round_up(param.h, OAPV_MB_H) * OAPV_MB_H;

    ctx.cfi = color_format_to_chroma_format_idc(OAPV_CS_GET_FORMAT(ii.cs));
    ctx.bit_depth_inp = OAPV_CS_GET_BIT_DEPTH(ii.cs);
    ctx.num_c = get_num_comp(ctx.cfi);

    let ret = enc_check_profile(param.profile_idc, ctx.cfi, ctx.bit_depth_inp);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let is_c16 = param.profile_idc == OAPV_PROFILE_444_16C12 || param.profile_idc == OAPV_PROFILE_4444_16C12;
    if is_c16 && ctx.bit_depth_inp == 16 {
        ctx.bit_depth = 12;
        ctx.use_companding = 1;
    } else {
        ctx.bit_depth = ctx.bit_depth_inp;
        ctx.use_companding = 0;
    }

    let pqp = param.qp as c_int;
    if !((pqp >= MIN_QUANT && pqp <= MAX_QUANT(ctx.bit_depth)) || pqp == OAPVE_PARAM_QP_AUTO) {
        return OAPV_ERR_INVALID_QP;
    }
    ctx.qp_offset[Y_C] = 0;
    ctx.qp_offset[U_C] = param.qp_offset_c1;
    ctx.qp_offset[V_C] = param.qp_offset_c2;
    ctx.qp_offset[X_C] = param.qp_offset_c3;

    // identity matrix (RGB) content gets the luma dead zone for all color
    // components while alpha keeps the chroma value; the 16C12 profiles carry
    // co-equal raw sensor channels (e.g. RGGB), so every component gets the
    // luma dead zone
    let is_rgb = param.color_description_present_flag != 0 && param.matrix_coefficients == 0;
    ctx.dz[Y_C] = 212;
    ctx.dz[U_C] = if is_rgb || is_c16 { 212 } else { 128 };
    ctx.dz[V_C] = ctx.dz[U_C];
    ctx.dz[X_C] = if is_c16 { 212 } else { 128 };
    for i in 0..N_C {
        ctx.qp[i] = oapv_clip3(MIN_QUANT, MAX_QUANT(ctx.bit_depth), pqp + ctx.qp_offset[i] as c_int);
    }

    ctx.c_sft[Y_C] = [0, 0];
    for i in 1..ctx.num_c as usize {
        ctx.c_sft[i][0] = get_chroma_sft_w(ctx.cfi);
        ctx.c_sft[i][1] = get_chroma_sft_h(ctx.cfi);
    }

    let is_planar2 = OAPV_CS_GET_FORMAT(ii.cs) == OAPV_CF_PLANAR2;
    if is_planar2 {
        ctx.fn_blk_from_pic[Y_C] = Some(oapv_blk_from_pic_p21x_y);
        ctx.fn_blk_from_pic[U_C] = Some(oapv_blk_from_pic_p21x_uv);
        ctx.fn_blk_from_pic[V_C] = Some(oapv_blk_from_pic_p21x_uv);
        ctx.fn_blk_to_pic[Y_C] = Some(get_blk_to_pic_p21x_y(ctx.bit_depth));
        ctx.fn_blk_to_pic[U_C] = Some(get_blk_to_pic_p21x_uv(ctx.bit_depth));
        ctx.fn_blk_to_pic[V_C] = Some(get_blk_to_pic_p21x_uv(ctx.bit_depth));
        ctx.fn_imgb_pad = Some(imgb_pad_p210);
    } else {
        if ctx.use_companding != 0 {
            for i in 0..ctx.num_c as usize {
                ctx.fn_blk_from_pic[i] = Some(oapv_blk_from_pic_16C12);
                ctx.fn_blk_to_pic[i] = Some(oapv_blk_to_pic_12E16);
            }
        } else {
            let to_pic_16 = get_blk_to_pic_16(ctx.bit_depth);
            for i in 0..ctx.num_c as usize {
                ctx.fn_blk_from_pic[i] = Some(oapv_blk_from_pic_16);
                ctx.fn_blk_to_pic[i] = Some(to_pic_16);
            }
        }
        ctx.fn_imgb_pad = Some(imgb_pad);
    }

    // reject caller buffers too small for the aligned padding extents
    for c in 0..(ii.np.clamp(0, OAPV_MAX_CC as c_int)) as usize {
        let need_w = ctx.w >> (if is_planar2 { 0 } else { ctx.c_sft[c][0] });
        let need_h = ctx.h >> (if is_planar2 { 0 } else { ctx.c_sft[c][1] });
        if (ii.s[c] as i64) < need_w as i64 * core::mem::size_of::<pel>() as i64 {
            return OAPV_ERR_INVALID_WIDTH;
        }
        if (ii.bsize[c] as i64) < need_h as i64 * ii.s[c] as i64 {
            return OAPV_ERR_INVALID_HEIGHT;
        }
    }

    (ctx.fn_imgb_pad.unwrap())(imgb_i, ctx.w, ctx.h, &ctx.c_sft);

    let num_tiles = oapv_div_round_up(ctx.w, param.tile_w).wrapping_mul(oapv_div_round_up(ctx.h, param.tile_h));
    if num_tiles > ctx.tile_cap {
        let tile_bytes = core::mem::size_of::<oapve_tile_t>() as i64 * num_tiles as i64;
        if tile_bytes > u32::MAX as i64 {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
        ops_free(&ctx.ops_mem, ctx.tile as *mut c_void);
        ctx.tile = ptr::null_mut();
        ctx.tile_cap = 0;
        ctx.tile = ops_alloc_zeroed::<oapve_tile_t>(&ctx.ops_mem, num_tiles as usize);
        if ctx.tile.is_null() {
            return OAPV_ERR_OUT_OF_MEMORY;
        }
        ctx.tile_cap = num_tiles;
    }

    let (mut ntc, mut ntr, mut nt) = (0, 0, 0);
    let ret = enc_set_tile_info(ctx.tile, ctx.w, ctx.h, param.tile_w, param.tile_h, &mut ntc, &mut ntr, &mut nt);
    ctx.num_tile_cols = ntc;
    ctx.num_tile_rows = ntr;
    ctx.num_tiles = nt;
    if OAPV_FAILED(ret) {
        return ret;
    }

    // set bitstream buffer for each tile, sized in proportion to the tile
    // area so a larger tile in a non-uniform grid gets a larger share
    {
        let tiles = core::slice::from_raw_parts_mut(ctx.tile, ctx.num_tiles as usize);
        let area_sum: i64 = tiles.iter().map(|t| t.w as i64 * t.h as i64).sum();
        let mut off: i64 = 0;
        for t in tiles.iter_mut() {
            let buf_size = ctx.cdesc.max_bs_buf_size as i64 * (t.w as i64 * t.h as i64) / area_sum;
            // a tile smaller than OAPV_MIN_TILE_BS_BUF only needs twice its raw size
            let mut raw: i64 = 0;
            for c in 0..ctx.num_c as usize {
                raw += ((t.w as i64) >> ctx.c_sft[c][0]) * ((t.h >> ctx.c_sft[c][1]) as i64) * 2;
            }
            if buf_size < (OAPV_MIN_TILE_BS_BUF as i64).min(raw * 2) {
                return OAPV_ERR_OUT_OF_BS_BUF;
            }
            t.bs_buf = ctx.bs_buf.wrapping_add(off as usize);
            t.bs_buf_max = buf_size as u32;
            off += buf_size;
        }
    }

    for i in 0..ctx.threads as usize {
        (*ctx.core[i]).ctx = ctx_p;
        (*ctx.core[i]).thread_idx = i as c_int;
    }

    if !imgb_r.is_null() {
        let ir = &mut *imgb_r;
        for c in 0..ctx.num_c as usize {
            ir.w[c] = ii.w[c];
            ir.h[c] = ii.h[c];
            ir.x[c] = ii.x[c];
            ir.y[c] = ii.y[c];
            ir.aw[c] = ctx.w >> (if is_planar2 { 0 } else { ctx.c_sft[c][0] });
            ir.ah[c] = ctx.h >> (if is_planar2 { 0 } else { ctx.c_sft[c][1] });
        }
        let ret = oapv_imgb_is_valid(imgb_r);
        if OAPV_FAILED(ret) {
            return ret;
        }
        ctx.imgb_r = imgb_r;
        imgb_addref(ctx.imgb_r);
    }

    for i in 0..ctx.num_tiles as usize {
        (*ctx.tile.add(i)).stat = ENC_TILE_STAT_NOT_ENCODED;
    }
    ctx.param = param_p;
    ctx.imgb_i = imgb_i;
    imgb_addref(ctx.imgb_i);
    OAPV_OK
}

unsafe fn enc_frm_finish(ctx: *mut oapve_ctx_t) -> c_int {
    let ctx = &mut *ctx;
    imgb_release(ctx.imgb_i);
    if !ctx.imgb_r.is_null() {
        imgb_release(ctx.imgb_r);
        ctx.imgb_r = ptr::null_mut();
    }
    OAPV_OK
}

unsafe fn enc_frame(ctx: *mut oapve_ctx_t, bs: *mut oapv_bs_t) -> c_int {
    let mut bs_fh = *bs;
    oapve_set_frame_header(ctx, &mut (*ctx).fh);
    oapve_vlc_frame_header(bs, ctx, &mut (*ctx).fh);
    let mut bs_tile_pos = bsw_sink(bs) as *mut u8;
    if bs_tile_pos.is_null() {
        return OAPV_ERR_OUT_OF_BS_BUF;
    }

    let param = (*ctx).param;
    let mut cost_sum: u64 = 0;
    if (*param).rc_type != OAPV_RC_CQP {
        oapve_rc_get_tile_cost_thread(ctx, &mut cost_sum);
        let bits_pic = ((*param).bitrate as f64 * 1000.0) / ((*param).fps_num as f64 / (*param).fps_den as f64);
        for i in 0..(*ctx).num_tiles as usize {
            let t = &mut *(*ctx).tile.add(i);
            t.rc.target_bits_left = c_f64_to_i32(bits_pic * t.rc.cost / cost_sum as f64);
            t.rc.target_bits = t.rc.target_bits_left;
        }
        (*ctx).rc_param.lambda = oapve_rc_estimate_pic_lambda(ctx, cost_sum as f64);
        if (*param).qp as c_int == OAPVE_PARAM_QP_AUTO || (*ctx).rc_param.is_updated != 0 {
            (*ctx).rc_param.qp = oapve_rc_estimate_pic_qp(ctx, (*ctx).rc_param.lambda);
        } else {
            (*ctx).rc_param.qp = (*param).qp as c_int;
        }
        for c in 0..(*ctx).num_c as usize {
            (*ctx).qp[c] = oapv_clip3(
                MIN_QUANT,
                MAX_QUANT((*ctx).bit_depth),
                (*ctx).rc_param.qp + (*ctx).qp_offset[c] as c_int,
            );
        }
    }

    let tpool = (*ctx).tpool;
    let parallel_task = if (*ctx).threads > (*ctx).num_tiles { (*ctx).num_tiles } else { (*ctx).threads };
    (*ctx).tile_idx = 0;
    let mut tidx = 0usize;
    while (tidx as c_int) < parallel_task - 1 {
        oapv_tpool_run(tpool, (*ctx).thread_id[tidx], enc_thread_tile, (*ctx).core[tidx] as *mut c_void);
        tidx += 1;
    }
    let mut ret = run_inline(enc_thread_tile, (*ctx).core[tidx] as *mut c_void);
    // always join spawned workers before handling any error, so no worker
    // keeps reading shared state after this function returns
    for t in 0..(parallel_task - 1).max(0) as usize {
        let mut thread_ret = OAPV_OK;
        if oapv_tpool_join(tpool, (*ctx).thread_id[t], &mut thread_ret) != TPOOL_SUCCESS {
            ret = OAPV_ERR_FAILED_SYSCALL;
        } else if OAPV_FAILED(thread_ret) {
            ret = thread_ret;
        }
    }
    if OAPV_FAILED(ret) {
        return ret;
    }

    for i in 0..(*ctx).num_tiles as usize {
        let t = &mut *(*ctx).tile.add(i);
        let size = t.bs_size.max(0) as usize;
        if (bs_tile_pos as usize).wrapping_add(size) > (*bs).end as usize {
            return OAPV_ERR_OUT_OF_BS_BUF;
        }
        ptr::copy_nonoverlapping(t.bs_buf, bs_tile_pos, size);
        bs_tile_pos = bs_tile_pos.add(size);
        t.tile_size = (t.bs_size as u32).wrapping_sub(OAPV_TILE_SIZE_LEN as u32);
    }
    (*bs).cur = bs_tile_pos;
    (*bs).code = 0;
    (*bs).leftbits = 64;

    if (*ctx).fh.tile_size_present_in_fh_flag != 0 {
        oapve_vlc_frame_header(&mut bs_fh, ctx, &mut (*ctx).fh);
        bsw_sink(&mut bs_fh);
    }
    if (*param).rc_type != 0 {
        oapve_rc_update_after_pic(ctx, cost_sum as f64);
    }
    ret
}

fn enc_platform_init(ctx: &mut oapve_ctx_t) -> c_int {
    ctx.fn_ssd = Some(oapv_ssd_16b);
    ctx.fn_itx_part = Some(oapv_itx_part);
    ctx.fn_itx = Some(oapv_itx);
    ctx.fn_itx_adj = Some(oapv_adjust_itrans);
    ctx.fn_txb = Some(oapv_tx);
    ctx.fn_quant = Some(oapv_quant);
    ctx.fn_dquant = Some(oapv_dquant);
    ctx.fn_had8x8 = Some(oapv_dc_removed_had8x8);
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        let check_cpu = oapv_check_cpu_info_x86();
        let support_sse = (check_cpu >> 0) & 1 != 0;
        let support_avx2 = (check_cpu >> 2) & 1 != 0;
        if support_avx2 {
            ctx.fn_ssd = Some(oapv_ssd_16b_avx);
            ctx.fn_itx_part = Some(oapv_itx_part_avx);
            ctx.fn_itx = Some(oapv_itx_avx);
            ctx.fn_itx_adj = Some(oapv_adjust_itrans_avx);
            ctx.fn_txb = Some(oapv_tx_avx);
            ctx.fn_quant = Some(oapv_quant_avx);
            ctx.fn_dquant = Some(oapv_dquant_avx);
            ctx.fn_had8x8 = Some(oapv_dc_removed_had8x8_avx);
        } else if support_sse {
            ctx.fn_ssd = Some(oapv_ssd_16b_sse);
            ctx.fn_had8x8 = Some(oapv_dc_removed_had8x8_sse);
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        ctx.fn_ssd = Some(oapv_ssd_16b_neon);
        ctx.fn_itx = Some(oapv_itx_neon);
        ctx.fn_itx_part = Some(oapv_itx_part_neon);
        ctx.fn_itx_adj = Some(oapv_adjust_itrans_neon);
        ctx.fn_txb = Some(oapv_tx_neon);
        ctx.fn_quant = Some(oapv_quant_neon);
        ctx.fn_dquant = Some(oapv_dquant_neon);
        ctx.fn_had8x8 = Some(oapv_dc_removed_had8x8_neon);
    }
    OAPV_OK
}

unsafe fn set_err(err: *mut c_int, v: c_int) {
    if !err.is_null() {
        *err = v;
    }
}

#[no_mangle]
pub unsafe extern "C" fn oapve_create(cdesc: *mut oapve_cdesc_t, err: *mut c_int) -> oapve_t {
    let mut ctx: *mut oapve_ctx_t = ptr::null_mut();
    ffi_api!(
        {
            if cdesc.is_null() {
                set_err(err, OAPV_ERR_INVALID_ARGUMENT);
                return ptr::null_mut();
            }
            let cd = &*cdesc;
            if !((cd.threads > 0 && cd.threads <= OAPV_MAX_THREADS) || cd.threads == OAPV_CDESC_THREADS_AUTO) {
                set_err(err, OAPV_ERR_INVALID_ARGUMENT);
                return ptr::null_mut();
            }
            if cd.max_num_frms < 1 || cd.max_num_frms as usize > OAPV_MAX_NUM_FRAMES || cd.max_bs_buf_size <= 0 {
                set_err(err, OAPV_ERR_INVALID_ARGUMENT);
                return ptr::null_mut();
            }
            let mut ops = oapv_ops_mem_zeroed();
            let ret = oapv_ops_mem_set(&mut ops, cd.ops_mem);
            if ret != OAPV_OK {
                set_err(err, ret);
                return ptr::null_mut();
            }
            ctx = ops_alloc_zeroed::<oapve_ctx_t>(&ops, 1);
            if ctx.is_null() {
                set_err(err, OAPV_ERR_OUT_OF_MEMORY);
                return ptr::null_mut();
            }
            (*ctx).ops_mem = ops;
            (*ctx).cdesc = *cd;
            let mut ret = enc_platform_init(&mut *ctx);
            if ret == OAPV_OK {
                ret = enc_ready(ctx);
            }
            if ret != OAPV_OK {
                ops_free(&ops, ctx as *mut c_void);
                ctx = ptr::null_mut();
                set_err(err, ret);
                return ptr::null_mut();
            }
            (*ctx).magic = OAPVE_MAGIC_CODE;
            (*ctx).id = ctx as oapve_t;
            set_err(err, OAPV_OK);
            (*ctx).id
        },
        {
            // a panic may leave a context behind; release what it holds
            if !ctx.is_null() {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    let ops = (*ctx).ops_mem;
                    enc_flush(ctx);
                    ops_free(&ops, ctx as *mut c_void);
                }));
            }
            set_err(err, OAPV_ERR_INTERNAL_PANIC);
            ptr::null_mut()
        }
    )
}

#[no_mangle]
pub unsafe extern "C" fn oapve_delete(eid: oapve_t) {
    ffi_api!(
        {
            let ctx = enc_id_to_ctx(eid);
            if ctx.is_null() {
                return;
            }
            let ops = (*ctx).ops_mem;
            enc_flush(ctx);
            (*ctx).magic = 0;
            ops_free(&ops, ctx as *mut c_void);
        },
        ()
    )
}

// rewrite pbu_size of the PBU that starts at 'beg'
unsafe fn write_pbu_size(bs: *mut oapv_bs_t, beg: *mut u8) -> Option<c_int> {
    let end = bsw_sink(bs) as *mut u8;
    if end.is_null() {
        return None;
    }
    let pbu_size = ((end as usize).wrapping_sub(beg as usize) as c_int).wrapping_sub(4);
    if bsw_write_direct(bs, beg as *mut c_void, pbu_size as u32, 32) != 0 {
        return None;
    }
    Some(pbu_size)
}

unsafe fn encode(ctx: *mut oapve_ctx_t, ifrms: *mut oapv_frms_t, mid: oapvm_t, bitb: *mut oapv_bitb_t, stat: *mut oapve_stat_t, rfrms: *mut oapv_frms_t) -> c_int {
    let ifr = &mut *ifrms;
    if !(ifr.num_frms >= 1 && ifr.num_frms as usize <= OAPV_MAX_NUM_FRAMES) {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    if ifr.num_frms > (*ctx).cdesc.max_num_frms {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    let md_list = if mid.is_null() { ptr::null_mut() } else { oapvm_id_to_ctx(mid) };
    if !mid.is_null() && md_list.is_null() {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    let num_frms = ifr.num_frms as usize;
    for i in 0..num_frms {
        let frm = &ifr.frm[i];
        if frm.imgb.is_null() {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
        if !(frm.group_id >= 0 && frm.group_id <= OAPV_MAX_GROUP_ID) {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
        if (*ctx).use_frm_hash[i] != 0
            && (frm.pbu_type == OAPV_PBU_TYPE_PRIMARY_FRAME || frm.pbu_type == OAPV_PBU_TYPE_NON_PRIMARY_FRAME)
        {
            if mid.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if rfrms.is_null() || (*rfrms).frm[i].imgb.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if OAPV_CS_GET_FORMAT((*frm.imgb).cs) == OAPV_CF_PLANAR2 {
                return OAPV_ERR_UNSUPPORTED;
            }
        }
    }

    let mut bsw = oapv_bs_t::zeroed();
    let bs: *mut oapv_bs_t = &mut bsw;
    bsw_init(bs, (*bitb).addr as *mut u8, (*bitb).bsize, None);
    ptr::write_bytes(stat, 0, 1);
    let stat = &mut *stat;

    let bs_pos_au_beg = bsw_sink(bs) as *mut u8;
    if (*ctx).au_bs_fmt == OAPV_CFG_VAL_AU_BS_FMT_RBAU {
        bsw_write(bs, 0, 32);
    }
    bsw_write(bs, SIGNATURE_APV1, 32);

    for i in 0..num_frms {
        let frm = &ifr.frm[i];
        let imgb_r = if rfrms.is_null() { ptr::null_mut() } else { (*rfrms).frm[i].imgb };
        let ret = enc_frm_prepare(ctx, &mut (*ctx).cdesc.param[i], frm.imgb, imgb_r);
        if OAPV_FAILED(ret) {
            return ret;
        }
        (*ctx).rc_param = (*ctx).rc_param_frm[i];
        (*ctx).frm_idx = i as c_int;

        let bs_pos_pbu_beg = bsw_sink(bs) as *mut u8;
        bsw_write(bs, 0, 32);
        oapve_vlc_pbu_header(bs, frm.pbu_type, frm.group_id);

        let ret = enc_frame(ctx, bs);
        if OAPV_FAILED(ret) {
            enc_frm_finish(ctx);
            return ret;
        }
        (*ctx).rc_param_frm[i] = (*ctx).rc_param;

        let Some(pbu_size) = write_pbu_size(bs, bs_pos_pbu_beg) else {
            enc_frm_finish(ctx);
            return OAPV_ERR_OUT_OF_BS_BUF;
        };
        stat.frm_size[i] = pbu_size;
        fh_to_finfo(&(*ctx).fh, frm.pbu_type, frm.group_id, &mut stat.aui.frm_info[i]);

        if (*ctx).use_frm_hash[i] != 0
            && (frm.pbu_type == OAPV_PBU_TYPE_PRIMARY_FRAME || frm.pbu_type == OAPV_PBU_TYPE_NON_PRIMARY_FRAME)
        {
            let ret = oapv_set_md5_pld(mid, frm.group_id, (*ctx).imgb_r);
            if OAPV_FAILED(ret) {
                enc_frm_finish(ctx);
                return ret;
            }
        }
        let ret = enc_frm_finish(ctx);
        if ret != OAPV_OK {
            return ret;
        }
    }
    stat.aui.num_frms = ifr.num_frms;

    if !md_list.is_null() {
        let num_md = (*md_list).num.clamp(0, OAPV_MAX_NUM_METAS as c_int) as usize;
        for i in 0..num_md {
            let group_id = (*md_list).md_arr[i].group_id;
            let bs_pos_pbu_beg = bsw_sink(bs) as *mut u8;
            if bs_pos_pbu_beg.is_null() {
                return OAPV_ERR_OUT_OF_BS_BUF;
            }
            bsw_write(bs, 0, 32);
            oapve_vlc_pbu_header(bs, OAPV_PBU_TYPE_METADATA, group_id);
            let ret = oapve_vlc_metadata(&mut (*md_list).md_arr[i], bs);
            if ret != OAPV_OK {
                return ret;
            }
            if write_pbu_size(bs, bs_pos_pbu_beg).is_none() {
                return OAPV_ERR_OUT_OF_BS_BUF;
            }
        }
    }

    if (*ctx).au_bs_fmt == OAPV_CFG_VAL_AU_BS_FMT_RBAU {
        let bs_pos_au_end = bsw_sink(bs) as *mut u8;
        if bs_pos_au_end.is_null() {
            return OAPV_ERR_OUT_OF_BS_BUF;
        }
        let au_size = ((bs_pos_au_end as usize).wrapping_sub(bs_pos_au_beg as usize) as u32).wrapping_sub(4);
        if bsw_write_direct(bs, bs_pos_au_beg as *mut c_void, au_size, 32) != 0 {
            return OAPV_ERR_OUT_OF_BS_BUF;
        }
    }
    bsw_deinit(bs);
    stat.write = ((*bs).cur as usize).wrapping_sub((*bs).beg as usize) as c_int;
    OAPV_OK
}

#[no_mangle]
pub unsafe extern "C" fn oapve_encode(
    eid: oapve_t,
    ifrms: *mut oapv_frms_t,
    mid: oapvm_t,
    bitb: *mut oapv_bitb_t,
    stat: *mut oapve_stat_t,
    rfrms: *mut oapv_frms_t,
) -> c_int {
    ffi_api!(
        {
            let ctx = enc_id_to_ctx(eid);
            if ctx.is_null() || bitb.is_null() || (*bitb).addr.is_null() || (*bitb).bsize <= 0 {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if ifrms.is_null() || stat.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            encode(ctx, ifrms, mid, bitb, stat, rfrms)
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

#[no_mangle]
pub unsafe extern "C" fn oapve_config(eid: oapve_t, cfg: c_int, buf: *mut c_void, size: *mut c_int) -> c_int {
    ffi_api!(
        {
            let frm_idx = (cfg >> 16) & 0xFFFF;
            let cfg_id = cfg & 0xFFFF;
            let ctx = enc_id_to_ctx(eid);
            if ctx.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if buf.is_null() || size.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            let ctx = &mut *ctx;
            if frm_idx >= ctx.cdesc.max_num_frms {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            let fi = frm_idx as usize;
            if *size != core::mem::size_of::<c_int>() as c_int {
                return match cfg_id {
                    OAPV_CFG_SET_QP | OAPV_CFG_SET_FPS_NUM | OAPV_CFG_SET_FPS_DEN | OAPV_CFG_SET_BPS
                    | OAPV_CFG_SET_USE_FRM_HASH | OAPV_CFG_SET_AU_BS_FMT | OAPV_CFG_SET_TILE_SIZE_IN_FH
                    | OAPV_CFG_GET_QP | OAPV_CFG_GET_WIDTH | OAPV_CFG_GET_HEIGHT | OAPV_CFG_GET_FPS_NUM
                    | OAPV_CFG_GET_FPS_DEN | OAPV_CFG_GET_BPS | OAPV_CFG_GET_AU_BS_FMT
                    | OAPV_CFG_GET_TILE_SIZE_IN_FH => OAPV_ERR_INVALID_ARGUMENT,
                    _ => OAPV_ERR_UNSUPPORTED,
                };
            }
            let ib = buf as *mut c_int;
            let param = &mut ctx.cdesc.param[fi];
            match cfg_id {
                OAPV_CFG_SET_QP => {
                    let t0 = *ib;
                    if !(t0 >= MIN_QUANT && t0 <= enc_profile_max_qp(param.profile_idc)) {
                        return OAPV_ERR_INVALID_QP;
                    }
                    param.qp = t0 as u8;
                }
                OAPV_CFG_SET_FPS_NUM => {
                    let t0 = *ib;
                    if t0 <= 0 {
                        return OAPV_ERR_INVALID_FPS;
                    }
                    param.fps_num = t0;
                }
                OAPV_CFG_SET_FPS_DEN => {
                    let t0 = *ib;
                    if t0 <= 0 {
                        return OAPV_ERR_INVALID_FPS;
                    }
                    param.fps_den = t0;
                }
                OAPV_CFG_SET_BPS => {
                    let t0 = *ib;
                    if t0 <= 0 {
                        return OAPV_ERR_INVALID_ARGUMENT;
                    }
                    param.bitrate = t0;
                }
                OAPV_CFG_SET_USE_FRM_HASH => ctx.use_frm_hash[fi] = (*ib != 0) as c_int,
                OAPV_CFG_SET_AU_BS_FMT => {
                    let t0 = *ib;
                    if !(t0 == OAPV_CFG_VAL_AU_BS_FMT_RBAU || t0 == OAPV_CFG_VAL_AU_BS_FMT_NONE) {
                        return OAPV_ERR_INVALID_ARGUMENT;
                    }
                    ctx.au_bs_fmt = t0;
                }
                OAPV_CFG_SET_TILE_SIZE_IN_FH => ctx.tile_size_in_fh[fi] = (*ib != 0) as c_int,
                OAPV_CFG_GET_QP => *ib = param.qp as c_int,
                OAPV_CFG_GET_WIDTH => *ib = param.w,
                OAPV_CFG_GET_HEIGHT => *ib = param.h,
                OAPV_CFG_GET_FPS_NUM => *ib = param.fps_num,
                OAPV_CFG_GET_FPS_DEN => *ib = param.fps_den,
                OAPV_CFG_GET_BPS => *ib = param.bitrate,
                OAPV_CFG_GET_AU_BS_FMT => *ib = ctx.au_bs_fmt,
                OAPV_CFG_GET_TILE_SIZE_IN_FH => *ib = ctx.tile_size_in_fh[fi],
                _ => return OAPV_ERR_UNSUPPORTED,
            }
            OAPV_OK
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

///////////////////////////////////////////////////////////////////////////////
// decoder
///////////////////////////////////////////////////////////////////////////////

unsafe fn dec_id_to_ctx(id: oapvd_t) -> *mut oapvd_ctx_t {
    if id.is_null() {
        return ptr::null_mut();
    }
    let ctx = id as *mut oapvd_ctx_t;
    if (*ctx).magic != OAPVD_MAGIC_CODE {
        return ptr::null_mut();
    }
    ctx
}

unsafe fn dec_block(ctx: *mut oapvd_ctx_t, core: &mut oapvd_core_t, log2_w: c_int, log2_h: c_int, c: usize) -> c_int {
    let bit_depth = (*ctx).bit_depth;
    let dc = core.dc_diff.wrapping_add(core.prev_dc[c]);
    if !(dc >= MIN_TX_VAL && dc <= MAX_TX_VAL) {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    core.coef.0[0] = dc as s16;
    core.prev_dc[c] = core.coef.0[0] as c_int;
    let coef = core.coef.0.as_mut_ptr();
    ((*ctx).fn_dquant.unwrap())(coef, core.dq_mat[c].as_mut_ptr(), log2_w, log2_h, core.dq_shift[c] as s8);
    ((*ctx).fn_itx.unwrap())(coef, ITX_SHIFT1, ITX_SHIFT2(bit_depth), 1 << log2_w);
    OAPV_OK
}

unsafe fn dec_set_tile_info(tile: *mut oapvd_tile_t, w_pel: c_int, h_pel: c_int, tile_w: c_int, tile_h: c_int, num_tile_cols: c_int, num_tiles: c_int) {
    for i in 0..num_tiles {
        let tx = (i % num_tile_cols) * tile_w;
        let ty = (i / num_tile_cols) * tile_h;
        let t = &mut *tile.add(i as usize);
        t.x = tx;
        t.y = ty;
        t.w = if tx + tile_w > w_pel { w_pel - tx } else { tile_w };
        t.h = if ty + tile_h > h_pel { h_pel - ty } else { tile_h };
    }
}

unsafe fn dec_frm_setup(ctx_p: *mut oapvd_ctx_t, cs: c_int) -> c_int {
    let ctx = &mut *ctx_p;
    let cfi = color_format_to_chroma_format_idc(OAPV_CS_GET_FORMAT(cs));
    if cfi != ctx.fh.fi.chroma_format_idc {
        return OAPV_ERR_UNSUPPORTED_COLORSPACE;
    }
    ctx.cs = cs;
    ctx.bit_depth = ctx.fh.fi.bit_depth;
    ctx.cfi = ctx.fh.fi.chroma_format_idc;
    ctx.num_c = get_num_comp(ctx.cfi);
    ctx.c_sft[Y_C] = [0, 0];
    for c in 1..ctx.num_c as usize {
        ctx.c_sft[c][0] = get_chroma_sft_w(cfi);
        ctx.c_sft[c][1] = get_chroma_sft_h(cfi);
    }
    ctx.w = oapv_align_value(ctx.fh.fi.frame_width as c_int, OAPV_MB_W);
    ctx.h = oapv_align_value(ctx.fh.fi.frame_height as c_int, OAPV_MB_H);

    let is_16c12 = ctx.fh.fi.profile_idc == OAPV_PROFILE_444_16C12 || ctx.fh.fi.profile_idc == OAPV_PROFILE_4444_16C12;
    if is_16c12 {
        ctx.disable_companding = ctx.force_disable_companding;
    }
    if OAPV_CS_GET_FORMAT(cs) == OAPV_CF_PLANAR2 {
        ctx.fn_blk_to_pic[Y_C] = Some(get_blk_to_pic_p21x_y(ctx.bit_depth));
        ctx.fn_blk_to_pic[U_C] = Some(get_blk_to_pic_p21x_uv(ctx.bit_depth));
        ctx.fn_blk_to_pic[V_C] = Some(get_blk_to_pic_p21x_uv(ctx.bit_depth));
    } else if is_16c12 && ctx.disable_companding == 0 {
        for i in 0..ctx.num_c as usize {
            ctx.fn_blk_to_pic[i] = Some(oapv_blk_to_pic_12E16);
        }
    } else {
        let to_pic_16 = get_blk_to_pic_16(ctx.bit_depth);
        for i in 0..ctx.num_c as usize {
            ctx.fn_blk_to_pic[i] = Some(to_pic_16);
        }
    }

    let tile_w = ctx.fh.tile_width_in_mbs.wrapping_mul(OAPV_MB_W);
    let tile_h = ctx.fh.tile_height_in_mbs.wrapping_mul(OAPV_MB_H);
    ctx.num_tile_cols = (ctx.w + (tile_w - 1)) / tile_w;
    ctx.num_tile_rows = (ctx.h + (tile_h - 1)) / tile_h;
    let ret = oapv_validate_tile_topology(ctx.fh.fi.profile_idc, ctx.num_tile_cols, ctx.num_tile_rows, Some(&mut ctx.num_tiles));
    if OAPV_FAILED(ret) {
        return ret;
    }

    if ctx.num_tiles > ctx.tile_cap {
        let tile_bytes = core::mem::size_of::<oapvd_tile_t>() as i64 * ctx.num_tiles as i64;
        if tile_bytes > u32::MAX as i64 {
            return OAPV_ERR_MALFORMED_BITSTREAM;
        }
        ops_free(&ctx.ops_mem, ctx.tile as *mut c_void);
        ctx.tile = ptr::null_mut();
        ctx.tile_cap = 0;
        ctx.tile = ops_alloc_zeroed::<oapvd_tile_t>(&ctx.ops_mem, ctx.num_tiles as usize);
        if ctx.tile.is_null() {
            return OAPV_ERR_OUT_OF_MEMORY;
        }
        ctx.tile_cap = ctx.num_tiles;
    }
    dec_set_tile_info(ctx.tile, ctx.w, ctx.h, tile_w, tile_h, ctx.num_tile_cols, ctx.num_tiles);
    for i in 0..ctx.num_tiles as usize {
        let t = &mut *ctx.tile.add(i);
        t.bs_beg = ptr::null_mut();
        t.dst = ptr::null();
    }
    (*ctx.tile).bs_beg = bsr_sink(&mut ctx.bs) as *mut u8;
    ctx.tile_idx = 0;
    OAPV_OK
}

// the tile sizes of the frame header, collected in ctx->pos_tiles. the header
// was read with the buffer a previous frame left behind; when that was too
// small to take the sizes, the header is read again from fh_beg.
unsafe fn dec_fh_tile_sizes(ctx_p: *mut oapvd_ctx_t, fh_beg: *mut u8) -> c_int {
    let ctx = &mut *ctx_p;
    if ctx.fh.tile_size_present_in_fh_flag == 0 {
        return OAPV_OK;
    }
    if ctx.num_tiles > ctx.pos_tiles_cap {
        let pos_bytes = core::mem::size_of::<oapv_tile_pos_t>() as i64 * ctx.num_tiles as i64;
        if pos_bytes > u32::MAX as i64 {
            return OAPV_ERR_MALFORMED_BITSTREAM;
        }
        ops_free(&ctx.ops_mem, ctx.pos_tiles as *mut c_void);
        ctx.pos_tiles = ptr::null_mut();
        ctx.pos_tiles_cap = 0;
        ctx.pos_tiles = alloc_bytes(&ctx.ops_mem, pos_bytes as usize) as *mut oapv_tile_pos_t;
        if ctx.pos_tiles.is_null() {
            return OAPV_ERR_OUT_OF_MEMORY;
        }
        ctx.pos_tiles_cap = ctx.num_tiles;
        let mut bs = oapv_bs_t::zeroed();
        let mut fh = oapv_fh_t::default();
        bsr_init(&mut bs, fh_beg, (ctx.bs.end as usize).wrapping_sub(fh_beg as usize) as u32, None);
        let ret = oapvd_vlc_frame_header(&mut bs, &mut fh, ctx.pos_tiles, ctx.num_tiles);
        if OAPV_FAILED(ret) {
            return ret;
        }
    }
    OAPV_OK
}

unsafe fn dec_frm_prepare(ctx_p: *mut oapvd_ctx_t, imgb: *mut oapv_imgb_t, fh_beg: *mut u8) -> c_int {
    if imgb.is_null() {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    let ib = &*imgb;
    if ib.w[0] as u32 != (*ctx_p).fh.fi.frame_width || ib.h[0] as u32 != (*ctx_p).fh.fi.frame_height {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    let ret = dec_frm_setup(ctx_p, ib.cs);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let ret = dec_fh_tile_sizes(ctx_p, fh_beg);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let ctx = &mut *ctx_p;
    if ctx.use_frm_hash != 0 && OAPV_CS_GET_FORMAT(ib.cs) == OAPV_CF_PLANAR2 {
        return OAPV_ERR_UNSUPPORTED;
    }
    let byte_depth = (ctx.fh.fi.bit_depth + 7) / 8;
    let planar2 = OAPV_CS_GET_FORMAT(ctx.cs) == OAPV_CF_PLANAR2;
    let num_pln = if planar2 { 2 } else { ctx.num_c };
    if ib.np < num_pln {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    for p in 0..num_pln as usize {
        let c = if planar2 && p > 0 { U_C } else { p };
        let w = ctx.w >> ctx.c_sft[c][0];
        let h = ctx.h >> ctx.c_sft[c][1];
        let row = w as i64 * byte_depth as i64 * if planar2 && p > 0 { 2 } else { 1 };
        let s = ib.s[p] as i64;
        if s < row || (ib.bsize[p] as i64) < s * (h as i64 - 1) + row {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
    }
    ctx.imgb = imgb;
    imgb_addref(ctx.imgb);
    for i in 0..ctx.num_tiles as usize {
        (*ctx.tile.add(i)).stat = DEC_TILE_STAT_FLAG_DO;
    }
    OAPV_OK
}

unsafe fn dec_frm_finish(ctx: *mut oapvd_ctx_t) {
    imgb_release((*ctx).imgb);
    (*ctx).imgb = ptr::null_mut();
}

unsafe fn dec_tile_comp(
    tile: *mut oapvd_tile_t,
    ctx: *mut oapvd_ctx_t,
    core: &mut oapvd_core_t,
    bs: *mut oapv_bs_t,
    c: usize,
    pic_s: c_int,
    pic: *mut c_void,
    tile_local: bool,
) -> c_int {
    let c_sft = (*ctx).c_sft[c];
    let mb_h = OAPV_MB_H >> c_sft[1];
    let mb_w = OAPV_MB_W >> c_sft[0];
    let le = (*tile).x >> c_sft[0];
    let ri = ((*tile).w >> c_sft[0]) + le;
    let to = (*tile).y >> c_sft[1];
    let bo = ((*tile).h >> c_sft[1]) + to;
    // a destination of its own puts the tile's top-left corner at its origin,
    // whereas a full-frame buffer is addressed in picture coordinates
    let org_x = if tile_local { le } else { 0 };
    let org_y = if tile_local { to } else { 0 };
    let bit_depth = (*ctx).bit_depth;
    let to_pic = (*ctx).fn_blk_to_pic[c].unwrap();

    let mut y = to;
    while y < bo {
        let mut x = le;
        while x < ri {
            let mut j = y;
            while j < y + mb_h {
                let mut i = x;
                while i < x + mb_w {
                    core.coef.0.fill(0);
                    let ret = oapvd_vlc_dc_coef(bs, &mut core.dc_diff, &mut core.kparam_dc[c]);
                    if OAPV_FAILED(ret) {
                        return ret;
                    }
                    let ret = oapvd_vlc_ac_coef(bs, core.coef.0.as_mut_ptr(), &mut core.kparam_ac[c]);
                    if OAPV_FAILED(ret) {
                        return ret;
                    }
                    let ret = dec_block(ctx, core, OAPV_LOG2_BLK_W, OAPV_LOG2_BLK_H, c);
                    if OAPV_FAILED(ret) {
                        return ret;
                    }
                    let dst_x = i - org_x;
                    let pic_t = ((pic as *mut u8).offset((j - org_y) as isize * pic_s as isize) as *mut s16).offset(dst_x as isize);
                    to_pic(
                        OAPV_BLK_W,
                        OAPV_BLK_H,
                        core.coef.0.as_mut_ptr() as *mut c_void,
                        OAPV_BLK_W << 1,
                        pic_t as *mut c_void,
                        dst_x,
                        pic_s,
                        bit_depth,
                    );
                    i += OAPV_BLK_W;
                }
                j += OAPV_BLK_H;
            }
            x += mb_w;
        }
        y += mb_h;
    }
    bsr_align8(bs);
    let read = ((*bs).cur as usize).wrapping_sub((*bs).beg as usize) as c_int as i64 - ((*bs).leftbits >> 3) as i64;
    if read > (*tile).th.tile_data_size[c] as i64 {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    OAPV_OK
}

unsafe fn dec_tile(core_p: *mut oapvd_core_t, tile: *mut oapvd_tile_t) -> c_int {
    let core = &mut *core_p;
    let ctx = core.ctx;
    let mut bs = oapv_bs_t::zeroed();
    bsr_init(&mut bs, (*tile).bs_beg.add(OAPV_TILE_SIZE_LEN as usize), (*tile).tile_size, None);
    let ret = oapvd_vlc_tile_header(&mut bs, (*ctx).num_c, &mut (*tile).th, (*tile).tile_size, (*ctx).bit_depth);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let num_c = (*ctx).num_c as usize;
    for c in 0..num_c {
        core.qp[c] = (*tile).th.tile_qp[c];
        let dq_scale = oapv_tbl_dq_scale[(core.qp[c] % 6) as usize] as c_int;
        core.dq_shift[c] = (*ctx).bit_depth - 2 - (core.qp[c] / 6);
        core.kparam_dc[c] = OAPV_KPARAM_DC_MAX;
        core.kparam_ac[c] = OAPV_KPARAM_AC_MIN;
        core.prev_dc[c] = 0;
        let mut midx = 0;
        for y in 0..OAPV_BLK_H as usize {
            for x in 0..OAPV_BLK_W as usize {
                core.dq_mat[c][midx] = (dq_scale * (*ctx).fh.q_matrix[c][y][x] as c_int) as s16;
                midx += 1;
            }
        }
    }
    for c in 0..num_c {
        let mut bsc = oapv_bs_t::zeroed();
        let cur = bs.cur.wrapping_sub(((bs.leftbits + 7) >> 3) as usize);
        bsr_init(&mut bsc, cur, (*tile).th.tile_data_size[c], None);
        let (dst_a, dst_s) = if !(*tile).dst.is_null() {
            ((*(*tile).dst).a, (*(*tile).dst).s)
        } else {
            ((*(*ctx).imgb).a, (*(*ctx).imgb).s)
        };
        let (pic, pic_s) = if OAPV_CS_GET_FORMAT((*ctx).cs) == OAPV_CF_PLANAR2 {
            let tc = if c > 0 { 1 } else { 0 };
            ((dst_a[tc] as *mut s16).wrapping_add(if c > 1 { 1 } else { 0 }), dst_s[tc])
        } else {
            (dst_a[c] as *mut s16, dst_s[c])
        };
        let ret = dec_tile_comp(tile, ctx, core, &mut bsc, c, pic_s, pic as *mut c_void, !(*tile).dst.is_null());
        if OAPV_FAILED(ret) {
            return ret;
        }
        bsr_move_byte_align(&mut bs, (*tile).th.tile_data_size[c] as i64);
    }
    oapvd_vlc_tile_dummy_data(&mut bs);
    OAPV_OK
}

// locate the tile after 'tidx' from the size of tile 'tidx'
unsafe fn dec_tile_locate(ctx: *mut oapvd_ctx_t, tile: *mut oapvd_tile_t, tidx: usize) -> c_int {
    let t = &mut *tile.add(tidx);
    let end = (*ctx).bs.end as usize;
    if (t.bs_beg as usize).wrapping_add(OAPV_TILE_SIZE_LEN as usize) > end {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    let mut bs = oapv_bs_t::zeroed();
    bsr_init(&mut bs, t.bs_beg, OAPV_TILE_SIZE_LEN as u32, None);
    let ret = oapvd_vlc_tile_size(&mut bs, &mut t.tile_size);
    if OAPV_FAILED(ret) {
        return ret;
    }
    if (t.bs_beg as usize)
        .wrapping_add(t.tile_size as usize)
        .wrapping_add(OAPV_TILE_SIZE_LEN as usize)
        > end
    {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    if (*ctx).fh.tile_size_present_in_fh_flag != 0 && t.tile_size != (*(*ctx).pos_tiles.add(tidx)).size as u32 {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    OAPV_OK
}

unsafe fn dec_thread_tile(arg: *mut c_void) -> c_int {
    let core = arg as *mut oapvd_core_t;
    let ctx = (*core).ctx;
    let tile = (*ctx).tile;
    let num_tiles = (*ctx).num_tiles;
    let mut thread_ret = OAPV_OK;
    loop {
        oapv_tpool_enter_cs((*ctx).sync_obj);
        let tidx = (*ctx).tile_idx;
        if tidx < num_tiles {
            (*tile.add(tidx as usize)).stat = DEC_TILE_STAT_FLAG_ON;
            (*ctx).tile_idx += 1;
        }
        oapv_tpool_leave_cs((*ctx).sync_obj);
        if tidx == num_tiles {
            break;
        }
        let ti = tidx as usize;
        // wait until the bitstream start position of the tile is known
        loop {
            oapv_tpool_enter_cs((*ctx).sync_obj);
            let ready = !(*tile.add(ti)).bs_beg.is_null();
            oapv_tpool_leave_cs((*ctx).sync_obj);
            if ready {
                break;
            }
            std::hint::spin_loop();
        }

        let located = match catch_unwind(AssertUnwindSafe(|| dec_tile_locate(ctx, tile, ti))) {
            Ok(r) => r,
            Err(_) => OAPV_ERR_INTERNAL_PANIC,
        };
        if OAPV_FAILED(located) {
            oapv_tpool_enter_cs((*ctx).sync_obj);
            (*tile.add(ti)).stat = DEC_TILE_STAT_FLAG_ERR;
            if tidx + 1 < num_tiles {
                (*tile.add(ti + 1)).bs_beg = (*tile.add(ti)).bs_beg;
            }
            oapv_tpool_leave_cs((*ctx).sync_obj);
            return if located == OAPV_ERR_INTERNAL_PANIC { located } else { OAPV_ERR_MALFORMED_BITSTREAM };
        }

        oapv_tpool_enter_cs((*ctx).sync_obj);
        let t = &*tile.add(ti);
        let next = t.bs_beg.wrapping_add(OAPV_TILE_SIZE_LEN as usize + t.tile_size as usize);
        if tidx + 1 < num_tiles {
            (*tile.add(ti + 1)).bs_beg = next;
        } else {
            (*ctx).tile_end = next;
        }
        oapv_tpool_leave_cs((*ctx).sync_obj);

        let ret = match catch_unwind(AssertUnwindSafe(|| dec_tile(core, tile.add(ti)))) {
            Ok(r) => r,
            Err(_) => OAPV_ERR_INTERNAL_PANIC,
        };
        oapv_tpool_enter_cs((*ctx).sync_obj);
        if OAPV_SUCCEEDED(ret) {
            (*tile.add(ti)).stat = DEC_TILE_STAT_FLAG_DONE;
        } else {
            (*tile.add(ti)).stat = DEC_TILE_STAT_FLAG_ERR;
            thread_ret = ret;
        }
        oapv_tpool_leave_cs((*ctx).sync_obj);
    }
    thread_ret
}

/* a destination holds one sample per pixel, so a component of the tile needs
   (rows - 1) * stride + row bytes behind its address; interleaved chroma keeps
   U and V in the same row of the same plane. */
unsafe fn dec_tile_dst_check(ctx: &oapvd_ctx_t, tile: &oapvd_tile_t, dst: &oapv_imgb_tile_t) -> c_int {
    let planar2 = OAPV_CS_GET_FORMAT(ctx.cs) == OAPV_CF_PLANAR2;
    let num_pln = if planar2 { 2 } else { ctx.num_c };
    let byte_depth = (ctx.bit_depth + 7) / 8;
    for p in 0..num_pln as usize {
        let c = if planar2 && p > 0 { U_C } else { p };
        let w = tile.w >> ctx.c_sft[c][0];
        let h = tile.h >> ctx.c_sft[c][1];
        let row = w as i64 * byte_depth as i64 * if planar2 && p > 0 { 2 } else { 1 };
        if dst.a[p].is_null() || (dst.s[p] as i64) < row {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
        // the capacity is optional, as oapv_bitb_t's is
        if dst.bsize[p] > 0 && (dst.bsize[p] as i64) < dst.s[p] as i64 * (h as i64 - 1) + row {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
    }
    OAPV_OK
}

unsafe fn dec_tiles_prepare(ctx_p: *mut oapvd_ctx_t, num_tiles: c_int, tile_reqs: *mut oapv_tile_req_t) -> c_int {
    let ret = dec_frm_setup(ctx_p, (*tile_reqs).imgb.cs);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let ctx = &mut *ctx_p;
    for i in 0..num_tiles as usize {
        let req = &*tile_reqs.add(i);
        let dst = &req.imgb;
        let idx = req.idx;
        if !(idx >= 0 && idx < ctx.num_tiles) {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
        if dst.cs != ctx.cs {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
        let t = &mut *ctx.tile.add(idx as usize);
        if !t.dst.is_null() {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
        let ret = dec_tile_dst_check(ctx, t, dst);
        if OAPV_FAILED(ret) {
            return ret;
        }
        t.dst = dst;
    }
    OAPV_OK
}

/* the start and the size of every tile, so that a selective decode can go
   straight to the tiles it wants. the frame header carries the sizes when
   tile_size_present_in_fh_flag is set; without them each size has to be read
   from the head of the tile before it, walking the frame from the front the way
   oapvd_decode_frame() does. */
unsafe fn dec_derive_tile_offsets(ctx_p: *mut oapvd_ctx_t, pos_tiles: *const oapv_tile_pos_t) -> c_int {
    let ctx = &mut *ctx_p;
    let mut beg = (*ctx.tile).bs_beg;
    for i in 0..ctx.num_tiles as usize {
        let t = &mut *ctx.tile.add(i);
        let remain = (ctx.bs.end as i64).wrapping_sub(beg as i64);
        if remain < OAPV_TILE_SIZE_LEN as i64 {
            return OAPV_ERR_MALFORMED_BITSTREAM;
        }
        if !pos_tiles.is_null() {
            t.tile_size = (*pos_tiles.add(i)).size as u32;
        } else {
            let mut bs = oapv_bs_t::zeroed();
            bsr_init(&mut bs, beg, OAPV_TILE_SIZE_LEN as u32, None);
            let ret = oapvd_vlc_tile_size(&mut bs, &mut t.tile_size);
            if OAPV_FAILED(ret) {
                return ret;
            }
        }
        if t.tile_size as i64 > remain - OAPV_TILE_SIZE_LEN as i64 {
            return OAPV_ERR_MALFORMED_BITSTREAM;
        }
        t.bs_beg = beg;
        beg = beg.add(OAPV_TILE_SIZE_LEN as usize + t.tile_size as usize);
    }
    ctx.tile_end = beg;
    OAPV_OK
}

/* the tiles a selective decode asked for, taken in ascending index order. tile
   data is laid out in that order, so the bitstream is read front to back rather
   than jumped back and forth in. */
unsafe fn dec_thread_tile_sel(arg: *mut c_void) -> c_int {
    let core = arg as *mut oapvd_core_t;
    let ctx = (*core).ctx;
    let tile = (*ctx).tile;
    let num_tiles = (*ctx).num_tiles;
    let mut thread_ret = OAPV_OK;
    loop {
        oapv_tpool_enter_cs((*ctx).sync_obj);
        while (*ctx).tile_idx < num_tiles && (*tile.add((*ctx).tile_idx as usize)).dst.is_null() {
            (*ctx).tile_idx += 1;
        }
        let tidx = (*ctx).tile_idx;
        if tidx < num_tiles {
            (*ctx).tile_idx += 1;
        }
        oapv_tpool_leave_cs((*ctx).sync_obj);
        if tidx >= num_tiles {
            break;
        }
        let t = tile.add(tidx as usize);
        let ret = match catch_unwind(AssertUnwindSafe(|| {
            // the tile may have been located by the size in the frame header, so
            // its own size field must agree before the tile is decoded
            let mut bs = oapv_bs_t::zeroed();
            let mut tile_size: u32 = 0;
            bsr_init(&mut bs, (*t).bs_beg, OAPV_TILE_SIZE_LEN as u32, None);
            let mut ret = oapvd_vlc_tile_size(&mut bs, &mut tile_size);
            if OAPV_SUCCEEDED(ret) && tile_size != (*t).tile_size {
                ret = OAPV_ERR_MALFORMED_BITSTREAM;
            }
            if OAPV_SUCCEEDED(ret) {
                ret = dec_tile(core, t);
            }
            ret
        })) {
            Ok(r) => r,
            Err(_) => OAPV_ERR_INTERNAL_PANIC,
        };
        if OAPV_FAILED(ret) {
            thread_ret = ret;
        }
    }
    thread_ret
}

unsafe fn dec_flush(ctx: *mut oapvd_ctx_t) {
    let ctx = &mut *ctx;
    if ctx.threads >= 2 && !ctx.tpool.is_null() {
        for i in 0..(ctx.threads - 1) as usize {
            if !ctx.thread_id[i].is_null() {
                oapv_tpool_release(ctx.tpool, &mut ctx.thread_id[i]);
            }
        }
        oapv_tpool_deinit(ctx.tpool);
        ops_free(&ctx.ops_mem, ctx.tpool as *mut c_void);
        ctx.tpool = ptr::null_mut();
    }
    if !ctx.sync_obj.is_null() {
        oapv_tpool_sync_obj_delete(&mut ctx.sync_obj);
    }
    for i in 0..ctx.threads.clamp(0, OAPV_MAX_THREADS) as usize {
        ops_free(&ctx.ops_mem, ctx.core[i] as *mut c_void);
        ctx.core[i] = ptr::null_mut();
    }
    ops_free(&ctx.ops_mem, ctx.tile as *mut c_void);
    ctx.tile = ptr::null_mut();
    ctx.tile_cap = 0;
    ops_free(&ctx.ops_mem, ctx.pos_tiles as *mut c_void);
    ctx.pos_tiles = ptr::null_mut();
    ctx.pos_tiles_cap = 0;
}

unsafe fn dec_ready_inner(ctx_p: *mut oapvd_ctx_t) -> c_int {
    let ctx = &mut *ctx_p;
    if ctx.cdesc.threads == OAPV_CDESC_THREADS_AUTO {
        ctx.threads = oapv_min(OAPV_MAX_THREADS, oapv_get_num_cpu_cores());
    } else {
        ctx.threads = ctx.cdesc.threads;
    }
    if !(ctx.threads > 0 && ctx.threads <= OAPV_MAX_THREADS) {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    if ctx.core[0].is_null() {
        for i in 0..ctx.threads as usize {
            ctx.core[i] = ops_alloc_zeroed::<oapvd_core_t>(&ctx.ops_mem, 1);
            if ctx.core[i].is_null() {
                return OAPV_ERR_OUT_OF_MEMORY;
            }
            (*ctx.core[i]).ctx = ctx_p;
        }
    }
    ctx.sync_obj = oapv_tpool_sync_obj_create(&ctx.ops_mem);
    if ctx.sync_obj.is_null() {
        return OAPV_ERR_FAILED_SYSCALL;
    }
    if ctx.threads >= 2 {
        ctx.tpool = ops_alloc_zeroed::<oapv_tpool_t>(&ctx.ops_mem, 1);
        if ctx.tpool.is_null() {
            return OAPV_ERR_OUT_OF_MEMORY;
        }
        oapv_tpool_init(ctx.tpool, &ctx.ops_mem, ctx.threads - 1);
        for i in 0..(ctx.threads - 1) as usize {
            ctx.thread_id[i] = oapv_tpool_create(ctx.tpool, i as c_int);
            if ctx.thread_id[i].is_null() {
                return OAPV_ERR_FAILED_SYSCALL;
            }
        }
    }
    OAPV_OK
}

unsafe fn dec_ready(ctx: *mut oapvd_ctx_t) -> c_int {
    let ret = dec_ready_inner(ctx);
    if ret != OAPV_OK {
        dec_flush(ctx);
    }
    ret
}

fn dec_platform_init(ctx: &mut oapvd_ctx_t) -> c_int {
    ctx.fn_itx = Some(oapv_itx);
    ctx.fn_dquant = Some(oapv_dquant);
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if has_avx2() {
        ctx.fn_itx = Some(oapv_itx_avx);
        ctx.fn_dquant = Some(oapv_dquant_avx);
    }
    #[cfg(target_arch = "aarch64")]
    {
        ctx.fn_itx = Some(oapv_itx_neon);
        ctx.fn_dquant = Some(oapv_dquant_neon);
    }
    OAPV_OK
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_create(cdesc: *mut oapvd_cdesc_t, err: *mut c_int) -> oapvd_t {
    let mut ctx: *mut oapvd_ctx_t = ptr::null_mut();
    ffi_api!(
        {
            if cdesc.is_null() {
                set_err(err, OAPV_ERR_INVALID_ARGUMENT);
                return ptr::null_mut();
            }
            let cd = &*cdesc;
            if !((cd.threads > 0 && cd.threads <= OAPV_MAX_THREADS) || cd.threads == OAPV_CDESC_THREADS_AUTO) {
                set_err(err, OAPV_ERR_INVALID_ARGUMENT);
                return ptr::null_mut();
            }
            let mut ops = oapv_ops_mem_zeroed();
            let ret = oapv_ops_mem_set(&mut ops, cd.ops_mem);
            if ret != OAPV_OK {
                set_err(err, ret);
                return ptr::null_mut();
            }
            ctx = ops_alloc_zeroed::<oapvd_ctx_t>(&ops, 1);
            if ctx.is_null() {
                set_err(err, OAPV_ERR_OUT_OF_MEMORY);
                return ptr::null_mut();
            }
            (*ctx).ops_mem = ops;
            (*ctx).cdesc = *cd;
            let mut ret = dec_platform_init(&mut *ctx);
            if ret == OAPV_OK {
                ret = dec_ready(ctx);
            }
            if ret != OAPV_OK {
                ops_free(&ops, ctx as *mut c_void);
                ctx = ptr::null_mut();
                set_err(err, ret);
                return ptr::null_mut();
            }
            (*ctx).magic = OAPVD_MAGIC_CODE;
            (*ctx).id = ctx as oapvd_t;
            set_err(err, OAPV_OK);
            (*ctx).id
        },
        {
            // a panic may leave a context behind; release what it holds
            if !ctx.is_null() {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    let ops = (*ctx).ops_mem;
                    dec_flush(ctx);
                    ops_free(&ops, ctx as *mut c_void);
                }));
            }
            set_err(err, OAPV_ERR_INTERNAL_PANIC);
            ptr::null_mut()
        }
    )
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_delete(did: oapvd_t) {
    ffi_api!(
        {
            let ctx = dec_id_to_ctx(did);
            if ctx.is_null() {
                return;
            }
            let ops = (*ctx).ops_mem;
            dec_flush(ctx);
            (*ctx).magic = 0;
            ops_free(&ops, ctx as *mut c_void);
        },
        ()
    )
}

// decode the tiles of the prepared frame with all threads
unsafe fn dec_run_tiles(ctx: *mut oapvd_ctx_t, entry: oapv_fn_thread_entry_t, num_tiles: c_int) -> c_int {
    let tpool = (*ctx).tpool;
    let parallel_task = if (*ctx).threads > num_tiles { num_tiles } else { (*ctx).threads };
    let mut tidx = 0usize;
    while (tidx as c_int) < parallel_task - 1 {
        oapv_tpool_run(tpool, (*ctx).thread_id[tidx], entry, (*ctx).core[tidx] as *mut c_void);
        tidx += 1;
    }
    let mut ret = run_inline(entry, (*ctx).core[tidx] as *mut c_void);
    for t in 0..(parallel_task - 1).max(0) as usize {
        let mut thread_ret = OAPV_OK;
        oapv_tpool_join(tpool, (*ctx).thread_id[t], &mut thread_ret);
        if OAPV_FAILED(thread_ret) {
            ret = thread_ret;
        }
    }
    ret
}

// decode the frame whose header has been read, then release the output image
unsafe fn dec_frame_body(ctx: *mut oapvd_ctx_t, imgb: *mut oapv_imgb_t, fh_beg: *mut u8) -> c_int {
    let ret = dec_frm_prepare(ctx, imgb, fh_beg);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let mut ret = dec_run_tiles(ctx, dec_thread_tile, (*ctx).num_tiles);
    if OAPV_SUCCEEDED(ret) && (*ctx).use_frm_hash != 0 {
        ret = oapv_imgb_set_md5((*ctx).imgb);
    } else {
        oapv_imgb_clr_md5((*ctx).imgb);
    }
    dec_frm_finish(ctx);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let bs: *mut oapv_bs_t = &mut (*ctx).bs;
    bsr_move(bs, (*ctx).tile_end);
    // frame() ends with filler(), if any
    if (*bs).end > (*ctx).tile_end {
        let ret = oapvd_vlc_filler(bs, ((*bs).end as usize - (*ctx).tile_end as usize) as u32);
        if OAPV_FAILED(ret) {
            return ret;
        }
    }
    OAPV_OK
}

fn read_bytes(bs: &oapv_bs_t) -> c_int {
    (bs.cur as usize).wrapping_sub(bs.beg as usize) as c_int - (bs.leftbits >> 3)
}

unsafe fn decode(ctx: *mut oapvd_ctx_t, bitb: &oapv_bitb_t, ofrms: &mut oapv_frms_t, mid: oapvm_t, stat: &mut oapvd_stat_t) -> c_int {
    if bitb.ssize <= 4 {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    if bitb.bsize > 0 && bitb.ssize > bitb.bsize {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    let bs: *mut oapv_bs_t = &mut (*ctx).bs;
    let addr = bitb.addr as *mut u8;
    let ssize = bitb.ssize as u32;
    bsr_init(bs, addr, ssize, None);
    if bsr_read(bs, 32) != SIGNATURE_APV1 {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    let mut cur_read_size: u32 = 4;
    stat.read += 4;
    let mut nfrms = 0usize;
    let mut ret;
    loop {
        let mut remain = ssize.wrapping_sub(cur_read_size);
        if remain < 8 {
            return OAPV_ERR_MALFORMED_BITSTREAM;
        }
        bsr_init(bs, addr.add(cur_read_size as usize), remain, None);
        let mut pbu_size: u32 = 0;
        ret = oapvd_vlc_pbu_size(bs, &mut pbu_size);
        if OAPV_FAILED(ret) {
            return ret;
        }
        remain -= 4;
        if !(pbu_size >= 4 && pbu_size <= remain) {
            return OAPV_ERR_MALFORMED_BITSTREAM;
        }
        // parse this PBU only: end the reader where the PBU ends
        bsr_init(bs, addr.add(cur_read_size as usize), 4 + pbu_size, None);
        bsr_skip(bs, 32);
        let mut pbuh = oapv_pbuh_t::default();
        ret = oapvd_vlc_pbu_header(bs, &mut pbuh);
        if OAPV_FAILED(ret) {
            return ret;
        }
        let t = pbuh.pbu_type;
        if t == OAPV_PBU_TYPE_PRIMARY_FRAME
            || t == OAPV_PBU_TYPE_NON_PRIMARY_FRAME
            || t == OAPV_PBU_TYPE_PREVIEW_FRAME
            || t == OAPV_PBU_TYPE_DEPTH_FRAME
            || t == OAPV_PBU_TYPE_ALPHA_FRAME
        {
            if nfrms >= OAPV_MAX_NUM_FRAMES {
                return OAPV_ERR_REACHED_MAX;
            }
            if nfrms as c_int >= ofrms.num_frms {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            let fh_beg = bsr_sink(bs) as *mut u8;
            ret = oapvd_vlc_frame_header(bs, &mut (*ctx).fh, (*ctx).pos_tiles, (*ctx).pos_tiles_cap);
            if OAPV_FAILED(ret) {
                return ret;
            }
            ret = dec_frame_body(ctx, ofrms.frm[nfrms].imgb, fh_beg);
            if OAPV_FAILED(ret) {
                return ret;
            }
            fh_to_finfo(&(*ctx).fh, pbuh.pbu_type, pbuh.group_id, &mut stat.aui.frm_info[nfrms]);
            ofrms.frm[nfrms].pbu_type = pbuh.pbu_type;
            ofrms.frm[nfrms].group_id = pbuh.group_id;
            stat.frm_size[nfrms] = pbu_size as c_int;
            nfrms += 1;
        } else if t == OAPV_PBU_TYPE_METADATA {
            ret = oapvd_vlc_metadata(bs, pbu_size, mid, pbuh.group_id);
            if OAPV_FAILED(ret) {
                return ret;
            }
        } else if t == OAPV_PBU_TYPE_FILLER {
            ret = oapvd_vlc_filler(bs, pbu_size - 4);
            if OAPV_FAILED(ret) {
                return ret;
            }
        } else if t == OAPV_PBU_TYPE_AU_INFO {
            bsr_move(bs, (*bs).end);
        }
        cur_read_size = cur_read_size.wrapping_add(pbu_size + 4);
        stat.read += read_bytes(&*bs);
        if cur_read_size >= ssize {
            break;
        }
    }
    stat.aui.num_frms = nfrms as c_int;
    ret
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_decode(did: oapvd_t, bitb: *mut oapv_bitb_t, ofrms: *mut oapv_frms_t, mid: oapvm_t, stat: *mut oapvd_stat_t) -> c_int {
    ffi_api!(
        {
            let ctx = dec_id_to_ctx(did);
            if ctx.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if bitb.is_null() || (*bitb).addr.is_null() || ofrms.is_null() || stat.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            ptr::write_bytes(stat, 0, 1);
            decode(ctx, &*bitb, &mut *ofrms, mid, &mut *stat)
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_config(did: oapvd_t, cfg: c_int, buf: *mut c_void, size: *mut c_int) -> c_int {
    ffi_api!(
        {
            let ctx = dec_id_to_ctx(did);
            if ctx.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if buf.is_null() || size.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            match cfg {
                OAPV_CFG_SET_USE_FRM_HASH | OAPV_CFG_SET_DISABLE_COMPANDING => {
                    if *size != core::mem::size_of::<c_int>() as c_int {
                        return OAPV_ERR_INVALID_ARGUMENT;
                    }
                    let v = (*(buf as *mut c_int) != 0) as c_int;
                    if cfg == OAPV_CFG_SET_USE_FRM_HASH {
                        (*ctx).use_frm_hash = v;
                    } else {
                        (*ctx).force_disable_companding = v;
                    }
                }
                _ => return OAPV_ERR_UNSUPPORTED,
            }
            OAPV_OK
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_info(au: *mut c_void, au_size: c_int, aui: *mut oapv_au_info_t) -> c_int {
    ffi_api!(
        {
            if au.is_null() || aui.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if au_size <= 4 {
                return OAPV_ERR_MALFORMED_BITSTREAM;
            }
            let au = au as *mut u8;
            let mut bs = oapv_bs_t::zeroed();
            bsr_init(&mut bs, au, au_size as u32, None);
            if bsr_read(&mut bs, 32) != SIGNATURE_APV1 {
                return OAPV_ERR_MALFORMED_BITSTREAM;
            }
            let mut cur_read_size: u32 = 4;
            let mut frm_count = 0usize;
            let mut ai = oapv_aui_t::default();
            let mut has_au_info = false;
            loop {
                let mut pbu_size: u32 = 0;
                let mut remain = (au_size as u32).wrapping_sub(cur_read_size);
                if remain < 8 {
                    return OAPV_ERR_MALFORMED_BITSTREAM;
                }
                bsr_init(&mut bs, au.add(cur_read_size as usize), remain, None);
                let ret = oapvd_vlc_pbu_size(&mut bs, &mut pbu_size);
                if OAPV_FAILED(ret) {
                    return ret;
                }
                remain -= 4;
                if !(pbu_size >= 4 && pbu_size <= remain) {
                    return OAPV_ERR_MALFORMED_BITSTREAM;
                }
                bsr_init(&mut bs, au.add(cur_read_size as usize), 4 + pbu_size, None);
                bsr_skip(&mut bs, 32);
                let mut pbuh = oapv_pbuh_t::default();
                if OAPV_FAILED(oapvd_vlc_pbu_header(&mut bs, &mut pbuh)) {
                    return OAPV_ERR_MALFORMED_BITSTREAM;
                }
                if pbuh.pbu_type == OAPV_PBU_TYPE_AU_INFO {
                    if has_au_info || frm_count != 0 {
                        return OAPV_ERR_MALFORMED_BITSTREAM;
                    }
                    let ret = oapvd_vlc_au_info(&mut bs, &mut ai);
                    if OAPV_FAILED(ret) {
                        return ret;
                    }
                    has_au_info = true;
                }
                if OAPV_PBU_TYPE_IS_FRAME(pbuh.pbu_type) {
                    if frm_count >= OAPV_MAX_NUM_FRAMES {
                        return OAPV_ERR_REACHED_MAX;
                    }
                    let mut fh = oapv_fh_t::default();
                    let ret = oapvd_vlc_frame_header(&mut bs, &mut fh, ptr::null_mut(), 0);
                    if OAPV_FAILED(ret) {
                        return ret;
                    }
                    // AU information is trusted only after the frame PBUs confirm every field of it
                    if has_au_info
                        && !(frm_count < ai.num_frames.max(0) as usize
                            && pbuh.pbu_type == ai.pbu_type[frm_count]
                            && pbuh.group_id == ai.group_id[frm_count]
                            && ai.frame_info[frm_count] == fh.fi)
                    {
                        return OAPV_ERR_MALFORMED_BITSTREAM;
                    }
                    fh_to_finfo(&fh, pbuh.pbu_type, pbuh.group_id, &mut (*aui).frm_info[frm_count]);
                    frm_count += 1;
                }
                (*aui).num_frms = frm_count as c_int;
                cur_read_size = cur_read_size.wrapping_add(pbu_size + 4);
                if cur_read_size >= au_size as u32 {
                    break;
                }
            }
            if has_au_info && ai.num_frames != frm_count as c_int {
                return OAPV_ERR_MALFORMED_BITSTREAM;
            }
            OAPV_OK
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_info_pbu(pbu: *mut c_void, pbu_size: c_int, pbu_info: *mut oapv_pbu_info_t) -> c_int {
    ffi_api!(
        {
            if pbu.is_null() || pbu_info.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if pbu_size < 4 {
                return OAPV_ERR_MALFORMED_BITSTREAM;
            }
            let mut bs = oapv_bs_t::zeroed();
            bsr_init(&mut bs, pbu as *mut u8, pbu_size as u32, None);
            (*pbu_info).pbu_type = bsr_read(&mut bs, 8) as c_int;
            (*pbu_info).group_id = bsr_read(&mut bs, 16) as c_int;
            OAPV_OK
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

unsafe fn read_frame_pbu_header(bs: &mut oapv_bs_t, pbuh: &mut oapv_pbuh_t) -> c_int {
    let ret = oapvd_vlc_pbu_header(bs, pbuh);
    if OAPV_FAILED(ret) {
        return ret;
    }
    if !OAPV_PBU_TYPE_IS_FRAME(pbuh.pbu_type) {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    OAPV_OK
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_info_frame(pbu: *mut c_void, pbu_size: c_int, frm_info: *mut oapv_frm_info_t) -> c_int {
    ffi_api!(
        {
            if pbu.is_null() || frm_info.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if pbu_size < OAPV_PBU_HEADER_BYTE + OAPV_FRAME_INFO_BYTE {
                return OAPV_ERR_MALFORMED_BITSTREAM;
            }
            let mut bs = oapv_bs_t::zeroed();
            let mut pbuh = oapv_pbuh_t::default();
            let mut fh = oapv_fh_t::default();
            bsr_init(&mut bs, pbu as *mut u8, pbu_size as u32, None);
            let ret = read_frame_pbu_header(&mut bs, &mut pbuh);
            if OAPV_FAILED(ret) {
                return ret;
            }
            let ret = oapvd_vlc_frame_header(&mut bs, &mut fh, ptr::null_mut(), 0);
            if OAPV_FAILED(ret) {
                return ret;
            }
            fh_to_finfo(&fh, pbuh.pbu_type, pbuh.group_id, frm_info);
            OAPV_OK
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_info_tile(pbu: *mut c_void, pbu_size: c_int, pos_tiles: *mut oapv_tile_pos_t, num_tiles: *mut c_int) -> c_int {
    ffi_api!(
        {
            if pbu.is_null() || num_tiles.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if !pos_tiles.is_null() && *num_tiles < 0 {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if pbu_size < OAPV_PBU_HEADER_BYTE + OAPV_FRAME_INFO_BYTE {
                return OAPV_ERR_MALFORMED_BITSTREAM;
            }
            let mut bs = oapv_bs_t::zeroed();
            let mut pbuh = oapv_pbuh_t::default();
            let mut fh = oapv_fh_t::default();
            bsr_init(&mut bs, pbu as *mut u8, pbu_size as u32, None);
            let ret = read_frame_pbu_header(&mut bs, &mut pbuh);
            if OAPV_FAILED(ret) {
                return ret;
            }
            // the tile sizes the frame header may carry are reported into the
            // caller's array, which must be cleared first since they are optional
            if !pos_tiles.is_null() {
                for i in 0..*num_tiles as usize {
                    (*pos_tiles.add(i)).offset = 0;
                    (*pos_tiles.add(i)).size = 0;
                }
            }
            let cap = if pos_tiles.is_null() { 0 } else { *num_tiles };
            let ret = oapvd_vlc_frame_header(&mut bs, &mut fh, pos_tiles, cap);
            if OAPV_FAILED(ret) {
                return ret;
            }
            let pic_w_mb = oapv_div_round_up(fh.fi.frame_width as c_int, OAPV_MB_W);
            let pic_h_mb = oapv_div_round_up(fh.fi.frame_height as c_int, OAPV_MB_H);
            let tile_cols = oapv_div_round_up(pic_w_mb, fh.tile_width_in_mbs);
            let tile_rows = oapv_div_round_up(pic_h_mb, fh.tile_height_in_mbs);
            let mut n: c_int = 0;
            let ret = oapv_validate_tile_topology(fh.fi.profile_idc, tile_cols, tile_rows, Some(&mut n));
            if OAPV_FAILED(ret) {
                return ret;
            }
            if pos_tiles.is_null() {
                *num_tiles = n;
                return OAPV_OK;
            }
            if *num_tiles < n {
                *num_tiles = n;
                return OAPV_ERR_REACHED_MAX;
            }
            let mut tpos = pos_tiles;
            for i in 0..tile_rows {
                for j in 0..tile_cols {
                    let p = &mut *tpos;
                    p.x_mb = fh.tile_width_in_mbs * j;
                    p.y_mb = fh.tile_height_in_mbs * i;
                    p.w_mb = if p.x_mb + fh.tile_width_in_mbs > pic_w_mb { pic_w_mb - p.x_mb } else { fh.tile_width_in_mbs };
                    p.h_mb = if p.y_mb + fh.tile_height_in_mbs > pic_h_mb { pic_h_mb - p.y_mb } else { fh.tile_height_in_mbs };
                    p.idx = i * tile_cols + j;
                    tpos = tpos.add(1);
                }
            }
            if fh.tile_size_present_in_fh_flag != 0 {
                // tile data follows the frame header; each tile unit is a 4-byte size
                // field plus the tile data of the size reported above
                let mut off: i64 = (bs.cur as usize).wrapping_sub(bs.beg as usize) as i64 - (bs.leftbits >> 3) as i64;
                for i in 0..n as usize {
                    let p = &mut *pos_tiles.add(i);
                    off += OAPV_TILE_SIZE_LEN as i64 + p.size as i64;
                    if off > pbu_size as i64 {
                        return OAPV_ERR_MALFORMED_BITSTREAM;
                    }
                    p.offset = (off - OAPV_TILE_SIZE_LEN as i64 - p.size as i64) as c_int;
                }
            }
            *num_tiles = n;
            OAPV_OK
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

unsafe fn check_pbu_bitb(bitb: &oapv_bitb_t) -> c_int {
    if bitb.ssize < 8 {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    if bitb.bsize > 0 && bitb.ssize > bitb.bsize {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    OAPV_OK
}

unsafe fn decode_frame(ctx: *mut oapvd_ctx_t, bitb: &oapv_bitb_t, imgb: *mut oapv_imgb_t, stat: &mut oapvd_stat_t) -> c_int {
    let ret = check_pbu_bitb(bitb);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let bs: *mut oapv_bs_t = &mut (*ctx).bs;
    bsr_init(bs, bitb.addr as *mut u8, bitb.ssize as u32, None);
    let mut pbuh = oapv_pbuh_t::default();
    let ret = read_frame_pbu_header(&mut *bs, &mut pbuh);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let fh_beg = bsr_sink(bs) as *mut u8;
    let ret = oapvd_vlc_frame_header(bs, &mut (*ctx).fh, (*ctx).pos_tiles, (*ctx).pos_tiles_cap);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let ret = dec_frame_body(ctx, imgb, fh_beg);
    if OAPV_FAILED(ret) {
        return ret;
    }
    fh_to_finfo(&(*ctx).fh, pbuh.pbu_type, pbuh.group_id, &mut stat.aui.frm_info[0]);
    stat.frm_size[0] = read_bytes(&*bs);
    stat.read = stat.frm_size[0];
    stat.aui.num_frms = 1;
    OAPV_OK
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_decode_frame(did: oapvd_t, bitb: *mut oapv_bitb_t, imgb: *mut oapv_imgb_t, stat: *mut oapvd_stat_t) -> c_int {
    ffi_api!(
        {
            let ctx = dec_id_to_ctx(did);
            if ctx.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if bitb.is_null() || (*bitb).addr.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if imgb.is_null() || stat.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            ptr::write_bytes(stat, 0, 1);
            decode_frame(ctx, &*bitb, imgb, &mut *stat)
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

unsafe fn decode_tiles(ctx: *mut oapvd_ctx_t, bitb: &oapv_bitb_t, num_tiles: c_int, tile_reqs: *mut oapv_tile_req_t) -> c_int {
    let ret = check_pbu_bitb(bitb);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let bs: *mut oapv_bs_t = &mut (*ctx).bs;
    bsr_init(bs, bitb.addr as *mut u8, bitb.ssize as u32, None);
    let mut pbuh = oapv_pbuh_t::default();
    let ret = read_frame_pbu_header(&mut *bs, &mut pbuh);
    if OAPV_FAILED(ret) {
        return ret;
    }
    // tile sizes in the frame header locate every tile without reading a byte
    // of any tile, so they are collected as the header is read whenever the
    // buffer a previous frame left behind is already large enough
    let fh_beg = bsr_sink(bs) as *mut u8;
    let ret = oapvd_vlc_frame_header(bs, &mut (*ctx).fh, (*ctx).pos_tiles, (*ctx).pos_tiles_cap);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let ret = dec_tiles_prepare(ctx, num_tiles, tile_reqs);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let ret = dec_fh_tile_sizes(ctx, fh_beg);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let pos_tiles = if (*ctx).fh.tile_size_present_in_fh_flag != 0 { (*ctx).pos_tiles } else { ptr::null_mut() };
    let ret = dec_derive_tile_offsets(ctx, pos_tiles);
    if OAPV_FAILED(ret) {
        return ret;
    }
    dec_run_tiles(ctx, dec_thread_tile_sel, num_tiles)
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_decode_tiles(did: oapvd_t, bitb: *mut oapv_bitb_t, num_tiles: c_int, tile_reqs: *mut oapv_tile_req_t) -> c_int {
    ffi_api!(
        {
            let ctx = dec_id_to_ctx(did);
            if ctx.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if bitb.is_null() || (*bitb).addr.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if !(num_tiles > 0 && !tile_reqs.is_null()) {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            decode_tiles(ctx, &*bitb, num_tiles, tile_reqs)
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_decode_auinfo(did: oapvd_t, bitb: *mut oapv_bitb_t, aui: *mut oapv_au_info_t) -> c_int {
    ffi_api!(
        {
            let ctx = dec_id_to_ctx(did);
            if ctx.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if bitb.is_null() || (*bitb).addr.is_null() || aui.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            let ret = check_pbu_bitb(&*bitb);
            if OAPV_FAILED(ret) {
                return ret;
            }
            let mut bs = oapv_bs_t::zeroed();
            bsr_init(&mut bs, (*bitb).addr as *mut u8, (*bitb).ssize as u32, None);
            let mut pbuh = oapv_pbuh_t::default();
            let ret = oapvd_vlc_pbu_header(&mut bs, &mut pbuh);
            if OAPV_FAILED(ret) {
                return ret;
            }
            if pbuh.pbu_type != OAPV_PBU_TYPE_AU_INFO {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            let mut ai = oapv_aui_t::default();
            let ret = oapvd_vlc_au_info(&mut bs, &mut ai);
            if OAPV_FAILED(ret) {
                return ret;
            }
            ptr::write_bytes(aui, 0, 1);
            (*aui).num_frms = ai.num_frames;
            for i in 0..ai.num_frames.clamp(0, OAPV_MAX_NUM_FRAMES as c_int) as usize {
                fi_to_finfo(&ai.frame_info[i], ai.pbu_type[i], ai.group_id[i], &mut (*aui).frm_info[i]);
            }
            OAPV_OK
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

#[no_mangle]
pub unsafe extern "C" fn oapvd_decode_metadata(did: oapvd_t, bitb: *mut oapv_bitb_t, mid: oapvm_t) -> c_int {
    ffi_api!(
        {
            let ctx = dec_id_to_ctx(did);
            if ctx.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if bitb.is_null() || (*bitb).addr.is_null() || mid.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            let ret = check_pbu_bitb(&*bitb);
            if OAPV_FAILED(ret) {
                return ret;
            }
            let mut bs = oapv_bs_t::zeroed();
            bsr_init(&mut bs, (*bitb).addr as *mut u8, (*bitb).ssize as u32, None);
            let mut pbuh = oapv_pbuh_t::default();
            let ret = oapvd_vlc_pbu_header(&mut bs, &mut pbuh);
            if OAPV_FAILED(ret) {
                return ret;
            }
            if pbuh.pbu_type != OAPV_PBU_TYPE_METADATA {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            let ret = oapvd_vlc_metadata(&mut bs, (*bitb).ssize as u32, mid, pbuh.group_id);
            if OAPV_FAILED(ret) {
                return ret;
            }
            OAPV_OK
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}
