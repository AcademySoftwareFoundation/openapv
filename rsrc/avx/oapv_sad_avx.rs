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

#[cfg(target_arch = "x86")]
use core::arch::x86::*;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::*;

use crate::oapv_def::*;

/* SSD ***********************************************************************/
#[target_feature(enable = "avx2")]
unsafe fn ssd_16b_avx_8x8(mut s1: *const s16, mut s2: *const s16, s_src1: c_int, s_src2: c_int) -> s64 {
    // two rows per load; the stride is kept in s16 like the C version
    let s1_stride = (2 * s_src1) as s16 as isize;
    let s2_stride = (2 * s_src2) as s16 as isize;
    let mut sum = _mm256_setzero_si256();
    for r in 0..4 {
        let a = _mm256_loadu_si256(s1 as *const __m256i);
        let b = _mm256_loadu_si256(s2 as *const __m256i);
        let d = _mm256_sub_epi16(a, b);
        let sq = _mm256_madd_epi16(d, d);
        sum = if r == 0 { sq } else { _mm256_add_epi32(sum, sq) };
        if r < 3 {
            s1 = s1.wrapping_offset(s1_stride);
            s2 = s2.wrapping_offset(s2_stride);
        }
    }
    let lo = _mm256_cvtepi32_epi64(_mm256_castsi256_si128(sum));
    let hi = _mm256_cvtepi32_epi64(_mm256_extracti128_si256::<1>(sum));
    let sum = _mm256_add_epi64(lo, hi);
    let mut arr = [0i64; 4];
    _mm256_storeu_si256(arr.as_mut_ptr() as *mut __m256i, sum);
    arr[0].wrapping_add(arr[1]).wrapping_add(arr[2]).wrapping_add(arr[3])
}

pub unsafe fn oapv_ssd_16b_avx(
    _w: c_int,
    _h: c_int,
    src1: *mut c_void,
    src2: *mut c_void,
    s_src1: c_int,
    s_src2: c_int,
) -> s64 {
    ssd_16b_avx_8x8(src1 as *const s16, src2 as *const s16, s_src1, s_src2)
}

/* HADAMARD ******************************************************************/
// first pass is register-wise on 128-bit row vectors; after a transpose the
// second pass runs register-wise on 256-bit s32 vectors, since its values can
// reach 64 * 4095 and do not fit in s16
#[target_feature(enable = "avx2")]
unsafe fn had8x8_avx2(org: *const pel, s_org: c_int) -> c_int {
    let mut r: [__m128i; 8] = [_mm_setzero_si128(); 8];
    for i in 0..8 {
        r[i] = _mm_loadu_si128(org.offset(i as isize * s_org as isize) as *const __m128i);
    }

    let a0 = _mm_add_epi16(r[0], r[4]);
    let a4 = _mm_sub_epi16(r[0], r[4]);
    let a1 = _mm_add_epi16(r[1], r[5]);
    let a5 = _mm_sub_epi16(r[1], r[5]);
    let a2 = _mm_add_epi16(r[2], r[6]);
    let a6 = _mm_sub_epi16(r[2], r[6]);
    let a3 = _mm_add_epi16(r[3], r[7]);
    let a7 = _mm_sub_epi16(r[3], r[7]);
    let b0 = _mm_add_epi16(a0, a2);
    let b2 = _mm_sub_epi16(a0, a2);
    let b1 = _mm_add_epi16(a1, a3);
    let b3 = _mm_sub_epi16(a1, a3);
    let b4 = _mm_add_epi16(a4, a6);
    let b6 = _mm_sub_epi16(a4, a6);
    let b5 = _mm_add_epi16(a5, a7);
    let b7 = _mm_sub_epi16(a5, a7);
    let r0 = _mm_add_epi16(b0, b1);
    let r1 = _mm_sub_epi16(b0, b1);
    let r2 = _mm_add_epi16(b2, b3);
    let r3 = _mm_sub_epi16(b2, b3);
    let r4 = _mm_add_epi16(b4, b5);
    let r5 = _mm_sub_epi16(b4, b5);
    let r6 = _mm_add_epi16(b6, b7);
    let r7 = _mm_sub_epi16(b6, b7);

    let t0 = _mm_unpacklo_epi16(r0, r1);
    let t1 = _mm_unpackhi_epi16(r0, r1);
    let t2 = _mm_unpacklo_epi16(r2, r3);
    let t3 = _mm_unpackhi_epi16(r2, r3);
    let t4 = _mm_unpacklo_epi16(r4, r5);
    let t5 = _mm_unpackhi_epi16(r4, r5);
    let t6 = _mm_unpacklo_epi16(r6, r7);
    let t7 = _mm_unpackhi_epi16(r6, r7);
    let u0 = _mm_unpacklo_epi32(t0, t2);
    let u1 = _mm_unpackhi_epi32(t0, t2);
    let u2 = _mm_unpacklo_epi32(t1, t3);
    let u3 = _mm_unpackhi_epi32(t1, t3);
    let u4 = _mm_unpacklo_epi32(t4, t6);
    let u5 = _mm_unpackhi_epi32(t4, t6);
    let u6 = _mm_unpacklo_epi32(t5, t7);
    let u7 = _mm_unpackhi_epi32(t5, t7);

    let w0 = _mm256_cvtepi16_epi32(_mm_unpacklo_epi64(u0, u4));
    let w1 = _mm256_cvtepi16_epi32(_mm_unpackhi_epi64(u0, u4));
    let w2 = _mm256_cvtepi16_epi32(_mm_unpacklo_epi64(u1, u5));
    let w3 = _mm256_cvtepi16_epi32(_mm_unpackhi_epi64(u1, u5));
    let w4 = _mm256_cvtepi16_epi32(_mm_unpacklo_epi64(u2, u6));
    let w5 = _mm256_cvtepi16_epi32(_mm_unpackhi_epi64(u2, u6));
    let w6 = _mm256_cvtepi16_epi32(_mm_unpacklo_epi64(u3, u7));
    let w7 = _mm256_cvtepi16_epi32(_mm_unpackhi_epi64(u3, u7));

    let c0 = _mm256_add_epi32(w0, w4);
    let c4 = _mm256_sub_epi32(w0, w4);
    let c1 = _mm256_add_epi32(w1, w5);
    let c5 = _mm256_sub_epi32(w1, w5);
    let c2 = _mm256_add_epi32(w2, w6);
    let c6 = _mm256_sub_epi32(w2, w6);
    let c3 = _mm256_add_epi32(w3, w7);
    let c7 = _mm256_sub_epi32(w3, w7);
    let d0 = _mm256_add_epi32(c0, c2);
    let d2 = _mm256_sub_epi32(c0, c2);
    let d1 = _mm256_add_epi32(c1, c3);
    let d3 = _mm256_sub_epi32(c1, c3);
    let d4 = _mm256_add_epi32(c4, c6);
    let d6 = _mm256_sub_epi32(c4, c6);
    let d5 = _mm256_add_epi32(c5, c7);
    let d7 = _mm256_sub_epi32(c5, c7);
    let w0 = _mm256_abs_epi32(_mm256_add_epi32(d0, d1));
    let w1 = _mm256_abs_epi32(_mm256_sub_epi32(d0, d1));
    let w2 = _mm256_abs_epi32(_mm256_add_epi32(d2, d3));
    let w3 = _mm256_abs_epi32(_mm256_sub_epi32(d2, d3));
    let w4 = _mm256_abs_epi32(_mm256_add_epi32(d4, d5));
    let w5 = _mm256_abs_epi32(_mm256_sub_epi32(d4, d5));
    let w6 = _mm256_abs_epi32(_mm256_add_epi32(d6, d7));
    let w7 = _mm256_abs_epi32(_mm256_sub_epi32(d6, d7));

    let mut sum = _mm256_add_epi32(w0, w1);
    sum = _mm256_add_epi32(sum, _mm256_add_epi32(w2, w3));
    sum = _mm256_add_epi32(sum, _mm256_add_epi32(w4, w5));
    sum = _mm256_add_epi32(sum, _mm256_add_epi32(w6, w7));
    let mut s128 = _mm_add_epi32(_mm256_castsi256_si128(sum), _mm256_extracti128_si256::<1>(sum));
    s128 = _mm_add_epi32(s128, _mm_srli_si128::<8>(s128));
    s128 = _mm_add_epi32(s128, _mm_srli_si128::<4>(s128));
    // remove DC
    let satd = _mm_cvtsi128_si32(s128).wrapping_sub(_mm_cvtsi128_si32(_mm256_castsi256_si128(w0)));
    satd.wrapping_add(2) >> 2
}

pub unsafe fn oapv_dc_removed_had8x8_avx(org: *mut pel, s_org: c_int) -> c_int {
    had8x8_avx2(org, s_org)
}
