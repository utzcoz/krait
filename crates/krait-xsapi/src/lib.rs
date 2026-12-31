// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

pub mod achievements_profile;
pub mod http_call;
pub mod multiplayer;
pub mod social_presence;
pub mod stats_storage;

pub use achievements_profile::*;
pub use http_call::*;
pub use multiplayer::*;
pub use social_presence::*;
pub use stats_storage::*;

use krait_abi::{
    KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_NO_MEMORY,
    KRAIT_STATUS_SUCCESS,
};
use krait_xgameruntime::{
    KraitAsyncBlock, KraitTaskQueueHandle, KraitUserHandle, XAsyncComplete, XUserCloseHandle,
    XUserDuplicateHandle, XUserGetId,
};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

pub(crate) fn lock_unpoisoned<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub type XblContextHandle = *mut c_void;
pub type XblFunctionContext = i32;
pub type XblMemAllocFunction =
    unsafe extern "win64" fn(size: usize, memory_type: u32) -> *mut c_void;
pub type XblMemFreeFunction = unsafe extern "win64" fn(pointer: *mut c_void, memory_type: u32);

pub const XBL_DEFAULT_XUID: u64 = 0x0009_0000_4B52_4149;
pub const XBL_DEFAULT_SCID: &str = "00000000-0000-0000-0000-00004B524149";

pub(crate) unsafe fn checked_slice<'a, T>(ptr: *const T, count: usize) -> Option<&'a [T]> {
    if count == 0 {
        return Some(&[]);
    }
    if ptr.is_null() {
        return None;
    }
    if !(ptr as usize).is_multiple_of(core::mem::align_of::<T>()) {
        return None;
    }
    let bytes = count.checked_mul(core::mem::size_of::<T>())?;
    if bytes > isize::MAX as usize {
        return None;
    }
    Some(std::slice::from_raw_parts(ptr, count))
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct XblInitArgs {
    pub queue: KraitTaskQueueHandle,
    pub scid: *const c_char,
}

pub(crate) struct ContextInner {
    pub(crate) user: KraitUserHandle,
    pub(crate) xuid: u64,
    pub(crate) http_timeout_window: u32,
    pub(crate) long_http_timeout: u32,
    pub(crate) http_retry_delay: u32,
    pub(crate) ws_timeout_window: u32,
    pub(crate) use_cross_platform_qos: bool,
}

unsafe impl Send for ContextInner {}

impl Drop for ContextInner {
    fn drop(&mut self) {
        if !self.user.is_null() {
            unsafe {
                XUserCloseHandle(self.user);
            }
            self.user = ptr::null_mut();
        }
    }
}

pub(crate) struct XblContextObj {
    pub(crate) inner: Arc<Mutex<ContextInner>>,
}

pub(crate) struct XblGlobalState {
    pub(crate) initialized: bool,
    pub(crate) scid: String,
    pub(crate) queue: KraitTaskQueueHandle,
    pub(crate) mem_alloc: Option<XblMemAllocFunction>,
    pub(crate) mem_free: Option<XblMemFreeFunction>,
    pub(crate) override_config: Option<String>,
    pub(crate) service_call_handlers: Vec<(XblFunctionContext, usize, usize)>,
    pub(crate) events: Vec<(String, String, String)>,
    pub(crate) achievements: HashMap<String, (u32, String)>,
    pub(crate) stats: HashMap<String, String>,
    pub(crate) presence_state: HashMap<u64, u32>,
    pub(crate) social_local_users: Vec<(u64, usize)>,
    pub(crate) rta_active: bool,
    pub(crate) rta_conn_handlers: Vec<(XblFunctionContext, usize, usize)>,
    pub(crate) rta_resync_handlers: Vec<(XblFunctionContext, usize, usize)>,
    pub(crate) rta_sub_err_handlers: Vec<(XblFunctionContext, usize, usize)>,
    pub(crate) rta_events: Vec<(String, String)>,
}

unsafe impl Send for XblGlobalState {}

pub(crate) fn xsapi_state() -> &'static Mutex<XblGlobalState> {
    static STATE: OnceLock<Mutex<XblGlobalState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(XblGlobalState {
            initialized: false,
            scid: XBL_DEFAULT_SCID.to_owned(),
            queue: ptr::null_mut(),
            mem_alloc: None,
            mem_free: None,
            override_config: None,
            service_call_handlers: Vec::new(),
            events: Vec::new(),
            achievements: HashMap::new(),
            stats: HashMap::new(),
            presence_state: HashMap::new(),
            social_local_users: Vec::new(),
            rta_active: false,
            rta_conn_handlers: Vec::new(),
            rta_resync_handlers: Vec::new(),
            rta_sub_err_handlers: Vec::new(),
            rta_events: Vec::new(),
        })
    })
}

pub(crate) fn alloc_fn_ctx() -> XblFunctionContext {
    static NEXT: AtomicI32 = AtomicI32::new(0x5000);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn achievement_io_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

static THROTTLE_ASSERTS_DISABLED: AtomicBool = AtomicBool::new(false);

pub(crate) fn xsapi_save_dir() -> PathBuf {
    let base = std::env::var_os("KRAIT_SAVE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("krait_saves"));
    let dir = base.join("xsapi");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub(crate) fn xsapi_achievements_dir() -> PathBuf {
    let dir = std::env::var_os("KRAIT_ACHIEVEMENTS_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(xsapi_save_dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub(crate) fn xsapi_title_id() -> String {
    std::env::var("KRAIT_TITLE_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "00000000".to_owned())
}

pub(crate) fn xsapi_online_auth(
    scid: &str,
    title_id: &str,
) -> Option<krait_cloud::XboxAuthContext> {
    if std::env::var("KRAIT_OFFLINE").ok().as_deref() != Some("0") {
        return None;
    }
    let token = std::env::var("KRAIT_XODUS_TOKEN")
        .ok()
        .filter(|s| !s.trim().is_empty())?;
    let xuid = std::env::var("KRAIT_XUID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| XBL_DEFAULT_XUID.to_string());
    let gamertag = std::env::var("KRAIT_GAMERTAG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "KraitPlayer".to_owned());
    Some(krait_cloud::XboxAuthContext {
        xuid,
        gamertag,
        authorization: token,
        scid: scid.to_owned(),
        title_id: title_id.to_owned(),
        not_after_epoch: None,
        pfn: None,
    })
}

pub(crate) fn load_achievement_store(scid: &str) -> Result<krait_cloud::AchievementStore, String> {
    let dir = xsapi_achievements_dir();
    let tid = xsapi_title_id();
    krait_cloud::AchievementStore::load_or_create(&dir, &tid, scid, "")
}

pub(crate) unsafe fn cstr_to_string(ptr_val: *const c_char) -> String {
    if ptr_val.is_null() {
        return String::new();
    }
    CStr::from_ptr(ptr_val).to_string_lossy().into_owned()
}

pub(crate) unsafe fn cstr_from_fixed(arr: &[c_char]) -> String {
    let bytes = std::slice::from_raw_parts(arr.as_ptr().cast::<u8>(), arr.len());
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

pub(crate) unsafe fn copy_cstr(dst: *mut c_char, dst_size: usize, src: &str) -> i32 {
    if dst.is_null() || dst_size == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let bytes = src.as_bytes();
    if bytes.len() + 1 > dst_size {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast::<u8>(), bytes.len());
    *dst.add(bytes.len()) = 0;
    KRAIT_STATUS_SUCCESS
}

pub(crate) fn make_c_string(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_else(|_| CString::new("").unwrap())
}

pub(crate) unsafe fn complete_ok(async_blk: *mut KraitAsyncBlock, result_size: usize) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    XAsyncComplete(async_blk, KRAIT_STATUS_SUCCESS, result_size);
    KRAIT_STATUS_SUCCESS
}

pub(crate) fn save_kv_json(filename: &str, map: &HashMap<String, String>) -> Result<(), String> {
    let path = xsapi_save_dir().join(filename);
    let ordered: std::collections::BTreeMap<&str, &str> =
        map.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let json = serde_json::to_string_pretty(&ordered).map_err(|e| e.to_string())?;
    krait_cloud::atomic_write(&path, format!("{json}\n").as_bytes()).map_err(|e| e.to_string())
}

pub(crate) fn load_kv_json(filename: &str) -> HashMap<String, String> {
    let path = xsapi_save_dir().join(filename);
    let Ok(text) = fs::read_to_string(path) else {
        return HashMap::new();
    };
    serde_json::from_str::<HashMap<String, String>>(&text).unwrap_or_default()
}

pub(crate) fn load_achievements_json() -> HashMap<String, (u32, String)> {
    let _io = achievement_io_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let scid = xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scid
        .clone();
    if let Ok(store) = load_achievement_store(&scid) {
        if !store.data.achievements.is_empty() {
            return store
                .data
                .achievements
                .into_iter()
                .map(|(k, rec)| {
                    let state_str = match rec.state {
                        krait_cloud::AchievementState::Achieved => "Achieved",
                        krait_cloud::AchievementState::InProgress => "InProgress",
                        krait_cloud::AchievementState::NotStarted => "NotStarted",
                    };
                    (k, (rec.progress_percent, state_str.to_owned()))
                })
                .collect();
        }
    }
    let flat = load_kv_json("achievements.json");
    flat.into_iter()
        .map(|(k, v)| {
            if let Some((p, s)) = v.split_once('|') {
                (k, (p.parse::<u32>().unwrap_or(0), s.to_owned()))
            } else {
                (k, (0, "NotStarted".to_owned()))
            }
        })
        .collect()
}

pub(crate) fn save_stats_json(map: &HashMap<String, String>) {
    let _ = save_kv_json("stats.json", map);
}

pub(crate) fn load_stats_json() -> HashMap<String, String> {
    load_kv_json("stats.json")
}

#[no_mangle]
pub unsafe extern "win64" fn XblInitialize(args: *const XblInitArgs) -> i32 {
    if args.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let a = &*args;
    let scid = if a.scid.is_null() {
        XBL_DEFAULT_SCID.to_owned()
    } else {
        let s = cstr_to_string(a.scid);
        if s.is_empty() {
            XBL_DEFAULT_SCID.to_owned()
        } else {
            s
        }
    };
    let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
    st.initialized = true;
    st.queue = a.queue;
    st.scid = scid.clone();
    drop(st);
    let loaded_ach = load_achievements_json();
    let loaded_stats = load_stats_json();
    let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
    st.achievements = loaded_ach;
    st.stats = loaded_stats;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblWrapper_XblInitialize(
    scid: *const c_char,
    queue: KraitTaskQueueHandle,
) -> i32 {
    let args = XblInitArgs { queue, scid };
    XblInitialize(&args)
}

#[no_mangle]
pub unsafe extern "win64" fn XblCleanupAsync(async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    {
        let mut st = lock_unpoisoned(xsapi_state());
        st.initialized = false;
        st.queue = ptr::null_mut();
        st.rta_active = false;
        st.service_call_handlers.clear();
    }
    multiplayer::clear_session_ref_cache();
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblGetScid(out_scid: *mut *const c_char) -> i32 {
    if out_scid.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    static SCID_CACHE: OnceLock<Mutex<HashMap<String, &'static CStr>>> = OnceLock::new();
    let scid = xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scid
        .clone();
    let cache = SCID_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let interned = *guard
        .entry(scid.clone())
        .or_insert_with(|| Box::leak(make_c_string(&scid).into_boxed_c_str()));
    *out_scid = interned.as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblGetAsyncQueue() -> KraitTaskQueueHandle {
    xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .queue
}

#[no_mangle]
pub unsafe extern "win64" fn XblGetErrorCondition(hr: i32) -> u32 {
    if hr >= 0 {
        0
    } else if hr == KRAIT_STATUS_INVALID_PARAMETER {
        2
    } else if hr == KRAIT_STATUS_NO_MEMORY {
        3
    } else if hr == KRAIT_STATUS_NOT_FOUND {
        4
    } else {
        match hr as u32 {
            0x8007_0057 => 2, // GenericInvalidArgument
            0x8007_000E => 3, // GenericOutOfMemory
            0x8007_0002 => 4, // Http404NotFound
            _ => 1,           // GenericError
        }
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMemSetFunctions(
    alloc_fn: Option<XblMemAllocFunction>,
    free_fn: Option<XblMemFreeFunction>,
) -> i32 {
    let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
    st.mem_alloc = alloc_fn;
    st.mem_free = free_fn;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMemGetFunctions(
    out_alloc: *mut Option<XblMemAllocFunction>,
    out_free: *mut Option<XblMemFreeFunction>,
) -> i32 {
    if out_alloc.is_null() || out_free.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
    *out_alloc = st.mem_alloc;
    *out_free = st.mem_free;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblFormatSecureDeviceAddress(
    device_id: *const c_char,
    out_addr: *mut c_char,
    out_addr_size: usize,
) -> i32 {
    let id = cstr_to_string(device_id);
    let formatted = if id.is_empty() {
        "krait://sda/local".to_owned()
    } else {
        format!("krait://sda/{id}")
    };
    copy_cstr(out_addr, out_addr_size, &formatted)
}

#[no_mangle]
pub unsafe extern "win64" fn XblSetOverrideConfiguration(config: *const c_char) -> i32 {
    let cfg = cstr_to_string(config);
    xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .override_config = if cfg.is_empty() { None } else { Some(cfg) };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblDisableAssertsForXboxLiveThrottlingInDevSandboxes(_setting: u32) {
    THROTTLE_ASSERTS_DISABLED.store(true, Ordering::Relaxed);
}

#[no_mangle]
pub unsafe extern "win64" fn XblAddServiceCallRoutedHandler(
    handler: *mut c_void,
    context: *mut c_void,
) -> XblFunctionContext {
    if handler.is_null() {
        return 0;
    }
    let tok = alloc_fn_ctx();
    xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .service_call_handlers
        .push((tok, handler as usize, context as usize));
    tok
}

#[no_mangle]
pub unsafe extern "win64" fn XblRemoveServiceCallRoutedHandler(token: XblFunctionContext) {
    xsapi_state()
        .lock()
        .unwrap()
        .service_call_handlers
        .retain(|&(t, _, _)| t != token);
}

#[no_mangle]
pub unsafe extern "win64" fn XblEventsWriteInGameEvent(
    xbox_live_context: XblContextHandle,
    event_name: *const c_char,
    dimensions_json: *const c_char,
    measurements_json: *const c_char,
) -> i32 {
    if xbox_live_context.is_null() || event_name.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let ev_name = cstr_to_string(event_name);
    let scid = {
        let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        st.events.push((
            ev_name.clone(),
            cstr_to_string(dimensions_json),
            cstr_to_string(measurements_json),
        ));
        st.scid.clone()
    };
    let outcomes_opt = {
        let _io = achievement_io_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Ok(mut store) = load_achievement_store(&scid) {
            let outcomes = store.record_game_event(&ev_name, 1);
            if !outcomes.is_empty() {
                let title_name = store.data.title_name.clone();
                let _ = store.save();
                Some((title_name, outcomes))
            } else {
                None
            }
        } else {
            None
        }
    };
    if let Some((title_name, outcomes)) = outcomes_opt {
        let notify_cfg = krait_cloud::NotificationConfig::from_env();
        let mut to_notify = Vec::new();
        {
            let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
            for outcome in outcomes {
                let state_str = match outcome.record.state {
                    krait_cloud::AchievementState::Achieved => "Achieved",
                    krait_cloud::AchievementState::InProgress => "InProgress",
                    krait_cloud::AchievementState::NotStarted => "NotStarted",
                };
                st.achievements.insert(
                    outcome.record.id.clone(),
                    (outcome.record.progress_percent, state_str.to_owned()),
                );
                if outcome.newly_unlocked {
                    to_notify.push(outcome.record);
                }
            }
        }
        for rec in &to_notify {
            let _ = krait_cloud::notify_achievement_unlocked(&notify_cfg, &title_name, rec);
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextCreateHandle(
    user: KraitUserHandle,
    out_context: *mut XblContextHandle,
) -> i32 {
    if user.is_null() || out_context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut dup_user: KraitUserHandle = ptr::null_mut();
    let mut xuid = XBL_DEFAULT_XUID;
    let _ = XUserDuplicateHandle(user, &mut dup_user);
    let _ = XUserGetId(user, &mut xuid);
    let obj = Box::new(XblContextObj {
        inner: Arc::new(Mutex::new(ContextInner {
            user: dup_user,
            xuid,
            http_timeout_window: 20,
            long_http_timeout: 300,
            http_retry_delay: 2,
            ws_timeout_window: 300,
            use_cross_platform_qos: false,
        })),
    });
    *out_context = Box::into_raw(obj).cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextDuplicateHandle(
    context: XblContextHandle,
    out_dup: *mut XblContextHandle,
) -> i32 {
    if context.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src = &*context.cast::<XblContextObj>();
    *out_dup = Box::into_raw(Box::new(XblContextObj {
        inner: Arc::clone(&src.inner),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextCloseHandle(context: XblContextHandle) {
    if context.is_null() {
        return;
    }
    drop(Box::from_raw(context.cast::<XblContextObj>()));
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextGetUser(
    context: XblContextHandle,
    out_user: *mut KraitUserHandle,
) -> i32 {
    if context.is_null() || out_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let ctx = &*context.cast::<XblContextObj>();
    let u = ctx.inner.lock().unwrap_or_else(|e| e.into_inner()).user;
    if u.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    XUserDuplicateHandle(u, out_user)
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextGetXboxUserId(
    context: XblContextHandle,
    out_xuid: *mut u64,
) -> i32 {
    if context.is_null() || out_xuid.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let ctx = &*context.cast::<XblContextObj>();
    *out_xuid = ctx.inner.lock().unwrap_or_else(|e| e.into_inner()).xuid;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextSettingsGetHttpRetryDelay(
    context: XblContextHandle,
    out_delay: *mut u32,
) -> i32 {
    if context.is_null() || out_delay.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_delay = (&*context.cast::<XblContextObj>())
        .inner
        .lock()
        .unwrap()
        .http_retry_delay;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextSettingsSetHttpRetryDelay(
    context: XblContextHandle,
    delay: u32,
) -> i32 {
    if context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*context.cast::<XblContextObj>())
        .inner
        .lock()
        .unwrap()
        .http_retry_delay = delay;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextSettingsGetHttpTimeoutWindow(
    context: XblContextHandle,
    out_window: *mut u32,
) -> i32 {
    if context.is_null() || out_window.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_window = (&*context.cast::<XblContextObj>())
        .inner
        .lock()
        .unwrap()
        .http_timeout_window;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextSettingsSetHttpTimeoutWindow(
    context: XblContextHandle,
    window: u32,
) -> i32 {
    if context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*context.cast::<XblContextObj>())
        .inner
        .lock()
        .unwrap()
        .http_timeout_window = window;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextSettingsGetLongHttpTimeout(
    context: XblContextHandle,
    out_timeout: *mut u32,
) -> i32 {
    if context.is_null() || out_timeout.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_timeout = (&*context.cast::<XblContextObj>())
        .inner
        .lock()
        .unwrap()
        .long_http_timeout;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextSettingsSetLongHttpTimeout(
    context: XblContextHandle,
    timeout: u32,
) -> i32 {
    if context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*context.cast::<XblContextObj>())
        .inner
        .lock()
        .unwrap()
        .long_http_timeout = timeout;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextSettingsGetUseCrossPlatformQosServers(
    context: XblContextHandle,
    out_val: *mut u8,
) -> i32 {
    if context.is_null() || out_val.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_val = u8::from(
        (&*context.cast::<XblContextObj>())
            .inner
            .lock()
            .unwrap()
            .use_cross_platform_qos,
    );
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextSettingsSetUseCrossPlatformQosServers(
    context: XblContextHandle,
    val: u8,
) -> i32 {
    if context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*context.cast::<XblContextObj>())
        .inner
        .lock()
        .unwrap()
        .use_cross_platform_qos = val != 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextSettingsGetWebsocketTimeoutWindow(
    context: XblContextHandle,
    out_window: *mut u32,
) -> i32 {
    if context.is_null() || out_window.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_window = (&*context.cast::<XblContextObj>())
        .inner
        .lock()
        .unwrap()
        .ws_timeout_window;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblContextSettingsSetWebsocketTimeoutWindow(
    context: XblContextHandle,
    window: u32,
) -> i32 {
    if context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*context.cast::<XblContextObj>())
        .inner
        .lock()
        .unwrap()
        .ws_timeout_window = window;
    KRAIT_STATUS_SUCCESS
}
