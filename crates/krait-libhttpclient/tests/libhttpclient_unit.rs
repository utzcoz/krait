// SPDX-License-Identifier: GPL-3.0-only

use krait_libhttpclient::http_call::{
    HCHttpCallCloseHandle, HCHttpCallCreate, HCHttpCallDuplicateHandle, HCHttpCallGetContext,
    HCHttpCallGetId, HCHttpCallGetRequestUrl, HCHttpCallPerformAsync,
    HCHttpCallRequestEnableGzipCompression, HCHttpCallRequestGetHeader,
    HCHttpCallRequestGetHeaderAtIndex, HCHttpCallRequestGetNumHeaders,
    HCHttpCallRequestGetRequestBodyBytes, HCHttpCallRequestGetRequestBodyReadFunction,
    HCHttpCallRequestGetRequestBodyString, HCHttpCallRequestGetRetryAllowed,
    HCHttpCallRequestGetRetryCacheId, HCHttpCallRequestGetRetryDelay, HCHttpCallRequestGetTimeout,
    HCHttpCallRequestGetTimeoutWindow, HCHttpCallRequestGetUrl, HCHttpCallRequestSetHeader,
    HCHttpCallRequestSetRequestBodyBytes, HCHttpCallRequestSetRequestBodyReadFunction,
    HCHttpCallRequestSetRequestBodyString, HCHttpCallRequestSetRetryAllowed,
    HCHttpCallRequestSetRetryCacheId, HCHttpCallRequestSetRetryDelay,
    HCHttpCallRequestSetSSLValidation, HCHttpCallRequestSetTimeout,
    HCHttpCallRequestSetTimeoutWindow, HCHttpCallRequestSetUrl,
    HCHttpCallResponseAppendResponseBodyBytes, HCHttpCallResponseGetHeader,
    HCHttpCallResponseGetHeaderAtIndex, HCHttpCallResponseGetNetworkErrorCode,
    HCHttpCallResponseGetNumHeaders, HCHttpCallResponseGetPlatformNetworkErrorMessage,
    HCHttpCallResponseGetResponseBodyBytes, HCHttpCallResponseGetResponseBodyBytesSize,
    HCHttpCallResponseGetResponseBodyWriteFunction, HCHttpCallResponseGetResponseString,
    HCHttpCallResponseGetStatusCode, HCHttpCallResponseSetGzipCompressed,
    HCHttpCallResponseSetHeader, HCHttpCallResponseSetHeaderWithLength,
    HCHttpCallResponseSetNetworkErrorCode, HCHttpCallResponseSetPlatformNetworkErrorMessage,
    HCHttpCallResponseSetResponseBodyBytes, HCHttpCallResponseSetResponseBodyWriteFunction,
    HCHttpCallResponseSetStatusCode, HCHttpCallSetContext, HCHttpCallSetTracing,
};
use krait_libhttpclient::mock::{
    HCMockAddMock, HCMockCallCloseHandle, HCMockCallCreate, HCMockCallDuplicateHandle,
    HCMockClearMocks, HCMockRemoveMock, HCMockResponseSetHeader, HCMockResponseSetNetworkErrorCode,
    HCMockResponseSetResponseBodyBytes, HCMockResponseSetStatusCode, HCMockSetMockMatchedCallback,
};
use krait_libhttpclient::trace::{
    HCSettingsGetTraceLevel, HCSettingsSetTraceLevel, HCTraceCleanup, HCTraceImplArea,
    HCTraceImplMessage, HCTraceImplMessage_v, HCTraceImplScopeId, HCTraceInit,
    HCTraceSetClientCallback, HCTraceSetEtwEnabled, HCTraceSetPlatformCallbacks,
    HCTraceSetTraceToDebugger, HC_TRACE_LEVEL_INFORMATION, HC_TRACE_LEVEL_VERBOSE,
};
use krait_libhttpclient::websocket::{
    compute_ws_accept_key, HCAddWebSocketRoutedHandler, HCGetWebSocketConnectResult,
    HCGetWebSocketFunctions, HCGetWebSocketSendMessageResult, HCRemoveWebSocketRoutedHandler,
    HCSetWebSocketFunctions, HCWebSocketCloseHandle, HCWebSocketConnectAsync,
    HCWebSocketConnectResult, HCWebSocketCreate, HCWebSocketDisconnect, HCWebSocketDuplicateHandle,
    HCWebSocketGetBinaryMessageFragmentEventFunction, HCWebSocketGetEventFunctions,
    HCWebSocketGetHeader, HCWebSocketGetHeaderAtIndex, HCWebSocketGetNumHeaders,
    HCWebSocketGetProxyUri, HCWebSocketSendBinaryMessageAsync, HCWebSocketSendMessageAsync,
    HCWebSocketSendMessageResult, HCWebSocketSetBinaryMessageFragmentEventFunction,
    HCWebSocketSetHeader, HCWebSocketSetMaxReceiveBufferSize, HCWebSocketSetProxyUri,
};
use krait_libhttpclient::{
    HCAddCallRoutedHandler, HCCleanup, HCCleanupAsync, HCGetHttpCallPerformFunction,
    HCGetLibVersion, HCHttpDisableAssertsForSSLValidationInDevSandboxes, HCInitialize,
    HCIsInitialized, HCMemGetFunctions, HCMemSetFunctions, HCRemoveCallRoutedHandler,
    HCSetGlobalProxy, HCSetHttpCallPerformFunction, HCWinHttpResume, HCWinHttpSuspend, E_FAIL,
    E_INVALIDARG, S_OK,
};
use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

fn global_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

static TRACE_COUNT: AtomicU32 = AtomicU32::new(0);
static ASYNC_CB_COUNT: AtomicU32 = AtomicU32::new(0);
static ROUTED_COUNT: AtomicU32 = AtomicU32::new(0);
static MOCK_MATCH_COUNT: AtomicU32 = AtomicU32::new(0);
static CUSTOM_PERFORM_COUNT: AtomicU32 = AtomicU32::new(0);
static WS_ROUTED_COUNT: AtomicU32 = AtomicU32::new(0);

extern "win64" fn dummy_alloc(_size: usize, _ty: u32) -> *mut c_void {
    ptr::null_mut()
}
extern "win64" fn dummy_free(_ptr: *mut c_void, _ty: u32) {}
extern "win64" fn dummy_time() -> u64 {
    123_456
}
extern "win64" fn dummy_tid() -> u64 {
    77
}
extern "win64" fn on_trace(
    _area: *const c_char,
    _level: u32,
    tid: u64,
    ts: u64,
    _msg: *const c_char,
) {
    assert_eq!(tid, 77);
    assert_eq!(ts, 123_456);
    TRACE_COUNT.fetch_add(1, Ordering::Relaxed);
}
extern "win64" fn on_async_done(_blk: *mut KraitAsyncBlock) {
    ASYNC_CB_COUNT.fetch_add(1, Ordering::Relaxed);
}
extern "win64" fn on_call_routed(_call: *mut c_void, _ctx: *mut c_void) {
    ROUTED_COUNT.fetch_add(1, Ordering::Relaxed);
}
extern "win64" fn on_mock_matched(
    _mock: *mut c_void,
    _method: *const c_char,
    _uri: *const c_char,
    _body: *const u8,
    _size: u32,
    _ctx: *mut c_void,
) {
    MOCK_MATCH_COUNT.fetch_add(1, Ordering::Relaxed);
}
extern "win64" fn custom_perform(call: *mut c_void, blk: *mut KraitAsyncBlock, _ctx: *mut c_void) {
    CUSTOM_PERFORM_COUNT.fetch_add(1, Ordering::Relaxed);
    unsafe {
        HCHttpCallResponseSetStatusCode(call, 202);
        let msg = b"custom";
        HCHttpCallResponseSetResponseBodyBytes(call, msg.as_ptr(), msg.len());
        (*blk).status = S_OK;
        (*blk).completed = 1;
    }
}
extern "win64" fn on_ws_routed(_ws: *mut c_void, _ctx: *mut c_void) {
    WS_ROUTED_COUNT.fetch_add(1, Ordering::Relaxed);
}

struct ReadCtx {
    data: Vec<u8>,
}
extern "win64" fn read_body_cb(
    _call: *mut c_void,
    offset: usize,
    bytes_available: usize,
    ctx: *mut c_void,
    dst: *mut u8,
    written: *mut usize,
) -> i32 {
    unsafe {
        let rc = &*ctx.cast::<ReadCtx>();
        let rem = rc.data.len().saturating_sub(offset);
        let n = rem.min(bytes_available);
        if n > 0 {
            ptr::copy_nonoverlapping(rc.data[offset..].as_ptr(), dst, n);
        }
        *written = n;
    }
    S_OK
}
extern "win64" fn write_body_cb(
    _call: *mut c_void,
    src: *const u8,
    len: usize,
    ctx: *mut c_void,
) -> i32 {
    unsafe {
        let out = &mut *ctx.cast::<Vec<u8>>();
        out.extend_from_slice(core::slice::from_raw_parts(src, len));
    }
    S_OK
}

struct WsCapture {
    texts: Mutex<Vec<String>>,
    bins: Mutex<Vec<Vec<u8>>>,
    frags: Mutex<Vec<(Vec<u8>, bool)>>,
    closed: AtomicBool,
}
extern "win64" fn on_ws_text(_ws: *mut c_void, msg: *const c_char, ctx: *mut c_void) {
    unsafe {
        let cap = &*ctx.cast::<WsCapture>();
        cap.texts
            .lock()
            .unwrap()
            .push(CStr::from_ptr(msg).to_string_lossy().into_owned());
    }
}
extern "win64" fn on_ws_bin(_ws: *mut c_void, data: *const u8, size: u32, ctx: *mut c_void) {
    unsafe {
        let cap = &*ctx.cast::<WsCapture>();
        cap.bins
            .lock()
            .unwrap()
            .push(core::slice::from_raw_parts(data, size as usize).to_vec());
    }
}
extern "win64" fn on_ws_frag(
    _ws: *mut c_void,
    data: *const u8,
    size: u32,
    is_last: bool,
    ctx: *mut c_void,
) {
    unsafe {
        let cap = &*ctx.cast::<WsCapture>();
        cap.frags.lock().unwrap().push((
            core::slice::from_raw_parts(data, size as usize).to_vec(),
            is_last,
        ));
    }
}
extern "win64" fn on_ws_close(_ws: *mut c_void, _code: u32, ctx: *mut c_void) {
    unsafe {
        let cap = &*ctx.cast::<WsCapture>();
        cap.closed.store(true, Ordering::Release);
    }
}

fn read_http_req(sock: &mut std::net::TcpStream) -> Vec<u8> {
    let _ = sock.set_read_timeout(Some(Duration::from_secs(3)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut cl: Option<usize> = None;
    let mut hend: Option<usize> = None;
    loop {
        match sock.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if hend.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        hend = Some(pos + 4);
                        let hdr = String::from_utf8_lossy(&buf[..pos]);
                        for line in hdr.split("\r\n").skip(1) {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    cl = v.trim().parse().ok();
                                }
                            }
                        }
                    }
                }
                if let Some(h) = hend {
                    if buf.len() >= h + cl.unwrap_or(0) {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    buf
}

fn spawn_http_server(resp: &'static [u8]) -> (u16, thread::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let jh = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let req = read_http_req(&mut sock);
        sock.write_all(resp).unwrap();
        req
    });
    (port, jh)
}

#[test]
fn lifecycle_mem_hooks_and_trace() {
    let _g = global_lock().lock().unwrap();
    TRACE_COUNT.store(0, Ordering::Relaxed);
    unsafe {
        assert_eq!(HCInitialize(ptr::null()), S_OK);
        assert!(HCIsInitialized());
        let mut ver: *const c_char = ptr::null();
        assert_eq!(HCGetLibVersion(&mut ver), S_OK);
        assert!(CStr::from_ptr(ver).to_str().unwrap().contains("krait"));
        assert_eq!(HCSetGlobalProxy(c"http://127.0.0.1:8888".as_ptr()), S_OK);
        assert_eq!(
            HCHttpDisableAssertsForSSLValidationInDevSandboxes(true),
            S_OK
        );

        assert_eq!(HCMemSetFunctions(Some(dummy_alloc), Some(dummy_free)), S_OK);
        let mut ga = None;
        let mut gf = None;
        assert_eq!(HCMemGetFunctions(&mut ga, &mut gf), S_OK);
        assert!(ga.is_some() && gf.is_some());

        HCTraceInit();
        HCTraceSetEtwEnabled(true);
        HCTraceSetTraceToDebugger(true);
        HCTraceSetPlatformCallbacks(Some(dummy_time), Some(dummy_tid));
        HCTraceSetClientCallback(Some(on_trace));
        assert_eq!(HCSettingsSetTraceLevel(HC_TRACE_LEVEL_VERBOSE), S_OK);
        let mut lv = 0u32;
        assert_eq!(HCSettingsGetTraceLevel(&mut lv), S_OK);
        assert_eq!(lv, HC_TRACE_LEVEL_VERBOSE);
        assert!(HCTraceImplScopeId() >= 1);
        let area = HCTraceImplArea {
            name: c"Test".as_ptr(),
            verbosity: HC_TRACE_LEVEL_VERBOSE,
        };
        HCTraceImplMessage(&area, HC_TRACE_LEVEL_INFORMATION, c"hello".as_ptr());
        HCTraceImplMessage_v(
            &area,
            HC_TRACE_LEVEL_INFORMATION,
            c"fmt".as_ptr(),
            ptr::null(),
        );
        HCTraceImplMessage(ptr::null(), HC_TRACE_LEVEL_INFORMATION, c"ignored".as_ptr());
        assert_eq!(TRACE_COUNT.load(Ordering::Relaxed), 2);
        HCTraceCleanup();

        let mut blk = KraitAsyncBlock::default();
        assert_eq!(HCCleanupAsync(&mut blk), S_OK);
        assert_eq!(blk.completed, 1);
        assert!(!HCIsInitialized());
        assert_eq!(HCInitialize(ptr::null()), S_OK);
        HCCleanup();
        assert!(!HCIsInitialized());
    }
}

#[test]
fn http_call_request_and_response_properties() {
    let _g = global_lock().lock().unwrap();
    unsafe {
        let mut call = ptr::null_mut();
        assert_eq!(HCHttpCallCreate(&mut call), S_OK);
        assert!(HCHttpCallGetId(call) >= 1);
        let dup = HCHttpCallDuplicateHandle(call);
        assert!(!dup.is_null());

        assert_eq!(HCHttpCallSetContext(call, 0xABCD as *mut c_void), S_OK);
        let mut ctx = ptr::null_mut();
        assert_eq!(HCHttpCallGetContext(dup, &mut ctx), S_OK);
        assert_eq!(ctx as usize, 0xABCD);
        assert_eq!(HCHttpCallSetTracing(call, false), S_OK);

        assert_eq!(
            HCHttpCallRequestSetUrl(call, c"POST".as_ptr(), c"https://example.org/api".as_ptr()),
            S_OK
        );
        let mut m: *const c_char = ptr::null();
        let mut u: *const c_char = ptr::null();
        assert_eq!(HCHttpCallRequestGetUrl(call, &mut m, &mut u), S_OK);
        assert_eq!(CStr::from_ptr(m).to_str().unwrap(), "POST");
        assert_eq!(
            CStr::from_ptr(u).to_str().unwrap(),
            "https://example.org/api"
        );
        let mut u2: *const c_char = ptr::null();
        assert_eq!(HCHttpCallGetRequestUrl(call, &mut u2), S_OK);
        assert_eq!(u, u2);

        assert_eq!(
            HCHttpCallRequestSetHeader(call, c"X-Key".as_ptr(), c"v1".as_ptr(), true),
            S_OK
        );
        assert_eq!(
            HCHttpCallRequestSetHeader(call, c"x-key".as_ptr(), c"v2".as_ptr(), false),
            S_OK
        );
        let mut nh = 0u32;
        assert_eq!(HCHttpCallRequestGetNumHeaders(call, &mut nh), S_OK);
        assert_eq!(nh, 1);
        let mut hv: *const c_char = ptr::null();
        assert_eq!(
            HCHttpCallRequestGetHeader(call, c"X-Key".as_ptr(), &mut hv),
            S_OK
        );
        assert_eq!(CStr::from_ptr(hv).to_str().unwrap(), "v2");
        let mut hn: *const c_char = ptr::null();
        assert_eq!(
            HCHttpCallRequestGetHeaderAtIndex(call, 0, &mut hn, &mut hv),
            S_OK
        );
        assert_eq!(CStr::from_ptr(hv).to_str().unwrap(), "v2");

        let mut rbp: *const u8 = ptr::null();
        let mut rbl = 0u32;
        let bin_req = b"bin\x00body";
        assert_eq!(
            HCHttpCallRequestSetRequestBodyBytes(call, bin_req.as_ptr(), bin_req.len() as u32),
            S_OK
        );
        assert_eq!(
            HCHttpCallRequestGetRequestBodyBytes(call, &mut rbp, &mut rbl),
            S_OK
        );
        assert_eq!(rbl as usize, bin_req.len());
        assert_eq!(core::slice::from_raw_parts(rbp, rbl as usize), bin_req);

        assert_eq!(
            HCHttpCallRequestSetRequestBodyString(call, c"payload".as_ptr()),
            S_OK
        );
        let mut rbs: *const c_char = ptr::null();
        assert_eq!(HCHttpCallRequestGetRequestBodyString(call, &mut rbs), S_OK);
        assert_eq!(CStr::from_ptr(rbs).to_str().unwrap(), "payload");
        assert_eq!(
            HCHttpCallRequestGetRequestBodyBytes(call, &mut rbp, &mut rbl),
            S_OK
        );
        assert_eq!(rbl, 7);

        assert_eq!(HCHttpCallRequestEnableGzipCompression(call, true), S_OK);
        assert_eq!(HCHttpCallRequestSetRetryAllowed(call, false), S_OK);
        let mut ra = true;
        assert_eq!(HCHttpCallRequestGetRetryAllowed(call, &mut ra), S_OK);
        assert!(!ra);
        assert_eq!(HCHttpCallRequestSetRetryCacheId(call, 9), S_OK);
        let mut rci = 0u32;
        assert_eq!(HCHttpCallRequestGetRetryCacheId(call, &mut rci), S_OK);
        assert_eq!(rci, 9);
        assert_eq!(HCHttpCallRequestSetRetryDelay(call, 5), S_OK);
        let mut rd = 0u32;
        assert_eq!(HCHttpCallRequestGetRetryDelay(call, &mut rd), S_OK);
        assert_eq!(rd, 5);
        assert_eq!(HCHttpCallRequestSetTimeout(call, 12), S_OK);
        let mut to = 0u32;
        assert_eq!(HCHttpCallRequestGetTimeout(call, &mut to), S_OK);
        assert_eq!(to, 12);
        assert_eq!(HCHttpCallRequestSetTimeoutWindow(call, 25), S_OK);
        let mut tw = 0u32;
        assert_eq!(HCHttpCallRequestGetTimeoutWindow(call, &mut tw), S_OK);
        assert_eq!(tw, 25);
        assert_eq!(HCHttpCallRequestSetSSLValidation(call, false), S_OK);

        // Response setters & getters.
        assert_eq!(HCHttpCallResponseSetStatusCode(call, 201), S_OK);
        let mut sc = 0u32;
        assert_eq!(HCHttpCallResponseGetStatusCode(call, &mut sc), S_OK);
        assert_eq!(sc, 201);
        assert_eq!(
            HCHttpCallResponseSetNetworkErrorCode(call, E_FAIL, 42),
            S_OK
        );
        let mut nec = 0i32;
        let mut pnec = 0u32;
        assert_eq!(
            HCHttpCallResponseGetNetworkErrorCode(call, &mut nec, &mut pnec),
            S_OK
        );
        assert_eq!(nec, E_FAIL);
        assert_eq!(pnec, 42);
        assert_eq!(
            HCHttpCallResponseSetPlatformNetworkErrorMessage(call, c"timeout".as_ptr()),
            S_OK
        );
        let mut pem: *const c_char = ptr::null();
        assert_eq!(
            HCHttpCallResponseGetPlatformNetworkErrorMessage(call, &mut pem),
            S_OK
        );
        assert_eq!(CStr::from_ptr(pem).to_str().unwrap(), "timeout");
        assert_eq!(
            HCHttpCallResponseSetHeader(call, c"X-Resp".as_ptr(), c"ok".as_ptr()),
            S_OK
        );
        assert_eq!(
            HCHttpCallResponseSetHeaderWithLength(call, c"X-Len".as_ptr(), 5, c"12345".as_ptr(), 3),
            S_OK
        );
        assert_eq!(HCHttpCallResponseGetNumHeaders(call, &mut nh), S_OK);
        assert_eq!(nh, 2);
        assert_eq!(
            HCHttpCallResponseGetHeader(call, c"X-Len".as_ptr(), &mut hv),
            S_OK
        );
        assert_eq!(CStr::from_ptr(hv).to_str().unwrap(), "123");
        assert_eq!(
            HCHttpCallResponseGetHeaderAtIndex(call, 0, &mut hn, &mut hv),
            S_OK
        );
        assert_eq!(CStr::from_ptr(hn).to_str().unwrap(), "X-Resp");
        assert_eq!(
            HCHttpCallResponseSetResponseBodyBytes(call, b"hi ".as_ptr(), 3),
            S_OK
        );
        assert_eq!(
            HCHttpCallResponseAppendResponseBodyBytes(call, b"there".as_ptr(), 5),
            S_OK
        );
        let mut bsz = 0usize;
        assert_eq!(
            HCHttpCallResponseGetResponseBodyBytesSize(call, &mut bsz),
            S_OK
        );
        assert_eq!(bsz, 8);
        let mut buf = [0u8; 16];
        let mut used = 0usize;
        assert_eq!(
            HCHttpCallResponseGetResponseBodyBytes(call, buf.len(), buf.as_mut_ptr(), &mut used),
            S_OK
        );
        assert_eq!(&buf[..used], b"hi there");
        let mut rs: *const c_char = ptr::null();
        assert_eq!(HCHttpCallResponseGetResponseString(call, &mut rs), S_OK);
        assert_eq!(CStr::from_ptr(rs).to_str().unwrap(), "hi there");
        assert_eq!(HCHttpCallResponseSetGzipCompressed(call, true), S_OK);

        assert_eq!(HCHttpCallCloseHandle(dup), S_OK);
        assert_eq!(HCHttpCallCloseHandle(call), S_OK);
    }
}

#[test]
fn perform_loopback_get_post_streaming_and_routed() {
    let _g = global_lock().lock().unwrap();
    ASYNC_CB_COUNT.store(0, Ordering::Relaxed);
    ROUTED_COUNT.store(0, Ordering::Relaxed);
    let (port, srv) = spawn_http_server(
        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 10\r\n\r\n{\"ok\":true}",
    );
    unsafe {
        assert_eq!(HCInitialize(ptr::null()), S_OK);
        let tok = HCAddCallRoutedHandler(Some(on_call_routed), ptr::null_mut());
        let mut call = ptr::null_mut();
        assert_eq!(HCHttpCallCreate(&mut call), S_OK);
        let url = CString::new(format!("http://127.0.0.1:{port}/api")).unwrap();
        let mut rctx = ReadCtx {
            data: b"req-stream".to_vec(),
        };
        let mut streamed_out = Vec::<u8>::new();
        assert_eq!(
            HCHttpCallRequestSetUrl(call, c"POST".as_ptr(), url.as_ptr()),
            S_OK
        );
        assert_eq!(
            HCHttpCallRequestSetHeader(call, c"X-HC".as_ptr(), c"yes".as_ptr(), true),
            S_OK
        );
        assert_eq!(
            HCHttpCallRequestSetRequestBodyReadFunction(
                call,
                Some(read_body_cb),
                rctx.data.len() as u64,
                (&mut rctx as *mut ReadCtx).cast(),
            ),
            S_OK
        );
        let mut got_rfn = None;
        let mut got_rsz = 0u64;
        let mut got_rctx = ptr::null_mut();
        assert_eq!(
            HCHttpCallRequestGetRequestBodyReadFunction(
                call,
                &mut got_rfn,
                &mut got_rsz,
                &mut got_rctx
            ),
            S_OK
        );
        assert!(got_rfn.is_some() && got_rsz == 10);

        assert_eq!(
            HCHttpCallResponseSetResponseBodyWriteFunction(
                call,
                Some(write_body_cb),
                (&mut streamed_out as *mut Vec<u8>).cast(),
            ),
            S_OK
        );
        let mut got_wfn = None;
        let mut got_wctx = ptr::null_mut();
        assert_eq!(
            HCHttpCallResponseGetResponseBodyWriteFunction(call, &mut got_wfn, &mut got_wctx),
            S_OK
        );
        assert!(got_wfn.is_some());

        let mut blk = KraitAsyncBlock {
            callback: Some(on_async_done),
            ..Default::default()
        };
        assert_eq!(HCHttpCallPerformAsync(call, &mut blk), S_OK);
        assert_eq!(blk.completed, 1);
        assert_eq!(blk.status, S_OK);
        assert_eq!(ASYNC_CB_COUNT.load(Ordering::Relaxed), 1);
        assert_eq!(ROUTED_COUNT.load(Ordering::Relaxed), 1);
        let mut sc = 0u32;
        assert_eq!(HCHttpCallResponseGetStatusCode(call, &mut sc), S_OK);
        assert_eq!(sc, 200);
        assert_eq!(streamed_out, b"{\"ok\":true}");

        HCRemoveCallRoutedHandler(tok);
        HCHttpCallCloseHandle(call);
        HCCleanup();
    }
    let req = String::from_utf8_lossy(&srv.join().unwrap()).into_owned();
    assert!(req.starts_with("POST /api"));
    assert!(req.contains("X-HC: yes"));
    assert!(req.ends_with("req-stream"));
}

#[test]
fn mock_system_and_custom_perform_and_suspend() {
    let _g = global_lock().lock().unwrap();
    MOCK_MATCH_COUNT.store(0, Ordering::Relaxed);
    CUSTOM_PERFORM_COUNT.store(0, Ordering::Relaxed);
    unsafe {
        assert_eq!(HCInitialize(ptr::null()), S_OK);
        let mut mock = ptr::null_mut();
        assert_eq!(HCMockCallCreate(&mut mock), S_OK);
        let mock_dup = HCMockCallDuplicateHandle(mock);
        assert_eq!(HCMockResponseSetStatusCode(mock, 418), S_OK);
        assert_eq!(
            HCMockResponseSetHeader(mock, c"X-Mock".as_ptr(), c"teapot".as_ptr()),
            S_OK
        );
        let body = b"mocked-body";
        assert_eq!(
            HCMockResponseSetResponseBodyBytes(mock, body.as_ptr(), body.len() as u32),
            S_OK
        );
        assert_eq!(HCMockResponseSetNetworkErrorCode(mock, S_OK, 0), S_OK);
        assert_eq!(
            HCMockSetMockMatchedCallback(mock, Some(on_mock_matched), ptr::null_mut()),
            S_OK
        );
        assert_eq!(
            HCMockAddMock(
                mock,
                c"GET".as_ptr(),
                c"https://mock.local/tea".as_ptr(),
                ptr::null(),
                0
            ),
            S_OK
        );

        let mut call = ptr::null_mut();
        assert_eq!(HCHttpCallCreate(&mut call), S_OK);
        assert_eq!(
            HCHttpCallRequestSetUrl(call, c"GET".as_ptr(), c"https://mock.local/tea".as_ptr()),
            S_OK
        );
        let mut blk = KraitAsyncBlock::default();
        assert_eq!(HCHttpCallPerformAsync(call, &mut blk), S_OK);
        assert_eq!(MOCK_MATCH_COUNT.load(Ordering::Relaxed), 1);
        let mut sc = 0u32;
        assert_eq!(HCHttpCallResponseGetStatusCode(call, &mut sc), S_OK);
        assert_eq!(sc, 418);
        let mut rs: *const c_char = ptr::null();
        assert_eq!(HCHttpCallResponseGetResponseString(call, &mut rs), S_OK);
        assert_eq!(CStr::from_ptr(rs).to_str().unwrap(), "mocked-body");

        assert_eq!(HCMockRemoveMock(mock), S_OK);
        assert_eq!(HCMockClearMocks(), S_OK);
        assert_eq!(HCMockCallCloseHandle(mock_dup), S_OK);
        assert_eq!(HCMockCallCloseHandle(mock), S_OK);

        // Custom perform override.
        assert_eq!(
            HCSetHttpCallPerformFunction(Some(custom_perform), ptr::null_mut()),
            S_OK
        );
        let mut pf = None;
        let mut pctx = ptr::null_mut();
        assert_eq!(HCGetHttpCallPerformFunction(&mut pf, &mut pctx), S_OK);
        assert!(pf.is_some());
        assert_eq!(HCHttpCallPerformAsync(call, &mut blk), S_OK);
        assert_eq!(CUSTOM_PERFORM_COUNT.load(Ordering::Relaxed), 1);
        assert_eq!(HCHttpCallResponseGetStatusCode(call, &mut sc), S_OK);
        assert_eq!(sc, 202);

        // Suspend blocks perform cleanly.
        HCWinHttpSuspend();
        assert_eq!(HCHttpCallPerformAsync(call, &mut blk), S_OK);
        assert_eq!(blk.status, E_FAIL);
        HCWinHttpResume();
        assert_eq!(HCHttpCallPerformAsync(call, &mut blk), S_OK);
        assert_eq!(blk.status, S_OK);

        HCHttpCallCloseHandle(call);
        HCCleanup();
    }
}

#[test]
fn websocket_properties_hooks_and_rfc6455_loopback() {
    let _g = global_lock().lock().unwrap();
    WS_ROUTED_COUNT.store(0, Ordering::Relaxed);

    // Spawn minimal RFC 6455 echo + ping server.
    let pong_ok = std::sync::Arc::new(AtomicBool::new(false));
    let pong_ok_srv = std::sync::Arc::clone(&pong_ok);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let req = String::from_utf8_lossy(&read_http_req(&mut sock)).into_owned();
        let key = req
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case("sec-websocket-key")
                    .then(|| v.trim().to_owned())
            })
            .unwrap();
        let accept = compute_ws_accept_key(&key);
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        sock.write_all(resp.as_bytes()).unwrap();

        let read_client_frame = |s: &mut std::net::TcpStream| -> Option<(u8, Vec<u8>)> {
            let mut h = [0u8; 2];
            s.read_exact(&mut h).ok()?;
            let op = h[0] & 0x0F;
            let len = (h[1] & 0x7F) as usize;
            let mut mask = [0u8; 4];
            s.read_exact(&mut mask).ok()?;
            let mut payload = vec![0u8; len];
            s.read_exact(&mut payload).ok()?;
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mask[i & 3];
            }
            Some((op, payload))
        };
        let send_server_frame = |s: &mut std::net::TcpStream, op: u8, payload: &[u8]| {
            let mut f = vec![0x80 | op, payload.len() as u8];
            f.extend_from_slice(payload);
            let _ = s.write_all(&f);
        };

        // Read text message & echo back.
        let (op1, p1) = read_client_frame(&mut sock).unwrap();
        assert_eq!(op1, 0x1);
        send_server_frame(&mut sock, 0x1, &p1);

        // Read binary message & echo back.
        let (op2, p2) = read_client_frame(&mut sock).unwrap();
        assert_eq!(op2, 0x2);
        send_server_frame(&mut sock, 0x2, &p2);

        // Send ping and expect pong back.
        send_server_frame(&mut sock, 0x9, b"ping");
        let (op3, p3) = read_client_frame(&mut sock).unwrap();
        assert_eq!(op3, 0xA);
        assert_eq!(p3, b"ping");
        pong_ok_srv.store(true, Ordering::Release);

        // Wait for close frame.
        let (op4, _) = read_client_frame(&mut sock).unwrap();
        assert_eq!(op4, 0x8);
    });

    let cap = Box::new(WsCapture {
        texts: Mutex::new(Vec::new()),
        bins: Mutex::new(Vec::new()),
        frags: Mutex::new(Vec::new()),
        closed: AtomicBool::new(false),
    });
    let cap_ptr = (&*cap as *const WsCapture).cast_mut().cast::<c_void>();

    unsafe {
        let mut ws = ptr::null_mut();
        assert_eq!(
            HCWebSocketCreate(
                &mut ws,
                Some(on_ws_text),
                Some(on_ws_bin),
                Some(on_ws_close),
                cap_ptr
            ),
            S_OK
        );
        let ws_dup = HCWebSocketDuplicateHandle(ws);
        assert_eq!(
            HCWebSocketSetBinaryMessageFragmentEventFunction(ws, Some(on_ws_frag)),
            S_OK
        );
        let mut frag_fn = None;
        let mut frag_ctx = ptr::null_mut();
        assert_eq!(
            HCWebSocketGetBinaryMessageFragmentEventFunction(ws, &mut frag_fn, &mut frag_ctx),
            S_OK
        );
        assert!(frag_fn.is_some());
        let (mut mfn, mut bfn, mut cfn, mut ectx) = (None, None, None, ptr::null_mut());
        assert_eq!(
            HCWebSocketGetEventFunctions(ws, &mut mfn, &mut bfn, &mut cfn, &mut ectx),
            S_OK
        );
        assert!(mfn.is_some() && bfn.is_some() && cfn.is_some());

        assert_eq!(
            HCWebSocketSetHeader(ws, c"X-WS".as_ptr(), c"1".as_ptr()),
            S_OK
        );
        let mut nh = 0u32;
        assert_eq!(HCWebSocketGetNumHeaders(ws, &mut nh), S_OK);
        assert_eq!(nh, 1);
        let mut hv: *const c_char = ptr::null();
        let mut hn: *const c_char = ptr::null();
        assert_eq!(HCWebSocketGetHeader(ws, c"X-WS".as_ptr(), &mut hv), S_OK);
        assert_eq!(CStr::from_ptr(hv).to_str().unwrap(), "1");
        assert_eq!(HCWebSocketGetHeaderAtIndex(ws, 0, &mut hn, &mut hv), S_OK);
        assert_eq!(HCWebSocketSetProxyUri(ws, c"http://proxy".as_ptr()), S_OK);
        let mut px: *const c_char = ptr::null();
        assert_eq!(HCWebSocketGetProxyUri(ws, &mut px), S_OK);
        assert_eq!(CStr::from_ptr(px).to_str().unwrap(), "http://proxy");
        assert_eq!(HCWebSocketSetMaxReceiveBufferSize(ws, 131_072), S_OK);

        // Verify custom WebSocket function getter/setter roundtrip.
        assert_eq!(
            HCSetWebSocketFunctions(None, None, None, None, ptr::null_mut()),
            S_OK
        );
        let (mut wf1, mut wf2, mut wf3, mut wf4, mut wctx) =
            (None, None, None, None, ptr::null_mut());
        assert_eq!(
            HCGetWebSocketFunctions(&mut wf1, &mut wf2, &mut wf3, &mut wf4, &mut wctx),
            S_OK
        );

        let rtok = HCAddWebSocketRoutedHandler(Some(on_ws_routed), ptr::null_mut());
        let ws_uri = CString::new(format!("ws://127.0.0.1:{port}/echo")).unwrap();
        let mut blk = KraitAsyncBlock::default();
        assert_eq!(
            HCWebSocketConnectAsync(ws_uri.as_ptr(), c"chat".as_ptr(), ws, &mut blk),
            S_OK
        );
        let mut conn_res = HCWebSocketConnectResult::default();
        assert_eq!(HCGetWebSocketConnectResult(&mut blk, &mut conn_res), S_OK);
        assert_eq!(conn_res.error_code, S_OK);
        assert_eq!(WS_ROUTED_COUNT.load(Ordering::Relaxed), 1);

        assert_eq!(
            HCWebSocketSendMessageAsync(ws, c"hello-ws".as_ptr(), &mut blk),
            S_OK
        );
        let mut send_res = HCWebSocketSendMessageResult::default();
        assert_eq!(
            HCGetWebSocketSendMessageResult(&mut blk, &mut send_res),
            S_OK
        );
        assert_eq!(send_res.error_code, S_OK);

        let bin_msg = [1u8, 2, 3, 4, 255];
        assert_eq!(
            HCWebSocketSendBinaryMessageAsync(ws, bin_msg.as_ptr(), bin_msg.len() as u32, &mut blk),
            S_OK
        );

        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if !cap.texts.lock().unwrap().is_empty()
                && !cap.bins.lock().unwrap().is_empty()
                && pong_ok.load(Ordering::Acquire)
            {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(pong_ok.load(Ordering::Acquire));
        assert_eq!(cap.texts.lock().unwrap().as_slice(), &["hello-ws"]);
        assert_eq!(cap.bins.lock().unwrap().as_slice(), &[bin_msg.to_vec()]);
        assert_eq!(cap.frags.lock().unwrap().len(), 1);
        assert!(cap.frags.lock().unwrap()[0].1);

        assert_eq!(HCWebSocketDisconnect(ws), S_OK);
        assert!(cap.closed.load(Ordering::Acquire));
        HCRemoveWebSocketRoutedHandler(rtok);
        assert_eq!(HCWebSocketCloseHandle(ws_dup), S_OK);
        assert_eq!(HCWebSocketCloseHandle(ws), S_OK);
    }
    srv.join().unwrap();
}

#[test]
fn defensive_null_args_and_invalid_handles() {
    unsafe {
        assert_eq!(HCHttpCallCreate(ptr::null_mut()), E_INVALIDARG);
        assert_eq!(HCHttpCallCloseHandle(ptr::null_mut()), E_INVALIDARG);
        assert_eq!(
            HCHttpCallPerformAsync(ptr::null_mut(), ptr::null_mut()),
            E_INVALIDARG
        );
        assert_eq!(HCMockCallCreate(ptr::null_mut()), E_INVALIDARG);
        assert_eq!(
            HCMockAddMock(ptr::null_mut(), ptr::null(), ptr::null(), ptr::null(), 0),
            E_INVALIDARG
        );
        assert_eq!(
            HCWebSocketCreate(ptr::null_mut(), None, None, None, ptr::null_mut()),
            E_INVALIDARG
        );
        assert_eq!(HCWebSocketDisconnect(ptr::null_mut()), E_INVALIDARG);
        assert_eq!(HCGetLibVersion(ptr::null_mut()), E_INVALIDARG);
        assert_eq!(HCSettingsGetTraceLevel(ptr::null_mut()), E_INVALIDARG);
    }
}

#[test]
fn websocket_handshake_timeout_does_not_hang() {
    let _g = global_lock().lock().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = thread::spawn(move || {
        if let Ok((sock, _)) = listener.accept() {
            thread::sleep(Duration::from_millis(600));
            drop(sock);
        }
    });

    std::env::set_var("KRAIT_WS_HANDSHAKE_TIMEOUT_MS", "250");
    let start = Instant::now();
    unsafe {
        let mut ws = ptr::null_mut();
        assert_eq!(
            HCWebSocketCreate(&mut ws, None, None, None, ptr::null_mut()),
            S_OK
        );
        let uri = CString::new(format!("ws://127.0.0.1:{port}/stall")).unwrap();
        let mut blk = KraitAsyncBlock::default();
        assert_eq!(
            HCWebSocketConnectAsync(uri.as_ptr(), ptr::null(), ws, &mut blk),
            S_OK
        );
        let mut res = HCWebSocketConnectResult::default();
        assert_eq!(HCGetWebSocketConnectResult(&mut blk, &mut res), S_OK);
        assert_eq!(res.error_code, E_FAIL);
        assert_eq!(HCWebSocketCloseHandle(ws), S_OK);
    }
    std::env::remove_var("KRAIT_WS_HANDSHAKE_TIMEOUT_MS");
    assert!(start.elapsed() < Duration::from_secs(2));
    srv.join().unwrap();
}

#[test]
fn websocket_rejects_non_101_response_containing_101_in_header() {
    let _g = global_lock().lock().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let req = String::from_utf8_lossy(&read_http_req(&mut sock)).into_owned();
        let key = req
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case("sec-websocket-key")
                    .then(|| v.trim().to_owned())
            })
            .unwrap();
        let accept = compute_ws_accept_key(&key);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: 101\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        let _ = sock.write_all(resp.as_bytes());
    });

    unsafe {
        let mut ws = ptr::null_mut();
        assert_eq!(
            HCWebSocketCreate(&mut ws, None, None, None, ptr::null_mut()),
            S_OK
        );
        let uri = CString::new(format!("ws://127.0.0.1:{port}/bad")).unwrap();
        let mut blk = KraitAsyncBlock::default();
        assert_eq!(
            HCWebSocketConnectAsync(uri.as_ptr(), ptr::null(), ws, &mut blk),
            S_OK
        );
        let mut res = HCWebSocketConnectResult::default();
        assert_eq!(HCGetWebSocketConnectResult(&mut blk, &mut res), S_OK);
        assert_eq!(res.error_code, E_FAIL);
        assert_eq!(HCWebSocketCloseHandle(ws), S_OK);
    }
    srv.join().unwrap();
}

extern "win64" fn mock_mutate_cb(
    mock: *mut c_void,
    _method: *const c_char,
    _uri: *const c_char,
    _body: *const u8,
    _size: u32,
    _ctx: *mut c_void,
) {
    unsafe {
        HCMockResponseSetStatusCode(mock, 209);
        let msg = b"mutated";
        HCMockResponseSetResponseBodyBytes(mock, msg.as_ptr(), msg.len() as u32);
    }
}

#[test]
fn libhttpclient_hardening_regressions() {
    let _g = global_lock().lock().unwrap();
    assert_eq!(std::mem::size_of::<HCWebSocketConnectResult>(), 16);
    assert_eq!(std::mem::size_of::<HCWebSocketSendMessageResult>(), 16);

    unsafe {
        assert_eq!(HCInitialize(ptr::null()), S_OK);
        let mut call = ptr::null_mut();
        assert_eq!(HCHttpCallCreate(&mut call), S_OK);
        // Empty request body returns NULL rather than non-null dangling pointer.
        let mut rbp: *const u8 = std::ptr::dangling();
        let mut rbl = 99u32;
        assert_eq!(
            HCHttpCallRequestGetRequestBodyBytes(call, &mut rbp, &mut rbl),
            S_OK
        );
        assert!(rbp.is_null());
        assert_eq!(rbl, 0);

        // Short response buffer returns E_INVALIDARG and reports required size.
        assert_eq!(
            HCHttpCallResponseSetResponseBodyBytes(call, b"abcdef".as_ptr(), 6),
            S_OK
        );
        let mut small = [0u8; 2];
        let mut used = 0usize;
        assert_eq!(
            HCHttpCallResponseGetResponseBodyBytes(call, 2, small.as_mut_ptr(), &mut used),
            E_INVALIDARG
        );
        assert_eq!(used, 6);

        // Mock matched callback receives a live handle even after caller closes handle.
        let mut mock = ptr::null_mut();
        assert_eq!(HCMockCallCreate(&mut mock), S_OK);
        assert_eq!(HCMockResponseSetStatusCode(mock, 500), S_OK);
        assert_eq!(
            HCMockSetMockMatchedCallback(mock, Some(mock_mutate_cb), ptr::null_mut()),
            S_OK
        );
        assert_eq!(
            HCMockAddMock(
                mock,
                c"GET".as_ptr(),
                c"https://mock.local/live".as_ptr(),
                ptr::null(),
                0
            ),
            S_OK
        );
        assert_eq!(HCMockCallCloseHandle(mock), S_OK);

        assert_eq!(
            HCHttpCallRequestSetUrl(call, c"GET".as_ptr(), c"https://mock.local/live".as_ptr()),
            S_OK
        );
        let mut blk = KraitAsyncBlock::default();
        assert_eq!(HCHttpCallPerformAsync(call, &mut blk), S_OK);
        let mut sc = 0u32;
        assert_eq!(HCHttpCallResponseGetStatusCode(call, &mut sc), S_OK);
        assert_eq!(sc, 209);
        let mut rs: *const c_char = ptr::null();
        assert_eq!(HCHttpCallResponseGetResponseString(call, &mut rs), S_OK);
        assert_eq!(CStr::from_ptr(rs).to_str().unwrap(), "mutated");

        HCMockClearMocks();
        HCHttpCallCloseHandle(call);
        HCCleanup();
    }
}

#[test]
fn websocket_rejects_oversized_frame_without_oom() {
    let _g = global_lock().lock().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let req = String::from_utf8_lossy(&read_http_req(&mut sock)).into_owned();
        let key = req
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case("sec-websocket-key")
                    .then(|| v.trim().to_owned())
            })
            .unwrap();
        let accept = compute_ws_accept_key(&key);
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        sock.write_all(resp.as_bytes()).unwrap();
        // Binary frame header declaring 256 MiB payload (> max_recv_buf cap).
        let mut frame = [0u8; 10];
        frame[0] = 0x82;
        frame[1] = 127;
        frame[2..10].copy_from_slice(&(0x1000_0000u64).to_be_bytes());
        let _ = sock.write_all(&frame);
        thread::sleep(Duration::from_millis(80));
    });

    unsafe {
        let mut ws = ptr::null_mut();
        assert_eq!(
            HCWebSocketCreate(&mut ws, None, None, None, ptr::null_mut()),
            S_OK
        );
        let uri = CString::new(format!("ws://127.0.0.1:{port}/huge")).unwrap();
        let mut blk = KraitAsyncBlock::default();
        assert_eq!(
            HCWebSocketConnectAsync(uri.as_ptr(), ptr::null(), ws, &mut blk),
            S_OK
        );
        thread::sleep(Duration::from_millis(120));
        assert_eq!(HCWebSocketCloseHandle(ws), S_OK);
    }
    srv.join().unwrap();
}

static LAST_MOCK_CB_PTR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static LAST_WS_CLOSE_COUNT: AtomicU32 = AtomicU32::new(0);

extern "win64" fn record_mock_ptr(
    mock_call: *mut c_void,
    _method: *const c_char,
    _uri: *const c_char,
    _body: *const u8,
    _size: u32,
    _ctx: *mut c_void,
) {
    LAST_MOCK_CB_PTR.store(mock_call as usize, Ordering::SeqCst);
}

extern "win64" fn fail_write_fn(
    _call: *mut c_void,
    _bytes: *const u8,
    _size: usize,
    _ctx: *mut c_void,
) -> i32 {
    E_FAIL
}

extern "win64" fn count_ws_close(_ws: *mut c_void, _status: u32, _ctx: *mut c_void) {
    LAST_WS_CLOSE_COUNT.fetch_add(1, Ordering::SeqCst);
}

extern "win64" fn dummy_req_read(
    _call: *mut c_void,
    _offset: usize,
    _bytes_to_read: usize,
    _ctx: *mut c_void,
    _dest: *mut u8,
    _bytes_written: *mut usize,
) -> i32 {
    S_OK
}

#[test]
fn libhttpclient_abi_handle_identity_errors_and_ws_close_dedup() {
    let _g = global_lock().lock().unwrap();
    LAST_MOCK_CB_PTR.store(0, Ordering::SeqCst);
    LAST_WS_CLOSE_COUNT.store(0, Ordering::SeqCst);
    unsafe {
        assert_eq!(HCInitialize(ptr::null()), S_OK);

        // 1. Mock handle identity matches callback pointer, dup returns same pointer,
        //    and failing response write callback propagates into async completion status.
        let mut mock = ptr::null_mut();
        assert_eq!(HCMockCallCreate(&mut mock), S_OK);
        let mock_dup = HCMockCallDuplicateHandle(mock);
        assert_eq!(mock_dup, mock);
        assert_eq!(HCMockResponseSetStatusCode(mock, 200), S_OK);
        assert_eq!(
            HCMockResponseSetResponseBodyBytes(mock, b"abc".as_ptr(), 3),
            S_OK
        );
        assert_eq!(
            HCMockSetMockMatchedCallback(mock, Some(record_mock_ptr), ptr::null_mut()),
            S_OK
        );
        assert_eq!(
            HCMockAddMock(
                mock,
                c"GET".as_ptr(),
                c"https://id.local/test".as_ptr(),
                ptr::null(),
                0
            ),
            S_OK
        );

        let mut call = ptr::null_mut();
        assert_eq!(HCHttpCallCreate(&mut call), S_OK);
        assert_eq!(
            HCHttpCallRequestSetUrl(call, c"GET".as_ptr(), c"https://id.local/test".as_ptr()),
            S_OK
        );
        assert_eq!(
            HCHttpCallResponseSetResponseBodyWriteFunction(
                call,
                Some(fail_write_fn),
                ptr::null_mut()
            ),
            S_OK
        );
        let mut blk = KraitAsyncBlock::default();
        assert_eq!(HCHttpCallPerformAsync(call, &mut blk), S_OK);
        assert_eq!(LAST_MOCK_CB_PTR.load(Ordering::SeqCst), mock as usize);
        assert_eq!(blk.status, E_FAIL);

        // 2. SetRequestBodyBytes clears prior req_read_fn; usize::MAX lengths rejected.
        assert_eq!(
            HCHttpCallRequestSetRequestBodyReadFunction(
                call,
                Some(dummy_req_read),
                16,
                ptr::null_mut()
            ),
            S_OK
        );
        assert_eq!(
            HCHttpCallRequestSetRequestBodyBytes(call, b"hi".as_ptr(), 2),
            S_OK
        );
        let mut rfn = None;
        assert_eq!(
            HCHttpCallRequestGetRequestBodyReadFunction(
                call,
                &mut rfn,
                ptr::null_mut(),
                ptr::null_mut()
            ),
            S_OK
        );
        assert!(rfn.is_none());
        assert_eq!(
            HCHttpCallResponseSetHeaderWithLength(
                call,
                c"X-A".as_ptr(),
                usize::MAX,
                c"1".as_ptr(),
                1
            ),
            E_INVALIDARG
        );
        assert_eq!(
            HCHttpCallResponseSetResponseBodyBytes(call, b"x".as_ptr(), usize::MAX),
            E_INVALIDARG
        );

        assert_eq!(HCMockCallCloseHandle(mock_dup), S_OK);
        assert_eq!(HCMockCallCloseHandle(mock), S_OK);
        assert_eq!(HCHttpCallCloseHandle(call), S_OK);

        // 3. WebSocket dup returns identical pointer; disconnect on never-connected does not fire close_fn.
        let mut ws = ptr::null_mut();
        assert_eq!(
            HCWebSocketCreate(&mut ws, None, None, Some(count_ws_close), ptr::null_mut()),
            S_OK
        );
        let ws_dup = HCWebSocketDuplicateHandle(ws);
        assert_eq!(ws_dup, ws);
        assert_eq!(HCWebSocketDisconnect(ws), S_OK);
        assert_eq!(HCWebSocketDisconnect(ws), S_OK);
        assert_eq!(LAST_WS_CLOSE_COUNT.load(Ordering::SeqCst), 0);
        assert_eq!(HCWebSocketCloseHandle(ws_dup), S_OK);
        assert_eq!(HCWebSocketCloseHandle(ws), S_OK);

        HCCleanup();
    }
}

#[test]
fn returned_pointers_remain_stable_across_mutations() {
    let _g = global_lock().lock().unwrap();
    unsafe {
        assert_eq!(HCInitialize(ptr::null()), S_OK);
        let mut call = ptr::null_mut();
        assert_eq!(HCHttpCallCreate(&mut call), S_OK);

        assert_eq!(
            HCHttpCallRequestSetUrl(call, c"GET".as_ptr(), c"https://first.example/a".as_ptr()),
            S_OK
        );
        let mut url_v1: *const c_char = ptr::null();
        assert_eq!(HCHttpCallGetRequestUrl(call, &mut url_v1), S_OK);

        assert_eq!(
            HCHttpCallRequestSetHeader(call, c"X-Key".as_ptr(), c"val-one".as_ptr(), false),
            S_OK
        );
        let mut hdr_v1: *const c_char = ptr::null();
        assert_eq!(
            HCHttpCallRequestGetHeader(call, c"X-Key".as_ptr(), &mut hdr_v1),
            S_OK
        );

        let body1 = b"first-body";
        assert_eq!(
            HCHttpCallRequestSetRequestBodyBytes(call, body1.as_ptr(), body1.len() as u32),
            S_OK
        );
        let mut body_v1: *const u8 = ptr::null();
        let mut body_v1_len = 0u32;
        assert_eq!(
            HCHttpCallRequestGetRequestBodyBytes(call, &mut body_v1, &mut body_v1_len),
            S_OK
        );

        // Overwrite URL, header, and request body; previously returned pointers must stay valid.
        assert_eq!(
            HCHttpCallRequestSetUrl(call, c"POST".as_ptr(), c"https://second.example/b".as_ptr()),
            S_OK
        );
        assert_eq!(
            HCHttpCallRequestSetHeader(call, c"X-Key".as_ptr(), c"val-two".as_ptr(), false),
            S_OK
        );
        let body2 = b"second-much-longer-body";
        assert_eq!(
            HCHttpCallRequestSetRequestBodyBytes(call, body2.as_ptr(), body2.len() as u32),
            S_OK
        );

        assert_eq!(
            CStr::from_ptr(url_v1).to_str().unwrap(),
            "https://first.example/a"
        );
        assert_eq!(CStr::from_ptr(hdr_v1).to_str().unwrap(), "val-one");
        assert_eq!(
            std::slice::from_raw_parts(body_v1, body_v1_len as usize),
            body1
        );
        assert_eq!(HCHttpCallCloseHandle(call), S_OK);

        let mut ws = ptr::null_mut();
        assert_eq!(
            HCWebSocketCreate(&mut ws, None, None, None, ptr::null_mut()),
            S_OK
        );
        assert_eq!(
            HCWebSocketSetHeader(ws, c"X-Ws".as_ptr(), c"old".as_ptr()),
            S_OK
        );
        let mut ws_hdr_v1: *const c_char = ptr::null();
        assert_eq!(
            HCWebSocketGetHeader(ws, c"X-Ws".as_ptr(), &mut ws_hdr_v1),
            S_OK
        );
        assert_eq!(
            HCWebSocketSetProxyUri(ws, c"http://old-proxy".as_ptr()),
            S_OK
        );
        let mut ws_proxy_v1: *const c_char = ptr::null();
        assert_eq!(HCWebSocketGetProxyUri(ws, &mut ws_proxy_v1), S_OK);

        assert_eq!(
            HCWebSocketSetHeader(ws, c"X-Ws".as_ptr(), c"new".as_ptr()),
            S_OK
        );
        assert_eq!(
            HCWebSocketSetProxyUri(ws, c"http://new-proxy".as_ptr()),
            S_OK
        );

        assert_eq!(CStr::from_ptr(ws_hdr_v1).to_str().unwrap(), "old");
        assert_eq!(
            CStr::from_ptr(ws_proxy_v1).to_str().unwrap(),
            "http://old-proxy"
        );
        assert_eq!(HCWebSocketCloseHandle(ws), S_OK);
        HCCleanup();
    }
}
