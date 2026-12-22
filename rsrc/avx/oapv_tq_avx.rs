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

#[cfg(target_arch = "x86")]
use core::arch::x86::*;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::*;

use crate::oapv_def::*;
use crate::oapv_tbl::oapv_itrans_diff;
use crate::oapv_tq::oapv_itx;
use crate::oapv_util::oapv_clip3;

#[inline(always)]
unsafe fn cnt(shift: c_int) -> __m128i {
    _mm_cvtsi32_si128(shift)
}

/*****************************************************************************
 * forward transform
 *****************************************************************************/
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn calcu_2x8(s: &[__m256i; 4], c0: __m256i, c1: __m256i) -> (__m256i, __m256i) {
    let v0 = _mm256_madd_epi16(s[0], c0);
    let v1 = _mm256_madd_epi16(s[1], c0);
    let v2 = _mm256_madd_epi16(s[2], c0);
    let v3 = _mm256_madd_epi16(s[3], c0);
    let v4 = _mm256_madd_epi16(s[0], c1);
    let v5 = _mm256_madd_epi16(s[1], c1);
    let v6 = _mm256_madd_epi16(s[2], c1);
    let v7 = _mm256_madd_epi16(s[3], c1);
    let v0 = _mm256_hadd_epi32(v0, v1);
    let v2 = _mm256_hadd_epi32(v2, v3);
    let v4 = _mm256_hadd_epi32(v4, v5);
    let v6 = _mm256_hadd_epi32(v6, v7);
    (_mm256_hadd_epi32(v0, v2), _mm256_hadd_epi32(v4, v6))
}

// two CALCU_2x8 results rounded, shifted and packed to 16 bits
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn calcu_4x8_pack(
    s: &[__m256i; 4],
    c: [__m256i; 4],
    add: __m256i,
    shift: c_int,
) -> (__m256i, __m256i) {
    let (d0, d1) = calcu_2x8(s, c[0], c[1]);
    let (d2, d3) = calcu_2x8(s, c[2], c[3]);
    let sft = cnt(shift);
    let d0 = _mm256_sra_epi32(_mm256_add_epi32(d0, add), sft);
    let d1 = _mm256_sra_epi32(_mm256_add_epi32(d1, add), sft);
    let d2 = _mm256_sra_epi32(_mm256_add_epi32(d2, add), sft);
    let d3 = _mm256_sra_epi32(_mm256_add_epi32(d3, add), sft);
    let p0 = _mm256_permute4x64_epi64::<0xd8>(_mm256_packs_epi32(d0, d1));
    let p1 = _mm256_permute4x64_epi64::<0xd8>(_mm256_packs_epi32(d2, d3));
    (p0, p1)
}

#[target_feature(enable = "avx2")]
unsafe fn tx_avx2(src: *mut s16, shift1: c_int, shift2: c_int, line: c_int) {
    #[rustfmt::skip]
    let coeff: [__m256i; 8] = [
        _mm256_set1_epi16(64),
        _mm256_set_epi16(64, -64, -64, 64, 64, -64, -64, 64, 64, -64, -64, 64, 64, -64, -64, 64),
        _mm256_set_epi16(84, 35, -35, -84, -84, -35, 35, 84, 84, 35, -35, -84, -84, -35, 35, 84),
        _mm256_set_epi16(35, -84, 84, -35, -35, 84, -84, 35, 35, -84, 84, -35, -35, 84, -84, 35),
        _mm256_set_epi16(-89, -75, -50, -18, 18, 50, 75, 89, -89, -75, -50, -18, 18, 50, 75, 89),
        _mm256_set_epi16(-75, 18, 89, 50, -50, -89, -18, 75, -75, 18, 89, 50, -50, -89, -18, 75),
        _mm256_set_epi16(-50, 89, -18, -75, 75, 18, -89, 50, -50, 89, -18, -75, 75, 18, -89, 50),
        _mm256_set_epi16(-18, 50, -75, 89, -89, 75, -50, 18, -18, 50, -75, 89, -89, 75, -50, 18),
    ];
    let add1 = _mm256_set1_epi32(1i32.wrapping_shl((shift1 - 1) as u32));
    let add2 = _mm256_set1_epi32(1i32.wrapping_shl((shift2 - 1) as u32));
    let ld = |hi: usize, lo: usize| {
        _mm256_setr_m128i(
            _mm_loadu_si128(src.add(lo) as *const __m128i),
            _mm_loadu_si128(src.add(hi) as *const __m128i),
        )
    };
    let s = [ld(32, 0), ld(40, 8), ld(48, 16), ld(56, 24)];
    let ca = [coeff[0], coeff[4], coeff[2], coeff[5]];
    let cb = [coeff[1], coeff[6], coeff[3], coeff[7]];

    let (d0, d1) = calcu_4x8_pack(&s, ca, add1, shift1);
    let (d2, d3) = calcu_4x8_pack(&s, cb, add1, shift1);
    let s = [
        _mm256_setr_m128i(_mm256_castsi256_si128(d0), _mm256_castsi256_si128(d2)),
        _mm256_setr_m128i(_mm256_extracti128_si256::<1>(d0), _mm256_extracti128_si256::<1>(d2)),
        _mm256_setr_m128i(_mm256_castsi256_si128(d1), _mm256_castsi256_si128(d3)),
        _mm256_setr_m128i(_mm256_extracti128_si256::<1>(d1), _mm256_extracti128_si256::<1>(d3)),
    ];

    let line = line as isize;
    let st = |k: isize, v: __m128i| _mm_storeu_si128(src.offset(k * line) as *mut __m128i, v);
    let (d0, d1) = calcu_4x8_pack(&s, ca, add2, shift2);
    st(0, _mm256_castsi256_si128(d0));
    st(1, _mm256_extracti128_si256::<1>(d0));
    st(2, _mm256_castsi256_si128(d1));
    st(3, _mm256_extracti128_si256::<1>(d1));
    let (d0, d1) = calcu_4x8_pack(&s, cb, add2, shift2);
    st(4, _mm256_castsi256_si128(d0));
    st(5, _mm256_extracti128_si256::<1>(d0));
    st(6, _mm256_castsi256_si128(d1));
    st(7, _mm256_extracti128_si256::<1>(d1));
}

pub unsafe fn oapv_tx_avx(src: *mut s16, shift1: c_int, shift2: c_int, line: c_int) {
    tx_avx2(src, shift1, shift2, line)
}

/*****************************************************************************
 * inverse transform
 *****************************************************************************/
struct ItxCoeff {
    p89_p75: __m256i,
    p50_p18: __m256i,
    p75_n18: __m256i,
    n89_n50: __m256i,
    p50_n89: __m256i,
    p18_p75: __m256i,
    p18_n50: __m256i,
    p75_n89: __m256i,
    p64_p64: __m256i,
    p64_n64: __m256i,
    p84_p35: __m256i,
    p35_n84: __m256i,
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn pair(a: i16, b: i16) -> __m256i {
    _mm256_set1_epi32(((b as u16 as u32) << 16 | a as u16 as u32) as i32)
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn itx_coeff() -> ItxCoeff {
    ItxCoeff {
        p89_p75: pair(89, 75),
        p50_p18: pair(50, 18),
        p75_n18: pair(75, -18),
        n89_n50: pair(-89, -50),
        p50_n89: pair(50, -89),
        p18_p75: pair(18, 75),
        p18_n50: pair(18, -50),
        p75_n89: pair(75, -89),
        p64_p64: pair(64, 64),
        p64_n64: pair(64, -64),
        p84_p35: pair(84, 35),
        p35_n84: pair(35, -84),
    }
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn itx_odd(k: &ItxCoeff, s1: __m128i, s3: __m128i, s5: __m128i, s7: __m128i) -> [__m256i; 4] {
    let e0 = _mm256_set_m128i(_mm_unpackhi_epi16(s1, s3), _mm_unpacklo_epi16(s1, s3));
    let e1 = _mm256_set_m128i(_mm_unpackhi_epi16(s5, s7), _mm_unpacklo_epi16(s5, s7));
    [
        _mm256_add_epi32(_mm256_madd_epi16(e0, k.p89_p75), _mm256_madd_epi16(e1, k.p50_p18)),
        _mm256_add_epi32(_mm256_madd_epi16(e0, k.p75_n18), _mm256_madd_epi16(e1, k.n89_n50)),
        _mm256_add_epi32(_mm256_madd_epi16(e0, k.p50_n89), _mm256_madd_epi16(e1, k.p18_p75)),
        _mm256_add_epi32(_mm256_madd_epi16(e0, k.p18_n50), _mm256_madd_epi16(e1, k.p75_n89)),
    ]
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn itx_even(k: &ItxCoeff, s0: __m128i, s2: __m128i, s4: __m128i, s6: __m128i) -> [__m256i; 4] {
    let e0 = _mm256_set_m128i(_mm_unpackhi_epi16(s0, s4), _mm_unpacklo_epi16(s0, s4));
    let e1 = _mm256_set_m128i(_mm_unpackhi_epi16(s2, s6), _mm_unpacklo_epi16(s2, s6));
    let ee0 = _mm256_madd_epi16(e0, k.p64_p64);
    let ee1 = _mm256_madd_epi16(e0, k.p64_n64);
    let eo0 = _mm256_madd_epi16(e1, k.p84_p35);
    let eo1 = _mm256_madd_epi16(e1, k.p35_n84);
    [
        _mm256_add_epi32(ee0, eo0),
        _mm256_add_epi32(ee1, eo1),
        _mm256_sub_epi32(ee1, eo1),
        _mm256_sub_epi32(ee0, eo0),
    ]
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn itx_round_shift(e: [__m256i; 4], o: [__m256i; 4], shift: c_int, offset: __m256i) -> [__m256i; 8] {
    let sft = cnt(shift);
    let mut d = [_mm256_setzero_si256(); 8];
    for i in 0..4 {
        let ei = _mm256_add_epi32(e[i], offset);
        d[i] = _mm256_sra_epi32(_mm256_add_epi32(ei, o[i]), sft);
        d[7 - i] = _mm256_sra_epi32(_mm256_sub_epi32(ei, o[i]), sft);
    }
    d
}

// 8 x 8 (32 bit) to 8 x 8 (16 bit), rows 0..3 in the low and 4..7 in the high
// lanes of the four results
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn itx_pack(d: [__m256i; 8]) -> [__m256i; 4] {
    let i0 = _mm256_packs_epi32(d[0], d[4]);
    let i1 = _mm256_packs_epi32(d[1], d[5]);
    let i2 = _mm256_packs_epi32(d[2], d[6]);
    let i3 = _mm256_packs_epi32(d[3], d[7]);
    let i4 = _mm256_unpacklo_epi16(i0, i2);
    let i5 = _mm256_unpackhi_epi16(i0, i2);
    let i6 = _mm256_unpacklo_epi16(i1, i3);
    let i7 = _mm256_unpackhi_epi16(i1, i3);
    let i0 = _mm256_unpacklo_epi16(i4, i6);
    let i1 = _mm256_unpackhi_epi16(i4, i6);
    let i2 = _mm256_unpacklo_epi16(i5, i7);
    let i3 = _mm256_unpackhi_epi16(i5, i7);
    let o0 = _mm256_unpacklo_epi64(i0, i2);
    let o1 = _mm256_unpackhi_epi64(i0, i2);
    let o2 = _mm256_unpacklo_epi64(i1, i3);
    let o3 = _mm256_unpackhi_epi64(i1, i3);
    [
        _mm256_insertf128_si256::<1>(o0, _mm256_castsi256_si128(o1)),
        _mm256_insertf128_si256::<1>(o2, _mm256_castsi256_si128(o3)),
        _mm256_insertf128_si256::<0>(o1, _mm256_extracti128_si256::<1>(o0)),
        _mm256_insertf128_si256::<0>(o3, _mm256_extracti128_si256::<1>(o2)),
    ]
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn itx_store_8x8_32b(dst: *mut s32, d: &[__m256i; 8]) {
    let t0 = _mm256_unpacklo_epi32(d[0], d[1]);
    let t1 = _mm256_unpackhi_epi32(d[0], d[1]);
    let t2 = _mm256_unpacklo_epi32(d[2], d[3]);
    let t3 = _mm256_unpackhi_epi32(d[2], d[3]);
    let t4 = _mm256_unpacklo_epi32(d[4], d[5]);
    let t5 = _mm256_unpackhi_epi32(d[4], d[5]);
    let t6 = _mm256_unpacklo_epi32(d[6], d[7]);
    let t7 = _mm256_unpackhi_epi32(d[6], d[7]);
    let u0 = _mm256_unpacklo_epi64(t0, t2);
    let u1 = _mm256_unpackhi_epi64(t0, t2);
    let u2 = _mm256_unpacklo_epi64(t1, t3);
    let u3 = _mm256_unpackhi_epi64(t1, t3);
    let u4 = _mm256_unpacklo_epi64(t4, t6);
    let u5 = _mm256_unpackhi_epi64(t4, t6);
    let u6 = _mm256_unpacklo_epi64(t5, t7);
    let u7 = _mm256_unpackhi_epi64(t5, t7);
    let st = |k: usize, v: __m256i| _mm256_storeu_si256(dst.add(k * 8) as *mut __m256i, v);
    st(0, _mm256_permute2x128_si256::<0x20>(u0, u4));
    st(1, _mm256_permute2x128_si256::<0x20>(u1, u5));
    st(2, _mm256_permute2x128_si256::<0x20>(u2, u6));
    st(3, _mm256_permute2x128_si256::<0x20>(u3, u7));
    st(4, _mm256_permute2x128_si256::<0x31>(u0, u4));
    st(5, _mm256_permute2x128_si256::<0x31>(u1, u5));
    st(6, _mm256_permute2x128_si256::<0x31>(u2, u6));
    st(7, _mm256_permute2x128_si256::<0x31>(u3, u7));
}

#[inline(always)]
unsafe fn ld128(p: *const s16) -> __m128i {
    _mm_loadu_si128(p as *const __m128i)
}

#[target_feature(enable = "avx2")]
unsafe fn itx_part_avx2(src: *mut s16, mut dst: *mut s32, shift: c_int, line: c_int) {
    let k = itx_coeff();
    let offset = _mm256_set1_epi32(1i32.wrapping_shl((shift - 1) as u32));
    let l = line as isize;
    let mut j = 0isize;
    while j < l {
        let p = |r: isize| ld128(src.offset(r * l + j));
        let o = itx_odd(&k, p(1), p(3), p(5), p(7));
        let e = itx_even(&k, p(0), p(2), p(4), p(6));
        let d = itx_round_shift(e, o, shift, offset);
        itx_store_8x8_32b(dst, &d);
        dst = dst.add(64);
        j += 8;
    }
}

pub unsafe fn oapv_itx_part_avx(src: *mut s16, dst: *mut s32, shift: c_int, line: c_int) {
    itx_part_avx2(src, dst, shift, line)
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn itx_exceeds_16b(d: &[__m256i; 8]) -> bool {
    let mx = _mm256_max_epi32(
        _mm256_max_epi32(_mm256_max_epi32(d[0], d[1]), _mm256_max_epi32(d[2], d[3])),
        _mm256_max_epi32(_mm256_max_epi32(d[4], d[5]), _mm256_max_epi32(d[6], d[7])),
    );
    let mn = _mm256_min_epi32(
        _mm256_min_epi32(_mm256_min_epi32(d[0], d[1]), _mm256_min_epi32(d[2], d[3])),
        _mm256_min_epi32(_mm256_min_epi32(d[4], d[5]), _mm256_min_epi32(d[6], d[7])),
    );
    let ov = _mm256_or_si256(
        _mm256_cmpgt_epi32(mx, _mm256_set1_epi32(32767)),
        _mm256_cmpgt_epi32(_mm256_set1_epi32(-32768), mn),
    );
    _mm256_testz_si256(ov, ov) == 0
}

#[target_feature(enable = "avx2")]
unsafe fn itx_avx2(src: *mut s16, shift1: c_int, shift2: c_int, line: c_int) {
    let k = itx_coeff();
    let offset1 = _mm256_set1_epi32(1i32.wrapping_shl((shift1 - 1) as u32));
    let offset2 = _mm256_set1_epi32(1i32.wrapping_shl((shift2 - 1) as u32));
    let l = line as isize;
    let p = |r: isize| ld128(src.offset(r * l));
    let o = itx_odd(&k, p(1), p(3), p(5), p(7));
    let e = itx_even(&k, p(0), p(2), p(4), p(6));
    let d = itx_round_shift(e, o, shift1, offset1);
    // the first stage needs 18 bits in the spec: the C path decodes the rare
    // blocks that do not fit in 16 bits
    if itx_exceeds_16b(&d) {
        oapv_itx(src, shift1, shift2, line);
        return;
    }
    let d = itx_pack(d);

    let hi = |v: __m256i| _mm256_extracti128_si256::<1>(v);
    let lo = |v: __m256i| _mm256_castsi256_si128(v);
    let o = itx_odd(&k, hi(d[0]), hi(d[1]), hi(d[2]), hi(d[3]));
    let e = itx_even(&k, lo(d[0]), lo(d[1]), lo(d[2]), lo(d[3]));
    let d = itx_pack(itx_round_shift(e, o, shift2, offset2));
    for (i, v) in d.iter().enumerate() {
        _mm256_storeu_si256(src.add(i * 16) as *mut __m256i, *v);
    }
}

pub unsafe fn oapv_itx_avx(src: *mut s16, shift1: c_int, shift2: c_int, line: c_int) {
    itx_avx2(src, shift1, shift2, line)
}

/*****************************************************************************
 * quantization
 *****************************************************************************/
#[target_feature(enable = "avx2")]
unsafe fn quant_avx2(
    coef: *mut s16,
    qp: u8,
    q_mat: *const c_int,
    log2_w: c_int,
    log2_h: c_int,
    bit_depth: c_int,
    deadzone_offset: c_int,
) -> c_int {
    let log2_size = (log2_w + log2_h) >> 1;
    let tr_shift = MAX_TX_DYNAMIC_RANGE - bit_depth - log2_size;
    let shift = QUANT_SHIFT + tr_shift + (qp / 6) as c_int;
    let offset = (deadzone_offset as s64).wrapping_shl((shift - 9) as u32);
    let offset_vector = _mm256_set1_epi64x(offset);
    let sft = cnt(shift);
    let pixels = 1isize << (log2_w + log2_h);
    let mut i = 0isize;
    while i < pixels {
        let mut v = [_mm256_setzero_si256(); 2];
        for (g, vg) in v.iter_mut().enumerate() {
            let g = g as isize * 8;
            let c16 = _mm_loadu_si128(coef.offset(i + g) as *const __m128i);
            let c32 = _mm256_cvtepi16_epi32(c16);
            let sign = _mm256_srai_epi32::<31>(c32);
            let a = _mm256_abs_epi32(c32);
            let q = _mm256_loadu_si256(q_mat.offset(i + g) as *const __m256i);
            // 32x32 -> 64-bit products for even and odd lanes; the quantized
            // level after the shift fits in 21 bits, so the upper dword is 0
            let pe = _mm256_mul_epu32(a, q);
            let po = _mm256_mul_epu32(_mm256_srli_epi64::<32>(a), _mm256_srli_epi64::<32>(q));
            let pe = _mm256_srl_epi64(_mm256_add_epi64(pe, offset_vector), sft);
            let po = _mm256_srl_epi64(_mm256_add_epi64(po, offset_vector), sft);
            let lev = _mm256_or_si256(pe, _mm256_slli_epi64::<32>(po));
            // apply sign; the saturating pack below clips like the C version
            *vg = _mm256_sub_epi32(_mm256_xor_si256(lev, sign), sign);
        }
        let r = _mm256_permute4x64_epi64::<0xd8>(_mm256_packs_epi32(v[0], v[1]));
        _mm256_storeu_si256(coef.offset(i) as *mut __m256i, r);
        i += 16;
    }
    OAPV_OK
}

pub unsafe fn oapv_quant_avx(
    coef: *mut s16,
    qp: u8,
    q_mat: *mut c_int,
    log2_w: c_int,
    log2_h: c_int,
    bit_depth: c_int,
    deadzone_offset: c_int,
) -> c_int {
    quant_avx2(coef, qp, q_mat, log2_w, log2_h, bit_depth, deadzone_offset)
}

#[target_feature(enable = "avx2")]
unsafe fn dquant_avx2(coef: *mut s16, dq_mat: *const s16, log2_w: c_int, log2_h: c_int, shift: s8) {
    let pixels = 1isize << (log2_w + log2_h);
    // 16 coefficients per iteration; the 32-bit product is rebuilt from the
    // 16-bit low/high halves and the saturating pack clips like the C version
    let prod = |i: isize| {
        let c = _mm256_loadu_si256(coef.offset(i) as *const __m256i);
        let q = _mm256_loadu_si256(dq_mat.offset(i) as *const __m256i);
        let lo = _mm256_mullo_epi16(c, q);
        let hi = _mm256_mulhi_epi16(c, q);
        (_mm256_unpacklo_epi16(lo, hi), _mm256_unpackhi_epi16(lo, hi))
    };
    let mut i = 0isize;
    if shift > 0 {
        let offset = _mm256_set1_epi32(1 << (shift - 1));
        let sft = cnt(shift as c_int);
        while i < pixels {
            let (p0, p1) = prod(i);
            let p0 = _mm256_sra_epi32(_mm256_add_epi32(p0, offset), sft);
            let p1 = _mm256_sra_epi32(_mm256_add_epi32(p1, offset), sft);
            _mm256_storeu_si256(coef.offset(i) as *mut __m256i, _mm256_packs_epi32(p0, p1));
            i += 16;
        }
    } else {
        // clip before the shift so that it cannot wrap; see oapv_dquant()
        let min_16 = _mm256_set1_epi32(-32768);
        let max_16 = _mm256_set1_epi32(32767);
        let sft = cnt(-(shift as c_int));
        while i < pixels {
            let (p0, p1) = prod(i);
            let p0 = _mm256_sll_epi32(_mm256_min_epi32(_mm256_max_epi32(p0, min_16), max_16), sft);
            let p1 = _mm256_sll_epi32(_mm256_min_epi32(_mm256_max_epi32(p1, min_16), max_16), sft);
            _mm256_storeu_si256(coef.offset(i) as *mut __m256i, _mm256_packs_epi32(p0, p1));
            i += 16;
        }
    }
}

pub unsafe fn oapv_dquant_avx(coef: *mut s16, dq_mat: *mut s16, log2_w: c_int, log2_h: c_int, shift: s8) {
    dquant_avx2(coef, dq_mat, log2_w, log2_h, shift)
}

#[target_feature(enable = "avx2")]
unsafe fn adjust_itrans_avx2(src: *const c_int, dst: *mut c_int, diff: &[i16; 64], diff_step: c_int, shift: c_int) {
    // madd below reads diff_step as 16-bit; clamp so it is not truncated
    let diff_step = oapv_clip3(-32768, 32767, diff_step);
    let v0 = _mm256_set1_epi32((1 << 16) | (diff_step & 0xffff));
    let v1 = _mm256_set1_epi16(1i32.wrapping_shl((shift - 1) as u32) as i16);
    let sft = cnt(shift);
    for j in (0..64).step_by(16) {
        let d = _mm256_loadu_si256(diff.as_ptr().add(j) as *const __m256i);
        let s0 = _mm256_loadu_si256(src.add(j) as *const __m256i);
        let d0 = _mm256_sra_epi32(_mm256_madd_epi16(_mm256_unpacklo_epi16(d, v1), v0), sft);
        _mm256_storeu_si256(dst.add(j) as *mut __m256i, _mm256_add_epi32(s0, d0));
        let s1 = _mm256_loadu_si256(src.add(j + 8) as *const __m256i);
        let d1 = _mm256_sra_epi32(_mm256_madd_epi16(_mm256_unpackhi_epi16(d, v1), v0), sft);
        _mm256_storeu_si256(dst.add(j + 8) as *mut __m256i, _mm256_add_epi32(s1, d1));
    }
}

pub unsafe fn oapv_adjust_itrans_avx(
    src: *mut c_int,
    dst: *mut c_int,
    itrans_diff_idx: c_int,
    diff_step: c_int,
    shift: c_int,
) {
    let diff = &oapv_itrans_diff[itrans_diff_idx as usize];
    adjust_itrans_avx2(src, dst, diff, diff_step, shift)
}
