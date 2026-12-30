// SPDX-License-Identifier: GPL-3.0-only

use crate::{E_INVALIDARG, S_OK};
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::sync::{Arc, Mutex, OnceLock};

pub type HCMockMatchedCallback = extern "win64" fn(
    mock_call: *mut c_void,
    method: *const c_char,
    uri: *const c_char,
    request_body: *const u8,
    request_body_size: u32,
    context: *mut c_void,
);

#[derive(Default)]
pub struct HcMockCallObj {
    pub status_code: u32,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub network_error_code: i32,
    pub platform_network_error_code: u32,
    pub matched_cb: Option<HCMockMatchedCallback>,
    pub matched_ctx: usize,
}

pub struct HcMockHandle {
    pub inner: Arc<Mutex<HcMockCallObj>>,
}

struct RegisteredMock {
    method: Option<String>,
    uri: String,
    req_body: Vec<u8>,
    mock: Arc<Mutex<HcMockCallObj>>,
}

fn mock_registry() -> &'static Mutex<Vec<RegisteredMock>> {
    static REG: OnceLock<Mutex<Vec<RegisteredMock>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(Vec::new()))
}

pub struct MatchedMockResponse {
    pub status_code: u32,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub network_error_code: i32,
    pub platform_network_error_code: u32,
}

pub fn try_match_mock(method: &str, uri: &str, req_body: &[u8]) -> Option<MatchedMockResponse> {
    let mock_arc = {
        let reg = mock_registry().lock().unwrap();
        reg.iter()
            .find(|m| {
                let method_ok = m
                    .method
                    .as_deref()
                    .is_none_or(|em| em.eq_ignore_ascii_case(method));
                let uri_ok = uri == m.uri || uri.contains(&m.uri);
                let body_ok = m.req_body.is_empty() || m.req_body == req_body;
                method_ok && uri_ok && body_ok
            })
            .map(|m| Arc::clone(&m.mock))
    }?;

    let (cb, ctx) = {
        let m = mock_arc.lock().unwrap();
        (m.matched_cb, m.matched_ctx)
    };
    if let Some(f) = cb {
        let c_method = CString::new(method).unwrap_or_default();
        let c_uri = CString::new(uri).unwrap_or_default();
        let mut tmp_handle = HcMockHandle {
            inner: Arc::clone(&mock_arc),
        };
        let body_ptr = if req_body.is_empty() {
            ptr::null()
        } else {
            req_body.as_ptr()
        };
        f(
            (&mut tmp_handle as *mut HcMockHandle).cast(),
            c_method.as_ptr(),
            c_uri.as_ptr(),
            body_ptr,
            req_body.len() as u32,
            ctx as *mut c_void,
        );
    }
    let m = mock_arc.lock().unwrap();
    Some(MatchedMockResponse {
        status_code: m.status_code,
        headers: m.headers.clone(),
        body: m.body.clone(),
        network_error_code: m.network_error_code,
        platform_network_error_code: m.platform_network_error_code,
    })
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockCallCreate(call: *mut *mut c_void) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let handle = Box::new(HcMockHandle {
        inner: Arc::new(Mutex::new(HcMockCallObj {
            status_code: 200,
            ..Default::default()
        })),
    });
    *call = Box::into_raw(handle).cast();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockCallDuplicateHandle(call: *mut c_void) -> *mut c_void {
    if call.is_null() {
        return ptr::null_mut();
    }
    let src = &*call.cast::<HcMockHandle>();
    Box::into_raw(Box::new(HcMockHandle {
        inner: Arc::clone(&src.inner),
    }))
    .cast()
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockCallCloseHandle(call: *mut c_void) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    drop(Box::from_raw(call.cast::<HcMockHandle>()));
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockAddMock(
    call: *mut c_void,
    method: *const c_char,
    uri: *const c_char,
    request_body: *const u8,
    request_body_size: u32,
) -> i32 {
    if call.is_null() || uri.is_null() {
        return E_INVALIDARG;
    }
    let handle = &*call.cast::<HcMockHandle>();
    let method_opt = if method.is_null() {
        None
    } else {
        let s = CStr::from_ptr(method).to_string_lossy().into_owned();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    };
    let uri_str = CStr::from_ptr(uri).to_string_lossy().into_owned();
    let req_body = if !request_body.is_null() && request_body_size > 0 {
        core::slice::from_raw_parts(request_body, request_body_size as usize).to_vec()
    } else {
        Vec::new()
    };
    let mut reg = mock_registry().lock().unwrap();
    reg.push(RegisteredMock {
        method: method_opt,
        uri: uri_str,
        req_body,
        mock: Arc::clone(&handle.inner),
    });
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockRemoveMock(call: *mut c_void) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let handle = &*call.cast::<HcMockHandle>();
    let mut reg = mock_registry().lock().unwrap();
    reg.retain(|m| !Arc::ptr_eq(&m.mock, &handle.inner));
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockClearMocks() -> i32 {
    mock_registry().lock().unwrap().clear();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockSetMockMatchedCallback(
    call: *mut c_void,
    callback: Option<HCMockMatchedCallback>,
    context: *mut c_void,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let handle = &*call.cast::<HcMockHandle>();
    let mut obj = handle.inner.lock().unwrap();
    obj.matched_cb = callback;
    obj.matched_ctx = context as usize;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockResponseSetStatusCode(
    call: *mut c_void,
    status_code: u32,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let handle = &*call.cast::<HcMockHandle>();
    handle.inner.lock().unwrap().status_code = status_code;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockResponseSetHeader(
    call: *mut c_void,
    header_name: *const c_char,
    header_value: *const c_char,
) -> i32 {
    if call.is_null() || header_name.is_null() || header_value.is_null() {
        return E_INVALIDARG;
    }
    let handle = &*call.cast::<HcMockHandle>();
    let name = CStr::from_ptr(header_name).to_string_lossy().into_owned();
    let val = CStr::from_ptr(header_value).to_string_lossy().into_owned();
    let mut obj = handle.inner.lock().unwrap();
    if let Some(entry) = obj
        .headers
        .iter_mut()
        .find(|(k, _)| k.eq_ignore_ascii_case(&name))
    {
        entry.1 = val;
    } else {
        obj.headers.push((name, val));
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockResponseSetResponseBodyBytes(
    call: *mut c_void,
    body_bytes: *const u8,
    body_size: u32,
) -> i32 {
    if call.is_null() || (body_size > 0 && body_bytes.is_null()) {
        return E_INVALIDARG;
    }
    let handle = &*call.cast::<HcMockHandle>();
    let bytes = if body_size > 0 {
        core::slice::from_raw_parts(body_bytes, body_size as usize).to_vec()
    } else {
        Vec::new()
    };
    handle.inner.lock().unwrap().body = bytes;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockResponseSetNetworkErrorCode(
    call: *mut c_void,
    network_error_code: i32,
    platform_network_error_code: u32,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let handle = &*call.cast::<HcMockHandle>();
    let mut obj = handle.inner.lock().unwrap();
    obj.network_error_code = network_error_code;
    obj.platform_network_error_code = platform_network_error_code;
    S_OK
}
