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
