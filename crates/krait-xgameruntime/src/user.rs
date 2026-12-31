// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    alloc_token, complete_async, copy_cstr_out, copy_wstr_out, extract_json_string,
    lock_or_recover, runtime_state, KraitAsyncBlock, KraitUserHandle, UserInner, UserObj,
    KRAIT_USER_STATE_SIGNED_IN, MINI_PNG,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NO_MEMORY, KRAIT_STATUS_SUCCESS};
use std::ffi::{c_char, c_void};
use std::fs;
use std::ptr;
use std::sync::Arc;

pub(crate) fn resolve_token_string() -> String {
    let mut token = "XBL3.0 x=offline;krait_local_token".to_owned();
    let (offline, profile_dir) = {
        let st = lock_or_recover(runtime_state());
        (st.offline_mode, st.profile_dir.clone())
    };
    if !offline {
        if let Ok(env_tok) = std::env::var("KRAIT_XODUS_TOKEN") {
            if !env_tok.is_empty() {
                token = env_tok;
            }
        } else {
            let sess = profile_dir.join("xodus_session.json");
            if let Ok(text) = fs::read_to_string(sess) {
                if let Some(t) = extract_json_string(&text, "token") {
                    if !t.is_empty() {
                        token = t;
                    }
                }
            }
        }
    }
    token
}

fn make_default_user() -> *mut UserObj {
    let profile = lock_or_recover(runtime_state()).profile.clone();
    Box::into_raw(Box::new(UserObj {
        inner: Arc::new(UserInner {
            xuid: profile.xuid,
            local_id: 1,
            gamertag: profile.gamertag,
            locale: profile.locale,
            state: KRAIT_USER_STATE_SIGNED_IN,
        }),
    }))
}

#[no_mangle]
pub unsafe extern "win64" fn XUserDuplicateHandle(
    handle: KraitUserHandle,
    out_dup: *mut KraitUserHandle,
) -> i32 {
    if handle.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let u = &*handle.cast::<UserObj>();
    *out_dup = Box::into_raw(Box::new(UserObj {
        inner: Arc::clone(&u.inner),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetLocalId(user: KraitUserHandle, out_id: *mut u64) -> i32 {
    if user.is_null() || out_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_id = (&*user.cast::<UserObj>()).inner.local_id;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetAgeGroup(user: KraitUserHandle, out_group: *mut u32) -> i32 {
    if user.is_null() || out_group.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_group = 3; // Adult
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetIsGuest(user: KraitUserHandle, out_guest: *mut u8) -> i32 {
    if user.is_null() || out_guest.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_guest = 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserCheckPrivilege(
    user: KraitUserHandle,
    _options: u32,
    _privilege: u32,
    has_privilege: *mut u8,
    reason: *mut u32,
) -> i32 {
    if user.is_null() || has_privilege.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *has_privilege = 1;
    if !reason.is_null() {
        *reason = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserRegisterForChangeEvent(
    _queue: *mut c_void,
    _context: *mut c_void,
    _callback: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserUnregisterForChangeEvent(token: u64, _wait: u8) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetTokenAndSignatureResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !(*async_blk).result_ptr.is_null() {
        let tok = &*(*async_blk).result_ptr.cast::<String>();
        *out_size = tok.len() + 1;
    } else {
        *out_size = resolve_token_string().len() + 1;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetTokenAndSignatureUtf16Async(
    user: KraitUserHandle,
    _http_method: *const u16,
    _url: *const u16,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if user.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let heap_tok = Box::into_raw(Box::new(resolve_token_string()));
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, heap_tok.cast());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetTokenAndSignatureUtf16ResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let len = if !(*async_blk).result_ptr.is_null() {
        (*(*async_blk).result_ptr.cast::<String>())
            .encode_utf16()
            .count()
    } else {
        resolve_token_string().encode_utf16().count()
    };
    *out_size = (len + 1) * std::mem::size_of::<u16>();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetTokenAndSignatureUtf16Result(
    async_blk: *mut KraitAsyncBlock,
    buf_chars: usize,
    buf: *mut u16,
    out_used: *mut usize,
) -> i32 {
    if async_blk.is_null() || (*async_blk).result_ptr.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tok_ref = &*(*async_blk).result_ptr.cast::<String>();
    let needed = tok_ref.encode_utf16().count() + 1;
    if !out_used.is_null() {
        *out_used = needed;
    }
    if buf.is_null() || buf_chars < needed {
        return krait_abi::KRAIT_STATUS_NO_MEMORY;
    }
    let tok = Box::from_raw((*async_blk).result_ptr.cast::<String>());
    (*async_blk).result_ptr = ptr::null_mut();
    copy_wstr_out(buf, buf_chars, &tok, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XUserAddByIdWithUiAsync(
    _user_id: u64,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, make_default_user().cast());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserAddByIdWithUiResult(
    async_blk: *mut KraitAsyncBlock,
    out_user: *mut KraitUserHandle,
) -> i32 {
    crate::XUserAddResult(async_blk, out_user)
}

#[no_mangle]
pub unsafe extern "win64" fn XUserCloseSignOutDeferralHandle(_handle: *mut c_void) {}

#[no_mangle]
pub unsafe extern "win64" fn XUserCompare(user1: KraitUserHandle, user2: KraitUserHandle) -> i32 {
    match (user1.is_null(), user2.is_null()) {
        (true, true) => 0,
        (true, false) => -1,
        (false, true) => 1,
        (false, false) => {
            let a = (&*user1.cast::<UserObj>()).inner.xuid;
            let b = (&*user2.cast::<UserObj>()).inner.xuid;
            a.cmp(&b) as i32
        }
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XUserFindControllerForUserWithUiAsync(
    _user: KraitUserHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserFindControllerForUserWithUiResult(
    _async_blk: *mut KraitAsyncBlock,
    device_id: *mut u8,
) -> i32 {
    if device_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    ptr::write_bytes(device_id, 0, 32);
    ptr::copy_nonoverlapping(b"KRAIT-GI".as_ptr(), device_id, 8);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserFindForDevice(
    _device_id: *const u8,
    out_user: *mut KraitUserHandle,
) -> i32 {
    if out_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_user = make_default_user().cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserFindUserByDevice(
    device_id: *const u8,
    out_user: *mut KraitUserHandle,
) -> i32 {
    XUserFindForDevice(device_id, out_user)
}

fn resolve_msa_token() -> String {
    std::env::var("KRAIT_XBL_TOKEN")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "krait-local-msa-token".to_owned())
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetMsaTokenSilentlyAsync(
    user: KraitUserHandle,
    _scope: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if user.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tok = resolve_msa_token();
    complete_async(
        async_blk,
        KRAIT_STATUS_SUCCESS,
        Box::into_raw(Box::new(tok)).cast(),
    );
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetMsaTokenSilentlyResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !(*async_blk).result_ptr.is_null() {
        let tok = &*(*async_blk).result_ptr.cast::<String>();
        *out_size = tok.len() + 1;
    } else {
        *out_size = resolve_msa_token().len() + 1;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetMsaTokenSilentlyResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tok = if !(*async_blk).result_ptr.is_null() {
        let b = Box::from_raw((*async_blk).result_ptr.cast::<String>());
        (*async_blk).result_ptr = ptr::null_mut();
        *b
    } else {
        resolve_msa_token()
    };
    copy_cstr_out(buf, buf_size, &tok, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XUserFindUserById(
    _user_id: u64,
    out_user: *mut KraitUserHandle,
) -> i32 {
    if out_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_user = make_default_user().cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserFindUserByLocalId(
    _local_id: u64,
    out_user: *mut KraitUserHandle,
) -> i32 {
    if out_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_user = make_default_user().cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetDefaultAudioEndpointUtf16(
    _role: u32,
    _usage: u32,
    buf_chars: usize,
    endpoint: *mut u16,
    out_used: *mut usize,
) -> i32 {
    copy_wstr_out(endpoint, buf_chars, "KraitDefaultAudio", out_used)
}

fn load_gamerpic_bytes() -> Vec<u8> {
    const MAX_GAMERPIC_BYTES: usize = 2 * 1024 * 1024;
    if let Ok(path) = std::env::var("KRAIT_GAMERPIC_FILE") {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            if let Ok(bytes) = std::fs::read(trimmed) {
                if !bytes.is_empty() && bytes.len() <= MAX_GAMERPIC_BYTES {
                    return bytes;
                }
            }
        }
    }
    MINI_PNG.to_vec()
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetGamerPictureAsync(
    user: KraitUserHandle,
    _picture_size: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if user.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetGamerPictureResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = load_gamerpic_bytes().len();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetGamerPictureResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let data = load_gamerpic_bytes();
    if !out_used.is_null() {
        *out_used = data.len();
    }
    if buf.is_null() || buf_size < data.len() {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::copy_nonoverlapping(data.as_ptr(), buf, data.len());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetMaxUsers(out_max: *mut u32) -> i32 {
    if out_max.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_max = 16;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetSignOutDeferral(out_handle: *mut *mut c_void) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_handle = 0x5349_474E_usize as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserIsStoreUser(user: KraitUserHandle) -> u8 {
    u8::from(!user.is_null())
}

#[no_mangle]
pub unsafe extern "win64" fn XUserRegisterForDefaultAudioEndpointUtf16Changed(
    _queue: *mut c_void,
    _context: *mut c_void,
    _callback: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserRegisterForDeviceAssociationChanged(
    _queue: *mut c_void,
    _context: *mut c_void,
    _callback: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserResolveIssueWithUiAsync(
    _user: KraitUserHandle,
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
pub unsafe extern "win64" fn XUserResolveIssueWithUiResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserResolveIssueWithUiUtf16Async(
    _user: KraitUserHandle,
    _url: *const u16,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserResolveIssueWithUiUtf16Result(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserResolvePrivilegeWithUiAsync(
    _user: KraitUserHandle,
    _options: u32,
    _privilege: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserResolvePrivilegeWithUiResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserUnregisterForDefaultAudioEndpointUtf16Changed(
    token: u64,
    _wait: u8,
) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XUserUnregisterForDeviceAssociationChanged(
    token: u64,
    _wait: u8,
) -> u8 {
    u8::from(token != 0)
}
