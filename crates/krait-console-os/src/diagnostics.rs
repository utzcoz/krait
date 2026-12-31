// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_void, CStr};
use std::fs;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

const MAX_SNAPSHOTS: usize = 256;

fn lock_state() -> MutexGuard<'static, DiagState> {
    state().lock().unwrap_or_else(PoisonError::into_inner)
}

#[repr(C)]
#[derive(Debug, Clone)]
pub struct ModuleEntry {
    pub base_addr: u64,
    pub size: u64,
    pub name: String,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ModuleEntry32A {
    pub dw_size: u32,
    pub mod_base_addr: u64,
    pub mod_base_size: u32,
    pub sz_module: [c_char; 256],
}

impl Default for ModuleEntry32A {
    fn default() -> Self {
        Self {
            dw_size: core::mem::size_of::<Self>() as u32,
            mod_base_addr: 0,
            mod_base_size: 0,
            sz_module: [0; 256],
        }
    }
}

struct Snapshot {
    modules: Vec<ModuleEntry>,
    mod_idx: usize,
    threads: Vec<u32>,
    thr_idx: usize,
    procs: Vec<u32>,
    proc_idx: usize,
    heap_idx: usize,
}

struct SymState {
    initialized: bool,
    options: u32,
    search_path: String,
    modules: HashMap<u64, (String, u64)>,
}

struct DiagState {
    snapshots: HashMap<u64, Snapshot>,
    snapshot_order: VecDeque<u64>,
    sym: SymState,
}

fn state() -> &'static Mutex<DiagState> {
    static STATE: OnceLock<Mutex<DiagState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(DiagState {
            snapshots: HashMap::new(),
            snapshot_order: VecDeque::new(),
            sym: SymState {
                initialized: false,
                options: 0,
                search_path: String::new(),
                modules: HashMap::new(),
            },
        })
    })
}

static NEXT_SNAP: AtomicU64 = AtomicU64::new(1);
static SYM_SEQ: AtomicU32 = AtomicU32::new(1);

fn read_self_modules() -> Vec<ModuleEntry> {
    let mut out = Vec::new();
    let Ok(maps) = fs::read_to_string("/proc/self/maps") else {
        return out;
    };
    let mut seen = std::collections::HashSet::new();
    for line in maps.lines() {
        let mut parts = line.split_whitespace();
        let Some(range) = parts.next() else {
            continue;
        };
        let _perms = parts.next();
        let _off = parts.next();
        let _dev = parts.next();
        let _inode = parts.next();
        let Some(path) = parts.next() else {
            continue;
        };
        if path.starts_with('[') || !seen.insert(path.to_owned()) {
            continue;
        }
        let Some((lo_s, hi_s)) = range.split_once('-') else {
            continue;
        };
        let (Ok(lo), Ok(hi)) = (u64::from_str_radix(lo_s, 16), u64::from_str_radix(hi_s, 16))
        else {
            continue;
        };
        out.push(ModuleEntry {
            base_addr: lo,
            size: hi.saturating_sub(lo),
            name: path.to_owned(),
        });
    }
    out
}

fn read_self_threads() -> Vec<u32> {
    let mut tids = Vec::new();
    if let Ok(entries) = fs::read_dir("/proc/self/task") {
        for e in entries.flatten() {
            if let Ok(name) = e.file_name().into_string() {
                if let Ok(tid) = name.parse::<u32>() {
                    tids.push(tid);
                }
            }
        }
    }
    if tids.is_empty() {
        tids.push(unsafe { libc::syscall(libc::SYS_gettid) as u32 });
    }
    tids
}

fn copy_cstr(src: &str, dst: &mut [c_char]) {
    let max_copy = dst.len().saturating_sub(1);
    let n = src.len().min(max_copy);
    for (i, b) in src.bytes().take(n).enumerate() {
        dst[i] = b as c_char;
    }
    if !dst.is_empty() {
        dst[n] = 0;
    }
}

// ============================================================================
// toolhelpx.dll (14 exports)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn CreateToolhelp32Snapshot(_flags: u32, _pid: u32) -> *mut c_void {
    let snap = Snapshot {
        modules: read_self_modules(),
        mod_idx: 0,
        threads: read_self_threads(),
        thr_idx: 0,
        procs: vec![libc::getpid() as u32],
        proc_idx: 0,
        heap_idx: 0,
    };
    let id = NEXT_SNAP.fetch_add(1, Ordering::Relaxed);
    let mut st = lock_state();
    while st.snapshot_order.len() >= MAX_SNAPSHOTS {
        if let Some(old_id) = st.snapshot_order.pop_front() {
            st.snapshots.remove(&old_id);
        }
    }
    st.snapshot_order.push_back(id);
    st.snapshots.insert(id, snap);
    id as usize as *mut c_void
}

#[no_mangle]
pub unsafe extern "win64" fn CloseToolhelp32Snapshot(snap: *mut c_void) -> i32 {
    if snap.is_null() {
        return 0;
    }
    let id = snap as usize as u64;
    let mut st = lock_state();
    let removed = st.snapshots.remove(&id).is_some();
    if removed {
        st.snapshot_order.retain(|&x| x != id);
    }
    i32::from(removed)
}

#[no_mangle]
pub unsafe extern "win64" fn Module32First(snap: *mut c_void, out: *mut ModuleEntry32A) -> i32 {
    if out.is_null() {
        return 0;
    }
    let id = snap as usize as u64;
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(s) = st.snapshots.get_mut(&id) else {
        return 0;
    };
    s.mod_idx = 0;
    if let Some(m) = s.modules.first() {
        (*out).mod_base_addr = m.base_addr;
        (*out).mod_base_size = m.size as u32;
        copy_cstr(&m.name, &mut (*out).sz_module);
        s.mod_idx = 1;
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn Module32Next(snap: *mut c_void, out: *mut ModuleEntry32A) -> i32 {
    if out.is_null() {
        return 0;
    }
    let id = snap as usize as u64;
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(s) = st.snapshots.get_mut(&id) else {
        return 0;
    };
    if let Some(m) = s.modules.get(s.mod_idx) {
        (*out).mod_base_addr = m.base_addr;
        (*out).mod_base_size = m.size as u32;
        copy_cstr(&m.name, &mut (*out).sz_module);
        s.mod_idx += 1;
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn Module32FirstW(snap: *mut c_void, out_base: *mut u64) -> i32 {
    let mut entry = ModuleEntry32A::default();
    let ok = Module32First(snap, &mut entry);
    if ok != 0 && !out_base.is_null() {
        *out_base = entry.mod_base_addr;
    }
    ok
}

#[no_mangle]
pub unsafe extern "win64" fn Module32NextW(snap: *mut c_void, out_base: *mut u64) -> i32 {
    let mut entry = ModuleEntry32A::default();
    let ok = Module32Next(snap, &mut entry);
    if ok != 0 && !out_base.is_null() {
        *out_base = entry.mod_base_addr;
    }
    ok
}

#[no_mangle]
pub unsafe extern "win64" fn Thread32First(snap: *mut c_void, out_tid: *mut u32) -> i32 {
    if out_tid.is_null() {
        return 0;
    }
    let id = snap as usize as u64;
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(s) = st.snapshots.get_mut(&id) else {
        return 0;
    };
    s.thr_idx = 0;
    if let Some(&tid) = s.threads.first() {
        *out_tid = tid;
        s.thr_idx = 1;
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn Thread32Next(snap: *mut c_void, out_tid: *mut u32) -> i32 {
    if out_tid.is_null() {
        return 0;
    }
    let id = snap as usize as u64;
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(s) = st.snapshots.get_mut(&id) else {
        return 0;
    };
    if let Some(&tid) = s.threads.get(s.thr_idx) {
        *out_tid = tid;
        s.thr_idx += 1;
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn Process32First(snap: *mut c_void, out_pid: *mut u32) -> i32 {
    if out_pid.is_null() {
        return 0;
    }
    let id = snap as usize as u64;
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(s) = st.snapshots.get_mut(&id) else {
        return 0;
    };
    s.proc_idx = 0;
    if let Some(&pid) = s.procs.first() {
        *out_pid = pid;
        s.proc_idx = 1;
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn Process32Next(snap: *mut c_void, out_pid: *mut u32) -> i32 {
    if out_pid.is_null() {
        return 0;
    }
    let id = snap as usize as u64;
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(s) = st.snapshots.get_mut(&id) else {
        return 0;
    };
    if let Some(&pid) = s.procs.get(s.proc_idx) {
        *out_pid = pid;
        s.proc_idx += 1;
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn Heap32ListFirst(snap: *mut c_void, out_heap_id: *mut u64) -> i32 {
    if out_heap_id.is_null() {
        return 0;
    }
    let id = snap as usize as u64;
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(s) = st.snapshots.get_mut(&id) else {
        return 0;
    };
    s.heap_idx = 1;
    *out_heap_id = 1;
    1
}

#[no_mangle]
pub unsafe extern "win64" fn Heap32ListNext(_snap: *mut c_void, _out_heap_id: *mut u64) -> i32 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn Heap32First(out_block: *mut u64, _pid: u32, _heap_id: u64) -> i32 {
    if out_block.is_null() {
        return 0;
    }
    *out_block = 0;
    0
}

#[no_mangle]
pub unsafe extern "win64" fn Heap32Next(_out_block: *mut u64) -> i32 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn Toolhelp32ReadProcessMemory(
    pid: u32,
    base_addr: *const c_void,
    buf: *mut c_void,
    size: usize,
    out_read: *mut usize,
) -> i32 {
    if !out_read.is_null() {
        *out_read = 0;
    }
    if base_addr.is_null() || buf.is_null() {
        return 0;
    }
    if size == 0 {
        return 1;
    }
    let self_pid = libc::getpid();
    let target_pid = if pid == 0 {
        self_pid
    } else {
        pid as libc::pid_t
    };
    let mut scratch = vec![0u8; size];
    let local_iov = libc::iovec {
        iov_base: scratch.as_mut_ptr().cast(),
        iov_len: size,
    };
    let remote_iov = libc::iovec {
        iov_base: base_addr as *mut c_void,
        iov_len: size,
    };
    let n = libc::process_vm_readv(target_pid, &local_iov, 1, &remote_iov, 1, 0);
    if n >= 0 {
        let got = n as usize;
        if got > 0 {
            std::ptr::copy_nonoverlapping(scratch.as_ptr(), buf.cast::<u8>(), got);
        }
        if !out_read.is_null() {
            *out_read = got;
        }
        return i32::from(got == size);
    }
    let err = *libc::__errno_location();
    if target_pid == self_pid && (err == libc::EPERM || err == libc::ENOSYS) {
        // Fallback for restricted containers: kernel-checked copy via /proc/self/mem or pipe.
        if let Ok(file) = fs::File::open("/proc/self/mem") {
            use std::os::unix::io::AsRawFd;
            let fd = file.as_raw_fd();
            let mut tmp = vec![0u8; size];
            let got = libc::pread(
                fd,
                tmp.as_mut_ptr().cast(),
                size,
                base_addr as usize as libc::off_t,
            );
            if got >= 0 {
                let got_usize = got as usize;
                std::ptr::copy_nonoverlapping(tmp.as_ptr(), buf.cast::<u8>(), got_usize);
                if !out_read.is_null() {
                    *out_read = got_usize;
                }
                return i32::from(got_usize == size);
            }
        }
        let mut fds = [0 as libc::c_int; 2];
        if libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) == 0 {
            let mut tmp = vec![0u8; size];
            let mut done = 0usize;
            while done < size {
                let chunk = (size - done).min(4096);
                let w = libc::write(fds[1], base_addr.cast::<u8>().add(done).cast(), chunk);
                if w <= 0 {
                    break;
                }
                let r = libc::read(fds[0], tmp.as_mut_ptr().add(done).cast(), w as usize);
                if r <= 0 {
                    break;
                }
                done += r as usize;
            }
            libc::close(fds[0]);
            libc::close(fds[1]);
            if done > 0 {
                std::ptr::copy_nonoverlapping(tmp.as_ptr(), buf.cast::<u8>(), done);
            }
            if !out_read.is_null() {
                *out_read = done;
            }
            return i32::from(done == size);
        }
    }
    0
}

// ============================================================================
// dbghelpx.dll (24 exports)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn SymInitialize(
    _proc_h: *mut c_void,
    search_path: *const c_char,
    _invade: i32,
) -> i32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    st.sym.initialized = true;
    if !search_path.is_null() {
        st.sym.search_path = CStr::from_ptr(search_path).to_string_lossy().into_owned();
    }
    st.sym.modules.clear();
    for m in read_self_modules() {
        st.sym.modules.insert(m.base_addr, (m.name, m.size));
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn SymInitializeW(
    proc_h: *mut c_void,
    _search_path: *const u16,
    invade: i32,
) -> i32 {
    SymInitialize(proc_h, std::ptr::null(), invade)
}

#[no_mangle]
pub unsafe extern "win64" fn SymCleanup(_proc_h: *mut c_void) -> i32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    st.sym.initialized = false;
    st.sym.modules.clear();
    1
}

#[no_mangle]
pub unsafe extern "win64" fn SymGetOptions() -> u32 {
    state()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .sym
        .options
}

#[no_mangle]
pub unsafe extern "win64" fn SymSetOptions(opts: u32) -> u32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let prev = st.sym.options;
    st.sym.options = opts;
    prev
}

#[no_mangle]
pub unsafe extern "win64" fn SymFromAddr(
    _proc_h: *mut c_void,
    addr: u64,
    out_disp: *mut u64,
    out_name: *mut c_char,
    name_cap: u32,
) -> i32 {
    if !out_disp.is_null() {
        *out_disp = 0;
    }
    if !out_name.is_null() && name_cap > 0 {
        let label = format!("sub_{addr:x}");
        let slice = std::slice::from_raw_parts_mut(out_name, name_cap as usize);
        copy_cstr(&label, slice);
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn SymFromAddrW(
    proc_h: *mut c_void,
    addr: u64,
    out_disp: *mut u64,
    _out_name: *mut u16,
    _name_cap: u32,
) -> i32 {
    SymFromAddr(proc_h, addr, out_disp, std::ptr::null_mut(), 0)
}

#[no_mangle]
pub unsafe extern "win64" fn SymFromName(
    _proc_h: *mut c_void,
    _name: *const c_char,
    out_addr: *mut u64,
) -> i32 {
    if !out_addr.is_null() {
        *out_addr = 0;
    }
    0
}

#[no_mangle]
pub unsafe extern "win64" fn SymGetLineFromAddr64(
    _proc_h: *mut c_void,
    _addr: u64,
    out_disp: *mut u32,
    out_line: *mut u32,
) -> i32 {
    if !out_disp.is_null() {
        *out_disp = 0;
    }
    if !out_line.is_null() {
        *out_line = 0;
    }
    0
}

#[no_mangle]
pub unsafe extern "win64" fn SymGetModuleInfo64(
    _proc_h: *mut c_void,
    addr: u64,
    out_base: *mut u64,
    out_size: *mut u32,
) -> i32 {
    let st = state().lock().unwrap_or_else(PoisonError::into_inner);
    for (&base, (_, size)) in &st.sym.modules {
        if addr >= base && addr < base.saturating_add(*size) {
            if !out_base.is_null() {
                *out_base = base;
            }
            if !out_size.is_null() {
                *out_size = *size as u32;
            }
            return 1;
        }
    }
    0
}

#[no_mangle]
pub unsafe extern "win64" fn SymGetModuleBase64(proc_h: *mut c_void, addr: u64) -> u64 {
    let mut base = 0u64;
    if SymGetModuleInfo64(proc_h, addr, &mut base, std::ptr::null_mut()) != 0 {
        base
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn SymLoadModuleEx(
    _proc_h: *mut c_void,
    _file_h: *mut c_void,
    image_name: *const c_char,
    _module_name: *const c_char,
    base_of_dll: u64,
    dll_size: u32,
    _data: *mut c_void,
    _flags: u32,
) -> u64 {
    let name = if image_name.is_null() {
        "module".to_owned()
    } else {
        CStr::from_ptr(image_name).to_string_lossy().into_owned()
    };
    let base = if base_of_dll != 0 {
        base_of_dll
    } else {
        0x1_0000_0000 + u64::from(SYM_SEQ.fetch_add(1, Ordering::Relaxed)) * 0x100000
    };
    state()
        .lock()
        .unwrap()
        .sym
        .modules
        .insert(base, (name, u64::from(dll_size.max(0x1000))));
    base
}

#[no_mangle]
pub unsafe extern "win64" fn SymLoadModuleExW(
    proc_h: *mut c_void,
    file_h: *mut c_void,
    _image_name: *const u16,
    _module_name: *const u16,
    base_of_dll: u64,
    dll_size: u32,
    data: *mut c_void,
    flags: u32,
) -> u64 {
    SymLoadModuleEx(
        proc_h,
        file_h,
        std::ptr::null(),
        std::ptr::null(),
        base_of_dll,
        dll_size,
        data,
        flags,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn SymUnloadModule64(_proc_h: *mut c_void, base_of_dll: u64) -> i32 {
    i32::from(
        state()
            .lock()
            .unwrap()
            .sym
            .modules
            .remove(&base_of_dll)
            .is_some(),
    )
}

#[no_mangle]
pub unsafe extern "win64" fn SymRefreshModuleList(_proc_h: *mut c_void) -> i32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    for m in read_self_modules() {
        st.sym.modules.insert(m.base_addr, (m.name, m.size));
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn StackWalk64(
    _machine: u32,
    _proc_h: *mut c_void,
    _thread_h: *mut c_void,
    _frame: *mut c_void,
    _ctx: *mut c_void,
    _read_fn: *mut c_void,
    _fta_fn: *mut c_void,
    _mod_fn: *mut c_void,
    _xlate_fn: *mut c_void,
) -> i32 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn MiniDumpWriteDump(
    _proc_h: *mut c_void,
    _pid: u32,
    file_path: *const c_char,
    _dump_type: u32,
    _exc: *const c_void,
    _user: *const c_void,
    _cb: *const c_void,
) -> i32 {
    if file_path.is_null() {
        return 0;
    }
    let path = CStr::from_ptr(file_path).to_string_lossy().into_owned();
    // Valid MINIDUMP_HEADER (32 bytes): signature "MDMP", version 0xA793.
    let mut hdr = [0u8; 32];
    hdr[0..4].copy_from_slice(b"MDMP");
    hdr[4..6].copy_from_slice(&0xA793u16.to_le_bytes());
    hdr[6..8].copy_from_slice(&0x0000u16.to_le_bytes());
    hdr[8..12].copy_from_slice(&0u32.to_le_bytes());
    hdr[12..16].copy_from_slice(&32u32.to_le_bytes());
    i32::from(fs::write(path, hdr).is_ok())
}

#[no_mangle]
pub unsafe extern "win64" fn UnDecorateSymbolName(
    name: *const c_char,
    out_buf: *mut c_char,
    max_len: u32,
    _flags: u32,
) -> u32 {
    if name.is_null() || out_buf.is_null() || max_len == 0 {
        return 0;
    }
    let s = CStr::from_ptr(name).to_string_lossy();
    let dst = std::slice::from_raw_parts_mut(out_buf, max_len as usize);
    copy_cstr(&s, dst);
    s.len().min(max_len.saturating_sub(1) as usize) as u32
}

#[no_mangle]
pub unsafe extern "win64" fn ImageNtHeader(base: *mut c_void) -> *mut c_void {
    if base.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = base.cast::<u8>();
    if *bytes != b'M' || *bytes.add(1) != b'Z' {
        return std::ptr::null_mut();
    }
    let e_lfanew = u32::from_le_bytes([
        *bytes.add(0x3C),
        *bytes.add(0x3D),
        *bytes.add(0x3E),
        *bytes.add(0x3F),
    ]) as usize;
    if !(0x40..=0x1000_0000).contains(&e_lfanew) {
        return std::ptr::null_mut();
    }
    if (bytes as usize).checked_add(e_lfanew).is_none() {
        return std::ptr::null_mut();
    }
    let nt = bytes.add(e_lfanew);
    if *nt == b'P' && *nt.add(1) == b'E' && *nt.add(2) == 0 && *nt.add(3) == 0 {
        nt.cast()
    } else {
        std::ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ImageRvaToVa(
    _nt_headers: *const c_void,
    base: *mut c_void,
    rva: u32,
    _last_sec: *mut *mut c_void,
) -> *mut c_void {
    if base.is_null() {
        return std::ptr::null_mut();
    }
    base.cast::<u8>().add(rva as usize).cast()
}

#[no_mangle]
pub unsafe extern "win64" fn ImageDirectoryEntryToData(
    base: *mut c_void,
    _mapped_as_image: u8,
    dir_entry: u16,
    out_size: *mut u32,
) -> *mut c_void {
    if !out_size.is_null() {
        *out_size = 0;
    }
    let nt = ImageNtHeader(base);
    if nt.is_null() || dir_entry >= 16 {
        return std::ptr::null_mut();
    }
    let nt_b = nt.cast::<u8>();
    let size_of_opt = u16::from_le_bytes([*nt_b.add(20), *nt_b.add(21)]) as usize;
    if size_of_opt < 2 {
        return std::ptr::null_mut();
    }
    let opt = nt_b.add(24);
    let magic = u16::from_le_bytes([*opt, *opt.add(1)]);
    let (num_rva_off, dd_off) = match magic {
        0x010B => (92usize, 96usize),   // PE32
        0x020B => (108usize, 112usize), // PE32+
        _ => return std::ptr::null_mut(),
    };
    if size_of_opt < dd_off {
        return std::ptr::null_mut();
    }
    let num_rva_and_sizes = u32::from_le_bytes([
        *opt.add(num_rva_off),
        *opt.add(num_rva_off + 1),
        *opt.add(num_rva_off + 2),
        *opt.add(num_rva_off + 3),
    ]) as usize;
    let avail_dirs = ((size_of_opt - dd_off) / 8).min(num_rva_and_sizes).min(16);
    if usize::from(dir_entry) >= avail_dirs {
        return std::ptr::null_mut();
    }
    let entry = opt.add(dd_off + usize::from(dir_entry) * 8);
    let rva = u32::from_le_bytes([*entry, *entry.add(1), *entry.add(2), *entry.add(3)]);
    let sz = u32::from_le_bytes([*entry.add(4), *entry.add(5), *entry.add(6), *entry.add(7)]);
    if !out_size.is_null() {
        *out_size = sz;
    }
    if rva == 0 {
        std::ptr::null_mut()
    } else {
        base.cast::<u8>().add(rva as usize).cast()
    }
}

#[no_mangle]
pub unsafe extern "win64" fn SymFunctionTableAccess64(
    _proc_h: *mut c_void,
    _addr: u64,
) -> *mut c_void {
    std::ptr::null_mut()
}

#[no_mangle]
pub unsafe extern "win64" fn SymSetSearchPath(_proc_h: *mut c_void, path: *const c_char) -> i32 {
    if path.is_null() {
        return 0;
    }
    state()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .sym
        .search_path = CStr::from_ptr(path).to_string_lossy().into_owned();
    1
}

#[no_mangle]
pub unsafe extern "win64" fn SymGetSearchPath(
    _proc_h: *mut c_void,
    out_buf: *mut c_char,
    cap: u32,
) -> i32 {
    if out_buf.is_null() || cap == 0 {
        return 0;
    }
    let sp = state()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .sym
        .search_path
        .clone();
    let dst = std::slice::from_raw_parts_mut(out_buf, cap as usize);
    copy_cstr(&sp, dst);
    1
}
