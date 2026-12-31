// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

pub mod addrlib;
pub mod detiler;

pub use addrlib::*;
pub use detiler::XgGpuDetiler;

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_SUPPORTED, KRAIT_STATUS_SUCCESS};
use std::ffi::c_void;

pub type KraitXgComputerHandle = *mut c_void;

struct XgTextureComputer {
    desc: KraitXgTexture2DDesc,
    layout: KraitXgTextureLayout,
    is_3d: bool,
}

#[no_mangle]
pub unsafe extern "win64" fn XGGetFormatInfo(format: u32, out_info: *mut KraitXgFormatInfo) -> i32 {
    if out_info.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    match AddrLibGfx10::query_format_info(format) {
        Some(info) => {
            *out_info = info;
            KRAIT_STATUS_SUCCESS
        }
        None => KRAIT_STATUS_NOT_SUPPORTED,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGCreateTexture2DComputer(
    desc: *const KraitXgTexture2DDesc,
    device_type: u32,
    out_computer: *mut KraitXgComputerHandle,
) -> i32 {
    if desc.is_null() || out_computer.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let desc_val = *desc;
    let Some(layout) = AddrLibGfx10::compute_surface_layout(&desc_val, device_type) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let computer = Box::new(XgTextureComputer {
        desc: desc_val,
        layout,
        is_3d: false,
    });
    *out_computer = Box::into_raw(computer).cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGReleaseTextureComputer(computer: KraitXgComputerHandle) {
    if !computer.is_null() {
        drop(Box::from_raw(computer.cast::<XgTextureComputer>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGSuggestSwizzleMode(
    format: u32,
    bind_flags: u32,
    sample_count: u32,
) -> u32 {
    if sample_count > 1 {
        return KRAIT_XG_SWIZZLE_64KB_R_X;
    }
    if (bind_flags & KRAIT_XG_BIND_DISPLAY) != 0 {
        return KRAIT_XG_SWIZZLE_64KB_D_X;
    }
    if (bind_flags & (KRAIT_XG_BIND_RENDER_TARGET | KRAIT_XG_BIND_DEPTH_STENCIL)) != 0 {
        return KRAIT_XG_SWIZZLE_64KB_R_X;
    }
    if let Some(info) = AddrLibGfx10::query_format_info(format) {
        if info.is_block_compressed != 0 {
            return KRAIT_XG_SWIZZLE_64KB_S_X;
        }
    }
    KRAIT_XG_SWIZZLE_64KB_R_X
}

#[no_mangle]
pub unsafe extern "win64" fn XGComputeTexture2DLayout(
    computer: KraitXgComputerHandle,
    out_layout: *mut KraitXgTextureLayout,
) -> i32 {
    if computer.is_null() || out_layout.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let c = &*computer.cast::<XgTextureComputer>();
    *out_layout = c.layout;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGCopyTexture2DLinearToTiled(
    computer: KraitXgComputerHandle,
    mip_level: u32,
    array_slice: u32,
    linear_src: *const c_void,
    linear_row_pitch: u32,
    tiled_dst: *mut c_void,
    tiled_dst_size: u64,
) -> i32 {
    if computer.is_null() || linear_src.is_null() || tiled_dst.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let c = &*computer.cast::<XgTextureComputer>();
    if mip_level >= c.layout.mip_levels {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let max_slices = if c.is_3d {
        (c.desc.array_size >> mip_level).max(1)
    } else {
        c.layout.array_size
    };
    if array_slice >= max_slices {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(fmt) = AddrLibGfx10::query_format_info(c.desc.format) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let m = &c.layout.mips[mip_level as usize];
    let Some(min_row) = m.width_elements.checked_mul(fmt.bytes_per_element) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if linear_row_pitch < min_row {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src_len_u64 = if m.height_elements == 0 {
        0
    } else {
        let Some(v) = u64::from(linear_row_pitch)
            .checked_mul(u64::from(m.height_elements - 1))
            .and_then(|v| v.checked_add(u64::from(min_row)))
        else {
            return KRAIT_STATUS_INVALID_PARAMETER;
        };
        v
    };
    let (Ok(src_len), Ok(dst_len)) = (
        usize::try_from(src_len_u64),
        usize::try_from(tiled_dst_size),
    ) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if src_len > isize::MAX as usize || dst_len > isize::MAX as usize {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src_slice = std::slice::from_raw_parts(linear_src.cast::<u8>(), src_len);
    let dst_slice = std::slice::from_raw_parts_mut(tiled_dst.cast::<u8>(), dst_len);
    if AddrLibGfx10::copy_linear_to_tiled_cpu(
        &c.desc,
        &c.layout,
        mip_level,
        array_slice,
        src_slice,
        linear_row_pitch,
        dst_slice,
    ) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGCopyTexture2DTiledToLinear(
    computer: KraitXgComputerHandle,
    mip_level: u32,
    array_slice: u32,
    tiled_src: *const c_void,
    tiled_src_size: u64,
    linear_dst: *mut c_void,
    linear_row_pitch: u32,
) -> i32 {
    if computer.is_null() || tiled_src.is_null() || linear_dst.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let c = &*computer.cast::<XgTextureComputer>();
    if mip_level >= c.layout.mip_levels {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let max_slices = if c.is_3d {
        (c.desc.array_size >> mip_level).max(1)
    } else {
        c.layout.array_size
    };
    if array_slice >= max_slices {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(fmt) = AddrLibGfx10::query_format_info(c.desc.format) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let m = &c.layout.mips[mip_level as usize];
    let Some(min_row) = m.width_elements.checked_mul(fmt.bytes_per_element) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if linear_row_pitch < min_row {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let dst_len_u64 = if m.height_elements == 0 {
        0
    } else {
        let Some(v) = u64::from(linear_row_pitch)
            .checked_mul(u64::from(m.height_elements - 1))
            .and_then(|v| v.checked_add(u64::from(min_row)))
        else {
            return KRAIT_STATUS_INVALID_PARAMETER;
        };
        v
    };
    let (Ok(src_len), Ok(dst_len)) = (
        usize::try_from(tiled_src_size),
        usize::try_from(dst_len_u64),
    ) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if src_len > isize::MAX as usize || dst_len > isize::MAX as usize {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src_slice = std::slice::from_raw_parts(tiled_src.cast::<u8>(), src_len);
    let dst_slice = std::slice::from_raw_parts_mut(linear_dst.cast::<u8>(), dst_len);
    if AddrLibGfx10::copy_tiled_to_linear_cpu(
        &c.desc,
        &c.layout,
        mip_level,
        array_slice,
        src_slice,
        dst_slice,
        linear_row_pitch,
    ) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGCreateTexture3DComputer(
    desc: *const KraitXgTexture3DDesc,
    device_type: u32,
    out_computer: *mut KraitXgComputerHandle,
) -> i32 {
    if desc.is_null() || out_computer.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let d = *desc;
    let Some(layout) = AddrLibGfx10::compute_surface_layout_3d(&d, device_type) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let computer = Box::new(XgTextureComputer {
        desc: KraitXgTexture2DDesc {
            width: d.width,
            height: d.height,
            array_size: d.depth,
            mip_levels: d.mip_levels,
            format: d.format,
            swizzle_mode: d.swizzle_mode,
            bind_flags: d.bind_flags,
            sample_count: 1,
        },
        layout,
        is_3d: true,
    });
    *out_computer = Box::into_raw(computer).cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGComputeTexture3DLayout(
    computer: KraitXgComputerHandle,
    out_layout: *mut KraitXgTextureLayout,
) -> i32 {
    XGComputeTexture2DLayout(computer, out_layout)
}

#[no_mangle]
pub unsafe extern "win64" fn XGCopyTexture3DLinearToTiled(
    computer: KraitXgComputerHandle,
    mip_level: u32,
    depth_slice: u32,
    linear_src: *const c_void,
    linear_row_pitch: u32,
    tiled_dst: *mut c_void,
    tiled_dst_size: u64,
) -> i32 {
    XGCopyTexture2DLinearToTiled(
        computer,
        mip_level,
        depth_slice,
        linear_src,
        linear_row_pitch,
        tiled_dst,
        tiled_dst_size,
    )
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitXgTexture1DDesc {
    pub width: u32,
    pub array_size: u32,
    pub mip_levels: u32,
    pub format: u32,
    pub swizzle_mode: u32,
    pub bind_flags: u32,
}

#[no_mangle]
pub unsafe extern "win64" fn XGCreateTexture1DComputer(
    desc: *const KraitXgTexture1DDesc,
    device_type: u32,
    out_computer: *mut KraitXgComputerHandle,
) -> i32 {
    if desc.is_null() || out_computer.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let d = *desc;
    let d2 = KraitXgTexture2DDesc {
        width: d.width,
        height: 1,
        array_size: d.array_size.max(1),
        mip_levels: d.mip_levels,
        format: d.format,
        swizzle_mode: d.swizzle_mode,
        bind_flags: d.bind_flags,
        sample_count: 1,
    };
    XGCreateTexture2DComputer(&d2, device_type, out_computer)
}

#[no_mangle]
pub unsafe extern "win64" fn XGComputeTexture1DLayout(
    computer: KraitXgComputerHandle,
    out_layout: *mut KraitXgTextureLayout,
) -> i32 {
    XGComputeTexture2DLayout(computer, out_layout)
}

#[no_mangle]
pub unsafe extern "win64" fn XGComputeCmaskSize(
    width: u32,
    height: u32,
    array_size: u32,
    out_size_bytes: *mut u64,
    out_alignment_bytes: *mut u64,
) -> i32 {
    if width == 0 || height == 0 || out_size_bytes.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tiles_x = width.div_ceil(8) as u64;
    let tiles_y = height.div_ceil(8) as u64;
    let Some(nibbles) = tiles_x.checked_mul(tiles_y) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let slice_bytes = nibbles.div_ceil(2);
    let Some(raw) = slice_bytes.checked_mul(u64::from(array_size.max(1))) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(padded) = raw.checked_add(255) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let aligned = padded & !255;
    *out_size_bytes = aligned.max(256);
    if !out_alignment_bytes.is_null() {
        *out_alignment_bytes = 256;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGComputeHtileSize(
    width: u32,
    height: u32,
    array_size: u32,
    out_size_bytes: *mut u64,
    out_alignment_bytes: *mut u64,
) -> i32 {
    if width == 0 || height == 0 || out_size_bytes.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tiles_x = width.div_ceil(8) as u64;
    let tiles_y = height.div_ceil(8) as u64;
    let Some(slice_bytes) = tiles_x.checked_mul(tiles_y).and_then(|v| v.checked_mul(4)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(raw) = slice_bytes.checked_mul(u64::from(array_size.max(1))) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(padded) = raw.checked_add(255) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let aligned = padded & !255;
    *out_size_bytes = aligned.max(256);
    if !out_alignment_bytes.is_null() {
        *out_alignment_bytes = 256;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGComputeFmaskSize(
    width: u32,
    height: u32,
    sample_count: u32,
    array_size: u32,
    out_size_bytes: *mut u64,
    out_alignment_bytes: *mut u64,
) -> i32 {
    if width == 0 || height == 0 || !matches!(sample_count, 2 | 4 | 8) || out_size_bytes.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let bytes_per_pixel = match sample_count {
        2 => 1u64,
        4 => 2u64,
        8 => 4u64,
        _ => return KRAIT_STATUS_INVALID_PARAMETER,
    };
    let Some(pixels) = u64::from(width).checked_mul(u64::from(height)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(slice_bytes) = pixels.checked_mul(bytes_per_pixel) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(raw) = slice_bytes.checked_mul(u64::from(array_size.max(1))) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(padded) = raw.checked_add(255) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let aligned = padded & !255;
    *out_size_bytes = aligned.max(256);
    if !out_alignment_bytes.is_null() {
        *out_alignment_bytes = 256;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGCopyTexture3DTiledToLinear(
    computer: KraitXgComputerHandle,
    mip_level: u32,
    depth_slice: u32,
    tiled_src: *const c_void,
    tiled_src_size: u64,
    linear_dst: *mut c_void,
    linear_row_pitch: u32,
) -> i32 {
    XGCopyTexture2DTiledToLinear(
        computer,
        mip_level,
        depth_slice,
        tiled_src,
        tiled_src_size,
        linear_dst,
        linear_row_pitch,
    )
}
