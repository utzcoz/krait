// SPDX-License-Identifier: GPL-3.0-only

use crate::{Guid, E_INVALIDARG, E_NOINTERFACE, E_POINTER, IID_IUNKNOWN, S_OK};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

pub const IID_ID3D11_DEVICE_X: Guid = Guid::new(
    0xB11D_1101,
    0x4B52,
    0x4149,
    [0x80, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01],
);
pub const IID_ID3D11_DEVICE_CONTEXT_X: Guid = Guid::new(
    0xB11D_1102,
    0x4B52,
    0x4149,
    [0x80, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02],
);
pub const IID_IDXGI_SWAP_CHAIN_X: Guid = Guid::new(
    0xB11D_1103,
    0x4B52,
    0x4149,
    [0x80, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03],
);
pub const IID_ID3D11_RESOURCE: Guid = Guid::new(
    0xB11D_1104,
    0x4B52,
    0x4149,
    [0x80, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04],
);

#[repr(C)]
pub struct ID3D11BaseVtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut D3D11XObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut D3D11XObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut D3D11XObj) -> u32,
}

#[repr(C)]
pub struct ID3D11DeviceXVtbl {
    pub base: ID3D11BaseVtbl,
    pub CreateBuffer:
        unsafe extern "win64" fn(*mut D3D11XObj, usize, *const u8, *mut *mut D3D11XObj) -> i32,
    pub CreatePlacementBuffer:
        unsafe extern "win64" fn(*mut D3D11XObj, usize, u64, *mut *mut D3D11XObj) -> i32,
    pub GetDeviceRemovedReason: unsafe extern "win64" fn(*mut D3D11XObj) -> i32,
    pub GetEsramBudget: unsafe extern "win64" fn(*mut D3D11XObj, *mut u64) -> i32,
}

#[repr(C)]
pub struct ID3D11ContextXVtbl {
    pub base: ID3D11BaseVtbl,
    pub MapResource: unsafe extern "win64" fn(*mut D3D11XObj, *mut D3D11XObj, *mut *mut u8) -> i32,
    pub UnmapResource: unsafe extern "win64" fn(*mut D3D11XObj, *mut D3D11XObj) -> i32,
    pub CopyResource:
        unsafe extern "win64" fn(*mut D3D11XObj, *mut D3D11XObj, *mut D3D11XObj) -> i32,
    pub DmaFill: unsafe extern "win64" fn(*mut D3D11XObj, *mut D3D11XObj, u8, usize) -> i32,
}

#[repr(C)]
pub struct IDXGISwapChainXVtbl {
    pub base: ID3D11BaseVtbl,
    pub PresentX: unsafe extern "win64" fn(*mut D3D11XObj, u32, u32) -> i32,
    pub GetFrameCount: unsafe extern "win64" fn(*mut D3D11XObj) -> u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum D3D11XKind {
    Device,
    Context,
    SwapChain,
    Resource,
}

#[repr(C)]
pub struct D3D11XObj {
    pub vtbl: *const c_void,
    ref_count: AtomicU32,
    pub kind: D3D11XKind,
    data: Mutex<Vec<u8>>,
    placement_va: u64,
    frame_count: AtomicU64,
}

fn make_obj(
    vtbl: *const c_void,
    kind: D3D11XKind,
    bytes: Vec<u8>,
    placement_va: u64,
) -> *mut D3D11XObj {
    Box::into_raw(Box::new(D3D11XObj {
        vtbl,
        ref_count: AtomicU32::new(1),
        kind,
        data: Mutex::new(bytes),
        placement_va,
        frame_count: AtomicU64::new(0),
    }))
}

unsafe extern "win64" fn d11_qi(
    this: *mut D3D11XObj,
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
    let id = *riid;
    let ok = id == IID_IUNKNOWN
        || match obj.kind {
            D3D11XKind::Device => id == IID_ID3D11_DEVICE_X,
            D3D11XKind::Context => id == IID_ID3D11_DEVICE_CONTEXT_X,
            D3D11XKind::SwapChain => id == IID_IDXGI_SWAP_CHAIN_X,
            D3D11XKind::Resource => id == IID_ID3D11_RESOURCE,
        };
    if ok {
        d11_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn d11_add_ref(this: *mut D3D11XObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let obj = &*this;
    obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn d11_release(this: *mut D3D11XObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let obj = &*this;
    if obj.ref_count.fetch_sub(1, Ordering::AcqRel) == 1 {
        let _ = Box::from_raw(this);
        0
    } else {
        obj.ref_count.load(Ordering::Relaxed)
    }
}

unsafe extern "win64" fn dev_create_buffer(
    _this: *mut D3D11XObj,
    size: usize,
    init_data: *const u8,
    out_res: *mut *mut D3D11XObj,
) -> i32 {
    if out_res.is_null() {
        return E_POINTER;
    }
    let mut buf = vec![0u8; size];
    if !init_data.is_null() && size > 0 {
        std::ptr::copy_nonoverlapping(init_data, buf.as_mut_ptr(), size);
    }
    *out_res = make_obj(
        &RES_VTBL as *const _ as *const c_void,
        D3D11XKind::Resource,
        buf,
        0,
    );
    S_OK
}

unsafe extern "win64" fn dev_create_placement_buffer(
    _this: *mut D3D11XObj,
    size: usize,
    gpu_va: u64,
    out_res: *mut *mut D3D11XObj,
) -> i32 {
    if out_res.is_null() {
        return E_POINTER;
    }
    *out_res = make_obj(
        &RES_VTBL as *const _ as *const c_void,
        D3D11XKind::Resource,
        vec![0u8; size],
        gpu_va,
    );
    S_OK
}

unsafe extern "win64" fn dev_removed_reason(_this: *mut D3D11XObj) -> i32 {
    S_OK
}

unsafe extern "win64" fn dev_esram_budget(_this: *mut D3D11XObj, out_bytes: *mut u64) -> i32 {
    if out_bytes.is_null() {
        return E_POINTER;
    }
    *out_bytes = 32 * 1024 * 1024;
    S_OK
}

unsafe extern "win64" fn ctx_map(
    _this: *mut D3D11XObj,
    res: *mut D3D11XObj,
    out_ptr: *mut *mut u8,
) -> i32 {
    if res.is_null() || out_ptr.is_null() {
        return E_INVALIDARG;
    }
    let r = &*res;
    let mut guard = r.data.lock().unwrap();
    *out_ptr = guard.as_mut_ptr();
    let _ = r.placement_va;
    S_OK
}

unsafe extern "win64" fn ctx_unmap(_this: *mut D3D11XObj, res: *mut D3D11XObj) -> i32 {
    if res.is_null() {
        return E_INVALIDARG;
    }
    S_OK
}

unsafe extern "win64" fn ctx_copy(
    _this: *mut D3D11XObj,
    dst: *mut D3D11XObj,
    src: *mut D3D11XObj,
) -> i32 {
    if dst.is_null() || src.is_null() || dst == src {
        return E_INVALIDARG;
    }
    let s = &*src;
    let d = &*dst;
    let src_bytes = s.data.lock().unwrap().clone();
    let mut dst_bytes = d.data.lock().unwrap();
    let n = src_bytes.len().min(dst_bytes.len());
    dst_bytes[..n].copy_from_slice(&src_bytes[..n]);
    S_OK
}

unsafe extern "win64" fn ctx_dma_fill(
    _this: *mut D3D11XObj,
    dst: *mut D3D11XObj,
    value: u8,
    size: usize,
) -> i32 {
    if dst.is_null() {
        return E_INVALIDARG;
    }
    let d = &*dst;
    let mut buf = d.data.lock().unwrap();
    let n = size.min(buf.len());
    buf[..n].fill(value);
    S_OK
}

unsafe extern "win64" fn sc_present(this: *mut D3D11XObj, _sync: u32, _flags: u32) -> i32 {
    if this.is_null() {
        return E_INVALIDARG;
    }
    let obj = &*this;
    obj.frame_count.fetch_add(1, Ordering::Relaxed);
    S_OK
}

unsafe extern "win64" fn sc_frame_count(this: *mut D3D11XObj) -> u64 {
    if this.is_null() {
        return 0;
    }
    let obj = &*this;
    obj.frame_count.load(Ordering::Relaxed)
}

const RES_BASE_VTBL: ID3D11BaseVtbl = ID3D11BaseVtbl {
    QueryInterface: d11_qi,
    AddRef: d11_add_ref,
    Release: d11_release,
};

static RES_VTBL: ID3D11BaseVtbl = RES_BASE_VTBL;

static DEV_VTBL: ID3D11DeviceXVtbl = ID3D11DeviceXVtbl {
    base: RES_BASE_VTBL,
    CreateBuffer: dev_create_buffer,
    CreatePlacementBuffer: dev_create_placement_buffer,
    GetDeviceRemovedReason: dev_removed_reason,
    GetEsramBudget: dev_esram_budget,
};

static CTX_VTBL: ID3D11ContextXVtbl = ID3D11ContextXVtbl {
    base: RES_BASE_VTBL,
    MapResource: ctx_map,
    UnmapResource: ctx_unmap,
    CopyResource: ctx_copy,
    DmaFill: ctx_dma_fill,
};

static SC_VTBL: IDXGISwapChainXVtbl = IDXGISwapChainXVtbl {
    base: RES_BASE_VTBL,
    PresentX: sc_present,
    GetFrameCount: sc_frame_count,
};

#[no_mangle]
pub unsafe extern "win64" fn D3D11XCreateDeviceX(
    out_device: *mut *mut D3D11XObj,
    out_context: *mut *mut D3D11XObj,
) -> i32 {
    if out_device.is_null() || out_context.is_null() {
        return E_POINTER;
    }
    *out_device = make_obj(
        &DEV_VTBL as *const _ as *const c_void,
        D3D11XKind::Device,
        Vec::new(),
        0,
    );
    *out_context = make_obj(
        &CTX_VTBL as *const _ as *const c_void,
        D3D11XKind::Context,
        Vec::new(),
        0,
    );
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XCreateDeviceXAndSwapChain(
    out_device: *mut *mut D3D11XObj,
    out_context: *mut *mut D3D11XObj,
    out_swapchain: *mut *mut D3D11XObj,
) -> i32 {
    if out_swapchain.is_null() {
        return E_POINTER;
    }
    let hr = D3D11XCreateDeviceX(out_device, out_context);
    if hr != S_OK {
        return hr;
    }
    *out_swapchain = make_obj(
        &SC_VTBL as *const _ as *const c_void,
        D3D11XKind::SwapChain,
        Vec::new(),
        0,
    );
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XCreateComputeContextX(out_ctx: *mut *mut D3D11XObj) -> i32 {
    if out_ctx.is_null() {
        return E_POINTER;
    }
    *out_ctx = make_obj(
        &CTX_VTBL as *const _ as *const c_void,
        D3D11XKind::Context,
        Vec::new(),
        0,
    );
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XCreateFastSemanticsDevice(
    out_device: *mut *mut D3D11XObj,
    out_context: *mut *mut D3D11XObj,
) -> i32 {
    D3D11XCreateDeviceX(out_device, out_context)
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XCreateDmaEngineContext(out_ctx: *mut *mut D3D11XObj) -> i32 {
    D3D11XCreateComputeContextX(out_ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XCreateGraphicsContextX(out_ctx: *mut *mut D3D11XObj) -> i32 {
    D3D11XCreateComputeContextX(out_ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XCreatePerformanceContextX(out_ctx: *mut *mut D3D11XObj) -> i32 {
    D3D11XCreateComputeContextX(out_ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XGetDeviceRemovedReason(_device: *mut D3D11XObj) -> i32 {
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XQueryInterface(
    obj: *mut D3D11XObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    d11_qi(obj, riid, out_ppv)
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XAddRef(obj: *mut D3D11XObj) -> u32 {
    d11_add_ref(obj)
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XRelease(obj: *mut D3D11XObj) -> u32 {
    d11_release(obj)
}
