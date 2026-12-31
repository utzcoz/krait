// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

pub mod log;

use krait_abi::{
    KraitUmaQueryParams, KraitUmaRangeParams, KraitUmaRegisterParams,
    KRAIT_CONSOLE_DEVICE_SERIES_S, KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_KX_INIT,
    KRAIT_KX_UFFD_ENABLE, KRAIT_KX_UMA_PRE_KERNEL_IO, KRAIT_KX_UMA_PROTECT, KRAIT_KX_UMA_QUERY,
    KRAIT_KX_UMA_REGISTER, KRAIT_KX_UMA_UNREGISTER, KRAIT_STATUS_ABI_MISMATCH,
    KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_NOT_SUPPORTED,
    KRAIT_STATUS_NO_MEMORY, KRAIT_STATUS_SUCCESS, KRAIT_UNIX_ABI_VERSION,
};
use krait_xmem::{UmaRegion, UmaRegionRegistry, XMemVirtualQuery};
use log::{KraitLogger, LogChannel, LogLevel};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_void, CStr};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

fn lock_unpoisoned<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub const KRAIT_WAIT_OBJECT_0: u32 = 0x0000_0000;
pub const KRAIT_WAIT_TIMEOUT: u32 = 0x0000_0102;
pub const KRAIT_WAIT_FAILED: u32 = 0xFFFF_FFFF;
pub const KRAIT_TLS_OUT_OF_INDEXES: u32 = 0xFFFF_FFFF;

pub const KRAIT_RELATION_PROCESSOR_CORE: u32 = 0;
pub const KRAIT_RELATION_CACHE: u32 = 2;
pub const KRAIT_RELATION_PROCESSOR_PACKAGE: u32 = 3;

const GIB: u64 = 1024 * 1024 * 1024;
const SERIES_X_GPU_OPTIMAL: u64 = 10 * GIB;
const SERIES_X_STANDARD: u64 = 6 * GIB;
const SERIES_S_GPU_OPTIMAL: u64 = 8 * GIB;
const SERIES_S_STANDARD: u64 = 2 * GIB;
const TEST_SIGNATURE_SEED: u64 = 0x004B_5241_4954;
const ORDINAL_PING_VALUE: u32 = 0x0042_4242;
const UFFD_USER_MODE_ONLY_FLAG: libc::c_int = 1;
const FUTEX_WAIT_PRIVATE_OP: libc::c_int = libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG;
const FUTEX_WAKE_PRIVATE_OP: libc::c_int = libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG;

static DEVICE_TYPE: AtomicU32 = AtomicU32::new(KRAIT_CONSOLE_DEVICE_SERIES_X);

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitSystemInfo {
    pub processor_count: u32,
    pub physical_core_count: u32,
    pub page_size: u32,
    pub allocation_granularity: u32,
    pub gpu_optimal_bytes: u64,
    pub standard_bytes: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitProcessorRelation {
    pub kind: u32,
    pub cache_level: u32,
    pub group_mask: u64,
    pub cache_size_bytes: u64,
}

pub type KraitFiberStartFn = extern "win64" fn(param: *mut c_void);

pub struct TopologyMapper;

impl TopologyMapper {
    pub const CONSOLE_TITLE_CORES: u32 = 7;
    pub const CONSOLE_TITLE_THREADS: u32 = 14;

    pub fn host_logical_cpu_count() -> u32 {
        let count = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) };
        if count <= 0 {
            1
        } else {
            count as u32
        }
    }

    pub fn reported_logical_cpu_count() -> u32 {
        if let Ok(mode) = std::env::var("KRAIT_TOPOLOGY") {
            if mode == "host" {
                return Self::host_logical_cpu_count();
            }
        }
        Self::CONSOLE_TITLE_THREADS
    }

    pub fn map_guest_mask_to_host_mask(guest_mask: u64, host_cpus: u32) -> u64 {
        if host_cpus == 0 || guest_mask == 0 {
            return 0;
        }
        let effective_host = host_cpus.min(64);
        let max_bits = Self::reported_logical_cpu_count().min(64);
        let mut host_mask = 0u64;
        for bit in 0..max_bits {
            if (guest_mask & (1u64 << bit)) != 0 {
                let mapped = bit % effective_host;
                host_mask |= 1u64 << mapped;
            }
        }
        if host_mask == 0 {
            1
        } else {
            host_mask
        }
    }
}

struct FiberObj {
    ctx: Box<libc::ucontext_t>,
    stack: Vec<u8>,
    start_fn: Option<KraitFiberStartFn>,
    param: *mut c_void,
    is_thread_fiber: bool,
}

const MAX_FIBER_STACK_BYTES: usize = 64 * 1024 * 1024;

unsafe extern "C" fn fiber_thread_exit_dtor(ptr_val: *mut c_void) {
    if !ptr_val.is_null() {
        let fiber = ptr_val.cast::<FiberObj>();
        if (*fiber).is_thread_fiber {
            let _ = FIBER_SLOT.try_with(|c| c.set(ThreadFiberSlot::default()));
            if take_live_fiber(fiber) {
                drop(Box::from_raw(fiber));
            }
        }
    }
}

fn fiber_thread_cleanup_key() -> Option<libc::pthread_key_t> {
    static KEY: OnceLock<Option<libc::pthread_key_t>> = OnceLock::new();
    *KEY.get_or_init(|| {
        let mut key: libc::pthread_key_t = 0;
        let rc = unsafe { libc::pthread_key_create(&mut key, Some(fiber_thread_exit_dtor)) };
        if rc == 0 {
            Some(key)
        } else {
            None
        }
    })
}

const WAIT_BUCKET_COUNT: usize = 256;

fn wait_buckets() -> &'static [AtomicU32; WAIT_BUCKET_COUNT] {
    static BUCKETS: OnceLock<Box<[AtomicU32; WAIT_BUCKET_COUNT]>> = OnceLock::new();
    BUCKETS.get_or_init(|| {
        let mut v = Vec::with_capacity(WAIT_BUCKET_COUNT);
        for _ in 0..WAIT_BUCKET_COUNT {
            v.push(AtomicU32::new(0));
        }
        v.into_boxed_slice().try_into().unwrap()
    })
}

fn wait_bucket_for(addr: *const c_void) -> &'static AtomicU32 {
    let idx = ((addr as usize) >> 2) & (WAIT_BUCKET_COUNT - 1);
    &wait_buckets()[idx]
}

unsafe fn address_matches(
    address: *const c_void,
    compare_address: *const c_void,
    sz: usize,
) -> bool {
    let a = address as usize;
    match sz {
        1 => {
            let cur = AtomicU8::from_ptr(address.cast::<u8>().cast_mut()).load(Ordering::Acquire);
            let cmp = core::ptr::read_unaligned(compare_address.cast::<u8>());
            cur == cmp
        }
        2 if a.is_multiple_of(2) => {
            let cur = AtomicU16::from_ptr(address.cast::<u16>().cast_mut()).load(Ordering::Acquire);
            let cmp = core::ptr::read_unaligned(compare_address.cast::<u16>());
            cur == cmp
        }
        4 if a.is_multiple_of(4) => {
            let cur = AtomicU32::from_ptr(address.cast::<u32>().cast_mut()).load(Ordering::Acquire);
            let cmp = core::ptr::read_unaligned(compare_address.cast::<u32>());
            cur == cmp
        }
        8 if a.is_multiple_of(8) => {
            let cur = AtomicU64::from_ptr(address.cast::<u64>().cast_mut()).load(Ordering::Acquire);
            let cmp = core::ptr::read_unaligned(compare_address.cast::<u64>());
            cur == cmp
        }
        _ => {
            let p = address.cast::<u8>();
            let c = compare_address.cast::<u8>();
            for i in 0..sz {
                let cur = AtomicU8::from_ptr(p.add(i).cast_mut()).load(Ordering::Acquire);
                if cur != core::ptr::read_unaligned(c.add(i)) {
                    return false;
                }
            }
            true
        }
    }
}

use std::sync::atomic::{AtomicU16, AtomicU8};

#[derive(Clone, Copy)]
struct ThreadFiberSlot {
    current: *mut FiberObj,
    thread_fiber: *mut FiberObj,
}

impl Default for ThreadFiberSlot {
    fn default() -> Self {
        Self {
            current: ptr::null_mut(),
            thread_fiber: ptr::null_mut(),
        }
    }
}

thread_local! {
    static FIBER_SLOT: Cell<ThreadFiberSlot> = Cell::new(ThreadFiberSlot::default());
}

fn live_fibers() -> &'static Mutex<HashSet<usize>> {
    static LIVE: OnceLock<Mutex<HashSet<usize>>> = OnceLock::new();
    LIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

fn register_live_fiber(fiber: *mut FiberObj) {
    lock_unpoisoned(live_fibers()).insert(fiber as usize);
}

fn take_live_fiber(fiber: *mut FiberObj) -> bool {
    lock_unpoisoned(live_fibers()).remove(&(fiber as usize))
}

fn get_current_fiber() -> *mut FiberObj {
    FIBER_SLOT.with(|c| c.get().current)
}

fn set_current_fiber(fiber: *mut FiberObj) {
    FIBER_SLOT.with(|c| {
        let mut s = c.get();
        s.current = fiber;
        c.set(s);
    });
}

extern "C-unwind" {
    #[link_name = "pthread_exit"]
    fn pthread_exit_unwind(retval: *mut c_void) -> !;
}

extern "C-unwind" fn fiber_os_stack_exit_trampoline(lo: u32, hi: u32) {
    let ptr_val = (u64::from(lo) | (u64::from(hi) << 32)) as usize;
    let fiber = ptr_val as *mut FiberObj;
    unsafe {
        if !fiber.is_null() && take_live_fiber(fiber) {
            drop(Box::from_raw(fiber));
        }
        pthread_exit_unwind(ptr::null_mut());
    }
}

unsafe fn exit_current_created_fiber(fiber: *mut FiberObj) -> ! {
    let slot = FIBER_SLOT.with(|c| {
        let prev = c.get();
        c.set(ThreadFiberSlot::default());
        prev
    });
    if let Some(key) = fiber_thread_cleanup_key() {
        libc::pthread_setspecific(key, ptr::null());
    }

    #[allow(unused_mut)]
    let mut os_rsp: Option<usize> = None;
    if !slot.thread_fiber.is_null() && slot.thread_fiber != fiber {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            let rsp = (*slot.thread_fiber).ctx.uc_mcontext.gregs[libc::REG_RSP as usize] as usize;
            if rsp != 0 {
                os_rsp = Some(rsp);
            }
        }
        if take_live_fiber(slot.thread_fiber) {
            drop(Box::from_raw(slot.thread_fiber));
        }
    }

    const TRAMP_SIZE: usize = 65_536;
    let mut attr: libc::pthread_attr_t = std::mem::zeroed();
    if libc::pthread_getattr_np(libc::pthread_self(), &mut attr) == 0 {
        let mut stackaddr: *mut c_void = ptr::null_mut();
        let mut stacksize: usize = 0;
        let ok = libc::pthread_attr_getstack(&attr, &mut stackaddr, &mut stacksize) == 0;
        libc::pthread_attr_destroy(&mut attr);
        if ok && !stackaddr.is_null() && stacksize >= TRAMP_SIZE {
            let stack_lo = stackaddr as usize;
            let stack_hi = stack_lo.saturating_add(stacksize);
            let tramp_sp = match os_rsp {
                Some(rsp)
                    if rsp >= stack_lo.saturating_add(TRAMP_SIZE + 4096) && rsp <= stack_hi =>
                {
                    ((rsp - 4096) & !15) - TRAMP_SIZE
                }
                _ => stack_lo,
            };
            let mut exit_ctx: libc::ucontext_t = std::mem::zeroed();
            if libc::getcontext(&mut exit_ctx) == 0 {
                exit_ctx.uc_stack.ss_sp = tramp_sp as *mut c_void;
                exit_ctx.uc_stack.ss_size = TRAMP_SIZE;
                exit_ctx.uc_link = ptr::null_mut();
                let ptr_val = fiber as usize as u64;
                let lo = (ptr_val & 0xFFFF_FFFF) as u32;
                let hi = (ptr_val >> 32) as u32;
                let entry: extern "C" fn() = std::mem::transmute::<
                    extern "C-unwind" fn(u32, u32),
                    extern "C" fn(),
                >(fiber_os_stack_exit_trampoline);
                libc::makecontext(&mut exit_ctx, entry, 2, lo, hi);
                libc::setcontext(&exit_ctx);
            }
        }
    }
    pthread_exit_unwind(ptr::null_mut());
}

extern "C-unwind" fn fiber_entry_trampoline(lo: u32, hi: u32) {
    let ptr_val = (u64::from(lo) | (u64::from(hi) << 32)) as usize;
    let fiber = ptr_val as *mut FiberObj;
    if !fiber.is_null() {
        unsafe {
            if let Some(start_fn) = (*fiber).start_fn {
                start_fn((*fiber).param);
            }
            exit_current_created_fiber(fiber);
        }
    }
}

fn normalize_guest_segments(rel: &str) -> Option<Vec<&str>> {
    let mut stack = Vec::new();
    for seg in rel
        .split(['\\', '/'])
        .filter(|s| !s.is_empty() && *s != ".")
    {
        if seg == ".." {
            stack.pop()?;
        } else {
            stack.push(seg);
        }
    }
    Some(stack)
}

fn resolve_case_insensitive(root: &Path, rel: &str) -> Option<PathBuf> {
    let segs = normalize_guest_segments(rel)?;
    let mut current = root.to_path_buf();
    for seg in segs {
        let exact = current.join(seg);
        if exact.exists() {
            current = exact;
            continue;
        }
        let mut matched = None;
        if let Ok(entries) = fs::read_dir(&current) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    if name.eq_ignore_ascii_case(seg) {
                        matched = Some(entry.path());
                        break;
                    }
                }
            }
        }
        current = matched.unwrap_or(exact);
    }
    Some(current)
}

fn probe_userfaultfd() -> i32 {
    let flags = libc::O_CLOEXEC | libc::O_NONBLOCK | UFFD_USER_MODE_ONLY_FLAG;
    let fd = unsafe { libc::syscall(libc::SYS_userfaultfd, flags) };
    if fd < 0 {
        KRAIT_STATUS_NOT_SUPPORTED
    } else {
        unsafe {
            libc::close(fd as libc::c_int);
        }
        KRAIT_STATUS_SUCCESS
    }
}

#[no_mangle]
pub unsafe extern "C" fn krait_kernelx_init_from_env() {
    KraitLogger::instance().configure_from_env();
    let profile = std::env::var("KRAIT_PROFILE").unwrap_or_default();
    if profile == "series-s" {
        DEVICE_TYPE.store(KRAIT_CONSOLE_DEVICE_SERIES_S, Ordering::Relaxed);
    } else {
        DEVICE_TYPE.store(KRAIT_CONSOLE_DEVICE_SERIES_X, Ordering::Relaxed);
    }
    let msg = if DEVICE_TYPE.load(Ordering::Relaxed) == KRAIT_CONSOLE_DEVICE_SERIES_S {
        "initialized with Series S hardware profile"
    } else {
        "initialized with Series X hardware profile"
    };
    KraitLogger::instance().log(LogChannel::Kernelx, LogLevel::Info, msg);
}

#[no_mangle]
pub unsafe extern "C" fn krait_kernelx_set_profile(device_type: u32) {
    if device_type == KRAIT_CONSOLE_DEVICE_SERIES_S {
        DEVICE_TYPE.store(KRAIT_CONSOLE_DEVICE_SERIES_S, Ordering::Relaxed);
    } else {
        DEVICE_TYPE.store(KRAIT_CONSOLE_DEVICE_SERIES_X, Ordering::Relaxed);
    }
}

#[no_mangle]
pub unsafe extern "C" fn krait_kernelx_get_memory_budget(
    gpu_optimal_bytes: *mut u64,
    standard_bytes: *mut u64,
) {
    let (gpu_opt, std_mem) = if DEVICE_TYPE.load(Ordering::Relaxed) == KRAIT_CONSOLE_DEVICE_SERIES_S
    {
        (SERIES_S_GPU_OPTIMAL, SERIES_S_STANDARD)
    } else {
        (SERIES_X_GPU_OPTIMAL, SERIES_X_STANDARD)
    };
    if !gpu_optimal_bytes.is_null() {
        *gpu_optimal_bytes = gpu_opt;
    }
    if !standard_bytes.is_null() {
        *standard_bytes = std_mem;
    }
}

#[no_mangle]
pub unsafe extern "C" fn krait_kernelx_unix_call(op: u32, params: *mut c_void) -> i32 {
    match op {
        KRAIT_KX_INIT => {
            krait_kernelx_init_from_env();
            KRAIT_STATUS_SUCCESS
        }
        KRAIT_KX_UMA_REGISTER => {
            if params.is_null() {
                return KRAIT_STATUS_INVALID_PARAMETER;
            }
            let p = &mut *params.cast::<KraitUmaRegisterParams>();
            if p.abi_version != KRAIT_UNIX_ABI_VERSION {
                p.out_status = KRAIT_STATUS_ABI_MISMATCH;
                return KRAIT_STATUS_ABI_MISMATCH;
            }
            let region = UmaRegion {
                base_va: p.base_va,
                size: p.size,
                page_size: if p.page_size_bytes > 0 {
                    p.page_size_bytes
                } else {
                    4096
                },
                win_protect: p.win_protect,
                flags: p.flags,
                ..UmaRegion::default()
            };
            let ok = UmaRegionRegistry::instance().register(region);
            p.out_status = if ok {
                KRAIT_STATUS_SUCCESS
            } else {
                KRAIT_STATUS_INVALID_PARAMETER
            };
            p.out_status
        }
        KRAIT_KX_UMA_UNREGISTER => {
            if params.is_null() {
                return KRAIT_STATUS_INVALID_PARAMETER;
            }
            let p = &mut *params.cast::<KraitUmaRangeParams>();
            if p.abi_version != KRAIT_UNIX_ABI_VERSION {
                p.out_status = KRAIT_STATUS_ABI_MISMATCH;
                return KRAIT_STATUS_ABI_MISMATCH;
            }
            let ok = UmaRegionRegistry::instance().unregister(p.base_va);
            p.out_status = if ok {
                KRAIT_STATUS_SUCCESS
            } else {
                KRAIT_STATUS_NOT_FOUND
            };
            p.out_status
        }
        KRAIT_KX_UMA_PROTECT => {
            if params.is_null() {
                return KRAIT_STATUS_INVALID_PARAMETER;
            }
            let p = &mut *params.cast::<KraitUmaRangeParams>();
            if p.abi_version != KRAIT_UNIX_ABI_VERSION {
                p.out_status = KRAIT_STATUS_ABI_MISMATCH;
                return KRAIT_STATUS_ABI_MISMATCH;
            }
            let ok = UmaRegionRegistry::instance().update_protect(p.base_va, p.size, p.win_protect);
            p.out_status = if ok {
                KRAIT_STATUS_SUCCESS
            } else {
                KRAIT_STATUS_NOT_FOUND
            };
            p.out_status
        }
        KRAIT_KX_UMA_QUERY => {
            if params.is_null() {
                return KRAIT_STATUS_INVALID_PARAMETER;
            }
            let p = params.cast::<KraitUmaQueryParams>();
            XMemVirtualQuery((*p).query_va as *const c_void, p)
        }
        KRAIT_KX_UMA_PRE_KERNEL_IO => {
            if params.is_null() {
                return KRAIT_STATUS_INVALID_PARAMETER;
            }
            let p = &mut *params.cast::<KraitUmaRangeParams>();
            if p.abi_version != KRAIT_UNIX_ABI_VERSION {
                p.out_status = KRAIT_STATUS_ABI_MISMATCH;
                return KRAIT_STATUS_ABI_MISMATCH;
            }
            let ok = UmaRegionRegistry::instance()
                .mark_cpu_range_writable_before_kernel_io(p.base_va, p.size);
            p.out_status = if ok {
                KRAIT_STATUS_SUCCESS
            } else {
                KRAIT_STATUS_NOT_FOUND
            };
            p.out_status
        }
        KRAIT_KX_UFFD_ENABLE => probe_userfaultfd(),
        _ => KRAIT_STATUS_INVALID_PARAMETER,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XSystemGetDeviceType() -> u32 {
    DEVICE_TYPE.load(Ordering::Relaxed)
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSetThreadAffinityMask(guest_mask: u64) -> u64 {
    let host_cpus = TopologyMapper::host_logical_cpu_count();
    let host_mask = TopologyMapper::map_guest_mask_to_host_mask(guest_mask, host_cpus);
    let mut set: libc::cpu_set_t = std::mem::zeroed();
    libc::CPU_ZERO(&mut set);
    for cpu in 0..host_cpus.min(64) {
        if (host_mask & (1u64 << cpu)) != 0 {
            libc::CPU_SET(cpu as usize, &mut set);
        }
    }
    libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set);
    host_mask
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSetThreadIdealProcessor(guest_cpu: u32) -> u32 {
    const MAXIMUM_PROCESSORS: u32 = 64;
    thread_local! {
        static CURRENT_IDEAL_PROCESSOR: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    let host_cpus = TopologyMapper::host_logical_cpu_count().clamp(1, 1024);
    if guest_cpu >= MAXIMUM_PROCESSORS {
        return CURRENT_IDEAL_PROCESSOR.with(|c| c.get()) % host_cpus;
    }
    let mapped = (guest_cpu % host_cpus).min(1023);
    let prev = CURRENT_IDEAL_PROCESSOR.with(|c| c.replace(mapped));
    prev % host_cpus
}

#[no_mangle]
pub unsafe extern "win64" fn KraitGetSystemInfo(out_info: *mut KraitSystemInfo) -> i32 {
    if out_info.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let logical = TopologyMapper::reported_logical_cpu_count();
    (*out_info).processor_count = logical;
    (*out_info).physical_core_count = logical.div_ceil(2).max(1);
    (*out_info).page_size = libc::sysconf(libc::_SC_PAGESIZE) as u32;
    (*out_info).allocation_granularity = 65_536;
    krait_kernelx_get_memory_budget(
        &mut (*out_info).gpu_optimal_bytes,
        &mut (*out_info).standard_bytes,
    );
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitGetLogicalProcessorInformationEx(
    out_entries: *mut KraitProcessorRelation,
    max_entries: u32,
    out_count: *mut u32,
) -> i32 {
    if out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let logical = TopologyMapper::reported_logical_cpu_count();
    let cores = logical.div_ceil(2).max(1);
    let all_mask = if logical >= 64 {
        u64::MAX
    } else {
        (1u64 << logical) - 1
    };

    let mut entries = Vec::with_capacity((cores * 3 + 2) as usize);
    for c in 0..cores {
        let t0 = c * 2;
        let t1 = c * 2 + 1;
        let mut mask = if t0 < 64 { 1u64 << t0 } else { 0 };
        if t1 < logical && t1 < 64 {
            mask |= 1u64 << t1;
        }
        entries.push(KraitProcessorRelation {
            kind: KRAIT_RELATION_PROCESSOR_CORE,
            cache_level: 0,
            group_mask: mask,
            cache_size_bytes: 0,
        });
        entries.push(KraitProcessorRelation {
            kind: KRAIT_RELATION_CACHE,
            cache_level: 1,
            group_mask: mask,
            cache_size_bytes: 32 * 1024,
        });
        entries.push(KraitProcessorRelation {
            kind: KRAIT_RELATION_CACHE,
            cache_level: 2,
            group_mask: mask,
            cache_size_bytes: 512 * 1024,
        });
    }
    entries.push(KraitProcessorRelation {
        kind: KRAIT_RELATION_CACHE,
        cache_level: 3,
        group_mask: all_mask,
        cache_size_bytes: 4 * 1024 * 1024,
    });
    entries.push(KraitProcessorRelation {
        kind: KRAIT_RELATION_PROCESSOR_PACKAGE,
        cache_level: 0,
        group_mask: all_mask,
        cache_size_bytes: 0,
    });

    *out_count = entries.len() as u32;
    if out_entries.is_null() || (max_entries as usize) < entries.len() {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::copy_nonoverlapping(entries.as_ptr(), out_entries, entries.len());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitQueryPerformanceCounter(out: *mut i64) -> i32 {
    if out.is_null() {
        return 0;
    }
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut ts) != 0 {
        return 0;
    }
    *out = ts
        .tv_sec
        .saturating_mul(1_000_000_000)
        .saturating_add(ts.tv_nsec);
    1
}

#[no_mangle]
pub unsafe extern "win64" fn KraitQueryPerformanceFrequency(out: *mut i64) -> i32 {
    if out.is_null() {
        return 0;
    }
    *out = 1_000_000_000;
    1
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSleep(milliseconds: u32) {
    let req = libc::timespec {
        tv_sec: libc::time_t::from(milliseconds / 1000),
        tv_nsec: libc::c_long::from(milliseconds % 1000) * 1_000_000,
    };
    libc::nanosleep(&req, ptr::null_mut());
}

#[no_mangle]
pub unsafe extern "win64" fn KraitWaitOnAddress(
    address: *mut c_void,
    compare_address: *const c_void,
    address_size: u64,
    timeout_ms: u32,
) -> i32 {
    if address.is_null() || compare_address.is_null() || !matches!(address_size, 1 | 2 | 4 | 8) {
        return 0;
    }
    let sz = address_size as usize;
    if !address_matches(address, compare_address, sz) {
        return 1;
    }
    let bucket = wait_bucket_for(address);
    let seq = bucket.load(Ordering::Acquire);
    if !address_matches(address, compare_address, sz) {
        return 1;
    }
    let deadline = if timeout_ms == u32::MAX {
        None
    } else {
        Some(Instant::now() + Duration::from_millis(u64::from(timeout_ms)))
    };

    loop {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        let ts_ptr = if let Some(dl) = deadline {
            let now = Instant::now();
            if now >= dl {
                return 0;
            }
            let rem = dl - now;
            ts.tv_sec = rem.as_secs() as libc::time_t;
            ts.tv_nsec = rem.subsec_nanos() as libc::c_long;
            &ts as *const libc::timespec
        } else {
            ptr::null()
        };

        let rc = libc::syscall(
            libc::SYS_futex,
            bucket.as_ptr(),
            FUTEX_WAIT_PRIVATE_OP,
            seq,
            ts_ptr,
            ptr::null::<c_void>(),
            0usize,
        );
        if rc == 0 {
            return 1;
        }
        let err = *libc::__errno_location();
        if err == libc::EAGAIN {
            return 1;
        }
        if err == libc::EINTR {
            if !address_matches(address, compare_address, sz) {
                return 1;
            }
            continue;
        }
        return 0;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitWakeByAddressSingle(address: *mut c_void) {
    if !address.is_null() {
        let bucket = wait_bucket_for(address);
        bucket.fetch_add(1, Ordering::Release);
        libc::syscall(
            libc::SYS_futex,
            bucket.as_ptr(),
            FUTEX_WAKE_PRIVATE_OP,
            i32::MAX,
            ptr::null::<libc::timespec>(),
            ptr::null::<c_void>(),
            0usize,
        );
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitWakeByAddressAll(address: *mut c_void) {
    if !address.is_null() {
        let bucket = wait_bucket_for(address);
        bucket.fetch_add(1, Ordering::Release);
        libc::syscall(
            libc::SYS_futex,
            bucket.as_ptr(),
            FUTEX_WAKE_PRIVATE_OP,
            i32::MAX,
            ptr::null::<libc::timespec>(),
            ptr::null::<c_void>(),
            0usize,
        );
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitConvertThreadToFiber(param: *mut c_void) -> *mut c_void {
    let existing = get_current_fiber();
    if !existing.is_null() {
        (*existing).param = param;
        return existing.cast();
    }
    let fiber = Box::into_raw(Box::new(FiberObj {
        ctx: Box::new(std::mem::zeroed()),
        stack: Vec::new(),
        start_fn: None,
        param,
        is_thread_fiber: true,
    }));
    register_live_fiber(fiber);
    FIBER_SLOT.with(|c| {
        c.set(ThreadFiberSlot {
            current: fiber,
            thread_fiber: fiber,
        });
    });
    if let Some(key) = fiber_thread_cleanup_key() {
        libc::pthread_setspecific(key, fiber.cast());
    }
    fiber.cast()
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCreateFiber(
    stack_size: u64,
    start_fn: Option<KraitFiberStartFn>,
    param: *mut c_void,
) -> *mut c_void {
    if start_fn.is_none() || stack_size > MAX_FIBER_STACK_BYTES as u64 {
        return ptr::null_mut();
    }
    let sz = (stack_size as usize).max(65_536);
    let mut stack = Vec::new();
    if stack.try_reserve_exact(sz).is_err() {
        return ptr::null_mut();
    }
    stack.resize(sz, 0);
    let fiber = Box::into_raw(Box::new(FiberObj {
        ctx: Box::new(std::mem::zeroed()),
        stack,
        start_fn,
        param,
        is_thread_fiber: false,
    }));
    if libc::getcontext((*fiber).ctx.as_mut()) != 0 {
        drop(Box::from_raw(fiber));
        return ptr::null_mut();
    }
    (*fiber).ctx.uc_stack.ss_sp = (*fiber).stack.as_mut_ptr().cast();
    (*fiber).ctx.uc_stack.ss_size = (*fiber).stack.len();
    (*fiber).ctx.uc_link = ptr::null_mut();
    let ptr_val = fiber as usize as u64;
    let lo = (ptr_val & 0xFFFF_FFFF) as u32;
    let hi = (ptr_val >> 32) as u32;
    let entry: extern "C" fn() = std::mem::transmute::<
        extern "C-unwind" fn(u32, u32),
        extern "C" fn(),
    >(fiber_entry_trampoline);
    libc::makecontext((*fiber).ctx.as_mut(), entry, 2, lo, hi);
    register_live_fiber(fiber);
    fiber.cast()
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSwitchToFiber(target_raw: *mut c_void) {
    let target = target_raw.cast::<FiberObj>();
    let current = get_current_fiber();
    if target.is_null() || current.is_null() || target == current {
        return;
    }
    set_current_fiber(target);
    libc::swapcontext((*current).ctx.as_mut(), (*target).ctx.as_ref());
}

#[no_mangle]
pub unsafe extern "win64" fn KraitDeleteFiber(fiber_raw: *mut c_void) {
    let fiber = fiber_raw.cast::<FiberObj>();
    if fiber.is_null() {
        return;
    }
    if get_current_fiber() == fiber {
        if (*fiber).is_thread_fiber {
            if let Some(key) = fiber_thread_cleanup_key() {
                libc::pthread_setspecific(key, ptr::null());
            }
            FIBER_SLOT.with(|c| c.set(ThreadFiberSlot::default()));
            if take_live_fiber(fiber) {
                drop(Box::from_raw(fiber));
            }
            return;
        }
        // Switch onto the OS thread stack before freeing the active fiber stack.
        exit_current_created_fiber(fiber);
    }
    if !take_live_fiber(fiber) {
        return;
    }
    if (*fiber).is_thread_fiber {
        if let Some(key) = fiber_thread_cleanup_key() {
            FIBER_SLOT.with(|c| {
                let mut slot = c.get();
                if slot.thread_fiber == fiber {
                    slot.thread_fiber = ptr::null_mut();
                    c.set(slot);
                    libc::pthread_setspecific(key, ptr::null());
                }
            });
        }
    }
    drop(Box::from_raw(fiber));
}

#[no_mangle]
pub unsafe extern "win64" fn KraitGetFiberData() -> *mut c_void {
    let fiber = get_current_fiber();
    if fiber.is_null() {
        ptr::null_mut()
    } else {
        (*fiber).param
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitResolveGamePath(
    guest_path: *const c_char,
    out_host_path: *mut c_char,
    out_size: u64,
) -> i32 {
    if guest_path.is_null() || out_host_path.is_null() || out_size == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Ok(s) = CStr::from_ptr(guest_path).to_str() else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let bytes = s.as_bytes();
    if bytes.len() < 2 || bytes[1] != b':' {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let env_key = match bytes[0].to_ascii_uppercase() {
        b'G' => "KRAIT_GAME_DIR",
        b'T' => "KRAIT_TEMP_DIR",
        b'D' => "KRAIT_SAVE_DIR",
        _ => return KRAIT_STATUS_NOT_FOUND,
    };
    let Ok(root) = std::env::var(env_key) else {
        return KRAIT_STATUS_NOT_FOUND;
    };
    if root.is_empty() {
        return KRAIT_STATUS_NOT_FOUND;
    }
    let Some(resolved) = resolve_case_insensitive(Path::new(&root), &s[2..]) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let resolved_str = resolved.to_string_lossy();
    let needed = resolved_str.len() + 1;
    if (needed as u64) > out_size {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::copy_nonoverlapping(
        resolved_str.as_ptr(),
        out_host_path.cast::<u8>(),
        resolved_str.len(),
    );
    *out_host_path.add(resolved_str.len()) = 0;
    KRAIT_STATUS_SUCCESS
}

struct EventObj {
    manual_reset: bool,
    state: Mutex<bool>,
    cv: Condvar,
}

static NEXT_EVENT_HANDLE: AtomicU64 = AtomicU64::new(0x1000);

fn event_table() -> &'static Mutex<HashMap<u64, Arc<EventObj>>> {
    static TABLE: OnceLock<Mutex<HashMap<u64, Arc<EventObj>>>> = OnceLock::new();
    TABLE.get_or_init(|| Mutex::new(HashMap::new()))
}

struct TlsAllocator {
    next_slot: u32,
    allocated: HashMap<u32, u64>,
    generations: HashMap<u32, u64>,
    free_list: Vec<u32>,
}

const MAX_TLS_SLOTS: usize = 1088;

#[allow(clippy::declare_interior_mutable_const)]
const ZERO_GEN: AtomicU64 = AtomicU64::new(0);
static TLS_SLOT_GEN: [AtomicU64; MAX_TLS_SLOTS] = [ZERO_GEN; MAX_TLS_SLOTS];

fn tls_allocator() -> &'static Mutex<TlsAllocator> {
    static ALLOC: OnceLock<Mutex<TlsAllocator>> = OnceLock::new();
    ALLOC.get_or_init(|| {
        Mutex::new(TlsAllocator {
            next_slot: 0,
            allocated: HashMap::new(),
            generations: HashMap::new(),
            free_list: Vec::new(),
        })
    })
}

thread_local! {
    static TLS_VALUES: RefCell<[(u64, usize); MAX_TLS_SLOTS]> = const { RefCell::new([(0u64, 0usize); MAX_TLS_SLOTS]) };
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCreateEvent(
    manual_reset: i32,
    initial_state: i32,
) -> *mut c_void {
    let h = NEXT_EVENT_HANDLE.fetch_add(1, Ordering::Relaxed);
    lock_unpoisoned(event_table()).insert(
        h,
        Arc::new(EventObj {
            manual_reset: manual_reset != 0,
            state: Mutex::new(initial_state != 0),
            cv: Condvar::new(),
        }),
    );
    h as usize as *mut c_void
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSetEvent(handle: *mut c_void) -> i32 {
    let h = handle as usize as u64;
    let ev = lock_unpoisoned(event_table()).get(&h).cloned();
    let Some(ev) = ev else {
        return 0;
    };
    *lock_unpoisoned(&ev.state) = true;
    if ev.manual_reset {
        ev.cv.notify_all();
    } else {
        ev.cv.notify_one();
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn KraitResetEvent(handle: *mut c_void) -> i32 {
    let h = handle as usize as u64;
    let ev = lock_unpoisoned(event_table()).get(&h).cloned();
    let Some(ev) = ev else {
        return 0;
    };
    *lock_unpoisoned(&ev.state) = false;
    1
}

#[no_mangle]
pub unsafe extern "win64" fn KraitWaitForSingleObject(handle: *mut c_void, timeout_ms: u32) -> u32 {
    let h = handle as usize as u64;
    let ev = lock_unpoisoned(event_table()).get(&h).cloned();
    let Some(ev) = ev else {
        return KRAIT_WAIT_FAILED;
    };
    let mut signaled = lock_unpoisoned(&ev.state);
    if *signaled {
        if !ev.manual_reset {
            *signaled = false;
        }
        return KRAIT_WAIT_OBJECT_0;
    }
    if timeout_ms == 0 {
        return KRAIT_WAIT_TIMEOUT;
    }
    if timeout_ms == u32::MAX {
        while !*signaled {
            signaled = ev.cv.wait(signaled).unwrap_or_else(|e| e.into_inner());
        }
        if !ev.manual_reset {
            *signaled = false;
        }
        return KRAIT_WAIT_OBJECT_0;
    }
    let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
    while !*signaled {
        let now = Instant::now();
        if now >= deadline {
            return KRAIT_WAIT_TIMEOUT;
        }
        let (guard, result) = ev
            .cv
            .wait_timeout(signaled, deadline - now)
            .unwrap_or_else(|e| e.into_inner());
        signaled = guard;
        if result.timed_out() && !*signaled {
            return KRAIT_WAIT_TIMEOUT;
        }
    }
    if !ev.manual_reset {
        *signaled = false;
    }
    KRAIT_WAIT_OBJECT_0
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCloseHandle(handle: *mut c_void) -> i32 {
    let h = handle as usize as u64;
    i32::from(lock_unpoisoned(event_table()).remove(&h).is_some())
}

#[no_mangle]
pub unsafe extern "win64" fn KraitTlsAlloc() -> u32 {
    let mut alloc = lock_unpoisoned(tls_allocator());
    let slot = if let Some(reused) = alloc.free_list.pop() {
        reused
    } else if (alloc.next_slot as usize) < MAX_TLS_SLOTS {
        let s = alloc.next_slot;
        alloc.next_slot += 1;
        s
    } else {
        return KRAIT_TLS_OUT_OF_INDEXES;
    };
    let next_gen = alloc.generations.get(&slot).copied().unwrap_or(0) + 1;
    alloc.generations.insert(slot, next_gen);
    alloc.allocated.insert(slot, next_gen);
    TLS_SLOT_GEN[slot as usize].store(next_gen, Ordering::Release);
    TLS_VALUES.with(|vals| {
        vals.borrow_mut()[slot as usize] = (next_gen, 0);
    });
    slot
}

#[no_mangle]
pub unsafe extern "win64" fn KraitTlsFree(slot: u32) -> i32 {
    let mut alloc = lock_unpoisoned(tls_allocator());
    if alloc.allocated.remove(&slot).is_some() {
        if (slot as usize) < MAX_TLS_SLOTS {
            TLS_SLOT_GEN[slot as usize].store(0, Ordering::Release);
            TLS_VALUES.with(|vals| {
                vals.borrow_mut()[slot as usize] = (0, 0);
            });
        }
        alloc.free_list.push(slot);
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitTlsGetValue(slot: u32) -> *mut c_void {
    let idx = slot as usize;
    if idx >= MAX_TLS_SLOTS {
        return ptr::null_mut();
    }
    let cur_gen = TLS_SLOT_GEN[idx].load(Ordering::Acquire);
    if cur_gen == 0 {
        return ptr::null_mut();
    }
    TLS_VALUES.with(|vals| {
        let (gen, val) = vals.borrow()[idx];
        if gen == cur_gen {
            val as *mut c_void
        } else {
            ptr::null_mut()
        }
    })
}

#[no_mangle]
pub unsafe extern "win64" fn KraitTlsSetValue(slot: u32, val: *mut c_void) -> i32 {
    let idx = slot as usize;
    if idx >= MAX_TLS_SLOTS {
        return 0;
    }
    let cur_gen = TLS_SLOT_GEN[idx].load(Ordering::Acquire);
    if cur_gen == 0 {
        return 0;
    }
    TLS_VALUES.with(|vals| {
        vals.borrow_mut()[idx] = (cur_gen, val as usize);
    });
    1
}

#[no_mangle]
pub unsafe extern "win64" fn KraitGetTickCount64() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) != 0 {
        return 0;
    }
    (ts.tv_sec as u64)
        .saturating_mul(1000)
        .saturating_add((ts.tv_nsec as u64) / 1_000_000)
}

#[no_mangle]
pub unsafe extern "win64" fn KraitGetCurrentThreadId() -> u32 {
    libc::syscall(libc::SYS_gettid) as u32
}

#[no_mangle]
pub unsafe extern "win64" fn KraitGetCurrentProcessId() -> u32 {
    libc::getpid() as u32
}

#[no_mangle]
pub unsafe extern "win64" fn KraitOrdinalPing() -> u32 {
    ORDINAL_PING_VALUE
}

#[no_mangle]
pub unsafe extern "win64" fn KraitTestReport(signature: u64) -> i32 {
    let expected =
        u64::from(XSystemGetDeviceType()) ^ TEST_SIGNATURE_SEED ^ u64::from(ORDINAL_PING_VALUE);
    if signature == expected {
        KraitLogger::instance().log(
            LogChannel::Kernelx,
            LogLevel::Info,
            "KraitTestReport signature verified",
        );
        0
    } else {
        1
    }
}
