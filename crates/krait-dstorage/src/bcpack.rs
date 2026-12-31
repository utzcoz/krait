// SPDX-License-Identifier: GPL-3.0-only
use std::sync::{Arc, Mutex};

use ash::vk;
use krait_d3d12::DeviceState;
use krait_xg::{
    KRAIT_XG_FMT_BC1_UNORM, KRAIT_XG_FMT_BC3_UNORM, KRAIT_XG_FMT_BC4_UNORM, KRAIT_XG_FMT_BC5_UNORM,
    KRAIT_XG_FMT_BC6H_UF16, KRAIT_XG_FMT_BC7_UNORM,
};

const BCPACK_DECODE_SPV_BYTES: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/bcpack_decode.spv"));

const RANS_SCALE_BITS: u32 = 12;
const RANS_SCALE: usize = 1usize << RANS_SCALE_BITS; // 4096
const RANS_L: u32 = 1u32 << 23;
const MAX_STREAMS: u32 = 64;
const MAX_RAW_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default)]
pub struct BcpackHeader {
    pub magic: [u8; 4],
    pub version: u32,
    pub xg_format: u32,
    pub width: u32,
    pub height: u32,
    pub block_bytes: u32,
    pub raw_size: u32,
    pub stream_count: u32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BcpackStreamEntry {
    pub out_offset: u32,
    pub out_len: u32,
    pub data_offset: u32,
    pub data_len: u32,
    pub initial_state: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct BcpackPushConstants {
    stream_count: u32,
    out_byte_size: u32,
    block_bytes: u32,
    pad0: u32,
}

const _: () = assert!(core::mem::size_of::<BcpackPushConstants>() == 16);

fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn read_u16_le(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

fn spv_words(bytes: &[u8]) -> Vec<u32> {
    let (chunks, _) = bytes.as_chunks::<4>();
    chunks.iter().map(|&c| u32::from_le_bytes(c)).collect()
}

fn bc_format_block_bytes(xg_fmt: u32) -> Option<u32> {
    match xg_fmt {
        KRAIT_XG_FMT_BC1_UNORM | KRAIT_XG_FMT_BC4_UNORM => Some(8),
        KRAIT_XG_FMT_BC3_UNORM
        | KRAIT_XG_FMT_BC5_UNORM
        | KRAIT_XG_FMT_BC6H_UF16
        | KRAIT_XG_FMT_BC7_UNORM => Some(16),
        _ => None,
    }
}

fn build_normalized_freqs(data: &[u8]) -> ([u16; 256], [u16; 256]) {
    let mut counts = [0u64; 256];
    for &b in data {
        counts[b as usize] += 1;
    }
    let mut freqs = [0u16; 256];
    let mut cum = [0u16; 256];
    let size = data.len() as u64;
    let mut total = 0u32;
    let mut max_sym = 0usize;
    let mut max_count = 0u64;
    for s in 0..256 {
        if counts[s] == 0 {
            continue;
        }
        let mut f = ((counts[s] * (RANS_SCALE as u64)) / size) as u32;
        if f == 0 {
            f = 1;
        }
        freqs[s] = f as u16;
        total += f;
        if counts[s] > max_count {
            max_count = counts[s];
            max_sym = s;
        }
    }
    while total > RANS_SCALE as u32 {
        let mut reduced = false;
        for f in &mut freqs {
            if total <= RANS_SCALE as u32 {
                break;
            }
            if *f > 1 {
                *f -= 1;
                total -= 1;
                reduced = true;
            }
        }
        if !reduced {
            break;
        }
    }
    if total < RANS_SCALE as u32 {
        freqs[max_sym] = freqs[max_sym].wrapping_add((RANS_SCALE as u32 - total) as u16);
    }
    let mut running = 0u16;
    for s in 0..256 {
        cum[s] = running;
        running = running.wrapping_add(freqs[s]);
    }
    (freqs, cum)
}

pub fn bcpack_encode(
    xg_format: u32,
    width: u32,
    height: u32,
    raw_bc_blocks: &[u8],
) -> Result<Vec<u8>, String> {
    let Some(block_bytes) = bc_format_block_bytes(xg_format) else {
        return Err("unsupported BCPack format".to_owned());
    };
    if raw_bc_blocks.is_empty()
        || (raw_bc_blocks.len() % 4) != 0
        || raw_bc_blocks.len() > u32::MAX as usize
    {
        return Err("invalid BCPack input buffer size".to_owned());
    }

    let (freqs, cum) = build_normalized_freqs(raw_bc_blocks);
    let mut slot_to_sym = [0u8; RANS_SCALE];
    for s in 0..256 {
        let start = cum[s] as usize;
        let len = freqs[s] as usize;
        for slot in &mut slot_to_sym[start..start + len] {
            *slot = s as u8;
        }
    }

    let total_words = (raw_bc_blocks.len() / 4) as u32;
    let stream_count = MAX_STREAMS.min(total_words.max(1));
    let words_per_stream = total_words.div_ceil(stream_count);

    let mut entries = Vec::with_capacity(stream_count as usize);
    let mut stream_bytes = Vec::with_capacity(stream_count as usize);

    for sid in 0..stream_count {
        let start_word = total_words.min(sid * words_per_stream);
        let end_word = total_words.min(start_word + words_per_stream);
        let out_off = start_word * 4;
        let out_len = end_word.saturating_sub(start_word) * 4;

        let mut state = RANS_L;
        let mut rev = Vec::new();
        for i in (1..=out_len).rev() {
            let sym = raw_bc_blocks[(out_off + i - 1) as usize];
            let f = freqs[sym as usize] as u32;
            let c = cum[sym as usize] as u32;
            let max_state = ((RANS_L >> RANS_SCALE_BITS) << 8) * f;
            while state >= max_state {
                rev.push((state & 0xFF) as u8);
                state >>= 8;
            }
            state = ((state / f) << RANS_SCALE_BITS) + (state % f) + c;
        }
        rev.reverse();
        entries.push(BcpackStreamEntry {
            out_offset: out_off,
            out_len,
            data_offset: 0,
            data_len: rev.len() as u32,
            initial_state: state,
        });
        stream_bytes.push(rev);
    }

    let tables_offset = 32u32 + stream_count * 20;
    let data_base = tables_offset + 512 + 512 + (RANS_SCALE as u32);
    let mut cursor = data_base;
    for e in &mut entries {
        e.data_offset = cursor;
        cursor = cursor.wrapping_add(e.data_len);
    }

    let mut out = Vec::with_capacity(((cursor + 3) & !3) as usize);
    out.extend_from_slice(b"BCPK");
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&xg_format.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&block_bytes.to_le_bytes());
    out.extend_from_slice(&(raw_bc_blocks.len() as u32).to_le_bytes());
    out.extend_from_slice(&stream_count.to_le_bytes());

    for e in &entries {
        out.extend_from_slice(&e.out_offset.to_le_bytes());
        out.extend_from_slice(&e.out_len.to_le_bytes());
        out.extend_from_slice(&e.data_offset.to_le_bytes());
        out.extend_from_slice(&e.data_len.to_le_bytes());
        out.extend_from_slice(&e.initial_state.to_le_bytes());
    }
    for f in &freqs {
        out.extend_from_slice(&f.to_le_bytes());
    }
    for c in &cum {
        out.extend_from_slice(&c.to_le_bytes());
    }
    out.extend_from_slice(&slot_to_sym);
    for sb in &stream_bytes {
        out.extend_from_slice(sb);
    }
    while (out.len() & 3) != 0 {
        out.push(0);
    }
    Ok(out)
}

pub fn bcpack_parse_header(packet: &[u8]) -> Option<BcpackHeader> {
    if packet.len() < 32 || &packet[0..4] != b"BCPK" {
        return None;
    }
    let hdr = BcpackHeader {
        magic: [packet[0], packet[1], packet[2], packet[3]],
        version: read_u32_le(packet, 4),
        xg_format: read_u32_le(packet, 8),
        width: read_u32_le(packet, 12),
        height: read_u32_le(packet, 16),
        block_bytes: read_u32_le(packet, 20),
        raw_size: read_u32_le(packet, 24),
        stream_count: read_u32_le(packet, 28),
    };
    if hdr.version == 1 && hdr.stream_count > 0 && hdr.raw_size > 0 {
        Some(hdr)
    } else {
        None
    }
}

pub fn bcpack_validate_packet(packet: &[u8]) -> Result<BcpackHeader, String> {
    let Some(hdr) = bcpack_parse_header(packet).filter(|h| h.stream_count <= MAX_STREAMS) else {
        return Err("invalid BCPack header".to_owned());
    };
    let Some(expected_block_bytes) = bc_format_block_bytes(hdr.xg_format) else {
        return Err("unsupported BCPack format or block size".to_owned());
    };
    if hdr.block_bytes != expected_block_bytes {
        return Err("unsupported BCPack format or block size".to_owned());
    }
    if hdr.width == 0 || hdr.height == 0 || (hdr.raw_size as u64) > MAX_RAW_BYTES {
        return Err("invalid BCPack dimensions or raw size".to_owned());
    }

    let w_blk = (hdr.width as u64).div_ceil(4);
    let h_blk = (hdr.height as u64).div_ceil(4);
    let max_w = w_blk.div_ceil(128) * 128;
    let max_h = h_blk.div_ceil(128) * 128;
    let max_surface_bytes = max_w
        .checked_mul(max_h)
        .and_then(|v| v.checked_mul(expected_block_bytes as u64))
        .ok_or_else(|| "BCPack surface size overflow".to_owned())?
        .max(65_536);
    if (hdr.raw_size as u64) > max_surface_bytes {
        return Err("BCPack raw size exceeds texture bounds".to_owned());
    }

    let tables_base = 32 + (hdr.stream_count as usize) * 20;
    let min_size = tables_base + 512 + 512 + RANS_SCALE;
    if packet.len() < min_size {
        return Err("truncated BCPack tables".to_owned());
    }

    let mut freqs = [0u16; 256];
    let mut cum = [0u16; 256];
    for s in 0..256 {
        freqs[s] = read_u16_le(packet, tables_base + s * 2);
        cum[s] = read_u16_le(packet, tables_base + 512 + s * 2);
    }
    let slot_to_sym = &packet[tables_base + 1024..tables_base + 1024 + RANS_SCALE];

    let mut running = 0u32;
    for s in 0..256 {
        if cum[s] as u32 != running {
            return Err("invalid BCPack cumulative frequency table".to_owned());
        }
        running += freqs[s] as u32;
    }
    if running != RANS_SCALE as u32 {
        return Err("invalid BCPack frequency table sum".to_owned());
    }
    for (slot, &sym) in slot_to_sym.iter().enumerate() {
        let f = freqs[sym as usize] as u32;
        let c = cum[sym as usize] as u32;
        let slot_u = slot as u32;
        if f == 0 || slot_u < c || slot_u >= c + f {
            return Err("invalid BCPack slot lookup table".to_owned());
        }
    }

    for sid in 0..(hdr.stream_count as usize) {
        let e = 32 + sid * 20;
        let out_off = read_u32_le(packet, e);
        let out_len = read_u32_le(packet, e + 4);
        let data_off = read_u32_le(packet, e + 8);
        let data_len = read_u32_le(packet, e + 12);
        if (out_off & 3) != 0
            || (out_off as u64) + (out_len as u64) > (hdr.raw_size as u64)
            || (data_off as u64) + (data_len as u64) > (packet.len() as u64)
        {
            return Err("BCPack stream out of bounds".to_owned());
        }
    }
    Ok(hdr)
}

pub fn bcpack_decode_cpu(packet: &[u8]) -> Result<Vec<u8>, String> {
    let hdr = bcpack_validate_packet(packet)?;
    let tables_base = 32 + (hdr.stream_count as usize) * 20;
    let mut freqs = [0u16; 256];
    let mut cum = [0u16; 256];
    for s in 0..256 {
        freqs[s] = read_u16_le(packet, tables_base + s * 2);
        cum[s] = read_u16_le(packet, tables_base + 512 + s * 2);
    }
    let slot_to_sym = &packet[tables_base + 1024..tables_base + 1024 + RANS_SCALE];

    let mut out = vec![0u8; hdr.raw_size as usize];
    for sid in 0..(hdr.stream_count as usize) {
        let e = 32 + sid * 20;
        let out_off = read_u32_le(packet, e) as usize;
        let out_len = read_u32_le(packet, e + 4) as usize;
        let data_off = read_u32_le(packet, e + 8) as usize;
        let data_len = read_u32_le(packet, e + 12) as usize;
        let mut state = read_u32_le(packet, e + 16);

        let mut ptr = data_off;
        let data_end = data_off + data_len;
        for i in 0..out_len {
            let slot = state & ((RANS_SCALE as u32) - 1);
            let sym = slot_to_sym[slot as usize];
            let f = freqs[sym as usize] as u32;
            let c = cum[sym as usize] as u32;
            state = f * (state >> RANS_SCALE_BITS) + slot - c;
            while state < RANS_L && ptr < data_end {
                state = (state << 8) | (packet[ptr] as u32);
                ptr += 1;
            }
            out[out_off + i] = sym;
        }
    }
    Ok(out)
}

struct GpuDecoderState {
    dev_state: Option<Arc<DeviceState>>,
    dsl: vk::DescriptorSetLayout,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pools: Vec<vk::DescriptorPool>,
    active_pool_idx: usize,
}

pub struct BcpackGpuDecoder {
    inner: Mutex<GpuDecoderState>,
}

impl Default for BcpackGpuDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl BcpackGpuDecoder {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(GpuDecoderState {
                dev_state: None,
                dsl: vk::DescriptorSetLayout::null(),
                pipeline_layout: vk::PipelineLayout::null(),
                pipeline: vk::Pipeline::null(),
                pools: Vec::new(),
                active_pool_idx: 0,
            }),
        }
    }

    pub fn is_ready(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pipeline
            != vk::Pipeline::null()
    }

    pub fn is_for_device(&self, state: &Arc<DeviceState>) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.pipeline != vk::Pipeline::null()
            && g.dev_state
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, state))
    }

    fn shutdown_locked(st: &mut GpuDecoderState) {
        if let Some(dev_state) = st.dev_state.take() {
            let dev = &dev_state.device;
            unsafe {
                for p in st.pools.drain(..) {
                    if p != vk::DescriptorPool::null() {
                        dev.destroy_descriptor_pool(p, None);
                    }
                }
                if st.pipeline != vk::Pipeline::null() {
                    dev.destroy_pipeline(st.pipeline, None);
                }
                if st.pipeline_layout != vk::PipelineLayout::null() {
                    dev.destroy_pipeline_layout(st.pipeline_layout, None);
                }
                if st.dsl != vk::DescriptorSetLayout::null() {
                    dev.destroy_descriptor_set_layout(st.dsl, None);
                }
            }
        } else {
            st.pools.clear();
        }
        st.pipeline = vk::Pipeline::null();
        st.pipeline_layout = vk::PipelineLayout::null();
        st.dsl = vk::DescriptorSetLayout::null();
    }

    pub fn shutdown(&self) {
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::shutdown_locked(&mut st);
    }

    pub fn initialize(&self, state: Arc<DeviceState>) -> bool {
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::shutdown_locked(&mut st);

        let dev = &state.device;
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
        let Ok(dsl) = (unsafe { dev.create_descriptor_set_layout(&dsl_ci, None) }) else {
            return false;
        };
        st.dev_state = Some(Arc::clone(&state));
        st.dsl = dsl;

        let pcr = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
            .offset(0)
            .size(core::mem::size_of::<BcpackPushConstants>() as u32)];
        let dsls = [dsl];
        let pl_ci = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&dsls)
            .push_constant_ranges(&pcr);
        let Ok(pipeline_layout) = (unsafe { dev.create_pipeline_layout(&pl_ci, None) }) else {
            Self::shutdown_locked(&mut st);
            return false;
        };
        st.pipeline_layout = pipeline_layout;

        let words = spv_words(BCPACK_DECODE_SPV_BYTES);
        let sm_ci = vk::ShaderModuleCreateInfo::default().code(&words);
        let Ok(module) = (unsafe { dev.create_shader_module(&sm_ci, None) }) else {
            Self::shutdown_locked(&mut st);
            return false;
        };

        let entry = b"main\0";
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module)
            .name(std::ffi::CStr::from_bytes_with_nul(entry).expect("valid cstr"));
        let cp_ci = [vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(pipeline_layout)];
        let pipe_res =
            unsafe { dev.create_compute_pipelines(vk::PipelineCache::null(), &cp_ci, None) };
        unsafe {
            dev.destroy_shader_module(module, None);
        }
        let Ok(mut pipes) = pipe_res else {
            Self::shutdown_locked(&mut st);
            return false;
        };
        st.pipeline = pipes.pop().unwrap_or(vk::Pipeline::null());
        if st.pipeline == vk::Pipeline::null() {
            Self::shutdown_locked(&mut st);
            return false;
        }

        const SETS_PER_POOL: u32 = 64;
        let ps = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(SETS_PER_POOL * 2)];
        let dp_ci = vk::DescriptorPoolCreateInfo::default()
            .max_sets(SETS_PER_POOL)
            .pool_sizes(&ps);
        let Ok(pool) = (unsafe { dev.create_descriptor_pool(&dp_ci, None) }) else {
            Self::shutdown_locked(&mut st);
            return false;
        };
        st.pools.push(pool);
        st.active_pool_idx = 0;
        true
    }

    pub fn reset_pools(&self) {
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(dev_state) = st.dev_state.as_ref() else {
            return;
        };
        let dev = &dev_state.device;
        for &pool in &st.pools {
            if pool != vk::DescriptorPool::null() {
                let _ = unsafe {
                    dev.reset_descriptor_pool(pool, vk::DescriptorPoolResetFlags::empty())
                };
            }
        }
        st.active_pool_idx = 0;
    }

    fn allocate_set_locked(st: &mut GpuDecoderState) -> Option<vk::DescriptorSet> {
        let dev_state = st.dev_state.as_ref()?;
        let dev = &dev_state.device;
        if st.dsl == vk::DescriptorSetLayout::null() {
            return None;
        }
        let dsls = [st.dsl];
        while st.active_pool_idx < st.pools.len() {
            let pool = st.pools[st.active_pool_idx];
            let ai = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&dsls);
            match unsafe { dev.allocate_descriptor_sets(&ai) } {
                Ok(mut sets) => return sets.pop(),
                Err(vk::Result::ERROR_OUT_OF_POOL_MEMORY | vk::Result::ERROR_FRAGMENTED_POOL) => {
                    st.active_pool_idx += 1;
                }
                Err(_) => return None,
            }
        }
        const SETS_PER_POOL: u32 = 64;
        let ps = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(SETS_PER_POOL * 2)];
        let dp_ci = vk::DescriptorPoolCreateInfo::default()
            .max_sets(SETS_PER_POOL)
            .pool_sizes(&ps);
        let pool = unsafe { dev.create_descriptor_pool(&dp_ci, None) }.ok()?;
        st.active_pool_idx = st.pools.len();
        st.pools.push(pool);
        let ai = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&dsls);
        unsafe { dev.allocate_descriptor_sets(&ai) }
            .ok()
            .and_then(|mut s| s.pop())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_decode(
        &self,
        cmd: vk::CommandBuffer,
        src_packet_buf: vk::Buffer,
        src_offset: u64,
        src_size: u64,
        dst_raw_buf: vk::Buffer,
        dst_offset: u64,
        dst_size: u64,
        header: &BcpackHeader,
    ) -> bool {
        if cmd == vk::CommandBuffer::null()
            || src_packet_buf == vk::Buffer::null()
            || dst_raw_buf == vk::Buffer::null()
            || header.stream_count == 0
            || header.stream_count > MAX_STREAMS
            || header.raw_size == 0
        {
            return false;
        }
        let min_src = 32u64 + (header.stream_count as u64) * 20 + 512 + 512 + (RANS_SCALE as u64);
        if src_size < min_src || dst_size < (header.raw_size as u64) {
            return false;
        }

        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if st.pipeline == vk::Pipeline::null() {
            return false;
        }
        let Some(set) = Self::allocate_set_locked(&mut st) else {
            return false;
        };
        let Some(dev_state) = st.dev_state.as_ref() else {
            return false;
        };
        let dev = &dev_state.device;

        let s_info = [vk::DescriptorBufferInfo::default()
            .buffer(src_packet_buf)
            .offset(src_offset)
            .range(src_size)];
        let d_info = [vk::DescriptorBufferInfo::default()
            .buffer(dst_raw_buf)
            .offset(dst_offset)
            .range(dst_size)];
        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&s_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&d_info),
        ];

        let pc = BcpackPushConstants {
            stream_count: header.stream_count,
            out_byte_size: header.raw_size,
            block_bytes: header.block_bytes,
            pad0: 0,
        };
        let pc_bytes = unsafe {
            core::slice::from_raw_parts(
                (&pc as *const BcpackPushConstants).cast::<u8>(),
                core::mem::size_of::<BcpackPushConstants>(),
            )
        };

        unsafe {
            dev.update_descriptor_sets(&writes, &[]);
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, st.pipeline);
            dev.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::COMPUTE,
                st.pipeline_layout,
                0,
                &[set],
                &[],
            );
            dev.cmd_push_constants(
                cmd,
                st.pipeline_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                pc_bytes,
            );
            dev.cmd_dispatch(cmd, header.stream_count.div_ceil(64), 1, 1);
        }
        true
    }
}

impl Drop for BcpackGpuDecoder {
    fn drop(&mut self) {
        self.shutdown();
    }
}
