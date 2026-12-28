// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::types::*;
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

struct WinMlState {
    models: HashMap<u64, Vec<u8>>,
    devices: HashMap<u64, u32>,
    sessions: HashMap<u64, (u64, u64)>,
    bindings: HashMap<u64, HashMap<String, u64>>,
    tensors: HashMap<u64, (Vec<u32>, Vec<f32>)>,
    results: HashMap<u64, HashMap<String, u64>>,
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
    *out_registry = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed) as usize as *mut c_void;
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
    let bytes = std::fs::read(cstr(path)).unwrap_or_default();
    let id = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    state().lock().unwrap().models.insert(id, bytes);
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
    state().lock().unwrap().models.insert(id, bytes);
    *out_model = id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelClose(model: u64) -> i32 {
    if state().lock().unwrap().models.remove(&model).is_some() {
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
    state().lock().unwrap().devices.insert(id, device_kind);
    *out_device = id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelDeviceClose(device: u64) -> i32 {
    if state().lock().unwrap().devices.remove(&device).is_some() {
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
    let mut st = state().lock().unwrap();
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
    if state().lock().unwrap().sessions.remove(&session).is_some() {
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
    let mut st = state().lock().unwrap();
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
    let mut st = state().lock().unwrap();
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
    let mut st = state().lock().unwrap();
    let Some(map) = st.bindings.get_mut(&binding) else {
        return E_INVALIDARG;
    };
    map.clear();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelBindingClose(binding: u64) -> i32 {
    if state().lock().unwrap().bindings.remove(&binding).is_some() {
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
    state().lock().unwrap().tensors.insert(id, (dvec, fvec));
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
    let st = state().lock().unwrap();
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
    if state().lock().unwrap().tensors.remove(&tensor).is_some() {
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
    let mut st = state().lock().unwrap();
    if !st.sessions.contains_key(&session) {
        return E_INVALIDARG;
    }
    let Some(bound) = st.bindings.get(&binding).cloned() else {
        return E_INVALIDARG;
    };
    let mut outputs = HashMap::new();
    for (k, tid) in bound {
        if let Some(cloned) = st.tensors.get(&tid).cloned() {
            let out_tid = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
            st.tensors.insert(out_tid, cloned);
            outputs.insert(k, out_tid);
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
    let st = state().lock().unwrap();
    let Some(map) = st.results.get(&result) else {
        return E_INVALIDARG;
    };
    let Some(&tid) = map.get(&key) else {
        return DXGI_ERROR_NOT_FOUND;
    };
    *out_tensor = tid;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn LearningModelEvaluationResultClose(result: u64) -> i32 {
    if state().lock().unwrap().results.remove(&result).is_some() {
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
    MLCreateOperatorRegistry(out_factory)
}
