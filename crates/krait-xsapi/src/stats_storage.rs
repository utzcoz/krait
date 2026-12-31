// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    alloc_fn_ctx, complete_ok, copy_cstr, cstr_from_fixed, cstr_to_string, save_stats_json,
    xsapi_save_dir, xsapi_state, XblContextHandle, XblFunctionContext,
};
use krait_abi::{
    KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_NO_MEMORY,
    KRAIT_STATUS_SUCCESS,
};
use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void, CString};
use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::sync::Arc;

const DEFAULT_TS_QUOTA: usize = 256 * 1024 * 1024;
const XBL_USER_STATS_RESULT_SIZE: usize = 24;
const XBL_LEADERBOARD_RESULT_SIZE: usize = 96;

pub const XBL_TITLE_MANAGED_STAT_TYPE_NUMBER: u32 = 1;
pub const XBL_TITLE_MANAGED_STAT_TYPE_STRING: u32 = 2;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblTitleManagedStatistic {
    pub statistic_name: *const c_char,
    pub statistic_type: u32,
    pub _pad: u32,
    pub number_value: f64,
    pub string_value: *const c_char,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblStatistic {
    pub statistic_name: *const c_char,
    pub statistic_type: *const c_char,
    pub value: *const c_char,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblServiceConfigurationStatistic {
    pub service_configuration_id: [c_char; 40],
    pub statistics: *const XblStatistic,
    pub statistics_count: u32,
    pub _pad: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblUserStatisticsResult {
    pub xbox_user_id: u64,
    pub service_config_statistics: *const XblServiceConfigurationStatistic,
    pub service_config_statistics_count: u32,
    pub _pad: u32,
}

const _: () = assert!(core::mem::size_of::<XblStatistic>() == 24);
const _: () = assert!(core::mem::size_of::<XblServiceConfigurationStatistic>() == 56);
const _: () =
    assert!(core::mem::size_of::<XblUserStatisticsResult>() == XBL_USER_STATS_RESULT_SIZE);

fn ts_dir() -> PathBuf {
    let dir = xsapi_save_dir().join("title_storage");
    let _ = fs::create_dir_all(&dir);
    dir
}

unsafe fn safe_blob_path_fixed(raw: &[c_char]) -> Option<PathBuf> {
    let name = cstr_from_fixed(raw);
    if name.is_empty() || name == "." || name == ".." || name.contains("..") {
        return None;
    }
    let clean = name.replace(['/', '\\'], "_");
    if clean.is_empty() || clean == "." || clean == ".." {
        return None;
    }
    Some(ts_dir().join(clean))
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblTitleStorageBlobMetadata {
    pub blob_path: [c_char; 256],
    pub blob_type: u32,
    pub storage_type: u32,
    pub display_name: [c_char; 128],
    pub etag: [c_char; 128],
    pub client_timestamp: i64,
    pub length: u64,
    pub service_configuration_id: [c_char; 40],
    pub xbox_user_id: u64,
}

const _: () = assert!(core::mem::size_of::<XblTitleStorageBlobMetadata>() == 584);

impl Default for XblTitleStorageBlobMetadata {
    fn default() -> Self {
        Self {
            blob_path: [0; 256],
            blob_type: 0,
            storage_type: 0,
            display_name: [0; 128],
            etag: [0; 128],
            client_timestamp: 0,
            length: 0,
            service_configuration_id: [0; 40],
            xbox_user_id: 0,
        }
    }
}

struct MetadataResultObj {
    items: Arc<Vec<XblTitleStorageBlobMetadata>>,
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleManagedStatsWriteAsync(
    context: XblContextHandle,
    _xuid: u64,
    statistics: *const XblTitleManagedStatistic,
    statistics_count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() || (statistics_count > 0 && statistics.is_null()) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if statistics_count > 0 {
        let Some(slice) = crate::checked_slice(statistics, statistics_count) else {
            return KRAIT_STATUS_INVALID_PARAMETER;
        };
        let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        for stat in slice {
            if stat.statistic_name.is_null() {
                continue;
            }
            let name = cstr_to_string(stat.statistic_name);
            let value = if stat.statistic_type == XBL_TITLE_MANAGED_STAT_TYPE_STRING {
                cstr_to_string(stat.string_value)
            } else {
                stat.number_value.to_string()
            };
            st.stats.insert(name, value);
        }
        save_stats_json(&st.stats);
    }
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleManagedStatsUpdateStatsAsync(
    context: XblContextHandle,
    statistics: *const XblTitleManagedStatistic,
    statistics_count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XblTitleManagedStatsWriteAsync(context, 0, statistics, statistics_count, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleManagedStatsDeleteStatsAsync(
    context: XblContextHandle,
    statistic_names: *const *const c_char,
    statistic_names_count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null()
        || async_blk.is_null()
        || (statistic_names_count > 0 && statistic_names.is_null())
    {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if statistic_names_count > 0 {
        let Some(names) = crate::checked_slice(statistic_names, statistic_names_count) else {
            return KRAIT_STATUS_INVALID_PARAMETER;
        };
        let mut st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        for &ptr_name in names {
            if !ptr_name.is_null() {
                st.stats.remove(&cstr_to_string(ptr_name));
            }
        }
        save_stats_json(&st.stats);
    }
    complete_ok(async_blk, 0)
}

struct StatQueryResult {
    xuid: u64,
    scid: String,
    stat_name: CString,
    stat_type: CString,
    value_cstr: CString,
    has_stat: bool,
}

impl StatQueryResult {
    fn packed_payload_size(&self) -> usize {
        if self.has_stat {
            core::mem::size_of::<XblServiceConfigurationStatistic>()
                + core::mem::size_of::<XblStatistic>()
                + self.stat_name.as_bytes_with_nul().len()
                + self.stat_type.as_bytes_with_nul().len()
                + self.value_cstr.as_bytes_with_nul().len()
        } else {
            0
        }
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetSingleUserStatisticAsync(
    context: XblContextHandle,
    xuid: u64,
    scid: *const c_char,
    statistic_name: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let name = if statistic_name.is_null() {
        None
    } else {
        Some(cstr_to_string(statistic_name))
    };
    let (resolved_scid, val) = {
        let st = xsapi_state().lock().unwrap_or_else(|e| e.into_inner());
        let sc = if scid.is_null() {
            st.scid.clone()
        } else {
            cstr_to_string(scid)
        };
        let v = name
            .as_deref()
            .and_then(|k| st.stats.get(k).cloned())
            .unwrap_or_default();
        (sc, v)
    };
    let has_stat = name.is_some();
    let res = StatQueryResult {
        xuid,
        scid: resolved_scid,
        stat_name: CString::new(name.unwrap_or_default()).unwrap_or_default(),
        stat_type: CString::new("String").unwrap_or_default(),
        value_cstr: CString::new(val).unwrap_or_default(),
        has_stat,
    };
    let align_pad = core::mem::align_of::<XblUserStatisticsResult>() - 1;
    let total = align_pad + XBL_USER_STATS_RESULT_SIZE + res.packed_payload_size();
    (*async_blk).result_ptr = Box::into_raw(Box::new(res)).cast();
    complete_ok(async_blk, total)
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetSingleUserStatisticResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let extra = if (*async_blk).result_ptr.is_null() {
        0
    } else {
        (&*(*async_blk).result_ptr.cast::<StatQueryResult>()).packed_payload_size()
    };
    let align_pad = core::mem::align_of::<XblUserStatisticsResult>() - 1;
    *out_size = align_pad + XBL_USER_STATS_RESULT_SIZE + extra;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetSingleUserStatisticResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_result: *mut *mut c_void,
    out_used: *mut usize,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let align = core::mem::align_of::<XblUserStatisticsResult>();
    let align_off = if buf.is_null() {
        align - 1
    } else {
        (align - ((buf as usize) % align)) % align
    };
    let payload_sz = if (*async_blk).result_ptr.is_null() {
        0
    } else {
        (&*(*async_blk).result_ptr.cast::<StatQueryResult>()).packed_payload_size()
    };
    let required = align_off + XBL_USER_STATS_RESULT_SIZE + payload_sz;
    if !out_used.is_null() {
        *out_used = required;
    }
    if buf.is_null() || buf_size < required {
        return KRAIT_STATUS_NO_MEMORY;
    }
    let res = if (*async_blk).result_ptr.is_null() {
        None
    } else {
        let b = Box::from_raw((*async_blk).result_ptr.cast::<StatQueryResult>());
        (*async_blk).result_ptr = ptr::null_mut();
        Some(*b)
    };
    let base = buf.add(align_off);
    ptr::write_bytes(base, 0, XBL_USER_STATS_RESULT_SIZE + payload_sz);
    let hdr = base.cast::<XblUserStatisticsResult>();
    if let Some(r) = res {
        if r.has_stat {
            let sc_sz = core::mem::size_of::<XblServiceConfigurationStatistic>();
            let st_sz = core::mem::size_of::<XblStatistic>();
            let sc_ptr = base
                .add(XBL_USER_STATS_RESULT_SIZE)
                .cast::<XblServiceConfigurationStatistic>();
            let st_ptr = base
                .add(XBL_USER_STATS_RESULT_SIZE + sc_sz)
                .cast::<XblStatistic>();
            let mut str_cursor = base.add(XBL_USER_STATS_RESULT_SIZE + sc_sz + st_sz);

            let name_bytes = r.stat_name.as_bytes_with_nul();
            let name_ptr = str_cursor.cast::<c_char>();
            ptr::copy_nonoverlapping(name_bytes.as_ptr(), str_cursor, name_bytes.len());
            str_cursor = str_cursor.add(name_bytes.len());

            let type_bytes = r.stat_type.as_bytes_with_nul();
            let type_ptr = str_cursor.cast::<c_char>();
            ptr::copy_nonoverlapping(type_bytes.as_ptr(), str_cursor, type_bytes.len());
            str_cursor = str_cursor.add(type_bytes.len());

            let val_bytes = r.value_cstr.as_bytes_with_nul();
            let val_ptr = str_cursor.cast::<c_char>();
            ptr::copy_nonoverlapping(val_bytes.as_ptr(), str_cursor, val_bytes.len());

            ptr::write(
                st_ptr,
                XblStatistic {
                    statistic_name: name_ptr,
                    statistic_type: type_ptr,
                    value: val_ptr,
                },
            );
            let mut sc = XblServiceConfigurationStatistic {
                service_configuration_id: [0; 40],
                statistics: st_ptr,
                statistics_count: 1,
                _pad: 0,
            };
            let _ = copy_cstr(sc.service_configuration_id.as_mut_ptr(), 40, &r.scid);
            ptr::write(sc_ptr, sc);
            ptr::write(
                hdr,
                XblUserStatisticsResult {
                    xbox_user_id: r.xuid,
                    service_config_statistics: sc_ptr,
                    service_config_statistics_count: 1,
                    _pad: 0,
                },
            );
        } else {
            ptr::write(
                hdr,
                XblUserStatisticsResult {
                    xbox_user_id: r.xuid,
                    service_config_statistics: ptr::null(),
                    service_config_statistics_count: 0,
                    _pad: 0,
                },
            );
        }
    } else {
        ptr::write(
            hdr,
            XblUserStatisticsResult {
                xbox_user_id: 0,
                service_config_statistics: ptr::null(),
                service_config_statistics_count: 0,
                _pad: 0,
            },
        );
    }
    if !out_result.is_null() {
        *out_result = hdr.cast();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetSingleUserStatisticsAsync(
    context: XblContextHandle,
    xuid: u64,
    scid: *const c_char,
    _names: *const *const c_char,
    _names_count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XblUserStatisticsGetSingleUserStatisticAsync(context, xuid, scid, ptr::null(), async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetSingleUserStatisticsResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    XblUserStatisticsGetSingleUserStatisticResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetSingleUserStatisticsResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_result: *mut *mut c_void,
    out_used: *mut usize,
) -> i32 {
    XblUserStatisticsGetSingleUserStatisticResult(async_blk, buf_size, buf, out_result, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetMultipleUserStatisticsAsync(
    context: XblContextHandle,
    _xuids: *const u64,
    _xuids_count: usize,
    scid: *const c_char,
    _names: *const *const c_char,
    _names_count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XblUserStatisticsGetSingleUserStatisticAsync(context, 0, scid, ptr::null(), async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetMultipleUserStatisticsResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    XblUserStatisticsGetSingleUserStatisticResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetMultipleUserStatisticsResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_result: *mut *mut c_void,
    out_count: *mut usize,
    out_used: *mut usize,
) -> i32 {
    let hr = XblUserStatisticsGetSingleUserStatisticResult(
        async_blk, buf_size, buf, out_result, out_used,
    );
    if hr == KRAIT_STATUS_SUCCESS && !out_count.is_null() {
        *out_count = 1;
    }
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsAsync(
    context: XblContextHandle,
    _xuids: *const u64,
    _xuids_count: usize,
    _reqs: *const c_void,
    _reqs_count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XblUserStatisticsGetSingleUserStatisticAsync(context, 0, ptr::null(), ptr::null(), async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    XblUserStatisticsGetSingleUserStatisticResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_result: *mut *mut c_void,
    out_count: *mut usize,
    out_used: *mut usize,
) -> i32 {
    let hr = XblUserStatisticsGetSingleUserStatisticResult(
        async_blk, buf_size, buf, out_result, out_used,
    );
    if hr == KRAIT_STATUS_SUCCESS && !out_count.is_null() {
        *out_count = 1;
    }
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsAddStatisticChangedHandler(
    _context: XblContextHandle,
    _handler: *mut c_void,
    _handler_ctx: *mut c_void,
) -> XblFunctionContext {
    alloc_fn_ctx()
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsRemoveStatisticChangedHandler(
    _context: XblContextHandle,
    _token: XblFunctionContext,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsSubscribeToStatisticChange(
    context: XblContextHandle,
    _xuid: u64,
    _scid: *const c_char,
    _stat_name: *const c_char,
    out_sub: *mut *mut c_void,
) -> i32 {
    if context.is_null() || out_sub.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_sub = alloc_fn_ctx() as usize as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsUnsubscribeFromStatisticChange(
    context: XblContextHandle,
    _sub: *mut c_void,
) -> i32 {
    if context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblLeaderboardGetLeaderboardAsync(
    context: XblContextHandle,
    _query: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_ok(async_blk, XBL_LEADERBOARD_RESULT_SIZE)
}

#[no_mangle]
pub unsafe extern "win64" fn XblLeaderboardGetLeaderboardResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = XBL_LEADERBOARD_RESULT_SIZE;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblLeaderboardGetLeaderboardResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_result: *mut *mut c_void,
    out_used: *mut usize,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !out_used.is_null() {
        *out_used = XBL_LEADERBOARD_RESULT_SIZE;
    }
    if buf.is_null() || buf_size < XBL_LEADERBOARD_RESULT_SIZE {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::write_bytes(buf, 0, XBL_LEADERBOARD_RESULT_SIZE);
    if !out_result.is_null() {
        *out_result = buf.cast();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblLeaderboardResultGetNextAsync(
    _result: *const c_void,
    _max_items: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, XBL_LEADERBOARD_RESULT_SIZE)
}

#[no_mangle]
pub unsafe extern "win64" fn XblLeaderboardResultGetNextResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    XblLeaderboardGetLeaderboardResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblLeaderboardResultGetNextResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_result: *mut *mut c_void,
    out_used: *mut usize,
) -> i32 {
    XblLeaderboardGetLeaderboardResult(async_blk, buf_size, buf, out_result, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageGetQuotaAsync(
    context: XblContextHandle,
    _scid: *const c_char,
    _storage_type: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_ok(async_blk, 16)
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageGetQuotaResult(
    async_blk: *mut KraitAsyncBlock,
    used_bytes: *mut usize,
    quota_bytes: *mut usize,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut used = 0usize;
    if let Ok(entries) = fs::read_dir(ts_dir()) {
        for e in entries.flatten() {
            if let Ok(m) = e.metadata() {
                if m.is_file() {
                    used = used.saturating_add(m.len() as usize);
                }
            }
        }
    }
    if !used_bytes.is_null() {
        *used_bytes = used;
    }
    if !quota_bytes.is_null() {
        *quota_bytes = DEFAULT_TS_QUOTA;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageGetBlobMetadataAsync(
    context: XblContextHandle,
    _scid: *const c_char,
    _storage_type: u32,
    _blob_path: *const c_char,
    _xuid: u64,
    _skip: u32,
    _max_items: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut items = Vec::new();
    if let Ok(entries) = fs::read_dir(ts_dir()) {
        for e in entries.flatten() {
            let Ok(m) = e.metadata() else {
                continue;
            };
            if !m.is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let mut meta = XblTitleStorageBlobMetadata {
                length: m.len(),
                ..Default::default()
            };
            let _ = copy_cstr(meta.blob_path.as_mut_ptr(), meta.blob_path.len(), &name);
            items.push(meta);
        }
    }
    (*async_blk).result_ptr = Box::into_raw(Box::new(MetadataResultObj {
        items: Arc::new(items),
    }))
    .cast();
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageGetBlobMetadataResult(
    async_blk: *mut KraitAsyncBlock,
    out_result: *mut *mut c_void,
) -> i32 {
    if async_blk.is_null() || out_result.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_result = if (*async_blk).result_ptr.is_null() {
        Box::into_raw(Box::new(MetadataResultObj {
            items: Arc::new(Vec::new()),
        }))
        .cast()
    } else {
        let p = (*async_blk).result_ptr;
        (*async_blk).result_ptr = ptr::null_mut();
        p
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageBlobMetadataResultCloseHandle(result: *mut c_void) {
    if !result.is_null() {
        drop(Box::from_raw(result.cast::<MetadataResultObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageBlobMetadataResultDuplicateHandle(
    result: *mut c_void,
    out_dup: *mut *mut c_void,
) -> i32 {
    if result.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src = &*result.cast::<MetadataResultObj>();
    *out_dup = Box::into_raw(Box::new(MetadataResultObj {
        items: Arc::clone(&src.items),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageBlobMetadataResultGetItems(
    result: *mut c_void,
    out_items: *mut *const XblTitleStorageBlobMetadata,
    out_count: *mut usize,
) -> i32 {
    if result.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let r = &*result.cast::<MetadataResultObj>();
    *out_count = r.items.len();
    if !out_items.is_null() {
        *out_items = if r.items.is_empty() {
            ptr::null()
        } else {
            r.items.as_ptr()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageBlobMetadataResultHasNext(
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
pub unsafe extern "win64" fn XblTitleStorageBlobMetadataResultGetNextAsync(
    result: *mut c_void,
    _max_items: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if result.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).result_ptr = Box::into_raw(Box::new(MetadataResultObj {
        items: Arc::new(Vec::new()),
    }))
    .cast();
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageBlobMetadataResultGetNextResult(
    async_blk: *mut KraitAsyncBlock,
    out_result: *mut *mut c_void,
) -> i32 {
    XblTitleStorageGetBlobMetadataResult(async_blk, out_result)
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageUploadBlobAsync(
    context: XblContextHandle,
    metadata: *const XblTitleStorageBlobMetadata,
    data: *const u8,
    data_size: usize,
    _etag_match_cond: u32,
    _preferred_chunk_size: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || metadata.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let meta = &*metadata;
    let Some(path) = safe_blob_path_fixed(&meta.blob_path) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let slice = if data_size > 0 && !data.is_null() {
        let Some(s) = crate::checked_slice(data, data_size) else {
            return KRAIT_STATUS_INVALID_PARAMETER;
        };
        s
    } else {
        &[]
    };
    if fs::write(path, slice).is_err() {
        return 0x8000_4005u32 as i32;
    }
    let mut out_meta = *meta;
    out_meta.length = slice.len() as u64;
    (*async_blk).result_ptr = Box::into_raw(Box::new(out_meta)).cast();
    complete_ok(
        async_blk,
        std::mem::size_of::<XblTitleStorageBlobMetadata>(),
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageUploadBlobResult(
    async_blk: *mut KraitAsyncBlock,
    out_metadata: *mut XblTitleStorageBlobMetadata,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !(*async_blk).result_ptr.is_null() {
        let m = Box::from_raw(
            (*async_blk)
                .result_ptr
                .cast::<XblTitleStorageBlobMetadata>(),
        );
        (*async_blk).result_ptr = ptr::null_mut();
        if !out_metadata.is_null() {
            *out_metadata = *m;
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageDownloadBlobAsync(
    context: XblContextHandle,
    metadata: *const XblTitleStorageBlobMetadata,
    buf: *mut u8,
    buf_size: usize,
    _etag_match_cond: u32,
    _select_query: *const c_char,
    _preferred_chunk_size: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || metadata.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let meta = &*metadata;
    let Some(path) = safe_blob_path_fixed(&meta.blob_path) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Ok(bytes) = fs::read(path) else {
        return KRAIT_STATUS_NOT_FOUND;
    };
    if bytes.len() > buf_size || (!bytes.is_empty() && buf.is_null()) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    if !bytes.is_empty() {
        ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
    }
    let mut out_meta = *meta;
    out_meta.length = bytes.len() as u64;
    (*async_blk).result_ptr = Box::into_raw(Box::new(out_meta)).cast();
    complete_ok(
        async_blk,
        std::mem::size_of::<XblTitleStorageBlobMetadata>(),
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageDownloadBlobResult(
    async_blk: *mut KraitAsyncBlock,
    out_metadata: *mut XblTitleStorageBlobMetadata,
) -> i32 {
    XblTitleStorageUploadBlobResult(async_blk, out_metadata)
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleStorageDeleteBlobAsync(
    context: XblContextHandle,
    metadata: *const XblTitleStorageBlobMetadata,
    _delete_only_if_etag_matches: u8,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || metadata.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if let Some(path) = safe_blob_path_fixed(&(&*metadata).blob_path) {
        let _ = fs::remove_file(path);
    }
    complete_ok(async_blk, 0)
}
