// SPDX-License-Identifier: GPL-3.0-only

use krait_abi::{KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_SUCCESS};
use krait_gameinput::{
    GameInputCreate, GameInputCreateDispatcher, GameInputDispatchEvents,
    GameInputEnumerateEvdevDevices, GameInputGetCurrentGamepadReading,
    GameInputGetCurrentKeyboardReading, GameInputGetCurrentMouseReading, GameInputGetDeviceInfo,
    GameInputProbeBackendName, GameInputRegisterDeviceCallback, GameInputRegisterReadingCallback,
    GameInputRelease, GameInputReleaseDispatcher, GameInputSetRumbleState,
    GameInputUnregisterDeviceCallback, GameInputUnregisterReadingCallback,
    KraitGameInputDeviceInfo, KraitGameInputDispatcherHandle, KraitGameInputHandle,
    KraitGamepadState, KraitKeyboardState, KraitMouseState, KraitRumbleParams, VirtualGamepad,
    KRAIT_BTN_A, KRAIT_BTN_SHARE, KRAIT_GAMEINPUT_KIND_GAMEPAD, KRAIT_GAMEINPUT_KIND_KEYBOARD,
    KRAIT_GAMEINPUT_KIND_MOUSE,
};
use krait_xcurl::{
    KraitCurlEasyCleanup, KraitCurlEasyGetInfoLong, KraitCurlEasyInit, KraitCurlEasyPerform,
    KraitCurlEasySetOptLong, KraitCurlEasySetOptPtr, KraitCurlGlobalCleanup, KraitCurlGlobalInit,
    KraitCurlProbeTlsContext, KraitCurlSlistAppend, KraitCurlSlistFreeAll,
    KRAIT_CURLINFO_RESPONSE_CODE, KRAIT_CURLOPT_FOLLOWLOCATION, KRAIT_CURLOPT_HTTPHEADER,
    KRAIT_CURLOPT_POST, KRAIT_CURLOPT_POSTFIELDS, KRAIT_CURLOPT_TIMEOUT_MS, KRAIT_CURLOPT_URL,
    KRAIT_CURLOPT_WRITEDATA, KRAIT_CURLOPT_WRITEFUNCTION,
};
use krait_xgameruntime::{
    KraitAsyncBlock, KraitConnectivityHint, KraitGameSaveBlobInfo, KraitGameSaveContainerHandle,
    KraitGameSaveContainerInfo, KraitGameSaveProviderHandle, KraitGameSaveUpdateHandle,
    KraitStoreContextHandle, KraitStoreLicense, KraitStoreProductInfo, KraitTaskQueueHandle,
    KraitUserHandle, XAsyncGetStatus, XGameRuntimeInitialize, XGameRuntimeUninitialize,
    XGameSaveCloseContainer, XGameSaveCloseProvider, XGameSaveCloseUpdate,
    XGameSaveCreateContainer, XGameSaveCreateUpdate, XGameSaveEnumerateBlobInfo,
    XGameSaveEnumerateContainerInfo, XGameSaveGetRemainingQuota, XGameSaveInitializeProvider,
    XGameSaveReadBlobData, XGameSaveSubmitBlobDelete, XGameSaveSubmitBlobWrite,
    XGameSaveSubmitUpdate, XNetworkingGetConnectivityHint, XStoreCloseContext, XStoreCreateContext,
    XStoreEnumerateProductsAsync, XStoreEnumerateProductsResult, XStoreQueryGameLicenseAsync,
    XStoreQueryGameLicenseResult, XTaskQueueCloseHandle, XTaskQueueCreate, XTaskQueueDispatch,
    XTaskQueueSubmitCallback, XUserAddAsync, XUserAddResult, XUserCloseHandle, XUserGetGamertag,
    XUserGetId, XUserGetLocale, XUserGetState, XUserGetTokenAndSignatureAsync,
    XUserGetTokenAndSignatureResult, KRAIT_NETWORK_INIT_INITIALIZED,
    KRAIT_TASK_QUEUE_DISPATCH_MANUAL, KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL,
    KRAIT_TASK_QUEUE_PORT_COMPLETION, KRAIT_TASK_QUEUE_PORT_WORK, KRAIT_USER_STATE_SIGNED_IN,
};
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::ptr;
use std::sync::atomic::{AtomicI32, Ordering};
use std::thread;

extern "win64" fn on_task_ran(ctx: *mut c_void, canceled: u32) {
    if canceled == 0 && !ctx.is_null() {
        unsafe {
            (*ctx.cast::<AtomicI32>()).fetch_add(1, Ordering::Relaxed);
        }
    }
}

extern "win64" fn on_http_write(
    data: *const c_char,
    size: u64,
    nmemb: u64,
    userdata: *mut c_void,
) -> u64 {
    let total = (size * nmemb) as usize;
    unsafe {
        let out = &mut *userdata.cast::<Vec<u8>>();
        out.extend_from_slice(std::slice::from_raw_parts(data.cast::<u8>(), total));
    }
    total as u64
}

#[derive(Default)]
struct DeviceCbState {
    last_id: u32,
    connects: i32,
    disconnects: i32,
}

extern "win64" fn on_device_event(_token: u64, ctx: *mut c_void, device_id: u32, connected: u32) {
    unsafe {
        let st = &mut *ctx.cast::<DeviceCbState>();
        st.last_id = device_id;
        if connected != 0 {
            st.connects += 1;
        } else {
            st.disconnects += 1;
        }
    }
}

#[derive(Default)]
struct ReadingCbState {
    count: u32,
    last_kind: u32,
}

extern "win64" fn on_reading_event(
    _token: u64,
    ctx: *mut c_void,
    _device_id: u32,
    kind: u32,
    _ts: u64,
) {
    unsafe {
        let st = &mut *ctx.cast::<ReadingCbState>();
        st.count += 1;
        st.last_kind = kind;
    }
}

unsafe fn test_game_runtime() {
    let tmp = std::env::temp_dir().join(format!("krait_gdk_rs_unit_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("save")).unwrap();
    fs::create_dir_all(tmp.join("profile")).unwrap();
    fs::create_dir_all(tmp.join("game").join("DLC").join("pack1")).unwrap();

    std::env::set_var("KRAIT_OFFLINE", "1");
    std::env::set_var("KRAIT_SAVE_DIR", tmp.join("save"));
    std::env::set_var("KRAIT_PROFILE_DIR", tmp.join("profile"));
    std::env::set_var("KRAIT_GAME_DIR", tmp.join("game"));

    assert_eq!(XGameRuntimeInitialize(), KRAIT_STATUS_SUCCESS);

    let mut queue: KraitTaskQueueHandle = ptr::null_mut();
    assert_eq!(
        XTaskQueueCreate(
            KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL,
            KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
            &mut queue
        ),
        KRAIT_STATUS_SUCCESS
    );
    let work_count = AtomicI32::new(0);
    let comp_count = AtomicI32::new(0);
    assert_eq!(
        XTaskQueueSubmitCallback(
            queue,
            KRAIT_TASK_QUEUE_PORT_WORK,
            (&work_count as *const AtomicI32).cast_mut().cast(),
            Some(on_task_ran)
        ),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(
        XTaskQueueSubmitCallback(
            queue,
            KRAIT_TASK_QUEUE_PORT_COMPLETION,
            (&comp_count as *const AtomicI32).cast_mut().cast(),
            Some(on_task_ran)
        ),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(
        XTaskQueueDispatch(queue, KRAIT_TASK_QUEUE_PORT_COMPLETION, 500),
        1
    );
    XTaskQueueCloseHandle(queue);
    assert_eq!(work_count.load(Ordering::Relaxed), 1);
    assert_eq!(comp_count.load(Ordering::Relaxed), 1);

    let mut user_async = KraitAsyncBlock::default();
    assert_eq!(XUserAddAsync(0, &mut user_async), KRAIT_STATUS_SUCCESS);
    assert_eq!(XAsyncGetStatus(&mut user_async, 1), KRAIT_STATUS_SUCCESS);
    let mut user: KraitUserHandle = ptr::null_mut();
    assert_eq!(
        XUserAddResult(&mut user_async, &mut user),
        KRAIT_STATUS_SUCCESS
    );
    let mut xuid = 0u64;
    assert_eq!(XUserGetId(user, &mut xuid), KRAIT_STATUS_SUCCESS);
    assert_ne!(xuid, 0);

    let mut gt = [0 as c_char; 64];
    let mut used = 0u64;
    assert_eq!(
        XUserGetGamertag(user, gt.as_mut_ptr(), gt.len() as u64, &mut used),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(CStr::from_ptr(gt.as_ptr()).to_str().unwrap(), "KraitPlayer");

    let mut state = 99u32;
    assert_eq!(XUserGetState(user, &mut state), KRAIT_STATUS_SUCCESS);
    assert_eq!(state, KRAIT_USER_STATE_SIGNED_IN);

    let mut locale = [0 as c_char; 32];
    assert_eq!(
        XUserGetLocale(user, locale.as_mut_ptr(), locale.len() as u64, &mut used),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(CStr::from_ptr(locale.as_ptr()).to_str().unwrap(), "en-US");

    let mut tok_async = KraitAsyncBlock::default();
    let get = CString::new("GET").unwrap();
    let url = CString::new("https://example.org").unwrap();
    assert_eq!(
        XUserGetTokenAndSignatureAsync(user, get.as_ptr(), url.as_ptr(), &mut tok_async),
        KRAIT_STATUS_SUCCESS
    );
    let mut tok_buf = [0 as c_char; 128];
    assert_eq!(
        XUserGetTokenAndSignatureResult(
            &mut tok_async,
            tok_buf.as_mut_ptr(),
            tok_buf.len() as u64,
            &mut used
        ),
        KRAIT_STATUS_SUCCESS
    );
    assert!(CStr::from_ptr(tok_buf.as_ptr())
        .to_str()
        .unwrap()
        .contains("offline"));
    assert!(tmp.join("profile").join("profile.json").is_file());

    // XGameSave atomic write, read, enumerate, delete, and quota.
    let scid = CString::new("00000000-0000-0000-0000-000000000001").unwrap();
    let slot0 = CString::new("slot0").unwrap();
    let slot0_disp = CString::new("Slot 0").unwrap();
    let state_bin = CString::new("state.bin").unwrap();
    let state_pfx = CString::new("state").unwrap();
    let del_disp = CString::new("Delete").unwrap();
    let payload = b"KRAIT_SAVE_PAYLOAD_V1";

    let mut provider: KraitGameSaveProviderHandle = ptr::null_mut();
    assert_eq!(
        XGameSaveInitializeProvider(user, scid.as_ptr(), 0, &mut provider),
        KRAIT_STATUS_SUCCESS
    );
    let mut container: KraitGameSaveContainerHandle = ptr::null_mut();
    assert_eq!(
        XGameSaveCreateContainer(provider, slot0.as_ptr(), &mut container),
        KRAIT_STATUS_SUCCESS
    );
    let mut update: KraitGameSaveUpdateHandle = ptr::null_mut();
    assert_eq!(
        XGameSaveCreateUpdate(container, slot0_disp.as_ptr(), &mut update),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(
        XGameSaveSubmitBlobWrite(
            update,
            state_bin.as_ptr(),
            payload.as_ptr(),
            payload.len() as u64
        ),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(XGameSaveSubmitUpdate(update), KRAIT_STATUS_SUCCESS);
    XGameSaveCloseUpdate(update);

    let mut read_buf = [0u8; 64];
    let mut bytes_read = 0u64;
    assert_eq!(
        XGameSaveReadBlobData(
            container,
            state_bin.as_ptr(),
            read_buf.as_mut_ptr(),
            read_buf.len() as u64,
            &mut bytes_read
        ),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(bytes_read as usize, payload.len());
    assert_eq!(&read_buf[..payload.len()], payload);

    let mut remaining = 0i64;
    assert_eq!(
        XGameSaveGetRemainingQuota(provider, &mut remaining),
        KRAIT_STATUS_SUCCESS
    );
    assert!(remaining > 0);

    let mut cinfo = [KraitGameSaveContainerInfo::default(); 4];
    let mut ccount = 0u32;
    assert_eq!(
        XGameSaveEnumerateContainerInfo(provider, ptr::null(), cinfo.as_mut_ptr(), 4, &mut ccount),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(ccount, 1);
    assert_eq!(
        CStr::from_ptr(cinfo[0].name.as_ptr()).to_str().unwrap(),
        "slot0"
    );
    assert_eq!(cinfo[0].blob_count, 1);

    let mut binfo = [KraitGameSaveBlobInfo::default(); 4];
    let mut bcount = 0u32;
    assert_eq!(
        XGameSaveEnumerateBlobInfo(
            container,
            state_pfx.as_ptr(),
            binfo.as_mut_ptr(),
            4,
            &mut bcount
        ),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(bcount, 1);
    assert_eq!(
        CStr::from_ptr(binfo[0].name.as_ptr()).to_str().unwrap(),
        "state.bin"
    );
    assert_eq!(binfo[0].size, payload.len() as u64);

    let mut del_upd: KraitGameSaveUpdateHandle = ptr::null_mut();
    assert_eq!(
        XGameSaveCreateUpdate(container, del_disp.as_ptr(), &mut del_upd),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(
        XGameSaveSubmitBlobDelete(del_upd, state_bin.as_ptr()),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(XGameSaveSubmitUpdate(del_upd), KRAIT_STATUS_SUCCESS);
    XGameSaveCloseUpdate(del_upd);
    assert_eq!(
        XGameSaveReadBlobData(
            container,
            state_bin.as_ptr(),
            read_buf.as_mut_ptr(),
            read_buf.len() as u64,
            &mut bytes_read
        ),
        KRAIT_STATUS_NOT_FOUND
    );

    XGameSaveCloseContainer(container);
    XGameSaveCloseProvider(provider);

    // XStore license and local DLC discovery.
    let mut store: KraitStoreContextHandle = ptr::null_mut();
    assert_eq!(XStoreCreateContext(user, &mut store), KRAIT_STATUS_SUCCESS);
    let mut lic_async = KraitAsyncBlock::default();
    assert_eq!(
        XStoreQueryGameLicenseAsync(store, &mut lic_async),
        KRAIT_STATUS_SUCCESS
    );
    let mut lic = KraitStoreLicense::default();
    assert_eq!(
        XStoreQueryGameLicenseResult(&mut lic_async, &mut lic),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(lic.is_active, 1);
    assert_eq!(lic.is_trial, 0);
    assert_eq!(lic.dlc_count, 1);

    let mut prod_async = KraitAsyncBlock::default();
    assert_eq!(
        XStoreEnumerateProductsAsync(store, &mut prod_async),
        KRAIT_STATUS_SUCCESS
    );
    let mut prods = [KraitStoreProductInfo::default(); 4];
    let mut prod_count = 0u32;
    assert_eq!(
        XStoreEnumerateProductsResult(&mut prod_async, prods.as_mut_ptr(), 4, &mut prod_count),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(prod_count, 2);
    assert_eq!(prods[0].is_base_game, 1);
    assert_eq!(
        CStr::from_ptr(prods[1].store_id.as_ptr()).to_str().unwrap(),
        "pack1"
    );
    XStoreCloseContext(store);

    // XNetworking offline hint.
    let mut hint = KraitConnectivityHint::default();
    assert_eq!(
        XNetworkingGetConnectivityHint(&mut hint),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(hint.network_initialized, KRAIT_NETWORK_INIT_INITIALIZED);
    assert_eq!(hint.is_offline_mode, 1);

    XUserCloseHandle(user);
    XGameRuntimeUninitialize();
    let _ = fs::remove_dir_all(&tmp);
}

unsafe fn test_xcurl_loopback_and_tls() {
    assert_eq!(KraitCurlGlobalInit(0), 0);
    assert_eq!(KraitCurlProbeTlsContext(), 1);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut req = [0u8; 1024];
        let _ = sock.read(&mut req);
        let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nkrait-ok";
        sock.write_all(resp).unwrap();
    });

    let h = KraitCurlEasyInit();
    assert!(!h.is_null());
    let url = CString::new(format!("http://127.0.0.1:{port}/ping")).unwrap();
    let mut body = Vec::<u8>::new();
    assert_eq!(
        KraitCurlEasySetOptPtr(h, KRAIT_CURLOPT_URL, url.as_ptr().cast_mut().cast()),
        0
    );
    assert_eq!(
        KraitCurlEasySetOptPtr(
            h,
            KRAIT_CURLOPT_WRITEFUNCTION,
            on_http_write as *const () as *mut c_void
        ),
        0
    );
    assert_eq!(
        KraitCurlEasySetOptPtr(
            h,
            KRAIT_CURLOPT_WRITEDATA,
            (&mut body as *mut Vec<u8>).cast()
        ),
        0
    );
    assert_eq!(
        KraitCurlEasySetOptLong(h, KRAIT_CURLOPT_TIMEOUT_MS, 5000),
        0
    );
    assert_eq!(KraitCurlEasyPerform(h), 0);
    let mut code = 0i64;
    assert_eq!(
        KraitCurlEasyGetInfoLong(h, KRAIT_CURLINFO_RESPONSE_CODE, &mut code),
        0
    );
    assert_eq!(code, 200);
    assert_eq!(body, b"krait-ok");
    KraitCurlEasyCleanup(h);
    server.join().unwrap();

    // Test POST with custom header, 302 redirect, and chunked body decoding.
    let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
    let port2 = listener2.local_addr().unwrap().port();
    let server2 = thread::spawn(move || {
        let mut captured = String::new();
        for i in 0..2 {
            let (mut sock, _) = listener2.accept().unwrap();
            let mut req = [0u8; 2048];
            let n = sock.read(&mut req).unwrap_or(0);
            if i == 0 {
                captured = String::from_utf8_lossy(&req[..n]).into_owned();
                let redir = b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                sock.write_all(redir).unwrap();
            } else {
                let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
                sock.write_all(chunked).unwrap();
            }
        }
        captured
    });

    let h2 = KraitCurlEasyInit();
    let hdr_val = CString::new("X-Krait-Test: yes").unwrap();
    let hdrs = KraitCurlSlistAppend(ptr::null_mut(), hdr_val.as_ptr());
    let url2 = CString::new(format!("http://127.0.0.1:{port2}/start")).unwrap();
    let post_data = CString::new("a=1").unwrap();
    let mut body2 = Vec::<u8>::new();

    assert_eq!(
        KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_URL, url2.as_ptr().cast_mut().cast()),
        0
    );
    assert_eq!(KraitCurlEasySetOptLong(h2, KRAIT_CURLOPT_POST, 1), 0);
    assert_eq!(
        KraitCurlEasySetOptPtr(
            h2,
            KRAIT_CURLOPT_POSTFIELDS,
            post_data.as_ptr().cast_mut().cast()
        ),
        0
    );
    assert_eq!(
        KraitCurlEasySetOptPtr(h2, KRAIT_CURLOPT_HTTPHEADER, hdrs.cast()),
        0
    );
    assert_eq!(
        KraitCurlEasySetOptLong(h2, KRAIT_CURLOPT_FOLLOWLOCATION, 1),
        0
    );
    assert_eq!(
        KraitCurlEasySetOptPtr(
            h2,
            KRAIT_CURLOPT_WRITEFUNCTION,
            on_http_write as *const () as *mut c_void
        ),
        0
    );
    assert_eq!(
        KraitCurlEasySetOptPtr(
            h2,
            KRAIT_CURLOPT_WRITEDATA,
            (&mut body2 as *mut Vec<u8>).cast()
        ),
        0
    );
    assert_eq!(KraitCurlEasyPerform(h2), 0);
    assert_eq!(
        KraitCurlEasyGetInfoLong(h2, KRAIT_CURLINFO_RESPONSE_CODE, &mut code),
        0
    );
    assert_eq!(code, 200);
    assert_eq!(body2, b"hello world");
    KraitCurlSlistFreeAll(hdrs);
    KraitCurlEasyCleanup(h2);

    let captured_req = server2.join().unwrap();
    assert!(captured_req.contains("POST /start"));
    assert!(captured_req.contains("X-Krait-Test: yes"));
    assert!(captured_req.contains("a=1"));

    KraitCurlGlobalCleanup();
}

unsafe fn test_game_input() {
    let mut gi: KraitGameInputHandle = ptr::null_mut();
    assert_eq!(GameInputCreate(&mut gi), KRAIT_STATUS_SUCCESS);

    let mut cb_state = DeviceCbState::default();
    let mut token = 0u64;
    assert_eq!(
        GameInputRegisterDeviceCallback(
            gi,
            (&mut cb_state as *mut DeviceCbState).cast(),
            Some(on_device_event),
            &mut token
        ),
        KRAIT_STATUS_SUCCESS
    );

    let dev_id = VirtualGamepad::attach();
    assert_eq!(cb_state.connects, 1);
    assert_eq!(cb_state.last_id, dev_id);

    VirtualGamepad::set_deadzone(0.10);
    VirtualGamepad::inject_state(
        dev_id,
        KraitGamepadState {
            buttons: KRAIT_BTN_A | KRAIT_BTN_SHARE,
            left_trigger: 0.25,
            right_trigger: 0.90,
            left_thumbstick_x: 0.04,
            left_thumbstick_y: 0.03,
            right_thumbstick_x: 1.0,
            right_thumbstick_y: 0.0,
            timestamp_ns: 0,
        },
    );

    let mut reading = KraitGamepadState::default();
    assert_eq!(
        GameInputGetCurrentGamepadReading(gi, dev_id, &mut reading),
        KRAIT_STATUS_SUCCESS
    );
    assert_ne!(reading.buttons & KRAIT_BTN_A, 0);
    assert_ne!(reading.buttons & KRAIT_BTN_SHARE, 0);
    assert!(reading.left_thumbstick_x.abs() < 1e-5);
    assert!(reading.left_thumbstick_y.abs() < 1e-5);
    assert!((reading.right_thumbstick_x - 1.0).abs() < 1e-4);
    assert!((reading.right_trigger - 0.90).abs() < 1e-4);

    let rumble = KraitRumbleParams {
        low_frequency: 0.5,
        high_frequency: 0.8,
        left_trigger: 0.3,
        right_trigger: 0.95,
    };
    assert_eq!(
        GameInputSetRumbleState(gi, dev_id, &rumble),
        KRAIT_STATUS_SUCCESS
    );
    let observed = VirtualGamepad::last_rumble(dev_id);
    assert!((observed.left_trigger - 0.3).abs() < 1e-5);
    assert!((observed.right_trigger - 0.95).abs() < 1e-5);

    let mut info = KraitGameInputDeviceInfo::default();
    assert_eq!(
        GameInputGetDeviceInfo(gi, dev_id, &mut info),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(info.device_id, dev_id);
    assert_eq!(info.connected, 1);
    assert_ne!(info.supported_kinds & KRAIT_GAMEINPUT_KIND_GAMEPAD, 0);
    assert_eq!(info.vendor_id, 0x045E);

    let mut rcb = ReadingCbState::default();
    let mut rtok = 0u64;
    let mut disp: KraitGameInputDispatcherHandle = ptr::null_mut();
    assert_eq!(
        GameInputCreateDispatcher(gi, &mut disp),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(
        GameInputRegisterReadingCallback(
            gi,
            dev_id,
            KRAIT_GAMEINPUT_KIND_KEYBOARD | KRAIT_GAMEINPUT_KIND_MOUSE,
            (&mut rcb as *mut ReadingCbState).cast(),
            Some(on_reading_event),
            &mut rtok
        ),
        KRAIT_STATUS_SUCCESS
    );

    let mut kb = KraitKeyboardState::default();
    kb.keys[0x41] = 1;
    VirtualGamepad::inject_keyboard_state(dev_id, kb);
    let mut kb_out = KraitKeyboardState::default();
    assert_eq!(
        GameInputGetCurrentKeyboardReading(gi, dev_id, &mut kb_out),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(kb_out.keys[0x41], 1);

    let ms = KraitMouseState {
        buttons: 1,
        position_x: 120,
        position_y: -45,
        wheel_x: 0,
        wheel_y: 3,
    };
    VirtualGamepad::inject_mouse_state(dev_id, ms);
    let mut ms_out = KraitMouseState::default();
    assert_eq!(
        GameInputGetCurrentMouseReading(gi, dev_id, &mut ms_out),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(ms_out.buttons, 1);
    assert_eq!(ms_out.position_x, 120);
    assert_eq!(ms_out.wheel_y, 3);

    assert_eq!(rcb.count, 0);
    let mut dispatched = 0u32;
    assert_eq!(
        GameInputDispatchEvents(disp, 0, &mut dispatched),
        KRAIT_STATUS_SUCCESS
    );
    assert_eq!(dispatched, 2);
    assert_eq!(rcb.count, 2);
    assert_eq!(rcb.last_kind, KRAIT_GAMEINPUT_KIND_MOUSE);

    GameInputUnregisterReadingCallback(gi, rtok);
    GameInputReleaseDispatcher(disp);

    let mut backend_name = [0 as c_char; 32];
    assert_eq!(
        GameInputProbeBackendName(backend_name.as_mut_ptr(), backend_name.len() as u32),
        KRAIT_STATUS_SUCCESS
    );
    let bname = CStr::from_ptr(backend_name.as_ptr()).to_str().unwrap();
    assert!(bname == "evdev" || bname == "sdl3");

    VirtualGamepad::detach(dev_id);
    assert_eq!(cb_state.disconnects, 1);
    GameInputUnregisterDeviceCallback(gi, token);
    let _ = GameInputEnumerateEvdevDevices();
    GameInputRelease(gi);
}

#[test]
fn gdk_unit_suite() {
    unsafe {
        test_game_runtime();
        test_xcurl_loopback_and_tls();
        test_game_input();
    }
}
