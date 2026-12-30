// SPDX-License-Identifier: GPL-3.0-only

use crate::{copy_cstr_to_buf, E_INVALIDARG, E_POINTER, S_OK};
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub type XGamePlatformCallback = unsafe extern "win64" fn(context: *mut c_void);

struct PlatformState {
    suspend_handlers: HashMap<u64, (usize, usize)>,
    constrained_handlers: HashMap<u64, (usize, usize)>,
}

fn state() -> &'static Mutex<PlatformState> {
    static STATE: OnceLock<Mutex<PlatformState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(PlatformState {
            suspend_handlers: HashMap::new(),
            constrained_handlers: HashMap::new(),
        })
    })
}

static PLATFORM_INIT: AtomicBool = AtomicBool::new(false);
static NEXT_HANDLER: AtomicU64 = AtomicU64::new(1);

// XStore.dll standalone wrappers delegating directly to krait-xgameruntime
// without re-exporting duplicate #[no_mangle] symbol names into Linux test binaries.
pub unsafe fn xstore_dll_create_context(user: *mut c_void, out_ctx: *mut *mut c_void) -> i32 {
    krait_xgameruntime::XStoreCreateContext(user, out_ctx)
}

pub unsafe fn xstore_dll_close_context(ctx: *mut c_void) {
    krait_xgameruntime::XStoreCloseContext(ctx);
}

pub unsafe fn xstore_dll_query_game_license_async(
    ctx: *mut c_void,
    async_block: *mut krait_xgameruntime::KraitAsyncBlock,
) -> i32 {
    krait_xgameruntime::XStoreQueryGameLicenseAsync(ctx, async_block)
}

pub unsafe fn xstore_dll_query_game_license_result(
    async_block: *mut krait_xgameruntime::KraitAsyncBlock,
    out_license: *mut krait_xgameruntime::KraitStoreLicense,
) -> i32 {
    krait_xgameruntime::XStoreQueryGameLicenseResult(async_block, out_license)
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformInitialize() -> i32 {
    PLATFORM_INIT.store(true, Ordering::Release);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformUninitialize() -> i32 {
    PLATFORM_INIT.store(false, Ordering::Release);
    let mut st = state().lock().unwrap();
    st.suspend_handlers.clear();
    st.constrained_handlers.clear();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformGetDeviceType(out_type: *mut u32) -> i32 {
    if out_type.is_null() {
        return E_POINTER;
    }
    *out_type = krait_abi::KRAIT_CONSOLE_DEVICE_SERIES_X;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformGetDeviceId(out_buf: *mut c_char, buf_size: u32) -> i32 {
    copy_cstr_to_buf("KRAIT-DEVICE-0001", out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformGetSandboxId(out_buf: *mut c_char, buf_size: u32) -> i32 {
    copy_cstr_to_buf("RETAIL", out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformGetTitleId(out_title_id: *mut u32) -> i32 {
    if out_title_id.is_null() {
        return E_POINTER;
    }
    let tid = std::env::var("KRAIT_TITLE_ID")
        .ok()
        .and_then(|s| {
            let t = s.trim();
            if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                u32::from_str_radix(hex, 16).ok()
            } else {
                t.parse::<u32>()
                    .ok()
                    .or_else(|| u32::from_str_radix(t, 16).ok())
            }
        })
        .unwrap_or(0);
    *out_title_id = tid;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformGetSystemVersion(
    out_major: *mut u16,
    out_minor: *mut u16,
    out_build: *mut u16,
    out_revision: *mut u16,
) -> i32 {
    if out_major.is_null() || out_minor.is_null() || out_build.is_null() || out_revision.is_null() {
        return E_POINTER;
    }
    *out_major = 10;
    *out_minor = 0;
    *out_build = 26100;
    *out_revision = 0;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformIsGamingServicesAvailable() -> u8 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformGetPowerState(out_state: *mut u32) -> i32 {
    if out_state.is_null() {
        return E_POINTER;
    }
    *out_state = 1; // Running / active
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformRegisterSuspendHandler(
    context: *mut c_void,
    callback: Option<XGamePlatformCallback>,
    out_token: *mut u64,
) -> i32 {
    let (Some(cb), false) = (callback, out_token.is_null()) else {
        return E_INVALIDARG;
    };
    let tok = NEXT_HANDLER.fetch_add(1, Ordering::Relaxed);
    state()
        .lock()
        .unwrap()
        .suspend_handlers
        .insert(tok, (context as usize, cb as usize));
    *out_token = tok;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformUnregisterSuspendHandler(token: u64) -> i32 {
    if state()
        .lock()
        .unwrap()
        .suspend_handlers
        .remove(&token)
        .is_some()
    {
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformRegisterConstrainedHandler(
    context: *mut c_void,
    callback: Option<XGamePlatformCallback>,
    out_token: *mut u64,
) -> i32 {
    let (Some(cb), false) = (callback, out_token.is_null()) else {
        return E_INVALIDARG;
    };
    let tok = NEXT_HANDLER.fetch_add(1, Ordering::Relaxed);
    state()
        .lock()
        .unwrap()
        .constrained_handlers
        .insert(tok, (context as usize, cb as usize));
    *out_token = tok;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XGamePlatformUnregisterConstrainedHandler(token: u64) -> i32 {
    if state()
        .lock()
        .unwrap()
        .constrained_handlers
        .remove(&token)
        .is_some()
    {
        S_OK
    } else {
        E_INVALIDARG
    }
}
