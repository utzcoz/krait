// SPDX-License-Identifier: GPL-3.0-only

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use krait_xal::*;
use krait_xgameruntime::{KraitAsyncBlock, XGameRuntimeInitialize, XGameRuntimeUninitialize};
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::ptr;
use std::sync::{Mutex, MutexGuard};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn lock_global() -> MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe fn with_xal<F: FnOnce()>(tag: &str, f: F) {
    let _g = lock_global();
    let dir = std::env::temp_dir().join(format!("krait_xal_{}_{}", std::process::id(), tag));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("save")).unwrap();
    fs::create_dir_all(dir.join("profile")).unwrap();
    std::env::set_var("KRAIT_OFFLINE", "1");
    std::env::set_var("KRAIT_SAVE_DIR", dir.join("save"));
    std::env::set_var("KRAIT_PROFILE_DIR", dir.join("profile"));
    assert_eq!(XGameRuntimeInitialize(), KRAIT_STATUS_SUCCESS);

    let client_id = CString::new("00000000-0000-0000-0000-000000000000").unwrap();
    let sandbox = CString::new("RETAIL").unwrap();
    let args = XalInitArgs {
        client_id: client_id.as_ptr(),
        title_id: 0x1234_5678,
        sandbox: sandbox.as_ptr(),
    };
    assert_eq!(XalInitialize(&args, ptr::null_mut()), KRAIT_STATUS_SUCCESS);
    assert!(xal_is_initialized());
    assert_eq!(xal_title_id(), 0x1234_5678);

    f();

    let mut cblk = KraitAsyncBlock::default();
    assert_eq!(XalCleanupAsync(&mut cblk), KRAIT_STATUS_SUCCESS);
    assert_eq!(XalCleanupResult(&mut cblk), KRAIT_STATUS_SUCCESS);
    assert!(!xal_is_initialized());
    XGameRuntimeUninitialize();
    let _ = fs::remove_dir_all(&dir);
}

unsafe extern "win64" fn test_alloc(size: usize, _ty: u32) -> *mut c_void {
    let layout = std::alloc::Layout::from_size_align(size.max(1), 8).unwrap();
    std::alloc::alloc(layout).cast()
}

unsafe extern "win64" fn test_free(p: *mut c_void, _ty: u32) {
    if !p.is_null() {
        let layout = std::alloc::Layout::from_size_align(1, 8).unwrap();
        std::alloc::dealloc(p.cast(), layout);
    }
}

#[test]
fn test_xal_lifecycle_version_and_mem_hooks() {
    unsafe {
        with_xal("life", || {
            let mut ver = XalVersion::default();
            assert_eq!(XalGetVersion(&mut ver), KRAIT_STATUS_SUCCESS);
            assert!(ver.major >= 2024);

            let mut max_u = 0u32;
            assert_eq!(XalGetMaxUsers(&mut max_u), KRAIT_STATUS_SUCCESS);
            assert!(max_u >= 1);

            let mut present = 0u8;
            assert_eq!(
                XalGetDeviceUserIsPresent(&mut present),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(present, 1);

            assert_eq!(
                XalMemSetFunctions(Some(test_alloc), Some(test_free)),
                KRAIT_STATUS_SUCCESS
            );
            let mut a = None;
            let mut f = None;
            assert_eq!(XalMemGetFunctions(&mut a, &mut f), KRAIT_STATUS_SUCCESS);
            assert!(a.is_some() && f.is_some());
            assert_eq!(XalMemSetFunctions(None, None), KRAIT_STATUS_SUCCESS);
        });
    }
}

#[test]
fn test_xal_silent_and_ui_sign_in() {
    unsafe {
        with_xal("signin", || {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XalTryAddDefaultUserSilentlyAsync(ptr::null_mut(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut u1: XalUserHandle = ptr::null_mut();
            assert_eq!(
                XalTryAddDefaultUserSilentlyResult(&mut blk, &mut u1),
                KRAIT_STATUS_SUCCESS
            );
            assert!(!u1.is_null());

            assert_eq!(
                XalAddUserWithUiAsync(ptr::null_mut(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut u2: XalUserHandle = ptr::null_mut();
            assert_eq!(
                XalAddUserWithUiResult(&mut blk, &mut u2),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XalUserCompare(u1, u2), 0);

            XalUserCloseHandle(u2);
            XalUserCloseHandle(u1);
        });
    }
}

#[test]
fn test_xal_user_duplicate_find_and_properties() {
    unsafe {
        with_xal("props", || {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XalTryAddDefaultUserSilentlyAsync(ptr::null_mut(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut u1: XalUserHandle = ptr::null_mut();
            assert_eq!(
                XalTryAddDefaultUserSilentlyResult(&mut blk, &mut u1),
                KRAIT_STATUS_SUCCESS
            );

            let mut dup: XalUserHandle = ptr::null_mut();
            assert_eq!(XalUserDuplicateHandle(u1, &mut dup), KRAIT_STATUS_SUCCESS);
            assert_eq!(XalUserCompare(u1, dup), 0);
            assert_eq!(XalUserIsDevice(u1), 0);
            assert_eq!(XalUserIsDevice(ptr::null_mut()), 0);

            let mut xuid = 0u64;
            let mut lid = 0u64;
            assert_eq!(XalUserGetId(dup, &mut xuid), KRAIT_STATUS_SUCCESS);
            assert_ne!(xuid, 0);
            assert_eq!(XalUserGetLocalId(dup, &mut lid), KRAIT_STATUS_SUCCESS);

            let mut found: XalUserHandle = ptr::null_mut();
            assert_eq!(XalFindUserByLocalId(lid, &mut found), KRAIT_STATUS_SUCCESS);
            XalUserCloseHandle(found);

            let mut gt = [0 as c_char; 64];
            let mut used = 0usize;
            assert_eq!(
                XalUserGetGamertag(dup, 0, 64, gt.as_mut_ptr(), &mut used),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(CStr::from_ptr(gt.as_ptr()).to_str().unwrap(), "KraitPlayer");
            let mut tiny_gt = [0 as c_char; 4];
            let mut needed = 0usize;
            assert_eq!(
                XalUserGetGamertag(dup, 0, 4, tiny_gt.as_mut_ptr(), &mut needed),
                0x8007_007Au32 as i32
            );
            assert!(needed > 4);

            let mut st = 99u32;
            let mut age = 0u32;
            let mut guest = 1u8;
            assert_eq!(XalUserGetState(dup, &mut st), KRAIT_STATUS_SUCCESS);
            assert_eq!(st, 0);
            assert_eq!(XalUserGetAgeGroup(dup, &mut age), KRAIT_STATUS_SUCCESS);
            assert_eq!(XalUserGetIsGuest(dup, &mut guest), KRAIT_STATUS_SUCCESS);
            assert_eq!(guest, 0);

            XalUserCloseHandle(dup);
            XalUserCloseHandle(u1);
        });
    }
}

#[test]
fn test_xal_gamerpic_png() {
    unsafe {
        with_xal("pic", || {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XalTryAddDefaultUserSilentlyAsync(ptr::null_mut(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut u: XalUserHandle = ptr::null_mut();
            assert_eq!(
                XalTryAddDefaultUserSilentlyResult(&mut blk, &mut u),
                KRAIT_STATUS_SUCCESS
            );

            assert_eq!(
                XalUserGetGamerPictureAsync(u, 1, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut sz = 0usize;
            assert_eq!(
                XalUserGetGamerPictureResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert!(sz >= 8);
            let mut buf = vec![0u8; sz];
            let mut used = 0usize;
            assert_eq!(
                XalUserGetGamerPictureResult(&mut blk, sz, buf.as_mut_ptr(), &mut used),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(&buf[..8], b"\x89PNG\r\n\x1a\n");

            XalUserCloseHandle(u);
        });
    }
}

#[test]
fn test_xal_token_and_signature() {
    unsafe {
        with_xal("tok", || {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XalTryAddDefaultUserSilentlyAsync(ptr::null_mut(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut u: XalUserHandle = ptr::null_mut();
            assert_eq!(
                XalTryAddDefaultUserSilentlyResult(&mut blk, &mut u),
                KRAIT_STATUS_SUCCESS
            );

            let get = CString::new("GET").unwrap();
            let url = CString::new("https://xal.example.org").unwrap();
            let req_args = XalUserGetTokenAndSignatureArgs {
                method: get.as_ptr(),
                url: url.as_ptr(),
                header_count: 0,
                headers: ptr::null(),
                body_size: 0,
                body: ptr::null(),
                force_refresh: 0,
                all_users: 0,
            };
            assert_eq!(
                XalUserGetTokenAndSignatureSilentlyAsync(u, &req_args, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut sz = 0usize;
            assert_eq!(
                XalUserGetTokenAndSignatureSilentlyResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert!(sz > core::mem::size_of::<XalUserGetTokenAndSignatureData>());
            let mut buf = vec![0u8; sz];
            let mut out_data: *mut XalUserGetTokenAndSignatureData = ptr::null_mut();
            let mut used = 0usize;
            assert_eq!(
                XalUserGetTokenAndSignatureSilentlyResult(
                    &mut blk,
                    sz,
                    buf.as_mut_ptr().cast(),
                    &mut out_data,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert!(!out_data.is_null());
            assert!(CStr::from_ptr((*out_data).token)
                .to_str()
                .unwrap()
                .contains("offline"));

            XalUserCloseHandle(u);
        });
    }
}

#[test]
fn test_xal_privileges_and_resolve_issue() {
    unsafe {
        with_xal("priv", || {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XalTryAddDefaultUserSilentlyAsync(ptr::null_mut(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut u: XalUserHandle = ptr::null_mut();
            assert_eq!(
                XalTryAddDefaultUserSilentlyResult(&mut blk, &mut u),
                KRAIT_STATUS_SUCCESS
            );

            let mut allowed = 0u8;
            let mut reason = 9u32;
            assert_eq!(
                XalUserCheckPrivilege(u, 1, &mut allowed, &mut reason),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(allowed, 1);
            assert_eq!(reason, 0);

            assert_eq!(
                XalUserResolveIssueWithUiAsync(u, ptr::null(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XalUserResolveIssueWithUiResult(&mut blk),
                KRAIT_STATUS_SUCCESS
            );

            XalUserCloseHandle(u);
        });
    }
}

#[test]
fn test_xal_change_events() {
    unsafe {
        with_xal("ev", || {
            let mut tok = 0u64;
            assert_eq!(
                XalUserRegisterForChangeEvent(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut tok
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert!(tok > 0);
            assert_eq!(XalUserUnregisterForChangeEvent(tok, 1), 1);
        });
    }
}

#[test]
fn test_xal_platform_web_and_storage_hooks() {
    unsafe {
        with_xal("plat", || {
            assert_eq!(
                XalPlatformWebSetEventHandler(ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XalPlatformStorageSetEventHandlers(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XalPlatformWebShowUrlResult(ptr::null_mut(), 0, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XalPlatformStorageWriteResult(ptr::null_mut(), 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XalPlatformStorageReadResult(ptr::null_mut(), 0, 0, ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XalPlatformStorageClearResult(ptr::null_mut(), 0),
                KRAIT_STATUS_SUCCESS
            );
        });
    }
}

#[test]
fn test_xal_sign_out() {
    unsafe {
        with_xal("signout", || {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XalTryAddDefaultUserSilentlyAsync(ptr::null_mut(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut u: XalUserHandle = ptr::null_mut();
            assert_eq!(
                XalTryAddDefaultUserSilentlyResult(&mut blk, &mut u),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XalSignOutUserAsync(u, &mut blk), KRAIT_STATUS_SUCCESS);
            assert_eq!(XalSignOutUserResult(&mut blk), KRAIT_STATUS_SUCCESS);
            XalUserCloseHandle(u);
        });
    }
}

#[test]
fn test_xal_error_paths() {
    unsafe {
        assert_eq!(
            XalInitialize(ptr::null(), ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XalCleanupAsync(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XalGetVersion(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XalGetDeviceUserIsPresent(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XalSignOutUserAsync(ptr::null_mut(), ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XalMemGetFunctions(ptr::null_mut(), ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
    }
}

#[test]
fn test_xal_abi_alignment_and_insufficient_buffer() {
    assert_eq!(core::mem::size_of::<XalUserGetTokenAndSignatureArgs>(), 56);
    unsafe {
        with_xal("align_buf", || {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XalTryAddDefaultUserSilentlyAsync(ptr::null_mut(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut u: XalUserHandle = ptr::null_mut();
            assert_eq!(
                XalTryAddDefaultUserSilentlyResult(&mut blk, &mut u),
                KRAIT_STATUS_SUCCESS
            );

            let get = CString::new("GET").unwrap();
            let url = CString::new("https://xal.example.org").unwrap();
            let req_args = XalUserGetTokenAndSignatureArgs {
                method: get.as_ptr(),
                url: url.as_ptr(),
                header_count: 0,
                headers: ptr::null(),
                body_size: 0,
                body: ptr::null(),
                force_refresh: 0,
                all_users: 0,
            };
            assert_eq!(
                XalUserGetTokenAndSignatureSilentlyAsync(u, &req_args, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut sz = 0usize;
            assert_eq!(
                XalUserGetTokenAndSignatureSilentlyResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );

            let mut small = [0u8; 4];
            let mut out_data: *mut XalUserGetTokenAndSignatureData = ptr::null_mut();
            let mut used = 0usize;
            assert_eq!(
                XalUserGetTokenAndSignatureSilentlyResult(
                    &mut blk,
                    small.len(),
                    small.as_mut_ptr().cast(),
                    &mut out_data,
                    &mut used
                ),
                0x8007_007Au32 as i32
            );
            assert!(used >= sz.saturating_sub(7));

            let mut buf = vec![0u8; sz + 1];
            let unaligned = buf.as_mut_ptr().add(1);
            assert_eq!(
                XalUserGetTokenAndSignatureSilentlyResult(
                    &mut blk,
                    sz,
                    unaligned.cast(),
                    &mut out_data,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert!(!out_data.is_null());
            assert_eq!(
                (out_data as usize) % core::mem::align_of::<XalUserGetTokenAndSignatureData>(),
                0
            );
            XalUserCloseHandle(u);
        });
    }
}
