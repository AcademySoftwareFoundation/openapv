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
use crate::oapv_util::oapv_clip3;

// compressing a 16-bit sample to 12 bits by the companding method
#[inline(always)]
pub fn oapv_comp_16c12(p16: i32) -> i32 {
    if p16 < 1024 {
        p16
    } else if p16 < 2048 {
        1024 + ((p16 - 1024) >> 1)
    } else if p16 < 4096 {
        1536 + ((p16 - 2048) >> 2)
    } else if p16 < 8192 {
        2048 + ((p16 - 4096) >> 3)
    } else if p16 < 16384 {
        2560 + ((p16 - 8192) >> 4)
    } else if p16 < 32768 {
        3072 + ((p16 - 16384) >> 5)
    } else {
        3584 + ((p16 - 32768) >> 6)
    }
}

// expanding a 12-bit sample to 16 bits by the companding method
#[inline(always)]
pub fn oapv_comp_12e16(p12: i32) -> i32 {
    if p12 < 1024 {
        p12
    } else if p12 < 1536 {
        1024 + ((p12 - 1024) << 1)
    } else if p12 < 2048 {
        2048 + ((p12 - 1536) << 2)
    } else if p12 < 2560 {
        4096 + ((p12 - 2048) << 3)
    } else if p12 < 3072 {
        8192 + ((p12 - 2560) << 4)
    } else if p12 < 3584 {
        16384 + ((p12 - 3072) << 5)
    } else {
        32768 + ((p12 - 3584) << 6)
    }
}

#[inline(always)]
unsafe fn next_row<T>(p: *mut T, stride: c_int) -> *mut T {
    (p as *mut u8).offset(stride as isize) as *mut T
}

pub unsafe fn oapv_blk_from_pic_16(w: c_int, h: c_int, pic: *mut c_void, _pic_x: c_int, pic_s: c_int, blk: *mut c_void, blk_s: c_int, _bd: c_int, mid_val: c_int) {
    let mut s = pic as *mut u16;
    let mut d = blk as *mut s16;
    for _ in 0..h {
        for i in 0..w as usize {
            *d.add(i) = (*s.add(i) as i32 - mid_val) as s16;
        }
        s = next_row(s, pic_s);
        d = next_row(d, blk_s);
    }
}

pub unsafe fn oapv_blk_from_pic_16C12(w: c_int, h: c_int, pic: *mut c_void, _pic_x: c_int, pic_s: c_int, blk: *mut c_void, blk_s: c_int, _bd: c_int, mid_val: c_int) {
    let mut s = pic as *mut u16;
    let mut d = blk as *mut s16;
    for _ in 0..h {
        for i in 0..w as usize {
            let p12 = oapv_comp_16c12(*s.add(i) as i32) as u16;
            *d.add(i) = (p12 as i32 - mid_val) as s16;
        }
        s = next_row(s, pic_s);
        d = next_row(d, blk_s);
    }
}

pub unsafe fn oapv_blk_from_pic_p21x_y(w: c_int, h: c_int, pic: *mut c_void, _pic_x: c_int, pic_s: c_int, blk: *mut c_void, blk_s: c_int, bd: c_int, mid_val: c_int) {
    let mut s = pic as *mut u16;
    let mut d = blk as *mut s16;
    let shift_pic_bits = 16 - bd;
    for _ in 0..h {
        for i in 0..w as usize {
            *d.add(i) = (((*s.add(i)) >> shift_pic_bits) as s16 as i32 - mid_val) as s16;
        }
        s = next_row(s, pic_s);
        d = next_row(d, blk_s);
    }
}

pub unsafe fn oapv_blk_from_pic_p21x_uv(w: c_int, h: c_int, pic: *mut c_void, pic_x: c_int, pic_s: c_int, blk: *mut c_void, blk_s: c_int, bd: c_int, mid_val: c_int) {
    let mut s = (pic as *mut u16).offset(pic_x as isize);
    let mut d = blk as *mut s16;
    let shift_pic_bits = 16 - bd;
    for _ in 0..h {
        for i in 0..w as usize {
            *d.add(i) = (((*s.add(i * 2)) >> shift_pic_bits) as s16 as i32 - mid_val) as s16;
        }
        s = next_row(s, pic_s);
        d = next_row(d, blk_s);
    }
}

pub unsafe fn oapv_blk_to_pic_16(w: c_int, h: c_int, blk: *mut c_void, blk_s: c_int, pic: *mut c_void, _pic_x: c_int, pic_s: c_int, bd: c_int) {
    let max_val = (1 << bd) - 1;
    let mid_val = 1 << (bd - 1);
    let mut s = blk as *mut s16;
    let mut d = pic as *mut u16;
    for _ in 0..h {
        for i in 0..w as usize {
            *d.add(i) = oapv_clip3(0, max_val, *s.add(i) as i32 + mid_val) as u16;
        }
        s = next_row(s, blk_s);
        d = next_row(d, pic_s);
    }
}

pub unsafe fn oapv_blk_to_pic_12E16(w: c_int, h: c_int, blk: *mut c_void, blk_s: c_int, pic: *mut c_void, _pic_x: c_int, pic_s: c_int, bd: c_int) {
    let max_val = (1 << bd) - 1;
    let mid_val = 1 << (bd - 1);
    let mut s = blk as *mut s16;
    let mut d = pic as *mut u16;
    for _ in 0..h {
        for i in 0..w as usize {
            let p12 = oapv_clip3(0, max_val, *s.add(i) as i32 + mid_val) as u16;
            *d.add(i) = oapv_comp_12e16(p12 as i32) as u16;
        }
        s = next_row(s, blk_s);
        d = next_row(d, pic_s);
    }
}

pub unsafe fn oapv_blk_to_pic_p21x_y(w: c_int, h: c_int, blk: *mut c_void, blk_s: c_int, pic: *mut c_void, _pic_x: c_int, pic_s: c_int, bd: c_int) {
    let max_val = (1 << bd) - 1;
    let mid_val = 1 << (bd - 1);
    let mut s = blk as *mut s16;
    let mut d = pic as *mut u16;
    let shift_pic_bits = 16 - bd;
    for _ in 0..h {
        for i in 0..w as usize {
            *d.add(i) = (oapv_clip3(0, max_val, *s.add(i) as i32 + mid_val) << shift_pic_bits) as u16;
        }
        s = next_row(s, blk_s);
        d = next_row(d, pic_s);
    }
}

// U and V share one interleaved plane, so 'pic' is advanced by 'pic_x' more
// to reach the sample of the component
pub unsafe fn oapv_blk_to_pic_p21x_uv(w: c_int, h: c_int, blk: *mut c_void, blk_s: c_int, pic: *mut c_void, pic_x: c_int, pic_s: c_int, bd: c_int) {
    let max_val = (1 << bd) - 1;
    let mid_val = 1 << (bd - 1);
    let mut s = blk as *mut s16;
    let mut d = (pic as *mut u16).offset(pic_x as isize);
    let shift_pic_bits = 16 - bd;
    for _ in 0..h {
        for i in 0..w as usize {
            *d.add(i * 2) = ((oapv_clip3(0, max_val, *s.add(i) as i32 + mid_val) as u16 as i32) << shift_pic_bits) as u16;
        }
        s = next_row(s, blk_s);
        d = next_row(d, pic_s);
    }
}
