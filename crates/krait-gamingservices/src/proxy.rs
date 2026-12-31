// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    copy_cstr_to_buf, create_inspectable, cstr_to_string, lock_or_recover, E_INVALIDARG, E_POINTER,
    IID_IGAMING_SERVICES_PROXY, S_OK,
};
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub type GSProxyPackageChangeCallback =
    unsafe extern "win64" fn(context: *mut c_void, package_id: *const c_char, event_kind: u32);

struct ProxyState {
    callbacks: HashMap<u64, (usize, usize)>,
    sockets: HashMap<u64, bool>,
}

fn state() -> &'static Mutex<ProxyState> {
    static STATE: OnceLock<Mutex<ProxyState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(ProxyState {
            callbacks: HashMap::new(),
            sockets: HashMap::new(),
        })
    })
}

static GS_PROXY_INIT: AtomicBool = AtomicBool::new(false);
static GS_SVC_INIT: AtomicBool = AtomicBool::new(false);
static GS_NET_INIT: AtomicBool = AtomicBool::new(false);
static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);
static NEXT_SOCKET: AtomicU64 = AtomicU64::new(0x100);

#[no_mangle]
pub unsafe extern "win64" fn GetGamingServicesProxy(out_proxy: *mut *mut c_void) -> i32 {
    if out_proxy.is_null() {
        return E_POINTER;
    }
    *out_proxy = create_inspectable(IID_IGAMING_SERVICES_PROXY, 0).cast();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GSProxyInitialize() -> i32 {
    GS_PROXY_INIT.store(true, Ordering::Release);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GSProxyUninitialize() -> i32 {
    GS_PROXY_INIT.store(false, Ordering::Release);
    lock_or_recover(state()).callbacks.clear();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GSProxyCheckLicense(
    _store_id: *const c_char,
    out_is_licensed: *mut u8,
) -> i32 {
    if out_is_licensed.is_null() {
        return E_POINTER;
    }
    *out_is_licensed = 1;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GSProxyQueryEntitlement(
    entitlement_id: *const c_char,
    out_owned: *mut u8,
) -> i32 {
    if out_owned.is_null() {
        return E_POINTER;
    }
    let _ = cstr_to_string(entitlement_id);
    *out_owned = 1;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GSProxyGetInstallationState(
    _package_id: *const c_char,
    out_state: *mut u32,
) -> i32 {
    if out_state.is_null() {
        return E_POINTER;
    }
    *out_state = 2; // Installed
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GSProxyGetUserToken(out_buf: *mut c_char, buf_size: u32) -> i32 {
    copy_cstr_to_buf("krait-offline-gs-token", out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn GSProxyRegisterPackageChangeCallback(
    context: *mut c_void,
    callback: Option<GSProxyPackageChangeCallback>,
    out_token: *mut u64,
) -> i32 {
    let (Some(cb), false) = (callback, out_token.is_null()) else {
        return E_INVALIDARG;
    };
    let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
    lock_or_recover(state())
        .callbacks
        .insert(token, (context as usize, cb as usize));
    *out_token = token;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GSProxyUnregisterPackageChangeCallback(token: u64) -> i32 {
    let removed = lock_or_recover(state()).callbacks.remove(&token).is_some();
    if removed {
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesInitialize() -> i32 {
    GS_SVC_INIT.store(true, Ordering::Release);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesUninitialize() -> i32 {
    GS_SVC_INIT.store(false, Ordering::Release);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesGetVersion(
    out_major: *mut u32,
    out_minor: *mut u32,
    out_build: *mut u32,
) -> i32 {
    if out_major.is_null() || out_minor.is_null() || out_build.is_null() {
        return E_POINTER;
    }
    *out_major = 25;
    *out_minor = 1;
    *out_build = 0;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesGetServiceStatus(out_status: *mut u32) -> i32 {
    if out_status.is_null() {
        return E_POINTER;
    }
    *out_status = 4; // SERVICE_RUNNING
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesIsRunning() -> u8 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesGetSandboxId(
    out_buf: *mut c_char,
    buf_size: u32,
) -> i32 {
    copy_cstr_to_buf("RETAIL", out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesGetDeviceId(out_buf: *mut c_char, buf_size: u32) -> i32 {
    copy_cstr_to_buf("KRAIT-DEVICE-0001", out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesNetInitialize() -> i32 {
    GS_NET_INIT.store(true, Ordering::Release);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesNetUninitialize() -> i32 {
    GS_NET_INIT.store(false, Ordering::Release);
    lock_or_recover(state()).sockets.clear();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesNetGetConnectionState(out_state: *mut u32) -> i32 {
    if out_state.is_null() {
        return E_POINTER;
    }
    *out_state = 1; // Local / offline ready
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesNetCreateSocket(out_socket: *mut u64) -> i32 {
    if out_socket.is_null() {
        return E_POINTER;
    }
    let id = NEXT_SOCKET.fetch_add(1, Ordering::Relaxed);
    lock_or_recover(state()).sockets.insert(id, true);
    *out_socket = id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GamingServicesNetCloseSocket(socket: u64) -> i32 {
    if lock_or_recover(state()).sockets.remove(&socket).is_some() {
        S_OK
    } else {
        E_INVALIDARG
    }
}
