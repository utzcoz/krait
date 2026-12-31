// SPDX-License-Identifier: GPL-3.0-only

use crate::{Guid, E_INVALIDARG, E_NOINTERFACE, E_POINTER, IID_IUNKNOWN, S_OK};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct ResourceBacking {
    bytes: Box<[AtomicU8]>,
    mapped_count: AtomicU32,
    op_lock: Mutex<()>,
}

impl ResourceBacking {
    fn from_vec(v: Vec<u8>) -> Self {
        let bytes = v
            .into_iter()
            .map(AtomicU8::new)
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            bytes,
            mapped_count: AtomicU32::new(0),
            op_lock: Mutex::new(()),
        }
    }

    fn zeroed(len: usize) -> Self {
        let mut vec = Vec::with_capacity(len);
        vec.resize_with(len, || AtomicU8::new(0));
        Self {
            bytes: vec.into_boxed_slice(),
            mapped_count: AtomicU32::new(0),
            op_lock: Mutex::new(()),
        }
    }

    fn len(&self) -> usize {
        self.bytes.len()
    }

    fn is_mapped(&self) -> bool {
        self.mapped_count.load(Ordering::Acquire) > 0
    }

    fn as_mut_ptr(&self) -> *mut u8 {
        self.bytes.as_ptr() as *mut u8
    }

    fn fill_prefix(&self, value: u8, size: usize) {
        let n = size.min(self.bytes.len());
        for b in &self.bytes[..n] {
            b.store(value, Ordering::Relaxed);
        }
    }

    fn copy_from_slice_at(&self, offset: usize, src: &[u8]) {
        if offset >= self.bytes.len() {
            return;
        }
        let n = src.len().min(self.bytes.len() - offset);
        for (dst, &val) in self.bytes[offset..offset + n].iter().zip(src.iter()) {
            dst.store(val, Ordering::Relaxed);
        }
    }

    fn snapshot_range(&self, offset: usize, size: usize) -> Vec<u8> {
        if offset >= self.bytes.len() || size == 0 {
            return Vec::new();
        }
        let n = size.min(self.bytes.len() - offset);
        self.bytes[offset..offset + n]
            .iter()
            .map(|b| b.load(Ordering::Relaxed))
            .collect()
    }
}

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
pub const IID_ID3D11_SHADER: Guid = Guid::new(
    0xB11D_1105,
    0x4B52,
    0x4149,
    [0x80, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05],
);
pub const IID_ID3D11_COMMAND_LIST: Guid = Guid::new(
    0xB11D_1106,
    0x4B52,
    0x4149,
    [0x80, 0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x06],
);

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct D3D11XDeviceStats {
    pub textures_created: u64,
    pub shaders_created: u64,
    pub deferred_contexts_created: u64,
    pub cmd_lists_executed: u64,
    pub dma_copies: u64,
    pub waits_inserted: u64,
    pub cache_flushes: u64,
}

#[derive(Default)]
struct DeviceStatsAtomic {
    textures_created: AtomicU64,
    shaders_created: AtomicU64,
    deferred_contexts_created: AtomicU64,
    cmd_lists_executed: AtomicU64,
    dma_copies: AtomicU64,
    waits_inserted: AtomicU64,
    cache_flushes: AtomicU64,
}

impl DeviceStatsAtomic {
    fn snapshot(&self) -> D3D11XDeviceStats {
        D3D11XDeviceStats {
            textures_created: self.textures_created.load(Ordering::Relaxed),
            shaders_created: self.shaders_created.load(Ordering::Relaxed),
            deferred_contexts_created: self.deferred_contexts_created.load(Ordering::Relaxed),
            cmd_lists_executed: self.cmd_lists_executed.load(Ordering::Relaxed),
            dma_copies: self.dma_copies.load(Ordering::Relaxed),
            waits_inserted: self.waits_inserted.load(Ordering::Relaxed),
            cache_flushes: self.cache_flushes.load(Ordering::Relaxed),
        }
    }
}

#[derive(Clone)]
enum DeferredOp {
    DmaFill {
        dst: Arc<ResourceBacking>,
        value: u8,
        size: usize,
    },
    CopyResource {
        dst: Arc<ResourceBacking>,
        src: Arc<ResourceBacking>,
    },
    DmaCopy {
        dst: Arc<ResourceBacking>,
        dst_offset: usize,
        src: Arc<ResourceBacking>,
        src_offset: usize,
        size: usize,
    },
}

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
    pub CreateTexture2D: unsafe extern "win64" fn(
        *mut D3D11XObj,
        u32,
        u32,
        u32,
        *const u8,
        *mut *mut D3D11XObj,
    ) -> i32,
    pub CreateShaderObject:
        unsafe extern "win64" fn(*mut D3D11XObj, *const u8, usize, *mut *mut D3D11XObj) -> i32,
    pub CreateDeferredContext: unsafe extern "win64" fn(*mut D3D11XObj, *mut *mut D3D11XObj) -> i32,
}

#[repr(C)]
pub struct ID3D11ContextXVtbl {
    pub base: ID3D11BaseVtbl,
    pub MapResource: unsafe extern "win64" fn(*mut D3D11XObj, *mut D3D11XObj, *mut *mut u8) -> i32,
    pub UnmapResource: unsafe extern "win64" fn(*mut D3D11XObj, *mut D3D11XObj) -> i32,
    pub CopyResource:
        unsafe extern "win64" fn(*mut D3D11XObj, *mut D3D11XObj, *mut D3D11XObj) -> i32,
    pub DmaFill: unsafe extern "win64" fn(*mut D3D11XObj, *mut D3D11XObj, u8, usize) -> i32,
    pub FinishCommandList:
        unsafe extern "win64" fn(*mut D3D11XObj, u32, *mut *mut D3D11XObj) -> i32,
    pub ExecuteCommandList: unsafe extern "win64" fn(*mut D3D11XObj, *mut D3D11XObj, u32) -> i32,
    pub DmaCopy: unsafe extern "win64" fn(
        *mut D3D11XObj,
        *mut D3D11XObj,
        usize,
        *mut D3D11XObj,
        usize,
        usize,
    ) -> i32,
    pub InsertWaitUntilIdle: unsafe extern "win64" fn(*mut D3D11XObj) -> i32,
    pub FlushCpuCacheRange: unsafe extern "win64" fn(*mut D3D11XObj, *const c_void, usize) -> i32,
    pub SetFastSemantics: unsafe extern "win64" fn(*mut D3D11XObj, u32) -> i32,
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
    Shader,
    CommandList,
}

#[repr(C)]
pub struct D3D11XObj {
    pub vtbl: *const c_void,
    ref_count: AtomicU32,
    pub kind: D3D11XKind,
    backing: Arc<ResourceBacking>,
    placement_va: u64,
    frame_count: AtomicU64,
    stats: Arc<DeviceStatsAtomic>,
    is_deferred: bool,
    fast_semantics: AtomicBool,
    recorded_ops: Mutex<Vec<DeferredOp>>,
}

fn make_obj(
    vtbl: *const c_void,
    kind: D3D11XKind,
    backing: ResourceBacking,
    placement_va: u64,
    stats: Arc<DeviceStatsAtomic>,
    is_deferred: bool,
    recorded_ops: Vec<DeferredOp>,
) -> *mut D3D11XObj {
    Box::into_raw(Box::new(D3D11XObj {
        vtbl,
        ref_count: AtomicU32::new(1),
        kind,
        backing: Arc::new(backing),
        placement_va,
        frame_count: AtomicU64::new(0),
        stats,
        is_deferred,
        fast_semantics: AtomicBool::new(false),
        recorded_ops: Mutex::new(recorded_ops),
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
            D3D11XKind::Shader => id == IID_ID3D11_SHADER,
            D3D11XKind::CommandList => id == IID_ID3D11_COMMAND_LIST,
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
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        let _ = Box::from_raw(this);
        0
    } else {
        prev.saturating_sub(1)
    }
}

unsafe extern "win64" fn dev_create_buffer(
    this: *mut D3D11XObj,
    size: usize,
    init_data: *const u8,
    out_res: *mut *mut D3D11XObj,
) -> i32 {
    if out_res.is_null() || size > isize::MAX as usize {
        return E_INVALIDARG;
    }
    let stats = if this.is_null() {
        Arc::new(DeviceStatsAtomic::default())
    } else {
        Arc::clone(&(*this).stats)
    };
    let backing = if !init_data.is_null() && size > 0 {
        let slice = std::slice::from_raw_parts(init_data, size);
        ResourceBacking::from_vec(slice.to_vec())
    } else {
        ResourceBacking::zeroed(size)
    };
    *out_res = make_obj(
        &RES_VTBL as *const _ as *const c_void,
        D3D11XKind::Resource,
        backing,
        0,
        stats,
        false,
        Vec::new(),
    );
    S_OK
}

unsafe extern "win64" fn dev_create_placement_buffer(
    this: *mut D3D11XObj,
    size: usize,
    gpu_va: u64,
    out_res: *mut *mut D3D11XObj,
) -> i32 {
    if out_res.is_null() || size > isize::MAX as usize {
        return E_INVALIDARG;
    }
    let stats = if this.is_null() {
        Arc::new(DeviceStatsAtomic::default())
    } else {
        Arc::clone(&(*this).stats)
    };
    *out_res = make_obj(
        &RES_VTBL as *const _ as *const c_void,
        D3D11XKind::Resource,
        ResourceBacking::zeroed(size),
        gpu_va,
        stats,
        false,
        Vec::new(),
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

unsafe extern "win64" fn dev_create_texture2d(
    this: *mut D3D11XObj,
    width: u32,
    height: u32,
    bpp: u32,
    init_data: *const u8,
    out_res: *mut *mut D3D11XObj,
) -> i32 {
    if this.is_null() || out_res.is_null() || width == 0 || height == 0 || bpp == 0 {
        return E_INVALIDARG;
    }
    let Some(total) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(bpp as usize))
    else {
        return E_INVALIDARG;
    };
    if total > isize::MAX as usize {
        return E_INVALIDARG;
    }
    let backing = if !init_data.is_null() && total > 0 {
        let slice = std::slice::from_raw_parts(init_data, total);
        ResourceBacking::from_vec(slice.to_vec())
    } else {
        ResourceBacking::zeroed(total)
    };
    let dev = &*this;
    dev.stats.textures_created.fetch_add(1, Ordering::Relaxed);
    *out_res = make_obj(
        &RES_VTBL as *const _ as *const c_void,
        D3D11XKind::Resource,
        backing,
        0,
        Arc::clone(&dev.stats),
        false,
        Vec::new(),
    );
    S_OK
}

unsafe extern "win64" fn dev_create_shader_object(
    this: *mut D3D11XObj,
    bytecode: *const u8,
    bytecode_len: usize,
    out_shader: *mut *mut D3D11XObj,
) -> i32 {
    if this.is_null()
        || out_shader.is_null()
        || bytecode_len > isize::MAX as usize
        || (bytecode_len > 0 && bytecode.is_null())
    {
        return E_INVALIDARG;
    }
    let backing = if bytecode_len == 0 {
        ResourceBacking::zeroed(0)
    } else {
        ResourceBacking::from_vec(std::slice::from_raw_parts(bytecode, bytecode_len).to_vec())
    };
    let dev = &*this;
    dev.stats.shaders_created.fetch_add(1, Ordering::Relaxed);
    *out_shader = make_obj(
        &RES_VTBL as *const _ as *const c_void,
        D3D11XKind::Shader,
        backing,
        0,
        Arc::clone(&dev.stats),
        false,
        Vec::new(),
    );
    S_OK
}

unsafe extern "win64" fn dev_create_deferred_context(
    this: *mut D3D11XObj,
    out_ctx: *mut *mut D3D11XObj,
) -> i32 {
    if this.is_null() || out_ctx.is_null() {
        return E_POINTER;
    }
    let dev = &*this;
    dev.stats
        .deferred_contexts_created
        .fetch_add(1, Ordering::Relaxed);
    *out_ctx = make_obj(
        &CTX_VTBL as *const _ as *const c_void,
        D3D11XKind::Context,
        ResourceBacking::zeroed(0),
        0,
        Arc::clone(&dev.stats),
        true,
        Vec::new(),
    );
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
    let _guard = lock_or_recover(&r.backing.op_lock);
    r.backing.mapped_count.fetch_add(1, Ordering::AcqRel);
    *out_ptr = r.backing.as_mut_ptr();
    let _ = r.placement_va;
    S_OK
}

unsafe extern "win64" fn ctx_unmap(_this: *mut D3D11XObj, res: *mut D3D11XObj) -> i32 {
    if res.is_null() {
        return E_INVALIDARG;
    }
    let r = &*res;
    if r.backing
        .mapped_count
        .try_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_sub(1))
        .is_err()
    {
        return E_INVALIDARG;
    }
    S_OK
}

fn lock_pair<'a>(
    a: &'a Arc<ResourceBacking>,
    b: &'a Arc<ResourceBacking>,
) -> (MutexGuard<'a, ()>, Option<MutexGuard<'a, ()>>) {
    if Arc::ptr_eq(a, b) {
        (lock_or_recover(&a.op_lock), None)
    } else if (Arc::as_ptr(a) as usize) < (Arc::as_ptr(b) as usize) {
        let g1 = lock_or_recover(&a.op_lock);
        let g2 = lock_or_recover(&b.op_lock);
        (g1, Some(g2))
    } else {
        let g1 = lock_or_recover(&b.op_lock);
        let g2 = lock_or_recover(&a.op_lock);
        (g1, Some(g2))
    }
}

fn apply_deferred_op(op: &DeferredOp) -> bool {
    match op {
        DeferredOp::DmaFill { dst, value, size } => {
            let _g = lock_or_recover(&dst.op_lock);
            if dst.is_mapped() {
                return false;
            }
            dst.fill_prefix(*value, *size);
            true
        }
        DeferredOp::CopyResource { dst, src } => {
            if Arc::ptr_eq(dst, src) {
                return true;
            }
            let _guards = lock_pair(dst, src);
            if dst.is_mapped() || src.is_mapped() {
                return false;
            }
            let snap = src.snapshot_range(0, src.len());
            dst.copy_from_slice_at(0, &snap);
            true
        }
        DeferredOp::DmaCopy {
            dst,
            dst_offset,
            src,
            src_offset,
            size,
        } => {
            let _guards = lock_pair(dst, src);
            if dst.is_mapped() || src.is_mapped() {
                return false;
            }
            if *size == 0 {
                return true;
            }
            let snap = src.snapshot_range(*src_offset, *size);
            dst.copy_from_slice_at(*dst_offset, &snap);
            true
        }
    }
}

unsafe extern "win64" fn ctx_copy(
    this: *mut D3D11XObj,
    dst: *mut D3D11XObj,
    src: *mut D3D11XObj,
) -> i32 {
    if dst.is_null() || src.is_null() || dst == src {
        return E_INVALIDARG;
    }
    let op = DeferredOp::CopyResource {
        dst: Arc::clone(&(*dst).backing),
        src: Arc::clone(&(*src).backing),
    };
    if !this.is_null() && (*this).is_deferred {
        lock_or_recover(&(*this).recorded_ops).push(op);
        return S_OK;
    }
    if apply_deferred_op(&op) {
        S_OK
    } else {
        E_INVALIDARG
    }
}

unsafe extern "win64" fn ctx_dma_fill(
    this: *mut D3D11XObj,
    dst: *mut D3D11XObj,
    value: u8,
    size: usize,
) -> i32 {
    if dst.is_null() {
        return E_INVALIDARG;
    }
    let op = DeferredOp::DmaFill {
        dst: Arc::clone(&(*dst).backing),
        value,
        size,
    };
    if !this.is_null() && (*this).is_deferred {
        lock_or_recover(&(*this).recorded_ops).push(op);
        return S_OK;
    }
    if apply_deferred_op(&op) {
        S_OK
    } else {
        E_INVALIDARG
    }
}

unsafe extern "win64" fn ctx_finish_cmd_list(
    this: *mut D3D11XObj,
    _restore_state: u32,
    out_cmd_list: *mut *mut D3D11XObj,
) -> i32 {
    if this.is_null() || out_cmd_list.is_null() {
        return E_INVALIDARG;
    }
    let ctx = &*this;
    let ops = std::mem::take(&mut *lock_or_recover(&ctx.recorded_ops));
    *out_cmd_list = make_obj(
        &RES_VTBL as *const _ as *const c_void,
        D3D11XKind::CommandList,
        ResourceBacking::zeroed(0),
        0,
        Arc::clone(&ctx.stats),
        false,
        ops,
    );
    S_OK
}

unsafe extern "win64" fn ctx_execute_cmd_list(
    this: *mut D3D11XObj,
    cmd_list: *mut D3D11XObj,
    _restore_state: u32,
) -> i32 {
    if this.is_null() || cmd_list.is_null() {
        return E_INVALIDARG;
    }
    let cl = &*cmd_list;
    if cl.kind != D3D11XKind::CommandList {
        return E_INVALIDARG;
    }
    let ops = lock_or_recover(&cl.recorded_ops).clone();
    for op in &ops {
        let _ = apply_deferred_op(op);
    }
    (&*this)
        .stats
        .cmd_lists_executed
        .fetch_add(1, Ordering::Relaxed);
    S_OK
}

unsafe extern "win64" fn ctx_dma_copy(
    this: *mut D3D11XObj,
    dst: *mut D3D11XObj,
    dst_offset: usize,
    src: *mut D3D11XObj,
    src_offset: usize,
    size: usize,
) -> i32 {
    if dst.is_null() || src.is_null() {
        return E_INVALIDARG;
    }
    let op = DeferredOp::DmaCopy {
        dst: Arc::clone(&(*dst).backing),
        dst_offset,
        src: Arc::clone(&(*src).backing),
        src_offset,
        size,
    };
    if !this.is_null() {
        let ctx = &*this;
        ctx.stats.dma_copies.fetch_add(1, Ordering::Relaxed);
        if ctx.is_deferred {
            lock_or_recover(&ctx.recorded_ops).push(op);
            return S_OK;
        }
    }
    if apply_deferred_op(&op) {
        S_OK
    } else {
        E_INVALIDARG
    }
}

unsafe extern "win64" fn ctx_wait_until_idle(this: *mut D3D11XObj) -> i32 {
    if this.is_null() {
        return E_INVALIDARG;
    }
    (&*this)
        .stats
        .waits_inserted
        .fetch_add(1, Ordering::Relaxed);
    S_OK
}

unsafe extern "win64" fn ctx_flush_cache_range(
    this: *mut D3D11XObj,
    _addr: *const c_void,
    _size: usize,
) -> i32 {
    if this.is_null() {
        return E_INVALIDARG;
    }
    (&*this).stats.cache_flushes.fetch_add(1, Ordering::Relaxed);
    S_OK
}

unsafe extern "win64" fn ctx_set_fast_semantics(this: *mut D3D11XObj, enabled: u32) -> i32 {
    if this.is_null() {
        return E_INVALIDARG;
    }
    (*this)
        .fast_semantics
        .store(enabled != 0, Ordering::Relaxed);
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
    CreateTexture2D: dev_create_texture2d,
    CreateShaderObject: dev_create_shader_object,
    CreateDeferredContext: dev_create_deferred_context,
};

static CTX_VTBL: ID3D11ContextXVtbl = ID3D11ContextXVtbl {
    base: RES_BASE_VTBL,
    MapResource: ctx_map,
    UnmapResource: ctx_unmap,
    CopyResource: ctx_copy,
    DmaFill: ctx_dma_fill,
    FinishCommandList: ctx_finish_cmd_list,
    ExecuteCommandList: ctx_execute_cmd_list,
    DmaCopy: ctx_dma_copy,
    InsertWaitUntilIdle: ctx_wait_until_idle,
    FlushCpuCacheRange: ctx_flush_cache_range,
    SetFastSemantics: ctx_set_fast_semantics,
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
    let stats = Arc::new(DeviceStatsAtomic::default());
    *out_device = make_obj(
        &DEV_VTBL as *const _ as *const c_void,
        D3D11XKind::Device,
        ResourceBacking::zeroed(0),
        0,
        Arc::clone(&stats),
        false,
        Vec::new(),
    );
    *out_context = make_obj(
        &CTX_VTBL as *const _ as *const c_void,
        D3D11XKind::Context,
        ResourceBacking::zeroed(0),
        0,
        stats,
        false,
        Vec::new(),
    );
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XCreateDeviceXAndSwapChain(
    out_device: *mut *mut D3D11XObj,
    out_context: *mut *mut D3D11XObj,
    out_swapchain: *mut *mut D3D11XObj,
) -> i32 {
    if out_device.is_null() || out_context.is_null() || out_swapchain.is_null() {
        return E_POINTER;
    }
    let hr = D3D11XCreateDeviceX(out_device, out_context);
    if hr != S_OK {
        return hr;
    }
    let stats = Arc::clone(&(**out_device).stats);
    *out_swapchain = make_obj(
        &SC_VTBL as *const _ as *const c_void,
        D3D11XKind::SwapChain,
        ResourceBacking::zeroed(0),
        0,
        stats,
        false,
        Vec::new(),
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
        ResourceBacking::zeroed(0),
        0,
        Arc::new(DeviceStatsAtomic::default()),
        false,
        Vec::new(),
    );
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn D3D11XGetDeviceStats(
    device: *mut D3D11XObj,
    out_stats: *mut D3D11XDeviceStats,
) -> i32 {
    if device.is_null() || out_stats.is_null() {
        return E_INVALIDARG;
    }
    *out_stats = (*device).stats.snapshot();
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
