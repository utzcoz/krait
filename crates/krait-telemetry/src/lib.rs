// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::ThreadId;

pub type PixLabelCallback = extern "C" fn(kind: i32, label: *const c_char, color: u32);

static ETW_WRITES: AtomicU64 = AtomicU64::new(0);
static NEXT_ETW_HANDLE: AtomicU64 = AtomicU64::new(1);
static PIX_MARKERS: AtomicU64 = AtomicU64::new(0);
static PIX_CALLBACK: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

fn pix_stacks() -> &'static Mutex<HashMap<ThreadId, Vec<String>>> {
    static STACKS: OnceLock<Mutex<HashMap<ThreadId, Vec<String>>>> = OnceLock::new();
    STACKS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn pix_set_label_callback(cb: Option<PixLabelCallback>) {
    let ptr = cb.map_or(std::ptr::null_mut(), |f| f as *mut c_void);
    PIX_CALLBACK.store(ptr, Ordering::Release);
}

fn load_pix_callback() -> Option<PixLabelCallback> {
    let ptr = PIX_CALLBACK.load(Ordering::Acquire);
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute::<*mut c_void, PixLabelCallback>(ptr) })
    }
}

pub fn pix_current_breadcrumb() -> String {
    let guard = pix_stacks().lock().unwrap();
    let tid = std::thread::current().id();
    match guard.get(&tid) {
        Some(stack) if !stack.is_empty() => stack.join(" / "),
        _ => String::new(),
    }
}

pub fn reset_telemetry_counters() {
    PIX_MARKERS.store(0, Ordering::Relaxed);
    let mut guard = pix_stacks().lock().unwrap();
    guard.remove(&std::thread::current().id());
    ETW_WRITES.store(0, Ordering::Relaxed);
}

pub fn etw_event_count() -> u64 {
    ETW_WRITES.load(Ordering::Relaxed)
}

pub fn pix_marker_count() -> u64 {
    PIX_MARKERS.load(Ordering::Relaxed)
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventRegister(
    _provider_id: *const c_void,
    _enable_cb: *const c_void,
    _ctx: *mut c_void,
    handle: *mut u64,
) -> u32 {
    if !handle.is_null() {
        *handle = NEXT_ETW_HANDLE.fetch_add(1, Ordering::Relaxed);
    }
    0
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventWrite(
    _handle: u64,
    _descriptor: *const c_void,
    _count: u32,
    _data: *const c_void,
) -> u32 {
    ETW_WRITES.fetch_add(1, Ordering::Relaxed);
    0
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventUnregister(_handle: u64) -> u32 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn PIXBeginEvent(
    _cmd_list: *mut c_void,
    color: u32,
    format: *const c_char,
) {
    let label = if format.is_null() {
        "<unnamed>".to_owned()
    } else {
        CStr::from_ptr(format).to_string_lossy().into_owned()
    };
    {
        let mut guard = pix_stacks().lock().unwrap();
        guard
            .entry(std::thread::current().id())
            .or_default()
            .push(label.clone());
    }
    PIX_MARKERS.fetch_add(1, Ordering::Relaxed);
    if let Some(cb) = load_pix_callback() {
        let c_label = CString::new(label).unwrap_or_default();
        cb(1, c_label.as_ptr(), color);
    }
}

#[no_mangle]
pub unsafe extern "win64" fn PIXEndEvent(_cmd_list: *mut c_void) {
    {
        let mut guard = pix_stacks().lock().unwrap();
        let tid = std::thread::current().id();
        if let Some(stack) = guard.get_mut(&tid) {
            stack.pop();
            if stack.is_empty() {
                guard.remove(&tid);
            }
        }
    }
    if let Some(cb) = load_pix_callback() {
        cb(2, std::ptr::null(), 0);
    }
}

#[no_mangle]
pub unsafe extern "win64" fn PIXSetMarker(
    _cmd_list: *mut c_void,
    color: u32,
    format: *const c_char,
) {
    let label = if format.is_null() {
        "<marker>".to_owned()
    } else {
        CStr::from_ptr(format).to_string_lossy().into_owned()
    };
    PIX_MARKERS.fetch_add(1, Ordering::Relaxed);
    if let Some(cb) = load_pix_callback() {
        let c_label = CString::new(label).unwrap_or_default();
        cb(3, c_label.as_ptr(), color);
    }
}
