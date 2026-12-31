// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use krait_abi::{
    KraitUmaQueryParams, KRAIT_MEM_COMMIT, KRAIT_MEM_GRAPHICS, KRAIT_MEM_LARGE_PAGES,
    KRAIT_MEM_RELEASE, KRAIT_MEM_RESERVE, KRAIT_PAGE_EXECUTE_READ, KRAIT_PAGE_EXECUTE_READWRITE,
    KRAIT_PAGE_GPU_COHERENT, KRAIT_PAGE_GPU_READONLY, KRAIT_PAGE_NOACCESS, KRAIT_PAGE_READONLY,
    KRAIT_PAGE_READWRITE, KRAIT_PAGE_WRITECOMBINE, KRAIT_STATUS_ABI_MISMATCH,
    KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_SUCCESS, KRAIT_UMA_GPU_COHERENT, KRAIT_UMA_GPU_READONLY,
    KRAIT_UMA_MEM_GRAPHICS, KRAIT_UMA_NONE, KRAIT_UMA_PAGE_2M, KRAIT_UMA_PAGE_64K,
    KRAIT_UMA_WRITE_COMBINE, KRAIT_UNIX_ABI_VERSION,
};

const KRAIT_MEM_DECOMMIT: u32 = 0x0000_4000;
const KRAIT_PAGE_EXECUTE: u32 = 0x10;
const KRAIT_PAGE_WRITECOPY: u32 = 0x08;
const KRAIT_PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
const KRAIT_PAGE_GUARD: u32 = 0x100;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ops::Bound;
use std::ptr;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};

fn read_unpoisoned<T>(rw: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    rw.read().unwrap_or_else(|e| e.into_inner())
}

fn write_unpoisoned<T>(rw: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    rw.write().unwrap_or_else(|e| e.into_inner())
}

pub type XMemAllocHookFn = unsafe extern "win64" fn(size: u64, attributes: u64) -> *mut c_void;
pub type XMemFreeHookFn = unsafe extern "win64" fn(ptr_val: *mut c_void, attributes: u64);

static XMEM_ALLOC_HOOK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static XMEM_FREE_HOOK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRange {
    pub offset: u64,
    pub size: u64,
}

#[derive(Debug)]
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
    pub dirty_bitmap: Vec<AtomicU64>,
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

fn align_up(value: u64, alignment: u64) -> Option<u64> {
    if alignment == 0 {
        return Some(value);
    }
    value
        .checked_add(alignment - 1)
        .map(|v| v & !(alignment - 1))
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
    win_protect_to_posix_checked(win_protect).unwrap_or(libc::PROT_READ | libc::PROT_WRITE)
}

fn win_protect_to_posix_checked(win_protect: u32) -> Option<libc::c_int> {
    if (win_protect & KRAIT_PAGE_GUARD) != 0 {
        return Some(libc::PROT_NONE);
    }
    match win_protect & 0xFF {
        KRAIT_PAGE_NOACCESS => Some(libc::PROT_NONE),
        KRAIT_PAGE_READONLY => Some(libc::PROT_READ),
        KRAIT_PAGE_READWRITE | KRAIT_PAGE_WRITECOPY => Some(libc::PROT_READ | libc::PROT_WRITE),
        KRAIT_PAGE_EXECUTE => Some(libc::PROT_EXEC),
        KRAIT_PAGE_EXECUTE_READ => Some(libc::PROT_READ | libc::PROT_EXEC),
        KRAIT_PAGE_EXECUTE_READWRITE | KRAIT_PAGE_EXECUTE_WRITECOPY => {
            Some(libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC)
        }
        _ => None,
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

    fn set_dirty_bits(region: &UmaRegion, start_va: u64, end_va: u64) {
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
            if let Some(slot) = region.dirty_bitmap.get(word) {
                slot.fetch_or(1u64 << bit, Ordering::Release);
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
        let host_ps = host_page_size();
        if region.size == 0
            || region.page_size == 0
            || !region.page_size.is_power_of_two()
            || u64::from(region.page_size) < host_ps
            || !region.base_va.is_multiple_of(host_ps)
            || !region.size.is_multiple_of(host_ps)
        {
            return false;
        }
        let Some(end_va) = region.base_va.checked_add(region.size) else {
            return false;
        };
        let pages = Self::page_count_for(region.size, region.page_size);
        let Some(words) = pages.checked_add(63).map(|p| p / 64) else {
            return false;
        };
        let mut bitmap = Vec::new();
        if bitmap.try_reserve_exact(words).is_err() {
            return false;
        }
        bitmap.resize_with(words, || AtomicU64::new(0));
        region.dirty_bitmap = bitmap;

        let mut map = write_unpoisoned(&self.regions);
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
        write_unpoisoned(&self.regions).remove(&base_va).is_some()
    }

    fn free_exact_owned(&self, base_va: u64) -> i32 {
        let mut map = write_unpoisoned(&self.regions);
        let Some(region) = map.remove(&base_va) else {
            return 0;
        };
        if region.owned_mapping {
            return i32::from(
                unsafe { libc::munmap(base_va as *mut c_void, region.size as usize) } == 0,
            );
        }
        1
    }

    pub fn lookup(&self, va: u64) -> Option<UmaRegionSnapshot> {
        let map = read_unpoisoned(&self.regions);
        let base = Self::find_containing(&map, va)?;
        map.get(&base).map(UmaRegionSnapshot::from_region)
    }

    /// Lock-free-attempt lookup safe to call from crash-reporting paths where blocking on
    /// a held write lock could deadlock.
    pub fn try_lookup(&self, va: u64) -> Option<UmaRegionSnapshot> {
        let map = self.regions.try_read().ok()?;
        let base = Self::find_containing(&map, va)?;
        map.get(&base).map(UmaRegionSnapshot::from_region)
    }

    pub fn update_protect(&self, va: u64, size: u64, win_protect: u32) -> bool {
        if size == 0 {
            return false;
        }
        let Some(end_va) = va.checked_add(size) else {
            return false;
        };
        let mut map = write_unpoisoned(&self.regions);
        let Some(base) = Self::find_containing(&map, va) else {
            return false;
        };
        if let Some(r) = map.get_mut(&base) {
            if end_va > r.base_va.saturating_add(r.size) {
                return false;
            }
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
        let map = read_unpoisoned(&self.regions);
        let start = map.range(..=va).next_back().map(|(&k, _)| k).unwrap_or(va);
        for (&base, region) in map.range(start..end) {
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
                let Some(aligned_hi) = align_up(hi, ps) else {
                    continue;
                };
                let prot =
                    win_protect_to_posix(region.win_protect) | libc::PROT_READ | libc::PROT_WRITE;
                let rc = unsafe {
                    libc::mprotect(
                        aligned_lo as *mut c_void,
                        (aligned_hi - aligned_lo) as usize,
                        prot,
                    )
                };
                if rc != 0 {
                    continue;
                }
            }
            Self::set_dirty_bits(region, lo, hi);
            region.pre_io_writable_count += 1;
            touched = true;
        }
        touched
    }

    pub fn drain_dirty_ranges(&self, base_va: u64, out: &mut Vec<PageRange>) {
        let map = read_unpoisoned(&self.regions);
        let Some(r) = map.get(&base_va) else {
            return;
        };
        let total_pages = Self::page_count_for(r.size, r.page_size);
        let ps = u64::from(r.page_size);
        let mut in_run = false;
        let mut run_start = 0u64;
        let mut run_end = 0u64;

        for (wi, word) in r.dirty_bitmap.iter().enumerate() {
            let mut bits = word.swap(0, Ordering::AcqRel);
            if bits == 0 {
                if in_run {
                    out.push(PageRange {
                        offset: run_start,
                        size: run_end - run_start,
                    });
                    in_run = false;
                }
                continue;
            }
            let base_page = wi * 64;
            while bits != 0 {
                let bi = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let page = base_page + bi;
                if page >= total_pages {
                    break;
                }
                let p_start = (page as u64) * ps;
                let p_end = p_start.saturating_add(ps).min(r.size);
                if in_run && p_start == run_end {
                    run_end = p_end;
                } else {
                    if in_run {
                        out.push(PageRange {
                            offset: run_start,
                            size: run_end - run_start,
                        });
                    }
                    in_run = true;
                    run_start = p_start;
                    run_end = p_end;
                }
            }
        }
        if in_run && run_start < run_end {
            out.push(PageRange {
                offset: run_start,
                size: run_end - run_start,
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
        read_unpoisoned(&self.regions)
            .values()
            .map(UmaRegionSnapshot::from_region)
            .collect()
    }

    pub fn region_count(&self) -> usize {
        read_unpoisoned(&self.regions).len()
    }

    pub fn total_allocated_bytes(&self) -> u64 {
        read_unpoisoned(&self.regions)
            .values()
            .map(|r| r.size)
            .sum()
    }

    pub fn clear(&self) {
        write_unpoisoned(&self.regions).clear();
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
    let Some(mut posix_prot) = win_protect_to_posix_checked(protect) else {
        return ptr::null_mut();
    };
    let host_ps = host_page_size();

    // Handle two-phase MEM_COMMIT (without MEM_RESERVE) on an existing owned reserved region.
    if !base.is_null()
        && (alloc_type & KRAIT_MEM_COMMIT) != 0
        && (alloc_type & KRAIT_MEM_RESERVE) == 0
    {
        let va = base as u64;
        let Some(raw_end) = va.checked_add(size) else {
            return ptr::null_mut();
        };
        let m_lo = align_down(va, host_ps);
        let Some(m_hi) = align_up(raw_end, host_ps) else {
            return ptr::null_mut();
        };
        let mut map = write_unpoisoned(&UmaRegionRegistry::instance().regions);
        let Some(reg_base) = UmaRegionRegistry::find_containing(&map, va) else {
            return ptr::null_mut();
        };
        let Some(region) = map.get_mut(&reg_base) else {
            return ptr::null_mut();
        };
        if !region.owned_mapping {
            return ptr::null_mut();
        }
        let Some(reg_end) = region.base_va.checked_add(region.size) else {
            return ptr::null_mut();
        };
        if m_lo < region.base_va || m_hi > reg_end {
            return ptr::null_mut();
        }
        if libc::mprotect(m_lo as *mut c_void, (m_hi - m_lo) as usize, posix_prot) != 0 {
            return ptr::null_mut();
        }
        region.win_protect = protect;
        return base;
    }

    // Reserve-only allocations must stay inaccessible (PROT_NONE) until committed.
    if (alloc_type & KRAIT_MEM_RESERVE) != 0 && (alloc_type & KRAIT_MEM_COMMIT) == 0 {
        posix_prot = libc::PROT_NONE;
    }

    let logical_page = if (alloc_type & KRAIT_MEM_LARGE_PAGES) != 0 {
        2_097_152u32
    } else if (alloc_type & KRAIT_MEM_GRAPHICS) != 0 {
        65_536u32
    } else {
        host_ps as u32
    };
    let page_u64 = u64::from(logical_page);
    let Some(aligned_size) = align_up(size, page_u64) else {
        return ptr::null_mut();
    };

    let mapped = if page_u64 > host_ps {
        let mut hint_mapped: Option<*mut c_void> = None;
        if !base.is_null() && (base as u64).is_multiple_of(page_u64) {
            let raw = libc::mmap(
                base,
                aligned_size as usize,
                posix_prot,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            );
            if raw != libc::MAP_FAILED {
                if (raw as u64).is_multiple_of(page_u64) {
                    hint_mapped = Some(raw);
                } else {
                    libc::munmap(raw, aligned_size as usize);
                }
            }
        }
        if let Some(m) = hint_mapped {
            m
        } else {
            let extra = page_u64 - host_ps;
            let Some(over_size) = aligned_size.checked_add(extra) else {
                return ptr::null_mut();
            };
            let raw = libc::mmap(
                ptr::null_mut(),
                over_size as usize,
                posix_prot,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            );
            if raw == libc::MAP_FAILED {
                return ptr::null_mut();
            }
            let raw_va = raw as u64;
            let Some(aligned_va) = align_up(raw_va, page_u64) else {
                libc::munmap(raw, over_size as usize);
                return ptr::null_mut();
            };
            let head_trim = aligned_va - raw_va;
            if head_trim > 0 {
                libc::munmap(raw, head_trim as usize);
            }
            let tail_start = aligned_va + aligned_size;
            let raw_end = raw_va + over_size;
            if raw_end > tail_start {
                libc::munmap(tail_start as *mut c_void, (raw_end - tail_start) as usize);
            }
            aligned_va as *mut c_void
        }
    } else {
        let raw = libc::mmap(
            base,
            aligned_size as usize,
            posix_prot,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        if raw == libc::MAP_FAILED {
            return ptr::null_mut();
        }
        raw
    };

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
pub unsafe extern "win64" fn XMemVirtualFree(base: *mut c_void, size: u64, free_type: u32) -> i32 {
    if base.is_null() {
        return 0;
    }
    let is_release = (free_type & KRAIT_MEM_RELEASE) != 0;
    let is_decommit = (free_type & KRAIT_MEM_DECOMMIT) != 0;
    if is_release == is_decommit {
        return 0;
    }
    if is_release {
        return UmaRegionRegistry::instance().free_exact_owned(base as u64);
    }
    let va = base as u64;
    let mut map = UmaRegionRegistry::instance().regions.write().unwrap();
    let Some(reg_base) = UmaRegionRegistry::find_containing(&map, va) else {
        return 0;
    };
    let Some(region) = map.get_mut(&reg_base) else {
        return 0;
    };
    if !region.owned_mapping {
        return 0;
    }
    let Some(reg_end) = region.base_va.checked_add(region.size) else {
        return 0;
    };
    let (m_lo, m_hi) = if size == 0 {
        if va != region.base_va {
            return 0;
        }
        (region.base_va, reg_end)
    } else {
        let ps = host_page_size();
        let Some(raw_end) = va.checked_add(size) else {
            return 0;
        };
        let lo = align_down(va, ps);
        let Some(hi) = align_up(raw_end, ps) else {
            return 0;
        };
        if lo < region.base_va || hi > reg_end {
            return 0;
        }
        (lo, hi)
    };
    let len = (m_hi - m_lo) as usize;
    if libc::mprotect(m_lo as *mut c_void, len, libc::PROT_NONE) != 0 {
        return 0;
    }
    let _ = libc::madvise(m_lo as *mut c_void, len, libc::MADV_DONTNEED);
    if m_lo == region.base_va && m_hi == reg_end {
        region.win_protect = KRAIT_PAGE_NOACCESS;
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
    let Some(posix_prot) = win_protect_to_posix_checked(new_protect) else {
        return 0;
    };
    let va = base as u64;
    let Some(end_va) = va.checked_add(size) else {
        return 0;
    };
    let ps = host_page_size();
    let aligned_start = align_down(va, ps);
    let Some(aligned_end) = align_up(end_va, ps) else {
        return 0;
    };

    let mut map = UmaRegionRegistry::instance().regions.write().unwrap();
    let Some(reg_base) = UmaRegionRegistry::find_containing(&map, va) else {
        return 0;
    };
    let Some(region) = map.get_mut(&reg_base) else {
        return 0;
    };
    if !region.owned_mapping {
        return 0;
    }
    let Some(reg_end) = region.base_va.checked_add(region.size) else {
        return 0;
    };
    if aligned_start < region.base_va || aligned_end > reg_end {
        return 0;
    }
    let prev = region.win_protect;
    if libc::mprotect(
        aligned_start as *mut c_void,
        (aligned_end - aligned_start) as usize,
        posix_prot,
    ) != 0
    {
        return 0;
    }
    region.win_protect = new_protect;
    if !old_protect.is_null() {
        *old_protect = prev;
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XMemVirtualQuery(
    addr: *const c_void,
    out: *mut KraitUmaQueryParams,
) -> i32 {
    if out.is_null() {
        return KRAIT_STATUS_ABI_MISMATCH;
    }
    if (*out).abi_version != KRAIT_UNIX_ABI_VERSION {
        (*out).out_status = KRAIT_STATUS_ABI_MISMATCH;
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
