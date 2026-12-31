// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    Guid, CLASS_E_CLASSNOTAVAILABLE, E_INVALIDARG, E_NOINTERFACE, E_POINTER, IID_IUNKNOWN, S_OK,
};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub const CLSID_DXC_COMPILER: Guid = Guid::new(
    0x73E2_2D93,
    0xE6CE,
    0x47F3,
    [0xB5, 0xBF, 0xF0, 0x66, 0x4F, 0x39, 0xC1, 0xB0],
);
pub const CLSID_DXC_UTILS: Guid = Guid::new(
    0x6245_D6AF,
    0x66E0,
    0x48FD,
    [0x80, 0xB4, 0x4D, 0x27, 0x17, 0x96, 0x74, 0x8C],
);
pub const CLSID_DXC_VALIDATOR: Guid = Guid::new(
    0x8CA3_E215,
    0xF728,
    0x4CF3,
    [0x8C, 0xDD, 0x88, 0xAF, 0x91, 0x75, 0x87, 0xA1],
);
pub const CLSID_DXC_CONTAINER_REFLECTION: Guid = Guid::new(
    0xB9F5_4489,
    0x55B8,
    0x400C,
    [0xBA, 0x3A, 0x16, 0x75, 0xE4, 0x72, 0x8B, 0x91],
);
pub const IID_IDXC_BLOB: Guid = Guid::new(
    0x8BA5_FB08,
    0x5195,
    0x40E2,
    [0xAC, 0x58, 0x0D, 0x98, 0x9C, 0x3A, 0x01, 0x02],
);
pub const IID_IDXC_VALIDATOR: Guid = Guid::new(
    0xA6E8_2BD2,
    0x1FD7,
    0x4826,
    [0x98, 0x11, 0x28, 0x57, 0xE7, 0x97, 0xF4, 0x9A],
);
pub const IID_IDXC_CONTAINER_REFLECTION: Guid = Guid::new(
    0xD2C2_1B26,
    0x8350,
    0x4BDC,
    [0x97, 0x6A, 0x33, 0x1C, 0xE6, 0xF4, 0xC5, 0x4C],
);

#[repr(C)]
pub struct IDxcBlobVtbl {
    pub QueryInterface: unsafe extern "win64" fn(*mut DxcObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut DxcObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut DxcObj) -> u32,
    pub GetBufferPointer: unsafe extern "win64" fn(*mut DxcObj) -> *const c_void,
    pub GetBufferSize: unsafe extern "win64" fn(*mut DxcObj) -> usize,
}

#[repr(C)]
pub struct IDxcReflectionVtbl {
    pub QueryInterface: unsafe extern "win64" fn(*mut DxcObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut DxcObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut DxcObj) -> u32,
    pub Load: unsafe extern "win64" fn(*mut DxcObj, *const u8, usize) -> i32,
    pub GetPartCount: unsafe extern "win64" fn(*mut DxcObj, *mut u32) -> i32,
    pub GetPartKind: unsafe extern "win64" fn(*mut DxcObj, u32, *mut u32) -> i32,
    pub GetPartContent: unsafe extern "win64" fn(*mut DxcObj, u32, *mut *mut DxcObj) -> i32,
}

#[repr(C)]
pub struct DxcObj {
    pub vtbl: *const c_void,
    ref_count: AtomicU32,
    iid: Guid,
    data: Vec<u8>,
    parts: Mutex<Vec<(u32, Vec<u8>)>>,
}

fn parse_dxbc_parts(bytes: &[u8]) -> Option<Vec<(u32, Vec<u8>)>> {
    if bytes.len() < 32 || &bytes[0..4] != b"DXBC" {
        return None;
    }
    let part_count = u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]) as usize;
    let table_bytes = part_count.checked_mul(4)?;
    let table_end = 32usize.checked_add(table_bytes)?;
    if table_end > bytes.len() {
        return None;
    }
    let mut parts = Vec::with_capacity(part_count);
    for i in 0..part_count {
        let o = 32 + i * 4;
        let off = u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as usize;
        let hdr_end = off.checked_add(8)?;
        if hdr_end > bytes.len() {
            return None;
        }
        let kind = u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        let sz = u32::from_le_bytes([
            bytes[off + 4],
            bytes[off + 5],
            bytes[off + 6],
            bytes[off + 7],
        ]) as usize;
        let end = hdr_end.checked_add(sz)?;
        if end > bytes.len() {
            return None;
        }
        parts.push((kind, bytes[hdr_end..end].to_vec()));
    }
    Some(parts)
}

unsafe extern "win64" fn dxc_qi(
    this: *mut DxcObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if this.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let obj = &*this;
    if *riid == IID_IUNKNOWN || *riid == obj.iid {
        dxc_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn dxc_add_ref(this: *mut DxcObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let obj = &*this;
    obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn dxc_release(this: *mut DxcObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let obj = &*this;
    let prev = obj.ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        let _ = Box::from_raw(this);
        0
    } else {
        prev - 1
    }
}

unsafe extern "win64" fn blob_ptr(this: *mut DxcObj) -> *const c_void {
    let obj = &*this;
    obj.data.as_ptr().cast()
}

unsafe extern "win64" fn blob_size(this: *mut DxcObj) -> usize {
    let obj = &*this;
    obj.data.len()
}

static BLOB_VTBL: IDxcBlobVtbl = IDxcBlobVtbl {
    QueryInterface: dxc_qi,
    AddRef: dxc_add_ref,
    Release: dxc_release,
    GetBufferPointer: blob_ptr,
    GetBufferSize: blob_size,
};

unsafe extern "win64" fn refl_load(this: *mut DxcObj, data: *const u8, size: usize) -> i32 {
    if this.is_null() || data.is_null() || size > isize::MAX as usize {
        return E_INVALIDARG;
    }
    let slice = std::slice::from_raw_parts(data, size);
    let Some(parts) = parse_dxbc_parts(slice) else {
        return E_INVALIDARG;
    };
    *lock_or_recover(&(*this).parts) = parts;
    S_OK
}

unsafe extern "win64" fn refl_part_count(this: *mut DxcObj, out_count: *mut u32) -> i32 {
    if this.is_null() || out_count.is_null() {
        return E_INVALIDARG;
    }
    *out_count = lock_or_recover(&(*this).parts).len() as u32;
    S_OK
}

unsafe extern "win64" fn refl_part_kind(this: *mut DxcObj, idx: u32, out_kind: *mut u32) -> i32 {
    if this.is_null() || out_kind.is_null() {
        return E_INVALIDARG;
    }
    let parts = lock_or_recover(&(*this).parts);
    let Some((kind, _)) = parts.get(idx as usize) else {
        return E_INVALIDARG;
    };
    *out_kind = *kind;
    S_OK
}

unsafe extern "win64" fn refl_part_content(
    this: *mut DxcObj,
    idx: u32,
    out_blob: *mut *mut DxcObj,
) -> i32 {
    if this.is_null() || out_blob.is_null() {
        return E_INVALIDARG;
    }
    let bytes = {
        let parts = lock_or_recover(&(*this).parts);
        let Some((_, b)) = parts.get(idx as usize) else {
            return E_INVALIDARG;
        };
        b.clone()
    };
    *out_blob = Box::into_raw(Box::new(DxcObj {
        vtbl: &BLOB_VTBL as *const _ as *const c_void,
        ref_count: AtomicU32::new(1),
        iid: IID_IDXC_BLOB,
        data: bytes,
        parts: Mutex::new(Vec::new()),
    }));
    S_OK
}

static REFL_VTBL: IDxcReflectionVtbl = IDxcReflectionVtbl {
    QueryInterface: dxc_qi,
    AddRef: dxc_add_ref,
    Release: dxc_release,
    Load: refl_load,
    GetPartCount: refl_part_count,
    GetPartKind: refl_part_kind,
    GetPartContent: refl_part_content,
};

#[no_mangle]
pub unsafe extern "win64" fn DxcCreateInstance(
    rclsid: *const Guid,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    let req_iid = *riid;
    let clsid_is_refl = !rclsid.is_null() && *rclsid == CLSID_DXC_CONTAINER_REFLECTION;
    let clsid_is_blob = !rclsid.is_null() && *rclsid == IID_IDXC_BLOB;
    let (vtbl, iid) = if clsid_is_refl {
        if req_iid != IID_IDXC_CONTAINER_REFLECTION && req_iid != IID_IUNKNOWN {
            return E_NOINTERFACE;
        }
        (
            &REFL_VTBL as *const _ as *const c_void,
            IID_IDXC_CONTAINER_REFLECTION,
        )
    } else if rclsid.is_null() && req_iid == IID_IDXC_CONTAINER_REFLECTION {
        (
            &REFL_VTBL as *const _ as *const c_void,
            IID_IDXC_CONTAINER_REFLECTION,
        )
    } else if (rclsid.is_null() || clsid_is_blob) && req_iid == IID_IDXC_BLOB {
        (&BLOB_VTBL as *const _ as *const c_void, IID_IDXC_BLOB)
    } else {
        return CLASS_E_CLASSNOTAVAILABLE;
    };
    let obj = Box::into_raw(Box::new(DxcObj {
        vtbl,
        ref_count: AtomicU32::new(1),
        iid,
        data: Vec::new(),
        parts: Mutex::new(Vec::new()),
    }));
    *out_ppv = obj.cast();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn DxcCreateInstance2(
    _malloc: *mut c_void,
    rclsid: *const Guid,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    DxcCreateInstance(rclsid, riid, out_ppv)
}

#[no_mangle]
pub unsafe extern "win64" fn DxcCreateInstanceX(
    rclsid: *const Guid,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    DxcCreateInstance(rclsid, riid, out_ppv)
}
