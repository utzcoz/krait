// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    alloc_fn_ctx, complete_ok, copy_cstr, cstr_to_string, save_stats_json, xsapi_save_dir,
    xsapi_state, XblContextHandle, XblFunctionContext,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_SUCCESS};
use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void, CString};
use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::sync::Arc;

const DEFAULT_TS_QUOTA: usize = 256 * 1024 * 1024;

fn ts_dir() -> PathBuf {
    let dir = xsapi_save_dir().join("title_storage");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn safe_blob_path(raw: *const c_char) -> Option<PathBuf> {
    let name = unsafe { cstr_to_string(raw) };
    if name.is_empty() || name.contains("..") {
        return None;
    }
    let clean = name.replace(['/', '\\'], "_");
    Some(ts_dir().join(clean))
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblTitleStorageBlobMetadata {
    pub blob_path: [c_char; 256],
    pub length: u64,
}

impl Default for XblTitleStorageBlobMetadata {
    fn default() -> Self {
        Self {
            blob_path: [0; 256],
            length: 0,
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
    stat_name: *const c_char,
    stat_value: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !stat_name.is_null() {
        let mut st = xsapi_state().lock().unwrap();
        st.stats
            .insert(cstr_to_string(stat_name), cstr_to_string(stat_value));
        save_stats_json(&st.stats);
    }
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleManagedStatsUpdateStatsAsync(
    context: XblContextHandle,
    stat_name: *const c_char,
    stat_value: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XblTitleManagedStatsWriteAsync(context, 0, stat_name, stat_value, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XblTitleManagedStatsDeleteStatsAsync(
    context: XblContextHandle,
    stat_name: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !stat_name.is_null() {
        let mut st = xsapi_state().lock().unwrap();
        st.stats.remove(&cstr_to_string(stat_name));
        save_stats_json(&st.stats);
    }
    complete_ok(async_blk, 0)
}

fn stat_result_bytes(stat_name: Option<String>) -> Vec<u8> {
    let st = xsapi_state().lock().unwrap();
    let val = stat_name
        .as_deref()
        .and_then(|k| st.stats.get(k).cloned())
        .unwrap_or_default();
    let c = CString::new(val).unwrap_or_else(|_| CString::new("").unwrap());
    c.into_bytes_with_nul()
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetSingleUserStatisticAsync(
    context: XblContextHandle,
    _xuid: u64,
    _scid: *const c_char,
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
    let bytes = stat_result_bytes(name);
    let len = bytes.len();
    (*async_blk).result_ptr = Box::into_raw(Box::new(bytes)).cast();
    complete_ok(async_blk, len)
}

#[no_mangle]
pub unsafe extern "win64" fn XblUserStatisticsGetSingleUserStatisticResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = if (*async_blk).result_ptr.is_null() {
        1
    } else {
        (&*(*async_blk).result_ptr.cast::<Vec<u8>>()).len()
    };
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
    let bytes = if (*async_blk).result_ptr.is_null() {
        vec![0u8]
    } else {
        let b = Box::from_raw((*async_blk).result_ptr.cast::<Vec<u8>>());
        (*async_blk).result_ptr = ptr::null_mut();
        *b
    };
    if !out_used.is_null() {
        *out_used = bytes.len();
    }
    if !buf.is_null() && buf_size >= bytes.len() {
        ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
    }
    if !out_result.is_null() {
        *out_result = buf.cast();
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
    out_used: *mut usize,
) -> i32 {
    XblUserStatisticsGetSingleUserStatisticResult(async_blk, buf_size, buf, out_result, out_used)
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
    out_used: *mut usize,
) -> i32 {
    XblUserStatisticsGetSingleUserStatisticResult(async_blk, buf_size, buf, out_result, out_used)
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
    complete_ok(async_blk, 32)
}

#[no_mangle]
pub unsafe extern "win64" fn XblLeaderboardGetLeaderboardResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = 32;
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
        *out_used = 32;
    }
    if !buf.is_null() && buf_size >= 32 {
        ptr::write_bytes(buf, 0, 32);
    }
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
    complete_ok(async_blk, 32)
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
    let Some(path) = safe_blob_path(meta.blob_path.as_ptr()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let slice = if data_size > 0 && !data.is_null() {
        std::slice::from_raw_parts(data, data_size)
    } else {
        &[]
    };
    let _ = fs::write(path, slice);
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
    let Some(path) = safe_blob_path(meta.blob_path.as_ptr()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Ok(bytes) = fs::read(path) else {
        krait_xgameruntime::XAsyncComplete(async_blk, KRAIT_STATUS_NOT_FOUND, 0);
        return KRAIT_STATUS_NOT_FOUND;
    };
    let n = bytes.len().min(buf_size);
    if !buf.is_null() && n > 0 {
        ptr::copy_nonoverlapping(bytes.as_ptr(), buf, n);
    }
    let mut out_meta = *meta;
    out_meta.length = n as u64;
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
    if let Some(path) = safe_blob_path((&*metadata).blob_path.as_ptr()) {
        let _ = fs::remove_file(path);
    }
    complete_ok(async_blk, 0)
}
