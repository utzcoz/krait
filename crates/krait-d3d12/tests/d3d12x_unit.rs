// SPDX-License-Identifier: GPL-3.0-only

use ash::vk;
use krait_abi::{
    KRAIT_CONSOLE_DEVICE_SERIES_S, KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_MEM_COMMIT,
    KRAIT_MEM_GRAPHICS, KRAIT_MEM_RELEASE, KRAIT_MEM_RESERVE, KRAIT_PAGE_READWRITE,
    KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS,
};
use krait_d3d12::{
    as_device, as_queue, as_resource, build_vk_hdr_metadata, D3D12XAttachWsiSurface,
    D3D12XCloseCommandList, D3D12XConfigureVirtualMemory, D3D12XCreateCommandList,
    D3D12XCreateCommandQueue, D3D12XCreateComputePipelineStateSpirv, D3D12XCreateFence,
    D3D12XCreatePlacedResource, D3D12XDetachWsiSurface, D3D12XDispatch, D3D12XExecuteCommandLists,
    D3D12XGetCaps, D3D12XGetFenceCompletedValue, D3D12XGetWsiPresentCount, D3D12XPresentX,
    D3D12XQueryInterface, D3D12XRegisterFrameEvents, D3D12XRelease, D3D12XResetCommandList,
    D3D12XSetComputeRoot32BitConstants, D3D12XSetComputeRootBufferView, D3D12XSetPipelineState,
    D3D12XSignalFence, D3D12XUploadTiledTexture, D3D12XWaitFrameEvent, D3D12XWriteBufferImmediate,
    D3D12XboxCreateDevice, KraitD3D12CommandQueueXHandle, KraitD3D12DeviceXHandle, KraitD3D12XCaps,
    KraitGuid, KraitHdr10Metadata, KraitPresentParamsX, KraitResourceDescX, UmaMemoryManager,
    UmaTier, KRAIT_D3D12_RES_BUFFER, KRAIT_D3D12_RES_TEXTURE2D, KRAIT_E_NOINTERFACE,
    KRAIT_FRAME_EVENT_PRESENT_COMPLETE, KRAIT_FRAME_EVENT_VSYNC, KRAIT_IID_ID3D12_DEVICE_X,
};
use krait_kernelx::krait_kernelx_init_from_env;
use krait_telemetry::{PIXBeginEvent, PIXEndEvent};
use krait_xg::{
    AddrLibGfx10, KraitXgFormatInfo, KraitXgTexture2DDesc, KraitXgTexture3DDesc,
    KraitXgTextureLayout, XGComputeTexture2DLayout, XGComputeTexture3DLayout,
    XGCopyTexture2DLinearToTiled, XGCopyTexture2DTiledToLinear, XGCopyTexture3DLinearToTiled,
    XGCopyTexture3DTiledToLinear, XGCreateTexture2DComputer, XGCreateTexture3DComputer,
    XGGetFormatInfo, XGReleaseTextureComputer, XGSuggestSwizzleMode, KRAIT_XG_BIND_DISPLAY,
    KRAIT_XG_BIND_RENDER_TARGET, KRAIT_XG_BIND_SHADER_RESOURCE, KRAIT_XG_FMT_BC1_UNORM,
    KRAIT_XG_FMT_BC2_UNORM, KRAIT_XG_FMT_BC3_UNORM, KRAIT_XG_FMT_BC7_UNORM,
    KRAIT_XG_FMT_D24_UNORM_S8_UINT, KRAIT_XG_FMT_D32_FLOAT, KRAIT_XG_FMT_R10G10B10A2_UNORM,
    KRAIT_XG_FMT_R11G11B10_FLOAT, KRAIT_XG_FMT_R16G16B16A16_FLOAT, KRAIT_XG_FMT_R8G8B8A8_UNORM,
    KRAIT_XG_FMT_R8_UNORM, KRAIT_XG_SWIZZLE_4KB_D, KRAIT_XG_SWIZZLE_4KB_S,
    KRAIT_XG_SWIZZLE_4KB_S_X, KRAIT_XG_SWIZZLE_64KB_D, KRAIT_XG_SWIZZLE_64KB_D_T,
    KRAIT_XG_SWIZZLE_64KB_D_X, KRAIT_XG_SWIZZLE_64KB_R_X, KRAIT_XG_SWIZZLE_64KB_S,
    KRAIT_XG_SWIZZLE_64KB_S_T, KRAIT_XG_SWIZZLE_64KB_S_X, KRAIT_XG_SWIZZLE_LINEAR,
};
use krait_xmem::{UmaRegionRegistry, XMemVirtualAlloc, XMemVirtualFree};
use sha2::{Digest, Sha256};
use std::ffi::c_void;
use std::ptr;

fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn test_xg_round_trip_all_modes() {
    let modes = [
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
    let formats = [
        KRAIT_XG_FMT_R8_UNORM,
        KRAIT_XG_FMT_R8G8B8A8_UNORM,
        KRAIT_XG_FMT_R16G16B16A16_FLOAT,
        KRAIT_XG_FMT_BC1_UNORM,
        KRAIT_XG_FMT_BC3_UNORM,
        KRAIT_XG_FMT_BC7_UNORM,
    ];
    let profiles = [KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_CONSOLE_DEVICE_SERIES_S];

    unsafe {
        for &prof in &profiles {
            for &fmt in &formats {
                let mut fi = KraitXgFormatInfo::default();
                assert_eq!(XGGetFormatInfo(fmt, &mut fi), KRAIT_STATUS_SUCCESS);

                for &mode in &modes {
                    let desc = KraitXgTexture2DDesc {
                        width: 73,
                        height: 55,
                        array_size: 2,
                        mip_levels: 4,
                        format: fmt,
                        swizzle_mode: mode,
                        bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
                        sample_count: 1,
                    };
                    let mut comp = ptr::null_mut();
                    assert_eq!(
                        XGCreateTexture2DComputer(&desc, prof, &mut comp),
                        KRAIT_STATUS_SUCCESS
                    );
                    let mut layout = KraitXgTextureLayout::default();
                    assert_eq!(
                        XGComputeTexture2DLayout(comp, &mut layout),
                        KRAIT_STATUS_SUCCESS
                    );
                    assert!(layout.total_size_bytes > 0);

                    let mut tiled = vec![0xAAu8; layout.total_size_bytes as usize];
                    for mip in 0..desc.mip_levels {
                        let m = &layout.mips[mip as usize];
                        let row_bytes = m.width_elements * fi.bytes_per_element;
                        let mut src = vec![0u8; row_bytes as usize * m.height_elements as usize];
                        for (i, b) in src.iter_mut().enumerate() {
                            *b = ((i as u32)
                                .wrapping_mul(37)
                                .wrapping_add(mip * 13)
                                .wrapping_add(mode * 7)
                                .wrapping_add(prof)
                                & 0xFF) as u8;
                        }
                        assert_eq!(
                            XGCopyTexture2DLinearToTiled(
                                comp,
                                mip,
                                1,
                                src.as_ptr().cast(),
                                row_bytes,
                                tiled.as_mut_ptr().cast(),
                                tiled.len() as u64,
                            ),
                            KRAIT_STATUS_SUCCESS
                        );
                        let mut roundtrip = vec![0u8; src.len()];
                        assert_eq!(
                            XGCopyTexture2DTiledToLinear(
                                comp,
                                mip,
                                1,
                                tiled.as_ptr().cast(),
                                tiled.len() as u64,
                                roundtrip.as_mut_ptr().cast(),
                                row_bytes,
                            ),
                            KRAIT_STATUS_SUCCESS
                        );
                        assert_eq!(roundtrip, src);
                    }
                    XGReleaseTextureComputer(comp);
                }
            }
        }

        assert_eq!(
            XGSuggestSwizzleMode(KRAIT_XG_FMT_BC7_UNORM, KRAIT_XG_BIND_SHADER_RESOURCE, 1),
            KRAIT_XG_SWIZZLE_64KB_S_X
        );
        assert_eq!(
            XGSuggestSwizzleMode(KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_BIND_DISPLAY, 1),
            KRAIT_XG_SWIZZLE_64KB_D_X
        );
        assert_eq!(
            XGSuggestSwizzleMode(KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_BIND_RENDER_TARGET, 1),
            KRAIT_XG_SWIZZLE_64KB_R_X
        );

        let tp = AddrLibGfx10::compute_tile_params(
            KRAIT_XG_SWIZZLE_64KB_R_X,
            4,
            KRAIT_CONSOLE_DEVICE_SERIES_X,
        )
        .unwrap();
        let lut = AddrLibGfx10::build_swizzle_lut(&tp);
        for y in 0..tp.tile_height_elements {
            for x in 0..tp.tile_width_elements {
                assert_eq!(
                    lut.ox[x as usize] ^ lut.oy[y as usize],
                    AddrLibGfx10::compute_swizzled_elem_index(&tp, x, y, 0, 0, 0)
                );
            }
        }

        let mut df = KraitXgFormatInfo::default();
        assert_eq!(
            XGGetFormatInfo(KRAIT_XG_FMT_BC2_UNORM, &mut df),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(df.bytes_per_element, 16);
        assert_eq!(
            XGGetFormatInfo(KRAIT_XG_FMT_D32_FLOAT, &mut df),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(df.bytes_per_element, 4);
        assert_eq!(
            XGGetFormatInfo(KRAIT_XG_FMT_D24_UNORM_S8_UINT, &mut df),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(df.bytes_per_element, 4);
        assert_eq!(
            XGGetFormatInfo(KRAIT_XG_FMT_R10G10B10A2_UNORM, &mut df),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(df.bytes_per_element, 4);
        assert_eq!(
            XGGetFormatInfo(KRAIT_XG_FMT_R11G11B10_FLOAT, &mut df),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(df.bytes_per_element, 4);

        let d3 = KraitXgTexture3DDesc {
            width: 32,
            height: 32,
            depth: 4,
            mip_levels: 2,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_64KB_S_X,
            bind_flags: 0,
            reserved: 0,
        };
        let mut c3 = ptr::null_mut();
        assert_eq!(
            XGCreateTexture3DComputer(&d3, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut c3),
            KRAIT_STATUS_SUCCESS
        );
        let mut l3 = KraitXgTextureLayout::default();
        assert_eq!(XGComputeTexture3DLayout(c3, &mut l3), KRAIT_STATUS_SUCCESS);
        assert_eq!(l3.array_size, 4);
        let mut vol_tiled = vec![0u8; l3.total_size_bytes as usize];
        let slice_in = vec![0x5Au8; 32 * 32 * 4];
        let mut slice_out = vec![0u8; 32 * 32 * 4];
        assert_eq!(
            XGCopyTexture3DLinearToTiled(
                c3,
                0,
                2,
                slice_in.as_ptr().cast(),
                32 * 4,
                vol_tiled.as_mut_ptr().cast(),
                vol_tiled.len() as u64,
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            XGCopyTexture3DTiledToLinear(
                c3,
                0,
                2,
                vol_tiled.as_ptr().cast(),
                vol_tiled.len() as u64,
                slice_out.as_mut_ptr().cast(),
                32 * 4,
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(slice_out, slice_in);
        XGReleaseTextureComputer(c3);
    }
    println!("[OK] xg_xs linear<->tiled round-trip (all modes, LUTs, 3D textures, new formats)");
}

fn test_xg_gpu_detile_parity(dev: &krait_d3d12::D3D12DeviceXProxy) {
    assert!(dev.state.gpu_detiler.lock().unwrap().is_ready());
    let desc = KraitXgTexture2DDesc {
        width: 256,
        height: 256,
        array_size: 1,
        mip_levels: 1,
        format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
        swizzle_mode: KRAIT_XG_SWIZZLE_64KB_R_X,
        bind_flags: KRAIT_XG_BIND_SHADER_RESOURCE,
        sample_count: 1,
    };
    let layout =
        AddrLibGfx10::compute_surface_layout(&desc, KRAIT_CONSOLE_DEVICE_SERIES_X).unwrap();
    let row_bytes = 256u32 * 4;
    let linear_bytes = u64::from(row_bytes) * 256;
    assert!(linear_bytes >= AddrLibGfx10::GPU_DETILE_THRESHOLD_BYTES);

    let mut linear_src = vec![0u8; linear_bytes as usize];
    for y in 0..256u32 {
        for x in 0..256u32 {
            let off = ((y * 256 + x) * 4) as usize;
            linear_src[off] = x as u8;
            linear_src[off + 1] = y as u8;
            linear_src[off + 2] = (x ^ y) as u8;
            linear_src[off + 3] = 255;
        }
    }
    let mut tiled = vec![0u8; layout.total_size_bytes as usize];
    assert!(AddrLibGfx10::copy_linear_to_tiled_cpu(
        &desc,
        &layout,
        0,
        0,
        &linear_src,
        row_bytes,
        &mut tiled,
    ));

    let make_host_buf = |sz: u64| unsafe {
        let bci = vk::BufferCreateInfo::default()
            .size(sz)
            .usage(vk::BufferUsageFlags::STORAGE_BUFFER);
        let buf = dev.state.device.create_buffer(&bci, None).unwrap();
        let req = dev.state.device.get_buffer_memory_requirements(buf);
        let mt = dev
            .state
            .find_memory_type(
                req.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )
            .unwrap();
        let mai = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mt);
        let mem = dev.state.device.allocate_memory(&mai, None).unwrap();
        dev.state.device.bind_buffer_memory(buf, mem, 0).unwrap();
        let mapped = dev
            .state
            .device
            .map_memory(mem, 0, sz, vk::MemoryMapFlags::empty())
            .unwrap()
            .cast::<u8>();
        (buf, mem, mapped)
    };

    let (src_buf, src_mem, src_ptr) = make_host_buf(tiled.len() as u64);
    let (dst_buf, dst_mem, dst_ptr) = make_host_buf(linear_bytes);
    unsafe {
        ptr::copy_nonoverlapping(tiled.as_ptr(), src_ptr, tiled.len());
        ptr::write_bytes(dst_ptr, 0, linear_bytes as usize);
    }

    assert!(dev.state.run_immediate(|cmd| {
        assert!(dev.state.gpu_detiler.lock().unwrap().record_convert(
            cmd,
            src_buf,
            0,
            tiled.len() as u64,
            dst_buf,
            0,
            linear_bytes,
            &desc,
            &layout,
            0,
            0,
            row_bytes,
            false,
        ));
    }));

    let dst_slice = unsafe { core::slice::from_raw_parts(dst_ptr, linear_bytes as usize) };
    assert_eq!(dst_slice, linear_src.as_slice());

    unsafe {
        dev.state.device.unmap_memory(src_mem);
        dev.state.device.unmap_memory(dst_mem);
        dev.state.device.destroy_buffer(src_buf, None);
        dev.state.device.destroy_buffer(dst_buf, None);
        dev.state.device.free_memory(src_mem, None);
        dev.state.device.free_memory(dst_mem, None);
    }
    println!("[OK] xg_xs GPU Vulkan compute detile matches CPU bit-for-bit (256x256 SW_64KB_R_X)");
}

fn test_uma_tier2_dirty_tracking_and_readback() {
    std::env::set_var("KRAIT_UMA_MODE", "tier2");
    std::env::set_var("KRAIT_UMA_TRACKER", "mprotect");
    UmaMemoryManager::reset_signal_fault_count();

    unsafe {
        let mut dev_h = ptr::null_mut();
        assert_eq!(
            D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut dev_h),
            KRAIT_STATUS_SUCCESS
        );
        let mut caps = KraitD3D12XCaps::default();
        assert_eq!(D3D12XGetCaps(dev_h, &mut caps), KRAIT_STATUS_SUCCESS);
        assert_eq!(caps.uma_tier, UmaTier::Tier2ShadowDirty as u32);

        let uma_mem = XMemVirtualAlloc(
            ptr::null_mut(),
            256 * 1024,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!uma_mem.is_null());
        let va = uma_mem as u64;
        let words = uma_mem.cast::<u32>();
        words.write(0x1122_3344);

        assert_eq!(
            D3D12XConfigureVirtualMemory(dev_h, va, 256 * 1024),
            KRAIT_STATUS_SUCCESS
        );

        let bd = KraitResourceDescX {
            resource_type: KRAIT_D3D12_RES_BUFFER,
            buffer_size: 4096,
            ..KraitResourceDescX::default()
        };
        let mut res_a = ptr::null_mut();
        let mut res_b = ptr::null_mut();
        assert_eq!(
            D3D12XCreatePlacedResource(dev_h, va, &bd, &mut res_a),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XCreatePlacedResource(dev_h, va, &bd, &mut res_b),
            KRAIT_STATUS_SUCCESS
        );
        assert!(as_resource(res_b).unwrap().aliased);

        let mut q = ptr::null_mut();
        let mut cl = ptr::null_mut();
        let mut fence = ptr::null_mut();
        assert_eq!(
            D3D12XCreateCommandQueue(dev_h, &mut q),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XCreateCommandList(dev_h, &mut cl),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XCreateFence(dev_h, 0, &mut fence),
            KRAIT_STATUS_SUCCESS
        );

        // First submit uploads initial pages and write-protects the region.
        assert_eq!(D3D12XCloseCommandList(cl), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XExecuteCommandLists(q, 1, &cl), KRAIT_STATUS_SUCCESS);

        // Trigger a real SIGSEGV dirty-page write fault.
        let faults_before = UmaMemoryManager::signal_fault_count();
        words.write(0xCAFE_BABE);
        let faults_after = UmaMemoryManager::signal_fault_count();
        assert!(faults_after > faults_before);

        // Record WriteBufferImmediate to offset 16 and verify GPU->CPU readback.
        assert_eq!(D3D12XResetCommandList(cl), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            D3D12XWriteBufferImmediate(cl, res_a, 16, 0xDEAD_BEEF),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(D3D12XCloseCommandList(cl), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XExecuteCommandLists(q, 1, &cl), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XSignalFence(q, fence, 1), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XGetFenceCompletedValue(fence), 1);

        let dev = as_device(dev_h).unwrap();
        assert!(dev.state.uma_manager.readback_gpu_to_host(va, 32));
        assert_eq!(words.read(), 0xCAFE_BABE);
        assert_eq!(words.add(4).read(), 0xDEAD_BEEF);

        // Verify mark_cpu_range_writable_before_kernel_io keeps writes fault-free.
        let faults_pre_io = UmaMemoryManager::signal_fault_count();
        assert!(UmaRegionRegistry::instance()
            .mark_cpu_range_writable_before_kernel_io(va + 65536, 4096));
        words.add(65536 / 4).write(0x55AA_55AA);
        assert_eq!(UmaMemoryManager::signal_fault_count(), faults_pre_io);

        // Test PresentX with an XG_XS SW_64KB_R_X tiled texture and golden SHA-256 readback.
        const W: u32 = 64;
        const H: u32 = 64;
        let td = KraitResourceDescX {
            resource_type: KRAIT_D3D12_RES_TEXTURE2D,
            width: W,
            height: H,
            mip_levels: 1,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_64KB_R_X,
            ..KraitResourceDescX::default()
        };
        let mut tex = ptr::null_mut();
        assert_eq!(
            D3D12XCreatePlacedResource(dev_h, va + 65536, &td, &mut tex),
            KRAIT_STATUS_SUCCESS
        );

        let xgd = KraitXgTexture2DDesc {
            width: W,
            height: H,
            array_size: 1,
            mip_levels: 1,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_64KB_R_X,
            bind_flags: 0,
            sample_count: 1,
        };
        let mut comp = ptr::null_mut();
        assert_eq!(
            XGCreateTexture2DComputer(&xgd, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut comp),
            KRAIT_STATUS_SUCCESS
        );
        let mut tl = KraitXgTextureLayout::default();
        assert_eq!(
            XGComputeTexture2DLayout(comp, &mut tl),
            KRAIT_STATUS_SUCCESS
        );

        let mut linear_tex = vec![0u8; (W * H * 4) as usize];
        for y in 0..H {
            for x in 0..W {
                let o = ((y * W + x) * 4) as usize;
                linear_tex[o] = if x < 32 { 255 } else { 0 };
                linear_tex[o + 1] = if y < 32 { 255 } else { 0 };
                linear_tex[o + 2] = 64;
                linear_tex[o + 3] = 255;
            }
        }
        let mut tiled_tex = vec![0u8; tl.total_size_bytes as usize];
        assert_eq!(
            XGCopyTexture2DLinearToTiled(
                comp,
                0,
                0,
                linear_tex.as_ptr().cast(),
                W * 4,
                tiled_tex.as_mut_ptr().cast(),
                tiled_tex.len() as u64,
            ),
            KRAIT_STATUS_SUCCESS
        );
        XGReleaseTextureComputer(comp);

        assert_eq!(D3D12XResetCommandList(cl), KRAIT_STATUS_SUCCESS);
        PIXBeginEvent(cl, 0xFF00_FF00, c"SmokeUpload".as_ptr());
        assert_eq!(
            D3D12XUploadTiledTexture(
                cl,
                tex,
                tiled_tex.as_ptr().cast(),
                tiled_tex.len() as u64,
                0,
                0
            ),
            KRAIT_STATUS_SUCCESS
        );
        PIXEndEvent(cl);
        assert_eq!(D3D12XCloseCommandList(cl), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XExecuteCommandLists(q, 1, &cl), KRAIT_STATUS_SUCCESS);

        assert_eq!(D3D12XRegisterFrameEvents(q, 60), KRAIT_STATUS_SUCCESS);
        let mut pp = KraitPresentParamsX {
            plane_count: 1,
            swap_interval: 0,
            has_hdr_metadata: 1,
            ..KraitPresentParamsX::default()
        };
        pp.hdr.max_mastering_luminance = 1000;
        pp.planes[0].resource = tex;
        pp.planes[0].src_width = W;
        pp.planes[0].src_height = H;
        pp.planes[0].tint = [1.0, 1.0, 1.0, 1.0];
        assert_eq!(D3D12XPresentX(q, &pp), KRAIT_STATUS_SUCCESS);

        let mut frame_idx = 0u64;
        let mut ts_ns = 0u64;
        assert_eq!(
            D3D12XWaitFrameEvent(
                q,
                KRAIT_FRAME_EVENT_PRESENT_COMPLETE,
                &mut frame_idx,
                &mut ts_ns
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert!(frame_idx == 1 && ts_ns > 0);

        let (fb, fb_w, fb_h) = as_queue(q).unwrap().readback_presented_frame().unwrap();
        assert_eq!(fb_w, W);
        assert_eq!(fb_h, H);
        assert_eq!(fb.len(), (W * H * 4) as usize);
        assert_eq!(&fb[0..4], &[255, 255, 64, 255]);
        let br = (((H - 1) * W + (W - 1)) * 4) as usize;
        assert_eq!(&fb[br..br + 4], &[0, 0, 64, 255]);
        println!(
            "[OK] PresentX golden framebuffer sha256={}",
            sha256_hex(&fb)
        );

        // Verify QueryInterface valid and unknown GUID behavior.
        let mut qi_out: *mut c_void = ptr::null_mut();
        assert_eq!(
            D3D12XQueryInterface(dev_h, &KRAIT_IID_ID3D12_DEVICE_X, &mut qi_out),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(qi_out, dev_h);
        D3D12XRelease(qi_out);
        let unknown_iid = KraitGuid {
            data1: 0x1111_1111,
            data2: 0x2222,
            data3: 0x3333,
            data4: [4, 5, 6, 7, 8, 9, 10, 11],
        };
        assert_eq!(
            D3D12XQueryInterface(dev_h, &unknown_iid, &mut qi_out),
            KRAIT_E_NOINTERFACE
        );

        // Verify VSync frame pacing env mode returns monotonic timestamp.
        std::env::set_var("KRAIT_FRAME_PACING", "1");
        let mut paced_idx = 0u64;
        let mut paced_ts = 0u64;
        assert_eq!(
            D3D12XWaitFrameEvent(q, KRAIT_FRAME_EVENT_VSYNC, &mut paced_idx, &mut paced_ts),
            KRAIT_STATUS_SUCCESS
        );
        assert!(paced_ts >= ts_ns);
        std::env::remove_var("KRAIT_FRAME_PACING");

        // Verify D3D12X PSO creation, inline root constants, root buffer view, and Dispatch.
        const K_PUSH_ADD_SPV: [u32; 192] = [
            0x0723_0203,
            0x0001_0600,
            0x0008_000b,
            0x0000_001b,
            0x0000_0000,
            0x0002_0011,
            0x0000_0001,
            0x0006_000b,
            0x0000_0001,
            0x4c53_4c47,
            0x6474_732e,
            0x3035_342e,
            0x0000_0000,
            0x0003_000e,
            0x0000_0000,
            0x0000_0001,
            0x0007_000f,
            0x0000_0005,
            0x0000_0004,
            0x6e69_616d,
            0x0000_0000,
            0x0000_000a,
            0x0000_000f,
            0x0006_0010,
            0x0000_0004,
            0x0000_0011,
            0x0000_0001,
            0x0000_0001,
            0x0000_0001,
            0x0003_0003,
            0x0000_0002,
            0x0000_01c2,
            0x0004_0005,
            0x0000_0004,
            0x6e69_616d,
            0x0000_0000,
            0x0003_0005,
            0x0000_0008,
            0x0066_7542,
            0x0005_0006,
            0x0000_0008,
            0x0000_0000,
            0x6174_6164,
            0x0000_0000,
            0x0003_0005,
            0x0000_000a,
            0x0000_0000,
            0x0003_0005,
            0x0000_000d,
            0x0000_4350,
            0x0005_0006,
            0x0000_000d,
            0x0000_0000,
            0x5f64_6461,
            0x006c_6176,
            0x0003_0005,
            0x0000_000f,
            0x0000_6370,
            0x0004_0047,
            0x0000_0007,
            0x0000_0006,
            0x0000_0004,
            0x0003_0047,
            0x0000_0008,
            0x0000_0002,
            0x0005_0048,
            0x0000_0008,
            0x0000_0000,
            0x0000_0023,
            0x0000_0000,
            0x0004_0047,
            0x0000_000a,
            0x0000_0021,
            0x0000_0000,
            0x0004_0047,
            0x0000_000a,
            0x0000_0022,
            0x0000_0000,
            0x0003_0047,
            0x0000_000d,
            0x0000_0002,
            0x0005_0048,
            0x0000_000d,
            0x0000_0000,
            0x0000_0023,
            0x0000_0000,
            0x0002_0013,
            0x0000_0002,
            0x0003_0021,
            0x0000_0003,
            0x0000_0002,
            0x0004_0015,
            0x0000_0006,
            0x0000_0020,
            0x0000_0000,
            0x0003_001d,
            0x0000_0007,
            0x0000_0006,
            0x0003_001e,
            0x0000_0008,
            0x0000_0007,
            0x0004_0020,
            0x0000_0009,
            0x0000_000c,
            0x0000_0008,
            0x0004_003b,
            0x0000_0009,
            0x0000_000a,
            0x0000_000c,
            0x0004_0015,
            0x0000_000b,
            0x0000_0020,
            0x0000_0001,
            0x0004_002b,
            0x0000_000b,
            0x0000_000c,
            0x0000_0000,
            0x0003_001e,
            0x0000_000d,
            0x0000_0006,
            0x0004_0020,
            0x0000_000e,
            0x0000_0009,
            0x0000_000d,
            0x0004_003b,
            0x0000_000e,
            0x0000_000f,
            0x0000_0009,
            0x0004_0020,
            0x0000_0010,
            0x0000_0009,
            0x0000_0006,
            0x0004_0020,
            0x0000_0013,
            0x0000_000c,
            0x0000_0006,
            0x0004_0017,
            0x0000_0018,
            0x0000_0006,
            0x0000_0003,
            0x0004_002b,
            0x0000_0006,
            0x0000_0019,
            0x0000_0001,
            0x0006_002c,
            0x0000_0018,
            0x0000_001a,
            0x0000_0019,
            0x0000_0019,
            0x0000_0019,
            0x0005_0036,
            0x0000_0002,
            0x0000_0004,
            0x0000_0000,
            0x0000_0003,
            0x0002_00f8,
            0x0000_0005,
            0x0005_0041,
            0x0000_0010,
            0x0000_0011,
            0x0000_000f,
            0x0000_000c,
            0x0004_003d,
            0x0000_0006,
            0x0000_0012,
            0x0000_0011,
            0x0006_0041,
            0x0000_0013,
            0x0000_0014,
            0x0000_000a,
            0x0000_000c,
            0x0000_000c,
            0x0004_003d,
            0x0000_0006,
            0x0000_0015,
            0x0000_0014,
            0x0005_0080,
            0x0000_0006,
            0x0000_0016,
            0x0000_0015,
            0x0000_0012,
            0x0006_0041,
            0x0000_0013,
            0x0000_0017,
            0x0000_000a,
            0x0000_000c,
            0x0000_000c,
            0x0003_003e,
            0x0000_0017,
            0x0000_0016,
            0x0001_00fd,
            0x0001_0038,
        ];
        let mut pso = ptr::null_mut();
        assert_eq!(
            D3D12XCreateComputePipelineStateSpirv(
                dev_h,
                K_PUSH_ADD_SPV.as_ptr(),
                K_PUSH_ADD_SPV.len() as u64,
                c"main".as_ptr(),
                1,
                4,
                &mut pso,
            ),
            KRAIT_STATUS_SUCCESS
        );
        words.write(100);
        assert_eq!(D3D12XResetCommandList(cl), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XSetPipelineState(cl, pso), KRAIT_STATUS_SUCCESS);
        let add_val = 23u32;
        assert_eq!(
            D3D12XSetComputeRoot32BitConstants(cl, 0, 1, &add_val),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XSetComputeRootBufferView(cl, 0, res_a, 0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(D3D12XDispatch(cl, 1, 1, 1), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XCloseCommandList(cl), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XExecuteCommandLists(q, 1, &cl), KRAIT_STATUS_SUCCESS);
        assert!(dev.state.uma_manager.readback_gpu_to_host(va, 16));
        assert_eq!(words.read(), 123);
        D3D12XRelease(pso);
        println!("[OK] D3D12X PSO, inline root constants, root buffer view, and Dispatch verified");

        assert_eq!(dev.state.validation_error_count(), 0);

        test_xg_gpu_detile_parity(dev);

        D3D12XRelease(tex);
        D3D12XRelease(res_b);
        D3D12XRelease(res_a);
        D3D12XRelease(fence);
        D3D12XRelease(cl);
        D3D12XRelease(q);
        D3D12XRelease(dev_h);
        XMemVirtualFree(uma_mem, 0, KRAIT_MEM_RELEASE);
    }
    std::env::remove_var("KRAIT_UMA_MODE");
    std::env::remove_var("KRAIT_UMA_TRACKER");
    println!(
        "[OK] UMA Tier 2 SIGSEGV dirty tracking, WriteBufferImmediate, aliasing, and ReadbackGpuToHost"
    );
}

#[test]
fn d3d12x_unit_suite() {
    unsafe {
        krait_kernelx_init_from_env();
    }
    test_xg_round_trip_all_modes();
    test_uma_tier2_dirty_tracking_and_readback();
}

#[test]
fn d3d12x_hdr_metadata_conversion_and_wsi_null_guard() {
    let hdr = KraitHdr10Metadata {
        red_primary: [34000, 16000],
        green_primary: [13250, 34500],
        blue_primary: [7500, 3000],
        white_point: [15635, 16450],
        max_mastering_luminance: 1000,
        min_mastering_luminance: 500,
        max_content_light_level: 1000,
        max_frame_average_light_level: 400,
    };
    let vk_meta = build_vk_hdr_metadata(&hdr);
    assert!((vk_meta.display_primary_red.x - 0.68).abs() < 1e-4);
    assert!((vk_meta.display_primary_green.y - 0.69).abs() < 1e-4);
    assert!((vk_meta.white_point.x - 0.3127).abs() < 1e-4);
    assert!((vk_meta.max_luminance - 1000.0).abs() < 1e-4);
    assert!((vk_meta.min_luminance - 0.05).abs() < 1e-4);
    assert!((vk_meta.max_content_light_level - 1000.0).abs() < 1e-4);
    assert!((vk_meta.max_frame_average_light_level - 400.0).abs() < 1e-4);

    unsafe {
        krait_kernelx_init_from_env();
        let mut dev_h: KraitD3D12DeviceXHandle = ptr::null_mut();
        assert_eq!(
            D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut dev_h),
            KRAIT_STATUS_SUCCESS
        );
        let mut q: KraitD3D12CommandQueueXHandle = ptr::null_mut();
        assert_eq!(
            D3D12XCreateCommandQueue(dev_h, &mut q),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(D3D12XAttachWsiSurface(q, 0), KRAIT_STATUS_INVALID_PARAMETER);
        let mut count = 99u64;
        assert_eq!(
            D3D12XGetWsiPresentCount(q, &mut count),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(count, 0);
        assert_eq!(D3D12XDetachWsiSurface(q), KRAIT_STATUS_SUCCESS);
        D3D12XRelease(q);
        D3D12XRelease(dev_h);
    }
}
