// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::{c_void, CString};
use std::fs;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use krait_abi::{
    KraitUmaQueryParams, KraitUmaRangeParams, KraitUmaRegisterParams,
    KRAIT_CONSOLE_DEVICE_SERIES_S, KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_KX_INIT,
    KRAIT_KX_UFFD_ENABLE, KRAIT_KX_UMA_PRE_KERNEL_IO, KRAIT_KX_UMA_PROTECT, KRAIT_KX_UMA_QUERY,
    KRAIT_KX_UMA_REGISTER, KRAIT_KX_UMA_UNREGISTER, KRAIT_PAGE_READONLY, KRAIT_PAGE_READWRITE,
    KRAIT_STATUS_ABI_MISMATCH, KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND,
    KRAIT_STATUS_NOT_SUPPORTED, KRAIT_STATUS_NO_MEMORY, KRAIT_STATUS_SUCCESS,
    KRAIT_UNIX_ABI_VERSION,
};
use krait_kernelx::log::{KraitLogger, LogChannel, LogLevel};
use krait_kernelx::{
    krait_kernelx_get_memory_budget, krait_kernelx_init_from_env, krait_kernelx_set_profile,
    krait_kernelx_unix_call, KraitCloseHandle, KraitConvertThreadToFiber, KraitCreateEvent,
    KraitCreateFiber, KraitDeleteFiber, KraitGetCurrentProcessId, KraitGetCurrentThreadId,
    KraitGetFiberData, KraitGetLogicalProcessorInformationEx, KraitGetSystemInfo,
    KraitGetTickCount64, KraitOrdinalPing, KraitProcessorRelation, KraitQueryPerformanceCounter,
    KraitQueryPerformanceFrequency, KraitResetEvent, KraitResolveGamePath, KraitSetEvent,
    KraitSetThreadAffinityMask, KraitSetThreadIdealProcessor, KraitSleep, KraitSwitchToFiber,
    KraitSystemInfo, KraitTestReport, KraitTlsAlloc, KraitTlsFree, KraitTlsGetValue,
    KraitTlsSetValue, KraitWaitForSingleObject, KraitWaitOnAddress, KraitWakeByAddressAll,
    KraitWakeByAddressSingle, TopologyMapper, XSystemGetDeviceType, KRAIT_TLS_OUT_OF_INDEXES,
    KRAIT_WAIT_FAILED, KRAIT_WAIT_OBJECT_0, KRAIT_WAIT_TIMEOUT,
};

fn env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

#[test]
fn event_manual_and_auto_reset_lifecycle() {
    unsafe {
        let manual = KraitCreateEvent(1, 0);
        assert!(!manual.is_null());
        assert_eq!(KraitWaitForSingleObject(manual, 0), KRAIT_WAIT_TIMEOUT);
        assert_eq!(KraitWaitForSingleObject(manual, 5), KRAIT_WAIT_TIMEOUT);
        assert_eq!(KraitSetEvent(manual), 1);
        assert_eq!(KraitWaitForSingleObject(manual, 0), KRAIT_WAIT_OBJECT_0);
        assert_eq!(KraitWaitForSingleObject(manual, 0), KRAIT_WAIT_OBJECT_0);
        assert_eq!(KraitResetEvent(manual), 1);
        assert_eq!(KraitWaitForSingleObject(manual, 0), KRAIT_WAIT_TIMEOUT);
        assert_eq!(KraitCloseHandle(manual), 1);
        assert_eq!(KraitCloseHandle(manual), 0);
        assert_eq!(KraitWaitForSingleObject(manual, 0), KRAIT_WAIT_FAILED);
        assert_eq!(KraitSetEvent(manual), 0);
        assert_eq!(KraitResetEvent(manual), 0);

        let auto_ev = KraitCreateEvent(0, 1);
        assert_eq!(KraitWaitForSingleObject(auto_ev, 0), KRAIT_WAIT_OBJECT_0);
        assert_eq!(KraitWaitForSingleObject(auto_ev, 0), KRAIT_WAIT_TIMEOUT);
        let addr = auto_ev as usize;
        let t = thread::spawn(move || {
            thread::sleep(Duration::from_millis(15));
            assert_eq!(KraitSetEvent(addr as *mut c_void), 1);
        });
        assert_eq!(
            KraitWaitForSingleObject(auto_ev, u32::MAX),
            KRAIT_WAIT_OBJECT_0
        );
        t.join().unwrap();
        assert_eq!(KraitWaitForSingleObject(auto_ev, 0), KRAIT_WAIT_TIMEOUT);
        assert_eq!(KraitCloseHandle(auto_ev), 1);
    }
}

#[test]
fn tls_alloc_set_get_thread_isolation_and_reuse() {
    unsafe {
        let s1 = KraitTlsAlloc();
        assert_ne!(s1, KRAIT_TLS_OUT_OF_INDEXES);
        assert!(KraitTlsGetValue(s1).is_null());
        assert_eq!(KraitTlsSetValue(s1, 0x1234usize as *mut c_void), 1);
        assert_eq!(KraitTlsGetValue(s1) as usize, 0x1234);

        let child_val = thread::spawn(move || KraitTlsGetValue(s1) as usize)
            .join()
            .unwrap();
        assert_eq!(child_val, 0);

        assert_eq!(KraitTlsFree(s1), 1);
        assert_eq!(KraitTlsFree(s1), 0);
        assert_eq!(KraitTlsSetValue(s1, 0x55usize as *mut c_void), 0);
        assert!(KraitTlsGetValue(s1).is_null());
    }
}

#[test]
fn tick_count_thread_and_process_ids() {
    unsafe {
        let pid = KraitGetCurrentProcessId();
        let tid = KraitGetCurrentThreadId();
        assert!(pid > 0);
        assert!(tid > 0);
        let child_tid = thread::spawn(|| KraitGetCurrentThreadId()).join().unwrap();
        assert_ne!(child_tid, tid);

        let t1 = KraitGetTickCount64();
        KraitSleep(10);
        let t2 = KraitGetTickCount64();
        assert!(t2 >= t1);

        let mut freq = 0i64;
        let mut c1 = 0i64;
        let mut c2 = 0i64;
        assert_eq!(KraitQueryPerformanceFrequency(ptr::null_mut()), 0);
        assert_eq!(KraitQueryPerformanceCounter(ptr::null_mut()), 0);
        assert_eq!(KraitQueryPerformanceFrequency(&mut freq), 1);
        assert_eq!(freq, 1_000_000_000);
        assert_eq!(KraitQueryPerformanceCounter(&mut c1), 1);
        assert_eq!(KraitQueryPerformanceCounter(&mut c2), 1);
        assert!(c2 >= c1);
    }
}

#[test]
fn profile_switching_and_memory_budget() {
    let _g = env_lock().lock().unwrap();
    unsafe {
        krait_kernelx_set_profile(KRAIT_CONSOLE_DEVICE_SERIES_S);
        assert_eq!(XSystemGetDeviceType(), KRAIT_CONSOLE_DEVICE_SERIES_S);
        let (mut gpu, mut std_mem) = (0u64, 0u64);
        krait_kernelx_get_memory_budget(&mut gpu, &mut std_mem);
        assert_eq!(gpu, 8 * 1024 * 1024 * 1024);
        assert_eq!(std_mem, 2 * 1024 * 1024 * 1024);

        krait_kernelx_set_profile(KRAIT_CONSOLE_DEVICE_SERIES_X);
        assert_eq!(XSystemGetDeviceType(), KRAIT_CONSOLE_DEVICE_SERIES_X);
        krait_kernelx_get_memory_budget(&mut gpu, &mut std_mem);
        assert_eq!(gpu, 10 * 1024 * 1024 * 1024);
        assert_eq!(std_mem, 6 * 1024 * 1024 * 1024);

        let expected =
            u64::from(XSystemGetDeviceType()) ^ 0x004B_5241_4954u64 ^ u64::from(KraitOrdinalPing());
        assert_eq!(KraitTestReport(expected), 0);
        assert_eq!(KraitTestReport(expected ^ 1), 1);
    }
}

#[test]
fn topology_system_info_and_affinity() {
    let _g = env_lock().lock().unwrap();
    unsafe {
        assert_eq!(TopologyMapper::map_guest_mask_to_host_mask(0, 8), 0);
        assert_eq!(TopologyMapper::map_guest_mask_to_host_mask(0xF, 0), 0);
        assert_ne!(TopologyMapper::map_guest_mask_to_host_mask(0x3FFF, 4), 0);
        assert!(KraitSetThreadAffinityMask(0x3) > 0);
        let ideal = KraitSetThreadIdealProcessor(0);
        assert!(ideal < TopologyMapper::host_logical_cpu_count());

        assert_eq!(
            KraitGetSystemInfo(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let mut info = KraitSystemInfo::default();
        assert_eq!(KraitGetSystemInfo(&mut info), KRAIT_STATUS_SUCCESS);
        assert!(info.processor_count >= 1);
        assert!(info.physical_core_count >= 1);
        assert_eq!(info.allocation_granularity, 65_536);

        assert_eq!(
            KraitGetLogicalProcessorInformationEx(ptr::null_mut(), 0, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let mut count = 0u32;
        assert_eq!(
            KraitGetLogicalProcessorInformationEx(ptr::null_mut(), 0, &mut count),
            KRAIT_STATUS_NO_MEMORY
        );
        assert!(count > 0);
        let mut entries = vec![KraitProcessorRelation::default(); count as usize];
        assert_eq!(
            KraitGetLogicalProcessorInformationEx(entries.as_mut_ptr(), count, &mut count),
            KRAIT_STATUS_SUCCESS
        );
    }
}

#[test]
fn unix_call_uma_lifecycle_and_errors() {
    unsafe {
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_INIT, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            krait_kernelx_unix_call(999, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_REGISTER, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_UNREGISTER, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_PROTECT, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_QUERY, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_PRE_KERNEL_IO, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let uffd_rc = krait_kernelx_unix_call(KRAIT_KX_UFFD_ENABLE, ptr::null_mut());
        assert!(uffd_rc == KRAIT_STATUS_SUCCESS || uffd_rc == KRAIT_STATUS_NOT_SUPPORTED);

        let mut bad = KraitUmaRegisterParams::default();
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_REGISTER, &mut bad as *mut _ as *mut _),
            KRAIT_STATUS_ABI_MISMATCH
        );

        let base = 0x6000_0000_0000u64;
        let mut reg = KraitUmaRegisterParams {
            abi_version: KRAIT_UNIX_ABI_VERSION,
            flags: 0,
            base_va: base,
            size: 8192,
            page_size_bytes: 4096,
            win_protect: KRAIT_PAGE_READWRITE,
            out_status: -1,
            reserved: 0,
        };
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_REGISTER, &mut reg as *mut _ as *mut _),
            KRAIT_STATUS_SUCCESS
        );
        let mut q = KraitUmaQueryParams {
            abi_version: KRAIT_UNIX_ABI_VERSION,
            query_va: base + 128,
            ..Default::default()
        };
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_QUERY, &mut q as *mut _ as *mut _),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(q.out_found, 1);

        let mut rng = KraitUmaRangeParams {
            abi_version: KRAIT_UNIX_ABI_VERSION,
            win_protect: KRAIT_PAGE_READONLY,
            base_va: base,
            size: 4096,
            out_status: -1,
            reserved: 0,
        };
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_PROTECT, &mut rng as *mut _ as *mut _),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_PRE_KERNEL_IO, &mut rng as *mut _ as *mut _),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_UNREGISTER, &mut rng as *mut _ as *mut _),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            krait_kernelx_unix_call(KRAIT_KX_UMA_UNREGISTER, &mut rng as *mut _ as *mut _),
            KRAIT_STATUS_NOT_FOUND
        );
    }
}

#[test]
fn wait_on_address_single_and_all() {
    unsafe {
        let mut val = 0u32;
        let cmp_diff = 1u32;
        assert_eq!(
            KraitWaitOnAddress(ptr::null_mut(), &val as *const _ as *const _, 4, 0),
            0
        );
        assert_eq!(
            KraitWaitOnAddress(
                &mut val as *mut _ as *mut _,
                &val as *const _ as *const _,
                3,
                0
            ),
            0
        );
        assert_eq!(
            KraitWaitOnAddress(
                &mut val as *mut _ as *mut _,
                &cmp_diff as *const _ as *const _,
                4,
                0
            ),
            1
        );

        let shared = Arc::new(AtomicI32::new(7));
        let s1 = Arc::clone(&shared);
        let ready = Arc::new(AtomicBool::new(false));
        let r1 = Arc::clone(&ready);
        let waiter = thread::spawn(move || {
            let expected = 7i32;
            r1.store(true, Ordering::Release);
            KraitWaitOnAddress(
                s1.as_ptr().cast(),
                &expected as *const _ as *const _,
                4,
                2000,
            )
        });
        while !ready.load(Ordering::Acquire) {
            thread::yield_now();
        }
        thread::sleep(Duration::from_millis(10));
        shared.store(9, Ordering::Release);
        KraitWakeByAddressSingle(shared.as_ptr().cast());
        assert_eq!(waiter.join().unwrap(), 1);
        KraitWakeByAddressAll(shared.as_ptr().cast());
        KraitWakeByAddressSingle(ptr::null_mut());
        KraitWakeByAddressAll(ptr::null_mut());
    }
}

struct FiberCtx {
    main_fiber: *mut c_void,
    ran: bool,
}

extern "win64" fn fiber_worker(param: *mut c_void) {
    unsafe {
        let ctx = &mut *(param as *mut FiberCtx);
        ctx.ran = true;
        assert_eq!(KraitGetFiberData(), param);
        KraitSwitchToFiber(ctx.main_fiber);
    }
}

#[test]
fn fiber_switch_and_data() {
    unsafe {
        assert!(KraitCreateFiber(0, None, ptr::null_mut()).is_null());
        let main_fiber = KraitConvertThreadToFiber(ptr::null_mut());
        assert!(!main_fiber.is_null());
        let mut ctx = FiberCtx {
            main_fiber,
            ran: false,
        };
        let worker = KraitCreateFiber(
            65_536,
            Some(fiber_worker),
            &mut ctx as *mut FiberCtx as *mut c_void,
        );
        assert!(!worker.is_null());
        KraitSwitchToFiber(worker);
        assert!(ctx.ran);
        KraitDeleteFiber(worker);
        KraitDeleteFiber(main_fiber);
        KraitDeleteFiber(ptr::null_mut());
    }
}

#[test]
fn resolve_game_path_case_insensitive_and_errors() {
    let _g = env_lock().lock().unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("krait_kx_path_{stamp}"));
    fs::create_dir_all(root.join("Content").join("Data")).unwrap();
    fs::write(root.join("Content").join("Data").join("Map.bin"), b"ok").unwrap();

    std::env::set_var("KRAIT_GAME_DIR", &root);
    unsafe {
        let mut buf = [0u8; 512];
        assert_eq!(
            KraitResolveGamePath(ptr::null(), buf.as_mut_ptr().cast(), 512),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let bad = CString::new("relative/path").unwrap();
        assert_eq!(
            KraitResolveGamePath(bad.as_ptr(), buf.as_mut_ptr().cast(), 512),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let unknown = CString::new("Z:\\foo.bin").unwrap();
        assert_eq!(
            KraitResolveGamePath(unknown.as_ptr(), buf.as_mut_ptr().cast(), 512),
            KRAIT_STATUS_NOT_FOUND
        );
        let guest = CString::new("G:\\content\\data\\map.bin").unwrap();
        assert_eq!(
            KraitResolveGamePath(guest.as_ptr(), buf.as_mut_ptr().cast(), 4),
            KRAIT_STATUS_NO_MEMORY
        );
        assert_eq!(
            KraitResolveGamePath(guest.as_ptr(), buf.as_mut_ptr().cast(), 512),
            KRAIT_STATUS_SUCCESS
        );
        let out = std::ffi::CStr::from_ptr(buf.as_ptr().cast())
            .to_str()
            .unwrap();
        assert!(out.ends_with("Content/Data/Map.bin"));
    }
    std::env::remove_var("KRAIT_GAME_DIR");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn logger_and_env_init() {
    let _g = env_lock().lock().unwrap();
    let logger = KraitLogger::instance();
    logger.configure("kernelx=info", true);
    let line = logger.format_line(LogChannel::Kernelx, LogLevel::Info, "msg");
    assert!(line.contains("\"message\":\"msg\""));
    unsafe {
        krait_kernelx_init_from_env();
    }
}
