// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    achievement_io_lock, complete_ok, cstr_to_string, load_achievement_store, xsapi_online_auth,
    xsapi_state, xsapi_title_id, XblContextHandle, XBL_DEFAULT_XUID,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NO_MEMORY, KRAIT_STATUS_SUCCESS};
use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::sync::Arc;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblAchievementRequirement {
    pub id: *const c_char,
    pub target_progress_value: *const c_char,
    pub current_progress_value: *const c_char,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblAchievementProgression {
    pub requirements: *const XblAchievementRequirement,
    pub requirements_count: usize,
    pub time_unlocked: i64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblAchievementTimeWindow {
    pub start_date: i64,
    pub end_date: i64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblAchievementRecord {
    pub id: *const c_char,
    pub service_configuration_id: *const c_char,
    pub name: *const c_char,
    pub title_associations: *const c_void,
    pub title_associations_count: usize,
    pub progress_state: u32,
    pub _pad0: u32,
    pub progression: XblAchievementProgression,
    pub media_assets: *const c_void,
    pub media_assets_count: usize,
    pub platforms_available_on: *const *const c_char,
    pub platforms_available_on_count: usize,
    pub is_secret: bool,
    pub _pad1: [u8; 7],
    pub unlocked_description: *const c_char,
    pub locked_description: *const c_char,
    pub product_id: *const c_char,
    pub achievement_type: u32,
    pub participation_type: u32,
    pub available: XblAchievementTimeWindow,
    pub rewards: *const c_void,
    pub rewards_count: usize,
    pub estimated_unlock_time: u64,
    pub deep_link: *const c_char,
    pub is_revoked: bool,
    pub _pad2: [u8; 7],
}

unsafe impl Send for XblAchievementRecord {}
unsafe impl Sync for XblAchievementRecord {}

struct AchievementsResultInner {
    ids: Vec<CString>,
    scid: CString,
    records: Vec<XblAchievementRecord>,
}

struct AchievementsResultObj {
    inner: Arc<AchievementsResultInner>,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblUserProfile {
    pub xbox_user_id: u64,
    pub app_display_name: [c_char; 32],
    pub app_display_picture_resize_uri: [c_char; 225],
    pub game_display_name: [c_char; 32],
    pub game_display_picture_resize_uri: [c_char; 225],
    pub gamerscore: [c_char; 16],
    pub gamertag: [c_char; 16],
    pub modern_gamertag: [c_char; 97],
    pub modern_gamertag_suffix: [c_char; 15],
    pub unique_modern_gamertag: [c_char; 101],
}

const _: () = assert!(core::mem::size_of::<XblAchievementRecord>() >= 176);
const _: () = assert!(core::mem::size_of::<XblUserProfile>() == 768);

impl Default for XblUserProfile {
    fn default() -> Self {
        Self {
            xbox_user_id: XBL_DEFAULT_XUID,
            app_display_name: [0; 32],
            app_display_picture_resize_uri: [0; 225],
            game_display_name: [0; 32],
            game_display_picture_resize_uri: [0; 225],
            gamerscore: [0; 16],
            gamertag: [0; 16],
            modern_gamertag: [0; 97],
            modern_gamertag_suffix: [0; 15],
            unique_modern_gamertag: [0; 101],
        }
    }
}

fn copy_str_to_fixed<const N: usize>(dst: &mut [c_char; N], s: &str) {
    let bytes = s.as_bytes();
    let take = bytes.len().min(N.saturating_sub(1));
    for (slot, &b) in dst.iter_mut().take(take).zip(bytes) {
        *slot = b as c_char;
    }
    if N > 0 {
        dst[take] = 0;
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
    let scid = xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scid
        .clone();
    let earned_gs = load_achievement_store(&scid)
        .map(|s| s.summary().earned_gamerscore)
        .unwrap_or(0);
    copy_str_to_fixed(&mut p.gamerscore, &earned_gs.to_string());
    let gt_owned = std::env::var("KRAIT_GAMERTAG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "KraitPlayer".to_owned());
    copy_str_to_fixed(&mut p.app_display_name, &gt_owned);
    copy_str_to_fixed(&mut p.game_display_name, &gt_owned);
    copy_str_to_fixed(&mut p.gamertag, &gt_owned);
    copy_str_to_fixed(&mut p.modern_gamertag, &gt_owned);
    copy_str_to_fixed(&mut p.unique_modern_gamertag, &gt_owned);
    p
}

fn snapshot_achievements(filter_id: Option<&str>) -> *mut c_void {
    let (scid_str, items): (String, Vec<(String, u32, bool)>) = {
        let st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        let list = st
            .achievements
            .iter()
            .filter(|(k, _)| filter_id.is_none_or(|fid| fid == k.as_str()))
            .map(|(k, (pct, state))| (k.clone(), *pct, state == "Achieved" || *pct >= 100))
            .collect();
        (st.scid.clone(), list)
    };
    let scid = CString::new(scid_str).unwrap_or_default();
    let mut ids = Vec::with_capacity(items.len());
    for (k, _, _) in &items {
        ids.push(CString::new(k.as_str()).unwrap_or_default());
    }
    let scid_ptr = scid.as_ptr();
    let mut records = Vec::with_capacity(items.len());
    for (id_c, (_, pct, unlocked)) in ids.iter().zip(items.iter()) {
        let progress_state = if *unlocked {
            1 // Achieved
        } else if *pct > 0 {
            3 // InProgress
        } else {
            2 // NotStarted
        };
        records.push(XblAchievementRecord {
            id: id_c.as_ptr(),
            service_configuration_id: scid_ptr,
            name: id_c.as_ptr(),
            title_associations: ptr::null(),
            title_associations_count: 0,
            progress_state,
            _pad0: 0,
            progression: XblAchievementProgression {
                requirements: ptr::null(),
                requirements_count: 0,
                time_unlocked: 0,
            },
            media_assets: ptr::null(),
            media_assets_count: 0,
            platforms_available_on: ptr::null(),
            platforms_available_on_count: 0,
            is_secret: false,
            _pad1: [0; 7],
            unlocked_description: id_c.as_ptr(),
            locked_description: id_c.as_ptr(),
            product_id: scid_ptr,
            achievement_type: 1,
            participation_type: 1,
            available: XblAchievementTimeWindow {
                start_date: 0,
                end_date: 0,
            },
            rewards: ptr::null(),
            rewards_count: 0,
            estimated_unlock_time: 0,
            deep_link: id_c.as_ptr(),
            is_revoked: false,
            _pad2: [0; 7],
        });
    }
    Box::into_raw(Box::new(AchievementsResultObj {
        inner: Arc::new(AchievementsResultInner { ids, scid, records }),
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
    let _ = (&res.inner.ids, &res.inner.scid);
    *out_count = res.inner.records.len();
    if !out_achievements.is_null() {
        *out_achievements = if res.inner.records.is_empty() {
            ptr::null()
        } else {
            res.inner.records.as_ptr()
        };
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
    let scid = xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scid
        .clone();
    let tid = xsapi_title_id();

    let (final_pct, final_state, notify_rec, title_name, need_push) = {
        let _io = achievement_io_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Ok(mut store) = load_achievement_store(&scid) {
            let outcome = store.update_progress(&id, pct);
            if outcome.progress_changed {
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
                outcome.progress_changed,
            )
        } else {
            let st_str = if pct >= 100 { "Achieved" } else { "InProgress" };
            (pct, st_str.to_owned(), None, String::new(), false)
        }
    };

    if need_push {
        if let Some(auth) = xsapi_online_auth(&scid, &tid) {
            let client = krait_cloud::XboxAchievementsClient::new(auth, None);
            if client
                .push_achievement_progress(&tid, &scid, &id, final_pct)
                .is_ok()
            {
                let _io = achievement_io_lock()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if let Ok(mut store) = load_achievement_store(&scid) {
                    if let Some(entry) = store.data.achievements.get_mut(&id) {
                        entry.pending_cloud_sync = false;
                        entry.synced_at_epoch = Some(krait_cloud::unix_now_secs());
                    }
                    let _ = store.save();
                }
            }
        }
    }

    {
        let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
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
        let Some(slice) = crate::checked_slice(xuids, xuids_count) else {
            return KRAIT_STATUS_INVALID_PARAMETER;
        };
        slice.iter().map(|&id| build_profile(id)).collect()
    } else {
        Vec::new()
    };
    let Some(size) = list
        .len()
        .checked_mul(std::mem::size_of::<XblUserProfile>())
    else {
        return KRAIT_STATUS_NO_MEMORY;
    };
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
        let list = &*(*async_blk).result_ptr.cast::<Vec<XblUserProfile>>();
        if profile_count < list.len() || (!list.is_empty() && out_profiles.is_null()) {
            return KRAIT_STATUS_NO_MEMORY;
        }
        let list = Box::from_raw((*async_blk).result_ptr.cast::<Vec<XblUserProfile>>());
        (*async_blk).result_ptr = ptr::null_mut();
        if !list.is_empty() {
            ptr::copy_nonoverlapping(list.as_ptr(), out_profiles, list.len());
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

// ============================================================================
// Achievements Manager (11 exports) & Notification subscriptions (2 exports)
// ============================================================================

pub const KRAIT_XBL_ACH_MGR_EVENT_LOCAL_USER_INITIAL_STATE_SYNCED: u32 = 0;
pub const KRAIT_XBL_ACH_MGR_EVENT_ACHIEVEMENT_PROGRESS_UPDATED: u32 = 1;
pub const KRAIT_XBL_ACH_MGR_EVENT_ACHIEVEMENT_UNLOCKED: u32 = 2;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblAchievementsManagerEvent {
    pub event_args: *const c_void,
    pub event_type: u32,
    pub _pad: u32,
    pub xbox_user_id: u64,
}

unsafe impl Send for XblAchievementsManagerEvent {}
unsafe impl Sync for XblAchievementsManagerEvent {}

struct AchMgrState {
    users: std::collections::HashSet<u64>,
    pending_events: Vec<XblAchievementsManagerEvent>,
    last_events: Vec<XblAchievementsManagerEvent>,
    notifications_subscribed: bool,
    notif_next_token: u64,
    notif_tokens: std::collections::HashSet<u64>,
}

fn ach_mgr_state() -> &'static std::sync::Mutex<AchMgrState> {
    static ST: std::sync::OnceLock<std::sync::Mutex<AchMgrState>> = std::sync::OnceLock::new();
    ST.get_or_init(|| {
        std::sync::Mutex::new(AchMgrState {
            users: std::collections::HashSet::new(),
            pending_events: Vec::new(),
            last_events: Vec::new(),
            notifications_subscribed: false,
            notif_next_token: 0x5000,
            notif_tokens: std::collections::HashSet::new(),
        })
    })
}

fn resolve_xuid_from_user(user: *mut c_void) -> u64 {
    if user.is_null() {
        return 0;
    }
    let mut xuid = 0u64;
    let hr = unsafe { krait_xgameruntime::XUserGetId(user, &mut xuid) };
    if hr == KRAIT_STATUS_SUCCESS && xuid != 0 {
        xuid
    } else {
        XBL_DEFAULT_XUID
    }
}

fn snapshot_achievements_filtered(
    filter_id: Option<&str>,
    state_filter: Option<u32>,
) -> *mut c_void {
    let (scid_str, items): (String, Vec<(String, u32, bool)>) = {
        let st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        let list = st
            .achievements
            .iter()
            .filter(|(k, (pct, state))| {
                if let Some(fid) = filter_id {
                    if k.as_str() != fid {
                        return false;
                    }
                }
                if let Some(sf) = state_filter {
                    let cur = if state == "Achieved" || *pct >= 100 {
                        1u32
                    } else if *pct > 0 {
                        3u32
                    } else {
                        2u32
                    };
                    if cur != sf {
                        return false;
                    }
                }
                true
            })
            .map(|(k, (pct, state))| (k.clone(), *pct, state == "Achieved" || *pct >= 100))
            .collect();
        (st.scid.clone(), list)
    };
    let scid = CString::new(scid_str).unwrap_or_default();
    let mut ids = Vec::with_capacity(items.len());
    for (k, _, _) in &items {
        ids.push(CString::new(k.as_str()).unwrap_or_default());
    }
    let scid_ptr = scid.as_ptr();
    let mut records = Vec::with_capacity(items.len());
    for (id_c, (_, pct, unlocked)) in ids.iter().zip(items.iter()) {
        let progress_state = if *unlocked {
            1
        } else if *pct > 0 {
            3
        } else {
            2
        };
        records.push(XblAchievementRecord {
            id: id_c.as_ptr(),
            service_configuration_id: scid_ptr,
            name: id_c.as_ptr(),
            title_associations: ptr::null(),
            title_associations_count: 0,
            progress_state,
            _pad0: 0,
            progression: XblAchievementProgression {
                requirements: ptr::null(),
                requirements_count: 0,
                time_unlocked: 0,
            },
            media_assets: ptr::null(),
            media_assets_count: 0,
            platforms_available_on: ptr::null(),
            platforms_available_on_count: 0,
            is_secret: false,
            _pad1: [0; 7],
            unlocked_description: id_c.as_ptr(),
            locked_description: id_c.as_ptr(),
            product_id: scid_ptr,
            achievement_type: 1,
            participation_type: 1,
            available: XblAchievementTimeWindow {
                start_date: 0,
                end_date: 0,
            },
            rewards: ptr::null(),
            rewards_count: 0,
            estimated_unlock_time: 0,
            deep_link: id_c.as_ptr(),
            is_revoked: false,
            _pad2: [0; 7],
        });
    }
    Box::into_raw(Box::new(AchievementsResultObj {
        inner: Arc::new(AchievementsResultInner { ids, scid, records }),
    }))
    .cast()
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerAddLocalUser(
    user: *mut c_void,
    _queue: *mut c_void,
) -> i32 {
    if user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let xuid = resolve_xuid_from_user(user);
    let scid = xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scid
        .clone();
    if let Ok(store) = load_achievement_store(&scid) {
        let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        for (id, rec) in &store.data.achievements {
            let s = match rec.state {
                krait_cloud::AchievementState::Achieved => "Achieved",
                krait_cloud::AchievementState::InProgress => "InProgress",
                krait_cloud::AchievementState::NotStarted => "NotStarted",
            };
            st.achievements
                .insert(id.clone(), (rec.progress_percent, s.to_owned()));
        }
    }
    let mut mgr = ach_mgr_state().lock().unwrap_or_else(|e| e.into_inner());
    if mgr.users.insert(xuid) {
        mgr.pending_events.push(XblAchievementsManagerEvent {
            event_args: ptr::null(),
            event_type: KRAIT_XBL_ACH_MGR_EVENT_LOCAL_USER_INITIAL_STATE_SYNCED,
            _pad: 0,
            xbox_user_id: xuid,
        });
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerRemoveLocalUser(user: *mut c_void) -> i32 {
    if user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let xuid = resolve_xuid_from_user(user);
    let mut mgr = ach_mgr_state().lock().unwrap_or_else(|e| e.into_inner());
    mgr.users.remove(&xuid);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerIsUserInitialized(xbox_user_id: u64) -> u8 {
    let mgr = ach_mgr_state().lock().unwrap_or_else(|e| e.into_inner());
    u8::from(mgr.users.contains(&xbox_user_id))
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerDoWork(
    out_events: *mut *const XblAchievementsManagerEvent,
    out_event_count: *mut usize,
) -> i32 {
    if out_events.is_null() || out_event_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut mgr = ach_mgr_state().lock().unwrap_or_else(|e| e.into_inner());
    mgr.last_events = std::mem::take(&mut mgr.pending_events);
    *out_event_count = mgr.last_events.len();
    *out_events = if mgr.last_events.is_empty() {
        ptr::null()
    } else {
        mgr.last_events.as_ptr()
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerGetAchievement(
    _xbox_user_id: u64,
    achievement_id: *const c_char,
    out_result: *mut *mut c_void,
) -> i32 {
    if achievement_id.is_null() || out_result.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let id = cstr_to_string(achievement_id);
    *out_result = snapshot_achievements_filtered(Some(&id), None);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerGetAchievements(
    _xbox_user_id: u64,
    _sort_field: u32,
    _sort_order: u32,
    out_result: *mut *mut c_void,
) -> i32 {
    if out_result.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_result = snapshot_achievements_filtered(None, None);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerGetAchievementsByState(
    _xbox_user_id: u64,
    _sort_field: u32,
    _sort_order: u32,
    achievement_state: u32,
    out_result: *mut *mut c_void,
) -> i32 {
    if out_result.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_result = snapshot_achievements_filtered(None, Some(achievement_state));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerUpdateAchievement(
    xbox_user_id: u64,
    achievement_id: *const c_char,
    percent_complete: u8,
) -> i32 {
    if achievement_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let id = cstr_to_string(achievement_id);
    let pct = u32::from(percent_complete.min(100));
    let scid = xsapi_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scid
        .clone();
    let (final_pct, final_state, notify_rec, title_name) = {
        let _io = achievement_io_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Ok(mut store) = load_achievement_store(&scid) {
            let outcome = store.update_progress(&id, pct);
            if outcome.progress_changed {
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
        }
    };
    {
        let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        let entry = st
            .achievements
            .entry(id)
            .or_insert_with(|| (0, "NotStarted".to_owned()));
        if final_pct >= entry.0 {
            entry.0 = final_pct;
            entry.1 = final_state.clone();
        }
    }
    let unlocked = final_state == "Achieved" || final_pct >= 100;
    if let Some(rec) = notify_rec {
        let cfg = krait_cloud::NotificationConfig::from_env();
        let _ = krait_cloud::notify_achievement_unlocked(&cfg, &title_name, &rec);
    }
    let mut mgr = ach_mgr_state().lock().unwrap_or_else(|e| e.into_inner());
    mgr.pending_events.push(XblAchievementsManagerEvent {
        event_args: ptr::null(),
        event_type: if unlocked {
            KRAIT_XBL_ACH_MGR_EVENT_ACHIEVEMENT_UNLOCKED
        } else {
            KRAIT_XBL_ACH_MGR_EVENT_ACHIEVEMENT_PROGRESS_UPDATED
        },
        _pad: 0,
        xbox_user_id: if xbox_user_id != 0 {
            xbox_user_id
        } else {
            XBL_DEFAULT_XUID
        },
    });
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerResultGetAchievements(
    result: *mut c_void,
    out_achievements: *mut *const XblAchievementRecord,
    out_count: *mut usize,
) -> i32 {
    XblAchievementsResultGetAchievements(result, out_achievements, out_count)
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerResultDuplicateHandle(
    result: *mut c_void,
    out_dup: *mut *mut c_void,
) -> i32 {
    XblAchievementsResultDuplicateHandle(result, out_dup)
}

#[no_mangle]
pub unsafe extern "win64" fn XblAchievementsManagerResultCloseHandle(result: *mut c_void) {
    XblAchievementsResultCloseHandle(result);
}

#[no_mangle]
pub unsafe extern "win64" fn XblNotificationSubscribeToNotificationsAsync(
    context: XblContextHandle,
    _registration_token: *const c_char,
    _channel_uri: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut mgr = ach_mgr_state().lock().unwrap_or_else(|e| e.into_inner());
    mgr.notifications_subscribed = true;
    let tok = mgr.notif_next_token;
    mgr.notif_next_token += 1;
    mgr.notif_tokens.insert(tok);
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblNotificationUnsubscribeFromNotificationsAsync(
    context: XblContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut mgr = ach_mgr_state().lock().unwrap_or_else(|e| e.into_inner());
    mgr.notifications_subscribed = false;
    mgr.notif_tokens.clear();
    complete_ok(async_blk, 0)
}
