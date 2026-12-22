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

use crate::oapv_blk::{oapv_blk_to_pic_16, oapv_blk_to_pic_p21x_uv, oapv_blk_to_pic_p21x_y};
use crate::oapv_def::*;

// the decoder and the encoder hand these a whole 8x8 block, so its rows are
// contiguous and one 256-bit load covers two of them
#[target_feature(enable = "avx2")]
unsafe fn blk_to_pic_16_avx2(s: *const s16, d: *mut u8, h: c_int, pic_s: c_int, bd: c_int, sft: Option<c_int>) {
    let mid = _mm256_set1_epi16((1 << (bd - 1)) as i16);
    let max = _mm256_set1_epi16(((1 << bd) - 1) as i16);
    let zero = _mm256_setzero_si256();
    let mut j = 0;
    while j < h {
        // the saturating add stands in for the scalar path's promotion to int:
        // both leave the sum below zero, within range, or above max_val
        let mut v = _mm256_loadu_si256(s.add(j as usize * 8) as *const __m256i);
        v = _mm256_adds_epi16(v, mid);
        v = _mm256_max_epi16(v, zero);
        v = _mm256_min_epi16(v, max);
        if let Some(sft) = sft {
            v = _mm256_sll_epi16(v, _mm_cvtsi32_si128(sft));
        }
        _mm_storeu_si128(d.offset(j as isize * pic_s as isize) as *mut __m128i, _mm256_castsi256_si128(v));
        _mm_storeu_si128(
            d.offset((j + 1) as isize * pic_s as isize) as *mut __m128i,
            _mm256_extracti128_si256::<1>(v),
        );
        j += 2;
    }
}

pub unsafe fn oapv_blk_to_pic_16_avx(
    w: c_int,
    h: c_int,
    blk: *mut c_void,
    blk_s: c_int,
    pic: *mut c_void,
    pic_x: c_int,
    pic_s: c_int,
    bd: c_int,
) {
    if w != 8 || blk_s != (8 << 1) || (h & 1) != 0 {
        oapv_blk_to_pic_16(w, h, blk, blk_s, pic, pic_x, pic_s, bd);
        return;
    }
    blk_to_pic_16_avx2(blk as *const s16, pic as *mut u8, h, pic_s, bd, None);
}

pub unsafe fn oapv_blk_to_pic_p21x_y_avx(
    w: c_int,
    h: c_int,
    blk: *mut c_void,
    blk_s: c_int,
    pic: *mut c_void,
    pic_x: c_int,
    pic_s: c_int,
    bd: c_int,
) {
    if w != 8 || blk_s != (8 << 1) || (h & 1) != 0 {
        oapv_blk_to_pic_p21x_y(w, h, blk, blk_s, pic, pic_x, pic_s, bd);
        return;
    }
    blk_to_pic_16_avx2(blk as *const s16, pic as *mut u8, h, pic_s, bd, Some(16 - bd));
}

#[target_feature(enable = "avx2")]
unsafe fn blk_to_pic_p21x_uv_avx2(s: *const s16, p: *mut u8, h: c_int, pic_s: c_int, bd: c_int) {
    let mid = _mm_set1_epi16((1 << (bd - 1)) as i16);
    let max = _mm_set1_epi16(((1 << bd) - 1) as i16);
    let zero = _mm_setzero_si128();
    let cnt = _mm_cvtsi32_si128(16 - bd);
    for j in 0..h as isize {
        let d = p.offset(j * pic_s as isize) as *mut u16;
        let mut v = _mm_loadu_si128(s.offset(j * 8) as *const __m128i);
        v = _mm_adds_epi16(v, mid);
        v = _mm_max_epi16(v, zero);
        v = _mm_min_epi16(v, max);
        v = _mm_sll_epi16(v, cnt);
        // the other component sits between the samples of this one and has to
        // survive, so it is read back and put in place; the second window is
        // taken from d[7] to keep every access inside the range the block spans,
        // and both windows are read before either is written because they share
        // that sample
        let lo = _mm_unpacklo_epi16(v, v);
        let hi = _mm_unpackhi_epi16(v, v);
        let c0 = _mm_loadu_si128(d as *const __m128i);
        let c1 = _mm_loadu_si128(d.add(7) as *const __m128i);
        _mm_storeu_si128(d as *mut __m128i, _mm_blend_epi16::<0x55>(c0, lo));
        _mm_storeu_si128(d.add(7) as *mut __m128i, _mm_blend_epi16::<0xAA>(c1, hi));
    }
}

pub unsafe fn oapv_blk_to_pic_p21x_uv_avx(
    w: c_int,
    h: c_int,
    blk: *mut c_void,
    blk_s: c_int,
    pic: *mut c_void,
    pic_x: c_int,
    pic_s: c_int,
    bd: c_int,
) {
    if w != 8 || blk_s != (8 << 1) {
        oapv_blk_to_pic_p21x_uv(w, h, blk, blk_s, pic, pic_x, pic_s, bd);
        return;
    }
    let p = (pic as *mut u16).offset(pic_x as isize) as *mut u8;
    blk_to_pic_p21x_uv_avx2(blk as *const s16, p, h, pic_s, bd);
}
