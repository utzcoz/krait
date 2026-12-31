// SPDX-License-Identifier: GPL-3.0-only

use crate::{Guid, E_INVALIDARG, E_NOINTERFACE, E_POINTER, IID_IUNKNOWN, S_OK};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};

pub const IID_IDXGI_OBJECT: Guid = Guid::new(
    0xAEC2_2FB8,
    0x76F3,
    0x4639,
    [0x9B, 0xE0, 0x28, 0xEB, 0x43, 0xA6, 0x7A, 0x2E],
);
pub const IID_IDXGI_FACTORY: Guid = Guid::new(
    0x7B71_66EC,
    0x21C7,
    0x44AE,
    [0xB2, 0x1A, 0xC9, 0xAE, 0x32, 0x1A, 0xE3, 0x69],
);
pub const IID_IDXGI_ADAPTER: Guid = Guid::new(
    0x2411_E7E1,
    0x12AC,
    0x4CCF,
    [0xBD, 0x14, 0x97, 0x98, 0xE8, 0x53, 0x4D, 0xC0],
);
pub const IID_IDXGI_SWAP_CHAIN: Guid = Guid::new(
    0x310D_36A0,
    0xD2E7,
    0x4C0A,
    [0xAA, 0x04, 0x6A, 0x9D, 0x23, 0xB8, 0x88, 0x6A],
);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DxgiAdapterDesc {
    pub description: [u16; 128],
    pub vendor_id: u32,
    pub device_id: u32,
    pub sub_sys_id: u32,
    pub revision: u32,
    pub dedicated_video_memory: usize,
    pub dedicated_system_memory: usize,
    pub shared_system_memory: usize,
    pub adapter_luid_low: u32,
    pub adapter_luid_high: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DxgiSwapChainDesc {
    pub width: u32,
    pub height: u32,
    pub refresh_num: u32,
    pub refresh_den: u32,
    pub format: u32,
    pub scanline_ordering: u32,
    pub scaling: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub buffer_usage: u32,
    pub buffer_count: u32,
    pub output_window: *mut c_void,
    pub windowed: i32,
    pub swap_effect: u32,
    pub flags: u32,
}

#[repr(C)]
struct DxgiFactoryVtbl {
    query_interface: unsafe extern "win64" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "win64" fn(*mut c_void) -> u32,
    release: unsafe extern "win64" fn(*mut c_void) -> u32,
    set_private_data: unsafe extern "win64" fn(*mut c_void) -> i32,
    set_private_data_interface: unsafe extern "win64" fn(*mut c_void) -> i32,
    get_private_data: unsafe extern "win64" fn(*mut c_void) -> i32,
    get_parent: unsafe extern "win64" fn(*mut c_void) -> i32,
    enum_adapters: unsafe extern "win64" fn(*mut c_void, u32, *mut *mut c_void) -> i32,
    make_window_association: unsafe extern "win64" fn(*mut c_void, *mut c_void, u32) -> i32,
    get_window_association: unsafe extern "win64" fn(*mut c_void, *mut *mut c_void) -> i32,
    create_swap_chain: unsafe extern "win64" fn(
        *mut c_void,
        *mut c_void,
        *const DxgiSwapChainDesc,
        *mut *mut c_void,
    ) -> i32,
    create_software_adapter: unsafe extern "win64" fn(*mut c_void) -> i32,
}

#[repr(C)]
struct DxgiAdapterVtbl {
    query_interface: unsafe extern "win64" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "win64" fn(*mut c_void) -> u32,
    release: unsafe extern "win64" fn(*mut c_void) -> u32,
    set_private_data: unsafe extern "win64" fn(*mut c_void) -> i32,
    set_private_data_interface: unsafe extern "win64" fn(*mut c_void) -> i32,
    get_private_data: unsafe extern "win64" fn(*mut c_void) -> i32,
    get_parent: unsafe extern "win64" fn(*mut c_void) -> i32,
    enum_outputs: unsafe extern "win64" fn(*mut c_void, u32, *mut *mut c_void) -> i32,
    get_desc: unsafe extern "win64" fn(*mut c_void, *mut DxgiAdapterDesc) -> i32,
    check_interface_support: unsafe extern "win64" fn(*mut c_void, *const Guid, *mut i64) -> i32,
}

#[repr(C)]
struct DxgiSwapChainVtbl {
    query_interface: unsafe extern "win64" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "win64" fn(*mut c_void) -> u32,
    release: unsafe extern "win64" fn(*mut c_void) -> u32,
    set_private_data: unsafe extern "win64" fn(*mut c_void) -> i32,
    set_private_data_interface: unsafe extern "win64" fn(*mut c_void) -> i32,
    get_private_data: unsafe extern "win64" fn(*mut c_void) -> i32,
    get_parent: unsafe extern "win64" fn(*mut c_void) -> i32,
    get_device: unsafe extern "win64" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    present: unsafe extern "win64" fn(*mut c_void, u32, u32) -> i32,
    get_buffer: unsafe extern "win64" fn(*mut c_void, u32, *const Guid, *mut *mut c_void) -> i32,
    set_fullscreen_state: unsafe extern "win64" fn(*mut c_void, i32, *mut c_void) -> i32,
    get_fullscreen_state: unsafe extern "win64" fn(*mut c_void, *mut i32, *mut *mut c_void) -> i32,
    get_desc: unsafe extern "win64" fn(*mut c_void, *mut DxgiSwapChainDesc) -> i32,
    resize_buffers: unsafe extern "win64" fn(*mut c_void, u32, u32, u32, u32, u32) -> i32,
    resize_target: unsafe extern "win64" fn(*mut c_void, *const c_void) -> i32,
    get_containing_output: unsafe extern "win64" fn(*mut c_void, *mut *mut c_void) -> i32,
}

#[repr(C)]
struct DxgiFactoryObj {
    vtbl: *const DxgiFactoryVtbl,
    refs: AtomicU32,
    flags: u32,
}

#[repr(C)]
struct DxgiAdapterObj {
    vtbl: *const DxgiAdapterVtbl,
    refs: AtomicU32,
}

#[repr(C)]
struct DxgiSwapChainObj {
    vtbl: *const DxgiSwapChainVtbl,
    refs: AtomicU32,
    desc: DxgiSwapChainDesc,
    fullscreen: i32,
    present_count: AtomicU32,
}

unsafe extern "win64" fn stub_ok(_this: *mut c_void) -> i32 {
    S_OK
}

unsafe extern "win64" fn factory_qi(
    this: *mut c_void,
    riid: *const Guid,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = ptr::null_mut();
    if riid.is_null() {
        return E_INVALIDARG;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IDXGI_OBJECT || id == IID_IDXGI_FACTORY {
        factory_add_ref(this);
        *out = this;
        S_OK
    } else {
        E_NOINTERFACE
    }
}

unsafe extern "win64" fn factory_add_ref(this: *mut c_void) -> u32 {
    (&*this.cast::<DxgiFactoryObj>())
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "win64" fn factory_release(this: *mut c_void) -> u32 {
    let prev = (&*this.cast::<DxgiFactoryObj>())
        .refs
        .fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(this.cast::<DxgiFactoryObj>()));
        0
    } else {
        prev - 1
    }
}

unsafe extern "win64" fn factory_enum_adapters(
    _this: *mut c_void,
    adapter_idx: u32,
    out_adapter: *mut *mut c_void,
) -> i32 {
    if out_adapter.is_null() {
        return E_POINTER;
    }
    *out_adapter = ptr::null_mut();
    if adapter_idx > 0 {
        return 0x887A_0002u32 as i32; // DXGI_ERROR_NOT_FOUND
    }
    let obj = Box::new(DxgiAdapterObj {
        vtbl: &ADAPTER_VTBL,
        refs: AtomicU32::new(1),
    });
    *out_adapter = Box::into_raw(obj).cast();
    S_OK
}

unsafe extern "win64" fn factory_make_window_assoc(
    _this: *mut c_void,
    _hwnd: *mut c_void,
    _flags: u32,
) -> i32 {
    S_OK
}

unsafe extern "win64" fn factory_get_window_assoc(
    _this: *mut c_void,
    out_hwnd: *mut *mut c_void,
) -> i32 {
    if out_hwnd.is_null() {
        return E_POINTER;
    }
    *out_hwnd = ptr::null_mut();
    S_OK
}

unsafe extern "win64" fn factory_create_swap_chain(
    _this: *mut c_void,
    _device: *mut c_void,
    desc: *const DxgiSwapChainDesc,
    out_sc: *mut *mut c_void,
) -> i32 {
    if out_sc.is_null() || desc.is_null() {
        return E_POINTER;
    }
    let obj = Box::new(DxgiSwapChainObj {
        vtbl: &SWAP_CHAIN_VTBL,
        refs: AtomicU32::new(1),
        desc: *desc,
        fullscreen: i32::from((*desc).windowed == 0),
        present_count: AtomicU32::new(0),
    });
    *out_sc = Box::into_raw(obj).cast();
    S_OK
}

unsafe extern "win64" fn adapter_qi(
    this: *mut c_void,
    riid: *const Guid,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = ptr::null_mut();
    if riid.is_null() {
        return E_INVALIDARG;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IDXGI_OBJECT || id == IID_IDXGI_ADAPTER {
        adapter_add_ref(this);
        *out = this;
        S_OK
    } else {
        E_NOINTERFACE
    }
}

unsafe extern "win64" fn adapter_add_ref(this: *mut c_void) -> u32 {
    (&*this.cast::<DxgiAdapterObj>())
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "win64" fn adapter_release(this: *mut c_void) -> u32 {
    let prev = (&*this.cast::<DxgiAdapterObj>())
        .refs
        .fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(this.cast::<DxgiAdapterObj>()));
        0
    } else {
        prev - 1
    }
}

unsafe extern "win64" fn adapter_enum_outputs(
    _this: *mut c_void,
    _idx: u32,
    out_output: *mut *mut c_void,
) -> i32 {
    if !out_output.is_null() {
        *out_output = ptr::null_mut();
    }
    0x887A_0002u32 as i32
}

unsafe extern "win64" fn adapter_get_desc(_this: *mut c_void, desc: *mut DxgiAdapterDesc) -> i32 {
    if desc.is_null() {
        return E_POINTER;
    }
    let mut name_buf = [0u16; 128];
    let text = "Krait Scarlett RDNA2 Adapter";
    for (dst, b) in name_buf.iter_mut().zip(text.encode_utf16()) {
        *dst = b;
    }
    *desc = DxgiAdapterDesc {
        description: name_buf,
        vendor_id: 0x1002,
        device_id: 0x73DF,
        sub_sys_id: 0x0001,
        revision: 0x0001,
        dedicated_video_memory: 10 * 1024 * 1024 * 1024,
        dedicated_system_memory: 0,
        shared_system_memory: 6 * 1024 * 1024 * 1024,
        adapter_luid_low: 1,
        adapter_luid_high: 0,
    };
    S_OK
}

unsafe extern "win64" fn adapter_check_support(
    _this: *mut c_void,
    _iface: *const Guid,
    out_ver: *mut i64,
) -> i32 {
    if !out_ver.is_null() {
        *out_ver = 0x0001_0000_0000_0000;
    }
    S_OK
}

unsafe extern "win64" fn sc_qi(this: *mut c_void, riid: *const Guid, out: *mut *mut c_void) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = ptr::null_mut();
    if riid.is_null() {
        return E_INVALIDARG;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IDXGI_OBJECT || id == IID_IDXGI_SWAP_CHAIN {
        sc_add_ref(this);
        *out = this;
        S_OK
    } else {
        E_NOINTERFACE
    }
}

unsafe extern "win64" fn sc_add_ref(this: *mut c_void) -> u32 {
    (&*this.cast::<DxgiSwapChainObj>())
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "win64" fn sc_release(this: *mut c_void) -> u32 {
    let prev = (&*this.cast::<DxgiSwapChainObj>())
        .refs
        .fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(this.cast::<DxgiSwapChainObj>()));
        0
    } else {
        prev - 1
    }
}

unsafe extern "win64" fn sc_get_device(
    _this: *mut c_void,
    _riid: *const Guid,
    out: *mut *mut c_void,
) -> i32 {
    if !out.is_null() {
        *out = ptr::null_mut();
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn sc_present(this: *mut c_void, _sync_interval: u32, _flags: u32) -> i32 {
    (&*this.cast::<DxgiSwapChainObj>())
        .present_count
        .fetch_add(1, Ordering::Relaxed);
    S_OK
}

unsafe extern "win64" fn sc_get_buffer(
    _this: *mut c_void,
    _buffer: u32,
    _riid: *const Guid,
    out_surface: *mut *mut c_void,
) -> i32 {
    if out_surface.is_null() {
        return E_POINTER;
    }
    *out_surface = ptr::null_mut();
    S_OK
}

unsafe extern "win64" fn sc_set_fullscreen(
    this: *mut c_void,
    fullscreen: i32,
    _target: *mut c_void,
) -> i32 {
    (&mut *this.cast::<DxgiSwapChainObj>()).fullscreen = i32::from(fullscreen != 0);
    S_OK
}

unsafe extern "win64" fn sc_get_fullscreen(
    this: *mut c_void,
    out_fullscreen: *mut i32,
    out_target: *mut *mut c_void,
) -> i32 {
    if !out_fullscreen.is_null() {
        *out_fullscreen = (&*this.cast::<DxgiSwapChainObj>()).fullscreen;
    }
    if !out_target.is_null() {
        *out_target = ptr::null_mut();
    }
    S_OK
}

unsafe extern "win64" fn sc_get_desc(this: *mut c_void, desc: *mut DxgiSwapChainDesc) -> i32 {
    if desc.is_null() {
        return E_POINTER;
    }
    *desc = (&*this.cast::<DxgiSwapChainObj>()).desc;
    S_OK
}

unsafe extern "win64" fn sc_resize_buffers(
    this: *mut c_void,
    count: u32,
    width: u32,
    height: u32,
    format: u32,
    flags: u32,
) -> i32 {
    let sc = &mut *this.cast::<DxgiSwapChainObj>();
    if count != 0 {
        sc.desc.buffer_count = count;
    }
    if width != 0 {
        sc.desc.width = width;
    }
    if height != 0 {
        sc.desc.height = height;
    }
    if format != 0 {
        sc.desc.format = format;
    }
    sc.desc.flags = flags;
    S_OK
}

unsafe extern "win64" fn sc_resize_target(_this: *mut c_void, _params: *const c_void) -> i32 {
    S_OK
}

unsafe extern "win64" fn sc_get_containing_output(
    _this: *mut c_void,
    out_output: *mut *mut c_void,
) -> i32 {
    if out_output.is_null() {
        return E_POINTER;
    }
    *out_output = ptr::null_mut();
    S_OK
}

static FACTORY_VTBL: DxgiFactoryVtbl = DxgiFactoryVtbl {
    query_interface: factory_qi,
    add_ref: factory_add_ref,
    release: factory_release,
    set_private_data: stub_ok,
    set_private_data_interface: stub_ok,
    get_private_data: stub_ok,
    get_parent: stub_ok,
    enum_adapters: factory_enum_adapters,
    make_window_association: factory_make_window_assoc,
    get_window_association: factory_get_window_assoc,
    create_swap_chain: factory_create_swap_chain,
    create_software_adapter: stub_ok,
};

static ADAPTER_VTBL: DxgiAdapterVtbl = DxgiAdapterVtbl {
    query_interface: adapter_qi,
    add_ref: adapter_add_ref,
    release: adapter_release,
    set_private_data: stub_ok,
    set_private_data_interface: stub_ok,
    get_private_data: stub_ok,
    get_parent: stub_ok,
    enum_outputs: adapter_enum_outputs,
    get_desc: adapter_get_desc,
    check_interface_support: adapter_check_support,
};

static SWAP_CHAIN_VTBL: DxgiSwapChainVtbl = DxgiSwapChainVtbl {
    query_interface: sc_qi,
    add_ref: sc_add_ref,
    release: sc_release,
    set_private_data: stub_ok,
    set_private_data_interface: stub_ok,
    get_private_data: stub_ok,
    get_parent: stub_ok,
    get_device: sc_get_device,
    present: sc_present,
    get_buffer: sc_get_buffer,
    set_fullscreen_state: sc_set_fullscreen,
    get_fullscreen_state: sc_get_fullscreen,
    get_desc: sc_get_desc,
    resize_buffers: sc_resize_buffers,
    resize_target: sc_resize_target,
    get_containing_output: sc_get_containing_output,
};

#[no_mangle]
pub unsafe extern "win64" fn CreateDXGIFactory(
    riid: *const Guid,
    out_factory: *mut *mut c_void,
) -> i32 {
    CreateDXGIFactory2(0, riid, out_factory)
}

#[no_mangle]
pub unsafe extern "win64" fn CreateDXGIFactory1(
    riid: *const Guid,
    out_factory: *mut *mut c_void,
) -> i32 {
    CreateDXGIFactory2(0, riid, out_factory)
}

#[no_mangle]
pub unsafe extern "win64" fn CreateDXGIFactory2(
    flags: u32,
    _riid: *const Guid,
    out_factory: *mut *mut c_void,
) -> i32 {
    if out_factory.is_null() {
        return E_POINTER;
    }
    let obj = Box::new(DxgiFactoryObj {
        vtbl: &FACTORY_VTBL,
        refs: AtomicU32::new(1),
        flags,
    });
    *out_factory = Box::into_raw(obj).cast();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn DXGIGetDebugInterface1(
    _flags: u32,
    _riid: *const Guid,
    out_debug: *mut *mut c_void,
) -> i32 {
    if !out_debug.is_null() {
        *out_debug = ptr::null_mut();
    }
    E_NOINTERFACE
}

#[no_mangle]
pub unsafe extern "win64" fn DXGIDeclareAdapterRemovalSupport() -> i32 {
    S_OK
}
