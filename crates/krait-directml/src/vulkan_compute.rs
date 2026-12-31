// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::types::*;
use ash::vk;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

pub const DML_DISPATCH_BACKEND_NONE: u32 = 0;
pub const DML_DISPATCH_BACKEND_CPU: u32 = 1;
pub const DML_DISPATCH_BACKEND_VULKAN_COMPUTE: u32 = 2;

static LAST_DISPATCH_BACKEND: AtomicU32 = AtomicU32::new(DML_DISPATCH_BACKEND_NONE);

pub fn set_last_dispatch_backend(backend: u32) {
    LAST_DISPATCH_BACKEND.store(backend, Ordering::Relaxed);
}

#[no_mangle]
pub extern "win64" fn DMLGetLastDispatchBackend() -> u32 {
    LAST_DISPATCH_BACKEND.load(Ordering::Relaxed)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PushConstants {
    count: u32,
    op_kind: u32,
    param0: f32,
    param1: f32,
}

// Compute shader: local_size_x = 64, std430 buffers at (set=0, binding=0..=2), 16-byte push constants.
// op_kind: 0=ReLU, 1=LeakyReLU, 2=Add, 3=Mul, 4=Clip.
const ELEMENTWISE_SPV: &[u32] = &[
    0x07230203, 0x00010600, 0x0008000B, 0x00000088, 0x00000000, 0x00020011, 0x00000001, 0x0006000B,
    0x00000001, 0x4C534C47, 0x6474732E, 0x3035342E, 0x00000000, 0x0003000E, 0x00000000, 0x00000001,
    0x000A000F, 0x00000005, 0x00000004, 0x6E69616D, 0x00000000, 0x0000000B, 0x00000014, 0x00000024,
    0x00000054, 0x00000076, 0x00060010, 0x00000004, 0x00000011, 0x00000040, 0x00000001, 0x00000001,
    0x00030003, 0x00000002, 0x000001C2, 0x00040005, 0x00000004, 0x6E69616D, 0x00000000, 0x00080005,
    0x0000000B, 0x475F6C67, 0x61626F6C, 0x766E496C, 0x7461636F, 0x496E6F69, 0x00000044, 0x00040005,
    0x00000012, 0x61726150, 0x0000736D, 0x00050006, 0x00000012, 0x00000000, 0x6E756F63, 0x00000074,
    0x00050006, 0x00000012, 0x00000001, 0x6B5F706F, 0x00646E69, 0x00050006, 0x00000012, 0x00000002,
    0x61726170, 0x0000306D, 0x00050006, 0x00000012, 0x00000003, 0x61726170, 0x0000316D, 0x00030005,
    0x00000014, 0x00006370, 0x00030005, 0x00000022, 0x00416E49, 0x00040006, 0x00000022, 0x00000000,
    0x00000061, 0x00030005, 0x00000024, 0x00000000, 0x00030005, 0x00000052, 0x00426E49, 0x00040006,
    0x00000052, 0x00000000, 0x00000062, 0x00030005, 0x00000054, 0x00000000, 0x00030005, 0x00000074,
    0x0074754F, 0x00040006, 0x00000074, 0x00000000, 0x0000006F, 0x00030005, 0x00000076, 0x00000000,
    0x00040047, 0x0000000B, 0x0000000B, 0x0000001C, 0x00030047, 0x00000012, 0x00000002, 0x00050048,
    0x00000012, 0x00000000, 0x00000023, 0x00000000, 0x00050048, 0x00000012, 0x00000001, 0x00000023,
    0x00000004, 0x00050048, 0x00000012, 0x00000002, 0x00000023, 0x00000008, 0x00050048, 0x00000012,
    0x00000003, 0x00000023, 0x0000000C, 0x00040047, 0x00000021, 0x00000006, 0x00000004, 0x00030047,
    0x00000022, 0x00000002, 0x00040048, 0x00000022, 0x00000000, 0x00000018, 0x00050048, 0x00000022,
    0x00000000, 0x00000023, 0x00000000, 0x00030047, 0x00000024, 0x00000018, 0x00040047, 0x00000024,
    0x00000021, 0x00000000, 0x00040047, 0x00000024, 0x00000022, 0x00000000, 0x00040047, 0x00000051,
    0x00000006, 0x00000004, 0x00030047, 0x00000052, 0x00000002, 0x00040048, 0x00000052, 0x00000000,
    0x00000018, 0x00050048, 0x00000052, 0x00000000, 0x00000023, 0x00000000, 0x00030047, 0x00000054,
    0x00000018, 0x00040047, 0x00000054, 0x00000021, 0x00000001, 0x00040047, 0x00000054, 0x00000022,
    0x00000000, 0x00040047, 0x00000073, 0x00000006, 0x00000004, 0x00030047, 0x00000074, 0x00000002,
    0x00040048, 0x00000074, 0x00000000, 0x00000019, 0x00050048, 0x00000074, 0x00000000, 0x00000023,
    0x00000000, 0x00030047, 0x00000076, 0x00000019, 0x00040047, 0x00000076, 0x00000021, 0x00000002,
    0x00040047, 0x00000076, 0x00000022, 0x00000000, 0x00020013, 0x00000002, 0x00030021, 0x00000003,
    0x00000002, 0x00040015, 0x00000006, 0x00000020, 0x00000000, 0x00040017, 0x00000009, 0x00000006,
    0x00000003, 0x00040020, 0x0000000A, 0x00000001, 0x00000009, 0x0004003B, 0x0000000A, 0x0000000B,
    0x00000001, 0x0004002B, 0x00000006, 0x0000000C, 0x00000000, 0x00040020, 0x0000000D, 0x00000001,
    0x00000006, 0x00030016, 0x00000011, 0x00000020, 0x0006001E, 0x00000012, 0x00000006, 0x00000006,
    0x00000011, 0x00000011, 0x00040020, 0x00000013, 0x00000009, 0x00000012, 0x0004003B, 0x00000013,
    0x00000014, 0x00000009, 0x00040015, 0x00000015, 0x00000020, 0x00000001, 0x0004002B, 0x00000015,
    0x00000016, 0x00000000, 0x00040020, 0x00000017, 0x00000009, 0x00000006, 0x00020014, 0x0000001A,
    0x0003001D, 0x00000021, 0x00000011, 0x0003001E, 0x00000022, 0x00000021, 0x00040020, 0x00000023,
    0x0000000C, 0x00000022, 0x0004003B, 0x00000023, 0x00000024, 0x0000000C, 0x00040020, 0x00000026,
    0x0000000C, 0x00000011, 0x0004002B, 0x00000015, 0x0000002B, 0x00000001, 0x0004002B, 0x00000011,
    0x00000032, 0x00000000, 0x0004002B, 0x00000006, 0x00000037, 0x00000001, 0x0004002B, 0x00000015,
    0x00000043, 0x00000002, 0x00040020, 0x00000044, 0x00000009, 0x00000011, 0x0004002B, 0x00000006,
    0x0000004C, 0x00000002, 0x0003001D, 0x00000051, 0x00000011, 0x0003001E, 0x00000052, 0x00000051,
    0x00040020, 0x00000053, 0x0000000C, 0x00000052, 0x0004003B, 0x00000053, 0x00000054, 0x0000000C,
    0x0004002B, 0x00000006, 0x0000005C, 0x00000003, 0x0004002B, 0x00000006, 0x00000068, 0x00000004,
    0x0004002B, 0x00000015, 0x0000006F, 0x00000003, 0x0003001D, 0x00000073, 0x00000011, 0x0003001E,
    0x00000074, 0x00000073, 0x00040020, 0x00000075, 0x0000000C, 0x00000074, 0x0004003B, 0x00000075,
    0x00000076, 0x0000000C, 0x00050036, 0x00000002, 0x00000004, 0x00000000, 0x00000003, 0x000200F8,
    0x00000005, 0x000300F7, 0x0000007C, 0x00000000, 0x000300FB, 0x0000000C, 0x0000007D, 0x000200F8,
    0x0000007D, 0x00050041, 0x0000000D, 0x0000000E, 0x0000000B, 0x0000000C, 0x0004003D, 0x00000006,
    0x0000000F, 0x0000000E, 0x00050041, 0x00000017, 0x00000018, 0x00000014, 0x00000016, 0x0004003D,
    0x00000006, 0x00000019, 0x00000018, 0x000500AE, 0x0000001A, 0x0000001B, 0x0000000F, 0x00000019,
    0x000300F7, 0x0000001D, 0x00000000, 0x000400FA, 0x0000001B, 0x0000001C, 0x0000001D, 0x000200F8,
    0x0000001C, 0x000200F9, 0x0000007C, 0x000200F8, 0x0000001D, 0x00060041, 0x00000026, 0x00000027,
    0x00000024, 0x00000016, 0x0000000F, 0x0004003D, 0x00000011, 0x00000028, 0x00000027, 0x00050041,
    0x00000017, 0x0000002C, 0x00000014, 0x0000002B, 0x0004003D, 0x00000006, 0x0000002D, 0x0000002C,
    0x000500AA, 0x0000001A, 0x0000002E, 0x0000002D, 0x0000000C, 0x000300F7, 0x00000030, 0x00000000,
    0x000400FA, 0x0000002E, 0x0000002F, 0x00000034, 0x000200F8, 0x0000002F, 0x0007000C, 0x00000011,
    0x00000033, 0x00000001, 0x00000028, 0x00000028, 0x00000032, 0x000200F9, 0x00000030, 0x000200F8,
    0x00000034, 0x000500AA, 0x0000001A, 0x00000038, 0x0000002D, 0x00000037, 0x000300F7, 0x0000003A,
    0x00000000, 0x000400FA, 0x00000038, 0x00000039, 0x00000049, 0x000200F8, 0x00000039, 0x000500BE,
    0x0000001A, 0x0000003C, 0x00000028, 0x00000032, 0x000300F7, 0x0000003F, 0x00000000, 0x000400FA,
    0x0000003C, 0x0000003E, 0x00000041, 0x000200F8, 0x0000003E, 0x000200F9, 0x0000003F, 0x000200F8,
    0x00000041, 0x00050041, 0x00000044, 0x00000045, 0x00000014, 0x00000043, 0x0004003D, 0x00000011,
    0x00000046, 0x00000045, 0x00050085, 0x00000011, 0x00000047, 0x00000028, 0x00000046, 0x000200F9,
    0x0000003F, 0x000200F8, 0x0000003F, 0x000700F5, 0x00000011, 0x00000082, 0x00000028, 0x0000003E,
    0x00000047, 0x00000041, 0x000200F9, 0x0000003A, 0x000200F8, 0x00000049, 0x000500AA, 0x0000001A,
    0x0000004D, 0x0000002D, 0x0000004C, 0x000300F7, 0x0000004F, 0x00000000, 0x000400FA, 0x0000004D,
    0x0000004E, 0x00000059, 0x000200F8, 0x0000004E, 0x00060041, 0x00000026, 0x00000056, 0x00000054,
    0x00000016, 0x0000000F, 0x0004003D, 0x00000011, 0x00000057, 0x00000056, 0x00050081, 0x00000011,
    0x00000058, 0x00000028, 0x00000057, 0x000200F9, 0x0000004F, 0x000200F8, 0x00000059, 0x000500AA,
    0x0000001A, 0x0000005D, 0x0000002D, 0x0000005C, 0x000300F7, 0x0000005F, 0x00000000, 0x000400FA,
    0x0000005D, 0x0000005E, 0x00000065, 0x000200F8, 0x0000005E, 0x00060041, 0x00000026, 0x00000062,
    0x00000054, 0x00000016, 0x0000000F, 0x0004003D, 0x00000011, 0x00000063, 0x00000062, 0x00050085,
    0x00000011, 0x00000064, 0x00000028, 0x00000063, 0x000200F9, 0x0000005F, 0x000200F8, 0x00000065,
    0x000500AA, 0x0000001A, 0x00000069, 0x0000002D, 0x00000068, 0x000300F7, 0x0000006B, 0x00000000,
    0x000400FA, 0x00000069, 0x0000006A, 0x0000006B, 0x000200F8, 0x0000006A, 0x00050041, 0x00000044,
    0x0000006D, 0x00000014, 0x00000043, 0x0004003D, 0x00000011, 0x0000006E, 0x0000006D, 0x00050041,
    0x00000044, 0x00000070, 0x00000014, 0x0000006F, 0x0004003D, 0x00000011, 0x00000071, 0x00000070,
    0x0008000C, 0x00000011, 0x00000072, 0x00000001, 0x0000002B, 0x00000028, 0x0000006E, 0x00000071,
    0x000200F9, 0x0000006B, 0x000200F8, 0x0000006B, 0x000700F5, 0x00000011, 0x00000087, 0x00000028,
    0x00000065, 0x00000072, 0x0000006A, 0x000200F9, 0x0000005F, 0x000200F8, 0x0000005F, 0x000700F5,
    0x00000011, 0x00000086, 0x00000064, 0x0000005E, 0x00000087, 0x0000006B, 0x000200F9, 0x0000004F,
    0x000200F8, 0x0000004F, 0x000700F5, 0x00000011, 0x00000085, 0x00000058, 0x0000004E, 0x00000086,
    0x0000005F, 0x000200F9, 0x0000003A, 0x000200F8, 0x0000003A, 0x000700F5, 0x00000011, 0x00000084,
    0x00000082, 0x0000003F, 0x00000085, 0x0000004F, 0x000200F9, 0x00000030, 0x000200F8, 0x00000030,
    0x000700F5, 0x00000011, 0x00000083, 0x00000033, 0x0000002F, 0x00000084, 0x0000003A, 0x00060041,
    0x00000026, 0x00000079, 0x00000076, 0x00000016, 0x0000000F, 0x0003003E, 0x00000079, 0x00000083,
    0x000200F9, 0x0000007C, 0x000200F8, 0x0000007C, 0x000100FD, 0x00010038,
];

struct HostBuffer {
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    capacity: u64,
    mapped: *mut u8,
}

unsafe impl Send for HostBuffer {}

pub struct VulkanComputeBackend {
    _entry: ash::Entry,
    instance: ash::Instance,
    device: ash::Device,
    mem_props: vk::PhysicalDeviceMemoryProperties,
    queue: vk::Queue,
    cmd_pool: vk::CommandPool,
    cmd_buf: vk::CommandBuffer,
    fence: vk::Fence,
    dsl: vk::DescriptorSetLayout,
    desc_pool: vk::DescriptorPool,
    desc_set: vk::DescriptorSet,
    pipe_layout: vk::PipelineLayout,
    shader_module: vk::ShaderModule,
    pipeline: vk::Pipeline,
    buf_a: Option<HostBuffer>,
    buf_b: Option<HostBuffer>,
    buf_out: Option<HostBuffer>,
    last_bound: Option<(vk::Buffer, vk::Buffer, vk::Buffer, u64)>,
    max_workgroup_count_x: u32,
    poisoned: bool,
}

impl VulkanComputeBackend {
    pub fn try_new() -> Option<Self> {
        struct InitGuard {
            instance: Option<ash::Instance>,
            device: Option<ash::Device>,
            cmd_pool: vk::CommandPool,
            fence: vk::Fence,
            dsl: vk::DescriptorSetLayout,
            desc_pool: vk::DescriptorPool,
            pipe_layout: vk::PipelineLayout,
            shader_module: vk::ShaderModule,
            pipeline: vk::Pipeline,
        }
        impl Drop for InitGuard {
            fn drop(&mut self) {
                if let Some(ref dev) = self.device {
                    unsafe {
                        if self.pipeline != vk::Pipeline::null() {
                            dev.destroy_pipeline(self.pipeline, None);
                        }
                        if self.shader_module != vk::ShaderModule::null() {
                            dev.destroy_shader_module(self.shader_module, None);
                        }
                        if self.pipe_layout != vk::PipelineLayout::null() {
                            dev.destroy_pipeline_layout(self.pipe_layout, None);
                        }
                        if self.desc_pool != vk::DescriptorPool::null() {
                            dev.destroy_descriptor_pool(self.desc_pool, None);
                        }
                        if self.dsl != vk::DescriptorSetLayout::null() {
                            dev.destroy_descriptor_set_layout(self.dsl, None);
                        }
                        if self.fence != vk::Fence::null() {
                            dev.destroy_fence(self.fence, None);
                        }
                        if self.cmd_pool != vk::CommandPool::null() {
                            dev.destroy_command_pool(self.cmd_pool, None);
                        }
                        dev.destroy_device(None);
                    }
                }
                if let Some(ref inst) = self.instance {
                    unsafe {
                        inst.destroy_instance(None);
                    }
                }
            }
        }

        let entry = unsafe { ash::Entry::load() }.ok()?;
        let app_name = c"Krait DirectML";
        let app_info = vk::ApplicationInfo::default()
            .application_name(app_name)
            .api_version(vk::API_VERSION_1_3);
        let inst_info = vk::InstanceCreateInfo::default().application_info(&app_info);
        let instance = unsafe { entry.create_instance(&inst_info, None) }.ok()?;
        let mut guard = InitGuard {
            instance: Some(instance),
            device: None,
            cmd_pool: vk::CommandPool::null(),
            fence: vk::Fence::null(),
            dsl: vk::DescriptorSetLayout::null(),
            desc_pool: vk::DescriptorPool::null(),
            pipe_layout: vk::PipelineLayout::null(),
            shader_module: vk::ShaderModule::null(),
            pipeline: vk::Pipeline::null(),
        };

        let inst = guard.instance.as_ref()?;
        let phys_devices = unsafe { inst.enumerate_physical_devices() }.ok()?;
        if phys_devices.is_empty() {
            return None;
        }
        let requested_idx = std::env::var("KRAIT_GPU_INDEX")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let phys = phys_devices
            .get(requested_idx)
            .copied()
            .unwrap_or(phys_devices[0]);
        let phys_props = unsafe { inst.get_physical_device_properties(phys) };
        let max_workgroup_count_x = phys_props.limits.max_compute_work_group_count[0];

        let qf_props = unsafe { inst.get_physical_device_queue_family_properties(phys) };
        let compute_qf = qf_props
            .iter()
            .position(|p| p.queue_flags.contains(vk::QueueFlags::COMPUTE))?
            as u32;
        let mem_props = unsafe { inst.get_physical_device_memory_properties(phys) };

        let q_prio = [1.0f32];
        let q_info = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(compute_qf)
            .queue_priorities(&q_prio)];
        let dev_info = vk::DeviceCreateInfo::default().queue_create_infos(&q_info);
        let device = unsafe { inst.create_device(phys, &dev_info, None) }.ok()?;
        guard.device = Some(device);
        let dev = guard.device.as_ref()?;
        let queue = unsafe { dev.get_device_queue(compute_qf, 0) };

        let pool_info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(compute_qf)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        guard.cmd_pool = unsafe { dev.create_command_pool(&pool_info, None) }.ok()?;
        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(guard.cmd_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let cmd_buf = unsafe { dev.allocate_command_buffers(&alloc_info) }.ok()?[0];
        guard.fence = unsafe { dev.create_fence(&vk::FenceCreateInfo::default(), None) }.ok()?;

        let bindings = [
            vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE),
            vk::DescriptorSetLayoutBinding::default()
                .binding(1)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE),
            vk::DescriptorSetLayoutBinding::default()
                .binding(2)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE),
        ];
        let dsl_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        guard.dsl = unsafe { dev.create_descriptor_set_layout(&dsl_info, None) }.ok()?;

        let pool_sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(3)];
        let dpool_info = vk::DescriptorPoolCreateInfo::default()
            .max_sets(1)
            .pool_sizes(&pool_sizes);
        guard.desc_pool = unsafe { dev.create_descriptor_pool(&dpool_info, None) }.ok()?;
        let dsl_arr = [guard.dsl];
        let ds_alloc = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(guard.desc_pool)
            .set_layouts(&dsl_arr);
        let desc_set = unsafe { dev.allocate_descriptor_sets(&ds_alloc) }.ok()?[0];

        let pc_range = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
            .offset(0)
            .size(std::mem::size_of::<PushConstants>() as u32)];
        let pl_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&dsl_arr)
            .push_constant_ranges(&pc_range);
        guard.pipe_layout = unsafe { dev.create_pipeline_layout(&pl_info, None) }.ok()?;

        let sm_info = vk::ShaderModuleCreateInfo::default().code(ELEMENTWISE_SPV);
        guard.shader_module = unsafe { dev.create_shader_module(&sm_info, None) }.ok()?;
        let entry_name = c"main";
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(guard.shader_module)
            .name(entry_name);
        let cp_info = [vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(guard.pipe_layout)];
        guard.pipeline =
            unsafe { dev.create_compute_pipelines(vk::PipelineCache::null(), &cp_info, None) }
                .ok()?[0];

        let instance = guard.instance.take()?;
        let device = guard.device.take()?;
        let cmd_pool = guard.cmd_pool;
        let fence = guard.fence;
        let dsl = guard.dsl;
        let desc_pool = guard.desc_pool;
        let pipe_layout = guard.pipe_layout;
        let shader_module = guard.shader_module;
        let pipeline = guard.pipeline;
        core::mem::forget(guard);

        Some(Self {
            _entry: entry,
            instance,
            device,
            mem_props,
            queue,
            cmd_pool,
            cmd_buf,
            fence,
            dsl,
            desc_pool,
            desc_set,
            pipe_layout,
            shader_module,
            pipeline,
            buf_a: None,
            buf_b: None,
            buf_out: None,
            last_bound: None,
            max_workgroup_count_x,
            poisoned: false,
        })
    }

    fn find_host_mem_type(&self, type_bits: u32) -> Option<u32> {
        let req = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
        for i in 0..self.mem_props.memory_type_count {
            let flags = self.mem_props.memory_types[i as usize].property_flags;
            if (type_bits & (1u32 << i)) != 0 && flags.contains(req) {
                return Some(i);
            }
        }
        None
    }

    fn ensure_buffer(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        slot: &mut Option<HostBuffer>,
        needed: u64,
    ) -> Option<vk::Buffer> {
        let target = needed
            .checked_next_power_of_two()
            .unwrap_or(needed)
            .max(256);
        if let Some(ref hb) = slot {
            if hb.capacity >= needed {
                return Some(hb.buffer);
            }
        }
        if let Some(old) = slot.take() {
            unsafe {
                if !old.mapped.is_null() {
                    device.unmap_memory(old.memory);
                }
                device.destroy_buffer(old.buffer, None);
                device.free_memory(old.memory, None);
            }
        }
        let b_info = vk::BufferCreateInfo::default()
            .size(target)
            .usage(vk::BufferUsageFlags::STORAGE_BUFFER)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let buffer = unsafe { device.create_buffer(&b_info, None) }.ok()?;
        let req = unsafe { device.get_buffer_memory_requirements(buffer) };
        let wanted = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
        let mut mem_idx = None;
        for i in 0..mem_props.memory_type_count {
            let flags = mem_props.memory_types[i as usize].property_flags;
            if (req.memory_type_bits & (1u32 << i)) != 0 && flags.contains(wanted) {
                mem_idx = Some(i);
                break;
            }
        }
        let Some(mem_idx) = mem_idx else {
            unsafe {
                device.destroy_buffer(buffer, None);
            }
            return None;
        };
        let a_info = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mem_idx);
        let memory = match unsafe { device.allocate_memory(&a_info, None) } {
            Ok(m) => m,
            Err(_) => {
                unsafe {
                    device.destroy_buffer(buffer, None);
                }
                return None;
            }
        };
        if unsafe { device.bind_buffer_memory(buffer, memory, 0) }.is_err() {
            unsafe {
                device.destroy_buffer(buffer, None);
                device.free_memory(memory, None);
            }
            return None;
        }
        let Ok(ptr) =
            (unsafe { device.map_memory(memory, 0, target, vk::MemoryMapFlags::empty()) })
        else {
            unsafe {
                device.destroy_buffer(buffer, None);
                device.free_memory(memory, None);
            }
            return None;
        };
        *slot = Some(HostBuffer {
            buffer,
            memory,
            capacity: target,
            mapped: ptr.cast::<u8>(),
        });
        Some(buffer)
    }

    fn upload(hb: &HostBuffer, bytes: &[u8]) -> bool {
        if hb.mapped.is_null() || (bytes.len() as u64) > hb.capacity {
            return false;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), hb.mapped, bytes.len());
        }
        true
    }

    fn download(hb: &HostBuffer, out: &mut [u8]) -> bool {
        if hb.mapped.is_null() || (out.len() as u64) > hb.capacity {
            return false;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(hb.mapped, out.as_mut_ptr(), out.len());
        }
        true
    }

    fn dispatch_elementwise(
        &mut self,
        pc: PushConstants,
        in_a: &[u8],
        in_b: Option<&[u8]>,
        out: &mut [u8],
    ) -> bool {
        if self.poisoned {
            return false;
        }
        let count = pc.count;
        let groups = count.div_ceil(64);
        if groups == 0 || groups > self.max_workgroup_count_x {
            return false;
        }
        let Some(byte_len) = (count as usize).checked_mul(4) else {
            return false;
        };
        if count == 0 || in_a.len() < byte_len || out.len() < byte_len {
            return false;
        }
        if let Some(b_slice) = in_b {
            if b_slice.len() < byte_len {
                return false;
            }
        }
        if self.find_host_mem_type(u32::MAX).is_none() {
            return false;
        }
        let needed = byte_len as u64;
        let Some(buf_a) =
            Self::ensure_buffer(&self.device, &self.mem_props, &mut self.buf_a, needed)
        else {
            return false;
        };
        let buf_b = if in_b.is_some() {
            let Some(bb) =
                Self::ensure_buffer(&self.device, &self.mem_props, &mut self.buf_b, needed)
            else {
                return false;
            };
            bb
        } else {
            buf_a
        };
        let Some(buf_out) =
            Self::ensure_buffer(&self.device, &self.mem_props, &mut self.buf_out, needed)
        else {
            return false;
        };

        let (Some(hb_a), Some(hb_out)) = (self.buf_a.as_ref(), self.buf_out.as_ref()) else {
            return false;
        };
        if !Self::upload(hb_a, &in_a[..byte_len]) {
            return false;
        }
        if let Some(b_slice) = in_b {
            let Some(hb_b) = self.buf_b.as_ref() else {
                return false;
            };
            if !Self::upload(hb_b, &b_slice[..byte_len]) {
                return false;
            }
        }

        let bind_key = (buf_a, buf_b, buf_out, needed);
        if self.last_bound != Some(bind_key) {
            let bi_a = [vk::DescriptorBufferInfo::default()
                .buffer(buf_a)
                .offset(0)
                .range(needed)];
            let bi_b = [vk::DescriptorBufferInfo::default()
                .buffer(buf_b)
                .offset(0)
                .range(needed)];
            let bi_o = [vk::DescriptorBufferInfo::default()
                .buffer(buf_out)
                .offset(0)
                .range(needed)];
            let writes = [
                vk::WriteDescriptorSet::default()
                    .dst_set(self.desc_set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&bi_a),
                vk::WriteDescriptorSet::default()
                    .dst_set(self.desc_set)
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&bi_b),
                vk::WriteDescriptorSet::default()
                    .dst_set(self.desc_set)
                    .dst_binding(2)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&bi_o),
            ];
            unsafe {
                self.device.update_descriptor_sets(&writes, &[]);
            }
            self.last_bound = Some(bind_key);
        }
        unsafe {
            if self
                .device
                .reset_command_buffer(self.cmd_buf, vk::CommandBufferResetFlags::empty())
                .is_err()
            {
                return false;
            }
            let begin = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            if self
                .device
                .begin_command_buffer(self.cmd_buf, &begin)
                .is_err()
            {
                return false;
            }
            self.device.cmd_bind_pipeline(
                self.cmd_buf,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline,
            );
            self.device.cmd_bind_descriptor_sets(
                self.cmd_buf,
                vk::PipelineBindPoint::COMPUTE,
                self.pipe_layout,
                0,
                &[self.desc_set],
                &[],
            );
            let pc_bytes = std::slice::from_raw_parts(
                (&pc as *const PushConstants).cast::<u8>(),
                std::mem::size_of::<PushConstants>(),
            );
            self.device.cmd_push_constants(
                self.cmd_buf,
                self.pipe_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                pc_bytes,
            );
            self.device.cmd_dispatch(self.cmd_buf, groups, 1, 1);

            let barrier = [vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                .dst_access_mask(vk::AccessFlags::HOST_READ)];
            self.device.cmd_pipeline_barrier(
                self.cmd_buf,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &barrier,
                &[],
                &[],
            );
            if self.device.end_command_buffer(self.cmd_buf).is_err() {
                return false;
            }
            let _ = self.device.reset_fences(&[self.fence]);
            let cmds = [self.cmd_buf];
            let submit = [vk::SubmitInfo::default().command_buffers(&cmds)];
            if self
                .device
                .queue_submit(self.queue, &submit, self.fence)
                .is_err()
            {
                return false;
            }
            if self
                .device
                .wait_for_fences(&[self.fence], true, 5_000_000_000)
                .is_err()
            {
                self.poisoned = true;
                return false;
            }
        }

        Self::download(hb_out, &mut out[..byte_len])
    }
}

impl Drop for VulkanComputeBackend {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            for slot in [&mut self.buf_a, &mut self.buf_b, &mut self.buf_out] {
                if let Some(hb) = slot.take() {
                    if !hb.mapped.is_null() {
                        self.device.unmap_memory(hb.memory);
                    }
                    self.device.destroy_buffer(hb.buffer, None);
                    self.device.free_memory(hb.memory, None);
                }
            }
            self.device.destroy_pipeline(self.pipeline, None);
            self.device.destroy_shader_module(self.shader_module, None);
            self.device.destroy_pipeline_layout(self.pipe_layout, None);
            self.device.destroy_descriptor_pool(self.desc_pool, None);
            self.device.destroy_descriptor_set_layout(self.dsl, None);
            self.device.destroy_fence(self.fence, None);
            self.device.destroy_command_pool(self.cmd_pool, None);
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
        let _ = std::ptr::null::<c_void>();
    }
}

fn backend() -> Option<&'static Mutex<VulkanComputeBackend>> {
    static BACKEND: OnceLock<Option<Mutex<VulkanComputeBackend>>> = OnceLock::new();
    BACKEND
        .get_or_init(|| VulkanComputeBackend::try_new().map(Mutex::new))
        .as_ref()
}

pub fn try_dispatch_elementwise_vulkan(
    desc: &DmlOperatorDesc,
    inputs: &[&[u8]],
    output: &mut [u8],
) -> bool {
    if desc.output_desc.data_type != DML_TENSOR_DATA_TYPE_FLOAT32
        || desc.input_descs[0].data_type != DML_TENSOR_DATA_TYPE_FLOAT32
        || inputs.is_empty()
    {
        return false;
    }
    let (op_kind, needs_b, param0, param1) = match desc.op_type {
        DML_OPERATOR_ELEMENT_WISE_RELU | DML_OPERATOR_ACTIVATION_RELU => (0u32, false, 0.0, 0.0),
        DML_OPERATOR_ACTIVATION_LEAKY_RELU => (1u32, false, desc.alpha, 0.0),
        DML_OPERATOR_ELEMENT_WISE_ADD => (2u32, true, 0.0, 0.0),
        DML_OPERATOR_ELEMENT_WISE_MULTIPLY => (3u32, true, 0.0, 0.0),
        DML_OPERATOR_ELEMENT_WISE_CLIP => {
            if desc.clip_min.is_nan() || desc.clip_max.is_nan() || desc.clip_min > desc.clip_max {
                return false;
            }
            (4u32, false, desc.clip_min, desc.clip_max)
        }
        _ => return false,
    };
    if needs_b
        && (inputs.len() < 2 || desc.input_descs[1].data_type != DML_TENSOR_DATA_TYPE_FLOAT32)
    {
        return false;
    }
    let Some(count_usize) = crate::ops::checked_tensor_element_count(&desc.output_desc) else {
        return false;
    };
    let Ok(count) = u32::try_from(count_usize) else {
        return false;
    };
    let Some(mutex) = backend() else {
        return false;
    };
    let Ok(mut guard) = mutex.lock() else {
        return false;
    };
    guard.dispatch_elementwise(
        PushConstants {
            count,
            op_kind,
            param0,
            param1,
        },
        inputs[0],
        if needs_b { Some(inputs[1]) } else { None },
        output,
    )
}
