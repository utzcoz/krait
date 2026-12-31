// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    alloc_fn_ctx, complete_ok, xsapi_online_auth, xsapi_state, xsapi_title_id, XblContextHandle,
    XblFunctionContext, XBL_DEFAULT_XUID,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NO_MEMORY, KRAIT_STATUS_SUCCESS};
use krait_xgameruntime::{
    KraitAsyncBlock, KraitUserHandle, XUserCloseHandle, XUserDuplicateHandle, XUserGetId,
};
use std::ffi::{c_char, c_void};
use std::io::Read;
use std::ptr;
use std::sync::Arc;

const XBL_PERMISSION_CHECK_RESULT_SIZE: usize = 40;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblSocialRelationship {
    pub xbox_user_id: u64,
    pub is_favorite: bool,
    pub is_friend: bool,
    pub is_following_caller: bool,
    pub social_networks: *const *const c_char,
    pub social_networks_count: usize,
}

const _: () = assert!(core::mem::size_of::<XblSocialRelationship>() == 32);

unsafe impl Send for XblSocialRelationship {}
unsafe impl Sync for XblSocialRelationship {}

struct PresenceRecordInner {
    xuid: u64,
    user_state: u32,
}

struct PresenceRecordObj {
    inner: Arc<PresenceRecordInner>,
}

struct PresenceBatchResultObj {
    records: Vec<Arc<PresenceRecordInner>>,
}

struct SocialGroupObj {
    user: KraitUserHandle,
    group_type: u32,
    filters: u32,
    xuids: Vec<u64>,
}

impl Drop for SocialGroupObj {
    fn drop(&mut self) {
        if !self.user.is_null() {
            unsafe {
                XUserCloseHandle(self.user);
            }
            self.user = ptr::null_mut();
        }
    }
}

struct SocialRelResultInner {
    entries: Vec<XblSocialRelationship>,
    total_count: usize,
    has_next: bool,
}

struct SocialRelResultObj {
    inner: Arc<SocialRelResultInner>,
}

// ============================================================================
// XblPresence (22)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceAddDevicePresenceChangedHandler(
    _context: XblContextHandle,
    _handler: *mut c_void,
    _handler_ctx: *mut c_void,
) -> XblFunctionContext {
    alloc_fn_ctx()
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceRemoveDevicePresenceChangedHandler(
    _context: XblContextHandle,
    _token: XblFunctionContext,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceAddTitlePresenceChangedHandler(
    _context: XblContextHandle,
    _handler: *mut c_void,
    _handler_ctx: *mut c_void,
) -> XblFunctionContext {
    alloc_fn_ctx()
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceRemoveTitlePresenceChangedHandler(
    _context: XblContextHandle,
    _token: XblFunctionContext,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceSetPresenceAsync(
    context: XblContextHandle,
    is_user_active_in_title: u8,
    _rich_presence_data: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let state = if is_user_active_in_title != 0 { 1 } else { 2 };
    xsapi_state()
        .lock()
        .unwrap()
        .presence_state
        .insert(XBL_DEFAULT_XUID, state);
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceGetPresenceAsync(
    context: XblContextHandle,
    xuid: u64,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let scid = xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scid
        .clone();
    let tid = xsapi_title_id();
    let online_state = if xuid != 0 {
        xsapi_online_auth(&scid, &tid).and_then(|auth| {
            krait_cloud::fetch_xbox_presence(xuid, &auth.authorization)
                .ok()
                .map(|rec| {
                    let code = rec.user_state_code();
                    xsapi_state()
                        .lock()
                        .unwrap()
                        .presence_state
                        .insert(xuid, code);
                    code
                })
        })
    } else {
        None
    };
    let state = online_state.unwrap_or_else(|| {
        xsapi_state()
            .lock()
            .unwrap()
            .presence_state
            .get(&xuid)
            .copied()
            .unwrap_or(1)
    });
    (*async_blk).result_ptr = Box::into_raw(Box::new(PresenceRecordObj {
        inner: Arc::new(PresenceRecordInner {
            xuid,
            user_state: state,
        }),
    }))
    .cast();
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceGetPresenceResult(
    async_blk: *mut KraitAsyncBlock,
    out_record: *mut *mut c_void,
) -> i32 {
    if async_blk.is_null() || out_record.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_record = if (*async_blk).result_ptr.is_null() {
        Box::into_raw(Box::new(PresenceRecordObj {
            inner: Arc::new(PresenceRecordInner {
                xuid: XBL_DEFAULT_XUID,
                user_state: 1,
            }),
        }))
        .cast()
    } else {
        let p = (*async_blk).result_ptr;
        (*async_blk).result_ptr = ptr::null_mut();
        p
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceGetPresenceForMultipleUsersAsync(
    context: XblContextHandle,
    xuids: *const u64,
    xuids_count: usize,
    _filters: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut records = Vec::new();
    if !xuids.is_null() && xuids_count > 0 {
        let Some(xuid_list) = crate::checked_slice(xuids, xuids_count) else {
            return KRAIT_STATUS_INVALID_PARAMETER;
        };
        let scid = xsapi_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .scid
            .clone();
        let tid = xsapi_title_id();
        let fetched = xsapi_online_auth(&scid, &tid).and_then(|auth| {
            krait_cloud::fetch_xbox_presence_batch(xuid_list, &auth.authorization).ok()
        });
        if let Some(batch) = fetched {
            let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
            for rec in batch {
                let code = rec.user_state_code();
                st.presence_state.insert(rec.xuid, code);
                records.push(Arc::new(PresenceRecordInner {
                    xuid: rec.xuid,
                    user_state: code,
                }));
            }
        } else {
            let st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
            for &id in xuid_list {
                let code = st.presence_state.get(&id).copied().unwrap_or(1);
                records.push(Arc::new(PresenceRecordInner {
                    xuid: id,
                    user_state: code,
                }));
            }
        }
    }
    (*async_blk).result_ptr = Box::into_raw(Box::new(PresenceBatchResultObj { records })).cast();
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceGetPresenceForMultipleUsersResultCount(
    async_blk: *mut KraitAsyncBlock,
    out_count: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = if async_blk.is_null() || (*async_blk).result_ptr.is_null() {
            0
        } else {
            let batch = &*(*async_blk).result_ptr.cast::<PresenceBatchResultObj>();
            batch.records.len()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceGetPresenceForMultipleUsersResult(
    async_blk: *mut KraitAsyncBlock,
    records_out: *mut *mut c_void,
    count: usize,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if (*async_blk).result_ptr.is_null() {
        return KRAIT_STATUS_SUCCESS;
    }
    let batch_ref = &*(*async_blk).result_ptr.cast::<PresenceBatchResultObj>();
    if (!batch_ref.records.is_empty() && records_out.is_null()) || count < batch_ref.records.len() {
        return KRAIT_STATUS_NO_MEMORY;
    }
    let batch = Box::from_raw((*async_blk).result_ptr.cast::<PresenceBatchResultObj>());
    (*async_blk).result_ptr = ptr::null_mut();
    for (i, inner) in batch.records.into_iter().enumerate() {
        *records_out.add(i) = Box::into_raw(Box::new(PresenceRecordObj { inner })).cast();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceGetPresenceForSocialGroupAsync(
    context: XblContextHandle,
    _social_group: *const c_char,
    _owner_xuid: *const u64,
    _filters: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceGetPresenceForSocialGroupResultCount(
    _async_blk: *mut KraitAsyncBlock,
    out_count: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceGetPresenceForSocialGroupResult(
    _async_blk: *mut KraitAsyncBlock,
    _records: *mut *mut c_void,
    _count: usize,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceRecordCloseHandle(record: *mut c_void) {
    if !record.is_null() {
        drop(Box::from_raw(record.cast::<PresenceRecordObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceRecordDuplicateHandle(
    record: *mut c_void,
    out_dup: *mut *mut c_void,
) -> i32 {
    if record.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src = &*record.cast::<PresenceRecordObj>();
    *out_dup = Box::into_raw(Box::new(PresenceRecordObj {
        inner: Arc::clone(&src.inner),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceRecordGetDeviceRecords(
    _record: *mut c_void,
    out_recs: *mut *const c_void,
    out_count: *mut usize,
) -> i32 {
    if !out_recs.is_null() {
        *out_recs = ptr::null();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceRecordGetUserState(
    record: *mut c_void,
    out_state: *mut u32,
) -> i32 {
    if record.is_null() || out_state.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_state = (&*record.cast::<PresenceRecordObj>()).inner.user_state;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceRecordGetXuid(
    record: *mut c_void,
    out_xuid: *mut u64,
) -> i32 {
    if record.is_null() || out_xuid.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_xuid = (&*record.cast::<PresenceRecordObj>()).inner.xuid;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceSubscribeToDevicePresenceChange(
    _context: XblContextHandle,
    _xuid: u64,
    out_sub: *mut *mut c_void,
) -> i32 {
    if !out_sub.is_null() {
        *out_sub = alloc_fn_ctx() as usize as *mut c_void;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceUnsubscribeFromDevicePresenceChange(
    _context: XblContextHandle,
    _sub: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceSubscribeToTitlePresenceChange(
    _context: XblContextHandle,
    _xuid: u64,
    _title_id: u32,
    out_sub: *mut *mut c_void,
) -> i32 {
    if !out_sub.is_null() {
        *out_sub = alloc_fn_ctx() as usize as *mut c_void;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPresenceUnsubscribeFromTitlePresenceChange(
    _context: XblContextHandle,
    _sub: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

// ============================================================================
// XblPrivacy (15)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyCheckPermissionAsync(
    _context: XblContextHandle,
    _permission: u32,
    _target_xuid: u64,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, XBL_PERMISSION_CHECK_RESULT_SIZE)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyCheckPermissionResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if !out_size.is_null() {
        *out_size = XBL_PERMISSION_CHECK_RESULT_SIZE;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyCheckPermissionResult(
    _async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_res: *mut *mut c_void,
    out_used: *mut usize,
) -> i32 {
    if !out_used.is_null() {
        *out_used = XBL_PERMISSION_CHECK_RESULT_SIZE;
    }
    if buf.is_null() || buf_size < XBL_PERMISSION_CHECK_RESULT_SIZE {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::write_bytes(buf, 0, XBL_PERMISSION_CHECK_RESULT_SIZE);
    *buf = 1; // isAllowed = true
    if !out_res.is_null() {
        *out_res = buf.cast();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyCheckPermissionForAnonymousUserAsync(
    context: XblContextHandle,
    permission: u32,
    _target_user_type: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XblPrivacyCheckPermissionAsync(context, permission, 0, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyCheckPermissionForAnonymousUserResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    XblPrivacyCheckPermissionResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyCheckPermissionForAnonymousUserResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_res: *mut *mut c_void,
    out_used: *mut usize,
) -> i32 {
    XblPrivacyCheckPermissionResult(async_blk, buf_size, buf, out_res, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyBatchCheckPermissionAsync(
    context: XblContextHandle,
    _perms: *const u32,
    _perms_count: usize,
    _xuids: *const u64,
    _xuids_count: usize,
    _anon_types: *const u32,
    _anon_count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XblPrivacyCheckPermissionAsync(context, 0, 0, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyBatchCheckPermissionResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    XblPrivacyCheckPermissionResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyBatchCheckPermissionResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_res: *mut *mut c_void,
    out_count: *mut usize,
    out_used: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    XblPrivacyCheckPermissionResult(async_blk, buf_size, buf, out_res, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyGetAvoidListAsync(
    _context: XblContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyGetAvoidListResultCount(
    _async_blk: *mut KraitAsyncBlock,
    out_count: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyGetAvoidListResult(
    _async_blk: *mut KraitAsyncBlock,
    _count: usize,
    _xuids: *mut u64,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyGetMuteListAsync(
    _context: XblContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyGetMuteListResultCount(
    _async_blk: *mut KraitAsyncBlock,
    out_count: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblPrivacyGetMuteListResult(
    _async_blk: *mut KraitAsyncBlock,
    _count: usize,
    _xuids: *mut u64,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

// ============================================================================
// XblRealTimeActivity (11)
// ============================================================================

pub const XBL_RTA_STATE_CONNECTED: u32 = 0;
pub const XBL_RTA_STATE_CONNECTING: u32 = 1;
pub const XBL_RTA_STATE_DISCONNECTED: u32 = 2;

type RtaConnCallback = unsafe extern "win64" fn(ctx: *mut c_void, state: u32);
type RtaResyncCallback = unsafe extern "win64" fn(ctx: *mut c_void);

fn is_loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

fn generate_rta_ws_key() -> Option<String> {
    let mut raw = [0u8; 16];
    let mut f = std::fs::File::open("/dev/urandom").ok()?;
    f.read_exact(&mut raw).ok()?;
    Some(krait_cloud::base64_encode(&raw))
}

fn try_rta_ws_handshake() -> bool {
    let Ok(url) = std::env::var("KRAIT_XBL_RTA_URL") else {
        return true;
    };
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return false;
    }
    let (is_tls, default_port, rest) =
        if trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("wss://") {
            (true, 443u16, &trimmed[6..])
        } else if trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("https://") {
            (true, 443u16, &trimmed[8..])
        } else if trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("ws://") {
            (false, 80u16, &trimmed[5..])
        } else if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("http://") {
            (false, 80u16, &trimmed[7..])
        } else {
            (false, 80u16, trimmed)
        };
    let (host_port, path) = match rest.find(['/', '?']) {
        Some(idx) => {
            let tail = &rest[idx..];
            let p = if tail.starts_with('?') {
                format!("/{tail}")
            } else {
                tail.to_owned()
            };
            (&rest[..idx], p)
        }
        None => (rest, "/".to_owned()),
    };
    if host_port.contains('@') || host_port.bytes().any(|b| b.is_ascii_whitespace()) {
        return false;
    }
    let (host, port) = if host_port.starts_with('[') {
        let Some(close) = host_port.find(']') else {
            return false;
        };
        let inner = &host_port[1..close];
        let after = &host_port[close + 1..];
        let port = if after.is_empty() {
            default_port
        } else if let Some(ps) = after.strip_prefix(':') {
            let Ok(p) = ps.parse::<u16>() else {
                return false;
            };
            if p == 0 {
                return false;
            }
            p
        } else {
            return false;
        };
        (inner.to_owned(), port)
    } else if let Some((h, ps)) = host_port.rsplit_once(':') {
        let Ok(p) = ps.parse::<u16>() else {
            return false;
        };
        if p == 0 {
            return false;
        }
        (h.to_owned(), p)
    } else {
        (host_port.to_owned(), default_port)
    };
    if host.is_empty() {
        return false;
    }
    let Ok(addr_iter) = std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), port)) else {
        return false;
    };
    let timeout = std::time::Duration::from_millis(1500);
    let mut connected = None;
    for addr in addr_iter {
        if let Ok(s) = std::net::TcpStream::connect_timeout(&addr, timeout) {
            connected = Some(s);
            break;
        }
    }
    let Some(mut stream) = connected else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let scid = xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scid
        .clone();
    let tid = xsapi_title_id();
    let allow_auth = is_tls || is_loopback_host(&host);
    let auth_line = if allow_auth {
        xsapi_online_auth(&scid, &tid)
            .filter(|a| !a.authorization.bytes().any(|b| b == b'\r' || b == b'\n'))
            .map(|a| format!("Authorization: {}\r\n", a.authorization))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let Some(key) = generate_rta_ws_key() else {
        return false;
    };
    let expected_accept = krait_libhttpclient::websocket::compute_ws_accept_key(&key);
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host_port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n{auth_line}\r\n"
    );
    let mut resp = Vec::with_capacity(256);
    let mut tmp = [0u8; 256];
    let ok_io = if is_tls {
        if let Ok(mut tls) = krait_cloud::connect_tls(&host, stream) {
            std::io::Write::write_all(&mut tls, req.as_bytes()).is_ok()
                && std::io::Write::flush(&mut tls).is_ok()
                && loop {
                    match std::io::Read::read(&mut tls, &mut tmp) {
                        Ok(0) => break !resp.is_empty(),
                        Ok(n) => {
                            resp.extend_from_slice(&tmp[..n]);
                            if resp.windows(4).any(|w| w == b"\r\n\r\n") || resp.len() > 8192 {
                                break true;
                            }
                        }
                        Err(_) => break false,
                    }
                }
        } else {
            false
        }
    } else {
        std::io::Write::write_all(&mut stream, req.as_bytes()).is_ok()
            && std::io::Write::flush(&mut stream).is_ok()
            && loop {
                match std::io::Read::read(&mut stream, &mut tmp) {
                    Ok(0) => break !resp.is_empty(),
                    Ok(n) => {
                        resp.extend_from_slice(&tmp[..n]);
                        if resp.windows(4).any(|w| w == b"\r\n\r\n") || resp.len() > 8192 {
                            break true;
                        }
                    }
                    Err(_) => break false,
                }
            }
    };
    if !ok_io {
        return false;
    }
    let resp_str = String::from_utf8_lossy(&resp);
    let mut lines = resp_str.split("\r\n");
    let Some(status) = lines.next() else {
        return false;
    };
    if !(status.starts_with("HTTP/1.1 101") || status.starts_with("HTTP/1.0 101")) {
        return false;
    }
    lines.any(|line| {
        line.split_once(':').is_some_and(|(k, v)| {
            k.trim().eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == expected_accept
        })
    })
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivityActivate(_context: XblContextHandle) -> i32 {
    if !try_rta_ws_handshake() {
        let handlers: Vec<(usize, usize)> = {
            let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
            st.rta_active = false;
            st.rta_conn_handlers
                .iter()
                .map(|&(_, f, c)| (f, c))
                .collect()
        };
        for (fp, ctx) in handlers {
            let cb: RtaConnCallback = std::mem::transmute(fp);
            cb(ctx as *mut c_void, XBL_RTA_STATE_DISCONNECTED);
        }
        return 0x8000_4005u32 as i32;
    }
    let handlers: Vec<(usize, usize)> = {
        let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        st.rta_active = true;
        st.rta_conn_handlers
            .iter()
            .map(|&(_, f, c)| (f, c))
            .collect()
    };
    for (fp, ctx) in handlers {
        let cb: RtaConnCallback = std::mem::transmute(fp);
        cb(ctx as *mut c_void, XBL_RTA_STATE_CONNECTED);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivityDeactivate(_context: XblContextHandle) -> i32 {
    let handlers: Vec<(usize, usize)> = {
        let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        st.rta_active = false;
        st.rta_conn_handlers
            .iter()
            .map(|&(_, f, c)| (f, c))
            .collect()
    };
    for (fp, ctx) in handlers {
        let cb: RtaConnCallback = std::mem::transmute(fp);
        cb(ctx as *mut c_void, XBL_RTA_STATE_DISCONNECTED);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivityAddConnectionStateChangeHandler(
    _context: XblContextHandle,
    handler: *mut c_void,
    ctx: *mut c_void,
) -> XblFunctionContext {
    let tok = alloc_fn_ctx();
    if !handler.is_null() {
        xsapi_state()
            .lock()
            .unwrap()
            .rta_conn_handlers
            .push((tok, handler as usize, ctx as usize));
    }
    tok
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivityRemoveConnectionStateChangeHandler(
    _context: XblContextHandle,
    token: XblFunctionContext,
) -> i32 {
    xsapi_state()
        .lock()
        .unwrap()
        .rta_conn_handlers
        .retain(|&(t, _, _)| t != token);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivityAddResyncHandler(
    _context: XblContextHandle,
    handler: *mut c_void,
    ctx: *mut c_void,
) -> XblFunctionContext {
    let tok = alloc_fn_ctx();
    if !handler.is_null() {
        xsapi_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .rta_resync_handlers
            .push((tok, handler as usize, ctx as usize));
    }
    tok
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivityRemoveResyncHandler(
    _context: XblContextHandle,
    token: XblFunctionContext,
) -> i32 {
    xsapi_state()
        .lock()
        .unwrap()
        .rta_resync_handlers
        .retain(|&(t, _, _)| t != token);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivityAddSubscriptionErrorHandler(
    _context: XblContextHandle,
    handler: *mut c_void,
    ctx: *mut c_void,
) -> XblFunctionContext {
    let tok = alloc_fn_ctx();
    if !handler.is_null() {
        xsapi_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .rta_sub_err_handlers
            .push((tok, handler as usize, ctx as usize));
    }
    tok
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivityRemoveSubscriptionErrorHandler(
    _context: XblContextHandle,
    token: XblFunctionContext,
) -> i32 {
    xsapi_state()
        .lock()
        .unwrap()
        .rta_sub_err_handlers
        .retain(|&(t, _, _)| t != token);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivityInjectEvent(
    _context: XblContextHandle,
    topic: *const c_char,
    payload: *const c_char,
) -> i32 {
    if topic.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let t = std::ffi::CStr::from_ptr(topic)
        .to_string_lossy()
        .into_owned();
    let p = if payload.is_null() {
        String::new()
    } else {
        std::ffi::CStr::from_ptr(payload)
            .to_string_lossy()
            .into_owned()
    };
    let handlers: Vec<(usize, usize)> = {
        let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        st.rta_events.push((t, p));
        st.rta_resync_handlers
            .iter()
            .map(|&(_, f, c)| (f, c))
            .collect()
    };
    for (fp, ctx) in handlers {
        let cb: RtaResyncCallback = std::mem::transmute(fp);
        cb(ctx as *mut c_void);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivitySubscriptionGetId(
    sub: *mut c_void,
    out_id: *mut u32,
) -> i32 {
    if out_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_id = sub as usize as u32;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblRealTimeActivitySubscriptionGetState(
    _sub: *mut c_void,
    out_state: *mut u32,
) -> i32 {
    if out_state.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_state = 1; // Pending/Active
    KRAIT_STATUS_SUCCESS
}

// ============================================================================
// XblSocial & XblSocialManager (31)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblSocialAddSocialRelationshipChangedHandler(
    _context: XblContextHandle,
    _handler: *mut c_void,
    _ctx: *mut c_void,
) -> XblFunctionContext {
    alloc_fn_ctx()
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialRemoveSocialRelationshipChangedHandler(
    _context: XblContextHandle,
    _token: XblFunctionContext,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialGetSocialRelationshipsAsync(
    _context: XblContextHandle,
    xuid: u64,
    filter: u32,
    start_index: usize,
    max_items: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let scid = xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scid
        .clone();
    let tid = xsapi_title_id();
    let inner = if let Some(auth) = xsapi_online_auth(&scid, &tid) {
        let target_xuid = if xuid != 0 {
            xuid
        } else {
            auth.xuid.trim().parse::<u64>().unwrap_or(XBL_DEFAULT_XUID)
        };
        if let Ok(friends) = krait_cloud::fetch_xbox_friends(target_xuid, &auth.authorization) {
            let filtered: Vec<krait_cloud::XboxFriendEntry> = friends
                .into_iter()
                .filter(|f| match filter {
                    1 => f.is_favorite,
                    2 => f.is_following_caller,
                    _ => true,
                })
                .collect();
            let total_count = filtered.len();
            let skipped = filtered.into_iter().skip(start_index);
            let page: Vec<krait_cloud::XboxFriendEntry> = if max_items > 0 {
                skipped.take(max_items).collect()
            } else {
                skipped.collect()
            };
            let has_next = start_index.saturating_add(page.len()) < total_count;
            let entries = page
                .into_iter()
                .map(|f| XblSocialRelationship {
                    xbox_user_id: f.xuid,
                    is_favorite: f.is_favorite,
                    is_friend: true,
                    is_following_caller: f.is_following_caller,
                    social_networks: ptr::null(),
                    social_networks_count: 0,
                })
                .collect();
            SocialRelResultInner {
                entries,
                total_count,
                has_next,
            }
        } else {
            SocialRelResultInner {
                entries: Vec::new(),
                total_count: 0,
                has_next: false,
            }
        }
    } else {
        SocialRelResultInner {
            entries: Vec::new(),
            total_count: 0,
            has_next: false,
        }
    };
    (*async_blk).result_ptr = Box::into_raw(Box::new(SocialRelResultObj {
        inner: Arc::new(inner),
    }))
    .cast();
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialGetSocialRelationshipsResult(
    async_blk: *mut KraitAsyncBlock,
    out_res: *mut *mut c_void,
) -> i32 {
    if async_blk.is_null() || out_res.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_res = if (*async_blk).result_ptr.is_null() {
        Box::into_raw(Box::new(SocialRelResultObj {
            inner: Arc::new(SocialRelResultInner {
                entries: Vec::new(),
                total_count: 0,
                has_next: false,
            }),
        }))
        .cast()
    } else {
        let p = (*async_blk).result_ptr;
        (*async_blk).result_ptr = ptr::null_mut();
        p
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialRelationshipResultCloseHandle(res: *mut c_void) {
    if !res.is_null() {
        drop(Box::from_raw(res.cast::<SocialRelResultObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialRelationshipResultDuplicateHandle(
    res: *mut c_void,
    out_dup: *mut *mut c_void,
) -> i32 {
    if res.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src = &*res.cast::<SocialRelResultObj>();
    *out_dup = Box::into_raw(Box::new(SocialRelResultObj {
        inner: Arc::clone(&src.inner),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialRelationshipResultGetRelationships(
    res: *mut c_void,
    out_rels: *mut *const c_void,
    out_count: *mut usize,
) -> i32 {
    if res.is_null() {
        if !out_rels.is_null() {
            *out_rels = ptr::null();
        }
        if !out_count.is_null() {
            *out_count = 0;
        }
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let obj = &*res.cast::<SocialRelResultObj>();
    if !out_count.is_null() {
        *out_count = obj.inner.entries.len();
    }
    if !out_rels.is_null() {
        *out_rels = if obj.inner.entries.is_empty() {
            ptr::null()
        } else {
            obj.inner.entries.as_ptr().cast()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialRelationshipResultGetTotalCount(
    res: *mut c_void,
    out_count: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = if res.is_null() {
            0
        } else {
            (&*res.cast::<SocialRelResultObj>()).inner.total_count
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialRelationshipResultHasNext(
    res: *mut c_void,
    out_has_next: *mut u8,
) -> i32 {
    if !out_has_next.is_null() {
        *out_has_next = if res.is_null() {
            0
        } else {
            u8::from((&*res.cast::<SocialRelResultObj>()).inner.has_next)
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialRelationshipResultGetNextAsync(
    _res: *mut c_void,
    _max_items: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialRelationshipResultGetNextResult(
    async_blk: *mut KraitAsyncBlock,
    out_res: *mut *mut c_void,
) -> i32 {
    XblSocialGetSocialRelationshipsResult(async_blk, out_res)
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialSubmitBatchReputationFeedbackAsync(
    _context: XblContextHandle,
    _items: *const c_void,
    _count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialSubmitReputationFeedbackAsync(
    _context: XblContextHandle,
    _xuid: u64,
    _feedback_type: u32,
    _session_ref: *const c_void,
    _reason: *const c_char,
    _evidence_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialSubscribeToSocialRelationshipChange(
    _context: XblContextHandle,
    _xuid: u64,
    out_sub: *mut *mut c_void,
) -> i32 {
    if !out_sub.is_null() {
        *out_sub = alloc_fn_ctx() as usize as *mut c_void;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialUnsubscribeFromSocialRelationshipChange(
    _context: XblContextHandle,
    _sub: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerAddLocalUser(
    user: KraitUserHandle,
    _extra_level_detail: u32,
    _queue: *mut c_void,
) -> i32 {
    if user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut xuid = XBL_DEFAULT_XUID;
    let _ = XUserGetId(user, &mut xuid);
    let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.social_local_users.iter().any(|&(id, _)| id == xuid) {
        let mut dup: KraitUserHandle = ptr::null_mut();
        let hr = XUserDuplicateHandle(user, &mut dup);
        if hr != KRAIT_STATUS_SUCCESS {
            return hr;
        }
        st.social_local_users.push((xuid, dup as usize));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerRemoveLocalUser(
    user: KraitUserHandle,
    _extra_level_detail: u32,
) -> i32 {
    if user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut xuid = XBL_DEFAULT_XUID;
    let _ = XUserGetId(user, &mut xuid);
    let removed: Vec<usize> = {
        let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        let mut to_close = Vec::new();
        st.social_local_users.retain(|&(id, ptr_val)| {
            if id == xuid {
                to_close.push(ptr_val);
                false
            } else {
                true
            }
        });
        to_close
    };
    for ptr_val in removed {
        if ptr_val != 0 {
            XUserCloseHandle(ptr_val as KraitUserHandle);
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerGetLocalUserCount() -> usize {
    xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .social_local_users
        .len()
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerGetLocalUsers(
    size: usize,
    out_users: *mut KraitUserHandle,
) -> i32 {
    let st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
    if st.social_local_users.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    if out_users.is_null() || size < st.social_local_users.len() {
        return KRAIT_STATUS_NO_MEMORY;
    }
    for (i, &(_, ptr_val)) in st.social_local_users.iter().enumerate() {
        *out_users.add(i) = ptr_val as KraitUserHandle;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerCreateSocialUserGroupFromFilters(
    user: KraitUserHandle,
    _presence_detail: u32,
    relationship_filter: u32,
    out_group: *mut *mut c_void,
) -> i32 {
    if user.is_null() || out_group.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut dup: KraitUserHandle = ptr::null_mut();
    let hr = XUserDuplicateHandle(user, &mut dup);
    if hr != KRAIT_STATUS_SUCCESS {
        return hr;
    }
    *out_group = Box::into_raw(Box::new(SocialGroupObj {
        user: dup,
        group_type: 0,
        filters: relationship_filter,
        xuids: Vec::new(),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerCreateSocialUserGroupFromList(
    user: KraitUserHandle,
    xuids: *const u64,
    xuids_count: usize,
    out_group: *mut *mut c_void,
) -> i32 {
    if user.is_null() || out_group.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut dup: KraitUserHandle = ptr::null_mut();
    let hr = XUserDuplicateHandle(user, &mut dup);
    if hr != KRAIT_STATUS_SUCCESS {
        return hr;
    }
    let list = if !xuids.is_null() && xuids_count > 0 {
        let Some(slice) = crate::checked_slice(xuids, xuids_count) else {
            return KRAIT_STATUS_INVALID_PARAMETER;
        };
        slice.to_vec()
    } else {
        Vec::new()
    };
    *out_group = Box::into_raw(Box::new(SocialGroupObj {
        user: dup,
        group_type: 1,
        filters: 0,
        xuids: list,
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerDestroySocialUserGroup(group: *mut c_void) -> i32 {
    if !group.is_null() {
        drop(Box::from_raw(group.cast::<SocialGroupObj>()));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerDoWork(
    out_events: *mut *const c_void,
    out_count: *mut usize,
) -> i32 {
    if !out_events.is_null() {
        *out_events = ptr::null();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerPresenceRecordIsUserPlayingTitle(
    _record: *const c_void,
    _title_id: u32,
) -> u8 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerSetRichPresencePollingStatus(
    _user: KraitUserHandle,
    _should_enable: u8,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerUpdateSocialUserGroup(
    group: *mut c_void,
    xuids: *const u64,
    xuids_count: usize,
) -> i32 {
    if group.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let g = &mut *group.cast::<SocialGroupObj>();
    g.xuids = if !xuids.is_null() && xuids_count > 0 {
        let Some(slice) = crate::checked_slice(xuids, xuids_count) else {
            return KRAIT_STATUS_INVALID_PARAMETER;
        };
        slice.to_vec()
    } else {
        Vec::new()
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerUserGroupGetFilters(
    group: *mut c_void,
    out_presence: *mut u32,
    out_relationship: *mut u32,
) -> i32 {
    if group.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let g = &*group.cast::<SocialGroupObj>();
    if !out_presence.is_null() {
        *out_presence = 0;
    }
    if !out_relationship.is_null() {
        *out_relationship = g.filters;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerUserGroupGetLocalUser(
    group: *mut c_void,
    out_user: *mut KraitUserHandle,
) -> i32 {
    if group.is_null() || out_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_user = (&*group.cast::<SocialGroupObj>()).user;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerUserGroupGetType(
    group: *mut c_void,
    out_type: *mut u32,
) -> i32 {
    if group.is_null() || out_type.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_type = (&*group.cast::<SocialGroupObj>()).group_type;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerUserGroupGetUsers(
    group: *mut c_void,
    out_users: *mut *const c_void,
    out_count: *mut usize,
) -> i32 {
    if group.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !out_users.is_null() {
        *out_users = ptr::null();
    }
    *out_count = 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblSocialManagerUserGroupGetUsersTrackedByGroup(
    group: *mut c_void,
    out_xuids: *mut *const u64,
    out_count: *mut usize,
) -> i32 {
    if group.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let g = &*group.cast::<SocialGroupObj>();
    *out_count = g.xuids.len();
    if !out_xuids.is_null() {
        *out_xuids = if g.xuids.is_empty() {
            ptr::null()
        } else {
            g.xuids.as_ptr()
        };
    }
    KRAIT_STATUS_SUCCESS
}

// ============================================================================
// XblStringVerify (6)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblStringVerifyStringAsync(
    _context: XblContextHandle,
    _string_to_verify: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 16)
}

#[no_mangle]
pub unsafe extern "win64" fn XblStringVerifyStringResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if !out_size.is_null() {
        *out_size = 16;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblStringVerifyStringResult(
    _async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_res: *mut *mut c_void,
    out_used: *mut usize,
) -> i32 {
    if !out_used.is_null() {
        *out_used = 16;
    }
    if buf.is_null() || buf_size < 16 {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::write_bytes(buf, 0, 16); // resultCode = Success (0)
    if !out_res.is_null() {
        *out_res = buf.cast();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblStringVerifyStringsAsync(
    _context: XblContextHandle,
    _strings: *const *const c_char,
    _count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 16)
}

#[no_mangle]
pub unsafe extern "win64" fn XblStringVerifyStringsResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    XblStringVerifyStringResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblStringVerifyStringsResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_res: *mut *mut c_void,
    out_count: *mut usize,
    out_used: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    XblStringVerifyStringResult(async_blk, buf_size, buf, out_res, out_used)
}
