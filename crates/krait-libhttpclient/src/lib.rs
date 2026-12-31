// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

pub mod http_call;
pub mod mock;
pub mod trace;
pub mod websocket;

use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};

pub const S_OK: i32 = 0;
pub const E_FAIL: i32 = 0x8000_4005u32 as i32;
pub const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;

pub type HCMemAllocFunction = extern "win64" fn(size: usize, memory_type: u32) -> *mut c_void;
pub type HCMemFreeFunction = extern "win64" fn(pointer: *mut c_void, memory_type: u32);
pub type HCCallRoutedHandler = extern "win64" fn(call: *mut c_void, context: *mut c_void);
pub type HCHttpCallPerformFunction = extern "win64" fn(
    call: *mut c_void,
    async_block: *mut KraitAsyncBlock,
    context: *mut c_void,
    env: *mut c_void,
);

pub type HCHttpPerformFn =
    extern "win64" fn(call: *mut c_void, async_block: *mut KraitAsyncBlock, context: *mut c_void);

#[derive(Clone, Copy)]
struct RoutedCallEntry {
    id: i32,
    handler: HCCallRoutedHandler,
    context: usize,
}

#[derive(Default)]
struct GlobalState {
    initialized: bool,
    global_proxy: String,
    disable_ssl_asserts: bool,
    mem_alloc: Option<HCMemAllocFunction>,
    mem_free: Option<HCMemFreeFunction>,
    routed_handlers: Vec<RoutedCallEntry>,
    perform_fn: Option<HCHttpPerformFn>,
    perform_ctx: usize,
}

fn global_state() -> &'static Mutex<GlobalState> {
    static STATE: OnceLock<Mutex<GlobalState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(GlobalState::default()))
}

static SUSPENDED: AtomicBool = AtomicBool::new(false);
static NEXT_ROUTED_ID: AtomicI32 = AtomicI32::new(1);

pub(crate) fn is_suspended() -> bool {
    SUSPENDED.load(Ordering::Acquire)
}

pub(crate) fn custom_perform_function() -> Option<(HCHttpPerformFn, usize)> {
    let st = global_state().lock().unwrap_or_else(|e| e.into_inner());
    st.perform_fn.map(|f| (f, st.perform_ctx))
}

pub(crate) fn invoke_call_routed_handlers(call: *mut c_void) {
    let handlers: Vec<RoutedCallEntry> = global_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .routed_handlers
        .clone();
    for entry in handlers {
        (entry.handler)(call, entry.context as *mut c_void);
    }
}

pub(crate) unsafe fn complete_async_block(async_block: *mut KraitAsyncBlock, status: i32) {
    if async_block.is_null() {
        return;
    }
    krait_xgameruntime::XAsyncComplete(async_block, status, 0);
}

#[no_mangle]
pub unsafe extern "win64" fn HCInitialize(_args: *const c_void) -> i32 {
    let mut st = global_state().lock().unwrap_or_else(|e| e.into_inner());
    st.initialized = true;
    drop(st);
    trace::HCTraceInit();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCCleanup() {
    let mut st = global_state().lock().unwrap_or_else(|e| e.into_inner());
    st.initialized = false;
    st.routed_handlers.clear();
    st.perform_fn = None;
    st.perform_ctx = 0;
    drop(st);
    let _ = mock::HCMockClearMocks();
    trace::HCTraceCleanup();
}

#[no_mangle]
pub unsafe extern "win64" fn HCCleanupAsync(async_block: *mut KraitAsyncBlock) -> i32 {
    HCCleanup();
    complete_async_block(async_block, S_OK);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCIsInitialized() -> bool {
    global_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .initialized
}

#[no_mangle]
pub unsafe extern "win64" fn HCGetLibVersion(version: *mut *const c_char) -> i32 {
    if version.is_null() {
        return E_INVALIDARG;
    }
    *version = c"2.12.0-krait".as_ptr();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCSetGlobalProxy(proxy_uri: *const c_char) -> i32 {
    let mut st = global_state().lock().unwrap_or_else(|e| e.into_inner());
    st.global_proxy = if proxy_uri.is_null() {
        String::new()
    } else {
        CStr::from_ptr(proxy_uri).to_string_lossy().into_owned()
    };
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWinHttpSuspend() {
    SUSPENDED.store(true, Ordering::Release);
}

#[no_mangle]
pub unsafe extern "win64" fn HCWinHttpResume() {
    SUSPENDED.store(false, Ordering::Release);
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpDisableAssertsForSSLValidationInDevSandboxes(
    disable: bool,
) -> i32 {
    global_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .disable_ssl_asserts = disable;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMemSetFunctions(
    mem_alloc_func: Option<HCMemAllocFunction>,
    mem_free_func: Option<HCMemFreeFunction>,
) -> i32 {
    let mut st = global_state().lock().unwrap_or_else(|e| e.into_inner());
    st.mem_alloc = mem_alloc_func;
    st.mem_free = mem_free_func;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMemGetFunctions(
    mem_alloc_func: *mut Option<HCMemAllocFunction>,
    mem_free_func: *mut Option<HCMemFreeFunction>,
) -> i32 {
    if mem_alloc_func.is_null() || mem_free_func.is_null() {
        return E_INVALIDARG;
    }
    let st = global_state().lock().unwrap_or_else(|e| e.into_inner());
    *mem_alloc_func = st.mem_alloc;
    *mem_free_func = st.mem_free;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCAddCallRoutedHandler(
    handler: Option<HCCallRoutedHandler>,
    context: *mut c_void,
) -> i32 {
    let Some(h) = handler else {
        return 0;
    };
    let id = NEXT_ROUTED_ID.fetch_add(1, Ordering::Relaxed);
    global_state()
        .lock()
        .unwrap()
        .routed_handlers
        .push(RoutedCallEntry {
            id,
            handler: h,
            context: context as usize,
        });
    id
}

#[no_mangle]
pub unsafe extern "win64" fn HCRemoveCallRoutedHandler(handler_context: i32) {
    global_state()
        .lock()
        .unwrap()
        .routed_handlers
        .retain(|e| e.id != handler_context);
}

#[no_mangle]
pub unsafe extern "win64" fn HCSetHttpCallPerformFunction(
    perform_func: Option<HCHttpPerformFn>,
    perform_func_context: *mut c_void,
) -> i32 {
    let mut st = global_state().lock().unwrap_or_else(|e| e.into_inner());
    st.perform_fn = perform_func;
    st.perform_ctx = perform_func_context as usize;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCGetHttpCallPerformFunction(
    perform_func: *mut Option<HCHttpPerformFn>,
    perform_func_context: *mut *mut c_void,
) -> i32 {
    if perform_func.is_null() || perform_func_context.is_null() {
        return E_INVALIDARG;
    }
    let st = global_state().lock().unwrap_or_else(|e| e.into_inner());
    *perform_func = st.perform_fn;
    *perform_func_context = st.perform_ctx as *mut c_void;
    S_OK
}
