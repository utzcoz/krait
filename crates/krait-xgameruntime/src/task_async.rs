// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    alloc_token, async_meta_table, complete_async, lock_or_recover, AsyncMeta, KraitAsyncBlock,
    KraitTaskQueueCallback, KraitTaskQueueHandle, TaskItem, TaskPort, TaskQueueObj,
    KRAIT_TASK_QUEUE_DISPATCH_MANUAL, KRAIT_TASK_QUEUE_PORT_COMPLETION,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use std::cell::Cell;
use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

const E_NOINTERFACE: i32 = 0x8000_4002_u32 as i32;

pub type KraitTaskQueuePortHandle = *mut c_void;
pub type KraitTaskQueueMonitorCallback =
    unsafe extern "win64" fn(context: *mut c_void, queue: KraitTaskQueueHandle, port: u32);
pub type KraitTaskQueueTerminatedCallback = unsafe extern "win64" fn(context: *mut c_void);
pub type KraitAsyncWorkCallback = unsafe extern "win64" fn(async_blk: *mut KraitAsyncBlock) -> i32;
pub type KraitErrorCallback =
    unsafe extern "win64" fn(hr: i32, msg: *const c_char, context: *mut c_void) -> u8;

thread_local! {
    static THREAD_TIME_SENSITIVE: Cell<bool> = const { Cell::new(false) };
}

fn process_queue_slot() -> &'static Mutex<usize> {
    static SLOT: OnceLock<Mutex<usize>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(0))
}

fn error_callback_slot() -> &'static Mutex<(usize, usize)> {
    static SLOT: OnceLock<Mutex<(usize, usize)>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new((0, 0)))
}

static ERROR_OPTIONS: AtomicU32 = AtomicU32::new(0);
static API_INIT_COUNT: AtomicU32 = AtomicU32::new(0);

pub(crate) fn fire_queue_monitors(queue: KraitTaskQueueHandle, port: u32) {
    if queue.is_null() {
        return;
    }
    let snapshot: Vec<(u64, usize, usize)> =
        unsafe { lock_or_recover(&(*queue.cast::<TaskQueueObj>()).monitors).clone() };
    for (_tok, ctx, cb_addr) in snapshot {
        if cb_addr != 0 {
            let cb: KraitTaskQueueMonitorCallback = unsafe { std::mem::transmute(cb_addr) };
            unsafe {
                cb(ctx as *mut c_void, queue, port);
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueCreateComposite(
    work_port: KraitTaskQueuePortHandle,
    completion_port: KraitTaskQueuePortHandle,
    out_queue: *mut KraitTaskQueueHandle,
) -> i32 {
    if work_port.is_null() || completion_port.is_null() || out_queue.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    Arc::increment_strong_count(work_port.cast::<Mutex<TaskPort>>());
    let wp = Arc::from_raw(work_port.cast::<Mutex<TaskPort>>());
    Arc::increment_strong_count(completion_port.cast::<Mutex<TaskPort>>());
    let cp = Arc::from_raw(completion_port.cast::<Mutex<TaskPort>>());
    let q = Arc::new(TaskQueueObj {
        ports: [wp, cp],
        monitors: Mutex::new(Vec::new()),
    });
    *out_queue = Arc::into_raw(q).cast_mut().cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueGetPort(
    queue: KraitTaskQueueHandle,
    port_idx: u32,
    out_port: *mut KraitTaskQueuePortHandle,
) -> i32 {
    if queue.is_null() || out_port.is_null() || port_idx > KRAIT_TASK_QUEUE_PORT_COMPLETION {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let q = &*queue.cast::<TaskQueueObj>();
    *out_port = Arc::as_ptr(&q.ports[port_idx as usize]).cast_mut().cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueDuplicateHandle(
    queue: KraitTaskQueueHandle,
    out_dup: *mut KraitTaskQueueHandle,
) -> i32 {
    if queue.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    Arc::increment_strong_count(queue.cast::<TaskQueueObj>());
    *out_dup = queue;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueSubmitDelayedCallback(
    queue: KraitTaskQueueHandle,
    port_idx: u32,
    delay_ms: u32,
    context: *mut c_void,
    callback: Option<KraitTaskQueueCallback>,
) -> i32 {
    let Some(cb) = callback else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if queue.is_null() || port_idx > KRAIT_TASK_QUEUE_PORT_COMPLETION {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if delay_ms == 0 {
        return crate::XTaskQueueSubmitCallback(queue, port_idx, context, Some(cb));
    }
    Arc::increment_strong_count(queue.cast::<TaskQueueObj>());
    let q_addr = queue as usize;
    let ctx_addr = context as usize;
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(u64::from(delay_ms)));
        let q = q_addr as KraitTaskQueueHandle;
        let _ = crate::XTaskQueueSubmitCallback(q, port_idx, ctx_addr as *mut c_void, Some(cb));
        crate::XTaskQueueCloseHandle(q);
    });
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueTerminate(
    queue: KraitTaskQueueHandle,
    wait: u8,
    context: *mut c_void,
    callback: Option<KraitTaskQueueTerminatedCallback>,
) -> i32 {
    if queue.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let q = &*queue.cast::<TaskQueueObj>();
    let mut port_infos = Vec::with_capacity(q.ports.len());
    for port in &q.ports {
        let p = lock_or_recover(port);
        port_infos.push((p.mode, Arc::clone(&p.shared)));
    }
    for (mode, shared) in &port_infos {
        let drained: Vec<TaskItem> = {
            let (lock, cv) = &**shared;
            let mut inner = lock_or_recover(lock);
            inner.terminated = true;
            cv.notify_all();
            if *mode == KRAIT_TASK_QUEUE_DISPATCH_MANUAL {
                inner.items.drain(..).collect()
            } else {
                Vec::new()
            }
        };
        for it in drained {
            (it.callback)(it.context, 1);
        }
    }
    if wait != 0 {
        let cur_tid = thread::current().id();
        for (_mode, shared) in &port_infos {
            let (lock, cv) = &**shared;
            let mut inner = lock_or_recover(lock);
            if inner.worker_tid == Some(cur_tid) {
                continue;
            }
            while !inner.items.is_empty() || inner.in_flight > 0 {
                inner = cv.wait(inner).unwrap_or_else(PoisonError::into_inner);
            }
        }
    }
    if let Some(cb) = callback {
        cb(context);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueRegisterWaiter(
    queue: KraitTaskQueueHandle,
    port_idx: u32,
    _wait_handle: *mut c_void,
    context: *mut c_void,
    callback: Option<KraitTaskQueueCallback>,
    out_token: *mut u64,
) -> i32 {
    let Some(_cb) = callback else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if queue.is_null() || out_token.is_null() || port_idx > KRAIT_TASK_QUEUE_PORT_COMPLETION {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tok = alloc_token();
    *out_token = tok;
    let _ = context;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueUnregisterWaiter(_queue: KraitTaskQueueHandle, _token: u64) {
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueRegisterMonitor(
    queue: KraitTaskQueueHandle,
    context: *mut c_void,
    callback: Option<KraitTaskQueueMonitorCallback>,
    out_token: *mut u64,
) -> i32 {
    let Some(cb) = callback else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if queue.is_null() || out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tok = alloc_token();
    lock_or_recover(&(*queue.cast::<TaskQueueObj>()).monitors).push((
        tok,
        context as usize,
        cb as usize,
    ));
    *out_token = tok;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueUnregisterMonitor(queue: KraitTaskQueueHandle, token: u64) {
    if queue.is_null() {
        return;
    }
    lock_or_recover(&(*queue.cast::<TaskQueueObj>()).monitors).retain(|&(t, _, _)| t != token);
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueGetCurrentProcessTaskQueue(
    out_queue: *mut KraitTaskQueueHandle,
) -> u8 {
    if out_queue.is_null() {
        return 0;
    }
    let slot = lock_or_recover(process_queue_slot());
    let q_addr = *slot;
    if q_addr == 0 {
        *out_queue = ptr::null_mut();
        return 0;
    }
    let q = q_addr as KraitTaskQueueHandle;
    Arc::increment_strong_count(q.cast::<TaskQueueObj>());
    *out_queue = q;
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueSetCurrentProcessTaskQueue(queue: KraitTaskQueueHandle) {
    if !queue.is_null() {
        Arc::increment_strong_count(queue.cast::<TaskQueueObj>());
    }
    let old = {
        let mut slot = lock_or_recover(process_queue_slot());
        std::mem::replace(&mut *slot, queue as usize)
    };
    if old != 0 {
        crate::XTaskQueueCloseHandle(old as KraitTaskQueueHandle);
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XAsyncGetResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let size = lock_or_recover(async_meta_table())
        .get(&(async_blk as usize))
        .map_or(0, |m| m.result_size);
    *out_size = size;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAsyncCancel(async_blk: *mut KraitAsyncBlock) {
    if async_blk.is_null() {
        return;
    }
    if let Some(entry) = lock_or_recover(async_meta_table()).get_mut(&(async_blk as usize)) {
        entry.canceled = true;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XAsyncBegin(
    async_blk: *mut KraitAsyncBlock,
    context: *mut c_void,
    _identity: *const c_void,
    _name: *const c_char,
    provider: *mut c_void,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut tbl = lock_or_recover(async_meta_table());
    tbl.insert(
        async_blk as usize,
        AsyncMeta {
            result_size: 0,
            canceled: false,
            completed_flag: Arc::new(AtomicBool::new(false)),
            provider_ctx: context as usize,
            provider_fn: provider as usize,
            result_bytes: Vec::new(),
        },
    );
    (*async_blk).completed = 0;
    (*async_blk).status = 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAsyncBeginAlloc(
    async_blk: *mut KraitAsyncBlock,
    identity: *const c_void,
    name: *const c_char,
    provider: *mut c_void,
    alloc_size: usize,
) -> i32 {
    let hr = XAsyncBegin(async_blk, ptr::null_mut(), identity, name, provider);
    if hr == KRAIT_STATUS_SUCCESS {
        let mut tbl = lock_or_recover(async_meta_table());
        let entry = tbl.entry(async_blk as usize).or_default();
        entry.result_bytes = vec![0u8; alloc_size];
        entry.result_size = alloc_size;
    }
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn XAsyncComplete(
    async_blk: *mut KraitAsyncBlock,
    result: i32,
    result_size: usize,
) {
    if async_blk.is_null() || result == 0x8000_000A_u32 as i32 {
        return;
    }
    let effective_size = if result < 0 { 0 } else { result_size };
    {
        let mut tbl = lock_or_recover(async_meta_table());
        let entry = tbl.entry(async_blk as usize).or_default();
        entry.completed_flag.store(true, Ordering::Release);
        entry.provider_fn = 0;
        entry.provider_ctx = 0;
        entry.result_size = effective_size;
        if result < 0 {
            entry.result_bytes.clear();
        }
        if effective_size == 0 && entry.result_bytes.is_empty() {
            tbl.remove(&(async_blk as usize));
        }
    }
    let result_ptr = (*async_blk).result_ptr;
    complete_async(async_blk, result, result_ptr);
}

#[no_mangle]
pub unsafe extern "win64" fn XAsyncSchedule(async_blk: *mut KraitAsyncBlock, delay_ms: u32) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if delay_ms > 0 {
        thread::sleep(Duration::from_millis(u64::from(delay_ms)));
    }
    let (work_addr, completed_flag) = {
        let mut tbl = lock_or_recover(async_meta_table());
        let entry = tbl.entry(async_blk as usize).or_default();
        let addr = std::mem::take(&mut entry.provider_fn);
        entry.completed_flag.store(false, Ordering::Release);
        (addr, Arc::clone(&entry.completed_flag))
    };
    if work_addr != 0 {
        let work: KraitAsyncWorkCallback = std::mem::transmute(work_addr);
        let hr = work(async_blk);
        if hr != 0x8000_000A_u32 as i32 && !completed_flag.load(Ordering::Acquire) {
            XAsyncComplete(async_blk, hr, 0);
        }
        return KRAIT_STATUS_SUCCESS;
    }
    XAsyncComplete(async_blk, KRAIT_STATUS_SUCCESS, 0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAsyncRun(
    async_blk: *mut KraitAsyncBlock,
    work: Option<KraitAsyncWorkCallback>,
) -> i32 {
    let Some(work_fn) = work else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let completed_flag = Arc::new(AtomicBool::new(false));
    {
        let mut tbl = lock_or_recover(async_meta_table());
        tbl.insert(
            async_blk as usize,
            AsyncMeta {
                completed_flag: Arc::clone(&completed_flag),
                ..AsyncMeta::default()
            },
        );
    }
    (*async_blk).completed = 0;
    (*async_blk).status = 1;
    let hr = work_fn(async_blk);
    if hr != 0x8000_000A_u32 as i32 && !completed_flag.load(Ordering::Acquire) {
        XAsyncComplete(async_blk, hr, 0);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAsyncGetResult(
    async_blk: *mut KraitAsyncBlock,
    _identity: *const c_void,
    buf_size: usize,
    buf: *mut c_void,
    out_used: *mut usize,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let bytes = {
        let mut tbl = lock_or_recover(async_meta_table());
        let len = tbl
            .get(&(async_blk as usize))
            .map_or(0, |m| m.result_bytes.len());
        if !out_used.is_null() {
            *out_used = len;
        }
        if !buf.is_null() && buf_size < len {
            return krait_abi::KRAIT_STATUS_NO_MEMORY;
        }
        if buf.is_null() {
            tbl.get(&(async_blk as usize))
                .map(|m| m.result_bytes.clone())
                .unwrap_or_default()
        } else {
            tbl.remove(&(async_blk as usize))
                .map(|m| m.result_bytes)
                .unwrap_or_default()
        }
    };
    if !buf.is_null() && buf_size >= bytes.len() && !bytes.is_empty() {
        ptr::copy_nonoverlapping(bytes.as_ptr(), buf.cast::<u8>(), bytes.len());
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XGameRuntimeIsFeatureAvailable(_feature: u32) -> u8 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XThreadAssertNotTimeSensitive() {}

#[no_mangle]
pub unsafe extern "win64" fn XThreadIsTimeSensitive() -> u8 {
    u8::from(THREAD_TIME_SENSITIVE.with(Cell::get))
}

#[no_mangle]
pub unsafe extern "win64" fn XThreadSetTimeSensitive(is_time_sensitive: u8) -> i32 {
    THREAD_TIME_SENSITIVE.with(|c| c.set(is_time_sensitive != 0));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XErrorReport(hr: i32, message: *const c_char) -> i32 {
    let (cb_addr, ctx_addr) = *lock_or_recover(error_callback_slot());
    if cb_addr != 0 {
        let cb: KraitErrorCallback = std::mem::transmute(cb_addr);
        cb(hr, message, ctx_addr as *mut c_void);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XErrorSetCallback(
    callback: Option<KraitErrorCallback>,
    context: *mut c_void,
) {
    let addr = callback.map_or(0, |f| f as usize);
    *lock_or_recover(error_callback_slot()) = (addr, context as usize);
}

#[no_mangle]
pub unsafe extern "win64" fn XErrorSetOptions(
    options_debugger_present: u32,
    _options_debugger_not_present: u32,
) {
    ERROR_OPTIONS.store(options_debugger_present, Ordering::Relaxed);
}

#[no_mangle]
pub unsafe extern "win64" fn InitializeApiImpl(_gdk_ver: u32, _gs_ver: u32) -> i32 {
    API_INIT_COUNT.fetch_add(1, Ordering::Relaxed);
    crate::XGameRuntimeInitialize()
}

#[no_mangle]
pub unsafe extern "win64" fn InitializeApiImplEx(gdk_ver: u32, gs_ver: u32, _mode: c_char) -> i32 {
    InitializeApiImpl(gdk_ver, gs_ver)
}

#[no_mangle]
pub unsafe extern "win64" fn InitializeApiImplEx2(
    gdk_ver: u32,
    gs_ver: u32,
    _mode: c_char,
    _options: *const c_void,
) -> i32 {
    InitializeApiImpl(gdk_ver, gs_ver)
}

#[no_mangle]
pub unsafe extern "win64" fn UninitializeApiImpl() -> i32 {
    let _ = API_INIT_COUNT.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
        Some(v.saturating_sub(1))
    });
    crate::XGameRuntimeUninitialize();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn QueryApiImpl(
    _class_id: *const c_void,
    _interface_id: *const c_void,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out = ptr::null_mut();
    E_NOINTERFACE
}
