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

// helper macros and inline functions of oapv_util.h, and oapv_util.c

use core::ffi::{c_int, c_void};

use crate::oapv_def::*;

pub fn max_quant(bd: i32) -> i32 {
    63 + (bd - 10) * 6
}

pub fn oapv_min(a: i32, b: i32) -> i32 {
    if a < b { a } else { b }
}

pub fn oapv_max(a: i32, b: i32) -> i32 {
    if a > b { a } else { b }
}

pub fn oapv_abs32(a: i32) -> i32 {
    (a ^ (a >> 31)).wrapping_sub(a >> 31)
}

pub fn oapv_abs16(a: i32) -> i32 {
    (a ^ (a >> 15)).wrapping_sub(a >> 15)
}

pub fn oapv_clip3(min: i32, max: i32, val: i32) -> i32 {
    oapv_max(min, oapv_min(max, val))
}

pub fn oapv_set_sign(val: i32, sign: i32) -> i32 {
    if sign != 0 { val.wrapping_neg() } else { val }
}

pub fn oapv_set_sign16(val: i32, sign: i32) -> i32 {
    (val ^ (((sign << 15) as i16 as i32) >> 15)).wrapping_add(sign)
}

pub fn oapv_get_sign32(val: i32) -> i32 {
    (val >> 31) & 1
}

pub fn oapv_get_sign16(val: i32) -> i32 {
    (val >> 15) & 1
}

pub fn oapv_align_value(val: i32, align: i32) -> i32 {
    (val + align - 1) / align * align
}

pub fn oapv_div_round_up(n: i32, d: i32) -> i32 {
    (n + d - 1) / d
}

pub fn kparam_dc_of(level: i32) -> i32 {
    oapv_min(level >> 1, OAPV_KPARAM_DC_MAX)
}

pub fn kparam_ac_of(level: i32) -> i32 {
    oapv_min(level >> 2, OAPV_KPARAM_AC_MAX)
}

pub fn kparam_run_of(run: i32) -> i32 {
    oapv_min(run >> 2, OAPV_KPARAM_RUN_MAX)
}

pub fn cs_set(f: i32, bit: i32, e: i32) -> i32 {
    (e << 14) | (bit << 8) | f
}

pub fn chroma_format_idc_to_color_format(cfi: i32) -> i32 {
    match cfi {
        0 => OAPV_CF_YCBCR400,
        1 => OAPV_CF_YCBCR420,
        2 => OAPV_CF_YCBCR422,
        3 => OAPV_CF_YCBCR444,
        _ => OAPV_CF_YCBCR4444,
    }
}

pub fn color_format_to_chroma_format_idc(cf: i32) -> i32 {
    match cf {
        OAPV_CF_PLANAR2 => 2,
        OAPV_CF_YCBCR400 => 0,
        OAPV_CF_YCBCR420 => 1,
        OAPV_CF_YCBCR422 => 2,
        OAPV_CF_YCBCR444 => 3,
        _ => 4,
    }
}

pub fn get_chroma_sft_w(cfi: i32) -> i32 {
    if cfi == 0 || cfi == 1 || cfi == 2 { 1 } else { 0 }
}

pub fn get_chroma_sft_h(cfi: i32) -> i32 {
    if cfi == 0 || cfi == 1 { 1 } else { 0 }
}

pub fn get_num_comp(cfi: i32) -> i32 {
    match cfi {
        0 => 1,
        4 => 4,
        _ => 3,
    }
}

pub fn is_unconst_profile(idc: i32) -> bool {
    match idc {
        OAPV_PROFILE_422_10_UNCONST
        | OAPV_PROFILE_422_12_UNCONST
        | OAPV_PROFILE_444_10_UNCONST
        | OAPV_PROFILE_444_12_UNCONST
        | OAPV_PROFILE_4444_10_UNCONST
        | OAPV_PROFILE_4444_12_UNCONST
        | OAPV_PROFILE_400_10_UNCONST => true,
        _ => false,
    }
}

pub fn oapv_validate_tile_topology(profile_idc: i32, tile_cols: i32, tile_rows: i32, num_tiles: Option<&mut i32>) -> i32 {
    let unconst = is_unconst_profile(profile_idc);
    if tile_cols < 1 || (!unconst && tile_cols > OAPV_MAX_TILE_COLS) {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    if tile_rows < 1 || (!unconst && tile_rows > OAPV_MAX_TILE_ROWS) {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    // cols and rows can be up to 2^20 each for UNCONST profiles
    let n = tile_cols as i64 * tile_rows as i64;
    if n > if unconst { i32::MAX as i64 } else { OAPV_MAX_TILES as i64 } {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    if let Some(p) = num_tiles {
        *p = n as i32;
    }
    OAPV_OK
}

pub fn oapv_validate_payload_bounds(remaining: u64, header: u64, payload: u64) -> i32 {
    if remaining < header || payload > remaining - header {
        return OAPV_ERR_MALFORMED_BITSTREAM;
    }
    OAPV_OK
}

// float to integer conversions as a C cast compiles on the target: x86 gives
// the "integer indefinite" value for NaN and out-of-range input, others
// saturate as Rust does
#[inline(always)]
pub fn c_f64_to_i32(v: f64) -> i32 {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if !(v > -2147483649.0 && v < 2147483648.0) {
            return i32::MIN;
        }
    }
    v as i32
}

#[inline(always)]
pub fn c_f64_to_i64(v: f64) -> i64 {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if !(v >= -9223372036854775808.0 && v < 9223372036854775808.0) {
            return i64::MIN;
        }
    }
    v as i64
}

#[inline(always)]
pub fn c_f32_to_i32(v: f32) -> i32 {
    c_f64_to_i32(v as f64)
}

extern "C" {
    fn pow(x: f64, y: f64) -> f64;
}

// the C library pow(); going through an opaque pointer keeps the compiler from
// replacing pow(2, y) with exp2(), whose result can differ in the last bit
pub fn c_pow(x: f64, y: f64) -> f64 {
    let f: unsafe extern "C" fn(f64, f64) -> f64 = core::hint::black_box(pow);
    unsafe { f(x, y) }
}

#[inline(always)]
pub unsafe fn imgb_addref(imgb: *mut oapv_imgb_t) {
    if let Some(f) = (*imgb).addref {
        f(imgb);
    }
}

#[inline(always)]
pub unsafe fn imgb_release(imgb: *mut oapv_imgb_t) {
    if let Some(f) = (*imgb).release {
        f(imgb);
    }
}

/*****************************************************************************
 * MD5
 *****************************************************************************/
struct oapv_md5_t {
    h: [u32; 4],
    msg: [u8; 64],
    bits: [u32; 2],
}

#[inline(always)]
fn le32_read(p: &[u8]) -> u32 {
    u32::from_le_bytes([p[0], p[1], p[2], p[3]])
}

fn md5_trans(buf: &mut [u32; 4], msg: &[u8]) {
    const S: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];
    let mut blk = [0u32; 16];
    for (i, b) in blk.iter_mut().enumerate() {
        *b = le32_read(&msg[i * 4..]);
    }
    let (mut a, mut b, mut c, mut d) = (buf[0], buf[1], buf[2], buf[3]);
    for i in 0..64 {
        let (f, g) = match i / 16 {
            0 => (d ^ (b & (c ^ d)), i),
            1 => (c ^ (d & (b ^ c)), (5 * i + 1) % 16),
            2 => (b ^ c ^ d, (3 * i + 5) % 16),
            _ => (c ^ (b | !d), (7 * i) % 16),
        };
        let t = a.wrapping_add(f).wrapping_add(blk[g]).wrapping_add(K[i]);
        let t = t.rotate_left(S[i / 16][i % 4]).wrapping_add(b);
        a = d;
        d = c;
        c = b;
        b = t;
    }
    buf[0] = buf[0].wrapping_add(a);
    buf[1] = buf[1].wrapping_add(b);
    buf[2] = buf[2].wrapping_add(c);
    buf[3] = buf[3].wrapping_add(d);
}

impl oapv_md5_t {
    fn new() -> Self {
        oapv_md5_t { h: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476], msg: [0; 64], bits: [0; 2] }
    }

    fn update(&mut self, buf: &[u8]) {
        let len = buf.len() as u32;
        let mut idx = ((self.bits[0] >> 3) & 0x3f) as usize;
        self.bits[0] = self.bits[0].wrapping_add(len << 3);
        if self.bits[0] < (len << 3) {
            self.bits[1] = self.bits[1].wrapping_add(1);
        }
        self.bits[1] = self.bits[1].wrapping_add(len >> 29);
        let part_len = 64 - idx;
        let mut i = 0usize;
        if buf.len() >= part_len {
            self.msg[idx..].copy_from_slice(&buf[..part_len]);
            md5_trans(&mut self.h, &self.msg);
            i = part_len;
            while i + 63 < buf.len() {
                md5_trans(&mut self.h, &buf[i..i + 64]);
                i += 64;
            }
            idx = 0;
        }
        let rest = buf.len() - i;
        self.msg[idx..idx + rest].copy_from_slice(&buf[i..]);
    }

    fn update_16(&mut self, buf: &[u16]) {
        let mut t = [0u8; 1024];
        for chunk in buf.chunks(512) {
            for (j, v) in chunk.iter().enumerate() {
                t[j * 2..j * 2 + 2].copy_from_slice(&v.to_le_bytes());
            }
            self.update(&t[..chunk.len() * 2]);
        }
    }

    fn finish(&mut self, digest: &mut [u8; 16]) {
        let mut cnt = ((self.bits[0] >> 3) & 0x3F) as usize;
        self.msg[cnt] = 0x80;
        cnt += 1;
        let left = 64 - cnt;
        if left < 8 {
            self.msg[cnt..].fill(0);
            md5_trans(&mut self.h, &self.msg);
            self.msg[..56].fill(0);
        } else {
            self.msg[cnt..56].fill(0);
        }
        self.msg[56..60].copy_from_slice(&self.bits[0].to_le_bytes());
        self.msg[60..64].copy_from_slice(&self.bits[1].to_le_bytes());
        md5_trans(&mut self.h, &self.msg);
        for i in 0..4 {
            digest[i * 4..i * 4 + 4].copy_from_slice(&self.h[i].to_le_bytes());
        }
    }
}

static uuid_frm_hash: [u8; 16] =
    [0xf8, 0x72, 0x1b, 0x3e, 0xcd, 0xee, 0x47, 0x21, 0x98, 0x0d, 0x9b, 0x9e, 0x39, 0x20, 0x28, 0x49];

pub unsafe fn oapv_imgb_is_valid(imgb: *mut oapv_imgb_t) -> c_int {
    if imgb.is_null() {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    let imgb = &*imgb;
    if imgb.np < 1 || imgb.np > OAPV_MAX_CC as i32 {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    for i in 0..imgb.np as usize {
        if imgb.a[i].is_null() {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
        if imgb.aw[i] < 0 || (imgb.s[i] as i64) < imgb.aw[i] as i64 * 2 {
            return OAPV_ERR_INVALID_WIDTH;
        }
        if imgb.ah[i] < 0 || (imgb.bsize[i] as i64) < imgb.ah[i] as i64 * imgb.s[i] as i64 {
            return OAPV_ERR_INVALID_HEIGHT;
        }
    }
    OAPV_OK
}

pub unsafe fn oapv_imgb_set_md5(imgb: *mut oapv_imgb_t) -> c_int {
    let ret = oapv_imgb_is_valid(imgb);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let imgb = &mut *imgb;
    let b_depth = OAPV_CS_GET_BYTE_DEPTH(imgb.cs);
    let cfi = color_format_to_chroma_format_idc(OAPV_CS_GET_FORMAT(imgb.cs));
    let aw = oapv_align_value(imgb.w[0], OAPV_MB_W);
    let ah = oapv_align_value(imgb.h[0], OAPV_MB_H);

    imgb.hash = [[0; 16]; OAPV_MAX_CC];
    for i in 0..imgb.np as usize {
        let w = aw >> if i > 0 { get_chroma_sft_w(cfi) } else { 0 };
        let h = ah >> if i > 0 { get_chroma_sft_h(cfi) } else { 0 };
        let mut md5 = oapv_md5_t::new();
        for j in 0..h.max(0) as isize {
            let row = (imgb.a[i] as *const u8).offset(j * imgb.s[i] as isize);
            if b_depth >= 2 {
                md5.update_16(core::slice::from_raw_parts(row as *const u16, w.max(0) as usize));
            } else {
                md5.update(core::slice::from_raw_parts(row, w.max(0) as usize));
            }
        }
        md5.finish(&mut imgb.hash[i]);
    }
    OAPV_OK
}

pub unsafe fn oapv_imgb_clr_md5(imgb: *mut oapv_imgb_t) {
    (*imgb).hash = [[0; 16]; OAPV_MAX_CC];
}

pub unsafe fn oapv_set_md5_pld(mid: oapvm_t, group_id: c_int, rec: *mut oapv_imgb_t) -> c_int {
    let ret = oapv_imgb_set_md5(rec);
    if OAPV_FAILED(ret) {
        return ret;
    }
    let mctx = crate::oapv_metadata::oapvm_id_to_ctx(mid);
    if mctx.is_null() {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    let np = (*rec).np as usize;
    let size = 16 * np + 16;
    let mdp_data = crate::oapv_port::ops_malloc(&(*mctx).ops_mem, size) as *mut u8;
    if mdp_data.is_null() {
        return OAPV_ERR_OUT_OF_MEMORY;
    }
    let data = core::slice::from_raw_parts_mut(mdp_data, size);
    data[..16].copy_from_slice(&uuid_frm_hash);
    for i in 0..np {
        data[(i + 1) * 16..(i + 2) * 16].copy_from_slice(&(*rec).hash[i]);
    }
    let ret = crate::oapv_metadata::meta_set(mid, group_id, OAPV_METADATA_USER_DEFINED, mdp_data as *mut c_void, size as c_int);
    crate::oapv_port::ops_free(&(*mctx).ops_mem, mdp_data as *mut c_void);
    if OAPV_FAILED(ret) {
        return ret;
    }
    OAPV_OK
}

// bit 0: SSE4.1, bit 1: AVX, bit 2: AVX2
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub fn oapv_check_cpu_info_x86() -> c_int {
    let sse = std::arch::is_x86_feature_detected!("sse4.1") as c_int;
    let avx = std::arch::is_x86_feature_detected!("avx") as c_int;
    let avx2 = (avx != 0 && std::arch::is_x86_feature_detected!("avx2")) as c_int;
    (avx2 << 2) | (avx << 1) | sse
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_known_answers() {
        let mut d = [0u8; 16];
        let mut m = oapv_md5_t::new();
        m.update(b"");
        m.finish(&mut d);
        assert_eq!(d, [0xd4, 0x1d, 0x8c, 0xd9, 0x8f, 0x00, 0xb2, 0x04, 0xe9, 0x80, 0x09, 0x98, 0xec, 0xf8, 0x42, 0x7e]);
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
        let mut one = [0u8; 16];
        let mut m = oapv_md5_t::new();
        m.update(&data);
        m.finish(&mut one);
        let mut parts = [0u8; 16];
        let mut m = oapv_md5_t::new();
        for c in data.chunks(37) {
            m.update(c);
        }
        m.finish(&mut parts);
        assert_eq!(one, parts);
        let mut m = oapv_md5_t::new();
        m.update(b"The quick brown fox jumps over the lazy dog");
        m.finish(&mut d);
        assert_eq!(d, [0x9e, 0x10, 0x7d, 0x9d, 0x37, 0x2b, 0xb6, 0x82, 0x6b, 0xd8, 0x1d, 0x35, 0x42, 0xa4, 0x19, 0xd6]);
    }

    #[test]
    fn c_casts() {
        assert_eq!(c_f64_to_i32(1.9), 1);
        assert_eq!(c_f64_to_i32(-1.9), -1);
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        {
            assert_eq!(c_f64_to_i32(f64::NAN), i32::MIN);
            assert_eq!(c_f64_to_i32(3e9), i32::MIN);
            assert_eq!(c_f64_to_i64(f64::INFINITY), i64::MIN);
        }
    }
}
