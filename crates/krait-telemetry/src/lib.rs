// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use std::cell::{RefCell, UnsafeCell};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU64, AtomicUsize, Ordering,
};
use std::sync::{Mutex, OnceLock};

fn lock_unpoisoned<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

static ETW_PROVIDER_COUNT: AtomicUsize = AtomicUsize::new(0);

pub const ERROR_SUCCESS: u32 = 0;
pub const ERROR_INVALID_HANDLE: u32 = 6;
pub const ERROR_INVALID_PARAMETER: u32 = 87;

pub const EVENT_ACTIVITY_CTRL_GET_ID: u32 = 1;
pub const EVENT_ACTIVITY_CTRL_SET_ID: u32 = 2;
pub const EVENT_ACTIVITY_CTRL_CREATE_ID: u32 = 3;
pub const EVENT_ACTIVITY_CTRL_GET_SET_ID: u32 = 4;
pub const EVENT_ACTIVITY_CTRL_CREATE_SET_ID: u32 = 5;

pub const PIX_CAPTURE_TIMING: u32 = 1 << 0;
pub const PIX_CAPTURE_GPU: u32 = 1 << 1;

pub type PixLabelCallback = extern "C" fn(kind: i32, label: *const c_char, color: u32);

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EtwGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl EtwGuid {
    pub const fn zero() -> Self {
        Self {
            data1: 0,
            data2: 0,
            data3: 0,
            data4: [0u8; 8],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct EtwEventDescriptor {
    pub id: u16,
    pub version: u8,
    pub channel: u8,
    pub level: u8,
    pub opcode: u8,
    pub task: u16,
    pub keyword: u64,
}

#[repr(C)]
pub struct PixEventsThreadInfo {
    pub block: *mut u64,
    pub end: *mut u64,
    pub biased_event_memory: *mut u64,
    pub reserved: u64,
}

#[derive(Clone, Debug)]
struct EtwProvider {
    provider_id: EtwGuid,
    enabled: bool,
    level: u8,
    keyword_any: u64,
    info_class: u32,
    info_data: Vec<u8>,
}

#[derive(Clone, Debug)]
struct TraceGuidRegistration {
    guid: EtwGuid,
    active: bool,
}

struct TelemetryState {
    etw_providers: HashMap<u64, EtwProvider>,
    trace_guids: HashMap<u64, TraceGuidRegistration>,
    pix_counters: HashMap<String, f32>,
    pix_target_window: usize,
    pix_last_fence_event: usize,
}

impl TelemetryState {
    fn new() -> Self {
        Self {
            etw_providers: HashMap::new(),
            trace_guids: HashMap::new(),
            pix_counters: HashMap::new(),
            pix_target_window: 0,
            pix_last_fence_event: 0,
        }
    }
}

fn state() -> &'static Mutex<TelemetryState> {
    static STATE: OnceLock<Mutex<TelemetryState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(TelemetryState::new()))
}

static ETW_WRITES: AtomicU64 = AtomicU64::new(0);
static NEXT_ETW_HANDLE: AtomicU64 = AtomicU64::new(1);
static NEXT_TRACE_GUID_HANDLE: AtomicU64 = AtomicU64::new(1);
const TRACE_GUID_HANDLE_TAG: u64 = 1u64 << 62;
static NEXT_ACTIVITY_SEQ: AtomicU64 = AtomicU64::new(1);
static PIX_MARKERS: AtomicU64 = AtomicU64::new(0);
static PIX_CAPTURE_STATE: AtomicU32 = AtomicU32::new(0);
static PIX_GPU_CAPTURE_FRAMES: AtomicU32 = AtomicU32::new(0);
static PIX_FENCE_WAKE_COUNT: AtomicU64 = AtomicU64::new(0);
static PIX_CALLBACK: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static ETW_DEFAULT_ENABLED: AtomicBool = AtomicBool::new(false);
static PIX_TIMING_CAPTURE_RESULT: AtomicI32 = AtomicI32::new(0);

const PIX_BLOCK_WORDS: usize = 2048;
const PIX_BIASED_LIMIT_WORDS: usize = 1024;
const MAX_PIX_STACK_DEPTH: usize = 256;

struct LocalPixBlock {
    words_ptr: *mut [u64; PIX_BLOCK_WORDS],
    info: PixEventsThreadInfo,
}

impl LocalPixBlock {
    fn new() -> Self {
        let words_ptr = Box::into_raw(Box::new([0u64; PIX_BLOCK_WORDS]));
        let start = words_ptr.cast::<u64>();
        let end = unsafe { start.add(PIX_BIASED_LIMIT_WORDS) };
        Self {
            words_ptr,
            info: PixEventsThreadInfo {
                block: start,
                end,
                biased_event_memory: start,
                reserved: 0,
            },
        }
    }

    unsafe fn reset_raw(this: *mut Self) {
        let start = (*this).words_ptr.cast::<u64>();
        (*this).info.block = start;
        (*this).info.end = start.add(PIX_BIASED_LIMIT_WORDS);
        (*this).info.biased_event_memory = start;
        (*this).info.reserved = 0;
    }
}

impl Drop for LocalPixBlock {
    fn drop(&mut self) {
        if !self.words_ptr.is_null() {
            unsafe {
                drop(Box::from_raw(self.words_ptr));
            }
            self.words_ptr = std::ptr::null_mut();
        }
    }
}

thread_local! {
    static LOCAL_ACTIVITY_ID: RefCell<EtwGuid> = const { RefCell::new(EtwGuid::zero()) };
    static LOCAL_PIX_BLOCK: UnsafeCell<LocalPixBlock> = UnsafeCell::new(LocalPixBlock::new());
    static LOCAL_PIX_STACK: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn generate_activity_id() -> EtwGuid {
    let seq = NEXT_ACTIVITY_SEQ.fetch_add(1, Ordering::Relaxed);
    EtwGuid {
        data1: (seq & 0xFFFF_FFFF) as u32,
        data2: ((seq >> 32) & 0xFFFF) as u16,
        data3: 0x4000 | (((seq >> 48) & 0x0FFF) as u16),
        data4: [
            0x80 | ((seq & 0x3F) as u8),
            0x4B,
            0x52,
            0x41,
            0x49,
            0x54,
            ((seq >> 8) & 0xFF) as u8,
            (seq & 0xFF) as u8,
        ],
    }
}

fn utf16_ptr_to_lossy(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut units = Vec::new();
    let mut len = 0usize;
    unsafe {
        while len < 4096 {
            let ch = core::ptr::read_unaligned(ptr.add(len));
            if ch == 0 {
                break;
            }
            units.push(ch);
            len += 1;
        }
    }
    String::from_utf16_lossy(&units)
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
    LOCAL_PIX_STACK
        .try_with(|stack| {
            let s = stack.borrow();
            if s.is_empty() {
                String::new()
            } else {
                s.join(" / ")
            }
        })
        .unwrap_or_default()
}

pub fn pix_get_counter(name: &str) -> Option<f32> {
    lock_unpoisoned(state()).pix_counters.get(name).copied()
}

pub fn pix_fence_wake_count() -> u64 {
    PIX_FENCE_WAKE_COUNT.load(Ordering::Relaxed)
}

pub fn pix_gpu_capture_frame_count() -> u32 {
    PIX_GPU_CAPTURE_FRAMES.load(Ordering::Relaxed)
}

pub fn pix_target_window() -> usize {
    lock_unpoisoned(state()).pix_target_window
}

pub fn etw_set_default_enabled(enabled: bool) {
    ETW_DEFAULT_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn etw_set_provider_enabled(handle: u64, enabled: bool, level: u8, keyword_any: u64) -> bool {
    let mut st = lock_unpoisoned(state());
    if let Some(provider) = st.etw_providers.get_mut(&handle) {
        provider.enabled = enabled;
        provider.level = level;
        provider.keyword_any = keyword_any;
        true
    } else {
        false
    }
}

pub fn etw_provider_info(handle: u64) -> Option<(u32, Vec<u8>)> {
    lock_unpoisoned(state())
        .etw_providers
        .get(&handle)
        .map(|p| (p.info_class, p.info_data.clone()))
}

pub fn etw_registered_provider_count() -> usize {
    ETW_PROVIDER_COUNT.load(Ordering::Acquire)
}

pub fn etw_registered_trace_guid_count() -> usize {
    lock_unpoisoned(state()).trace_guids.len()
}

pub fn reset_telemetry_counters() {
    PIX_MARKERS.store(0, Ordering::Relaxed);
    PIX_CAPTURE_STATE.store(0, Ordering::Relaxed);
    PIX_GPU_CAPTURE_FRAMES.store(0, Ordering::Relaxed);
    PIX_FENCE_WAKE_COUNT.store(0, Ordering::Relaxed);
    PIX_TIMING_CAPTURE_RESULT.store(0, Ordering::Relaxed);
    ETW_WRITES.store(0, Ordering::Relaxed);
    ETW_DEFAULT_ENABLED.store(false, Ordering::Relaxed);
    let _ = LOCAL_PIX_STACK.try_with(|s| s.borrow_mut().clear());
    {
        let mut st = lock_unpoisoned(state());
        st.pix_counters.clear();
        st.pix_target_window = 0;
        st.pix_last_fence_event = 0;
    }
    let _ = LOCAL_ACTIVITY_ID.try_with(|id| {
        *id.borrow_mut() = EtwGuid::zero();
    });
}

pub fn etw_event_count() -> u64 {
    ETW_WRITES.load(Ordering::Relaxed)
}

pub fn pix_marker_count() -> u64 {
    PIX_MARKERS.load(Ordering::Relaxed)
}

fn emit_pix_begin(color: u32, format: *const c_char, push_cpu_stack: bool) {
    if push_cpu_stack {
        let label = if format.is_null() {
            "<unnamed>".to_owned()
        } else {
            unsafe { CStr::from_ptr(format) }
                .to_string_lossy()
                .into_owned()
        };
        let _ = LOCAL_PIX_STACK.try_with(|s| {
            let mut stack = s.borrow_mut();
            if stack.len() < MAX_PIX_STACK_DEPTH {
                stack.push(label);
            }
        });
    }
    PIX_MARKERS.fetch_add(1, Ordering::Relaxed);
    if let Some(cb) = load_pix_callback() {
        let ptr = if format.is_null() {
            c"<unnamed>".as_ptr()
        } else {
            format
        };
        cb(1, ptr, color);
    }
}

fn emit_pix_end(pop_cpu_stack: bool) {
    if pop_cpu_stack {
        let _ = LOCAL_PIX_STACK.try_with(|s| {
            s.borrow_mut().pop();
        });
    }
    if let Some(cb) = load_pix_callback() {
        cb(2, std::ptr::null(), 0);
    }
}

fn emit_pix_marker(color: u32, format: *const c_char) {
    PIX_MARKERS.fetch_add(1, Ordering::Relaxed);
    if let Some(cb) = load_pix_callback() {
        let ptr = if format.is_null() {
            c"<marker>".as_ptr()
        } else {
            format
        };
        cb(3, ptr, color);
    }
}

fn record_etw_write(handle: u64) -> u32 {
    if ETW_PROVIDER_COUNT.load(Ordering::Acquire) == 0 {
        return ERROR_INVALID_HANDLE;
    }
    let st = lock_unpoisoned(state());
    if !st.etw_providers.contains_key(&handle) {
        return ERROR_INVALID_HANDLE;
    }
    drop(st);
    ETW_WRITES.fetch_add(1, Ordering::Relaxed);
    ERROR_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventRegister(
    provider_id: *const c_void,
    _enable_cb: *const c_void,
    _ctx: *mut c_void,
    handle: *mut u64,
) -> u32 {
    if handle.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let guid = if provider_id.is_null() {
        EtwGuid::zero()
    } else {
        core::ptr::read_unaligned(provider_id as *const EtwGuid)
    };
    let h = NEXT_ETW_HANDLE.fetch_add(1, Ordering::Relaxed);
    let enabled = ETW_DEFAULT_ENABLED.load(Ordering::Relaxed);
    lock_unpoisoned(state()).etw_providers.insert(
        h,
        EtwProvider {
            provider_id: guid,
            enabled,
            level: if enabled { 5 } else { 0 },
            keyword_any: if enabled { u64::MAX } else { 0 },
            info_class: 0,
            info_data: Vec::new(),
        },
    );
    ETW_PROVIDER_COUNT.fetch_add(1, Ordering::Release);
    core::ptr::write_unaligned(handle, h);
    ERROR_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventUnregister(handle: u64) -> u32 {
    if handle == 0 {
        return ERROR_SUCCESS;
    }
    let mut st = lock_unpoisoned(state());
    if st.etw_providers.remove(&handle).is_some() {
        ETW_PROVIDER_COUNT.fetch_sub(1, Ordering::Release);
        ERROR_SUCCESS
    } else {
        ERROR_INVALID_HANDLE
    }
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventWrite(
    handle: u64,
    _descriptor: *const c_void,
    _count: u32,
    _data: *const c_void,
) -> u32 {
    record_etw_write(handle)
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventWriteTransfer(
    handle: u64,
    _descriptor: *const c_void,
    _activity_id: *const c_void,
    _related_activity_id: *const c_void,
    _count: u32,
    _data: *const c_void,
) -> u32 {
    record_etw_write(handle)
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventWriteString(
    handle: u64,
    _level: u8,
    _keyword: u64,
    message: *const u16,
) -> u32 {
    let _text = utf16_ptr_to_lossy(message);
    record_etw_write(handle)
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventWriteEx(
    handle: u64,
    _descriptor: *const c_void,
    _filter: u64,
    _flags: u32,
    _activity_id: *const c_void,
    _related_activity_id: *const c_void,
    _count: u32,
    _data: *const c_void,
) -> u32 {
    record_etw_write(handle)
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventEnabled(handle: u64, descriptor: *const c_void) -> u8 {
    if ETW_PROVIDER_COUNT.load(Ordering::Acquire) == 0 {
        return 0;
    }
    let st = lock_unpoisoned(state());
    let Some(provider) = st.etw_providers.get(&handle) else {
        return 0;
    };
    if !provider.enabled {
        return 0;
    }
    if descriptor.is_null() {
        return 1;
    }
    let desc = core::ptr::read_unaligned(descriptor as *const EtwEventDescriptor);
    let level_ok = provider.level == 0 || desc.level <= provider.level;
    let kw_ok = desc.keyword == 0
        || provider.keyword_any == 0
        || (desc.keyword & provider.keyword_any) != 0;
    u8::from(level_ok && kw_ok)
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventProviderEnabled(handle: u64, level: u8, keyword: u64) -> u8 {
    if ETW_PROVIDER_COUNT.load(Ordering::Acquire) == 0 {
        return 0;
    }
    let st = lock_unpoisoned(state());
    let Some(provider) = st.etw_providers.get(&handle) else {
        return 0;
    };
    if !provider.enabled {
        return 0;
    }
    let level_ok = provider.level == 0 || level <= provider.level;
    let kw_ok = keyword == 0 || provider.keyword_any == 0 || (keyword & provider.keyword_any) != 0;
    u8::from(level_ok && kw_ok)
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventActivityIdControl(
    control_code: u32,
    activity_id: *mut EtwGuid,
) -> u32 {
    if activity_id.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    match control_code {
        EVENT_ACTIVITY_CTRL_GET_ID => {
            let cur = LOCAL_ACTIVITY_ID
                .try_with(|id| *id.borrow())
                .unwrap_or_else(|_| EtwGuid::zero());
            core::ptr::write_unaligned(activity_id, cur);
            ERROR_SUCCESS
        }
        EVENT_ACTIVITY_CTRL_SET_ID => {
            let new_id = core::ptr::read_unaligned(activity_id);
            let _ = LOCAL_ACTIVITY_ID.try_with(|id| {
                *id.borrow_mut() = new_id;
            });
            ERROR_SUCCESS
        }
        EVENT_ACTIVITY_CTRL_CREATE_ID => {
            core::ptr::write_unaligned(activity_id, generate_activity_id());
            ERROR_SUCCESS
        }
        EVENT_ACTIVITY_CTRL_GET_SET_ID => {
            let new_id = core::ptr::read_unaligned(activity_id);
            let prev = LOCAL_ACTIVITY_ID
                .try_with(|id| {
                    let mut slot = id.borrow_mut();
                    let prev = *slot;
                    *slot = new_id;
                    prev
                })
                .unwrap_or_else(|_| EtwGuid::zero());
            core::ptr::write_unaligned(activity_id, prev);
            ERROR_SUCCESS
        }
        EVENT_ACTIVITY_CTRL_CREATE_SET_ID => {
            let created = generate_activity_id();
            let prev = LOCAL_ACTIVITY_ID
                .try_with(|id| {
                    let mut slot = id.borrow_mut();
                    let prev = *slot;
                    *slot = created;
                    prev
                })
                .unwrap_or_else(|_| EtwGuid::zero());
            core::ptr::write_unaligned(activity_id, prev);
            ERROR_SUCCESS
        }
        _ => ERROR_INVALID_PARAMETER,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn EtwEventSetInformation(
    handle: u64,
    information_class: u32,
    event_information: *const c_void,
    information_length: u32,
) -> u32 {
    if information_length > 0 && event_information.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let mut st = lock_unpoisoned(state());
    let Some(provider) = st.etw_providers.get_mut(&handle) else {
        return ERROR_INVALID_HANDLE;
    };
    provider.info_class = information_class;
    provider.info_data = if information_length == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(event_information as *const u8, information_length as usize)
            .to_vec()
    };
    ERROR_SUCCESS
}

unsafe fn register_trace_guids_impl(
    control_guid: *const EtwGuid,
    registration_handle: *mut u64,
) -> u32 {
    if registration_handle.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let guid = if control_guid.is_null() {
        EtwGuid::zero()
    } else {
        core::ptr::read_unaligned(control_guid)
    };
    let h = NEXT_TRACE_GUID_HANDLE.fetch_add(1, Ordering::Relaxed) | TRACE_GUID_HANDLE_TAG;
    lock_unpoisoned(state())
        .trace_guids
        .insert(h, TraceGuidRegistration { guid, active: true });
    core::ptr::write_unaligned(registration_handle, h);
    ERROR_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn EtwRegisterTraceGuidsW(
    _request_address: *const c_void,
    _request_context: *mut c_void,
    control_guid: *const EtwGuid,
    _guid_count: u32,
    _trace_guid_reg: *const c_void,
    _mof_image_path: *const u16,
    _mof_resource_name: *const u16,
    registration_handle: *mut u64,
) -> u32 {
    register_trace_guids_impl(control_guid, registration_handle)
}

#[no_mangle]
pub unsafe extern "win64" fn EtwRegisterTraceGuidsA(
    _request_address: *const c_void,
    _request_context: *mut c_void,
    control_guid: *const EtwGuid,
    _guid_count: u32,
    _trace_guid_reg: *const c_void,
    _mof_image_path: *const c_char,
    _mof_resource_name: *const c_char,
    registration_handle: *mut u64,
) -> u32 {
    register_trace_guids_impl(control_guid, registration_handle)
}

#[no_mangle]
pub unsafe extern "win64" fn EtwUnregisterTraceGuids(registration_handle: u64) -> u32 {
    if registration_handle == 0 {
        return ERROR_INVALID_HANDLE;
    }
    let mut st = lock_unpoisoned(state());
    if st.trace_guids.remove(&registration_handle).is_some() {
        ERROR_SUCCESS
    } else {
        ERROR_INVALID_HANDLE
    }
}

#[no_mangle]
pub unsafe extern "win64" fn EtwTraceMessage(
    logger_handle: u64,
    _message_flags: u32,
    _message_guid: *const EtwGuid,
    _message_number: u16,
) -> u32 {
    if logger_handle == 0 {
        return ERROR_INVALID_HANDLE;
    }
    let st = lock_unpoisoned(state());
    let valid = if (logger_handle & TRACE_GUID_HANDLE_TAG) != 0 {
        st.trace_guids.get(&logger_handle).is_some_and(|r| {
            let _ = r.guid;
            r.active
        })
    } else {
        st.etw_providers.get(&logger_handle).is_some_and(|p| {
            let _ = p.provider_id;
            true
        })
    };
    if !valid {
        return ERROR_INVALID_HANDLE;
    }
    drop(st);
    ETW_WRITES.fetch_add(1, Ordering::Relaxed);
    ERROR_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PIXBeginEvent(
    _cmd_list: *mut c_void,
    color: u32,
    format: *const c_char,
) {
    emit_pix_begin(color, format, true);
}

#[no_mangle]
pub unsafe extern "win64" fn PIXEndEvent(_cmd_list: *mut c_void) {
    emit_pix_end(true);
}

#[no_mangle]
pub unsafe extern "win64" fn PIXSetMarker(
    _cmd_list: *mut c_void,
    color: u32,
    format: *const c_char,
) {
    emit_pix_marker(color, format);
}

#[no_mangle]
pub unsafe extern "win64" fn PIXBeginEventOnCommandList(
    _cmd_list: *mut c_void,
    color: u64,
    format: *const c_char,
) {
    emit_pix_begin(color as u32, format, true);
}

#[no_mangle]
pub unsafe extern "win64" fn PIXEndEventOnCommandList(_cmd_list: *mut c_void) {
    emit_pix_end(true);
}

#[no_mangle]
pub unsafe extern "win64" fn PIXSetMarkerOnCommandList(
    _cmd_list: *mut c_void,
    color: u64,
    format: *const c_char,
) {
    emit_pix_marker(color as u32, format);
}

#[no_mangle]
pub unsafe extern "win64" fn PIXBeginEventOnCommandQueue(
    _cmd_queue: *mut c_void,
    color: u64,
    format: *const c_char,
) {
    emit_pix_begin(color as u32, format, true);
}

#[no_mangle]
pub unsafe extern "win64" fn PIXEndEventOnCommandQueue(_cmd_queue: *mut c_void) {
    emit_pix_end(true);
}

#[no_mangle]
pub unsafe extern "win64" fn PIXSetMarkerOnCommandQueue(
    _cmd_queue: *mut c_void,
    color: u64,
    format: *const c_char,
) {
    emit_pix_marker(color as u32, format);
}

#[no_mangle]
pub unsafe extern "win64" fn PIXReportCounter(name: *const u16, value: f32) {
    if name.is_null() {
        return;
    }
    let key = utf16_ptr_to_lossy(name);
    lock_unpoisoned(state()).pix_counters.insert(key, value);
}

#[no_mangle]
pub unsafe extern "win64" fn PIXNotifyWakeFromFenceSignal(event_handle: *mut c_void) {
    PIX_FENCE_WAKE_COUNT.fetch_add(1, Ordering::Relaxed);
    lock_unpoisoned(state()).pix_last_fence_event = event_handle as usize;
}

#[no_mangle]
pub unsafe extern "win64" fn PIXGetThreadInfo() -> *mut PixEventsThreadInfo {
    LOCAL_PIX_BLOCK
        .try_with(|cell| &raw mut (*cell.get()).info)
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn PIXEventsReplaceBlock(
    thread_info: *mut PixEventsThreadInfo,
    _get_earliest_time: u64,
) -> u64 {
    if !thread_info.is_null() {
        let is_local = LOCAL_PIX_BLOCK
            .try_with(|cell| {
                let block_ptr = cell.get();
                if std::ptr::eq(thread_info, &raw mut (*block_ptr).info) {
                    LocalPixBlock::reset_raw(block_ptr);
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
        if !is_local {
            if !(*thread_info).block.is_null() {
                let start = (*thread_info).block;
                if (*thread_info).end.is_null() || (*thread_info).end < start {
                    (*thread_info).end = start.add(PIX_BIASED_LIMIT_WORDS);
                }
                (*thread_info).biased_event_memory = start;
                (*thread_info).reserved = 0;
            } else {
                // Allocate one static fallback block for external callers with a null block pointer
                // so it never aliases or dangles with a thread-local PIX block and never leaks per call.
                static EXTERNAL_PIX_BLOCK: OnceLock<usize> = OnceLock::new();
                let start = *EXTERNAL_PIX_BLOCK
                    .get_or_init(|| Box::into_raw(Box::new([0u64; PIX_BLOCK_WORDS])) as usize)
                    as *mut u64;
                (*thread_info).block = start;
                (*thread_info).end = start.add(PIX_BIASED_LIMIT_WORDS);
                (*thread_info).biased_event_memory = start;
                (*thread_info).reserved = 0;
            }
        }
    }
    0
}

#[no_mangle]
pub unsafe extern "win64" fn PIXGetCaptureState() -> u32 {
    PIX_CAPTURE_STATE.load(Ordering::Relaxed)
}

#[no_mangle]
pub unsafe extern "win64" fn PIXBeginCapture(
    capture_flags: u32,
    _capture_parameters: *const c_void,
) -> i32 {
    let valid = PIX_CAPTURE_TIMING | PIX_CAPTURE_GPU;
    if capture_flags == 0 || (capture_flags & !valid) != 0 {
        return -2147024809; // E_INVALIDARG
    }
    PIX_CAPTURE_STATE.fetch_or(capture_flags, Ordering::Relaxed);
    PIX_TIMING_CAPTURE_RESULT.load(Ordering::Relaxed)
}

#[no_mangle]
pub unsafe extern "win64" fn PIXEndCapture(discard: i32) -> i32 {
    let _ = discard;
    PIX_CAPTURE_STATE.store(0, Ordering::Relaxed);
    0
}

#[no_mangle]
pub unsafe extern "win64" fn PIXLoadLatestWinPixGpuCapturerLibrary() -> *mut c_void {
    std::ptr::null_mut()
}

#[no_mangle]
pub unsafe extern "win64" fn PIXLoadLatestWinPixTimingCapturerLibrary() -> *mut c_void {
    std::ptr::null_mut()
}

#[no_mangle]
pub unsafe extern "win64" fn PIXSetTargetWindow(hwnd: *mut c_void) -> i32 {
    lock_unpoisoned(state()).pix_target_window = hwnd as usize;
    0
}

#[no_mangle]
pub unsafe extern "win64" fn PIXGpuCaptureNextFrames(
    _file_name: *const u16,
    num_frames: u32,
) -> i32 {
    if num_frames == 0 {
        return -2147024809; // E_INVALIDARG
    }
    PIX_GPU_CAPTURE_FRAMES.fetch_add(num_frames, Ordering::Relaxed);
    0
}
