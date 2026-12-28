// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{complete_ok, copy_cstr, playfab_save_dir};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void};
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};

const DEFAULT_GS_QUOTA: i64 = 256 * 1024 * 1024;
static GS_INITIALIZED: AtomicBool = AtomicBool::new(false);

fn dir_used_bytes(dir: &std::path::Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut sum = 0u64;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            sum = sum.saturating_add(dir_used_bytes(&p));
        } else if let Ok(m) = p.metadata() {
            if m.is_file() {
                sum = sum.saturating_add(m.len());
            }
        }
    }
    sum
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesInitialize(_args: *const c_void) -> i32 {
    let _ = playfab_save_dir("playfab_gamesave");
    GS_INITIALIZED.store(true, Ordering::Relaxed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesUninitializeAsync(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    GS_INITIALIZED.store(false, Ordering::Relaxed);
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesUninitializeResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesAddUserWithUiAsync(
    _local_user: *mut c_void,
    _options: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    let _ = playfab_save_dir("playfab_gamesave");
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesAddUserWithUiResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesGetFolderSize(
    _local_user: *mut c_void,
    out_size: *mut usize,
) -> i32 {
    if out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = playfab_save_dir("playfab_gamesave").to_string_lossy().len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesGetFolder(
    _local_user: *mut c_void,
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    let dir = playfab_save_dir("playfab_gamesave")
        .to_string_lossy()
        .into_owned();
    if !out_used.is_null() {
        *out_used = dir.len() + 1;
    }
    copy_cstr(buf, size, &dir)
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesGetRemainingQuota(
    _local_user: *mut c_void,
    out_remaining: *mut i64,
) -> i32 {
    if out_remaining.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let used = dir_used_bytes(&playfab_save_dir("playfab_gamesave")) as i64;
    *out_remaining = (DEFAULT_GS_QUOTA - used).max(0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesIsConnectedToCloud(
    _local_user: *mut c_void,
    out_connected: *mut u8,
) -> i32 {
    if out_connected.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_connected = 0; // offline-first
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesUploadWithUiAsync(
    _local_user: *mut c_void,
    _options: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesUploadWithUiResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesSetUiCallbacks(_callbacks: *const c_void) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesSetUiProgressResponse(
    _local_user: *mut c_void,
    _action: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesSetUiSyncFailedResponse(
    _local_user: *mut c_void,
    _action: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesSetUiActiveDeviceContentionResponse(
    _local_user: *mut c_void,
    _action: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesSetUiConflictResponse(
    _local_user: *mut c_void,
    _action: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesSetUiOutOfStorageResponse(
    _local_user: *mut c_void,
    _action: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesSetActiveDeviceChangedCallback(
    _queue: *mut c_void,
    _callback: *mut c_void,
    _context: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesResetCloudAsync(
    _local_user: *mut c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    let dir = playfab_save_dir("playfab_gamesave");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFGameSaveFilesResetCloudResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}
