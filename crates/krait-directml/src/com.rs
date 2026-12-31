// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::ops::{compute_tensor_byte_size, execute_operator_cpu};
use crate::types::*;
use crate::vulkan_compute::{
    set_last_dispatch_backend, try_dispatch_elementwise_vulkan, DML_DISPATCH_BACKEND_CPU,
    DML_DISPATCH_BACKEND_VULKAN_COMPUTE,
};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct ObjectMeta {
    name: String,
    private_data: HashMap<[u8; 16], Vec<u8>>,
}

#[derive(Clone, Copy)]
struct RawPtr(usize);

fn guid_key(g: &Guid) -> [u8; 16] {
    let mut k = [0u8; 16];
    k[0..4].copy_from_slice(&g.data1.to_le_bytes());
    k[4..6].copy_from_slice(&g.data2.to_le_bytes());
    k[6..8].copy_from_slice(&g.data3.to_le_bytes());
    k[8..16].copy_from_slice(&g.data4);
    k
}

#[repr(C)]
pub struct IDmlObjectVtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut DmlComObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut DmlComObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut DmlComObj) -> u32,
    pub GetPrivateData:
        unsafe extern "win64" fn(*mut DmlComObj, *const Guid, *mut u32, *mut c_void) -> i32,
    pub SetPrivateData:
        unsafe extern "win64" fn(*mut DmlComObj, *const Guid, u32, *const c_void) -> i32,
    pub SetName: unsafe extern "win64" fn(*mut DmlComObj, *const u16) -> i32,
}

#[repr(C)]
pub struct IDmlDeviceVtbl {
    pub base: IDmlObjectVtbl,
    pub CheckFeatureSupport:
        unsafe extern "win64" fn(*mut DmlComObj, u32, u32, *const c_void, u32, *mut c_void) -> i32,
    pub CreateOperator: unsafe extern "win64" fn(
        *mut DmlComObj,
        *const DmlOperatorDesc,
        *const Guid,
        *mut *mut c_void,
    ) -> i32,
    pub CompileOperator: unsafe extern "win64" fn(
        *mut DmlComObj,
        *mut DmlComObj,
        u32,
        *const Guid,
        *mut *mut c_void,
    ) -> i32,
    pub CompileGraph: unsafe extern "win64" fn(
        *mut DmlComObj,
        *const DmlOperatorDesc,
        u32,
        *const Guid,
        *mut *mut c_void,
    ) -> i32,
    pub CreateOperatorInitializer: unsafe extern "win64" fn(
        *mut DmlComObj,
        u32,
        *const *mut DmlComObj,
        *const Guid,
        *mut *mut c_void,
    ) -> i32,
    pub CreateCommandRecorder:
        unsafe extern "win64" fn(*mut DmlComObj, *const Guid, *mut *mut c_void) -> i32,
    pub CreateBindingTable:
        unsafe extern "win64" fn(*mut DmlComObj, *const Guid, *mut *mut c_void) -> i32,
    pub Evict: unsafe extern "win64" fn(*mut DmlComObj, u32, *const *mut DmlComObj) -> i32,
    pub MakeResident: unsafe extern "win64" fn(*mut DmlComObj, u32, *const *mut DmlComObj) -> i32,
    pub GetDeviceRemovedReason: unsafe extern "win64" fn(*mut DmlComObj) -> i32,
    pub GetParentDevice:
        unsafe extern "win64" fn(*mut DmlComObj, *const Guid, *mut *mut c_void) -> i32,
}

#[repr(C)]
pub struct IDmlDeviceChildVtbl {
    pub base: IDmlObjectVtbl,
    pub GetDevice: unsafe extern "win64" fn(*mut DmlComObj, *const Guid, *mut *mut c_void) -> i32,
}

#[repr(C)]
pub struct IDmlDispatchableVtbl {
    pub base: IDmlDeviceChildVtbl,
    pub GetBindingProperties: unsafe extern "win64" fn(*mut DmlComObj, *mut DmlBindingProperties),
}

#[repr(C)]
pub struct IDmlBindingTableVtbl {
    pub base: IDmlDeviceChildVtbl,
    pub BindInputs: unsafe extern "win64" fn(*mut DmlComObj, u32, *const DmlBufferBinding) -> i32,
    pub BindOutputs: unsafe extern "win64" fn(*mut DmlComObj, u32, *const DmlBufferBinding) -> i32,
    pub BindTemporaryResource:
        unsafe extern "win64" fn(*mut DmlComObj, *const DmlBufferBinding) -> i32,
    pub BindPersistentResource:
        unsafe extern "win64" fn(*mut DmlComObj, *const DmlBufferBinding) -> i32,
    pub Reset: unsafe extern "win64" fn(*mut DmlComObj) -> i32,
}

#[repr(C)]
pub struct IDmlCommandRecorderVtbl {
    pub base: IDmlDeviceChildVtbl,
    pub RecordDispatch: unsafe extern "win64" fn(
        *mut DmlComObj,
        *mut c_void,
        *mut DmlComObj,
        *mut DmlComObj,
    ) -> i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DmlObjectKind {
    Device,
    Operator,
    CompiledOperator,
    Initializer,
    BindingTable,
    CommandRecorder,
    DebugDevice,
}

#[derive(Default)]
struct BindingState {
    inputs: Vec<DmlBufferBinding>,
    outputs: Vec<DmlBufferBinding>,
    temp: DmlBufferBinding,
    persistent: DmlBufferBinding,
}

#[repr(C)]
pub struct DmlComObj {
    pub vtbl: *const c_void,
    ref_count: AtomicU32,
    pub kind: DmlObjectKind,
    feature_level: u32,
    meta: Mutex<ObjectMeta>,
    op_desc: Option<DmlOperatorDesc>,
    bindings: Mutex<BindingState>,
    parent_device: RawPtr,
}

unsafe fn alloc_obj(
    vtbl: *const c_void,
    kind: DmlObjectKind,
    feature_level: u32,
    op_desc: Option<DmlOperatorDesc>,
    parent: *mut DmlComObj,
) -> *mut DmlComObj {
    if !parent.is_null() {
        dml_add_ref(parent);
    }
    Box::into_raw(Box::new(DmlComObj {
        vtbl,
        ref_count: AtomicU32::new(1),
        kind,
        feature_level,
        meta: Mutex::new(ObjectMeta::default()),
        op_desc,
        bindings: Mutex::new(BindingState::default()),
        parent_device: RawPtr(parent as usize),
    }))
}

unsafe extern "win64" fn dml_qi(
    this: *mut DmlComObj,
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
    let matches = id == IID_IUNKNOWN
        || id == IID_IDML_OBJECT
        || match obj.kind {
            DmlObjectKind::Device => id == IID_IDML_DEVICE || id == IID_IDML_DEVICE1,
            DmlObjectKind::Operator => id == IID_IDML_DEVICE_CHILD || id == IID_IDML_OPERATOR,
            DmlObjectKind::CompiledOperator => {
                id == IID_IDML_DEVICE_CHILD
                    || id == IID_IDML_PAGEABLE
                    || id == IID_IDML_COMPILED_OPERATOR
            }
            DmlObjectKind::Initializer => {
                id == IID_IDML_DEVICE_CHILD
                    || id == IID_IDML_PAGEABLE
                    || id == IID_IDML_OPERATOR_INITIALIZER
            }
            DmlObjectKind::BindingTable => {
                id == IID_IDML_DEVICE_CHILD || id == IID_IDML_BINDING_TABLE
            }
            DmlObjectKind::CommandRecorder => {
                id == IID_IDML_DEVICE_CHILD || id == IID_IDML_COMMAND_RECORDER
            }
            DmlObjectKind::DebugDevice => id == IID_IDML_DEBUG_DEVICE,
        };
    if matches {
        dml_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn dml_add_ref(this: *mut DmlComObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let obj = &*this;
    obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn dml_release(this: *mut DmlComObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let obj = &*this;
    let mut cur = obj.ref_count.load(Ordering::Acquire);
    loop {
        if cur == 0 {
            return 0;
        }
        match obj
            .ref_count
            .compare_exchange_weak(cur, cur - 1, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => {
                let rem = cur - 1;
                if rem == 0 {
                    let parent = obj.parent_device.0 as *mut DmlComObj;
                    let _ = Box::from_raw(this);
                    if !parent.is_null() {
                        dml_release(parent);
                    }
                }
                return rem;
            }
            Err(next) => cur = next,
        }
    }
}

unsafe extern "win64" fn dml_get_private_data(
    this: *mut DmlComObj,
    guid: *const Guid,
    data_size: *mut u32,
    data: *mut c_void,
) -> i32 {
    if this.is_null() || guid.is_null() || data_size.is_null() {
        return E_INVALIDARG;
    }
    let obj = &*this;
    let meta = lock_or_recover(&obj.meta);
    let Some(bytes) = meta.private_data.get(&guid_key(&*guid)) else {
        return DXGI_ERROR_NOT_FOUND;
    };
    let cap = *data_size as usize;
    *data_size = bytes.len() as u32;
    if !data.is_null() {
        if cap < bytes.len() {
            return DXGI_ERROR_MORE_DATA;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast::<u8>(), bytes.len());
    }
    S_OK
}

unsafe extern "win64" fn dml_set_private_data(
    this: *mut DmlComObj,
    guid: *const Guid,
    data_size: u32,
    data: *const c_void,
) -> i32 {
    if this.is_null() || guid.is_null() || (data_size > 0 && data.is_null()) {
        return E_INVALIDARG;
    }
    let obj = &*this;
    let mut meta = lock_or_recover(&obj.meta);
    if data_size == 0 {
        meta.private_data.remove(&guid_key(&*guid));
    } else {
        let slice = std::slice::from_raw_parts(data.cast::<u8>(), data_size as usize);
        meta.private_data.insert(guid_key(&*guid), slice.to_vec());
    }
    S_OK
}

unsafe extern "win64" fn dml_set_name(this: *mut DmlComObj, name: *const u16) -> i32 {
    if this.is_null() {
        return E_INVALIDARG;
    }
    let mut text = String::new();
    if !name.is_null() {
        let mut len = 0usize;
        while len < 1024 && *name.add(len) != 0 {
            len += 1;
        }
        text = String::from_utf16_lossy(std::slice::from_raw_parts(name, len));
    }
    let obj = &*this;
    lock_or_recover(&obj.meta).name = text;
    S_OK
}

pub unsafe fn dml_object_name(obj: *const DmlComObj) -> String {
    if obj.is_null() {
        return String::new();
    }
    lock_or_recover(&(*obj).meta).name.clone()
}

unsafe extern "win64" fn dml_get_device(
    this: *mut DmlComObj,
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
    let parent = (*this).parent_device.0 as *mut DmlComObj;
    if parent.is_null() {
        return E_NOINTERFACE;
    }
    dml_qi(parent, riid, out_ppv)
}

const BASE_OBJ_VTBL: IDmlObjectVtbl = IDmlObjectVtbl {
    QueryInterface: dml_qi,
    AddRef: dml_add_ref,
    Release: dml_release,
    GetPrivateData: dml_get_private_data,
    SetPrivateData: dml_set_private_data,
    SetName: dml_set_name,
};

const DEVICE_CHILD_VTBL: IDmlDeviceChildVtbl = IDmlDeviceChildVtbl {
    base: BASE_OBJ_VTBL,
    GetDevice: dml_get_device,
};

static OPERATOR_VTBL: IDmlDeviceChildVtbl = DEVICE_CHILD_VTBL;

unsafe extern "win64" fn dml_check_feature_support(
    this: *mut DmlComObj,
    feature: u32,
    query_size: u32,
    query_data: *const c_void,
    support_size: u32,
    support_data: *mut c_void,
) -> i32 {
    if this.is_null() || support_data.is_null() {
        return E_INVALIDARG;
    }
    let obj = &*this;
    match feature {
        DML_FEATURE_FEATURE_LEVELS => {
            if (support_size as usize) < core::mem::size_of::<DmlFeatureDataFeatureLevels>() {
                return E_INVALIDARG;
            }
            let out = &mut *(support_data as *mut DmlFeatureDataFeatureLevels);
            out.max_supported_feature_level = obj.feature_level.max(DML_FEATURE_LEVEL_6_2);
            S_OK
        }
        DML_FEATURE_TENSOR_DATA_TYPE_SUPPORT => {
            if query_data.is_null()
                || (query_size as usize)
                    < core::mem::size_of::<DmlFeatureQueryTensorDataTypeSupport>()
                || (support_size as usize)
                    < core::mem::size_of::<DmlFeatureDataTensorDataTypeSupport>()
            {
                return E_INVALIDARG;
            }
            let q = &*(query_data as *const DmlFeatureQueryTensorDataTypeSupport);
            let out = &mut *(support_data as *mut DmlFeatureDataTensorDataTypeSupport);
            out.is_supported = u32::from((1..=11).contains(&q.data_type));
            S_OK
        }
        _ => E_INVALIDARG,
    }
}

unsafe extern "win64" fn dml_create_operator(
    this: *mut DmlComObj,
    desc: *const DmlOperatorDesc,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if this.is_null() || desc.is_null() || riid.is_null() || out_ppv.is_null() {
        return E_INVALIDARG;
    }
    let dev = &*this;
    let op = alloc_obj(
        &OPERATOR_VTBL as *const _ as *const c_void,
        DmlObjectKind::Operator,
        dev.feature_level,
        Some(*desc),
        this,
    );
    let hr = dml_qi(op, riid, out_ppv);
    dml_release(op);
    hr
}

unsafe extern "win64" fn dml_compile_operator(
    this: *mut DmlComObj,
    op: *mut DmlComObj,
    _flags: u32,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if this.is_null() || op.is_null() || riid.is_null() || out_ppv.is_null() {
        return E_INVALIDARG;
    }
    let op_obj = &*op;
    let dev = &*this;
    let compiled = alloc_obj(
        &DISPATCHABLE_VTBL as *const _ as *const c_void,
        DmlObjectKind::CompiledOperator,
        dev.feature_level,
        op_obj.op_desc,
        this,
    );
    let hr = dml_qi(compiled, riid, out_ppv);
    dml_release(compiled);
    hr
}

unsafe extern "win64" fn dml_compile_graph(
    this: *mut DmlComObj,
    desc: *const DmlOperatorDesc,
    _flags: u32,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if this.is_null() || desc.is_null() || riid.is_null() || out_ppv.is_null() {
        return E_INVALIDARG;
    }
    let dev = &*this;
    let compiled = alloc_obj(
        &DISPATCHABLE_VTBL as *const _ as *const c_void,
        DmlObjectKind::CompiledOperator,
        dev.feature_level,
        Some(*desc),
        this,
    );
    let hr = dml_qi(compiled, riid, out_ppv);
    dml_release(compiled);
    hr
}

unsafe extern "win64" fn dml_create_initializer(
    this: *mut DmlComObj,
    _count: u32,
    _ops: *const *mut DmlComObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if this.is_null() || riid.is_null() || out_ppv.is_null() {
        return E_INVALIDARG;
    }
    let dev = &*this;
    let init = alloc_obj(
        &DISPATCHABLE_VTBL as *const _ as *const c_void,
        DmlObjectKind::Initializer,
        dev.feature_level,
        None,
        this,
    );
    let hr = dml_qi(init, riid, out_ppv);
    dml_release(init);
    hr
}

unsafe extern "win64" fn dml_create_cmd_recorder(
    this: *mut DmlComObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if this.is_null() || riid.is_null() || out_ppv.is_null() {
        return E_INVALIDARG;
    }
    let dev = &*this;
    let rec = alloc_obj(
        &CMD_RECORDER_VTBL as *const _ as *const c_void,
        DmlObjectKind::CommandRecorder,
        dev.feature_level,
        None,
        this,
    );
    let hr = dml_qi(rec, riid, out_ppv);
    dml_release(rec);
    hr
}

unsafe extern "win64" fn dml_create_binding_table(
    this: *mut DmlComObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if this.is_null() || riid.is_null() || out_ppv.is_null() {
        return E_INVALIDARG;
    }
    let dev = &*this;
    let tbl = alloc_obj(
        &BINDING_TABLE_VTBL as *const _ as *const c_void,
        DmlObjectKind::BindingTable,
        dev.feature_level,
        None,
        this,
    );
    let hr = dml_qi(tbl, riid, out_ppv);
    dml_release(tbl);
    hr
}

unsafe extern "win64" fn dml_evict(
    _this: *mut DmlComObj,
    _count: u32,
    _objects: *const *mut DmlComObj,
) -> i32 {
    S_OK
}

unsafe extern "win64" fn dml_make_resident(
    _this: *mut DmlComObj,
    _count: u32,
    _objects: *const *mut DmlComObj,
) -> i32 {
    S_OK
}

unsafe extern "win64" fn dml_get_device_removed_reason(_this: *mut DmlComObj) -> i32 {
    S_OK
}

unsafe extern "win64" fn dml_get_parent_device(
    this: *mut DmlComObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if this.is_null() || riid.is_null() || out_ppv.is_null() {
        return E_INVALIDARG;
    }
    let obj = &*this;
    let parent = obj.parent_device.0 as *mut DmlComObj;
    if parent.is_null() {
        return dml_qi(this, riid, out_ppv);
    }
    dml_qi(parent, riid, out_ppv)
}

unsafe extern "win64" fn dml_get_binding_properties(
    this: *mut DmlComObj,
    out_props: *mut DmlBindingProperties,
) {
    if this.is_null() || out_props.is_null() {
        return;
    }
    let obj = &*this;
    let req = obj.op_desc.map_or(1, |d| d.input_count.saturating_add(1));
    let temp = obj
        .op_desc
        .map_or(0, |d| compute_tensor_byte_size(&d.output_desc));
    *out_props = DmlBindingProperties {
        required_descriptor_count: req,
        temporary_resource_size: temp,
        persistent_resource_size: 0,
    };
}

unsafe extern "win64" fn dml_bind_inputs(
    this: *mut DmlComObj,
    count: u32,
    bindings: *const DmlBufferBinding,
) -> i32 {
    if this.is_null() || (count > 0 && bindings.is_null()) {
        return E_INVALIDARG;
    }
    let Some(byte_len) = (count as usize).checked_mul(core::mem::size_of::<DmlBufferBinding>())
    else {
        return E_INVALIDARG;
    };
    if byte_len > isize::MAX as usize {
        return E_INVALIDARG;
    }
    let obj = &*this;
    let mut st = lock_or_recover(&obj.bindings);
    st.inputs = if count == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(bindings, count as usize).to_vec()
    };
    S_OK
}

unsafe extern "win64" fn dml_bind_outputs(
    this: *mut DmlComObj,
    count: u32,
    bindings: *const DmlBufferBinding,
) -> i32 {
    if this.is_null() || (count > 0 && bindings.is_null()) {
        return E_INVALIDARG;
    }
    let Some(byte_len) = (count as usize).checked_mul(core::mem::size_of::<DmlBufferBinding>())
    else {
        return E_INVALIDARG;
    };
    if byte_len > isize::MAX as usize {
        return E_INVALIDARG;
    }
    let obj = &*this;
    let mut st = lock_or_recover(&obj.bindings);
    st.outputs = if count == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(bindings, count as usize).to_vec()
    };
    S_OK
}

unsafe extern "win64" fn dml_bind_temp(
    this: *mut DmlComObj,
    binding: *const DmlBufferBinding,
) -> i32 {
    if this.is_null() || binding.is_null() {
        return E_INVALIDARG;
    }
    let obj = &*this;
    lock_or_recover(&obj.bindings).temp = *binding;
    S_OK
}

unsafe extern "win64" fn dml_bind_persistent(
    this: *mut DmlComObj,
    binding: *const DmlBufferBinding,
) -> i32 {
    if this.is_null() || binding.is_null() {
        return E_INVALIDARG;
    }
    let obj = &*this;
    lock_or_recover(&obj.bindings).persistent = *binding;
    S_OK
}

unsafe extern "win64" fn dml_bind_reset(this: *mut DmlComObj) -> i32 {
    if this.is_null() {
        return E_INVALIDARG;
    }
    let obj = &*this;
    *lock_or_recover(&obj.bindings) = BindingState::default();
    S_OK
}

unsafe extern "win64" fn dml_record_dispatch(
    this: *mut DmlComObj,
    _cmd_list: *mut c_void,
    dispatchable: *mut DmlComObj,
    binding_table: *mut DmlComObj,
) -> i32 {
    if this.is_null() || dispatchable.is_null() || binding_table.is_null() {
        return E_INVALIDARG;
    }
    let disp = &*dispatchable;
    if disp.kind == DmlObjectKind::Initializer {
        return S_OK;
    }
    let Some(desc) = disp.op_desc else {
        return E_INVALIDARG;
    };
    let tbl = &*binding_table;
    let st = lock_or_recover(&tbl.bindings);
    if st.outputs.is_empty() || st.outputs[0].buffer.is_null() {
        return E_INVALIDARG;
    }
    let out_b = st.outputs[0];
    let (Ok(out_off), Ok(out_len)) = (
        usize::try_from(out_b.offset),
        usize::try_from(out_b.size_in_bytes),
    ) else {
        return E_INVALIDARG;
    };
    if out_off > isize::MAX as usize || out_len > isize::MAX as usize {
        return E_INVALIDARG;
    }
    let Some(out_start) = (out_b.buffer as usize).checked_add(out_off) else {
        return E_INVALIDARG;
    };
    let Some(out_end) = out_start.checked_add(out_len) else {
        return E_INVALIDARG;
    };
    let out_ptr = out_b.buffer.cast::<u8>().add(out_off);

    enum InputBuf<'a> {
        Borrowed(&'a [u8]),
        Owned(Vec<u8>),
    }
    let mut input_bufs = Vec::with_capacity(st.inputs.len());
    for b in &st.inputs {
        if b.buffer.is_null() {
            return E_INVALIDARG;
        }
        let (Ok(in_off), Ok(in_len)) =
            (usize::try_from(b.offset), usize::try_from(b.size_in_bytes))
        else {
            return E_INVALIDARG;
        };
        if in_off > isize::MAX as usize || in_len > isize::MAX as usize {
            return E_INVALIDARG;
        }
        let Some(in_start) = (b.buffer as usize).checked_add(in_off) else {
            return E_INVALIDARG;
        };
        let Some(in_end) = in_start.checked_add(in_len) else {
            return E_INVALIDARG;
        };
        let ptr = b.buffer.cast::<u8>().add(in_off);
        let overlaps = in_start < out_end && out_start < in_end;
        let slice = std::slice::from_raw_parts(ptr, in_len);
        if overlaps {
            input_bufs.push(InputBuf::Owned(slice.to_vec()));
        } else {
            input_bufs.push(InputBuf::Borrowed(slice));
        }
    }
    let input_slices: Vec<&[u8]> = input_bufs
        .iter()
        .map(|ib| match ib {
            InputBuf::Borrowed(s) => *s,
            InputBuf::Owned(v) => v.as_slice(),
        })
        .collect();
    let out_slice = std::slice::from_raw_parts_mut(out_ptr, out_len);
    if try_dispatch_elementwise_vulkan(&desc, &input_slices, out_slice) {
        set_last_dispatch_backend(DML_DISPATCH_BACKEND_VULKAN_COMPUTE);
        S_OK
    } else if execute_operator_cpu(&desc, &input_slices, out_slice) {
        set_last_dispatch_backend(DML_DISPATCH_BACKEND_CPU);
        S_OK
    } else {
        E_FAIL
    }
}

static DEVICE_VTBL: IDmlDeviceVtbl = IDmlDeviceVtbl {
    base: BASE_OBJ_VTBL,
    CheckFeatureSupport: dml_check_feature_support,
    CreateOperator: dml_create_operator,
    CompileOperator: dml_compile_operator,
    CompileGraph: dml_compile_graph,
    CreateOperatorInitializer: dml_create_initializer,
    CreateCommandRecorder: dml_create_cmd_recorder,
    CreateBindingTable: dml_create_binding_table,
    Evict: dml_evict,
    MakeResident: dml_make_resident,
    GetDeviceRemovedReason: dml_get_device_removed_reason,
    GetParentDevice: dml_get_parent_device,
};

static DISPATCHABLE_VTBL: IDmlDispatchableVtbl = IDmlDispatchableVtbl {
    base: DEVICE_CHILD_VTBL,
    GetBindingProperties: dml_get_binding_properties,
};

static BINDING_TABLE_VTBL: IDmlBindingTableVtbl = IDmlBindingTableVtbl {
    base: DEVICE_CHILD_VTBL,
    BindInputs: dml_bind_inputs,
    BindOutputs: dml_bind_outputs,
    BindTemporaryResource: dml_bind_temp,
    BindPersistentResource: dml_bind_persistent,
    Reset: dml_bind_reset,
};

static CMD_RECORDER_VTBL: IDmlCommandRecorderVtbl = IDmlCommandRecorderVtbl {
    base: DEVICE_CHILD_VTBL,
    RecordDispatch: dml_record_dispatch,
};

#[no_mangle]
pub unsafe extern "win64" fn DMLCreateDevice(
    _d3d12_device: *mut c_void,
    _flags: u32,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    DMLCreateDevice1(_d3d12_device, _flags, DML_FEATURE_LEVEL_6_2, riid, out_ppv)
}

#[no_mangle]
pub unsafe extern "win64" fn DMLCreateDevice1(
    _d3d12_device: *mut c_void,
    _flags: u32,
    minimum_feature_level: u32,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if riid.is_null() {
        return E_POINTER;
    }
    let dev = alloc_obj(
        &DEVICE_VTBL as *const _ as *const c_void,
        DmlObjectKind::Device,
        minimum_feature_level.max(DML_FEATURE_LEVEL_1_0),
        None,
        std::ptr::null_mut(),
    );
    let hr = dml_qi(dev, riid, out_ppv);
    dml_release(dev);
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn DMLCreateDeviceAndDirectMLOperator(
    d3d12_device: *mut c_void,
    flags: u32,
    desc: *const DmlOperatorDesc,
    device_riid: *const Guid,
    out_device: *mut *mut c_void,
    op_riid: *const Guid,
    out_op: *mut *mut c_void,
) -> i32 {
    if out_device.is_null() || out_op.is_null() || desc.is_null() {
        return E_POINTER;
    }
    *out_device = std::ptr::null_mut();
    *out_op = std::ptr::null_mut();
    let hr = DMLCreateDevice(d3d12_device, flags, device_riid, out_device);
    if hr != S_OK {
        return hr;
    }
    let op_hr = dml_create_operator((*out_device).cast(), desc, op_riid, out_op);
    if op_hr != S_OK {
        dml_release((*out_device).cast());
        *out_device = std::ptr::null_mut();
    }
    op_hr
}

#[no_mangle]
pub unsafe extern "win64" fn DMLCreateDeviceX(
    d3d12_device: *mut c_void,
    flags: u32,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    DMLCreateDevice1(d3d12_device, flags, DML_FEATURE_LEVEL_6_2, riid, out_ppv)
}
