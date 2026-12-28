// SPDX-License-Identifier: GPL-3.0-only

use crate::{E_POINTER, S_OK};
use std::ffi::{c_char, c_void};

pub type TcuiCompletionCallback = unsafe extern "win64" fn(result: i32, context: *mut c_void);

unsafe fn finish_ui(cb: Option<TcuiCompletionCallback>, ctx: *mut c_void) -> i32 {
    if let Some(f) = cb {
        f(S_OK, ctx);
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn ShowGameInviteUI(
    _scid: *const u16,
    _session_template: *const u16,
    _session_name: *const u16,
    _custom_text: *const u16,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowProfileCardUI(
    _target_xuid: *const u16,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowChangeFriendRelationshipUI(
    _target_xuid: *const u16,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowTitleAchievementsUI(
    _title_id: u32,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowPlayerPickerUI(
    _prompt_text: *const u16,
    _xuids: *const *const u16,
    _xuid_count: u32,
    _min_count: u32,
    _max_count: u32,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowGamerCardUI(
    _target_xuid: u64,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowMessageDialogUI(
    _title: *const u16,
    _content: *const u16,
    _btn1: *const u16,
    _btn2: *const u16,
    _btn3: *const u16,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowStoreProductUI(
    _product_id: *const c_char,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowAccountPickerUI(
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn CheckGamingPrivilegeWithUI(
    _privilege_id: u32,
    _scope: *const u16,
    _policy: *const u16,
    _friendly_msg: *const u16,
    out_has_privilege: *mut u8,
) -> i32 {
    if out_has_privilege.is_null() {
        return E_POINTER;
    }
    *out_has_privilege = 1;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn CheckGamingPrivilegeSilently(
    _privilege_id: u32,
    _scope: *const u16,
    _policy: *const u16,
    out_has_privilege: *mut u8,
) -> i32 {
    if out_has_privilege.is_null() {
        return E_POINTER;
    }
    *out_has_privilege = 1;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn ShowGameInviteUIForUser(
    _user: *mut c_void,
    _scid: *const u16,
    _session_template: *const u16,
    _session_name: *const u16,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowProfileCardUIForUser(
    _user: *mut c_void,
    _target_xuid: *const u16,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowTitleAchievementsUIForUser(
    _user: *mut c_void,
    _title_id: u32,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowPlayerPickerUIForUser(
    _user: *mut c_void,
    _prompt_text: *const u16,
    _min_count: u32,
    _max_count: u32,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowCustomizeUserProfileUI(
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowFindFriendsUI(
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowGameInfoUI(
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowUserSettingsUI(
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn ShowVirtualKeyboardUI(
    _title: *const u16,
    _description: *const u16,
    _default_text: *const u16,
    cb: Option<TcuiCompletionCallback>,
    ctx: *mut c_void,
) -> i32 {
    finish_ui(cb, ctx)
}
