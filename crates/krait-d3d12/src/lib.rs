// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

pub mod device;
pub mod objects;
pub mod stats;
pub mod uma_manager;
pub mod wsi;

pub use device::{DescriptorPoolChain, DeviceState, KraitD3D12XCaps};
pub use objects::{
    ComObject, ComProxyInner, D3D12CommandQueueXProxy, D3D12DeviceXProxy, D3D12FenceXProxy,
    D3D12GraphicsCommandListXProxy, D3D12PipelineStateXProxy, D3D12ResourceXProxy,
    KraitHdr10Metadata, KraitPresentParamsX, KraitPresentPlaneParams, KraitResourceDescX,
};
pub use stats::{KraitRuntimeStats, KraitRuntimeStatsSnapshot};
pub use uma_manager::{
    UmaBufferBinding, UmaManagerStats, UmaMemoryManager, UmaTier, UmaTrackerMode,
};
pub use wsi::{build_vk_hdr_metadata, WsiSwapchain};

use ash::vk;
use krait_abi::{
    KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_SUPPORTED, KRAIT_STATUS_NO_MEMORY,
    KRAIT_STATUS_SUCCESS,
};
use std::ffi::{c_char, c_void, CStr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub(crate) fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub type KraitD3D12DeviceXHandle = *mut c_void;
pub type KraitD3D12ResourceXHandle = *mut c_void;
pub type KraitD3D12CommandQueueXHandle = *mut c_void;
pub type KraitD3D12CommandListXHandle = *mut c_void;
pub type KraitD3D12FenceXHandle = *mut c_void;
pub type KraitD3D12PipelineStateXHandle = *mut c_void;

pub const KRAIT_E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;

pub const KRAIT_D3D12_RES_BUFFER: u32 = 1;
pub const KRAIT_D3D12_RES_TEXTURE2D: u32 = 2;

pub const KRAIT_FRAME_EVENT_ORIGIN: u32 = 0;
pub const KRAIT_FRAME_EVENT_VSYNC: u32 = 1;
pub const KRAIT_FRAME_EVENT_PRESENT_COMPLETE: u32 = 2;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

#[no_mangle]
pub static KRAIT_IID_IUNKNOWN: KraitGuid = KraitGuid {
    data1: 0x0000_0000,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

#[no_mangle]
pub static KRAIT_IID_ID3D12_DEVICE_X: KraitGuid = KraitGuid {
    data1: 0x4B52_4101,
    data2: 0x12D3,
    data3: 0x4001,
    data4: [0xA0, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01],
};

#[no_mangle]
pub static KRAIT_IID_ID3D12_COMMAND_QUEUE_X: KraitGuid = KraitGuid {
    data1: 0x4B52_4102,
    data2: 0x12D3,
    data3: 0x4002,
    data4: [0xA0, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02],
};

#[no_mangle]
pub static KRAIT_IID_ID3D12_COMMAND_LIST_X: KraitGuid = KraitGuid {
    data1: 0x4B52_4103,
    data2: 0x12D3,
    data3: 0x4003,
    data4: [0xA0, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03],
};

#[no_mangle]
pub static KRAIT_IID_ID3D12_RESOURCE_X: KraitGuid = KraitGuid {
    data1: 0x4B52_4104,
    data2: 0x12D3,
    data3: 0x4004,
    data4: [0xA0, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04],
};

#[no_mangle]
pub static KRAIT_IID_ID3D12_FENCE_X: KraitGuid = KraitGuid {
    data1: 0x4B52_4105,
    data2: 0x12D3,
    data3: 0x4005,
    data4: [0xA0, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05],
};

#[no_mangle]
pub static KRAIT_IID_ID3D12_PIPELINE_STATE_X: KraitGuid = KraitGuid {
    data1: 0x4B52_4106,
    data2: 0x12D3,
    data3: 0x4006,
    data4: [0xA0, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x06],
};

pub fn guid_to_string(g: &KraitGuid) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

pub fn guid_equals(a: &KraitGuid, b: &KraitGuid) -> bool {
    a == b
}

pub unsafe fn as_device<'a>(h: KraitD3D12DeviceXHandle) -> Option<&'a D3D12DeviceXProxy> {
    if h.is_null() {
        return None;
    }
    match &(*h.cast::<ComObject>()).inner {
        ComProxyInner::Device(d) => Some(d),
        _ => None,
    }
}

pub unsafe fn as_queue<'a>(
    h: KraitD3D12CommandQueueXHandle,
) -> Option<&'a D3D12CommandQueueXProxy> {
    if h.is_null() {
        return None;
    }
    match &(*h.cast::<ComObject>()).inner {
        ComProxyInner::CommandQueue(q) => Some(q),
        _ => None,
    }
}

pub unsafe fn as_cmd_list<'a>(
    h: KraitD3D12CommandListXHandle,
) -> Option<&'a D3D12GraphicsCommandListXProxy> {
    if h.is_null() {
        return None;
    }
    match &(*h.cast::<ComObject>()).inner {
        ComProxyInner::CommandList(cl) => Some(cl),
        _ => None,
    }
}

pub unsafe fn as_resource<'a>(h: KraitD3D12ResourceXHandle) -> Option<&'a D3D12ResourceXProxy> {
    if h.is_null() {
        return None;
    }
    match &(*h.cast::<ComObject>()).inner {
        ComProxyInner::Resource(r) => Some(r),
        _ => None,
    }
}

pub unsafe fn as_fence<'a>(h: KraitD3D12FenceXHandle) -> Option<&'a D3D12FenceXProxy> {
    if h.is_null() {
        return None;
    }
    match &(*h.cast::<ComObject>()).inner {
        ComProxyInner::Fence(f) => Some(f),
        _ => None,
    }
}

pub unsafe fn as_pso<'a>(
    h: KraitD3D12PipelineStateXHandle,
) -> Option<&'a D3D12PipelineStateXProxy> {
    if h.is_null() {
        return None;
    }
    match &(*h.cast::<ComObject>()).inner {
        ComProxyInner::PipelineState(p) => Some(p),
        _ => None,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XboxCreateDevice(
    gpu_index: u32,
    device_type: u32,
    out_device: *mut KraitD3D12DeviceXHandle,
) -> i32 {
    if out_device.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(state) = DeviceState::initialize(gpu_index, device_type) else {
        return KRAIT_STATUS_NOT_SUPPORTED;
    };
    *out_device = ComObject::into_raw(ComProxyInner::Device(D3D12DeviceXProxy { state }));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XQueryInterface(
    obj: *mut c_void,
    iid: *const KraitGuid,
    out_iface: *mut *mut c_void,
) -> i32 {
    if obj.is_null() || iid.is_null() || out_iface.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    ComObject::query_interface(obj, &*iid, out_iface)
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XAddRef(obj: *mut c_void) -> u32 {
    ComObject::add_ref(obj)
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XRelease(obj: *mut c_void) -> u32 {
    ComObject::release(obj)
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XGetCaps(
    device: KraitD3D12DeviceXHandle,
    out_caps: *mut KraitD3D12XCaps,
) -> i32 {
    let (Some(dev), false) = (as_device(device), out_caps.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_caps = dev.state.caps;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XConfigureVirtualMemory(
    device: KraitD3D12DeviceXHandle,
    gpu_va_base: u64,
    size: u64,
) -> i32 {
    let Some(dev) = as_device(device) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if size == 0 {
        return KRAIT_STATUS_NO_MEMORY;
    }
    if dev
        .state
        .uma_manager
        .ensure_region_mapped(gpu_va_base)
        .is_some()
    {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_NO_MEMORY
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XCreatePlacedResource(
    device: KraitD3D12DeviceXHandle,
    gpu_va: u64,
    desc: *const KraitResourceDescX,
    out_resource: *mut KraitD3D12ResourceXHandle,
) -> i32 {
    if desc.is_null() || out_resource.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(dev) = as_device(device) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(res) = dev.create_placed_resource(gpu_va, &*desc) else {
        return KRAIT_STATUS_NO_MEMORY;
    };
    *out_resource = ComObject::into_raw(ComProxyInner::Resource(res));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XCreateCommandQueue(
    device: KraitD3D12DeviceXHandle,
    out_queue: *mut KraitD3D12CommandQueueXHandle,
) -> i32 {
    if out_queue.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(dev) = as_device(device) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(q) = dev.create_command_queue() else {
        return KRAIT_STATUS_NO_MEMORY;
    };
    *out_queue = ComObject::into_raw(ComProxyInner::CommandQueue(q));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XCreateCommandList(
    device: KraitD3D12DeviceXHandle,
    out_list: *mut KraitD3D12CommandListXHandle,
) -> i32 {
    if out_list.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(dev) = as_device(device) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(cl) = dev.create_command_list() else {
        return KRAIT_STATUS_NO_MEMORY;
    };
    *out_list = ComObject::into_raw(ComProxyInner::CommandList(cl));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XCreateFence(
    device: KraitD3D12DeviceXHandle,
    initial_value: u64,
    out_fence: *mut KraitD3D12FenceXHandle,
) -> i32 {
    if out_fence.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(dev) = as_device(device) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_fence = ComObject::into_raw(ComProxyInner::Fence(dev.create_fence(initial_value)));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XCreateComputePipelineStateSpirv(
    device: KraitD3D12DeviceXHandle,
    spirv_words: *const u32,
    word_count: u64,
    entry_point: *const c_char,
    storage_buffer_bindings: u32,
    push_constant_bytes: u32,
    out_pso: *mut KraitD3D12PipelineStateXHandle,
) -> i32 {
    if spirv_words.is_null() || word_count == 0 || out_pso.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Ok(wc) = usize::try_from(word_count) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if !wc
        .checked_mul(core::mem::size_of::<u32>())
        .is_some_and(|b| b <= isize::MAX as usize)
    {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(dev) = as_device(device) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let bcount = storage_buffer_bindings.min(8);
    let mut dsl = vk::DescriptorSetLayout::null();
    if bcount > 0 {
        let mut bindings = Vec::with_capacity(bcount as usize);
        for i in 0..bcount {
            bindings.push(
                vk::DescriptorSetLayoutBinding::default()
                    .binding(i)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE),
            );
        }
        let dsl_ci = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        let Ok(created_dsl) = dev.state.device.create_descriptor_set_layout(&dsl_ci, None) else {
            return KRAIT_STATUS_NO_MEMORY;
        };
        dsl = created_dsl;
    }

    let pcr = [vk::PushConstantRange::default()
        .stage_flags(vk::ShaderStageFlags::COMPUTE)
        .offset(0)
        .size(push_constant_bytes)];
    let dsls = [dsl];
    let mut pl_ci = vk::PipelineLayoutCreateInfo::default();
    if dsl != vk::DescriptorSetLayout::null() {
        pl_ci = pl_ci.set_layouts(&dsls);
    }
    if push_constant_bytes > 0 {
        pl_ci = pl_ci.push_constant_ranges(&pcr);
    }
    let Ok(layout) = dev.state.device.create_pipeline_layout(&pl_ci, None) else {
        if dsl != vk::DescriptorSetLayout::null() {
            dev.state.device.destroy_descriptor_set_layout(dsl, None);
        }
        return KRAIT_STATUS_NO_MEMORY;
    };

    let words = core::slice::from_raw_parts(spirv_words, wc);
    let ep = if entry_point.is_null() {
        c"main"
    } else {
        CStr::from_ptr(entry_point)
    };
    let Some(pipeline) = dev.state.create_compute_pipeline_spirv(words, ep, layout) else {
        dev.state.device.destroy_pipeline_layout(layout, None);
        if dsl != vk::DescriptorSetLayout::null() {
            dev.state.device.destroy_descriptor_set_layout(dsl, None);
        }
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let pool_chain = Arc::new(Mutex::new(DescriptorPoolChain::new(
        vk::DescriptorType::STORAGE_BUFFER,
        bcount,
        256,
    )));
    *out_pso = ComObject::into_raw(ComProxyInner::PipelineState(D3D12PipelineStateXProxy::new(
        Arc::clone(&dev.state),
        true,
        pipeline,
        layout,
        dsl,
        pool_chain,
        bcount,
        push_constant_bytes,
    )));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "win64" fn D3D12XCreateGraphicsPipelineStateSpirv(
    device: KraitD3D12DeviceXHandle,
    vs_words: *const u32,
    vs_word_count: u64,
    fs_words: *const u32,
    fs_word_count: u64,
    entry_point: *const c_char,
    color_xg_format: u32,
    push_constant_bytes: u32,
    out_pso: *mut KraitD3D12PipelineStateXHandle,
) -> i32 {
    if vs_words.is_null()
        || vs_word_count == 0
        || fs_words.is_null()
        || fs_word_count == 0
        || out_pso.is_null()
    {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let (Ok(vsc), Ok(fsc)) = (
        usize::try_from(vs_word_count),
        usize::try_from(fs_word_count),
    ) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if !vsc
        .checked_mul(core::mem::size_of::<u32>())
        .is_some_and(|b| b <= isize::MAX as usize)
        || !fsc
            .checked_mul(core::mem::size_of::<u32>())
            .is_some_and(|b| b <= isize::MAX as usize)
    {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(dev) = as_device(device) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut vk_fmt = DeviceState::to_vulkan_format(color_xg_format);
    if vk_fmt == vk::Format::UNDEFINED {
        vk_fmt = vk::Format::R8G8B8A8_UNORM;
    }
    let pcr = [vk::PushConstantRange::default()
        .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
        .offset(0)
        .size(push_constant_bytes)];
    let mut pl_ci = vk::PipelineLayoutCreateInfo::default();
    if push_constant_bytes > 0 {
        pl_ci = pl_ci.push_constant_ranges(&pcr);
    }
    let Ok(layout) = dev.state.device.create_pipeline_layout(&pl_ci, None) else {
        return KRAIT_STATUS_NO_MEMORY;
    };
    let vs = core::slice::from_raw_parts(vs_words, vsc);
    let fs = core::slice::from_raw_parts(fs_words, fsc);
    let ep = if entry_point.is_null() {
        c"main"
    } else {
        CStr::from_ptr(entry_point)
    };
    let Some(pipeline) = DeviceState::create_graphics_pipeline_spirv_on(
        &dev.state.device,
        vs,
        fs,
        ep,
        vk_fmt,
        layout,
    ) else {
        dev.state.device.destroy_pipeline_layout(layout, None);
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_pso = ComObject::into_raw(ComProxyInner::PipelineState(D3D12PipelineStateXProxy::new(
        Arc::clone(&dev.state),
        false,
        pipeline,
        layout,
        vk::DescriptorSetLayout::null(),
        Arc::new(Mutex::new(DescriptorPoolChain::new(
            vk::DescriptorType::STORAGE_BUFFER,
            0,
            0,
        ))),
        0,
        push_constant_bytes,
    )));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XSetPipelineState(
    list: KraitD3D12CommandListXHandle,
    pso: KraitD3D12PipelineStateXHandle,
) -> i32 {
    let (Some(cl), Some(p)) = (as_cmd_list(list), as_pso(pso)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.set_pipeline_state(p) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XSetComputeRoot32BitConstants(
    list: KraitD3D12CommandListXHandle,
    dword_offset: u32,
    num_dwords: u32,
    data: *const u32,
) -> i32 {
    let (Some(cl), false) = (as_cmd_list(list), data.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if !(num_dwords as usize)
        .checked_mul(core::mem::size_of::<u32>())
        .is_some_and(|b| b <= isize::MAX as usize)
    {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let slice = core::slice::from_raw_parts(data, num_dwords as usize);
    if cl.set_root_32bit_constants(true, dword_offset, slice) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XSetGraphicsRoot32BitConstants(
    list: KraitD3D12CommandListXHandle,
    dword_offset: u32,
    num_dwords: u32,
    data: *const u32,
) -> i32 {
    let (Some(cl), false) = (as_cmd_list(list), data.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if !(num_dwords as usize)
        .checked_mul(core::mem::size_of::<u32>())
        .is_some_and(|b| b <= isize::MAX as usize)
    {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let slice = core::slice::from_raw_parts(data, num_dwords as usize);
    if cl.set_root_32bit_constants(false, dword_offset, slice) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XSetComputeRootBufferView(
    list: KraitD3D12CommandListXHandle,
    slot: u32,
    buffer: KraitD3D12ResourceXHandle,
    offset: u64,
) -> i32 {
    let (Some(cl), Some(buf)) = (as_cmd_list(list), as_resource(buffer)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.set_root_buffer_view(true, slot, buf, offset) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XSetGraphicsRootBufferView(
    list: KraitD3D12CommandListXHandle,
    slot: u32,
    buffer: KraitD3D12ResourceXHandle,
    offset: u64,
) -> i32 {
    let (Some(cl), Some(buf)) = (as_cmd_list(list), as_resource(buffer)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.set_root_buffer_view(false, slot, buf, offset) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XDispatch(
    list: KraitD3D12CommandListXHandle,
    gx: u32,
    gy: u32,
    gz: u32,
) -> i32 {
    let Some(cl) = as_cmd_list(list) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.dispatch(gx, gy, gz) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XDrawInstanced(
    list: KraitD3D12CommandListXHandle,
    vertex_count: u32,
    instance_count: u32,
    start_vertex: u32,
    start_instance: u32,
) -> i32 {
    let Some(cl) = as_cmd_list(list) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.draw_instanced(vertex_count, instance_count, start_vertex, start_instance) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XResetCommandList(list: KraitD3D12CommandListXHandle) -> i32 {
    let Some(cl) = as_cmd_list(list) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.reset() {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XCloseCommandList(list: KraitD3D12CommandListXHandle) -> i32 {
    let Some(cl) = as_cmd_list(list) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.close() {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XClearRenderTarget(
    list: KraitD3D12CommandListXHandle,
    target: KraitD3D12ResourceXHandle,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> i32 {
    let (Some(cl), Some(res)) = (as_cmd_list(list), as_resource(target)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.clear_render_target(res, r, g, b, a) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XUploadTiledTexture(
    list: KraitD3D12CommandListXHandle,
    dst_tex: KraitD3D12ResourceXHandle,
    tiled_src: *const c_void,
    tiled_src_size: u64,
    mip_level: u32,
    array_slice: u32,
) -> i32 {
    if tiled_src.is_null() || tiled_src_size == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Ok(src_len) = usize::try_from(tiled_src_size) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if src_len > isize::MAX as usize {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let (Some(cl), Some(res)) = (as_cmd_list(list), as_resource(dst_tex)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let slice = core::slice::from_raw_parts(tiled_src.cast::<u8>(), src_len);
    if cl.upload_tiled_texture(res, slice, mip_level, array_slice) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XWriteBufferImmediate(
    list: KraitD3D12CommandListXHandle,
    dst_buf: KraitD3D12ResourceXHandle,
    offset: u64,
    value: u32,
) -> i32 {
    let (Some(cl), Some(res)) = (as_cmd_list(list), as_resource(dst_buf)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.write_buffer_immediate(res, offset, value) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XCopyBuffer(
    list: KraitD3D12CommandListXHandle,
    dst_buf: KraitD3D12ResourceXHandle,
    dst_offset: u64,
    src_buf: KraitD3D12ResourceXHandle,
    src_offset: u64,
    size: u64,
) -> i32 {
    let (Some(cl), Some(dst), Some(src)) = (
        as_cmd_list(list),
        as_resource(dst_buf),
        as_resource(src_buf),
    ) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.copy_buffer(dst, dst_offset, src, src_offset, size) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XFlushCpuCache(
    list: KraitD3D12CommandListXHandle,
    gpu_va: u64,
    size: u64,
) -> i32 {
    let Some(cl) = as_cmd_list(list) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.flush_cpu_cache(gpu_va, size) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XInsertWaitUntilIdle(list: KraitD3D12CommandListXHandle) -> i32 {
    let Some(cl) = as_cmd_list(list) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.insert_wait_until_idle() {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XKickOff(list: KraitD3D12CommandListXHandle) -> i32 {
    let Some(cl) = as_cmd_list(list) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if cl.kick_off() {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XSuspend(list: KraitD3D12CommandListXHandle) -> i32 {
    if let Some(cl) = as_cmd_list(list) {
        cl.suspend();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XResume(list: KraitD3D12CommandListXHandle) -> i32 {
    if let Some(cl) = as_cmd_list(list) {
        cl.resume();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XExecuteCommandLists(
    queue: KraitD3D12CommandQueueXHandle,
    count: u32,
    lists: *const KraitD3D12CommandListXHandle,
) -> i32 {
    if lists.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !(count as usize)
        .checked_mul(core::mem::size_of::<KraitD3D12CommandListXHandle>())
        .is_some_and(|b| b <= isize::MAX as usize)
    {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(q) = as_queue(queue) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let slice = core::slice::from_raw_parts(lists, count as usize);
    let mut seen = Vec::with_capacity(slice.len());
    let mut cls = Vec::with_capacity(slice.len());
    for &h in slice {
        if h.is_null() {
            continue;
        }
        if seen.contains(&h) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        seen.push(h);
        if let Some(cl) = as_cmd_list(h) {
            cls.push(cl);
        }
    }
    if q.execute_command_lists(&cls) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XSignalFence(
    queue: KraitD3D12CommandQueueXHandle,
    fence: KraitD3D12FenceXHandle,
    value: u64,
) -> i32 {
    let (Some(q), Some(f)) = (as_queue(queue), as_fence(fence)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if q.signal(f, value) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XGetFenceCompletedValue(fence: KraitD3D12FenceXHandle) -> u64 {
    as_fence(fence).map_or(0, D3D12FenceXProxy::get_completed_value)
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XWaitForFence(
    fence: KraitD3D12FenceXHandle,
    value: u64,
    timeout_ns: u64,
) -> i32 {
    let Some(f) = as_fence(fence) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if f.wait_for_value(value, timeout_ns) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XRegisterFrameEvents(
    queue: KraitD3D12CommandQueueXHandle,
    target_hz: u64,
) -> i32 {
    let Some(q) = as_queue(queue) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if q.register_frame_events(target_hz) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XWaitFrameEvent(
    queue: KraitD3D12CommandQueueXHandle,
    event_type: u32,
    out_frame_index: *mut u64,
    out_timestamp_ns: *mut u64,
) -> i32 {
    if out_frame_index.is_null() || out_timestamp_ns.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(q) = as_queue(queue) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let (idx, ts) = q.wait_frame_event(event_type);
    *out_frame_index = idx;
    *out_timestamp_ns = ts;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XPresentX(
    queue: KraitD3D12CommandQueueXHandle,
    params: *const KraitPresentParamsX,
) -> i32 {
    if params.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(q) = as_queue(queue) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if q.present_x(&*params) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XGetRuntimeStats(
    out_stats: *mut KraitRuntimeStatsSnapshot,
) -> i32 {
    if out_stats.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_stats = KraitRuntimeStats::instance().snapshot();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XAttachWsiSurface(
    queue: KraitD3D12CommandQueueXHandle,
    vk_swapchain_handle: u64,
) -> i32 {
    let Some(q) = as_queue(queue) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if q.attach_wsi_swapchain(vk_swapchain_handle) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XDetachWsiSurface(queue: KraitD3D12CommandQueueXHandle) -> i32 {
    let Some(q) = as_queue(queue) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    q.detach_wsi_swapchain();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn D3D12XGetWsiPresentCount(
    queue: KraitD3D12CommandQueueXHandle,
    out_count: *mut u64,
) -> i32 {
    if out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(q) = as_queue(queue) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_count = q.wsi_present_count();
    KRAIT_STATUS_SUCCESS
}
