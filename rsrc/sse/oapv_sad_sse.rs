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
#[inline]
#[target_feature(enable = "sse4.1")]
unsafe fn ssd_8pel(s1: *const s16, s2: *const s16, acc: __m128i) -> __m128i {
    let a = _mm_loadu_si128(s1 as *const __m128i);
    let b = _mm_loadu_si128(s2 as *const __m128i);
    let d = _mm_sub_epi16(a, b);
    let lo = _mm_cvtepi16_epi32(d);
    let lo = _mm_mullo_epi32(lo, lo);
    let hi = _mm_cvtepi16_epi32(_mm_srli_si128::<8>(d));
    let hi = _mm_mullo_epi32(hi, hi);
    _mm_add_epi32(_mm_add_epi32(acc, lo), hi)
}

#[target_feature(enable = "sse4.1")]
unsafe fn ssd_16b_sse_8x8(s1: *const s16, s2: *const s16, s_src1: c_int, s_src2: c_int) -> s64 {
    let mut acc = _mm_setzero_si128();
    for j in 0..8isize {
        acc = ssd_8pel(s1.offset(j * s_src1 as isize), s2.offset(j * s_src2 as isize), acc);
    }
    _mm_extract_epi32::<0>(acc) as s64
        + _mm_extract_epi32::<1>(acc) as s64
        + _mm_extract_epi32::<2>(acc) as s64
        + _mm_extract_epi32::<3>(acc) as s64
}

pub unsafe fn oapv_ssd_16b_sse(
    _w: c_int,
    _h: c_int,
    src1: *mut c_void,
    src2: *mut c_void,
    s_src1: c_int,
    s_src2: c_int,
) -> s64 {
    ssd_16b_sse_8x8(src1 as *const s16, src2 as *const s16, s_src1, s_src2)
}

/* HADAMARD ******************************************************************/
#[inline]
#[target_feature(enable = "sse4.1")]
unsafe fn transpose_8x8_16b(s: &[__m128i; 8]) -> [__m128i; 8] {
    let a0 = _mm_unpacklo_epi16(s[0], s[1]);
    let a1 = _mm_unpacklo_epi16(s[2], s[3]);
    let a2 = _mm_unpacklo_epi16(s[4], s[5]);
    let a3 = _mm_unpacklo_epi16(s[6], s[7]);
    let a4 = _mm_unpackhi_epi16(s[0], s[1]);
    let a5 = _mm_unpackhi_epi16(s[2], s[3]);
    let a6 = _mm_unpackhi_epi16(s[4], s[5]);
    let a7 = _mm_unpackhi_epi16(s[6], s[7]);
    let b0 = _mm_unpacklo_epi32(a0, a1);
    let b1 = _mm_unpackhi_epi32(a0, a1);
    let b2 = _mm_unpacklo_epi32(a2, a3);
    let b3 = _mm_unpackhi_epi32(a2, a3);
    let b4 = _mm_unpacklo_epi32(a4, a5);
    let b5 = _mm_unpackhi_epi32(a4, a5);
    let b6 = _mm_unpacklo_epi32(a6, a7);
    let b7 = _mm_unpackhi_epi32(a6, a7);
    [
        _mm_unpacklo_epi64(b0, b2),
        _mm_unpackhi_epi64(b0, b2),
        _mm_unpacklo_epi64(b1, b3),
        _mm_unpackhi_epi64(b1, b3),
        _mm_unpacklo_epi64(b4, b6),
        _mm_unpackhi_epi64(b4, b6),
        _mm_unpacklo_epi64(b5, b7),
        _mm_unpackhi_epi64(b5, b7),
    ]
}

macro_rules! hadamard8 {
    ($name:ident, $add:ident, $sub:ident) => {
        #[inline]
        #[target_feature(enable = "sse4.1")]
        unsafe fn $name(r: &[__m128i; 8]) -> [__m128i; 8] {
            let p0 = $add(r[0], r[1]);
            let p2 = $add(r[2], r[3]);
            let p4 = $add(r[4], r[5]);
            let p6 = $add(r[6], r[7]);
            let q0 = $add(p0, p2);
            let q1 = $add(p4, p6);
            let q2 = $sub(p0, p2);
            let q3 = $sub(p4, p6);
            let m0 = $sub(r[0], r[1]);
            let m2 = $sub(r[2], r[3]);
            let m4 = $sub(r[4], r[5]);
            let m6 = $sub(r[6], r[7]);
            let n0 = $add(m0, m2);
            let n1 = $add(m4, m6);
            let n2 = $sub(m0, m2);
            let n3 = $sub(m4, m6);
            [
                $add(q0, q1),
                $add(n0, n1),
                $add(q2, q3),
                $add(n2, n3),
                $sub(q0, q1),
                $sub(n0, n1),
                $sub(q2, q3),
                $sub(n2, n3),
            ]
        }
    };
}
hadamard8!(hadamard8_16b, _mm_add_epi16, _mm_sub_epi16);
hadamard8!(hadamard8_32b, _mm_add_epi32, _mm_sub_epi32);

#[inline]
#[target_feature(enable = "sse4.1")]
unsafe fn sum_abs(o: &[__m128i; 8], skip_dc: bool) -> c_int {
    let mut a: [__m128i; 8] = [_mm_setzero_si128(); 8];
    for i in 0..8 {
        a[i] = _mm_abs_epi32(o[i]);
    }
    if skip_dc {
        a[0] = _mm_insert_epi32::<0>(a[0], 0);
    }
    let s0 = _mm_add_epi32(a[0], a[1]);
    let s2 = _mm_add_epi32(a[2], a[3]);
    let s4 = _mm_add_epi32(a[4], a[5]);
    let s6 = _mm_add_epi32(a[6], a[7]);
    let s0 = _mm_add_epi32(s0, s2);
    let s4 = _mm_add_epi32(s4, s6);
    let s0 = _mm_add_epi32(s0, s4);
    let s0 = _mm_hadd_epi32(s0, s0);
    let s0 = _mm_hadd_epi32(s0, s0);
    _mm_cvtsi128_si32(s0)
}

#[target_feature(enable = "sse4.1")]
unsafe fn had8x8_sse(org: *const pel, s_org: c_int) -> c_int {
    let mut r: [__m128i; 8] = [_mm_setzero_si128(); 8];
    for i in 0..8 {
        r[i] = _mm_loadu_si128(org.offset(i as isize * s_org as isize) as *const __m128i);
    }
    let t = transpose_8x8_16b(&r);
    let h = hadamard8_16b(&t);
    let t = transpose_8x8_16b(&h);

    let mut lo: [__m128i; 8] = [_mm_setzero_si128(); 8];
    let mut hi: [__m128i; 8] = [_mm_setzero_si128(); 8];
    for i in 0..8 {
        lo[i] = _mm_cvtepi16_epi32(t[i]);
        hi[i] = _mm_cvtepi16_epi32(_mm_srli_si128::<8>(t[i]));
    }
    let lo = hadamard8_32b(&lo);
    let hi = hadamard8_32b(&hi);

    let sad = sum_abs(&lo, true).wrapping_add(sum_abs(&hi, false));
    sad.wrapping_add(2) >> 2
}

pub unsafe fn oapv_dc_removed_had8x8_sse(org: *mut pel, s_org: c_int) -> c_int {
    had8x8_sse(org, s_org)
}
