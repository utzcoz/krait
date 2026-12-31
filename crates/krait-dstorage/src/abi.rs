// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::{c_char, c_void};

use krait_d3d12::{KraitD3D12DeviceXHandle, KraitD3D12ResourceXHandle};

pub type KraitDStorageFactoryHandle = *mut c_void;
pub type KraitDStorageFileHandle = *mut c_void;
pub type KraitDStorageQueueHandle = *mut c_void;
pub type KraitDStorageStatusArrayHandle = *mut c_void;
pub type KraitDStorageCodecHandle = *mut c_void;

pub const KRAIT_DSTORAGE_PRIORITY_SCRATCH: i32 = -2;
pub const KRAIT_DSTORAGE_PRIORITY_LOW: i32 = -1;
pub const KRAIT_DSTORAGE_PRIORITY_NORMAL: i32 = 0;
pub const KRAIT_DSTORAGE_PRIORITY_HIGH: i32 = 1;
pub const KRAIT_DSTORAGE_PRIORITY_REALTIME: i32 = 2;

pub const KRAIT_DSTORAGE_COMPRESSION_NONE: u32 = 0;
pub const KRAIT_DSTORAGE_COMPRESSION_ZLIB: u32 = 1;
pub const KRAIT_DSTORAGE_COMPRESSION_BCPACK: u32 = 2;
pub const KRAIT_DSTORAGE_COMPRESSION_GDEFLATE: u32 = 3;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitDStorageConfiguration {
    pub num_submit_threads: u32,
    pub num_builtin_cpu_decompression_threads: u32,
    pub force_mapping_layer: u32,
    pub disable_bypass_io: u32,
    pub disable_telemetry: u32,
    pub disable_gpu_decompression_metacommand: u32,
    pub disable_gpu_decompression: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitDStorageRequest {
    pub file: KraitDStorageFileHandle,
    pub file_offset: u64,
    pub file_size: u32,
    pub compression: u32,
    pub dst_buffer: *mut c_void,
    pub dst_size: u32,
    // Non-zero enables addrlib GFX10.3 detiling after BCPack decode.
    pub detile_swizzle_mode: u32,
    pub tex_width: u32,
    pub tex_height: u32,
    pub tex_format: u32,
    pub reserved: u32,
    pub cancellation_tag: u64,
    pub dst_resource: KraitD3D12ResourceXHandle,
    pub dst_offset: u64,
}

impl Default for KraitDStorageRequest {
    fn default() -> Self {
        Self {
            file: std::ptr::null_mut(),
            file_offset: 0,
            file_size: 0,
            compression: KRAIT_DSTORAGE_COMPRESSION_NONE,
            dst_buffer: std::ptr::null_mut(),
            dst_size: 0,
            detile_swizzle_mode: 0,
            tex_width: 0,
            tex_height: 0,
            tex_format: 0,
            reserved: 0,
            cancellation_tag: 0,
            dst_resource: std::ptr::null_mut(),
            dst_offset: 0,
        }
    }
}

// Raw pointers in requests are explicitly coordinated across queue submit worker threads.
unsafe impl Send for KraitDStorageRequest {}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitDStorageErrorRecord {
    pub status_code: i32,
    pub failed_count: u32,
    pub last_cancellation_tag: u64,
    pub message: [c_char; 128],
}

impl Default for KraitDStorageErrorRecord {
    fn default() -> Self {
        Self {
            status_code: 0,
            failed_count: 0,
            last_cancellation_tag: 0,
            message: [0; 128],
        }
    }
}

pub type _DeviceHandleCheck = KraitD3D12DeviceXHandle;
