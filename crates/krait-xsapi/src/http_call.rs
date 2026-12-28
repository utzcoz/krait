// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{cstr_to_string, XblContextHandle};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use krait_libhttpclient::http_call::{
    HCHttpCallCloseHandle, HCHttpCallCreate, HCHttpCallDuplicateHandle, HCHttpCallGetRequestUrl,
    HCHttpCallPerformAsync, HCHttpCallRequestSetHeader, HCHttpCallRequestSetRequestBodyBytes,
    HCHttpCallRequestSetRequestBodyString, HCHttpCallRequestSetRetryAllowed,
    HCHttpCallRequestSetRetryCacheId, HCHttpCallRequestSetTimeout, HCHttpCallRequestSetUrl,
    HCHttpCallResponseGetHeader, HCHttpCallResponseGetHeaderAtIndex,
    HCHttpCallResponseGetNetworkErrorCode, HCHttpCallResponseGetNumHeaders,
    HCHttpCallResponseGetPlatformNetworkErrorMessage, HCHttpCallResponseGetResponseBodyBytes,
    HCHttpCallResponseGetResponseBodyBytesSize, HCHttpCallResponseGetResponseString,
    HCHttpCallResponseGetStatusCode, HCHttpCallSetTracing,
};
use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void};

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallCreate(
    context: XblContextHandle,
    method: *const c_char,
    url: *const c_char,
    out_call: *mut *mut c_void,
) -> i32 {
    if context.is_null() || out_call.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let hr = HCHttpCallCreate(out_call);
    if hr == KRAIT_STATUS_SUCCESS && !(*out_call).is_null() && !method.is_null() && !url.is_null() {
        let _ = HCHttpCallRequestSetUrl(*out_call, method, url);
    }
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallDuplicateHandle(call: *mut c_void) -> *mut c_void {
    HCHttpCallDuplicateHandle(call)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallCloseHandle(call: *mut c_void) {
    let _ = HCHttpCallCloseHandle(call);
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallGetRequestUrl(
    call: *mut c_void,
    out_url: *mut *const c_char,
) -> i32 {
    HCHttpCallGetRequestUrl(call, out_url)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallSetTracing(call: *mut c_void, enable_tracing: u8) -> i32 {
    HCHttpCallSetTracing(call, enable_tracing != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallRequestSetHeader(
    call: *mut c_void,
    header_name: *const c_char,
    header_value: *const c_char,
    allow_tracing: u8,
) -> i32 {
    HCHttpCallRequestSetHeader(call, header_name, header_value, allow_tracing != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallRequestSetRequestBodyBytes(
    call: *mut c_void,
    bytes: *const u8,
    size: u32,
) -> i32 {
    HCHttpCallRequestSetRequestBodyBytes(call, bytes, size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallRequestSetRequestBodyString(
    call: *mut c_void,
    body: *const c_char,
) -> i32 {
    HCHttpCallRequestSetRequestBodyString(call, body)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallRequestSetRetryAllowed(
    call: *mut c_void,
    retry_allowed: u8,
) -> i32 {
    HCHttpCallRequestSetRetryAllowed(call, retry_allowed != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallRequestSetRetryCacheId(
    call: *mut c_void,
    cache_id: u32,
) -> i32 {
    HCHttpCallRequestSetRetryCacheId(call, cache_id)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallRequestSetLongHttpCall(
    call: *mut c_void,
    long_http_call: u8,
) -> i32 {
    let timeout = if long_http_call != 0 { 300 } else { 30 };
    HCHttpCallRequestSetTimeout(call, timeout)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallPerformAsync(
    call: *mut c_void,
    _call_type: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if call.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let _ = cstr_to_string(std::ptr::null());
    HCHttpCallPerformAsync(call, async_blk.cast())
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallGetStatusCode(
    call: *mut c_void,
    out_code: *mut u32,
) -> i32 {
    HCHttpCallResponseGetStatusCode(call, out_code)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallGetNetworkErrorCode(
    call: *mut c_void,
    out_net_err: *mut i32,
    out_plat_err: *mut u32,
) -> i32 {
    HCHttpCallResponseGetNetworkErrorCode(call, out_net_err, out_plat_err)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallGetPlatformNetworkErrorMessage(
    call: *mut c_void,
    out_msg: *mut *const c_char,
) -> i32 {
    HCHttpCallResponseGetPlatformNetworkErrorMessage(call, out_msg)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallGetNumHeaders(call: *mut c_void, out_num: *mut u32) -> i32 {
    HCHttpCallResponseGetNumHeaders(call, out_num)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallGetHeader(
    call: *mut c_void,
    header_name: *const c_char,
    out_value: *mut *const c_char,
) -> i32 {
    HCHttpCallResponseGetHeader(call, header_name, out_value)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallGetHeaderAtIndex(
    call: *mut c_void,
    header_index: u32,
    out_name: *mut *const c_char,
    out_value: *mut *const c_char,
) -> i32 {
    HCHttpCallResponseGetHeaderAtIndex(call, header_index, out_name, out_value)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallGetResponseBodyBytesSize(
    call: *mut c_void,
    out_size: *mut usize,
) -> i32 {
    HCHttpCallResponseGetResponseBodyBytesSize(call, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallGetResponseBodyBytes(
    call: *mut c_void,
    buffer_size: usize,
    buffer: *mut u8,
    out_used: *mut usize,
) -> i32 {
    HCHttpCallResponseGetResponseBodyBytes(call, buffer_size, buffer, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XblHttpCallGetResponseString(
    call: *mut c_void,
    out_str: *mut *const c_char,
) -> i32 {
    HCHttpCallResponseGetResponseString(call, out_str)
}
