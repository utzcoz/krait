// SPDX-License-Identifier: GPL-3.0-only
use std::ptr;

use krait_abi::{
    KRAIT_CONSOLE_DEVICE_SERIES_S, KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_STATUS_INVALID_PARAMETER,
    KRAIT_STATUS_NOT_SUPPORTED, KRAIT_STATUS_SUCCESS,
};
use krait_xg::{
    AddrLibGfx10, KraitXgFormatInfo, KraitXgTexture1DDesc, KraitXgTexture2DDesc,
    KraitXgTexture3DDesc, KraitXgTextureLayout, XGComputeCmaskSize, XGComputeFmaskSize,
    XGComputeHtileSize, XGComputeTexture1DLayout, XGComputeTexture2DLayout,
    XGComputeTexture3DLayout, XGCopyTexture2DLinearToTiled, XGCopyTexture2DTiledToLinear,
    XGCopyTexture3DLinearToTiled, XGCopyTexture3DTiledToLinear, XGCreateTexture1DComputer,
    XGCreateTexture2DComputer, XGCreateTexture3DComputer, XGGetFormatInfo,
    XGReleaseTextureComputer, XGSuggestSwizzleMode, KRAIT_XG_BIND_DEPTH_STENCIL,
    KRAIT_XG_BIND_DISPLAY, KRAIT_XG_BIND_RENDER_TARGET, KRAIT_XG_BIND_SHADER_RESOURCE,
    KRAIT_XG_FMT_B8G8R8A8_UNORM, KRAIT_XG_FMT_BC1_UNORM, KRAIT_XG_FMT_BC2_UNORM,
    KRAIT_XG_FMT_BC3_UNORM, KRAIT_XG_FMT_BC4_UNORM, KRAIT_XG_FMT_BC5_UNORM, KRAIT_XG_FMT_BC6H_UF16,
    KRAIT_XG_FMT_BC7_UNORM, KRAIT_XG_FMT_D24_UNORM_S8_UINT, KRAIT_XG_FMT_D32_FLOAT,
    KRAIT_XG_FMT_R10G10B10A2_UNORM, KRAIT_XG_FMT_R11G11B10_FLOAT, KRAIT_XG_FMT_R16G16B16A16_FLOAT,
    KRAIT_XG_FMT_R32G32B32A32_FLOAT, KRAIT_XG_FMT_R32_UINT, KRAIT_XG_FMT_R8G8B8A8_UNORM,
    KRAIT_XG_FMT_R8G8_UNORM, KRAIT_XG_FMT_R8_UNORM, KRAIT_XG_SWIZZLE_4KB_D, KRAIT_XG_SWIZZLE_4KB_S,
    KRAIT_XG_SWIZZLE_4KB_S_X, KRAIT_XG_SWIZZLE_64KB_D, KRAIT_XG_SWIZZLE_64KB_D_T,
    KRAIT_XG_SWIZZLE_64KB_D_X, KRAIT_XG_SWIZZLE_64KB_R_X, KRAIT_XG_SWIZZLE_64KB_S,
    KRAIT_XG_SWIZZLE_64KB_S_T, KRAIT_XG_SWIZZLE_64KB_S_X, KRAIT_XG_SWIZZLE_LINEAR,
};

const ALL_FORMATS: [u32; 18] = [
    KRAIT_XG_FMT_R8_UNORM,
    KRAIT_XG_FMT_R8G8_UNORM,
    KRAIT_XG_FMT_R8G8B8A8_UNORM,
    KRAIT_XG_FMT_B8G8R8A8_UNORM,
    KRAIT_XG_FMT_R16G16B16A16_FLOAT,
    KRAIT_XG_FMT_R32G32B32A32_FLOAT,
    KRAIT_XG_FMT_R32_UINT,
    KRAIT_XG_FMT_BC1_UNORM,
    KRAIT_XG_FMT_BC2_UNORM,
    KRAIT_XG_FMT_BC3_UNORM,
    KRAIT_XG_FMT_BC4_UNORM,
    KRAIT_XG_FMT_BC5_UNORM,
    KRAIT_XG_FMT_BC6H_UF16,
    KRAIT_XG_FMT_BC7_UNORM,
    KRAIT_XG_FMT_D32_FLOAT,
    KRAIT_XG_FMT_D24_UNORM_S8_UINT,
    KRAIT_XG_FMT_R10G10B10A2_UNORM,
    KRAIT_XG_FMT_R11G11B10_FLOAT,
];

const ALL_SWIZZLE_MODES: [u32; 11] = [
    KRAIT_XG_SWIZZLE_LINEAR,
    KRAIT_XG_SWIZZLE_4KB_S,
    KRAIT_XG_SWIZZLE_4KB_D,
    KRAIT_XG_SWIZZLE_64KB_S,
    KRAIT_XG_SWIZZLE_64KB_D,
    KRAIT_XG_SWIZZLE_64KB_S_T,
    KRAIT_XG_SWIZZLE_64KB_D_T,
    KRAIT_XG_SWIZZLE_4KB_S_X,
    KRAIT_XG_SWIZZLE_64KB_S_X,
    KRAIT_XG_SWIZZLE_64KB_D_X,
    KRAIT_XG_SWIZZLE_64KB_R_X,
];

#[test]
fn query_all_18_formats_and_unknown() {
    unsafe {
        assert_eq!(
            XGGetFormatInfo(KRAIT_XG_FMT_R8G8B8A8_UNORM, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let mut info = KraitXgFormatInfo::default();
        assert_eq!(XGGetFormatInfo(0, &mut info), KRAIT_STATUS_NOT_SUPPORTED);
        assert_eq!(XGGetFormatInfo(999, &mut info), KRAIT_STATUS_NOT_SUPPORTED);

        for &fmt in &ALL_FORMATS {
            assert_eq!(XGGetFormatInfo(fmt, &mut info), KRAIT_STATUS_SUCCESS);
            assert_eq!(info.format, fmt);
            assert!(info.bytes_per_element > 0);
            assert!(info.block_width >= 1);
            assert!(info.block_height >= 1);
        }
    }
}

#[test]
fn suggest_swizzle_mode_matrix() {
    unsafe {
        assert_eq!(
            XGSuggestSwizzleMode(
                KRAIT_XG_FMT_R8G8B8A8_UNORM,
                KRAIT_XG_BIND_SHADER_RESOURCE,
                4
            ),
            KRAIT_XG_SWIZZLE_64KB_R_X
        );
        assert_eq!(
            XGSuggestSwizzleMode(KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_BIND_DISPLAY, 1),
            KRAIT_XG_SWIZZLE_64KB_D_X
        );
        assert_eq!(
            XGSuggestSwizzleMode(KRAIT_XG_FMT_D32_FLOAT, KRAIT_XG_BIND_DEPTH_STENCIL, 1),
            KRAIT_XG_SWIZZLE_64KB_R_X
        );
        assert_eq!(
            XGSuggestSwizzleMode(KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_BIND_RENDER_TARGET, 1),
            KRAIT_XG_SWIZZLE_64KB_R_X
        );
        assert_eq!(
            XGSuggestSwizzleMode(KRAIT_XG_FMT_BC7_UNORM, KRAIT_XG_BIND_SHADER_RESOURCE, 1),
            KRAIT_XG_SWIZZLE_64KB_S_X
        );
        assert_eq!(
            XGSuggestSwizzleMode(KRAIT_XG_FMT_BC1_UNORM, KRAIT_XG_BIND_SHADER_RESOURCE, 1),
            KRAIT_XG_SWIZZLE_64KB_S_X
        );
        assert_eq!(
            XGSuggestSwizzleMode(KRAIT_XG_FMT_R32_UINT, KRAIT_XG_BIND_SHADER_RESOURCE, 1),
            KRAIT_XG_SWIZZLE_64KB_R_X
        );
    }
}

#[test]
fn texture_1d_computer_and_layout() {
    unsafe {
        let mut comp = ptr::null_mut();
        assert_eq!(
            XGCreateTexture1DComputer(ptr::null(), KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let desc = KraitXgTexture1DDesc {
            width: 256,
            array_size: 4,
            mip_levels: 5,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
            bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
        };
        assert_eq!(
            XGCreateTexture1DComputer(&desc, KRAIT_CONSOLE_DEVICE_SERIES_X, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XGCreateTexture1DComputer(&desc, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp),
            KRAIT_STATUS_SUCCESS
        );
        assert!(!comp.is_null());
        let mut layout = KraitXgTextureLayout::default();
        assert_eq!(
            XGComputeTexture1DLayout(comp, &mut layout),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(layout.mip_levels, 5);
        assert_eq!(layout.array_size, 4);
        assert!(layout.total_size_bytes >= 256 * 4 * 4);
        assert_eq!(layout.mips[0].height_pixels, 1);
        XGReleaseTextureComputer(comp);
    }
}

#[test]
fn texture_2d_all_swizzle_modes_and_profiles() {
    unsafe {
        for &profile in &[KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_CONSOLE_DEVICE_SERIES_S] {
            for &mode in &ALL_SWIZZLE_MODES {
                let desc = KraitXgTexture2DDesc {
                    width: 64,
                    height: 32,
                    array_size: 2,
                    mip_levels: 3,
                    format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
                    swizzle_mode: mode,
                    bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
                    sample_count: 1,
                };
                let mut comp = ptr::null_mut();
                assert_eq!(
                    XGCreateTexture2DComputer(&desc, profile, &mut comp),
                    KRAIT_STATUS_SUCCESS
                );
                let mut layout = KraitXgTextureLayout::default();
                assert_eq!(
                    XGComputeTexture2DLayout(comp, &mut layout),
                    KRAIT_STATUS_SUCCESS
                );
                assert_eq!(layout.swizzle_mode, mode);
                assert_eq!(layout.device_type, profile);
                assert!(layout.total_size_bytes > 0);

                let m0 = &layout.mips[0];
                let row_pitch = m0.width_elements * 4;
                let src: Vec<u8> = (0..(row_pitch * m0.height_elements) as usize)
                    .map(|i| (i.wrapping_mul(31) ^ mode as usize) as u8)
                    .collect();
                let mut tiled = vec![0u8; layout.total_size_bytes as usize];
                assert_eq!(
                    XGCopyTexture2DLinearToTiled(
                        comp,
                        0,
                        1,
                        src.as_ptr().cast(),
                        row_pitch,
                        tiled.as_mut_ptr().cast(),
                        tiled.len() as u64,
                    ),
                    KRAIT_STATUS_SUCCESS
                );
                let mut dst = vec![0u8; src.len()];
                assert_eq!(
                    XGCopyTexture2DTiledToLinear(
                        comp,
                        0,
                        1,
                        tiled.as_ptr().cast(),
                        tiled.len() as u64,
                        dst.as_mut_ptr().cast(),
                        row_pitch,
                    ),
                    KRAIT_STATUS_SUCCESS
                );
                assert_eq!(dst, src);
                XGReleaseTextureComputer(comp);
            }
        }
    }
}

#[test]
fn texture_3d_layout_and_round_trip() {
    unsafe {
        let desc = KraitXgTexture3DDesc {
            width: 32,
            height: 24,
            depth: 8,
            mip_levels: 3,
            format: KRAIT_XG_FMT_R8G8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_64KB_S_X,
            bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
            reserved: 0,
        };
        let mut comp = ptr::null_mut();
        assert_eq!(
            XGCreateTexture3DComputer(&desc, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp),
            KRAIT_STATUS_SUCCESS
        );
        let mut layout = KraitXgTextureLayout::default();
        assert_eq!(
            XGComputeTexture3DLayout(comp, &mut layout),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(layout.array_size, 8);
        assert_eq!(layout.mip_levels, 3);

        let m0 = &layout.mips[0];
        let row_pitch = m0.width_elements * 2;
        let src: Vec<u8> = (0..(row_pitch * m0.height_elements) as usize)
            .map(|i| (i * 17) as u8)
            .collect();
        let mut tiled = vec![0u8; layout.total_size_bytes as usize];
        assert_eq!(
            XGCopyTexture3DLinearToTiled(
                comp,
                0,
                5,
                src.as_ptr().cast(),
                row_pitch,
                tiled.as_mut_ptr().cast(),
                tiled.len() as u64,
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut dst = vec![0u8; src.len()];
        assert_eq!(
            XGCopyTexture3DTiledToLinear(
                comp,
                0,
                5,
                tiled.as_ptr().cast(),
                tiled.len() as u64,
                dst.as_mut_ptr().cast(),
                row_pitch,
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(dst, src);
        XGReleaseTextureComputer(comp);
    }
}

#[test]
fn cmask_htile_fmask_sizes_and_errors() {
    unsafe {
        let mut sz = 0u64;
        let mut align = 0u64;
        assert_eq!(
            XGComputeCmaskSize(0, 64, 1, &mut sz, &mut align),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XGComputeCmaskSize(1920, 1080, 1, ptr::null_mut(), &mut align),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XGComputeCmaskSize(1920, 1080, 2, &mut sz, &mut align),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(align, 256);
        assert_eq!(sz % 256, 0);
        assert!(sz > 0);

        assert_eq!(
            XGComputeHtileSize(64, 0, 1, &mut sz, &mut align),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XGComputeHtileSize(1920, 1080, 1, &mut sz, &mut align),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(align, 256);
        assert_eq!(sz % 256, 0);
        assert!(sz >= 240 * 135 * 4);

        assert_eq!(
            XGComputeFmaskSize(256, 256, 3, 1, &mut sz, &mut align),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let mut s2 = 0u64;
        let mut s4 = 0u64;
        let mut s8 = 0u64;
        assert_eq!(
            XGComputeFmaskSize(256, 256, 2, 1, &mut s2, &mut align),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            XGComputeFmaskSize(256, 256, 4, 1, &mut s4, &mut align),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            XGComputeFmaskSize(256, 256, 8, 1, &mut s8, &mut align),
            KRAIT_STATUS_SUCCESS
        );
        assert!(s2 < s4 && s4 < s8);
    }
}

#[test]
fn invalid_parameters_and_lut_consistency() {
    unsafe {
        let mut comp = ptr::null_mut();
        assert_eq!(
            XGCreateTexture2DComputer(ptr::null(), KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let bad_mode = KraitXgTexture2DDesc {
            width: 32,
            height: 32,
            array_size: 1,
            mip_levels: 1,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: 99,
            bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
            sample_count: 1,
        };
        assert_eq!(
            XGCreateTexture2DComputer(&bad_mode, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XGComputeTexture2DLayout(ptr::null_mut(), ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        XGReleaseTextureComputer(ptr::null_mut());

        assert_eq!(
            XGCopyTexture2DLinearToTiled(ptr::null_mut(), 0, 0, ptr::null(), 0, ptr::null_mut(), 0),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XGCopyTexture2DTiledToLinear(ptr::null_mut(), 0, 0, ptr::null(), 0, ptr::null_mut(), 0),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        let desc = KraitXgTexture2DDesc {
            width: 32,
            height: 32,
            array_size: 1,
            mip_levels: 1,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_64KB_S_X,
            bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
            sample_count: 1,
        };
        assert_eq!(
            XGCreateTexture2DComputer(&desc, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp),
            KRAIT_STATUS_SUCCESS
        );
        let buf = [0u8; 64];
        let mut out = [0u8; 64];
        assert_eq!(
            XGCopyTexture2DLinearToTiled(
                comp,
                9,
                0,
                buf.as_ptr().cast(),
                128,
                out.as_mut_ptr().cast(),
                64
            ),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XGCopyTexture2DTiledToLinear(
                comp,
                9,
                0,
                buf.as_ptr().cast(),
                64,
                out.as_mut_ptr().cast(),
                128
            ),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        XGReleaseTextureComputer(comp);
    }

    let tp = AddrLibGfx10::compute_tile_params(
        KRAIT_XG_SWIZZLE_64KB_D_X,
        4,
        KRAIT_CONSOLE_DEVICE_SERIES_X,
    )
    .unwrap();
    let lut = AddrLibGfx10::build_swizzle_lut(&tp);
    for y in (0..tp.tile_height_elements).step_by(8) {
        for x in (0..tp.tile_width_elements).step_by(8) {
            assert_eq!(
                lut.ox[x as usize] ^ lut.oy[y as usize],
                AddrLibGfx10::compute_swizzled_elem_index(&tp, x, y, 0, 0, 0)
            );
        }
    }
}

#[test]
fn hardening_3d_mip_depth_overflow_and_linear_pitch() {
    unsafe {
        // 3D texture mip 2 (depth=8 -> mip_depth=2): slice 1 succeeds, slice 2 rejected.
        let desc3d = KraitXgTexture3DDesc {
            width: 32,
            height: 32,
            depth: 8,
            mip_levels: 3,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_64KB_S_X,
            bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
            reserved: 0,
        };
        let mut comp3d = ptr::null_mut();
        assert_eq!(
            XGCreateTexture3DComputer(&desc3d, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp3d),
            KRAIT_STATUS_SUCCESS
        );
        let mut layout3d = KraitXgTextureLayout::default();
        assert_eq!(
            XGComputeTexture3DLayout(comp3d, &mut layout3d),
            KRAIT_STATUS_SUCCESS
        );
        let m2 = &layout3d.mips[2];
        let row_pitch = m2.width_elements * 4;
        let src = vec![0x42u8; (row_pitch * m2.height_elements) as usize];
        let mut tiled = vec![0u8; layout3d.total_size_bytes as usize];
        assert_eq!(
            XGCopyTexture3DLinearToTiled(
                comp3d,
                2,
                1,
                src.as_ptr().cast(),
                row_pitch,
                tiled.as_mut_ptr().cast(),
                tiled.len() as u64,
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            XGCopyTexture3DLinearToTiled(
                comp3d,
                2,
                2,
                src.as_ptr().cast(),
                row_pitch,
                tiled.as_mut_ptr().cast(),
                tiled.len() as u64,
            ),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        XGReleaseTextureComputer(comp3d);

        // Overflowing 2D/3D dimensions return INVALID_PARAMETER cleanly without panic.
        let huge2d = KraitXgTexture2DDesc {
            width: u32::MAX,
            height: u32::MAX,
            array_size: 4,
            mip_levels: 1,
            format: KRAIT_XG_FMT_R32G32B32A32_FLOAT,
            swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
            bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
            sample_count: 1,
        };
        let mut comp_bad = ptr::null_mut();
        assert_eq!(
            XGCreateTexture2DComputer(&huge2d, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp_bad),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let huge3d = KraitXgTexture3DDesc {
            width: u32::MAX,
            height: u32::MAX,
            depth: u32::MAX,
            mip_levels: 1,
            format: KRAIT_XG_FMT_R32G32B32A32_FLOAT,
            swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
            bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
            reserved: 0,
        };
        assert_eq!(
            XGCreateTexture3DComputer(&huge3d, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp_bad),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        // Non-256-aligned SWIZZLE_LINEAR texture (300x4 RGBA8 -> 1200B tight vs 1280B aligned).
        let lin_desc = KraitXgTexture2DDesc {
            width: 300,
            height: 4,
            array_size: 1,
            mip_levels: 1,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
            bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
            sample_count: 1,
        };
        let mut comp_lin = ptr::null_mut();
        assert_eq!(
            XGCreateTexture2DComputer(&lin_desc, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp_lin),
            KRAIT_STATUS_SUCCESS
        );
        let mut lin_layout = KraitXgTextureLayout::default();
        assert_eq!(
            XGComputeTexture2DLayout(comp_lin, &mut lin_layout),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(lin_layout.mips[0].row_pitch_bytes, 1280);
        let tight_pitch = 300u32 * 4;
        let lin_src: Vec<u8> = (0..(tight_pitch * 4) as usize)
            .map(|i| (i.wrapping_mul(13) & 0xFF) as u8)
            .collect();
        let mut tiled_lin = vec![0u8; lin_layout.total_size_bytes as usize];
        assert_eq!(
            XGCopyTexture2DLinearToTiled(
                comp_lin,
                0,
                0,
                lin_src.as_ptr().cast(),
                tight_pitch,
                tiled_lin.as_mut_ptr().cast(),
                tiled_lin.len() as u64,
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut lin_dst = vec![0u8; lin_src.len()];
        assert_eq!(
            XGCopyTexture2DTiledToLinear(
                comp_lin,
                0,
                0,
                tiled_lin.as_ptr().cast(),
                tiled_lin.len() as u64,
                lin_dst.as_mut_ptr().cast(),
                tight_pitch,
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(lin_dst, lin_src);
        XGReleaseTextureComputer(comp_lin);

        // Overflowing Cmask/Htile/Fmask dimensions return INVALID_PARAMETER cleanly.
        let mut out_sz = 0u64;
        let mut out_al = 0u64;
        assert_eq!(
            XGComputeCmaskSize(u32::MAX, u32::MAX, u32::MAX, &mut out_sz, &mut out_al),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XGComputeHtileSize(u32::MAX, u32::MAX, u32::MAX, &mut out_sz, &mut out_al),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XGComputeFmaskSize(u32::MAX, u32::MAX, 8, u32::MAX, &mut out_sz, &mut out_al),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        // Tightly sized last row ((height - 1) * padded_row_pitch + min_row) succeeds.
        let padded_desc = KraitXgTexture2DDesc {
            width: 8,
            height: 4,
            array_size: 1,
            mip_levels: 1,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
            bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
            sample_count: 1,
        };
        let mut comp_pad = ptr::null_mut();
        assert_eq!(
            XGCreateTexture2DComputer(&padded_desc, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp_pad),
            KRAIT_STATUS_SUCCESS
        );
        let mut pad_layout = KraitXgTextureLayout::default();
        assert_eq!(
            XGComputeTexture2DLayout(comp_pad, &mut pad_layout),
            KRAIT_STATUS_SUCCESS
        );
        let min_row = 8u32 * 4;
        let padded_pitch = 256u32;
        let tight_len = (4usize - 1) * (padded_pitch as usize) + (min_row as usize);
        let mut pad_src = vec![0u8; tight_len];
        for y in 0..4usize {
            for x in 0..(min_row as usize) {
                pad_src[y * (padded_pitch as usize) + x] = (y * 37 + x + 1) as u8;
            }
        }
        let mut pad_tiled = vec![0u8; pad_layout.total_size_bytes as usize];
        assert_eq!(
            XGCopyTexture2DLinearToTiled(
                comp_pad,
                0,
                0,
                pad_src.as_ptr().cast(),
                padded_pitch,
                pad_tiled.as_mut_ptr().cast(),
                pad_tiled.len() as u64,
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut pad_dst = vec![0u8; tight_len];
        assert_eq!(
            XGCopyTexture2DTiledToLinear(
                comp_pad,
                0,
                0,
                pad_tiled.as_ptr().cast(),
                pad_tiled.len() as u64,
                pad_dst.as_mut_ptr().cast(),
                padded_pitch,
            ),
            KRAIT_STATUS_SUCCESS
        );
        for y in 0..4usize {
            let off = y * (padded_pitch as usize);
            assert_eq!(
                &pad_dst[off..off + min_row as usize],
                &pad_src[off..off + min_row as usize]
            );
        }
        // Reject tiled sizes above isize::MAX without forming invalid slices.
        assert_eq!(
            XGCopyTexture2DLinearToTiled(
                comp_pad,
                0,
                0,
                pad_src.as_ptr().cast(),
                padded_pitch,
                pad_tiled.as_mut_ptr().cast(),
                (isize::MAX as u64) + 1,
            ),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            XGCopyTexture2DTiledToLinear(
                comp_pad,
                0,
                0,
                pad_tiled.as_ptr().cast(),
                (isize::MAX as u64) + 1,
                pad_dst.as_mut_ptr().cast(),
                padded_pitch,
            ),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        XGReleaseTextureComputer(comp_pad);
    }
}
