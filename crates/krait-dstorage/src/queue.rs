// SPDX-License-Identifier: GPL-3.0-only
use std::collections::{HashSet, VecDeque};
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread::{self, JoinHandle};

use ash::vk;
use krait_abi::{
    KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND,
    KRAIT_STATUS_NOT_SUPPORTED, KRAIT_STATUS_SUCCESS,
};
use krait_d3d12::{
    ComObject, ComProxyInner, D3D12FenceXProxy, D3D12ResourceXProxy, DeviceState,
    KraitD3D12DeviceXHandle, KraitD3D12FenceXHandle, KraitRuntimeStats,
};
use krait_xg::{AddrLibGfx10, KraitXgTexture2DDesc, KRAIT_XG_SWIZZLE_LINEAR};
use krait_xmem::UmaRegionRegistry;

use crate::abi::{
    KraitDStorageCodecHandle, KraitDStorageConfiguration, KraitDStorageErrorRecord,
    KraitDStorageFactoryHandle, KraitDStorageFileHandle, KraitDStorageQueueHandle,
    KraitDStorageRequest, KraitDStorageStatusArrayHandle, KRAIT_DSTORAGE_COMPRESSION_BCPACK,
    KRAIT_DSTORAGE_COMPRESSION_GDEFLATE, KRAIT_DSTORAGE_COMPRESSION_NONE,
    KRAIT_DSTORAGE_COMPRESSION_ZLIB, KRAIT_DSTORAGE_PRIORITY_NORMAL,
};
use crate::bcpack::{bcpack_decode_cpu, bcpack_validate_packet, BcpackGpuDecoder};
use crate::codecs::{
    dstorage_gdeflate_compress, dstorage_gdeflate_decompress, dstorage_zlib_compress,
    dstorage_zlib_decompress, gdeflate_expected_uncompressed_len, zlib_compress_bound,
};
use crate::gdeflate::{gdeflate_compress_bound, gdeflate_parse_header, GdeflateGpuDecoder};
use crate::io_uring_backend::IoUringBackend;

fn lock_unpoisoned<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

const MAX_EXEC_ORDER_ENTRIES: usize = 4096;
static EXEC_ORDER: OnceLock<Mutex<VecDeque<u64>>> = OnceLock::new();
static LAST_PARALLEL_BATCH_SIZE: AtomicU32 = AtomicU32::new(0);
static GLOBAL_CONFIG: OnceLock<Mutex<KraitDStorageConfiguration>> = OnceLock::new();

fn exec_order_lock() -> &'static Mutex<VecDeque<u64>> {
    EXEC_ORDER.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn push_exec_order(order: &mut VecDeque<u64>, tag: u64) {
    if order.len() >= MAX_EXEC_ORDER_ENTRIES {
        order.pop_front();
    }
    order.push_back(tag);
}

fn global_config_lock() -> &'static Mutex<KraitDStorageConfiguration> {
    GLOBAL_CONFIG.get_or_init(|| Mutex::new(KraitDStorageConfiguration::default()))
}

pub fn dstorage_reset_execution_order() {
    lock_unpoisoned(exec_order_lock()).clear();
}

pub fn dstorage_get_execution_order() -> Vec<u64> {
    let order = lock_unpoisoned(exec_order_lock());
    order.iter().copied().collect()
}

pub fn dstorage_last_parallel_batch_size() -> u32 {
    LAST_PARALLEL_BATCH_SIZE.load(Ordering::Relaxed)
}

struct RetainedComHandle {
    ptr: *mut c_void,
}

impl Clone for RetainedComHandle {
    fn clone(&self) -> Self {
        if !self.ptr.is_null() {
            unsafe {
                ComObject::add_ref(self.ptr);
            }
        }
        Self { ptr: self.ptr }
    }
}

unsafe impl Send for RetainedComHandle {}
unsafe impl Sync for RetainedComHandle {}

impl RetainedComHandle {
    unsafe fn retain(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            return None;
        }
        ComObject::add_ref(ptr);
        Some(Self { ptr })
    }

    fn as_device_state(&self) -> Option<Arc<DeviceState>> {
        let obj = unsafe { &*self.ptr.cast::<ComObject>() };
        match &obj.inner {
            ComProxyInner::Device(dev) => Some(Arc::clone(&dev.state)),
            _ => None,
        }
    }

    fn as_resource(&self) -> Option<&D3D12ResourceXProxy> {
        let obj = unsafe { &*self.ptr.cast::<ComObject>() };
        match &obj.inner {
            ComProxyInner::Resource(res) => Some(res),
            _ => None,
        }
    }

    fn as_fence(&self) -> Option<&D3D12FenceXProxy> {
        let obj = unsafe { &*self.ptr.cast::<ComObject>() };
        match &obj.inner {
            ComProxyInner::Fence(f) => Some(f),
            _ => None,
        }
    }
}

impl Drop for RetainedComHandle {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                ComObject::release(self.ptr);
            }
        }
    }
}

type WorkerJob = Box<dyn FnOnce() + Send + 'static>;

struct WorkerState {
    tasks: VecDeque<WorkerJob>,
    stopping: bool,
}

struct WorkerPool {
    mu: Arc<Mutex<WorkerState>>,
    cv: Arc<Condvar>,
    threads: Vec<JoinHandle<()>>,
}

impl WorkerPool {
    fn new(num_threads: usize) -> Self {
        let mu = Arc::new(Mutex::new(WorkerState {
            tasks: VecDeque::new(),
            stopping: false,
        }));
        let cv = Arc::new(Condvar::new());
        let mut threads = Vec::with_capacity(num_threads);
        for _ in 0..num_threads {
            let w_mu = Arc::clone(&mu);
            let w_cv = Arc::clone(&cv);
            threads.push(thread::spawn(move || loop {
                let job = {
                    let mut guard = lock_unpoisoned(&w_mu);
                    while !guard.stopping && guard.tasks.is_empty() {
                        guard = w_cv.wait(guard).unwrap_or_else(|e| e.into_inner());
                    }
                    if guard.stopping && guard.tasks.is_empty() {
                        return;
                    }
                    guard.tasks.pop_front()
                };
                if let Some(f) = job {
                    f();
                }
            }));
        }
        Self { mu, cv, threads }
    }

    fn enqueue<F: FnOnce() + Send + 'static>(&self, f: F) {
        let mut guard = lock_unpoisoned(&self.mu);
        guard.tasks.push_back(Box::new(f));
        self.cv.notify_one();
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        {
            let mut guard = lock_unpoisoned(&self.mu);
            guard.stopping = true;
            self.cv.notify_all();
        }
        for th in self.threads.drain(..) {
            let _ = th.join();
        }
    }
}

struct DStorageFile {
    fd: i32,
    direct_fd: i32,
}

impl Drop for DStorageFile {
    fn drop(&mut self) {
        if self.direct_fd >= 0 {
            unsafe {
                libc::close(self.direct_fd);
            }
            self.direct_fd = -1;
        }
        if self.fd >= 0 {
            unsafe {
                libc::close(self.fd);
            }
            self.fd = -1;
        }
    }
}

struct DStorageStatusArray {
    completed: Vec<AtomicI32>,
    results: Vec<AtomicI32>,
}

impl DStorageStatusArray {
    fn new(capacity: u32) -> Self {
        let mut completed = Vec::with_capacity(capacity as usize);
        let mut results = Vec::with_capacity(capacity as usize);
        for _ in 0..capacity {
            completed.push(AtomicI32::new(0));
            results.push(AtomicI32::new(KRAIT_STATUS_SUCCESS));
        }
        Self { completed, results }
    }
}

struct DStorageCodec {
    format: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QueueItemKind {
    Request,
    Status,
    Signal,
}

#[derive(Clone)]
struct QueueItem {
    kind: QueueItemKind,
    effective_priority: i32,
    seq: u64,
    age: u32,
    canceled: bool,
    req: KraitDStorageRequest,
    file_ref: Option<Arc<DStorageFile>>,
    dst_res_ref: Option<RetainedComHandle>,
    status_arr: Option<Arc<DStorageStatusArray>>,
    status_idx: u32,
    fence: Option<RetainedComHandle>,
    fence_val: u64,
}

struct QueueState {
    pending: Vec<QueueItem>,
    last_error: KraitDStorageErrorRecord,
    last_status: i32,
}

struct DStorageQueue {
    factory: Weak<DStorageFactory>,
    priority: i32,
    device_state: Option<Arc<DeviceState>>,
    state: Mutex<QueueState>,
}

struct DStorageFactory {
    staging_bytes: AtomicU32,
    max_inflight_bytes: u64,
    next_seq: AtomicU64,
    io: IoUringBackend,
    workers: WorkerPool,
    queues: Mutex<Vec<Arc<DStorageQueue>>>,
    bcpack_gpu: BcpackGpuDecoder,
    gdeflate_gpu: GdeflateGpuDecoder,
}

impl DStorageFactory {
    fn new() -> Arc<Self> {
        let mut max_inflight = 256u64 * 1024 * 1024;
        if let Ok(env_val) = std::env::var("KRAIT_DSTORAGE_MAX_INFLIGHT_MB") {
            if let Ok(mb) = env_val.trim().parse::<u64>() {
                if mb > 0 {
                    max_inflight = mb.saturating_mul(1024 * 1024);
                }
            }
        }
        Arc::new(Self {
            staging_bytes: AtomicU32::new(64 * 1024 * 1024),
            max_inflight_bytes: max_inflight,
            next_seq: AtomicU64::new(1),
            io: IoUringBackend::new(),
            workers: WorkerPool::new(4),
            queues: Mutex::new(Vec::new()),
            bcpack_gpu: BcpackGpuDecoder::new(),
            gdeflate_gpu: GdeflateGpuDecoder::new(),
        })
    }

    fn ensure_bcpack_gpu(&self, dev_state: &Arc<DeviceState>) -> bool {
        if self.bcpack_gpu.is_for_device(dev_state) {
            return true;
        }
        self.bcpack_gpu.initialize(Arc::clone(dev_state))
    }

    fn ensure_gdeflate_gpu(&self, dev_state: &Arc<DeviceState>) -> bool {
        if self.gdeflate_gpu.is_for_device(dev_state) {
            return true;
        }
        self.gdeflate_gpu.initialize(Arc::clone(dev_state))
    }
}

fn record_buffer_to_image_upload(
    dev_state: &DeviceState,
    cmd: vk::CommandBuffer,
    src_buf: vk::Buffer,
    src_off: vk::DeviceSize,
    res: &D3D12ResourceXProxy,
    width: u32,
    height: u32,
) {
    let dev = &dev_state.device;
    let old_layout = res.current_layout();
    let subresource = vk::ImageSubresourceRange::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .base_mip_level(0)
        .level_count(1)
        .base_array_layer(0)
        .layer_count(1);
    let to_dst = [vk::ImageMemoryBarrier::default()
        .src_access_mask(vk::AccessFlags::empty())
        .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
        .old_layout(old_layout)
        .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(res.vk_image)
        .subresource_range(subresource)];
    let region = [vk::BufferImageCopy::default()
        .buffer_offset(src_off)
        .buffer_row_length(0)
        .buffer_image_height(0)
        .image_subresource(
            vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .mip_level(0)
                .base_array_layer(0)
                .layer_count(1),
        )
        .image_offset(vk::Offset3D::default())
        .image_extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        })];
    let to_srv = [vk::ImageMemoryBarrier::default()
        .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
        .dst_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_READ)
        .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(res.vk_image)
        .subresource_range(subresource)];
    unsafe {
        dev.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &to_dst,
        );
        dev.cmd_copy_buffer_to_image(
            cmd,
            src_buf,
            res.vk_image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &region,
        );
        dev.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::ALL_COMMANDS,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &to_srv,
        );
    }
    res.set_current_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
}

struct StagingBuffer {
    dev_state: Arc<DeviceState>,
    buf: vk::Buffer,
    mem: vk::DeviceMemory,
    ptr: *mut u8,
}

impl StagingBuffer {
    fn create(
        dev_state: &Arc<DeviceState>,
        size: u64,
        usage: vk::BufferUsageFlags,
    ) -> Option<Self> {
        let dev = &dev_state.device;
        let bci = vk::BufferCreateInfo::default()
            .size(size)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let buf = unsafe { dev.create_buffer(&bci, None) }.ok()?;
        let mr = unsafe { dev.get_buffer_memory_requirements(buf) };
        let Some(mt) = dev_state.find_memory_type(
            mr.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        ) else {
            unsafe {
                dev.destroy_buffer(buf, None);
            }
            return None;
        };
        let mai = vk::MemoryAllocateInfo::default()
            .allocation_size(mr.size)
            .memory_type_index(mt);
        let Ok(mem) = (unsafe { dev.allocate_memory(&mai, None) }) else {
            unsafe {
                dev.destroy_buffer(buf, None);
            }
            return None;
        };
        if unsafe { dev.bind_buffer_memory(buf, mem, 0) }.is_err() {
            unsafe {
                dev.destroy_buffer(buf, None);
                dev.free_memory(mem, None);
            }
            return None;
        }
        let Ok(ptr) = (unsafe { dev.map_memory(mem, 0, size, vk::MemoryMapFlags::empty()) }) else {
            unsafe {
                dev.destroy_buffer(buf, None);
                dev.free_memory(mem, None);
            }
            return None;
        };
        if ptr.is_null() {
            unsafe {
                dev.destroy_buffer(buf, None);
                dev.free_memory(mem, None);
            }
            return None;
        }
        Some(Self {
            dev_state: Arc::clone(dev_state),
            buf,
            mem,
            ptr: ptr.cast::<u8>(),
        })
    }
}

impl Drop for StagingBuffer {
    fn drop(&mut self) {
        let dev = &self.dev_state.device;
        unsafe {
            dev.unmap_memory(self.mem);
            dev.destroy_buffer(self.buf, None);
            dev.free_memory(self.mem, None);
        }
    }
}

fn upload_bytes_to_resource(
    dev_state: &Arc<DeviceState>,
    res: &D3D12ResourceXProxy,
    dst_offset: u64,
    data: &[u8],
    tex_w: u32,
    tex_h: u32,
) -> bool {
    if data.is_empty() {
        return false;
    }
    let Some(stg) = StagingBuffer::create(
        dev_state,
        data.len() as u64,
        vk::BufferUsageFlags::TRANSFER_SRC,
    ) else {
        return false;
    };
    unsafe {
        std::ptr::copy_nonoverlapping(data.as_ptr(), stg.ptr, data.len());
    }
    let w = if tex_w > 0 { tex_w } else { res.desc.width };
    let h = if tex_h > 0 { tex_h } else { res.desc.height };
    dev_state.run_immediate(|cmd| {
        if res.vk_image != vk::Image::null() {
            record_buffer_to_image_upload(dev_state, cmd, stg.buf, 0, res, w, h);
        } else if res.vk_buffer != vk::Buffer::null() {
            let copy = [vk::BufferCopy {
                src_offset: 0,
                dst_offset: res.buffer_offset + dst_offset,
                size: data.len() as u64,
            }];
            unsafe {
                dev_state
                    .device
                    .cmd_copy_buffer(cmd, stg.buf, res.vk_buffer, &copy);
            }
        }
    })
}

fn set_error_message(dst: &mut [c_char; 128], msg: &str) {
    dst.fill(0);
    let bytes = msg.as_bytes();
    let n = bytes.len().min(dst.len() - 1);
    for (i, &b) in bytes[..n].iter().enumerate() {
        dst[i] = b as c_char;
    }
}

fn execute_single_request(factory: &DStorageFactory, queue: &DStorageQueue, item: &QueueItem) {
    let req = &item.req;
    let record_err = |code: i32, msg: &str| {
        let mut qst = lock_unpoisoned(&queue.state);
        qst.last_status = code;
        qst.last_error.status_code = code;
        qst.last_error.failed_count = qst.last_error.failed_count.saturating_add(1);
        qst.last_error.last_cancellation_tag = req.cancellation_tag;
        set_error_message(&mut qst.last_error.message, msg);
    };

    let Some(file) = item.file_ref.as_ref() else {
        record_err(
            KRAIT_STATUS_INVALID_PARAMETER,
            "invalid DStorage request parameters",
        );
        return;
    };
    let dst_res = item.dst_res_ref.as_ref().and_then(|h| h.as_resource());
    if file.fd < 0 || (req.dst_buffer.is_null() && dst_res.is_none()) || req.file_size == 0 {
        record_err(
            KRAIT_STATUS_INVALID_PARAMETER,
            "invalid DStorage request parameters",
        );
        return;
    }

    if req.compression == KRAIT_DSTORAGE_COMPRESSION_NONE {
        if let Some(res) = dst_res.filter(|_| req.dst_buffer.is_null()) {
            let mut staging = vec![0u8; req.file_size as usize];
            if let Err(err) = unsafe {
                factory.io.read_at(
                    file.fd,
                    file.direct_fd,
                    req.file_offset,
                    staging.as_mut_ptr(),
                    staging.len(),
                )
            } {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, &err);
                return;
            }
            let Some(dev_state) = queue.device_state.as_ref() else {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                return;
            };
            if !upload_bytes_to_resource(
                dev_state,
                res,
                req.dst_offset,
                &staging,
                req.tex_width,
                req.tex_height,
            ) {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                return;
            }
        } else {
            if req.file_size > req.dst_size {
                record_err(
                    KRAIT_STATUS_INVALID_PARAMETER,
                    "destination buffer too small",
                );
                return;
            }
            if let Err(err) = unsafe {
                factory.io.read_at(
                    file.fd,
                    file.direct_fd,
                    req.file_offset,
                    req.dst_buffer.cast::<u8>(),
                    req.file_size as usize,
                )
            } {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, &err);
                return;
            }
        }
        KraitRuntimeStats::instance().record_dstorage_bytes(req.file_size as u64);
        return;
    }

    let mut compressed = vec![0u8; req.file_size as usize];
    if let Err(err) = unsafe {
        factory.io.read_at(
            file.fd,
            file.direct_fd,
            req.file_offset,
            compressed.as_mut_ptr(),
            compressed.len(),
        )
    } {
        record_err(KRAIT_STATUS_NOT_SUPPORTED, &err);
        return;
    }

    if req.compression == KRAIT_DSTORAGE_COMPRESSION_ZLIB {
        if let Some(res) = dst_res.filter(|_| req.dst_buffer.is_null()) {
            let mut decoded = vec![0u8; req.dst_size as usize];
            if !dstorage_zlib_decompress(&compressed, &mut decoded) {
                record_err(KRAIT_STATUS_INVALID_PARAMETER, "zlib decompression failed");
                return;
            }
            let Some(dev_state) = queue.device_state.as_ref() else {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                return;
            };
            if !upload_bytes_to_resource(
                dev_state,
                res,
                req.dst_offset,
                &decoded,
                req.tex_width,
                req.tex_height,
            ) {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                return;
            }
        } else {
            if (req.dst_size as usize) > isize::MAX as usize {
                record_err(
                    KRAIT_STATUS_INVALID_PARAMETER,
                    "destination buffer too large",
                );
                return;
            }
            UmaRegionRegistry::instance().mark_cpu_range_writable_before_kernel_io(
                req.dst_buffer as u64,
                req.dst_size as u64,
            );
            let dst = unsafe {
                std::slice::from_raw_parts_mut(req.dst_buffer.cast::<u8>(), req.dst_size as usize)
            };
            if !dstorage_zlib_decompress(&compressed, dst) {
                record_err(KRAIT_STATUS_INVALID_PARAMETER, "zlib decompression failed");
                return;
            }
        }
        KraitRuntimeStats::instance().record_dstorage_bytes(req.dst_size as u64);
        return;
    }

    if req.compression == KRAIT_DSTORAGE_COMPRESSION_GDEFLATE {
        let Some(info) = gdeflate_parse_header(&compressed) else {
            record_err(
                KRAIT_STATUS_INVALID_PARAMETER,
                "invalid GDeflate TileStream header",
            );
            return;
        };
        let disable_gpu = lock_unpoisoned(global_config_lock()).disable_gpu_decompression != 0;
        let mut gpu_decoded = false;

        if !disable_gpu && info.num_tiles > 0 && info.uncompressed_len > 0 {
            if let Some(dev_state) = queue.device_state.as_ref() {
                if factory.ensure_gdeflate_gpu(dev_state) {
                    let src_sz = ((compressed.len() + 3) & !3) as u64;
                    let dst_sz = ((info.uncompressed_len as usize + 3) & !3) as u64;
                    let st_sz = (info.num_tiles * 4) as u64;
                    let usage =
                        vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_SRC;
                    if let (Some(s_buf), Some(d_buf), Some(st_buf)) = (
                        StagingBuffer::create(dev_state, src_sz.max(4), usage),
                        StagingBuffer::create(dev_state, dst_sz.max(4), usage),
                        StagingBuffer::create(dev_state, st_sz.max(4), usage),
                    ) {
                        unsafe {
                            std::ptr::write_bytes(s_buf.ptr, 0, src_sz.max(4) as usize);
                            std::ptr::copy_nonoverlapping(
                                compressed.as_ptr(),
                                s_buf.ptr,
                                compressed.len(),
                            );
                            std::ptr::write_bytes(d_buf.ptr, 0, dst_sz.max(4) as usize);
                            std::ptr::write_bytes(st_buf.ptr, 0, st_sz.max(4) as usize);
                        }
                        let mut rec_ok = true;
                        let run_ok = dev_state.run_immediate(|cmd| {
                            if !factory.gdeflate_gpu.record_decode(
                                cmd,
                                s_buf.buf,
                                0,
                                src_sz.max(4),
                                d_buf.buf,
                                0,
                                dst_sz.max(4),
                                st_buf.buf,
                                0,
                                st_sz.max(4),
                                &info,
                            ) {
                                rec_ok = false;
                                return;
                            }
                            if let Some(res) = dst_res.filter(|_| req.dst_buffer.is_null()) {
                                let bmb = [vk::BufferMemoryBarrier::default()
                                    .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                                    .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                                    .buffer(d_buf.buf)
                                    .offset(0)
                                    .size(info.uncompressed_len)];
                                unsafe {
                                    dev_state.device.cmd_pipeline_barrier(
                                        cmd,
                                        vk::PipelineStageFlags::COMPUTE_SHADER,
                                        vk::PipelineStageFlags::TRANSFER,
                                        vk::DependencyFlags::empty(),
                                        &[],
                                        &bmb,
                                        &[],
                                    );
                                }
                                if res.vk_image != vk::Image::null() {
                                    let w = if req.tex_width > 0 {
                                        req.tex_width
                                    } else {
                                        res.desc.width
                                    };
                                    let h = if req.tex_height > 0 {
                                        req.tex_height
                                    } else {
                                        res.desc.height
                                    };
                                    record_buffer_to_image_upload(
                                        dev_state, cmd, d_buf.buf, 0, res, w, h,
                                    );
                                } else if res.vk_buffer != vk::Buffer::null() {
                                    let copy_sz = if req.dst_size > 0 {
                                        (req.dst_size as u64).min(info.uncompressed_len)
                                    } else {
                                        info.uncompressed_len
                                    };
                                    let copy = [vk::BufferCopy {
                                        src_offset: 0,
                                        dst_offset: res.buffer_offset + req.dst_offset,
                                        size: copy_sz,
                                    }];
                                    unsafe {
                                        dev_state.device.cmd_copy_buffer(
                                            cmd,
                                            d_buf.buf,
                                            res.vk_buffer,
                                            &copy,
                                        );
                                    }
                                }
                            }
                        });
                        if run_ok && rec_ok {
                            let st_words = unsafe {
                                std::slice::from_raw_parts(st_buf.ptr.cast::<u32>(), info.num_tiles)
                            };
                            if st_words.iter().all(|&s| s == 0) {
                                if !req.dst_buffer.is_null() {
                                    if (req.dst_size as u64) < info.uncompressed_len {
                                        record_err(
                                            KRAIT_STATUS_INVALID_PARAMETER,
                                            "GDeflate destination buffer too small",
                                        );
                                        factory.gdeflate_gpu.reset_pools();
                                        return;
                                    }
                                    let copy_sz = info.uncompressed_len as usize;
                                    UmaRegionRegistry::instance()
                                        .mark_cpu_range_writable_before_kernel_io(
                                            req.dst_buffer as u64,
                                            copy_sz as u64,
                                        );
                                    unsafe {
                                        std::ptr::copy_nonoverlapping(
                                            d_buf.ptr,
                                            req.dst_buffer.cast::<u8>(),
                                            copy_sz,
                                        );
                                    }
                                }
                                gpu_decoded = true;
                            }
                        }
                        factory.gdeflate_gpu.reset_pools();
                    }
                }
            }
        }

        if !gpu_decoded {
            if let Some(res) = dst_res.filter(|_| req.dst_buffer.is_null()) {
                let mut decoded = vec![0u8; req.dst_size as usize];
                if !dstorage_gdeflate_decompress(&compressed, &mut decoded) {
                    record_err(
                        KRAIT_STATUS_INVALID_PARAMETER,
                        "GDeflate decompression failed",
                    );
                    return;
                }
                let Some(dev_state) = queue.device_state.as_ref() else {
                    record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                    return;
                };
                if !upload_bytes_to_resource(
                    dev_state,
                    res,
                    req.dst_offset,
                    &decoded,
                    req.tex_width,
                    req.tex_height,
                ) {
                    record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                    return;
                }
            } else {
                if (req.dst_size as usize) > isize::MAX as usize {
                    record_err(
                        KRAIT_STATUS_INVALID_PARAMETER,
                        "destination buffer too large",
                    );
                    return;
                }
                UmaRegionRegistry::instance().mark_cpu_range_writable_before_kernel_io(
                    req.dst_buffer as u64,
                    req.dst_size as u64,
                );
                let dst = unsafe {
                    std::slice::from_raw_parts_mut(
                        req.dst_buffer.cast::<u8>(),
                        req.dst_size as usize,
                    )
                };
                if !dstorage_gdeflate_decompress(&compressed, dst) {
                    record_err(
                        KRAIT_STATUS_INVALID_PARAMETER,
                        "GDeflate decompression failed",
                    );
                    return;
                }
            }
        }
        KraitRuntimeStats::instance().record_dstorage_bytes(info.uncompressed_len);
        return;
    }

    if req.compression == KRAIT_DSTORAGE_COMPRESSION_BCPACK {
        let hdr = match bcpack_validate_packet(&compressed) {
            Ok(h) => h,
            Err(err) => {
                record_err(KRAIT_STATUS_INVALID_PARAMETER, &err);
                return;
            }
        };

        let mut decoded = false;
        if let Some(dev_state) = queue.device_state.as_ref() {
            if factory.ensure_bcpack_gpu(dev_state) {
                let src_sz = compressed.len() as u64;
                let raw_sz = hdr.raw_size as u64;
                let usage =
                    vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_SRC;
                if let (Some(s_buf), Some(r_buf)) = (
                    StagingBuffer::create(dev_state, src_sz, usage),
                    StagingBuffer::create(dev_state, raw_sz, usage),
                ) {
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            compressed.as_ptr(),
                            s_buf.ptr,
                            compressed.len(),
                        );
                        std::ptr::write_bytes(r_buf.ptr, 0, hdr.raw_size as usize);
                    }

                    let mut xg_desc = KraitXgTexture2DDesc::default();
                    let mut xg_layout = None;
                    let mut detile_row_pitch = 0u32;
                    let mut detile_bytes = 0u64;
                    let mut d_buf: Option<StagingBuffer> = None;

                    let detiler_ready = lock_unpoisoned(&dev_state.gpu_detiler).is_ready();
                    if req.detile_swizzle_mode != KRAIT_XG_SWIZZLE_LINEAR
                        && detiler_ready
                        && req.tex_width > 0
                        && req.tex_height > 0
                    {
                        xg_desc = KraitXgTexture2DDesc {
                            width: req.tex_width,
                            height: req.tex_height,
                            mip_levels: 1,
                            array_size: 1,
                            format: req.tex_format,
                            swizzle_mode: req.detile_swizzle_mode,
                            bind_flags: 0,
                            sample_count: 1,
                        };
                        if let (Some(fi), Some(layout)) = (
                            AddrLibGfx10::query_format_info(req.tex_format),
                            AddrLibGfx10::compute_surface_layout(&xg_desc, dev_state.device_type),
                        ) {
                            let rp64 = (layout.mips[0].width_elements as u64)
                                * (fi.bytes_per_element as u64);
                            let db64 = rp64 * (layout.mips[0].height_elements as u64);
                            if rp64 > 0
                                && rp64 <= u32::MAX as u64
                                && (rp64 & 3) == 0
                                && db64 > 0
                                && db64 <= u32::MAX as u64
                                && layout.mips[0].slice_pitch_bytes <= raw_sz
                            {
                                if let Some(db) = StagingBuffer::create(dev_state, db64, usage) {
                                    unsafe {
                                        std::ptr::write_bytes(db.ptr, 0, db64 as usize);
                                    }
                                    detile_row_pitch = rp64 as u32;
                                    detile_bytes = db64;
                                    xg_layout = Some(layout);
                                    d_buf = Some(db);
                                }
                            }
                        }
                    }

                    let out_bytes = if d_buf.is_some() {
                        detile_bytes
                    } else {
                        raw_sz
                    };
                    let out_vk_buf = d_buf.as_ref().map(|b| b.buf).unwrap_or(r_buf.buf);
                    let mut rec_ok = true;
                    let run_ok = dev_state.run_immediate(|cmd| {
                        if !factory
                            .bcpack_gpu
                            .record_decode(cmd, s_buf.buf, 0, src_sz, r_buf.buf, 0, raw_sz, &hdr)
                        {
                            rec_ok = false;
                            return;
                        }
                        if let (Some(db), Some(layout)) = (d_buf.as_ref(), xg_layout.as_ref()) {
                            let bmb = [vk::BufferMemoryBarrier::default()
                                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                                .dst_access_mask(vk::AccessFlags::SHADER_READ)
                                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                                .buffer(r_buf.buf)
                                .offset(0)
                                .size(raw_sz)];
                            unsafe {
                                dev_state.device.cmd_pipeline_barrier(
                                    cmd,
                                    vk::PipelineStageFlags::COMPUTE_SHADER,
                                    vk::PipelineStageFlags::COMPUTE_SHADER,
                                    vk::DependencyFlags::empty(),
                                    &[],
                                    &bmb,
                                    &[],
                                );
                            }
                            if !lock_unpoisoned(&dev_state.gpu_detiler).record_convert(
                                cmd,
                                r_buf.buf,
                                0,
                                raw_sz,
                                db.buf,
                                0,
                                detile_bytes,
                                &xg_desc,
                                layout,
                                0,
                                0,
                                detile_row_pitch,
                                false,
                            ) {
                                rec_ok = false;
                                return;
                            }
                        }
                        if let Some(res) = dst_res {
                            let xfer_bmb = [vk::BufferMemoryBarrier::default()
                                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                                .buffer(out_vk_buf)
                                .offset(0)
                                .size(out_bytes)];
                            unsafe {
                                dev_state.device.cmd_pipeline_barrier(
                                    cmd,
                                    vk::PipelineStageFlags::COMPUTE_SHADER,
                                    vk::PipelineStageFlags::TRANSFER,
                                    vk::DependencyFlags::empty(),
                                    &[],
                                    &xfer_bmb,
                                    &[],
                                );
                            }
                            if res.vk_image != vk::Image::null() {
                                let w = if req.tex_width > 0 {
                                    req.tex_width
                                } else {
                                    res.desc.width
                                };
                                let h = if req.tex_height > 0 {
                                    req.tex_height
                                } else {
                                    res.desc.height
                                };
                                record_buffer_to_image_upload(
                                    dev_state, cmd, out_vk_buf, 0, res, w, h,
                                );
                            } else if res.vk_buffer != vk::Buffer::null() {
                                let copy_sz = if req.dst_size > 0 {
                                    (req.dst_size as u64).min(out_bytes)
                                } else {
                                    out_bytes
                                };
                                let copy = [vk::BufferCopy {
                                    src_offset: 0,
                                    dst_offset: res.buffer_offset + req.dst_offset,
                                    size: copy_sz,
                                }];
                                unsafe {
                                    dev_state.device.cmd_copy_buffer(
                                        cmd,
                                        out_vk_buf,
                                        res.vk_buffer,
                                        &copy,
                                    );
                                }
                            }
                        }
                    });

                    if run_ok && rec_ok {
                        if !req.dst_buffer.is_null() {
                            let copy_sz = (req.dst_size as u64).min(out_bytes) as usize;
                            UmaRegionRegistry::instance().mark_cpu_range_writable_before_kernel_io(
                                req.dst_buffer as u64,
                                copy_sz as u64,
                            );
                            let src_ptr = d_buf.as_ref().map(|b| b.ptr).unwrap_or(r_buf.ptr);
                            unsafe {
                                std::ptr::copy_nonoverlapping(
                                    src_ptr,
                                    req.dst_buffer.cast::<u8>(),
                                    copy_sz,
                                );
                            }
                        }
                        decoded = true;
                    }
                    factory.bcpack_gpu.reset_pools();
                    lock_unpoisoned(&dev_state.gpu_detiler).reset_pools();
                }
            }
        }

        if !decoded {
            let mut raw_blocks = match bcpack_decode_cpu(&compressed) {
                Ok(b) => b,
                Err(err) => {
                    record_err(KRAIT_STATUS_INVALID_PARAMETER, &err);
                    return;
                }
            };
            if req.detile_swizzle_mode != KRAIT_XG_SWIZZLE_LINEAR
                && req.tex_width > 0
                && req.tex_height > 0
            {
                let xg_desc = KraitXgTexture2DDesc {
                    width: req.tex_width,
                    height: req.tex_height,
                    mip_levels: 1,
                    array_size: 1,
                    format: req.tex_format,
                    swizzle_mode: req.detile_swizzle_mode,
                    bind_flags: 0,
                    sample_count: 1,
                };
                let dev_type = queue
                    .device_state
                    .as_ref()
                    .map(|d| d.device_type)
                    .unwrap_or(KRAIT_CONSOLE_DEVICE_SERIES_X);
                if let (Some(fi), Some(layout)) = (
                    AddrLibGfx10::query_format_info(req.tex_format),
                    AddrLibGfx10::compute_surface_layout(&xg_desc, dev_type),
                ) {
                    let row_pitch = layout.mips[0].width_elements * fi.bytes_per_element;
                    let mut linear_out =
                        vec![0u8; (row_pitch as usize) * (layout.mips[0].height_elements as usize)];
                    if AddrLibGfx10::copy_tiled_to_linear_cpu(
                        &xg_desc,
                        &layout,
                        0,
                        0,
                        &raw_blocks,
                        &mut linear_out,
                        row_pitch,
                    ) {
                        raw_blocks = linear_out;
                    }
                }
            }
            if !req.dst_buffer.is_null() {
                let copy_sz = (req.dst_size as usize).min(raw_blocks.len());
                UmaRegionRegistry::instance().mark_cpu_range_writable_before_kernel_io(
                    req.dst_buffer as u64,
                    copy_sz as u64,
                );
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        raw_blocks.as_ptr(),
                        req.dst_buffer.cast::<u8>(),
                        copy_sz,
                    );
                }
            }
            if let Some(res) = dst_res {
                let Some(dev_state) = queue.device_state.as_ref() else {
                    record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                    return;
                };
                if !upload_bytes_to_resource(
                    dev_state,
                    res,
                    req.dst_offset,
                    &raw_blocks,
                    req.tex_width,
                    req.tex_height,
                ) {
                    record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                    return;
                }
            }
        }
        KraitRuntimeStats::instance().record_dstorage_bytes(hdr.raw_size as u64);
        return;
    }

    record_err(
        KRAIT_STATUS_NOT_SUPPORTED,
        "unsupported DStorage compression format",
    );
}

fn submit_queue_impl(q: &Arc<DStorageQueue>) {
    let Some(f) = q.factory.upgrade() else {
        return;
    };
    let mut all_items: Vec<(Arc<DStorageQueue>, QueueItem)> = Vec::new();
    {
        let queues = lock_unpoisoned(&f.queues);
        for other in queues.iter() {
            let pending = std::mem::take(&mut lock_unpoisoned(&other.state).pending);
            for item in pending {
                all_items.push((Arc::clone(other), item));
            }
        }
    }

    while !all_items.is_empty() {
        all_items.sort_by(|a, b| {
            let pa = a.1.effective_priority.saturating_add(a.1.age as i32);
            let pb = b.1.effective_priority.saturating_add(b.1.age as i32);
            pb.cmp(&pa).then_with(|| a.1.seq.cmp(&b.1.seq))
        });

        let mut wave: Vec<(Arc<DStorageQueue>, QueueItem)> = Vec::new();
        let mut deferred: Vec<(Arc<DStorageQueue>, QueueItem)> = Vec::new();
        let mut deferred_queues: HashSet<usize> = HashSet::new();
        let mut inflight = 0u64;

        for (owner, mut item) in all_items {
            let owner_key = Arc::as_ptr(&owner) as usize;
            let cost = if item.kind == QueueItemKind::Request {
                (item.req.file_size as u64).max(item.req.dst_size as u64)
            } else {
                0
            };
            let queue_deferred = deferred_queues.contains(&owner_key);
            if !queue_deferred
                && (wave.is_empty() || inflight.saturating_add(cost) <= f.max_inflight_bytes)
            {
                inflight = inflight.saturating_add(cost);
                wave.push((owner, item));
            } else {
                deferred_queues.insert(owner_key);
                item.age = item.age.saturating_add(1);
                deferred.push((owner, item));
            }
        }
        all_items = deferred;

        let mut i = 0usize;
        while i < wave.len() {
            if wave[i].1.canceled {
                i += 1;
                continue;
            }
            if wave[i].1.kind == QueueItemKind::Request
                && wave[i].1.req.compression == KRAIT_DSTORAGE_COMPRESSION_ZLIB
                && !wave[i].1.req.dst_buffer.is_null()
                && wave[i].1.req.dst_resource.is_null()
            {
                let prio = wave[i].1.effective_priority;
                let mut j = i + 1;
                while j < wave.len()
                    && !wave[j].1.canceled
                    && wave[j].1.kind == QueueItemKind::Request
                    && wave[j].1.effective_priority == prio
                    && wave[j].1.req.compression == KRAIT_DSTORAGE_COMPRESSION_ZLIB
                    && !wave[j].1.req.dst_buffer.is_null()
                    && wave[j].1.req.dst_resource.is_null()
                {
                    j += 1;
                }
                let batch_len = j - i;
                if batch_len >= 2 {
                    struct BatchLatch {
                        remaining: Mutex<usize>,
                        cv: Condvar,
                    }
                    let latch = Arc::new(BatchLatch {
                        remaining: Mutex::new(batch_len),
                        cv: Condvar::new(),
                    });
                    LAST_PARALLEL_BATCH_SIZE.store(batch_len as u32, Ordering::Relaxed);
                    for entry in &wave[i..j] {
                        let f_ref = Arc::clone(&f);
                        let owner_ref = Arc::clone(&entry.0);
                        let item_copy = entry.1.clone();
                        let latch_ref = Arc::clone(&latch);
                        f.workers.enqueue(move || {
                            execute_single_request(&f_ref, &owner_ref, &item_copy);
                            let mut rem = lock_unpoisoned(&latch_ref.remaining);
                            *rem = rem.saturating_sub(1);
                            if *rem == 0 {
                                latch_ref.cv.notify_all();
                            }
                        });
                    }
                    let mut rem = lock_unpoisoned(&latch.remaining);
                    while *rem > 0 {
                        rem = latch.cv.wait(rem).unwrap_or_else(|e| e.into_inner());
                    }
                    let mut order = lock_unpoisoned(exec_order_lock());
                    for entry in &wave[i..j] {
                        push_exec_order(&mut order, entry.1.req.cancellation_tag);
                    }
                    i = j;
                    continue;
                }
            }

            let (owner, item) = &wave[i];
            match item.kind {
                QueueItemKind::Request => {
                    execute_single_request(&f, owner, item);
                    push_exec_order(
                        &mut lock_unpoisoned(exec_order_lock()),
                        item.req.cancellation_tag,
                    );
                }
                QueueItemKind::Status => {
                    if let Some(sa) = item.status_arr.as_ref() {
                        let idx = item.status_idx as usize;
                        if idx < sa.completed.len() {
                            let mut qst = lock_unpoisoned(&owner.state);
                            sa.results[idx].store(qst.last_status, Ordering::Release);
                            sa.completed[idx].store(1, Ordering::Release);
                            qst.last_status = KRAIT_STATUS_SUCCESS;
                        }
                    }
                }
                QueueItemKind::Signal => {
                    if let Some(fence) = item.fence.as_ref().and_then(|h| h.as_fence()) {
                        fence.mark_completed(item.fence_val);
                    }
                }
            }
            i += 1;
        }
    }
}

unsafe fn borrow_arc<T>(ptr: *mut c_void) -> Option<Arc<T>> {
    if ptr.is_null() {
        return None;
    }
    let typed = ptr.cast::<T>();
    Arc::increment_strong_count(typed);
    Some(Arc::from_raw(typed))
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageGetFactory(
    out_factory: *mut KraitDStorageFactoryHandle,
) -> i32 {
    if out_factory.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let f = DStorageFactory::new();
    *out_factory = Arc::into_raw(f) as KraitDStorageFactoryHandle;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageReleaseFactory(factory: KraitDStorageFactoryHandle) {
    if factory.is_null() {
        return;
    }
    let f = Arc::from_raw(factory.cast::<DStorageFactory>());
    f.bcpack_gpu.shutdown();
    f.gdeflate_gpu.shutdown();
    drop(f);
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageSetConfiguration(
    config: *const KraitDStorageConfiguration,
) -> i32 {
    if config.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *lock_unpoisoned(global_config_lock()) = *config;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageSetConfiguration1(
    config: *const KraitDStorageConfiguration,
) -> i32 {
    DStorageSetConfiguration(config)
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageCreateCompressionCodec(
    compression_format: u32,
    _num_threads: u32,
    out_codec: *mut KraitDStorageCodecHandle,
) -> i32 {
    if out_codec.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !matches!(
        compression_format,
        KRAIT_DSTORAGE_COMPRESSION_NONE
            | KRAIT_DSTORAGE_COMPRESSION_ZLIB
            | KRAIT_DSTORAGE_COMPRESSION_GDEFLATE
    ) {
        return KRAIT_STATUS_NOT_SUPPORTED;
    }
    let codec = Box::new(DStorageCodec {
        format: compression_format,
    });
    *out_codec = Box::into_raw(codec).cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageReleaseCodec(codec: KraitDStorageCodecHandle) {
    if !codec.is_null() {
        drop(Box::from_raw(codec.cast::<DStorageCodec>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageCodecCompressBufferBound(
    codec: KraitDStorageCodecHandle,
    uncompressed_size: u64,
) -> u64 {
    if codec.is_null() {
        return 0;
    }
    let c = &*codec.cast::<DStorageCodec>();
    match c.format {
        KRAIT_DSTORAGE_COMPRESSION_GDEFLATE => gdeflate_compress_bound(uncompressed_size),
        KRAIT_DSTORAGE_COMPRESSION_ZLIB => zlib_compress_bound(uncompressed_size),
        _ => uncompressed_size,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageCodecCompressBuffer(
    codec: KraitDStorageCodecHandle,
    src: *const c_void,
    src_size: u64,
    dst: *mut c_void,
    dst_size: u64,
    out_size: *mut u64,
) -> i32 {
    if codec.is_null() || (src_size > 0 && src.is_null()) || dst.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let c = &*codec.cast::<DStorageCodec>();
    if c.format == KRAIT_DSTORAGE_COMPRESSION_NONE {
        if dst_size < src_size {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        if src_size > 0 {
            std::ptr::copy_nonoverlapping(src.cast::<u8>(), dst.cast::<u8>(), src_size as usize);
        }
        *out_size = src_size;
        return KRAIT_STATUS_SUCCESS;
    }

    if src_size > isize::MAX as u64 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let input = if src_size == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(src.cast::<u8>(), src_size as usize)
    };
    let compressed = if c.format == KRAIT_DSTORAGE_COMPRESSION_GDEFLATE {
        dstorage_gdeflate_compress(input)
    } else {
        dstorage_zlib_compress(input)
    };
    let Some(tmp) = compressed.filter(|v| (v.len() as u64) <= dst_size) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    std::ptr::copy_nonoverlapping(tmp.as_ptr(), dst.cast::<u8>(), tmp.len());
    *out_size = tmp.len() as u64;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageCodecDecompressBuffer(
    codec: KraitDStorageCodecHandle,
    src: *const c_void,
    src_size: u64,
    dst: *mut c_void,
    dst_size: u64,
    out_size: *mut u64,
) -> i32 {
    if codec.is_null() || src.is_null() || (dst_size > 0 && dst.is_null()) || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let c = &*codec.cast::<DStorageCodec>();
    if c.format == KRAIT_DSTORAGE_COMPRESSION_NONE {
        if dst_size < src_size {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        if src_size > 0 {
            std::ptr::copy_nonoverlapping(src.cast::<u8>(), dst.cast::<u8>(), src_size as usize);
        }
        *out_size = src_size;
        return KRAIT_STATUS_SUCCESS;
    }

    if src_size > isize::MAX as u64 || dst_size > isize::MAX as u64 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let input = std::slice::from_raw_parts(src.cast::<u8>(), src_size as usize);
    let output = if dst_size == 0 {
        &mut []
    } else {
        std::slice::from_raw_parts_mut(dst.cast::<u8>(), dst_size as usize)
    };

    if c.format == KRAIT_DSTORAGE_COMPRESSION_GDEFLATE {
        let Some(expected_len) = gdeflate_expected_uncompressed_len(input) else {
            return KRAIT_STATUS_INVALID_PARAMETER;
        };
        if !dstorage_gdeflate_decompress(input, output) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        *out_size = expected_len;
        return KRAIT_STATUS_SUCCESS;
    }

    if !dstorage_zlib_decompress(input, output) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = dst_size;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageSetStagingBufferSize(
    factory: KraitDStorageFactoryHandle,
    size_bytes: u32,
) -> i32 {
    if size_bytes == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(f) = borrow_arc::<DStorageFactory>(factory) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    f.staging_bytes.store(size_bytes, Ordering::Relaxed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageOpenFile(
    _factory: KraitDStorageFactoryHandle,
    path: *const c_char,
    out_file: *mut KraitDStorageFileHandle,
) -> i32 {
    if path.is_null() || out_file.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Ok(cpath) = CStr::from_ptr(path).to_str() else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let _ = cpath;
    let fd = libc::open(path, libc::O_RDONLY);
    if fd < 0 {
        return KRAIT_STATUS_NOT_FOUND;
    }
    let sz = libc::lseek(fd, 0, libc::SEEK_END);
    if sz < 0 {
        libc::close(fd);
        return KRAIT_STATUS_NOT_SUPPORTED;
    }
    let direct_fd = libc::open(path, libc::O_RDONLY | libc::O_DIRECT);
    let file = Arc::new(DStorageFile { fd, direct_fd });
    *out_file = Arc::into_raw(file) as KraitDStorageFileHandle;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageCloseFile(file: KraitDStorageFileHandle) {
    if !file.is_null() {
        drop(Arc::from_raw(file.cast::<DStorageFile>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageCreateQueue(
    factory: KraitDStorageFactoryHandle,
    priority: i32,
    device: KraitD3D12DeviceXHandle,
    out_queue: *mut KraitDStorageQueueHandle,
) -> i32 {
    if out_queue.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(f) = borrow_arc::<DStorageFactory>(factory) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let device_state = RetainedComHandle::retain(device).and_then(|h| h.as_device_state());
    let q = Arc::new(DStorageQueue {
        factory: Arc::downgrade(&f),
        priority,
        device_state,
        state: Mutex::new(QueueState {
            pending: Vec::new(),
            last_error: KraitDStorageErrorRecord::default(),
            last_status: KRAIT_STATUS_SUCCESS,
        }),
    });
    lock_unpoisoned(&f.queues).push(Arc::clone(&q));
    *out_queue = Arc::into_raw(q) as KraitDStorageQueueHandle;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageReleaseQueue(queue: KraitDStorageQueueHandle) {
    if queue.is_null() {
        return;
    }
    let q = Arc::from_raw(queue.cast::<DStorageQueue>());
    if let Some(f) = q.factory.upgrade() {
        lock_unpoisoned(&f.queues).retain(|entry| !Arc::ptr_eq(entry, &q));
    }
    drop(q);
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageCreateStatusArray(
    _factory: KraitDStorageFactoryHandle,
    capacity: u32,
    out_status: *mut KraitDStorageStatusArrayHandle,
) -> i32 {
    if out_status.is_null() || capacity == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let sa = Arc::new(DStorageStatusArray::new(capacity));
    *out_status = Arc::into_raw(sa) as KraitDStorageStatusArrayHandle;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageReleaseStatusArray(status: KraitDStorageStatusArrayHandle) {
    if !status.is_null() {
        drop(Arc::from_raw(status.cast::<DStorageStatusArray>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageIsComplete(
    status: KraitDStorageStatusArrayHandle,
    index: u32,
) -> i32 {
    let Some(sa) = borrow_arc::<DStorageStatusArray>(status) else {
        return 0;
    };
    sa.completed
        .get(index as usize)
        .map(|a| a.load(Ordering::Acquire))
        .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageGetHResult(
    status: KraitDStorageStatusArrayHandle,
    index: u32,
) -> i32 {
    let Some(sa) = borrow_arc::<DStorageStatusArray>(status) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    sa.results
        .get(index as usize)
        .map(|a| a.load(Ordering::Acquire))
        .unwrap_or(KRAIT_STATUS_INVALID_PARAMETER)
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageEnqueueRequest(
    queue: KraitDStorageQueueHandle,
    request: *const KraitDStorageRequest,
) -> i32 {
    if request.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(q) = borrow_arc::<DStorageQueue>(queue) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(f) = q.factory.upgrade() else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let req = *request;
    let file_ref = borrow_arc::<DStorageFile>(req.file);
    let dst_res_ref = RetainedComHandle::retain(req.dst_resource);
    let item = QueueItem {
        kind: QueueItemKind::Request,
        effective_priority: q.priority,
        seq: f.next_seq.fetch_add(1, Ordering::Relaxed),
        age: 0,
        canceled: false,
        req,
        file_ref,
        dst_res_ref,
        status_arr: None,
        status_idx: 0,
        fence: None,
        fence_val: 0,
    };
    lock_unpoisoned(&q.state).pending.push(item);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageEnqueueStatus(
    queue: KraitDStorageQueueHandle,
    status: KraitDStorageStatusArrayHandle,
    index: u32,
) -> i32 {
    let Some(q) = borrow_arc::<DStorageQueue>(queue) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(sa) = borrow_arc::<DStorageStatusArray>(status) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if (index as usize) >= sa.completed.len() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(f) = q.factory.upgrade() else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let item = QueueItem {
        kind: QueueItemKind::Status,
        effective_priority: q.priority,
        seq: f.next_seq.fetch_add(1, Ordering::Relaxed),
        age: 0,
        canceled: false,
        req: KraitDStorageRequest::default(),
        file_ref: None,
        dst_res_ref: None,
        status_arr: Some(sa),
        status_idx: index,
        fence: None,
        fence_val: 0,
    };
    lock_unpoisoned(&q.state).pending.push(item);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageEnqueueSignal(
    queue: KraitDStorageQueueHandle,
    fence: KraitD3D12FenceXHandle,
    value: u64,
) -> i32 {
    let Some(q) = borrow_arc::<DStorageQueue>(queue) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(fence_ref) = RetainedComHandle::retain(fence) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(f) = q.factory.upgrade() else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let item = QueueItem {
        kind: QueueItemKind::Signal,
        effective_priority: q.priority,
        seq: f.next_seq.fetch_add(1, Ordering::Relaxed),
        age: 0,
        canceled: false,
        req: KraitDStorageRequest::default(),
        file_ref: None,
        dst_res_ref: None,
        status_arr: None,
        status_idx: 0,
        fence: Some(fence_ref),
        fence_val: value,
    };
    lock_unpoisoned(&q.state).pending.push(item);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageCancelRequestsWithTag(
    queue: KraitDStorageQueueHandle,
    mask: u64,
    value: u64,
) {
    let Some(q) = borrow_arc::<DStorageQueue>(queue) else {
        return;
    };
    let mut qst = lock_unpoisoned(&q.state);
    for item in &mut qst.pending {
        if item.kind == QueueItemKind::Request && (item.req.cancellation_tag & mask) == value {
            item.canceled = true;
        }
    }
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageSubmit(queue: KraitDStorageQueueHandle) {
    let Some(q) = borrow_arc::<DStorageQueue>(queue) else {
        return;
    };
    submit_queue_impl(&q);
}

#[no_mangle]
pub unsafe extern "win64" fn DStorageRetrieveErrorRecord(
    queue: KraitDStorageQueueHandle,
    out_record: *mut KraitDStorageErrorRecord,
) {
    if out_record.is_null() {
        return;
    }
    let Some(q) = borrow_arc::<DStorageQueue>(queue) else {
        return;
    };
    let mut qst = lock_unpoisoned(&q.state);
    *out_record = qst.last_error;
    qst.last_error = KraitDStorageErrorRecord::default();
    qst.last_status = KRAIT_STATUS_SUCCESS;
}

pub const _DEFAULT_PRIORITY: i32 = KRAIT_DSTORAGE_PRIORITY_NORMAL;
