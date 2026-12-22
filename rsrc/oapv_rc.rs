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

use core::ffi::{c_int, c_void};

use crate::oapv_def::*;
use crate::oapv_tpool::*;
use crate::oapv_util::*;

pub const OAPV_RC_ALPHA: f64 = 6.7542;
pub const OAPV_RC_BETA: f64 = 1.2517;
pub const OAPV_RC_QP_OFFSET: c_int = 12;

// oapv_clip3() on doubles, including how it passes NaN through
#[inline(always)]
pub fn oapv_clip3_f64(min: f64, max: f64, val: f64) -> f64 {
    let m = if max < val { max } else { val };
    if min > m {
        min
    } else {
        m
    }
}

pub unsafe fn oapve_rc_get_tile_cost(ctx: *mut oapve_ctx_t, core: *mut oapve_core_t, tile: *mut oapve_tile_t) -> c_int {
    let ctx = &mut *ctx;
    let core = &mut *core;
    let tile = &mut *tile;
    let imgb_i = &*ctx.imgb_i;
    let mut sum: s64 = 0;
    tile.rc.number_pixel = 0;
    let fn_had8x8 = ctx.fn_had8x8.unwrap();

    for c in Y_C..ctx.num_c as usize {
        let step_w = 8 << ctx.c_sft[c][0];
        let step_h = 8 << ctx.c_sft[c][1];
        let (org, org_s) = if OAPV_CS_GET_FORMAT(imgb_i.cs) == OAPV_CF_PLANAR2 {
            let tc = if c > 0 { 1 } else { 0 };
            ((imgb_i.a[tc] as *mut s16).add(if c > 1 { 1 } else { 0 }), imgb_i.s[tc])
        } else {
            (imgb_i.a[c] as *mut s16, imgb_i.s[c])
        };
        let fn_from = ctx.fn_blk_from_pic[c].unwrap();

        let mut y = 0;
        while y < tile.h {
            let mut x = 0;
            while x < tile.w {
                let tx = (tile.x + x) >> ctx.c_sft[c][0];
                let ty = (tile.y + y) >> ctx.c_sft[c][1];
                let pic = ((org as *mut u8).offset(ty as isize * org_s as isize) as *mut s16).offset(tx as isize);
                fn_from(
                    OAPV_BLK_W,
                    OAPV_BLK_H,
                    pic as *mut c_void,
                    tx,
                    org_s,
                    core.coef.0.as_mut_ptr() as *mut c_void,
                    OAPV_BLK_W << 1,
                    ctx.bit_depth,
                    0,
                );
                sum += fn_had8x8(core.coef.0.as_mut_ptr(), 8) as s64;
                tile.rc.number_pixel += 64;
                x += step_w;
            }
            y += step_h;
        }
    }
    tile.rc.cost = sum as f64;
    OAPV_OK
}

unsafe fn get_tile_cost_thread(arg: *mut c_void) -> c_int {
    let core = arg as *mut oapve_core_t;
    let ctx = (*core).ctx;
    let tile = (*ctx).tile;
    let mut ret = OAPV_OK;

    loop {
        oapv_tpool_enter_cs((*ctx).sync_obj);
        let tidx = (*ctx).tile_idx;
        if (*ctx).tile_idx < (*ctx).num_tiles {
            (*tile.offset(tidx as isize)).stat = ENC_TILE_STAT_ON_ENCODING;
            (*ctx).tile_idx += 1;
        }
        oapv_tpool_leave_cs((*ctx).sync_obj);
        if tidx == (*ctx).num_tiles {
            break;
        }
        ret = oapve_rc_get_tile_cost(ctx, core, tile.offset(tidx as isize));
        if OAPV_FAILED(ret) {
            break;
        }
        oapv_tpool_enter_cs((*ctx).sync_obj);
        (*tile.offset(tidx as isize)).stat = ENC_TILE_STAT_ENCODED;
        oapv_tpool_leave_cs((*ctx).sync_obj);
    }
    ret
}

pub unsafe fn oapve_rc_get_tile_cost_thread(ctx: *mut oapve_ctx_t, sum: &mut u64) -> c_int {
    let c = &mut *ctx;
    for i in 0..c.num_tiles as isize {
        (*c.tile.offset(i)).stat = ENC_TILE_STAT_NOT_ENCODED;
    }
    let tpool = c.tpool;
    let parallel_task = if c.threads > c.num_tiles { c.num_tiles } else { c.threads };

    c.tile_idx = 0;
    let mut tidx = 0usize;
    while (tidx as c_int) < parallel_task - 1 {
        oapv_tpool_run(tpool, c.thread_id[tidx], get_tile_cost_thread, c.core[tidx] as *mut c_void);
        tidx += 1;
    }
    let mut ret = crate::oapv::run_inline(get_tile_cost_thread, c.core[tidx] as *mut c_void);
    // always join spawned workers before handling any error
    for t in 0..(parallel_task - 1).max(0) as usize {
        let mut thread_ret = OAPV_OK;
        if oapv_tpool_join(tpool, c.thread_id[t], &mut thread_ret) != TPOOL_SUCCESS {
            ret = OAPV_ERR_FAILED_SYSCALL;
        } else if OAPV_FAILED(thread_ret) {
            ret = thread_ret;
        }
    }
    if OAPV_FAILED(ret) {
        return ret;
    }

    *sum = 0;
    for i in 0..c.num_tiles as isize {
        let t = &mut *c.tile.offset(i);
        *sum = (*sum as f64 + t.rc.cost) as u64;
        t.stat = ENC_TILE_STAT_NOT_ENCODED;
    }
    ret
}

fn rc_calculate_lambda(alpha: f64, beta: f64, cost_pixel: f64, bits_pixel: f64) -> f64 {
    (alpha / 256.0) * c_pow(cost_pixel / bits_pixel, beta)
}

fn rc_num_pixel(ctx: &oapve_ctx_t) -> c_int {
    let mut num_pixel = ctx.w.wrapping_mul(ctx.h);
    for c in 1..ctx.num_c as usize {
        num_pixel = num_pixel.wrapping_add(ctx.w.wrapping_mul(ctx.h) >> (ctx.c_sft[c][0] + ctx.c_sft[c][1]));
    }
    num_pixel
}

pub unsafe fn oapve_rc_estimate_pic_lambda(ctx: *mut oapve_ctx_t, cost: f64) -> f64 {
    let ctx = &*ctx;
    let param = &*ctx.param;
    let num_pixel = rc_num_pixel(ctx);
    let alpha = ctx.rc_param.alpha;
    let beta = ctx.rc_param.beta;
    let bpp = (param.bitrate as f64 * 1000.0)
        / (num_pixel as f64 * (param.fps_num as f64 / param.fps_den as f64));

    let mut est_lambda = rc_calculate_lambda(alpha, beta, c_pow(cost / num_pixel as f64, OAPV_RC_BETA), bpp);
    est_lambda = oapv_clip3_f64(0.1, 10000.0, est_lambda);
    let lambda_prec = 1000000;
    c_f64_to_i64(est_lambda * lambda_prec as f64 + 0.5) as f64 / lambda_prec as f64
}

pub unsafe fn oapve_rc_estimate_pic_qp(ctx: *mut oapve_ctx_t, lambda: f64) -> c_int {
    let qp = c_f64_to_i32(4.2005 * lambda.ln() + 13.7122 + 0.5).wrapping_add(OAPV_RC_QP_OFFSET);
    oapv_clip3(MIN_QUANT, MAX_QUANT((*ctx).bit_depth), qp)
}

pub unsafe fn oapve_rc_get_qp(ctx: *mut oapve_ctx_t, tile: *mut oapve_tile_t, frame_qp: c_int, qp: &mut c_int) {
    let ctx = &*ctx;
    let tile = &*tile;
    let alpha = ctx.rc_param.alpha;
    let beta = ctx.rc_param.beta;

    let mut cost_pixel = tile.rc.cost / tile.rc.number_pixel as f64;
    cost_pixel = c_pow(cost_pixel, OAPV_RC_BETA);
    let bit_pixel = tile.rc.target_bits as f64 / tile.rc.number_pixel as f64;
    let mut est_lambda = rc_calculate_lambda(alpha, beta, cost_pixel, bit_pixel);

    let min_qp = frame_qp - 2 - OAPV_RC_QP_OFFSET;
    let max_qp = frame_qp + 2 - OAPV_RC_QP_OFFSET;
    let max_lambda = ((max_qp as f64 + 0.49 - 13.7122) / 4.2005).exp();
    let min_lambda = ((min_qp as f64 - 0.49 - 13.7122) / 4.2005).exp();
    let lambda_prec = 1000000;

    if !est_lambda.is_finite() {
        est_lambda = min_lambda;
    }
    est_lambda = oapv_clip3_f64(min_lambda, max_lambda, est_lambda);
    est_lambda = c_f64_to_i64(est_lambda * lambda_prec as f64 + 0.5) as f64 / lambda_prec as f64;
    *qp = c_f64_to_i32(4.2005 * est_lambda.ln() + 13.7122 + 0.5);
    *qp = oapv_clip3(min_qp, max_qp, *qp);
    *qp += OAPV_RC_QP_OFFSET;
    *qp = oapv_clip3(MIN_QUANT, MAX_QUANT(ctx.bit_depth), *qp);
}

pub unsafe fn oapve_rc_update_after_pic(ctx: *mut oapve_ctx_t, cost: f64) {
    let ctx = &mut *ctx;
    if cost > 0.0 {
        let param = &*ctx.param;
        let num_pixel = rc_num_pixel(ctx);
        // total_bits can exceed INT_MAX for large frames at high quality
        let mut total_bits: u64 = 0;
        for i in 0..ctx.num_tiles as isize {
            total_bits = total_bits.wrapping_add((*ctx.tile.offset(i)).tile_size as u64 * 8);
        }
        let ln_bpp = c_pow(cost / num_pixel as f64, OAPV_RC_BETA).ln();
        let mut diff_lambda = ctx.rc_param.beta
            * ((total_bits as f64).ln()
                - (param.bitrate as f64 * 1000.0 / (param.fps_num as f64 / param.fps_den as f64)).ln());

        diff_lambda = oapv_clip3_f64(-0.125, 0.125, 0.25 * diff_lambda);
        let mut alpha_new = ctx.rc_param.alpha * diff_lambda.exp();
        let mut beta_new = ctx.rc_param.beta + diff_lambda / ln_bpp;
        alpha_new = oapv_clip3_f64(0.05, 500.0, alpha_new);
        beta_new = oapv_clip3_f64(0.1, 3.0, beta_new);
        // discard non-finite results so they don't corrupt the RC state
        if alpha_new.is_finite() && beta_new.is_finite() {
            ctx.rc_param.alpha = alpha_new;
            ctx.rc_param.beta = beta_new;
        }
    }
    ctx.rc_param.is_updated = 1;
}
