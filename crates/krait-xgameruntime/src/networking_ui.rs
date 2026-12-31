// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    alloc_token, complete_async, copy_cstr_out, cstr_to_opt_str, lock_or_recover,
    task_async::XTaskQueueGetCurrentProcessTaskQueue, KraitAsyncBlock, KraitConnectivityHint,
    KraitTaskQueueHandle, XNetworkingGetConnectivityHint, XTaskQueueCloseHandle,
    XTaskQueueSubmitCallback, KRAIT_TASK_QUEUE_PORT_COMPLETION,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NO_MEMORY, KRAIT_STATUS_SUCCESS};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

const KRAIT_STATUS_CANCELED: i32 = 0x8007_04C7_u32 as i32;

type KraitConnectivityHintChangedCallback =
    unsafe extern "win64" fn(context: *mut c_void, hint: *const KraitConnectivityHint);

#[derive(Default)]
struct CallbackSyncState {
    unregistered: bool,
    in_flight: i32,
    callback_tid: u64,
}

struct ConnHintReg {
    sync: (Mutex<CallbackSyncState>, Condvar),
    ctx: usize,
    cb: usize,
}

fn conn_hint_regs() -> &'static Mutex<HashMap<u64, Arc<ConnHintReg>>> {
    static REGS: OnceLock<Mutex<HashMap<u64, Arc<ConnHintReg>>>> = OnceLock::new();
    REGS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn current_tid() -> u64 {
    static NEXT_TID: AtomicU64 = AtomicU64::new(1);
    thread_local! {
        static TID: u64 = NEXT_TID.fetch_add(1, Ordering::Relaxed);
    }
    TID.with(|id| *id)
}

extern "win64" fn conn_hint_initial_thunk(context: *mut c_void, canceled: u32) {
    if context.is_null() {
        return;
    }
    let reg = unsafe { Arc::from_raw(context.cast::<ConnHintReg>()) };
    if canceled != 0 || reg.cb == 0 {
        return;
    }
    let tid = current_tid();
    {
        let (lock, _) = &reg.sync;
        let mut st = lock_or_recover(lock);
        if st.unregistered {
            return;
        }
        st.in_flight += 1;
        st.callback_tid = tid;
    }
    let mut hint = KraitConnectivityHint::default();
    if unsafe { XNetworkingGetConnectivityHint(&mut hint) } == KRAIT_STATUS_SUCCESS {
        let cb: KraitConnectivityHintChangedCallback = unsafe { std::mem::transmute(reg.cb) };
        unsafe { cb(reg.ctx as *mut c_void, &hint) };
    }
    let (lock, cv) = &reg.sync;
    let mut st = lock_or_recover(lock);
    st.callback_tid = 0;
    st.in_flight = st.in_flight.saturating_sub(1);
    if st.in_flight == 0 {
        cv.notify_all();
    }
}

struct TextEntryObj {
    text: String,
    cursor: u32,
    sel_start: u32,
    sel_len: u32,
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingRegisterConnectivityHintChanged(
    queue: KraitTaskQueueHandle,
    ctx: *mut c_void,
    cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let token = alloc_token();
    let reg = Arc::new(ConnHintReg {
        sync: (Mutex::new(CallbackSyncState::default()), Condvar::new()),
        ctx: ctx as usize,
        cb: cb as usize,
    });
    lock_or_recover(conn_hint_regs()).insert(token, Arc::clone(&reg));
    *out_token = token;

    if !cb.is_null() {
        let mut target_q = queue;
        let mut release_proc_q = false;
        if target_q.is_null() {
            let mut proc_q: KraitTaskQueueHandle = ptr::null_mut();
            if XTaskQueueGetCurrentProcessTaskQueue(&mut proc_q) != 0 && !proc_q.is_null() {
                target_q = proc_q;
                release_proc_q = true;
            }
        }
        let raw = Arc::into_raw(Arc::clone(&reg)).cast_mut().cast();
        if !target_q.is_null() {
            let hr = XTaskQueueSubmitCallback(
                target_q,
                KRAIT_TASK_QUEUE_PORT_COMPLETION,
                raw,
                Some(conn_hint_initial_thunk),
            );
            if release_proc_q {
                XTaskQueueCloseHandle(target_q);
            }
            if hr < 0 {
                let _ = Arc::from_raw(raw.cast::<ConnHintReg>());
                lock_or_recover(conn_hint_regs()).remove(&token);
                lock_or_recover(&reg.sync.0).unregistered = true;
                *out_token = 0;
                return hr;
            }
        } else {
            conn_hint_initial_thunk(raw, 0);
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingUnregisterConnectivityHintChanged(
    token: u64,
    wait: u8,
) -> u8 {
    if token == 0 {
        return 0;
    }
    let Some(reg) = lock_or_recover(conn_hint_regs()).remove(&token) else {
        return 0;
    };
    let (lock, cv) = &reg.sync;
    let mut st = lock_or_recover(lock);
    st.unregistered = true;
    if wait != 0 && st.callback_tid != current_tid() {
        while st.in_flight > 0 {
            st = cv.wait(st).unwrap_or_else(PoisonError::into_inner);
        }
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQueryConfigurationSetting(
    _setting: u32,
    out_value: *mut u64,
) -> i32 {
    if out_value.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_value = 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQueryPreferredLocalUdpMultiplayerPort(
    out_port: *mut u16,
) -> i32 {
    if out_port.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_port = 3074;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQueryPreferredLocalUdpMultiplayerPortAsync(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQueryPreferredLocalUdpMultiplayerPortAsyncResult(
    _async_blk: *mut KraitAsyncBlock,
    out_port: *mut u16,
) -> i32 {
    XNetworkingQueryPreferredLocalUdpMultiplayerPort(out_port)
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XNetworkingSecurityInformation {
    pub enabled_http_security_protocol_flags: u32,
    pub pad: u32,
    pub thumbprint_count: usize,
    pub thumbprints: *mut c_void,
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQuerySecurityInformationForUrlAsync(
    _url: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQuerySecurityInformationForUrlAsyncResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = std::mem::size_of::<XNetworkingSecurityInformation>();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQuerySecurityInformationForUrlAsyncResult(
    _async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    out_used: *mut usize,
    buf: *mut u8,
    out_info: *mut *mut c_void,
) -> i32 {
    let needed = std::mem::size_of::<XNetworkingSecurityInformation>();
    if !out_used.is_null() {
        *out_used = needed;
    }
    if buf.is_null() || buf_size < needed {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::write_bytes(buf, 0, needed);
    let sec = buf.cast::<XNetworkingSecurityInformation>();
    (*sec).enabled_http_security_protocol_flags = 0x0000_0800; // TLS 1.2
    (*sec).thumbprint_count = 0;
    (*sec).thumbprints = ptr::null_mut();
    if !out_info.is_null() {
        *out_info = buf.cast();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQuerySecurityInformationForUrlUtf16Async(
    _url: *const u16,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XNetworkingQuerySecurityInformationForUrlAsync(ptr::null(), async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQuerySecurityInformationForUrlUtf16AsyncResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    XNetworkingQuerySecurityInformationForUrlAsyncResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQuerySecurityInformationForUrlUtf16AsyncResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    out_used: *mut usize,
    buf: *mut u8,
    out_info: *mut *mut c_void,
) -> i32 {
    XNetworkingQuerySecurityInformationForUrlAsyncResult(
        async_blk, buf_size, out_used, buf, out_info,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingQueryStatistics(
    _stat_type: u32,
    out_value: *mut u8,
) -> i32 {
    if out_value.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    ptr::write_bytes(out_value, 0, 32);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingRegisterPreferredLocalUdpMultiplayerPortChanged(
    _queue: *mut c_void,
    _ctx: *mut c_void,
    _cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingUnregisterPreferredLocalUdpMultiplayerPortChanged(
    token: u64,
    _wait: u8,
) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingVerifyServerCertificate(
    _sec_info: *mut c_void,
    _cert_count: u32,
    _certs: *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiSetNotificationPositionHint(_position: u32) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowAchievementsAsync(
    async_blk: *mut KraitAsyncBlock,
    _user: *mut c_void,
    title_id: u32,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let cfg = krait_cloud::notify::NotificationConfig::from_env();
    if cfg.enabled {
        let dir = std::env::var_os("KRAIT_ACHIEVEMENTS_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                lock_or_recover(crate::runtime_state())
                    .save_root
                    .join("xsapi")
            });
        let tid_hex = format!("{title_id:08X}");
        let scid = std::env::var("KRAIT_SCID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| krait_cloud::derive_scid(&tid_hex, None));
        if let Ok(store) =
            krait_cloud::achievements::AchievementStore::load_or_create(&dir, &tid_hex, &scid, "")
        {
            let title_name = store.data.title_name.clone();
            let summary = store.summary();
            let _ = krait_cloud::notify::notify_achievements_summary(&cfg, &title_name, &summary);
        }
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowAchievementsResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowErrorDialogAsync(
    async_blk: *mut KraitAsyncBlock,
    _error_code: i32,
    _context: *const c_char,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowErrorDialogResult(_async_blk: *mut KraitAsyncBlock) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowMessageDialogAsync(
    async_blk: *mut KraitAsyncBlock,
    _title: *const c_char,
    _content: *const c_char,
    _first: *const c_char,
    _second: *const c_char,
    _third: *const c_char,
    _default_btn: u32,
    _cancel_btn: u32,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowMessageDialogResult(
    _async_blk: *mut KraitAsyncBlock,
    out_button: *mut u32,
) -> i32 {
    if !out_button.is_null() {
        *out_button = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowMultiplayerActivityGameInviteAsync(
    async_blk: *mut KraitAsyncBlock,
    _user: *mut c_void,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowMultiplayerActivityGameInviteResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowPlayerPickerAsync(
    async_blk: *mut KraitAsyncBlock,
    _user: *mut c_void,
    _prompt: *const c_char,
    _select_from_count: u32,
    _select_from: *const u64,
    _preselected_count: u32,
    _preselected: *const u64,
    _min_count: u32,
    _max_count: u32,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowPlayerPickerResultCount(
    _async_blk: *mut KraitAsyncBlock,
    out_count: *mut u32,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowPlayerPickerResult(
    _async_blk: *mut KraitAsyncBlock,
    _count: u32,
    _players: *mut u64,
    out_used: *mut u32,
) -> i32 {
    if !out_used.is_null() {
        *out_used = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowPlayerProfileCardAsync(
    async_blk: *mut KraitAsyncBlock,
    _user: *mut c_void,
    _target_player: u64,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowPlayerProfileCardResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowSendGameInviteAsync(
    async_blk: *mut KraitAsyncBlock,
    _user: *mut c_void,
    _session_cfg: *const c_char,
    _template_name: *const c_char,
    _session_name: *const c_char,
    _activation_ctx: *const c_char,
    _custom: *const c_char,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowSendGameInviteResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowTextEntryAsync(
    async_blk: *mut KraitAsyncBlock,
    _title: *const c_char,
    _description: *const c_char,
    _default_text: *const c_char,
    _input_scope: u32,
    _max_length: u32,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_CANCELED, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowTextEntryResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut u32,
) -> i32 {
    if !out_size.is_null() {
        *out_size = 1;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowTextEntryResult(
    _async_blk: *mut KraitAsyncBlock,
    size: u32,
    buf: *mut c_char,
    out_used: *mut u32,
) -> i32 {
    if !buf.is_null() && size > 0 {
        *buf = 0;
    }
    if !out_used.is_null() {
        *out_used = 1;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowWebAuthenticationAsync(
    async_blk: *mut KraitAsyncBlock,
    _user: *mut c_void,
    _request_uri: *const c_char,
    _completion_uri: *const c_char,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_CANCELED, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowWebAuthenticationWithOptionsAsync(
    async_blk: *mut KraitAsyncBlock,
    user: *mut c_void,
    request_uri: *const c_char,
    completion_uri: *const c_char,
    _options: u32,
) -> i32 {
    XGameUiShowWebAuthenticationAsync(async_blk, user, request_uri, completion_uri)
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XGameUiWebAuthenticationResultData {
    pub response_status: i32,
    pub pad: u32,
    pub completion_uri_size: usize,
    pub completion_uri: *const c_char,
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowWebAuthenticationResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = std::mem::size_of::<XGameUiWebAuthenticationResultData>();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiShowWebAuthenticationResult(
    _async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_result: *mut *mut c_void,
    out_used: *mut usize,
) -> i32 {
    let needed = std::mem::size_of::<XGameUiWebAuthenticationResultData>();
    if !out_used.is_null() {
        *out_used = needed;
    }
    if buf.is_null() || buf_size < needed {
        if !out_result.is_null() {
            *out_result = ptr::null_mut();
        }
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::write_bytes(buf, 0, needed);
    if !out_result.is_null() {
        *out_result = buf.cast();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiTextEntryOpen(
    _options: *const c_void,
    _max_length: u32,
    initial_text: *const c_char,
    cursor_position: u32,
    out_handle: *mut *mut c_void,
) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let text = cstr_to_opt_str(initial_text).unwrap_or("").to_owned();
    *out_handle = Box::into_raw(Box::new(TextEntryObj {
        text,
        cursor: cursor_position,
        sel_start: 0,
        sel_len: 0,
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiTextEntryClose(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<TextEntryObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiTextEntryGetExtents(
    handle: *mut c_void,
    out_extents: *mut u8,
) -> i32 {
    if handle.is_null() || out_extents.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    ptr::write_bytes(out_extents, 0, 16);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiTextEntryGetState(
    handle: *mut c_void,
    change_type: *mut u32,
    cursor_pos: *mut u32,
    sel_pos: *mut u32,
    sel_len: *mut u32,
    buf_size: u32,
    buf: *mut c_char,
) -> i32 {
    if handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let te = &*handle.cast::<TextEntryObj>();
    if !change_type.is_null() {
        *change_type = 0;
    }
    if !cursor_pos.is_null() {
        *cursor_pos = te.cursor;
    }
    if !sel_pos.is_null() {
        *sel_pos = te.sel_start;
    }
    if !sel_len.is_null() {
        *sel_len = te.sel_len;
    }
    if !buf.is_null() && buf_size > 0 {
        return copy_cstr_out(buf, buf_size as usize, &te.text, ptr::null_mut());
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiTextEntryUpdatePositionHint(
    _handle: *mut c_void,
    _position_hint: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameUiTextEntryUpdateVisibility(
    _handle: *mut c_void,
    _visibility_flags: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

struct UriCbReg {
    token: u64,
    sync: (Mutex<CallbackSyncState>, Condvar),
    ctx: usize,
    cb: usize,
    uri: CString,
}

#[derive(Default)]
struct InviteProtocolState {
    invite: Vec<Arc<UriCbReg>>,
    invite_pending: Vec<Arc<UriCbReg>>,
    protocol: Vec<Arc<UriCbReg>>,
}

fn invite_protocol_state() -> &'static Mutex<InviteProtocolState> {
    static ST: OnceLock<Mutex<InviteProtocolState>> = OnceLock::new();
    ST.get_or_init(|| Mutex::new(InviteProtocolState::default()))
}

extern "win64" fn fire_uri_cb_trampoline(context: *mut c_void, canceled: u32) {
    if context.is_null() {
        return;
    }
    let reg = unsafe { Arc::from_raw(context.cast::<UriCbReg>()) };
    if canceled != 0 || reg.cb == 0 {
        return;
    }
    let tid = current_tid();
    {
        let (lock, _) = &reg.sync;
        let mut st = lock_or_recover(lock);
        if st.unregistered {
            return;
        }
        st.in_flight += 1;
        st.callback_tid = tid;
    }
    let cb: unsafe extern "win64" fn(*mut c_void, *const c_char) =
        unsafe { std::mem::transmute(reg.cb) };
    unsafe { cb(reg.ctx as *mut c_void, reg.uri.as_ptr()) };
    let (lock, cv) = &reg.sync;
    let mut st = lock_or_recover(lock);
    st.callback_tid = 0;
    st.in_flight = st.in_flight.saturating_sub(1);
    if st.in_flight == 0 {
        cv.notify_all();
    }
}

unsafe fn register_uri_cb_with<F>(
    pick: F,
    env_name: &str,
    queue: *mut c_void,
    ctx: *mut c_void,
    cb: *mut c_void,
    out_token: *mut u64,
) -> i32
where
    F: Fn(&mut InviteProtocolState) -> &mut Vec<Arc<UriCbReg>>,
{
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let token = alloc_token();
    let env_uri = std::env::var(env_name).ok().filter(|s| !s.is_empty());
    let uri = CString::new(env_uri.clone().unwrap_or_default())
        .unwrap_or_else(|_| CString::new("").unwrap());
    let reg = Arc::new(UriCbReg {
        token,
        sync: (Mutex::new(CallbackSyncState::default()), Condvar::new()),
        ctx: ctx as usize,
        cb: cb as usize,
        uri,
    });
    {
        let mut st = lock_or_recover(invite_protocol_state());
        pick(&mut st).push(Arc::clone(&reg));
    }
    *out_token = token;
    if env_uri.is_some() && !cb.is_null() {
        let raw = Arc::into_raw(Arc::clone(&reg)).cast_mut().cast();
        if !queue.is_null() {
            let hr = crate::XTaskQueueSubmitCallback(
                queue,
                crate::KRAIT_TASK_QUEUE_PORT_COMPLETION,
                raw,
                Some(fire_uri_cb_trampoline),
            );
            if hr < 0 {
                let _ = Arc::from_raw(raw.cast::<UriCbReg>());
                let mut st = lock_or_recover(invite_protocol_state());
                pick(&mut st).retain(|e| e.token != token);
                lock_or_recover(&reg.sync.0).unregistered = true;
                *out_token = 0;
                return hr;
            }
        } else {
            fire_uri_cb_trampoline(raw, 0);
        }
    }
    KRAIT_STATUS_SUCCESS
}

fn unregister_uri_cb_with<F>(pick: F, token: u64, wait: u8) -> u8
where
    F: FnOnce(&mut InviteProtocolState) -> &mut Vec<Arc<UriCbReg>>,
{
    if token == 0 {
        return 0;
    }
    let removed = {
        let mut st = lock_or_recover(invite_protocol_state());
        let list = pick(&mut st);
        list.iter()
            .position(|e| e.token == token)
            .map(|idx| list.remove(idx))
    };
    let Some(reg) = removed else {
        return 0;
    };
    let (lock, cv) = &reg.sync;
    let mut st = lock_or_recover(lock);
    st.unregistered = true;
    if wait != 0 && st.callback_tid != current_tid() {
        while st.in_flight > 0 {
            st = cv.wait(st).unwrap_or_else(PoisonError::into_inner);
        }
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XGameInviteRegisterForEvent(
    queue: *mut c_void,
    ctx: *mut c_void,
    cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    register_uri_cb_with(
        |st| &mut st.invite,
        "KRAIT_INVITE_URI",
        queue,
        ctx,
        cb,
        out_token,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XGameInviteUnregisterForEvent(token: u64, wait: u8) -> u8 {
    unregister_uri_cb_with(|st| &mut st.invite, token, wait)
}

#[no_mangle]
pub unsafe extern "win64" fn XGameInviteRegisterForPendingEvent(
    queue: *mut c_void,
    ctx: *mut c_void,
    cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    register_uri_cb_with(
        |st| &mut st.invite_pending,
        "KRAIT_INVITE_URI",
        queue,
        ctx,
        cb,
        out_token,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XGameInviteUnregisterForPendingEvent(token: u64, wait: u8) -> u8 {
    unregister_uri_cb_with(|st| &mut st.invite_pending, token, wait)
}

#[no_mangle]
pub unsafe extern "win64" fn XGameProtocolRegisterForActivation(
    queue: *mut c_void,
    ctx: *mut c_void,
    cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    register_uri_cb_with(
        |st| &mut st.protocol,
        "KRAIT_LAUNCH_URI",
        queue,
        ctx,
        cb,
        out_token,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XGameProtocolUnregisterForActivation(token: u64, wait: u8) -> u8 {
    unregister_uri_cb_with(|st| &mut st.protocol, token, wait)
}
