// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use krait_xgameruntime::{
    KraitAsyncBlock, KraitUserHandle, XAsyncComplete, XUserAddAsync, XUserAddResult,
    XUserCheckPrivilege, XUserCloseHandle, XUserCompare, XUserDuplicateHandle,
    XUserFindUserByLocalId, XUserGetAgeGroup, XUserGetGamerPictureAsync,
    XUserGetGamerPictureResult, XUserGetGamerPictureResultSize, XUserGetGamertag, XUserGetId,
    XUserGetIsGuest, XUserGetLocalId, XUserGetMaxUsers, XUserGetState,
    XUserGetTokenAndSignatureAsync, XUserGetTokenAndSignatureResult,
    XUserGetTokenAndSignatureResultSize, XUserRegisterForChangeEvent, XUserResolveIssueWithUiAsync,
    XUserResolveIssueWithUiResult, XUserUnregisterForChangeEvent,
};
use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::{Mutex, OnceLock};

pub type XalUserHandle = KraitUserHandle;
pub type XalMemAllocFunction =
    unsafe extern "win64" fn(size: usize, memory_type: u32) -> *mut c_void;
pub type XalMemFreeFunction = unsafe extern "win64" fn(pointer: *mut c_void, memory_type: u32);

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XalInitArgs {
    pub client_id: *const c_char,
    pub title_id: u32,
    pub sandbox: *const c_char,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XalHttpHeader {
    pub name: *const c_char,
    pub value: *const c_char,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XalUserGetTokenAndSignatureArgs {
    pub method: *const c_char,
    pub url: *const c_char,
    pub header_count: usize,
    pub headers: *const XalHttpHeader,
    pub body_size: usize,
    pub body: *const u8,
    pub force_refresh: u8,
    pub all_users: u8,
}

const _: () = assert!(core::mem::size_of::<XalUserGetTokenAndSignatureArgs>() == 56);

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XalUserGetTokenAndSignatureData {
    pub token_size: usize,
    pub signature_size: usize,
    pub token: *const c_char,
    pub signature: *const c_char,
}

const E_INSUFFICIENT_BUFFER: i32 = 0x8007_007Au32 as i32;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XalVersion {
    pub major: u16,
    pub minor: u16,
    pub build: u16,
    pub revision: u16,
}

#[derive(Default)]
struct XalGlobalState {
    initialized: bool,
    title_id: u32,
    mem_alloc: Option<XalMemAllocFunction>,
    mem_free: Option<XalMemFreeFunction>,
    web_handler: usize,
    web_context: usize,
    storage_read: usize,
    storage_write: usize,
    storage_clear: usize,
    storage_context: usize,
    last_web_result: i32,
    last_storage_result: i32,
}

fn xal_state() -> &'static Mutex<XalGlobalState> {
    static ST: OnceLock<Mutex<XalGlobalState>> = OnceLock::new();
    ST.get_or_init(|| Mutex::new(XalGlobalState::default()))
}

unsafe fn complete_ok(async_blk: *mut KraitAsyncBlock, result_size: usize) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    XAsyncComplete(async_blk, KRAIT_STATUS_SUCCESS, result_size);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalInitialize(
    args: *const XalInitArgs,
    _default_queue: *mut c_void,
) -> i32 {
    if args.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = xal_state().lock().unwrap();
    st.initialized = true;
    st.title_id = (&*args).title_id;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalCleanupAsync(async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    {
        let mut st = xal_state().lock().unwrap();
        st.initialized = false;
        st.web_handler = 0;
        st.web_context = 0;
        st.storage_read = 0;
        st.storage_write = 0;
        st.storage_clear = 0;
        st.storage_context = 0;
    }
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XalCleanupResult(async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XalGetMaxUsers(out_max: *mut u32) -> i32 {
    XUserGetMaxUsers(out_max)
}

#[no_mangle]
pub unsafe extern "win64" fn XalGetDeviceUserIsPresent(out_present: *mut u8) -> i32 {
    if out_present.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_present = 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalGetVersion(out_version: *mut XalVersion) -> i32 {
    if out_version.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_version = XalVersion {
        major: 2024,
        minor: 10,
        build: 0,
        revision: 0,
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalMemSetFunctions(
    alloc_fn: Option<XalMemAllocFunction>,
    free_fn: Option<XalMemFreeFunction>,
) -> i32 {
    let mut st = xal_state().lock().unwrap();
    st.mem_alloc = alloc_fn;
    st.mem_free = free_fn;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalMemGetFunctions(
    out_alloc: *mut Option<XalMemAllocFunction>,
    out_free: *mut Option<XalMemFreeFunction>,
) -> i32 {
    if out_alloc.is_null() || out_free.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = xal_state().lock().unwrap();
    *out_alloc = st.mem_alloc;
    *out_free = st.mem_free;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalTryAddDefaultUserSilentlyAsync(
    _queue: *mut c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XUserAddAsync(0, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XalTryAddDefaultUserSilentlyResult(
    async_blk: *mut KraitAsyncBlock,
    out_user: *mut XalUserHandle,
) -> i32 {
    XUserAddResult(async_blk, out_user)
}

#[no_mangle]
pub unsafe extern "win64" fn XalAddUserWithUiAsync(
    _queue: *mut c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XUserAddAsync(0, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XalAddUserWithUiResult(
    async_blk: *mut KraitAsyncBlock,
    out_user: *mut XalUserHandle,
) -> i32 {
    XUserAddResult(async_blk, out_user)
}

#[no_mangle]
pub unsafe extern "win64" fn XalSignOutUserAsync(
    user: XalUserHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if user.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XalSignOutUserResult(async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XalFindUserByLocalId(
    local_id: u64,
    out_user: *mut XalUserHandle,
) -> i32 {
    XUserFindUserByLocalId(local_id, out_user)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserDuplicateHandle(
    handle: XalUserHandle,
    out_dup: *mut XalUserHandle,
) -> i32 {
    XUserDuplicateHandle(handle, out_dup)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserCloseHandle(user: XalUserHandle) {
    XUserCloseHandle(user);
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserCompare(user1: XalUserHandle, user2: XalUserHandle) -> i32 {
    XUserCompare(user1, user2)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserIsDevice(user: XalUserHandle) -> u8 {
    let _ = user;
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetId(user: XalUserHandle, out_id: *mut u64) -> i32 {
    XUserGetId(user, out_id)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetLocalId(user: XalUserHandle, out_id: *mut u64) -> i32 {
    XUserGetLocalId(user, out_id)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetGamertag(
    user: XalUserHandle,
    _component: u32,
    buf_size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    if user.is_null() || buf.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut probe = [0 as c_char; 256];
    let mut needed_u64 = 0u64;
    let probe_hr = XUserGetGamertag(
        user,
        probe.as_mut_ptr(),
        probe.len() as u64,
        &mut needed_u64,
    );
    if probe_hr != KRAIT_STATUS_SUCCESS {
        return probe_hr;
    }
    let needed = (needed_u64 as usize).max(1);
    if !out_used.is_null() {
        *out_used = needed;
    }
    if buf_size < needed {
        return E_INSUFFICIENT_BUFFER;
    }
    let mut used_u64 = 0u64;
    XUserGetGamertag(user, buf, buf_size as u64, &mut used_u64)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetState(user: XalUserHandle, out_state: *mut u32) -> i32 {
    XUserGetState(user, out_state)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetAgeGroup(user: XalUserHandle, out_group: *mut u32) -> i32 {
    XUserGetAgeGroup(user, out_group)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetIsGuest(user: XalUserHandle, out_guest: *mut u8) -> i32 {
    XUserGetIsGuest(user, out_guest)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetGamerPictureAsync(
    user: XalUserHandle,
    picture_size: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XUserGetGamerPictureAsync(user, picture_size, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetGamerPictureResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    XUserGetGamerPictureResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetGamerPictureResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    XUserGetGamerPictureResult(async_blk, buf_size, buf, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserCheckPrivilege(
    user: XalUserHandle,
    privilege: u32,
    has_privilege: *mut u8,
    reason: *mut u32,
) -> i32 {
    XUserCheckPrivilege(user, 0, privilege, has_privilege, reason)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserResolveIssueWithUiAsync(
    user: XalUserHandle,
    url: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XUserResolveIssueWithUiAsync(user, url, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserResolveIssueWithUiResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XUserResolveIssueWithUiResult(async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetTokenAndSignatureSilentlyAsync(
    user: XalUserHandle,
    args: *const XalUserGetTokenAndSignatureArgs,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if user.is_null() || args.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let a = &*args;
    XUserGetTokenAndSignatureAsync(user, a.method, a.url, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetTokenAndSignatureSilentlyResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut tok_sz = 0usize;
    let hr = XUserGetTokenAndSignatureResultSize(async_blk, &mut tok_sz);
    if hr != KRAIT_STATUS_SUCCESS {
        return hr;
    }
    // Reserve alignment padding + XalUserGetTokenAndSignatureData + NUL-terminated token + empty signature NUL.
    let align_pad = core::mem::align_of::<XalUserGetTokenAndSignatureData>() - 1;
    *out_size =
        align_pad + core::mem::size_of::<XalUserGetTokenAndSignatureData>() + tok_sz.max(1) + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserGetTokenAndSignatureSilentlyResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut c_void,
    out_result: *mut *mut XalUserGetTokenAndSignatureData,
    out_used: *mut usize,
) -> i32 {
    if async_blk.is_null() || buf.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut tok_sz = 0usize;
    let sz_hr = XUserGetTokenAndSignatureResultSize(async_blk, &mut tok_sz);
    if sz_hr != KRAIT_STATUS_SUCCESS {
        return sz_hr;
    }
    let hdr_sz = core::mem::size_of::<XalUserGetTokenAndSignatureData>();
    let align = core::mem::align_of::<XalUserGetTokenAndSignatureData>();
    let align_off = (align - ((buf as usize) % align)) % align;
    let tok_cap = tok_sz.max(1);
    let total = align_off
        .saturating_add(hdr_sz)
        .saturating_add(tok_cap)
        .saturating_add(1);
    if !out_used.is_null() {
        *out_used = total;
    }
    if buf_size < total {
        return E_INSUFFICIENT_BUFFER;
    }
    let data = buf
        .cast::<u8>()
        .add(align_off)
        .cast::<XalUserGetTokenAndSignatureData>();
    let tok_dst = buf.cast::<u8>().add(align_off + hdr_sz).cast::<c_char>();
    let mut used_u64 = 0u64;
    let hr = XUserGetTokenAndSignatureResult(async_blk, tok_dst, tok_cap as u64, &mut used_u64);
    if hr != KRAIT_STATUS_SUCCESS {
        return hr;
    }
    let actual_tok_len = (used_u64 as usize).min(tok_cap);
    let sig_dst = buf
        .cast::<u8>()
        .add(align_off + hdr_sz + actual_tok_len)
        .cast::<c_char>();
    *sig_dst = 0;
    ptr::write(
        data,
        XalUserGetTokenAndSignatureData {
            token_size: actual_tok_len,
            signature_size: 1,
            token: tok_dst,
            signature: sig_dst,
        },
    );
    if !out_result.is_null() {
        *out_result = data;
    }
    if !out_used.is_null() {
        *out_used = align_off + hdr_sz + actual_tok_len + 1;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserRegisterForChangeEvent(
    queue: *mut c_void,
    context: *mut c_void,
    callback: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    XUserRegisterForChangeEvent(queue, context, callback, out_token)
}

#[no_mangle]
pub unsafe extern "win64" fn XalUserUnregisterForChangeEvent(token: u64, wait: u8) -> u8 {
    XUserUnregisterForChangeEvent(token, wait)
}

#[no_mangle]
pub unsafe extern "win64" fn XalPlatformWebSetEventHandler(
    _queue: *mut c_void,
    handler: *mut c_void,
    context: *mut c_void,
) -> i32 {
    let mut st = xal_state().lock().unwrap();
    st.web_handler = handler as usize;
    st.web_context = context as usize;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalPlatformStorageSetEventHandlers(
    _queue: *mut c_void,
    read_handler: *mut c_void,
    write_handler: *mut c_void,
    clear_handler: *mut c_void,
    context: *mut c_void,
) -> i32 {
    let mut st = xal_state().lock().unwrap();
    st.storage_read = read_handler as usize;
    st.storage_write = write_handler as usize;
    st.storage_clear = clear_handler as usize;
    st.storage_context = context as usize;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalPlatformWebShowUrlResult(
    _deferral: *mut c_void,
    result: i32,
    _final_url: *const c_char,
) -> i32 {
    xal_state().lock().unwrap().last_web_result = result;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalPlatformStorageWriteResult(
    _deferral: *mut c_void,
    result: i32,
) -> i32 {
    xal_state().lock().unwrap().last_storage_result = result;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalPlatformStorageReadResult(
    _deferral: *mut c_void,
    result: i32,
    _data_size: usize,
    _data: *const u8,
) -> i32 {
    xal_state().lock().unwrap().last_storage_result = result;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XalPlatformStorageClearResult(
    _deferral: *mut c_void,
    result: i32,
) -> i32 {
    xal_state().lock().unwrap().last_storage_result = result;
    KRAIT_STATUS_SUCCESS
}

pub fn xal_is_initialized() -> bool {
    xal_state().lock().unwrap().initialized
}

pub fn xal_title_id() -> u32 {
    let _ = ptr::null::<c_void>();
    xal_state().lock().unwrap().title_id
}
