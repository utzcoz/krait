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
        let reg = mock_registry().lock().unwrap_or_else(|e| e.into_inner());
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
        let m = mock_arc.lock().unwrap_or_else(|e| e.into_inner());
        (m.matched_cb, m.matched_ctx)
    };
    if let Some(f) = cb {
        let c_method = CString::new(method).unwrap_or_default();
        let c_uri = CString::new(uri).unwrap_or_default();
        let body_ptr = if req_body.is_empty() {
            ptr::null()
        } else {
            req_body.as_ptr()
        };
        f(
            Arc::as_ptr(&mock_arc).cast_mut().cast::<c_void>(),
            c_method.as_ptr(),
            c_uri.as_ptr(),
            body_ptr,
            req_body.len() as u32,
            ctx as *mut c_void,
        );
    }
    let m = mock_arc.lock().unwrap_or_else(|e| e.into_inner());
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
    let arc = Arc::new(Mutex::new(HcMockCallObj {
        status_code: 200,
        ..Default::default()
    }));
    *call = Arc::into_raw(arc).cast_mut().cast::<c_void>();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockCallDuplicateHandle(call: *mut c_void) -> *mut c_void {
    if call.is_null() {
        return ptr::null_mut();
    }
    Arc::increment_strong_count(call.cast::<Mutex<HcMockCallObj>>());
    call
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockCallCloseHandle(call: *mut c_void) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    Arc::decrement_strong_count(call.cast::<Mutex<HcMockCallObj>>());
    S_OK
}

unsafe fn clone_mock_arc(call: *mut c_void) -> Arc<Mutex<HcMockCallObj>> {
    let p = call.cast::<Mutex<HcMockCallObj>>();
    Arc::increment_strong_count(p);
    Arc::from_raw(p)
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
    let mock_arc = clone_mock_arc(call);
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
        let sz = request_body_size as usize;
        if sz > isize::MAX as usize {
            return E_INVALIDARG;
        }
        core::slice::from_raw_parts(request_body, sz).to_vec()
    } else {
        Vec::new()
    };
    let mut reg = mock_registry().lock().unwrap_or_else(|e| e.into_inner());
    reg.push(RegisteredMock {
        method: method_opt,
        uri: uri_str,
        req_body,
        mock: mock_arc,
    });
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockRemoveMock(call: *mut c_void) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let ptr = call.cast::<Mutex<HcMockCallObj>>();
    let mut reg = mock_registry().lock().unwrap_or_else(|e| e.into_inner());
    reg.retain(|m| !std::ptr::eq(Arc::as_ptr(&m.mock), ptr));
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCMockClearMocks() -> i32 {
    mock_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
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
    let mut obj = (*call.cast::<Mutex<HcMockCallObj>>())
        .lock()
        .unwrap_or_else(|e| e.into_inner());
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
    (*call.cast::<Mutex<HcMockCallObj>>())
        .lock()
        .unwrap()
        .status_code = status_code;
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
    let name = CStr::from_ptr(header_name).to_string_lossy().into_owned();
    let val = CStr::from_ptr(header_value).to_string_lossy().into_owned();
    let mut obj = (*call.cast::<Mutex<HcMockCallObj>>())
        .lock()
        .unwrap_or_else(|e| e.into_inner());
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
    let sz = body_size as usize;
    if sz > isize::MAX as usize {
        return E_INVALIDARG;
    }
    let bytes = if sz > 0 {
        core::slice::from_raw_parts(body_bytes, sz).to_vec()
    } else {
        Vec::new()
    };
    (*call.cast::<Mutex<HcMockCallObj>>())
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .body = bytes;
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
    let mut obj = (*call.cast::<Mutex<HcMockCallObj>>())
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    obj.network_error_code = network_error_code;
    obj.platform_network_error_code = platform_network_error_code;
    S_OK
}
