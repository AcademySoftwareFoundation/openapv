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

use core::ffi::c_int;
use core::slice;

use crate::oapv_def::*;
use crate::oapv_tbl::{oapv_itrans_diff, oapv_tbl_scan, oapv_tbl_tm8};
use crate::oapv_util::*;
use crate::oapv_vlc::{oapve_vlc_get_level_cost, oapve_vlc_get_run_cost};

/*****************************************************************************
 * encoder
 *****************************************************************************/
pub static oapv_quant_scale: [c_int; 6] = [26214, 23302, 20560, 18396, 16384, 14769];

#[inline(always)]
fn tm(r: usize, c: usize) -> i32 {
    oapv_tbl_tm8[r][c] as i32
}

fn oapv_tx_part(src: &[s16], dst: &mut [s16], shift: c_int, line: usize) {
    let add = 1 << (shift - 1);
    for j in 0..line {
        let mut e = [0i32; 4];
        let mut o = [0i32; 4];
        for k in 0..4 {
            e[k] = src[j * 8 + k] as i32 + src[j * 8 + 7 - k] as i32;
            o[k] = src[j * 8 + k] as i32 - src[j * 8 + 7 - k] as i32;
        }
        let ee = [e[0] + e[3], e[1] + e[2]];
        let eo = [e[0] - e[3], e[1] - e[2]];

        dst[j] = ((tm(0, 0) * ee[0] + tm(0, 1) * ee[1] + add) >> shift) as s16;
        dst[4 * line + j] = ((tm(4, 0) * ee[0] + tm(4, 1) * ee[1] + add) >> shift) as s16;
        dst[2 * line + j] = ((tm(2, 0) * eo[0] + tm(2, 1) * eo[1] + add) >> shift) as s16;
        dst[6 * line + j] = ((tm(6, 0) * eo[0] + tm(6, 1) * eo[1] + add) >> shift) as s16;

        for r in [1usize, 3, 5, 7] {
            dst[r * line + j] =
                ((tm(r, 0) * o[0] + tm(r, 1) * o[1] + tm(r, 2) * o[2] + tm(r, 3) * o[3] + add) >> shift) as s16;
        }
    }
}

pub unsafe fn oapv_tx(src: *mut s16, shift1: c_int, shift2: c_int, line: c_int) {
    let line = line as usize;
    let src = slice::from_raw_parts_mut(src, line * 8);
    let mut dst = [0 as s16; OAPV_BLK_D];
    oapv_tx_part(src, &mut dst, shift1, line);
    oapv_tx_part(&dst, src, shift2, line);
}

#[inline]
fn get_transform_shift(log2_size: c_int, ty: c_int, bit_depth: c_int) -> c_int {
    if ty == 0 {
        log2_size - 1 + bit_depth - 8
    } else {
        log2_size + 6
    }
}

pub unsafe fn oapv_trans(ctx: *mut oapve_ctx_t, coef: *mut s16, log2_w: c_int, log2_h: c_int, bit_depth: c_int) {
    let shift1 = get_transform_shift(log2_w, 0, bit_depth);
    let shift2 = get_transform_shift(log2_h, 1, bit_depth);
    ((*ctx).fn_txb.unwrap())(coef, shift1, shift2, 1 << log2_h);
}

pub unsafe fn oapve_init_rdoq(core: *mut oapve_core_t, bit_depth: c_int, ch_type: c_int) {
    let core = &mut *core;
    let ch = ch_type as usize;
    for cnt in 0..OAPV_BLK_D {
        let q_value = core.q_mat[ch][cnt];
        let tr_shift = MAX_TX_DYNAMIC_RANGE - bit_depth - 3;
        let mut err_scale = c_pow(2.0, -tr_shift as f64);
        err_scale /= q_value as f64;
        core.err_scale_tbl[ch][cnt] = err_scale;
    }
}

pub unsafe fn oapve_rdoq(
    core: *mut oapve_core_t,
    src_coef: *mut s16,
    dst_coef: *mut s16,
    log2_cuw: c_int,
    log2_cuh: c_int,
    ch_type: c_int,
    bit_depth: c_int,
    lambda: f64,
) -> c_int {
    let core = &mut *core;
    let ch = ch_type as usize;
    let qp = core.qp[ch] as u8;
    let tr_shift: s32 = MAX_TX_DYNAMIC_RANGE - bit_depth - 3;
    let max_num_coef: u32 = 1 << (log2_cuw + log2_cuh);
    let scan = &oapv_tbl_scan;
    let q_bits: c_int = QUANT_SHIFT + tr_shift + (qp / 6) as c_int;
    let src_coef = slice::from_raw_parts(src_coef, max_num_coef as usize);
    let dst_coef = slice::from_raw_parts_mut(dst_coef, max_num_coef as usize);
    let mut nnz = 0;
    let mut sum_all: u32 = 0;
    let mut run: u32 = 0;
    let mut prev_run: s32 = 0;
    let mut k_ac = core.kparam_ac[ch];
    let mut tmp_coef = [0 as s16; OAPV_BLK_D];
    let mut tmp_level_double = [0 as s64; OAPV_BLK_D];
    let mut base_dist = 0.0f64;
    let mut base_prev_run_bit_cost = 0.0f64;

    for scan_pos in 0..max_num_coef as usize {
        let blk_pos = scan[scan_pos] as usize;
        let temp_level = (src_coef[blk_pos] as i32).abs() as s64 * core.q_mat[ch][blk_pos] as s64;
        let level_double = temp_level.min((0x7FFFFFFFi32 - ((1 << q_bits) - 1)) as s64) as s32;
        tmp_level_double[blk_pos] = level_double as s64;
        let max_abs_level =
            oapv_min((level_double + ((1 << q_bits) - 1)) >> q_bits, (1 << MAX_TX_DYNAMIC_RANGE) - 1) as u32;
        let err = level_double as f64 * core.err_scale_tbl[ch][blk_pos];
        base_dist += err * err;
        tmp_coef[blk_pos] = if src_coef[blk_pos] >= 0 { max_abs_level as s16 } else { (max_abs_level as s16).wrapping_neg() };
        sum_all = sum_all.wrapping_add(max_abs_level);
    }

    if sum_all == 0 {
        dst_coef.fill(0);
        return nnz;
    }

    let mut rice_level: s32 = core.kparam_dc[ch];
    let mut rice_run: s32;
    let mut best_bit_cost = oapve_vlc_get_run_cost(63, 0, lambda)
        + oapve_vlc_get_level_cost(core.prev_dc[ch].abs(), rice_level, lambda);
    let mut base_bit_cost = best_bit_cost;
    let mut best_dist = base_dist;
    let mut best_cost = best_dist + best_bit_cost;
    let mut prev_run_bit_cost;

    // DC
    {
        let blk_pos = 0usize;
        let org_level = tmp_coef[blk_pos] as s32;
        let mut best_level: s32 = 0;
        let max_level = if org_level > 0 { org_level } else { org_level + 1 };
        let min_level = if org_level > 0 { org_level - 1 } else { org_level };
        let err1 = tmp_level_double[blk_pos] as f64 * core.err_scale_tbl[ch][blk_pos];
        let uncoded_cost = err1 * err1;
        rice_level = core.kparam_dc[ch];

        let mut tmp_level = max_level;
        while tmp_level >= min_level {
            if tmp_level != 0 {
                let delta = (tmp_level_double[blk_pos] - ((tmp_level.abs() as s64) << q_bits)) as f64;
                let err = delta * core.err_scale_tbl[ch][blk_pos];
                let curr_dist = best_dist - uncoded_cost + err * err;
                let curr_run_bit_cost = oapve_vlc_get_run_cost(63, 0, lambda);
                let curr_bit_cost =
                    oapve_vlc_get_level_cost((tmp_level - core.prev_dc[ch]).abs(), rice_level, lambda) + curr_run_bit_cost;
                let curr_cost = curr_dist + curr_bit_cost;
                if curr_cost < best_cost {
                    best_level = tmp_level;
                    base_dist = curr_dist;
                    base_bit_cost = curr_bit_cost;
                    best_cost = curr_cost;
                    base_prev_run_bit_cost = curr_run_bit_cost;
                }
            }
            tmp_level -= 1;
        }
        dst_coef[blk_pos] = best_level as s16;
        best_dist = base_dist;
        best_bit_cost = base_bit_cost;
        prev_run_bit_cost = base_prev_run_bit_cost;
    }

    // RUN & AC
    for scan_pos in 1..max_num_coef {
        let blk_pos = scan[scan_pos as usize] as usize;
        let org_level = tmp_coef[blk_pos] as s32;
        let mut best_level: s32 = 0;
        let max_level = if org_level > 0 { org_level } else { org_level + 1 };
        let min_level = if org_level > 0 { org_level - 1 } else { org_level };
        let err1 = tmp_level_double[blk_pos] as f64 * core.err_scale_tbl[ch][blk_pos];
        let uncoded_cost = err1 * err1;

        rice_run = (prev_run / 4).min(2);
        rice_level = k_ac;

        let mut tmp_level = max_level;
        while tmp_level >= min_level {
            if tmp_level != 0 {
                let delta = (tmp_level_double[blk_pos] - ((tmp_level.abs() as s64) << q_bits)) as f64;
                let err = delta * core.err_scale_tbl[ch][blk_pos];
                let curr_dist = best_dist - uncoded_cost + err * err;
                let rice_run_last = ((run / 4) as c_int).min(2);
                let curr_run_bit_cost = if blk_pos == 63 {
                    0.0
                } else {
                    oapve_vlc_get_run_cost((63 - scan_pos) as c_int, rice_run_last, lambda)
                };
                let curr_bit_cost = best_bit_cost - prev_run_bit_cost
                    + oapve_vlc_get_run_cost(run as c_int, rice_run, lambda)
                    + oapve_vlc_get_level_cost(tmp_level.abs() - 1, rice_level, lambda)
                    + curr_run_bit_cost;
                let curr_cost = curr_dist + curr_bit_cost;
                if curr_cost < best_cost {
                    best_level = tmp_level;
                    base_dist = curr_dist;
                    base_bit_cost = curr_bit_cost;
                    best_cost = curr_cost;
                    base_prev_run_bit_cost = curr_run_bit_cost;
                }
            }
            tmp_level -= 1;
        }
        dst_coef[blk_pos] = best_level as s16;
        best_dist = base_dist;
        best_bit_cost = base_bit_cost;
        prev_run_bit_cost = base_prev_run_bit_cost;

        if dst_coef[blk_pos] != 0 {
            prev_run = run as s32;
            k_ac = kparam_ac_of((dst_coef[blk_pos] as i32).abs());
            run = 0;
            nnz += 1;
        } else {
            run += 1;
        }
    }
    nnz
}

pub unsafe fn oapv_quant(
    coef: *mut s16,
    qp: u8,
    q_mat: *mut c_int,
    log2_w: c_int,
    log2_h: c_int,
    bit_depth: c_int,
    deadzone_offset: c_int,
) -> c_int {
    let log2_size = (log2_w + log2_h) >> 1;
    let tr_shift = MAX_TX_DYNAMIC_RANGE - bit_depth - log2_size;
    let shift = QUANT_SHIFT + tr_shift + (qp / 6) as c_int;
    let offset: s32 = deadzone_offset << (shift - 9);
    let pixels = 1usize << (log2_w + log2_h);
    let coef = slice::from_raw_parts_mut(coef, pixels);
    let q_mat = slice::from_raw_parts(q_mat, pixels);

    for i in 0..pixels {
        let sign = coef[i] < 0;
        let mut lev: s64 = (coef[i] as i32).abs() as s64 * q_mat[i] as s64;
        lev = (lev + offset as s64) >> shift;
        if sign {
            lev = -lev;
        }
        coef[i] = lev.clamp(-32768, 32767) as s16;
    }
    OAPV_OK
}

/*****************************************************************************
 * decoder
 *****************************************************************************/
pub const ITX_SHIFT1: c_int = 7;
#[inline(always)]
pub const fn ITX_SHIFT2(bit_depth: c_int) -> c_int {
    12 - (bit_depth - 8)
}

#[inline(always)]
fn itx_line<T: Copy + Into<i32>>(src: &[T], line: usize, j: usize) -> ([i32; 4], [i32; 4]) {
    let s = |r: usize| -> i32 { src[r * line + j].into() };
    let mut o = [0i32; 4];
    for (k, ok) in o.iter_mut().enumerate() {
        *ok = tm(1, k) * s(1) + tm(3, k) * s(3) + tm(5, k) * s(5) + tm(7, k) * s(7);
    }
    let eo = [tm(2, 0) * s(2) + tm(6, 0) * s(6), tm(2, 1) * s(2) + tm(6, 1) * s(6)];
    let ee = [tm(0, 0) * s(0) + tm(4, 0) * s(4), tm(0, 1) * s(0) + tm(4, 1) * s(4)];
    let e = [ee[0] + eo[0], ee[1] + eo[1], ee[1] - eo[1], ee[0] - eo[0]];
    (e, o)
}

pub unsafe fn oapv_itx_get_wo_sft(src: *mut s32, dst: *mut s16, dst32: *mut s32, shift: c_int, line: c_int) {
    let line = line as usize;
    let src = slice::from_raw_parts(src, line * 8);
    let dst = slice::from_raw_parts_mut(dst, line * 8);
    let dst32 = slice::from_raw_parts_mut(dst32, line * 8);
    let add = 1 << (shift - 1);
    for j in 0..line {
        let (e, o) = itx_line(src, line, j);
        for k in 0..4 {
            dst32[j * 8 + k] = e[k] + o[k];
            dst32[j * 8 + k + 4] = e[3 - k] - o[3 - k];
            dst[j * 8 + k] = oapv_clip3(-32768, 32767, (dst32[j * 8 + k] + add) >> shift) as s16;
            dst[j * 8 + k + 4] = oapv_clip3(-32768, 32767, (dst32[j * 8 + k + 4] + add) >> shift) as s16;
        }
    }
}

pub unsafe fn oapv_itx_part(src: *mut s16, dst: *mut s32, shift: c_int, line: c_int) {
    let line = line as usize;
    let src = slice::from_raw_parts(src, line * 8);
    let dst = slice::from_raw_parts_mut(dst, line * 8);
    let add = 1 << (shift - 1);
    for j in 0..line {
        let (e, o) = itx_line(src, line, j);
        for k in 0..4 {
            dst[j * 8 + k] = (e[k] + o[k] + add) >> shift;
            dst[j * 8 + k + 4] = (e[3 - k] - o[3 - k] + add) >> shift;
        }
    }
}

pub unsafe fn oapv_itx(src: *mut s16, shift1: c_int, shift2: c_int, line: c_int) {
    let line = line as usize;
    let src = slice::from_raw_parts_mut(src, line * 8);
    // t32 needs 18 bits (-122624 to 122620) in all profiles
    let mut t32 = [0 as s32; OAPV_BLK_D];
    let add1 = 1 << (shift1 - 1);
    let add2 = 1 << (shift2 - 1);
    for j in 0..line {
        let (e, o) = itx_line(src, line, j);
        for k in 0..4 {
            t32[j * 8 + k] = (e[k] + o[k] + add1) >> shift1;
            t32[j * 8 + k + 4] = (e[3 - k] - o[3 - k] + add1) >> shift1;
        }
    }
    for j in 0..line {
        let (e, o) = itx_line(&t32, line, j);
        for k in 0..4 {
            src[j * 8 + k] = oapv_clip3(-32768, 32767, (e[k] + o[k] + add2) >> shift2) as s16;
            src[j * 8 + k + 4] = oapv_clip3(-32768, 32767, (e[3 - k] - o[3 - k] + add2) >> shift2) as s16;
        }
    }
}

pub unsafe fn oapv_dquant(coef: *mut s16, dq_mat: *mut s16, log2_w: c_int, log2_h: c_int, shift: s8) {
    let pixels = 1usize << (log2_w + log2_h);
    let coef = slice::from_raw_parts_mut(coef, pixels);
    let dq_mat = slice::from_raw_parts(dq_mat, pixels);
    if shift > 0 {
        let offset: s32 = 1 << (shift - 1);
        for i in 0..pixels {
            let lev = (coef[i] as i32 * dq_mat[i] as i32 + offset) >> shift;
            coef[i] = oapv_clip3(-32768, 32767, lev) as s16;
        }
    } else {
        // -shift is at most 2 for a valid qp; the product is clipped first, as
        // the result is clipped to 16 bits anyway
        for i in 0..pixels {
            let lev = oapv_clip3(-32768, 32767, coef[i] as i32 * dq_mat[i] as i32);
            coef[i] = oapv_clip3(-32768, 32767, lev * (1 << (-(shift as i32)))) as s16;
        }
    }
}

pub unsafe fn oapv_adjust_itrans(src: *mut c_int, dst: *mut c_int, itrans_diff_idx: c_int, diff_step: c_int, shift: c_int) {
    let offset = 1 << (shift - 1);
    // diff_step is used as a 16-bit value (see AVX madd)
    let diff_step = oapv_clip3(-32768, 32767, diff_step);
    let diff = &oapv_itrans_diff[itrans_diff_idx as usize];
    let src = slice::from_raw_parts(src, OAPV_BLK_D);
    let dst = slice::from_raw_parts_mut(dst, OAPV_BLK_D);
    const PERM: [usize; 16] = [0, 1, 2, 3, 8, 9, 10, 11, 4, 5, 6, 7, 12, 13, 14, 15];
    for k in 0..4 {
        let b = k * 16;
        for i in 0..16 {
            dst[b + i] = src[b + i] + ((diff[b + PERM[i]] as i32 * diff_step + offset) >> shift);
        }
    }
}
