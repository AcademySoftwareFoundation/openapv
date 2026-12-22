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

use core::arch::aarch64::*;
use core::ffi::c_int;

use crate::oapv_def::*;
use crate::oapv_tbl::oapv_itrans_diff;
use crate::oapv_tq::oapv_itx;
use crate::oapv_util::oapv_clip3;

/*****************************************************************************
 * forward transform
 *****************************************************************************/
static OAPV_COEFF: [[s32; 4]; 8] = [
    [64, 64, 64, 64],
    [89, 75, 50, 18],
    [84, 35, 84, 35],
    [75, -18, -89, -50],
    [64, -64, 64, -64],
    [50, -89, 18, 75],
    [35, -84, 35, -84],
    [18, -50, 75, -89],
];

#[inline(always)]
unsafe fn multiply_s32(p1: int32x4_t, p2: int32x4_t, coeff: int32x4_t) -> int32x4_t {
    let low = vmulq_s32(p1, coeff);
    let high = vmulq_s32(p2, coeff);
    vcombine_s32(
        vpadd_s32(vget_low_s32(low), vget_high_s32(low)),
        vpadd_s32(vget_low_s32(high), vget_high_s32(high)),
    )
}

// even and odd parts of two rows of 8
#[inline(always)]
unsafe fn eo_rows(src: *const s16) -> (int32x4_t, int32x4_t, int32x4_t, int32x4_t) {
    let a1 = vld1_s16(src);
    let a2 = vrev64_s16(vld1_s16(src.add(4)));
    let b1 = vld1_s16(src.add(8));
    let b2 = vrev64_s16(vld1_s16(src.add(12)));
    (vaddl_s16(a1, a2), vsubl_s16(a1, a2), vaddl_s16(b1, b2), vsubl_s16(b1, b2))
}

#[inline(always)]
unsafe fn ee_eo(e1: int32x4_t, e2: int32x4_t) -> (int32x4_t, int32x4_t) {
    let tmp1 = vcombine_s32(vget_low_s32(e1), vget_low_s32(e2));
    let tmp2 = vrev64q_s32(vcombine_s32(vget_high_s32(e1), vget_high_s32(e2)));
    (vaddq_s32(tmp1, tmp2), vsubq_s32(tmp1, tmp2))
}

unsafe fn tx_pb8b_part_neon(src: *const s16, dst: *mut s16, shift: c_int, line: c_int) {
    let add = vdupq_n_s32(1i32.wrapping_shl((shift - 1) as u32));
    let sh = vdupq_n_s32(-shift);
    let c: [int32x4_t; 8] = core::array::from_fn(|k| vld1q_s32(OAPV_COEFF[k].as_ptr()));
    let rs = |v: int32x4_t| vshlq_s32(vaddq_s32(v, add), sh);
    let line = line as usize;
    let mut s = src;
    for i in (0..8usize).step_by(4) {
        let (e1, o1, e2, o2) = eo_rows(s);
        s = s.add(16);
        let (ee_part1, eo_part1) = ee_eo(e1, e2);
        let res1 = rs(vpaddq_s32(multiply_s32(o1, o2, c[1]), multiply_s32(o1, o2, c[3])));
        let res2 = rs(vpaddq_s32(multiply_s32(o1, o2, c[5]), multiply_s32(o1, o2, c[7])));

        let (e1, o1, e2, o2) = eo_rows(s);
        s = s.add(16);
        let res3 = rs(vpaddq_s32(multiply_s32(o1, o2, c[1]), multiply_s32(o1, o2, c[3])));
        let res4 = rs(vpaddq_s32(multiply_s32(o1, o2, c[5]), multiply_s32(o1, o2, c[7])));

        let st = |r: usize, v: int32x4_t| vst1_s16(dst.add(r * line + i), vmovn_s32(v));
        st(1, vcombine_s32(vget_low_s32(res1), vget_low_s32(res3)));
        st(3, vcombine_s32(vget_high_s32(res1), vget_high_s32(res3)));
        st(5, vcombine_s32(vget_low_s32(res2), vget_low_s32(res4)));
        st(7, vcombine_s32(vget_high_s32(res2), vget_high_s32(res4)));

        let (ee_part2, eo_part2) = ee_eo(e1, e2);
        st(0, rs(multiply_s32(ee_part1, ee_part2, c[0])));
        st(2, rs(multiply_s32(eo_part1, eo_part2, c[2])));
        st(4, rs(multiply_s32(ee_part1, ee_part2, c[4])));
        st(6, rs(multiply_s32(eo_part1, eo_part2, c[6])));
    }
}

pub unsafe fn oapv_tx_neon(src: *mut s16, shift1: c_int, shift2: c_int, line: c_int) {
    let mut dst = [0 as s16; OAPV_BLK_D];
    tx_pb8b_part_neon(src, dst.as_mut_ptr(), shift1, line);
    tx_pb8b_part_neon(dst.as_ptr(), src, shift2, line);
}

/*****************************************************************************
 * inverse transform
 *****************************************************************************/
const C0: i16 = 89;
const C1: i16 = 75;
const C2: i16 = 50;
const C3: i16 = 18;
const C5: i16 = 84;
const C6: i16 = 35;
const C4_LOG2: i32 = 6;

// one butterfly pass over 16 half rows; x[r] and x[r + 8] are the low and high
// halves of input row r, and the result is (E + O, E - O) before rounding
#[inline(always)]
unsafe fn itx_butterfly(x: &[int16x4_t; 16]) -> [int32x4_t; 16] {
    let m = |a: int16x4_t, k: i16| vmull_n_s16(a, k);
    let odd = |a: int16x4_t, b: int16x4_t, c: int16x4_t, d: int16x4_t| {
        let t1 = vaddq_s32(m(a, C0), m(b, C1));
        let t2 = vsubq_s32(m(a, C1), m(b, C3));
        let t3 = vsubq_s32(m(a, C2), m(b, C0));
        let t4 = vsubq_s32(m(a, C3), m(b, C2));
        let t5 = vaddq_s32(m(c, C2), m(d, C3));
        let t6 = vnegq_s32(vaddq_s32(m(c, C0), m(d, C2)));
        let t7 = vaddq_s32(m(c, C3), m(d, C1));
        let t8 = vsubq_s32(m(c, C1), m(d, C0));
        [vaddq_s32(t1, t5), vaddq_s32(t2, t6), vaddq_s32(t3, t7), vaddq_s32(t4, t8)]
    };
    let even = |e0: int16x4_t, e4: int16x4_t, e2: int16x4_t, e6: int16x4_t| {
        let eo0 = vaddq_s32(m(e2, C5), m(e6, C6));
        let eo1 = vsubq_s32(m(e2, C6), m(e6, C5));
        let a = vshll_n_s16::<C4_LOG2>(e0);
        let b = vshll_n_s16::<C4_LOG2>(e4);
        let ee0 = vaddq_s32(a, b);
        let ee1 = vsubq_s32(a, b);
        [vaddq_s32(ee0, eo0), vaddq_s32(ee1, eo1), vsubq_s32(ee1, eo1), vsubq_s32(ee0, eo0)]
    };
    let o_lo = odd(x[1], x[3], x[5], x[7]);
    let o_hi = odd(x[9], x[11], x[13], x[15]);
    let e_lo = even(x[0], x[4], x[2], x[6]);
    let e_hi = even(x[8], x[12], x[10], x[14]);
    let mut r = [vdupq_n_s32(0); 16];
    for k in 0..4 {
        r[k] = vaddq_s32(e_lo[k], o_lo[k]);
        r[k + 4] = vsubq_s32(e_lo[k], o_lo[k]);
        r[k + 8] = vaddq_s32(e_hi[k], o_hi[k]);
        r[k + 12] = vsubq_s32(e_hi[k], o_hi[k]);
    }
    r
}

#[inline(always)]
unsafe fn load_rows(src: *const s16, line: c_int) -> [int16x4_t; 16] {
    let mut x = [vdup_n_s16(0); 16];
    for r in 0..8 {
        let v = vld1q_s16(src.offset(r as isize * line as isize));
        x[r] = vget_low_s16(v);
        x[r + 8] = vget_high_s16(v);
    }
    x
}

#[inline(always)]
unsafe fn round_shift(r: &mut [int32x4_t; 16], shift: c_int) {
    let add = vdupq_n_s32(1i32.wrapping_shl((shift - 1) as u32));
    let sh = vdupq_n_s32(-shift);
    for v in r.iter_mut() {
        *v = vshlq_s32(vaddq_s32(*v, add), sh);
    }
}

#[inline(always)]
unsafe fn transpose16(d: [int16x4_t; 16]) -> [int16x4_t; 16] {
    let z32 = |a: int16x4_t, b: int16x4_t| {
        let (a, b) = (vreinterpret_s32_s16(a), vreinterpret_s32_s16(b));
        (vreinterpret_s16_s32(vzip1_s32(a, b)), vreinterpret_s16_s32(vzip2_s32(a, b)))
    };
    let mut o = [vdup_n_s16(0); 16];
    for b in [0usize, 8] {
        let t0 = vzip1_s16(d[b], d[b + 1]);
        let t1 = vzip1_s16(d[b + 2], d[b + 3]);
        let t2 = vzip2_s16(d[b], d[b + 1]);
        let t3 = vzip2_s16(d[b + 2], d[b + 3]);
        (o[b], o[b + 1]) = z32(t0, t1);
        (o[b + 2], o[b + 3]) = z32(t2, t3);
        let t8 = vzip1_s16(d[b + 5], d[b + 4]);
        let t9 = vzip1_s16(d[b + 7], d[b + 6]);
        let t10 = vzip2_s16(d[b + 5], d[b + 4]);
        let t11 = vzip2_s16(d[b + 7], d[b + 6]);
        (o[b + 4], o[b + 5]) = z32(t9, t8);
        (o[b + 6], o[b + 7]) = z32(t11, t10);
    }
    o
}

pub unsafe fn oapv_itx_neon(src: *mut s16, shift1: c_int, shift2: c_int, line: c_int) {
    let mut r = itx_butterfly(&load_rows(src, line));
    round_shift(&mut r, shift1);
    // the first stage needs 18 bits in the spec: the C path decodes the rare
    // blocks that do not fit in 16 bits
    let mut mx = r[0];
    let mut mn = r[0];
    for v in &r[1..] {
        mx = vmaxq_s32(mx, *v);
        mn = vminq_s32(mn, *v);
    }
    if vmaxvq_s32(mx) > 32767 || vminvq_s32(mn) < -32768 {
        oapv_itx(src, shift1, shift2, line);
        return;
    }
    let d = transpose16(core::array::from_fn(|k| vmovn_s32(r[k])));

    // second pass: row r of the transposed block is d[r] (low) and d[r + 4]
    // or d[r - 4] (high), in the order the butterfly expects
    let x = [d[0], d[1], d[2], d[3], d[8], d[9], d[10], d[11], d[4], d[5], d[6], d[7], d[12], d[13], d[14], d[15]];
    let mut r = itx_butterfly(&x);
    round_shift(&mut r, shift2);
    let v = transpose16(core::array::from_fn(|k| vqmovn_s32(r[k])));
    for k in 0..4 {
        vst1q_s16(src.add(k * 8), vcombine_s16(v[k], v[k + 4]));
        vst1q_s16(src.add(32 + k * 8), vcombine_s16(v[k + 8], v[k + 12]));
    }
}

#[inline(always)]
unsafe fn itx_store_4x4_32b(dst: *mut s32, a: int32x4_t, b: int32x4_t, c: int32x4_t, d: int32x4_t) {
    let ab0 = vreinterpretq_s64_s32(vtrn1q_s32(a, b));
    let ab1 = vreinterpretq_s64_s32(vtrn2q_s32(a, b));
    let cd0 = vreinterpretq_s64_s32(vtrn1q_s32(c, d));
    let cd1 = vreinterpretq_s64_s32(vtrn2q_s32(c, d));
    vst1q_s32(dst, vreinterpretq_s32_s64(vtrn1q_s64(ab0, cd0)));
    vst1q_s32(dst.add(8), vreinterpretq_s32_s64(vtrn1q_s64(ab1, cd1)));
    vst1q_s32(dst.add(16), vreinterpretq_s32_s64(vtrn2q_s64(ab0, cd0)));
    vst1q_s32(dst.add(24), vreinterpretq_s32_s64(vtrn2q_s64(ab1, cd1)));
}

pub unsafe fn oapv_itx_part_neon(src: *mut s16, dst: *mut s32, shift: c_int, line: c_int) {
    let mut r = itx_butterfly(&load_rows(src, line));
    round_shift(&mut r, shift);
    // store in the row layout of the C version (dst[j * 8 + k])
    itx_store_4x4_32b(dst, r[0], r[1], r[2], r[3]);
    itx_store_4x4_32b(dst.add(4), r[7], r[6], r[5], r[4]);
    itx_store_4x4_32b(dst.add(32), r[8], r[9], r[10], r[11]);
    itx_store_4x4_32b(dst.add(36), r[15], r[14], r[13], r[12]);
}

/*****************************************************************************
 * quantization
 *****************************************************************************/
pub unsafe fn oapv_quant_neon(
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
    let offset = (deadzone_offset as s64).wrapping_shl((shift - 9) as u32);
    let pixels = 1usize << (log2_w + log2_h);
    let offset_vector = vdupq_n_s64(offset);
    let shift_vector = vdupq_n_s64(-(shift as s64));
    for i in (0..pixels).step_by(8) {
        let coef_row = vld1q_s16(coef.add(i));
        let sign_mask = vreinterpretq_s16_u16(vcltq_s16(coef_row, vdupq_n_s16(0)));
        let coef_row_abs = vabsq_s16(coef_row);
        // the sign is applied before the final saturating narrow so negative
        // levels clip to -32768 like the C version
        let sign_low = vreinterpretq_u32_s32(vmovl_s16(vget_low_s16(sign_mask)));
        let sign_high = vreinterpretq_u32_s32(vmovl_high_s16(sign_mask));
        let c_low = vmovl_s16(vget_low_s16(coef_row_abs));
        let c_high = vmovl_high_s16(coef_row_abs);
        let q_low = vld1q_s32(q_mat.add(i));
        let q_high = vld1q_s32(q_mat.add(i + 4));
        let lev = |c: int32x2_t, q: int32x2_t| vqmovn_s64(vshlq_s64(vmlal_s32(offset_vector, c, q), shift_vector));
        let l_low = vcombine_s32(
            lev(vget_low_s32(c_low), vget_low_s32(q_low)),
            lev(vget_high_s32(c_low), vget_high_s32(q_low)),
        );
        let l_high = vcombine_s32(
            lev(vget_low_s32(c_high), vget_low_s32(q_high)),
            lev(vget_high_s32(c_high), vget_high_s32(q_high)),
        );
        let l_low = vbslq_s32(sign_low, vnegq_s32(l_low), l_low);
        let l_high = vbslq_s32(sign_high, vnegq_s32(l_high), l_high);
        vst1q_s16(coef.add(i), vcombine_s16(vqmovn_s32(l_low), vqmovn_s32(l_high)));
    }
    OAPV_OK
}

pub unsafe fn oapv_dquant_neon(coef: *mut s16, dq_mat: *mut s16, log2_w: c_int, log2_h: c_int, shift: s8) {
    let pixels = 1usize << (log2_w + log2_h);
    // a positive shift rounds to the right; otherwise the left shift
    // saturates so that a large product cannot wrap
    let sh = vdupq_n_s32(-(shift as s32));
    for i in (0..pixels).step_by(8) {
        let c = vld1q_s16(coef.add(i));
        let q = vld1q_s16(dq_mat.add(i));
        let p0 = vmull_s16(vget_low_s16(c), vget_low_s16(q));
        let p1 = vmull_high_s16(c, q);
        let (p0, p1) = if shift > 0 {
            (vrshlq_s32(p0, sh), vrshlq_s32(p1, sh))
        } else {
            (vqshlq_s32(p0, sh), vqshlq_s32(p1, sh))
        };
        vst1q_s16(coef.add(i), vcombine_s16(vqmovn_s32(p0), vqmovn_s32(p1)));
    }
}

pub unsafe fn oapv_adjust_itrans_neon(
    src: *mut c_int,
    dst: *mut c_int,
    itrans_diff_idx: c_int,
    diff_step: c_int,
    shift: c_int,
) {
    let offset = vdupq_n_s32(1i32.wrapping_shl((shift - 1) as u32));
    let sh = vdupq_n_s32(-shift);
    // diff_step is used as a 16-bit value; clamp like the C version
    let step = vdup_n_s16(oapv_clip3(-32768, 32767, diff_step) as s16);
    let diff = &oapv_itrans_diff[itrans_diff_idx as usize];
    // row remap of the C version: 0-3, 8-11, 4-7, 12-15 within each group
    const REMAP: [usize; 4] = [0, 8, 4, 12];
    for k in 0..4 {
        for (g, &r) in REMAP.iter().enumerate() {
            let d = vld1_s16(diff[k * 16 + r..k * 16 + r + 4].as_ptr());
            let adj = vshlq_s32(vaddq_s32(vmull_s16(d, step), offset), sh);
            let o = k * 16 + g * 4;
            vst1q_s32(dst.add(o), vaddq_s32(vld1q_s32(src.add(o)), adj));
        }
    }
}
