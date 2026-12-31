// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::{c_void, CString};
use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::sync::Mutex;

use ash::vk;
use krait_abi::{
    KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_MEM_COMMIT, KRAIT_MEM_GRAPHICS, KRAIT_MEM_RELEASE,
    KRAIT_MEM_RESERVE, KRAIT_PAGE_READONLY, KRAIT_PAGE_READWRITE, KRAIT_STATUS_INVALID_PARAMETER,
    KRAIT_STATUS_SUCCESS,
};
use krait_d3d12::{
    ComObject, ComProxyInner, D3D12XCreateFence, D3D12XCreatePlacedResource,
    D3D12XGetFenceCompletedValue, D3D12XRelease, D3D12XboxCreateDevice, KraitD3D12DeviceXHandle,
    KraitD3D12FenceXHandle, KraitD3D12ResourceXHandle, KraitResourceDescX,
    KRAIT_D3D12_RES_TEXTURE2D,
};
use krait_dstorage::*;
use krait_kernelx::krait_kernelx_init_from_env;
use krait_xg::{
    AddrLibGfx10, KraitXgFormatInfo, KraitXgTexture2DDesc, XGGetFormatInfo, KRAIT_XG_FMT_BC1_UNORM,
    KRAIT_XG_FMT_BC3_UNORM, KRAIT_XG_FMT_BC4_UNORM, KRAIT_XG_FMT_BC5_UNORM, KRAIT_XG_FMT_BC6H_UF16,
    KRAIT_XG_FMT_BC7_UNORM, KRAIT_XG_SWIZZLE_64KB_S_X, KRAIT_XG_SWIZZLE_LINEAR,
};
use krait_xmem::{UmaRegionRegistry, XMemVirtualAlloc, XMemVirtualFree, XMemVirtualProtect};

static TEST_SERIAL: Mutex<()> = Mutex::new(());

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("krait_ds_rs_{tag}_{}", std::process::id()));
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

fn write_file(path: &PathBuf, bytes: &[u8]) {
    fs::write(path, bytes).expect("write test file");
}

fn path_cstr(path: &std::path::Path) -> CString {
    CString::new(path.to_str().expect("utf8 path")).expect("cstring")
}

struct TestEnv {
    dev_h: KraitD3D12DeviceXHandle,
    factory: KraitDStorageFactoryHandle,
    q_lo: KraitDStorageQueueHandle,
    q_rt: KraitDStorageQueueHandle,
    status: KraitDStorageStatusArrayHandle,
    fence: KraitD3D12FenceXHandle,
}

impl TestEnv {
    unsafe fn new() -> Self {
        krait_kernelx_init_from_env();
        let mut dev_h: KraitD3D12DeviceXHandle = ptr::null_mut();
        assert_eq!(
            D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, &mut dev_h),
            KRAIT_STATUS_SUCCESS
        );
        let mut factory: KraitDStorageFactoryHandle = ptr::null_mut();
        assert_eq!(DStorageGetFactory(&mut factory), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            DStorageSetStagingBufferSize(factory, 16 * 1024 * 1024),
            KRAIT_STATUS_SUCCESS
        );
        let mut q_lo: KraitDStorageQueueHandle = ptr::null_mut();
        let mut q_rt: KraitDStorageQueueHandle = ptr::null_mut();
        assert_eq!(
            DStorageCreateQueue(factory, KRAIT_DSTORAGE_PRIORITY_LOW, dev_h, &mut q_lo),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageCreateQueue(factory, KRAIT_DSTORAGE_PRIORITY_REALTIME, dev_h, &mut q_rt),
            KRAIT_STATUS_SUCCESS
        );
        let mut status: KraitDStorageStatusArrayHandle = ptr::null_mut();
        assert_eq!(
            DStorageCreateStatusArray(factory, 4, &mut status),
            KRAIT_STATUS_SUCCESS
        );
        let mut fence: KraitD3D12FenceXHandle = ptr::null_mut();
        assert_eq!(
            D3D12XCreateFence(dev_h, 0, &mut fence),
            KRAIT_STATUS_SUCCESS
        );
        Self {
            dev_h,
            factory,
            q_lo,
            q_rt,
            status,
            fence,
        }
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        unsafe {
            D3D12XRelease(self.fence);
            DStorageReleaseStatusArray(self.status);
            DStorageReleaseQueue(self.q_rt);
            DStorageReleaseQueue(self.q_lo);
            DStorageReleaseFactory(self.factory);
            D3D12XRelease(self.dev_h);
        }
    }
}

fn make_raw_payload(len: usize) -> Vec<u8> {
    (0..len).map(|i| ((i * 19 + 7) & 0xFF) as u8).collect()
}

#[test]
fn raw_uma_read_priority_cancel_zlib_fence_and_pre_io_hook() {
    let _guard = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("raw_uma");
    let raw_payload = make_raw_payload(8192);
    let raw_path = tmp.path.join("raw.bin");
    write_file(&raw_path, &raw_payload);
    let zlib_blob = dstorage_zlib_compress(&raw_payload).expect("zlib compress");
    let zlib_path = tmp.path.join("zlib.bin");
    write_file(&zlib_path, &zlib_blob);

    unsafe {
        let env = TestEnv::new();
        let mut raw_file: KraitDStorageFileHandle = ptr::null_mut();
        let mut zlib_file: KraitDStorageFileHandle = ptr::null_mut();
        let raw_c = path_cstr(&raw_path);
        let zlib_c = path_cstr(&zlib_path);
        assert_eq!(
            DStorageOpenFile(env.factory, raw_c.as_ptr(), &mut raw_file),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageOpenFile(env.factory, zlib_c.as_ptr(), &mut zlib_file),
            KRAIT_STATUS_SUCCESS
        );

        let uma_dst = XMemVirtualAlloc(
            ptr::null_mut(),
            65_536,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!uma_dst.is_null());
        let mut old_prot = 0u32;
        assert_eq!(
            XMemVirtualProtect(uma_dst, 65_536, KRAIT_PAGE_READONLY, &mut old_prot),
            1
        );

        let mut zlib_out = vec![0u8; raw_payload.len()];
        let mut cancel_out = vec![0xCCu8; raw_payload.len()];

        let req_lo = KraitDStorageRequest {
            file: raw_file,
            file_size: raw_payload.len() as u32,
            compression: KRAIT_DSTORAGE_COMPRESSION_NONE,
            dst_buffer: uma_dst,
            dst_size: raw_payload.len() as u32,
            cancellation_tag: 0x10,
            ..Default::default()
        };
        let req_cancel = KraitDStorageRequest {
            dst_buffer: cancel_out.as_mut_ptr().cast::<c_void>(),
            cancellation_tag: 0xDEAD,
            ..req_lo
        };
        let req_rt = KraitDStorageRequest {
            file: zlib_file,
            file_size: zlib_blob.len() as u32,
            compression: KRAIT_DSTORAGE_COMPRESSION_ZLIB,
            dst_buffer: zlib_out.as_mut_ptr().cast::<c_void>(),
            dst_size: zlib_out.len() as u32,
            cancellation_tag: 0x20,
            ..Default::default()
        };

        dstorage_reset_execution_order();
        assert_eq!(
            DStorageEnqueueRequest(env.q_lo, &req_lo),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageEnqueueRequest(env.q_lo, &req_cancel),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageEnqueueRequest(env.q_rt, &req_rt),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageEnqueueStatus(env.q_rt, env.status, 0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageEnqueueSignal(env.q_rt, env.fence, 7),
            KRAIT_STATUS_SUCCESS
        );
        DStorageCancelRequestsWithTag(env.q_lo, 0xFFFF, 0xDEAD);
        DStorageSubmit(env.q_rt);

        assert_eq!(DStorageIsComplete(env.status, 0), 1);
        assert_eq!(DStorageGetHResult(env.status, 0), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XGetFenceCompletedValue(env.fence), 7);
        let uma_slice = std::slice::from_raw_parts(uma_dst.cast::<u8>(), raw_payload.len());
        assert_eq!(uma_slice, raw_payload.as_slice());
        assert_eq!(zlib_out, raw_payload);
        assert_eq!(cancel_out[0], 0xCC);
        assert_eq!(dstorage_get_execution_order(), vec![0x20, 0x10]);

        let snap = UmaRegionRegistry::instance()
            .lookup(uma_dst as u64)
            .expect("UMA snapshot");
        assert!(snap.pre_io_writable_count >= 1);

        XMemVirtualFree(uma_dst, 0, KRAIT_MEM_RELEASE);
        DStorageCloseFile(zlib_file);
        DStorageCloseFile(raw_file);
    }
}

#[test]
fn bcpack_gpu_vulkan_compute_parity_across_all_bc_formats() {
    let _guard = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("bcpack_all");
    let bc_formats = [
        KRAIT_XG_FMT_BC1_UNORM,
        KRAIT_XG_FMT_BC3_UNORM,
        KRAIT_XG_FMT_BC4_UNORM,
        KRAIT_XG_FMT_BC5_UNORM,
        KRAIT_XG_FMT_BC6H_UF16,
        KRAIT_XG_FMT_BC7_UNORM,
    ];

    unsafe {
        let env = TestEnv::new();
        for fmt in bc_formats {
            let mut fi = KraitXgFormatInfo::default();
            assert_eq!(XGGetFormatInfo(fmt, &mut fi), KRAIT_STATUS_SUCCESS);
            const W: u32 = 64;
            const H: u32 = 64;
            let raw_sz = ((W / 4) * (H / 4) * fi.bytes_per_element) as usize;
            let raw_bc: Vec<u8> = (0..raw_sz)
                .map(|i| ((i as u32 * 13 + fmt * 29) & 0xFF) as u8)
                .collect();

            let packet = bcpack_encode(fmt, W, H, &raw_bc).expect("bcpack encode");
            let cpu_dec = bcpack_decode_cpu(&packet).expect("bcpack cpu decode");
            assert_eq!(cpu_dec, raw_bc);

            let bp_path = tmp.path.join(format!("bc_{fmt}.bcpk"));
            write_file(&bp_path, &packet);
            let bp_c = path_cstr(&bp_path);
            let mut bp_file: KraitDStorageFileHandle = ptr::null_mut();
            assert_eq!(
                DStorageOpenFile(env.factory, bp_c.as_ptr(), &mut bp_file),
                KRAIT_STATUS_SUCCESS
            );

            let mut gpu_dec = vec![0u8; raw_sz];
            let bp_req = KraitDStorageRequest {
                file: bp_file,
                file_size: packet.len() as u32,
                compression: KRAIT_DSTORAGE_COMPRESSION_BCPACK,
                dst_buffer: gpu_dec.as_mut_ptr().cast::<c_void>(),
                dst_size: gpu_dec.len() as u32,
                tex_width: W,
                tex_height: H,
                tex_format: fmt,
                detile_swizzle_mode: KRAIT_XG_SWIZZLE_LINEAR,
                ..Default::default()
            };
            assert_eq!(
                DStorageEnqueueRequest(env.q_rt, &bp_req),
                KRAIT_STATUS_SUCCESS
            );
            DStorageSubmit(env.q_rt);
            assert_eq!(gpu_dec, raw_bc, "mismatch for format {fmt}");
            DStorageCloseFile(bp_file);
        }
    }
}

#[test]
fn chained_bcpack_and_gfx10_detile_compute_pass() {
    let _guard = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("bcpack_detile");
    const W: u32 = 256;
    const H: u32 = 256;

    let xgd = KraitXgTexture2DDesc {
        width: W,
        height: H,
        mip_levels: 1,
        array_size: 1,
        format: KRAIT_XG_FMT_BC7_UNORM,
        swizzle_mode: KRAIT_XG_SWIZZLE_64KB_S_X,
        bind_flags: 0,
        sample_count: 1,
    };
    let layout = AddrLibGfx10::compute_surface_layout(&xgd, KRAIT_CONSOLE_DEVICE_SERIES_X)
        .expect("surface layout");
    let fi = AddrLibGfx10::query_format_info(KRAIT_XG_FMT_BC7_UNORM).expect("format info");
    let row_pitch = layout.mips[0].width_elements * fi.bytes_per_element;
    let linear_bc: Vec<u8> = (0..(row_pitch as usize) * (layout.mips[0].height_elements as usize))
        .map(|i| ((i * 41 + 3) & 0xFF) as u8)
        .collect();
    let mut tiled_bc = vec![0u8; layout.total_size_bytes as usize];
    assert!(AddrLibGfx10::copy_linear_to_tiled_cpu(
        &xgd,
        &layout,
        0,
        0,
        &linear_bc,
        row_pitch,
        &mut tiled_bc
    ));

    let packet = bcpack_encode(KRAIT_XG_FMT_BC7_UNORM, W, H, &tiled_bc).expect("bcpack encode");
    let path = tmp.path.join("bc7_tiled.bcpk");
    write_file(&path, &packet);

    unsafe {
        let env = TestEnv::new();
        let path_c = path_cstr(&path);
        let mut cf: KraitDStorageFileHandle = ptr::null_mut();
        assert_eq!(
            DStorageOpenFile(env.factory, path_c.as_ptr(), &mut cf),
            KRAIT_STATUS_SUCCESS
        );
        let mut out_linear = vec![0u8; tiled_bc.len()];
        let req = KraitDStorageRequest {
            file: cf,
            file_size: packet.len() as u32,
            compression: KRAIT_DSTORAGE_COMPRESSION_BCPACK,
            dst_buffer: out_linear.as_mut_ptr().cast::<c_void>(),
            dst_size: out_linear.len() as u32,
            detile_swizzle_mode: KRAIT_XG_SWIZZLE_64KB_S_X,
            tex_width: W,
            tex_height: H,
            tex_format: KRAIT_XG_FMT_BC7_UNORM,
            ..Default::default()
        };
        assert_eq!(DStorageEnqueueRequest(env.q_rt, &req), KRAIT_STATUS_SUCCESS);
        DStorageSubmit(env.q_rt);
        assert_eq!(&out_linear[..linear_bc.len()], linear_bc.as_slice());
        DStorageCloseFile(cf);
    }
}

#[test]
fn parallel_zlib_worker_pool_batch() {
    let _guard = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("zlib_batch");
    let raw_payload = make_raw_payload(8192);
    let zlib_blob = dstorage_zlib_compress(&raw_payload).expect("zlib compress");
    let zlib_path = tmp.path.join("zlib.bin");
    write_file(&zlib_path, &zlib_blob);

    unsafe {
        let env = TestEnv::new();
        let zlib_c = path_cstr(&zlib_path);
        let mut zlib_file: KraitDStorageFileHandle = ptr::null_mut();
        assert_eq!(
            DStorageOpenFile(env.factory, zlib_c.as_ptr(), &mut zlib_file),
            KRAIT_STATUS_SUCCESS
        );

        let mut outs: Vec<Vec<u8>> = (0..8).map(|_| vec![0u8; raw_payload.len()]).collect();
        dstorage_reset_execution_order();
        for (i, out) in outs.iter_mut().enumerate() {
            let zreq = KraitDStorageRequest {
                file: zlib_file,
                file_size: zlib_blob.len() as u32,
                compression: KRAIT_DSTORAGE_COMPRESSION_ZLIB,
                dst_buffer: out.as_mut_ptr().cast::<c_void>(),
                dst_size: out.len() as u32,
                cancellation_tag: 0x100 + (i as u64),
                ..Default::default()
            };
            assert_eq!(
                DStorageEnqueueRequest(env.q_rt, &zreq),
                KRAIT_STATUS_SUCCESS
            );
        }
        DStorageSubmit(env.q_rt);
        for out in &outs {
            assert_eq!(out, &raw_payload);
        }
        assert!(dstorage_last_parallel_batch_size() >= 2);
        DStorageCloseFile(zlib_file);
    }
}

#[test]
fn bounded_inflight_wave_scheduling_and_priority_aging() {
    let _guard = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("wave_sched");
    let big = vec![0x5Au8; 600 * 1024];
    let big_path = tmp.path.join("big_wave.bin");
    write_file(&big_path, &big);

    unsafe {
        std::env::set_var("KRAIT_DSTORAGE_MAX_INFLIGHT_MB", "1");
        let env = TestEnv::new();
        let mut b_lo: KraitDStorageQueueHandle = ptr::null_mut();
        let mut b_hi: KraitDStorageQueueHandle = ptr::null_mut();
        assert_eq!(
            DStorageCreateQueue(
                env.factory,
                KRAIT_DSTORAGE_PRIORITY_LOW,
                env.dev_h,
                &mut b_lo
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageCreateQueue(
                env.factory,
                KRAIT_DSTORAGE_PRIORITY_HIGH,
                env.dev_h,
                &mut b_hi
            ),
            KRAIT_STATUS_SUCCESS
        );

        let big_c = path_cstr(&big_path);
        let mut big_f: KraitDStorageFileHandle = ptr::null_mut();
        assert_eq!(
            DStorageOpenFile(env.factory, big_c.as_ptr(), &mut big_f),
            KRAIT_STATUS_SUCCESS
        );
        let mut b_outs: Vec<Vec<u8>> = (0..4).map(|_| vec![0u8; big.len()]).collect();
        dstorage_reset_execution_order();
        for (i, out) in b_outs.iter_mut().enumerate() {
            let breq = KraitDStorageRequest {
                file: big_f,
                file_size: big.len() as u32,
                compression: KRAIT_DSTORAGE_COMPRESSION_NONE,
                dst_buffer: out.as_mut_ptr().cast::<c_void>(),
                dst_size: big.len() as u32,
                cancellation_tag: 0x200 + (i as u64),
                ..Default::default()
            };
            let q = if i == 0 { b_lo } else { b_hi };
            assert_eq!(DStorageEnqueueRequest(q, &breq), KRAIT_STATUS_SUCCESS);
        }
        DStorageSubmit(b_hi);
        let border = dstorage_get_execution_order();
        assert_eq!(border.len(), 4);
        assert_eq!(b_outs[0], big);
        assert_eq!(b_outs[3], big);

        DStorageCloseFile(big_f);
        DStorageReleaseQueue(b_hi);
        DStorageReleaseQueue(b_lo);
        std::env::remove_var("KRAIT_DSTORAGE_MAX_INFLIGHT_MB");
    }
}

#[test]
fn direct_bcpack_detile_upload_to_gpu_vk_image_readback() {
    let _guard = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("bcpack_vkimg");
    const W: u32 = 256;
    const H: u32 = 256;

    let xgd = KraitXgTexture2DDesc {
        width: W,
        height: H,
        mip_levels: 1,
        array_size: 1,
        format: KRAIT_XG_FMT_BC7_UNORM,
        swizzle_mode: KRAIT_XG_SWIZZLE_64KB_S_X,
        bind_flags: 0,
        sample_count: 1,
    };
    let layout = AddrLibGfx10::compute_surface_layout(&xgd, KRAIT_CONSOLE_DEVICE_SERIES_X)
        .expect("surface layout");
    let fi = AddrLibGfx10::query_format_info(KRAIT_XG_FMT_BC7_UNORM).expect("format info");
    let row_pitch = layout.mips[0].width_elements * fi.bytes_per_element;
    let linear_bc: Vec<u8> = (0..(row_pitch as usize) * (layout.mips[0].height_elements as usize))
        .map(|i| ((i * 53 + 11) & 0xFF) as u8)
        .collect();
    let mut tiled_bc = vec![0u8; layout.total_size_bytes as usize];
    assert!(AddrLibGfx10::copy_linear_to_tiled_cpu(
        &xgd,
        &layout,
        0,
        0,
        &linear_bc,
        row_pitch,
        &mut tiled_bc
    ));

    let packet = bcpack_encode(KRAIT_XG_FMT_BC7_UNORM, W, H, &tiled_bc).expect("bcpack encode");
    let img_path = tmp.path.join("bc7_gpu_img.bcpk");
    write_file(&img_path, &packet);

    unsafe {
        let env = TestEnv::new();
        let img_c = path_cstr(&img_path);
        let mut img_f: KraitDStorageFileHandle = ptr::null_mut();
        assert_eq!(
            DStorageOpenFile(env.factory, img_c.as_ptr(), &mut img_f),
            KRAIT_STATUS_SUCCESS
        );

        let img_uma = XMemVirtualAlloc(
            ptr::null_mut(),
            layout.total_size_bytes,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!img_uma.is_null());

        let rdesc = KraitResourceDescX {
            resource_type: KRAIT_D3D12_RES_TEXTURE2D,
            width: W,
            height: H,
            mip_levels: 1,
            format: KRAIT_XG_FMT_BC7_UNORM,
            swizzle_mode: KRAIT_XG_SWIZZLE_64KB_S_X,
            ..Default::default()
        };
        let mut gpu_img: KraitD3D12ResourceXHandle = ptr::null_mut();
        assert_eq!(
            D3D12XCreatePlacedResource(env.dev_h, img_uma as u64, &rdesc, &mut gpu_img),
            KRAIT_STATUS_SUCCESS
        );

        let greq = KraitDStorageRequest {
            file: img_f,
            file_size: packet.len() as u32,
            compression: KRAIT_DSTORAGE_COMPRESSION_BCPACK,
            detile_swizzle_mode: KRAIT_XG_SWIZZLE_64KB_S_X,
            tex_width: W,
            tex_height: H,
            tex_format: KRAIT_XG_FMT_BC7_UNORM,
            dst_resource: gpu_img,
            ..Default::default()
        };
        assert_eq!(
            DStorageEnqueueRequest(env.q_rt, &greq),
            KRAIT_STATUS_SUCCESS
        );
        DStorageSubmit(env.q_rt);

        let dev_obj = &*env.dev_h.cast::<ComObject>();
        let dev_state = match &dev_obj.inner {
            ComProxyInner::Device(d) => &d.state,
            _ => panic!("expected device proxy"),
        };
        let img_obj = &*gpu_img.cast::<ComObject>();
        let img_proxy = match &img_obj.inner {
            ComProxyInner::Resource(r) => r,
            _ => panic!("expected resource proxy"),
        };

        let bci = vk::BufferCreateInfo::default()
            .size(linear_bc.len() as u64)
            .usage(vk::BufferUsageFlags::TRANSFER_DST)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let rb_buf = dev_state
            .device
            .create_buffer(&bci, None)
            .expect("create readback buffer");
        let mr = dev_state.device.get_buffer_memory_requirements(rb_buf);
        let mt = dev_state
            .find_memory_type(
                mr.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )
            .expect("find memory type");
        let mai = vk::MemoryAllocateInfo::default()
            .allocation_size(mr.size)
            .memory_type_index(mt);
        let rb_mem = dev_state
            .device
            .allocate_memory(&mai, None)
            .expect("alloc readback memory");
        dev_state
            .device
            .bind_buffer_memory(rb_buf, rb_mem, 0)
            .expect("bind readback");

        assert!(dev_state.run_immediate(|cmd| {
            let barrier = [vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::SHADER_READ)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                .old_layout(img_proxy.current_layout())
                .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(img_proxy.vk_image)
                .subresource_range(
                    vk::ImageSubresourceRange::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .level_count(1)
                        .layer_count(1),
                )];
            dev_state.device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &barrier,
            );
            let region = [vk::BufferImageCopy::default()
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: W,
                    height: H,
                    depth: 1,
                })];
            dev_state.device.cmd_copy_image_to_buffer(
                cmd,
                img_proxy.vk_image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                rb_buf,
                &region,
            );
        }));

        let rb_ptr = dev_state
            .device
            .map_memory(
                rb_mem,
                0,
                linear_bc.len() as u64,
                vk::MemoryMapFlags::empty(),
            )
            .expect("map readback");
        let rb_slice = std::slice::from_raw_parts(rb_ptr.cast::<u8>(), linear_bc.len());
        assert_eq!(rb_slice, linear_bc.as_slice());
        dev_state.device.unmap_memory(rb_mem);
        dev_state.device.destroy_buffer(rb_buf, None);
        dev_state.device.free_memory(rb_mem, None);

        D3D12XRelease(gpu_img);
        XMemVirtualFree(img_uma, 0, KRAIT_MEM_RELEASE);
        DStorageCloseFile(img_f);
    }
}

#[test]
fn gdeflate_multitile_codec_queue_and_config_api_roundtrip() {
    let _guard = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("gdeflate");
    let gd_src: Vec<u8> = (0..150 * 1024)
        .map(|i| ((i * 31 + (i >> 8) * 17) & 0xFF) as u8)
        .collect();
    let gd_comp = dstorage_gdeflate_compress(&gd_src).expect("gdeflate compress");
    assert!(gd_comp.len() > 12 && gd_comp[0] == 0x04 && gd_comp[1] == 0xFB);

    let mut gd_dec = vec![0u8; gd_src.len()];
    assert!(dstorage_gdeflate_decompress(&gd_comp, &mut gd_dec));
    assert_eq!(gd_dec, gd_src);

    let mut bad = gd_comp.clone();
    bad[0] = 0xFF;
    assert!(!dstorage_gdeflate_decompress(&bad, &mut gd_dec));
    assert!(!dstorage_gdeflate_decompress(&gd_comp[..6], &mut gd_dec));
    let trunc = &gd_comp[..gd_comp.len() - 4];
    assert!(!dstorage_gdeflate_decompress(trunc, &mut gd_dec));

    let gd_path = tmp.path.join("gdeflate.bin");
    write_file(&gd_path, &gd_comp);

    unsafe {
        let env = TestEnv::new();
        let gd_c = path_cstr(&gd_path);
        let mut gd_file: KraitDStorageFileHandle = ptr::null_mut();
        assert_eq!(
            DStorageOpenFile(env.factory, gd_c.as_ptr(), &mut gd_file),
            KRAIT_STATUS_SUCCESS
        );

        let mut gd_queue_out = vec![0u8; gd_src.len()];
        let gd_req = KraitDStorageRequest {
            file: gd_file,
            file_size: gd_comp.len() as u32,
            compression: KRAIT_DSTORAGE_COMPRESSION_GDEFLATE,
            dst_buffer: gd_queue_out.as_mut_ptr().cast::<c_void>(),
            dst_size: gd_queue_out.len() as u32,
            cancellation_tag: 0x6D01,
            ..Default::default()
        };
        assert_eq!(
            DStorageEnqueueRequest(env.q_rt, &gd_req),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageEnqueueStatus(env.q_rt, env.status, 1),
            KRAIT_STATUS_SUCCESS
        );
        DStorageSubmit(env.q_rt);
        assert_eq!(DStorageIsComplete(env.status, 1), 1);
        assert_eq!(DStorageGetHResult(env.status, 1), KRAIT_STATUS_SUCCESS);
        assert_eq!(gd_queue_out, gd_src);
        DStorageCloseFile(gd_file);

        let cfg = KraitDStorageConfiguration {
            num_submit_threads: 2,
            num_builtin_cpu_decompression_threads: 4,
            ..Default::default()
        };
        assert_eq!(DStorageSetConfiguration(&cfg), KRAIT_STATUS_SUCCESS);
        assert_eq!(DStorageSetConfiguration1(&cfg), KRAIT_STATUS_SUCCESS);

        let mut codec: KraitDStorageCodecHandle = ptr::null_mut();
        assert_eq!(
            DStorageCreateCompressionCodec(KRAIT_DSTORAGE_COMPRESSION_GDEFLATE, 4, &mut codec),
            KRAIT_STATUS_SUCCESS
        );
        let bound = DStorageCodecCompressBufferBound(codec, gd_src.len() as u64);
        assert!(bound >= gd_src.len() as u64);
        assert_eq!(DStorageCodecCompressBufferBound(codec, u64::MAX), 0);

        let mut cbuf = vec![0u8; bound as usize];
        let mut c_out = 0u64;
        assert_eq!(
            DStorageCodecCompressBuffer(
                codec,
                gd_src.as_ptr().cast::<c_void>(),
                gd_src.len() as u64,
                cbuf.as_mut_ptr().cast::<c_void>(),
                cbuf.len() as u64,
                &mut c_out,
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut dbuf = vec![0u8; gd_src.len()];
        let mut d_out = 0u64;
        assert_eq!(
            DStorageCodecDecompressBuffer(
                codec,
                cbuf.as_ptr().cast::<c_void>(),
                c_out,
                dbuf.as_mut_ptr().cast::<c_void>(),
                dbuf.len() as u64,
                &mut d_out,
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(d_out, gd_src.len() as u64);
        assert_eq!(dbuf, gd_src);
        DStorageReleaseCodec(codec);
    }
}

#[test]
fn bounds_checks_error_clearing_bcpack_corruption_and_barrier_ordering() {
    let _guard = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("bounds_barriers");
    let raw_payload = make_raw_payload(8192);
    let raw_path = tmp.path.join("raw.bin");
    write_file(&raw_path, &raw_payload);

    unsafe {
        let env = TestEnv::new();
        let raw_c = path_cstr(&raw_path);
        let mut raw_file: KraitDStorageFileHandle = ptr::null_mut();
        assert_eq!(
            DStorageOpenFile(env.factory, raw_c.as_ptr(), &mut raw_file),
            KRAIT_STATUS_SUCCESS
        );

        let mut tiny_dst = [0xAAu8; 64];
        let ov_req = KraitDStorageRequest {
            file: raw_file,
            file_size: raw_payload.len() as u32,
            compression: KRAIT_DSTORAGE_COMPRESSION_NONE,
            dst_buffer: tiny_dst.as_mut_ptr().cast::<c_void>(),
            dst_size: tiny_dst.len() as u32,
            cancellation_tag: 0xE001,
            ..Default::default()
        };
        assert_eq!(
            DStorageEnqueueRequest(env.q_rt, &ov_req),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageEnqueueStatus(env.q_rt, env.status, 2),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageEnqueueStatus(env.q_rt, env.status, 99),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        DStorageSubmit(env.q_rt);
        assert_eq!(DStorageIsComplete(env.status, 2), 1);
        assert_eq!(
            DStorageGetHResult(env.status, 2),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        let mut er = KraitDStorageErrorRecord::default();
        DStorageRetrieveErrorRecord(env.q_rt, &mut er);
        assert!(er.status_code == KRAIT_STATUS_INVALID_PARAMETER && er.failed_count >= 1);
        let mut er2 = KraitDStorageErrorRecord::default();
        DStorageRetrieveErrorRecord(env.q_rt, &mut er2);
        assert!(er2.status_code == KRAIT_STATUS_SUCCESS && er2.failed_count == 0);

        let mut ok_dst = vec![0u8; raw_payload.len()];
        let ok_req = KraitDStorageRequest {
            dst_buffer: ok_dst.as_mut_ptr().cast::<c_void>(),
            dst_size: ok_dst.len() as u32,
            ..ov_req
        };
        assert_eq!(
            DStorageEnqueueRequest(env.q_rt, &ok_req),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            DStorageEnqueueStatus(env.q_rt, env.status, 3),
            KRAIT_STATUS_SUCCESS
        );
        DStorageSubmit(env.q_rt);
        assert_eq!(DStorageIsComplete(env.status, 3), 1);
        assert_eq!(DStorageGetHResult(env.status, 3), KRAIT_STATUS_SUCCESS);
        assert_eq!(ok_dst, raw_payload);
        DStorageCloseFile(raw_file);

        // Corrupted BCPack frequency table must be rejected cleanly.
        let raw_bc = vec![0x5Au8; 16 * 16 * 8];
        let mut bad_pkt = bcpack_encode(KRAIT_XG_FMT_BC1_UNORM, 64, 64, &raw_bc).expect("encode");
        let stream_count = u32::from_le_bytes([bad_pkt[28], bad_pkt[29], bad_pkt[30], bad_pkt[31]]);
        let tables_base = 32 + (stream_count as usize) * 20;
        bad_pkt[tables_base] ^= 0x01;
        assert!(bcpack_validate_packet(&bad_pkt).is_err());
        assert!(bcpack_decode_cpu(&bad_pkt).is_err());

        // Status/Signal enqueued after a deferred request must not bypass it.
        std::env::set_var("KRAIT_DSTORAGE_MAX_INFLIGHT_MB", "1");
        let mut bf: KraitDStorageFactoryHandle = ptr::null_mut();
        assert_eq!(DStorageGetFactory(&mut bf), KRAIT_STATUS_SUCCESS);
        let mut bq: KraitDStorageQueueHandle = ptr::null_mut();
        assert_eq!(
            DStorageCreateQueue(bf, KRAIT_DSTORAGE_PRIORITY_NORMAL, env.dev_h, &mut bq),
            KRAIT_STATUS_SUCCESS
        );
        let mut bsa: KraitDStorageStatusArrayHandle = ptr::null_mut();
        assert_eq!(
            DStorageCreateStatusArray(bf, 2, &mut bsa),
            KRAIT_STATUS_SUCCESS
        );
        let mut bfence: KraitD3D12FenceXHandle = ptr::null_mut();
        assert_eq!(
            D3D12XCreateFence(env.dev_h, 0, &mut bfence),
            KRAIT_STATUS_SUCCESS
        );

        let half = vec![0x33u8; 600 * 1024];
        let hpath = tmp.path.join("barrier.bin");
        write_file(&hpath, &half);
        let h_c = path_cstr(&hpath);
        let mut hf: KraitDStorageFileHandle = ptr::null_mut();
        assert_eq!(
            DStorageOpenFile(bf, h_c.as_ptr(), &mut hf),
            KRAIT_STATUS_SUCCESS
        );
        let mut out_a = vec![0u8; half.len()];
        let mut out_b = vec![0u8; half.len()];
        let ra = KraitDStorageRequest {
            file: hf,
            file_size: half.len() as u32,
            compression: KRAIT_DSTORAGE_COMPRESSION_NONE,
            dst_buffer: out_a.as_mut_ptr().cast::<c_void>(),
            dst_size: out_a.len() as u32,
            cancellation_tag: 0xB001,
            ..Default::default()
        };
        let rb = KraitDStorageRequest {
            dst_buffer: out_b.as_mut_ptr().cast::<c_void>(),
            cancellation_tag: 0xB002,
            ..ra
        };

        dstorage_reset_execution_order();
        assert_eq!(DStorageEnqueueRequest(bq, &ra), KRAIT_STATUS_SUCCESS);
        assert_eq!(DStorageEnqueueRequest(bq, &rb), KRAIT_STATUS_SUCCESS);
        assert_eq!(DStorageEnqueueStatus(bq, bsa, 0), KRAIT_STATUS_SUCCESS);
        assert_eq!(DStorageEnqueueSignal(bq, bfence, 42), KRAIT_STATUS_SUCCESS);
        DStorageSubmit(bq);
        assert_eq!(DStorageIsComplete(bsa, 0), 1);
        assert_eq!(DStorageGetHResult(bsa, 0), KRAIT_STATUS_SUCCESS);
        assert_eq!(D3D12XGetFenceCompletedValue(bfence), 42);
        assert_eq!(dstorage_get_execution_order(), vec![0xB001, 0xB002]);

        DStorageCloseFile(hf);
        D3D12XRelease(bfence);
        DStorageReleaseStatusArray(bsa);
        DStorageReleaseQueue(bq);
        DStorageReleaseFactory(bf);
        std::env::remove_var("KRAIT_DSTORAGE_MAX_INFLIGHT_MB");
    }
}
