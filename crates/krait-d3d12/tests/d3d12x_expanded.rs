// SPDX-License-Identifier: GPL-3.0-only
use std::ptr;

use krait_abi::{
    KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_MEM_COMMIT, KRAIT_MEM_GRAPHICS, KRAIT_MEM_RELEASE,
    KRAIT_MEM_RESERVE, KRAIT_PAGE_READWRITE, KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS,
};
use krait_d3d12::{
    D3D12XAddRef, D3D12XClearRenderTarget, D3D12XCloseCommandList, D3D12XConfigureVirtualMemory,
    D3D12XCopyBuffer, D3D12XCreateCommandList, D3D12XCreateCommandQueue,
    D3D12XCreateComputePipelineStateSpirv, D3D12XCreateFence,
    D3D12XCreateGraphicsPipelineStateSpirv, D3D12XCreatePlacedResource, D3D12XDispatch,
    D3D12XDrawInstanced, D3D12XExecuteCommandLists, D3D12XFlushCpuCache, D3D12XGetCaps,
    D3D12XGetFenceCompletedValue, D3D12XGetRuntimeStats, D3D12XInsertWaitUntilIdle, D3D12XKickOff,
    D3D12XPresentX, D3D12XQueryInterface, D3D12XRegisterFrameEvents, D3D12XRelease,
    D3D12XResetCommandList, D3D12XResume, D3D12XSetComputeRoot32BitConstants,
    D3D12XSetComputeRootBufferView, D3D12XSetGraphicsRoot32BitConstants,
    D3D12XSetGraphicsRootBufferView, D3D12XSetPipelineState, D3D12XSignalFence, D3D12XSuspend,
    D3D12XUploadTiledTexture, D3D12XWaitForFence, D3D12XWaitFrameEvent, D3D12XWriteBufferImmediate,
    D3D12XboxCreateDevice, KraitD3D12XCaps, KraitGuid, KraitPresentParamsX,
    KraitPresentPlaneParams, KraitResourceDescX, KraitRuntimeStatsSnapshot, KRAIT_D3D12_RES_BUFFER,
    KRAIT_D3D12_RES_TEXTURE2D, KRAIT_E_NOINTERFACE, KRAIT_FRAME_EVENT_PRESENT_COMPLETE,
    KRAIT_IID_ID3D12_DEVICE_X,
};
use krait_xg::{KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_SWIZZLE_LINEAR};
use krait_xmem::{XMemVirtualAlloc, XMemVirtualFree};

#[test]
fn d3d12x_all_exports_null_and_lifecycle_on_vulkan() {
    unsafe {
        // Null-argument checks across exports.
        assert_eq!(
            D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(D3D12XAddRef(ptr::null_mut()), 0);
        assert_eq!(D3D12XRelease(ptr::null_mut()), 0);
        assert_eq!(D3D12XGetFenceCompletedValue(ptr::null_mut()), 0);
        assert_eq!(
            D3D12XGetCaps(ptr::null_mut(), ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XResetCommandList(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XCloseCommandList(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XInsertWaitUntilIdle(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XKickOff(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(D3D12XSuspend(ptr::null_mut()), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XResume(ptr::null_mut()), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            D3D12XGetRuntimeStats(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XCreateComputePipelineStateSpirv(
                ptr::null_mut(),
                ptr::null(),
                0,
                ptr::null(),
                0,
                0,
                ptr::null_mut()
            ),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XCreateGraphicsPipelineStateSpirv(
                ptr::null_mut(),
                ptr::null(),
                0,
                ptr::null(),
                0,
                ptr::null(),
                0,
                0,
                ptr::null_mut()
            ),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        let mut dev = ptr::null_mut();
        assert_eq!(
            D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut dev),
            KRAIT_STATUS_SUCCESS
        );
        assert!(!dev.is_null());

        let mut out_qi = ptr::null_mut();
        let bad_guid = KraitGuid {
            data1: 0xDEAD,
            data2: 0,
            data3: 0,
            data4: [0; 8],
        };
        assert_eq!(
            D3D12XQueryInterface(dev, &bad_guid, &mut out_qi),
            KRAIT_E_NOINTERFACE
        );
        assert_eq!(
            D3D12XQueryInterface(dev, &KRAIT_IID_ID3D12_DEVICE_X, &mut out_qi),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(out_qi, dev);
        assert_eq!(D3D12XRelease(out_qi), 1);

        assert_eq!(D3D12XAddRef(dev), 2);
        assert_eq!(D3D12XRelease(dev), 1);

        let mut caps = KraitD3D12XCaps::default();
        assert_eq!(D3D12XGetCaps(dev, &mut caps), KRAIT_STATUS_SUCCESS);
        assert!(caps.api_version_major >= 1);

        let buf_ptr = XMemVirtualAlloc(
            ptr::null_mut(),
            65_536,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!buf_ptr.is_null());
        let buf_va = buf_ptr as u64;
        assert_eq!(
            D3D12XConfigureVirtualMemory(dev, buf_va, 65_536),
            KRAIT_STATUS_SUCCESS
        );

        let desc_buf = KraitResourceDescX {
            resource_type: KRAIT_D3D12_RES_BUFFER,
            buffer_size: 4096,
            ..Default::default()
        };
        let mut res_a = ptr::null_mut();
        let mut res_b = ptr::null_mut();
        assert_eq!(
            D3D12XCreatePlacedResource(dev, buf_va, &desc_buf, &mut res_a),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XCreatePlacedResource(dev, buf_va + 4096, &desc_buf, &mut res_b),
            KRAIT_STATUS_SUCCESS
        );

        let tex_desc = KraitResourceDescX {
            resource_type: KRAIT_D3D12_RES_TEXTURE2D,
            width: 16,
            height: 16,
            mip_levels: 1,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
            ..Default::default()
        };
        let mut tex = ptr::null_mut();
        assert_eq!(
            D3D12XCreatePlacedResource(dev, buf_va + 8192, &tex_desc, &mut tex),
            KRAIT_STATUS_SUCCESS
        );

        let mut queue = ptr::null_mut();
        let mut list = ptr::null_mut();
        let mut fence = ptr::null_mut();
        assert_eq!(
            D3D12XCreateCommandQueue(dev, &mut queue),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XCreateCommandList(dev, &mut list),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(D3D12XCreateFence(dev, 0, &mut fence), KRAIT_STATUS_SUCCESS);

        // Record command list operations covering every exported command helper.
        let consts = [1u32, 2u32, 3u32, 4u32];
        assert_eq!(
            D3D12XSetComputeRoot32BitConstants(list, 0, 4, consts.as_ptr()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XSetGraphicsRoot32BitConstants(list, 0, 4, consts.as_ptr()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XSetComputeRootBufferView(list, 0, res_a, 0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XSetGraphicsRootBufferView(list, 0, res_a, 0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XWriteBufferImmediate(list, res_a, 0, 0xABCD_1234),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XCopyBuffer(list, res_b, 0, res_a, 0, 64),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(D3D12XFlushCpuCache(list, buf_va, 64), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XInsertWaitUntilIdle(list), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XKickOff(list), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XSuspend(list), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XResume(list), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            D3D12XSetPipelineState(list, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XDispatch(list, 1, 1, 1),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XDrawInstanced(list, 3, 1, 0, 0),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XClearRenderTarget(list, ptr::null_mut(), 0.0, 0.0, 0.0, 1.0),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XUploadTiledTexture(list, ptr::null_mut(), ptr::null(), 0, 0, 0),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        assert_eq!(D3D12XCloseCommandList(list), KRAIT_STATUS_SUCCESS);
        let lists = [list];
        assert_eq!(
            D3D12XExecuteCommandLists(queue, 1, lists.as_ptr()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(D3D12XSignalFence(queue, fence, 42), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            D3D12XWaitForFence(fence, 42, 5_000_000_000),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(D3D12XGetFenceCompletedValue(fence), 42);
        assert_eq!(D3D12XResetCommandList(list), KRAIT_STATUS_SUCCESS);

        // Frame events & present.
        assert_eq!(D3D12XRegisterFrameEvents(queue, 60), KRAIT_STATUS_SUCCESS);
        let mut pp = KraitPresentParamsX {
            plane_count: 1,
            swap_interval: 0,
            has_hdr_metadata: 0,
            reserved: 0,
            hdr: Default::default(),
            planes: [KraitPresentPlaneParams::default(); 2],
        };
        pp.planes[0].resource = tex;
        pp.planes[0].src_width = 16;
        pp.planes[0].src_height = 16;
        assert_eq!(D3D12XPresentX(queue, &pp), KRAIT_STATUS_SUCCESS);
        let mut frame_idx = 0u64;
        let mut frame_ts = 0u64;
        assert_eq!(
            D3D12XWaitFrameEvent(
                queue,
                KRAIT_FRAME_EVENT_PRESENT_COMPLETE,
                &mut frame_idx,
                &mut frame_ts
            ),
            KRAIT_STATUS_SUCCESS
        );

        let mut stats = KraitRuntimeStatsSnapshot::default();
        assert_eq!(D3D12XGetRuntimeStats(&mut stats), KRAIT_STATUS_SUCCESS);
        assert!(stats.frames_presented >= 1);

        // Cleanup.
        D3D12XRelease(fence);
        D3D12XRelease(list);
        D3D12XRelease(queue);
        D3D12XRelease(tex);
        D3D12XRelease(res_b);
        D3D12XRelease(res_a);
        D3D12XRelease(dev);
        assert_eq!(XMemVirtualFree(buf_ptr, 0, KRAIT_MEM_RELEASE), 1);
    }
}

#[test]
fn d3d12x_hardening_regressions() {
    use krait_d3d12::{as_fence, DeviceState};
    use krait_xg::{KRAIT_XG_FMT_BC7_UNORM, KRAIT_XG_FMT_D32_FLOAT};

    let state = DeviceState::initialize(0, KRAIT_CONSOLE_DEVICE_SERIES_X).expect("vulkan device");
    // Cross-thread Condvar wakeup for D3D12FenceXProxy::wait_for_value.
    let fence_obj = std::sync::Arc::new(krait_d3d12::D3D12FenceXProxy::new(
        std::sync::Arc::clone(&state),
        0,
    ));
    assert!(!fence_obj.wait_for_value(5, 10_000_000));
    assert_eq!(fence_obj.get_completed_value(), 0);
    let f_sig = std::sync::Arc::clone(&fence_obj);
    let waiter = std::thread::spawn(move || f_sig.wait_for_value(5, 5_000_000_000));
    std::thread::sleep(std::time::Duration::from_millis(15));
    fence_obj.mark_completed(5);
    assert!(waiter.join().unwrap());
    assert_eq!(fence_obj.get_completed_value(), 5);
    drop(fence_obj);
    drop(state);

    unsafe {
        let mut dev = ptr::null_mut();
        assert_eq!(
            D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut dev),
            KRAIT_STATUS_SUCCESS
        );
        let buf_ptr = XMemVirtualAlloc(
            ptr::null_mut(),
            512 * 1024,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!buf_ptr.is_null());
        let buf_va = buf_ptr as u64;
        assert_eq!(
            D3D12XConfigureVirtualMemory(dev, buf_va, 512 * 1024),
            KRAIT_STATUS_SUCCESS
        );

        // BC7 and D32 placed textures create cleanly with format-appropriate usage and aspects.
        let bc7_desc = KraitResourceDescX {
            resource_type: KRAIT_D3D12_RES_TEXTURE2D,
            width: 16,
            height: 16,
            mip_levels: 1,
            format: KRAIT_XG_FMT_BC7_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
            ..Default::default()
        };
        let mut bc7_tex = ptr::null_mut();
        assert_eq!(
            D3D12XCreatePlacedResource(dev, buf_va, &bc7_desc, &mut bc7_tex),
            KRAIT_STATUS_SUCCESS
        );
        let d32_desc = KraitResourceDescX {
            resource_type: KRAIT_D3D12_RES_TEXTURE2D,
            width: 16,
            height: 16,
            mip_levels: 1,
            format: KRAIT_XG_FMT_D32_FLOAT,
            swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
            ..Default::default()
        };
        let mut d32_tex = ptr::null_mut();
        assert_eq!(
            D3D12XCreatePlacedResource(dev, buf_va + 65_536, &d32_desc, &mut d32_tex),
            KRAIT_STATUS_SUCCESS
        );
        let rgba_desc = KraitResourceDescX {
            resource_type: KRAIT_D3D12_RES_TEXTURE2D,
            width: 8,
            height: 8,
            mip_levels: 1,
            format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
            ..Default::default()
        };
        let mut rgba_tex = ptr::null_mut();
        assert_eq!(
            D3D12XCreatePlacedResource(dev, buf_va + 131_072, &rgba_desc, &mut rgba_tex),
            KRAIT_STATUS_SUCCESS
        );

        let buf_desc = KraitResourceDescX {
            resource_type: KRAIT_D3D12_RES_BUFFER,
            buffer_size: 4096,
            ..Default::default()
        };
        let mut buf_res = ptr::null_mut();
        assert_eq!(
            D3D12XCreatePlacedResource(dev, buf_va + 196_608, &buf_desc, &mut buf_res),
            KRAIT_STATUS_SUCCESS
        );

        let mut list = ptr::null_mut();
        let mut queue = ptr::null_mut();
        let mut fence = ptr::null_mut();
        assert_eq!(
            D3D12XCreateCommandList(dev, &mut list),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XCreateCommandQueue(dev, &mut queue),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(D3D12XCreateFence(dev, 0, &mut fence), KRAIT_STATUS_SUCCESS);

        // Clearing depth/BC targets is rejected.
        assert_eq!(
            D3D12XClearRenderTarget(list, bc7_tex, 0.0, 0.0, 0.0, 1.0),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XClearRenderTarget(list, d32_tex, 1.0, 0.0, 0.0, 1.0),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        // Same-buffer non-overlapping copy succeeds; OOB copy/write are rejected.
        assert_eq!(
            D3D12XCopyBuffer(list, buf_res, 256, buf_res, 0, 64),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            D3D12XCopyBuffer(list, buf_res, 4090, buf_res, 0, 64),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            D3D12XWriteBufferImmediate(list, buf_res, 4096, 1),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        // Unsignaled fence wait times out without forging completed value.
        assert_eq!(
            D3D12XWaitForFence(fence, 99, 5_000_000),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(as_fence(fence).unwrap().get_completed_value(), 0);

        // Duplicate command list handle is rejected.
        assert_eq!(D3D12XCloseCommandList(list), KRAIT_STATUS_SUCCESS);
        let dup_lists = [list, list];
        assert_eq!(
            D3D12XExecuteCommandLists(queue, 2, dup_lists.as_ptr()),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        // Reset clears bound PSO.
        let dummy_comp_spv = [
            0x0723_0203u32,
            0x0001_0600,
            0x0008_000B,
            0x0000_0006,
            0x0000_0000,
            0x0002_0011,
            0x0000_0001,
            0x0003_000E,
            0x0000_0000,
            0x0000_0001,
            0x0005_000F,
            0x0000_0005,
            0x0000_0004,
            0x6E69_616D,
            0x0000_0000,
            0x0006_0010,
            0x0000_0004,
            0x0000_0011,
            0x0000_0001,
            0x0000_0001,
            0x0000_0001,
            0x0002_0013,
            0x0000_0002,
            0x0003_0021,
            0x0000_0003,
            0x0000_0002,
            0x0005_0036,
            0x0000_0002,
            0x0000_0004,
            0x0000_0000,
            0x0000_0003,
            0x0002_00F8,
            0x0000_0005,
            0x0001_00FD,
            0x0001_0038,
        ];
        let mut pso = ptr::null_mut();
        assert_eq!(
            D3D12XCreateComputePipelineStateSpirv(
                dev,
                dummy_comp_spv.as_ptr(),
                dummy_comp_spv.len() as u64,
                c"main".as_ptr(),
                0,
                0,
                &mut pso
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(D3D12XResetCommandList(list), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XSetPipelineState(list, pso), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XResetCommandList(list), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            D3D12XDispatch(list, 1, 1, 1),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        // Over 300 consecutive presents succeed without exhausting present_pool (max_sets=256).
        let mut pp = KraitPresentParamsX {
            plane_count: 1,
            swap_interval: 0,
            has_hdr_metadata: 0,
            reserved: 0,
            hdr: Default::default(),
            planes: [KraitPresentPlaneParams::default(); 2],
        };
        pp.planes[0].resource = rgba_tex;
        pp.planes[0].src_width = 8;
        pp.planes[0].src_height = 8;
        for _ in 0..270 {
            assert_eq!(D3D12XPresentX(queue, &pp), KRAIT_STATUS_SUCCESS);
        }

        // Over 300 compute dispatches in a single open command list grow descriptor pools cleanly.
        let buf_comp_spv = [
            0x0723_0203u32,
            0x0001_0600,
            0x0008_000B,
            0x0000_000B,
            0x0000_0000,
            0x0002_0011,
            0x0000_0001,
            0x0003_000E,
            0x0000_0000,
            0x0000_0001,
            0x0006_000F,
            0x0000_0005,
            0x0000_0004,
            0x6E69_616D,
            0x0000_0000,
            0x0000_0009,
            0x0006_0010,
            0x0000_0004,
            0x0000_0011,
            0x0000_0001,
            0x0000_0001,
            0x0000_0001,
            0x0003_0047,
            0x0000_0007,
            0x0000_0002,
            0x0004_0047,
            0x0000_0009,
            0x0000_0021,
            0x0000_0000,
            0x0004_0047,
            0x0000_0009,
            0x0000_0022,
            0x0000_0000,
            0x0005_0048,
            0x0000_0007,
            0x0000_0000,
            0x0000_0023,
            0x0000_0000,
            0x0004_0047,
            0x0000_0006,
            0x0000_0006,
            0x0000_0004,
            0x0002_0013,
            0x0000_0002,
            0x0003_0021,
            0x0000_0003,
            0x0000_0002,
            0x0004_0015,
            0x0000_0005,
            0x0000_0020,
            0x0000_0000,
            0x0003_001D,
            0x0000_0006,
            0x0000_0005,
            0x0003_001E,
            0x0000_0007,
            0x0000_0006,
            0x0004_0020,
            0x0000_0008,
            0x0000_000C,
            0x0000_0007,
            0x0004_003B,
            0x0000_0008,
            0x0000_0009,
            0x0000_000C,
            0x0005_0036,
            0x0000_0002,
            0x0000_0004,
            0x0000_0000,
            0x0000_0003,
            0x0002_00F8,
            0x0000_000A,
            0x0001_00FD,
            0x0001_0038,
        ];
        let mut buf_pso = ptr::null_mut();
        assert_eq!(
            D3D12XCreateComputePipelineStateSpirv(
                dev,
                buf_comp_spv.as_ptr(),
                buf_comp_spv.len() as u64,
                c"main".as_ptr(),
                1,
                0,
                &mut buf_pso,
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(D3D12XResetCommandList(list), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XSetPipelineState(list, buf_pso), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            D3D12XSetComputeRootBufferView(list, 0, buf_res, 0),
            KRAIT_STATUS_SUCCESS
        );
        for _ in 0..300 {
            assert_eq!(D3D12XDispatch(list, 1, 1, 1), KRAIT_STATUS_SUCCESS);
        }
        assert_eq!(D3D12XCloseCommandList(list), KRAIT_STATUS_SUCCESS);
        let one = [list];
        assert_eq!(
            D3D12XExecuteCommandLists(queue, 1, one.as_ptr()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            krait_d3d12::as_device(dev)
                .unwrap()
                .state
                .validation_error_count(),
            0
        );
        D3D12XRelease(buf_pso);

        // Truncated tiled texture upload is rejected cleanly.
        assert_eq!(D3D12XResetCommandList(list), KRAIT_STATUS_SUCCESS);
        let tiny_tiled = [0u8; 4];
        assert_eq!(
            D3D12XUploadTiledTexture(
                list,
                rgba_tex,
                tiny_tiled.as_ptr().cast(),
                tiny_tiled.len() as u64,
                0,
                0,
            ),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        // Over 70 GPU detile dispatches in a single command buffer allocate growable descriptor pools.
        {
            let dev_proxy = krait_d3d12::as_device(dev).unwrap();
            let xg_desc = krait_xg::KraitXgTexture2DDesc {
                width: 8,
                height: 8,
                array_size: 1,
                mip_levels: 1,
                format: KRAIT_XG_FMT_R8G8B8A8_UNORM,
                swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
                bind_flags: 0,
                sample_count: 1,
            };
            let xg_layout = krait_xg::AddrLibGfx10::compute_surface_layout(
                &xg_desc,
                KRAIT_CONSOLE_DEVICE_SERIES_X,
            )
            .unwrap();
            let bsize = xg_layout.total_size_bytes.max(256);
            let bci = ash::vk::BufferCreateInfo::default()
                .size(bsize)
                .usage(ash::vk::BufferUsageFlags::STORAGE_BUFFER);
            let b1 = dev_proxy.state.device.create_buffer(&bci, None).unwrap();
            let b2 = dev_proxy.state.device.create_buffer(&bci, None).unwrap();
            let req = dev_proxy.state.device.get_buffer_memory_requirements(b1);
            let mt = dev_proxy
                .state
                .find_memory_type(
                    req.memory_type_bits,
                    ash::vk::MemoryPropertyFlags::HOST_VISIBLE,
                )
                .unwrap();
            let mai = ash::vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(mt);
            let m1 = dev_proxy.state.device.allocate_memory(&mai, None).unwrap();
            let m2 = dev_proxy.state.device.allocate_memory(&mai, None).unwrap();
            dev_proxy
                .state
                .device
                .bind_buffer_memory(b1, m1, 0)
                .unwrap();
            dev_proxy
                .state
                .device
                .bind_buffer_memory(b2, m2, 0)
                .unwrap();
            assert!(dev_proxy.state.run_immediate(|cmd| {
                let mut det = dev_proxy.state.gpu_detiler.lock().unwrap();
                for _ in 0..72 {
                    assert!(det.record_convert(
                        cmd,
                        b1,
                        0,
                        bsize,
                        b2,
                        0,
                        bsize,
                        &xg_desc,
                        &xg_layout,
                        0,
                        0,
                        8 * 4,
                        false,
                    ));
                }
            }));
            dev_proxy.state.device.destroy_buffer(b1, None);
            dev_proxy.state.device.destroy_buffer(b2, None);
            dev_proxy.state.device.free_memory(m1, None);
            dev_proxy.state.device.free_memory(m2, None);
        }

        // PIX label trampoline stays safe after command list close & release.
        krait_d3d12::device::pix_label_trampoline(1, c"AfterRelease".as_ptr(), 0xFF00_00FF);
        krait_d3d12::device::pix_label_trampoline(2, ptr::null(), 0);

        // Concurrent fence signal and completion polling never observe out-of-order values.
        let mut poll_fence = ptr::null_mut();
        assert_eq!(
            D3D12XCreateFence(dev, 0, &mut poll_fence),
            KRAIT_STATUS_SUCCESS
        );
        let fence_addr = poll_fence as usize;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_r = std::sync::Arc::clone(&stop);
        let poller = std::thread::spawn(move || {
            let mut last = 0u64;
            while !stop_r.load(std::sync::atomic::Ordering::Acquire) {
                let v = D3D12XGetFenceCompletedValue(fence_addr as *mut _);
                assert!(v >= last, "fence moved backwards: {v} < {last}");
                last = v;
            }
        });
        for v in 1..=20u64 {
            assert_eq!(
                D3D12XSignalFence(queue, poll_fence, v),
                KRAIT_STATUS_SUCCESS
            );
            assert!(D3D12XGetFenceCompletedValue(poll_fence) >= v);
        }
        stop.store(true, std::sync::atomic::Ordering::Release);
        poller.join().unwrap();
        D3D12XRelease(poll_fence);

        D3D12XRelease(pso);
        D3D12XRelease(fence);
        D3D12XRelease(queue);
        D3D12XRelease(list);
        D3D12XRelease(buf_res);
        D3D12XRelease(rgba_tex);
        D3D12XRelease(d32_tex);
        D3D12XRelease(bc7_tex);
        D3D12XRelease(dev);
        assert_eq!(XMemVirtualFree(buf_ptr, 0, KRAIT_MEM_RELEASE), 1);
    }
}
