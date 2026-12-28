// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use krait_abi::{
    KraitUmaQueryParams, KRAIT_MEM_GRAPHICS, KRAIT_MEM_LARGE_PAGES, KRAIT_MEM_RELEASE,
    KRAIT_PAGE_EXECUTE_READ, KRAIT_PAGE_EXECUTE_READWRITE, KRAIT_PAGE_GPU_COHERENT,
    KRAIT_PAGE_GPU_READONLY, KRAIT_PAGE_NOACCESS, KRAIT_PAGE_READONLY, KRAIT_PAGE_READWRITE,
    KRAIT_PAGE_WRITECOMBINE, KRAIT_STATUS_ABI_MISMATCH, KRAIT_STATUS_NOT_FOUND,
    KRAIT_STATUS_SUCCESS, KRAIT_UMA_GPU_COHERENT, KRAIT_UMA_GPU_READONLY, KRAIT_UMA_MEM_GRAPHICS,
    KRAIT_UMA_NONE, KRAIT_UMA_PAGE_2M, KRAIT_UMA_PAGE_64K, KRAIT_UMA_WRITE_COMBINE,
    KRAIT_UNIX_ABI_VERSION,
};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ops::Bound;
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{OnceLock, RwLock};

pub type XMemAllocHookFn = unsafe extern "win64" fn(size: u64, attributes: u64) -> *mut c_void;
pub type XMemFreeHookFn = unsafe extern "win64" fn(ptr_val: *mut c_void, attributes: u64);

static XMEM_ALLOC_HOOK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static XMEM_FREE_HOOK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRange {
    pub offset: u64,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct UmaRegion {
    pub base_va: u64,
    pub size: u64,
    pub page_size: u32,
    pub win_protect: u32,
    pub flags: u32,
    pub vk_buffer: u64,
    pub vk_device_addr: u64,
    pub dmabuf_fd: i32,
    pub pre_io_writable_count: u64,
    pub owned_mapping: bool,
    pub dirty_bitmap: Vec<u64>,
}

impl Default for UmaRegion {
    fn default() -> Self {
        Self {
            base_va: 0,
            size: 0,
            page_size: 4096,
            win_protect: KRAIT_PAGE_READWRITE,
            flags: KRAIT_UMA_NONE,
            vk_buffer: 0,
            vk_device_addr: 0,
            dmabuf_fd: -1,
            pre_io_writable_count: 0,
            owned_mapping: false,
            dirty_bitmap: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UmaRegionSnapshot {
    pub base_va: u64,
    pub size: u64,
    pub page_size: u32,
    pub win_protect: u32,
    pub flags: u32,
    pub vk_buffer: u64,
    pub vk_device_addr: u64,
    pub dmabuf_fd: i32,
    pub pre_io_writable_count: u64,
    pub owned_mapping: bool,
}

impl UmaRegionSnapshot {
    fn from_region(r: &UmaRegion) -> Self {
        Self {
            base_va: r.base_va,
            size: r.size,
            page_size: r.page_size,
            win_protect: r.win_protect,
            flags: r.flags,
            vk_buffer: r.vk_buffer,
            vk_device_addr: r.vk_device_addr,
            dmabuf_fd: r.dmabuf_fd,
            pre_io_writable_count: r.pre_io_writable_count,
            owned_mapping: r.owned_mapping,
        }
    }
}

fn align_up(value: u64, alignment: u64) -> u64 {
    if alignment == 0 {
        return value;
    }
    (value + alignment - 1) & !(alignment - 1)
}

fn align_down(value: u64, alignment: u64) -> u64 {
    if alignment == 0 {
        return value;
    }
    value & !(alignment - 1)
}

pub fn host_page_size() -> u64 {
    static PAGE_SIZE: OnceLock<u64> = OnceLock::new();
    *PAGE_SIZE.get_or_init(|| {
        let ps = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if ps > 0 {
            ps as u64
        } else {
            4096
        }
    })
}

pub fn win_protect_to_posix(win_protect: u32) -> libc::c_int {
    match win_protect & 0xFF {
        KRAIT_PAGE_NOACCESS => libc::PROT_NONE,
        KRAIT_PAGE_READONLY => libc::PROT_READ,
        KRAIT_PAGE_READWRITE => libc::PROT_READ | libc::PROT_WRITE,
        KRAIT_PAGE_EXECUTE_READ => libc::PROT_READ | libc::PROT_EXEC,
        KRAIT_PAGE_EXECUTE_READWRITE => libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
        _ => libc::PROT_READ | libc::PROT_WRITE,
    }
}

pub struct UmaRegionRegistry {
    regions: RwLock<BTreeMap<u64, UmaRegion>>,
}

impl UmaRegionRegistry {
    pub fn instance() -> &'static Self {
        static INSTANCE: OnceLock<UmaRegionRegistry> = OnceLock::new();
        INSTANCE.get_or_init(|| Self {
            regions: RwLock::new(BTreeMap::new()),
        })
    }

    fn page_count_for(size: u64, page_size: u32) -> usize {
        let ps = if page_size > 0 {
            u64::from(page_size)
        } else {
            4096
        };
        size.div_ceil(ps) as usize
    }

    fn set_dirty_bits(region: &mut UmaRegion, start_va: u64, end_va: u64) {
        let region_end = region.base_va.saturating_add(region.size);
        let lo = start_va.max(region.base_va);
        let hi = end_va.min(region_end);
        if lo >= hi || region.page_size == 0 {
            return;
        }
        let ps = u64::from(region.page_size);
        let first_page = ((lo - region.base_va) / ps) as usize;
        let last_page = ((hi - 1 - region.base_va) / ps) as usize;
        for page in first_page..=last_page {
            let word = page / 64;
            let bit = page % 64;
            if let Some(slot) = region.dirty_bitmap.get_mut(word) {
                *slot |= 1u64 << bit;
            }
        }
    }

    fn find_containing(map: &BTreeMap<u64, UmaRegion>, va: u64) -> Option<u64> {
        let (&base, r) = map
            .range((Bound::Unbounded, Bound::Included(va)))
            .next_back()?;
        if va >= base && va < base.saturating_add(r.size) {
            Some(base)
        } else {
            None
        }
    }

    pub fn register(&self, mut region: UmaRegion) -> bool {
        if region.size == 0 || region.page_size == 0 {
            return false;
        }
        let Some(end_va) = region.base_va.checked_add(region.size) else {
            return false;
        };
        let pages = Self::page_count_for(region.size, region.page_size);
        region.dirty_bitmap = vec![0u64; pages.div_ceil(64)];

        let mut map = self.regions.write().unwrap();
        if let Some((&next_base, _)) = map.range(region.base_va..).next() {
            if next_base < end_va {
                return false;
            }
        }
        if let Some((&prev_base, prev)) = map.range(..region.base_va).next_back() {
            if prev_base.saturating_add(prev.size) > region.base_va {
                return false;
            }
        }
        map.insert(region.base_va, region);
        true
    }

    pub fn unregister(&self, base_va: u64) -> bool {
        self.regions.write().unwrap().remove(&base_va).is_some()
    }

    pub fn lookup(&self, va: u64) -> Option<UmaRegionSnapshot> {
        let map = self.regions.read().unwrap();
        let base = Self::find_containing(&map, va)?;
        map.get(&base).map(UmaRegionSnapshot::from_region)
    }

    pub fn update_protect(&self, va: u64, size: u64, win_protect: u32) -> bool {
        if size == 0 {
            return false;
        }
        let mut map = self.regions.write().unwrap();
        let Some(base) = Self::find_containing(&map, va) else {
            return false;
        };
        if let Some(r) = map.get_mut(&base) {
            r.win_protect = win_protect;
            true
        } else {
            false
        }
    }

    pub fn mark_cpu_dirty_range(&self, va: u64, size: u64) {
        if size == 0 {
            return;
        }
        let end = va.saturating_add(size);
        let mut map = self.regions.write().unwrap();
        let start = map.range(..=va).next_back().map(|(&k, _)| k).unwrap_or(va);
        for (&base, region) in map.range_mut(start..end) {
            if base >= end {
                break;
            }
            Self::set_dirty_bits(region, va, end);
        }
    }

    pub fn mark_cpu_range_writable_before_kernel_io(&self, va: u64, size: u64) -> bool {
        if size == 0 {
            return false;
        }
        let end = va.saturating_add(size);
        let mut touched = false;
        let mut map = self.regions.write().unwrap();
        let start = map.range(..=va).next_back().map(|(&k, _)| k).unwrap_or(va);
        let ps = host_page_size();
        for (&base, region) in map.range_mut(start..end) {
            if base >= end {
                break;
            }
            let lo = va.max(region.base_va);
            let hi = end.min(region.base_va.saturating_add(region.size));
            if lo >= hi {
                continue;
            }
            if region.owned_mapping {
                let aligned_lo = align_down(lo, ps);
                let aligned_hi = align_up(hi, ps);
                unsafe {
                    libc::mprotect(
                        aligned_lo as *mut c_void,
                        (aligned_hi - aligned_lo) as usize,
                        libc::PROT_READ | libc::PROT_WRITE,
                    );
                }
            }
            Self::set_dirty_bits(region, lo, hi);
            region.pre_io_writable_count += 1;
            touched = true;
        }
        touched
    }

    pub fn drain_dirty_ranges(&self, base_va: u64, out: &mut Vec<PageRange>) {
        let mut map = self.regions.write().unwrap();
        let Some(r) = map.get_mut(&base_va) else {
            return;
        };
        let total_pages = Self::page_count_for(r.size, r.page_size);
        let ps = u64::from(r.page_size);
        let mut in_run = false;
        let mut run_start = 0u64;

        for page in 0..total_pages {
            let word = page / 64;
            let mask = 1u64 << (page % 64);
            let dirty = (r.dirty_bitmap[word] & mask) != 0;
            if dirty {
                r.dirty_bitmap[word] &= !mask;
                if !in_run {
                    in_run = true;
                    run_start = (page as u64) * ps;
                }
            } else if in_run {
                let run_end = ((page as u64) * ps).min(r.size);
                out.push(PageRange {
                    offset: run_start,
                    size: run_end - run_start,
                });
                in_run = false;
            }
        }
        if in_run {
            out.push(PageRange {
                offset: run_start,
                size: r.size - run_start,
            });
        }
    }

    pub fn bind_vulkan_buffer(&self, base_va: u64, vk_buffer: u64, vk_device_addr: u64) -> bool {
        let mut map = self.regions.write().unwrap();
        let Some(r) = map.get_mut(&base_va) else {
            return false;
        };
        r.vk_buffer = vk_buffer;
        r.vk_device_addr = vk_device_addr;
        true
    }

    pub fn snapshot_all(&self) -> Vec<UmaRegionSnapshot> {
        self.regions
            .read()
            .unwrap()
            .values()
            .map(UmaRegionSnapshot::from_region)
            .collect()
    }

    pub fn region_count(&self) -> usize {
        self.regions.read().unwrap().len()
    }

    pub fn total_allocated_bytes(&self) -> u64 {
        self.regions.read().unwrap().values().map(|r| r.size).sum()
    }

    pub fn clear(&self) {
        self.regions.write().unwrap().clear();
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XMemVirtualAlloc(
    base: *mut c_void,
    size: u64,
    alloc_type: u32,
    protect: u32,
) -> *mut c_void {
    if size == 0 {
        return ptr::null_mut();
    }
    let logical_page = if (alloc_type & KRAIT_MEM_LARGE_PAGES) != 0 {
        2_097_152u32
    } else if (alloc_type & KRAIT_MEM_GRAPHICS) != 0 {
        65_536u32
    } else {
        host_page_size() as u32
    };
    let page_u64 = u64::from(logical_page);
    let aligned_size = (size + page_u64 - 1) & !(page_u64 - 1);
    let posix_prot = win_protect_to_posix(protect);

    let mapped = libc::mmap(
        base,
        aligned_size as usize,
        posix_prot,
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
        -1,
        0,
    );
    if mapped == libc::MAP_FAILED {
        return ptr::null_mut();
    }

    let mut flags = KRAIT_UMA_NONE;
    if (alloc_type & KRAIT_MEM_GRAPHICS) != 0 {
        flags |= KRAIT_UMA_MEM_GRAPHICS;
    }
    if (alloc_type & KRAIT_MEM_LARGE_PAGES) != 0 {
        flags |= KRAIT_UMA_PAGE_2M;
    } else if (alloc_type & KRAIT_MEM_GRAPHICS) != 0 {
        flags |= KRAIT_UMA_PAGE_64K;
    }
    if (protect & KRAIT_PAGE_GPU_COHERENT) != 0 {
        flags |= KRAIT_UMA_GPU_COHERENT;
    }
    if (protect & KRAIT_PAGE_GPU_READONLY) != 0 {
        flags |= KRAIT_UMA_GPU_READONLY;
    }
    if (protect & KRAIT_PAGE_WRITECOMBINE) != 0 {
        flags |= KRAIT_UMA_WRITE_COMBINE;
    }

    let region = UmaRegion {
        base_va: mapped as u64,
        size: aligned_size,
        page_size: logical_page,
        win_protect: protect,
        flags,
        owned_mapping: true,
        ..UmaRegion::default()
    };
    if !UmaRegionRegistry::instance().register(region) {
        libc::munmap(mapped, aligned_size as usize);
        return ptr::null_mut();
    }
    mapped
}

#[no_mangle]
pub unsafe extern "win64" fn XMemVirtualFree(base: *mut c_void, _size: u64, free_type: u32) -> i32 {
    if base.is_null() || (free_type & KRAIT_MEM_RELEASE) == 0 {
        return 0;
    }
    let va = base as u64;
    let Some(snap) = UmaRegionRegistry::instance().lookup(va) else {
        return 0;
    };
    if snap.base_va != va {
        return 0;
    }
    UmaRegionRegistry::instance().unregister(va);
    if snap.owned_mapping {
        return i32::from(libc::munmap(base, snap.size as usize) == 0);
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XMemVirtualProtect(
    base: *mut c_void,
    size: u64,
    new_protect: u32,
    old_protect: *mut u32,
) -> i32 {
    if base.is_null() || size == 0 {
        return 0;
    }
    let va = base as u64;
    let Some(snap) = UmaRegionRegistry::instance().lookup(va) else {
        return 0;
    };
    if !old_protect.is_null() {
        *old_protect = snap.win_protect;
    }
    let ps = host_page_size();
    let aligned_start = align_down(va, ps);
    let aligned_end = align_up(va.saturating_add(size), ps);
    if libc::mprotect(
        aligned_start as *mut c_void,
        (aligned_end - aligned_start) as usize,
        win_protect_to_posix(new_protect),
    ) != 0
    {
        return 0;
    }
    UmaRegionRegistry::instance().update_protect(va, size, new_protect);
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XMemVirtualQuery(
    addr: *const c_void,
    out: *mut KraitUmaQueryParams,
) -> i32 {
    if out.is_null() || (*out).abi_version != KRAIT_UNIX_ABI_VERSION {
        return KRAIT_STATUS_ABI_MISMATCH;
    }
    let va = addr as u64;
    (*out).query_va = va;
    let Some(snap) = UmaRegionRegistry::instance().lookup(va) else {
        (*out).out_found = 0;
        (*out).out_status = KRAIT_STATUS_NOT_FOUND;
        return KRAIT_STATUS_NOT_FOUND;
    };
    (*out).out_found = 1;
    (*out).out_base_va = snap.base_va;
    (*out).out_size = snap.size;
    (*out).out_flags = snap.flags;
    (*out).out_page_size_bytes = snap.page_size;
    (*out).out_win_protect = snap.win_protect;
    (*out).out_status = KRAIT_STATUS_SUCCESS;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XMemSetAllocationHooks(
    alloc_fn: Option<XMemAllocHookFn>,
    free_fn: Option<XMemFreeHookFn>,
) {
    let a = alloc_fn.map_or(ptr::null_mut(), |f| f as *mut c_void);
    let f = free_fn.map_or(ptr::null_mut(), |f| f as *mut c_void);
    XMEM_ALLOC_HOOK.store(a, Ordering::Release);
    XMEM_FREE_HOOK.store(f, Ordering::Release);
}

#[no_mangle]
pub unsafe extern "win64" fn XMemAllocDefault(size: u64, _attributes: u64) -> *mut c_void {
    XMemVirtualAlloc(
        ptr::null_mut(),
        size,
        krait_abi::KRAIT_MEM_COMMIT | krait_abi::KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
        KRAIT_PAGE_READWRITE,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XMemFreeDefault(ptr_val: *mut c_void, _attributes: u64) {
    let _ = XMemVirtualFree(ptr_val, 0, KRAIT_MEM_RELEASE);
}

#[no_mangle]
pub unsafe extern "win64" fn XMemAlloc(size: u64, attributes: u64) -> *mut c_void {
    let hook = XMEM_ALLOC_HOOK.load(Ordering::Acquire);
    if !hook.is_null() {
        let f: XMemAllocHookFn = std::mem::transmute(hook);
        return f(size, attributes);
    }
    XMemAllocDefault(size, attributes)
}

#[no_mangle]
pub unsafe extern "win64" fn XMemFree(ptr_val: *mut c_void, attributes: u64) {
    let hook = XMEM_FREE_HOOK.load(Ordering::Acquire);
    if !hook.is_null() {
        let f: XMemFreeHookFn = std::mem::transmute(hook);
        f(ptr_val, attributes);
        return;
    }
    XMemFreeDefault(ptr_val, attributes);
}

#[no_mangle]
pub unsafe extern "win64" fn XMemGetAllocationSize(ptr_val: *const c_void) -> u64 {
    if ptr_val.is_null() {
        return 0;
    }
    let va = ptr_val as u64;
    match UmaRegionRegistry::instance().lookup(va) {
        Some(snap) if snap.base_va == va => snap.size,
        _ => 0,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitVirtualAlloc(
    base: *mut c_void,
    size: u64,
    alloc_type: u32,
    protect: u32,
) -> *mut c_void {
    XMemVirtualAlloc(base, size, alloc_type, protect)
}

#[no_mangle]
pub unsafe extern "win64" fn KraitVirtualFree(base: *mut c_void, size: u64, free_type: u32) -> i32 {
    XMemVirtualFree(base, size, free_type)
}
