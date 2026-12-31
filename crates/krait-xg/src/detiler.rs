// SPDX-License-Identifier: GPL-3.0-only

use crate::addrlib::{AddrLibGfx10, KraitXgTexture2DDesc, KraitXgTextureLayout};
use ash::vk;

const XG_DETILE_SPV_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/xg_detile.spv"));

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct DetilePushConstants {
    width_elems: u32,
    height_elems: u32,
    bytes_per_elem: u32,
    linear_row_pitch: u32,
    tiled_row_tiles: u32,
    tile_width_elems: u32,
    tile_height_elems: u32,
    tile_bytes: u32,
    w_bits: u32,
    h_bits: u32,
    variant: u32,
    pipe_shift: u32,
    pipe_mask: u32,
    base_pipe_xor: u32,
    direction: u32,
    tiled_row_pitch: u32,
}

const _: () = assert!(core::mem::size_of::<DetilePushConstants>() == 64);

fn spv_words(bytes: &[u8]) -> Vec<u32> {
    let (chunks, _) = bytes.as_chunks::<4>();
    chunks.iter().map(|&c| u32::from_le_bytes(c)).collect()
}

pub struct XgGpuDetiler {
    device: Option<ash::Device>,
    dsl: vk::DescriptorSetLayout,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pools: Vec<vk::DescriptorPool>,
    active_pool_idx: usize,
}

impl Default for XgGpuDetiler {
    fn default() -> Self {
        Self::new()
    }
}

impl XgGpuDetiler {
    pub fn new() -> Self {
        Self {
            device: None,
            dsl: vk::DescriptorSetLayout::null(),
            pipeline_layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            pools: Vec::new(),
            active_pool_idx: 0,
        }
    }

    pub fn reset_pools(&mut self) {
        if let Some(dev) = self.device.as_ref() {
            for &pool in &self.pools {
                if pool != vk::DescriptorPool::null() {
                    let _ = unsafe {
                        dev.reset_descriptor_pool(pool, vk::DescriptorPoolResetFlags::empty())
                    };
                }
            }
        }
        self.active_pool_idx = 0;
    }

    fn allocate_set(&mut self) -> Option<vk::DescriptorSet> {
        let dev = self.device.as_ref()?;
        if self.dsl == vk::DescriptorSetLayout::null() {
            return None;
        }
        let dsls = [self.dsl];
        while self.active_pool_idx < self.pools.len() {
            let pool = self.pools[self.active_pool_idx];
            let alloc_ci = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&dsls);
            match unsafe { dev.allocate_descriptor_sets(&alloc_ci) } {
                Ok(mut v) => return v.pop(),
                Err(vk::Result::ERROR_OUT_OF_POOL_MEMORY | vk::Result::ERROR_FRAGMENTED_POOL) => {
                    self.active_pool_idx += 1;
                }
                Err(_) => return None,
            }
        }
        const SETS_PER_POOL: u32 = 64;
        let pool_sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(SETS_PER_POOL * 2)];
        let pool_ci = vk::DescriptorPoolCreateInfo::default()
            .max_sets(SETS_PER_POOL)
            .pool_sizes(&pool_sizes);
        let pool = unsafe { dev.create_descriptor_pool(&pool_ci, None) }.ok()?;
        let alloc_ci = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&dsls);
        let set = match unsafe { dev.allocate_descriptor_sets(&alloc_ci) } {
            Ok(mut v) => v.pop(),
            Err(_) => None,
        };
        let Some(chosen) = set else {
            unsafe {
                dev.destroy_descriptor_pool(pool, None);
            }
            return None;
        };
        self.active_pool_idx = self.pools.len();
        self.pools.push(pool);
        Some(chosen)
    }

    pub fn initialize(&mut self, device: ash::Device) -> bool {
        self.shutdown();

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
        ];

        let dsl_ci = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        let dsl = match unsafe { device.create_descriptor_set_layout(&dsl_ci, None) } {
            Ok(v) => v,
            Err(_) => return false,
        };

        let pcr = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
            .offset(0)
            .size(core::mem::size_of::<DetilePushConstants>() as u32)];

        let dsls = [dsl];
        let pl_ci = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&dsls)
            .push_constant_ranges(&pcr);
        let pipeline_layout = match unsafe { device.create_pipeline_layout(&pl_ci, None) } {
            Ok(v) => v,
            Err(_) => {
                unsafe {
                    device.destroy_descriptor_set_layout(dsl, None);
                }
                return false;
            }
        };

        let words = spv_words(XG_DETILE_SPV_BYTES);
        let sm_ci = vk::ShaderModuleCreateInfo::default().code(&words);
        let shader_mod = match unsafe { device.create_shader_module(&sm_ci, None) } {
            Ok(v) => v,
            Err(_) => {
                unsafe {
                    device.destroy_pipeline_layout(pipeline_layout, None);
                    device.destroy_descriptor_set_layout(dsl, None);
                }
                return false;
            }
        };

        let entry = c"main";
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(shader_mod)
            .name(entry);
        let cp_ci = [vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(pipeline_layout)];
        let res =
            unsafe { device.create_compute_pipelines(vk::PipelineCache::null(), &cp_ci, None) };
        unsafe {
            device.destroy_shader_module(shader_mod, None);
        }
        let pipeline = match res {
            Ok(mut list) => list.pop().unwrap_or(vk::Pipeline::null()),
            Err(_) => vk::Pipeline::null(),
        };
        if pipeline == vk::Pipeline::null() {
            unsafe {
                device.destroy_pipeline_layout(pipeline_layout, None);
                device.destroy_descriptor_set_layout(dsl, None);
            }
            return false;
        }
        self.device = Some(device);
        self.dsl = dsl;
        self.pipeline_layout = pipeline_layout;
        self.pipeline = pipeline;
        true
    }

    pub fn shutdown(&mut self) {
        if let Some(dev) = self.device.take() {
            unsafe {
                for pool in self.pools.drain(..) {
                    if pool != vk::DescriptorPool::null() {
                        dev.destroy_descriptor_pool(pool, None);
                    }
                }
                if self.pipeline != vk::Pipeline::null() {
                    dev.destroy_pipeline(self.pipeline, None);
                }
                if self.pipeline_layout != vk::PipelineLayout::null() {
                    dev.destroy_pipeline_layout(self.pipeline_layout, None);
                }
                if self.dsl != vk::DescriptorSetLayout::null() {
                    dev.destroy_descriptor_set_layout(self.dsl, None);
                }
            }
        }
        self.pools.clear();
        self.pipeline = vk::Pipeline::null();
        self.pipeline_layout = vk::PipelineLayout::null();
        self.dsl = vk::DescriptorSetLayout::null();
        self.active_pool_idx = 0;
    }

    pub fn is_ready(&self) -> bool {
        self.pipeline != vk::Pipeline::null()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_convert(
        &mut self,
        cmd: vk::CommandBuffer,
        src_buffer: vk::Buffer,
        src_offset: u64,
        src_range: u64,
        dst_buffer: vk::Buffer,
        dst_offset: u64,
        dst_range: u64,
        desc: &KraitXgTexture2DDesc,
        layout: &KraitXgTextureLayout,
        mip_level: u32,
        array_slice: u32,
        linear_row_pitch: u32,
        linear_to_tiled: bool,
    ) -> bool {
        if !self.is_ready() || mip_level >= layout.mip_levels || array_slice >= layout.array_size {
            return false;
        }
        let Some(fmt) = AddrLibGfx10::query_format_info(desc.format) else {
            return false;
        };
        let Some(tp) = AddrLibGfx10::compute_tile_params(
            layout.swizzle_mode,
            fmt.bytes_per_element,
            layout.device_type,
        ) else {
            return false;
        };
        if (fmt.bytes_per_element & 3) != 0 {
            return false;
        }

        let m = &layout.mips[mip_level as usize];
        if linear_row_pitch < m.width_elements.saturating_mul(fmt.bytes_per_element) {
            return false;
        }
        let Some(set) = self.allocate_set() else {
            return false;
        };
        let Some(dev) = self.device.as_ref() else {
            return false;
        };

        let src_info = [vk::DescriptorBufferInfo::default()
            .buffer(src_buffer)
            .offset(src_offset)
            .range(src_range)];
        let dst_info = [vk::DescriptorBufferInfo::default()
            .buffer(dst_buffer)
            .offset(dst_offset)
            .range(dst_range)];
        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&src_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&dst_info),
        ];
        unsafe {
            dev.update_descriptor_sets(&writes, &[]);
        }

        let pc = DetilePushConstants {
            width_elems: m.width_elements,
            height_elems: m.height_elements,
            bytes_per_elem: fmt.bytes_per_element,
            linear_row_pitch,
            tiled_row_tiles: m
                .padded_width_elements
                .checked_div(tp.tile_width_elements)
                .unwrap_or(1),
            tile_width_elems: tp.tile_width_elements,
            tile_height_elems: tp.tile_height_elements,
            tile_bytes: tp.tile_bytes,
            w_bits: tp.w_bits,
            h_bits: tp.h_bits,
            variant: tp.variant,
            pipe_shift: tp.pipe_shift,
            pipe_mask: tp.pipe_mask,
            base_pipe_xor: AddrLibGfx10::compute_pipe_xor_for_mip(
                layout.swizzle_mode,
                layout.device_type,
                mip_level,
                array_slice,
            ),
            direction: u32::from(!linear_to_tiled),
            tiled_row_pitch: if layout.swizzle_mode == crate::addrlib::KRAIT_XG_SWIZZLE_LINEAR {
                m.row_pitch_bytes
            } else {
                0
            },
        };
        let pc_bytes = unsafe {
            core::slice::from_raw_parts(
                (&pc as *const DetilePushConstants).cast::<u8>(),
                core::mem::size_of::<DetilePushConstants>(),
            )
        };

        let gx = m.width_elements.div_ceil(8);
        let gy = m.height_elements.div_ceil(8);
        unsafe {
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            dev.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline_layout,
                0,
                &[set],
                &[],
            );
            dev.cmd_push_constants(
                cmd,
                self.pipeline_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                pc_bytes,
            );
            dev.cmd_dispatch(cmd, gx, gy, 1);
        }
        true
    }
}

impl Drop for XgGpuDetiler {
    fn drop(&mut self) {
        self.shutdown();
    }
}
