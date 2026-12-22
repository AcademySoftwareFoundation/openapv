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

use core::ffi::{c_int, c_uint, c_void};
use core::mem::size_of;
use core::ptr;

use crate::oapv_def::*;

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn calloc(count: usize, size: usize) -> *mut c_void;
    fn realloc(p: *mut c_void, size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
}

unsafe extern "C" fn oapv_ops_mem_alloc_libc(_udata: *mut c_void, size: c_uint) -> *mut c_void {
    malloc(size as usize)
}

unsafe extern "C" fn oapv_ops_mem_calloc_libc(_udata: *mut c_void, count: c_uint, size: c_uint) -> *mut c_void {
    calloc(count as usize, size as usize)
}

unsafe extern "C" fn oapv_ops_mem_realloc_libc(_udata: *mut c_void, p: *mut c_void, size: c_uint) -> *mut c_void {
    realloc(p, size as usize)
}

unsafe extern "C" fn oapv_ops_mem_free_libc(_udata: *mut c_void, p: *mut c_void) {
    if !p.is_null() {
        free(p);
    }
}

pub fn oapv_ops_mem_default(dst: &mut oapv_ops_mem_t) {
    dst.magic = OAPV_OPS_MAGIC_CODE_MEM;
    dst.malloc = Some(oapv_ops_mem_alloc_libc);
    dst.calloc = Some(oapv_ops_mem_calloc_libc);
    dst.realloc = Some(oapv_ops_mem_realloc_libc);
    dst.free = Some(oapv_ops_mem_free_libc);
    dst.udata = ptr::null_mut();
}

pub unsafe fn oapv_ops_mem_set(dst: &mut oapv_ops_mem_t, src: *const oapv_ops_mem_t) -> c_int {
    if src.is_null() {
        oapv_ops_mem_default(dst);
        return OAPV_OK;
    }
    let s = &*src;
    let nset = s.malloc.is_some() as i32
        + s.calloc.is_some() as i32
        + s.realloc.is_some() as i32
        + s.free.is_some() as i32;
    if nset == 0 {
        oapv_ops_mem_default(dst);
        return OAPV_OK;
    }
    if nset == 4 && s.magic == OAPV_OPS_MAGIC_CODE_MEM {
        *dst = *s;
        return OAPV_OK;
    }
    OAPV_ERR_INVALID_ARGUMENT
}

pub fn oapv_ops_mem_zeroed() -> oapv_ops_mem_t {
    oapv_ops_mem_t {
        magic: 0,
        malloc: None,
        calloc: None,
        realloc: None,
        free: None,
        udata: ptr::null_mut(),
    }
}

// allocate through a resolved memory interface; sizes beyond the interface's
// 32-bit size argument fail like an exhausted allocator
#[inline]
pub unsafe fn ops_malloc(ops: &oapv_ops_mem_t, size: usize) -> *mut c_void {
    if size > u32::MAX as usize {
        return ptr::null_mut();
    }
    match ops.malloc {
        Some(f) => f(ops.udata, size as c_uint),
        None => ptr::null_mut(),
    }
}

#[inline]
pub unsafe fn ops_free(ops: &oapv_ops_mem_t, p: *mut c_void) {
    if let Some(f) = ops.free {
        f(ops.udata, p);
    }
}

// zero-filled array of n elements of T, where all-zero bytes are a valid T
pub unsafe fn ops_alloc_zeroed<T>(ops: &oapv_ops_mem_t, n: usize) -> *mut T {
    let size = match n.checked_mul(size_of::<T>()) {
        Some(s) => s,
        None => return ptr::null_mut(),
    };
    let p = ops_malloc(ops, size) as *mut T;
    if !p.is_null() {
        ptr::write_bytes(p as *mut u8, 0, size);
    }
    p
}

#[cfg(target_os = "linux")]
const SC_NPROCESSORS_ONLN: c_int = 84;
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
const SC_NPROCESSORS_ONLN: c_int = 58;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "ios", target_os = "freebsd"))]
pub fn oapv_get_num_cpu_cores() -> c_int {
    extern "C" {
        fn sysconf(name: c_int) -> core::ffi::c_long;
    }
    unsafe { sysconf(SC_NPROCESSORS_ONLN) as c_int }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "ios", target_os = "freebsd")))]
pub fn oapv_get_num_cpu_cores() -> c_int {
    std::thread::available_parallelism().map(|n| n.get() as c_int).unwrap_or(1)
}
