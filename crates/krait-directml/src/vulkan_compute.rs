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
    dim0: u32,
    dim1: u32,
    dim2: u32,
    sub_op: u32,
    param0: f32,
    param1: f32,
}

const DML_OPS_SPV_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dml_ops.spv"));

fn load_spv_words() -> Vec<u32> {
    let mut words = Vec::with_capacity(DML_OPS_SPV_BYTES.len() / 4);
    for &chunk in DML_OPS_SPV_BYTES.as_chunks::<4>().0 {
        words.push(u32::from_le_bytes(chunk));
    }
    words
}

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
    last_bound: Option<(vk::Buffer, u64, vk::Buffer, u64, vk::Buffer, u64)>,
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

        let spv_words = load_spv_words();
        let sm_info = vk::ShaderModuleCreateInfo::default().code(&spv_words);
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
        for idx in 0..self.mem_props.memory_type_count {
            let flags = self.mem_props.memory_types[idx as usize].property_flags;
            if (type_bits & (1 << idx)) != 0
                && flags.contains(
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                )
            {
                return Some(idx);
            }
        }
        None
    }

    fn ensure_buffer(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        slot: &mut Option<HostBuffer>,
        min_bytes: u64,
    ) -> Option<vk::Buffer> {
        if let Some(hb) = slot.as_ref() {
            if hb.capacity >= min_bytes {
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
        let alloc_size = min_bytes.max(256).next_power_of_two();
        let bci = vk::BufferCreateInfo::default()
            .size(alloc_size)
            .usage(vk::BufferUsageFlags::STORAGE_BUFFER);
        let buffer = unsafe { device.create_buffer(&bci, None) }.ok()?;
        let req = unsafe { device.get_buffer_memory_requirements(buffer) };
        let mem_type = (0..mem_props.memory_type_count).find(|&idx| {
            let flags = mem_props.memory_types[idx as usize].property_flags;
            (req.memory_type_bits & (1 << idx)) != 0
                && flags.contains(
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                )
        })?;
        let mai = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mem_type);
        let memory = match unsafe { device.allocate_memory(&mai, None) } {
            Ok(m) => m,
            Err(_) => {
                unsafe { device.destroy_buffer(buffer, None) };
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
        let mapped = match unsafe {
            device.map_memory(memory, 0, alloc_size, vk::MemoryMapFlags::empty())
        } {
            Ok(p) => p.cast::<u8>(),
            Err(_) => {
                unsafe {
                    device.destroy_buffer(buffer, None);
                    device.free_memory(memory, None);
                }
                return None;
            }
        };
        *slot = Some(HostBuffer {
            buffer,
            memory,
            capacity: alloc_size,
            mapped,
        });
        Some(buffer)
    }

    fn upload(hb: &HostBuffer, src: &[u8]) -> bool {
        if src.len() as u64 > hb.capacity || hb.mapped.is_null() {
            return false;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(src.as_ptr(), hb.mapped, src.len());
        }
        true
    }

    fn download(hb: &HostBuffer, dst: &mut [u8]) -> bool {
        if dst.len() as u64 > hb.capacity || hb.mapped.is_null() {
            return false;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(hb.mapped, dst.as_mut_ptr(), dst.len());
        }
        true
    }

    fn dispatch_op(
        &mut self,
        pc: PushConstants,
        in_a: &[u8],
        in_a_bytes: usize,
        in_b: Option<(&[u8], usize)>,
        out: &mut [u8],
        out_bytes: usize,
    ) -> bool {
        if self.poisoned || pc.count == 0 {
            return false;
        }
        let groups = pc.count.div_ceil(64);
        if groups == 0 || groups > self.max_workgroup_count_x {
            return false;
        }
        if in_a.len() < in_a_bytes || out.len() < out_bytes {
            return false;
        }
        if let Some((b_slice, b_bytes)) = in_b {
            if b_slice.len() < b_bytes {
                return false;
            }
        }
        if self.find_host_mem_type(u32::MAX).is_none() {
            return false;
        }
        let a_range = (in_a_bytes as u64).max(4);
        let o_range = (out_bytes as u64).max(4);
        let Some(buf_a) =
            Self::ensure_buffer(&self.device, &self.mem_props, &mut self.buf_a, a_range)
        else {
            return false;
        };
        let (buf_b, b_range) = if let Some((_, b_bytes)) = in_b {
            let br = (b_bytes as u64).max(4);
            let Some(bb) = Self::ensure_buffer(&self.device, &self.mem_props, &mut self.buf_b, br)
            else {
                return false;
            };
            (bb, br)
        } else {
            (buf_a, a_range)
        };
        let Some(buf_out) =
            Self::ensure_buffer(&self.device, &self.mem_props, &mut self.buf_out, o_range)
        else {
            return false;
        };

        let (Some(hb_a), Some(hb_out)) = (self.buf_a.as_ref(), self.buf_out.as_ref()) else {
            return false;
        };
        if !Self::upload(hb_a, &in_a[..in_a_bytes]) {
            return false;
        }
        if let Some((b_slice, b_bytes)) = in_b {
            let Some(hb_b) = self.buf_b.as_ref() else {
                return false;
            };
            if !Self::upload(hb_b, &b_slice[..b_bytes]) {
                return false;
            }
        }

        let bind_key = (buf_a, a_range, buf_b, b_range, buf_out, o_range);
        if self.last_bound != Some(bind_key) {
            let bi_a = [vk::DescriptorBufferInfo::default()
                .buffer(buf_a)
                .offset(0)
                .range(a_range)];
            let bi_b = [vk::DescriptorBufferInfo::default()
                .buffer(buf_b)
                .offset(0)
                .range(b_range)];
            let bi_o = [vk::DescriptorBufferInfo::default()
                .buffer(buf_out)
                .offset(0)
                .range(o_range)];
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

        Self::download(hb_out, &mut out[..out_bytes])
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
    if inputs.is_empty() {
        return false;
    }

    // Cast (F32 <-> I32 or F32 <-> F16)
    if desc.op_type == DML_OPERATOR_CAST {
        let Some(n) = crate::ops::checked_tensor_element_count(&desc.output_desc) else {
            return false;
        };
        if n == 0 {
            return false;
        }
        let (sub_op, count, in_bytes, out_bytes, dim0) =
            match (desc.src_data_type, desc.dst_data_type) {
                (DML_TENSOR_DATA_TYPE_FLOAT32, DML_TENSOR_DATA_TYPE_FLOAT16) => {
                    let words = n.div_ceil(2);
                    (0u32, words, n * 4, words * 4, n as u32)
                }
                (DML_TENSOR_DATA_TYPE_FLOAT16, DML_TENSOR_DATA_TYPE_FLOAT32) => {
                    let words = n.div_ceil(2);
                    (1u32, n, words * 4, n * 4, n as u32)
                }
                (DML_TENSOR_DATA_TYPE_FLOAT32, DML_TENSOR_DATA_TYPE_INT32) => {
                    (2u32, n, n * 4, n * 4, n as u32)
                }
                (DML_TENSOR_DATA_TYPE_INT32, DML_TENSOR_DATA_TYPE_FLOAT32) => {
                    (3u32, n, n * 4, n * 4, n as u32)
                }
                _ => return false,
            };
        let Ok(count_u32) = u32::try_from(count) else {
            return false;
        };
        let Some(mutex) = backend() else {
            return false;
        };
        let Ok(mut guard) = mutex.lock() else {
            return false;
        };
        return guard.dispatch_op(
            PushConstants {
                count: count_u32,
                op_kind: 13,
                dim0,
                dim1: 0,
                dim2: 0,
                sub_op,
                param0: 0.0,
                param1: 0.0,
            },
            inputs[0],
            in_bytes,
            None,
            output,
            out_bytes,
        );
    }

    if desc.output_desc.data_type != DML_TENSOR_DATA_TYPE_FLOAT32
        || desc.input_descs[0].data_type != DML_TENSOR_DATA_TYPE_FLOAT32
    {
        return false;
    }

    // GEMM (2D, no C bias — C bias falls back cleanly to CPU)
    if desc.op_type == DML_OPERATOR_GEMM {
        if inputs.len() != 2 || desc.input_descs[1].data_type != DML_TENSOR_DATA_TYPE_FLOAT32 {
            return false;
        }
        if desc.input_descs[0].dimension_count != 2 || desc.input_descs[1].dimension_count != 2 {
            return false;
        }
        let m = desc.input_descs[0].sizes[0] as usize;
        let k = desc.input_descs[0].sizes[1] as usize;
        let k2 = desc.input_descs[1].sizes[0] as usize;
        let n = desc.input_descs[1].sizes[1] as usize;
        if m == 0 || k == 0 || n == 0 || k != k2 {
            return false;
        }
        let (Some(a_el), Some(b_el), Some(o_el)) =
            (m.checked_mul(k), k.checked_mul(n), m.checked_mul(n))
        else {
            return false;
        };
        let Ok(count) = u32::try_from(o_el) else {
            return false;
        };
        let Some(mutex) = backend() else {
            return false;
        };
        let Ok(mut guard) = mutex.lock() else {
            return false;
        };
        return guard.dispatch_op(
            PushConstants {
                count,
                op_kind: 11,
                dim0: m as u32,
                dim1: n as u32,
                dim2: k as u32,
                sub_op: 0,
                param0: desc.alpha,
                param1: 0.0,
            },
            inputs[0],
            a_el * 4,
            Some((inputs[1], b_el * 4)),
            output,
            o_el * 4,
        );
    }

    // Reduce (all elements -> 1 scalar)
    if desc.op_type == DML_OPERATOR_REDUCE {
        let Some(in_count) = crate::ops::checked_tensor_element_count(&desc.input_descs[0]) else {
            return false;
        };
        if in_count == 0 || desc.reduce_function > DML_REDUCE_FUNCTION_MAX {
            return false;
        }
        let Ok(dim0) = u32::try_from(in_count) else {
            return false;
        };
        let Some(mutex) = backend() else {
            return false;
        };
        let Ok(mut guard) = mutex.lock() else {
            return false;
        };
        return guard.dispatch_op(
            PushConstants {
                count: 1,
                op_kind: 12,
                dim0,
                dim1: 0,
                dim2: 0,
                sub_op: desc.reduce_function,
                param0: 0.0,
                param1: 0.0,
            },
            inputs[0],
            in_count * 4,
            None,
            output,
            4,
        );
    }

    let (op_kind, needs_b, param0, param1, dim0) = match desc.op_type {
        DML_OPERATOR_ELEMENT_WISE_RELU | DML_OPERATOR_ACTIVATION_RELU => (0u32, false, 0.0, 0.0, 0),
        DML_OPERATOR_ACTIVATION_LEAKY_RELU => (1u32, false, desc.alpha, 0.0, 0),
        DML_OPERATOR_ELEMENT_WISE_ADD => (2u32, true, 0.0, 0.0, 0),
        DML_OPERATOR_ELEMENT_WISE_MULTIPLY => (3u32, true, 0.0, 0.0, 0),
        DML_OPERATOR_ELEMENT_WISE_CLIP => {
            if desc.clip_min.is_nan() || desc.clip_max.is_nan() || desc.clip_min > desc.clip_max {
                return false;
            }
            (4u32, false, desc.clip_min, desc.clip_max, 0)
        }
        DML_OPERATOR_ELEMENT_WISE_SUBTRACT => (5u32, true, 0.0, 0.0, 0),
        DML_OPERATOR_ELEMENT_WISE_DIVIDE => (6u32, true, 0.0, 0.0, 0),
        DML_OPERATOR_ELEMENT_WISE_SIGMOID | DML_OPERATOR_ACTIVATION_SIGMOID => {
            (7u32, false, 0.0, 0.0, 0)
        }
        DML_OPERATOR_ELEMENT_WISE_TANH => (8u32, false, 0.0, 0.0, 0),
        DML_OPERATOR_ACTIVATION_GELU => (9u32, false, 0.0, 0.0, 0),
        DML_OPERATOR_ACTIVATION_SOFTMAX => (10u32, false, 0.0, 0.0, 0),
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
    let Some(byte_len) = count_usize.checked_mul(4) else {
        return false;
    };
    let Ok(count) = u32::try_from(count_usize) else {
        return false;
    };
    let row_len = if op_kind == 10 { count } else { dim0 };
    let Some(mutex) = backend() else {
        return false;
    };
    let Ok(mut guard) = mutex.lock() else {
        return false;
    };
    guard.dispatch_op(
        PushConstants {
            count,
            op_kind,
            dim0: row_len,
            dim1: 0,
            dim2: 0,
            sub_op: 0,
            param0,
            param1,
        },
        inputs[0],
        byte_len,
        if needs_b {
            Some((inputs[1], byte_len))
        } else {
            None
        },
        output,
        byte_len,
    )
}
