// SPDX-License-Identifier: GPL-3.0-only

pub const KRAIT_IMAGE_SUBSYSTEM_XBOX: u32 = 14;

pub const KRAIT_CONSOLE_DEVICE_SERIES_X: u32 = 1;
pub const KRAIT_CONSOLE_DEVICE_SERIES_S: u32 = 2;

pub const KRAIT_STATUS_SUCCESS: i32 = 0x0000_0000;
pub const KRAIT_STATUS_INVALID_PARAMETER: i32 = 0xC000_000Du32 as i32;
pub const KRAIT_STATUS_NO_MEMORY: i32 = 0xC000_0017u32 as i32;
pub const KRAIT_STATUS_NOT_FOUND: i32 = 0xC000_0225u32 as i32;
pub const KRAIT_STATUS_NOT_SUPPORTED: i32 = 0xC000_00BBu32 as i32;
pub const KRAIT_STATUS_ABI_MISMATCH: i32 = 0xC000_0059u32 as i32;

pub const KRAIT_MEM_COMMIT: u32 = 0x0000_1000;
pub const KRAIT_MEM_RESERVE: u32 = 0x0000_2000;
pub const KRAIT_MEM_RELEASE: u32 = 0x0000_8000;
pub const KRAIT_MEM_GRAPHICS: u32 = 0x1000_0000;
pub const KRAIT_MEM_LARGE_PAGES: u32 = 0x2000_0000;

pub const KRAIT_PAGE_NOACCESS: u32 = 0x01;
pub const KRAIT_PAGE_READONLY: u32 = 0x02;
pub const KRAIT_PAGE_READWRITE: u32 = 0x04;
pub const KRAIT_PAGE_EXECUTE_READ: u32 = 0x20;
pub const KRAIT_PAGE_EXECUTE_READWRITE: u32 = 0x40;
pub const KRAIT_PAGE_WRITECOMBINE: u32 = 0x0000_0400;
pub const KRAIT_PAGE_GPU_COHERENT: u32 = 0x4000;
pub const KRAIT_PAGE_GPU_READONLY: u32 = 0x8000;

pub const KRAIT_UNIX_ABI_VERSION: u32 = 1;

pub const KRAIT_KX_INIT: u32 = 0;
pub const KRAIT_KX_UMA_REGISTER: u32 = 1;
pub const KRAIT_KX_UMA_UNREGISTER: u32 = 2;
pub const KRAIT_KX_UMA_PROTECT: u32 = 3;
pub const KRAIT_KX_UMA_QUERY: u32 = 4;
pub const KRAIT_KX_UMA_PRE_KERNEL_IO: u32 = 5;
pub const KRAIT_KX_UFFD_ENABLE: u32 = 6;

pub const KRAIT_UMA_NONE: u32 = 0;
pub const KRAIT_UMA_MEM_GRAPHICS: u32 = 1 << 0;
pub const KRAIT_UMA_GPU_COHERENT: u32 = 1 << 1;
pub const KRAIT_UMA_GPU_READONLY: u32 = 1 << 2;
pub const KRAIT_UMA_GPU_OPTIMAL: u32 = 1 << 3;
pub const KRAIT_UMA_PAGE_64K: u32 = 1 << 4;
pub const KRAIT_UMA_PAGE_2M: u32 = 1 << 5;
pub const KRAIT_UMA_WRITE_COMBINE: u32 = 1 << 6;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitUmaRegisterParams {
    pub abi_version: u32,
    pub flags: u32,
    pub base_va: u64,
    pub size: u64,
    pub page_size_bytes: u32,
    pub win_protect: u32,
    pub out_status: i32,
    pub reserved: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitUmaQueryParams {
    pub abi_version: u32,
    pub out_found: u32,
    pub query_va: u64,
    pub out_base_va: u64,
    pub out_size: u64,
    pub out_flags: u32,
    pub out_page_size_bytes: u32,
    pub out_win_protect: u32,
    pub out_status: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitUmaRangeParams {
    pub abi_version: u32,
    pub win_protect: u32,
    pub base_va: u64,
    pub size: u64,
    pub out_status: i32,
    pub reserved: i32,
}

const _: () = assert!(core::mem::size_of::<KraitUmaRegisterParams>() == 40);
const _: () = assert!(core::mem::align_of::<KraitUmaRegisterParams>() == 8);
const _: () = assert!(core::mem::size_of::<KraitUmaQueryParams>() == 48);
const _: () = assert!(core::mem::align_of::<KraitUmaQueryParams>() == 8);
const _: () = assert!(core::mem::size_of::<KraitUmaRangeParams>() == 32);
const _: () = assert!(core::mem::align_of::<KraitUmaRangeParams>() == 8);
