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

// Rust implementation of liboapv. The public interface is the C ABI declared
// in inc/oapv.h; every module mirrors the C source of the same name in csrc/.

#![allow(non_snake_case, non_camel_case_types, non_upper_case_globals)]
#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

use core::cell::Cell;
use core::ffi::{c_char, c_int, c_longlong, c_uchar, c_uint, c_ulong, c_void};

thread_local! {
    // set when a panic is caught on this thread, until the public API takes it
    static PANICKED: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn set_panic() {
    PANICKED.with(|p| p.set(true));
}

pub(crate) fn take_panic() -> bool {
    PANICKED.with(|p| p.replace(false))
}

// public API: a panic caught here or in a callee ends the call with $on_panic
macro_rules! ffi_api {
    ($body:expr, $on_panic:expr) => {{
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[allow(unused_unsafe)]
            unsafe {
                $body
            }
        }));
        let panicked = crate::take_panic();
        match r {
            Ok(v) if !panicked => v,
            _ => $on_panic,
        }
    }};
}

pub mod oapv_def;
mod oapv_port;
mod oapv_bs;
mod oapv_tbl;
mod oapv_util;
mod oapv_blk;
mod oapv_sad;
mod oapv_tq;
mod oapv_rc;
mod oapv_param;
mod oapv_metadata;
mod oapv_vlc;
mod oapv_tpool;
mod oapv;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod sse {
    pub mod oapv_sad_sse;
    pub mod oapv_tq_sse;
}
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod avx {
    pub mod oapv_blk_avx;
    pub mod oapv_sad_avx;
    pub mod oapv_tq_avx;
}
#[cfg(target_arch = "aarch64")]
mod neon {
    pub mod oapv_blk_neon;
    pub mod oapv_sad_neon;
    pub mod oapv_tq_neon;
}

/*****************************************************************************
 * public constants of inc/oapv.h
 *****************************************************************************/
pub const OAPV_VER_APISET: u32 = 1;
pub const OAPV_VER_MAJOR: u32 = 1;
pub const OAPV_VER_MINOR: u32 = 3;
pub const OAPV_VER_PATCH: u32 = 0;
pub const OAPV_VER_NUM: u32 = ((OAPV_VER_APISET & 0xFF) << 24)
    | ((OAPV_VER_MAJOR & 0xFF) << 16)
    | ((OAPV_VER_MINOR & 0xFF) << 8)
    | (OAPV_VER_PATCH & 0xFF);

pub const OAPV_LOG2_MB: i32 = 4;
pub const OAPV_LOG2_MB_W: i32 = 4;
pub const OAPV_LOG2_MB_H: i32 = 4;
pub const OAPV_MB_W: i32 = 1 << OAPV_LOG2_MB_W;
pub const OAPV_MB_H: i32 = 1 << OAPV_LOG2_MB_H;
pub const OAPV_MB_D: usize = (OAPV_MB_W * OAPV_MB_H) as usize;
pub const OAPV_LOG2_BLK: i32 = 3;
pub const OAPV_LOG2_BLK_W: i32 = 3;
pub const OAPV_LOG2_BLK_H: i32 = 3;
pub const OAPV_BLK_W: i32 = 1 << OAPV_LOG2_BLK;
pub const OAPV_BLK_H: i32 = 1 << OAPV_LOG2_BLK;
pub const OAPV_BLK_D: usize = (OAPV_BLK_W * OAPV_BLK_H) as usize;

pub const OAPV_MAX_TILE_ROWS: i32 = 20;
pub const OAPV_MAX_TILE_COLS: i32 = 20;
pub const OAPV_MAX_TILES: i32 = OAPV_MAX_TILE_ROWS * OAPV_MAX_TILE_COLS;
pub const OAPV_MIN_TILE_W_MB: i32 = 16;
pub const OAPV_MIN_TILE_H_MB: i32 = 8;
pub const OAPV_MIN_TILE_W: i32 = OAPV_MIN_TILE_W_MB << OAPV_LOG2_MB_W;
pub const OAPV_MIN_TILE_H: i32 = OAPV_MIN_TILE_H_MB << OAPV_LOG2_MB_H;

pub const OAPV_MAX_THREADS: i32 = 32;
pub const OAPV_CDESC_THREADS_AUTO: i32 = 0;
pub const OAPV_MAX_NUM_FRAMES: usize = 16;
pub const OAPV_MAX_NUM_METAS: usize = 16;
pub const OAPV_MAX_NUM_META_PAYLOADS: i32 = 128;
pub const OAPV_MAX_GROUP_ID: i32 = 0xFFFE;

pub const OAPV_OK: i32 = 0;
pub const OAPV_ERR: i32 = -1;
pub const OAPV_ERR_INVALID_ARGUMENT: i32 = -101;
pub const OAPV_ERR_OUT_OF_MEMORY: i32 = -102;
pub const OAPV_ERR_REACHED_MAX: i32 = -103;
pub const OAPV_ERR_UNSUPPORTED: i32 = -104;
pub const OAPV_ERR_UNEXPECTED: i32 = -105;
pub const OAPV_ERR_INTERNAL_PANIC: i32 = -106;
pub const OAPV_ERR_UNSUPPORTED_COLORSPACE: i32 = -201;
pub const OAPV_ERR_MALFORMED_BITSTREAM: i32 = -202;
pub const OAPV_ERR_OUT_OF_BS_BUF: i32 = -203;
pub const OAPV_ERR_NOT_FOUND: i32 = -204;
pub const OAPV_ERR_FAILED_SYSCALL: i32 = -301;
pub const OAPV_ERR_INVALID_PROFILE: i32 = -400;
pub const OAPV_ERR_INVALID_LEVEL: i32 = -401;
pub const OAPV_ERR_INVALID_BAND: i32 = -402;
pub const OAPV_ERR_INVALID_WIDTH: i32 = -405;
pub const OAPV_ERR_INVALID_HEIGHT: i32 = -406;
pub const OAPV_ERR_INVALID_FPS: i32 = -407;
pub const OAPV_ERR_INVALID_QP: i32 = -410;
pub const OAPV_ERR_INVALID_FAMILY: i32 = -501;
pub const OAPV_ERR_UNKNOWN: i32 = -32767;

#[inline(always)]
pub const fn OAPV_SUCCEEDED(ret: i32) -> bool {
    ret >= OAPV_OK
}
#[inline(always)]
pub const fn OAPV_FAILED(ret: i32) -> bool {
    ret < OAPV_OK
}

pub const OAPV_CF_UNKNOWN: i32 = 0;
pub const OAPV_CF_YCBCR400: i32 = 10;
pub const OAPV_CF_YCBCR420: i32 = 11;
pub const OAPV_CF_YCBCR422: i32 = 12;
pub const OAPV_CF_YCBCR444: i32 = 13;
pub const OAPV_CF_YCBCR4444: i32 = 14;
pub const OAPV_CF_YCBCR422N: i32 = OAPV_CF_YCBCR422;
pub const OAPV_CF_YCBCR422W: i32 = 18;
pub const OAPV_CF_PLANAR2: i32 = 20;

#[inline(always)]
pub const fn OAPV_CS_GET_FORMAT(cs: i32) -> i32 {
    cs & 0xFF
}
#[inline(always)]
pub const fn OAPV_CS_GET_BIT_DEPTH(cs: i32) -> i32 {
    (cs >> 8) & 0x3F
}
#[inline(always)]
pub const fn OAPV_CS_GET_BYTE_DEPTH(cs: i32) -> i32 {
    (OAPV_CS_GET_BIT_DEPTH(cs) + 7) >> 3
}
#[inline(always)]
pub const fn OAPV_CS_SET(f: i32, bit: i32, e: i32) -> i32 {
    (e << 14) | (bit << 8) | f
}
#[inline(always)]
pub const fn OAPV_CS_SET_BIT_DEPTH(cs: i32, v: i32) -> i32 {
    (cs & !(0x3F << 8)) | (v << 8)
}

pub const OAPV_MAX_CC: usize = 4;

pub const OAPV_CFG_SET_QP: i32 = 201;
pub const OAPV_CFG_SET_BPS: i32 = 202;
pub const OAPV_CFG_SET_FPS_NUM: i32 = 204;
pub const OAPV_CFG_SET_FPS_DEN: i32 = 205;
pub const OAPV_CFG_SET_QP_MIN: i32 = 208;
pub const OAPV_CFG_SET_QP_MAX: i32 = 209;
pub const OAPV_CFG_SET_USE_FRM_HASH: i32 = 301;
pub const OAPV_CFG_SET_AU_BS_FMT: i32 = 302;
pub const OAPV_CFG_SET_TILE_SIZE_IN_FH: i32 = 303;
pub const OAPV_CFG_SET_DISABLE_COMPANDING: i32 = 400;
pub const OAPV_CFG_GET_QP_MIN: i32 = 600;
pub const OAPV_CFG_GET_QP_MAX: i32 = 601;
pub const OAPV_CFG_GET_QP: i32 = 602;
pub const OAPV_CFG_GET_RCT: i32 = 603;
pub const OAPV_CFG_GET_BPS: i32 = 604;
pub const OAPV_CFG_GET_FPS_NUM: i32 = 605;
pub const OAPV_CFG_GET_FPS_DEN: i32 = 606;
pub const OAPV_CFG_GET_WIDTH: i32 = 701;
pub const OAPV_CFG_GET_HEIGHT: i32 = 702;
pub const OAPV_CFG_GET_AU_BS_FMT: i32 = 802;
pub const OAPV_CFG_GET_TILE_SIZE_IN_FH: i32 = 803;
pub const OAPV_CFG_VAL_AU_BS_FMT_RBAU: i32 = 0;
pub const OAPV_CFG_VAL_AU_BS_FMT_NONE: i32 = 1;

pub const OAPV_PBU_TYPE_RESERVED: i32 = 0;
pub const OAPV_PBU_TYPE_PRIMARY_FRAME: i32 = 1;
pub const OAPV_PBU_TYPE_NON_PRIMARY_FRAME: i32 = 2;
pub const OAPV_PBU_TYPE_PREVIEW_FRAME: i32 = 25;
pub const OAPV_PBU_TYPE_DEPTH_FRAME: i32 = 26;
pub const OAPV_PBU_TYPE_ALPHA_FRAME: i32 = 27;
pub const OAPV_PBU_TYPE_AU_INFO: i32 = 65;
pub const OAPV_PBU_TYPE_METADATA: i32 = 66;
pub const OAPV_PBU_TYPE_FILLER: i32 = 67;
pub const OAPV_PBU_TYPE_UNKNOWN: i32 = -1;
pub const OAPV_PBU_FRAME_TYPE_NUM: i32 = 5;

#[inline(always)]
pub const fn OAPV_PBU_TYPE_IS_FRAME(t: i32) -> bool {
    t == 1 || t == 2 || (t >= 25 && t <= 27)
}

pub const OAPV_METADATA_ITU_T_T35: i32 = 4;
pub const OAPV_METADATA_MDCV: i32 = 5;
pub const OAPV_METADATA_CLL: i32 = 6;
pub const OAPV_METADATA_FILLER: i32 = 10;
pub const OAPV_METADATA_USER_DEFINED: i32 = 170;

pub const OAPV_PROFILE_422_10: i32 = 33;
pub const OAPV_PROFILE_422_12: i32 = 44;
pub const OAPV_PROFILE_444_10: i32 = 55;
pub const OAPV_PROFILE_444_12: i32 = 66;
pub const OAPV_PROFILE_4444_10: i32 = 77;
pub const OAPV_PROFILE_4444_12: i32 = 88;
pub const OAPV_PROFILE_400_10: i32 = 99;
pub const OAPV_PROFILE_444_16C12: i32 = 140;
pub const OAPV_PROFILE_4444_16C12: i32 = 144;
pub const OAPV_PROFILE_422_10_UNCONST: i32 = 43;
pub const OAPV_PROFILE_422_12_UNCONST: i32 = 54;
pub const OAPV_PROFILE_444_10_UNCONST: i32 = 65;
pub const OAPV_PROFILE_444_12_UNCONST: i32 = 76;
pub const OAPV_PROFILE_4444_10_UNCONST: i32 = 87;
pub const OAPV_PROFILE_4444_12_UNCONST: i32 = 98;
pub const OAPV_PROFILE_400_10_UNCONST: i32 = 109;

pub const OAPV_FAMILY_422_LQ: i32 = 1;
pub const OAPV_FAMILY_422_SQ: i32 = 2;
pub const OAPV_FAMILY_422_HQ: i32 = 3;
pub const OAPV_FAMILY_444_UQ: i32 = 4;

pub const OAPV_PRESET_FASTEST: i32 = 0;
pub const OAPV_PRESET_FAST: i32 = 1;
pub const OAPV_PRESET_MEDIUM: i32 = 2;
pub const OAPV_PRESET_SLOW: i32 = 3;
pub const OAPV_PRESET_PLACEBO: i32 = 4;
pub const OAPV_PRESET_DEFAULT: i32 = OAPV_PRESET_MEDIUM;

pub const OAPV_RC_CQP: i32 = 0;
pub const OAPV_RC_ABR: i32 = 1;

pub const OAPV_OPS_MAGIC_CODE_MEM: u32 = 0x30504D4D;

pub const OAPVE_PARAM_LEVEL_IDC_AUTO: i32 = 0;
pub const OAPVE_PARAM_BAND_IDC_AUTO: i32 = 4;
pub const OAPVE_PARAM_QP_AUTO: i32 = 255;

// the value of OAPV_LEVEL_TO_LEVEL_IDC(), with the same float to double steps
#[inline(always)]
pub fn OAPV_LEVEL_TO_LEVEL_IDC(level: f32) -> i32 {
    oapv_util::c_f64_to_i32((level as f64) * 30.0 + 0.5)
}

// dictionaries of inc/oapv.h that the library itself uses
pub(crate) static oapv_param_opts_profile: &[(&str, i32)] = &[
    ("422-10", OAPV_PROFILE_422_10),
    ("422-12", OAPV_PROFILE_422_12),
    ("444-10", OAPV_PROFILE_444_10),
    ("444-12", OAPV_PROFILE_444_12),
    ("4444-10", OAPV_PROFILE_4444_10),
    ("4444-12", OAPV_PROFILE_4444_12),
    ("400-10", OAPV_PROFILE_400_10),
    ("444-16C12", OAPV_PROFILE_444_16C12),
    ("4444-16C12", OAPV_PROFILE_4444_16C12),
    ("422-10-UNCONST", OAPV_PROFILE_422_10_UNCONST),
    ("422-12-UNCONST", OAPV_PROFILE_422_12_UNCONST),
    ("444-10-UNCONST", OAPV_PROFILE_444_10_UNCONST),
    ("444-12-UNCONST", OAPV_PROFILE_444_12_UNCONST),
    ("4444-10-UNCONST", OAPV_PROFILE_4444_10_UNCONST),
    ("4444-12-UNCONST", OAPV_PROFILE_4444_12_UNCONST),
    ("400-10-UNCONST", OAPV_PROFILE_400_10_UNCONST),
];
pub(crate) static oapv_param_opts_preset: &[(&str, i32)] = &[
    ("fastest", OAPV_PRESET_FASTEST),
    ("fast", OAPV_PRESET_FAST),
    ("medium", OAPV_PRESET_MEDIUM),
    ("slow", OAPV_PRESET_SLOW),
    ("placebo", OAPV_PRESET_PLACEBO),
];
pub(crate) static oapv_param_opts_color_range: &[(&str, i32)] =
    &[("limited", 0), ("tv", 0), ("full", 1), ("pc", 1)];
pub(crate) static oapv_param_opts_color_primaries: &[(&str, i32)] = &[
    ("reserved", 0),
    ("bt709", 1),
    ("unspecified", 2),
    ("reserved", 3),
    ("bt470m", 4),
    ("bt470bg", 5),
    ("smpte170m", 6),
    ("smpte240m", 7),
    ("film", 8),
    ("bt2020", 9),
    ("smpte428", 10),
    ("smpte431", 11),
    ("smpte432", 12),
];
pub(crate) static oapv_param_opts_color_transfer: &[(&str, i32)] = &[
    ("reserved", 0),
    ("bt709", 1),
    ("unspecified", 2),
    ("reserved", 3),
    ("bt470m", 4),
    ("bt470bg", 5),
    ("smpte170m", 6),
    ("smpte240m", 7),
    ("linear", 8),
    ("log100", 9),
    ("log316", 10),
    ("iec61966-2-4", 11),
    ("bt1361e", 12),
    ("iec61966-2-1", 13),
    ("bt2020-10", 14),
    ("bt2020-12", 15),
    ("smpte2084", 16),
    ("smpte428", 17),
    ("arib-std-b67", 18),
];
pub(crate) static oapv_param_opts_color_matrix: &[(&str, i32)] = &[
    ("gbr", 0),
    ("bt709", 1),
    ("unspecified", 2),
    ("reserved", 3),
    ("fcc", 4),
    ("bt470bg", 5),
    ("smpte170m", 6),
    ("smpte240m", 7),
    ("ycgco", 8),
    ("bt2020nc", 9),
    ("bt2020c", 10),
    ("smpte2085", 11),
    ("chroma-derived-nc", 12),
    ("chroma-derived-c", 13),
    ("ictcp", 14),
];

/*****************************************************************************
 * public types of inc/oapv.h
 *****************************************************************************/
pub type oapv_mtime_t = c_longlong;

#[repr(C)]
pub struct oapv_imgb_t {
    pub cs: c_int,
    pub np: c_int,
    pub w: [c_int; OAPV_MAX_CC],
    pub h: [c_int; OAPV_MAX_CC],
    pub x: [c_int; OAPV_MAX_CC],
    pub y: [c_int; OAPV_MAX_CC],
    pub s: [c_int; OAPV_MAX_CC],
    pub e: [c_int; OAPV_MAX_CC],
    pub a: [*mut c_void; OAPV_MAX_CC],
    pub hash: [[c_uchar; 16]; OAPV_MAX_CC],
    pub ts: [oapv_mtime_t; 4],
    pub ndata: [c_int; 4],
    pub pdata: [*mut c_void; 4],
    pub aw: [c_int; OAPV_MAX_CC],
    pub ah: [c_int; OAPV_MAX_CC],
    pub padl: [c_int; OAPV_MAX_CC],
    pub padr: [c_int; OAPV_MAX_CC],
    pub padu: [c_int; OAPV_MAX_CC],
    pub padb: [c_int; OAPV_MAX_CC],
    pub baddr: [*mut c_void; OAPV_MAX_CC],
    pub bsize: [c_int; OAPV_MAX_CC],
    pub refcnt: c_int,
    pub addref: Option<unsafe extern "C" fn(*mut oapv_imgb_t) -> c_int>,
    pub getref: Option<unsafe extern "C" fn(*mut oapv_imgb_t) -> c_int>,
    pub release: Option<unsafe extern "C" fn(*mut oapv_imgb_t) -> c_int>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct oapv_frm_t {
    pub imgb: *mut oapv_imgb_t,
    pub pbu_type: c_int,
    pub group_id: c_int,
}

#[repr(C)]
pub struct oapv_frms_t {
    pub num_frms: c_int,
    pub frm: [oapv_frm_t; OAPV_MAX_NUM_FRAMES],
}

#[repr(C)]
pub struct oapv_bitb_t {
    pub addr: *mut c_void,
    pub pddr: *mut c_void,
    pub bsize: c_int,
    pub ssize: c_int,
    pub err: c_int,
    pub ndata: [c_int; 4],
    pub pdata: [*mut c_void; 4],
    pub ts: [oapv_mtime_t; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct oapv_ops_mem_t {
    pub magic: c_uint,
    pub malloc: Option<unsafe extern "C" fn(*mut c_void, c_uint) -> *mut c_void>,
    pub calloc: Option<unsafe extern "C" fn(*mut c_void, c_uint, c_uint) -> *mut c_void>,
    pub realloc: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, c_uint) -> *mut c_void>,
    pub free: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    pub udata: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct oapv_frm_info_t {
    pub w: c_int,
    pub h: c_int,
    pub cs: c_int,
    pub pbu_type: c_int,
    pub group_id: c_int,
    pub profile_idc: c_int,
    pub level_idc: c_int,
    pub band_idc: c_int,
    pub chroma_format_idc: c_int,
    pub bit_depth: c_int,
    pub capture_time_distance: c_int,
    pub use_companding: c_int,
    pub use_q_matrix: c_int,
    pub q_matrix: [[c_uchar; OAPV_BLK_D]; OAPV_MAX_CC],
    pub color_description_present_flag: c_int,
    pub color_primaries: c_uchar,
    pub transfer_characteristics: c_uchar,
    pub matrix_coefficients: c_uchar,
    pub full_range_flag: c_int,
    pub tile_width_in_mbs: c_int,
    pub tile_height_in_mbs: c_int,
    pub tile_cols: c_int,
    pub tile_rows: c_int,
    pub num_tiles: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct oapv_au_info_t {
    pub num_frms: c_int,
    pub frm_info: [oapv_frm_info_t; OAPV_MAX_NUM_FRAMES],
}

#[repr(C)]
pub struct oapv_pbu_info_t {
    pub pbu_type: c_int,
    pub group_id: c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct oapv_tile_pos_t {
    pub idx: c_int,
    pub x_mb: c_int,
    pub y_mb: c_int,
    pub w_mb: c_int,
    pub h_mb: c_int,
    pub offset: c_int,
    pub size: c_int,
}

pub type oapvm_t = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct oapvm_cdesc_t {
    pub ops_mem: *const oapv_ops_mem_t,
}

#[repr(C)]
pub struct oapvm_payload_t {
    pub group_id: c_int,
    pub r#type: c_int,
    pub size: c_int,
    pub data: *mut c_void,
    pub uuid: [c_uchar; 16],
}

#[repr(C)]
pub struct oapvm_payload_mdcv_t {
    pub primary_chromaticity_x: [c_int; 3],
    pub primary_chromaticity_y: [c_int; 3],
    pub white_point_chromaticity_x: c_int,
    pub white_point_chromaticity_y: c_int,
    pub max_mastering_luminance: c_ulong,
    pub min_mastering_luminance: c_ulong,
}

#[repr(C)]
pub struct oapvm_payload_cll_t {
    pub max_cll: c_int,
    pub max_fall: c_int,
}

pub type oapve_t = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct oapve_param_t {
    pub profile_idc: c_int,
    pub level_idc: c_int,
    pub band_idc: c_int,
    pub w: c_int,
    pub h: c_int,
    pub fps_num: c_int,
    pub fps_den: c_int,
    pub rc_type: c_int,
    pub qp: c_uchar,
    pub qp_offset_c1: i8,
    pub qp_offset_c2: i8,
    pub qp_offset_c3: i8,
    pub bitrate: c_int,
    pub use_filler: c_int,
    pub use_q_matrix: c_int,
    pub q_matrix: [[c_uchar; OAPV_BLK_D]; OAPV_MAX_CC],
    pub tile_w: c_int,
    pub tile_h: c_int,
    pub preset: c_int,
    pub color_description_present_flag: c_int,
    pub color_primaries: c_uchar,
    pub transfer_characteristics: c_uchar,
    pub matrix_coefficients: c_uchar,
    pub full_range_flag: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct oapve_cdesc_t {
    pub max_bs_buf_size: c_int,
    pub max_num_frms: c_int,
    pub threads: c_int,
    pub param: [oapve_param_t; OAPV_MAX_NUM_FRAMES],
    pub ops_mem: *const oapv_ops_mem_t,
}

#[repr(C)]
pub struct oapve_stat_t {
    pub write: c_int,
    pub aui: oapv_au_info_t,
    pub frm_size: [c_int; OAPV_MAX_NUM_FRAMES],
}

pub type oapvd_t = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct oapvd_cdesc_t {
    pub threads: c_int,
    pub ops_mem: *const oapv_ops_mem_t,
}

#[repr(C)]
pub struct oapvd_stat_t {
    pub read: c_int,
    pub aui: oapv_au_info_t,
    pub frm_size: [c_int; OAPV_MAX_NUM_FRAMES],
}

#[repr(C)]
pub struct oapv_imgb_tile_t {
    pub cs: c_int,
    pub a: [*mut c_void; OAPV_MAX_CC],
    pub s: [c_int; OAPV_MAX_CC],
    pub bsize: [c_int; OAPV_MAX_CC],
}

#[repr(C)]
pub struct oapv_tile_req_t {
    pub idx: c_int,
    pub imgb: oapv_imgb_tile_t,
}

/*****************************************************************************
 * version
 *****************************************************************************/
static OAPV_VERSION_STRING: &[u8] = b"1.1.3.0\0";

#[no_mangle]
pub unsafe extern "C" fn oapv_version(ver_num: *mut c_uint) -> *const c_char {
    if !ver_num.is_null() {
        *ver_num = OAPV_VER_NUM;
    }
    OAPV_VERSION_STRING.as_ptr() as *const c_char
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_string_matches_numbers() {
        let s = core::str::from_utf8(&OAPV_VERSION_STRING[..OAPV_VERSION_STRING.len() - 1]).unwrap();
        let expect = format!("{}.{}.{}.{}", OAPV_VER_APISET, OAPV_VER_MAJOR, OAPV_VER_MINOR, OAPV_VER_PATCH);
        assert_eq!(s, expect);
    }
}
