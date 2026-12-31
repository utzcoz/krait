// SPDX-License-Identifier: GPL-3.0-only

use crate::device::{DescriptorPoolChain, DeviceState, PresentPushConstants, PIX_ACTIVE_CMD};
use crate::lock_or_recover;
use crate::stats::KraitRuntimeStats;
use crate::{
    guid_equals, guid_to_string, KraitGuid, KRAIT_D3D12_RES_TEXTURE2D, KRAIT_E_NOINTERFACE,
    KRAIT_FRAME_EVENT_VSYNC, KRAIT_IID_ID3D12_COMMAND_LIST_X, KRAIT_IID_ID3D12_COMMAND_QUEUE_X,
    KRAIT_IID_ID3D12_DEVICE_X, KRAIT_IID_ID3D12_FENCE_X, KRAIT_IID_ID3D12_PIPELINE_STATE_X,
    KRAIT_IID_ID3D12_RESOURCE_X, KRAIT_IID_IUNKNOWN,
};
use ash::vk::{self, Handle};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use krait_kernelx::log::{KraitLogger, LogChannel, LogLevel};
use krait_xg::{AddrLibGfx10, KraitXgTexture2DDesc, KraitXgTextureLayout};
use krait_xmem::UmaRegionRegistry;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

fn is_depth_format(fmt: vk::Format) -> bool {
    matches!(fmt, vk::Format::D32_SFLOAT | vk::Format::D24_UNORM_S8_UINT)
}

fn is_block_compressed_format(fmt: vk::Format) -> bool {
    matches!(
        fmt,
        vk::Format::BC1_RGBA_UNORM_BLOCK
            | vk::Format::BC2_UNORM_BLOCK
            | vk::Format::BC3_UNORM_BLOCK
            | vk::Format::BC4_UNORM_BLOCK
            | vk::Format::BC5_UNORM_BLOCK
            | vk::Format::BC6H_UFLOAT_BLOCK
            | vk::Format::BC7_UNORM_BLOCK
    )
}

fn image_aspect_for_format(fmt: vk::Format) -> vk::ImageAspectFlags {
    match fmt {
        vk::Format::D24_UNORM_S8_UINT => {
            vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL
        }
        vk::Format::D32_SFLOAT => vk::ImageAspectFlags::DEPTH,
        _ => vk::ImageAspectFlags::COLOR,
    }
}

fn view_aspect_for_format(fmt: vk::Format) -> vk::ImageAspectFlags {
    if is_depth_format(fmt) {
        vk::ImageAspectFlags::DEPTH
    } else {
        vk::ImageAspectFlags::COLOR
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KraitResourceDescX {
    pub resource_type: u32,
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    pub format: u32,
    pub swizzle_mode: u32,
    pub buffer_size: u64,
    pub flags: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KraitHdr10Metadata {
    pub red_primary: [u16; 2],
    pub green_primary: [u16; 2],
    pub blue_primary: [u16; 2],
    pub white_point: [u16; 2],
    pub max_mastering_luminance: u32,
    pub min_mastering_luminance: u32,
    pub max_content_light_level: u16,
    pub max_frame_average_light_level: u16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitPresentPlaneParams {
    pub resource: *mut c_void,
    pub src_x: u32,
    pub src_y: u32,
    pub src_width: u32,
    pub src_height: u32,
    pub tint: [f32; 4],
}

impl Default for KraitPresentPlaneParams {
    fn default() -> Self {
        Self {
            resource: core::ptr::null_mut(),
            src_x: 0,
            src_y: 0,
            src_width: 0,
            src_height: 0,
            tint: [0.0; 4],
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KraitPresentParamsX {
    pub plane_count: u32,
    pub swap_interval: u32,
    pub has_hdr_metadata: u32,
    pub reserved: u32,
    pub hdr: KraitHdr10Metadata,
    pub planes: [KraitPresentPlaneParams; 2],
}

fn monotonic_origin() -> Instant {
    static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *ORIGIN.get_or_init(Instant::now)
}

fn now_ns() -> u64 {
    monotonic_origin().elapsed().as_nanos() as u64
}

#[allow(clippy::large_enum_variant)]
pub enum ComProxyInner {
    Device(D3D12DeviceXProxy),
    CommandQueue(D3D12CommandQueueXProxy),
    CommandList(D3D12GraphicsCommandListXProxy),
    Resource(D3D12ResourceXProxy),
    Fence(D3D12FenceXProxy),
    PipelineState(D3D12PipelineStateXProxy),
}

pub struct ComObject {
    ref_count: AtomicU32,
    pub inner: ComProxyInner,
}

impl ComObject {
    pub fn into_raw(inner: ComProxyInner) -> *mut c_void {
        Box::into_raw(Box::new(Self {
            ref_count: AtomicU32::new(1),
            inner,
        }))
        .cast()
    }

    pub unsafe fn add_ref(ptr: *mut c_void) -> u32 {
        if ptr.is_null() {
            return 0;
        }
        let obj = &*ptr.cast::<Self>();
        obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub unsafe fn release(ptr: *mut c_void) -> u32 {
        if ptr.is_null() {
            return 0;
        }
        let obj_ptr = ptr.cast::<Self>();
        let mut cur = (*obj_ptr).ref_count.load(Ordering::Acquire);
        loop {
            if cur == 0 {
                return 0;
            }
            match (*obj_ptr).ref_count.compare_exchange_weak(
                cur,
                cur - 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    let rem = cur - 1;
                    if rem == 0 {
                        drop(Box::from_raw(obj_ptr));
                    }
                    return rem;
                }
                Err(next) => cur = next,
            }
        }
    }

    pub unsafe fn query_interface(
        ptr: *mut c_void,
        iid: &KraitGuid,
        out_iface: *mut *mut c_void,
    ) -> i32 {
        if ptr.is_null() || out_iface.is_null() {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        *out_iface = core::ptr::null_mut();
        let obj = &*ptr.cast::<Self>();
        let matched = guid_equals(iid, &KRAIT_IID_IUNKNOWN)
            || match &obj.inner {
                ComProxyInner::Device(_) => guid_equals(iid, &KRAIT_IID_ID3D12_DEVICE_X),
                ComProxyInner::CommandQueue(_) => {
                    guid_equals(iid, &KRAIT_IID_ID3D12_COMMAND_QUEUE_X)
                }
                ComProxyInner::CommandList(_) => guid_equals(iid, &KRAIT_IID_ID3D12_COMMAND_LIST_X),
                ComProxyInner::Resource(_) => guid_equals(iid, &KRAIT_IID_ID3D12_RESOURCE_X),
                ComProxyInner::Fence(_) => guid_equals(iid, &KRAIT_IID_ID3D12_FENCE_X),
                ComProxyInner::PipelineState(_) => {
                    guid_equals(iid, &KRAIT_IID_ID3D12_PIPELINE_STATE_X)
                }
            };
        if matched {
            obj.ref_count.fetch_add(1, Ordering::Relaxed);
            *out_iface = ptr;
            KRAIT_STATUS_SUCCESS
        } else {
            KraitLogger::instance().log(
                LogChannel::D3d12xs,
                LogLevel::Warn,
                &format!("unknown QueryInterface GUID: {}", guid_to_string(iid)),
            );
            KRAIT_E_NOINTERFACE
        }
    }
}

pub struct D3D12DeviceXProxy {
    pub state: Arc<DeviceState>,
}

impl D3D12DeviceXProxy {
    pub fn create_placed_resource(
        &self,
        gpu_va: u64,
        desc: &KraitResourceDescX,
    ) -> Option<D3D12ResourceXProxy> {
        let binding = self.state.uma_manager.ensure_region_mapped(gpu_va)?;
        let offset = gpu_va.saturating_sub(binding.base_va);
        let mut res = D3D12ResourceXProxy {
            state: Arc::clone(&self.state),
            gpu_va,
            buffer_offset: offset,
            buffer_size: 0,
            desc: *desc,
            tex_layout: KraitXgTextureLayout::default(),
            aliased: false,
            vk_buffer: vk::Buffer::null(),
            vk_device_addr: 0,
            vk_image: vk::Image::null(),
            vk_image_mem: vk::DeviceMemory::null(),
            vk_image_view: vk::ImageView::null(),
            vk_format: vk::Format::UNDEFINED,
            current_layout: Mutex::new(vk::ImageLayout::UNDEFINED),
        };

        let mut range_size = desc.buffer_size;
        if desc.resource_type == KRAIT_D3D12_RES_TEXTURE2D {
            let xg_desc = KraitXgTexture2DDesc {
                width: desc.width,
                height: desc.height,
                array_size: 1,
                mip_levels: desc.mip_levels.max(1),
                format: desc.format,
                swizzle_mode: desc.swizzle_mode,
                bind_flags: 0,
                sample_count: 1,
            };
            let layout = AddrLibGfx10::compute_surface_layout(&xg_desc, self.state.device_type)?;
            range_size = layout.total_size_bytes;
            if range_size == 0
                || offset
                    .checked_add(range_size)
                    .is_none_or(|end| end > binding.size)
            {
                return None;
            }
            let vk_fmt = DeviceState::to_vulkan_format(desc.format);
            if vk_fmt == vk::Format::UNDEFINED {
                return None;
            }
            let usage = if is_depth_format(vk_fmt) {
                vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC
                    | vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
            } else if is_block_compressed_format(vk_fmt) {
                vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC
            } else {
                vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC
                    | vk::ImageUsageFlags::COLOR_ATTACHMENT
            };
            let ici = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(vk_fmt)
                .extent(vk::Extent3D {
                    width: desc.width,
                    height: desc.height,
                    depth: 1,
                })
                .mip_levels(xg_desc.mip_levels)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(usage)
                .initial_layout(vk::ImageLayout::UNDEFINED);
            let img = unsafe { self.state.device.create_image(&ici, None) }.ok()?;
            let req = unsafe { self.state.device.get_image_memory_requirements(img) };
            let mt = self
                .state
                .find_memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)
                .or_else(|| {
                    self.state
                        .find_memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::empty())
                });
            let Some(mem_type) = mt else {
                unsafe {
                    self.state.device.destroy_image(img, None);
                }
                return None;
            };
            let mai = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(mem_type);
            let Ok(mem) = (unsafe { self.state.device.allocate_memory(&mai, None) }) else {
                unsafe {
                    self.state.device.destroy_image(img, None);
                }
                return None;
            };
            if unsafe { self.state.device.bind_image_memory(img, mem, 0) }.is_err() {
                unsafe {
                    self.state.device.free_memory(mem, None);
                    self.state.device.destroy_image(img, None);
                }
                return None;
            }
            let ivci = vk::ImageViewCreateInfo::default()
                .image(img)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(vk_fmt)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: view_aspect_for_format(vk_fmt),
                    base_mip_level: 0,
                    level_count: xg_desc.mip_levels,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            let Ok(view) = (unsafe { self.state.device.create_image_view(&ivci, None) }) else {
                unsafe {
                    self.state.device.free_memory(mem, None);
                    self.state.device.destroy_image(img, None);
                }
                return None;
            };
            res.vk_image = img;
            res.vk_image_mem = mem;
            res.vk_image_view = view;
            res.vk_format = vk_fmt;
            res.tex_layout = layout;
        } else if range_size == 0
            || offset
                .checked_add(range_size)
                .is_none_or(|end| end > binding.size)
        {
            return None;
        }
        res.vk_buffer = binding.buffer;
        res.buffer_size = range_size;
        res.vk_device_addr = if binding.device_addr != 0 {
            binding.device_addr + offset
        } else {
            0
        };
        res.aliased = self.state.record_alias_range(gpu_va, range_size);
        Some(res)
    }

    pub fn create_command_list(&self) -> Option<D3D12GraphicsCommandListXProxy> {
        D3D12GraphicsCommandListXProxy::new(Arc::clone(&self.state))
    }

    pub fn create_command_queue(&self) -> Option<D3D12CommandQueueXProxy> {
        D3D12CommandQueueXProxy::new(Arc::clone(&self.state))
    }

    pub fn create_fence(&self, initial_value: u64) -> D3D12FenceXProxy {
        D3D12FenceXProxy::new(Arc::clone(&self.state), initial_value)
    }
}

pub struct D3D12ResourceXProxy {
    state: Arc<DeviceState>,
    pub gpu_va: u64,
    pub buffer_offset: u64,
    pub buffer_size: u64,
    pub desc: KraitResourceDescX,
    pub tex_layout: KraitXgTextureLayout,
    pub aliased: bool,
    pub vk_buffer: vk::Buffer,
    pub vk_device_addr: vk::DeviceAddress,
    pub vk_image: vk::Image,
    pub vk_image_mem: vk::DeviceMemory,
    pub vk_image_view: vk::ImageView,
    pub vk_format: vk::Format,
    current_layout: Mutex<vk::ImageLayout>,
}

impl D3D12ResourceXProxy {
    pub fn current_layout(&self) -> vk::ImageLayout {
        *lock_or_recover(&self.current_layout)
    }

    pub fn set_current_layout(&self, layout: vk::ImageLayout) {
        *lock_or_recover(&self.current_layout) = layout;
    }
}

impl Drop for D3D12ResourceXProxy {
    fn drop(&mut self) {
        if self.gpu_va != 0 && self.buffer_size > 0 {
            self.state.remove_alias_range(self.gpu_va, self.buffer_size);
        }
        unsafe {
            if self.vk_image_view != vk::ImageView::null() {
                self.state
                    .device
                    .destroy_image_view(self.vk_image_view, None);
            }
            if self.vk_image != vk::Image::null() {
                self.state.device.destroy_image(self.vk_image, None);
            }
            if self.vk_image_mem != vk::DeviceMemory::null() {
                self.state.device.free_memory(self.vk_image_mem, None);
            }
        }
    }
}

struct FenceSubmitState {
    vk_fence: vk::Fence,
    pending_value: u64,
    submitted: bool,
}

pub struct D3D12FenceXProxy {
    state: Arc<DeviceState>,
    fence_state: Mutex<FenceSubmitState>,
    completed_value: AtomicU64,
    wait_lock: Mutex<u64>,
    wait_cv: Condvar,
    readback_ranges: Mutex<Vec<(u64, u64)>>,
}

impl D3D12FenceXProxy {
    pub fn new(state: Arc<DeviceState>, initial_value: u64) -> Self {
        let fci = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        let vk_fence =
            unsafe { state.device.create_fence(&fci, None) }.unwrap_or(vk::Fence::null());
        Self {
            state,
            fence_state: Mutex::new(FenceSubmitState {
                vk_fence,
                pending_value: initial_value,
                submitted: false,
            }),
            completed_value: AtomicU64::new(initial_value),
            wait_lock: Mutex::new(initial_value),
            wait_cv: Condvar::new(),
            readback_ranges: Mutex::new(Vec::new()),
        }
    }

    pub fn get_completed_value(&self) -> u64 {
        let signaled_pending = {
            let mut fs = lock_or_recover(&self.fence_state);
            if fs.submitted && fs.vk_fence != vk::Fence::null() {
                if let Ok(true) = unsafe { self.state.device.get_fence_status(fs.vk_fence) } {
                    fs.submitted = false;
                    Some(fs.pending_value)
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(pv) = signaled_pending {
            if pv > self.completed_value.load(Ordering::Relaxed) {
                self.mark_completed(pv);
            }
        }
        self.completed_value.load(Ordering::Acquire)
    }

    pub fn mark_completed(&self, value: u64) {
        let mut prev = self.completed_value.load(Ordering::Relaxed);
        while value > prev {
            match self.completed_value.compare_exchange_weak(
                prev,
                value,
                Ordering::Release,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(actual) => prev = actual,
            }
        }
        {
            let mut guard = lock_or_recover(&self.wait_lock);
            if value > *guard {
                *guard = value;
            }
            self.wait_cv.notify_all();
        }
        let ranges = std::mem::take(&mut *lock_or_recover(&self.readback_ranges));
        for (va, sz) in ranges {
            self.state.uma_manager.readback_gpu_to_host(va, sz);
        }
    }

    pub fn wait_for_value(&self, value: u64, timeout_ns: u64) -> bool {
        if self.get_completed_value() >= value {
            return true;
        }
        let waited_pending = {
            let mut fs = lock_or_recover(&self.fence_state);
            if fs.submitted && fs.pending_value >= value && fs.vk_fence != vk::Fence::null() {
                if unsafe {
                    self.state
                        .device
                        .wait_for_fences(&[fs.vk_fence], true, timeout_ns)
                }
                .is_err()
                {
                    return false;
                }
                fs.submitted = false;
                Some(fs.pending_value)
            } else {
                None
            }
        };
        if let Some(pv) = waited_pending {
            self.mark_completed(pv);
            return self.get_completed_value() >= value;
        }
        let deadline = if timeout_ns == u64::MAX {
            None
        } else {
            Instant::now().checked_add(Duration::from_nanos(timeout_ns))
        };
        let mut guard = lock_or_recover(&self.wait_lock);
        loop {
            if *guard >= value || self.get_completed_value() >= value {
                return true;
            }
            if let Some(dl) = deadline {
                let Some(rem) = dl.checked_duration_since(Instant::now()) else {
                    return false;
                };
                if rem.is_zero() {
                    return false;
                }
                let (g, res) = self
                    .wait_cv
                    .wait_timeout(guard, rem)
                    .unwrap_or_else(PoisonError::into_inner);
                guard = g;
                if res.timed_out() && *guard < value && self.get_completed_value() < value {
                    return false;
                }
            } else {
                guard = self
                    .wait_cv
                    .wait(guard)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
    }

    pub fn register_readback_range(&self, va: u64, size: u64) {
        lock_or_recover(&self.readback_ranges).push((va, size));
    }
}

impl Drop for D3D12FenceXProxy {
    fn drop(&mut self) {
        let vk_fence = lock_or_recover(&self.fence_state).vk_fence;
        if vk_fence != vk::Fence::null() {
            unsafe {
                self.state.device.destroy_fence(vk_fence, None);
            }
        }
    }
}

pub struct D3D12PipelineStateXProxy {
    state: Arc<DeviceState>,
    pub is_compute: bool,
    pub pipeline: vk::Pipeline,
    pub layout: vk::PipelineLayout,
    pub dsl: vk::DescriptorSetLayout,
    pub pool: Arc<Mutex<DescriptorPoolChain>>,
    pub binding_count: u32,
    pub push_constant_bytes: u32,
}

impl D3D12PipelineStateXProxy {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        state: Arc<DeviceState>,
        is_compute: bool,
        pipeline: vk::Pipeline,
        layout: vk::PipelineLayout,
        dsl: vk::DescriptorSetLayout,
        pool: Arc<Mutex<DescriptorPoolChain>>,
        binding_count: u32,
        push_constant_bytes: u32,
    ) -> Self {
        Self {
            state,
            is_compute,
            pipeline,
            layout,
            dsl,
            pool,
            binding_count,
            push_constant_bytes,
        }
    }
}

impl Drop for D3D12PipelineStateXProxy {
    fn drop(&mut self) {
        unsafe {
            lock_or_recover(&self.pool).destroy_all(&self.state.device);
            if self.pipeline != vk::Pipeline::null() {
                self.state.device.destroy_pipeline(self.pipeline, None);
            }
            if self.layout != vk::PipelineLayout::null() {
                self.state.device.destroy_pipeline_layout(self.layout, None);
            }
            if self.dsl != vk::DescriptorSetLayout::null() {
                self.state
                    .device
                    .destroy_descriptor_set_layout(self.dsl, None);
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct RootBufferBinding {
    buffer: vk::Buffer,
    offset: u64,
    range: u64,
}

#[derive(Clone)]
struct BoundPsoInfo {
    is_compute: bool,
    layout: vk::PipelineLayout,
    dsl: vk::DescriptorSetLayout,
    binding_count: u32,
    push_constant_bytes: u32,
}

pub(crate) struct CommandListInner {
    state: Arc<DeviceState>,
    pool: vk::CommandPool,
    desc_pool: DescriptorPoolChain,
    pub cmd: vk::CommandBuffer,
    pub open: bool,
    temp_allocs: Vec<(vk::Buffer, vk::DeviceMemory)>,
    bound_pso: Option<BoundPsoInfo>,
    compute_constants: [u32; 64],
    graphics_constants: [u32; 64],
    compute_buffers: [RootBufferBinding; 8],
    graphics_buffers: [RootBufferBinding; 8],
}

impl CommandListInner {
    fn release_temp_allocations(&mut self) {
        for (buf, mem) in self.temp_allocs.drain(..) {
            unsafe {
                if buf != vk::Buffer::null() {
                    self.state.device.destroy_buffer(buf, None);
                }
                if mem != vk::DeviceMemory::null() {
                    self.state.device.free_memory(mem, None);
                }
            }
        }
    }

    pub unsafe fn set_debug_label(&self, kind: i32, label: *const c_char, color: u32) {
        if !self.open {
            return;
        }
        let Some(du) = self.state.debug_utils_dev.as_ref() else {
            return;
        };
        let label_cstr = if label.is_null() {
            c"PIX"
        } else {
            CStr::from_ptr(label)
        };
        let info = vk::DebugUtilsLabelEXT::default()
            .label_name(label_cstr)
            .color([
                ((color >> 16) & 0xFF) as f32 / 255.0,
                ((color >> 8) & 0xFF) as f32 / 255.0,
                (color & 0xFF) as f32 / 255.0,
                1.0,
            ]);
        match kind {
            1 => du.cmd_begin_debug_utils_label(self.cmd, &info),
            2 => du.cmd_end_debug_utils_label(self.cmd),
            3 => du.cmd_insert_debug_utils_label(self.cmd, &info),
            _ => {}
        }
    }
}

impl Drop for CommandListInner {
    fn drop(&mut self) {
        self.release_temp_allocations();
        self.desc_pool.destroy_all(&self.state.device);
        if self.pool != vk::CommandPool::null() {
            unsafe {
                self.state.device.destroy_command_pool(self.pool, None);
            }
        }
    }
}

pub struct D3D12GraphicsCommandListXProxy {
    state: Arc<DeviceState>,
    inner: Arc<Mutex<CommandListInner>>,
}

impl D3D12GraphicsCommandListXProxy {
    pub fn new(state: Arc<DeviceState>) -> Option<Self> {
        let pci = vk::CommandPoolCreateInfo::default()
            .queue_family_index(state.graphics_queue_family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let pool = unsafe { state.device.create_command_pool(&pci, None) }.ok()?;
        let cbai = vk::CommandBufferAllocateInfo::default()
            .command_pool(pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let Ok(mut cmds) = (unsafe { state.device.allocate_command_buffers(&cbai) }) else {
            unsafe {
                state.device.destroy_command_pool(pool, None);
            }
            return None;
        };
        let cmd = cmds.pop()?;
        let obj = Self {
            state: Arc::clone(&state),
            inner: Arc::new(Mutex::new(CommandListInner {
                state,
                pool,
                desc_pool: DescriptorPoolChain::new(vk::DescriptorType::STORAGE_BUFFER, 8, 64),
                cmd,
                open: false,
                temp_allocs: Vec::new(),
                bound_pso: None,
                compute_constants: [0; 64],
                graphics_constants: [0; 64],
                compute_buffers: [RootBufferBinding::default(); 8],
                graphics_buffers: [RootBufferBinding::default(); 8],
            })),
        };
        if !obj.reset() {
            return None;
        }
        Some(obj)
    }

    fn set_pix_active(&self) {
        if self.state.pix_labels_enabled.load(Ordering::Acquire) {
            *lock_or_recover(&PIX_ACTIVE_CMD) = Some(Arc::downgrade(&self.inner));
        }
    }

    fn clear_pix_active(&self) {
        let mut active = lock_or_recover(&PIX_ACTIVE_CMD);
        if let Some(ref weak) = *active {
            let self_weak = Arc::downgrade(&self.inner);
            if Weak::ptr_eq(weak, &self_weak) {
                *active = None;
            }
        }
    }

    fn allocate_staging_buffer(
        inner: &mut CommandListInner,
        size: u64,
        usage: vk::BufferUsageFlags,
    ) -> Option<(vk::Buffer, vk::DeviceMemory, *mut u8)> {
        if size == 0 {
            return None;
        }
        let bci = vk::BufferCreateInfo::default()
            .size(size)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let buf = unsafe { inner.state.device.create_buffer(&bci, None) }.ok()?;
        let req = unsafe { inner.state.device.get_buffer_memory_requirements(buf) };
        let Some(mt) = inner.state.find_memory_type(
            req.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        ) else {
            unsafe {
                inner.state.device.destroy_buffer(buf, None);
            }
            return None;
        };
        let mai = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mt);
        let Ok(mem) = (unsafe { inner.state.device.allocate_memory(&mai, None) }) else {
            unsafe {
                inner.state.device.destroy_buffer(buf, None);
            }
            return None;
        };
        if unsafe { inner.state.device.bind_buffer_memory(buf, mem, 0) }.is_err() {
            unsafe {
                inner.state.device.free_memory(mem, None);
                inner.state.device.destroy_buffer(buf, None);
            }
            return None;
        }
        let Ok(mapped) = (unsafe {
            inner
                .state
                .device
                .map_memory(mem, 0, size, vk::MemoryMapFlags::empty())
        }) else {
            unsafe {
                inner.state.device.free_memory(mem, None);
                inner.state.device.destroy_buffer(buf, None);
            }
            return None;
        };
        inner.temp_allocs.push((buf, mem));
        Some((buf, mem, mapped.cast::<u8>()))
    }

    fn transition_image(
        inner: &CommandListInner,
        image: vk::Image,
        aspect_mask: vk::ImageAspectFlags,
        old_layout: vk::ImageLayout,
        new_layout: vk::ImageLayout,
    ) {
        let (src_access, src_stage) = match old_layout {
            vk::ImageLayout::TRANSFER_DST_OPTIMAL => (
                vk::AccessFlags::TRANSFER_WRITE,
                vk::PipelineStageFlags::TRANSFER,
            ),
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL => (
                vk::AccessFlags::TRANSFER_READ,
                vk::PipelineStageFlags::TRANSFER,
            ),
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL => (
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            ),
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL => (
                vk::AccessFlags::SHADER_READ,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
            ),
            _ => (
                vk::AccessFlags::empty(),
                vk::PipelineStageFlags::TOP_OF_PIPE,
            ),
        };
        let (dst_access, dst_stage) = match new_layout {
            vk::ImageLayout::TRANSFER_DST_OPTIMAL => (
                vk::AccessFlags::TRANSFER_WRITE,
                vk::PipelineStageFlags::TRANSFER,
            ),
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL => (
                vk::AccessFlags::TRANSFER_READ,
                vk::PipelineStageFlags::TRANSFER,
            ),
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL => (
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            ),
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL => (
                vk::AccessFlags::SHADER_READ,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
            ),
            _ => (
                vk::AccessFlags::empty(),
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
            ),
        };

        let barrier = [vk::ImageMemoryBarrier::default()
            .old_layout(old_layout)
            .new_layout(new_layout)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .src_access_mask(src_access)
            .dst_access_mask(dst_access)
            .image(image)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask,
                base_mip_level: 0,
                level_count: vk::REMAINING_MIP_LEVELS,
                base_array_layer: 0,
                layer_count: vk::REMAINING_ARRAY_LAYERS,
            })];
        unsafe {
            inner.state.device.cmd_pipeline_barrier(
                inner.cmd,
                src_stage,
                dst_stage,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &barrier,
            );
        }
    }

    pub fn reset(&self) -> bool {
        let open = {
            let mut inner = lock_or_recover(&self.inner);
            inner.release_temp_allocations();
            let dev = inner.state.device.clone();
            inner.desc_pool.reset_all(&dev);
            inner.bound_pso = None;
            let _ = unsafe {
                inner
                    .state
                    .device
                    .reset_command_buffer(inner.cmd, vk::CommandBufferResetFlags::empty())
            };
            let bi = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            inner.open = unsafe { inner.state.device.begin_command_buffer(inner.cmd, &bi) }.is_ok();
            inner.open
        };
        if open {
            self.set_pix_active();
        } else {
            self.clear_pix_active();
        }
        open
    }

    pub fn close(&self) -> bool {
        self.clear_pix_active();
        let mut inner = lock_or_recover(&self.inner);
        if !inner.open {
            return false;
        }
        inner.open = false;
        unsafe { inner.state.device.end_command_buffer(inner.cmd) }.is_ok()
    }

    fn close_and_get_cmd(&self) -> vk::CommandBuffer {
        self.clear_pix_active();
        let mut inner = lock_or_recover(&self.inner);
        if inner.open {
            inner.open = false;
            let _ = unsafe { inner.state.device.end_command_buffer(inner.cmd) };
        }
        inner.cmd
    }

    pub fn clear_render_target(
        &self,
        target: &D3D12ResourceXProxy,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    ) -> bool {
        let inner = lock_or_recover(&self.inner);
        if !inner.open
            || target.vk_image == vk::Image::null()
            || is_depth_format(target.vk_format)
            || is_block_compressed_format(target.vk_format)
        {
            return false;
        }
        let mut layout = lock_or_recover(&target.current_layout);
        Self::transition_image(
            &inner,
            target.vk_image,
            vk::ImageAspectFlags::COLOR,
            *layout,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        );
        let color = vk::ClearColorValue {
            float32: [r, g, b, a],
        };
        let range = [vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        }];
        unsafe {
            inner.state.device.cmd_clear_color_image(
                inner.cmd,
                target.vk_image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &color,
                &range,
            );
        }
        *layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        true
    }

    pub fn upload_tiled_texture(
        &self,
        dst_tex: &D3D12ResourceXProxy,
        tiled_src: &[u8],
        mip_level: u32,
        array_slice: u32,
    ) -> bool {
        let mut inner = lock_or_recover(&self.inner);
        if !inner.open || dst_tex.vk_image == vk::Image::null() {
            return false;
        }
        let d = dst_tex.desc;
        let layout = dst_tex.tex_layout;
        if mip_level >= layout.mip_levels || array_slice >= layout.array_size {
            return false;
        }
        let Some(fmt) = AddrLibGfx10::query_format_info(d.format) else {
            return false;
        };
        let m = &layout.mips[mip_level as usize];
        let Some(tight_row) = m.width_elements.checked_mul(fmt.bytes_per_element) else {
            return false;
        };
        let Some(linear_bytes) = u64::from(tight_row).checked_mul(u64::from(m.height_elements))
        else {
            return false;
        };
        if linear_bytes == 0 || m.slice_pitch_bytes == 0 {
            return false;
        }
        let Some(slice_off) = m
            .slice_pitch_bytes
            .checked_mul(u64::from(array_slice))
            .and_then(|v| m.offset_bytes.checked_add(v))
        else {
            return false;
        };
        let Some(slice_end) = slice_off.checked_add(m.slice_pitch_bytes) else {
            return false;
        };
        if slice_end > tiled_src.len() as u64 {
            return false;
        }
        if !usize::try_from(linear_bytes).is_ok_and(|n| n <= isize::MAX as usize) {
            return false;
        }

        let xg_desc = KraitXgTexture2DDesc {
            width: d.width,
            height: d.height,
            array_size: 1,
            mip_levels: d.mip_levels,
            format: d.format,
            swizzle_mode: d.swizzle_mode,
            bind_flags: 0,
            sample_count: 1,
        };

        let Some((linear_buf, linear_mem, linear_mapped)) = Self::allocate_staging_buffer(
            &mut inner,
            linear_bytes,
            vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::STORAGE_BUFFER,
        ) else {
            return false;
        };

        let gpu_ready = lock_or_recover(&inner.state.gpu_detiler).is_ready();
        let use_gpu_detile = linear_bytes >= AddrLibGfx10::GPU_DETILE_THRESHOLD_BYTES
            && (fmt.bytes_per_element & 3) == 0
            && gpu_ready;

        if use_gpu_detile {
            let slice_len = m.slice_pitch_bytes as usize;
            let slice_start = slice_off as usize;
            let Some(tiled_slice) = tiled_src.get(slice_start..slice_start + slice_len) else {
                return false;
            };
            let Some((tiled_buf, tiled_mem, tiled_mapped)) = Self::allocate_staging_buffer(
                &mut inner,
                m.slice_pitch_bytes,
                vk::BufferUsageFlags::STORAGE_BUFFER,
            ) else {
                return false;
            };
            unsafe {
                core::ptr::copy_nonoverlapping(tiled_slice.as_ptr(), tiled_mapped, slice_len);
                inner.state.device.unmap_memory(tiled_mem);
                inner.state.device.unmap_memory(linear_mem);
            }
            let ok = lock_or_recover(&inner.state.gpu_detiler).record_convert(
                inner.cmd,
                tiled_buf,
                0,
                m.slice_pitch_bytes,
                linear_buf,
                0,
                linear_bytes,
                &xg_desc,
                &layout,
                mip_level,
                array_slice,
                tight_row,
                false,
            );
            if !ok {
                return false;
            }
            let bmb = [vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                .buffer(linear_buf)
                .offset(0)
                .size(linear_bytes)];
            unsafe {
                inner.state.device.cmd_pipeline_barrier(
                    inner.cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &bmb,
                    &[],
                );
            }
        } else {
            let dst_slice =
                unsafe { core::slice::from_raw_parts_mut(linear_mapped, linear_bytes as usize) };
            let ok = AddrLibGfx10::copy_tiled_to_linear_cpu(
                &xg_desc,
                &layout,
                mip_level,
                array_slice,
                tiled_src,
                dst_slice,
                tight_row,
            );
            unsafe {
                inner.state.device.unmap_memory(linear_mem);
            }
            if !ok {
                return false;
            }
        }

        let mut img_layout = lock_or_recover(&dst_tex.current_layout);
        Self::transition_image(
            &inner,
            dst_tex.vk_image,
            image_aspect_for_format(dst_tex.vk_format),
            *img_layout,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        );
        let region = [vk::BufferImageCopy::default()
            .buffer_offset(0)
            .buffer_row_length(0)
            .buffer_image_height(0)
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: view_aspect_for_format(dst_tex.vk_format),
                mip_level,
                base_array_layer: array_slice,
                layer_count: 1,
            })
            .image_offset(vk::Offset3D { x: 0, y: 0, z: 0 })
            .image_extent(vk::Extent3D {
                width: m.width_pixels,
                height: m.height_pixels,
                depth: 1,
            })];
        unsafe {
            inner.state.device.cmd_copy_buffer_to_image(
                inner.cmd,
                linear_buf,
                dst_tex.vk_image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &region,
            );
        }
        Self::transition_image(
            &inner,
            dst_tex.vk_image,
            image_aspect_for_format(dst_tex.vk_format),
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        );
        *img_layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn composite_textured_quad(
        &self,
        present_pool: &mut DescriptorPoolChain,
        src_tex: &D3D12ResourceXProxy,
        dst_image: vk::Image,
        dst_view: vk::ImageView,
        dst_width: u32,
        dst_height: u32,
        tint: [f32; 4],
        clear_first: bool,
    ) -> bool {
        let inner = lock_or_recover(&self.inner);
        if !inner.open
            || src_tex.vk_image_view == vk::ImageView::null()
            || inner.state.present_pipeline == vk::Pipeline::null()
        {
            return false;
        }
        {
            let mut img_layout = lock_or_recover(&src_tex.current_layout);
            if *img_layout != vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL {
                Self::transition_image(
                    &inner,
                    src_tex.vk_image,
                    image_aspect_for_format(src_tex.vk_format),
                    *img_layout,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                );
                *img_layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
            }
        }

        let Some(set) = present_pool.allocate_set(&inner.state.device, inner.state.present_dsl)
        else {
            return false;
        };
        let img_info = [vk::DescriptorImageInfo::default()
            .sampler(inner.state.linear_sampler)
            .image_view(src_tex.vk_image_view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let writes = [vk::WriteDescriptorSet::default()
            .dst_set(set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(&img_info)];
        unsafe {
            inner.state.device.update_descriptor_sets(&writes, &[]);
        }

        let old_layout = if clear_first {
            vk::ImageLayout::UNDEFINED
        } else {
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
        };
        Self::transition_image(
            &inner,
            dst_image,
            vk::ImageAspectFlags::COLOR,
            old_layout,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        );

        let color_att = [vk::RenderingAttachmentInfo::default()
            .image_view(dst_view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(if clear_first {
                vk::AttachmentLoadOp::CLEAR
            } else {
                vk::AttachmentLoadOp::LOAD
            })
            .store_op(vk::AttachmentStoreOp::STORE)
            .clear_value(vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: [0.0, 0.0, 0.0, 1.0],
                },
            })];
        let ri = vk::RenderingInfo::default()
            .render_area(vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: vk::Extent2D {
                    width: dst_width,
                    height: dst_height,
                },
            })
            .layer_count(1)
            .color_attachments(&color_att);

        let pc = PresentPushConstants { tint };
        let pc_bytes = unsafe {
            core::slice::from_raw_parts(
                (&pc as *const PresentPushConstants).cast::<u8>(),
                core::mem::size_of::<PresentPushConstants>(),
            )
        };
        let vp = [vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: dst_width as f32,
            height: dst_height as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        }];
        let scissor = [vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: vk::Extent2D {
                width: dst_width,
                height: dst_height,
            },
        }];
        unsafe {
            inner.state.device.cmd_begin_rendering(inner.cmd, &ri);
            inner.state.device.cmd_set_viewport(inner.cmd, 0, &vp);
            inner.state.device.cmd_set_scissor(inner.cmd, 0, &scissor);
            inner.state.device.cmd_bind_pipeline(
                inner.cmd,
                vk::PipelineBindPoint::GRAPHICS,
                inner.state.present_pipeline,
            );
            inner.state.device.cmd_bind_descriptor_sets(
                inner.cmd,
                vk::PipelineBindPoint::GRAPHICS,
                inner.state.present_pipeline_layout,
                0,
                &[set],
                &[],
            );
            inner.state.device.cmd_push_constants(
                inner.cmd,
                inner.state.present_pipeline_layout,
                vk::ShaderStageFlags::FRAGMENT,
                0,
                pc_bytes,
            );
            inner.state.device.cmd_draw(inner.cmd, 3, 1, 0, 0);
            inner.state.device.cmd_end_rendering(inner.cmd);
        }
        true
    }

    pub fn write_buffer_immediate(
        &self,
        dst_buf: &D3D12ResourceXProxy,
        offset: u64,
        value: u32,
    ) -> bool {
        let inner = lock_or_recover(&self.inner);
        if !inner.open
            || dst_buf.vk_buffer == vk::Buffer::null()
            || (offset & 3) != 0
            || offset
                .checked_add(4)
                .is_none_or(|end| end > dst_buf.buffer_size)
        {
            return false;
        }
        let pre = [vk::MemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)];
        let post = [vk::MemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)];
        let bytes = value.to_ne_bytes();
        unsafe {
            inner.state.device.cmd_pipeline_barrier(
                inner.cmd,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &pre,
                &[],
                &[],
            );
            inner.state.device.cmd_update_buffer(
                inner.cmd,
                dst_buf.vk_buffer,
                dst_buf.buffer_offset + offset,
                &bytes,
            );
            inner.state.device.cmd_pipeline_barrier(
                inner.cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &post,
                &[],
                &[],
            );
        }
        true
    }

    pub fn copy_buffer(
        &self,
        dst_buf: &D3D12ResourceXProxy,
        dst_offset: u64,
        src_buf: &D3D12ResourceXProxy,
        src_offset: u64,
        size: u64,
    ) -> bool {
        let inner = lock_or_recover(&self.inner);
        if !inner.open
            || dst_buf.vk_buffer == vk::Buffer::null()
            || src_buf.vk_buffer == vk::Buffer::null()
        {
            return false;
        }
        if size == 0 {
            return true;
        }
        if src_offset
            .checked_add(size)
            .is_none_or(|end| end > src_buf.buffer_size)
            || dst_offset
                .checked_add(size)
                .is_none_or(|end| end > dst_buf.buffer_size)
        {
            return false;
        }
        let region = [vk::BufferCopy::default()
            .src_offset(src_buf.buffer_offset + src_offset)
            .dst_offset(dst_buf.buffer_offset + dst_offset)
            .size(size)];
        unsafe {
            inner.state.device.cmd_copy_buffer(
                inner.cmd,
                src_buf.vk_buffer,
                dst_buf.vk_buffer,
                &region,
            );
        }
        true
    }

    pub fn flush_cpu_cache(&self, gpu_va: u64, size: u64) -> bool {
        let inner = lock_or_recover(&self.inner);
        if !inner.open {
            return false;
        }
        if size > 0 && gpu_va != 0 {
            UmaRegionRegistry::instance().mark_cpu_dirty_range(gpu_va, size);
        }
        inner.state.uma_manager.flush_dirty_uploads(inner.cmd);
        true
    }

    pub fn insert_wait_until_idle(&self) -> bool {
        let inner = lock_or_recover(&self.inner);
        if !inner.open {
            return false;
        }
        let mb = [vk::MemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
            .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)];
        unsafe {
            inner.state.device.cmd_pipeline_barrier(
                inner.cmd,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &mb,
                &[],
                &[],
            );
        }
        true
    }

    pub fn kick_off(&self) -> bool {
        let inner = lock_or_recover(&self.inner);
        if !inner.open {
            return false;
        }
        inner.state.uma_manager.flush_dirty_uploads(inner.cmd);
        let mb = [vk::MemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
            .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)];
        unsafe {
            inner.state.device.cmd_pipeline_barrier(
                inner.cmd,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &mb,
                &[],
                &[],
            );
        }
        true
    }

    pub fn suspend(&self) {
        KraitLogger::instance().log(
            LogChannel::D3d12xs,
            LogLevel::Debug,
            "Suspend ignored on desktop Linux",
        );
    }

    pub fn resume(&self) {
        KraitLogger::instance().log(
            LogChannel::D3d12xs,
            LogLevel::Debug,
            "Resume ignored on desktop Linux",
        );
    }

    pub fn set_pipeline_state(&self, pso: &D3D12PipelineStateXProxy) -> bool {
        let mut inner = lock_or_recover(&self.inner);
        if !inner.open {
            return false;
        }
        inner.bound_pso = Some(BoundPsoInfo {
            is_compute: pso.is_compute,
            layout: pso.layout,
            dsl: pso.dsl,
            binding_count: pso.binding_count,
            push_constant_bytes: pso.push_constant_bytes,
        });
        let bp = if pso.is_compute {
            vk::PipelineBindPoint::COMPUTE
        } else {
            vk::PipelineBindPoint::GRAPHICS
        };
        unsafe {
            inner
                .state
                .device
                .cmd_bind_pipeline(inner.cmd, bp, pso.pipeline);
        }
        true
    }

    pub fn set_root_32bit_constants(&self, compute: bool, dword_offset: u32, data: &[u32]) -> bool {
        let start = dword_offset as usize;
        if start.saturating_add(data.len()) > 64 {
            return false;
        }
        let mut inner = lock_or_recover(&self.inner);
        let dst = if compute {
            &mut inner.compute_constants
        } else {
            &mut inner.graphics_constants
        };
        dst[start..start + data.len()].copy_from_slice(data);
        true
    }

    pub fn set_root_buffer_view(
        &self,
        compute: bool,
        slot: u32,
        buf: &D3D12ResourceXProxy,
        offset: u64,
    ) -> bool {
        if slot >= 8
            || buf.vk_buffer == vk::Buffer::null()
            || (buf.buffer_size > 0 && offset >= buf.buffer_size)
            || (buf.buffer_size == 0 && offset > 0)
        {
            return false;
        }
        let mut inner = lock_or_recover(&self.inner);
        let slots = if compute {
            &mut inner.compute_buffers
        } else {
            &mut inner.graphics_buffers
        };
        slots[slot as usize] = RootBufferBinding {
            buffer: buf.vk_buffer,
            offset: buf.buffer_offset + offset,
            range: if buf.buffer_size > offset {
                buf.buffer_size - offset
            } else {
                vk::WHOLE_SIZE
            },
        };
        true
    }

    fn bind_root_state(inner: &mut CommandListInner, compute: bool) {
        let Some(pso) = inner.bound_pso.clone() else {
            return;
        };
        let bp = if compute {
            vk::PipelineBindPoint::COMPUTE
        } else {
            vk::PipelineBindPoint::GRAPHICS
        };
        let bcount = pso.binding_count.min(8) as usize;
        if bcount > 0 && pso.dsl != vk::DescriptorSetLayout::null() {
            let set_opt = inner
                .desc_pool
                .allocate_set(&inner.state.device, pso.dsl)
                .inspect(|&set| {
                    let slots = if compute {
                        &inner.compute_buffers
                    } else {
                        &inner.graphics_buffers
                    };
                    let mut binfo = [vk::DescriptorBufferInfo::default(); 8];
                    let mut bindings = [0u32; 8];
                    let mut wcount = 0usize;
                    for (i, slot) in slots.iter().enumerate().take(bcount) {
                        if slot.buffer == vk::Buffer::null() {
                            continue;
                        }
                        binfo[wcount] = vk::DescriptorBufferInfo::default()
                            .buffer(slot.buffer)
                            .offset(slot.offset)
                            .range(slot.range);
                        bindings[wcount] = i as u32;
                        wcount += 1;
                    }
                    if wcount > 0 {
                        let mut writes = [vk::WriteDescriptorSet::default(); 8];
                        for i in 0..wcount {
                            writes[i] = vk::WriteDescriptorSet::default()
                                .dst_set(set)
                                .dst_binding(bindings[i])
                                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                                .buffer_info(core::slice::from_ref(&binfo[i]));
                        }
                        unsafe {
                            inner
                                .state
                                .device
                                .update_descriptor_sets(&writes[..wcount], &[]);
                        }
                    }
                });
            if let Some(set) = set_opt {
                unsafe {
                    inner.state.device.cmd_bind_descriptor_sets(
                        inner.cmd,
                        bp,
                        pso.layout,
                        0,
                        &[set],
                        &[],
                    );
                }
            }
        }
        if pso.push_constant_bytes > 0 {
            let sf = if compute {
                vk::ShaderStageFlags::COMPUTE
            } else {
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT
            };
            let src = if compute {
                &inner.compute_constants
            } else {
                &inner.graphics_constants
            };
            let byte_len = (pso.push_constant_bytes as usize).min(src.len() * 4);
            let src_bytes =
                unsafe { core::slice::from_raw_parts(src.as_ptr().cast::<u8>(), byte_len) };
            unsafe {
                inner
                    .state
                    .device
                    .cmd_push_constants(inner.cmd, pso.layout, sf, 0, src_bytes);
            }
        }
    }

    pub fn dispatch(&self, gx: u32, gy: u32, gz: u32) -> bool {
        let mut inner = lock_or_recover(&self.inner);
        if !inner.open || !matches!(inner.bound_pso, Some(ref p) if p.is_compute) {
            return false;
        }
        Self::bind_root_state(&mut inner, true);
        unsafe {
            inner.state.device.cmd_dispatch(inner.cmd, gx, gy, gz);
        }
        true
    }

    pub fn draw_instanced(
        &self,
        vertex_count: u32,
        instance_count: u32,
        start_vertex: u32,
        start_instance: u32,
    ) -> bool {
        let mut inner = lock_or_recover(&self.inner);
        if !inner.open || !matches!(inner.bound_pso, Some(ref p) if !p.is_compute) {
            return false;
        }
        Self::bind_root_state(&mut inner, false);
        let color_att = [vk::RenderingAttachmentInfo::default()
            .image_view(vk::ImageView::null())
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::DONT_CARE)
            .store_op(vk::AttachmentStoreOp::DONT_CARE)];
        let render_area = vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: vk::Extent2D {
                width: 1,
                height: 1,
            },
        };
        let rendering_info = vk::RenderingInfo::default()
            .render_area(render_area)
            .layer_count(1)
            .color_attachments(&color_att);
        let viewport = [vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            min_depth: 0.0,
            max_depth: 1.0,
        }];
        let scissor = [render_area];
        unsafe {
            inner
                .state
                .device
                .cmd_begin_rendering(inner.cmd, &rendering_info);
            inner.state.device.cmd_set_viewport(inner.cmd, 0, &viewport);
            inner.state.device.cmd_set_scissor(inner.cmd, 0, &scissor);
            inner.state.device.cmd_draw(
                inner.cmd,
                vertex_count,
                instance_count,
                start_vertex,
                start_instance,
            );
            inner.state.device.cmd_end_rendering(inner.cmd);
        }
        true
    }
}

impl Drop for D3D12GraphicsCommandListXProxy {
    fn drop(&mut self) {
        self.clear_pix_active();
    }
}

struct CommandQueueInner {
    state: Arc<DeviceState>,
    swap_image: vk::Image,
    swap_mem: vk::DeviceMemory,
    swap_view: vk::ImageView,
    swap_width: u32,
    swap_height: u32,
    target_hz: u64,
    frame_index: u64,
    last_present_ns: u64,
    last_present_mode_name: &'static str,
    has_last_hdr: bool,
    last_hdr: KraitHdr10Metadata,
    wsi: Option<crate::wsi::WsiSwapchain>,
    present_list: Option<D3D12GraphicsCommandListXProxy>,
    present_pool: DescriptorPoolChain,
}

impl CommandQueueInner {
    fn ensure_swapchain_target(&mut self, width: u32, height: u32) -> bool {
        if self.swap_image != vk::Image::null()
            && self.swap_width == width
            && self.swap_height == height
        {
            return true;
        }
        self.destroy_swapchain_target();

        let ici = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::R8G8B8A8_UNORM)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(
                vk::ImageUsageFlags::COLOR_ATTACHMENT
                    | vk::ImageUsageFlags::TRANSFER_SRC
                    | vk::ImageUsageFlags::TRANSFER_DST,
            )
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let Ok(img) = (unsafe { self.state.device.create_image(&ici, None) }) else {
            return false;
        };
        let req = unsafe { self.state.device.get_image_memory_requirements(img) };
        let Some(mt) = self
            .state
            .find_memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)
        else {
            unsafe {
                self.state.device.destroy_image(img, None);
            }
            return false;
        };
        let mai = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mt);
        let Ok(mem) = (unsafe { self.state.device.allocate_memory(&mai, None) }) else {
            unsafe {
                self.state.device.destroy_image(img, None);
            }
            return false;
        };
        if unsafe { self.state.device.bind_image_memory(img, mem, 0) }.is_err() {
            unsafe {
                self.state.device.free_memory(mem, None);
                self.state.device.destroy_image(img, None);
            }
            return false;
        }
        let ivci = vk::ImageViewCreateInfo::default()
            .image(img)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(vk::Format::R8G8B8A8_UNORM)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            });
        let Ok(view) = (unsafe { self.state.device.create_image_view(&ivci, None) }) else {
            unsafe {
                self.state.device.free_memory(mem, None);
                self.state.device.destroy_image(img, None);
            }
            return false;
        };
        self.swap_image = img;
        self.swap_mem = mem;
        self.swap_view = view;
        self.swap_width = width;
        self.swap_height = height;
        true
    }

    fn destroy_swapchain_target(&mut self) {
        unsafe {
            if self.swap_view != vk::ImageView::null() {
                self.state.device.destroy_image_view(self.swap_view, None);
            }
            if self.swap_image != vk::Image::null() {
                self.state.device.destroy_image(self.swap_image, None);
            }
            if self.swap_mem != vk::DeviceMemory::null() {
                self.state.device.free_memory(self.swap_mem, None);
            }
        }
        self.swap_view = vk::ImageView::null();
        self.swap_image = vk::Image::null();
        self.swap_mem = vk::DeviceMemory::null();
        self.swap_width = 0;
        self.swap_height = 0;
    }
}

impl Drop for CommandQueueInner {
    fn drop(&mut self) {
        self.present_list.take();
        self.present_pool.destroy_all(&self.state.device);
        self.destroy_swapchain_target();
    }
}

pub struct D3D12CommandQueueXProxy {
    state: Arc<DeviceState>,
    queue: vk::Queue,
    submit_mutex: Mutex<()>,
    inner: Mutex<CommandQueueInner>,
}

impl D3D12CommandQueueXProxy {
    pub fn new(state: Arc<DeviceState>) -> Option<Self> {
        let queue = state.graphics_queue;
        let present_list = D3D12GraphicsCommandListXProxy::new(Arc::clone(&state))?;
        let present_pool =
            DescriptorPoolChain::new(vk::DescriptorType::COMBINED_IMAGE_SAMPLER, 1, 256);
        Some(Self {
            state: Arc::clone(&state),
            queue,
            submit_mutex: Mutex::new(()),
            inner: Mutex::new(CommandQueueInner {
                state,
                swap_image: vk::Image::null(),
                swap_mem: vk::DeviceMemory::null(),
                swap_view: vk::ImageView::null(),
                swap_width: 0,
                swap_height: 0,
                target_hz: 60,
                frame_index: 0,
                last_present_ns: 0,
                last_present_mode_name: "FIFO",
                has_last_hdr: false,
                last_hdr: KraitHdr10Metadata::default(),
                wsi: None,
                present_list: Some(present_list),
                present_pool,
            }),
        })
    }

    pub fn attach_wsi_swapchain(&self, raw_swapchain: u64) -> bool {
        let sw = vk::SwapchainKHR::from_raw(raw_swapchain);
        let enable_hdr = self.state.caps.has_hdr_metadata != 0;
        let Some(wsi) = crate::wsi::WsiSwapchain::from_existing(
            &self.state.instance,
            &self.state.device,
            sw,
            enable_hdr,
        ) else {
            return false;
        };
        lock_or_recover(&self.inner).wsi = Some(wsi);
        true
    }

    pub fn detach_wsi_swapchain(&self) {
        lock_or_recover(&self.inner).wsi = None;
    }

    pub fn wsi_present_count(&self) -> u64 {
        lock_or_recover(&self.inner)
            .wsi
            .as_ref()
            .map_or(0, crate::wsi::WsiSwapchain::present_count)
    }

    pub fn last_present_mode_name(&self) -> &'static str {
        lock_or_recover(&self.inner).last_present_mode_name
    }

    pub fn execute_command_lists(&self, lists: &[&D3D12GraphicsCommandListXProxy]) -> bool {
        let _guard = lock_or_recover(&self.submit_mutex);
        if lists.is_empty() {
            return false;
        }
        let mut cbs = Vec::with_capacity(lists.len());
        for cl in lists {
            cbs.push(cl.close_and_get_cmd());
        }
        if cbs.is_empty() {
            return false;
        }
        let ok = self.state.submit_with_uma_flush(self.queue, &cbs);
        lock_or_recover(&self.state.gpu_detiler).reset_pools();
        self.state.update_stats();
        ok
    }

    pub fn signal(&self, fence: &D3D12FenceXProxy, value: u64) -> bool {
        let _guard = lock_or_recover(&self.submit_mutex);
        let submit_ok = {
            let mut fs = lock_or_recover(&fence.fence_state);
            if fs.vk_fence == vk::Fence::null() {
                false
            } else {
                let _q_guard = lock_or_recover(&self.state.queue_mutex);
                if unsafe { self.state.device.reset_fences(&[fs.vk_fence]) }.is_err() {
                    false
                } else {
                    let ok =
                        unsafe { self.state.device.queue_submit(self.queue, &[], fs.vk_fence) }
                            .is_ok();
                    if ok {
                        fs.pending_value = value;
                        fs.submitted = true;
                    }
                    ok
                }
            }
        };
        if !submit_ok {
            return false;
        }
        fence.wait_for_value(value, u64::MAX)
    }

    pub fn register_frame_events(&self, target_hz: u64) -> bool {
        let mut inner = lock_or_recover(&self.inner);
        inner.target_hz = target_hz.max(1);
        inner.last_present_ns = now_ns();
        true
    }

    pub fn wait_frame_event(&self, event_type: u32) -> (u64, u64) {
        let (target_hz, last_present_ns, frame_index) = {
            let inner = lock_or_recover(&self.inner);
            (inner.target_hz, inner.last_present_ns, inner.frame_index)
        };
        if std::env::var("KRAIT_FRAME_PACING").as_deref() == Ok("1")
            && event_type == KRAIT_FRAME_EVENT_VSYNC
            && target_hz > 0
            && last_present_ns > 0
        {
            let interval_ns = 1_000_000_000u64 / target_hz;
            let target_ns = last_present_ns.saturating_add(interval_ns);
            let now = now_ns();
            if target_ns > now {
                let sleep_ns = (target_ns - now).min(50_000_000);
                std::thread::sleep(Duration::from_nanos(sleep_ns));
            }
        }
        (frame_index, now_ns())
    }

    pub unsafe fn present_x(&self, params: &KraitPresentParamsX) -> bool {
        if params.plane_count == 0 || params.planes[0].resource.is_null() {
            return false;
        }
        let (w, h) = {
            let primary_obj = &*params.planes[0].resource.cast::<ComObject>();
            let ComProxyInner::Resource(ref primary) = primary_obj.inner else {
                return false;
            };
            let pw = if params.planes[0].src_width > 0 {
                params.planes[0].src_width
            } else {
                primary.desc.width
            };
            let ph = if params.planes[0].src_height > 0 {
                params.planes[0].src_height
            } else {
                primary.desc.height
            };
            (pw, ph)
        };
        let mut inner = lock_or_recover(&self.inner);
        if w == 0 || h == 0 || !inner.ensure_swapchain_target(w, h) {
            return false;
        }

        inner.last_present_mode_name = if params.swap_interval == 0 {
            "IMMEDIATE/MAILBOX"
        } else {
            "FIFO"
        };
        inner.has_last_hdr = params.has_hdr_metadata != 0;
        if inner.has_last_hdr {
            inner.last_hdr = params.hdr;
        }

        let t_start = now_ns();
        let Some(plist) = inner.present_list.take() else {
            return false;
        };
        let swap_image = inner.swap_image;
        let swap_view = inner.swap_view;
        let ok = (|| {
            if !plist.reset() {
                return false;
            }
            {
                let primary_obj = &*params.planes[0].resource.cast::<ComObject>();
                let ComProxyInner::Resource(ref primary) = primary_obj.inner else {
                    return false;
                };
                if !plist.composite_textured_quad(
                    &mut inner.present_pool,
                    primary,
                    swap_image,
                    swap_view,
                    w,
                    h,
                    params.planes[0].tint,
                    true,
                ) {
                    return false;
                }
            }
            if params.plane_count >= 2 && !params.planes[1].resource.is_null() {
                let ov_obj = &*params.planes[1].resource.cast::<ComObject>();
                if let ComProxyInner::Resource(ref overlay) = ov_obj.inner {
                    plist.composite_textured_quad(
                        &mut inner.present_pool,
                        overlay,
                        swap_image,
                        swap_view,
                        w,
                        h,
                        params.planes[1].tint,
                        false,
                    );
                }
            }
            if !plist.close() {
                return false;
            }
            let list_arr = [&plist];
            self.execute_command_lists(&list_arr)
        })();
        inner.present_list = Some(plist);
        // execute_command_lists waited for queue idle, so resetting the private queue pool is safe.
        inner.present_pool.reset_all(&self.state.device);
        if !ok {
            return false;
        }

        let now = now_ns();
        let frame_ms = if inner.last_present_ns > 0 {
            (now.saturating_sub(inner.last_present_ns)) as f64 / 1e6
        } else {
            (now.saturating_sub(t_start)) as f64 / 1e6
        };
        if let Some(ref mut wsi) = inner.wsi {
            if params.has_hdr_metadata != 0 {
                let _ = wsi.apply_hdr_metadata(&params.hdr);
            }
            let _ = wsi.present_image(self.queue, 0);
        }
        inner.last_present_ns = now;
        inner.frame_index += 1;
        drop(inner);
        KraitRuntimeStats::instance().record_frame_time_ms(frame_ms);
        KraitRuntimeStats::instance().set_validation_errors(self.state.validation_error_count());
        true
    }

    pub fn readback_presented_frame(&self) -> Option<(Vec<u8>, u32, u32)> {
        let inner = lock_or_recover(&self.inner);
        if inner.swap_image == vk::Image::null() || inner.swap_width == 0 || inner.swap_height == 0
        {
            return None;
        }
        let swap_image = inner.swap_image;
        let swap_width = inner.swap_width;
        let swap_height = inner.swap_height;
        let byte_size = u64::from(swap_width) * u64::from(swap_height) * 4;
        let bci = vk::BufferCreateInfo::default()
            .size(byte_size)
            .usage(vk::BufferUsageFlags::TRANSFER_DST);
        let staging = unsafe { self.state.device.create_buffer(&bci, None) }.ok()?;
        let req = unsafe { self.state.device.get_buffer_memory_requirements(staging) };
        let Some(mt) = self.state.find_memory_type(
            req.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        ) else {
            unsafe {
                self.state.device.destroy_buffer(staging, None);
            }
            return None;
        };
        let mai = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mt);
        let Ok(mem) = (unsafe { self.state.device.allocate_memory(&mai, None) }) else {
            unsafe {
                self.state.device.destroy_buffer(staging, None);
            }
            return None;
        };
        let _ = unsafe { self.state.device.bind_buffer_memory(staging, mem, 0) };

        let ok = self.state.run_immediate(|cmd| {
            let mut b = vk::ImageMemoryBarrier::default()
                .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(swap_image)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            unsafe {
                self.state.device.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    core::slice::from_ref(&b),
                );
                let reg = [vk::BufferImageCopy::default()
                    .image_subresource(vk::ImageSubresourceLayers {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    })
                    .image_extent(vk::Extent3D {
                        width: swap_width,
                        height: swap_height,
                        depth: 1,
                    })];
                self.state.device.cmd_copy_image_to_buffer(
                    cmd,
                    swap_image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    staging,
                    &reg,
                );
                b.old_layout = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
                b.new_layout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
                b.src_access_mask = vk::AccessFlags::TRANSFER_READ;
                b.dst_access_mask = vk::AccessFlags::COLOR_ATTACHMENT_WRITE;
                self.state.device.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    core::slice::from_ref(&b),
                );
            }
        });

        let mut out = None;
        if ok {
            if let Ok(mapped) = unsafe {
                self.state
                    .device
                    .map_memory(mem, 0, byte_size, vk::MemoryMapFlags::empty())
            } {
                let mut buf = vec![0u8; byte_size as usize];
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        mapped.cast::<u8>(),
                        buf.as_mut_ptr(),
                        byte_size as usize,
                    );
                    self.state.device.unmap_memory(mem);
                }
                out = Some((buf, swap_width, swap_height));
            }
        }
        unsafe {
            self.state.device.destroy_buffer(staging, None);
            self.state.device.free_memory(mem, None);
        }
        out
    }
}
