// SPDX-License-Identifier: GPL-3.0-only

use crate::lock_or_recover;
use crate::stats::KraitRuntimeStats;
use crate::uma_manager::UmaMemoryManager;
use ash::ext::debug_utils;
use ash::vk;
use krait_abi::{KRAIT_CONSOLE_DEVICE_SERIES_S, KRAIT_CONSOLE_DEVICE_SERIES_X};
use krait_kernelx::log::{KraitLogger, LogChannel, LogLevel};
use krait_telemetry::pix_set_label_callback;
use krait_xg::{
    XgGpuDetiler, KRAIT_XG_FMT_B8G8R8A8_UNORM, KRAIT_XG_FMT_BC1_UNORM, KRAIT_XG_FMT_BC2_UNORM,
    KRAIT_XG_FMT_BC3_UNORM, KRAIT_XG_FMT_BC4_UNORM, KRAIT_XG_FMT_BC5_UNORM, KRAIT_XG_FMT_BC6H_UF16,
    KRAIT_XG_FMT_BC7_UNORM, KRAIT_XG_FMT_D24_UNORM_S8_UINT, KRAIT_XG_FMT_D32_FLOAT,
    KRAIT_XG_FMT_R10G10B10A2_UNORM, KRAIT_XG_FMT_R11G11B10_FLOAT, KRAIT_XG_FMT_R16G16B16A16_FLOAT,
    KRAIT_XG_FMT_R32G32B32A32_FLOAT, KRAIT_XG_FMT_R32_UINT, KRAIT_XG_FMT_R8G8B8A8_UNORM,
    KRAIT_XG_FMT_R8G8_UNORM, KRAIT_XG_FMT_R8_UNORM,
};
use std::collections::HashSet;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

const PRESENT_QUAD_VERT_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/present_quad_vert.spv"));
const PRESENT_QUAD_FRAG_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/present_quad_frag.spv"));

fn spv_words(bytes: &[u8]) -> Vec<u32> {
    let (chunks, _) = bytes.as_chunks::<4>();
    chunks.iter().map(|&c| u32::from_le_bytes(c)).collect()
}

pub struct DescriptorPoolChain {
    pools: Vec<vk::DescriptorPool>,
    active_pool_idx: usize,
    descriptor_type: vk::DescriptorType,
    descriptors_per_set: u32,
    sets_per_pool: u32,
}

impl DescriptorPoolChain {
    pub fn new(
        descriptor_type: vk::DescriptorType,
        descriptors_per_set: u32,
        sets_per_pool: u32,
    ) -> Self {
        Self {
            pools: Vec::new(),
            active_pool_idx: 0,
            descriptor_type,
            descriptors_per_set,
            sets_per_pool,
        }
    }

    fn grow(&mut self, device: &ash::Device) -> Option<vk::DescriptorPool> {
        if self.descriptors_per_set == 0 || self.sets_per_pool == 0 {
            return None;
        }
        let desc_count = self.sets_per_pool.checked_mul(self.descriptors_per_set)?;
        let ps = [vk::DescriptorPoolSize::default()
            .ty(self.descriptor_type)
            .descriptor_count(desc_count)];
        let ci = vk::DescriptorPoolCreateInfo::default()
            .max_sets(self.sets_per_pool)
            .pool_sizes(&ps);
        let pool = unsafe { device.create_descriptor_pool(&ci, None) }.ok()?;
        self.pools.push(pool);
        Some(pool)
    }

    pub fn allocate_set(
        &mut self,
        device: &ash::Device,
        dsl: vk::DescriptorSetLayout,
    ) -> Option<vk::DescriptorSet> {
        if dsl == vk::DescriptorSetLayout::null() || self.descriptors_per_set == 0 {
            return None;
        }
        let dsls = [dsl];
        while self.active_pool_idx < self.pools.len() {
            let pool = self.pools[self.active_pool_idx];
            let dsai = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&dsls);
            match unsafe { device.allocate_descriptor_sets(&dsai) } {
                Ok(mut sets) => return sets.pop(),
                Err(vk::Result::ERROR_OUT_OF_POOL_MEMORY | vk::Result::ERROR_FRAGMENTED_POOL) => {
                    self.active_pool_idx += 1;
                }
                Err(_) => return None,
            }
        }
        let pool = self.grow(device)?;
        self.active_pool_idx = self.pools.len().saturating_sub(1);
        let dsai = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&dsls);
        unsafe { device.allocate_descriptor_sets(&dsai) }
            .ok()
            .and_then(|mut s| s.pop())
    }

    pub fn reset_all(&mut self, device: &ash::Device) {
        for &pool in &self.pools {
            if pool != vk::DescriptorPool::null() {
                let _ = unsafe {
                    device.reset_descriptor_pool(pool, vk::DescriptorPoolResetFlags::empty())
                };
            }
        }
        self.active_pool_idx = 0;
    }

    pub fn destroy_all(&mut self, device: &ash::Device) {
        for pool in self.pools.drain(..) {
            if pool != vk::DescriptorPool::null() {
                unsafe {
                    device.destroy_descriptor_pool(pool, None);
                }
            }
        }
    }
}

pub(crate) static PIX_ACTIVE_CMD: Mutex<Option<Weak<Mutex<crate::objects::CommandListInner>>>> =
    Mutex::new(None);

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitD3D12XCaps {
    pub api_version_major: u32,
    pub api_version_minor: u32,
    pub vendor_id: u32,
    pub device_id: u32,
    pub device_name: [c_char; 128],
    pub uma_tier: u32,
    pub uma_tracker: u32,
    pub has_external_host_mem: u8,
    pub has_buffer_device_address: u8,
    pub has_dynamic_rendering: u8,
    pub has_descriptor_buffer: u8,
    pub has_mesh_shader: u8,
    pub has_fragment_shading_rate: u8,
    pub has_ray_query: u8,
    pub has_subgroup_size_control: u8,
    pub has_hdr_metadata: u8,
    pub has_debug_utils: u8,
    pub validation_layer_active: u8,
    pub reserved: u8,
    pub min_subgroup_size: u32,
    pub max_subgroup_size: u32,
}

impl Default for KraitD3D12XCaps {
    fn default() -> Self {
        Self {
            api_version_major: 0,
            api_version_minor: 0,
            vendor_id: 0,
            device_id: 0,
            device_name: [0; 128],
            uma_tier: 0,
            uma_tracker: 0,
            has_external_host_mem: 0,
            has_buffer_device_address: 0,
            has_dynamic_rendering: 0,
            has_descriptor_buffer: 0,
            has_mesh_shader: 0,
            has_fragment_shading_rate: 0,
            has_ray_query: 0,
            has_subgroup_size_control: 0,
            has_hdr_metadata: 0,
            has_debug_utils: 0,
            validation_layer_active: 0,
            reserved: 0,
            min_subgroup_size: 0,
            max_subgroup_size: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PresentPushConstants {
    pub tint: [f32; 4],
}

unsafe extern "system" fn debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _types: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    user_data: *mut c_void,
) -> vk::Bool32 {
    if !user_data.is_null() && severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        let counter = &*user_data.cast::<AtomicU64>();
        counter.fetch_add(1, Ordering::Relaxed);
    }
    if !data.is_null() {
        let msg_ptr = (*data).p_message;
        if !msg_ptr.is_null() {
            let msg = CStr::from_ptr(msg_ptr).to_string_lossy();
            let level = if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
                LogLevel::Error
            } else {
                LogLevel::Warn
            };
            KraitLogger::instance().log(LogChannel::D3d12xs, level, &msg);
        }
    }
    vk::FALSE
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn pix_label_trampoline(kind: i32, label: *const c_char, color: u32) {
    let weak = lock_or_recover(&PIX_ACTIVE_CMD).clone();
    if let Some(arc) = weak.and_then(|w| w.upgrade()) {
        let cl = lock_or_recover(&arc);
        if cl.open {
            unsafe {
                cl.set_debug_label(kind, label, color);
            }
        }
    }
}

pub struct DeviceState {
    _entry: ash::Entry,
    pub instance: ash::Instance,
    pub debug_utils_inst: Option<debug_utils::Instance>,
    pub debug_utils_dev: Option<debug_utils::Device>,
    pub debug_messenger: Mutex<vk::DebugUtilsMessengerEXT>,
    pub validation_errors: Arc<AtomicU64>,
    pub phys_dev: vk::PhysicalDevice,
    pub device: ash::Device,
    pub graphics_queue: vk::Queue,
    pub graphics_queue_family: u32,
    pub queue_mutex: Arc<Mutex<()>>,
    pub device_type: u32,
    pub immediate_pool: Mutex<vk::CommandPool>,
    pub mem_props: vk::PhysicalDeviceMemoryProperties,
    pub caps: KraitD3D12XCaps,
    pub uma_manager: UmaMemoryManager,
    pub gpu_detiler: Mutex<XgGpuDetiler>,
    pub present_dsl: vk::DescriptorSetLayout,
    pub present_pipeline_layout: vk::PipelineLayout,
    pub present_pipeline: vk::Pipeline,
    pub linear_sampler: vk::Sampler,
    pub pix_labels_enabled: AtomicBool,
    pub alias_ranges: Mutex<Vec<(u64, u64)>>,
}

impl DeviceState {
    pub fn initialize(gpu_index: u32, device_type: u32) -> Option<Arc<Self>> {
        let normalized_type = if device_type == KRAIT_CONSOLE_DEVICE_SERIES_S {
            KRAIT_CONSOLE_DEVICE_SERIES_S
        } else {
            KRAIT_CONSOLE_DEVICE_SERIES_X
        };
        let mut selected_idx = gpu_index;
        if let Ok(env_idx) = std::env::var("KRAIT_GPU_INDEX") {
            if let Ok(parsed) = env_idx.parse::<u32>() {
                selected_idx = parsed;
            }
        }

        let entry = unsafe { ash::Entry::load() }.ok()?;
        let avail_inst_exts: HashSet<CString> = unsafe {
            entry
                .enumerate_instance_extension_properties(None)
                .unwrap_or_default()
        }
        .into_iter()
        .map(|p| unsafe { CStr::from_ptr(p.extension_name.as_ptr()) }.to_owned())
        .collect();

        let avail_layers: HashSet<String> = unsafe {
            entry
                .enumerate_instance_layer_properties()
                .unwrap_or_default()
        }
        .into_iter()
        .map(|l| {
            unsafe { CStr::from_ptr(l.layer_name.as_ptr()) }
                .to_string_lossy()
                .into_owned()
        })
        .collect();

        let mut caps = KraitD3D12XCaps::default();
        let mut req_inst_exts: Vec<*const c_char> = Vec::new();
        let debug_utils_name = debug_utils::NAME;
        if avail_inst_exts.contains(debug_utils_name) {
            req_inst_exts.push(debug_utils_name.as_ptr());
            caps.has_debug_utils = 1;
        }

        let mut req_layers: Vec<*const c_char> = Vec::new();
        let val_layer = c"VK_LAYER_KHRONOS_validation";
        if avail_layers.contains("VK_LAYER_KHRONOS_validation")
            && std::env::var("KRAIT_VK_VALIDATION").as_deref() == Ok("1")
        {
            req_layers.push(val_layer.as_ptr());
            caps.validation_layer_active = 1;
        }

        let app_name = c"Krait D3D12.X";
        let app_info = vk::ApplicationInfo::default()
            .application_name(app_name)
            .api_version(vk::API_VERSION_1_3);
        let inst_ci = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_extension_names(&req_inst_exts)
            .enabled_layer_names(&req_layers);
        let instance = unsafe { entry.create_instance(&inst_ci, None) }.ok()?;

        let validation_errors = Arc::new(AtomicU64::new(0));
        let mut debug_utils_inst = None;
        let mut debug_messenger = vk::DebugUtilsMessengerEXT::null();
        if caps.has_debug_utils != 0 {
            let du = debug_utils::Instance::new(&entry, &instance);
            let mci = vk::DebugUtilsMessengerCreateInfoEXT::default()
                .message_severity(
                    vk::DebugUtilsMessageSeverityFlagsEXT::ERROR
                        | vk::DebugUtilsMessageSeverityFlagsEXT::WARNING,
                )
                .message_type(
                    vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                        | vk::DebugUtilsMessageTypeFlagsEXT::GENERAL,
                )
                .pfn_user_callback(Some(debug_callback))
                .user_data(Arc::as_ptr(&validation_errors) as *mut c_void);
            if let Ok(m) = unsafe { du.create_debug_utils_messenger(&mci, None) } {
                debug_messenger = m;
            }
            debug_utils_inst = Some(du);
        }

        let cleanup_instance = |inst: &ash::Instance,
                                du: &Option<debug_utils::Instance>,
                                msg: vk::DebugUtilsMessengerEXT| unsafe {
            if msg != vk::DebugUtilsMessengerEXT::null() {
                if let Some(d) = du.as_ref() {
                    d.destroy_debug_utils_messenger(msg, None);
                }
            }
            inst.destroy_instance(None);
        };

        let pds = match unsafe { instance.enumerate_physical_devices() } {
            Ok(list) if !list.is_empty() => list,
            _ => {
                cleanup_instance(&instance, &debug_utils_inst, debug_messenger);
                return None;
            }
        };
        let phys_dev = pds.get(selected_idx as usize).copied().unwrap_or(pds[0]);

        let mut host_mem_props = vk::PhysicalDeviceExternalMemoryHostPropertiesEXT::default();
        let mut subgroup_props = vk::PhysicalDeviceSubgroupSizeControlProperties::default();
        let mut props2 = vk::PhysicalDeviceProperties2::default()
            .push_next(&mut host_mem_props)
            .push_next(&mut subgroup_props);
        unsafe {
            instance.get_physical_device_properties2(phys_dev, &mut props2);
        }

        caps.api_version_major = vk::api_version_major(props2.properties.api_version);
        caps.api_version_minor = vk::api_version_minor(props2.properties.api_version);
        caps.vendor_id = props2.properties.vendor_id;
        caps.device_id = props2.properties.device_id;
        let name_bytes =
            unsafe { CStr::from_ptr(props2.properties.device_name.as_ptr()) }.to_bytes();
        let copy_len = name_bytes.len().min(caps.device_name.len() - 1);
        for (i, &b) in name_bytes[..copy_len].iter().enumerate() {
            caps.device_name[i] = b as c_char;
        }
        caps.device_name[copy_len] = 0;
        caps.min_subgroup_size = subgroup_props.min_subgroup_size;
        caps.max_subgroup_size = subgroup_props.max_subgroup_size;

        let mem_props = unsafe { instance.get_physical_device_memory_properties(phys_dev) };

        let qfs = unsafe { instance.get_physical_device_queue_family_properties(phys_dev) };
        let Some(graphics_queue_family) = qfs
            .iter()
            .enumerate()
            .find(|(_, q)| {
                q.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                    && q.queue_flags.contains(vk::QueueFlags::COMPUTE)
            })
            .map(|(idx, _)| idx as u32)
        else {
            cleanup_instance(&instance, &debug_utils_inst, debug_messenger);
            return None;
        };

        let avail_dev_exts: HashSet<CString> = unsafe {
            instance
                .enumerate_device_extension_properties(phys_dev)
                .unwrap_or_default()
        }
        .into_iter()
        .map(|p| unsafe { CStr::from_ptr(p.extension_name.as_ptr()) }.to_owned())
        .collect();

        let mut req_dev_exts: Vec<*const c_char> = Vec::new();
        let mut maybe_enable = |name: &'static CStr, flag: &mut u8| {
            if avail_dev_exts.contains(name) {
                req_dev_exts.push(name.as_ptr());
                *flag = 1;
            }
        };
        maybe_enable(
            ash::ext::external_memory_host::NAME,
            &mut caps.has_external_host_mem,
        );
        maybe_enable(
            ash::khr::buffer_device_address::NAME,
            &mut caps.has_buffer_device_address,
        );
        maybe_enable(
            ash::khr::dynamic_rendering::NAME,
            &mut caps.has_dynamic_rendering,
        );
        maybe_enable(
            ash::ext::descriptor_buffer::NAME,
            &mut caps.has_descriptor_buffer,
        );
        maybe_enable(ash::ext::mesh_shader::NAME, &mut caps.has_mesh_shader);
        maybe_enable(
            ash::khr::fragment_shading_rate::NAME,
            &mut caps.has_fragment_shading_rate,
        );
        maybe_enable(ash::khr::ray_query::NAME, &mut caps.has_ray_query);
        maybe_enable(
            ash::ext::subgroup_size_control::NAME,
            &mut caps.has_subgroup_size_control,
        );
        maybe_enable(ash::ext::hdr_metadata::NAME, &mut caps.has_hdr_metadata);

        let mut feat13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true)
            .subgroup_size_control(caps.has_subgroup_size_control != 0);
        let mut feat12 = vk::PhysicalDeviceVulkan12Features::default()
            .buffer_device_address(caps.has_buffer_device_address != 0);

        let q_prio = [1.0f32];
        let qci = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(graphics_queue_family)
            .queue_priorities(&q_prio)];
        let dci = vk::DeviceCreateInfo::default()
            .push_next(&mut feat13)
            .push_next(&mut feat12)
            .queue_create_infos(&qci)
            .enabled_extension_names(&req_dev_exts);
        let device = match unsafe { instance.create_device(phys_dev, &dci, None) } {
            Ok(d) => d,
            Err(_) => {
                cleanup_instance(&instance, &debug_utils_inst, debug_messenger);
                return None;
            }
        };
        let graphics_queue = unsafe { device.get_device_queue(graphics_queue_family, 0) };

        let pci = vk::CommandPoolCreateInfo::default()
            .queue_family_index(graphics_queue_family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let immediate_pool = match unsafe { device.create_command_pool(&pci, None) } {
            Ok(p) => p,
            Err(_) => {
                unsafe {
                    device.destroy_device(None);
                }
                cleanup_instance(&instance, &debug_utils_inst, debug_messenger);
                return None;
            }
        };

        let queue_mutex = Arc::new(Mutex::new(()));
        let mut uma_manager = UmaMemoryManager::new();
        if !uma_manager.initialize(
            &instance,
            phys_dev,
            device.clone(),
            graphics_queue,
            graphics_queue_family,
            Arc::clone(&queue_mutex),
            caps.has_external_host_mem != 0,
            caps.has_buffer_device_address != 0,
            host_mem_props.min_imported_host_pointer_alignment,
        ) {
            unsafe {
                device.destroy_command_pool(immediate_pool, None);
                device.destroy_device(None);
            }
            cleanup_instance(&instance, &debug_utils_inst, debug_messenger);
            return None;
        }
        caps.uma_tier = uma_manager.active_tier() as u32;
        caps.uma_tracker = uma_manager.active_tracker() as u32;

        let mut gpu_detiler = XgGpuDetiler::new();
        gpu_detiler.initialize(device.clone());

        let (present_dsl, present_pipeline_layout, present_pipeline, linear_sampler) =
            Self::create_present_pipeline(&device);

        let mut debug_utils_dev = None;
        let mut pix_labels_enabled = false;
        if caps.has_debug_utils != 0 {
            debug_utils_dev = Some(debug_utils::Device::new(&instance, &device));
            if std::env::var("KRAIT_PIX_LABELS").as_deref() == Ok("1") {
                pix_labels_enabled = true;
                pix_set_label_callback(Some(pix_label_trampoline));
            }
        }

        let dev_name = unsafe { CStr::from_ptr(caps.device_name.as_ptr()) }.to_string_lossy();
        KraitLogger::instance().log(
            LogChannel::D3d12xs,
            LogLevel::Info,
            &format!("created D3D12.X device on {dev_name}"),
        );

        Some(Arc::new(Self {
            _entry: entry,
            instance,
            debug_utils_inst,
            debug_utils_dev,
            debug_messenger: Mutex::new(debug_messenger),
            validation_errors,
            phys_dev,
            device,
            graphics_queue,
            graphics_queue_family,
            queue_mutex,
            device_type: normalized_type,
            immediate_pool: Mutex::new(immediate_pool),
            mem_props,
            caps,
            uma_manager,
            gpu_detiler: Mutex::new(gpu_detiler),
            present_dsl,
            present_pipeline_layout,
            present_pipeline,
            linear_sampler,
            pix_labels_enabled: AtomicBool::new(pix_labels_enabled),
            alias_ranges: Mutex::new(Vec::new()),
        }))
    }

    fn create_present_pipeline(
        device: &ash::Device,
    ) -> (
        vk::DescriptorSetLayout,
        vk::PipelineLayout,
        vk::Pipeline,
        vk::Sampler,
    ) {
        let binding = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
        let dsl_ci = vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding);
        let Ok(dsl) = (unsafe { device.create_descriptor_set_layout(&dsl_ci, None) }) else {
            return (
                vk::DescriptorSetLayout::null(),
                vk::PipelineLayout::null(),
                vk::Pipeline::null(),
                vk::Sampler::null(),
            );
        };

        let pcr = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(core::mem::size_of::<PresentPushConstants>() as u32)];
        let dsls = [dsl];
        let pl_ci = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&dsls)
            .push_constant_ranges(&pcr);
        let Ok(layout) = (unsafe { device.create_pipeline_layout(&pl_ci, None) }) else {
            unsafe {
                device.destroy_descriptor_set_layout(dsl, None);
            }
            return (
                vk::DescriptorSetLayout::null(),
                vk::PipelineLayout::null(),
                vk::Pipeline::null(),
                vk::Sampler::null(),
            );
        };

        let vs = spv_words(PRESENT_QUAD_VERT_SPV);
        let fs = spv_words(PRESENT_QUAD_FRAG_SPV);
        let Some(pipeline) = Self::create_graphics_pipeline_spirv_on(
            device,
            &vs,
            &fs,
            c"main",
            vk::Format::R8G8B8A8_UNORM,
            layout,
        ) else {
            unsafe {
                device.destroy_pipeline_layout(layout, None);
                device.destroy_descriptor_set_layout(dsl, None);
            }
            return (
                vk::DescriptorSetLayout::null(),
                vk::PipelineLayout::null(),
                vk::Pipeline::null(),
                vk::Sampler::null(),
            );
        };

        let sci = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::NEAREST)
            .min_filter(vk::Filter::NEAREST)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);
        let sampler = unsafe { device.create_sampler(&sci, None) }.unwrap_or(vk::Sampler::null());
        (dsl, layout, pipeline, sampler)
    }

    pub fn validation_error_count(&self) -> u64 {
        self.validation_errors.load(Ordering::Relaxed)
    }

    pub fn find_memory_type(
        &self,
        type_filter: u32,
        props: vk::MemoryPropertyFlags,
    ) -> Option<u32> {
        (0..self.mem_props.memory_type_count).find(|&i| {
            (type_filter & (1u32 << i)) != 0
                && (self.mem_props.memory_types[i as usize].property_flags & props) == props
        })
    }

    pub fn create_compute_pipeline_spirv(
        &self,
        spirv_words: &[u32],
        entry_point: &CStr,
        layout: vk::PipelineLayout,
    ) -> Option<vk::Pipeline> {
        if spirv_words.is_empty() {
            return None;
        }
        let smci = vk::ShaderModuleCreateInfo::default().code(spirv_words);
        let shader_mod = unsafe { self.device.create_shader_module(&smci, None) }.ok()?;
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(shader_mod)
            .name(entry_point);
        let cpci = [vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(layout)];
        let res = unsafe {
            self.device
                .create_compute_pipelines(vk::PipelineCache::null(), &cpci, None)
        };
        unsafe {
            self.device.destroy_shader_module(shader_mod, None);
        }
        res.ok().and_then(|mut v| v.pop())
    }

    pub fn create_graphics_pipeline_spirv_on(
        device: &ash::Device,
        vs_words: &[u32],
        fs_words: &[u32],
        entry_point: &CStr,
        color_format: vk::Format,
        layout: vk::PipelineLayout,
    ) -> Option<vk::Pipeline> {
        if vs_words.is_empty() || fs_words.is_empty() {
            return None;
        }
        let vs_ci = vk::ShaderModuleCreateInfo::default().code(vs_words);
        let vs_mod = unsafe { device.create_shader_module(&vs_ci, None) }.ok()?;
        let fs_ci = vk::ShaderModuleCreateInfo::default().code(fs_words);
        let Ok(fs_mod) = (unsafe { device.create_shader_module(&fs_ci, None) }) else {
            unsafe {
                device.destroy_shader_module(vs_mod, None);
            }
            return None;
        };

        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vs_mod)
                .name(entry_point),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(fs_mod)
                .name(entry_point),
        ];
        let vi = vk::PipelineVertexInputStateCreateInfo::default();
        let ia = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let vp = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let rs = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .line_width(1.0);
        let ms = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let cba = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)];
        let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&cba);
        let dyn_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let ds = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyn_states);
        let formats = [color_format];
        let mut rci = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);

        let gpci = [vk::GraphicsPipelineCreateInfo::default()
            .push_next(&mut rci)
            .stages(&stages)
            .vertex_input_state(&vi)
            .input_assembly_state(&ia)
            .viewport_state(&vp)
            .rasterization_state(&rs)
            .multisample_state(&ms)
            .color_blend_state(&cb)
            .dynamic_state(&ds)
            .layout(layout)];
        let res =
            unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &gpci, None) };
        unsafe {
            device.destroy_shader_module(vs_mod, None);
            device.destroy_shader_module(fs_mod, None);
        }
        res.ok().and_then(|mut v| v.pop())
    }

    pub fn to_vulkan_format(xg_fmt: u32) -> vk::Format {
        match xg_fmt {
            KRAIT_XG_FMT_R8_UNORM => vk::Format::R8_UNORM,
            KRAIT_XG_FMT_R8G8_UNORM => vk::Format::R8G8_UNORM,
            KRAIT_XG_FMT_R8G8B8A8_UNORM => vk::Format::R8G8B8A8_UNORM,
            KRAIT_XG_FMT_B8G8R8A8_UNORM => vk::Format::B8G8R8A8_UNORM,
            KRAIT_XG_FMT_R16G16B16A16_FLOAT => vk::Format::R16G16B16A16_SFLOAT,
            KRAIT_XG_FMT_R32G32B32A32_FLOAT => vk::Format::R32G32B32A32_SFLOAT,
            KRAIT_XG_FMT_R32_UINT => vk::Format::R32_UINT,
            KRAIT_XG_FMT_BC1_UNORM => vk::Format::BC1_RGBA_UNORM_BLOCK,
            KRAIT_XG_FMT_BC2_UNORM => vk::Format::BC2_UNORM_BLOCK,
            KRAIT_XG_FMT_BC3_UNORM => vk::Format::BC3_UNORM_BLOCK,
            KRAIT_XG_FMT_BC4_UNORM => vk::Format::BC4_UNORM_BLOCK,
            KRAIT_XG_FMT_BC5_UNORM => vk::Format::BC5_UNORM_BLOCK,
            KRAIT_XG_FMT_BC6H_UF16 => vk::Format::BC6H_UFLOAT_BLOCK,
            KRAIT_XG_FMT_BC7_UNORM => vk::Format::BC7_UNORM_BLOCK,
            KRAIT_XG_FMT_D32_FLOAT => vk::Format::D32_SFLOAT,
            KRAIT_XG_FMT_D24_UNORM_S8_UINT => vk::Format::D24_UNORM_S8_UINT,
            KRAIT_XG_FMT_R10G10B10A2_UNORM => vk::Format::A2B10G10R10_UNORM_PACK32,
            KRAIT_XG_FMT_R11G11B10_FLOAT => vk::Format::B10G11R11_UFLOAT_PACK32,
            _ => vk::Format::UNDEFINED,
        }
    }

    pub fn run_immediate<F: FnOnce(vk::CommandBuffer)>(&self, record: F) -> bool {
        let pool_guard = lock_or_recover(&self.immediate_pool);
        let pool = *pool_guard;
        let cbai = vk::CommandBufferAllocateInfo::default()
            .command_pool(pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let Ok(mut cmds) = (unsafe { self.device.allocate_command_buffers(&cbai) }) else {
            return false;
        };
        let Some(cmd) = cmds.pop() else {
            return false;
        };
        let bi = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        unsafe {
            let _ = self.device.begin_command_buffer(cmd, &bi);
            record(cmd);
            let _ = self.device.end_command_buffer(cmd);
        }
        let fci = vk::FenceCreateInfo::default();
        let Ok(fence) = (unsafe { self.device.create_fence(&fci, None) }) else {
            unsafe {
                self.device.free_command_buffers(pool, &[cmd]);
            }
            return false;
        };
        let submit_cmds = [cmd];
        let si = [vk::SubmitInfo::default().command_buffers(&submit_cmds)];
        let sr = {
            let _q_guard = lock_or_recover(&self.queue_mutex);
            unsafe { self.device.queue_submit(self.graphics_queue, &si, fence) }
        };
        if sr.is_ok() {
            let _ = unsafe { self.device.wait_for_fences(&[fence], true, u64::MAX) };
        }
        unsafe {
            self.device.destroy_fence(fence, None);
            self.device.free_command_buffers(pool, &[cmd]);
        }
        drop(pool_guard);
        sr.is_ok()
    }

    /// Flushes dirty Tier-2 UMA pages into a reusable pre-command buffer and submits it in the
    /// same `vkQueueSubmit` batch as `user_cmds`, avoiding a separate fence stall.
    pub fn submit_with_uma_flush(&self, queue: vk::Queue, user_cmds: &[vk::CommandBuffer]) -> bool {
        let pool_guard = lock_or_recover(&self.immediate_pool);
        let pool = *pool_guard;
        let cbai = vk::CommandBufferAllocateInfo::default()
            .command_pool(pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let pre_cmd = unsafe { self.device.allocate_command_buffers(&cbai) }
            .ok()
            .and_then(|mut v| v.pop());
        let mut any_uploaded = false;
        if let Some(cmd) = pre_cmd {
            let bi = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            if unsafe { self.device.begin_command_buffer(cmd, &bi) }.is_ok() {
                any_uploaded = self.uma_manager.flush_dirty_uploads(cmd);
                let _ = unsafe { self.device.end_command_buffer(cmd) };
            }
        }
        let mut batch = Vec::with_capacity(user_cmds.len() + usize::from(any_uploaded));
        if any_uploaded {
            if let Some(cmd) = pre_cmd {
                batch.push(cmd);
            }
        }
        batch.extend_from_slice(user_cmds);
        let si = [vk::SubmitInfo::default().command_buffers(&batch)];
        let sr = {
            let _q_guard = lock_or_recover(&self.queue_mutex);
            let r = unsafe { self.device.queue_submit(queue, &si, vk::Fence::null()) };
            let _ = unsafe { self.device.queue_wait_idle(queue) };
            r
        };
        if let Some(cmd) = pre_cmd {
            unsafe {
                self.device.free_command_buffers(pool, &[cmd]);
            }
        }
        drop(pool_guard);
        sr.is_ok()
    }

    pub fn record_alias_range(&self, gpu_va: u64, size: u64) -> bool {
        let mut ranges = lock_or_recover(&self.alias_ranges);
        let end = gpu_va.saturating_add(size);
        let mut aliased = false;
        for &(lo, hi) in ranges.iter() {
            if gpu_va < hi && end > lo {
                aliased = true;
                break;
            }
        }
        ranges.push((gpu_va, end));
        aliased
    }

    pub fn remove_alias_range(&self, gpu_va: u64, size: u64) {
        let mut ranges = lock_or_recover(&self.alias_ranges);
        let end = gpu_va.saturating_add(size);
        if let Some(idx) = ranges
            .iter()
            .position(|&(lo, hi)| lo == gpu_va && hi == end)
        {
            ranges.swap_remove(idx);
        }
    }

    pub fn update_stats(&self) {
        let us = self.uma_manager.get_stats();
        KraitRuntimeStats::instance().set_uma_snapshot(
            us.upload_bytes,
            us.readback_bytes,
            us.fault_count,
        );
    }
}

impl Drop for DeviceState {
    fn drop(&mut self) {
        if self.pix_labels_enabled.swap(false, Ordering::AcqRel) {
            pix_set_label_callback(None);
        }
        unsafe {
            let _ = self.device.device_wait_idle();
        }
        if let Ok(mut detiler) = self.gpu_detiler.lock() {
            detiler.shutdown();
        }
        self.uma_manager.shutdown();
        unsafe {
            if self.linear_sampler != vk::Sampler::null() {
                self.device.destroy_sampler(self.linear_sampler, None);
            }
            if self.present_pipeline != vk::Pipeline::null() {
                self.device.destroy_pipeline(self.present_pipeline, None);
            }
            if self.present_pipeline_layout != vk::PipelineLayout::null() {
                self.device
                    .destroy_pipeline_layout(self.present_pipeline_layout, None);
            }
            if self.present_dsl != vk::DescriptorSetLayout::null() {
                self.device
                    .destroy_descriptor_set_layout(self.present_dsl, None);
            }
            let imm_pool = *lock_or_recover(&self.immediate_pool);
            if imm_pool != vk::CommandPool::null() {
                self.device.destroy_command_pool(imm_pool, None);
            }
            self.device.destroy_device(None);

            let msg = *lock_or_recover(&self.debug_messenger);
            if msg != vk::DebugUtilsMessengerEXT::null() {
                if let Some(du) = self.debug_utils_inst.as_ref() {
                    du.destroy_debug_utils_messenger(msg, None);
                }
            }
            self.instance.destroy_instance(None);
        }
    }
}
