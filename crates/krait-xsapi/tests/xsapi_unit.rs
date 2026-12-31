// SPDX-License-Identifier: GPL-3.0-only

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_SUCCESS};
use krait_libhttpclient::mock::{
    HCMockAddMock, HCMockCallCreate, HCMockClearMocks, HCMockResponseSetResponseBodyBytes,
    HCMockResponseSetStatusCode,
};
use krait_libhttpclient::{HCCleanup, HCInitialize};
use krait_xgameruntime::{
    KraitAsyncBlock, KraitUserHandle, XGameRuntimeInitialize, XGameRuntimeUninitialize,
    XUserAddAsync, XUserAddResult, XUserCloseHandle,
};
use krait_xsapi::*;
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::ptr;
use std::sync::{Mutex, MutexGuard};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn lock_global() -> MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe fn with_xbl<F: FnOnce(XblContextHandle, KraitUserHandle)>(tag: &str, f: F) {
    let _g = lock_global();
    let dir = std::env::temp_dir().join(format!("krait_xsapi_{}_{}", std::process::id(), tag));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("save")).unwrap();
    fs::create_dir_all(dir.join("profile")).unwrap();
    std::env::set_var("KRAIT_OFFLINE", "1");
    std::env::set_var("KRAIT_NOTIFICATIONS", "0");
    std::env::set_var("KRAIT_SAVE_DIR", dir.join("save"));
    std::env::set_var("KRAIT_ACHIEVEMENTS_DIR", dir.join("save").join("xsapi"));
    std::env::set_var("KRAIT_PROFILE_DIR", dir.join("profile"));
    std::env::remove_var("KRAIT_GAMERTAG");
    std::env::remove_var("KRAIT_XUID");
    std::env::remove_var("KRAIT_XODUS_TOKEN");
    std::env::remove_var("KRAIT_XBL_ACHIEVEMENTS_URL");
    assert_eq!(XGameRuntimeInitialize(), KRAIT_STATUS_SUCCESS);

    let scid = CString::new(XBL_DEFAULT_SCID).unwrap();
    assert_eq!(
        XblWrapper_XblInitialize(scid.as_ptr(), ptr::null_mut()),
        KRAIT_STATUS_SUCCESS
    );

    let mut u_blk = KraitAsyncBlock::default();
    assert_eq!(XUserAddAsync(0, &mut u_blk), KRAIT_STATUS_SUCCESS);
    let mut user: KraitUserHandle = ptr::null_mut();
    assert_eq!(XUserAddResult(&mut u_blk, &mut user), KRAIT_STATUS_SUCCESS);

    let mut ctx: XblContextHandle = ptr::null_mut();
    assert_eq!(XblContextCreateHandle(user, &mut ctx), KRAIT_STATUS_SUCCESS);

    f(ctx, user);

    XblContextCloseHandle(ctx);
    XUserCloseHandle(user);
    let mut c_blk = KraitAsyncBlock::default();
    assert_eq!(XblCleanupAsync(&mut c_blk), KRAIT_STATUS_SUCCESS);
    XGameRuntimeUninitialize();
    let _ = fs::remove_dir_all(&dir);
}

unsafe extern "win64" fn dummy_alloc(size: usize, _ty: u32) -> *mut c_void {
    let layout = std::alloc::Layout::from_size_align(size.max(1), 8).unwrap();
    std::alloc::alloc(layout).cast()
}

unsafe extern "win64" fn dummy_free(ptr: *mut c_void, _ty: u32) {
    if !ptr.is_null() {
        let layout = std::alloc::Layout::from_size_align(1, 8).unwrap();
        std::alloc::dealloc(ptr.cast(), layout);
    }
}

#[test]
fn test_xbl_init_cleanup_mem_and_scid() {
    unsafe {
        with_xbl("init", |_ctx, _user| {
            let mut scid_ptr: *const c_char = ptr::null();
            assert_eq!(XblGetScid(&mut scid_ptr), KRAIT_STATUS_SUCCESS);
            assert_eq!(CStr::from_ptr(scid_ptr).to_str().unwrap(), XBL_DEFAULT_SCID);
            assert!(XblGetAsyncQueue().is_null());
            assert_eq!(XblGetErrorCondition(KRAIT_STATUS_SUCCESS), 0);
            assert_eq!(XblGetErrorCondition(KRAIT_STATUS_INVALID_PARAMETER), 2);
            assert_eq!(XblGetErrorCondition(KRAIT_STATUS_NOT_FOUND), 4);

            assert_eq!(
                XblMemSetFunctions(Some(dummy_alloc), Some(dummy_free)),
                KRAIT_STATUS_SUCCESS
            );
            let mut a: Option<XblMemAllocFunction> = None;
            let mut f: Option<XblMemFreeFunction> = None;
            assert_eq!(XblMemGetFunctions(&mut a, &mut f), KRAIT_STATUS_SUCCESS);
            assert!(a.is_some() && f.is_some());
            assert_eq!(XblMemSetFunctions(None, None), KRAIT_STATUS_SUCCESS);

            let mut sda = [0 as c_char; 64];
            let dev = CString::new("dev0").unwrap();
            assert_eq!(
                XblFormatSecureDeviceAddress(dev.as_ptr(), sda.as_mut_ptr(), 64),
                KRAIT_STATUS_SUCCESS
            );
            assert!(CStr::from_ptr(sda.as_ptr())
                .to_str()
                .unwrap()
                .contains("dev0"));
            assert_eq!(
                XblSetOverrideConfiguration(ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            XblDisableAssertsForXboxLiveThrottlingInDevSandboxes(0);
        });
    }
}

#[test]
fn test_xbl_context_and_settings() {
    unsafe {
        with_xbl("ctx", |ctx, _user| {
            let mut dup: XblContextHandle = ptr::null_mut();
            assert_eq!(
                XblContextDuplicateHandle(ctx, &mut dup),
                KRAIT_STATUS_SUCCESS
            );
            let mut u: KraitUserHandle = ptr::null_mut();
            assert_eq!(XblContextGetUser(dup, &mut u), KRAIT_STATUS_SUCCESS);
            XUserCloseHandle(u);

            let mut xuid = 0u64;
            assert_eq!(
                XblContextGetXboxUserId(dup, &mut xuid),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(xuid, XBL_DEFAULT_XUID);

            let mut v = 0u32;
            assert_eq!(
                XblContextSettingsSetHttpRetryDelay(dup, 7),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblContextSettingsGetHttpRetryDelay(dup, &mut v),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(v, 7);
            assert_eq!(
                XblContextSettingsSetHttpTimeoutWindow(dup, 45),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblContextSettingsGetHttpTimeoutWindow(dup, &mut v),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(v, 45);
            assert_eq!(
                XblContextSettingsSetLongHttpTimeout(dup, 600),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblContextSettingsGetLongHttpTimeout(dup, &mut v),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(v, 600);
            assert_eq!(
                XblContextSettingsSetWebsocketTimeoutWindow(dup, 120),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblContextSettingsGetWebsocketTimeoutWindow(dup, &mut v),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(v, 120);
            let mut qos = 0u8;
            assert_eq!(
                XblContextSettingsSetUseCrossPlatformQosServers(dup, 1),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblContextSettingsGetUseCrossPlatformQosServers(dup, &mut qos),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(qos, 1);

            XblContextCloseHandle(dup);
        });
    }
}

#[test]
fn test_xbl_achievements_persistence_and_paging() {
    unsafe {
        with_xbl("ach", |ctx, _user| {
            let ach_id = CString::new("ach_first_win").unwrap();
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XblAchievementsUpdateAchievementAsync(
                    ctx,
                    XBL_DEFAULT_XUID,
                    ach_id.as_ptr(),
                    100,
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblAchievementsUpdateAchievementForTitleIdAsync(
                    ctx,
                    XBL_DEFAULT_XUID,
                    1,
                    ptr::null(),
                    ach_id.as_ptr(),
                    50,
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );

            assert_eq!(
                XblAchievementsGetAchievementsForTitleIdAsync(
                    ctx,
                    XBL_DEFAULT_XUID,
                    1,
                    0,
                    0,
                    0,
                    0,
                    10,
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut res: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblAchievementsGetAchievementsForTitleIdResult(&mut blk, &mut res),
                KRAIT_STATUS_SUCCESS
            );
            let mut dup: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblAchievementsResultDuplicateHandle(res, &mut dup),
                KRAIT_STATUS_SUCCESS
            );
            let mut recs: *const XblAchievementRecord = ptr::null();
            let mut count = 0usize;
            assert_eq!(
                XblAchievementsResultGetAchievements(dup, &mut recs, &mut count),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(count, 1);
            assert_eq!((*recs).progress_state, 1);
            assert_eq!(
                CStr::from_ptr((*recs).id).to_str().unwrap(),
                "ach_first_win"
            );

            let mut has_next = 1u8;
            assert_eq!(
                XblAchievementsResultHasNext(dup, &mut has_next),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(has_next, 0);
            assert_eq!(
                XblAchievementsResultGetNextAsync(dup, 10, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut next_res: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblAchievementsResultGetNextResult(&mut blk, &mut next_res),
                KRAIT_STATUS_SUCCESS
            );
            XblAchievementsResultCloseHandle(next_res);
            XblAchievementsResultCloseHandle(dup);
            XblAchievementsResultCloseHandle(res);

            assert_eq!(
                XblAchievementsGetAchievementAsync(
                    ctx,
                    XBL_DEFAULT_XUID,
                    ptr::null(),
                    ach_id.as_ptr(),
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblAchievementsGetAchievementResult(&mut blk, &mut res),
                KRAIT_STATUS_SUCCESS
            );
            XblAchievementsResultCloseHandle(res);
        });
    }
}

#[test]
fn test_xbl_profile_queries() {
    unsafe {
        with_xbl("prof", |ctx, _user| {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XblProfileGetUserProfileAsync(ctx, XBL_DEFAULT_XUID, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut p = XblUserProfile::default();
            assert_eq!(
                XblProfileGetUserProfileResult(&mut blk, &mut p),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(p.xbox_user_id, XBL_DEFAULT_XUID);
            assert_eq!(
                CStr::from_ptr(p.gamertag.as_ptr()).to_str().unwrap(),
                "KraitPlayer"
            );

            let xuids = [100u64, 200u64];
            assert_eq!(
                XblProfileGetUserProfilesAsync(ctx, xuids.as_ptr(), 2, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut cnt = 0usize;
            assert_eq!(
                XblProfileGetUserProfilesResultCount(&mut blk, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(cnt, 2);
            let mut out = [XblUserProfile::default(); 2];
            assert_eq!(
                XblProfileGetUserProfilesResult(&mut blk, 2, out.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(out[1].xbox_user_id, 200);

            assert_eq!(
                XblProfileGetUserProfilesForSocialGroupAsync(ctx, ptr::null(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblProfileGetUserProfilesForSocialGroupResultCount(&mut blk, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(cnt, 1);
            assert_eq!(
                XblProfileGetUserProfilesForSocialGroupResult(&mut blk, 1, out.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
        });
    }
}

#[test]
fn test_xbl_user_statistics_and_title_managed_stats() {
    unsafe {
        with_xbl("stats", |ctx, _user| {
            let name = CString::new("score").unwrap();
            let val = CString::new("4200").unwrap();
            let stat = XblTitleManagedStatistic {
                statistic_name: name.as_ptr(),
                statistic_type: XBL_TITLE_MANAGED_STAT_TYPE_STRING,
                _pad: 0,
                number_value: 0.0,
                string_value: val.as_ptr(),
            };
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XblTitleManagedStatsWriteAsync(ctx, XBL_DEFAULT_XUID, &stat, 1, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblUserStatisticsGetSingleUserStatisticAsync(
                    ctx,
                    XBL_DEFAULT_XUID,
                    ptr::null(),
                    name.as_ptr(),
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut sz = 0usize;
            assert_eq!(
                XblUserStatisticsGetSingleUserStatisticResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert!(sz >= std::mem::size_of::<XblUserStatisticsResult>());
            let mut buf = vec![0u8; sz];
            let mut ptr_out: *mut c_void = ptr::null_mut();
            let mut used = 0usize;
            assert_eq!(
                XblUserStatisticsGetSingleUserStatisticResult(
                    &mut blk,
                    sz,
                    buf.as_mut_ptr(),
                    &mut ptr_out,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert!(!ptr_out.is_null());
            let stat_res = &*ptr_out.cast::<XblUserStatisticsResult>();
            assert_eq!(stat_res.xbox_user_id, XBL_DEFAULT_XUID);

            let name_ptr = name.as_ptr();
            assert_eq!(
                XblTitleManagedStatsUpdateStatsAsync(ctx, &stat, 1, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblTitleManagedStatsDeleteStatsAsync(ctx, &name_ptr, 1, &mut blk),
                KRAIT_STATUS_SUCCESS
            );

            assert_eq!(
                XblUserStatisticsGetSingleUserStatisticsAsync(
                    ctx,
                    0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblUserStatisticsGetSingleUserStatisticsResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblUserStatisticsGetSingleUserStatisticsResult(
                    &mut blk,
                    buf.len(),
                    buf.as_mut_ptr(),
                    &mut ptr_out,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblUserStatisticsGetMultipleUserStatisticsAsync(
                    ctx,
                    ptr::null(),
                    0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblUserStatisticsGetMultipleUserStatisticsResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            let mut count = 99usize;
            assert_eq!(
                XblUserStatisticsGetMultipleUserStatisticsResult(
                    &mut blk,
                    buf.len(),
                    buf.as_mut_ptr(),
                    &mut ptr_out,
                    &mut count,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(count, 1);
            assert_eq!(
                XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsAsync(
                    ctx,
                    ptr::null(),
                    0,
                    ptr::null(),
                    0,
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsResultSize(&mut blk, &mut sz), KRAIT_STATUS_SUCCESS);
            count = 99;
            assert_eq!(
                XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsResult(
                    &mut blk,
                    buf.len(),
                    buf.as_mut_ptr(),
                    &mut ptr_out,
                    &mut count,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(count, 1);

            let tok =
                XblUserStatisticsAddStatisticChangedHandler(ctx, ptr::null_mut(), ptr::null_mut());
            assert!(tok > 0);
            XblUserStatisticsRemoveStatisticChangedHandler(ctx, tok);
            let mut sub: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblUserStatisticsSubscribeToStatisticChange(
                    ctx,
                    0,
                    ptr::null(),
                    ptr::null(),
                    &mut sub
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblUserStatisticsUnsubscribeFromStatisticChange(ctx, sub),
                KRAIT_STATUS_SUCCESS
            );
        });
    }
}

#[test]
fn test_xbl_leaderboards() {
    unsafe {
        with_xbl("lb", |ctx, _user| {
            let mut blk = KraitAsyncBlock::default();
            let mut sz = 0usize;
            let mut used = 0usize;
            let mut buf = [0u8; 128];
            let mut res: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblLeaderboardGetLeaderboardAsync(ctx, ptr::null(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblLeaderboardGetLeaderboardResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(sz, 96);
            assert_eq!(
                XblLeaderboardGetLeaderboardResult(
                    &mut blk,
                    128,
                    buf.as_mut_ptr(),
                    &mut res,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblLeaderboardResultGetNextAsync(res, 10, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblLeaderboardResultGetNextResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblLeaderboardResultGetNextResult(
                    &mut blk,
                    128,
                    buf.as_mut_ptr(),
                    &mut res,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
        });
    }
}

#[test]
fn test_xbl_title_storage_upload_download_delete_quota() {
    unsafe {
        with_xbl("ts", |ctx, _user| {
            let mut meta = XblTitleStorageBlobMetadata::default();
            let path_bytes = b"save/slot1.bin\0";
            for (dst, &b) in meta.blob_path.iter_mut().zip(path_bytes) {
                *dst = b as c_char;
            }
            let payload = b"XSAPI_STORAGE_BYTES";
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XblTitleStorageUploadBlobAsync(
                    ctx,
                    &meta,
                    payload.as_ptr(),
                    payload.len(),
                    0,
                    0,
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut out_meta = XblTitleStorageBlobMetadata::default();
            assert_eq!(
                XblTitleStorageUploadBlobResult(&mut blk, &mut out_meta),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(out_meta.length as usize, payload.len());

            let mut used_b = 0usize;
            let mut quota_b = 0usize;
            assert_eq!(
                XblTitleStorageGetQuotaAsync(ctx, ptr::null(), 0, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblTitleStorageGetQuotaResult(&mut blk, &mut used_b, &mut quota_b),
                KRAIT_STATUS_SUCCESS
            );
            assert!(used_b >= payload.len() && quota_b > used_b);

            let mut rbuf = [0u8; 64];
            assert_eq!(
                XblTitleStorageDownloadBlobAsync(
                    ctx,
                    &meta,
                    rbuf.as_mut_ptr(),
                    64,
                    0,
                    ptr::null(),
                    0,
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblTitleStorageDownloadBlobResult(&mut blk, &mut out_meta),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(&rbuf[..payload.len()], payload);

            assert_eq!(
                XblTitleStorageGetBlobMetadataAsync(
                    ctx,
                    ptr::null(),
                    0,
                    ptr::null(),
                    0,
                    0,
                    10,
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut mres: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblTitleStorageGetBlobMetadataResult(&mut blk, &mut mres),
                KRAIT_STATUS_SUCCESS
            );
            let mut mdup: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblTitleStorageBlobMetadataResultDuplicateHandle(mres, &mut mdup),
                KRAIT_STATUS_SUCCESS
            );
            let mut items: *const XblTitleStorageBlobMetadata = ptr::null();
            let mut cnt = 0usize;
            assert_eq!(
                XblTitleStorageBlobMetadataResultGetItems(mdup, &mut items, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(cnt, 1);
            let mut has_next = 1u8;
            assert_eq!(
                XblTitleStorageBlobMetadataResultHasNext(mdup, &mut has_next),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(has_next, 0);
            assert_eq!(
                XblTitleStorageBlobMetadataResultGetNextAsync(mdup, 10, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut mnext: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblTitleStorageBlobMetadataResultGetNextResult(&mut blk, &mut mnext),
                KRAIT_STATUS_SUCCESS
            );
            XblTitleStorageBlobMetadataResultCloseHandle(mnext);
            XblTitleStorageBlobMetadataResultCloseHandle(mdup);
            XblTitleStorageBlobMetadataResultCloseHandle(mres);

            assert_eq!(
                XblTitleStorageDeleteBlobAsync(ctx, &meta, 0, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblTitleStorageDownloadBlobAsync(
                    ctx,
                    &meta,
                    rbuf.as_mut_ptr(),
                    64,
                    0,
                    ptr::null(),
                    0,
                    &mut blk
                ),
                KRAIT_STATUS_NOT_FOUND
            );
        });
    }
}

#[test]
fn test_xbl_presence_and_tracking() {
    unsafe {
        with_xbl("pres", |ctx, _user| {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XblPresenceSetPresenceAsync(ctx, 1, ptr::null(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPresenceGetPresenceAsync(ctx, XBL_DEFAULT_XUID, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut rec: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblPresenceGetPresenceResult(&mut blk, &mut rec),
                KRAIT_STATUS_SUCCESS
            );
            let mut dup: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblPresenceRecordDuplicateHandle(rec, &mut dup),
                KRAIT_STATUS_SUCCESS
            );
            let mut xuid = 0u64;
            let mut state = 0u32;
            assert_eq!(
                XblPresenceRecordGetXuid(dup, &mut xuid),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPresenceRecordGetUserState(dup, &mut state),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(xuid, XBL_DEFAULT_XUID);
            assert_eq!(state, 1);
            let mut recs: *const c_void = ptr::null();
            let mut cnt = 9usize;
            assert_eq!(
                XblPresenceRecordGetDeviceRecords(dup, &mut recs, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(cnt, 0);
            XblPresenceRecordCloseHandle(dup);
            XblPresenceRecordCloseHandle(rec);

            let t1 =
                XblPresenceAddDevicePresenceChangedHandler(ctx, ptr::null_mut(), ptr::null_mut());
            let t2 =
                XblPresenceAddTitlePresenceChangedHandler(ctx, ptr::null_mut(), ptr::null_mut());
            XblPresenceRemoveDevicePresenceChangedHandler(ctx, t1);
            XblPresenceRemoveTitlePresenceChangedHandler(ctx, t2);
            let mut sub: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblPresenceSubscribeToDevicePresenceChange(ctx, 0, &mut sub),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPresenceUnsubscribeFromDevicePresenceChange(ctx, sub),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPresenceSubscribeToTitlePresenceChange(ctx, 0, 1, &mut sub),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPresenceUnsubscribeFromTitlePresenceChange(ctx, sub),
                KRAIT_STATUS_SUCCESS
            );
        });
    }
}

#[test]
fn test_xbl_social_and_social_manager_groups() {
    unsafe {
        with_xbl("soc", |ctx, user| {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XblSocialGetSocialRelationshipsAsync(ctx, XBL_DEFAULT_XUID, 0, 0, 10, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut res: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblSocialGetSocialRelationshipsResult(&mut blk, &mut res),
                KRAIT_STATUS_SUCCESS
            );
            let mut dup: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblSocialRelationshipResultDuplicateHandle(res, &mut dup),
                KRAIT_STATUS_SUCCESS
            );
            let mut cnt = 9usize;
            assert_eq!(
                XblSocialRelationshipResultGetTotalCount(dup, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(cnt, 0);
            XblSocialRelationshipResultCloseHandle(dup);
            XblSocialRelationshipResultCloseHandle(res);

            assert_eq!(
                XblSocialManagerAddLocalUser(user, 0, ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblSocialManagerGetLocalUserCount(), 1);
            let mut local_users = [ptr::null_mut(); 1];
            assert_eq!(
                XblSocialManagerGetLocalUsers(1, local_users.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert!(!local_users[0].is_null());
            let mut grp: *mut c_void = ptr::null_mut();
            let list = [1u64, 2u64, 3u64];
            assert_eq!(
                XblSocialManagerCreateSocialUserGroupFromList(user, list.as_ptr(), 3, &mut grp),
                KRAIT_STATUS_SUCCESS
            );
            let mut out_ptr: *const u64 = ptr::null();
            assert_eq!(
                XblSocialManagerUserGroupGetUsersTrackedByGroup(grp, &mut out_ptr, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(cnt, 3);
            let mut gtype = 0u32;
            assert_eq!(
                XblSocialManagerUserGroupGetType(grp, &mut gtype),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(gtype, 1);
            assert_eq!(
                XblSocialManagerDestroySocialUserGroup(grp),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblSocialManagerRemoveLocalUser(user, 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblSocialManagerGetLocalUserCount(), 0);
            assert_eq!(
                XblSocialManagerDoWork(ptr::null_mut(), &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
        });
    }
}

#[test]
fn test_xbl_privacy_and_string_verify() {
    unsafe {
        with_xbl("priv", |ctx, _user| {
            let mut blk = KraitAsyncBlock::default();
            let mut buf = [0u8; 64];
            let mut sz = 0usize;
            let mut used = 0usize;
            let mut res: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblPrivacyCheckPermissionAsync(ctx, 1, 2, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPrivacyCheckPermissionResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(sz, 40);
            assert_eq!(
                XblPrivacyCheckPermissionResult(
                    &mut blk,
                    64,
                    buf.as_mut_ptr(),
                    &mut res,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(buf[0], 1);

            let mut cnt = 9usize;
            assert_eq!(
                XblPrivacyGetAvoidListAsync(ctx, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPrivacyGetAvoidListResultCount(&mut blk, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPrivacyGetMuteListAsync(ctx, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPrivacyGetMuteListResultCount(&mut blk, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );

            assert_eq!(
                XblStringVerifyStringAsync(ctx, ptr::null(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblStringVerifyStringResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblStringVerifyStringResult(&mut blk, 32, buf.as_mut_ptr(), &mut res, &mut used),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(buf[0], 0);
        });
    }
}

unsafe extern "win64" fn rta_conn_cb(ctx: *mut c_void, state: u32) {
    let seen = &mut *ctx.cast::<Vec<u32>>();
    seen.push(state);
}

unsafe extern "win64" fn rta_resync_cb(ctx: *mut c_void) {
    let count = &mut *ctx.cast::<u32>();
    *count += 1;
}

#[test]
fn test_xbl_real_time_activity() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    unsafe {
        with_xbl("rta", |ctx, _user| {
            let mut states: Vec<u32> = Vec::new();
            let mut resync_hits = 0u32;
            let t1 = XblRealTimeActivityAddConnectionStateChangeHandler(
                ctx,
                rta_conn_cb as *const () as *mut c_void,
                (&mut states as *mut Vec<u32>).cast(),
            );
            let t2 = XblRealTimeActivityAddResyncHandler(
                ctx,
                rta_resync_cb as *const () as *mut c_void,
                (&mut resync_hits as *mut u32).cast(),
            );
            let t3 = XblRealTimeActivityAddSubscriptionErrorHandler(
                ctx,
                ptr::null_mut(),
                ptr::null_mut(),
            );

            // Mock loopback WebSocket upgrade listener.
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let got_upgrade = Arc::new(Mutex::new(false));
            let got_c = Arc::clone(&got_upgrade);
            let srv = thread::spawn(move || {
                if let Ok((mut sock, _)) = listener.accept() {
                    let mut buf = [0u8; 1024];
                    if let Ok(n) = sock.read(&mut buf) {
                        let req = String::from_utf8_lossy(&buf[..n]);
                        if req.to_ascii_lowercase().contains("upgrade: websocket") {
                            *got_c.lock().unwrap() = true;
                        }
                        let key = req
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.trim()
                                    .eq_ignore_ascii_case("sec-websocket-key")
                                    .then(|| v.trim().to_owned())
                            })
                            .unwrap_or_default();
                        let accept = krait_libhttpclient::websocket::compute_ws_accept_key(&key);
                        let resp = format!(
                            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                        );
                        let _ = sock.write_all(resp.as_bytes());
                    }
                }
            });
            std::env::set_var("KRAIT_XBL_RTA_URL", format!("ws://{addr}/connect"));

            assert_eq!(XblRealTimeActivityActivate(ctx), KRAIT_STATUS_SUCCESS);
            let _ = srv.join();
            std::env::remove_var("KRAIT_XBL_RTA_URL");
            assert!(*got_upgrade.lock().unwrap());
            assert_eq!(states, vec![XBL_RTA_STATE_CONNECTED]);

            let topic = CString::new("https://social.xboxlive.com/users/me/presence").unwrap();
            let payload = CString::new("{\"state\":\"Online\"}").unwrap();
            assert_eq!(
                XblRealTimeActivityInjectEvent(ctx, topic.as_ptr(), payload.as_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(resync_hits, 1);

            let mut id = 0u32;
            let mut st = 0u32;
            assert_eq!(
                XblRealTimeActivitySubscriptionGetId(std::ptr::dangling_mut::<c_void>(), &mut id),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblRealTimeActivitySubscriptionGetState(ptr::null_mut(), &mut st),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblRealTimeActivityDeactivate(ctx), KRAIT_STATUS_SUCCESS);
            assert_eq!(
                states,
                vec![XBL_RTA_STATE_CONNECTED, XBL_RTA_STATE_DISCONNECTED]
            );
            assert_eq!(
                XblRealTimeActivityRemoveConnectionStateChangeHandler(ctx, t1),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblRealTimeActivityRemoveResyncHandler(ctx, t2),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblRealTimeActivityRemoveSubscriptionErrorHandler(ctx, t3),
                KRAIT_STATUS_SUCCESS
            );
        });
    }
}

#[test]
fn test_xbl_http_call_with_mock() {
    unsafe {
        with_xbl("http", |ctx, _user| {
            assert_eq!(HCInitialize(ptr::null()), KRAIT_STATUS_SUCCESS);
            HCMockClearMocks();
            let mut mock: *mut c_void = ptr::null_mut();
            assert_eq!(HCMockCallCreate(&mut mock), KRAIT_STATUS_SUCCESS);
            assert_eq!(HCMockResponseSetStatusCode(mock, 200), KRAIT_STATUS_SUCCESS);
            let body = b"{\"ok\":true}";
            assert_eq!(
                HCMockResponseSetResponseBodyBytes(mock, body.as_ptr(), body.len() as u32),
                KRAIT_STATUS_SUCCESS
            );
            let get = CString::new("GET").unwrap();
            let url = CString::new("https://xsapi.example.org/test").unwrap();
            assert_eq!(
                HCMockAddMock(mock, get.as_ptr(), url.as_ptr(), ptr::null(), 0),
                KRAIT_STATUS_SUCCESS
            );

            let mut call: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblHttpCallCreate(ctx, get.as_ptr(), url.as_ptr(), &mut call),
                KRAIT_STATUS_SUCCESS
            );
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XblHttpCallPerformAsync(call, 0, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut code = 0u32;
            assert_eq!(
                XblHttpCallGetStatusCode(call, &mut code),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(code, 200);
            let mut resp: *const c_char = ptr::null();
            assert_eq!(
                XblHttpCallGetResponseString(call, &mut resp),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(CStr::from_ptr(resp).to_str().unwrap(), "{\"ok\":true}");

            XblHttpCallCloseHandle(call);
            HCMockClearMocks();
            HCCleanup();
        });
    }
}

#[test]
fn test_xbl_multiplayer_session_lifecycle() {
    unsafe {
        with_xbl("mp_sess", |_ctx, _user| {
            let scid = CString::new(XBL_DEFAULT_SCID).unwrap();
            let tmpl = CString::new("default").unwrap();
            let name = CString::new("room1").unwrap();
            let sref =
                XblMultiplayerSessionReferenceCreate(scid.as_ptr(), tmpl.as_ptr(), name.as_ptr());
            assert_eq!(XblMultiplayerSessionReferenceIsValid(&sref), 1);

            let mut uri = [0 as c_char; 256];
            assert_eq!(
                XblMultiplayerSessionReferenceToUriPath(&sref, uri.as_mut_ptr(), 256),
                KRAIT_STATUS_SUCCESS
            );
            let mut parsed = XblMultiplayerSessionReference::default();
            assert_eq!(
                XblMultiplayerSessionReferenceParseFromUriPath(uri.as_ptr(), &mut parsed),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                CStr::from_ptr(parsed.session_name.as_ptr())
                    .to_str()
                    .unwrap(),
                "room1"
            );

            let sess = XblMultiplayerSessionCreateHandle(XBL_DEFAULT_XUID, &sref, ptr::null());
            assert!(!sess.is_null());
            let mut dup_sess: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblMultiplayerSessionDuplicateHandle(sess, &mut dup_sess),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblMultiplayerSessionCompare(sess, dup_sess), 0);
            let stored_ref = XblMultiplayerSessionSessionReference(sess);
            assert_eq!(*stored_ref, sref);
            let p1 = XblMultiplayerSessionRawServersJson(sess);
            assert_eq!(
                XblMultiplayerSessionSetRawServersJson(sess, c"{\"a\":1}".as_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            let _ = CStr::from_ptr(p1).to_str().unwrap();
            XblMultiplayerSessionCloseHandle(dup_sess);
            assert_eq!(
                XblMultiplayerSessionJoin(sess, ptr::null(), 1, 0),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblMultiplayerSessionMembersAccepted(sess), 1);
            assert_eq!(
                XblMultiplayerSessionSetSessionChangeSubscription(sess, 0x3),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblMultiplayerSessionSubscribedChangeTypes(sess), 0x3);
            assert_eq!(XblMultiplayerSessionLeave(sess), KRAIT_STATUS_SUCCESS);
            assert_eq!(XblMultiplayerSessionMembersAccepted(sess), 0);
            XblMultiplayerSessionCloseHandle(sess);
        });
    }
}

#[test]
fn test_xbl_multiplayer_manager_lobby_and_game() {
    unsafe {
        with_xbl("mp_mgr", |_ctx, user| {
            let tmpl = CString::new("lobby").unwrap();
            assert_eq!(
                XblMultiplayerManagerInitialize(tmpl.as_ptr(), ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblMultiplayerManagerLobbySessionAddLocalUser(user),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblMultiplayerManagerLobbySessionLocalMembersCount(), 1);
            assert_eq!(
                XblMultiplayerManagerJoinGameFromLobby(ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblMultiplayerManagerGameSessionActive(), 1);
            assert_eq!(XblMultiplayerManagerLeaveGame(), KRAIT_STATUS_SUCCESS);
            assert_eq!(XblMultiplayerManagerGameSessionActive(), 0);
            assert_eq!(
                XblMultiplayerManagerLobbySessionRemoveLocalUser(user),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblMultiplayerManagerLobbySessionLocalMembersCount(), 0);
            XblMultiplayerManagerSetAutoFillMembersDuringMatchmaking(1);
            assert_eq!(XblMultiplayerManagerAutoFillMembersDuringMatchmaking(), 1);
            let mut cnt = 9usize;
            assert_eq!(
                XblMultiplayerManagerDoWork(ptr::null_mut(), &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
        });
    }
}

#[test]
fn test_xbl_multiplayer_activity_and_matchmaking() {
    unsafe {
        with_xbl("mp_act_mm", |ctx, _user| {
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XblMultiplayerActivitySetActivityAsync(ctx, ptr::null(), 1, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblMultiplayerActivityDeleteActivityAsync(ctx, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblMultiplayerActivityFlushRecentPlayersAsync(ctx, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblMultiplayerActivityUpdateRecentPlayers(ctx, ptr::null(), 0),
                KRAIT_STATUS_SUCCESS
            );

            let sref = XblMultiplayerSessionReference::default();
            assert_eq!(
                XblMatchmakingCreateMatchTicketAsync(
                    ctx,
                    sref,
                    ptr::null(),
                    60,
                    0,
                    ptr::null(),
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut ticket = [0 as c_char; 64];
            assert_eq!(
                XblMatchmakingCreateMatchTicketResult(&mut blk, ticket.as_mut_ptr()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                CStr::from_ptr(ticket.as_ptr()).to_str().unwrap(),
                "krait-ticket-0001"
            );
            assert_eq!(
                XblMatchmakingDeleteMatchTicketAsync(
                    ctx,
                    ptr::null(),
                    ptr::null(),
                    ticket.as_ptr(),
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );

            let mut sz = 0usize;
            assert_eq!(
                XblMatchmakingGetHopperStatisticsAsync(ctx, ptr::null(), ptr::null(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblMatchmakingGetHopperStatisticsResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(sz, 32);
            assert_eq!(
                XblMatchmakingGetMatchTicketDetailsAsync(
                    ctx,
                    ptr::null(),
                    ptr::null(),
                    ticket.as_ptr(),
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblMatchmakingGetMatchTicketDetailsResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(sz, 512);
        });
    }
}

#[test]
fn test_xbl_events_routed_handlers_and_error_paths() {
    unsafe {
        with_xbl("evt_err", |ctx, _user| {
            let ev = CString::new("LevelComplete").unwrap();
            assert_eq!(
                XblEventsWriteInGameEvent(ctx, ev.as_ptr(), ptr::null(), ptr::null()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblEventsWriteInGameEvent(ptr::null_mut(), ev.as_ptr(), ptr::null(), ptr::null()),
                KRAIT_STATUS_INVALID_PARAMETER
            );

            let tok =
                XblAddServiceCallRoutedHandler(std::ptr::dangling_mut::<c_void>(), ptr::null_mut());
            assert!(tok > 0);
            XblRemoveServiceCallRoutedHandler(tok);
            assert_eq!(
                XblAddServiceCallRoutedHandler(ptr::null_mut(), ptr::null_mut()),
                0
            );
        });
    }
}

#[test]
fn test_xbl_achievements_gamerscore_rules_and_online_push() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    unsafe {
        with_xbl("ach_cloud", |ctx, _user| {
            let ach_dir =
                std::path::PathBuf::from(std::env::var("KRAIT_ACHIEVEMENTS_DIR").unwrap());
            let mut store = krait_cloud::AchievementStore::load_or_create(
                &ach_dir,
                "12345678",
                XBL_DEFAULT_SCID,
                "SampleTitle",
            )
            .unwrap();
            store.add_rule(krait_cloud::AchievementRule {
                event_name: "BossDefeated".to_owned(),
                achievement_id: "ach_boss".to_owned(),
                target_count: 1,
                progress_per_event: None,
                name: "Boss Hunter".to_owned(),
                description: "Defeat a boss".to_owned(),
                gamerscore: 100,
            });
            store.save().unwrap();

            let ev = CString::new("BossDefeated").unwrap();
            assert_eq!(
                XblEventsWriteInGameEvent(ctx, ev.as_ptr(), ptr::null(), ptr::null()),
                KRAIT_STATUS_SUCCESS
            );

            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XblProfileGetUserProfileAsync(ctx, XBL_DEFAULT_XUID, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut p = XblUserProfile::default();
            assert_eq!(
                XblProfileGetUserProfileResult(&mut blk, &mut p),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                CStr::from_ptr(p.gamerscore.as_ptr()).to_str().unwrap(),
                "100"
            );

            // Mock Achievements v2 endpoint for online progress push.
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let got_update = Arc::new(Mutex::new(false));
            let got_c = Arc::clone(&got_update);
            let handle = std::thread::spawn(move || {
                if let Ok((mut sock, _)) = listener.accept() {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 4096];
                    let header_end = loop {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break pos;
                        }
                        match sock.read(&mut tmp) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&tmp[..n]),
                        }
                    };
                    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
                    let content_len = head
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.trim()
                                .eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    let mut body = buf[header_end + 4..].to_vec();
                    while body.len() < content_len {
                        match sock.read(&mut tmp) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => body.extend_from_slice(&tmp[..n]),
                        }
                    }
                    let body_str = String::from_utf8_lossy(&body);
                    if head.contains("/update/") && body_str.contains("ach_online") {
                        *got_c.lock().unwrap() = true;
                    }
                    let _ = sock.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    let _ = sock.flush();
                }
            });

            std::env::set_var("KRAIT_OFFLINE", "0");
            std::env::set_var("KRAIT_XODUS_TOKEN", "XBL3.0 x=u;t");
            std::env::set_var("KRAIT_XBL_ACHIEVEMENTS_URL", format!("http://{addr}"));
            let online_id = CString::new("ach_online").unwrap();
            assert_eq!(
                XblAchievementsUpdateAchievementAsync(
                    ctx,
                    XBL_DEFAULT_XUID,
                    online_id.as_ptr(),
                    100,
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            let _ = handle.join();
            assert!(*got_update.lock().unwrap());

            let reloaded = krait_cloud::AchievementStore::load_or_create(
                &ach_dir,
                "12345678",
                XBL_DEFAULT_SCID,
                "SampleTitle",
            )
            .unwrap();
            assert!(!reloaded.data.achievements["ach_online"].pending_cloud_sync);
        });
    }
}

#[test]
fn test_xbl_social_and_presence_online_hydration() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    unsafe {
        with_xbl("soc_pres_online", |ctx, _user| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let handle = std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut sock) = stream else {
                        break;
                    };
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 2048];
                    let header_end = loop {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break pos;
                        }
                        match sock.read(&mut tmp) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&tmp[..n]),
                        }
                    };
                    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
                    let req_line = head.lines().next().unwrap_or("");
                    if req_line.starts_with("STOP ") {
                        let _ = sock.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                        break;
                    }
                    let body = if req_line.contains("/users/xuid(10002)?level=all") {
                        r#"{"xuid":"10002","state":"Away"}"#
                    } else if req_line.contains("/users/xuid(10003)?level=all") {
                        r#"{"xuid":"10003","state":"Offline"}"#
                    } else if req_line.starts_with("POST /users/batch ") {
                        r#"[{"xuid":"10002","state":"Away"},{"xuid":"10003","state":"Offline"}]"#
                    } else if req_line.contains("/people/social/decoration/presenceDetail") {
                        r#"{"people":[{"xuid":"10002","gamertag":"FavFriend","isFavorite":true,"isFollowingCaller":true},{"xuid":"10003","gamertag":"OtherFriend","isFavorite":false,"isFollowingCaller":false},{"xuid":"10004","gamertag":"ThirdFriend","isFavorite":true,"isFollowingCaller":false}]}"#
                    } else {
                        r#"{}"#
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes());
                    let _ = sock.flush();
                }
            });

            let base = format!("http://{addr}");
            std::env::set_var("KRAIT_OFFLINE", "0");
            std::env::set_var("KRAIT_XODUS_TOKEN", "XBL3.0 x=test;tok");
            std::env::set_var("KRAIT_XUID", "10001");
            std::env::set_var("KRAIT_XBL_PEOPLEHUB_URL", &base);
            std::env::set_var("KRAIT_XBL_PRESENCE_URL", &base);

            let mut blk = KraitAsyncBlock::default();
            // Single presence lookup: Away -> 2, Offline -> 3.
            assert_eq!(
                XblPresenceGetPresenceAsync(ctx, 10002, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut rec: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblPresenceGetPresenceResult(&mut blk, &mut rec),
                KRAIT_STATUS_SUCCESS
            );
            let mut state = 0u32;
            let mut xuid = 0u64;
            assert_eq!(
                XblPresenceRecordGetXuid(rec, &mut xuid),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPresenceRecordGetUserState(rec, &mut state),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(xuid, 10002);
            assert_eq!(state, 2);
            XblPresenceRecordCloseHandle(rec);

            assert_eq!(
                XblPresenceGetPresenceAsync(ctx, 10003, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            rec = ptr::null_mut();
            assert_eq!(
                XblPresenceGetPresenceResult(&mut blk, &mut rec),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPresenceRecordGetUserState(rec, &mut state),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(state, 3);
            XblPresenceRecordCloseHandle(rec);

            // Batch presence lookup.
            let batch_xuids = [10002u64, 10003u64];
            assert_eq!(
                XblPresenceGetPresenceForMultipleUsersAsync(
                    ctx,
                    batch_xuids.as_ptr(),
                    batch_xuids.len(),
                    ptr::null(),
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut cnt = 0usize;
            assert_eq!(
                XblPresenceGetPresenceForMultipleUsersResultCount(&mut blk, &mut cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(cnt, 2);
            let mut recs = [ptr::null_mut(); 2];
            assert_eq!(
                XblPresenceGetPresenceForMultipleUsersResult(&mut blk, recs.as_mut_ptr(), 2),
                KRAIT_STATUS_SUCCESS
            );
            let mut rx = 0u64;
            let mut rs = 0u32;
            assert_eq!(
                XblPresenceRecordGetXuid(recs[0], &mut rx),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPresenceRecordGetUserState(recs[0], &mut rs),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!((rx, rs), (10002, 2));
            assert_eq!(
                XblPresenceRecordGetXuid(recs[1], &mut rx),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblPresenceRecordGetUserState(recs[1], &mut rs),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!((rx, rs), (10003, 3));
            XblPresenceRecordCloseHandle(recs[0]);
            XblPresenceRecordCloseHandle(recs[1]);

            // Social relationships with pagination and favorite filter.
            assert_eq!(
                XblSocialGetSocialRelationshipsAsync(ctx, 10001, 1, 0, 1, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            let mut rel_res: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblSocialGetSocialRelationshipsResult(&mut blk, &mut rel_res),
                KRAIT_STATUS_SUCCESS
            );
            let mut total = 0usize;
            let mut has_next = 0u8;
            let mut rel_ptr: *const c_void = ptr::null();
            let mut page_cnt = 0usize;
            assert_eq!(
                XblSocialRelationshipResultGetTotalCount(rel_res, &mut total),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblSocialRelationshipResultHasNext(rel_res, &mut has_next),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblSocialRelationshipResultGetRelationships(rel_res, &mut rel_ptr, &mut page_cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(total, 2);
            assert_eq!(has_next, 1);
            assert_eq!(page_cnt, 1);
            let first = &*rel_ptr.cast::<XblSocialRelationship>();
            assert_eq!(first.xbox_user_id, 10002);
            assert!(first.is_favorite);
            assert!(first.is_following_caller);
            XblSocialRelationshipResultCloseHandle(rel_res);

            std::env::remove_var("KRAIT_OFFLINE");
            std::env::remove_var("KRAIT_XODUS_TOKEN");
            std::env::remove_var("KRAIT_XUID");
            std::env::remove_var("KRAIT_XBL_PEOPLEHUB_URL");
            std::env::remove_var("KRAIT_XBL_PRESENCE_URL");

            let _ = krait_cloud::send(&krait_cloud::HttpRequest::new("STOP", base));
            let _ = handle.join();
        });
    }
}

#[test]
fn test_xsapi_abi_alignment_6arg_and_error_guards() {
    assert_eq!(core::mem::size_of::<XblUserProfile>(), 768);
    assert_eq!(core::mem::size_of::<XblTitleStorageBlobMetadata>(), 584);
    unsafe {
        with_xbl("hardening_d", |ctx, user| {
            // 1. Unaligned single-user statistic result populates actual stored value.
            let sname = CString::new("Score").unwrap();
            let sval = CString::new("9001").unwrap();
            let stat = XblTitleManagedStatistic {
                statistic_name: sname.as_ptr(),
                statistic_type: XBL_TITLE_MANAGED_STAT_TYPE_STRING,
                _pad: 0,
                number_value: 0.0,
                string_value: sval.as_ptr(),
            };
            let mut blk = KraitAsyncBlock::default();
            assert_eq!(
                XblTitleManagedStatsWriteAsync(ctx, 1, &stat, 1, &mut blk),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblUserStatisticsGetSingleUserStatisticAsync(
                    ctx,
                    12345,
                    ptr::null(),
                    sname.as_ptr(),
                    &mut blk
                ),
                KRAIT_STATUS_SUCCESS
            );
            let mut sz = 0usize;
            assert_eq!(
                XblUserStatisticsGetSingleUserStatisticResultSize(&mut blk, &mut sz),
                KRAIT_STATUS_SUCCESS
            );
            let mut raw = vec![0u8; sz + 1];
            let mut out_ptr: *mut c_void = ptr::null_mut();
            let mut used = 0usize;
            assert_eq!(
                XblUserStatisticsGetSingleUserStatisticResult(
                    &mut blk,
                    sz,
                    raw.as_mut_ptr().add(1),
                    &mut out_ptr,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            let res = &*out_ptr.cast::<XblUserStatisticsResult>();
            assert_eq!((res as *const XblUserStatisticsResult as usize) % 8, 0);
            assert_eq!(res.xbox_user_id, 12345);
            assert_eq!(res.service_config_statistics_count, 1);
            let sc = &*res.service_config_statistics;
            assert_eq!(sc.statistics_count, 1);
            let st = &*sc.statistics;
            assert_eq!(CStr::from_ptr(st.statistic_name).to_str().unwrap(), "Score");
            assert_eq!(CStr::from_ptr(st.value).to_str().unwrap(), "9001");

            // 2. 6-arg GetActivitiesWithProperties returns null/0/16 and rejects undersized buf.
            let mut act_ptr: *mut c_void = std::ptr::dangling_mut::<c_void>();
            let mut act_cnt = 99usize;
            let mut act_used = 0usize;
            let mut act_buf = [0u8; 16];
            assert_ne!(
                XblMultiplayerGetActivitiesWithPropertiesForSocialGroupResult(
                    &mut blk,
                    4,
                    act_buf.as_mut_ptr(),
                    &mut act_ptr,
                    &mut act_cnt,
                    &mut act_used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblMultiplayerGetActivitiesWithPropertiesForSocialGroupResult(
                    &mut blk,
                    act_buf.len(),
                    act_buf.as_mut_ptr(),
                    &mut act_ptr,
                    &mut act_cnt,
                    &mut act_used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert!(act_ptr.is_null());
            assert_eq!(act_cnt, 0);
            assert_eq!(act_used, 16);

            // 3. *Result functions reject null/undersized buffers instead of returning S_OK.
            let mut out_res: *mut c_void = ptr::null_mut();
            assert_ne!(
                XblStringVerifyStringResult(&mut blk, 0, ptr::null_mut(), &mut out_res, &mut used),
                KRAIT_STATUS_SUCCESS
            );
            assert_ne!(
                XblMatchmakingGetHopperStatisticsResult(
                    &mut blk,
                    4,
                    act_buf.as_mut_ptr(),
                    &mut out_res,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_ne!(
                XblMultiplayerActivityGetActivityResult(
                    &mut blk,
                    4,
                    act_buf.as_mut_ptr(),
                    &mut out_res,
                    &mut act_cnt,
                    &mut used
                ),
                KRAIT_STATUS_SUCCESS
            );

            // 4. CreateMatchTicket zeroes estimatedWaitTime (bytes 40..48).
            let mut ticket = [0xAAu8; 48];
            assert_eq!(
                XblMatchmakingCreateMatchTicketResult(&mut blk, ticket.as_mut_ptr().cast()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(&ticket[40..48], &[0u8; 8]);

            // 5. MultiplayerManager members match count.
            assert_eq!(
                XblMultiplayerManagerLobbySessionAddLocalUser(user),
                KRAIT_STATUS_SUCCESS
            );
            let mut mem = [XblMultiplayerManagerMember {
                member_id: 0,
                _pad0: 0,
                team_id: ptr::null(),
                initial_team: ptr::null(),
                xbox_user_id: 0,
                debug_gamertag: ptr::null(),
                is_local: 0,
                is_in_lobby: 0,
                is_in_game: 0,
                _pad1: 0,
                status: 0,
                connection_address: ptr::null(),
                properties_json: ptr::null(),
                device_token: ptr::null(),
            }; 1];
            assert_eq!(
                XblMultiplayerManagerLobbySessionLocalMembers(1, mem.as_mut_ptr().cast()),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(mem[0].is_local, 1);
            assert_eq!(mem[0].is_in_lobby, 1);
            assert_eq!(
                XblMultiplayerManagerLobbySessionRemoveLocalUser(user),
                KRAIT_STATUS_SUCCESS
            );

            // 6. Oversized usize::MAX counts rejected cleanly.
            assert_eq!(
                XblProfileGetUserProfilesAsync(
                    ctx,
                    std::ptr::dangling::<u64>(),
                    usize::MAX,
                    &mut blk
                ),
                KRAIT_STATUS_INVALID_PARAMETER
            );
            assert_eq!(
                XblTitleManagedStatsWriteAsync(ctx, 1, &stat, usize::MAX, &mut blk),
                KRAIT_STATUS_INVALID_PARAMETER
            );
        });
    }
}

#[test]
fn achievements_manager_lifecycle_events_and_notifications() {
    unsafe {
        with_xbl("ach_mgr", |ctx, user| {
            assert_eq!(
                XblAchievementsManagerAddLocalUser(user, ptr::null_mut()),
                KRAIT_STATUS_SUCCESS
            );
            let mut xuid = 0u64;
            assert_eq!(
                krait_xgameruntime::XUserGetId(user, &mut xuid),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblAchievementsManagerIsUserInitialized(xuid), 1);

            let mut evs: *const XblAchievementsManagerEvent = ptr::null();
            let mut ev_cnt = 0usize;
            assert_eq!(
                XblAchievementsManagerDoWork(&mut evs, &mut ev_cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(ev_cnt, 1);
            assert_eq!(
                (*evs).event_type,
                KRAIT_XBL_ACH_MGR_EVENT_LOCAL_USER_INITIAL_STATE_SYNCED
            );

            let aid = CString::new("mgr_ach_1").unwrap();
            assert_eq!(
                XblAchievementsManagerUpdateAchievement(xuid, aid.as_ptr(), 50),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblAchievementsManagerUpdateAchievement(xuid, aid.as_ptr(), 100),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblAchievementsManagerDoWork(&mut evs, &mut ev_cnt),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(ev_cnt, 2);
            assert_eq!(
                (*evs.add(0)).event_type,
                KRAIT_XBL_ACH_MGR_EVENT_ACHIEVEMENT_PROGRESS_UPDATED
            );
            assert_eq!(
                (*evs.add(1)).event_type,
                KRAIT_XBL_ACH_MGR_EVENT_ACHIEVEMENT_UNLOCKED
            );

            let mut res: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblAchievementsManagerGetAchievementsByState(xuid, 0, 0, 1, &mut res),
                KRAIT_STATUS_SUCCESS
            );
            let mut dup: *mut c_void = ptr::null_mut();
            assert_eq!(
                XblAchievementsManagerResultDuplicateHandle(res, &mut dup),
                KRAIT_STATUS_SUCCESS
            );
            let mut recs: *const XblAchievementRecord = ptr::null();
            let mut rcnt = 0usize;
            assert_eq!(
                XblAchievementsManagerResultGetAchievements(dup, &mut recs, &mut rcnt),
                KRAIT_STATUS_SUCCESS
            );
            assert!(rcnt >= 1);
            XblAchievementsManagerResultCloseHandle(dup);
            XblAchievementsManagerResultCloseHandle(res);

            let mut nblk = KraitAsyncBlock::default();
            assert_eq!(
                XblNotificationSubscribeToNotificationsAsync(
                    ctx,
                    ptr::null(),
                    ptr::null(),
                    &mut nblk
                ),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(
                XblNotificationUnsubscribeFromNotificationsAsync(ctx, &mut nblk),
                KRAIT_STATUS_SUCCESS
            );

            assert_eq!(
                XblAchievementsManagerRemoveLocalUser(user),
                KRAIT_STATUS_SUCCESS
            );
            assert_eq!(XblAchievementsManagerIsUserInitialized(xuid), 0);
        });
    }
}
