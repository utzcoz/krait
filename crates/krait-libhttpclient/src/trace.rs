// SPDX-License-Identifier: GPL-3.0-only

use crate::{E_INVALIDARG, S_OK};
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const HC_TRACE_LEVEL_OFF: u32 = 0;
pub const HC_TRACE_LEVEL_ERROR: u32 = 1;
pub const HC_TRACE_LEVEL_WARNING: u32 = 2;
pub const HC_TRACE_LEVEL_IMPORTANT: u32 = 3;
pub const HC_TRACE_LEVEL_INFORMATION: u32 = 4;
pub const HC_TRACE_LEVEL_VERBOSE: u32 = 5;

pub type HCTraceCallback = extern "win64" fn(
    area_name: *const c_char,
    level: u32,
    thread_id: u64,
    timestamp: u64,
    message: *const c_char,
);

pub type HCTraceGetTimeCb = extern "win64" fn() -> u64;
pub type HCTraceGetThreadIdCb = extern "win64" fn() -> u64;

static TRACE_LEVEL: AtomicU32 = AtomicU32::new(HC_TRACE_LEVEL_OFF);
static TRACE_ETW_ENABLED: AtomicBool = AtomicBool::new(false);
static TRACE_DEBUGGER_ENABLED: AtomicBool = AtomicBool::new(false);
static NEXT_SCOPE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct TraceState {
    initialized: bool,
    client_cb: Option<HCTraceCallback>,
    time_cb: Option<HCTraceGetTimeCb>,
    tid_cb: Option<HCTraceGetThreadIdCb>,
}

fn trace_state() -> &'static Mutex<TraceState> {
    static STATE: OnceLock<Mutex<TraceState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(TraceState::default()))
}

pub fn emit_trace(area: &str, level: u32, msg: &str) {
    if level == HC_TRACE_LEVEL_OFF || level > TRACE_LEVEL.load(Ordering::Relaxed) {
        return;
    }
    let (client_cb, time_cb, tid_cb) = {
        let st = trace_state().lock().unwrap_or_else(|e| e.into_inner());
        (st.client_cb, st.time_cb, st.tid_cb)
    };
    if let Some(cb) = client_cb {
        let c_area = CString::new(area).unwrap_or_default();
        let c_msg = CString::new(msg).unwrap_or_default();
        let ts = time_cb.map_or(0, |f| f());
        let tid = tid_cb.map_or(1, |f| f());
        cb(c_area.as_ptr(), level, tid, ts, c_msg.as_ptr());
    }
}

#[no_mangle]
pub unsafe extern "win64" fn HCSettingsGetTraceLevel(trace_level: *mut u32) -> i32 {
    if trace_level.is_null() {
        return E_INVALIDARG;
    }
    *trace_level = TRACE_LEVEL.load(Ordering::Relaxed);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCSettingsSetTraceLevel(trace_level: u32) -> i32 {
    TRACE_LEVEL.store(trace_level.min(HC_TRACE_LEVEL_VERBOSE), Ordering::Relaxed);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCTraceInit() {
    trace_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .initialized = true;
}

#[no_mangle]
pub unsafe extern "win64" fn HCTraceCleanup() {
    let mut st = trace_state().lock().unwrap_or_else(|e| e.into_inner());
    st.initialized = false;
    st.client_cb = None;
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct HCTraceImplArea {
    pub name: *const c_char,
    pub verbosity: u32,
}

#[no_mangle]
pub unsafe extern "win64" fn HCTraceImplMessage(
    area: *const HCTraceImplArea,
    level: u32,
    message: *const c_char,
) {
    if area.is_null() || (*area).name.is_null() || message.is_null() {
        return;
    }
    let area_name = CStr::from_ptr((*area).name).to_string_lossy();
    let msg = CStr::from_ptr(message).to_string_lossy();
    emit_trace(&area_name, level, &msg);
}

#[no_mangle]
pub unsafe extern "win64" fn HCTraceImplMessage_v(
    area: *const HCTraceImplArea,
    level: u32,
    format: *const c_char,
    _args: *const c_void,
) {
    HCTraceImplMessage(area, level, format);
}

#[no_mangle]
pub unsafe extern "win64" fn HCTraceImplScopeId() -> u64 {
    NEXT_SCOPE_ID.fetch_add(1, Ordering::Relaxed)
}

#[no_mangle]
pub unsafe extern "win64" fn HCTraceSetClientCallback(callback: Option<HCTraceCallback>) {
    trace_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .client_cb = callback;
}

#[no_mangle]
pub unsafe extern "win64" fn HCTraceSetEtwEnabled(enabled: bool) {
    TRACE_ETW_ENABLED.store(enabled, Ordering::Relaxed);
}

#[no_mangle]
pub unsafe extern "win64" fn HCTraceSetPlatformCallbacks(
    get_time_cb: Option<HCTraceGetTimeCb>,
    get_tid_cb: Option<HCTraceGetThreadIdCb>,
) {
    let mut st = trace_state().lock().unwrap_or_else(|e| e.into_inner());
    st.time_cb = get_time_cb;
    st.tid_cb = get_tid_cb;
}

#[no_mangle]
pub unsafe extern "win64" fn HCTraceSetTraceToDebugger(trace_to_debugger: bool) {
    TRACE_DEBUGGER_ENABLED.store(trace_to_debugger, Ordering::Relaxed);
}
