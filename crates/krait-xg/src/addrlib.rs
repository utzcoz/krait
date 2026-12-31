// SPDX-License-Identifier: GPL-3.0-only

use krait_abi::{KRAIT_CONSOLE_DEVICE_SERIES_S, KRAIT_CONSOLE_DEVICE_SERIES_X};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

type SwizzleLutKey = (u32, u32, u32, u32, u32);
type SwizzleLutCache = Mutex<HashMap<SwizzleLutKey, Arc<Gfx10SwizzleLut>>>;

fn cached_swizzle_lut(tp: &Gfx10TileParams) -> Arc<Gfx10SwizzleLut> {
    static CACHE: OnceLock<SwizzleLutCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (
        tp.tile_width_elements,
        tp.tile_height_elements,
        tp.w_bits,
        tp.h_bits,
        tp.variant,
    );
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(lut) = map.get(&key) {
        return Arc::clone(lut);
    }
    let lut = Arc::new(AddrLibGfx10::build_swizzle_lut(tp));
    map.insert(key, Arc::clone(&lut));
    lut
}

#[inline]
fn copy_elem(dst: &mut [u8], dst_off: usize, src: &[u8], src_off: usize, bpe: usize) {
    match bpe {
        4 => {
            dst[dst_off..dst_off + 4].copy_from_slice(&src[src_off..src_off + 4]);
        }
        8 => {
            dst[dst_off..dst_off + 8].copy_from_slice(&src[src_off..src_off + 8]);
        }
        16 => {
            dst[dst_off..dst_off + 16].copy_from_slice(&src[src_off..src_off + 16]);
        }
        _ => {
            dst[dst_off..dst_off + bpe].copy_from_slice(&src[src_off..src_off + bpe]);
        }
    }
}

pub const KRAIT_XG_SWIZZLE_LINEAR: u32 = 0;
pub const KRAIT_XG_SWIZZLE_4KB_S: u32 = 5;
pub const KRAIT_XG_SWIZZLE_4KB_D: u32 = 6;
pub const KRAIT_XG_SWIZZLE_64KB_S: u32 = 9;
pub const KRAIT_XG_SWIZZLE_64KB_D: u32 = 10;
pub const KRAIT_XG_SWIZZLE_64KB_S_T: u32 = 17;
pub const KRAIT_XG_SWIZZLE_64KB_D_T: u32 = 18;
pub const KRAIT_XG_SWIZZLE_4KB_S_X: u32 = 21;
pub const KRAIT_XG_SWIZZLE_64KB_S_X: u32 = 25;
pub const KRAIT_XG_SWIZZLE_64KB_D_X: u32 = 26;
pub const KRAIT_XG_SWIZZLE_64KB_R_X: u32 = 27;

pub const KRAIT_XG_FMT_R8_UNORM: u32 = 1;
pub const KRAIT_XG_FMT_R8G8_UNORM: u32 = 2;
pub const KRAIT_XG_FMT_R8G8B8A8_UNORM: u32 = 3;
pub const KRAIT_XG_FMT_B8G8R8A8_UNORM: u32 = 4;
pub const KRAIT_XG_FMT_R16G16B16A16_FLOAT: u32 = 5;
pub const KRAIT_XG_FMT_R32G32B32A32_FLOAT: u32 = 6;
pub const KRAIT_XG_FMT_R32_UINT: u32 = 7;
pub const KRAIT_XG_FMT_BC1_UNORM: u32 = 8;
pub const KRAIT_XG_FMT_BC3_UNORM: u32 = 9;
pub const KRAIT_XG_FMT_BC4_UNORM: u32 = 10;
pub const KRAIT_XG_FMT_BC5_UNORM: u32 = 11;
pub const KRAIT_XG_FMT_BC6H_UF16: u32 = 12;
pub const KRAIT_XG_FMT_BC7_UNORM: u32 = 13;
pub const KRAIT_XG_FMT_BC2_UNORM: u32 = 14;
pub const KRAIT_XG_FMT_D32_FLOAT: u32 = 15;
pub const KRAIT_XG_FMT_D24_UNORM_S8_UINT: u32 = 16;
pub const KRAIT_XG_FMT_R10G10B10A2_UNORM: u32 = 17;
pub const KRAIT_XG_FMT_R11G11B10_FLOAT: u32 = 18;

pub const KRAIT_XG_BIND_SHADER_RESOURCE: u32 = 1 << 0;
pub const KRAIT_XG_BIND_RENDER_TARGET: u32 = 1 << 1;
pub const KRAIT_XG_BIND_DEPTH_STENCIL: u32 = 1 << 2;
pub const KRAIT_XG_BIND_UNORDERED_ACCESS: u32 = 1 << 3;
pub const KRAIT_XG_BIND_DISPLAY: u32 = 1 << 4;

pub const KRAIT_XG_MAX_MIP_LEVELS: usize = 16;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitXgFormatInfo {
    pub format: u32,
    pub bytes_per_element: u32,
    pub block_width: u32,
    pub block_height: u32,
    pub is_block_compressed: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitXgTexture2DDesc {
    pub width: u32,
    pub height: u32,
    pub array_size: u32,
    pub mip_levels: u32,
    pub format: u32,
    pub swizzle_mode: u32,
    pub bind_flags: u32,
    pub sample_count: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitXgTexture3DDesc {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mip_levels: u32,
    pub format: u32,
    pub swizzle_mode: u32,
    pub bind_flags: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitXgMipLayout {
    pub offset_bytes: u64,
    pub slice_pitch_bytes: u64,
    pub width_pixels: u32,
    pub height_pixels: u32,
    pub width_elements: u32,
    pub height_elements: u32,
    pub padded_width_elements: u32,
    pub padded_height_elements: u32,
    pub row_pitch_bytes: u32,
    pub tile_width_elements: u32,
    pub tile_height_elements: u32,
    pub tile_bytes: u32,
    pub pipe_xor_bits: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitXgTextureLayout {
    pub total_size_bytes: u64,
    pub alignment_bytes: u64,
    pub swizzle_mode: u32,
    pub device_type: u32,
    pub mip_levels: u32,
    pub array_size: u32,
    pub mips: [KraitXgMipLayout; KRAIT_XG_MAX_MIP_LEVELS],
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Gfx10TileParams {
    pub swizzle_mode: u32,
    pub bytes_per_element: u32,
    pub tile_bytes: u32,
    pub tile_width_elements: u32,
    pub tile_height_elements: u32,
    pub w_bits: u32,
    pub h_bits: u32,
    pub elem_bits: u32,
    pub pipe_bits: u32,
    pub pipe_shift: u32,
    pub pipe_mask: u32,
    pub variant: u32, // 0 = standard (S), 1 = display (D), 2 = rotated (R)
}

#[derive(Debug, Clone, Default)]
pub struct Gfx10SwizzleLut {
    pub ox: Vec<u32>,
    pub oy: Vec<u32>,
}

fn log2_floor(mut v: u32) -> u32 {
    let mut r = 0;
    while v > 1 {
        v >>= 1;
        r += 1;
    }
    r
}

fn align_up_u32(v: u32, a: u32) -> Option<u32> {
    if a == 0 {
        Some(v)
    } else {
        v.checked_add(a - 1).map(|x| x & !(a - 1))
    }
}

fn align_up_u64(v: u64, a: u64) -> Option<u64> {
    if a == 0 {
        Some(v)
    } else {
        v.checked_add(a - 1).map(|x| x & !(a - 1))
    }
}

fn is_valid_swizzle_mode(mode: u32) -> bool {
    matches!(
        mode,
        KRAIT_XG_SWIZZLE_LINEAR
            | KRAIT_XG_SWIZZLE_4KB_S
            | KRAIT_XG_SWIZZLE_4KB_D
            | KRAIT_XG_SWIZZLE_64KB_S
            | KRAIT_XG_SWIZZLE_64KB_D
            | KRAIT_XG_SWIZZLE_64KB_S_T
            | KRAIT_XG_SWIZZLE_64KB_D_T
            | KRAIT_XG_SWIZZLE_4KB_S_X
            | KRAIT_XG_SWIZZLE_64KB_S_X
            | KRAIT_XG_SWIZZLE_64KB_D_X
            | KRAIT_XG_SWIZZLE_64KB_R_X
    )
}

fn has_pipe_xor_mode(swizzle_mode: u32) -> bool {
    matches!(
        swizzle_mode,
        KRAIT_XG_SWIZZLE_64KB_S_T
            | KRAIT_XG_SWIZZLE_64KB_D_T
            | KRAIT_XG_SWIZZLE_4KB_S_X
            | KRAIT_XG_SWIZZLE_64KB_S_X
            | KRAIT_XG_SWIZZLE_64KB_D_X
            | KRAIT_XG_SWIZZLE_64KB_R_X
    )
}

fn compute_micro_index(lx: u32, ly: u32, w_bits: u32, h_bits: u32, variant: u32) -> u32 {
    let mut idx = 0u32;
    let mut out_bit = 0u32;
    let mut x_bit = 0u32;
    let mut y_bit = 0u32;

    if variant == 1 {
        while x_bit < w_bits || y_bit < h_bits {
            if x_bit < w_bits {
                idx |= ((lx >> x_bit) & 1) << out_bit;
                out_bit += 1;
                x_bit += 1;
            }
            if y_bit < h_bits {
                idx |= ((ly >> y_bit) & 1) << out_bit;
                out_bit += 1;
                y_bit += 1;
            }
        }
    } else if variant == 2 {
        while x_bit < w_bits || y_bit < h_bits {
            if y_bit < h_bits {
                idx |= ((ly >> y_bit) & 1) << out_bit;
                out_bit += 1;
                y_bit += 1;
            }
            if x_bit < w_bits {
                idx |= ((lx >> x_bit) & 1) << out_bit;
                out_bit += 1;
                x_bit += 1;
            }
            if x_bit < w_bits && (out_bit & 2) != 0 {
                idx |= ((lx >> x_bit) & 1) << out_bit;
                out_bit += 1;
                x_bit += 1;
            }
        }
    } else {
        while x_bit < w_bits || y_bit < h_bits {
            if y_bit < h_bits {
                idx |= ((ly >> y_bit) & 1) << out_bit;
                out_bit += 1;
                y_bit += 1;
            }
            if x_bit < w_bits {
                idx |= ((lx >> x_bit) & 1) << out_bit;
                out_bit += 1;
                x_bit += 1;
            }
        }
    }
    idx
}

pub struct AddrLibGfx10;

impl AddrLibGfx10 {
    pub const GPU_DETILE_THRESHOLD_BYTES: u64 = 256 * 1024;

    pub fn query_format_info(format: u32) -> Option<KraitXgFormatInfo> {
        let mut out = KraitXgFormatInfo {
            format,
            bytes_per_element: 0,
            block_width: 1,
            block_height: 1,
            is_block_compressed: 0,
        };
        match format {
            KRAIT_XG_FMT_R8_UNORM => out.bytes_per_element = 1,
            KRAIT_XG_FMT_R8G8_UNORM => out.bytes_per_element = 2,
            KRAIT_XG_FMT_R8G8B8A8_UNORM
            | KRAIT_XG_FMT_B8G8R8A8_UNORM
            | KRAIT_XG_FMT_R32_UINT
            | KRAIT_XG_FMT_D32_FLOAT
            | KRAIT_XG_FMT_D24_UNORM_S8_UINT
            | KRAIT_XG_FMT_R10G10B10A2_UNORM
            | KRAIT_XG_FMT_R11G11B10_FLOAT => out.bytes_per_element = 4,
            KRAIT_XG_FMT_R16G16B16A16_FLOAT => out.bytes_per_element = 8,
            KRAIT_XG_FMT_R32G32B32A32_FLOAT => out.bytes_per_element = 16,
            KRAIT_XG_FMT_BC1_UNORM | KRAIT_XG_FMT_BC4_UNORM => {
                out.bytes_per_element = 8;
                out.block_width = 4;
                out.block_height = 4;
                out.is_block_compressed = 1;
            }
            KRAIT_XG_FMT_BC2_UNORM
            | KRAIT_XG_FMT_BC3_UNORM
            | KRAIT_XG_FMT_BC5_UNORM
            | KRAIT_XG_FMT_BC6H_UF16
            | KRAIT_XG_FMT_BC7_UNORM => {
                out.bytes_per_element = 16;
                out.block_width = 4;
                out.block_height = 4;
                out.is_block_compressed = 1;
            }
            _ => return None,
        }
        Some(out)
    }

    pub fn compute_tile_params(
        swizzle_mode: u32,
        bytes_per_element: u32,
        device_type: u32,
    ) -> Option<Gfx10TileParams> {
        if !is_valid_swizzle_mode(swizzle_mode)
            || bytes_per_element == 0
            || !bytes_per_element.is_power_of_two()
        {
            return None;
        }

        let mut out = Gfx10TileParams {
            swizzle_mode,
            bytes_per_element,
            ..Gfx10TileParams::default()
        };

        if swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR {
            out.tile_bytes = bytes_per_element;
            out.tile_width_elements = 1;
            out.tile_height_elements = 1;
            return Some(out);
        }

        let is_64k = matches!(
            swizzle_mode,
            KRAIT_XG_SWIZZLE_64KB_S
                | KRAIT_XG_SWIZZLE_64KB_D
                | KRAIT_XG_SWIZZLE_64KB_S_T
                | KRAIT_XG_SWIZZLE_64KB_D_T
                | KRAIT_XG_SWIZZLE_64KB_S_X
                | KRAIT_XG_SWIZZLE_64KB_D_X
                | KRAIT_XG_SWIZZLE_64KB_R_X
        );
        out.tile_bytes = if is_64k { 65_536 } else { 4_096 };

        out.variant = if matches!(
            swizzle_mode,
            KRAIT_XG_SWIZZLE_4KB_D
                | KRAIT_XG_SWIZZLE_64KB_D
                | KRAIT_XG_SWIZZLE_64KB_D_T
                | KRAIT_XG_SWIZZLE_64KB_D_X
        ) {
            1
        } else if swizzle_mode == KRAIT_XG_SWIZZLE_64KB_R_X {
            2
        } else {
            0
        };

        let tile_elems = out.tile_bytes / bytes_per_element;
        out.elem_bits = log2_floor(tile_elems);
        out.w_bits = out.elem_bits.div_ceil(2);
        out.h_bits = out.elem_bits - out.w_bits;
        out.tile_width_elements = 1u32 << out.w_bits;
        out.tile_height_elements = 1u32 << out.h_bits;

        if has_pipe_xor_mode(swizzle_mode) {
            let hw_pipe_bits = if device_type == KRAIT_CONSOLE_DEVICE_SERIES_S {
                3
            } else {
                4
            };
            let max_pipe_bits = if is_64k {
                hw_pipe_bits
            } else {
                hw_pipe_bits.min(2)
            };
            out.pipe_bits = max_pipe_bits.min(out.elem_bits);
            out.pipe_mask = (1u32 << out.pipe_bits) - 1;
            out.pipe_shift = out.elem_bits.saturating_sub(out.pipe_bits);
        }
        Some(out)
    }

    pub fn build_swizzle_lut(p: &Gfx10TileParams) -> Gfx10SwizzleLut {
        let mut ox = vec![0u32; p.tile_width_elements as usize];
        let mut oy = vec![0u32; p.tile_height_elements as usize];
        for (x, slot) in ox.iter_mut().enumerate() {
            *slot = compute_micro_index(x as u32, 0, p.w_bits, p.h_bits, p.variant);
        }
        for (y, slot) in oy.iter_mut().enumerate() {
            *slot = compute_micro_index(0, y as u32, p.w_bits, p.h_bits, p.variant);
        }
        Gfx10SwizzleLut { ox, oy }
    }

    pub fn compute_swizzled_elem_index(
        p: &Gfx10TileParams,
        lx: u32,
        ly: u32,
        tile_x: u32,
        tile_y: u32,
        base_pipe_xor: u32,
    ) -> u32 {
        let mut idx = compute_micro_index(lx, ly, p.w_bits, p.h_bits, p.variant);
        if p.pipe_mask != 0 {
            let tile_hash = (tile_x.wrapping_mul(5)) ^ (tile_y.wrapping_mul(3)) ^ base_pipe_xor;
            idx ^= (tile_hash & p.pipe_mask) << p.pipe_shift;
        }
        idx
    }

    pub fn compute_pipe_xor_for_mip(
        swizzle_mode: u32,
        device_type: u32,
        mip_level: u32,
        array_slice: u32,
    ) -> u32 {
        if !has_pipe_xor_mode(swizzle_mode) {
            return 0;
        }
        let mask = if device_type == KRAIT_CONSOLE_DEVICE_SERIES_S {
            0x7u32
        } else {
            0xFu32
        };
        (mip_level.wrapping_mul(3) ^ array_slice.wrapping_mul(7)) & mask
    }

    pub fn compute_surface_layout(
        desc: &KraitXgTexture2DDesc,
        device_type: u32,
    ) -> Option<KraitXgTextureLayout> {
        if desc.width == 0
            || desc.height == 0
            || desc.array_size == 0
            || desc.mip_levels == 0
            || desc.mip_levels as usize > KRAIT_XG_MAX_MIP_LEVELS
        {
            return None;
        }
        let fmt = Self::query_format_info(desc.format)?;
        let tp = Self::compute_tile_params(desc.swizzle_mode, fmt.bytes_per_element, device_type)?;

        let normalized_device = if device_type == KRAIT_CONSOLE_DEVICE_SERIES_S {
            KRAIT_CONSOLE_DEVICE_SERIES_S
        } else {
            KRAIT_CONSOLE_DEVICE_SERIES_X
        };
        let alignment = if desc.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR {
            256u64
        } else {
            u64::from(tp.tile_bytes)
        };

        let mut out = KraitXgTextureLayout {
            swizzle_mode: desc.swizzle_mode,
            device_type: normalized_device,
            mip_levels: desc.mip_levels,
            array_size: desc.array_size,
            alignment_bytes: alignment,
            ..KraitXgTextureLayout::default()
        };

        let mut cursor = 0u64;
        for mip in 0..desc.mip_levels {
            let mip_w = (desc.width >> mip).max(1);
            let mip_h = (desc.height >> mip).max(1);
            let w_elems = mip_w.div_ceil(fmt.block_width);
            let h_elems = mip_h.div_ceil(fmt.block_height);

            let m = &mut out.mips[mip as usize];
            m.width_pixels = mip_w;
            m.height_pixels = mip_h;
            m.width_elements = w_elems;
            m.height_elements = h_elems;
            m.tile_width_elements = tp.tile_width_elements;
            m.tile_height_elements = tp.tile_height_elements;
            m.tile_bytes = tp.tile_bytes;
            m.pipe_xor_bits =
                Self::compute_pipe_xor_for_mip(desc.swizzle_mode, normalized_device, mip, 0);

            if desc.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR {
                m.padded_width_elements = w_elems;
                m.padded_height_elements = h_elems;
                let tight_row = w_elems.checked_mul(fmt.bytes_per_element)?;
                m.row_pitch_bytes = align_up_u32(tight_row, 256)?;
                m.slice_pitch_bytes =
                    u64::from(m.row_pitch_bytes).checked_mul(u64::from(h_elems))?;
                cursor = align_up_u64(cursor, 256)?;
            } else {
                m.padded_width_elements = align_up_u32(w_elems, tp.tile_width_elements)?;
                m.padded_height_elements = align_up_u32(h_elems, tp.tile_height_elements)?;
                m.row_pitch_bytes = m.padded_width_elements.checked_mul(fmt.bytes_per_element)?;
                m.slice_pitch_bytes = u64::from(m.row_pitch_bytes)
                    .checked_mul(u64::from(m.padded_height_elements))?;
                cursor = align_up_u64(cursor, u64::from(tp.tile_bytes))?;
            }
            m.offset_bytes = cursor;
            let mip_bytes = m
                .slice_pitch_bytes
                .checked_mul(u64::from(desc.array_size))?;
            cursor = cursor.checked_add(mip_bytes)?;
        }

        out.total_size_bytes = align_up_u64(cursor, alignment)?;
        Some(out)
    }

    pub fn compute_surface_layout_3d(
        desc: &KraitXgTexture3DDesc,
        device_type: u32,
    ) -> Option<KraitXgTextureLayout> {
        if desc.width == 0
            || desc.height == 0
            || desc.depth == 0
            || desc.mip_levels == 0
            || desc.mip_levels as usize > KRAIT_XG_MAX_MIP_LEVELS
        {
            return None;
        }
        let fmt = Self::query_format_info(desc.format)?;
        let tp = Self::compute_tile_params(desc.swizzle_mode, fmt.bytes_per_element, device_type)?;

        let normalized_device = if device_type == KRAIT_CONSOLE_DEVICE_SERIES_S {
            KRAIT_CONSOLE_DEVICE_SERIES_S
        } else {
            KRAIT_CONSOLE_DEVICE_SERIES_X
        };
        let alignment = if desc.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR {
            256u64
        } else {
            u64::from(tp.tile_bytes)
        };

        let mut out = KraitXgTextureLayout {
            swizzle_mode: desc.swizzle_mode,
            device_type: normalized_device,
            mip_levels: desc.mip_levels,
            array_size: desc.depth,
            alignment_bytes: alignment,
            ..KraitXgTextureLayout::default()
        };

        let mut cursor = 0u64;
        for mip in 0..desc.mip_levels {
            let mip_w = (desc.width >> mip).max(1);
            let mip_h = (desc.height >> mip).max(1);
            let mip_d = (desc.depth >> mip).max(1);
            let w_elems = mip_w.div_ceil(fmt.block_width);
            let h_elems = mip_h.div_ceil(fmt.block_height);

            let m = &mut out.mips[mip as usize];
            m.width_pixels = mip_w;
            m.height_pixels = mip_h;
            m.width_elements = w_elems;
            m.height_elements = h_elems;
            m.tile_width_elements = tp.tile_width_elements;
            m.tile_height_elements = tp.tile_height_elements;
            m.tile_bytes = tp.tile_bytes;
            m.pipe_xor_bits =
                Self::compute_pipe_xor_for_mip(desc.swizzle_mode, normalized_device, mip, 0);

            if desc.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR {
                m.padded_width_elements = w_elems;
                m.padded_height_elements = h_elems;
                let tight_row = w_elems.checked_mul(fmt.bytes_per_element)?;
                m.row_pitch_bytes = align_up_u32(tight_row, 256)?;
                m.slice_pitch_bytes =
                    u64::from(m.row_pitch_bytes).checked_mul(u64::from(h_elems))?;
                cursor = align_up_u64(cursor, 256)?;
            } else {
                m.padded_width_elements = align_up_u32(w_elems, tp.tile_width_elements)?;
                m.padded_height_elements = align_up_u32(h_elems, tp.tile_height_elements)?;
                m.row_pitch_bytes = m.padded_width_elements.checked_mul(fmt.bytes_per_element)?;
                m.slice_pitch_bytes = u64::from(m.row_pitch_bytes)
                    .checked_mul(u64::from(m.padded_height_elements))?;
                cursor = align_up_u64(cursor, u64::from(tp.tile_bytes))?;
            }
            m.offset_bytes = cursor;
            let mip_bytes = m.slice_pitch_bytes.checked_mul(u64::from(mip_d))?;
            cursor = cursor.checked_add(mip_bytes)?;
        }

        out.total_size_bytes = align_up_u64(cursor, alignment)?;
        Some(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn copy_linear_to_tiled_cpu(
        desc: &KraitXgTexture2DDesc,
        layout: &KraitXgTextureLayout,
        mip_level: u32,
        array_slice: u32,
        linear_src: &[u8],
        linear_row_pitch: u32,
        tiled_dst: &mut [u8],
    ) -> bool {
        if mip_level >= layout.mip_levels || array_slice >= layout.array_size {
            return false;
        }
        let Some(fmt) = Self::query_format_info(desc.format) else {
            return false;
        };
        let Some(tp) = Self::compute_tile_params(
            layout.swizzle_mode,
            fmt.bytes_per_element,
            layout.device_type,
        ) else {
            return false;
        };

        let m = &layout.mips[mip_level as usize];
        let Some(slice_off_rel) = m.slice_pitch_bytes.checked_mul(u64::from(array_slice)) else {
            return false;
        };
        let Some(slice_offset) = m.offset_bytes.checked_add(slice_off_rel) else {
            return false;
        };
        let Some(slice_end) = slice_offset.checked_add(m.slice_pitch_bytes) else {
            return false;
        };
        if slice_end > tiled_dst.len() as u64 {
            return false;
        }
        let Some(min_row) = m.width_elements.checked_mul(fmt.bytes_per_element) else {
            return false;
        };
        if linear_row_pitch < min_row {
            return false;
        }
        let Some(required_src) = u64::from(linear_row_pitch)
            .checked_mul(u64::from(m.height_elements.saturating_sub(1)))
            .and_then(|v| v.checked_add(u64::from(min_row)))
        else {
            return false;
        };
        if m.height_elements > 0 && required_src > linear_src.len() as u64 {
            return false;
        }

        let Ok(so) = usize::try_from(slice_offset) else {
            return false;
        };
        let Ok(se) = usize::try_from(slice_end) else {
            return false;
        };
        let dst_slice = &mut tiled_dst[so..se];
        let bpe = fmt.bytes_per_element as usize;

        if layout.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR {
            let copy_row = m.width_elements as usize * bpe;
            for y in 0..m.height_elements as usize {
                let s_off = y * linear_row_pitch as usize;
                let d_off = y * m.row_pitch_bytes as usize;
                dst_slice[d_off..d_off + copy_row]
                    .copy_from_slice(&linear_src[s_off..s_off + copy_row]);
            }
            return true;
        }

        if m.width_elements < m.padded_width_elements
            || m.height_elements < m.padded_height_elements
        {
            dst_slice.fill(0);
        }
        let lut = cached_swizzle_lut(&tp);
        let row_tiles = m.padded_width_elements / tp.tile_width_elements;
        let base_xor = Self::compute_pipe_xor_for_mip(
            layout.swizzle_mode,
            layout.device_type,
            mip_level,
            array_slice,
        );
        let tw = tp.tile_width_elements;
        let th = tp.tile_height_elements;
        let tiles_y = m.height_elements.div_ceil(th);
        let tiles_x = m.width_elements.div_ceil(tw);
        let tile_bytes = tp.tile_bytes as usize;
        let row_pitch = linear_row_pitch as usize;

        for tile_y in 0..tiles_y {
            let y_base = tile_y << tp.h_bits;
            let ly_limit = (m.height_elements - y_base).min(th);
            let tile_row_base = (tile_y as usize) * (row_tiles as usize);
            let ty_mix = tile_y.wrapping_mul(3) ^ base_xor;
            for tile_x in 0..tiles_x {
                let x_base = tile_x << tp.w_bits;
                let lx_limit = (m.width_elements - x_base).min(tw);
                let pipe_xor = if tp.pipe_mask != 0 {
                    (((tile_x.wrapping_mul(5)) ^ ty_mix) & tp.pipe_mask) << tp.pipe_shift
                } else {
                    0
                };
                let tile_base_off = (tile_row_base + tile_x as usize) * tile_bytes;
                for ly in 0..ly_limit {
                    let oy_xor = lut.oy[ly as usize] ^ pipe_xor;
                    let src_row_off = (y_base + ly) as usize * row_pitch + x_base as usize * bpe;
                    for lx in 0..lx_limit {
                        let elem_idx = (lut.ox[lx as usize] ^ oy_xor) as usize;
                        let dst_off = tile_base_off + elem_idx * bpe;
                        let src_off = src_row_off + lx as usize * bpe;
                        copy_elem(dst_slice, dst_off, linear_src, src_off, bpe);
                    }
                }
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn copy_tiled_to_linear_cpu(
        desc: &KraitXgTexture2DDesc,
        layout: &KraitXgTextureLayout,
        mip_level: u32,
        array_slice: u32,
        tiled_src: &[u8],
        linear_dst: &mut [u8],
        linear_row_pitch: u32,
    ) -> bool {
        if mip_level >= layout.mip_levels || array_slice >= layout.array_size {
            return false;
        }
        let Some(fmt) = Self::query_format_info(desc.format) else {
            return false;
        };
        let Some(tp) = Self::compute_tile_params(
            layout.swizzle_mode,
            fmt.bytes_per_element,
            layout.device_type,
        ) else {
            return false;
        };

        let m = &layout.mips[mip_level as usize];
        let Some(slice_off_rel) = m.slice_pitch_bytes.checked_mul(u64::from(array_slice)) else {
            return false;
        };
        let Some(slice_offset) = m.offset_bytes.checked_add(slice_off_rel) else {
            return false;
        };
        let Some(slice_end) = slice_offset.checked_add(m.slice_pitch_bytes) else {
            return false;
        };
        if slice_end > tiled_src.len() as u64 {
            return false;
        }
        let Some(min_row) = m.width_elements.checked_mul(fmt.bytes_per_element) else {
            return false;
        };
        if linear_row_pitch < min_row {
            return false;
        }
        let Some(required_dst) = u64::from(linear_row_pitch)
            .checked_mul(u64::from(m.height_elements.saturating_sub(1)))
            .and_then(|v| v.checked_add(u64::from(min_row)))
        else {
            return false;
        };
        if m.height_elements > 0 && required_dst > linear_dst.len() as u64 {
            return false;
        }

        let Ok(so) = usize::try_from(slice_offset) else {
            return false;
        };
        let Ok(se) = usize::try_from(slice_end) else {
            return false;
        };
        let src_slice = &tiled_src[so..se];
        let bpe = fmt.bytes_per_element as usize;

        if layout.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR {
            let copy_row = m.width_elements as usize * bpe;
            for y in 0..m.height_elements as usize {
                let s_off = y * m.row_pitch_bytes as usize;
                let d_off = y * linear_row_pitch as usize;
                linear_dst[d_off..d_off + copy_row]
                    .copy_from_slice(&src_slice[s_off..s_off + copy_row]);
            }
            return true;
        }

        let lut = cached_swizzle_lut(&tp);
        let row_tiles = m.padded_width_elements / tp.tile_width_elements;
        let base_xor = Self::compute_pipe_xor_for_mip(
            layout.swizzle_mode,
            layout.device_type,
            mip_level,
            array_slice,
        );
        let tw = tp.tile_width_elements;
        let th = tp.tile_height_elements;
        let tiles_y = m.height_elements.div_ceil(th);
        let tiles_x = m.width_elements.div_ceil(tw);
        let tile_bytes = tp.tile_bytes as usize;
        let row_pitch = linear_row_pitch as usize;

        for tile_y in 0..tiles_y {
            let y_base = tile_y << tp.h_bits;
            let ly_limit = (m.height_elements - y_base).min(th);
            let tile_row_base = (tile_y as usize) * (row_tiles as usize);
            let ty_mix = tile_y.wrapping_mul(3) ^ base_xor;
            for tile_x in 0..tiles_x {
                let x_base = tile_x << tp.w_bits;
                let lx_limit = (m.width_elements - x_base).min(tw);
                let pipe_xor = if tp.pipe_mask != 0 {
                    (((tile_x.wrapping_mul(5)) ^ ty_mix) & tp.pipe_mask) << tp.pipe_shift
                } else {
                    0
                };
                let tile_base_off = (tile_row_base + tile_x as usize) * tile_bytes;
                for ly in 0..ly_limit {
                    let oy_xor = lut.oy[ly as usize] ^ pipe_xor;
                    let dst_row_off = (y_base + ly) as usize * row_pitch + x_base as usize * bpe;
                    for lx in 0..lx_limit {
                        let elem_idx = (lut.ox[lx as usize] ^ oy_xor) as usize;
                        let src_off = tile_base_off + elem_idx * bpe;
                        let dst_off = dst_row_off + lx as usize * bpe;
                        copy_elem(linear_dst, dst_off, src_slice, src_off, bpe);
                    }
                }
            }
        }
        true
    }
}
