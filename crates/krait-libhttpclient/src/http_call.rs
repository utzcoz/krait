// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    complete_async_block, custom_perform_function, invoke_call_routed_handlers, is_suspended,
    mock::try_match_mock, trace::emit_trace, E_FAIL, E_INVALIDARG, S_OK,
};
use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub type HCHttpCallRequestBodyReadFunction = extern "win64" fn(
    call_handle: *mut c_void,
    offset: usize,
    bytes_available: usize,
    context: *mut c_void,
    destination: *mut u8,
    bytes_written: *mut usize,
) -> i32;

pub type HCHttpCallResponseBodyWriteFunction = extern "win64" fn(
    call_handle: *mut c_void,
    source: *const u8,
    bytes_available: usize,
    context: *mut c_void,
) -> i32;

static NEXT_CALL_ID: AtomicU64 = AtomicU64::new(1);

pub struct HcHttpCallObj {
    pub id: u64,
    pub context: usize,
    pub enable_tracing: bool,
    pub method: Box<CString>,
    pub url: Box<CString>,
    pub req_headers: Vec<(Box<CString>, Box<CString>)>,
    pub req_body: Box<[u8]>,
    pub req_body_cstr: Box<CString>,
    pub req_read_fn: Option<HCHttpCallRequestBodyReadFunction>,
    pub req_read_ctx: usize,
    pub req_body_size: u64,
    pub gzip_enabled: bool,
    pub retry_allowed: bool,
    pub retry_cache_id: u32,
    pub retry_delay_secs: u32,
    pub timeout_secs: u32,
    pub timeout_window_secs: u32,
    pub ssl_validation: bool,
    pub status_code: u32,
    pub network_error_code: i32,
    pub platform_network_error_code: u32,
    pub platform_error_msg: Box<CString>,
    pub resp_headers: Vec<(Box<CString>, Box<CString>)>,
    pub resp_body: Vec<u8>,
    pub resp_body_cstr: Box<CString>,
    pub resp_write_fn: Option<HCHttpCallResponseBodyWriteFunction>,
    pub resp_write_ctx: usize,
    pub resp_gzip_compressed: bool,
    retired_cstrings: Vec<CString>,
    retired_bytes: Vec<Box<[u8]>>,
}

impl Default for HcHttpCallObj {
    fn default() -> Self {
        Self {
            id: NEXT_CALL_ID.fetch_add(1, Ordering::Relaxed),
            context: 0,
            enable_tracing: true,
            method: Box::new(CString::new("GET").unwrap()),
            url: Box::new(CString::default()),
            req_headers: Vec::new(),
            req_body: Box::new([]),
            req_body_cstr: Box::new(CString::default()),
            req_read_fn: None,
            req_read_ctx: 0,
            req_body_size: 0,
            gzip_enabled: true,
            retry_allowed: true,
            retry_cache_id: 0,
            retry_delay_secs: 2,
            timeout_secs: 30,
            timeout_window_secs: 20,
            ssl_validation: true,
            status_code: 0,
            network_error_code: S_OK,
            platform_network_error_code: 0,
            platform_error_msg: Box::new(CString::default()),
            resp_headers: Vec::new(),
            resp_body: Vec::new(),
            resp_body_cstr: Box::new(CString::default()),
            resp_write_fn: None,
            resp_write_ctx: 0,
            resp_gzip_compressed: false,
            retired_cstrings: Vec::new(),
            retired_bytes: Vec::new(),
        }
    }
}

impl HcHttpCallObj {
    fn replace_cstr(slot: &mut Box<CString>, retired: &mut Vec<CString>, next: Box<CString>) {
        let old = std::mem::replace(slot, next);
        retired.push(*old);
    }

    fn set_platform_error_msg(&mut self, next: Box<CString>) {
        Self::replace_cstr(
            &mut self.platform_error_msg,
            &mut self.retired_cstrings,
            next,
        );
    }

    fn set_resp_body_cstr(&mut self, next: Box<CString>) {
        Self::replace_cstr(&mut self.resp_body_cstr, &mut self.retired_cstrings, next);
    }

    fn set_req_body_cstr(&mut self, next: Box<CString>) {
        Self::replace_cstr(&mut self.req_body_cstr, &mut self.retired_cstrings, next);
    }

    fn set_method_url(&mut self, method: Box<CString>, url: Box<CString>) {
        Self::replace_cstr(&mut self.method, &mut self.retired_cstrings, method);
        Self::replace_cstr(&mut self.url, &mut self.retired_cstrings, url);
    }

    fn set_resp_header(&mut self, name: &[u8], value: &[u8]) {
        set_header_pair(
            &mut self.resp_headers,
            &mut self.retired_cstrings,
            name,
            value,
        );
    }

    fn set_req_body(&mut self, next: Box<[u8]>) {
        let old = std::mem::replace(&mut self.req_body, next);
        if !old.is_empty() {
            self.retired_bytes.push(old);
        }
    }

    fn clear_resp_headers(&mut self) {
        for (k, v) in self.resp_headers.drain(..) {
            self.retired_cstrings.push(*k);
            self.retired_cstrings.push(*v);
        }
    }
}

pub struct HcHttpCallHandle {
    pub inner: Arc<Mutex<HcHttpCallObj>>,
}

struct CurlWriteCtx {
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

extern "win64" fn curl_header_cb(
    data: *const c_char,
    size: u64,
    nmemb: u64,
    userdata: *mut c_void,
) -> u64 {
    let Some(total) = size
        .checked_mul(nmemb)
        .and_then(|v| usize::try_from(v).ok())
    else {
        return 0;
    };
    if total == 0 || data.is_null() || userdata.is_null() {
        return 0;
    }
    unsafe {
        let ctx = &mut *userdata.cast::<CurlWriteCtx>();
        let bytes = core::slice::from_raw_parts(data.cast::<u8>(), total);
        let line = String::from_utf8_lossy(bytes);
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("HTTP/") {
            ctx.headers.clear();
            return total as u64;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            ctx.headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    total as u64
}

extern "win64" fn curl_body_cb(
    data: *const c_char,
    size: u64,
    nmemb: u64,
    userdata: *mut c_void,
) -> u64 {
    let Some(total) = size
        .checked_mul(nmemb)
        .and_then(|v| usize::try_from(v).ok())
    else {
        return 0;
    };
    if total == 0 || data.is_null() || userdata.is_null() {
        return 0;
    }
    unsafe {
        let ctx = &mut *userdata.cast::<CurlWriteCtx>();
        ctx.body
            .extend_from_slice(core::slice::from_raw_parts(data.cast::<u8>(), total));
    }
    total as u64
}

fn cstring_lossy(bytes: &[u8]) -> Box<CString> {
    let nul_pos = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    Box::new(CString::new(&bytes[..nul_pos]).unwrap_or_default())
}

fn set_header_pair(
    list: &mut Vec<(Box<CString>, Box<CString>)>,
    retired: &mut Vec<CString>,
    name: &[u8],
    value: &[u8],
) {
    let name_str = String::from_utf8_lossy(name).into_owned();
    let val_c = cstring_lossy(value);
    if let Some((_, existing)) = list
        .iter_mut()
        .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(&name_str))
    {
        let old = std::mem::replace(existing, val_c);
        retired.push(*old);
    } else {
        list.push((cstring_lossy(name), val_c));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallCreate(call: *mut *mut c_void) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    *call = Box::into_raw(Box::new(HcHttpCallHandle {
        inner: Arc::new(Mutex::new(HcHttpCallObj::default())),
    }))
    .cast();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallDuplicateHandle(call: *mut c_void) -> *mut c_void {
    if call.is_null() {
        return ptr::null_mut();
    }
    let h = &*call.cast::<HcHttpCallHandle>();
    Box::into_raw(Box::new(HcHttpCallHandle {
        inner: Arc::clone(&h.inner),
    }))
    .cast()
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallCloseHandle(call: *mut c_void) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    drop(Box::from_raw(call.cast::<HcHttpCallHandle>()));
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallGetId(call: *mut c_void) -> u64 {
    if call.is_null() {
        return 0;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .id
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallGetContext(
    call: *mut c_void,
    context: *mut *mut c_void,
) -> i32 {
    if call.is_null() || context.is_null() {
        return E_INVALIDARG;
    }
    *context = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .context as *mut c_void;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallSetContext(call: *mut c_void, context: *mut c_void) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .context = context as usize;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallGetRequestUrl(
    call: *mut c_void,
    url: *mut *const c_char,
) -> i32 {
    if call.is_null() || url.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *url = obj.url.as_ptr();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallSetTracing(call: *mut c_void, enable_tracing: bool) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .enable_tracing = enable_tracing;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallPerformAsync(
    call: *mut c_void,
    async_block: *mut KraitAsyncBlock,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    if is_suspended() {
        {
            let mut obj = (*call.cast::<HcHttpCallHandle>())
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            obj.network_error_code = E_FAIL;
            obj.platform_network_error_code = 1;
            obj.set_platform_error_msg(Box::new(CString::new("WinHttp suspended").unwrap()));
        }
        complete_async_block(async_block, E_FAIL);
        return S_OK;
    }

    let (
        method,
        url,
        req_headers,
        mut req_body,
        read_fn,
        read_ctx,
        req_body_size,
        ssl_val,
        timeout_secs,
        enable_trace,
    ) = {
        let obj = (*call.cast::<HcHttpCallHandle>())
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let hdrs: Vec<String> = obj
            .req_headers
            .iter()
            .map(|(k, v)| format!("{}: {}", k.to_string_lossy(), v.to_string_lossy()))
            .collect();
        (
            obj.method.to_string_lossy().into_owned(),
            obj.url.to_string_lossy().into_owned(),
            hdrs,
            obj.req_body.to_vec(),
            obj.req_read_fn,
            obj.req_read_ctx,
            obj.req_body_size as usize,
            obj.ssl_validation,
            obj.timeout_secs,
            obj.enable_tracing,
        )
    };

    if enable_trace {
        emit_trace("libHttpClient", 4, &format!("perform {method} {url}"));
    }

    if let Some(rfn) = read_fn {
        let mut gathered = Vec::new();
        let mut offset = 0usize;
        let mut tmp = [0u8; 4096];
        let mut read_err: Option<i32> = None;
        while req_body_size > 0 && offset < req_body_size {
            let mut written = 0usize;
            let remain = req_body_size.saturating_sub(offset).min(tmp.len());
            let hr = rfn(
                call,
                offset,
                remain,
                read_ctx as *mut c_void,
                tmp.as_mut_ptr(),
                &mut written,
            );
            if hr != S_OK {
                read_err = Some(hr);
                break;
            }
            if written == 0 {
                break;
            }
            let take = written.min(remain);
            gathered.extend_from_slice(&tmp[..take]);
            offset += take;
        }
        if let Some(hr) = read_err {
            let mut obj = (*call.cast::<HcHttpCallHandle>())
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            obj.network_error_code = hr;
            obj.platform_network_error_code = 1;
            obj.set_platform_error_msg(Box::new(CString::new("request body read failed").unwrap()));
            drop(obj);
            complete_async_block(async_block, hr);
            return S_OK;
        }
        req_body = gathered;
    }

    // Check mocks first.
    if let Some(mock_resp) = try_match_mock(&method, &url, &req_body) {
        let write_fn_info = {
            let mut obj = (*call.cast::<HcHttpCallHandle>())
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            obj.status_code = mock_resp.status_code;
            obj.network_error_code = mock_resp.network_error_code;
            obj.platform_network_error_code = mock_resp.platform_network_error_code;
            obj.clear_resp_headers();
            for (k, v) in &mock_resp.headers {
                obj.set_resp_header(k.as_bytes(), v.as_bytes());
            }
            obj.resp_body = mock_resp.body.clone();
            let next_cstr = cstring_lossy(&mock_resp.body);
            obj.set_resp_body_cstr(next_cstr);
            (obj.resp_write_fn, obj.resp_write_ctx)
        };
        let mut final_hr = S_OK;
        if let Some(wfn) = write_fn_info.0 {
            if !mock_resp.body.is_empty() {
                let w_hr = wfn(
                    call,
                    mock_resp.body.as_ptr(),
                    mock_resp.body.len(),
                    write_fn_info.1 as *mut c_void,
                );
                if w_hr != S_OK {
                    final_hr = w_hr;
                    let mut obj = (*call.cast::<HcHttpCallHandle>())
                        .inner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    obj.network_error_code = w_hr;
                }
            }
        }
        invoke_call_routed_handlers(call);
        complete_async_block(async_block, final_hr);
        return S_OK;
    }

    // Check custom perform override.
    if let Some((perform_fn, perform_ctx)) = custom_perform_function() {
        perform_fn(call, async_block, perform_ctx as *mut c_void);
        invoke_call_routed_handlers(call);
        return S_OK;
    }

    // Execute via krait-xcurl.
    let easy = krait_xcurl::curl_easy_init();
    if easy.is_null() {
        complete_async_block(async_block, E_FAIL);
        return S_OK;
    }
    let c_url = CString::new(url.as_str()).unwrap_or_default();
    let c_method = CString::new(method.as_str()).unwrap_or_default();
    let mut slist = ptr::null_mut();
    for h in &req_headers {
        let ch = CString::new(h.as_str()).unwrap_or_default();
        slist = krait_xcurl::curl_slist_append(slist, ch.as_ptr());
    }
    let mut ctx = CurlWriteCtx {
        headers: Vec::new(),
        body: Vec::new(),
    };
    krait_xcurl::curl_easy_setopt(easy, krait_xcurl::CURLOPT_URL, c_url.as_ptr() as usize);
    krait_xcurl::curl_easy_setopt(
        easy,
        krait_xcurl::CURLOPT_CUSTOMREQUEST,
        c_method.as_ptr() as usize,
    );
    if !slist.is_null() {
        krait_xcurl::curl_easy_setopt(easy, krait_xcurl::CURLOPT_HTTPHEADER, slist as usize);
    }
    if !req_body.is_empty() {
        krait_xcurl::curl_easy_setopt(easy, krait_xcurl::CURLOPT_POSTFIELDSIZE, req_body.len());
        krait_xcurl::curl_easy_setopt(
            easy,
            krait_xcurl::CURLOPT_COPYPOSTFIELDS,
            req_body.as_ptr() as usize,
        );
    }
    krait_xcurl::curl_easy_setopt(
        easy,
        krait_xcurl::CURLOPT_SSL_VERIFYPEER,
        usize::from(ssl_val),
    );
    krait_xcurl::curl_easy_setopt(
        easy,
        krait_xcurl::CURLOPT_TIMEOUT_MS,
        (timeout_secs.max(1) as usize).saturating_mul(1000),
    );
    krait_xcurl::curl_easy_setopt(
        easy,
        krait_xcurl::CURLOPT_HEADERFUNCTION,
        curl_header_cb as *const () as usize,
    );
    krait_xcurl::curl_easy_setopt(
        easy,
        krait_xcurl::CURLOPT_HEADERDATA,
        (&mut ctx as *mut CurlWriteCtx) as usize,
    );
    krait_xcurl::curl_easy_setopt(
        easy,
        krait_xcurl::CURLOPT_WRITEFUNCTION,
        curl_body_cb as *const () as usize,
    );
    krait_xcurl::curl_easy_setopt(
        easy,
        krait_xcurl::CURLOPT_WRITEDATA,
        (&mut ctx as *mut CurlWriteCtx) as usize,
    );
    let rc = krait_xcurl::curl_easy_perform(easy);
    let mut http_code: i32 = 0;
    krait_xcurl::curl_easy_getinfo(
        easy,
        krait_xcurl::CURLINFO_RESPONSE_CODE,
        (&mut http_code as *mut i32).cast(),
    );
    if !slist.is_null() {
        krait_xcurl::curl_slist_free_all(slist);
    }
    krait_xcurl::curl_easy_cleanup(easy);

    let write_fn_info = {
        let mut obj = (*call.cast::<HcHttpCallHandle>())
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if rc == krait_xcurl::CURLE_OK {
            obj.status_code = http_code as u32;
            obj.network_error_code = S_OK;
            obj.platform_network_error_code = 0;
            obj.set_platform_error_msg(Box::new(CString::default()));
        } else {
            obj.network_error_code = E_FAIL;
            obj.platform_network_error_code = rc as u32;
            let err_c =
                cstring_lossy(CStr::from_ptr(krait_xcurl::curl_easy_strerror(rc)).to_bytes());
            obj.set_platform_error_msg(err_c);
        }
        obj.clear_resp_headers();
        for (k, v) in &ctx.headers {
            obj.set_resp_header(k.as_bytes(), v.as_bytes());
        }
        obj.resp_body = ctx.body.clone();
        let next_cstr = cstring_lossy(&ctx.body);
        obj.set_resp_body_cstr(next_cstr);
        (obj.resp_write_fn, obj.resp_write_ctx)
    };
    let mut final_hr = S_OK;
    if let Some(wfn) = write_fn_info.0 {
        if !ctx.body.is_empty() {
            let w_hr = wfn(
                call,
                ctx.body.as_ptr(),
                ctx.body.len(),
                write_fn_info.1 as *mut c_void,
            );
            if w_hr != S_OK {
                final_hr = w_hr;
                let mut obj = (*call.cast::<HcHttpCallHandle>())
                    .inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                obj.network_error_code = w_hr;
            }
        }
    }
    invoke_call_routed_handlers(call);
    complete_async_block(async_block, final_hr);
    S_OK
}

// ---------- Request Getters/Setters (24 exports) ----------

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetUrl(
    call: *mut c_void,
    method: *const c_char,
    url: *const c_char,
) -> i32 {
    if call.is_null() || method.is_null() || url.is_null() {
        return E_INVALIDARG;
    }
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let next_method = cstring_lossy(CStr::from_ptr(method).to_bytes());
    let next_url = cstring_lossy(CStr::from_ptr(url).to_bytes());
    obj.set_method_url(next_method, next_url);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetUrl(
    call: *mut c_void,
    method: *mut *const c_char,
    url: *mut *const c_char,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !method.is_null() {
        *method = obj.method.as_ptr();
    }
    if !url.is_null() {
        *url = obj.url.as_ptr();
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetHeader(
    call: *mut c_void,
    header_name: *const c_char,
    header_value: *const c_char,
    _allow_tracing: bool,
) -> i32 {
    if call.is_null() || header_name.is_null() || header_value.is_null() {
        return E_INVALIDARG;
    }
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let obj_ref = &mut *obj;
    set_header_pair(
        &mut obj_ref.req_headers,
        &mut obj_ref.retired_cstrings,
        CStr::from_ptr(header_name).to_bytes(),
        CStr::from_ptr(header_value).to_bytes(),
    );
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetHeader(
    call: *mut c_void,
    header_name: *const c_char,
    header_value: *mut *const c_char,
) -> i32 {
    if call.is_null() || header_name.is_null() || header_value.is_null() {
        return E_INVALIDARG;
    }
    let name = CStr::from_ptr(header_name).to_string_lossy();
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *header_value = obj
        .req_headers
        .iter()
        .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(&name))
        .map_or(ptr::null(), |(_, v)| v.as_ptr());
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetHeaderAtIndex(
    call: *mut c_void,
    header_index: u32,
    header_name: *mut *const c_char,
    header_value: *mut *const c_char,
) -> i32 {
    if call.is_null() || header_name.is_null() || header_value.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let Some((k, v)) = obj.req_headers.get(header_index as usize) else {
        *header_name = ptr::null();
        *header_value = ptr::null();
        return E_INVALIDARG;
    };
    *header_name = k.as_ptr();
    *header_value = v.as_ptr();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetNumHeaders(
    call: *mut c_void,
    num_headers: *mut u32,
) -> i32 {
    if call.is_null() || num_headers.is_null() {
        return E_INVALIDARG;
    }
    *num_headers = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .req_headers
        .len() as u32;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetRequestBodyBytes(
    call: *mut c_void,
    request_body_bytes: *const u8,
    request_body_size: u32,
) -> i32 {
    if call.is_null() || (request_body_size > 0 && request_body_bytes.is_null()) {
        return E_INVALIDARG;
    }
    let bytes = if request_body_size > 0 {
        core::slice::from_raw_parts(request_body_bytes, request_body_size as usize)
            .to_vec()
            .into_boxed_slice()
    } else {
        Box::new([])
    };
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    obj.req_read_fn = None;
    obj.req_read_ctx = 0;
    obj.req_body_size = bytes.len() as u64;
    let next_cstr = cstring_lossy(&bytes);
    obj.set_req_body_cstr(next_cstr);
    obj.set_req_body(bytes);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetRequestBodyString(
    call: *mut c_void,
    request_body_string: *const c_char,
) -> i32 {
    if call.is_null() || request_body_string.is_null() {
        return E_INVALIDARG;
    }
    let bytes = CStr::from_ptr(request_body_string).to_bytes();
    HCHttpCallRequestSetRequestBodyBytes(call, bytes.as_ptr(), bytes.len() as u32)
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetRequestBodyBytes(
    call: *mut c_void,
    request_body_bytes: *mut *const u8,
    request_body_size: *mut u32,
) -> i32 {
    if call.is_null() || request_body_bytes.is_null() || request_body_size.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *request_body_bytes = if obj.req_body.is_empty() {
        ptr::null()
    } else {
        obj.req_body.as_ptr()
    };
    *request_body_size = obj.req_body.len() as u32;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetRequestBodyString(
    call: *mut c_void,
    request_body: *mut *const c_char,
) -> i32 {
    if call.is_null() || request_body.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *request_body = obj.req_body_cstr.as_ptr();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetRequestBodyReadFunction(
    call: *mut c_void,
    read_function: Option<HCHttpCallRequestBodyReadFunction>,
    body_size: u64,
    context: *mut c_void,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    obj.req_read_fn = read_function;
    obj.req_body_size = body_size;
    obj.req_read_ctx = context as usize;
    if read_function.is_some() {
        obj.set_req_body(Box::new([]));
        obj.set_req_body_cstr(Box::new(CString::default()));
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetRequestBodyReadFunction(
    call: *mut c_void,
    read_function: *mut Option<HCHttpCallRequestBodyReadFunction>,
    body_size: *mut u64,
    context: *mut *mut c_void,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !read_function.is_null() {
        *read_function = obj.req_read_fn;
    }
    if !body_size.is_null() {
        *body_size = obj.req_body_size;
    }
    if !context.is_null() {
        *context = obj.req_read_ctx as *mut c_void;
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestEnableGzipCompression(
    call: *mut c_void,
    enable_gzip_compression: bool,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .gzip_enabled = enable_gzip_compression;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetRetryAllowed(
    call: *mut c_void,
    retry_allowed: bool,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .retry_allowed = retry_allowed;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetRetryAllowed(
    call: *mut c_void,
    retry_allowed: *mut bool,
) -> i32 {
    if call.is_null() || retry_allowed.is_null() {
        return E_INVALIDARG;
    }
    *retry_allowed = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .retry_allowed;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetRetryCacheId(
    call: *mut c_void,
    retry_after_cache_id: u32,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .retry_cache_id = retry_after_cache_id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetRetryCacheId(
    call: *mut c_void,
    retry_after_cache_id: *mut u32,
) -> i32 {
    if call.is_null() || retry_after_cache_id.is_null() {
        return E_INVALIDARG;
    }
    *retry_after_cache_id = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .retry_cache_id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetRetryDelay(
    call: *mut c_void,
    retry_delay_in_seconds: u32,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .retry_delay_secs = retry_delay_in_seconds;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetRetryDelay(
    call: *mut c_void,
    retry_delay_in_seconds: *mut u32,
) -> i32 {
    if call.is_null() || retry_delay_in_seconds.is_null() {
        return E_INVALIDARG;
    }
    *retry_delay_in_seconds = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .retry_delay_secs;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetTimeout(
    call: *mut c_void,
    timeout_in_seconds: u32,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .timeout_secs = timeout_in_seconds;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetTimeout(
    call: *mut c_void,
    timeout_in_seconds: *mut u32,
) -> i32 {
    if call.is_null() || timeout_in_seconds.is_null() {
        return E_INVALIDARG;
    }
    *timeout_in_seconds = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .timeout_secs;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetTimeoutWindow(
    call: *mut c_void,
    timeout_window_in_seconds: u32,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .timeout_window_secs = timeout_window_in_seconds;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestGetTimeoutWindow(
    call: *mut c_void,
    timeout_window_in_seconds: *mut u32,
) -> i32 {
    if call.is_null() || timeout_window_in_seconds.is_null() {
        return E_INVALIDARG;
    }
    *timeout_window_in_seconds = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .timeout_window_secs;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallRequestSetSSLValidation(
    call: *mut c_void,
    ssl_validation: bool,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .ssl_validation = ssl_validation;
    S_OK
}

// ---------- Response Getters/Setters (19 exports) ----------

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseSetStatusCode(
    call: *mut c_void,
    status_code: u32,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .status_code = status_code;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseGetStatusCode(
    call: *mut c_void,
    status_code: *mut u32,
) -> i32 {
    if call.is_null() || status_code.is_null() {
        return E_INVALIDARG;
    }
    *status_code = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .status_code;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseSetNetworkErrorCode(
    call: *mut c_void,
    network_error_code: i32,
    platform_network_error_code: u32,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    obj.network_error_code = network_error_code;
    obj.platform_network_error_code = platform_network_error_code;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseGetNetworkErrorCode(
    call: *mut c_void,
    network_error_code: *mut i32,
    platform_network_error_code: *mut u32,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !network_error_code.is_null() {
        *network_error_code = obj.network_error_code;
    }
    if !platform_network_error_code.is_null() {
        *platform_network_error_code = obj.platform_network_error_code;
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseSetPlatformNetworkErrorMessage(
    call: *mut c_void,
    platform_network_error_message: *const c_char,
) -> i32 {
    if call.is_null() || platform_network_error_message.is_null() {
        return E_INVALIDARG;
    }
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let msg_c = cstring_lossy(CStr::from_ptr(platform_network_error_message).to_bytes());
    obj.set_platform_error_msg(msg_c);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseGetPlatformNetworkErrorMessage(
    call: *mut c_void,
    platform_network_error_message: *mut *const c_char,
) -> i32 {
    if call.is_null() || platform_network_error_message.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *platform_network_error_message = obj.platform_error_msg.as_ptr();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseSetHeader(
    call: *mut c_void,
    header_name: *const c_char,
    header_value: *const c_char,
) -> i32 {
    if call.is_null() || header_name.is_null() || header_value.is_null() {
        return E_INVALIDARG;
    }
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let obj_ref = &mut *obj;
    set_header_pair(
        &mut obj_ref.resp_headers,
        &mut obj_ref.retired_cstrings,
        CStr::from_ptr(header_name).to_bytes(),
        CStr::from_ptr(header_value).to_bytes(),
    );
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseSetHeaderWithLength(
    call: *mut c_void,
    header_name: *const c_char,
    name_size: usize,
    header_value: *const c_char,
    value_size: usize,
) -> i32 {
    if call.is_null()
        || header_name.is_null()
        || header_value.is_null()
        || name_size > isize::MAX as usize
        || value_size > isize::MAX as usize
    {
        return E_INVALIDARG;
    }
    let name = core::slice::from_raw_parts(header_name.cast::<u8>(), name_size);
    let val = core::slice::from_raw_parts(header_value.cast::<u8>(), value_size);
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let obj_ref = &mut *obj;
    set_header_pair(
        &mut obj_ref.resp_headers,
        &mut obj_ref.retired_cstrings,
        name,
        val,
    );
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseGetHeader(
    call: *mut c_void,
    header_name: *const c_char,
    header_value: *mut *const c_char,
) -> i32 {
    if call.is_null() || header_name.is_null() || header_value.is_null() {
        return E_INVALIDARG;
    }
    let name = CStr::from_ptr(header_name).to_string_lossy();
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *header_value = obj
        .resp_headers
        .iter()
        .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(&name))
        .map_or(ptr::null(), |(_, v)| v.as_ptr());
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseGetHeaderAtIndex(
    call: *mut c_void,
    header_index: u32,
    header_name: *mut *const c_char,
    header_value: *mut *const c_char,
) -> i32 {
    if call.is_null() || header_name.is_null() || header_value.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let Some((k, v)) = obj.resp_headers.get(header_index as usize) else {
        *header_name = ptr::null();
        *header_value = ptr::null();
        return E_INVALIDARG;
    };
    *header_name = k.as_ptr();
    *header_value = v.as_ptr();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseGetNumHeaders(
    call: *mut c_void,
    num_headers: *mut u32,
) -> i32 {
    if call.is_null() || num_headers.is_null() {
        return E_INVALIDARG;
    }
    *num_headers = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .resp_headers
        .len() as u32;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseSetResponseBodyBytes(
    call: *mut c_void,
    body_bytes: *const u8,
    body_size: usize,
) -> i32 {
    if call.is_null() || (body_size > 0 && body_bytes.is_null()) || body_size > isize::MAX as usize
    {
        return E_INVALIDARG;
    }
    let bytes = if body_size > 0 {
        core::slice::from_raw_parts(body_bytes, body_size).to_vec()
    } else {
        Vec::new()
    };
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let next_cstr = cstring_lossy(&bytes);
    obj.set_resp_body_cstr(next_cstr);
    obj.resp_body = bytes;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseAppendResponseBodyBytes(
    call: *mut c_void,
    body_bytes: *const u8,
    body_size: usize,
) -> i32 {
    if call.is_null() || (body_size > 0 && body_bytes.is_null()) || body_size > isize::MAX as usize
    {
        return E_INVALIDARG;
    }
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if body_size > 0 {
        let slice = core::slice::from_raw_parts(body_bytes, body_size);
        obj.resp_body.extend_from_slice(slice);
        let next_cstr = cstring_lossy(&obj.resp_body);
        obj.set_resp_body_cstr(next_cstr);
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseGetResponseBodyBytesSize(
    call: *mut c_void,
    buffer_size: *mut usize,
) -> i32 {
    if call.is_null() || buffer_size.is_null() {
        return E_INVALIDARG;
    }
    *buffer_size = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .resp_body
        .len();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseGetResponseBodyBytes(
    call: *mut c_void,
    buffer_size: usize,
    buffer: *mut u8,
    buffer_used: *mut usize,
) -> i32 {
    if call.is_null() || (buffer_size > 0 && buffer.is_null()) {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if buffer_size < obj.resp_body.len() {
        if !buffer_used.is_null() {
            *buffer_used = obj.resp_body.len();
        }
        return E_INVALIDARG;
    }
    let copy_len = obj.resp_body.len();
    if copy_len > 0 {
        ptr::copy_nonoverlapping(obj.resp_body.as_ptr(), buffer, copy_len);
    }
    if !buffer_used.is_null() {
        *buffer_used = copy_len;
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseGetResponseString(
    call: *mut c_void,
    response_string: *mut *const c_char,
) -> i32 {
    if call.is_null() || response_string.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *response_string = obj.resp_body_cstr.as_ptr();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseSetResponseBodyWriteFunction(
    call: *mut c_void,
    write_function: Option<HCHttpCallResponseBodyWriteFunction>,
    context: *mut c_void,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let mut obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    obj.resp_write_fn = write_function;
    obj.resp_write_ctx = context as usize;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseGetResponseBodyWriteFunction(
    call: *mut c_void,
    write_function: *mut Option<HCHttpCallResponseBodyWriteFunction>,
    context: *mut *mut c_void,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    let obj = (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !write_function.is_null() {
        *write_function = obj.resp_write_fn;
    }
    if !context.is_null() {
        *context = obj.resp_write_ctx as *mut c_void;
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCHttpCallResponseSetGzipCompressed(
    call: *mut c_void,
    is_compressed: bool,
) -> i32 {
    if call.is_null() {
        return E_INVALIDARG;
    }
    (*call.cast::<HcHttpCallHandle>())
        .inner
        .lock()
        .unwrap()
        .resp_gzip_compressed = is_compressed;
    S_OK
}
