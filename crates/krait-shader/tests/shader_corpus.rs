// SPDX-License-Identifier: GPL-3.0-only
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::process::Command;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};

use ash::vk;
use krait_abi::{KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_STATUS_SUCCESS};
use krait_d3d12::{
    ComObject, ComProxyInner, D3D12XGetRuntimeStats, D3D12XRelease, D3D12XboxCreateDevice,
    DeviceState, KraitD3D12DeviceXHandle, KraitRuntimeStatsSnapshot,
};
use krait_kernelx::krait_kernelx_init_from_env;
use krait_shader::{
    compute_shader_cache_key, parse_shader_container, parse_sodb_bundle, serialize_dxbc_container,
    serialize_krsh_container, serialize_sodb_bundle, ContainerLane, DirectSpirvEmitter,
    Gfx10Assembler, Gfx10Decoder, Gfx10Format, Gfx10Opcode, Gfx10Operand, HlslLifterCompiler,
    IrLoopRegion, IrModule, OperandKind, ParsedShaderContainer, ShaderBackend, ShaderCacheKey,
    ShaderDiskCache, ShaderPipeline, ShaderStage, SsaIrBuilder, Vkd3dXsSpirvStage,
    VKD3D_PROTON_XS_ABI_VERSION,
};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let id = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "krait_shader_corpus_{tag}_{}_{}",
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct TestDevice {
    handle: KraitD3D12DeviceXHandle,
}

impl TestDevice {
    fn new() -> Self {
        unsafe {
            krait_kernelx_init_from_env();
        }
        let mut handle: KraitD3D12DeviceXHandle = ptr::null_mut();
        let st = unsafe { D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut handle) };
        assert_eq!(st, KRAIT_STATUS_SUCCESS, "D3D12XboxCreateDevice failed");
        Self { handle }
    }

    fn state(&self) -> &DeviceState {
        let obj = unsafe { &*self.handle.cast::<ComObject>() };
        match &obj.inner {
            ComProxyInner::Device(dev) => &dev.state,
            _ => panic!("expected Device COM proxy"),
        }
    }
}

impl Drop for TestDevice {
    fn drop(&mut self) {
        unsafe {
            D3D12XRelease(self.handle);
        }
    }
}

fn float_to_f16(f: f32) -> u16 {
    let bits = f.to_bits();
    let sign = (bits >> 16) & 0x8000;
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    let mant = bits & 0x7FFFFF;
    if exp <= 0 {
        return sign as u16;
    }
    if exp >= 31 {
        return (sign | 0x7C00) as u16;
    }
    (sign | ((exp as u32) << 10) | (mant >> 13)) as u16
}

fn f16_to_float(h: u16) -> f32 {
    let sign = ((h & 0x8000) as u32) << 16;
    let exp = ((h >> 10) & 0x1F) as u32;
    let mant = (h & 0x3FF) as u32;
    if exp == 0 {
        return f32::from_bits(sign);
    }
    f32::from_bits(sign | ((exp + 112) << 23) | (mant << 13))
}

fn run_compute_shader(
    dev: &DeviceState,
    spv: &[u32],
    initial_words: &[u32],
    dispatch_x: u32,
) -> Vec<u32> {
    let byte_size = (initial_words.len() * 4) as u64;
    let bci = vk::BufferCreateInfo::default()
        .size(byte_size)
        .usage(vk::BufferUsageFlags::STORAGE_BUFFER);
    let buf = unsafe { dev.device.create_buffer(&bci, None) }.expect("create buffer");
    let req = unsafe { dev.device.get_buffer_memory_requirements(buf) };
    let mt = dev
        .find_memory_type(
            req.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )
        .expect("find host visible memory type");
    let mai = vk::MemoryAllocateInfo::default()
        .allocation_size(req.size)
        .memory_type_index(mt);
    let mem = unsafe { dev.device.allocate_memory(&mai, None) }.expect("allocate memory");
    unsafe { dev.device.bind_buffer_memory(buf, mem, 0) }.expect("bind buffer memory");

    let mapped = unsafe {
        dev.device
            .map_memory(mem, 0, byte_size, vk::MemoryMapFlags::empty())
    }
    .expect("map memory");
    unsafe {
        ptr::copy_nonoverlapping(
            initial_words.as_ptr().cast::<u8>(),
            mapped.cast::<u8>(),
            byte_size as usize,
        );
    }

    let bindings = [vk::DescriptorSetLayoutBinding::default()
        .binding(0)
        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
        .descriptor_count(1)
        .stage_flags(vk::ShaderStageFlags::COMPUTE)];
    let dsl_ci = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
    let dsl =
        unsafe { dev.device.create_descriptor_set_layout(&dsl_ci, None) }.expect("create dsl");
    let set_layouts = [dsl];
    let pl_ci = vk::PipelineLayoutCreateInfo::default().set_layouts(&set_layouts);
    let pl = unsafe { dev.device.create_pipeline_layout(&pl_ci, None) }.expect("create pl");
    let pipe = dev
        .create_compute_pipeline_spirv(spv, c"main", pl)
        .expect("create compute pipeline");

    let pool_sizes = [vk::DescriptorPoolSize::default()
        .ty(vk::DescriptorType::STORAGE_BUFFER)
        .descriptor_count(1)];
    let dp_ci = vk::DescriptorPoolCreateInfo::default()
        .max_sets(1)
        .pool_sizes(&pool_sizes);
    let dp = unsafe { dev.device.create_descriptor_pool(&dp_ci, None) }.expect("create dp");
    let dsai = vk::DescriptorSetAllocateInfo::default()
        .descriptor_pool(dp)
        .set_layouts(&set_layouts);
    let ds = unsafe { dev.device.allocate_descriptor_sets(&dsai) }.expect("allocate ds")[0];
    let bi = [vk::DescriptorBufferInfo::default()
        .buffer(buf)
        .offset(0)
        .range(byte_size)];
    let writes = [vk::WriteDescriptorSet::default()
        .dst_set(ds)
        .dst_binding(0)
        .dst_array_element(0)
        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
        .buffer_info(&bi)];
    unsafe { dev.device.update_descriptor_sets(&writes, &[]) };

    assert!(dev.run_immediate(|cmd| unsafe {
        dev.device
            .cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipe);
        dev.device
            .cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, pl, 0, &[ds], &[]);
        dev.device.cmd_dispatch(cmd, dispatch_x, 1, 1);
    }));

    let mut out = vec![0u32; initial_words.len()];
    unsafe {
        ptr::copy_nonoverlapping(
            mapped.cast::<u8>(),
            out.as_mut_ptr().cast::<u8>(),
            byte_size as usize,
        );
        dev.device.unmap_memory(mem);
        dev.device.destroy_descriptor_pool(dp, None);
        dev.device.destroy_pipeline(pipe, None);
        dev.device.destroy_pipeline_layout(pl, None);
        dev.device.destroy_descriptor_set_layout(dsl, None);
        dev.device.destroy_buffer(buf, None);
        dev.device.free_memory(mem, None);
    }
    out
}

fn build_fma_compute_krsh() -> Vec<u8> {
    let mut a = Gfx10Assembler::new();
    a.emit(
        Gfx10Opcode::V_LSHLREV_B32,
        Gfx10Operand::vgpr(4),
        Gfx10Operand::int(2),
        Gfx10Operand::vgpr(0),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::BUFFER_LOAD_DWORD,
        Gfx10Operand::vgpr(5),
        Gfx10Operand::vgpr(4),
        Gfx10Operand::none(),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::V_FMA_F32,
        Gfx10Operand::vgpr(6),
        Gfx10Operand::vgpr(5),
        Gfx10Operand::float_bits(2.5f32.to_bits()),
        Gfx10Operand::float_bits(1.0f32.to_bits()),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::BUFFER_STORE_DWORD,
        Gfx10Operand::none(),
        Gfx10Operand::vgpr(4),
        Gfx10Operand::vgpr(6),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit_op(Gfx10Opcode::S_ENDPGM);
    serialize_krsh_container(
        ShaderStage::Compute,
        32,
        4,
        [8, 1, 1],
        &[1, 2, 3, 4],
        &a.encode(),
    )
}

fn build_exec_branch_and_lds_krsh() -> Vec<u8> {
    let mut a = Gfx10Assembler::new();
    a.emit(
        Gfx10Opcode::V_LSHLREV_B32,
        Gfx10Operand::vgpr(4),
        Gfx10Operand::int(2),
        Gfx10Operand::vgpr(0),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::V_ADD_NC_U32,
        Gfx10Operand::vgpr(5),
        Gfx10Operand::vgpr(0),
        Gfx10Operand::int(10),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::DS_WRITE_B32,
        Gfx10Operand::none(),
        Gfx10Operand::vgpr(4),
        Gfx10Operand::vgpr(5),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit_op(Gfx10Opcode::S_BARRIER);
    a.emit(
        Gfx10Opcode::DS_READ_B32,
        Gfx10Operand::vgpr(6),
        Gfx10Operand::vgpr(4),
        Gfx10Operand::none(),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::V_CMP_GT_U32,
        Gfx10Operand::vcc(),
        Gfx10Operand::vgpr(0),
        Gfx10Operand::int(3),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::S_AND_SAVEEXEC_B32,
        Gfx10Operand::sgpr(0),
        Gfx10Operand::vcc(),
        Gfx10Operand::none(),
        Gfx10Operand::none(),
        0,
        0,
    );
    let br_idx = a.instruction_count();
    a.emit_op(Gfx10Opcode::S_CBRANCH_EXECZ);
    a.emit(
        Gfx10Opcode::V_ADD_NC_U32,
        Gfx10Operand::vgpr(6),
        Gfx10Operand::vgpr(6),
        Gfx10Operand::int(100),
        Gfx10Operand::none(),
        0,
        0,
    );
    let merge_idx = a.instruction_count();
    a.patch_branch(br_idx, merge_idx as i32);
    a.emit(
        Gfx10Opcode::S_OR_B32,
        Gfx10Operand::exec(),
        Gfx10Operand::exec(),
        Gfx10Operand::sgpr(0),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::BUFFER_STORE_DWORD,
        Gfx10Operand::none(),
        Gfx10Operand::vgpr(4),
        Gfx10Operand::vgpr(6),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit_op(Gfx10Opcode::S_ENDPGM);
    serialize_krsh_container(ShaderStage::Compute, 32, 4, [8, 1, 1], &[5, 6], &a.encode())
}

fn build_vop3p_krsh() -> Vec<u8> {
    let pk_a = (float_to_f16(1.5) as u32) | ((float_to_f16(2.0) as u32) << 16);
    let pk_b = (float_to_f16(3.0) as u32) | ((float_to_f16(4.5) as u32) << 16);
    let mut a = Gfx10Assembler::new();
    a.emit(
        Gfx10Opcode::V_PK_ADD_F16,
        Gfx10Operand::vgpr(5),
        Gfx10Operand::lit(pk_a),
        Gfx10Operand::lit(pk_b),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::V_DOT2_F32_F16,
        Gfx10Operand::vgpr(6),
        Gfx10Operand::lit(pk_a),
        Gfx10Operand::lit(pk_b),
        Gfx10Operand::float_bits(0.5f32.to_bits()),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::BUFFER_STORE_DWORD,
        Gfx10Operand::none(),
        Gfx10Operand::int(0),
        Gfx10Operand::vgpr(5),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit(
        Gfx10Opcode::BUFFER_STORE_DWORD,
        Gfx10Operand::none(),
        Gfx10Operand::int(4),
        Gfx10Operand::vgpr(6),
        Gfx10Operand::none(),
        0,
        0,
    );
    a.emit_op(Gfx10Opcode::S_ENDPGM);
    serialize_krsh_container(ShaderStage::Compute, 32, 2, [1, 1, 1], &[], &a.encode())
}

fn verify_vertex_pixel_pair(dev: &DeviceState, pipe: &ShaderPipeline) {
    let mut vs = Gfx10Assembler::new();
    vs.emit(
        Gfx10Opcode::V_MOV_B32,
        Gfx10Operand::vgpr(1),
        Gfx10Operand::float_bits((-1.0f32).to_bits()),
        Gfx10Operand::none(),
        Gfx10Operand::none(),
        0,
        0,
    );
    vs.emit(
        Gfx10Opcode::V_MOV_B32,
        Gfx10Operand::vgpr(2),
        Gfx10Operand::float_bits((-1.0f32).to_bits()),
        Gfx10Operand::none(),
        Gfx10Operand::none(),
        0,
        0,
    );
    vs.emit(
        Gfx10Opcode::V_CMP_EQ_U32,
        Gfx10Operand::vcc(),
        Gfx10Operand::vgpr(0),
        Gfx10Operand::int(1),
        Gfx10Operand::none(),
        0,
        0,
    );
    vs.emit(
        Gfx10Opcode::V_CNDMASK_B32,
        Gfx10Operand::vgpr(1),
        Gfx10Operand::vgpr(1),
        Gfx10Operand::float_bits(3.0f32.to_bits()),
        Gfx10Operand::none(),
        0,
        0,
    );
    vs.emit(
        Gfx10Opcode::V_CMP_EQ_U32,
        Gfx10Operand::vcc(),
        Gfx10Operand::vgpr(0),
        Gfx10Operand::int(2),
        Gfx10Operand::none(),
        0,
        0,
    );
    vs.emit(
        Gfx10Opcode::V_CNDMASK_B32,
        Gfx10Operand::vgpr(2),
        Gfx10Operand::vgpr(2),
        Gfx10Operand::float_bits(3.0f32.to_bits()),
        Gfx10Operand::none(),
        0,
        0,
    );
    vs.emit4(
        Gfx10Opcode::EXP_POS0,
        Gfx10Operand::none(),
        Gfx10Operand::vgpr(1),
        Gfx10Operand::vgpr(2),
        Gfx10Operand::float_bits(0.0f32.to_bits()),
        Gfx10Operand::float_bits(1.0f32.to_bits()),
        0,
        0,
    );
    vs.emit4(
        Gfx10Opcode::EXP_PARAM0,
        Gfx10Operand::none(),
        Gfx10Operand::float_bits(0.0f32.to_bits()),
        Gfx10Operand::float_bits(1.0f32.to_bits()),
        Gfx10Operand::float_bits(1.0f32.to_bits()),
        Gfx10Operand::float_bits(1.0f32.to_bits()),
        0,
        0,
    );
    vs.emit_op(Gfx10Opcode::S_ENDPGM);
    let vs_krsh =
        serialize_krsh_container(ShaderStage::Vertex, 32, 0, [1, 1, 1], &[], &vs.encode());

    let mut ps = Gfx10Assembler::new();
    ps.emit4(
        Gfx10Opcode::EXP_MRT0,
        Gfx10Operand::none(),
        Gfx10Operand::vgpr(0),
        Gfx10Operand::vgpr(1),
        Gfx10Operand::vgpr(2),
        Gfx10Operand::vgpr(3),
        0,
        0,
    );
    ps.emit_op(Gfx10Opcode::S_ENDPGM);
    let ps_krsh = serialize_krsh_container(ShaderStage::Pixel, 32, 0, [1, 1, 1], &[], &ps.encode());

    let vs_out = pipe.translate_container(&vs_krsh, true);
    assert!(
        vs_out.ok && !vs_out.spirv_words.is_empty(),
        "VS failed: {}",
        vs_out.error
    );
    let ps_out = pipe.translate_container(&ps_krsh, true);
    assert!(
        ps_out.ok && !ps_out.spirv_words.is_empty(),
        "PS failed: {}",
        ps_out.error
    );

    let pl_ci = vk::PipelineLayoutCreateInfo::default();
    let pl = unsafe { dev.device.create_pipeline_layout(&pl_ci, None) }.expect("create pl");
    let gp = DeviceState::create_graphics_pipeline_spirv_on(
        &dev.device,
        &vs_out.spirv_words,
        &ps_out.spirv_words,
        c"main",
        vk::Format::R8G8B8A8_UNORM,
        pl,
    )
    .expect("create graphics pipeline");

    let ici = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(vk::Format::R8G8B8A8_UNORM)
        .extent(vk::Extent3D {
            width: 16,
            height: 16,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED);
    let img = unsafe { dev.device.create_image(&ici, None) }.expect("create image");
    let ireq = unsafe { dev.device.get_image_memory_requirements(img) };
    let imai = vk::MemoryAllocateInfo::default()
        .allocation_size(ireq.size)
        .memory_type_index(
            dev.find_memory_type(ireq.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)
                .expect("device local mem"),
        );
    let imem = unsafe { dev.device.allocate_memory(&imai, None) }.expect("alloc image mem");
    unsafe { dev.device.bind_image_memory(img, imem, 0) }.expect("bind image mem");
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
    let iv = unsafe { dev.device.create_image_view(&ivci, None) }.expect("create image view");

    let bci = vk::BufferCreateInfo::default()
        .size(16 * 16 * 4)
        .usage(vk::BufferUsageFlags::TRANSFER_DST)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);
    let rb = unsafe { dev.device.create_buffer(&bci, None) }.expect("create readback buffer");
    let breq = unsafe { dev.device.get_buffer_memory_requirements(rb) };
    let bmai = vk::MemoryAllocateInfo::default()
        .allocation_size(breq.size)
        .memory_type_index(
            dev.find_memory_type(
                breq.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )
            .expect("host visible mem"),
        );
    let rb_mem = unsafe { dev.device.allocate_memory(&bmai, None) }.expect("alloc rb mem");
    unsafe { dev.device.bind_buffer_memory(rb, rb_mem, 0) }.expect("bind rb mem");

    let subrange = vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    };

    assert!(dev.run_immediate(|cmd| unsafe {
        let b1 = [vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::empty())
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(img)
            .subresource_range(subrange)];
        dev.device.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &b1,
        );
        let atts = [vk::RenderingAttachmentInfo::default()
            .image_view(iv)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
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
                    width: 16,
                    height: 16,
                },
            })
            .layer_count(1)
            .color_attachments(&atts);
        dev.device.cmd_begin_rendering(cmd, &ri);
        let vp = [vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: 16.0,
            height: 16.0,
            min_depth: 0.0,
            max_depth: 1.0,
        }];
        let sc = [vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: vk::Extent2D {
                width: 16,
                height: 16,
            },
        }];
        dev.device.cmd_set_viewport(cmd, 0, &vp);
        dev.device.cmd_set_scissor(cmd, 0, &sc);
        dev.device
            .cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, gp);
        dev.device.cmd_draw(cmd, 3, 1, 0, 0);
        dev.device.cmd_end_rendering(cmd);

        let b2 = [vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
            .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(img)
            .subresource_range(subrange)];
        dev.device.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &b2,
        );
        let reg = [vk::BufferImageCopy::default()
            .buffer_offset(0)
            .buffer_row_length(0)
            .buffer_image_height(0)
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            })
            .image_offset(vk::Offset3D { x: 0, y: 0, z: 0 })
            .image_extent(vk::Extent3D {
                width: 16,
                height: 16,
                depth: 1,
            })];
        dev.device.cmd_copy_image_to_buffer(
            cmd,
            img,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            rb,
            &reg,
        );
    }));

    let ptr = unsafe {
        dev.device
            .map_memory(rb_mem, 0, 16 * 16 * 4, vk::MemoryMapFlags::empty())
    }
    .expect("map readback")
    .cast::<u8>();
    let px = unsafe { std::slice::from_raw_parts(ptr, 4) };
    assert_eq!(px, &[0, 255, 255, 255], "expected solid cyan pixel");
    unsafe {
        dev.device.unmap_memory(rb_mem);
        dev.device.destroy_buffer(rb, None);
        dev.device.free_memory(rb_mem, None);
        dev.device.destroy_image_view(iv, None);
        dev.device.destroy_image(img, None);
        dev.device.free_memory(imem, None);
        dev.device.destroy_pipeline(gp, None);
        dev.device.destroy_pipeline_layout(pl, None);
    }
}

#[test]
fn lane1_dxbc_xbox_metadata_stripping() {
    let dxbc = serialize_dxbc_container(&[
        ("DXIL", vec![1, 2, 3, 4, 5, 6, 7, 8]),
        ("XBOX", vec![0xDE, 0xAD, 0xBE, 0xEF]),
        ("XSGD", vec![0xCA, 0xFE]),
        ("RDNA", vec![0x11, 0x22]),
    ]);
    let stripped = parse_shader_container(&dxbc).expect("parse DXBC");
    assert_eq!(stripped.lane, ContainerLane::DxilStrip);
    assert_eq!(stripped.stripped_chunks.len(), 3);
    assert!(stripped.payload_bytes.len() < dxbc.len());
}

#[test]
fn compute_fma_lds_vop3p_subgroup_raw_rdna2_loop_alu_and_mimg_parity() {
    let tdev = TestDevice::new();
    let dev = tdev.state();
    let tmp = TempDirGuard::new("compute");

    let mut pipe = ShaderPipeline::new();
    pipe.set_preferred_backend(ShaderBackend::Hlsl);
    assert!(pipe.open_cache(tmp.path.join("cache_v1.bin").to_str().unwrap()));

    let mut pipe2 = ShaderPipeline::new();
    pipe2.set_preferred_backend(ShaderBackend::DirectSpirv);
    assert!(pipe2.open_cache(tmp.path.join("cache_v2.bin").to_str().unwrap()));

    let fma_krsh = build_fma_compute_krsh();
    let fma_out = pipe.translate_container(&fma_krsh, true);
    assert!(fma_out.ok && !fma_out.cache_hit, "{}", fma_out.error);
    let fma_s2 = pipe2.translate_container(&fma_krsh, true);
    assert!(fma_s2.ok, "Direct SPIR-V FMA error: {}", fma_s2.error);
    assert!(fma_s2.compile_ms < fma_out.compile_ms);
    let fma_in: Vec<u32> = (0..8).map(|i| (i as f32).to_bits()).collect();
    let fma_res = run_compute_shader(dev, &fma_out.spirv_words, &fma_in, 1);
    let fma_res2 = run_compute_shader(dev, &fma_s2.spirv_words, &fma_in, 1);
    assert_eq!(fma_res, fma_res2);
    for (i, word) in fma_res.iter().enumerate() {
        let expected = (i as f32) * 2.5 + 1.0;
        assert!((f32::from_bits(*word) - expected).abs() < 1e-4);
    }

    let lds_krsh = build_exec_branch_and_lds_krsh();
    let lds_out = pipe.translate_container(&lds_krsh, true);
    assert!(lds_out.ok, "{}", lds_out.error);
    let lds_s2 = pipe2.translate_container(&lds_krsh, true);
    assert!(lds_s2.ok, "Direct SPIR-V LDS error: {}", lds_s2.error);
    let lds_in = vec![0u32; 8];
    let lds_res = run_compute_shader(dev, &lds_out.spirv_words, &lds_in, 1);
    let lds_res2 = run_compute_shader(dev, &lds_s2.spirv_words, &lds_in, 1);
    assert_eq!(lds_res, lds_res2);
    for (i, word) in lds_res.iter().enumerate() {
        let expected = (i as u32 + 10) + if i > 3 { 100 } else { 0 };
        assert_eq!(*word, expected);
    }

    let vop3p_krsh = build_vop3p_krsh();
    let vop3p_out = pipe.translate_container(&vop3p_krsh, true);
    assert!(vop3p_out.ok, "{}", vop3p_out.error);
    let vop3p_s2 = pipe2.translate_container(&vop3p_krsh, true);
    assert!(vop3p_s2.ok, "Direct SPIR-V VOP3P error: {}", vop3p_s2.error);
    let vop3p_res = run_compute_shader(dev, &vop3p_out.spirv_words, &[0u32; 2], 1);
    let vop3p_res2 = run_compute_shader(dev, &vop3p_s2.spirv_words, &[0u32; 2], 1);
    assert_eq!(vop3p_res, vop3p_res2);
    assert!((f16_to_float((vop3p_res[0] & 0xFFFF) as u16) - 4.5).abs() < 1e-2);
    assert!((f16_to_float((vop3p_res[0] >> 16) as u16) - 6.5).abs() < 1e-2);
    assert!((f32::from_bits(vop3p_res[1]) - 14.0).abs() < 1e-2);

    {
        let mut sg = Gfx10Assembler::new();
        sg.emit(
            Gfx10Opcode::V_ADD_NC_U32,
            Gfx10Operand::vgpr(4),
            Gfx10Operand::vgpr(0),
            Gfx10Operand::int(7),
            Gfx10Operand::none(),
            0,
            0,
        );
        sg.emit(
            Gfx10Opcode::V_READFIRSTLANE_B32,
            Gfx10Operand::sgpr(0),
            Gfx10Operand::vgpr(4),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        sg.emit(
            Gfx10Opcode::V_MBCNT_LO_U32_B32,
            Gfx10Operand::vgpr(5),
            Gfx10Operand::lit(0xFFFFFFFF),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        sg.emit(
            Gfx10Opcode::V_LSHLREV_B32,
            Gfx10Operand::vgpr(6),
            Gfx10Operand::int(2),
            Gfx10Operand::vgpr(0),
            Gfx10Operand::none(),
            0,
            0,
        );
        sg.emit(
            Gfx10Opcode::V_ADD_NC_U32,
            Gfx10Operand::vgpr(7),
            Gfx10Operand::sgpr(0),
            Gfx10Operand::vgpr(5),
            Gfx10Operand::none(),
            0,
            0,
        );
        sg.emit(
            Gfx10Opcode::BUFFER_STORE_DWORD,
            Gfx10Operand::none(),
            Gfx10Operand::vgpr(6),
            Gfx10Operand::vgpr(7),
            Gfx10Operand::none(),
            0,
            0,
        );
        sg.emit_op(Gfx10Opcode::S_ENDPGM);
        let sg_krsh =
            serialize_krsh_container(ShaderStage::Compute, 32, 2, [8, 1, 1], &[], &sg.encode());
        let sg_s2 = pipe2.translate_container(&sg_krsh, true);
        assert!(sg_s2.ok, "Direct SPIR-V subgroup error: {}", sg_s2.error);
        let sg_res = run_compute_shader(dev, &sg_s2.spirv_words, &[0u32; 8], 1);
        assert_eq!(sg_res[0], 7);
    }

    {
        let mut raw_as = Gfx10Assembler::new();
        raw_as.emit(
            Gfx10Opcode::V_LSHLREV_B32,
            Gfx10Operand::vgpr(1),
            Gfx10Operand::int(2),
            Gfx10Operand::vgpr(0),
            Gfx10Operand::none(),
            0,
            0,
        );
        raw_as.emit(
            Gfx10Opcode::BUFFER_LOAD_DWORD,
            Gfx10Operand::vgpr(2),
            Gfx10Operand::vgpr(1),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        raw_as.emit_op(Gfx10Opcode::S_WAITCNT);
        raw_as.emit(
            Gfx10Opcode::V_FMA_F32,
            Gfx10Operand::vgpr(3),
            Gfx10Operand::vgpr(2),
            Gfx10Operand::float_bits(2.0f32.to_bits()),
            Gfx10Operand::float_bits(1.0f32.to_bits()),
            0,
            0,
        );
        raw_as.emit(
            Gfx10Opcode::V_MIN_F32,
            Gfx10Operand::vgpr(3),
            Gfx10Operand::vgpr(3),
            Gfx10Operand::float_bits(9.0f32.to_bits()),
            Gfx10Operand::none(),
            0,
            0,
        );
        raw_as.emit(
            Gfx10Opcode::V_MAX_F32,
            Gfx10Operand::vgpr(3),
            Gfx10Operand::vgpr(3),
            Gfx10Operand::float_bits(3.0f32.to_bits()),
            Gfx10Operand::none(),
            0,
            0,
        );
        raw_as.emit(
            Gfx10Opcode::BUFFER_STORE_DWORD,
            Gfx10Operand::none(),
            Gfx10Operand::vgpr(1),
            Gfx10Operand::vgpr(3),
            Gfx10Operand::none(),
            0,
            0,
        );
        raw_as.emit_op(Gfx10Opcode::S_ENDPGM);
        let raw_bytes = raw_as.encode_raw_rdna2();
        assert!(raw_bytes.len() >= 4 && &raw_bytes[0..4] != b"GFX1");
        let decoded_raw = Gfx10Decoder::decode(&raw_bytes).expect("decode raw GFX10.3");
        assert_eq!(decoded_raw.len(), raw_as.instruction_count() as usize);
        assert_eq!(decoded_raw[3].opcode, Gfx10Opcode::V_FMA_F32);
        let raw_krsh =
            serialize_krsh_container(ShaderStage::Compute, 32, 2, [8, 1, 1], &[], &raw_bytes);
        let raw_hlsl = pipe.translate_container(&raw_krsh, true);
        assert!(raw_hlsl.ok, "Raw GFX10.3 HLSL error: {}", raw_hlsl.error);
        let raw_in: Vec<u32> = (0..8).map(|i| (i as f32).to_bits()).collect();
        let raw_res = run_compute_shader(dev, &raw_hlsl.spirv_words, &raw_in, 1);
        for (i, word) in raw_res.iter().enumerate() {
            let expected = (i as f32 * 2.0 + 1.0).clamp(3.0, 9.0);
            assert!((f32::from_bits(*word) - expected).abs() < 1e-4);
        }
    }

    {
        let mut lp = Gfx10Assembler::new();
        lp.emit(
            Gfx10Opcode::S_MOV_B32,
            Gfx10Operand::sgpr(0),
            Gfx10Operand::int(0),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        lp.emit(
            Gfx10Opcode::S_MOV_B32,
            Gfx10Operand::sgpr(1),
            Gfx10Operand::int(1),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        let hdr = lp.instruction_count();
        lp.emit(
            Gfx10Opcode::S_ADD_U32,
            Gfx10Operand::sgpr(0),
            Gfx10Operand::sgpr(0),
            Gfx10Operand::sgpr(1),
            Gfx10Operand::none(),
            0,
            0,
        );
        lp.emit(
            Gfx10Opcode::S_ADD_U32,
            Gfx10Operand::sgpr(1),
            Gfx10Operand::sgpr(1),
            Gfx10Operand::int(1),
            Gfx10Operand::none(),
            0,
            0,
        );
        lp.emit(
            Gfx10Opcode::S_CMP_LT_U32,
            Gfx10Operand::none(),
            Gfx10Operand::sgpr(1),
            Gfx10Operand::int(11),
            Gfx10Operand::none(),
            0,
            0,
        );
        lp.emit(
            Gfx10Opcode::S_CBRANCH_SCC1,
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            hdr as i32,
            0,
        );
        lp.emit(
            Gfx10Opcode::V_LSHLREV_B32,
            Gfx10Operand::vgpr(2),
            Gfx10Operand::int(2),
            Gfx10Operand::vgpr(0),
            Gfx10Operand::none(),
            0,
            0,
        );
        lp.emit(
            Gfx10Opcode::BUFFER_STORE_DWORD,
            Gfx10Operand::none(),
            Gfx10Operand::vgpr(2),
            Gfx10Operand::sgpr(0),
            Gfx10Operand::none(),
            0,
            0,
        );
        lp.emit_op(Gfx10Opcode::S_ENDPGM);
        let lp_krsh =
            serialize_krsh_container(ShaderStage::Compute, 32, 0, [1, 1, 1], &[], &lp.encode());
        let lp_s2 = pipe2.translate_container(&lp_krsh, true);
        assert!(lp_s2.ok, "Direct SPIR-V loop error: {}", lp_s2.error);
        let lp_res = run_compute_shader(dev, &lp_s2.spirv_words, &[0u32], 1);
        assert_eq!(lp_res[0], 55);
    }

    {
        let mut alu = Gfx10Assembler::new();
        alu.emit_op(Gfx10Opcode::S_NOP);
        alu.emit_op(Gfx10Opcode::S_WAITCNT);
        alu.emit(
            Gfx10Opcode::S_CMP_EQ_U32,
            Gfx10Operand::none(),
            Gfx10Operand::int(1),
            Gfx10Operand::int(2),
            Gfx10Operand::none(),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::S_CMP_LT_I32,
            Gfx10Operand::none(),
            Gfx10Operand::int(-3),
            Gfx10Operand::int(5),
            Gfx10Operand::none(),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::S_CSELECT_B32,
            Gfx10Operand::sgpr(0),
            Gfx10Operand::int(42),
            Gfx10Operand::int(99),
            Gfx10Operand::none(),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::V_ADD3_U32,
            Gfx10Operand::vgpr(1),
            Gfx10Operand::sgpr(0),
            Gfx10Operand::int(10),
            Gfx10Operand::int(3),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::V_LSHL_ADD_U32,
            Gfx10Operand::vgpr(2),
            Gfx10Operand::int(5),
            Gfx10Operand::int(2),
            Gfx10Operand::int(7),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::V_MOV_B32,
            Gfx10Operand::vgpr(3),
            Gfx10Operand::float_bits(1.0f32.to_bits()),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::V_FMAC_F32,
            Gfx10Operand::vgpr(3),
            Gfx10Operand::float_bits(2.0f32.to_bits()),
            Gfx10Operand::float_bits(3.0f32.to_bits()),
            Gfx10Operand::none(),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::V_MIN_F32,
            Gfx10Operand::vgpr(4),
            Gfx10Operand::vgpr(3),
            Gfx10Operand::float_bits(5.0f32.to_bits()),
            Gfx10Operand::none(),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::V_MAX_F32,
            Gfx10Operand::vgpr(4),
            Gfx10Operand::vgpr(4),
            Gfx10Operand::float_bits(6.0f32.to_bits()),
            Gfx10Operand::none(),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::V_MED3_F32,
            Gfx10Operand::vgpr(5),
            Gfx10Operand::float_bits(2.0f32.to_bits()),
            Gfx10Operand::float_bits(9.0f32.to_bits()),
            Gfx10Operand::float_bits(4.0f32.to_bits()),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::V_SIN_F32,
            Gfx10Operand::vgpr(6),
            Gfx10Operand::float_bits(0.0f32.to_bits()),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        alu.emit(
            Gfx10Opcode::V_DOT4_I32_I8,
            Gfx10Operand::vgpr(7),
            Gfx10Operand::lit(0x01020304),
            Gfx10Operand::lit(0x010101FE),
            Gfx10Operand::int(10),
            0,
            0,
        );
        for (i, reg) in [1u32, 2, 4, 5, 6, 7].iter().enumerate() {
            alu.emit(
                Gfx10Opcode::BUFFER_STORE_DWORD,
                Gfx10Operand::none(),
                Gfx10Operand::int((i * 4) as i32),
                Gfx10Operand::vgpr(*reg),
                Gfx10Operand::none(),
                0,
                0,
            );
        }
        alu.emit_op(Gfx10Opcode::S_ENDPGM);

        let pc = ParsedShaderContainer {
            stage: ShaderStage::Compute,
            wave_size: 32,
            workgroup_size: [1, 1, 1],
            ..Default::default()
        };
        let enc = alu.encode();
        let decoded = Gfx10Decoder::decode(&enc).expect("decode ALU");
        let ir = SsaIrBuilder::build(&pc, &decoded).expect("build SSA IR");
        assert!(ir.insts.len() < decoded.len());
        assert!(ir.opt_stats.eliminated_dead_ops >= 3);

        let alu_krsh = serialize_krsh_container(ShaderStage::Compute, 32, 0, [1, 1, 1], &[], &enc);
        let alu_s2 = pipe2.translate_container(&alu_krsh, true);
        assert!(alu_s2.ok, "Direct SPIR-V ALU error: {}", alu_s2.error);
        let alu_res = run_compute_shader(dev, &alu_s2.spirv_words, &[0u32; 6], 1);
        assert_eq!(alu_res[0], 55);
        assert_eq!(alu_res[1], 27);
        assert!((f32::from_bits(alu_res[2]) - 6.0).abs() < 1e-4);
        assert!((f32::from_bits(alu_res[3]) - 4.0).abs() < 1e-4);
        assert!((f32::from_bits(alu_res[4]) - 0.0).abs() < 1e-4);
        assert_eq!(alu_res[5], 8);
    }

    {
        let mut krsg = vec![0u8; 16];
        krsg[0..4].copy_from_slice(&0x4753524Bu32.to_le_bytes());
        krsg[4..8].copy_from_slice(&4u32.to_le_bytes());
        let mut mimg = Gfx10Assembler::new();
        mimg.emit(
            Gfx10Opcode::V_MOV_B32,
            Gfx10Operand::vgpr(4),
            Gfx10Operand::sgpr(0),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        mimg.emit(
            Gfx10Opcode::V_READLANE_B32,
            Gfx10Operand::sgpr(4),
            Gfx10Operand::vgpr(4),
            Gfx10Operand::int(0),
            Gfx10Operand::none(),
            0,
            0,
        );
        mimg.emit(
            Gfx10Opcode::V_PERMLANE16_B32,
            Gfx10Operand::vgpr(5),
            Gfx10Operand::vgpr(4),
            Gfx10Operand::int(1),
            Gfx10Operand::none(),
            0,
            0,
        );
        mimg.emit(
            Gfx10Opcode::IMAGE_LOAD,
            Gfx10Operand::vgpr(8),
            Gfx10Operand::vgpr(0),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        mimg.emit(
            Gfx10Opcode::IMAGE_STORE,
            Gfx10Operand::none(),
            Gfx10Operand::vgpr(0),
            Gfx10Operand::vgpr(8),
            Gfx10Operand::none(),
            1,
            0,
        );
        mimg.emit(
            Gfx10Opcode::IMAGE_SAMPLE,
            Gfx10Operand::vgpr(12),
            Gfx10Operand::vgpr(0),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            2,
            0,
        );
        mimg.emit_op(Gfx10Opcode::S_ENDPGM);
        let m_krsh = serialize_krsh_container(
            ShaderStage::Compute,
            32,
            4,
            [8, 1, 1],
            &krsg,
            &mimg.encode(),
        );
        let m_s2 = pipe2.translate_container(&m_krsh, true);
        assert!(m_s2.ok, "Direct SPIR-V MIMG/KRSG error: {}", m_s2.error);
    }

    {
        const _: () = assert!(VKD3D_PROTON_XS_ABI_VERSION == 1);
        let st = Vkd3dXsSpirvStage {
            stage: vk::ShaderStageFlags::COMPUTE.as_raw(),
            spirv_words: fma_s2.spirv_words.as_ptr(),
            spirv_word_count: fma_s2.spirv_words.len(),
            entry_point: c"main".as_ptr(),
            subgroup_size: 32,
        };
        assert!(st.spirv_word_count > 0);
        let mut stats = KraitRuntimeStatsSnapshot::default();
        assert_eq!(
            unsafe { D3D12XGetRuntimeStats(&mut stats) },
            KRAIT_STATUS_SUCCESS
        );
        assert!(stats.hlsl_compile_ms > 0.0 && stats.spirv_compile_ms > 0.0);
    }
}

#[test]
fn vertex_pixel_pair_golden_cyan_framebuffer_both_backends() {
    let tdev = TestDevice::new();
    let dev = tdev.state();
    let tmp = TempDirGuard::new("vs_ps");

    let mut pipe_hlsl = ShaderPipeline::new();
    pipe_hlsl.set_preferred_backend(ShaderBackend::Hlsl);
    assert!(pipe_hlsl.open_cache(tmp.path.join("hlsl.bin").to_str().unwrap()));

    let mut pipe_spv = ShaderPipeline::new();
    pipe_spv.set_preferred_backend(ShaderBackend::DirectSpirv);
    assert!(pipe_spv.open_cache(tmp.path.join("spv.bin").to_str().unwrap()));

    verify_vertex_pixel_pair(dev, &pipe_hlsl);
    verify_vertex_pixel_pair(dev, &pipe_spv);
}

#[test]
fn advanced_rdna2_mesh_vrs_sampler_feedback_and_ray_query_spirv16() {
    let tdev = TestDevice::new();
    let dev = tdev.state();

    let mesh_spv = DirectSpirvEmitter::emit_mesh_shader_triangle_ext();
    HlslLifterCompiler::validate_spirv(&mesh_spv).expect("MeshEXT validation failed");

    let vrs_spv = DirectSpirvEmitter::emit_vrs_tier2_vertex_shader();
    HlslLifterCompiler::validate_spirv(&vrs_spv).expect("VRS Tier 2 validation failed");

    let fb_spv = DirectSpirvEmitter::emit_sampler_feedback_compute(2);
    HlslLifterCompiler::validate_spirv(&fb_spv).expect("Sampler Feedback validation failed");
    let fb_res = run_compute_shader(dev, &fb_spv, &[5u32], 1);
    assert_eq!(fb_res[0], 2);

    let rq_spv = DirectSpirvEmitter::emit_ray_query_intersect_compute();
    HlslLifterCompiler::validate_spirv(&rq_spv).expect("RayQueryKHR validation failed");
}

#[test]
fn disk_cache_persistence_hits_crc32_corruption_and_truncation_recovery() {
    let tmp = TempDirGuard::new("cache");
    let cache_file = tmp.path.join("cache_v1.bin");
    let cache_file2 = tmp.path.join("cache_v2.bin");

    let fma_krsh = build_fma_compute_krsh();

    let mut pipe = ShaderPipeline::new();
    pipe.set_preferred_backend(ShaderBackend::Hlsl);
    assert!(pipe.open_cache(cache_file.to_str().unwrap()));
    let fma_out = pipe.translate_container(&fma_krsh, true);
    assert!(fma_out.ok && !fma_out.cache_hit, "{}", fma_out.error);

    let mut pipe2 = ShaderPipeline::new();
    pipe2.set_preferred_backend(ShaderBackend::DirectSpirv);
    assert!(pipe2.open_cache(cache_file2.to_str().unwrap()));
    let fma_s2 = pipe2.translate_container(&fma_krsh, true);
    assert!(fma_s2.ok && !fma_s2.cache_hit, "{}", fma_s2.error);

    let mut reload_pipe = ShaderPipeline::new();
    reload_pipe.set_preferred_backend(ShaderBackend::Hlsl);
    assert!(reload_pipe.open_cache(cache_file.to_str().unwrap()));
    let hit = reload_pipe.translate_container(&fma_krsh, false);
    assert!(hit.ok && hit.cache_hit && hit.spirv_words == fma_out.spirv_words);

    let mut reload_pipe2 = ShaderPipeline::new();
    assert_eq!(reload_pipe2.preferred_backend(), ShaderBackend::DirectSpirv);
    assert!(reload_pipe2.open_cache(cache_file2.to_str().unwrap()));
    let hit2 = reload_pipe2.translate_container(&fma_krsh, false);
    assert!(hit2.ok && hit2.cache_hit && hit2.spirv_words == fma_s2.spirv_words);

    let bad_cache = tmp.path.join("bad_cache.bin");
    fs::copy(&cache_file, &bad_cache).unwrap();
    {
        let mut f = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&bad_cache)
            .unwrap();
        f.seek(SeekFrom::Start(60)).unwrap();
        f.write_all(&[0xFF]).unwrap();
    }
    let dc = ShaderDiskCache::new();
    assert!(dc.open(bad_cache.to_str().unwrap()));
    assert!(dc.stats().corrupt_entries_skipped >= 1);

    let trunc_cache = tmp.path.join("trunc_cache.bin");
    fs::copy(&cache_file, &trunc_cache).unwrap();
    let orig_size = fs::metadata(&trunc_cache).unwrap().len();
    {
        let mut tail = OpenOptions::new().append(true).open(&trunc_cache).unwrap();
        tail.write_all(&[0x11, 0x22, 0x33, 0x44, 0x55]).unwrap();
    }
    assert_eq!(fs::metadata(&trunc_cache).unwrap().len(), orig_size + 5);

    let k_wave = compute_shader_cache_key(
        &[1, 2, 3, 4],
        &[5, 6],
        ShaderStage::Compute,
        1,
        0,
        Some([8, 1, 1]),
        64,
    );
    let extra_bytes = vec![0x03, 0x02, 0x23, 0x07, 0x00, 0x06, 0x01, 0x00];
    {
        let dc = ShaderDiskCache::new();
        assert!(dc.open(trunc_cache.to_str().unwrap()));
        assert_eq!(fs::metadata(&trunc_cache).unwrap().len(), orig_size);
        assert!(dc.store(k_wave, ShaderStage::Compute, 1, &extra_bytes));
    }
    {
        let dc2 = ShaderDiskCache::new();
        assert!(dc2.open(trunc_cache.to_str().unwrap()));
        let got_orig = dc2.lookup(&fma_out.cache_key).expect("lookup orig");
        assert_eq!(got_orig.bytes.len(), fma_out.spirv_words.len() * 4);
        let got_extra = dc2.lookup(&k_wave).expect("lookup extra");
        assert_eq!(got_extra.bytes, extra_bytes);
    }

    let hdr48_cache = tmp.path.join("hdr48_cache.bin");
    fs::copy(&cache_file, &hdr48_cache).unwrap();
    let h_orig = fs::metadata(&hdr48_cache).unwrap().len();
    {
        let mut tail = OpenOptions::new().append(true).open(&hdr48_cache).unwrap();
        let mut partial = vec![0u8; 52];
        partial[40..44].copy_from_slice(&1024u32.to_le_bytes());
        tail.write_all(&partial).unwrap();
    }
    let sentinel = vec![0x03, 0x02, 0x23, 0x07, 0x00, 0x06, 0x01, 0x00];
    let mut k_sent = ShaderCacheKey::default();
    k_sent.digest[0] = 0xAB;
    {
        let dc = ShaderDiskCache::new();
        assert!(dc.open(hdr48_cache.to_str().unwrap()));
        assert_eq!(fs::metadata(&hdr48_cache).unwrap().len(), h_orig);
        assert!(dc.store(k_sent, ShaderStage::Compute, 1, &sentinel));
    }
    {
        let dc2 = ShaderDiskCache::new();
        assert!(dc2.open(hdr48_cache.to_str().unwrap()));
        let got = dc2.lookup(&k_sent).expect("lookup sentinel");
        assert_eq!(got.bytes, sentinel);
    }

    let short_cache = tmp.path.join("short_cache.bin");
    fs::write(&short_cache, b"KRS").unwrap();
    {
        let dc = ShaderDiskCache::new();
        assert!(dc.open(short_cache.to_str().unwrap()));
        assert!(dc.store(k_sent, ShaderStage::Compute, 1, &sentinel));
    }
    {
        let dc2 = ShaderDiskCache::new();
        assert!(dc2.open(short_cache.to_str().unwrap()));
        let got = dc2.lookup(&k_sent).expect("lookup after short recovery");
        assert_eq!(got.bytes, sentinel);
    }
}

#[test]
fn shader_bake_cli_multithreaded_sodb_krsh_and_error_exit() {
    let bake_bin = env!("CARGO_BIN_EXE_krait-shader-bake");
    let tmp = TempDirGuard::new("bake");
    let game_dir = tmp.path.join("game");
    let cache_path = tmp.path.join("cache_v1.bin");
    fs::create_dir_all(&game_dir).unwrap();

    let fma_krsh = build_fma_compute_krsh();
    let lds_krsh = build_exec_branch_and_lds_krsh();
    let vop3p_krsh = build_vop3p_krsh();

    let bundle = serialize_sodb_bundle(&[fma_krsh, lds_krsh]);
    fs::write(game_dir.join("bundle.sodb"), bundle).unwrap();
    fs::write(game_dir.join("vop3p.krsh"), vop3p_krsh).unwrap();

    let status = Command::new(bake_bin)
        .arg(&game_dir)
        .arg("--cache")
        .arg(&cache_path)
        .arg("--backend=hlsl")
        .arg("--threads=2")
        .status()
        .expect("run krait-shader-bake");
    assert!(status.success(), "krait-shader-bake failed: {status}");
    assert!(cache_path.exists());

    let dc = ShaderDiskCache::new();
    assert!(dc.open(cache_path.to_str().unwrap()));
    assert_eq!(dc.stats().entry_count, 3);

    let bad_status = Command::new(bake_bin)
        .arg(tmp.path.join("does_not_exist"))
        .arg("--cache")
        .arg(tmp.path.join("no.bin"))
        .status()
        .expect("run krait-shader-bake on missing dir");
    assert!(!bad_status.success());
}

#[test]
fn hardening_bounds_depth_cache_key_raw_isa_high_regs_branches_and_ir_fold() {
    let tdev = TestDevice::new();
    let dev = tdev.state();
    let tmp = TempDirGuard::new("harden");

    let fma_krsh = build_fma_compute_krsh();

    let mut bad_sodb = vec![0u8; 12];
    bad_sodb[0..4].copy_from_slice(b"SODB");
    bad_sodb[4..8].copy_from_slice(&1u32.to_le_bytes());
    bad_sodb[8..12].copy_from_slice(&0x7FFFFFFFu32.to_le_bytes());
    assert!(parse_sodb_bundle(&bad_sodb).is_err());

    let mut nested = fma_krsh.clone();
    for _ in 0..10 {
        nested = serialize_sodb_bundle(&[nested]);
    }
    assert!(parse_shader_container(&nested).is_err());

    let mut bad_gfx1 = vec![0u8; 8];
    bad_gfx1[0..4].copy_from_slice(b"GFX1");
    bad_gfx1[4..8].copy_from_slice(&0x7FFFFFFFu32.to_le_bytes());
    assert!(Gfx10Decoder::decode(&bad_gfx1).is_err());

    let k_base = compute_shader_cache_key(
        &[1, 2, 3, 4],
        &[5, 6],
        ShaderStage::Compute,
        1,
        0,
        Some([8, 1, 1]),
        32,
    );
    let k_wg = compute_shader_cache_key(
        &[1, 2, 3, 4],
        &[5, 6],
        ShaderStage::Compute,
        1,
        0,
        Some([16, 1, 1]),
        32,
    );
    let k_wave = compute_shader_cache_key(
        &[1, 2, 3, 4],
        &[5, 6],
        ShaderStage::Compute,
        1,
        0,
        Some([8, 1, 1]),
        64,
    );
    assert_ne!(k_base, k_wg);
    assert_ne!(k_base, k_wave);

    let mut raw_a = Gfx10Assembler::new();
    raw_a.emit(
        Gfx10Opcode::V_SIN_F32,
        Gfx10Operand::vgpr(1),
        Gfx10Operand::vgpr(0),
        Gfx10Operand::none(),
        Gfx10Operand::none(),
        0,
        0,
    );
    raw_a.emit(
        Gfx10Opcode::V_SQRT_F32,
        Gfx10Operand::vgpr(2),
        Gfx10Operand::vgpr(1),
        Gfx10Operand::none(),
        Gfx10Operand::none(),
        0,
        0,
    );
    raw_a.emit(
        Gfx10Opcode::V_NOT_B32,
        Gfx10Operand::vgpr(3),
        Gfx10Operand::vgpr(2),
        Gfx10Operand::none(),
        Gfx10Operand::none(),
        0,
        0,
    );
    raw_a.emit(
        Gfx10Opcode::V_READLANE_B32,
        Gfx10Operand::sgpr(4),
        Gfx10Operand::vgpr(3),
        Gfx10Operand::int(0),
        Gfx10Operand::none(),
        0,
        0,
    );
    raw_a.emit_op(Gfx10Opcode::S_ENDPGM);
    let raw_bytes = raw_a.encode_raw_rdna2();
    let raw_dec = Gfx10Decoder::decode_raw_rdna2(&raw_bytes).expect("decode raw RDNA2");
    assert_eq!(raw_dec.len(), 5);
    assert_eq!(raw_dec[0].opcode, Gfx10Opcode::V_SIN_F32);
    assert_eq!(raw_dec[1].opcode, Gfx10Opcode::V_SQRT_F32);
    assert_eq!(raw_dec[2].opcode, Gfx10Opcode::V_NOT_B32);
    assert_eq!(raw_dec[3].opcode, Gfx10Opcode::V_READLANE_B32);
    assert_eq!(raw_dec[3].dst.kind, OperandKind::Sgpr);
    assert_eq!(raw_dec[3].dst.value, 4);

    let mut dup_dxbc = vec![0u8; 52];
    dup_dxbc[0..4].copy_from_slice(b"DXBC");
    dup_dxbc[20..24].copy_from_slice(&1u32.to_le_bytes());
    let dup_len = dup_dxbc.len() as u32;
    dup_dxbc[24..28].copy_from_slice(&dup_len.to_le_bytes());
    dup_dxbc[28..32].copy_from_slice(&2u32.to_le_bytes());
    dup_dxbc[32..36].copy_from_slice(&40u32.to_le_bytes());
    dup_dxbc[36..40].copy_from_slice(&40u32.to_le_bytes());
    dup_dxbc[40..44].copy_from_slice(b"DXIL");
    dup_dxbc[44..48].copy_from_slice(&4u32.to_le_bytes());
    assert!(parse_shader_container(&dup_dxbc).is_err());

    let mut bad_krsh = fma_krsh;
    bad_krsh[8..12].copy_from_slice(&99u32.to_le_bytes());
    assert!(parse_shader_container(&bad_krsh).is_err());

    let mut pipe = ShaderPipeline::new();
    pipe.set_preferred_backend(ShaderBackend::Hlsl);
    assert!(pipe.open_cache(tmp.path.join("hlsl.bin").to_str().unwrap()));

    let mut pipe2 = ShaderPipeline::new();
    pipe2.set_preferred_backend(ShaderBackend::DirectSpirv);
    assert!(pipe2.open_cache(tmp.path.join("spv.bin").to_str().unwrap()));

    let unk = ParsedShaderContainer {
        lane: ContainerLane::Unknown,
        ..Default::default()
    };
    assert!(!pipe2.translate_parsed(&unk, false).ok);

    let trunc_lit = [0xFFu8, 0x03, 0x80, 0xBE];
    assert!(Gfx10Decoder::decode_raw_rdna2(&trunc_lit).is_err());
    let bad_fmt = [0x00u8, 0x00, 0x00, 0xF8];
    assert!(Gfx10Decoder::decode_raw_rdna2(&bad_fmt).is_err());

    let mut rtx = Gfx10Assembler::new();
    rtx.emit(
        Gfx10Opcode::S_MIN_I32,
        Gfx10Operand::sgpr(0),
        Gfx10Operand::int(1),
        Gfx10Operand::int(2),
        Gfx10Operand::none(),
        0,
        0,
    );
    rtx.emit(
        Gfx10Opcode::S_OR_B64,
        Gfx10Operand::sgpr(2),
        Gfx10Operand::sgpr(0),
        Gfx10Operand::sgpr(1),
        Gfx10Operand::none(),
        0,
        0,
    );
    rtx.emit(
        Gfx10Opcode::BUFFER_STORE_DWORDX4,
        Gfx10Operand::none(),
        Gfx10Operand::vgpr(0),
        Gfx10Operand::vgpr(4),
        Gfx10Operand::none(),
        0,
        0,
    );
    rtx.emit_op(Gfx10Opcode::S_ENDPGM);
    let rtx_bytes = rtx.encode_raw_rdna2();
    assert!(!rtx_bytes.is_empty());
    let rdec = Gfx10Decoder::decode_raw_rdna2(&rtx_bytes).expect("decode rtx");
    assert_eq!(rdec.len(), 4);
    assert_eq!(rdec[0].opcode, Gfx10Opcode::S_MIN_I32);
    assert_eq!(rdec[1].opcode, Gfx10Opcode::S_OR_B64);
    assert_eq!(rdec[2].opcode, Gfx10Opcode::BUFFER_STORE_DWORDX4);

    {
        let mut hr = Gfx10Assembler::new();
        hr.emit(
            Gfx10Opcode::S_MOV_B32,
            Gfx10Operand::sgpr(8),
            Gfx10Operand::int(11),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        hr.emit(
            Gfx10Opcode::S_MOV_B32,
            Gfx10Operand::sgpr(40),
            Gfx10Operand::int(77),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        hr.emit(
            Gfx10Opcode::V_MOV_B32,
            Gfx10Operand::vgpr(8),
            Gfx10Operand::int(3),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        hr.emit(
            Gfx10Opcode::V_MOV_B32,
            Gfx10Operand::vgpr(40),
            Gfx10Operand::int(5),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        hr.emit(
            Gfx10Opcode::V_ADD_NC_U32,
            Gfx10Operand::vgpr(1),
            Gfx10Operand::sgpr(8),
            Gfx10Operand::sgpr(40),
            Gfx10Operand::none(),
            0,
            0,
        );
        hr.emit(
            Gfx10Opcode::V_ADD_NC_U32,
            Gfx10Operand::vgpr(1),
            Gfx10Operand::vgpr(1),
            Gfx10Operand::vgpr(8),
            Gfx10Operand::none(),
            0,
            0,
        );
        hr.emit(
            Gfx10Opcode::V_ADD_NC_U32,
            Gfx10Operand::vgpr(1),
            Gfx10Operand::vgpr(1),
            Gfx10Operand::vgpr(40),
            Gfx10Operand::none(),
            0,
            0,
        );
        hr.emit(
            Gfx10Opcode::BUFFER_STORE_DWORD,
            Gfx10Operand::none(),
            Gfx10Operand::int(0),
            Gfx10Operand::vgpr(1),
            Gfx10Operand::none(),
            0,
            0,
        );
        hr.emit_op(Gfx10Opcode::S_ENDPGM);
        let hr_krsh =
            serialize_krsh_container(ShaderStage::Compute, 32, 0, [1, 1, 1], &[], &hr.encode());
        let hr_spv = pipe2.translate_container(&hr_krsh, true);
        let hr_hlsl = pipe.translate_container(&hr_krsh, true);
        assert!(hr_spv.ok, "high reg SPIR-V error: {}", hr_spv.error);
        assert!(hr_hlsl.ok, "high reg HLSL error: {}", hr_hlsl.error);
        let r_spv = run_compute_shader(dev, &hr_spv.spirv_words, &[0u32], 1);
        let r_hlsl = run_compute_shader(dev, &hr_hlsl.spirv_words, &[0u32], 1);
        assert_eq!(r_spv[0], 96);
        assert_eq!(r_hlsl[0], 96);
    }

    {
        let mut fb = Gfx10Assembler::new();
        fb.emit(
            Gfx10Opcode::S_MOV_B32,
            Gfx10Operand::sgpr(0),
            Gfx10Operand::int(10),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        fb.emit(
            Gfx10Opcode::S_CMP_EQ_U32,
            Gfx10Operand::none(),
            Gfx10Operand::int(1),
            Gfx10Operand::int(1),
            Gfx10Operand::none(),
            0,
            0,
        );
        let br0 = fb.instruction_count();
        fb.emit_op(Gfx10Opcode::S_CBRANCH_SCC0);
        fb.emit(
            Gfx10Opcode::S_ADD_U32,
            Gfx10Operand::sgpr(0),
            Gfx10Operand::sgpr(0),
            Gfx10Operand::int(5),
            Gfx10Operand::none(),
            0,
            0,
        );
        let merge0 = fb.instruction_count();
        fb.patch_branch(br0, merge0 as i32);
        let br1 = fb.instruction_count();
        fb.emit_op(Gfx10Opcode::S_BRANCH);
        fb.emit(
            Gfx10Opcode::S_ADD_U32,
            Gfx10Operand::sgpr(0),
            Gfx10Operand::sgpr(0),
            Gfx10Operand::int(100),
            Gfx10Operand::none(),
            0,
            0,
        );
        let merge1 = fb.instruction_count();
        fb.patch_branch(br1, merge1 as i32);
        fb.emit(
            Gfx10Opcode::BUFFER_STORE_DWORD,
            Gfx10Operand::none(),
            Gfx10Operand::int(0),
            Gfx10Operand::sgpr(0),
            Gfx10Operand::none(),
            0,
            0,
        );
        fb.emit_op(Gfx10Opcode::S_ENDPGM);
        let fb_krsh =
            serialize_krsh_container(ShaderStage::Compute, 32, 0, [1, 1, 1], &[], &fb.encode());
        let fb_spv = pipe2.translate_container(&fb_krsh, true);
        assert!(fb_spv.ok, "forward branch error: {}", fb_spv.error);
        let fb_res = run_compute_shader(dev, &fb_spv.spirv_words, &[0u32], 1);
        assert_eq!(fb_res[0], 15);
    }

    {
        let mut bad_br = Gfx10Assembler::new();
        bad_br.emit(
            Gfx10Opcode::S_BRANCH,
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            99,
            0,
        );
        bad_br.emit_op(Gfx10Opcode::S_ENDPGM);
        let bad_br_krsh = serialize_krsh_container(
            ShaderStage::Compute,
            32,
            0,
            [1, 1, 1],
            &[],
            &bad_br.encode(),
        );
        assert!(!pipe2.translate_container(&bad_br_krsh, false).ok);

        let ov_ir = IrModule {
            stage: ShaderStage::Compute,
            workgroup_size: [1, 1, 1],
            insts: vec![Default::default(); 6],
            loop_regions: vec![
                IrLoopRegion {
                    header_inst: 0,
                    latch_inst: 3,
                    merge_inst: 4,
                },
                IrLoopRegion {
                    header_inst: 2,
                    latch_inst: 5,
                    merge_inst: 6,
                },
            ],
            ..Default::default()
        };
        assert!(!DirectSpirvEmitter::emit_from_module(&ov_ir).ok);

        let mut coll = Gfx10Assembler::new();
        coll.emit(
            Gfx10Opcode::BUFFER_STORE_DWORD,
            Gfx10Operand::none(),
            Gfx10Operand::int(0),
            Gfx10Operand::int(1),
            Gfx10Operand::none(),
            0,
            0,
        );
        coll.emit(
            Gfx10Opcode::IMAGE_LOAD,
            Gfx10Operand::vgpr(4),
            Gfx10Operand::vgpr(0),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        coll.emit_op(Gfx10Opcode::S_ENDPGM);
        let coll_krsh =
            serialize_krsh_container(ShaderStage::Compute, 32, 0, [1, 1, 1], &[], &coll.encode());
        assert!(!pipe2.translate_container(&coll_krsh, false).ok);

        let mut bad_img = Gfx10Assembler::new();
        bad_img.emit(
            Gfx10Opcode::IMAGE_LOAD,
            Gfx10Operand::vgpr(4),
            Gfx10Operand::int(0),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
        bad_img.emit_op(Gfx10Opcode::S_ENDPGM);
        let bad_img_krsh = serialize_krsh_container(
            ShaderStage::Compute,
            32,
            0,
            [1, 1, 1],
            &[],
            &bad_img.encode(),
        );
        assert!(!pipe2.translate_container(&bad_img_krsh, false).ok);
    }

    {
        let mut fold = Gfx10Assembler::new();
        fold.emit(
            Gfx10Opcode::S_ADD_U32,
            Gfx10Operand::sgpr(0),
            Gfx10Operand::int(2),
            Gfx10Operand::int(3),
            Gfx10Operand::none(),
            0,
            0,
        );
        fold.emit(
            Gfx10Opcode::V_ADD_NC_U32,
            Gfx10Operand::vgpr(1),
            Gfx10Operand::int(4),
            Gfx10Operand::int(5),
            Gfx10Operand::none(),
            0,
            0,
        );
        fold.emit_op(Gfx10Opcode::S_ENDPGM);
        let fenc = fold.encode();
        let fdec = Gfx10Decoder::decode(&fenc).expect("decode fold");
        let pc = ParsedShaderContainer {
            stage: ShaderStage::Compute,
            wave_size: 32,
            workgroup_size: [1, 1, 1],
            ..Default::default()
        };
        let fir = SsaIrBuilder::build(&pc, &fdec).expect("build fold IR");
        assert_eq!(fir.insts.len(), 3);
        assert_eq!(fir.insts[0].opcode, Gfx10Opcode::S_MOV_B32);
        assert_eq!(fir.insts[0].format, Gfx10Format::Sop1);
        assert_eq!(fir.insts[1].opcode, Gfx10Opcode::V_MOV_B32);
        assert_eq!(fir.insts[1].format, Gfx10Format::Vop1);
    }
}

#[test]
fn raw_rdna2_extended_formats_and_ir_driven_spirv_lowering() {
    let mut asm = Gfx10Assembler::new();
    let none = Gfx10Operand::none();
    asm.emit(
        Gfx10Opcode::S_CMP_EQ_I32,
        none,
        Gfx10Operand::sgpr(0),
        Gfx10Operand::sgpr(1),
        none,
        0,
        0,
    );
    asm.emit(
        Gfx10Opcode::S_MOVK_I32,
        Gfx10Operand::sgpr(2),
        none,
        none,
        none,
        42,
        0,
    );
    asm.emit(
        Gfx10Opcode::V_CMP_LT_F32,
        none,
        Gfx10Operand::vgpr(0),
        Gfx10Operand::vgpr(1),
        none,
        0,
        0,
    );
    asm.emit(
        Gfx10Opcode::V_PK_ADD_F16,
        Gfx10Operand::vgpr(2),
        Gfx10Operand::vgpr(0),
        Gfx10Operand::vgpr(1),
        Gfx10Operand::vgpr(3),
        0,
        0,
    );
    asm.emit(
        Gfx10Opcode::S_LOAD_DWORD,
        Gfx10Operand::sgpr(4),
        Gfx10Operand::sgpr(2),
        none,
        none,
        16,
        0,
    );
    asm.emit(
        Gfx10Opcode::IMAGE_SAMPLE,
        Gfx10Operand::vgpr(4),
        Gfx10Operand::vgpr(0),
        none,
        none,
        0,
        0,
    );
    asm.emit(
        Gfx10Opcode::DS_WRITE_B32,
        Gfx10Operand::vgpr(0),
        Gfx10Operand::vgpr(1),
        Gfx10Operand::vgpr(2),
        none,
        8,
        0,
    );
    asm.emit4(
        Gfx10Opcode::EXP_MRT0,
        none,
        Gfx10Operand::vgpr(0),
        Gfx10Operand::vgpr(1),
        Gfx10Operand::vgpr(2),
        Gfx10Operand::vgpr(3),
        0,
        0,
    );
    asm.emit_op(Gfx10Opcode::S_ENDPGM);

    let raw = asm.encode_raw_rdna2();
    assert!(!raw.is_empty());
    let dec = Gfx10Decoder::decode_raw_rdna2(&raw).expect("decode extended raw RDNA2");
    assert_eq!(dec.len(), 9);
    assert_eq!(dec[0].format, Gfx10Format::Sopc);
    assert_eq!(dec[1].format, Gfx10Format::Sopk);
    assert_eq!(dec[1].imm, 42);
    assert_eq!(dec[2].format, Gfx10Format::Vopc);
    assert_eq!(dec[3].format, Gfx10Format::Vop3p);
    assert_eq!(dec[4].format, Gfx10Format::Smem);
    assert_eq!(dec[4].imm, 16);
    assert_eq!(dec[5].format, Gfx10Format::Mimg);
    assert_eq!(dec[6].format, Gfx10Format::Ds);
    assert_eq!(dec[6].imm, 8);
    assert_eq!(dec[7].format, Gfx10Format::Exp);
    assert_eq!(dec[8].opcode, Gfx10Opcode::S_ENDPGM);

    // FLAT load (0x37) and MTBUF store (0x3A) raw decoding
    let flat_mtbuf: [u32; 4] = [
        0x37u32 << 26,
        0x0000_0201,
        (0x3Au32 << 26) | (4u32 << 15),
        0x0000_0302,
    ];
    let mut fm_bytes = Vec::with_capacity(16);
    for w in flat_mtbuf {
        fm_bytes.extend_from_slice(&w.to_le_bytes());
    }
    let fm_dec = Gfx10Decoder::decode_raw_rdna2(&fm_bytes).expect("decode FLAT/MTBUF");
    assert_eq!(fm_dec[0].opcode, Gfx10Opcode::BUFFER_LOAD_DWORD);
    assert_eq!(fm_dec[1].opcode, Gfx10Opcode::BUFFER_STORE_DWORD);

    // IR-driven Mesh, VRS Tier 2, Sampler Feedback, and Ray Query emission
    for (stage, uses_vrs, uses_sf, uses_rq) in [
        (ShaderStage::Mesh, false, false, false),
        (ShaderStage::Vertex, true, false, false),
        (ShaderStage::Compute, false, true, false),
        (ShaderStage::Compute, false, false, true),
    ] {
        let pc = ParsedShaderContainer {
            stage,
            wave_size: 32,
            workgroup_size: [1, 1, 1],
            ..Default::default()
        };
        let mut ir = SsaIrBuilder::build(&pc, &[]).expect("build IR");
        ir.stage = stage;
        ir.uses_vrs = uses_vrs;
        ir.uses_sampler_feedback = uses_sf;
        ir.uses_ray_query = uses_rq;
        let res = DirectSpirvEmitter::emit_from_module(&ir);
        assert!(res.ok, "failed for {stage:?}: {}", res.error);
        assert!(res.spirv_words.len() > 8);
        assert!(HlslLifterCompiler::validate_spirv(&res.spirv_words).is_ok());
    }
}
