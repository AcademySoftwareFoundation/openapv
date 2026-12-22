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
use core::ffi::{c_int, c_void};

use crate::oapv_def::*;

/* SSD ***********************************************************************/
pub unsafe fn oapv_ssd_16b_neon(
    _w: c_int,
    _h: c_int,
    src1: *mut c_void,
    src2: *mut c_void,
    s_src1: c_int,
    s_src2: c_int,
) -> s64 {
    let s1 = src1 as *const s16;
    let s2 = src2 as *const s16;
    let mut sq = vdupq_n_s64(0);
    for j in 0..8isize {
        let a = vld1q_s16(s1.offset(j * s_src1 as isize));
        let b = vld1q_s16(s2.offset(j * s_src2 as isize));
        let d1 = vsubl_s16(vget_low_s16(a), vget_low_s16(b));
        let d2 = vsubl_high_s16(a, b);
        sq = vaddq_s64(sq, vmull_s32(vget_low_s32(d1), vget_low_s32(d1)));
        sq = vaddq_s64(sq, vmull_high_s32(d1, d1));
        sq = vaddq_s64(sq, vmull_s32(vget_low_s32(d2), vget_low_s32(d2)));
        sq = vaddq_s64(sq, vmull_high_s32(d2, d2));
    }
    vaddvq_s64(sq)
}

/* HADAMARD ******************************************************************/
// the first, vertical pass works on s16 rows, so its values reach 8 * 4095 and
// only just fit; the input is therefore limited to 12-bit samples
#[inline(always)]
unsafe fn horz4(a: int16x8_t, b: int16x8_t, c: int16x8_t, d: int16x8_t) -> [[int32x4_t; 4]; 2] {
    let t0 = vtrnq_s16(a, b);
    let t1 = vtrnq_s16(c, d);
    let half = |x: int16x8_t, y: int16x8_t| {
        let t = vtrnq_s32(vreinterpretq_s32_s16(x), vreinterpretq_s32_s16(y));
        let u = vreinterpretq_s16_s32(t.0);
        let v = vreinterpretq_s16_s32(t.1);
        let h0 = vaddl_s16(vget_high_s16(u), vget_high_s16(v));
        let h1 = vsubl_s16(vget_high_s16(u), vget_high_s16(v));
        let h2 = vaddl_s16(vget_low_s16(u), vget_low_s16(v));
        let h3 = vsubl_s16(vget_low_s16(u), vget_low_s16(v));
        [vaddq_s32(h0, h2), vsubq_s32(h0, h2), vaddq_s32(h1, h3), vsubq_s32(h1, h3)]
    };
    [half(t0.0, t1.0), half(t0.1, t1.1)]
}

pub unsafe fn oapv_dc_removed_had8x8_neon(org: *mut pel, s_org: c_int) -> c_int {
    let s = s_org as isize;
    let ld = |k: isize| vld1q_s16(org.offset(k * s));

    let r0 = ld(0);
    let src = ld(1);
    let r1 = vsubq_s16(r0, src);
    let r0 = vaddq_s16(r0, src);
    let t0 = ld(2);
    let src = ld(3);
    let t1 = vsubq_s16(t0, src);
    let t0 = vaddq_s16(t0, src);
    let r3 = vsubq_s16(r1, t1);
    let r2 = vsubq_s16(r0, t0);
    let r1 = vaddq_s16(r1, t1);
    let r0 = vaddq_s16(r0, t0);
    let t4 = ld(4);
    let src = ld(5);
    let t5 = vsubq_s16(t4, src);
    let t4 = vaddq_s16(t4, src);
    let t0 = ld(6);
    let src = ld(7);
    let t1 = vsubq_s16(t0, src);
    let t0 = vaddq_s16(t0, src);
    let t7 = vsubq_s16(t5, t1);
    let t6 = vsubq_s16(t4, t0);
    let t5 = vaddq_s16(t5, t1);
    let t4 = vaddq_s16(t4, t0);
    let r7 = vsubq_s16(r3, t7);
    let r6 = vsubq_s16(r2, t6);
    let r5 = vsubq_s16(r1, t5);
    let r4 = vsubq_s16(r0, t4);
    let r3 = vaddq_s16(r3, t7);
    let r2 = vaddq_s16(r2, t6);
    let r1 = vaddq_s16(r1, t5);
    let r0 = vaddq_s16(r0, t4);

    let [p, q] = horz4(r0, r1, r2, r3);
    let mut satv = vabsq_s32(vsetq_lane_s32::<0>(0, vaddq_s32(p[0], q[0])));
    satv = vabaq_s32(satv, p[0], q[0]);
    for i in 1..4 {
        satv = vaddq_s32(satv, vabsq_s32(vaddq_s32(p[i], q[i])));
        satv = vabaq_s32(satv, p[i], q[i]);
    }
    let [p, q] = horz4(r4, r5, r6, r7);
    for i in 0..4 {
        satv = vaddq_s32(satv, vabsq_s32(vaddq_s32(p[i], q[i])));
        satv = vabaq_s32(satv, p[i], q[i]);
    }
    let satd = vaddvq_s32(satv);
    satd.wrapping_add(2) >> 2
}
