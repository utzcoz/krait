// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    complete_ok, cstr_to_string, load_achievement_store, xsapi_online_auth, xsapi_state,
    xsapi_title_id, XblContextHandle, XBL_DEFAULT_XUID,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::sync::Arc;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblAchievementRecord {
    pub id: *const c_char,
    pub progress_percent: u32,
    pub unlocked: u32,
}

struct AchievementEntry {
    id: CString,
    progress_percent: u32,
    unlocked: bool,
}

struct AchievementsResultInner {
    entries: Vec<AchievementEntry>,
}

struct AchievementsResultObj {
    inner: Arc<AchievementsResultInner>,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblUserProfile {
    pub xbox_user_id: u64,
    pub gamerscore: [c_char; 16],
    pub gamertag: [c_char; 64],
}

impl Default for XblUserProfile {
    fn default() -> Self {
        Self {
            xbox_user_id: XBL_DEFAULT_XUID,
            gamerscore: [0; 16],
            gamertag: [0; 64],
        }
    }
}

fn build_profile(xuid: u64) -> XblUserProfile {
    let resolved_xuid = if xuid != 0 {
        xuid
    } else {
        std::env::var("KRAIT_XUID")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|&v| v != 0)
            .unwrap_or(XBL_DEFAULT_XUID)
    };
    let mut p = XblUserProfile {
        xbox_user_id: resolved_xuid,
        ..Default::default()
    };
    let scid = xsapi_state().lock().unwrap().scid.clone();
    let earned_gs = load_achievement_store(&scid)
        .map(|s| s.summary().earned_gamerscore)
        .unwrap_or(0);
    let gs_str = format!("{earned_gs}\0");
    for (dst, b) in p.gamerscore.iter_mut().zip(gs_str.bytes()) {
        *dst = b as c_char;
    }
    let gt_owned = std::env::var("KRAIT_GAMERTAG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "KraitPlayer".to_owned());
    let mut gt_bytes = gt_owned.into_bytes();
    gt_bytes.truncate(63);
    gt_bytes.push(0);
    for (dst, b) in p.gamertag.iter_mut().zip(gt_bytes) {
        *dst = b as c_char;
    }
    p
}

fn snapshot_achievements(filter_id: Option<&str>) -> *mut c_void {
    let st = xsapi_state().lock().unwrap();
    let mut entries = Vec::new();
    for (k, (pct, state)) in &st.achievements {
        if filter_id.is_none_or(|fid| fid == k) {
            entries.push(AchievementEntry {
                id: CString::new(k.as_str()).unwrap_or_else(|_| CString::new("").unwrap()),
                progress_percent: *pct,
                unlocked: state == "Achieved" || *pct >= 100,
            });
        }
    }
    Box::into_raw(Box::new(AchievementsResultObj {
        inner: Arc::new(AchievementsResultInner { entries }),
    }))
    .cast()
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsGetAchievementAsync(
    context: XblContextHandle,
    _xuid: u64,
    _scid: *const c_char,
    achievement_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let fid = if achievement_id.is_null() {
        None
    } else {
        Some(cstr_to_string(achievement_id))
    };
    let handle = snapshot_achievements(fid.as_deref());
    (*async_blk).result_ptr = handle;
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsGetAchievementResult(
    async_blk: *mut KraitAsyncBlock,
    out_result: *mut *mut c_void,
) -> i32 {
    if async_blk.is_null() || out_result.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_result = if (*async_blk).result_ptr.is_null() {
        snapshot_achievements(None)
    } else {
        let p = (*async_blk).result_ptr;
        (*async_blk).result_ptr = ptr::null_mut();
        p
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsGetAchievementsForTitleIdAsync(
    context: XblContextHandle,
    _xuid: u64,
    _title_id: u32,
    _ach_type: u32,
    _unlocked_only: u8,
    _order_by: u32,
    _skip_items: u32,
    _max_items: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).result_ptr = snapshot_achievements(None);
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsGetAchievementsForTitleIdResult(
    async_blk: *mut KraitAsyncBlock,
    out_result: *mut *mut c_void,
) -> i32 {
    XblAchievementsGetAchievementResult(async_blk, out_result)
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsResultCloseHandle(result: *mut c_void) {
    if !result.is_null() {
        drop(Box::from_raw(result.cast::<AchievementsResultObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsResultDuplicateHandle(
    result: *mut c_void,
    out_dup: *mut *mut c_void,
) -> i32 {
    if result.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src = &*result.cast::<AchievementsResultObj>();
    *out_dup = Box::into_raw(Box::new(AchievementsResultObj {
        inner: Arc::clone(&src.inner),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsResultGetAchievements(
    result: *mut c_void,
    out_achievements: *mut *const XblAchievementRecord,
    out_count: *mut usize,
) -> i32 {
    if result.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let res = &*result.cast::<AchievementsResultObj>();
    *out_count = res.inner.entries.len();
    if !out_achievements.is_null() {
        if res.inner.entries.is_empty() {
            *out_achievements = ptr::null();
        } else {
            let recs: Vec<XblAchievementRecord> = res
                .inner
                .entries
                .iter()
                .map(|e| XblAchievementRecord {
                    id: e.id.as_ptr(),
                    progress_percent: e.progress_percent,
                    unlocked: u32::from(e.unlocked),
                })
                .collect();
            let leaked = Box::leak(recs.into_boxed_slice());
            *out_achievements = leaked.as_ptr();
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsResultHasNext(
    result: *mut c_void,
    out_has_next: *mut u8,
) -> i32 {
    if result.is_null() || out_has_next.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_has_next = 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsResultGetNextAsync(
    result: *mut c_void,
    _max_items: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if result.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).result_ptr = snapshot_achievements(Some("__none__"));
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsResultGetNextResult(
    async_blk: *mut KraitAsyncBlock,
    out_result: *mut *mut c_void,
) -> i32 {
    XblAchievementsGetAchievementResult(async_blk, out_result)
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsUpdateAchievementAsync(
    context: XblContextHandle,
    _xuid: u64,
    achievement_id: *const c_char,
    percent_complete: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || achievement_id.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let id = cstr_to_string(achievement_id);
    let pct = percent_complete.min(100);
    let scid = xsapi_state().lock().unwrap().scid.clone();
    let tid = xsapi_title_id();

    let (final_pct, final_state, notify_rec, title_name) = if let Ok(mut store) =
        load_achievement_store(&scid)
    {
        let outcome = store.update_progress(&id, pct);
        if outcome.progress_changed {
            if let Some(auth) = xsapi_online_auth(&scid, &tid) {
                let client = krait_cloud::XboxAchievementsClient::new(auth, None);
                if client
                    .push_achievement_progress(&tid, &scid, &id, outcome.record.progress_percent)
                    .is_ok()
                {
                    if let Some(entry) = store.data.achievements.get_mut(&id) {
                        entry.pending_cloud_sync = false;
                        entry.synced_at_epoch = Some(krait_cloud::unix_now_secs());
                    }
                }
            }
            let _ = store.save();
        }
        let st_str = match outcome.record.state {
            krait_cloud::AchievementState::Achieved => "Achieved",
            krait_cloud::AchievementState::InProgress => "InProgress",
            krait_cloud::AchievementState::NotStarted => "NotStarted",
        };
        let nrec = if outcome.newly_unlocked {
            Some(outcome.record.clone())
        } else {
            None
        };
        (
            outcome.record.progress_percent,
            st_str.to_owned(),
            nrec,
            store.data.title_name.clone(),
        )
    } else {
        let st_str = if pct >= 100 { "Achieved" } else { "InProgress" };
        (pct, st_str.to_owned(), None, String::new())
    };

    {
        let mut st = xsapi_state().lock().unwrap();
        let entry = st
            .achievements
            .entry(id)
            .or_insert_with(|| (0, "NotStarted".to_owned()));
        if final_pct >= entry.0 {
            entry.0 = final_pct;
            entry.1 = final_state;
        }
    }
    if let Some(rec) = notify_rec {
        let cfg = krait_cloud::NotificationConfig::from_env();
        let _ = krait_cloud::notify_achievement_unlocked(&cfg, &title_name, &rec);
    }
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsUpdateAchievementForTitleIdAsync(
    context: XblContextHandle,
    xuid: u64,
    _title_id: u32,
    _scid: *const c_char,
    achievement_id: *const c_char,
    percent_complete: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XblAchievementsUpdateAchievementAsync(
        context,
        xuid,
        achievement_id,
        percent_complete,
        async_blk,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XblProfileGetUserProfileAsync(
    context: XblContextHandle,
    xuid: u64,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let p = Box::into_raw(Box::new(build_profile(xuid)));
    (*async_blk).result_ptr = p.cast();
    complete_ok(async_blk, std::mem::size_of::<XblUserProfile>())
}

#[no_mangle]
pub unsafe extern "win64" fn XblProfileGetUserProfileResult(
    async_blk: *mut KraitAsyncBlock,
    out_profile: *mut XblUserProfile,
) -> i32 {
    if async_blk.is_null() || out_profile.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !(*async_blk).result_ptr.is_null() {
        let p = Box::from_raw((*async_blk).result_ptr.cast::<XblUserProfile>());
        (*async_blk).result_ptr = ptr::null_mut();
        *out_profile = *p;
    } else {
        *out_profile = build_profile(XBL_DEFAULT_XUID);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblProfileGetUserProfilesAsync(
    context: XblContextHandle,
    xuids: *const u64,
    xuids_count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let list: Vec<XblUserProfile> = if !xuids.is_null() && xuids_count > 0 {
        std::slice::from_raw_parts(xuids, xuids_count)
            .iter()
            .map(|&id| build_profile(id))
            .collect()
    } else {
        Vec::new()
    };
    let size = list.len() * std::mem::size_of::<XblUserProfile>();
    (*async_blk).result_ptr = Box::into_raw(Box::new(list)).cast();
    complete_ok(async_blk, size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblProfileGetUserProfilesResultCount(
    async_blk: *mut KraitAsyncBlock,
    out_count: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = if (*async_blk).result_ptr.is_null() {
        0
    } else {
        (&*(*async_blk).result_ptr.cast::<Vec<XblUserProfile>>()).len()
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblProfileGetUserProfilesResult(
    async_blk: *mut KraitAsyncBlock,
    profile_count: usize,
    out_profiles: *mut XblUserProfile,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !(*async_blk).result_ptr.is_null() {
        let list = Box::from_raw((*async_blk).result_ptr.cast::<Vec<XblUserProfile>>());
        (*async_blk).result_ptr = ptr::null_mut();
        if !out_profiles.is_null() && profile_count > 0 {
            let n = list.len().min(profile_count);
            ptr::copy_nonoverlapping(list.as_ptr(), out_profiles, n);
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblProfileGetUserProfilesForSocialGroupAsync(
    context: XblContextHandle,
    _social_group: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let list = vec![build_profile(XBL_DEFAULT_XUID)];
    (*async_blk).result_ptr = Box::into_raw(Box::new(list)).cast();
    complete_ok(async_blk, std::mem::size_of::<XblUserProfile>())
}

#[no_mangle]
pub unsafe extern "win64" fn XblProfileGetUserProfilesForSocialGroupResultCount(
    async_blk: *mut KraitAsyncBlock,
    out_count: *mut usize,
) -> i32 {
    XblProfileGetUserProfilesResultCount(async_blk, out_count)
}

#[no_mangle]
pub unsafe extern "win64" fn XblProfileGetUserProfilesForSocialGroupResult(
    async_blk: *mut KraitAsyncBlock,
    profile_count: usize,
    out_profiles: *mut XblUserProfile,
) -> i32 {
    XblProfileGetUserProfilesResult(async_blk, profile_count, out_profiles)
}
