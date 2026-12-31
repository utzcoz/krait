// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]

pub mod proxy;
pub mod store_platform;
pub mod tcui;
pub mod uwp_live;

pub use proxy::*;
pub use store_platform::*;
pub use tcui::*;
pub use uwp_live::*;

use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub(crate) fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub const S_OK: i32 = 0;
pub const S_FALSE: i32 = 1;
pub const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
pub const E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
pub const E_POINTER: i32 = 0x8000_4003u32 as i32;
pub const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
pub const E_FAIL: i32 = 0x8000_4005u32 as i32;
pub const E_NOT_FOUND: i32 = 0x8007_0490u32 as i32;
pub const CLASS_E_CLASSNOTAVAILABLE: i32 = 0x8004_0111u32 as i32;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl Guid {
    pub const fn new(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4,
        }
    }
}

pub const IID_IUNKNOWN: Guid = Guid::new(
    0x0000_0000,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);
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
pub const IID_ICLASS_FACTORY: Guid = Guid::new(
    0x0000_0001,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);
pub const IID_IGAMING_SERVICES_PROXY: Guid = Guid::new(
    0xA1B2_C3D4,
    0x1001,
    0x4001,
    [0x80, 0x01, 0x4B, 0x52, 0x41, 0x49, 0x54, 0x01],
);
pub const IID_IGAME_SAVE_PROVIDER_STATICS: Guid = Guid::new(
    0xA1B2_C3D4,
    0x2001,
    0x4002,
    [0x80, 0x02, 0x4B, 0x52, 0x41, 0x49, 0x54, 0x02],
);
pub const IID_IGAME_SAVE_PROVIDER: Guid = Guid::new(
    0xA1B2_C3D4,
    0x2002,
    0x4002,
    [0x80, 0x02, 0x4B, 0x52, 0x41, 0x49, 0x54, 0x03],
);
pub const IID_IGAME_SAVE_CONTAINER: Guid = Guid::new(
    0xA1B2_C3D4,
    0x2003,
    0x4002,
    [0x80, 0x02, 0x4B, 0x52, 0x41, 0x49, 0x54, 0x04],
);
pub const IID_IXBOX_GAME_BAR_WIDGET: Guid = Guid::new(
    0xA1B2_C3D4,
    0x3001,
    0x4003,
    [0x80, 0x03, 0x4B, 0x52, 0x41, 0x49, 0x54, 0x05],
);

#[repr(C)]
pub struct ComInspectableVtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut ComInspectableObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut ComInspectableObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut ComInspectableObj) -> u32,
    pub GetIids: unsafe extern "win64" fn(*mut ComInspectableObj, *mut u32, *mut *mut Guid) -> i32,
    pub GetRuntimeClassName:
        unsafe extern "win64" fn(*mut ComInspectableObj, *mut *mut c_void) -> i32,
    pub GetTrustLevel: unsafe extern "win64" fn(*mut ComInspectableObj, *mut u32) -> i32,
    pub ActivateInstance: unsafe extern "win64" fn(*mut ComInspectableObj, *mut *mut c_void) -> i32,
}

#[repr(C)]
pub struct ComInspectableObj {
    pub vtbl: *const ComInspectableVtbl,
    pub ref_count: AtomicU32,
    pub interface_iid: Guid,
    pub class_id: u32,
}

unsafe extern "win64" fn insp_qi(
    this: *mut ComInspectableObj,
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
    if id == IID_IUNKNOWN
        || id == IID_IINSPECTABLE
        || id == IID_IACTIVATION_FACTORY
        || id == obj.interface_iid
    {
        insp_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn insp_add_ref(this: *mut ComInspectableObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let obj = &*this;
    obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn insp_release(this: *mut ComInspectableObj) -> u32 {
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

unsafe extern "win64" fn insp_get_iids(
    _this: *mut ComInspectableObj,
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

unsafe extern "win64" fn insp_get_runtime_class_name(
    _this: *mut ComInspectableObj,
    out_name: *mut *mut c_void,
) -> i32 {
    if out_name.is_null() {
        return E_POINTER;
    }
    *out_name = std::ptr::null_mut();
    S_OK
}

unsafe extern "win64" fn insp_get_trust_level(
    _this: *mut ComInspectableObj,
    out_level: *mut u32,
) -> i32 {
    if out_level.is_null() {
        return E_POINTER;
    }
    *out_level = 0; // BaseTrust
    S_OK
}

unsafe extern "win64" fn insp_activate_instance(
    this: *mut ComInspectableObj,
    out_instance: *mut *mut c_void,
) -> i32 {
    if out_instance.is_null() {
        return E_POINTER;
    }
    if this.is_null() {
        *out_instance = std::ptr::null_mut();
        return E_POINTER;
    }
    let obj = &*this;
    let inst_iid = match obj.class_id {
        1 => IID_IGAME_SAVE_PROVIDER,
        2 => IID_IGAME_SAVE_CONTAINER,
        3 => IID_IXBOX_GAME_BAR_WIDGET,
        _ => IID_IGAMING_SERVICES_PROXY,
    };
    *out_instance = create_inspectable(inst_iid, obj.class_id).cast();
    S_OK
}

static INSPECTABLE_VTBL: ComInspectableVtbl = ComInspectableVtbl {
    QueryInterface: insp_qi,
    AddRef: insp_add_ref,
    Release: insp_release,
    GetIids: insp_get_iids,
    GetRuntimeClassName: insp_get_runtime_class_name,
    GetTrustLevel: insp_get_trust_level,
    ActivateInstance: insp_activate_instance,
};

pub fn create_inspectable(interface_iid: Guid, class_id: u32) -> *mut ComInspectableObj {
    Box::into_raw(Box::new(ComInspectableObj {
        vtbl: &INSPECTABLE_VTBL,
        ref_count: AtomicU32::new(1),
        interface_iid,
        class_id,
    }))
}

pub(crate) unsafe fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}

pub(crate) unsafe fn utf16_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while len < 4096 && *ptr.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
}

pub(crate) unsafe fn copy_cstr_to_buf(s: &str, buf: *mut c_char, buf_size: u32) -> i32 {
    if buf.is_null() || buf_size == 0 {
        return E_INVALIDARG;
    }
    let bytes = s.as_bytes();
    let max_copy = (buf_size as usize).saturating_sub(1);
    let n = bytes.len().min(max_copy);
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf.cast::<u8>(), n);
    *buf.add(n) = 0;
    S_OK
}

#[repr(C)]
pub struct ComClassFactoryVtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut ComClassFactoryObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut ComClassFactoryObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut ComClassFactoryObj) -> u32,
    pub CreateInstance: unsafe extern "win64" fn(
        *mut ComClassFactoryObj,
        *mut c_void,
        *const Guid,
        *mut *mut c_void,
    ) -> i32,
    pub LockServer: unsafe extern "win64" fn(*mut ComClassFactoryObj, i32) -> i32,
}

#[repr(C)]
pub struct ComClassFactoryObj {
    pub vtbl: *const ComClassFactoryVtbl,
    pub ref_count: AtomicU32,
    pub interface_iid: Guid,
    pub class_id: u32,
}

unsafe extern "win64" fn cf_qi(
    this: *mut ComClassFactoryObj,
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
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_ICLASS_FACTORY {
        cf_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn cf_add_ref(this: *mut ComClassFactoryObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn cf_release(this: *mut ComClassFactoryObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        let _ = Box::from_raw(this);
        0
    } else {
        prev - 1
    }
}

unsafe extern "win64" fn cf_create_instance(
    this: *mut ComClassFactoryObj,
    outer: *mut c_void,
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
    if !outer.is_null() {
        return E_NOINTERFACE;
    }
    let inst = create_inspectable((*this).interface_iid, (*this).class_id);
    let hr = insp_qi(inst, riid, out_ppv);
    insp_release(inst);
    hr
}

unsafe extern "win64" fn cf_lock_server(_this: *mut ComClassFactoryObj, _lock: i32) -> i32 {
    S_OK
}

static CLASS_FACTORY_VTBL: ComClassFactoryVtbl = ComClassFactoryVtbl {
    QueryInterface: cf_qi,
    AddRef: cf_add_ref,
    Release: cf_release,
    CreateInstance: cf_create_instance,
    LockServer: cf_lock_server,
};

#[no_mangle]
pub unsafe extern "win64" fn KraitGsDllGetClassObject(
    _rclsid: *const Guid,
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
    if *riid == IID_ICLASS_FACTORY || *riid == IID_IUNKNOWN {
        let cf = Box::into_raw(Box::new(ComClassFactoryObj {
            vtbl: &CLASS_FACTORY_VTBL,
            ref_count: AtomicU32::new(1),
            interface_iid: IID_IGAMING_SERVICES_PROXY,
            class_id: 0,
        }));
        *out_ppv = cf.cast();
        return S_OK;
    }
    let obj = create_inspectable(IID_IGAMING_SERVICES_PROXY, 0);
    let hr = insp_qi(obj, riid, out_ppv);
    insp_release(obj);
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn KraitGsDllGetActivationFactory(
    activatable_class_id: *const u16,
    out_factory: *mut *mut c_void,
) -> i32 {
    if out_factory.is_null() {
        return E_POINTER;
    }
    *out_factory = std::ptr::null_mut();
    let name = utf16_to_string(activatable_class_id);
    if name.is_empty() {
        return E_INVALIDARG;
    }
    let (iid, class_id) = if name.starts_with("Windows.Gaming.XboxLive.Storage.") {
        if name.contains("Container") {
            (IID_IGAME_SAVE_CONTAINER, 2)
        } else if name.ends_with("GameSaveProvider") {
            (IID_IGAME_SAVE_PROVIDER_STATICS, 1)
        } else {
            (IID_IGAME_SAVE_PROVIDER, 1)
        }
    } else if name.starts_with("Microsoft.Gaming.XboxGameBar.") {
        (IID_IXBOX_GAME_BAR_WIDGET, 3)
    } else if name.starts_with("Microsoft.Xbox.Services.")
        || name.starts_with("Windows.Gaming.")
        || name.starts_with("XboxLive.")
    {
        (IID_IGAMING_SERVICES_PROXY, 0)
    } else {
        return CLASS_E_CLASSNOTAVAILABLE;
    };
    *out_factory = create_inspectable(iid, class_id).cast();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn KraitGsDllCanUnloadNow() -> i32 {
    S_FALSE
}
