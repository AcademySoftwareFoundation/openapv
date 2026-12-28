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

use crate::oapv_def::*;
use crate::oapv_port::oapv_get_num_cpu_cores;
use crate::oapv_util::*;
use core::ffi::{c_char, c_int, c_long};
use std::ffi::CStr;

extern "C" {
    fn strtol(s: *const c_char, endp: *mut *mut c_char, base: c_int) -> c_long;
    fn strtof(s: *const c_char, endp: *mut *mut c_char) -> f32;
    fn sscanf(s: *const c_char, fmt: *const c_char, ...) -> c_int;
}

#[cfg(any(target_os = "linux", target_os = "android"))]
extern "C" {
    #[link_name = "__errno_location"]
    fn errno_ptr() -> *mut c_int;
}
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
extern "C" {
    #[link_name = "__error"]
    fn errno_ptr() -> *mut c_int;
}
#[cfg(windows)]
extern "C" {
    #[link_name = "_errno"]
    fn errno_ptr() -> *mut c_int;
}

const ERANGE: c_int = 34;

unsafe fn set_errno(v: c_int) {
    *errno_ptr() = v;
}

unsafe fn get_errno() -> c_int {
    *errno_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn oapve_param_default(param: *mut oapve_param_t) -> c_int {
    ffi_api!(
        {
            if param.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            core::ptr::write_bytes(param as *mut u8, 0, core::mem::size_of::<oapve_param_t>());
            let p = &mut *param;
            p.preset = OAPV_PRESET_DEFAULT;
            p.qp = OAPVE_PARAM_QP_AUTO as u8;
            p.qp_offset_c1 = 0;
            p.qp_offset_c2 = 0;
            p.qp_offset_c3 = 0;
            p.tile_w = 16 * OAPV_MB_W;
            p.tile_h = 16 * OAPV_MB_H;
            p.profile_idc = OAPV_PROFILE_422_10;
            p.level_idc = OAPVE_PARAM_LEVEL_IDC_AUTO;
            p.band_idc = OAPVE_PARAM_BAND_IDC_AUTO;
            p.use_q_matrix = 0;
            for c in 0..OAPV_MAX_CC {
                for i in 0..OAPV_BLK_D {
                    p.q_matrix[c][i] = 16;
                }
            }
            p.color_description_present_flag = 0;
            p.color_primaries = 2;
            p.transfer_characteristics = 2;
            p.matrix_coefficients = 2;
            p.full_range_flag = 0;
            OAPV_OK
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

fn get_ival_from_skey(dict: &[(&str, i32)], skey: &[u8]) -> Option<i32> {
    dict.iter().find(|(k, _)| k.as_bytes() == skey).map(|&(_, v)| v)
}

// strtol on a NUL-terminated buffer; returns (value truncated as C does, rest)
unsafe fn c_strtol(s: *const c_char) -> (c_long, *const c_char) {
    let mut end: *mut c_char = core::ptr::null_mut();
    let v = strtol(s, &mut end, 10);
    (v, end)
}

unsafe fn c_strtof(s: *const c_char) -> (f32, *const c_char) {
    let mut end: *mut c_char = core::ptr::null_mut();
    let v = strtof(s, &mut end);
    (v, end)
}

// first token of strtok(s, delim), NUL-terminated
fn first_token(s: &[u8], delim: &[u8]) -> Option<Vec<u8>> {
    let beg = s.iter().position(|c| !delim.contains(c))?;
    let rest = &s[beg..];
    let len = rest.iter().position(|c| delim.contains(c)).unwrap_or(rest.len());
    let mut t = rest[..len].to_vec();
    t.push(0);
    Some(t)
}

unsafe fn kbps_str_to_int(s: &[u8]) -> c_int {
    let units: [(&[u8], &[u8], f64); 3] = [(b"Kk", b"Kk ", 1.0), (b"Mm", b"Mm ", 1000.0), (b"Gg", b"Gg ", 1000000.0)];
    for (chars, delim, scale) in units {
        if !s.iter().any(|c| chars.contains(c)) {
            continue;
        }
        let tok = match first_token(s, delim) {
            Some(t) => t,
            None => return -1,
        };
        set_errno(0);
        let (fval, end) = c_strtof(tok.as_ptr() as *const c_char);
        if end == tok.as_ptr() as *const c_char || *end != 0 || get_errno() == ERANGE {
            return -1;
        }
        let v = if scale == 1.0 { fval as f64 } else { fval as f64 * scale };
        if !(v >= 0.0 && v <= i32::MAX as f64) {
            return -1;
        }
        return v as c_int;
    }
    let mut buf = s.to_vec();
    buf.push(0);
    set_errno(0);
    let (val, end) = c_strtol(buf.as_ptr() as *const c_char);
    if end == buf.as_ptr() as *const c_char
        || *end != 0
        || get_errno() == ERANGE
        || val < i32::MIN as c_long
        || val > i32::MAX as c_long
    {
        return -1;
    }
    val as c_int
}

unsafe fn get_q_matrix(s: *const c_char, q_matrix: &mut [u8; OAPV_BLK_D]) -> c_int {
    let mut qstr = s;
    let mut qcnt = 0usize;
    while *qstr != 0 && qcnt < OAPV_BLK_D {
        let (v, left) = c_strtol(qstr);
        let t0 = v as c_int;
        if !(1..=255).contains(&t0) {
            return -1;
        }
        q_matrix[qcnt] = t0 as u8;
        qstr = left;
        qcnt += 1;
    }
    if qcnt != OAPV_BLK_D {
        return -1;
    }
    0
}

unsafe fn get_integer(s: *const c_char) -> Option<c_int> {
    let (v, left) = c_strtol(s);
    if *left != 0 {
        None
    } else {
        Some(v as c_int)
    }
}

unsafe fn get_float(s: *const c_char) -> Option<f32> {
    let (v, left) = c_strtof(s);
    if *left != 0 {
        None
    } else {
        Some(v)
    }
}

macro_rules! int_or {
    ($s:expr, $err:expr) => {
        match get_integer($s) {
            Some(v) => v,
            None => return $err,
        }
    };
}

unsafe fn param_parse(param: &mut oapve_param_t, name: *const c_char, value: *const c_char) -> c_int {
    let mut name = CStr::from_ptr(name).to_bytes();
    let vbytes = CStr::from_ptr(value).to_bytes();
    let norm;
    if name.len() >= 2 && name[0] == b'-' && name[1] == b'-' {
        name = &name[2..];
    }
    if name.len() + 1 < 64 && name.contains(&b'_') {
        norm = name.iter().map(|&c| if c == b'_' { b'-' } else { c }).collect::<Vec<u8>>();
        name = &norm;
    }

    let set_dict = |dict: &[(&str, i32)]| get_ival_from_skey(dict, vbytes);

    match name {
        b"profile" => match set_dict(oapv_param_opts_profile) {
            Some(v) => param.profile_idc = v,
            None => return OAPV_ERR_INVALID_PROFILE,
        },
        b"level" => {
            if vbytes == b"auto" {
                param.level_idc = OAPVE_PARAM_LEVEL_IDC_AUTO;
            } else {
                let tf0 = match get_float(value) {
                    Some(v) => v,
                    None => return OAPV_ERR_INVALID_LEVEL,
                };
                const LV: [f32; 14] = [1.0, 1.1, 2.0, 2.1, 3.0, 3.1, 4.0, 4.1, 5.0, 5.1, 6.0, 6.1, 7.0, 7.1];
                if LV.contains(&tf0) {
                    param.level_idc = OAPV_LEVEL_TO_LEVEL_IDC(tf0);
                } else {
                    return OAPV_ERR_INVALID_LEVEL;
                }
            }
        }
        b"band" => {
            if vbytes == b"auto" {
                param.band_idc = OAPVE_PARAM_BAND_IDC_AUTO;
            } else {
                let ti0 = int_or!(value, OAPV_ERR_INVALID_BAND);
                if !(0..=3).contains(&ti0) {
                    return OAPV_ERR_INVALID_BAND;
                }
                param.band_idc = ti0;
            }
        }
        b"preset" => match set_dict(oapv_param_opts_preset) {
            Some(v) => param.preset = v,
            None => return OAPV_ERR_INVALID_ARGUMENT,
        },
        b"width" => {
            let ti0 = int_or!(value, OAPV_ERR_INVALID_WIDTH);
            if ti0 <= 0 {
                return OAPV_ERR_INVALID_WIDTH;
            }
            param.w = ti0;
        }
        b"height" => {
            let ti0 = int_or!(value, OAPV_ERR_INVALID_HEIGHT);
            if ti0 <= 0 {
                return OAPV_ERR_INVALID_HEIGHT;
            }
            param.h = ti0;
        }
        b"fps" => {
            if vbytes.contains(&b'/') {
                let mut num: c_int = 0;
                let mut den: c_int = 0;
                let n = sscanf(value, b"%d/%d\0".as_ptr() as *const c_char, &mut num as *mut c_int, &mut den as *mut c_int);
                if n != 2 || num <= 0 || den <= 0 {
                    return OAPV_ERR_INVALID_FPS;
                }
                param.fps_num = num;
                param.fps_den = den;
            } else if vbytes.contains(&b'.') {
                let tf0 = match get_float(value) {
                    Some(v) => v,
                    None => return OAPV_ERR_INVALID_FPS,
                };
                if !(tf0 > 0.0f32) || tf0 > i32::MAX as f32 / 10000.0f32 {
                    return OAPV_ERR_INVALID_FPS;
                }
                param.fps_num = c_f32_to_i32(tf0 * 10000.0f32);
                param.fps_den = 10000;
            } else {
                let ti0 = int_or!(value, OAPV_ERR_INVALID_FPS);
                if ti0 <= 0 {
                    return OAPV_ERR_INVALID_FPS;
                }
                param.fps_num = ti0;
                param.fps_den = 1;
            }
        }
        b"qp" => {
            if vbytes == b"auto" {
                param.qp = OAPVE_PARAM_QP_AUTO as u8;
                param.rc_type = OAPV_RC_ABR;
            } else {
                let ti0 = int_or!(value, OAPV_ERR_INVALID_QP);
                if ti0 < MIN_QUANT || ti0 > MAX_QUANT(12) {
                    return OAPV_ERR_INVALID_QP;
                }
                param.qp = ti0 as u8;
                param.rc_type = OAPV_RC_CQP;
            }
        }
        b"qp-offset-c1" => param.qp_offset_c1 = int_or!(value, OAPV_ERR_INVALID_QP) as i8,
        b"qp-offset-c2" => param.qp_offset_c2 = int_or!(value, OAPV_ERR_INVALID_QP) as i8,
        b"qp-offset-c3" => param.qp_offset_c3 = int_or!(value, OAPV_ERR_INVALID_QP) as i8,
        b"bitrate" => {
            if vbytes.len() + 1 > 64 {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            param.bitrate = kbps_str_to_int(vbytes);
            if param.bitrate <= 0 {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            param.rc_type = OAPV_RC_ABR;
        }
        b"q-matrix-c0" | b"q-matrix-c1" | b"q-matrix-c2" | b"q-matrix-c3" => {
            let c = match name[10] {
                b'0' => Y_C,
                b'1' => U_C,
                b'2' => V_C,
                _ => X_C,
            };
            let mut q = [0u8; OAPV_BLK_D];
            if get_q_matrix(value, &mut q) != 0 {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            param.q_matrix[c] = q;
            param.use_q_matrix = 1;
        }
        b"tile-w" => {
            let ti0 = int_or!(value, OAPV_ERR_INVALID_ARGUMENT);
            if ti0 < OAPV_MB_W || (ti0 & (OAPV_MB_W - 1)) != 0 {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            param.tile_w = ti0;
        }
        b"tile-h" => {
            let ti0 = int_or!(value, OAPV_ERR_INVALID_ARGUMENT);
            if ti0 < OAPV_MB_H || (ti0 & (OAPV_MB_H - 1)) != 0 {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            param.tile_h = ti0;
        }
        b"color-primaries" => match set_dict(oapv_param_opts_color_primaries) {
            Some(v) => {
                param.color_primaries = v as u8;
                param.color_description_present_flag = 1;
            }
            None => return OAPV_ERR_INVALID_ARGUMENT,
        },
        b"color-transfer" => match set_dict(oapv_param_opts_color_transfer) {
            Some(v) => {
                param.transfer_characteristics = v as u8;
                param.color_description_present_flag = 1;
            }
            None => return OAPV_ERR_INVALID_ARGUMENT,
        },
        b"color-matrix" => match set_dict(oapv_param_opts_color_matrix) {
            Some(v) => {
                param.matrix_coefficients = v as u8;
                param.color_description_present_flag = 1;
            }
            None => return OAPV_ERR_INVALID_ARGUMENT,
        },
        b"color-range" => match set_dict(oapv_param_opts_color_range) {
            Some(v) => {
                param.full_range_flag = v;
                param.color_description_present_flag = 1;
            }
            None => return OAPV_ERR_INVALID_ARGUMENT,
        },
        _ => return OAPV_ERR_UNSUPPORTED,
    }
    OAPV_OK
}

#[no_mangle]
pub unsafe extern "C" fn oapve_param_parse(param: *mut oapve_param_t, name: *const c_char, value: *const c_char) -> c_int {
    ffi_api!(
        {
            if param.is_null() || name.is_null() || value.is_null() || *value == 0 {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            param_parse(&mut *param, name, value)
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}

const MAX_LEVEL_NUM: usize = 14;
const MAX_BAND_NUM: usize = 4;

static LEVEL_AVAIL: [f32; MAX_LEVEL_NUM] = [1.0, 1.1, 2.0, 2.1, 3.0, 3.1, 4.0, 4.1, 5.0, 5.1, 6.0, 6.1, 7.0, 7.1];

fn level_idc_to_level_idx(level_idc: i32) -> i32 {
    for (i, &l) in LEVEL_AVAIL.iter().enumerate() {
        if level_idc == OAPV_LEVEL_TO_LEVEL_IDC(l) {
            return i as i32;
        }
    }
    OAPV_ERR_INVALID_LEVEL
}

static MAX_CODED_DATA_RATE: [[i32; MAX_BAND_NUM]; MAX_LEVEL_NUM] = [
    [8000, 11000, 15000, 23000],
    [16000, 21000, 30000, 45000],
    [39000, 54000, 76000, 114000],
    [78000, 108000, 152000, 227000],
    [114000, 159000, 222000, 333000],
    [227000, 317000, 444000, 666000],
    [455000, 637000, 892000, 1338000],
    [910000, 1274000, 1784000, 2675000],
    [1820000, 2548000, 3567000, 5350000],
    [3639000, 5095000, 7133000, 10699000],
    [7278000, 10189000, 14265000, 21397000],
    [14556000, 20378000, 28529000, 42793000],
    [29111000, 40756000, 57058000, 85586000],
    [58222000, 81511000, 114115000, 171172000],
];

static MAX_LUMA_SAMPLE_RATE: [u64; MAX_LEVEL_NUM] = [
    3041280,
    6082560,
    15667200,
    31334400,
    66846720,
    133693440,
    265420800,
    530841600,
    1061683200,
    2123366400,
    4777574400,
    8493465600,
    16986931200,
    33973862400,
];

fn enc_update_param_level_band(param: &mut oapve_param_t) -> c_int {
    let w = oapv_div_round_up(param.w, OAPV_MB_W).wrapping_mul(OAPV_MB_W);
    let h = oapv_div_round_up(param.h, OAPV_MB_H).wrapping_mul(OAPV_MB_H);

    if param.rc_type != OAPV_RC_CQP || param.level_idc == OAPVE_PARAM_LEVEL_IDC_AUTO {
        if !(param.fps_num > 0 && param.fps_den > 0) {
            return OAPV_ERR_INVALID_FPS;
        }
    }
    if !(param.band_idc == OAPVE_PARAM_BAND_IDC_AUTO || (param.band_idc >= 0 && param.band_idc < MAX_BAND_NUM as i32)) {
        return OAPV_ERR_INVALID_BAND;
    }
    // when fps is provided, find the lowest level allowing w * h * (fps_num / fps_den)
    let mut min_level_idx = 0usize;
    if param.fps_num > 0 && param.fps_den > 0 {
        // u128: exact comparison without overflow or floating-point rounding
        let rate = w as u128 * h as u128 * param.fps_num as u128;
        match MAX_LUMA_SAMPLE_RATE.iter().position(|&max| rate <= max as u128 * param.fps_den as u128) {
            Some(i) => min_level_idx = i,
            None => return OAPV_ERR_INVALID_LEVEL,
        }
    }

    if param.bitrate > 0 {
        if param.band_idc == OAPVE_PARAM_BAND_IDC_AUTO {
            let mut found = false;
            'outer: for i in min_level_idx..MAX_LEVEL_NUM {
                for j in 0..MAX_BAND_NUM {
                    if param.bitrate <= MAX_CODED_DATA_RATE[i][j] {
                        min_level_idx = i;
                        param.band_idc = j as i32;
                        found = true;
                        break 'outer;
                    }
                }
            }
            if !found {
                return OAPV_ERR_INVALID_LEVEL;
            }
        } else {
            let mut found = false;
            for i in min_level_idx..MAX_LEVEL_NUM {
                if param.bitrate <= MAX_CODED_DATA_RATE[i][param.band_idc as usize] {
                    min_level_idx = i;
                    found = true;
                    break;
                }
            }
            if !found {
                return OAPV_ERR_INVALID_LEVEL;
            }
        }
    } else if param.band_idc == OAPVE_PARAM_BAND_IDC_AUTO {
        param.band_idc = 2;
    }

    let min_level_idc = OAPV_LEVEL_TO_LEVEL_IDC(LEVEL_AVAIL[min_level_idx]);
    if param.level_idc == OAPVE_PARAM_LEVEL_IDC_AUTO {
        param.level_idc = min_level_idc;
    } else if param.level_idc < min_level_idc {
        return OAPV_ERR_INVALID_LEVEL;
    }
    OAPV_OK
}

fn enc_update_param_bitrate(param: &mut oapve_param_t) -> c_int {
    let level_idx = level_idc_to_level_idx(param.level_idc);
    if !(level_idx >= 0 && (level_idx as usize) < MAX_LEVEL_NUM) {
        return OAPV_ERR_INVALID_LEVEL;
    }
    if !(param.band_idc >= 0 && (param.band_idc as usize) < MAX_BAND_NUM) {
        return OAPV_ERR_INVALID_BAND;
    }
    let max_rate = MAX_CODED_DATA_RATE[level_idx as usize][param.band_idc as usize];
    if param.bitrate == 0 && param.rc_type == OAPV_RC_ABR {
        param.bitrate = max_rate;
    } else if param.bitrate > 0 && param.bitrate > max_rate {
        return OAPV_ERR_INVALID_LEVEL;
    }
    OAPV_OK
}

fn enc_update_param_tile(ctx: &mut oapve_ctx_t, i: usize) -> c_int {
    let param = &mut ctx.cdesc.param[i];
    if !(param.w > 0 && param.w <= (1 << 24) - 1) {
        return OAPV_ERR_INVALID_WIDTH;
    }
    if !(param.h > 0 && param.h <= (1 << 24) - 1) {
        return OAPV_ERR_INVALID_HEIGHT;
    }
    if (param.tile_w & (OAPV_MB_W - 1)) != 0 || (param.tile_h & (OAPV_MB_H - 1)) != 0 {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    let unconst = OAPV_PROFILE_IS_UNCONST(param.profile_idc);
    if unconst {
        if !(param.tile_w >= OAPV_MB_W && param.tile_h >= OAPV_MB_H) {
            return OAPV_ERR_INVALID_ARGUMENT;
        }
    } else if !(param.tile_w >= OAPV_MIN_TILE_W && param.tile_h >= OAPV_MIN_TILE_H) {
        return OAPV_ERR_INVALID_ARGUMENT;
    }

    let w = oapv_div_round_up(param.w, OAPV_MB_W) * OAPV_MB_W;
    let h = oapv_div_round_up(param.h, OAPV_MB_H) * OAPV_MB_H;
    if param.tile_w > w {
        param.tile_w = w;
    }
    if param.tile_h > h {
        param.tile_h = h;
    }
    if !unconst {
        param.tile_w = oapv_max(param.tile_w, OAPV_MIN_TILE_W);
        param.tile_h = oapv_max(param.tile_h, OAPV_MIN_TILE_H);
        if oapv_div_round_up(w, param.tile_w) > OAPV_MAX_TILE_COLS {
            param.tile_w = oapv_align_value(oapv_div_round_up(w, OAPV_MAX_TILE_COLS), OAPV_MB_W);
        }
        if oapv_div_round_up(h, param.tile_h) > OAPV_MAX_TILE_ROWS {
            param.tile_h = oapv_align_value(oapv_div_round_up(h, OAPV_MAX_TILE_ROWS), OAPV_MB_H);
        }
    }
    ctx.w = w;
    ctx.h = h;
    OAPV_OK
}

pub fn oapve_param_update(ctx: &mut oapve_ctx_t) -> c_int {
    let mut min_num_tiles = i32::MAX;
    if !(ctx.cdesc.max_num_frms >= 1 && ctx.cdesc.max_num_frms as usize <= OAPV_MAX_NUM_FRAMES) {
        return OAPV_ERR_INVALID_ARGUMENT;
    }
    for i in 0..ctx.cdesc.max_num_frms as usize {
        let ret = enc_update_param_tile(ctx, i);
        if ret != OAPV_OK {
            return ret;
        }
        let p = &mut ctx.cdesc.param[i];
        let num_tiles = oapv_div_round_up(ctx.w, p.tile_w).wrapping_mul(oapv_div_round_up(ctx.h, p.tile_h));
        min_num_tiles = oapv_min(min_num_tiles, num_tiles);
        if p.rc_type == OAPV_RC_CQP && p.qp as i32 == OAPVE_PARAM_QP_AUTO {
            p.rc_type = OAPV_RC_ABR;
        }
        let ret = enc_update_param_level_band(p);
        if ret != OAPV_OK {
            return ret;
        }
        let ret = enc_update_param_bitrate(p);
        if ret != OAPV_OK {
            return ret;
        }
    }
    if ctx.cdesc.threads == OAPV_CDESC_THREADS_AUTO {
        let num_cores = oapv_get_num_cpu_cores();
        ctx.threads = oapv_min(OAPV_MAX_THREADS, oapv_min(num_cores, min_num_tiles));
    } else {
        ctx.threads = ctx.cdesc.threads;
    }
    OAPV_OK
}

static FAMILY_INFO: [[i32; 2]; 6] = [
    [0, 38],
    [960 * 540, 72],
    [1280 * 720, 98],
    [1920 * 1080, 198],
    [2048 * 1080, 211],
    [3840 * 2160, 796],
];

fn get_key_bitrate(w: i32, h: i32) -> f32 {
    let wh = w as i64 * h as i64;
    let n = FAMILY_INFO.len();
    for idx in 0..n {
        if wh < FAMILY_INFO[idx][0] as i64 {
            let wh_hi = FAMILY_INFO[idx][0];
            let bit_hi = FAMILY_INFO[idx][1];
            let wh_lo = FAMILY_INFO[idx - 1][0];
            let bit_lo = FAMILY_INFO[idx - 1][1];
            let ratio = (bit_hi - bit_lo) as f32 / (wh_hi - wh_lo) as f32;
            return bit_lo as f32 + ratio * (wh - wh_lo as i64) as f32;
        }
    }
    let wh_hi = FAMILY_INFO[n - 1][0];
    let bit_hi = FAMILY_INFO[n - 1][1];
    bit_hi as f32 * (wh as f32 / wh_hi as f32)
}

#[no_mangle]
pub unsafe extern "C" fn oapve_family_bitrate(
    family: c_int,
    w: c_int,
    h: c_int,
    fps_num: c_int,
    fps_den: c_int,
    kbps: *mut c_int,
) -> c_int {
    ffi_api!(
        {
            if kbps.is_null() {
                return OAPV_ERR_INVALID_ARGUMENT;
            }
            if w <= 0 {
                return OAPV_ERR_INVALID_WIDTH;
            }
            if h <= 0 {
                return OAPV_ERR_INVALID_HEIGHT;
            }
            if fps_num <= 0 || fps_den <= 0 {
                return OAPV_ERR_INVALID_FPS;
            }
            let ratio: f32 = match family {
                OAPV_FAMILY_422_LQ => 1.0f32 / (1.4f32 * 1.4f32),
                OAPV_FAMILY_422_SQ => 1.0f32 / 1.4f32,
                OAPV_FAMILY_422_HQ => 1.0f32,
                OAPV_FAMILY_444_UQ => 1.5f32,
                _ => return OAPV_ERR_INVALID_FAMILY,
            };
            let key = get_key_bitrate(w, h);
            *kbps = c_f32_to_i32(key * ratio * (fps_num as f32 / fps_den as f32) / 30.0f32 * 1000.0f32);
            OAPV_OK
        },
        OAPV_ERR_INTERNAL_PANIC
    )
}
