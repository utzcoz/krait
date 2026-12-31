// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use krait_abi::{
    KraitUmaQueryParams, KRAIT_MEM_COMMIT, KRAIT_MEM_GRAPHICS, KRAIT_MEM_LARGE_PAGES,
    KRAIT_MEM_RELEASE, KRAIT_MEM_RESERVE, KRAIT_PAGE_EXECUTE_READ, KRAIT_PAGE_EXECUTE_READWRITE,
    KRAIT_PAGE_GPU_COHERENT, KRAIT_PAGE_GPU_READONLY, KRAIT_PAGE_NOACCESS, KRAIT_PAGE_READONLY,
    KRAIT_PAGE_READWRITE, KRAIT_PAGE_WRITECOMBINE, KRAIT_STATUS_ABI_MISMATCH,
    KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_SUCCESS, KRAIT_UMA_GPU_COHERENT, KRAIT_UMA_GPU_READONLY,
    KRAIT_UMA_MEM_GRAPHICS, KRAIT_UMA_PAGE_2M, KRAIT_UMA_PAGE_64K, KRAIT_UMA_WRITE_COMBINE,
    KRAIT_UNIX_ABI_VERSION,
};
use krait_xmem::{
    host_page_size, win_protect_to_posix, KraitVirtualAlloc, KraitVirtualFree, PageRange,
    UmaRegion, UmaRegionRegistry, XMemAlloc, XMemAllocDefault, XMemFree, XMemFreeDefault,
    XMemGetAllocationSize, XMemSetAllocationHooks, XMemVirtualAlloc, XMemVirtualFree,
    XMemVirtualProtect, XMemVirtualQuery,
};

fn test_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

static HOOK_ALLOC_CALLS: AtomicU64 = AtomicU64::new(0);
static HOOK_FREE_CALLS: AtomicU64 = AtomicU64::new(0);

unsafe extern "win64" fn custom_alloc(size: u64, attrs: u64) -> *mut c_void {
    HOOK_ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
    XMemAllocDefault(size, attrs)
}

unsafe extern "win64" fn custom_free(ptr_val: *mut c_void, attrs: u64) {
    HOOK_FREE_CALLS.fetch_add(1, Ordering::Relaxed);
    XMemFreeDefault(ptr_val, attrs);
}

#[test]
fn protect_flag_translation_and_host_page_size() {
    assert!(host_page_size().is_power_of_two());
    assert!(host_page_size() >= 4096);
    assert_eq!(win_protect_to_posix(KRAIT_PAGE_NOACCESS), libc::PROT_NONE);
    assert_eq!(win_protect_to_posix(KRAIT_PAGE_READONLY), libc::PROT_READ);
    assert_eq!(
        win_protect_to_posix(KRAIT_PAGE_READWRITE),
        libc::PROT_READ | libc::PROT_WRITE
    );
    assert_eq!(
        win_protect_to_posix(KRAIT_PAGE_EXECUTE_READ),
        libc::PROT_READ | libc::PROT_EXEC
    );
    assert_eq!(
        win_protect_to_posix(KRAIT_PAGE_EXECUTE_READWRITE),
        libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC
    );
    assert_eq!(
        win_protect_to_posix(0xFF),
        libc::PROT_READ | libc::PROT_WRITE
    );
}

#[test]
fn virtual_alloc_4k_64k_2m_and_flags() {
    let _g = test_lock().lock().unwrap();
    unsafe {
        let p4 = XMemVirtualAlloc(
            ptr::null_mut(),
            128,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!p4.is_null());
        assert_eq!(XMemGetAllocationSize(p4), host_page_size());

        let p64 = XMemVirtualAlloc(
            ptr::null_mut(),
            1000,
            KRAIT_MEM_COMMIT | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE | KRAIT_PAGE_GPU_COHERENT | KRAIT_PAGE_WRITECOMBINE,
        );
        assert!(!p64.is_null());
        let mut q = KraitUmaQueryParams {
            abi_version: KRAIT_UNIX_ABI_VERSION,
            ..Default::default()
        };
        assert_eq!(XMemVirtualQuery(p64, &mut q), KRAIT_STATUS_SUCCESS);
        assert_eq!(q.out_found, 1);
        assert_eq!(q.out_page_size_bytes, 65_536);
        assert_eq!(q.out_size, 65_536);
        assert_ne!(q.out_flags & KRAIT_UMA_MEM_GRAPHICS, 0);
        assert_ne!(q.out_flags & KRAIT_UMA_PAGE_64K, 0);
        assert_ne!(q.out_flags & KRAIT_UMA_GPU_COHERENT, 0);
        assert_ne!(q.out_flags & KRAIT_UMA_WRITE_COMBINE, 0);

        let p2m = KraitVirtualAlloc(
            ptr::null_mut(),
            4096,
            KRAIT_MEM_COMMIT | KRAIT_MEM_LARGE_PAGES,
            KRAIT_PAGE_READWRITE | KRAIT_PAGE_GPU_READONLY,
        );
        assert!(!p2m.is_null());
        assert_eq!(XMemVirtualQuery(p2m, &mut q), KRAIT_STATUS_SUCCESS);
        assert_eq!(q.out_page_size_bytes, 2_097_152);
        assert_eq!(q.out_size, 2_097_152);
        assert_ne!(q.out_flags & KRAIT_UMA_PAGE_2M, 0);
        assert_ne!(q.out_flags & KRAIT_UMA_GPU_READONLY, 0);

        assert_eq!(KraitVirtualFree(p2m, 0, KRAIT_MEM_RELEASE), 1);
        assert_eq!(XMemVirtualFree(p64, 0, KRAIT_MEM_RELEASE), 1);
        assert_eq!(XMemVirtualFree(p4, 0, KRAIT_MEM_RELEASE), 1);
    }
}

#[test]
fn virtual_protect_query_and_invalid_inputs() {
    let _g = test_lock().lock().unwrap();
    unsafe {
        assert!(
            XMemVirtualAlloc(ptr::null_mut(), 0, KRAIT_MEM_COMMIT, KRAIT_PAGE_READWRITE).is_null()
        );
        assert_eq!(XMemVirtualFree(ptr::null_mut(), 0, KRAIT_MEM_RELEASE), 0);
        assert_eq!(
            XMemVirtualProtect(ptr::null_mut(), 4096, KRAIT_PAGE_READONLY, ptr::null_mut()),
            0
        );
        assert_eq!(
            XMemVirtualProtect(0x1000 as *mut _, 0, KRAIT_PAGE_READONLY, ptr::null_mut()),
            0
        );
        assert_eq!(XMemGetAllocationSize(ptr::null()), 0);
        assert_eq!(
            XMemVirtualQuery(ptr::null(), ptr::null_mut()),
            KRAIT_STATUS_ABI_MISMATCH
        );
        let mut bad_q = KraitUmaQueryParams::default();
        assert_eq!(
            XMemVirtualQuery(ptr::null(), &mut bad_q),
            KRAIT_STATUS_ABI_MISMATCH
        );
        let mut miss_q = KraitUmaQueryParams {
            abi_version: KRAIT_UNIX_ABI_VERSION,
            ..Default::default()
        };
        assert_eq!(
            XMemVirtualQuery(0xDEADBEEF000usize as *const _, &mut miss_q),
            KRAIT_STATUS_NOT_FOUND
        );
        assert_eq!(miss_q.out_found, 0);

        let p = XMemVirtualAlloc(
            ptr::null_mut(),
            8192,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!p.is_null());
        assert_eq!(XMemVirtualFree(p, 0, 0), 0);
        assert_eq!(
            XMemVirtualFree((p as usize + 4096) as *mut _, 0, KRAIT_MEM_RELEASE),
            0
        );
        assert_eq!(XMemGetAllocationSize((p as usize + 4096) as *const _), 0);

        let mut old = 0u32;
        assert_eq!(
            XMemVirtualProtect(p, 4096, KRAIT_PAGE_READONLY, &mut old),
            1
        );
        assert_eq!(old, KRAIT_PAGE_READWRITE);
        assert!(
            UmaRegionRegistry::instance().mark_cpu_range_writable_before_kernel_io(p as u64, 4096)
        );
        let snap = UmaRegionRegistry::instance().lookup(p as u64).unwrap();
        assert_eq!(snap.pre_io_writable_count, 1);

        assert_eq!(XMemVirtualFree(p, 0, KRAIT_MEM_RELEASE), 1);
    }
}

#[test]
fn region_registry_overlap_rejection_dirty_coalescing_and_bind() {
    let _g = test_lock().lock().unwrap();
    let reg = UmaRegionRegistry::instance();
    let base = 0x5000_0000_0000u64;
    let r = UmaRegion {
        base_va: base,
        size: 16 * 4096,
        page_size: 4096,
        ..UmaRegion::default()
    };
    let count_before = reg.region_count();
    let bytes_before = reg.total_allocated_bytes();
    assert!(!reg.register(UmaRegion {
        base_va: base,
        size: 0,
        page_size: 4096,
        ..UmaRegion::default()
    }));
    assert!(!reg.register(UmaRegion {
        base_va: u64::MAX - 10,
        size: 4096,
        page_size: 4096,
        ..UmaRegion::default()
    }));
    assert!(reg.register(r));
    assert!(!reg.register(UmaRegion {
        base_va: base + 4096,
        size: 4096,
        page_size: 4096,
        ..UmaRegion::default()
    }));
    assert!(!reg.register(UmaRegion {
        base_va: base - 4096,
        size: 8192,
        page_size: 4096,
        ..UmaRegion::default()
    }));
    assert_eq!(reg.region_count(), count_before + 1);
    assert_eq!(reg.total_allocated_bytes(), bytes_before + 16 * 4096);

    reg.mark_cpu_dirty_range(base + 4096, 8192);
    reg.mark_cpu_dirty_range(base + 12 * 4096, 4096);
    reg.mark_cpu_dirty_range(base, 0);
    let mut dirty = Vec::new();
    reg.drain_dirty_ranges(base, &mut dirty);
    assert_eq!(
        dirty,
        vec![
            PageRange {
                offset: 4096,
                size: 8192
            },
            PageRange {
                offset: 12 * 4096,
                size: 4096
            }
        ]
    );
    dirty.clear();
    reg.drain_dirty_ranges(base, &mut dirty);
    assert!(dirty.is_empty());

    assert!(reg.bind_vulkan_buffer(base, 0x1111, 0x2222));
    assert!(!reg.bind_vulkan_buffer(base + 0x9999_0000, 1, 2));
    let snap = reg.lookup(base + 100).unwrap();
    assert_eq!(snap.vk_buffer, 0x1111);
    assert_eq!(snap.vk_device_addr, 0x2222);
    assert!(!reg.update_protect(base, 0, KRAIT_PAGE_READONLY));
    assert!(reg.update_protect(base, 4096, KRAIT_PAGE_READONLY));
    assert!(reg.snapshot_all().iter().any(|s| s.base_va == base));
    assert!(!reg.mark_cpu_range_writable_before_kernel_io(base, 0));
    assert!(reg.unregister(base));
    assert!(!reg.unregister(base));
}

#[test]
fn alloc_default_and_hooks() {
    let _g = test_lock().lock().unwrap();
    HOOK_ALLOC_CALLS.store(0, Ordering::Relaxed);
    HOOK_FREE_CALLS.store(0, Ordering::Relaxed);
    unsafe {
        let p_def = XMemAllocDefault(4096, 0);
        assert!(!p_def.is_null());
        assert_eq!(XMemGetAllocationSize(p_def), 65_536);
        XMemFreeDefault(p_def, 0);
        assert_eq!(HOOK_ALLOC_CALLS.load(Ordering::Relaxed), 0);

        XMemSetAllocationHooks(Some(custom_alloc), Some(custom_free));
        let p = XMemAlloc(4096, 0x123);
        assert!(!p.is_null());
        assert_eq!(HOOK_ALLOC_CALLS.load(Ordering::Relaxed), 1);
        XMemFree(p, 0x123);
        assert_eq!(HOOK_FREE_CALLS.load(Ordering::Relaxed), 1);

        XMemSetAllocationHooks(None, None);
        let p2 = XMemAlloc(4096, 0);
        assert!(!p2.is_null());
        XMemFree(p2, 0);
        assert_eq!(HOOK_ALLOC_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(HOOK_FREE_CALLS.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn xmem_hardening_regressions() {
    let _g = test_lock().lock().unwrap();
    unsafe {
        // 1. Graphics allocation is 64 KiB aligned.
        let gfx = XMemVirtualAlloc(
            ptr::null_mut(),
            4096,
            KRAIT_MEM_RESERVE | KRAIT_MEM_COMMIT | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!gfx.is_null());
        assert_eq!((gfx as u64) % 65_536, 0);

        // 2. Out-of-bounds XMemVirtualProtect is rejected without mutating old_protect.
        let mut old = 0xCAFEu32;
        assert_eq!(
            XMemVirtualProtect(gfx, 128 * 1024, KRAIT_PAGE_READONLY, &mut old),
            0
        );
        assert_eq!(old, 0xCAFEu32);
        assert_eq!(XMemVirtualFree(gfx, 0, KRAIT_MEM_RELEASE), 1);

        // 3. Two-phase MEM_RESERVE then MEM_COMMIT updates protection in place.
        let res = XMemVirtualAlloc(
            ptr::null_mut(),
            8192,
            KRAIT_MEM_RESERVE,
            KRAIT_PAGE_NOACCESS,
        );
        assert!(!res.is_null());
        let comm = XMemVirtualAlloc(res, 4096, KRAIT_MEM_COMMIT, KRAIT_PAGE_READWRITE);
        assert_eq!(comm, res);
        let mut q = KraitUmaQueryParams {
            abi_version: KRAIT_UNIX_ABI_VERSION,
            ..Default::default()
        };
        assert_eq!(XMemVirtualQuery(res, &mut q), KRAIT_STATUS_SUCCESS);
        assert_eq!(q.out_win_protect, KRAIT_PAGE_READWRITE);
        assert_eq!(XMemVirtualFree(res, 0, KRAIT_MEM_RELEASE), 1);

        // 4. PAGE_GUARD maps to PROT_NONE; non-power-of-two page_size is rejected.
        assert_eq!(win_protect_to_posix(0x104), libc::PROT_NONE);
        assert!(!UmaRegionRegistry::instance().register(UmaRegion {
            base_va: 0x6000_0000_0000,
            size: 65_536,
            page_size: 3000,
            ..UmaRegion::default()
        }));

        // 5. ABI mismatch sets out_status when out is non-null.
        let mut bad_q = KraitUmaQueryParams {
            abi_version: KRAIT_UNIX_ABI_VERSION.wrapping_add(1),
            out_status: 0,
            ..Default::default()
        };
        assert_eq!(
            XMemVirtualQuery(ptr::null(), &mut bad_q),
            KRAIT_STATUS_ABI_MISMATCH
        );
        assert_eq!(bad_q.out_status, KRAIT_STATUS_ABI_MISMATCH);

        // 6. Unaligned two-phase MEM_COMMIT near end of reserved region succeeds.
        let r2 = XMemVirtualAlloc(
            ptr::null_mut(),
            8192,
            KRAIT_MEM_RESERVE,
            KRAIT_PAGE_NOACCESS,
        );
        assert!(!r2.is_null());
        let tail = (r2 as u64 + 4096 + 16) as *mut c_void;
        assert_eq!(
            XMemVirtualAlloc(tail, 100, KRAIT_MEM_COMMIT, KRAIT_PAGE_READWRITE),
            tail
        );
        // 7. MEM_DECOMMIT (0x4000) succeeds and updates full-region protection.
        const MEM_DECOMMIT: u32 = 0x0000_4000;
        assert_eq!(XMemVirtualFree(r2, 4096, MEM_DECOMMIT), 1);
        assert_eq!(XMemVirtualFree(r2, 0, MEM_DECOMMIT), 1);
        let mut q2 = KraitUmaQueryParams {
            abi_version: KRAIT_UNIX_ABI_VERSION,
            ..Default::default()
        };
        assert_eq!(XMemVirtualQuery(r2, &mut q2), KRAIT_STATUS_SUCCESS);
        assert_eq!(q2.out_win_protect, KRAIT_PAGE_NOACCESS);
        assert_eq!(XMemVirtualFree(r2, 0, KRAIT_MEM_RELEASE), 1);

        // 8. Non-null misaligned base hint with MEM_GRAPHICS still returns 64 KiB aligned base.
        let hint = 0x4100_0000_1000u64 as *mut c_void;
        let gfx2 = XMemVirtualAlloc(
            hint,
            4096,
            KRAIT_MEM_RESERVE | KRAIT_MEM_COMMIT | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!gfx2.is_null());
        assert_eq!((gfx2 as u64) % 65_536, 0);
        assert_eq!(XMemVirtualFree(gfx2, 0, KRAIT_MEM_RELEASE), 1);

        // 9. register() rejects unaligned base/size; XMemVirtualProtect rejects non-owned regions.
        let ps = host_page_size();
        assert!(!UmaRegionRegistry::instance().register(UmaRegion {
            base_va: 0x6100_0000_0001,
            size: ps,
            page_size: ps as u32,
            ..UmaRegion::default()
        }));
        assert!(!UmaRegionRegistry::instance().register(UmaRegion {
            base_va: 0x6100_0000_0000,
            size: ps + 1,
            page_size: ps as u32,
            ..UmaRegion::default()
        }));
        let non_owned_base = 0x6200_0000_0000u64;
        assert!(UmaRegionRegistry::instance().register(UmaRegion {
            base_va: non_owned_base,
            size: ps,
            page_size: ps as u32,
            owned_mapping: false,
            ..UmaRegion::default()
        }));
        assert_eq!(
            XMemVirtualProtect(
                non_owned_base as *mut c_void,
                ps,
                KRAIT_PAGE_READONLY,
                ptr::null_mut()
            ),
            0
        );
        assert!(UmaRegionRegistry::instance().unregister(non_owned_base));
    }
}
