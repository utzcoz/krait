// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    complete_async, copy_c_string, copy_cstr_out, dir_size_recursive, is_safe_container_name,
    is_safe_name, runtime_state, KraitAsyncBlock, KraitGameSaveBlobInfo,
    KraitGameSaveContainerHandle, KraitGameSaveContainerInfo, KraitGameSaveProviderHandle,
    KraitGameSaveUpdateHandle, KraitUserHandle, SaveProviderObj, DEFAULT_SAVE_QUOTA,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_SUCCESS};
use std::ffi::c_char;
use std::fs;
use std::path::PathBuf;
use std::ptr;

const DEFAULT_PLS_QUOTA: u64 = 1024 * 1024 * 1024;

fn pls_root_dir() -> PathBuf {
    let dir = std::env::var_os("KRAIT_PLS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let sr = runtime_state().lock().unwrap().save_root.clone();
            if sr.as_os_str().is_empty() {
                std::env::temp_dir().join("krait_pls")
            } else {
                sr.join("pls")
            }
        });
    let _ = fs::create_dir_all(&dir);
    dir
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveInitializeProviderAsync(
    user: KraitUserHandle,
    scid: *const c_char,
    sync_on_demand: u8,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut prov: KraitGameSaveProviderHandle = ptr::null_mut();
    let hr = crate::XGameSaveInitializeProvider(user, scid, u32::from(sync_on_demand), &mut prov);
    complete_async(async_blk, hr, prov);
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveInitializeProviderResult(
    async_blk: *mut KraitAsyncBlock,
    out_provider: *mut KraitGameSaveProviderHandle,
) -> i32 {
    if async_blk.is_null() || out_provider.is_null() || (*async_blk).result_ptr.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_provider = (*async_blk).result_ptr;
    (*async_blk).result_ptr = ptr::null_mut();
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveSubmitUpdateAsync(
    update: KraitGameSaveUpdateHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let hr = crate::XGameSaveSubmitUpdate(update);
    complete_async(async_blk, hr, ptr::null_mut());
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveSubmitUpdateResult(async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveReadBlobDataAsync(
    container: KraitGameSaveContainerHandle,
    blob_name: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if container.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(name_str) = is_safe_name(blob_name) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let c = &*container.cast::<crate::SaveContainerObj>();
    match fs::read(c.dir.join(name_str)) {
        Ok(bytes) => {
            complete_async(
                async_blk,
                KRAIT_STATUS_SUCCESS,
                Box::into_raw(Box::new(bytes)).cast(),
            );
            KRAIT_STATUS_SUCCESS
        }
        Err(_) => {
            complete_async(async_blk, KRAIT_STATUS_NOT_FOUND, ptr::null_mut());
            KRAIT_STATUS_NOT_FOUND
        }
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveReadBlobDataResult(
    async_blk: *mut KraitAsyncBlock,
    buffer: *mut u8,
    buffer_size: u64,
    out_read: *mut u64,
) -> i32 {
    if async_blk.is_null() || out_read.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if (*async_blk).result_ptr.is_null() {
        return (*async_blk).status;
    }
    let bytes_ref = &*(*async_blk).result_ptr.cast::<Vec<u8>>();
    *out_read = bytes_ref.len() as u64;
    if !bytes_ref.is_empty() && (buffer.is_null() || buffer_size < bytes_ref.len() as u64) {
        return krait_abi::KRAIT_STATUS_NO_MEMORY;
    }
    let bytes = Box::from_raw((*async_blk).result_ptr.cast::<Vec<u8>>());
    (*async_blk).result_ptr = ptr::null_mut();
    if !buffer.is_null() && !bytes.is_empty() {
        ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveGetRemainingQuotaAsync(
    provider: KraitGameSaveProviderHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut rem = 0i64;
    let hr = crate::XGameSaveGetRemainingQuota(provider, &mut rem);
    complete_async(async_blk, hr, Box::into_raw(Box::new(rem)).cast());
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveGetRemainingQuotaResult(
    async_blk: *mut KraitAsyncBlock,
    out_remaining: *mut i64,
) -> i32 {
    if async_blk.is_null() || out_remaining.is_null() || (*async_blk).result_ptr.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let rem = Box::from_raw((*async_blk).result_ptr.cast::<i64>());
    (*async_blk).result_ptr = ptr::null_mut();
    *out_remaining = *rem;
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveDeleteContainer(
    provider: KraitGameSaveProviderHandle,
    name: *const c_char,
) -> i32 {
    let Some(name_str) = is_safe_container_name(name) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if provider.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let p = &*provider.cast::<SaveProviderObj>();
    let target = p.root_dir.join(name_str);
    if !target.exists() {
        return KRAIT_STATUS_NOT_FOUND;
    }
    let _ = fs::remove_dir_all(&target);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveDeleteContainerAsync(
    provider: KraitGameSaveProviderHandle,
    name: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let hr = XGameSaveDeleteContainer(provider, name);
    complete_async(async_blk, hr, ptr::null_mut());
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveDeleteContainerResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveGetContainerInfo(
    provider: KraitGameSaveProviderHandle,
    name: *const c_char,
    out_info: *mut KraitGameSaveContainerInfo,
) -> i32 {
    let Some(name_str) = is_safe_container_name(name) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if provider.is_null() || out_info.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let p = &*provider.cast::<SaveProviderObj>();
    let path = p.root_dir.join(&name_str);
    if !path.is_dir() {
        return KRAIT_STATUS_NOT_FOUND;
    }
    let mut info = KraitGameSaveContainerInfo::default();
    copy_c_string(&mut info.name, &name_str);
    if let Ok(files) = fs::read_dir(&path) {
        for f in files.flatten() {
            if let Ok(meta) = f.path().metadata() {
                if meta.is_file() {
                    info.blob_count += 1;
                    info.total_size += meta.len();
                }
            }
        }
    }
    *out_info = info;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveEnumerateContainerInfoByName(
    provider: KraitGameSaveProviderHandle,
    prefix: *const c_char,
    out_items: *mut KraitGameSaveContainerInfo,
    max_items: u32,
    out_count: *mut u32,
) -> i32 {
    crate::XGameSaveEnumerateContainerInfo(provider, prefix, out_items, max_items, out_count)
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveEnumerateBlobInfoByName(
    container: KraitGameSaveContainerHandle,
    prefix: *const c_char,
    out_items: *mut KraitGameSaveBlobInfo,
    max_items: u32,
    out_count: *mut u32,
) -> i32 {
    crate::XGameSaveEnumerateBlobInfo(container, prefix, out_items, max_items, out_count)
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveFilesGetFolderWithUiAsync(
    _user: KraitUserHandle,
    _scid: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let dir = runtime_state()
        .lock()
        .unwrap()
        .save_root
        .join("gamesave_files");
    let _ = fs::create_dir_all(&dir);
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveFilesGetFolderWithUiResult(
    async_blk: *mut KraitAsyncBlock,
    folder_size: usize,
    folder: *mut c_char,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let dir = runtime_state()
        .lock()
        .unwrap()
        .save_root
        .join("gamesave_files");
    let _ = fs::create_dir_all(&dir);
    copy_cstr_out(folder, folder_size, &dir.to_string_lossy(), ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveFilesGetRemainingQuota(
    _user: KraitUserHandle,
    _scid: *const c_char,
    out_remaining: *mut i64,
) -> i32 {
    if out_remaining.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let dir = runtime_state()
        .lock()
        .unwrap()
        .save_root
        .join("gamesave_files");
    let used = dir_size_recursive(&dir) as i64;
    *out_remaining = (DEFAULT_SAVE_QUOTA - used).max(0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPersistentLocalStorageGetPathSize(out_size: *mut usize) -> i32 {
    if out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let dir = pls_root_dir();
    *out_size = dir.to_string_lossy().len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPersistentLocalStorageGetPath(
    path_size: usize,
    path: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    let dir = pls_root_dir();
    copy_cstr_out(path, path_size, &dir.to_string_lossy(), out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XPersistentLocalStorageGetSpaceInfo(out_info: *mut u64) -> i32 {
    if out_info.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let used = dir_size_recursive(&pls_root_dir());
    let avail = DEFAULT_PLS_QUOTA.saturating_sub(used);
    let fields = std::slice::from_raw_parts_mut(out_info, 4);
    fields[0] = avail;
    fields[1] = DEFAULT_PLS_QUOTA;
    fields[2] = used;
    fields[3] = 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPersistentLocalStoragePromptUserForSpaceAsync(
    _requested_bytes: u64,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPersistentLocalStoragePromptUserForSpaceResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}
