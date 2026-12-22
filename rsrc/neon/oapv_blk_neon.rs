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

use crate::oapv_blk::{oapv_blk_to_pic_16, oapv_blk_to_pic_p21x_uv, oapv_blk_to_pic_p21x_y};
use crate::oapv_def::*;

// the decoder and the encoder hand these a whole 8x8 block, so a row is
// exactly one 128-bit vector
#[inline(always)]
unsafe fn clip_row(s: *const s16, mid: int16x8_t, max: int16x8_t) -> int16x8_t {
    // the saturating add stands in for the scalar path's promotion to int:
    // both leave the sum below zero, within range, or above max_val
    let v = vqaddq_s16(vld1q_s16(s), mid);
    vminq_s16(vmaxq_s16(v, vdupq_n_s16(0)), max)
}

pub unsafe fn oapv_blk_to_pic_16_neon(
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
        oapv_blk_to_pic_16(w, h, blk, blk_s, pic, pic_x, pic_s, bd);
        return;
    }
    let s = blk as *const s16;
    let d = pic as *mut u8;
    let mid = vdupq_n_s16((1 << (bd - 1)) as s16);
    let max = vdupq_n_s16(((1 << bd) - 1) as s16);
    for j in 0..h as isize {
        let v = clip_row(s.offset(j * 8), mid, max);
        vst1q_s16(d.offset(j * pic_s as isize) as *mut s16, v);
    }
}

pub unsafe fn oapv_blk_to_pic_p21x_y_neon(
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
        oapv_blk_to_pic_p21x_y(w, h, blk, blk_s, pic, pic_x, pic_s, bd);
        return;
    }
    let s = blk as *const s16;
    let d = pic as *mut u8;
    let mid = vdupq_n_s16((1 << (bd - 1)) as s16);
    let max = vdupq_n_s16(((1 << bd) - 1) as s16);
    let cnt = vdupq_n_s16((16 - bd) as s16);
    for j in 0..h as isize {
        let v = vshlq_s16(clip_row(s.offset(j * 8), mid, max), cnt);
        vst1q_s16(d.offset(j * pic_s as isize) as *mut s16, v);
    }
}

pub unsafe fn oapv_blk_to_pic_p21x_uv_neon(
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
    const EVEN: [u16; 8] = [0xFFFF, 0, 0xFFFF, 0, 0xFFFF, 0, 0xFFFF, 0];
    let s = blk as *const s16;
    let p = (pic as *mut u16).offset(pic_x as isize) as *mut u8;
    let mid = vdupq_n_s16((1 << (bd - 1)) as s16);
    let max = vdupq_n_s16(((1 << bd) - 1) as s16);
    let cnt = vdupq_n_s16((16 - bd) as s16);
    let m_even = vld1q_u16(EVEN.as_ptr());
    let m_odd = vmvnq_u16(m_even);
    for j in 0..h as isize {
        let d = p.offset(j * pic_s as isize) as *mut s16;
        let v = vshlq_s16(clip_row(s.offset(j * 8), mid, max), cnt);
        // the other component sits between the samples of this one and has to
        // survive, so it is read back and put in place; the second window is
        // taken from d[7] to keep every access inside the range the block spans,
        // and both windows are read before either is written because they share
        // that sample
        let lo = vzip1q_s16(v, v);
        let hi = vzip2q_s16(v, v);
        let c0 = vld1q_s16(d);
        let c1 = vld1q_s16(d.add(7));
        vst1q_s16(d, vbslq_s16(m_even, lo, c0));
        vst1q_s16(d.add(7), vbslq_s16(m_odd, hi, c1));
    }
}
