// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::types::*;
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr};
use std::io::ErrorKind;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

pub const IID_IINSPECTABLE: Guid = Guid::new(
    0xAF86_E2E0,
    0xB12D,
    0x4C6A,
    [0x9C, 0x5A, 0xD7, 0xAA, 0x65, 0x10, 0x1E, 0x90],
);
pub const IID_IACTIVATION_FACTORY: Guid = Guid::new(
    0x0000_0035,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);

#[repr(C)]
pub struct IWinMlUnknownVtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut WinMlComObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut WinMlComObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut WinMlComObj) -> u32,
}

#[repr(C)]
pub struct IWinMlActivationFactoryVtbl {
    pub base: IWinMlUnknownVtbl,
    pub GetIids: unsafe extern "win64" fn(*mut WinMlComObj, *mut u32, *mut *mut Guid) -> i32,
    pub GetRuntimeClassName: unsafe extern "win64" fn(*mut WinMlComObj, *mut *mut c_void) -> i32,
    pub GetTrustLevel: unsafe extern "win64" fn(*mut WinMlComObj, *mut u32) -> i32,
    pub ActivateInstance: unsafe extern "win64" fn(*mut WinMlComObj, *mut *mut c_void) -> i32,
}

#[repr(C)]
pub struct WinMlComObj {
    pub vtbl: *const c_void,
    ref_count: AtomicU32,
    is_factory: bool,
}

unsafe extern "win64" fn winml_qi(
    this: *mut WinMlComObj,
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
    let matched = id == IID_IUNKNOWN
        || (obj.is_factory && (id == IID_IINSPECTABLE || id == IID_IACTIVATION_FACTORY));
    if matched {
        winml_add_ref(this);
        *out_ppv = this.cast();
        S_OK
    } else {
        E_NOINTERFACE
    }
}

unsafe extern "win64" fn winml_add_ref(this: *mut WinMlComObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn winml_release(this: *mut WinMlComObj) -> u32 {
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

unsafe extern "win64" fn winml_get_iids(
    _this: *mut WinMlComObj,
    out_count: *mut u32,
    out_iids: *mut *mut Guid,
) -> i32 {
    if out_count.is_null() || out_iids.is_null() {
        return E_POINTER;
    }
    *out_count = 0;
    *out_iids = std::ptr::null_mut();
    S_OK
}

unsafe extern "win64" fn winml_get_runtime_class_name(
    _this: *mut WinMlComObj,
    out_name: *mut *mut c_void,
) -> i32 {
    if out_name.is_null() {
        return E_POINTER;
    }
    *out_name = std::ptr::null_mut();
    S_OK
}

unsafe extern "win64" fn winml_get_trust_level(
    _this: *mut WinMlComObj,
    out_level: *mut u32,
) -> i32 {
    if out_level.is_null() {
        return E_POINTER;
    }
    *out_level = 0;
    S_OK
}

unsafe extern "win64" fn winml_activate_instance(
    _this: *mut WinMlComObj,
    out_instance: *mut *mut c_void,
) -> i32 {
    if out_instance.is_null() {
        return E_POINTER;
    }
    *out_instance = std::ptr::null_mut();
    E_NOTIMPL
}

static UNKNOWN_VTBL: IWinMlUnknownVtbl = IWinMlUnknownVtbl {
    QueryInterface: winml_qi,
    AddRef: winml_add_ref,
    Release: winml_release,
};

static ACTIVATION_FACTORY_VTBL: IWinMlActivationFactoryVtbl = IWinMlActivationFactoryVtbl {
    base: IWinMlUnknownVtbl {
        QueryInterface: winml_qi,
        AddRef: winml_add_ref,
        Release: winml_release,
    },
    GetIids: winml_get_iids,
    GetRuntimeClassName: winml_get_runtime_class_name,
    GetTrustLevel: winml_get_trust_level,
    ActivateInstance: winml_activate_instance,
};

fn alloc_winml_com(is_factory: bool) -> *mut c_void {
    let vtbl = if is_factory {
        &ACTIVATION_FACTORY_VTBL as *const _ as *const c_void
    } else {
        &UNKNOWN_VTBL as *const _ as *const c_void
    };
    Box::into_raw(Box::new(WinMlComObj {
        vtbl,
        ref_count: AtomicU32::new(1),
        is_factory,
    }))
    .cast()
}

type TensorData = (Vec<u32>, Vec<f32>);

struct WinMlState {
    models: HashMap<u64, Vec<u8>>,
    devices: HashMap<u64, u32>,
    sessions: HashMap<u64, (u64, u64)>,
    bindings: HashMap<u64, HashMap<String, u64>>,
    tensors: HashMap<u64, TensorData>,
    results: HashMap<u64, HashMap<String, TensorData>>,
}

fn state() -> &'static Mutex<WinMlState> {
    static STATE: OnceLock<Mutex<WinMlState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(WinMlState {
            models: HashMap::new(),
            devices: HashMap::new(),
            sessions: HashMap::new(),
            bindings: HashMap::new(),
            tensors: HashMap::new(),
            results: HashMap::new(),
        })
    })
}

fn lock_state() -> MutexGuard<'static, WinMlState> {
    state().lock().unwrap_or_else(PoisonError::into_inner)
}

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

unsafe fn cstr(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}

#[no_mangle]
pub unsafe extern "win64" fn MLCreateOperatorRegistry(out_registry: *mut *mut c_void) -> i32 {
    if out_registry.is_null() {
        return E_POINTER;
    }
    *out_registry = alloc_winml_com(false);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn WinMLCreateRuntime(out_runtime: *mut *mut c_void) -> i32 {
    MLCreateOperatorRegistry(out_runtime)
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelCreateFromFilePath(
    path: *const c_char,
    out_model: *mut u64,
) -> i32 {
    if path.is_null() || out_model.is_null() {
        return E_INVALIDARG;
    }
    *out_model = 0;
    let bytes = match std::fs::read(cstr(path)) {
        Ok(b) => b,
        Err(err) if err.kind() == ErrorKind::NotFound => return DXGI_ERROR_NOT_FOUND,
        Err(_) => return E_FAIL,
    };
    let id = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    lock_state().models.insert(id, bytes);
    *out_model = id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelCreateFromBuffer(
    data: *const u8,
    size: u32,
    out_model: *mut u64,
) -> i32 {
    if out_model.is_null() || (size > 0 && data.is_null()) {
        return E_INVALIDARG;
    }
    let bytes = if size == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(data, size as usize).to_vec()
    };
    let id = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    lock_state().models.insert(id, bytes);
    *out_model = id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelClose(model: u64) -> i32 {
    if lock_state().models.remove(&model).is_some() {
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelDeviceCreate(
    device_kind: u32,
    out_device: *mut u64,
) -> i32 {
    if out_device.is_null() {
        return E_POINTER;
    }
    let id = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    lock_state().devices.insert(id, device_kind);
    *out_device = id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelDeviceClose(device: u64) -> i32 {
    if lock_state().devices.remove(&device).is_some() {
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelSessionCreate(
    model: u64,
    device: u64,
    out_session: *mut u64,
) -> i32 {
    if out_session.is_null() {
        return E_POINTER;
    }
    let mut st = lock_state();
    if !st.models.contains_key(&model) || !st.devices.contains_key(&device) {
        return E_INVALIDARG;
    }
    let id = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    st.sessions.insert(id, (model, device));
    *out_session = id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelSessionClose(session: u64) -> i32 {
    if lock_state().sessions.remove(&session).is_some() {
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelBindingCreate(
    session: u64,
    out_binding: *mut u64,
) -> i32 {
    if out_binding.is_null() {
        return E_POINTER;
    }
    let mut st = lock_state();
    if !st.sessions.contains_key(&session) {
        return E_INVALIDARG;
    }
    let id = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    st.bindings.insert(id, HashMap::new());
    *out_binding = id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelBindingBind(
    binding: u64,
    name: *const c_char,
    tensor: u64,
) -> i32 {
    if name.is_null() {
        return E_INVALIDARG;
    }
    let key = cstr(name);
    let mut st = lock_state();
    if !st.tensors.contains_key(&tensor) {
        return E_INVALIDARG;
    }
    let Some(map) = st.bindings.get_mut(&binding) else {
        return E_INVALIDARG;
    };
    map.insert(key, tensor);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelBindingClear(binding: u64) -> i32 {
    let mut st = lock_state();
    let Some(map) = st.bindings.get_mut(&binding) else {
        return E_INVALIDARG;
    };
    map.clear();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelBindingClose(binding: u64) -> i32 {
    if lock_state().bindings.remove(&binding).is_some() {
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn TensorFloatCreate(
    dims: *const u32,
    dim_count: u32,
    data: *const f32,
    data_count: u32,
    out_tensor: *mut u64,
) -> i32 {
    if out_tensor.is_null()
        || (dim_count > 0 && dims.is_null())
        || (data_count > 0 && data.is_null())
    {
        return E_INVALIDARG;
    }
    if !(dim_count as usize)
        .checked_mul(4)
        .is_some_and(|b| b <= isize::MAX as usize)
        || !(data_count as usize)
            .checked_mul(4)
            .is_some_and(|b| b <= isize::MAX as usize)
    {
        return E_INVALIDARG;
    }
    let dvec = if dim_count == 0 {
        vec![data_count]
    } else {
        std::slice::from_raw_parts(dims, dim_count as usize).to_vec()
    };
    let fvec = if data_count == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(data, data_count as usize).to_vec()
    };
    let id = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    lock_state().tensors.insert(id, (dvec, fvec));
    *out_tensor = id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn TensorFloatGetData(
    tensor: u64,
    out_data: *mut f32,
    max_count: u32,
    out_count: *mut u32,
) -> i32 {
    if out_count.is_null() {
        return E_POINTER;
    }
    let st = lock_state();
    let Some((_, vals)) = st.tensors.get(&tensor) else {
        return E_INVALIDARG;
    };
    *out_count = vals.len() as u32;
    if !out_data.is_null() {
        let n = (max_count as usize).min(vals.len());
        std::ptr::copy_nonoverlapping(vals.as_ptr(), out_data, n);
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn TensorFloatClose(tensor: u64) -> i32 {
    if lock_state().tensors.remove(&tensor).is_some() {
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelSessionEvaluate(
    session: u64,
    binding: u64,
    out_result: *mut u64,
) -> i32 {
    if out_result.is_null() {
        return E_POINTER;
    }
    let mut st = lock_state();
    if !st.sessions.contains_key(&session) {
        return E_INVALIDARG;
    }
    let Some(bound) = st.bindings.get(&binding).cloned() else {
        return E_INVALIDARG;
    };
    let mut outputs = HashMap::new();
    for (k, tid) in bound {
        if let Some(cloned) = st.tensors.get(&tid).cloned() {
            outputs.insert(k, cloned);
        }
    }
    let rid = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    st.results.insert(rid, outputs);
    *out_result = rid;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelEvaluationResultGetOutput(
    result: u64,
    name: *const c_char,
    out_tensor: *mut u64,
) -> i32 {
    if name.is_null() || out_tensor.is_null() {
        return E_INVALIDARG;
    }
    let key = cstr(name);
    let mut st = lock_state();
    let Some(map) = st.results.get(&result) else {
        return E_INVALIDARG;
    };
    let Some(payload) = map.get(&key).cloned() else {
        return DXGI_ERROR_NOT_FOUND;
    };
    let tid = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    st.tensors.insert(tid, payload);
    *out_tensor = tid;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelEvaluationResultClose(result: u64) -> i32 {
    if lock_state().results.remove(&result).is_some() {
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn WinMlGetActivationFactory(
    _class_id: *const u16,
    out_factory: *mut *mut c_void,
) -> i32 {
    if out_factory.is_null() {
        return E_POINTER;
    }
    *out_factory = alloc_winml_com(true);
    S_OK
}
