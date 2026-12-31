// SPDX-License-Identifier: GPL-3.0-only

use krait_abi::{
    KraitUmaQueryParams, KraitUmaRangeParams, KRAIT_CONSOLE_DEVICE_SERIES_S,
    KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_KX_UFFD_ENABLE, KRAIT_KX_UMA_PRE_KERNEL_IO,
    KRAIT_KX_UMA_QUERY, KRAIT_MEM_COMMIT, KRAIT_MEM_GRAPHICS, KRAIT_MEM_LARGE_PAGES,
    KRAIT_MEM_RELEASE, KRAIT_MEM_RESERVE, KRAIT_PAGE_GPU_COHERENT, KRAIT_PAGE_READONLY,
    KRAIT_PAGE_READWRITE, KRAIT_PAGE_WRITECOMBINE, KRAIT_STATUS_ABI_MISMATCH,
    KRAIT_STATUS_NOT_SUPPORTED, KRAIT_STATUS_NO_MEMORY, KRAIT_STATUS_SUCCESS,
    KRAIT_UMA_GPU_COHERENT, KRAIT_UMA_MEM_GRAPHICS, KRAIT_UMA_PAGE_2M, KRAIT_UMA_WRITE_COMBINE,
    KRAIT_UNIX_ABI_VERSION,
};
use krait_kernelx::log::{KraitLogger, LogChannel, LogLevel};
use krait_kernelx::{
    krait_kernelx_get_memory_budget, krait_kernelx_set_profile, krait_kernelx_unix_call,
    KraitConvertThreadToFiber, KraitCreateFiber, KraitDeleteFiber, KraitGetFiberData,
    KraitGetLogicalProcessorInformationEx, KraitGetSystemInfo, KraitProcessorRelation,
    KraitQueryPerformanceCounter, KraitQueryPerformanceFrequency, KraitResolveGamePath,
    KraitSetThreadAffinityMask, KraitSetThreadIdealProcessor, KraitSleep, KraitSwitchToFiber,
    KraitSystemInfo, KraitWaitOnAddress, KraitWakeByAddressSingle, TopologyMapper,
    XSystemGetDeviceType, KRAIT_RELATION_PROCESSOR_CORE,
};
use krait_telemetry::{
    etw_event_count, pix_current_breadcrumb, pix_marker_count, reset_telemetry_counters,
    EtwEventRegister, EtwEventUnregister, EtwEventWrite, PIXBeginEvent, PIXEndEvent, PIXSetMarker,
};
use krait_xmem::{
    KraitVirtualAlloc, KraitVirtualFree, PageRange, UmaRegionRegistry, XMemVirtualAlloc,
    XMemVirtualFree, XMemVirtualProtect, XMemVirtualQuery,
};
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::ptr;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread;

struct FiberTestCtx {
    main_fiber: *mut c_void,
    value: i32,
}

extern "win64" fn test_fiber_proc(param: *mut c_void) {
    unsafe {
        let ctx = &mut *param.cast::<FiberTestCtx>();
        assert_eq!(KraitGetFiberData(), param);
        ctx.value = 42;
        KraitSwitchToFiber(ctx.main_fiber);
    }
}

#[test]
fn kernelx_unit_suite() {
    let reg = UmaRegionRegistry::instance();
    reg.clear();

    unsafe {
        // Test XMemVirtualAlloc, dirty-page tracking, pre-kernel I/O, protect, query, and free.
        let ptr = XMemVirtualAlloc(
            std::ptr::null_mut(),
            131_072,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE | KRAIT_PAGE_GPU_COHERENT,
        );
        assert!(!ptr.is_null());
        assert_eq!(reg.region_count(), 1);
        assert_eq!(reg.total_allocated_bytes(), 131_072);

        let base_va = ptr as u64;
        let mut qp = KraitUmaQueryParams {
            abi_version: KRAIT_UNIX_ABI_VERSION,
            ..Default::default()
        };
        assert_eq!(XMemVirtualQuery(ptr, &mut qp), KRAIT_STATUS_SUCCESS);
        assert_eq!(qp.out_found, 1);
        assert_eq!(qp.out_base_va, base_va);
        assert_eq!(qp.out_size, 131_072);
        assert_eq!(qp.out_page_size_bytes, 65_536);
        assert_ne!(qp.out_flags & KRAIT_UMA_MEM_GRAPHICS, 0);
        assert_ne!(qp.out_flags & KRAIT_UMA_GPU_COHERENT, 0);

        let mut bad_qp = KraitUmaQueryParams {
            abi_version: KRAIT_UNIX_ABI_VERSION + 99,
            ..Default::default()
        };
        assert_eq!(
            krait_kernelx_unix_call(
                KRAIT_KX_UMA_QUERY,
                (&mut bad_qp as *mut KraitUmaQueryParams).cast()
            ),
            KRAIT_STATUS_ABI_MISMATCH
        );

        let mut old_prot = 0u32;
        assert_eq!(
            XMemVirtualProtect(ptr, 65_536, KRAIT_PAGE_READONLY, &mut old_prot),
            1
        );
        assert_ne!(old_prot & KRAIT_PAGE_READWRITE, 0);

        let mut io_params = KraitUmaRangeParams {
            abi_version: KRAIT_UNIX_ABI_VERSION,
            base_va,
            size: 65_536,
            ..Default::default()
        };
        assert_eq!(
            krait_kernelx_unix_call(
                KRAIT_KX_UMA_PRE_KERNEL_IO,
                (&mut io_params as *mut KraitUmaRangeParams).cast()
            ),
            KRAIT_STATUS_SUCCESS
        );

        let bytes = ptr.cast::<u8>();
        *bytes = 0x5A;
        *bytes.add(65_535) = 0xA5;

        let mut dirty: Vec<PageRange> = Vec::new();
        reg.drain_dirty_ranges(base_va, &mut dirty);
        assert_eq!(dirty.len(), 1);
        assert_eq!(dirty[0].offset, 0);
        assert_eq!(dirty[0].size, 65_536);

        dirty.clear();
        reg.drain_dirty_ranges(base_va, &mut dirty);
        assert!(dirty.is_empty());

        assert_eq!(XMemVirtualFree(ptr, 0, KRAIT_MEM_RELEASE), 1);
        assert_eq!(reg.region_count(), 0);

        // Test hardware profile budgets.
        let mut gpu_opt = 0u64;
        let mut std_mem = 0u64;
        krait_kernelx_set_profile(KRAIT_CONSOLE_DEVICE_SERIES_X);
        assert_eq!(XSystemGetDeviceType(), KRAIT_CONSOLE_DEVICE_SERIES_X);
        krait_kernelx_get_memory_budget(&mut gpu_opt, &mut std_mem);
        assert_eq!(gpu_opt, 10 * 1024 * 1024 * 1024);
        assert_eq!(std_mem, 6 * 1024 * 1024 * 1024);

        krait_kernelx_set_profile(KRAIT_CONSOLE_DEVICE_SERIES_S);
        assert_eq!(XSystemGetDeviceType(), KRAIT_CONSOLE_DEVICE_SERIES_S);
        krait_kernelx_get_memory_budget(&mut gpu_opt, &mut std_mem);
        assert_eq!(gpu_opt, 8 * 1024 * 1024 * 1024);
        assert_eq!(std_mem, 2 * 1024 * 1024 * 1024);

        // Test Zen 2 topology mapping.
        assert!(TopologyMapper::reported_logical_cpu_count() >= 1);
        assert_eq!(
            TopologyMapper::map_guest_mask_to_host_mask(0x3FFF, 32),
            0x3FFF
        );
        assert_eq!(
            TopologyMapper::map_guest_mask_to_host_mask(1 << 9, 8),
            1 << 1
        );
        assert_eq!(TopologyMapper::map_guest_mask_to_host_mask(0x3FFF, 4), 0x0F);

        // Test QPC timers.
        let mut freq = 0i64;
        let mut t0 = 0i64;
        let mut t1 = 0i64;
        assert_eq!(KraitQueryPerformanceFrequency(&mut freq), 1);
        assert_eq!(freq, 1_000_000_000);
        assert_eq!(KraitQueryPerformanceCounter(&mut t0), 1);
        assert_eq!(KraitQueryPerformanceCounter(&mut t1), 1);
        assert!(t1 >= t0);

        // Test logger channel parsing and JSON formatting.
        let logger = KraitLogger::instance();
        logger.configure("kernelx=debug,uma=error", true);
        assert!(logger.should_log(LogChannel::Kernelx, LogLevel::Debug));
        assert!(!logger.should_log(LogChannel::Kernelx, LogLevel::Trace));
        assert!(!logger.should_log(LogChannel::Uma, LogLevel::Warn));
        let line = logger.format_line(LogChannel::Kernelx, LogLevel::Info, "hello");
        assert!(line.contains("\"channel\":\"kernelx\""));

        // Test telemetry stubs and PIX breadcrumb stack.
        reset_telemetry_counters();
        let mut etw_handle = 0u64;
        assert_eq!(
            EtwEventRegister(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut etw_handle
            ),
            0
        );
        assert!(etw_handle > 0);
        assert_eq!(
            EtwEventWrite(etw_handle, std::ptr::null(), 0, std::ptr::null()),
            0
        );
        assert_eq!(EtwEventUnregister(etw_handle), 0);
        assert_eq!(etw_event_count(), 1);

        let frame = CString::new("Frame").unwrap();
        let shadow = CString::new("ShadowPass").unwrap();
        let flush = CString::new("Flush").unwrap();
        PIXBeginEvent(std::ptr::null_mut(), 0xFF0000, frame.as_ptr());
        assert_eq!(pix_current_breadcrumb(), "Frame");
        PIXBeginEvent(std::ptr::null_mut(), 0x00FF00, shadow.as_ptr());
        assert_eq!(pix_current_breadcrumb(), "Frame / ShadowPass");

        let worker_bc = thread::spawn(|| {
            let wname = CString::new("WorkerPass").unwrap();
            PIXBeginEvent(std::ptr::null_mut(), 0x112233, wname.as_ptr());
            let bc = pix_current_breadcrumb();
            PIXEndEvent(std::ptr::null_mut());
            assert!(pix_current_breadcrumb().is_empty());
            bc
        })
        .join()
        .unwrap();
        assert_eq!(worker_bc, "WorkerPass");
        assert_eq!(pix_current_breadcrumb(), "Frame / ShadowPass");
        PIXEndEvent(std::ptr::null_mut());
        assert_eq!(pix_current_breadcrumb(), "Frame");
        PIXSetMarker(std::ptr::null_mut(), 0x0000FF, flush.as_ptr());
        PIXEndEvent(std::ptr::null_mut());
        assert!(pix_current_breadcrumb().is_empty());
        assert_eq!(pix_marker_count(), 4);

        // Test 2 MiB large pages and write-combine UMA flags.
        let lp = XMemVirtualAlloc(
            std::ptr::null_mut(),
            4096,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS | KRAIT_MEM_LARGE_PAGES,
            KRAIT_PAGE_READWRITE | KRAIT_PAGE_WRITECOMBINE,
        );
        assert!(!lp.is_null());
        let mut lp_qp = KraitUmaQueryParams {
            abi_version: KRAIT_UNIX_ABI_VERSION,
            ..Default::default()
        };
        assert_eq!(XMemVirtualQuery(lp, &mut lp_qp), KRAIT_STATUS_SUCCESS);
        assert_eq!(lp_qp.out_page_size_bytes, 2_097_152);
        assert_eq!(lp_qp.out_size, 2_097_152);
        assert_ne!(lp_qp.out_flags & KRAIT_UMA_PAGE_2M, 0);
        assert_ne!(lp_qp.out_flags & KRAIT_UMA_WRITE_COMBINE, 0);
        assert_eq!(XMemVirtualFree(lp, 0, KRAIT_MEM_RELEASE), 1);

        // Test ERA-compatible KraitVirtualAlloc / KraitVirtualFree.
        let era = KraitVirtualAlloc(
            std::ptr::null_mut(),
            4096,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!era.is_null());
        assert_eq!(KraitVirtualFree(era, 0, KRAIT_MEM_RELEASE), 1);

        // Test KRAIT_KX_UFFD_ENABLE probe returns a valid status code.
        let uffd_rc = krait_kernelx_unix_call(KRAIT_KX_UFFD_ENABLE, std::ptr::null_mut());
        assert!(uffd_rc == KRAIT_STATUS_SUCCESS || uffd_rc == KRAIT_STATUS_NOT_SUPPORTED);

        // Test system info, logical processor relations, and ideal processor mapping.
        krait_kernelx_set_profile(KRAIT_CONSOLE_DEVICE_SERIES_X);
        let mut si = KraitSystemInfo::default();
        assert_eq!(KraitGetSystemInfo(&mut si), KRAIT_STATUS_SUCCESS);
        assert_eq!(si.processor_count, 14);
        assert_eq!(si.physical_core_count, 7);
        assert_eq!(si.gpu_optimal_bytes, 10 * 1024 * 1024 * 1024);

        let mut rel_count = 0u32;
        assert_eq!(
            KraitGetLogicalProcessorInformationEx(std::ptr::null_mut(), 0, &mut rel_count),
            KRAIT_STATUS_NO_MEMORY
        );
        assert!(rel_count > 7);
        let mut rels = vec![KraitProcessorRelation::default(); rel_count as usize];
        assert_eq!(
            KraitGetLogicalProcessorInformationEx(rels.as_mut_ptr(), rel_count, &mut rel_count),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(rels[0].kind, KRAIT_RELATION_PROCESSOR_CORE);
        assert!(KraitSetThreadIdealProcessor(9) < TopologyMapper::host_logical_cpu_count());

        // Test futex-backed WaitOnAddress / WakeByAddressSingle.
        let word = Arc::new(AtomicU32::new(0));
        let word_w = Arc::clone(&word);
        let waker = thread::spawn(move || {
            KraitSleep(10);
            word_w.store(1, Ordering::Release);
            KraitWakeByAddressSingle(word_w.as_ptr().cast::<c_void>());
        });
        let expected = 0u32;
        assert_eq!(
            KraitWaitOnAddress(
                word.as_ptr().cast::<c_void>(),
                (&expected as *const u32).cast::<c_void>(),
                std::mem::size_of::<u32>() as u64,
                1000
            ),
            1
        );
        waker.join().unwrap();
        assert_eq!(word.load(Ordering::Acquire), 1);

        // Test POSIX ucontext fibers.
        let mut fctx = FiberTestCtx {
            main_fiber: std::ptr::null_mut(),
            value: 0,
        };
        let fctx_ptr = (&mut fctx as *mut FiberTestCtx).cast::<c_void>();
        fctx.main_fiber = KraitConvertThreadToFiber(fctx_ptr);
        assert!(!fctx.main_fiber.is_null());
        assert_eq!(KraitGetFiberData(), fctx_ptr);
        let child = KraitCreateFiber(65_536, Some(test_fiber_proc), fctx_ptr);
        assert!(!child.is_null());
        KraitSwitchToFiber(child);
        assert_eq!(fctx.value, 42);
        KraitDeleteFiber(child);
        KraitDeleteFiber(fctx.main_fiber);

        // Test case-insensitive drive path mapping and log file mirroring.
        let tmp_dir = std::env::temp_dir().join(format!("krait_kx_rs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(tmp_dir.join("Data").join("SubDir")).unwrap();
        fs::write(tmp_dir.join("Data").join("SubDir").join("Asset.Bin"), b"ok").unwrap();
        std::env::set_var("KRAIT_GAME_DIR", &tmp_dir);

        let guest = CString::new("G:\\data\\subdir\\asset.bin").unwrap();
        let mut host_buf = [0 as c_char; 512];
        assert_eq!(
            KraitResolveGamePath(guest.as_ptr(), host_buf.as_mut_ptr(), host_buf.len() as u64),
            KRAIT_STATUS_SUCCESS
        );
        let resolved = CStr::from_ptr(host_buf.as_ptr()).to_str().unwrap();
        assert!(std::path::Path::new(resolved).exists());

        let log_path = tmp_dir.join("session.log");
        assert!(logger.set_log_file(log_path.to_str().unwrap()));
        logger.configure("kernelx=info", true);
        logger.log(LogChannel::Kernelx, LogLevel::Info, "file-mirror-test");
        assert!(logger.set_log_file(""));
        let log_content = fs::read_to_string(&log_path).unwrap();
        assert!(log_content.contains("file-mirror-test"));
        let _ = fs::remove_dir_all(&tmp_dir);
    }
}

#[test]
fn kernelx_hardening_regressions() {
    use krait_kernelx::{
        KraitTlsAlloc, KraitTlsFree, KraitTlsGetValue, KraitTlsSetValue, KraitWakeByAddressAll,
        KRAIT_TLS_OUT_OF_INDEXES,
    };
    use std::ptr;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    unsafe {
        // 1. Path traversal with ".." escaping drive root is rejected.
        let tmp_dir = std::env::temp_dir().join(format!("krait_kx_sec_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp_dir);
        std::env::set_var("KRAIT_GAME_DIR", &tmp_dir);
        let escape = CString::new("G:\\..\\..\\etc\\passwd").unwrap();
        let mut out_buf = [0 as c_char; 512];
        assert_eq!(
            KraitResolveGamePath(escape.as_ptr(), out_buf.as_mut_ptr(), out_buf.len() as u64),
            krait_abi::KRAIT_STATUS_INVALID_PARAMETER
        );
        let _ = fs::remove_dir_all(&tmp_dir);

        // 2. Oversized fiber stack is rejected without aborting.
        extern "win64" fn noop_fiber(_: *mut c_void) {}
        assert!(KraitCreateFiber(256 * 1024 * 1024, Some(noop_fiber), ptr::null_mut()).is_null());

        // 3. TLS slot reuse isolates stale values across threads via generation counter.
        let slot = KraitTlsAlloc();
        assert_ne!(slot, KRAIT_TLS_OUT_OF_INDEXES);
        let stale_val = 0x1234usize;
        let slot_bg = slot;
        let (tx1, rx1) = std::sync::mpsc::channel();
        let (tx2, rx2) = std::sync::mpsc::channel();
        let jh = std::thread::spawn(move || {
            assert_eq!(KraitTlsSetValue(slot_bg, stale_val as *mut c_void), 1);
            tx1.send(()).unwrap();
            rx2.recv().unwrap();
            assert!(KraitTlsGetValue(slot_bg).is_null());
        });
        rx1.recv().unwrap();
        assert_eq!(KraitTlsFree(slot), 1);
        let reused = KraitTlsAlloc();
        assert_eq!(reused, slot);
        tx2.send(()).unwrap();
        jh.join().unwrap();
        assert_eq!(KraitTlsFree(reused), 1);

        // 4. 1-byte and 8-byte WaitOnAddress / WakeByAddress wake cleanly without EINVAL/hang.
        let word = Arc::new(AtomicU64::new(0x0102_0304_0506_0708));
        let word_bg = Arc::clone(&word);
        let cmp = 0x0102_0304_0506_0708u64;
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(15));
            word_bg.store(0x0102_0304_0506_0709, Ordering::Release);
            KraitWakeByAddressAll(word_bg.as_ptr().cast());
        });
        assert_eq!(
            KraitWaitOnAddress(word.as_ptr().cast(), (&cmp as *const u64).cast(), 8, 500),
            1
        );
        t.join().unwrap();
        let mut b: [u8; 4] = [0x11, 0xFF, 0xFF, 0xFF];
        let b_cmp = 0x12u8;
        assert_eq!(
            KraitWaitOnAddress(b.as_mut_ptr().cast(), (&b_cmp as *const u8).cast(), 1, 10),
            1
        );

        // 5. JSON logger escapes ASCII control chars below 0x20.
        let logger = KraitLogger::instance();
        logger.configure("kernelx=info", true);
        let line = logger.format_line(LogChannel::Kernelx, LogLevel::Info, "a\x07b");
        assert!(line.contains("\\u0007"));
    }
}

static FIBER_RAN_COUNT: AtomicU32 = AtomicU32::new(0);

extern "win64" fn fiber_return_worker(_param: *mut c_void) {
    FIBER_RAN_COUNT.fetch_add(1, Ordering::Relaxed);
}

extern "win64" fn fiber_self_delete_worker(_param: *mut c_void) {
    FIBER_RAN_COUNT.fetch_add(1, Ordering::Relaxed);
    unsafe {
        let cur = CURRENT_SELF_FIBER.load(Ordering::Acquire);
        KraitDeleteFiber(cur);
    }
}

extern "C" fn pthread_fiber_return_entry(_arg: *mut c_void) -> *mut c_void {
    unsafe {
        let main_f = KraitConvertThreadToFiber(ptr::null_mut());
        assert!(!main_f.is_null());
        let child = KraitCreateFiber(256 * 1024, Some(fiber_return_worker), ptr::null_mut());
        assert!(!child.is_null());
        KraitSwitchToFiber(child);
    }
    ptr::null_mut()
}

extern "C" fn pthread_fiber_self_delete_entry(_arg: *mut c_void) -> *mut c_void {
    unsafe {
        let main_f = KraitConvertThreadToFiber(ptr::null_mut());
        assert!(!main_f.is_null());
        let child = KraitCreateFiber(256 * 1024, Some(fiber_self_delete_worker), ptr::null_mut());
        assert!(!child.is_null());
        CURRENT_SELF_FIBER.store(child, Ordering::Release);
        KraitSwitchToFiber(child);
    }
    ptr::null_mut()
}

static CURRENT_SELF_FIBER: std::sync::atomic::AtomicPtr<c_void> =
    std::sync::atomic::AtomicPtr::new(ptr::null_mut());

#[test]
fn kernelx_fiber_exit_self_delete_unaligned_wait_and_ideal_proc() {
    unsafe {
        FIBER_RAN_COUNT.store(0, Ordering::Relaxed);

        // 1. Returning from a created fiber on a 256 KiB stack (> M_MMAP_THRESHOLD) exits cleanly.
        let mut t1: libc::pthread_t = 0;
        assert_eq!(
            libc::pthread_create(
                &mut t1,
                ptr::null(),
                pthread_fiber_return_entry,
                ptr::null_mut()
            ),
            0
        );
        assert_eq!(libc::pthread_join(t1, ptr::null_mut()), 0);

        // 2. Self-deleting active fiber on a 256 KiB stack exits cleanly without stack UAF.
        let mut t2: libc::pthread_t = 0;
        assert_eq!(
            libc::pthread_create(
                &mut t2,
                ptr::null(),
                pthread_fiber_self_delete_entry,
                ptr::null_mut()
            ),
            0
        );
        assert_eq!(libc::pthread_join(t2, ptr::null_mut()), 0);
        assert_eq!(FIBER_RAN_COUNT.load(Ordering::Relaxed), 2);

        // 3. Unaligned 4-byte WaitOnAddress wakes cleanly.
        let buf = Arc::new([
            AtomicU8::new(1),
            AtomicU8::new(2),
            AtomicU8::new(3),
            AtomicU8::new(4),
            AtomicU8::new(5),
        ]);
        let buf_bg = Arc::clone(&buf);
        let unaligned_addr = buf.as_ptr().add(1) as *mut c_void;
        let cmp = [2u8, 3u8, 4u8, 5u8];
        let t3 = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(15));
            buf_bg[1].store(9, Ordering::Release);
            KraitWakeByAddressSingle(buf_bg.as_ptr().add(1) as *mut c_void);
        });
        assert_eq!(
            KraitWaitOnAddress(unaligned_addr, cmp.as_ptr().cast(), 4, 500),
            1
        );
        t3.join().unwrap();

        // 4. Ideal processor query (MAXIMUM_PROCESSORS = 64) preserves existing affinity.
        let host_cpus = TopologyMapper::host_logical_cpu_count().clamp(1, 1024);
        let prev = KraitSetThreadIdealProcessor(0);
        assert!(prev < host_cpus);
        let queried = KraitSetThreadIdealProcessor(64);
        assert_eq!(queried, 0);
        if host_cpus >= 2 {
            let before_mask = KraitSetThreadAffinityMask(0x3);
            assert!(before_mask > 0);
            let _ = KraitSetThreadIdealProcessor(1);
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            assert_eq!(
                libc::sched_getaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &mut set),
                0
            );
            assert!(libc::CPU_ISSET(0, &set) && libc::CPU_ISSET(1, &set));
        }
    }
}
