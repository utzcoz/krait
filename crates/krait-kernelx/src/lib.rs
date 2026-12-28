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
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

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
        let mut host_mask = 0u64;
        for bit in 0..Self::CONSOLE_TITLE_THREADS {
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
}

#[derive(Clone, Copy)]
struct FiberPtr(*mut FiberObj);
unsafe impl Send for FiberPtr {}

fn fiber_state() -> &'static Mutex<HashMap<ThreadId, FiberPtr>> {
    static STATE: OnceLock<Mutex<HashMap<ThreadId, FiberPtr>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_current_fiber() -> *mut FiberObj {
    let map = fiber_state().lock().unwrap();
    map.get(&std::thread::current().id())
        .map_or(ptr::null_mut(), |p| p.0)
}

fn set_current_fiber(fiber: *mut FiberObj) {
    let mut map = fiber_state().lock().unwrap();
    let tid = std::thread::current().id();
    if fiber.is_null() {
        map.remove(&tid);
    } else {
        map.insert(tid, FiberPtr(fiber));
    }
}

extern "C" fn fiber_entry_trampoline(lo: u32, hi: u32) {
    let ptr_val = (u64::from(lo) | (u64::from(hi) << 32)) as usize;
    let fiber = ptr_val as *mut FiberObj;
    if !fiber.is_null() {
        unsafe {
            if let Some(start_fn) = (*fiber).start_fn {
                start_fn((*fiber).param);
            }
        }
    }
}

fn resolve_case_insensitive(root: &Path, rel: &str) -> PathBuf {
    let mut current = root.to_path_buf();
    for seg in rel
        .split(['\\', '/'])
        .filter(|s| !s.is_empty() && *s != ".")
    {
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
    current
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
    let host_cpus = TopologyMapper::host_logical_cpu_count();
    let mapped = guest_cpu % host_cpus;
    let mut set: libc::cpu_set_t = std::mem::zeroed();
    libc::CPU_ZERO(&mut set);
    libc::CPU_SET(mapped as usize, &mut set);
    libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set);
    mapped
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
    let cur = std::slice::from_raw_parts(address.cast::<u8>(), sz);
    let cmp = std::slice::from_raw_parts(compare_address.cast::<u8>(), sz);
    if cur != cmp {
        return 1;
    }
    let mut exp_bytes = [0u8; 4];
    let copy_len = sz.min(4);
    exp_bytes[..copy_len].copy_from_slice(&cmp[..copy_len]);
    let expected = u32::from_ne_bytes(exp_bytes);

    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let ts_ptr = if timeout_ms != u32::MAX {
        ts.tv_sec = libc::time_t::from(timeout_ms / 1000);
        ts.tv_nsec = libc::c_long::from(timeout_ms % 1000) * 1_000_000;
        &ts as *const libc::timespec
    } else {
        ptr::null()
    };

    let rc = libc::syscall(
        libc::SYS_futex,
        address as usize,
        FUTEX_WAIT_PRIVATE_OP,
        expected,
        ts_ptr,
        ptr::null::<c_void>(),
        0usize,
    );
    if rc == 0 || *libc::__errno_location() == libc::EAGAIN {
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitWakeByAddressSingle(address: *mut c_void) {
    if !address.is_null() {
        libc::syscall(
            libc::SYS_futex,
            address as usize,
            FUTEX_WAKE_PRIVATE_OP,
            1i32,
            ptr::null::<libc::timespec>(),
            ptr::null::<c_void>(),
            0usize,
        );
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitWakeByAddressAll(address: *mut c_void) {
    if !address.is_null() {
        libc::syscall(
            libc::SYS_futex,
            address as usize,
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
    }));
    set_current_fiber(fiber);
    fiber.cast()
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCreateFiber(
    stack_size: u64,
    start_fn: Option<KraitFiberStartFn>,
    param: *mut c_void,
) -> *mut c_void {
    if start_fn.is_none() {
        return ptr::null_mut();
    }
    let sz = (stack_size as usize).max(65_536);
    let fiber = Box::into_raw(Box::new(FiberObj {
        ctx: Box::new(std::mem::zeroed()),
        stack: vec![0u8; sz],
        start_fn,
        param,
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
    let entry: extern "C" fn() =
        std::mem::transmute::<extern "C" fn(u32, u32), extern "C" fn()>(fiber_entry_trampoline);
    libc::makecontext((*fiber).ctx.as_mut(), entry, 2, lo, hi);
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
        set_current_fiber(ptr::null_mut());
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
    let resolved = resolve_case_insensitive(Path::new(&root), &s[2..]);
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
    allocated: std::collections::HashSet<u32>,
    free_list: Vec<u32>,
}

fn tls_allocator() -> &'static Mutex<TlsAllocator> {
    static ALLOC: OnceLock<Mutex<TlsAllocator>> = OnceLock::new();
    ALLOC.get_or_init(|| {
        Mutex::new(TlsAllocator {
            next_slot: 0,
            allocated: std::collections::HashSet::new(),
            free_list: Vec::new(),
        })
    })
}

thread_local! {
    static TLS_SLOTS: RefCell<HashMap<u32, usize>> = RefCell::new(HashMap::new());
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCreateEvent(
    manual_reset: i32,
    initial_state: i32,
) -> *mut c_void {
    let h = NEXT_EVENT_HANDLE.fetch_add(1, Ordering::Relaxed);
    event_table().lock().unwrap().insert(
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
    let ev = event_table().lock().unwrap().get(&h).cloned();
    let Some(ev) = ev else {
        return 0;
    };
    *ev.state.lock().unwrap() = true;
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
    let ev = event_table().lock().unwrap().get(&h).cloned();
    let Some(ev) = ev else {
        return 0;
    };
    *ev.state.lock().unwrap() = false;
    1
}

#[no_mangle]
pub unsafe extern "win64" fn KraitWaitForSingleObject(handle: *mut c_void, timeout_ms: u32) -> u32 {
    let h = handle as usize as u64;
    let ev = event_table().lock().unwrap().get(&h).cloned();
    let Some(ev) = ev else {
        return KRAIT_WAIT_FAILED;
    };
    let mut signaled = ev.state.lock().unwrap();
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
            signaled = ev.cv.wait(signaled).unwrap();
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
        let (guard, result) = ev.cv.wait_timeout(signaled, deadline - now).unwrap();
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
    i32::from(event_table().lock().unwrap().remove(&h).is_some())
}

#[no_mangle]
pub unsafe extern "win64" fn KraitTlsAlloc() -> u32 {
    let mut alloc = tls_allocator().lock().unwrap();
    let slot = if let Some(reused) = alloc.free_list.pop() {
        reused
    } else if alloc.next_slot < 1088 {
        let s = alloc.next_slot;
        alloc.next_slot += 1;
        s
    } else {
        return KRAIT_TLS_OUT_OF_INDEXES;
    };
    alloc.allocated.insert(slot);
    TLS_SLOTS.with(|map| {
        map.borrow_mut().insert(slot, 0);
    });
    slot
}

#[no_mangle]
pub unsafe extern "win64" fn KraitTlsFree(slot: u32) -> i32 {
    let mut alloc = tls_allocator().lock().unwrap();
    if alloc.allocated.remove(&slot) {
        alloc.free_list.push(slot);
        TLS_SLOTS.with(|map| {
            map.borrow_mut().remove(&slot);
        });
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitTlsGetValue(slot: u32) -> *mut c_void {
    let is_alloc = tls_allocator().lock().unwrap().allocated.contains(&slot);
    if !is_alloc {
        return ptr::null_mut();
    }
    TLS_SLOTS.with(|map| map.borrow().get(&slot).copied().unwrap_or(0) as *mut c_void)
}

#[no_mangle]
pub unsafe extern "win64" fn KraitTlsSetValue(slot: u32, val: *mut c_void) -> i32 {
    let is_alloc = tls_allocator().lock().unwrap().allocated.contains(&slot);
    if !is_alloc {
        return 0;
    }
    TLS_SLOTS.with(|map| {
        map.borrow_mut().insert(slot, val as usize);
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
