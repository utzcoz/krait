// SPDX-License-Identifier: GPL-3.0-only

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_SUCCESS};
use krait_xgameruntime::*;
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn lock_global() -> MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn setup_env(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("krait_xg_full_{}_{}", std::process::id(), tag));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("save")).unwrap();
    fs::create_dir_all(dir.join("profile")).unwrap();
    fs::create_dir_all(dir.join("pls")).unwrap();
    fs::create_dir_all(dir.join("game").join("DLC").join("addon1")).unwrap();
    std::env::set_var("KRAIT_OFFLINE", "1");
    std::env::set_var("KRAIT_SAVE_DIR", dir.join("save"));
    std::env::set_var("KRAIT_PROFILE_DIR", dir.join("profile"));
    std::env::set_var("KRAIT_PLS_DIR", dir.join("pls"));
    std::env::set_var("KRAIT_GAME_DIR", dir.join("game"));
    dir
}

unsafe fn with_init<F: FnOnce()>(tag: &str, f: F) {
    let _g = lock_global();
    let dir = setup_env(tag);
    assert_eq!(XGameRuntimeInitialize(), KRAIT_STATUS_SUCCESS);
    f();
    XGameRuntimeUninitialize();
    let _ = fs::remove_dir_all(&dir);
}

extern "win64" fn count_task_cb(ctx: *mut c_void, canceled: u32) {
    if canceled == 0 && !ctx.is_null() {
        unsafe {
            (*(ctx.cast::<AtomicU32>())).fetch_add(1, Ordering::SeqCst);
        }
    }
}

unsafe extern "win64" fn count_monitor_cb(
    ctx: *mut c_void,
    _queue: KraitTaskQueueHandle,
    _port: u32,
) {
    if !ctx.is_null() {
        (*(ctx.cast::<AtomicU32>())).fetch_add(1, Ordering::SeqCst);
    }
}

unsafe extern "win64" fn noop_term_cb(ctx: *mut c_void) {
    if !ctx.is_null() {
        (*(ctx.cast::<AtomicU32>())).fetch_add(1, Ordering::SeqCst);
    }
}

unsafe extern "win64" fn async_work_ok(async_blk: *mut KraitAsyncBlock) -> i32 {
    if !async_blk.is_null() && !(*async_blk).context.is_null() {
        (*((*async_blk).context.cast::<AtomicU32>())).fetch_add(1, Ordering::SeqCst);
    }
    KRAIT_STATUS_SUCCESS
}

unsafe extern "win64" fn err_cb(_hr: i32, _msg: *const c_char, ctx: *mut c_void) -> u8 {
    if !ctx.is_null() {
        (*(ctx.cast::<AtomicU32>())).fetch_add(1, Ordering::SeqCst);
    }
    1
}

#[test]
fn test_runtime_init_and_features() {
    unsafe {
        with_init("init_feat", || {
            assert_eq!(XGameRuntimeIsFeatureAvailable(0), 1);
            assert_eq!(XGameRuntimeIsFeatureAvailable(1), 1);
            assert_eq!(InitializeApiImpl(1, 1), KRAIT_STATUS_SUCCESS);
            assert_eq!(InitializeApiImplEx(1, 1, 0), KRAIT_STATUS_SUCCESS);
            assert_eq!(
                InitializeApiImplEx2(1, 1, 0, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            let mut out: *mut c_void = ptr::dangling_mut();
            assert_eq!(
                QueryApiImpl(ptr::null(), ptr::null(), &mut out),
                0x8000_4002_u32 as i32
            );
            assert!(out.is_null());
            assert_eq!(UninitializeApiImpl(), KRAIT_STATUS_SUCCESS);
            assert_eq!(UninitializeApiImpl(), KRAIT_STATUS_SUCCESS);
            assert_eq!(UninitializeApiImpl(), KRAIT_STATUS_SUCCESS);
        });
    }
}

#[test]
fn test_task_queue_composite_duplicate_delayed_terminate() {
    unsafe {
        with_init("tq_comp", || {
            let mut q1: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreate(
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    &mut q1
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut wp: KraitTaskQueuePortHandle = ptr::null_mut();
            let mut cp: KraitTaskQueuePortHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueGetPort(q1, KRAIT_TASK_QUEUE_PORT_WORK, &mut wp),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XTaskQueueGetPort(q1, KRAIT_TASK_QUEUE_PORT_COMPLETION, &mut cp),
                KRAIT_STATUS_SUCCESS
            );

            let mut comp: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreateComposite(wp, cp, &mut comp),
                KRAIT_STATUS_SUCCESS
            );

            let mut dup: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueDuplicateHandle(comp, &mut dup),
                KRAIT_STATUS_SUCCESS
            );

            let ran = AtomicU32::new(0);
            assert_eq!(
                XTaskQueueSubmitDelayedCallback(
                    dup,
                    KRAIT_TASK_QUEUE_PORT_WORK,
                    5,
                    (&ran as *const AtomicU32).cast_mut().cast(),
                    Some(count_task_cb)
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XTaskQueueDispatch(comp, KRAIT_TASK_QUEUE_PORT_WORK, 500), 1);
            assert_eq!(ran.load(Ordering::SeqCst), 1);

            let term_ran = AtomicU32::new(0);
            assert_eq!(
                XTaskQueueTerminate(
                    dup,
                    1,
                    (&term_ran as *const AtomicU32).cast_mut().cast(),
                    Some(noop_term_cb)
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(term_ran.load(Ordering::SeqCst), 1);

            XTaskQueueCloseHandle(dup);
            XTaskQueueCloseHandle(comp);
            XTaskQueueCloseHandle(q1);
        });
    }
}

#[test]
fn test_task_queue_waiter_and_monitor() {
    unsafe {
        with_init("tq_wm", || {
            let mut q: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreate(
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    &mut q
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mon_hits = AtomicU32::new(0);
            let mut mtok = 0u64;
            assert_eq!(
                XTaskQueueRegisterMonitor(
                    q,
                    (&mon_hits as *const AtomicU32).cast_mut().cast(),
                    Some(count_monitor_cb),
                    &mut mtok
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut wtok = 0u64;
            assert_eq!(
                XTaskQueueRegisterWaiter(
                    q,
                    KRAIT_TASK_QUEUE_PORT_WORK,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    Some(count_task_cb),
                    &mut wtok
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XTaskQueueSubmitCallback(
                    q,
                    KRAIT_TASK_QUEUE_PORT_WORK,
                    ptr::null_mut(),
                    Some(count_task_cb)
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(mon_hits.load(Ordering::SeqCst), 1);
            assert_eq!(XTaskQueueDispatch(q, KRAIT_TASK_QUEUE_PORT_WORK, 100), 1);
            XTaskQueueUnregisterWaiter(q, wtok);
            XTaskQueueUnregisterMonitor(q, mtok);
            XTaskQueueCloseHandle(q);
        });
    }
}

#[test]
fn test_task_queue_process_default() {
    unsafe {
        with_init("tq_proc", || {
            let mut q: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreate(
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    &mut q
                ),
                KRAIT_STATUS_SUCCESS
            );
            XTaskQueueSetCurrentProcessTaskQueue(q);
            let mut got: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(XTaskQueueGetCurrentProcessTaskQueue(&mut got), 1);
            assert_eq!(got, q);
            XTaskQueueSetCurrentProcessTaskQueue(ptr::null_mut());
            XTaskQueueCloseHandle(got);
            XTaskQueueCloseHandle(q);
        });
    }
}

#[test]
fn test_async_provider_run_cancel_and_result_size() {
    unsafe {
        with_init("async_ops", || {
            let hits = AtomicU32::new(0);
            let mut blk = KraitAsyncBlock {
                context: (&hits as *const AtomicU32).cast_mut().cast(),
                ..Default::default()
            };
            assert_eq!(
                XAsyncRun(&mut blk, Some(async_work_ok)),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(hits.load(Ordering::SeqCst), 1);

            let mut blk2 = KraitAsyncBlock::default();
            assert_eq!(
                XAsyncBeginAlloc(&mut blk2, ptr::null(), ptr::null(), ptr::null_mut(), 32),
                KRAIT_STATUS_SUCCESS
            );
            let mut sz = 0usize;
            assert_eq!(
                XAsyncGetResultSize(&mut blk2, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(sz, 32);
            XAsyncComplete(&mut blk2, 0x8000_000A_u32 as i32, 0);
            assert_ne!(XAsyncGetStatus(&mut blk2, 0), KRAIT_STATUS_SUCCESS);
            assert_eq!(blk2.completed, 0);
            XAsyncComplete(&mut blk2, KRAIT_STATUS_SUCCESS, 16);
            assert_eq!(
                XAsyncGetResultSize(&mut blk2, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(sz, 16);
            let mut out = [0u8; 32];
            let mut used = 0usize;
            assert_eq!(
                XAsyncGetResult(
                    &mut blk2,
                    ptr::null(),
                    out.len(),
                    out.as_mut_ptr().cast(),
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(used, 32);
            XAsyncCancel(&mut blk2);
            let mut blk_fail = KraitAsyncBlock::default();
            assert_eq!(
                XAsyncBeginAlloc(&mut blk_fail, ptr::null(), ptr::null(), ptr::null_mut(), 16),
                KRAIT_STATUS_SUCCESS
            );
            XAsyncComplete(&mut blk_fail, 0x8923_5007_u32 as i32, 16);
            let mut fail_sz = 99usize;
            assert_eq!(
                XAsyncGetResultSize(&mut blk_fail, &mut fail_sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(fail_sz, 0);
            assert_eq!(
                XAsyncGetResult(
                    &mut blk_fail,
                    ptr::null(),
                    out.len(),
                    out.as_mut_ptr().cast(),
                    &mut used
                ),
                0x8923_5007_u32 as i32
            );
            let mut blk3 = KraitAsyncBlock::default();
            assert_eq!(XAsyncSchedule(&mut blk3, 0), KRAIT_STATUS_SUCCESS);
            assert_eq!(blk3.completed, 1);
        });
    }
}

#[test]
fn test_thread_time_sensitive_and_error_reporting() {
    unsafe {
        with_init("thr_err", || {
            assert_eq!(XThreadIsTimeSensitive(), 0);
            assert_eq!(XThreadSetTimeSensitive(1), KRAIT_STATUS_SUCCESS);
            assert_eq!(XThreadIsTimeSensitive(), 1);
            assert_eq!(XThreadSetTimeSensitive(0), KRAIT_STATUS_SUCCESS);
            assert_eq!(XThreadIsTimeSensitive(), 0);
            XThreadAssertNotTimeSensitive();

            let hits = AtomicU32::new(0);
            XErrorSetOptions(1, 0);
            XErrorSetCallback(Some(err_cb), (&hits as *const AtomicU32).cast_mut().cast());
            let msg = CString::new("test").unwrap();
            assert_eq!(XErrorReport(-1, msg.as_ptr()), KRAIT_STATUS_SUCCESS);
            assert_eq!(hits.load(Ordering::SeqCst), 1);
            XErrorSetCallback(None, ptr::null_mut());
        });
    }
}

#[test]
fn test_user_duplicate_compare_find_and_properties() {
    unsafe {
        with_init("user_props", || {
            let mut ablk = KraitAsyncBlock::default();
            assert_eq!(XUserAddAsync(0, &mut ablk), KRAIT_STATUS_SUCCESS);
            let mut u1: KraitUserHandle = ptr::null_mut();
            assert_eq!(XUserAddResult(&mut ablk, &mut u1), KRAIT_STATUS_SUCCESS);

            let mut u2: KraitUserHandle = ptr::null_mut();
            assert_eq!(XUserDuplicateHandle(u1, &mut u2), KRAIT_STATUS_SUCCESS);
            assert_eq!(XUserCompare(u1, u2), 0);

            let mut local_id = 0u64;
            assert_eq!(XUserGetLocalId(u1, &mut local_id), KRAIT_STATUS_SUCCESS);
            let mut age = 0u32;
            assert_eq!(XUserGetAgeGroup(u1, &mut age), KRAIT_STATUS_SUCCESS);
            let mut guest = 1u8;
            assert_eq!(XUserGetIsGuest(u1, &mut guest), KRAIT_STATUS_SUCCESS);
            assert_eq!(guest, 0);
            assert_eq!(XUserIsStoreUser(u1), 1);

            let mut max_u = 0u32;
            assert_eq!(XUserGetMaxUsers(&mut max_u), KRAIT_STATUS_SUCCESS);
            assert!(max_u >= 1);

            let mut found: KraitUserHandle = ptr::null_mut();
            assert_eq!(XUserFindUserById(1, &mut found), KRAIT_STATUS_SUCCESS);
            XUserCloseHandle(found);
            assert_eq!(
                XUserFindUserByLocalId(local_id, &mut found),
                KRAIT_STATUS_SUCCESS
            );
            XUserCloseHandle(found);
            let dev_id = [0u8; 32];
            assert_eq!(
                XUserFindForDevice(dev_id.as_ptr(), &mut found),
                KRAIT_STATUS_SUCCESS
            );
            XUserCloseHandle(found);

            let mut ablk2 = KraitAsyncBlock::default();
            assert_eq!(XUserAddByIdWithUiAsync(1, &mut ablk2), KRAIT_STATUS_SUCCESS);
            assert_eq!(
                XUserAddByIdWithUiResult(&mut ablk2, &mut found),
                KRAIT_STATUS_SUCCESS
            );
            XUserCloseHandle(found);

            let mut ablk3 = KraitAsyncBlock::default();
            assert_eq!(
                XUserFindControllerForUserWithUiAsync(u1, &mut ablk3),
                KRAIT_STATUS_SUCCESS
            );
            let mut cid = [0u8; 32];
            assert_eq!(
                XUserFindControllerForUserWithUiResult(&mut ablk3, cid.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(&cid[..8], b"KRAIT-GI");

            XUserCloseHandle(u2);
            XUserCloseHandle(u1);
        });
    }
}

#[test]
fn test_user_tokens_utf8_utf16_and_gamerpic_png() {
    unsafe {
        with_init("user_tok_pic", || {
            let mut ablk = KraitAsyncBlock::default();
            assert_eq!(XUserAddAsync(0, &mut ablk), KRAIT_STATUS_SUCCESS);
            let mut user: KraitUserHandle = ptr::null_mut();
            assert_eq!(XUserAddResult(&mut ablk, &mut user), KRAIT_STATUS_SUCCESS);

            let mut t_utf8 = KraitAsyncBlock::default();
            let get = CString::new("GET").unwrap();
            let url = CString::new("https://example.org").unwrap();
            assert_eq!(
                XUserGetTokenAndSignatureAsync(user, get.as_ptr(), url.as_ptr(), &mut t_utf8),
                KRAIT_STATUS_SUCCESS
            );
            let mut sz = 0usize;
            assert_eq!(
                XUserGetTokenAndSignatureResultSize(&mut t_utf8, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert!(sz > 10);
            let mut buf = vec![0 as c_char; sz];
            let mut used = 0u64;
            assert_eq!(
                XUserGetTokenAndSignatureResult(
                    &mut t_utf8,
                    buf.as_mut_ptr(),
                    sz as u64,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );

            let mut t_utf16 = KraitAsyncBlock::default();
            let w_get: Vec<u16> = "GET\0".encode_utf16().collect();
            let w_url: Vec<u16> = "https://example.org\0".encode_utf16().collect();
            assert_eq!(
                XUserGetTokenAndSignatureUtf16Async(
                    user,
                    w_get.as_ptr(),
                    w_url.as_ptr(),
                    &mut t_utf16
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut w_sz = 0usize;
            assert_eq!(
                XUserGetTokenAndSignatureUtf16ResultSize(&mut t_utf16, &mut w_sz),
                KRAIT_STATUS_SUCCESS
            );
            let mut w_buf = vec![0u16; w_sz / 2];
            let mut w_used = 0usize;
            assert_eq!(
                XUserGetTokenAndSignatureUtf16Result(
                    &mut t_utf16,
                    w_buf.len(),
                    w_buf.as_mut_ptr(),
                    &mut w_used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert!(w_used > 0);

            let mut pic_blk = KraitAsyncBlock::default();
            assert_eq!(
                XUserGetGamerPictureAsync(user, 1, &mut pic_blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut p_sz = 0usize;
            assert_eq!(
                XUserGetGamerPictureResultSize(&mut pic_blk, &mut p_sz),
                KRAIT_STATUS_SUCCESS
            );
            let mut png = vec![0u8; p_sz];
            let mut p_used = 0usize;
            assert_eq!(
                XUserGetGamerPictureResult(&mut pic_blk, png.len(), png.as_mut_ptr(), &mut p_used),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

            let custom_pic = std::env::temp_dir()
                .join(format!("krait_gamerpic_test_{}.png", std::process::id()));
            let custom_bytes = b"\x89PNG\r\n\x1a\nCUSTOMTEST".to_vec();
            std::fs::write(&custom_pic, &custom_bytes).unwrap();
            std::env::set_var("KRAIT_GAMERPIC_FILE", &custom_pic);
            let mut c_sz = 0usize;
            assert_eq!(
                XUserGetGamerPictureResultSize(&mut pic_blk, &mut c_sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(c_sz, custom_bytes.len());
            let mut c_buf = vec![0u8; c_sz];
            let mut c_used = 0usize;
            assert_eq!(
                XUserGetGamerPictureResult(
                    &mut pic_blk,
                    c_buf.len(),
                    c_buf.as_mut_ptr(),
                    &mut c_used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(c_buf, custom_bytes);
            std::env::remove_var("KRAIT_GAMERPIC_FILE");
            let _ = std::fs::remove_file(&custom_pic);

            XUserCloseHandle(user);
        });
    }
}

#[test]
fn test_user_privileges_deferral_audio_and_callbacks() {
    unsafe {
        with_init("user_priv", || {
            let mut ablk = KraitAsyncBlock::default();
            assert_eq!(XUserAddAsync(0, &mut ablk), KRAIT_STATUS_SUCCESS);
            let mut user: KraitUserHandle = ptr::null_mut();
            assert_eq!(XUserAddResult(&mut ablk, &mut user), KRAIT_STATUS_SUCCESS);

            let mut has_priv = 0u8;
            let mut reason = 9u32;
            assert_eq!(
                XUserCheckPrivilege(user, 0, 1, &mut has_priv, &mut reason),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(has_priv, 1);

            let mut def: *mut c_void = ptr::null_mut();
            assert_eq!(XUserGetSignOutDeferral(&mut def), KRAIT_STATUS_SUCCESS);
            XUserCloseSignOutDeferralHandle(def);

            let mut ep = [0u16; 64];
            let mut used = 0usize;
            assert_eq!(
                XUserGetDefaultAudioEndpointUtf16(0, 0, ep.len(), ep.as_mut_ptr(), &mut used),
                KRAIT_STATUS_SUCCESS
            );
            assert!(used > 1);

            let mut t1 = 0u64;
            let mut t2 = 0u64;
            let mut t3 = 0u64;
            assert_eq!(
                XUserRegisterForChangeEvent(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut t1
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XUserRegisterForDefaultAudioEndpointUtf16Changed(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut t2
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XUserRegisterForDeviceAssociationChanged(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut t3
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XUserUnregisterForChangeEvent(t1, 1), 1);
            assert_eq!(XUserUnregisterForDefaultAudioEndpointUtf16Changed(t2, 1), 1);
            assert_eq!(XUserUnregisterForDeviceAssociationChanged(t3, 1), 1);

            let mut res_blk = KraitAsyncBlock::default();
            assert_eq!(
                XUserResolveIssueWithUiAsync(user, ptr::null(), &mut res_blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XUserResolveIssueWithUiResult(&mut res_blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XUserResolveIssueWithUiUtf16Async(user, ptr::null(), &mut res_blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XUserResolveIssueWithUiUtf16Result(&mut res_blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XUserResolvePrivilegeWithUiAsync(user, 0, 1, &mut res_blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XUserResolvePrivilegeWithUiResult(&mut res_blk),
                KRAIT_STATUS_SUCCESS
            );

            XUserCloseHandle(user);
        });
    }
}

#[test]
fn test_gamesave_async_delete_info_and_prefix_enum() {
    unsafe {
        with_init("gs_async", || {
            let mut u_blk = KraitAsyncBlock::default();
            assert_eq!(XUserAddAsync(0, &mut u_blk), KRAIT_STATUS_SUCCESS);
            let mut user: KraitUserHandle = ptr::null_mut();
            assert_eq!(XUserAddResult(&mut u_blk, &mut user), KRAIT_STATUS_SUCCESS);

            let scid = CString::new("00000000-0000-0000-0000-000000000002").unwrap();
            let mut p_blk = KraitAsyncBlock::default();
            assert_eq!(
                XGameSaveInitializeProviderAsync(user, scid.as_ptr(), 0, &mut p_blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut prov: KraitGameSaveProviderHandle = ptr::null_mut();
            assert_eq!(
                XGameSaveInitializeProviderResult(&mut p_blk, &mut prov),
                KRAIT_STATUS_SUCCESS
            );

            let slot = CString::new("slotA").unwrap();
            let blob = CString::new("data.bin").unwrap();
            let mut cont: KraitGameSaveContainerHandle = ptr::null_mut();
            assert_eq!(
                XGameSaveCreateContainer(prov, slot.as_ptr(), &mut cont),
                KRAIT_STATUS_SUCCESS
            );

            let mut upd: KraitGameSaveUpdateHandle = ptr::null_mut();
            assert_eq!(
                XGameSaveCreateUpdate(cont, slot.as_ptr(), &mut upd),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameSaveSubmitBlobWrite(upd, blob.as_ptr(), b"HELLO".as_ptr(), 5),
                KRAIT_STATUS_SUCCESS
            );
            let mut s_blk = KraitAsyncBlock::default();
            assert_eq!(
                XGameSaveSubmitUpdateAsync(upd, &mut s_blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameSaveSubmitUpdateResult(&mut s_blk),
                KRAIT_STATUS_SUCCESS
            );
            XGameSaveCloseUpdate(upd);

            let mut r_blk = KraitAsyncBlock::default();
            assert_eq!(
                XGameSaveReadBlobDataAsync(cont, blob.as_ptr(), &mut r_blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut rbuf = [0u8; 16];
            let mut rlen = 0u64;
            assert_eq!(
                XGameSaveReadBlobDataResult(&mut r_blk, rbuf.as_mut_ptr(), 16, &mut rlen),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(&rbuf[..5], b"HELLO");

            let mut info = KraitGameSaveContainerInfo::default();
            assert_eq!(
                XGameSaveGetContainerInfo(prov, slot.as_ptr(), &mut info),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(info.blob_count, 1);

            let mut citems = [KraitGameSaveContainerInfo::default(); 2];
            let mut ccount = 0u32;
            assert_eq!(
                XGameSaveEnumerateContainerInfoByName(
                    prov,
                    slot.as_ptr(),
                    citems.as_mut_ptr(),
                    2,
                    &mut ccount
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(ccount, 1);

            let mut bitems = [KraitGameSaveBlobInfo::default(); 2];
            let mut bcount = 0u32;
            assert_eq!(
                XGameSaveEnumerateBlobInfoByName(
                    cont,
                    blob.as_ptr(),
                    bitems.as_mut_ptr(),
                    2,
                    &mut bcount
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(bcount, 1);

            let mut q_blk = KraitAsyncBlock::default();
            assert_eq!(
                XGameSaveGetRemainingQuotaAsync(prov, &mut q_blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut rem = 0i64;
            assert_eq!(
                XGameSaveGetRemainingQuotaResult(&mut q_blk, &mut rem),
                KRAIT_STATUS_SUCCESS
            );
            assert!(rem > 0);

            XGameSaveCloseContainer(cont);
            let mut d_blk = KraitAsyncBlock::default();
            assert_eq!(
                XGameSaveDeleteContainerAsync(prov, slot.as_ptr(), &mut d_blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameSaveDeleteContainerResult(&mut d_blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameSaveDeleteContainer(prov, slot.as_ptr()),
                KRAIT_STATUS_NOT_FOUND
            );

            XGameSaveCloseProvider(prov);
            XUserCloseHandle(user);
        });
    }
}

#[test]
fn test_gamesave_files_and_persistent_local_storage() {
    unsafe {
        with_init("gsf_pls", || {
            let mut ablk = KraitAsyncBlock::default();
            assert_eq!(
                XGameSaveFilesGetFolderWithUiAsync(ptr::null_mut(), ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            let mut folder = [0 as c_char; 512];
            assert_eq!(
                XGameSaveFilesGetFolderWithUiResult(&mut ablk, folder.len(), folder.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert!(!CStr::from_ptr(folder.as_ptr()).to_str().unwrap().is_empty());

            let mut rem = 0i64;
            assert_eq!(
                XGameSaveFilesGetRemainingQuota(ptr::null_mut(), ptr::null(), &mut rem),
                KRAIT_STATUS_SUCCESS
            );
            assert!(rem > 0);

            let mut sz = 0usize;
            assert_eq!(
                XPersistentLocalStorageGetPathSize(&mut sz),
                KRAIT_STATUS_SUCCESS
            );
            let mut pbuf = vec![0 as c_char; sz];
            let mut used = 0usize;
            assert_eq!(
                XPersistentLocalStorageGetPath(sz, pbuf.as_mut_ptr(), &mut used),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(used, sz);

            let mut space = [0u64; 4];
            assert_eq!(
                XPersistentLocalStorageGetSpaceInfo(space.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert!(space[0] > 0 && space[1] >= space[0]);

            let mut p_blk = KraitAsyncBlock::default();
            assert_eq!(
                XPersistentLocalStoragePromptUserForSpaceAsync(1024, &mut p_blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XPersistentLocalStoragePromptUserForSpaceResult(&mut p_blk),
                KRAIT_STATUS_SUCCESS
            );
        });
    }
}

#[test]
fn test_store_licenses_durables_and_can_acquire() {
    unsafe {
        with_init("store_lic", || {
            let mut ctx: KraitStoreContextHandle = ptr::null_mut();
            assert_eq!(
                XStoreCreateContext(ptr::null_mut(), &mut ctx),
                KRAIT_STATUS_SUCCESS
            );

            let mut ablk = KraitAsyncBlock::default();
            assert_eq!(
                XStoreQueryAddOnLicensesAsync(ctx, &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            let mut count = 0u32;
            assert_eq!(
                XStoreQueryAddOnLicensesResultCount(&mut ablk, &mut count),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(count, 1);
            let mut lics = [KraitStoreLicense::default(); 2];
            assert_eq!(
                XStoreQueryAddOnLicensesResult(&mut ablk, 2, lics.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(lics[0].is_active, 1);

            let mut lh: *mut c_void = ptr::null_mut();
            assert_eq!(
                XStoreAcquireLicenseForPackageAsync(ctx, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreAcquireLicenseForPackageResult(&mut ablk, &mut lh),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XStoreIsLicenseValid(lh), 1);
            XStoreCloseLicenseHandle(lh);

            assert_eq!(
                XStoreAcquireLicenseForDurablesAsync(ctx, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreAcquireLicenseForDurablesResult(&mut ablk, &mut lh),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XStoreIsLicenseValid(lh), 1);

            let mut status = 0u32;
            assert_eq!(
                XStoreCanAcquireLicenseForPackageAsync(ctx, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreCanAcquireLicenseForPackageResult(&mut ablk, &mut status),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(status, 1);
            assert_eq!(
                XStoreCanAcquireLicenseForStoreIdAsync(ctx, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreCanAcquireLicenseForStoreIdResult(&mut ablk, &mut status),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(status, 1);

            XStoreCloseContextHandle(ctx);
        });
    }
}

#[test]
fn test_store_product_queries_paging_and_consumables() {
    unsafe {
        with_init("store_q", || {
            let mut ctx: KraitStoreContextHandle = ptr::null_mut();
            assert_eq!(
                XStoreCreateContext(ptr::null_mut(), &mut ctx),
                KRAIT_STATUS_SUCCESS
            );
            let mut ablk = KraitAsyncBlock::default();
            let mut qh: *mut c_void = ptr::null_mut();

            assert_eq!(
                XStoreQueryProductsAsync(ctx, 1, 0, ptr::null(), 0, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryProductsResult(&mut ablk, &mut qh),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreEnumerateProductsQuery(qh, ptr::null_mut(), ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XStoreProductsQueryHasMorePages(qh), 0);
            let mut next_qh: *mut c_void = ptr::null_mut();
            assert_eq!(
                XStoreProductsQueryNextPageAsync(qh, &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreProductsQueryNextPageResult(&mut ablk, &mut next_qh),
                KRAIT_STATUS_SUCCESS
            );
            XStoreCloseProductsQueryHandle(next_qh);
            XStoreCloseProductsQueryHandle(qh);

            assert_eq!(
                XStoreQueryAssociatedProductsAsync(ctx, 1, 10, &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryAssociatedProductsResult(&mut ablk, &mut qh),
                KRAIT_STATUS_SUCCESS
            );
            XStoreCloseProductsQueryHandle(qh);

            assert_eq!(
                XStoreQueryEntitledProductsAsync(ctx, 1, 10, &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryEntitledProductsResult(&mut ablk, &mut qh),
                KRAIT_STATUS_SUCCESS
            );
            XStoreCloseProductsQueryHandle(qh);

            assert_eq!(
                XStoreQueryProductForCurrentGameAsync(ctx, &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryProductForCurrentGameResult(&mut ablk, &mut qh),
                KRAIT_STATUS_SUCCESS
            );
            XStoreCloseProductsQueryHandle(qh);

            assert_eq!(
                XStoreQueryProductForPackageAsync(ctx, 1, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryProductForPackageResult(&mut ablk, &mut qh),
                KRAIT_STATUS_SUCCESS
            );
            XStoreCloseProductsQueryHandle(qh);

            let mut bal = 9u32;
            assert_eq!(
                XStoreQueryConsumableBalanceRemainingAsync(ctx, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryConsumableBalanceRemainingResult(&mut ablk, &mut bal),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(bal, 0);
            assert_eq!(
                XStoreReportConsumableFulfillmentAsync(ctx, ptr::null(), 1, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreReportConsumableFulfillmentResult(&mut ablk, &mut bal),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XStoreIsAvailabilityPurchasable(ptr::null()), 0);

            XStoreCloseContextHandle(ctx);
        });
    }
}

#[test]
fn test_store_updates_tokens_ui_and_callbacks() {
    unsafe {
        with_init("store_ui", || {
            let mut ctx: KraitStoreContextHandle = ptr::null_mut();
            assert_eq!(
                XStoreCreateContext(ptr::null_mut(), &mut ctx),
                KRAIT_STATUS_SUCCESS
            );
            let mut ablk = KraitAsyncBlock::default();
            let mut cnt = 9u32;

            assert_eq!(
                XStoreQueryGameAndDlcPackageUpdatesAsync(ctx, &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryGameAndDlcPackageUpdatesResultCount(&mut ablk, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(cnt, 0);
            assert_eq!(
                XStoreQueryGameAndDlcPackageUpdatesResult(&mut ablk, 0, ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreDownloadPackageUpdatesAsync(ctx, 0, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreDownloadPackageUpdatesResult(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreDownloadAndInstallPackageUpdatesAsync(ctx, 0, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreDownloadAndInstallPackageUpdatesResult(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreDownloadAndInstallPackagesAsync(ctx, 0, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreDownloadAndInstallPackagesResultCount(&mut ablk, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreDownloadAndInstallPackagesResult(&mut ablk, 0, ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );

            let mut sz = 0usize;
            let mut buf = [0 as c_char; 64];
            assert_eq!(
                XStoreGetUserCollectionsIdAsync(ctx, ptr::null(), ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreGetUserCollectionsIdResultSize(&mut ablk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreGetUserCollectionsIdResult(&mut ablk, 64, buf.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreGetUserPurchaseIdAsync(ctx, ptr::null(), ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreGetUserPurchaseIdResultSize(&mut ablk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreGetUserPurchaseIdResult(&mut ablk, 64, buf.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryLicenseTokenAsync(ctx, 0, ptr::null(), ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryLicenseTokenResultSize(&mut ablk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryLicenseTokenResult(&mut ablk, 64, buf.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreQueryPackageIdentifier(ptr::null(), 64, buf.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );

            assert_eq!(
                XStoreShowAssociatedProductsUIAsync(ctx, ptr::null(), 0, &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreShowAssociatedProductsUIResult(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreShowProductPageUIAsync(ctx, ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreShowProductPageUIResult(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreShowPurchaseUIAsync(ctx, ptr::null(), ptr::null(), ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XStoreShowPurchaseUIResult(&mut ablk), KRAIT_STATUS_SUCCESS);
            let mut updated = 1u8;
            assert_eq!(
                XStoreShowRateAndReviewUIAsync(ctx, &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreShowRateAndReviewUIResult(&mut ablk, &mut updated),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreShowRedeemTokenUIAsync(ctx, ptr::null(), 0, ptr::null(), 0, &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreShowRedeemTokenUIResult(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );

            let mut t1 = 0u64;
            let mut t2 = 0u64;
            assert_eq!(
                XStoreRegisterGameLicenseChanged(
                    ctx,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut t1
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XStoreRegisterPackageLicenseLost(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut t2
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XStoreUnregisterGameLicenseChanged(ctx, t1, 1), 1);
            assert_eq!(
                XStoreUnregisterPackageLicenseLost(ptr::null_mut(), t2, 1),
                1
            );

            XStoreCloseContextHandle(ctx);
        });
    }
}

#[test]
fn test_package_mount_chunks_monitor_and_enumeration() {
    unsafe {
        with_init("pkg", || {
            assert_eq!(XPackageIsPackagedProcess(), 1);
            let mut id_buf = [0 as c_char; 128];
            assert_eq!(
                XPackageGetCurrentProcessPackageIdentifier(128, id_buf.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XPackageGetUserLocale(128, id_buf.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );

            let mut ablk = KraitAsyncBlock::default();
            assert_eq!(
                XPackageMountWithUiAsync(ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            let mut mh: *mut c_void = ptr::null_mut();
            assert_eq!(
                XPackageMountWithUiResult(&mut ablk, &mut mh),
                KRAIT_STATUS_SUCCESS
            );
            let mut msz = 0usize;
            assert_eq!(XPackageGetMountPathSize(mh, &mut msz), KRAIT_STATUS_SUCCESS);
            let mut mbuf = vec![0 as c_char; msz];
            assert_eq!(
                XPackageGetMountPath(mh, msz, mbuf.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            XPackageCloseMountHandle(mh);

            let mut mon: *mut c_void = ptr::null_mut();
            assert_eq!(
                XPackageCreateInstallationMonitor(
                    ptr::null(),
                    0,
                    ptr::null(),
                    0,
                    ptr::null_mut(),
                    &mut mon
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut progress = XPackageInstallationProgress {
                total_bytes: 0,
                installed_bytes: 0,
                launch_bytes: 0,
                launchable: 0,
                completed: 0,
                reserved: [0; 6],
            };
            assert_eq!(std::mem::size_of::<XPackageInstallationProgress>(), 32);
            XPackageGetInstallationProgress(mon, &mut progress);
            assert_eq!(progress.total_bytes, 1_048_576);
            assert_eq!(progress.installed_bytes, 1_048_576);
            assert_eq!(progress.launch_bytes, 1_048_576);
            assert_eq!(progress.launchable, 1);
            assert_eq!(progress.completed, 1);
            assert_eq!(XPackageUpdateInstallationMonitor(mon), 1);
            let mut tok = 0u64;
            assert_eq!(
                XPackageRegisterInstallationProgressChanged(
                    mon,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut tok
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XPackageUnregisterInstallationProgressChanged(mon, tok, 1),
                1
            );
            XPackageCloseInstallationMonitorHandle(mon);

            assert_eq!(
                XPackageInstallChunks(ptr::null(), 0, ptr::null(), 0, 1, ptr::null_mut(), &mut mon),
                KRAIT_STATUS_SUCCESS
            );
            XPackageCloseInstallationMonitorHandle(mon);
            assert_eq!(
                XPackageInstallChunksAsync(ptr::null(), 0, ptr::null(), 0, 1, &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XPackageInstallChunksResult(&mut ablk, &mut mon),
                KRAIT_STATUS_SUCCESS
            );
            XPackageCloseInstallationMonitorHandle(mon);

            let mut dl = 9u64;
            let mut confirm = 1u8;
            assert_eq!(
                XPackageEstimateDownloadSize(ptr::null(), 0, ptr::null(), &mut dl, &mut confirm),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(dl, 0);
            let mut avail = 9u32;
            assert_eq!(
                XPackageFindChunkAvailability(ptr::null(), 0, ptr::null(), &mut avail),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(avail, 0);
            assert_eq!(
                XPackageChangeChunkInstallOrder(ptr::null(), 0, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XPackageUninstallChunks(ptr::null(), 0, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XPackageUninstallPackage(ptr::null()), 1);
            assert_eq!(
                XPackageUninstallUWPInstance(ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XPackageEnumerateChunkAvailability(
                    ptr::null(),
                    0,
                    0,
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XPackageEnumerateFeatures(ptr::null(), ptr::null_mut(), ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XPackageEnumeratePackages(0, 0, ptr::null_mut(), ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            let mut stats = [0u64; 4];
            assert_eq!(
                XPackageGetWriteStats(stats.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XPackageRegisterPackageInstalled(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut tok
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XPackageUnregisterPackageInstalled(tok, 1), 1);
        });
    }
}

#[test]
fn test_system_info_handles_title_id_launch_and_display() {
    unsafe {
        with_init("sys", || {
            assert_eq!(std::mem::size_of::<XVersion>(), 8);
            assert_eq!(std::mem::size_of::<XSystemAnalyticsInfo>(), 144);
            assert_eq!(std::mem::size_of::<XSystemRuntimeInfo>(), 16);
            assert_eq!(
                std::mem::offset_of!(XSystemAnalyticsInfo, hosting_os_version),
                8
            );
            assert_eq!(std::mem::offset_of!(XSystemAnalyticsInfo, family), 16);
            assert_eq!(std::mem::offset_of!(XSystemAnalyticsInfo, form), 80);

            let info = XSystemGetAnalyticsInfo();
            assert_eq!(info.os_version.major, 10);
            assert_eq!(info.os_version.build, 22621);
            assert_eq!(info.hosting_os_version, info.os_version);
            assert_eq!(
                std::ffi::CStr::from_ptr(info.family.as_ptr())
                    .to_str()
                    .unwrap(),
                "Windows.Desktop"
            );
            assert_eq!(
                std::ffi::CStr::from_ptr(info.form.as_ptr())
                    .to_str()
                    .unwrap(),
                "Unknown"
            );
            let mut buf = [0 as c_char; 64];
            let mut used = 0usize;
            assert_eq!(
                XSystemGetAppSpecificDeviceId(64, buf.as_mut_ptr(), &mut used),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XSystemGetConsoleId(64, buf.as_mut_ptr(), &mut used),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XSystemGetXboxLiveSandboxId(64, buf.as_mut_ptr(), &mut used),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XSystemGetDeviceType(), 1);
            let rinfo = XSystemGetRuntimeInfo();
            assert_eq!(rinfo.runtime_version.major, 10);
            assert_eq!(rinfo.runtime_version.build, 22621);
            assert_eq!(rinfo.available_version, rinfo.runtime_version);
            assert_eq!(XSystemIsRemoteConnectEnabled(), 0);
            let mut tok = 0u64;
            assert_eq!(
                XSystemHandleTrack(ptr::null_mut(), ptr::null_mut(), &mut tok),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XSystemIsHandleValid(ptr::null_mut()), 0);
            assert_eq!(XSystemIsHandleValid(std::ptr::dangling_mut::<c_void>()), 1);

            let mut tid = 0u32;
            assert_eq!(XGameGetXboxTitleId(&mut tid), KRAIT_STATUS_SUCCESS);
            assert_ne!(tid, 0);
            assert_eq!(
                XGameEventWrite(ptr::null_mut(), ptr::null(), ptr::null(), ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XLaunchGetLaunchUri(64, buf.as_mut_ptr(), &mut used),
                KRAIT_STATUS_SUCCESS
            );
            XLaunchNewGame(ptr::null(), ptr::null(), ptr::null_mut());
            assert_eq!(XLaunchRestartOnCrash(ptr::null(), 0), KRAIT_STATUS_SUCCESS);
            assert_eq!(
                XLaunchUri(ptr::null_mut(), ptr::null()),
                KRAIT_STATUS_SUCCESS
            );

            let mut def: *mut c_void = ptr::null_mut();
            assert_eq!(
                XDisplayAcquireTimeoutDeferral(&mut def),
                KRAIT_STATUS_SUCCESS
            );
            XDisplayCloseTimeoutDeferralHandle(def);
            let mut hdr = 9u32;
            let mut limits = [0u8; 16];
            assert_eq!(
                XDisplayTryEnableHdrMode(&mut hdr, limits.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
        });
    }
}

#[test]
fn test_networking_ports_security_stats_and_callbacks() {
    unsafe {
        with_init("net", || {
            let mut port = 0u16;
            assert_eq!(
                XNetworkingQueryPreferredLocalUdpMultiplayerPort(&mut port),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(port, 3074);

            let mut ablk = KraitAsyncBlock::default();
            assert_eq!(
                XNetworkingQueryPreferredLocalUdpMultiplayerPortAsync(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XNetworkingQueryPreferredLocalUdpMultiplayerPortAsyncResult(&mut ablk, &mut port),
                KRAIT_STATUS_SUCCESS
            );

            assert_eq!(std::mem::size_of::<XNetworkingSecurityInformation>(), 24);
            let mut sz = 0usize;
            assert_eq!(
                XNetworkingQuerySecurityInformationForUrlAsync(ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XNetworkingQuerySecurityInformationForUrlAsyncResultSize(&mut ablk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(sz, 24);
            let mut buf = vec![0u8; sz];
            let mut used = 0usize;
            let mut ptr_out: *mut c_void = ptr::null_mut();
            assert_eq!(
                XNetworkingQuerySecurityInformationForUrlAsyncResult(
                    &mut ablk,
                    sz,
                    &mut used,
                    buf.as_mut_ptr(),
                    &mut ptr_out
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(used, 24);
            assert_eq!(ptr_out, buf.as_mut_ptr().cast());
            let sec = &*(ptr_out.cast::<XNetworkingSecurityInformation>());
            assert_eq!(sec.enabled_http_security_protocol_flags, 0x0000_0800);
            assert_eq!(sec.thumbprint_count, 0);
            assert_eq!(
                XNetworkingQuerySecurityInformationForUrlUtf16Async(ptr::null(), &mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XNetworkingQuerySecurityInformationForUrlUtf16AsyncResultSize(&mut ablk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XNetworkingQuerySecurityInformationForUrlUtf16AsyncResult(
                    &mut ablk,
                    sz,
                    &mut used,
                    buf.as_mut_ptr(),
                    &mut ptr_out
                ),
                KRAIT_STATUS_SUCCESS
            );

            let mut stats = [0u8; 32];
            assert_eq!(
                XNetworkingQueryStatistics(0, stats.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            let mut cfg_val = 42u64;
            assert_eq!(
                XNetworkingQueryConfigurationSetting(0, ptr::null_mut()),
                KRAIT_STATUS_INVALID_PARAMETER
            );
            assert_eq!(
                XNetworkingQueryConfigurationSetting(0, &mut cfg_val),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(cfg_val, 0);
            assert_eq!(
                XNetworkingVerifyServerCertificate(ptr::null_mut(), 0, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );

            let mut t1 = 0u64;
            let mut t2 = 0u64;
            assert_eq!(
                XNetworkingRegisterConnectivityHintChanged(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut t1
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XNetworkingRegisterPreferredLocalUdpMultiplayerPortChanged(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut t2
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XNetworkingUnregisterConnectivityHintChanged(t1, 1), 1);
            assert_eq!(XNetworkingUnregisterConnectivityHintChanged(t1, 1), 0);
            assert_eq!(
                XNetworkingUnregisterPreferredLocalUdpMultiplayerPortChanged(t2, 1),
                1
            );
        });
    }
}

#[test]
fn test_networking_connectivity_hint_changed_initial_callback_and_unregister() {
    #[derive(Default)]
    struct HintCapture {
        calls: AtomicU32,
        last_level: AtomicU32,
        last_init: AtomicU32,
    }

    unsafe extern "win64" fn on_hint(ctx: *mut c_void, hint: *const KraitConnectivityHint) {
        if !ctx.is_null() && !hint.is_null() {
            let cap = &*ctx.cast::<HintCapture>();
            cap.last_level
                .store((*hint).connectivity_level, Ordering::SeqCst);
            cap.last_init
                .store((*hint).network_initialized, Ordering::SeqCst);
            cap.calls.fetch_add(1, Ordering::SeqCst);
        }
    }

    unsafe {
        with_init("net_hint_changed", || {
            let mut q: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreate(
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    &mut q
                ),
                KRAIT_STATUS_SUCCESS
            );

            // Offline initial callback on an explicit manual completion port.
            let cap = HintCapture::default();
            let mut t1 = 0u64;
            assert_eq!(
                XNetworkingRegisterConnectivityHintChanged(
                    q,
                    (&cap as *const HintCapture).cast_mut().cast(),
                    on_hint as *const () as *mut c_void,
                    &mut t1
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_ne!(t1, 0);
            assert_eq!(cap.calls.load(Ordering::SeqCst), 0);
            assert_eq!(
                XTaskQueueDispatch(q, KRAIT_TASK_QUEUE_PORT_COMPLETION, 100),
                1
            );
            assert_eq!(cap.calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                cap.last_init.load(Ordering::SeqCst),
                KRAIT_NETWORK_INIT_INITIALIZED
            );
            assert_eq!(
                cap.last_level.load(Ordering::SeqCst),
                KRAIT_CONNECTIVITY_NONE
            );

            // Multiple registrations get distinct tokens; unregister before dispatch suppresses callback.
            let cap2 = HintCapture::default();
            let mut t2 = 0u64;
            assert_eq!(
                XNetworkingRegisterConnectivityHintChanged(
                    q,
                    (&cap2 as *const HintCapture).cast_mut().cast(),
                    on_hint as *const () as *mut c_void,
                    &mut t2
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_ne!(t2, 0);
            assert_ne!(t1, t2);
            assert_eq!(XNetworkingUnregisterConnectivityHintChanged(t2, 1), 1);
            assert_eq!(XNetworkingUnregisterConnectivityHintChanged(t2, 1), 0);
            assert_eq!(
                XTaskQueueDispatch(q, KRAIT_TASK_QUEUE_PORT_COMPLETION, 100),
                1
            );
            assert_eq!(cap2.calls.load(Ordering::SeqCst), 0);

            // Passing queue = null routes through the current process task queue.
            std::env::set_var("KRAIT_OFFLINE", "0");
            XGameRuntimeUninitialize();
            assert_eq!(XGameRuntimeInitialize(), KRAIT_STATUS_SUCCESS);
            XTaskQueueSetCurrentProcessTaskQueue(q);
            let cap3 = HintCapture::default();
            let mut t3 = 0u64;
            assert_eq!(
                XNetworkingRegisterConnectivityHintChanged(
                    ptr::null_mut(),
                    (&cap3 as *const HintCapture).cast_mut().cast(),
                    on_hint as *const () as *mut c_void,
                    &mut t3
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_ne!(t3, 0);
            assert_eq!(
                XTaskQueueDispatch(q, KRAIT_TASK_QUEUE_PORT_COMPLETION, 100),
                1
            );
            assert_eq!(cap3.calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                cap3.last_init.load(Ordering::SeqCst),
                KRAIT_NETWORK_INIT_INITIALIZED
            );
            assert_eq!(
                cap3.last_level.load(Ordering::SeqCst),
                KRAIT_CONNECTIVITY_INTERNET_ACCESS
            );
            assert_eq!(XNetworkingUnregisterConnectivityHintChanged(t3, 1), 1);
            assert_eq!(XNetworkingUnregisterConnectivityHintChanged(t1, 1), 1);
            XTaskQueueSetCurrentProcessTaskQueue(ptr::null_mut());
            XTaskQueueCloseHandle(q);
            std::env::set_var("KRAIT_OFFLINE", "1");
        });
    }
}

#[test]
fn test_game_ui_dialogs_text_entry_invite_and_protocol() {
    unsafe {
        with_init("ui", || {
            let mut ablk = KraitAsyncBlock::default();
            assert_eq!(XGameUiSetNotificationPositionHint(0), KRAIT_STATUS_SUCCESS);
            assert_eq!(
                XGameUiShowAchievementsAsync(&mut ablk, ptr::null_mut(), 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowAchievementsResult(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowErrorDialogAsync(&mut ablk, -1, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowErrorDialogResult(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            let mut btn = 9u32;
            assert_eq!(
                XGameUiShowMessageDialogAsync(
                    &mut ablk,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    0,
                    0
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowMessageDialogResult(&mut ablk, &mut btn),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowMultiplayerActivityGameInviteAsync(&mut ablk, ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowMultiplayerActivityGameInviteResult(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            let mut count = 9u32;
            assert_eq!(
                XGameUiShowPlayerPickerAsync(
                    &mut ablk,
                    ptr::null_mut(),
                    ptr::null(),
                    0,
                    ptr::null(),
                    0,
                    ptr::null(),
                    0,
                    1
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowPlayerPickerResultCount(&mut ablk, &mut count),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowPlayerPickerResult(&mut ablk, 0, ptr::null_mut(), &mut count),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowPlayerProfileCardAsync(&mut ablk, ptr::null_mut(), 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowPlayerProfileCardResult(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowSendGameInviteAsync(
                    &mut ablk,
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null()
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowSendGameInviteResult(&mut ablk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowTextEntryAsync(&mut ablk, ptr::null(), ptr::null(), ptr::null(), 0, 16),
                KRAIT_STATUS_SUCCESS
            );
            let mut tsz = 0u32;
            assert_eq!(
                XGameUiShowTextEntryResultSize(&mut ablk, &mut tsz),
                KRAIT_STATUS_SUCCESS
            );
            let mut tbuf = [0 as c_char; 8];
            assert_eq!(
                XGameUiShowTextEntryResult(&mut ablk, 8, tbuf.as_mut_ptr(), &mut tsz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowWebAuthenticationAsync(
                    &mut ablk,
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null()
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiShowWebAuthenticationWithOptionsAsync(
                    &mut ablk,
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    0
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut wsz = 0usize;
            assert_eq!(
                XGameUiShowWebAuthenticationResultSize(&mut ablk, &mut wsz),
                KRAIT_STATUS_SUCCESS
            );
            let mut wbuf = vec![0u8; wsz];
            let mut wres: *mut c_void = ptr::null_mut();
            assert_eq!(
                XGameUiShowWebAuthenticationResult(
                    &mut ablk,
                    wsz,
                    wbuf.as_mut_ptr(),
                    &mut wres,
                    &mut wsz
                ),
                KRAIT_STATUS_SUCCESS
            );

            let init_txt = CString::new("hello").unwrap();
            let mut te: *mut c_void = ptr::null_mut();
            assert_eq!(
                XGameUiTextEntryOpen(ptr::null(), 64, init_txt.as_ptr(), 5, &mut te),
                KRAIT_STATUS_SUCCESS
            );
            let mut ext = [0u8; 16];
            assert_eq!(
                XGameUiTextEntryGetExtents(te, ext.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            let (mut ct, mut cur, mut sp, mut sl) = (0u32, 0u32, 0u32, 0u32);
            let mut txt = [0 as c_char; 32];
            assert_eq!(
                XGameUiTextEntryGetState(
                    te,
                    &mut ct,
                    &mut cur,
                    &mut sp,
                    &mut sl,
                    32,
                    txt.as_mut_ptr()
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(cur, 5);
            assert_eq!(CStr::from_ptr(txt.as_ptr()).to_str().unwrap(), "hello");
            assert_eq!(
                XGameUiTextEntryUpdatePositionHint(te, 1),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameUiTextEntryUpdateVisibility(te, 1),
                KRAIT_STATUS_SUCCESS
            );
            XGameUiTextEntryClose(te);

            let mut t1 = 0u64;
            let mut t2 = 0u64;
            assert_eq!(
                XGameInviteRegisterForEvent(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut t1
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameProtocolRegisterForActivation(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut t2
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XGameInviteUnregisterForEvent(t1, 1), 1);
            assert_eq!(XGameProtocolUnregisterForActivation(t2, 1), 1);
        });
    }
}

#[test]
fn test_speech_synthesizer_wav_and_speech_to_text() {
    unsafe {
        with_init("speech", || {
            let mut synth: *mut c_void = ptr::null_mut();
            assert_eq!(XSpeechSynthesizerCreate(&mut synth), KRAIT_STATUS_SUCCESS);
            assert_eq!(
                XSpeechSynthesizerEnumerateInstalledVoices(ptr::null_mut(), ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XSpeechSynthesizerSetCustomVoice(synth, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XSpeechSynthesizerSetDefaultVoice(synth),
                KRAIT_STATUS_SUCCESS
            );

            let mut stream: *mut c_void = ptr::null_mut();
            assert_eq!(
                XSpeechSynthesizerCreateStreamFromText(synth, ptr::null(), &mut stream),
                KRAIT_STATUS_SUCCESS
            );
            let mut sz = 0usize;
            assert_eq!(
                XSpeechSynthesizerGetStreamDataSize(stream, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert!(sz >= 44);
            let mut wav = vec![0u8; sz];
            let mut written = 0usize;
            assert_eq!(
                XSpeechSynthesizerGetStreamData(stream, sz, wav.as_mut_ptr(), &mut written),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(&wav[..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(
                XSpeechSynthesizerCloseStreamHandle(stream),
                KRAIT_STATUS_SUCCESS
            );

            assert_eq!(
                XSpeechSynthesizerCreateStreamFromSsml(synth, ptr::null(), &mut stream),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XSpeechSynthesizerCloseStreamHandle(stream),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XSpeechSynthesizerCloseHandle(synth), KRAIT_STATUS_SUCCESS);

            let mut hid = 0u32;
            assert_eq!(
                XSpeechToTextBeginHypothesisString(ptr::null(), ptr::null(), 0, &mut hid),
                KRAIT_STATUS_SUCCESS
            );
            assert!(hid > 0);
            assert_eq!(
                XSpeechToTextUpdateHypothesisString(hid, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XSpeechToTextFinalizeHypothesisString(hid, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XSpeechToTextCancelHypothesisString(hid),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XSpeechToTextSendString(ptr::null(), ptr::null(), 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XSpeechToTextSetPositionHint(0), KRAIT_STATUS_SUCCESS);
        });
    }
}

#[test]
fn test_app_broadcast_capture_streaming_and_accessibility() {
    unsafe {
        with_init("media_acc", || {
            let mut st = 9u32;
            assert_eq!(
                XAppBroadcastGetStatus(ptr::null_mut(), &mut st),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XAppBroadcastIsAppBroadcasting(), 0);
            assert_eq!(XAppBroadcastShowUI(ptr::null_mut()), KRAIT_STATUS_SUCCESS);
            let mut tok = 0u64;
            assert_eq!(
                XAppBroadcastRegisterIsAppBroadcastingChanged(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut tok
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XAppBroadcastUnregisterIsAppBroadcastingChanged(tok, 1), 1);

            assert_eq!(XAppCaptureDisableRecord(), KRAIT_STATUS_SUCCESS);
            assert_eq!(XAppCaptureEnableRecord(), KRAIT_STATUS_SUCCESS);
            let mut vset = [0u8; 24];
            assert_eq!(
                XAppCaptureGetVideoCaptureSettings(vset.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XAppCaptureMetadataAddDoubleEvent(ptr::null(), 1.0, 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XAppCaptureMetadataAddInt32Event(ptr::null(), 1, 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XAppCaptureMetadataAddStringEvent(ptr::null(), ptr::null(), 0),
                KRAIT_STATUS_SUCCESS
            );
            let mut rem = 0u64;
            assert_eq!(
                XAppCaptureMetadataRemainingStorageBytesAvailable(&mut rem),
                KRAIT_STATUS_SUCCESS
            );
            assert!(rem > 0);
            assert_eq!(
                XAppCaptureMetadataStartDoubleState(ptr::null(), 1.0, 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XAppCaptureMetadataStartInt32State(ptr::null(), 1, 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XAppCaptureMetadataStartStringState(ptr::null(), ptr::null(), 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XAppCaptureMetadataStopState(ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XAppCaptureMetadataStopAllStates(), KRAIT_STATUS_SUCCESS);
            let mut shot_id = [0 as c_char; 64];
            assert_eq!(
                XAppCaptureTakeScreenshot(ptr::null_mut(), shot_id.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            let mut sh: *mut c_void = ptr::null_mut();
            let mut total = 0u64;
            assert_eq!(
                XAppCaptureOpenScreenshotStream(shot_id.as_ptr(), 0, &mut sh, &mut total),
                KRAIT_STATUS_SUCCESS
            );
            let mut buf = vec![0u8; total as usize];
            let mut bw = 0u32;
            assert_eq!(
                XAppCaptureReadScreenshotStream(sh, 0, total as u32, buf.as_mut_ptr(), &mut bw),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(&buf[..4], b"\x89PNG");
            assert_eq!(XAppCaptureCloseScreenshotStream(sh), KRAIT_STATUS_SUCCESS);
            assert_eq!(
                XAppCaptureRecordDiagnosticClip(0, 100, ptr::null(), ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XAppCaptureRecordTimespan(ptr::null(), 100, ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XAppCaptureTakeDiagnosticScreenshot(0, 0, ptr::null(), ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XAppCaptureRegisterMetadataPurged(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut tok
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XAppCaptureUnRegisterMetadataPurged(tok, 1), 1);

            assert_eq!(XGameStreamingInitialize(), KRAIT_STATUS_SUCCESS);
            assert_eq!(XGameStreamingIsStreaming(), 0);
            assert_eq!(XGameStreamingGetClientCount(), 0);
            assert_eq!(XGameStreamingGetConnectionState(0), 0);
            let mut used = 9u32;
            assert_eq!(
                XGameStreamingGetClients(0, ptr::null_mut(), &mut used),
                KRAIT_STATUS_SUCCESS
            );
            let mut ip = [0 as c_char; 32];
            assert_eq!(
                XGameStreamingGetClientIPAddress(0, 32, ip.as_mut_ptr()),
                KRAIT_STATUS_NOT_FOUND
            );
            assert_eq!(XGameStreamingGetServerLocationNameSize(), 6);
            assert_eq!(
                XGameStreamingGetServerLocationName(32, ip.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XGameStreamingGetTouchBundleVersionNameSize(0), 1);
            let mut ver = [0u8; 16];
            assert_eq!(
                XGameStreamingGetTouchBundleVersion(0, ver.as_mut_ptr(), 32, ip.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameStreamingGetSessionId(0, 32, ip.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            let mut ftok = 0u64;
            assert_eq!(
                XGameStreamingGetLastFrameDisplayed(0, &mut ftok),
                KRAIT_STATUS_SUCCESS
            );
            let (mut a, mut b) = (0u32, 0u32);
            assert_eq!(
                XGameStreamingGetStreamAddedLatency(0, &mut a, &mut b),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameStreamingGetStreamPhysicalDimensions(0, &mut a, &mut b),
                KRAIT_STATUS_SUCCESS
            );
            let mut det = [0u8; 32];
            assert_eq!(
                XGameStreamingGetDisplayDetails(0, 0, 1.0, 1.0, det.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            let mut ten = 1u8;
            assert_eq!(
                XGameStreamingIsTouchInputEnabled(0, &mut ten),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameStreamingSetResolution(1920, 1080),
                KRAIT_STATUS_SUCCESS
            );
            XGameStreamingHideTouchControls();
            XGameStreamingHideTouchControlsOnClient(0);
            XGameStreamingShowTouchControlLayout(ptr::null());
            XGameStreamingShowTouchControlLayoutOnClient(0, ptr::null());
            assert_eq!(
                XGameStreamingShowTouchControlsWithStateUpdate(ptr::null(), 0, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameStreamingShowTouchControlsWithStateUpdateOnClient(
                    0,
                    ptr::null(),
                    0,
                    ptr::null()
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameStreamingUpdateTouchControlsState(0, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameStreamingUpdateTouchControlsStateOnClient(0, 0, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameStreamingRegisterClientPropertiesChanged(
                    0,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut tok
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameStreamingUnregisterClientPropertiesChanged(0, tok, 1),
                1
            );
            assert_eq!(
                XGameStreamingRegisterConnectionStateChanged(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut tok
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XGameStreamingUnregisterConnectionStateChanged(tok, 1), 1);
            XGameStreamingUninitialize();

            let mut cc = [0xAAu8; 32];
            assert_eq!(XClosedCaptionSetEnabled(1), KRAIT_STATUS_SUCCESS);
            assert_eq!(
                XClosedCaptionGetProperties(cc.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                u32::from_le_bytes([cc[20], cc[21], cc[22], cc[23]]),
                0x3F80_0000
            );
            assert_eq!(cc[24], 1);
            assert_eq!(&cc[28..], &[0xAA; 4]);
            assert_eq!(XClosedCaptionSetEnabled(0), KRAIT_STATUS_SUCCESS);
            let mut hc = 9u32;
            assert_eq!(XHighContrastGetMode(&mut hc), KRAIT_STATUS_SUCCESS);
            assert_eq!(hc, 0);

            assert_eq!(
                XAppCaptureGetVideoCaptureSettings(ptr::null_mut()),
                KRAIT_STATUS_INVALID_PARAMETER
            );
        });
    }
}

unsafe extern "win64" fn plm_record_cb(state: u32, ctx: *mut c_void) {
    let vec = &mut *ctx.cast::<Vec<u32>>();
    vec.push(state);
}

#[test]
fn test_plm_state_machine_and_deferrals() {
    let _g = lock_global();
    unsafe {
        let mut seen: Vec<u32> = Vec::new();
        let mut tok = 0u64;
        assert_eq!(
            KraitPlmRegisterStateCallback(
                Some(plm_record_cb),
                (&mut seen as *mut Vec<u32>).cast(),
                &mut tok
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(KraitPlmTransitionState(99), KRAIT_STATUS_INVALID_PARAMETER);

        let transitions = [
            KRAIT_PLM_STATE_RUNNING,
            KRAIT_PLM_STATE_CONSTRAINED,
            KRAIT_PLM_STATE_SUSPENDING,
            KRAIT_PLM_STATE_SUSPENDED,
            KRAIT_PLM_STATE_RESUMING,
            KRAIT_PLM_STATE_RUNNING,
        ];
        for &s in &transitions {
            assert_eq!(KraitPlmTransitionState(s), KRAIT_STATUS_SUCCESS);
            assert_eq!(KraitPlmGetState(), s);
        }
        assert_eq!(seen, transitions);

        let mut def_tok = 0u64;
        assert_eq!(KraitPlmActiveDeferralCount(), 0);
        assert_eq!(KraitPlmAcquireDeferral(&mut def_tok), KRAIT_STATUS_SUCCESS);
        assert_eq!(KraitPlmActiveDeferralCount(), 1);
        assert_eq!(KraitPlmCompleteDeferral(def_tok), KRAIT_STATUS_SUCCESS);
        assert_eq!(KraitPlmActiveDeferralCount(), 0);
        assert_eq!(
            KraitPlmCompleteDeferral(def_tok),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        assert_eq!(KraitPlmUnregisterStateCallback(tok), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            KraitPlmTransitionState(KRAIT_PLM_STATE_CONSTRAINED),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(seen.len(), transitions.len());
        assert_eq!(
            KraitPlmTransitionState(KRAIT_PLM_STATE_RUNNING),
            KRAIT_STATUS_SUCCESS
        );
    }
}

#[test]
fn test_gamesave_nested_slash_delimited_containers() {
    unsafe {
        with_init("gs_nested", || {
            let mut prov: KraitGameSaveProviderHandle = ptr::null_mut();
            let scid = CString::new("00000000-0000-0000-0000-000012345678").unwrap();
            assert_eq!(
                XGameSaveInitializeProvider(ptr::null_mut(), scid.as_ptr(), 0, &mut prov),
                KRAIT_STATUS_SUCCESS
            );
            let bad = CString::new("../escape").unwrap();
            let mut cont: KraitGameSaveContainerHandle = ptr::null_mut();
            assert_eq!(
                XGameSaveCreateContainer(prov, bad.as_ptr(), &mut cont),
                KRAIT_STATUS_INVALID_PARAMETER
            );
            let nested = CString::new("ProfileSave/0.meta").unwrap();
            assert_eq!(
                XGameSaveCreateContainer(prov, nested.as_ptr(), &mut cont),
                KRAIT_STATUS_SUCCESS
            );
            let mut upd: KraitGameSaveUpdateHandle = ptr::null_mut();
            assert_eq!(
                XGameSaveCreateUpdate(cont, ptr::null(), &mut upd),
                KRAIT_STATUS_SUCCESS
            );
            let blob = CString::new("data").unwrap();
            let payload = b"nested-save-ok";
            assert_eq!(
                XGameSaveSubmitBlobWrite(
                    upd,
                    blob.as_ptr(),
                    payload.as_ptr(),
                    payload.len() as u64
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XGameSaveSubmitUpdate(upd), KRAIT_STATUS_SUCCESS);
            XGameSaveCloseUpdate(upd);

            let mut info = KraitGameSaveContainerInfo::default();
            assert_eq!(
                XGameSaveGetContainerInfo(prov, nested.as_ptr(), &mut info),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(info.blob_count, 1);
            assert_eq!(info.total_size, payload.len() as u64);

            let prefix = CString::new("ProfileSave/").unwrap();
            let mut list = [KraitGameSaveContainerInfo::default(); 4];
            let mut count = 0u32;
            assert_eq!(
                XGameSaveEnumerateContainerInfoByName(
                    prov,
                    prefix.as_ptr(),
                    list.as_mut_ptr(),
                    4,
                    &mut count
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(count, 1);
            assert_eq!(
                CStr::from_ptr(list[0].name.as_ptr()).to_str().unwrap(),
                "ProfileSave/0.meta"
            );

            let mut buf = [0u8; 32];
            let mut read = 0u64;
            assert_eq!(
                XGameSaveReadBlobData(
                    cont,
                    blob.as_ptr(),
                    buf.as_mut_ptr(),
                    buf.len() as u64,
                    &mut read
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(&buf[..read as usize], payload);
            XGameSaveCloseContainer(cont);

            assert_eq!(
                XGameSaveDeleteContainer(prov, nested.as_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            XGameSaveCloseProvider(prov);
        });
    }
}

#[test]
fn test_task_queue_dispatch_mode_abi_and_process_queue_refcount() {
    assert_eq!(KRAIT_TASK_QUEUE_DISPATCH_MANUAL, 0);
    assert_eq!(KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL, 1);
    assert_eq!(KRAIT_TASK_QUEUE_DISPATCH_SERIALIZED_THREADPOOL, 2);
    assert_eq!(KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE, 3);

    unsafe {
        with_init("tq_abi_modes", || {
            let mut q: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreate(
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    KRAIT_TASK_QUEUE_DISPATCH_SERIALIZED_THREADPOOL,
                    &mut q
                ),
                KRAIT_STATUS_SUCCESS
            );

            let manual_hits = AtomicU32::new(0);
            let serialized_hits = AtomicU32::new(0);
            assert_eq!(
                XTaskQueueSubmitCallback(
                    q,
                    KRAIT_TASK_QUEUE_PORT_WORK,
                    (&manual_hits as *const AtomicU32).cast_mut().cast(),
                    Some(count_task_cb)
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XTaskQueueSubmitCallback(
                    q,
                    KRAIT_TASK_QUEUE_PORT_COMPLETION,
                    (&serialized_hits as *const AtomicU32).cast_mut().cast(),
                    Some(count_task_cb)
                ),
                KRAIT_STATUS_SUCCESS
            );

            std::thread::sleep(std::time::Duration::from_millis(30));
            assert_eq!(manual_hits.load(Ordering::SeqCst), 0);
            assert_eq!(serialized_hits.load(Ordering::SeqCst), 1);
            assert_eq!(XTaskQueueDispatch(q, KRAIT_TASK_QUEUE_PORT_WORK, 100), 1);
            assert_eq!(manual_hits.load(Ordering::SeqCst), 1);

            let mut q_imm: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreate(
                    KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE,
                    KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE,
                    &mut q_imm
                ),
                KRAIT_STATUS_SUCCESS
            );
            let imm_hits = AtomicU32::new(0);
            assert_eq!(
                XTaskQueueSubmitCallback(
                    q_imm,
                    KRAIT_TASK_QUEUE_PORT_WORK,
                    (&imm_hits as *const AtomicU32).cast_mut().cast(),
                    Some(count_task_cb)
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(imm_hits.load(Ordering::SeqCst), 1);
            XTaskQueueCloseHandle(q_imm);

            // Process queue must retain its own reference after caller closes the original handle.
            XTaskQueueSetCurrentProcessTaskQueue(q);
            XTaskQueueCloseHandle(q);
            let mut got: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(XTaskQueueGetCurrentProcessTaskQueue(&mut got), 1);
            assert_eq!(got, q);
            XTaskQueueSetCurrentProcessTaskQueue(ptr::null_mut());
            XTaskQueueCloseHandle(got);
        });
    }
}

#[test]
fn test_task_queue_dispatch_returns_immediately_after_terminate() {
    unsafe {
        with_init("tq_term_dispatch", || {
            let mut q: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreate(
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    &mut q
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XTaskQueueTerminate(q, 0, ptr::null_mut(), None),
                KRAIT_STATUS_SUCCESS
            );
            let start = std::time::Instant::now();
            assert_eq!(XTaskQueueDispatch(q, KRAIT_TASK_QUEUE_PORT_WORK, 5000), 0);
            assert!(start.elapsed() < std::time::Duration::from_millis(500));
            XTaskQueueCloseHandle(q);
        });
    }
}

unsafe extern "win64" fn test_uri_cb(ctx: *mut c_void, uri: *const c_char) {
    if ctx.is_null() || uri.is_null() {
        return;
    }
    let out = &mut *ctx.cast::<String>();
    *out = CStr::from_ptr(uri).to_string_lossy().into_owned();
}

#[test]
fn test_gamesave_atomic_abort_commit_delete_and_quota() {
    unsafe {
        with_init("gs_atomic_quota", || {
            let mut prov: KraitGameSaveProviderHandle = ptr::null_mut();
            let mut cont: KraitGameSaveContainerHandle = ptr::null_mut();
            let scid = CString::new("00000000-0000-0000-0000-000000000001").unwrap();
            let cname = CString::new("WorldSlot1").unwrap();
            let bname = CString::new("chunk.bin").unwrap();
            assert_eq!(
                XGameSaveInitializeProvider(ptr::null_mut(), scid.as_ptr(), 0, &mut prov),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameSaveCreateContainer(prov, cname.as_ptr(), &mut cont),
                KRAIT_STATUS_SUCCESS
            );

            let mut quota_initial = 0i64;
            assert_eq!(
                XGameSaveGetRemainingQuota(prov, &mut quota_initial),
                KRAIT_STATUS_SUCCESS
            );

            // Abort: write into update and close without calling submit.
            let mut upd_abort: KraitGameSaveUpdateHandle = ptr::null_mut();
            let payload = vec![0xA5u8; 4096];
            assert_eq!(
                XGameSaveCreateUpdate(cont, ptr::null(), &mut upd_abort),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameSaveSubmitBlobWrite(
                    upd_abort,
                    bname.as_ptr(),
                    payload.as_ptr(),
                    payload.len() as u64
                ),
                KRAIT_STATUS_SUCCESS
            );
            XGameSaveCloseUpdate(upd_abort);

            let mut read_buf = vec![0u8; 4096];
            let mut out_read = 0u64;
            assert_eq!(
                XGameSaveReadBlobData(
                    cont,
                    bname.as_ptr(),
                    read_buf.as_mut_ptr(),
                    read_buf.len() as u64,
                    &mut out_read
                ),
                KRAIT_STATUS_NOT_FOUND
            );
            let mut quota_after_abort = 0i64;
            assert_eq!(
                XGameSaveGetRemainingQuota(prov, &mut quota_after_abort),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(quota_after_abort, quota_initial);

            // Commit: write + submit persists and reduces remaining quota.
            let mut upd_commit: KraitGameSaveUpdateHandle = ptr::null_mut();
            assert_eq!(
                XGameSaveCreateUpdate(cont, ptr::null(), &mut upd_commit),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameSaveSubmitBlobWrite(
                    upd_commit,
                    bname.as_ptr(),
                    payload.as_ptr(),
                    payload.len() as u64
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XGameSaveSubmitUpdate(upd_commit), KRAIT_STATUS_SUCCESS);
            XGameSaveCloseUpdate(upd_commit);

            assert_eq!(
                XGameSaveReadBlobData(
                    cont,
                    bname.as_ptr(),
                    read_buf.as_mut_ptr(),
                    read_buf.len() as u64,
                    &mut out_read
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(out_read as usize, payload.len());
            assert_eq!(read_buf, payload);

            let mut quota_after_write = 0i64;
            assert_eq!(
                XGameSaveGetRemainingQuota(prov, &mut quota_after_write),
                KRAIT_STATUS_SUCCESS
            );
            assert!(quota_after_write <= quota_initial - payload.len() as i64);

            // Delete: staged delete removes file only on submit and recovers quota.
            let mut upd_del: KraitGameSaveUpdateHandle = ptr::null_mut();
            assert_eq!(
                XGameSaveCreateUpdate(cont, ptr::null(), &mut upd_del),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameSaveSubmitBlobDelete(upd_del, bname.as_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameSaveReadBlobData(
                    cont,
                    bname.as_ptr(),
                    read_buf.as_mut_ptr(),
                    read_buf.len() as u64,
                    &mut out_read
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XGameSaveSubmitUpdate(upd_del), KRAIT_STATUS_SUCCESS);
            XGameSaveCloseUpdate(upd_del);

            let mut quota_after_del = 0i64;
            assert_eq!(
                XGameSaveGetRemainingQuota(prov, &mut quota_after_del),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(quota_after_del, quota_initial);

            XGameSaveCloseContainer(cont);
            XGameSaveCloseProvider(prov);
        });
    }
}

#[test]
fn test_invite_and_protocol_uri_dispatch_and_unregister() {
    unsafe {
        with_init("invite_protocol_uri", || {
            let mut q: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreate(
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    &mut q
                ),
                KRAIT_STATUS_SUCCESS
            );
            std::env::set_var("KRAIT_INVITE_URI", "ms-xbl-12345678://invite?id=1");
            std::env::set_var("KRAIT_LAUNCH_URI", "ms-xbl-12345678://launch?mode=coop");

            let mut invite_out = String::new();
            let mut pending_out = String::new();
            let mut proto_out = String::new();
            let mut t_inv = 0u64;
            let mut t_pend = 0u64;
            let mut t_proto = 0u64;

            assert_eq!(
                XGameInviteRegisterForEvent(
                    q,
                    (&mut invite_out as *mut String).cast(),
                    test_uri_cb as *mut c_void,
                    &mut t_inv
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameInviteRegisterForPendingEvent(
                    q,
                    (&mut pending_out as *mut String).cast(),
                    test_uri_cb as *mut c_void,
                    &mut t_pend
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XGameProtocolRegisterForActivation(
                    q,
                    (&mut proto_out as *mut String).cast(),
                    test_uri_cb as *mut c_void,
                    &mut t_proto
                ),
                KRAIT_STATUS_SUCCESS
            );

            while XTaskQueueDispatch(q, KRAIT_TASK_QUEUE_PORT_COMPLETION, 10) != 0 {}

            std::env::remove_var("KRAIT_INVITE_URI");
            std::env::remove_var("KRAIT_LAUNCH_URI");

            assert_eq!(invite_out, "ms-xbl-12345678://invite?id=1");
            assert_eq!(pending_out, "ms-xbl-12345678://invite?id=1");
            assert_eq!(proto_out, "ms-xbl-12345678://launch?mode=coop");

            assert_eq!(XGameInviteUnregisterForEvent(t_inv, 1), 1);
            assert_eq!(XGameInviteUnregisterForEvent(t_inv, 1), 0);
            assert_eq!(XGameInviteUnregisterForPendingEvent(t_pend, 1), 1);
            assert_eq!(XGameInviteUnregisterForPendingEvent(t_pend, 1), 0);
            assert_eq!(XGameProtocolUnregisterForActivation(t_proto, 1), 1);
            assert_eq!(XGameProtocolUnregisterForActivation(t_proto, 1), 0);
            XTaskQueueCloseHandle(q);
        });
    }
}

#[test]
fn test_networking_connectivity_hint_offline_and_online() {
    unsafe {
        with_init("net_hint_offline", || {
            let mut hint = KraitConnectivityHint::default();
            assert_eq!(
                XNetworkingGetConnectivityHint(&mut hint),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(hint.connectivity_level, KRAIT_CONNECTIVITY_NONE);
            assert_eq!(hint.is_offline_mode, 1);
        });

        let _g = lock_global();
        std::env::set_var("KRAIT_OFFLINE", "0");
        assert_eq!(XGameRuntimeInitialize(), KRAIT_STATUS_SUCCESS);
        let mut hint = KraitConnectivityHint::default();
        assert_eq!(
            XNetworkingGetConnectivityHint(&mut hint),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(hint.connectivity_level, KRAIT_CONNECTIVITY_INTERNET_ACCESS);
        assert_eq!(hint.is_offline_mode, 0);
        XGameRuntimeUninitialize();
        std::env::set_var("KRAIT_OFFLINE", "1");
    }
}

#[test]
fn test_win64_output_struct_sizes_and_no_overwrites() {
    unsafe {
        with_init("abi_sizes", || {
            assert_eq!(std::mem::size_of::<XAppCaptureLocalResult>(), 56);
            assert_eq!(std::mem::size_of::<XClosedCaptionProperties>(), 28);
            assert_eq!(std::mem::size_of::<XDisplayHdrModeInfo>(), 12);
            assert_eq!(
                std::mem::size_of::<XGameUiWebAuthenticationResultData>(),
                24
            );

            let mut cap = [0xCDu8; 128];
            assert_eq!(
                XAppCaptureRecordTimespan(ptr::null(), 100, cap.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert!(cap[..56].iter().all(|&b| b == 0));
            assert!(cap[56..].iter().all(|&b| b == 0xCD));

            let prefix = CString::new("diag-prefix").unwrap();
            let mut diag = [0xEEu8; 264];
            assert_eq!(
                XAppCaptureTakeDiagnosticScreenshot(0, 0, prefix.as_ptr(), diag.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert!(diag[..256].iter().all(|&b| b == 0));
            assert!(diag[256..].iter().all(|&b| b == 0xEE));

            let mut ver = [0x5Au8; 16];
            let mut name = [0 as c_char; 8];
            assert_eq!(
                XGameStreamingGetTouchBundleVersion(0, ver.as_mut_ptr(), 8, name.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert!(ver[..8].iter().all(|&b| b == 0));
            assert!(ver[8..].iter().all(|&b| b == 0x5A));

            let mut hdr_res = 9u32;
            let mut limits = [0x77u8; 16];
            assert_eq!(
                XDisplayTryEnableHdrMode(&mut hdr_res, limits.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert!(limits[..12].iter().all(|&b| b == 0));
            assert!(limits[12..].iter().all(|&b| b == 0x77));

            let mut ablk = KraitAsyncBlock::default();
            let mut wsz = 0usize;
            assert_eq!(
                XGameUiShowWebAuthenticationResultSize(&mut ablk, &mut wsz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(wsz, 24);
            let mut wres: *mut c_void = ptr::dangling_mut();
            let mut used = 0usize;
            let mut small = [0u8; 16];
            assert_eq!(
                XGameUiShowWebAuthenticationResult(
                    &mut ablk,
                    small.len(),
                    small.as_mut_ptr(),
                    &mut wres,
                    &mut used
                ),
                krait_abi::KRAIT_STATUS_NO_MEMORY
            );
            assert!(wres.is_null());
            assert_eq!(used, 24);
            let mut full = [0x99u8; 32];
            assert_eq!(
                XGameUiShowWebAuthenticationResult(
                    &mut ablk,
                    24,
                    full.as_mut_ptr(),
                    &mut wres,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(wres, full.as_mut_ptr().cast());
            assert!(full[..24].iter().all(|&b| b == 0));
            assert!(full[24..].iter().all(|&b| b == 0x99));
        });
    }
}

#[test]
fn test_async_self_free_in_callback_and_task_queue_terminate_cancels() {
    extern "win64" fn free_async_on_complete(blk: *mut KraitAsyncBlock) {
        if !blk.is_null() {
            unsafe {
                drop(Box::from_raw(blk));
            }
        }
    }
    unsafe extern "win64" fn complete_and_free_work(blk: *mut KraitAsyncBlock) -> i32 {
        XAsyncComplete(blk, KRAIT_STATUS_SUCCESS, 0);
        KRAIT_STATUS_SUCCESS
    }
    extern "win64" fn record_canceled(ctx: *mut c_void, canceled: u32) {
        if !ctx.is_null() {
            unsafe {
                (*ctx.cast::<AtomicU32>()).store(canceled + 1, Ordering::SeqCst);
            }
        }
    }
    unsafe {
        with_init("async_free_tq_cancel", || {
            let blk = Box::into_raw(Box::new(KraitAsyncBlock {
                callback: Some(free_async_on_complete),
                ..Default::default()
            }));
            assert_eq!(
                XAsyncRun(blk, Some(complete_and_free_work)),
                KRAIT_STATUS_SUCCESS
            );

            let blk2 = Box::into_raw(Box::new(KraitAsyncBlock {
                callback: Some(free_async_on_complete),
                ..Default::default()
            }));
            assert_eq!(
                XAsyncBegin(
                    blk2,
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    complete_and_free_work as *const () as *mut c_void
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XAsyncSchedule(blk2, 0), KRAIT_STATUS_SUCCESS);

            // Manual queue terminate must invoke queued callbacks with canceled = 1.
            let mut q: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreate(
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    KRAIT_TASK_QUEUE_DISPATCH_MANUAL,
                    &mut q
                ),
                KRAIT_STATUS_SUCCESS
            );
            let saw_cancel = AtomicU32::new(0);
            assert_eq!(
                XTaskQueueSubmitCallback(
                    q,
                    KRAIT_TASK_QUEUE_PORT_WORK,
                    (&saw_cancel as *const AtomicU32).cast_mut().cast(),
                    Some(record_canceled)
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XTaskQueueTerminate(q, 1, ptr::null_mut(), None),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(saw_cancel.load(Ordering::SeqCst), 2);
            XTaskQueueCloseHandle(q);
        });
    }
}

#[test]
fn test_networking_and_invite_unregister_wait_blocks_inflight() {
    struct SyncCtx {
        entered: std::sync::Barrier,
        release: std::sync::Barrier,
        done: AtomicU32,
    }
    unsafe extern "win64" fn blocking_hint_cb(
        ctx: *mut c_void,
        _hint: *const KraitConnectivityHint,
    ) {
        let sc = &*ctx.cast::<SyncCtx>();
        sc.entered.wait();
        sc.release.wait();
        sc.done.store(1, Ordering::SeqCst);
    }
    unsafe {
        with_init("net_unreg_wait", || {
            let mut q: KraitTaskQueueHandle = ptr::null_mut();
            assert_eq!(
                XTaskQueueCreate(
                    KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL,
                    KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL,
                    &mut q
                ),
                KRAIT_STATUS_SUCCESS
            );
            let sc = std::sync::Arc::new(SyncCtx {
                entered: std::sync::Barrier::new(2),
                release: std::sync::Barrier::new(2),
                done: AtomicU32::new(0),
            });
            let mut tok = 0u64;
            assert_eq!(
                XNetworkingRegisterConnectivityHintChanged(
                    q,
                    std::sync::Arc::as_ptr(&sc).cast_mut().cast(),
                    blocking_hint_cb as *const () as *mut c_void,
                    &mut tok
                ),
                KRAIT_STATUS_SUCCESS
            );
            sc.entered.wait();
            let sc_rel = std::sync::Arc::clone(&sc);
            let releaser = std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(40));
                sc_rel.release.wait();
            });
            assert_eq!(XNetworkingUnregisterConnectivityHintChanged(tok, 1), 1);
            assert_eq!(sc.done.load(Ordering::SeqCst), 1);
            releaser.join().unwrap();
            XTaskQueueCloseHandle(q);
        });
    }
}

#[test]
fn gdk_2026_exports_and_real_dlc_discovery_and_mount() {
    let _guard = lock_global();
    unsafe {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let game_root = std::env::temp_dir().join(format!("krait_dlc_test_{stamp}"));
        let dlc_dir = game_root.join("DLC").join("SampleExpansion");
        std::fs::create_dir_all(&dlc_dir).unwrap();
        std::fs::write(
            dlc_dir.join("MicrosoftGame.config"),
            "<Game><Identity Name=\"Sample.DlcPack\"/><StoreId>999999999999</StoreId><ShellVisuals DefaultDisplayName=\"Sample Expansion\"/></Game>",
        )
        .unwrap();

        let prev_game = std::env::var_os("KRAIT_GAME_DIR");
        let prev_dlc = std::env::var_os("KRAIT_DLC_DIR");
        let prev_hdr = std::env::var_os("KRAIT_HDR_ENABLED");
        let prev_cid = std::env::var_os("KRAIT_CLIENT_ID");
        std::env::set_var("KRAIT_GAME_DIR", &game_root);
        std::env::remove_var("KRAIT_DLC_DIR");
        std::env::set_var("KRAIT_HDR_ENABLED", "1");
        std::env::set_var("KRAIT_CLIENT_ID", "11111111-2222-4333-8444-555555555555");

        let root_c = CString::new(game_root.to_str().unwrap()).unwrap();
        let opts = XGameRuntimeOptions {
            options: 0,
            _pad: 0,
            game_config_source: root_c.as_ptr(),
        };
        assert_eq!(
            XGameRuntimeInitializeWithOptions(&opts),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(XSystemAllowFullDownloadBandwidth(1), KRAIT_STATUS_SUCCESS);

        let mut cid = [0i8; 64];
        let mut used = 0usize;
        assert_eq!(
            XGameGetClientId(cid.len(), cid.as_mut_ptr(), &mut used),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            std::ffi::CStr::from_ptr(cid.as_ptr()).to_str().unwrap(),
            "11111111-2222-4333-8444-555555555555"
        );

        let mut hdr_mode = 0u32;
        let mut hdr_info = XDisplayHdrModeInfo::default();
        assert_eq!(
            XDisplayGetHdrMode(&mut hdr_mode, &mut hdr_info),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(hdr_mode, 1);
        assert!(hdr_info.max_tone_map_luminance > 500.0);

        let mut user: KraitUserHandle = ptr::null_mut();
        assert_eq!(
            XUserFindUserByDevice(ptr::null(), &mut user),
            KRAIT_STATUS_SUCCESS
        );
        assert!(!user.is_null());

        let mut blk = KraitAsyncBlock::default();
        assert_eq!(
            XUserGetMsaTokenSilentlyAsync(user, ptr::null(), &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        let mut tok_sz = 0usize;
        assert_eq!(
            XUserGetMsaTokenSilentlyResultSize(&mut blk, &mut tok_sz),
            KRAIT_STATUS_SUCCESS
        );
        let mut tok_buf = vec![0i8; tok_sz];
        assert_eq!(
            XUserGetMsaTokenSilentlyResult(
                &mut blk,
                tok_buf.len(),
                tok_buf.as_mut_ptr(),
                &mut used
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert!(!tok_buf.is_empty());

        let mut store_ctx: KraitStoreContextHandle = ptr::null_mut();
        assert_eq!(
            XStoreCreateContext(user, &mut store_ctx),
            KRAIT_STATUS_SUCCESS
        );
        let mut gift_blk = KraitAsyncBlock::default();
        assert_eq!(
            XStoreShowGiftingUIAsync(
                store_ctx,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                &mut gift_blk
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            XStoreShowGiftingUIResult(&mut gift_blk),
            KRAIT_STATUS_SUCCESS
        );

        // Enumerate real discovered DLC packages.
        struct EnumCollect {
            pkg_ids: Vec<String>,
            store_ids: Vec<String>,
            names: Vec<String>,
        }
        unsafe extern "win64" fn on_pkg(ctx: *mut c_void, d: *const XPackageDetails) -> u8 {
            let col = &mut *ctx.cast::<EnumCollect>();
            col.pkg_ids.push(
                std::ffi::CStr::from_ptr((*d).package_identifier)
                    .to_string_lossy()
                    .into_owned(),
            );
            col.store_ids.push(
                std::ffi::CStr::from_ptr((*d).store_id)
                    .to_string_lossy()
                    .into_owned(),
            );
            col.names.push(
                std::ffi::CStr::from_ptr((*d).display_name)
                    .to_string_lossy()
                    .into_owned(),
            );
            1
        }
        let mut col = EnumCollect {
            pkg_ids: Vec::new(),
            store_ids: Vec::new(),
            names: Vec::new(),
        };
        assert_eq!(
            XPackageEnumeratePackages(
                1,
                0,
                (&mut col as *mut EnumCollect).cast(),
                on_pkg as *const () as *mut c_void
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(col.pkg_ids, vec!["Sample.DlcPack_1.0.0.0_x64__krait"]);
        assert_eq!(col.store_ids, vec!["999999999999"]);
        assert_eq!(col.names, vec!["Sample Expansion"]);

        // Mount DLC by StoreId and verify exact mounted directory.
        let sid_c = CString::new("999999999999").unwrap();
        let mut mblk = KraitAsyncBlock::default();
        assert_eq!(
            XPackageMountWithUiAsync(sid_c.as_ptr(), &mut mblk),
            KRAIT_STATUS_SUCCESS
        );
        let mut mhandle: *mut c_void = ptr::null_mut();
        assert_eq!(
            XPackageMountWithUiResult(&mut mblk, &mut mhandle),
            KRAIT_STATUS_SUCCESS
        );
        let mut msz = 0usize;
        assert_eq!(
            XPackageGetMountPathSize(mhandle, &mut msz),
            KRAIT_STATUS_SUCCESS
        );
        let mut mbuf = vec![0i8; msz];
        assert_eq!(
            XPackageGetMountPath(mhandle, mbuf.len(), mbuf.as_mut_ptr()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            std::ffi::CStr::from_ptr(mbuf.as_ptr()).to_str().unwrap(),
            dlc_dir.to_str().unwrap()
        );
        XPackageCloseMountHandle(mhandle);

        // Add-on license count reflects discovered DLC.
        let mut lblk = KraitAsyncBlock::default();
        assert_eq!(
            XStoreQueryAddOnLicensesAsync(store_ctx, &mut lblk),
            KRAIT_STATUS_SUCCESS
        );
        let mut lcount = 0u32;
        assert_eq!(
            XStoreQueryAddOnLicensesResultCount(&mut lblk, &mut lcount),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(lcount, 1);
        let mut lics = [KraitStoreLicense::default(); 1];
        assert_eq!(
            XStoreQueryAddOnLicensesResult(&mut lblk, 1, lics.as_mut_ptr()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(lics[0].is_active, 1);

        XStoreCloseContext(store_ctx);
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();

        if let Some(v) = prev_game {
            std::env::set_var("KRAIT_GAME_DIR", v);
        } else {
            std::env::remove_var("KRAIT_GAME_DIR");
        }
        if let Some(v) = prev_dlc {
            std::env::set_var("KRAIT_DLC_DIR", v);
        }
        if let Some(v) = prev_hdr {
            std::env::set_var("KRAIT_HDR_ENABLED", v);
        } else {
            std::env::remove_var("KRAIT_HDR_ENABLED");
        }
        if let Some(v) = prev_cid {
            std::env::set_var("KRAIT_CLIENT_ID", v);
        } else {
            std::env::remove_var("KRAIT_CLIENT_ID");
        }
        let _ = std::fs::remove_dir_all(&game_root);
    }
}
