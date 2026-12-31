// SPDX-License-Identifier: GPL-3.0-only

use crate::S_OK;
use std::ffi::c_void;
use std::ptr;

#[no_mangle]
pub unsafe extern "win64" fn KraitAppCrtInit(_module: *mut c_void) -> i32 {
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn KraitAppCrtTerminate(_flags: u32) -> i32 {
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn KraitAppCrtAlloc(bytes: usize) -> *mut c_void {
    if bytes == 0 {
        return ptr::null_mut();
    }
    let layout = match std::alloc::Layout::from_size_align(bytes, 16) {
        Ok(l) => l,
        Err(_) => return ptr::null_mut(),
    };
    std::alloc::alloc_zeroed(layout).cast()
}

#[no_mangle]
pub unsafe extern "win64" fn KraitAppCrtFree(ptr_val: *mut c_void, bytes: usize) {
    if ptr_val.is_null() || bytes == 0 {
        return;
    }
    if let Ok(layout) = std::alloc::Layout::from_size_align(bytes, 16) {
        std::alloc::dealloc(ptr_val.cast(), layout);
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitAppCrtGetAbiVersion() -> u32 {
    140
}
