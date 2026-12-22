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

// Internal definitions shared by the modules: the counterpart of oapv_def.h
// together with the types of oapv_bs.h, oapv_metadata.h and oapv_tpool.h.
// Every structure here is placed in memory from the instance's allocator, so
// all of them are valid when zero-filled.

use core::ffi::{c_int, c_void};

pub use crate::*;

pub type s8 = i8;
pub type u8_ = u8;
pub type s16 = i16;
pub type s32 = i32;
pub type s64 = i64;
pub type pel = i16;

pub const OAPVE_MAGIC_CODE: u32 = 0x41503145;
pub const OAPVD_MAGIC_CODE: u32 = 0x41503144;
pub const OAPVM_MAGIC_CODE: u32 = 0x4150314D;

#[inline(always)]
pub const fn OAPV_PROFILE_IS_UNCONST(idc: i32) -> bool {
    idc == OAPV_PROFILE_422_10_UNCONST
        || idc == OAPV_PROFILE_422_12_UNCONST
        || idc == OAPV_PROFILE_444_10_UNCONST
        || idc == OAPV_PROFILE_444_12_UNCONST
        || idc == OAPV_PROFILE_4444_10_UNCONST
        || idc == OAPV_PROFILE_4444_12_UNCONST
        || idc == OAPV_PROFILE_400_10_UNCONST
}

#[inline(always)]
pub const fn MAX_QUANT(bd: i32) -> i32 {
    63 + (bd - 10) * 6
}
pub const MIN_QUANT: i32 = 0;
pub const MAX_COST: f64 = 1.7e+308;

pub const Y_C: usize = 0;
pub const U_C: usize = 1;
pub const V_C: usize = 2;
pub const X_C: usize = 3;
pub const N_C: usize = 4;

pub const OAPV_KPARAM_DC_MIN: i32 = 0;
pub const OAPV_KPARAM_DC_MAX: i32 = 5;
pub const OAPV_KPARAM_AC_MIN: i32 = 0;
pub const OAPV_KPARAM_AC_MAX: i32 = 4;
pub const OAPV_KPARAM_RUN_MIN: i32 = 0;
pub const OAPV_KPARAM_RUN_MAX: i32 = 2;

pub const MAX_TX_DYNAMIC_RANGE: i32 = 15;
pub const MAX_TX_VAL: i32 = (1 << MAX_TX_DYNAMIC_RANGE) - 1;
pub const MIN_TX_VAL: i32 = -(1 << MAX_TX_DYNAMIC_RANGE);
pub const QUANT_SHIFT: i32 = 14;
pub const QUANT_DQUANT_SHIFT: i32 = 20;

pub const ENC_TILE_STAT_NOT_ENCODED: i32 = 0;
pub const ENC_TILE_STAT_ON_ENCODING: i32 = 1;
pub const ENC_TILE_STAT_ENCODED: i32 = 2;

pub const OAPV_TILE_SIZE_LEN: i32 = 4;
pub const OAPV_MIN_TILE_BS_BUF: i32 = 4096;
pub const OAPV_PBU_HEADER_BYTE: i32 = 4;
pub const OAPV_FRAME_INFO_BYTE: i32 = 12;

pub const DEC_TILE_STAT_FLAG_DO: i32 = 1 << 4;
pub const DEC_TILE_STAT_FLAG_ON: i32 = 1 << 5;
pub const DEC_TILE_STAT_FLAG_DONE: i32 = 1 << 6;
pub const DEC_TILE_STAT_FLAG_ERR: i32 = 1 << 7;

/*****************************************************************************
 * bitstream
 *****************************************************************************/
pub type oapv_bs_fn_flush_t = Option<unsafe fn(*mut oapv_bs_t, c_int) -> c_int>;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct oapv_bs_t {
    pub code: u64,
    pub leftbits: c_int,
    pub cur: *mut u8,
    pub end: *mut u8,
    pub beg: *mut u8,
    pub size: u32,
    pub is_eob: c_int,
    pub fn_flush: oapv_bs_fn_flush_t,
    pub ndata: [c_int; 4],
    pub pdata: [*mut c_void; 4],
}

impl oapv_bs_t {
    pub const fn zeroed() -> Self {
        oapv_bs_t {
            code: 0,
            leftbits: 0,
            cur: core::ptr::null_mut(),
            end: core::ptr::null_mut(),
            beg: core::ptr::null_mut(),
            size: 0,
            is_eob: 0,
            fn_flush: None,
            ndata: [0; 4],
            pdata: [core::ptr::null_mut(); 4],
        }
    }
}

/*****************************************************************************
 * syntax structures
 *****************************************************************************/
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct oapv_pbuh_t {
    pub pbu_type: c_int,
    pub group_id: c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct oapv_fi_t {
    pub profile_idc: c_int,
    pub level_idc: c_int,
    pub band_idc: c_int,
    pub frame_width: u32,
    pub frame_height: u32,
    pub chroma_format_idc: c_int,
    pub bit_depth: c_int,
    pub capture_time_distance: c_int,
    pub use_companding: c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct oapv_fh_t {
    pub fi: oapv_fi_t,
    pub color_description_present_flag: c_int,
    pub color_primaries: c_int,
    pub transfer_characteristics: c_int,
    pub matrix_coefficients: c_int,
    pub full_range_flag: c_int,
    pub use_q_matrix: c_int,
    pub q_matrix: [[[u8; OAPV_BLK_W as usize]; OAPV_BLK_H as usize]; N_C],
    pub tile_width_in_mbs: c_int,
    pub tile_height_in_mbs: c_int,
    pub tile_size_present_in_fh_flag: c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct oapv_th_t {
    pub tile_header_size: c_int,
    pub tile_index: c_int,
    pub tile_data_size: [u32; N_C],
    pub tile_qp: [c_int; N_C],
    pub reserved_zero_8bits: c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct oapv_aui_t {
    pub num_frames: c_int,
    pub pbu_type: [c_int; OAPV_MAX_NUM_FRAMES],
    pub group_id: [c_int; OAPV_MAX_NUM_FRAMES],
    pub frame_info: [oapv_fi_t; OAPV_MAX_NUM_FRAMES],
}

/*****************************************************************************
 * function types
 *****************************************************************************/
pub type oapv_fn_itx_part_t = unsafe fn(coef: *mut s16, t: *mut s32, shift: c_int, line: c_int);
pub type oapv_fn_itx_t = unsafe fn(coef: *mut s16, shift1: c_int, shift2: c_int, line: c_int);
pub type oapv_fn_tx_t = unsafe fn(coef: *mut s16, shift1: c_int, shift2: c_int, line: c_int);
pub type oapv_fn_itx_adj_t =
    unsafe fn(src: *mut c_int, dst: *mut c_int, itrans_diff_idx: c_int, diff_step: c_int, shift: c_int);
pub type oapv_fn_quant_t = unsafe fn(
    coef: *mut s16,
    qp: u8,
    q_mat: *mut c_int,
    log2_w: c_int,
    log2_h: c_int,
    bit_depth: c_int,
    deadzone_offset: c_int,
) -> c_int;
pub type oapv_fn_dquant_t =
    unsafe fn(coef: *mut s16, dq_mat: *mut s16, log2_w: c_int, log2_h: c_int, shift: s8);
pub type oapv_fn_ssd_t =
    unsafe fn(w: c_int, h: c_int, src1: *mut c_void, src2: *mut c_void, s_src1: c_int, s_src2: c_int) -> s64;
pub type oapv_fn_enc_blk_cost_t =
    unsafe fn(ctx: *mut oapve_ctx_t, core: *mut oapve_core_t, log2_w: c_int, log2_h: c_int, c: c_int) -> f64;
pub type oapv_fn_blk_from_pic_t = unsafe fn(
    w: c_int,
    h: c_int,
    pic: *mut c_void,
    pic_x: c_int,
    pic_s: c_int,
    blk: *mut c_void,
    blk_s: c_int,
    bd: c_int,
    mid_val: c_int,
);
pub type oapv_fn_blk_to_pic_t = unsafe fn(
    w: c_int,
    h: c_int,
    blk: *mut c_void,
    blk_s: c_int,
    pic: *mut c_void,
    pic_x: c_int,
    pic_s: c_int,
    bd: c_int,
);
pub type oapv_fn_imgb_pad_t = unsafe fn(imgb: *mut oapv_imgb_t, aw: c_int, ah: c_int, comp_sft: &[[c_int; 2]; N_C]);
pub type oapv_fn_had8x8_t = unsafe fn(org: *mut pel, s_org: c_int) -> c_int;

/*****************************************************************************
 * thread pool handles
 *****************************************************************************/
pub type oapv_thread_t = *mut c_void;
pub type oapv_sync_obj_t = *mut c_void;
pub type oapv_fn_thread_entry_t = unsafe fn(arg: *mut c_void) -> c_int;
pub use crate::oapv_tpool::oapv_tpool_t;

/*****************************************************************************
 * encoder
 *****************************************************************************/
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct oapve_rc_param_t {
    pub alpha: f64,
    pub beta: f64,
    pub qp: c_int,
    pub lambda: f64,
    pub cost: f64,
    pub is_updated: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct oapve_rc_tile_t {
    pub qp: c_int,
    pub target_bits: c_int,
    pub lambda: f64,
    pub number_pixel: c_int,
    pub cost: f64,
    pub target_bits_left: c_int,
    pub total_dist: u64,
    pub rc_param: oapve_rc_param_t,
}

#[repr(C, align(16))]
pub struct Aligned16<T>(pub T);

#[repr(C)]
pub struct oapve_core_t {
    pub coef: Aligned16<[s16; OAPV_BLK_D]>,
    pub coef_rec: Aligned16<[s16; OAPV_BLK_D]>,
    pub kparam_dc: [c_int; N_C],
    pub kparam_ac: [c_int; N_C],
    pub prev_dc: [c_int; N_C],
    pub tile_idx: c_int,
    pub dc_diff: c_int,
    pub qp: [c_int; N_C],
    pub dq_shift: [c_int; N_C],
    pub q_mat: [[c_int; OAPV_BLK_D]; N_C],
    pub dq_mat: [[s16; OAPV_BLK_D]; N_C],
    pub err_scale_tbl: [[f64; OAPV_BLK_D]; N_C],
    pub thread_idx: c_int,
    pub ctx: *mut oapve_ctx_t,
}

#[repr(C)]
pub struct oapve_tile_t {
    pub th: oapv_th_t,
    pub x: c_int,
    pub y: c_int,
    pub w: c_int,
    pub h: c_int,
    pub tile_size: u32,
    pub rc: oapve_rc_tile_t,
    pub bs_buf: *mut u8,
    pub bs_size: s32,
    pub bs_buf_max: u32,
    pub stat: s32,
}

#[repr(C)]
pub struct oapve_ctx_t {
    pub magic: u32,
    pub id: oapve_t,
    pub cdesc: oapve_cdesc_t,
    pub ops_mem: oapv_ops_mem_t,
    pub core: [*mut oapve_core_t; OAPV_MAX_THREADS as usize],
    pub imgb_i: *mut oapv_imgb_t,
    pub imgb_r: *mut oapv_imgb_t,
    pub param: *mut oapve_param_t,
    pub fh: oapv_fh_t,
    pub tile: *mut oapve_tile_t,
    pub tile_cap: c_int,
    pub bs_buf: *mut u8,
    pub rc_param: oapve_rc_param_t,
    pub rc_param_frm: [oapve_rc_param_t; OAPV_MAX_NUM_FRAMES],
    pub tpool: *mut oapv_tpool_t,
    pub thread_id: [oapv_thread_t; OAPV_MAX_THREADS as usize],
    pub sync_obj: oapv_sync_obj_t,
    pub threads: c_int,
    pub au_bs_fmt: c_int,
    pub tile_size_in_fh: [c_int; OAPV_MAX_NUM_FRAMES],
    pub frm_idx: c_int,
    pub num_tiles_frms: [c_int; OAPV_MAX_NUM_FRAMES],
    pub num_tiles: c_int,
    pub tile_idx: c_int,
    pub num_tile_cols: c_int,
    pub num_tile_rows: c_int,
    pub qp: [c_int; N_C],
    pub qp_offset: [s8; N_C],
    pub dz: [c_int; N_C],
    pub w: c_int,
    pub h: c_int,
    pub cfi: c_int,
    pub num_c: c_int,
    pub bit_depth: c_int,
    pub bit_depth_inp: c_int,
    pub c_sft: [[c_int; 2]; N_C],
    pub use_frm_hash: [c_int; OAPV_MAX_NUM_FRAMES],
    pub use_companding: c_int,
    pub fn_itx_part: Option<oapv_fn_itx_part_t>,
    pub fn_itx: Option<oapv_fn_itx_t>,
    pub fn_itx_adj: Option<oapv_fn_itx_adj_t>,
    pub fn_txb: Option<oapv_fn_tx_t>,
    pub fn_quant: Option<oapv_fn_quant_t>,
    pub fn_dquant: Option<oapv_fn_dquant_t>,
    pub fn_ssd: Option<oapv_fn_ssd_t>,
    pub fn_blk_from_pic: [Option<oapv_fn_blk_from_pic_t>; N_C],
    pub fn_blk_to_pic: [Option<oapv_fn_blk_to_pic_t>; N_C],
    pub fn_imgb_pad: Option<oapv_fn_imgb_pad_t>,
    pub fn_enc_blk: Option<oapv_fn_enc_blk_cost_t>,
    pub fn_had8x8: Option<oapv_fn_had8x8_t>,
}

/*****************************************************************************
 * decoder
 *****************************************************************************/
#[repr(C)]
pub struct oapvd_tile_t {
    pub th: oapv_th_t,
    pub x: c_int,
    pub y: c_int,
    pub w: c_int,
    pub h: c_int,
    pub tile_size: u32,
    pub bs_beg: *mut u8,
    pub bs_end: *mut u8,
    pub stat: s32,
    pub dst: *const oapv_imgb_tile_t,
}

#[repr(C)]
pub struct oapvd_core_t {
    pub coef: Aligned16<[s16; OAPV_MB_D]>,
    pub dq_mat: [[s16; OAPV_BLK_D]; N_C],
    pub kparam_dc: [c_int; N_C],
    pub kparam_ac: [c_int; N_C],
    pub prev_dc: [c_int; N_C],
    pub dc_diff: c_int,
    pub qp: [c_int; N_C],
    pub dq_shift: [c_int; N_C],
    pub tile_idx: c_int,
    pub ctx: *mut oapvd_ctx_t,
}

#[repr(C)]
pub struct oapvd_ctx_t {
    pub magic: u32,
    pub id: oapvd_t,
    pub cdesc: oapvd_cdesc_t,
    pub ops_mem: oapv_ops_mem_t,
    pub core: [*mut oapvd_core_t; OAPV_MAX_THREADS as usize],
    pub bs: oapv_bs_t,
    pub imgb: *mut oapv_imgb_t,
    pub fh: oapv_fh_t,
    pub tile: *mut oapvd_tile_t,
    pub tile_cap: c_int,
    pub tpool: *mut oapv_tpool_t,
    pub thread_id: [oapv_thread_t; OAPV_MAX_THREADS as usize],
    pub sync_obj: oapv_sync_obj_t,
    pub tile_end: *mut u8,
    pub num_tiles: c_int,
    pub tile_idx: c_int,
    pub num_tile_cols: c_int,
    pub num_tile_rows: c_int,
    pub w: c_int,
    pub h: c_int,
    pub threads: c_int,
    pub cs: c_int,
    pub cfi: c_int,
    pub bit_depth: c_int,
    pub num_c: c_int,
    pub c_sft: [[c_int; 2]; N_C],
    pub use_frm_hash: c_int,
    pub disable_companding: c_int,
    pub force_disable_companding: c_int,
    pub fn_itx: Option<oapv_fn_itx_t>,
    pub fn_dquant: Option<oapv_fn_dquant_t>,
    pub fn_blk_to_pic: [Option<oapv_fn_blk_to_pic_t>; N_C],
    pub pos_tiles: *mut oapv_tile_pos_t,
    pub pos_tiles_cap: c_int,
}

/*****************************************************************************
 * metadata container
 *****************************************************************************/
#[repr(C)]
pub struct oapv_mdp_t {
    pub pld_type: u32,
    pub pld_size: u32,
    pub pld_data: *mut c_void,
    pub next: *mut oapv_mdp_t,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct oapv_md_t {
    pub mdp_num: c_int,
    pub group_id: c_int,
    pub md_payload: *mut oapv_mdp_t,
}

#[repr(C)]
pub struct oapvm_ctx_t {
    pub magic: u32,
    pub cdesc: oapvm_cdesc_t,
    pub ops_mem: oapv_ops_mem_t,
    pub md_arr: [oapv_md_t; OAPV_MAX_NUM_METAS],
    pub num: c_int,
}

#[repr(C)]
pub struct oapv_md_usd_t {
    pub uuid: [u8; 16],
    pub user_defined_data_payload: *mut u8,
}
