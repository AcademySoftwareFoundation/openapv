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

// Persistent worker threads of a codec instance and the lock that guards the
// state its workers share. A task that panics on a worker reports
// OAPV_ERR_INTERNAL_PANIC as its result.

use core::ffi::{c_int, c_void};
use core::mem::size_of;
use core::ptr;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;

use crate::oapv_def::*;
use crate::oapv_port::{ops_free, ops_malloc};

pub const TPOOL_SUCCESS: c_int = 0;
pub const TPOOL_INVALID_ARG: c_int = 2;

#[repr(C)]
pub struct oapv_tpool_t {
    pub max_task_cnt: c_int,
    pub ops_mem: oapv_ops_mem_t,
}

#[derive(PartialEq, Eq)]
enum Status {
    Suspended,
    Running,
    Terminated,
}

struct TaskState {
    status: Status,
    task: Option<oapv_fn_thread_entry_t>,
    arg: *mut c_void,
    task_ret: c_int,
}

struct ThreadCtx {
    state: Mutex<TaskState>,
    w_event: Condvar, // wakes the worker
    r_event: Condvar, // tells the caller the worker is suspended again
    handle: Option<JoinHandle<()>>,
    ops_mem: oapv_ops_mem_t,
}

struct SendPtr(*const ThreadCtx);
unsafe impl Send for SendPtr {}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub unsafe fn oapv_tpool_init(tp: *mut oapv_tpool_t, ops: &oapv_ops_mem_t, maxtask: c_int) -> c_int {
    (*tp).max_task_cnt = maxtask;
    (*tp).ops_mem = *ops;
    TPOOL_SUCCESS
}

pub unsafe fn oapv_tpool_deinit(tp: *mut oapv_tpool_t) -> c_int {
    (*tp).max_task_cnt = 0;
    TPOOL_SUCCESS
}

fn worker(t: &ThreadCtx) {
    loop {
        let (task, arg) = {
            let mut st = lock(&t.state);
            while st.status == Status::Suspended {
                st = t.w_event.wait(st).unwrap_or_else(|e| e.into_inner());
            }
            if st.status == Status::Terminated {
                return;
            }
            (st.task, st.arg)
        };
        let ret = match task {
            Some(f) => match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe { f(arg) })) {
                Ok(r) => r,
                Err(_) => OAPV_ERR_INTERNAL_PANIC,
            },
            None => OAPV_ERR_UNEXPECTED,
        };
        let mut st = lock(&t.state);
        st.task_ret = ret;
        if st.status == Status::Running {
            st.status = Status::Suspended;
        }
        t.r_event.notify_all();
    }
}

pub unsafe fn oapv_tpool_create(tp: *mut oapv_tpool_t, _thread_id: c_int) -> oapv_thread_t {
    if tp.is_null() {
        return ptr::null_mut();
    }
    let t = ops_malloc(&(*tp).ops_mem, size_of::<ThreadCtx>()) as *mut ThreadCtx;
    if t.is_null() {
        return ptr::null_mut();
    }
    ptr::write(
        t,
        ThreadCtx {
            state: Mutex::new(TaskState { status: Status::Suspended, task: None, arg: ptr::null_mut(), task_ret: OAPV_OK }),
            w_event: Condvar::new(),
            r_event: Condvar::new(),
            handle: None,
            ops_mem: (*tp).ops_mem,
        },
    );
    let p = SendPtr(t);
    let spawned = std::thread::Builder::new().spawn(move || {
        let p = p;
        worker(&*p.0)
    });
    match spawned {
        Ok(h) => {
            (*t).handle = Some(h);
            t as oapv_thread_t
        }
        Err(_) => {
            let ops = (*t).ops_mem;
            ptr::drop_in_place(t);
            ops_free(&ops, t as *mut c_void);
            ptr::null_mut()
        }
    }
}

// waits until the worker has finished whatever it was given
fn wait_suspended<'a>(t: &'a ThreadCtx) -> MutexGuard<'a, TaskState> {
    let mut st = lock(&t.state);
    while st.status == Status::Running {
        st = t.r_event.wait(st).unwrap_or_else(|e| e.into_inner());
    }
    st
}

pub unsafe fn oapv_tpool_run(_tp: *mut oapv_tpool_t, thread_id: oapv_thread_t, entry: oapv_fn_thread_entry_t, arg: *mut c_void) -> c_int {
    let t = thread_id as *const ThreadCtx;
    if t.is_null() {
        return TPOOL_INVALID_ARG;
    }
    let t = &*t;
    let mut st = wait_suspended(t);
    st.status = Status::Running;
    st.task = Some(entry);
    st.arg = arg;
    t.w_event.notify_all();
    TPOOL_SUCCESS
}

pub unsafe fn oapv_tpool_join(_tp: *mut oapv_tpool_t, thread_id: oapv_thread_t, res: &mut c_int) -> c_int {
    let t = thread_id as *const ThreadCtx;
    if t.is_null() {
        return TPOOL_INVALID_ARG;
    }
    let st = wait_suspended(&*t);
    *res = st.task_ret;
    TPOOL_SUCCESS
}

pub unsafe fn oapv_tpool_release(_tp: *mut oapv_tpool_t, thread_id: &mut oapv_thread_t) -> c_int {
    let t = *thread_id as *mut ThreadCtx;
    if t.is_null() {
        return TPOOL_INVALID_ARG;
    }
    {
        let mut st = wait_suspended(&*t);
        st.status = Status::Terminated;
        (*t).w_event.notify_all();
    }
    if let Some(h) = (*t).handle.take() {
        let _ = h.join();
    }
    let ops = (*t).ops_mem;
    ptr::drop_in_place(t);
    ops_free(&ops, t as *mut c_void);
    *thread_id = ptr::null_mut();
    TPOOL_SUCCESS
}

/*****************************************************************************
 * synchronization object: a lock that is entered and left by separate calls
 *****************************************************************************/
struct SyncObj {
    locked: Mutex<bool>,
    cv: Condvar,
    ops_mem: oapv_ops_mem_t,
}

pub unsafe fn oapv_tpool_sync_obj_create(ops: &oapv_ops_mem_t) -> oapv_sync_obj_t {
    let s = ops_malloc(ops, size_of::<SyncObj>()) as *mut SyncObj;
    if s.is_null() {
        return ptr::null_mut();
    }
    ptr::write(s, SyncObj { locked: Mutex::new(false), cv: Condvar::new(), ops_mem: *ops });
    s as oapv_sync_obj_t
}

pub unsafe fn oapv_tpool_sync_obj_delete(sobj: &mut oapv_sync_obj_t) -> c_int {
    let s = *sobj as *mut SyncObj;
    if s.is_null() {
        return TPOOL_SUCCESS;
    }
    let ops = (*s).ops_mem;
    ptr::drop_in_place(s);
    ops_free(&ops, s as *mut c_void);
    *sobj = ptr::null_mut();
    TPOOL_SUCCESS
}

pub unsafe fn oapv_tpool_enter_cs(sobj: oapv_sync_obj_t) {
    let s = &*(sobj as *const SyncObj);
    let mut l = lock(&s.locked);
    while *l {
        l = s.cv.wait(l).unwrap_or_else(|e| e.into_inner());
    }
    *l = true;
}

pub unsafe fn oapv_tpool_leave_cs(sobj: oapv_sync_obj_t) {
    let s = &*(sobj as *const SyncObj);
    let mut l = lock(&s.locked);
    *l = false;
    s.cv.notify_one();
}
