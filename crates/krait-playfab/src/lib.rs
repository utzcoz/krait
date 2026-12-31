// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

pub mod core;
pub mod gamechat2;
pub mod gamesave;
pub mod multiplayer;
pub mod party;
pub mod services;

pub use core::*;
pub use gamechat2::*;
pub use gamesave::*;
pub use multiplayer::*;
pub use party::*;
pub use services::*;

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NO_MEMORY, KRAIT_STATUS_SUCCESS};
use krait_xgameruntime::{KraitAsyncBlock, XAsyncComplete};
use std::collections::HashMap;
use std::ffi::{c_char, CStr, CString};
use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub(crate) fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Heap-allocated slice owned via raw pointer so moving it never invalidates
/// previously derived raw pointers under aliasing rules.
pub(crate) struct RawSlice<T> {
    ptr: *mut T,
    len: usize,
}

unsafe impl<T: Send> Send for RawSlice<T> {}

impl<T> RawSlice<T> {
    pub(crate) fn from_vec(v: Vec<T>) -> Self {
        let boxed = v.into_boxed_slice();
        let len = boxed.len();
        let ptr = Box::into_raw(boxed).cast::<T>();
        Self { ptr, len }
    }

    pub(crate) fn as_ptr(&self) -> *const T {
        if self.len == 0 {
            ptr::null()
        } else {
            self.ptr.cast_const()
        }
    }

    pub(crate) fn as_mut_ptr(&self) -> *mut T {
        self.ptr
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }
}

impl<T> Drop for RawSlice<T> {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                drop(Box::from_raw(ptr::slice_from_raw_parts_mut(
                    self.ptr, self.len,
                )));
            }
        }
    }
}

/// Heap-allocated NUL-terminated C string owned via raw pointer so moving it
/// never invalidates previously derived `*const c_char` pointers.
pub(crate) struct RawCString(*mut c_char);

unsafe impl Send for RawCString {}

impl RawCString {
    pub(crate) fn from_str_lossy(s: &str) -> Self {
        Self(make_c_string(s).into_raw())
    }

    pub(crate) fn from_cstring(s: CString) -> Self {
        Self(s.into_raw())
    }

    pub(crate) fn as_ptr(&self) -> *const c_char {
        self.0.cast_const()
    }
}

impl Drop for RawCString {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                drop(CString::from_raw(self.0));
            }
        }
    }
}

pub(crate) fn alloc_token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0x7000);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) unsafe fn cstr_to_string(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    CStr::from_ptr(p).to_string_lossy().into_owned()
}

pub(crate) unsafe fn copy_cstr(dst: *mut c_char, dst_size: usize, src: &str) -> i32 {
    if dst.is_null() || dst_size == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let bytes = src.as_bytes();
    if bytes.len() + 1 > dst_size {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast::<u8>(), bytes.len());
    *dst.add(bytes.len()) = 0;
    KRAIT_STATUS_SUCCESS
}

pub(crate) fn make_c_string(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_else(|_| CString::new("").unwrap())
}

pub(crate) unsafe fn complete_ok(async_blk: *mut KraitAsyncBlock, result_size: usize) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    XAsyncComplete(async_blk, KRAIT_STATUS_SUCCESS, result_size);
    KRAIT_STATUS_SUCCESS
}

pub(crate) fn playfab_save_dir(subdir: &str) -> PathBuf {
    let base = std::env::var_os("KRAIT_SAVE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("krait_saves"));
    let dir = base.join(subdir);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub(crate) fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn save_kv_json(subdir: &str, filename: &str, map: &HashMap<String, String>) {
    let path = playfab_save_dir(subdir).join(filename);
    let mut buf = String::from("{\n");
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    for (i, k) in keys.iter().enumerate() {
        let comma = if i + 1 < keys.len() { "," } else { "" };
        buf.push_str(&format!(
            "  \"{}\": \"{}\"{}\n",
            json_escape(k),
            json_escape(&map[*k]),
            comma
        ));
    }
    buf.push_str("}\n");
    let _ = fs::write(path, buf);
}

fn json_unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn load_kv_json(subdir: &str, filename: &str) -> HashMap<String, String> {
    let path = playfab_save_dir(subdir).join(filename);
    let Ok(text) = fs::read_to_string(path) else {
        return HashMap::new();
    };
    let mut map = HashMap::new();
    for line in text.lines() {
        let t = line.trim().trim_end_matches(',');
        if let Some((k_raw, v_raw)) = t.split_once(':') {
            let k = json_unescape(k_raw.trim().trim_matches('"'));
            let v = json_unescape(v_raw.trim().trim_matches('"'));
            if !k.is_empty() {
                map.insert(k, v);
            }
        }
    }
    map
}

pub(crate) unsafe fn write_json_result(async_blk: *mut KraitAsyncBlock, json: &str) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let bytes = make_c_string(json).into_bytes_with_nul();
    let len = bytes.len();
    (*async_blk).result_ptr = Box::into_raw(Box::new(bytes)).cast();
    complete_ok(async_blk, len)
}

pub(crate) unsafe fn read_json_result_size(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = if (*async_blk).result_ptr.is_null() {
        3 // "{}\0"
    } else {
        (&*(*async_blk).result_ptr.cast::<Vec<u8>>()).len()
    };
    KRAIT_STATUS_SUCCESS
}

pub(crate) unsafe fn read_json_result(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let len = if (*async_blk).result_ptr.is_null() {
        3 // "{}\0"
    } else {
        (&*(*async_blk).result_ptr.cast::<Vec<u8>>()).len()
    };
    if !out_used.is_null() {
        *out_used = len;
    }
    if buf.is_null() || buf_size < len {
        return KRAIT_STATUS_NO_MEMORY;
    }
    let bytes = if (*async_blk).result_ptr.is_null() {
        b"{}\0".to_vec()
    } else {
        let b = Box::from_raw((*async_blk).result_ptr.cast::<Vec<u8>>());
        (*async_blk).result_ptr = ptr::null_mut();
        *b
    };
    ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
    KRAIT_STATUS_SUCCESS
}
