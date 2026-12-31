// SPDX-License-Identifier: GPL-3.0-only

use crate::{perform_easy_ptr_cancellable, CurlEasyObj};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_int, c_long, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const CURLM_OK: c_int = 0;
pub const CURLM_BAD_HANDLE: c_int = 1;
pub const CURLM_BAD_EASY_HANDLE: c_int = 2;
pub const CURLM_INTERNAL_ERROR: c_int = 4;
pub const CURLM_UNKNOWN_OPTION: c_int = 8;
pub const CURLM_ADDED_ALREADY: c_int = 7;

pub const CURLMSG_DONE: c_int = 1;

pub const CURLMOPT_MAXCONNECTS: c_int = 6;
pub const CURLMOPT_MAX_TOTAL_CONNECTIONS: c_int = 13;
pub const CURLMOPT_MAX_HOST_CONNECTIONS: c_int = 7;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CurlMsg {
    pub msg: c_int,
    pub easy_handle: *mut c_void,
    pub result: c_int,
}

unsafe impl Send for CurlMsg {}

#[derive(Clone, Copy)]
struct EasyPtr(usize);

struct MultiNotify {
    woke: bool,
    done_queue: VecDeque<CurlMsg>,
}

struct ActiveTransfer {
    handle: usize,
    join: Option<JoinHandle<()>>,
    cancel: Arc<AtomicBool>,
    done_flag: Arc<AtomicBool>,
    started: bool,
    finished: bool,
}

pub struct CurlMultiObj {
    transfers: Vec<ActiveTransfer>,
    notify: Arc<(Mutex<MultiNotify>, Condvar)>,
    last_msg: Box<CurlMsg>,
    max_connections: usize,
    socket_ptrs: HashMap<isize, usize>,
}

impl Default for CurlMultiObj {
    fn default() -> Self {
        Self {
            transfers: Vec::new(),
            notify: Arc::new((
                Mutex::new(MultiNotify {
                    woke: false,
                    done_queue: VecDeque::new(),
                }),
                Condvar::new(),
            )),
            last_msg: Box::new(CurlMsg {
                msg: 0,
                easy_handle: ptr::null_mut(),
                result: 0,
            }),
            max_connections: 0,
            socket_ptrs: HashMap::new(),
        }
    }
}

impl CurlMultiObj {
    fn reap_finished(&mut self) {
        let mut i = 0;
        while i < self.transfers.len() {
            if self.transfers[i].finished {
                if let Some(j) = self.transfers[i].join.take() {
                    let _ = j.join();
                }
                i += 1;
            } else {
                let done = self.transfers[i].done_flag.load(Ordering::Acquire)
                    || self.transfers[i]
                        .join
                        .as_ref()
                        .is_some_and(JoinHandle::is_finished);
                if done {
                    if let Some(j) = self.transfers[i].join.take() {
                        let _ = j.join();
                    }
                    self.transfers[i].finished = true;
                }
                i += 1;
            }
        }
    }

    fn effective_limit(&self) -> usize {
        let global_lim = crate::global_request_limit();
        match (self.max_connections, global_lim) {
            (0, 0) => usize::MAX,
            (m, 0) => m,
            (0, g) => g,
            (m, g) => m.min(g),
        }
    }
}

impl Drop for CurlMultiObj {
    fn drop(&mut self) {
        for t in &mut self.transfers {
            t.cancel.store(true, Ordering::Release);
            if let Some(j) = t.join.take() {
                let _ = j.join();
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_init() -> *mut CurlMultiObj {
    Box::into_raw(Box::new(CurlMultiObj::default()))
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_cleanup(multi: *mut CurlMultiObj) -> c_int {
    if multi.is_null() {
        return CURLM_BAD_HANDLE;
    }
    drop(Box::from_raw(multi));
    CURLM_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_add_handle(
    multi: *mut CurlMultiObj,
    easy: *mut c_void,
) -> c_int {
    if multi.is_null() {
        return CURLM_BAD_HANDLE;
    }
    if easy.is_null() {
        return CURLM_BAD_EASY_HANDLE;
    }
    let m = &mut *multi;
    let addr = easy as usize;
    if m.transfers.iter().any(|t| t.handle == addr) {
        return CURLM_ADDED_ALREADY;
    }
    m.transfers.push(ActiveTransfer {
        handle: addr,
        join: None,
        cancel: Arc::new(AtomicBool::new(false)),
        done_flag: Arc::new(AtomicBool::new(false)),
        started: false,
        finished: false,
    });
    CURLM_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_remove_handle(
    multi: *mut CurlMultiObj,
    easy: *mut c_void,
) -> c_int {
    if multi.is_null() {
        return CURLM_BAD_HANDLE;
    }
    if easy.is_null() {
        return CURLM_BAD_EASY_HANDLE;
    }
    let m = &mut *multi;
    let addr = easy as usize;
    if let Some(pos) = m.transfers.iter().position(|t| t.handle == addr) {
        let mut t = m.transfers.remove(pos);
        t.cancel.store(true, Ordering::Release);
        if let Some(j) = t.join.take() {
            let _ = j.join();
        }
    }
    let (lock, _) = &*m.notify;
    lock.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .done_queue
        .retain(|msg| msg.easy_handle as usize != addr);
    CURLM_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_perform(
    multi: *mut CurlMultiObj,
    running_handles: *mut c_int,
) -> c_int {
    if multi.is_null() {
        return CURLM_BAD_HANDLE;
    }
    let m = &mut *multi;
    m.reap_finished();
    let limit = m.effective_limit();
    let mut active = m
        .transfers
        .iter()
        .filter(|t| t.started && !t.finished)
        .count();

    for t in &mut m.transfers {
        if t.started {
            continue;
        }
        if active >= limit {
            break;
        }
        t.started = true;
        active += 1;
        let ptr_wrap = EasyPtr(t.handle);
        unsafe {
            (*(ptr_wrap.0 as *mut CurlEasyObj))
                .in_flight
                .store(true, Ordering::Release);
        }
        let notify = Arc::clone(&m.notify);
        let cancel = Arc::clone(&t.cancel);
        let done_flag = Arc::clone(&t.done_flag);
        t.join = Some(thread::spawn(move || {
            let ep = ptr_wrap;
            let raw = ep.0 as *mut CurlEasyObj;
            let result = perform_easy_ptr_cancellable(raw, Some(&cancel));
            unsafe {
                (*raw).in_flight.store(false, Ordering::Release);
            }
            let (lock, cvar) = &*notify;
            let mut st = lock.lock().unwrap_or_else(PoisonError::into_inner);
            st.done_queue.push_back(CurlMsg {
                msg: CURLMSG_DONE,
                easy_handle: ep.0 as *mut c_void,
                result,
            });
            st.woke = true;
            done_flag.store(true, Ordering::Release);
            cvar.notify_all();
        }));
    }

    let running = m.transfers.iter().filter(|t| !t.finished).count() as c_int;
    if !running_handles.is_null() {
        *running_handles = running;
    }
    CURLM_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_info_read(
    multi: *mut CurlMultiObj,
    msgs_in_queue: *mut c_int,
) -> *mut CurlMsg {
    if multi.is_null() {
        if !msgs_in_queue.is_null() {
            *msgs_in_queue = 0;
        }
        return ptr::null_mut();
    }
    let m = &mut *multi;
    m.reap_finished();
    let (lock, _) = &*m.notify;
    let mut st = lock.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(msg) = st.done_queue.pop_front() else {
        if !msgs_in_queue.is_null() {
            *msgs_in_queue = 0;
        }
        return ptr::null_mut();
    };
    if !msgs_in_queue.is_null() {
        *msgs_in_queue = st.done_queue.len() as c_int;
    }
    drop(st);
    *m.last_msg = msg;
    (&mut *m.last_msg as *mut CurlMsg).cast()
}

fn wait_impl(multi: *mut CurlMultiObj, timeout_ms: c_int, numfds: *mut c_int) -> c_int {
    if multi.is_null() {
        return CURLM_BAD_HANDLE;
    }
    let m = unsafe { &*multi };
    let (lock, cvar) = &*m.notify;
    let mut st = lock.lock().unwrap_or_else(PoisonError::into_inner);
    let wait_ms = timeout_ms.max(0) as u64;
    if !st.woke && st.done_queue.is_empty() && wait_ms > 0 {
        let (guard, _) = cvar
            .wait_timeout(st, Duration::from_millis(wait_ms))
            .unwrap_or_else(PoisonError::into_inner);
        st = guard;
    }
    let count = i32::from(st.woke || !st.done_queue.is_empty());
    st.woke = false;
    drop(st);
    if !numfds.is_null() {
        unsafe {
            *numfds = count;
        }
    }
    CURLM_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_wait(
    multi: *mut CurlMultiObj,
    _extra_fds: *mut c_void,
    _extra_nfds: u32,
    timeout_ms: c_int,
    numfds: *mut c_int,
) -> c_int {
    wait_impl(multi, timeout_ms, numfds)
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_poll(
    multi: *mut CurlMultiObj,
    _extra_fds: *mut c_void,
    _extra_nfds: u32,
    timeout_ms: c_int,
    numfds: *mut c_int,
) -> c_int {
    wait_impl(multi, timeout_ms, numfds)
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_wakeup(multi: *mut CurlMultiObj) -> c_int {
    if multi.is_null() {
        return CURLM_BAD_HANDLE;
    }
    let m = &*multi;
    let (lock, cvar) = &*m.notify;
    let mut st = lock.lock().unwrap_or_else(PoisonError::into_inner);
    st.woke = true;
    cvar.notify_all();
    CURLM_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_setopt(
    multi: *mut CurlMultiObj,
    option: c_int,
    value: usize,
) -> c_int {
    if multi.is_null() {
        return CURLM_BAD_HANDLE;
    }
    let m = &mut *multi;
    match option {
        CURLMOPT_MAXCONNECTS | CURLMOPT_MAX_TOTAL_CONNECTIONS | CURLMOPT_MAX_HOST_CONNECTIONS => {
            let lim = value as i32;
            m.max_connections = if lim > 0 { lim as usize } else { 0 };
            CURLM_OK
        }
        _ => CURLMOPT_OK_FALLBACK,
    }
}

const CURLMOPT_OK_FALLBACK: c_int = CURLM_OK;

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_strerror(code: c_int) -> *const c_char {
    match code {
        CURLM_OK => c"No error".as_ptr(),
        CURLM_BAD_HANDLE => c"Invalid multi handle".as_ptr(),
        CURLM_BAD_EASY_HANDLE => c"Invalid easy handle".as_ptr(),
        CURLM_INTERNAL_ERROR => c"Internal error".as_ptr(),
        CURLM_ADDED_ALREADY => c"Easy handle already added".as_ptr(),
        CURLM_UNKNOWN_OPTION => c"Unknown multi option".as_ptr(),
        _ => c"CURLMcode unknown".as_ptr(),
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_fdset(
    multi: *mut CurlMultiObj,
    _read_fd_set: *mut c_void,
    _write_fd_set: *mut c_void,
    _exc_fd_set: *mut c_void,
    max_fd: *mut c_int,
) -> c_int {
    if multi.is_null() {
        return CURLM_BAD_HANDLE;
    }
    if !max_fd.is_null() {
        *max_fd = -1;
    }
    CURLM_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_timeout(
    multi: *mut CurlMultiObj,
    milliseconds: *mut c_long,
) -> c_int {
    if multi.is_null() {
        return CURLM_BAD_HANDLE;
    }
    if milliseconds.is_null() {
        return CURLM_INTERNAL_ERROR;
    }
    let m = &mut *multi;
    m.reap_finished();
    let has_pending = m.transfers.iter().any(|t| !t.finished);
    *milliseconds = if has_pending { 0 } else { -1 };
    CURLM_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_assign(
    multi: *mut CurlMultiObj,
    sockfd: isize,
    sockp: *mut c_void,
) -> c_int {
    if multi.is_null() {
        return CURLM_BAD_HANDLE;
    }
    let m = &mut *multi;
    if sockp.is_null() {
        m.socket_ptrs.remove(&sockfd);
    } else {
        m.socket_ptrs.insert(sockfd, sockp as usize);
    }
    CURLM_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_multi_socket_action(
    multi: *mut CurlMultiObj,
    _s: isize,
    _ev_bitmask: c_int,
    running_handles: *mut c_int,
) -> c_int {
    curl_multi_perform(multi, running_handles)
}
