// SPDX-License-Identifier: GPL-3.0-only
use std::cell::UnsafeCell;
use std::ffi::{c_void, CStr};
use std::fmt::Write as _;
use std::mem::MaybeUninit;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Once;

use krait_telemetry::pix_current_breadcrumb;
use krait_xmem::UmaRegionRegistry;

#[derive(Debug, Clone, Default)]
pub struct CrashContext {
    pub signal_number: i32,
    pub fault_va: u64,
    pub instruction_ptr: u64,
    pub rsp: u64,
    pub rbp: u64,
    pub rax: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub backtrace_addrs: Vec<u64>,
}

struct SyncSigAction(UnsafeCell<libc::sigaction>);
unsafe impl Sync for SyncSigAction {}

#[repr(align(16))]
struct AltStackBuf(UnsafeCell<[u8; 32768]>);
unsafe impl Sync for AltStackBuf {}

static PREV_SEGV: SyncSigAction = SyncSigAction(UnsafeCell::new(unsafe {
    MaybeUninit::zeroed().assume_init()
}));
static PREV_BUS: SyncSigAction = SyncSigAction(UnsafeCell::new(unsafe {
    MaybeUninit::zeroed().assume_init()
}));
static ALT_STACK: AltStackBuf = AltStackBuf(UnsafeCell::new([0u8; 32768]));

static IMAGE_BASE: AtomicU64 = AtomicU64::new(0);
static IMAGE_SIZE: AtomicU64 = AtomicU64::new(0);
static INSTALL_ONCE: Once = Once::new();

#[allow(clippy::declare_interior_mutable_const)]
const ZERO_TID: AtomicU64 = AtomicU64::new(0);
static ACTIVE_TIDS: [AtomicU64; 64] = [ZERO_TID; 64];

fn current_tid() -> u64 {
    let tid = unsafe { libc::syscall(libc::SYS_gettid) };
    if tid > 0 {
        tid as u64
    } else {
        1
    }
}

struct ActiveTidGuard(Option<usize>);

impl ActiveTidGuard {
    fn enter(sig: libc::c_int) -> Self {
        let tid = current_tid();
        for slot in &ACTIVE_TIDS {
            if slot.load(Ordering::Acquire) == tid {
                unsafe {
                    libc::_exit(128 + (sig & 0x7F));
                }
            }
        }
        for (idx, slot) in ACTIVE_TIDS.iter().enumerate() {
            if slot
                .compare_exchange(0, tid, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return Self(Some(idx));
            }
        }
        Self(None)
    }
}

impl Drop for ActiveTidGuard {
    fn drop(&mut self) {
        if let Some(idx) = self.0 {
            ACTIVE_TIDS[idx].store(0, Ordering::Release);
        }
    }
}

fn append_bytes(dst: &mut [u8], pos: &mut usize, src: &[u8]) {
    let avail = dst.len().saturating_sub(*pos);
    let n = avail.min(src.len());
    dst[*pos..*pos + n].copy_from_slice(&src[..n]);
    *pos += n;
}

fn append_hex_u64(dst: &mut [u8], pos: &mut usize, mut val: u64) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    append_bytes(dst, pos, b"0x");
    let mut tmp = [0u8; 16];
    let mut n = 0usize;
    if val == 0 {
        tmp[n] = b'0';
        n += 1;
    } else {
        while val != 0 && n < tmp.len() {
            tmp[n] = HEX[(val & 0xF) as usize];
            n += 1;
            val >>= 4;
        }
    }
    while n > 0 && *pos < dst.len() {
        n -= 1;
        dst[*pos] = tmp[n];
        *pos += 1;
    }
}

fn append_dec_i32(dst: &mut [u8], pos: &mut usize, val: i32) {
    if val < 0 && *pos < dst.len() {
        dst[*pos] = b'-';
        *pos += 1;
    }
    let mut cur = val.unsigned_abs();
    let mut tmp = [0u8; 12];
    let mut n = 0usize;
    if cur == 0 {
        tmp[n] = b'0';
        n += 1;
    } else {
        while cur != 0 && n < tmp.len() {
            tmp[n] = b'0' + (cur % 10) as u8;
            n += 1;
            cur /= 10;
        }
    }
    while n > 0 && *pos < dst.len() {
        n -= 1;
        dst[*pos] = tmp[n];
        *pos += 1;
    }
}

unsafe fn write_crash_banner(sig: libc::c_int, info: *const libc::siginfo_t, uctx: *const c_void) {
    let fault_va = if !info.is_null() {
        (*info).si_addr() as u64
    } else {
        0
    };
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    let (rip, rsp, rbp, rax) = if !uctx.is_null() {
        let uc = &*(uctx.cast::<libc::ucontext_t>());
        (
            uc.uc_mcontext.gregs[libc::REG_RIP as usize] as u64,
            uc.uc_mcontext.gregs[libc::REG_RSP as usize] as u64,
            uc.uc_mcontext.gregs[libc::REG_RBP as usize] as u64,
            uc.uc_mcontext.gregs[libc::REG_RAX as usize] as u64,
        )
    } else {
        (0, 0, 0, 0)
    };
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    let (rip, rsp, rbp, rax) = {
        let _ = uctx;
        (0u64, 0u64, 0u64, 0u64)
    };

    let mut buf = [0u8; 512];
    let mut pos = 0usize;
    append_bytes(&mut buf, &mut pos, b"=== Krait Crash ===\nsignal=");
    append_dec_i32(&mut buf, &mut pos, sig);
    let sig_name: &[u8] = if sig == libc::SIGSEGV {
        b" (SIGSEGV)"
    } else if sig == libc::SIGBUS {
        b" (SIGBUS)"
    } else {
        b" (OTHER)"
    };
    append_bytes(&mut buf, &mut pos, sig_name);
    append_bytes(&mut buf, &mut pos, b" rip=");
    append_hex_u64(&mut buf, &mut pos, rip);
    append_bytes(&mut buf, &mut pos, b" fault_va=");
    append_hex_u64(&mut buf, &mut pos, fault_va);
    append_bytes(&mut buf, &mut pos, b" rsp=");
    append_hex_u64(&mut buf, &mut pos, rsp);
    append_bytes(&mut buf, &mut pos, b" rbp=");
    append_hex_u64(&mut buf, &mut pos, rbp);
    append_bytes(&mut buf, &mut pos, b" rax=");
    append_hex_u64(&mut buf, &mut pos, rax);
    append_bytes(&mut buf, &mut pos, b"\n");
    let _ = libc::write(libc::STDERR_FILENO, buf.as_ptr().cast::<c_void>(), pos);
}

unsafe fn re_raise_if_software(sig: libc::c_int, info: *const libc::siginfo_t) {
    if !info.is_null() && (*info).si_code <= 0 {
        let mut set: libc::sigset_t = MaybeUninit::zeroed().assume_init();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, sig);
        libc::sigprocmask(libc::SIG_UNBLOCK, &set, ptr::null_mut());
        libc::raise(sig);
    }
}

unsafe extern "C" fn crash_signal_handler(
    sig: libc::c_int,
    info: *mut libc::siginfo_t,
    uctx: *mut c_void,
) {
    let errno_ptr = libc::__errno_location();
    let saved_errno = *errno_ptr;
    let _guard = ActiveTidGuard::enter(sig);

    let prev = if sig == libc::SIGBUS {
        *PREV_BUS.0.get()
    } else {
        *PREV_SEGV.0.get()
    };
    let self_addr = crash_signal_handler as *const () as usize;

    if (prev.sa_flags & libc::SA_SIGINFO) != 0
        && prev.sa_sigaction != 0
        && prev.sa_sigaction != self_addr
    {
        *errno_ptr = saved_errno;
        let prev_fn: extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut c_void) =
            std::mem::transmute(prev.sa_sigaction);
        prev_fn(sig, info, uctx);

        let mut cur: libc::sigaction = MaybeUninit::zeroed().assume_init();
        libc::sigaction(sig, ptr::null(), &mut cur);
        if (cur.sa_flags & libc::SA_SIGINFO) == 0 && cur.sa_sigaction == libc::SIG_DFL {
            write_crash_banner(sig, info, uctx);
            *errno_ptr = saved_errno;
            re_raise_if_software(sig, info);
            return;
        }
        *errno_ptr = saved_errno;
        return;
    }

    if (prev.sa_flags & libc::SA_SIGINFO) == 0
        && prev.sa_sigaction != libc::SIG_DFL
        && prev.sa_sigaction != libc::SIG_IGN
        && prev.sa_sigaction != 0
    {
        *errno_ptr = saved_errno;
        let prev_fn: extern "C" fn(libc::c_int) = std::mem::transmute(prev.sa_sigaction);
        prev_fn(sig);

        let mut cur: libc::sigaction = MaybeUninit::zeroed().assume_init();
        libc::sigaction(sig, ptr::null(), &mut cur);
        if (cur.sa_flags & libc::SA_SIGINFO) == 0 && cur.sa_sigaction == libc::SIG_DFL {
            write_crash_banner(sig, info, uctx);
            *errno_ptr = saved_errno;
            re_raise_if_software(sig, info);
            return;
        }
        *errno_ptr = saved_errno;
        return;
    }

    write_crash_banner(sig, info, uctx);
    let mut dfl: libc::sigaction = MaybeUninit::zeroed().assume_init();
    dfl.sa_sigaction = libc::SIG_DFL;
    libc::sigemptyset(&mut dfl.sa_mask);
    libc::sigaction(sig, &dfl, ptr::null_mut());
    *errno_ptr = saved_errno;
    re_raise_if_software(sig, info);
}

pub fn set_crash_image_range(base: u64, size: u64) {
    IMAGE_BASE.store(base, Ordering::Release);
    IMAGE_SIZE.store(size, Ordering::Release);
}

pub fn format_crash_report(ctx: &CrashContext) -> String {
    let sig_label = if ctx.signal_number == libc::SIGSEGV {
        "SIGSEGV"
    } else if ctx.signal_number == libc::SIGBUS {
        "SIGBUS"
    } else {
        "OTHER"
    };

    let mut out = String::new();
    let _ = writeln!(out, "=== Krait Crash Report ===");
    let _ = writeln!(out, "signal={} ({sig_label})", ctx.signal_number);
    let _ = writeln!(out, "rip=0x{:x}", ctx.instruction_ptr);
    let _ = writeln!(out, "fault_va=0x{:x}", ctx.fault_va);
    let _ = writeln!(
        out,
        "regs: rsp=0x{:x} rbp=0x{:x} rax=0x{:x} rcx=0x{:x} rdx=0x{:x}",
        ctx.rsp, ctx.rbp, ctx.rax, ctx.rcx, ctx.rdx
    );

    if let Some(region) = UmaRegionRegistry::instance().try_lookup(ctx.fault_va) {
        let _ = writeln!(
            out,
            "uma_region=base:0x{:x} size:0x{:x} protect:0x{:x} flags:0x{:x}",
            region.base_va, region.size, region.win_protect, region.flags
        );
    } else {
        let _ = writeln!(out, "uma_region=none");
    }

    let breadcrumb = pix_current_breadcrumb();
    if breadcrumb.is_empty() {
        let _ = writeln!(out, "pix_breadcrumb=<none>");
    } else {
        let _ = writeln!(out, "pix_breadcrumb={breadcrumb}");
    }

    if !ctx.backtrace_addrs.is_empty() {
        let img_base = IMAGE_BASE.load(Ordering::Acquire);
        let img_size = IMAGE_SIZE.load(Ordering::Acquire);
        let _ = writeln!(out, "backtrace:");
        for (i, &addr) in ctx.backtrace_addrs.iter().enumerate() {
            let _ = write!(out, "  #{i} 0x{addr:x}");
            if img_size > 0 && addr >= img_base && (addr - img_base) < img_size {
                let _ = write!(out, " <pe_image>+0x{:x}", addr - img_base);
            } else {
                let mut dl_info: libc::Dl_info = unsafe { MaybeUninit::zeroed().assume_init() };
                if unsafe { libc::dladdr(addr as usize as *const c_void, &mut dl_info) } != 0
                    && !dl_info.dli_sname.is_null()
                {
                    let name = unsafe { CStr::from_ptr(dl_info.dli_sname) }.to_string_lossy();
                    let sym_addr = dl_info.dli_saddr as u64;
                    if !dl_info.dli_saddr.is_null() && addr >= sym_addr {
                        let _ = write!(out, " {name}+0x{:x}", addr - sym_addr);
                    } else {
                        let _ = write!(out, " {name}");
                    }
                }
            }
            out.push('\n');
        }
    }
    out
}

pub fn install_crash_handler() {
    INSTALL_ONCE.call_once(|| unsafe {
        let mut old_ss: libc::stack_t = MaybeUninit::zeroed().assume_init();
        if libc::sigaltstack(ptr::null(), &mut old_ss) == 0
            && (old_ss.ss_flags & libc::SS_DISABLE) != 0
        {
            let ss = libc::stack_t {
                ss_sp: (*ALT_STACK.0.get()).as_mut_ptr().cast::<c_void>(),
                ss_flags: 0,
                ss_size: 32768,
            };
            let _ = libc::sigaltstack(&ss, ptr::null_mut());
        }

        // Snapshot prior actions before installing our handler so concurrent faults never observe null.
        let _ = libc::sigaction(libc::SIGSEGV, ptr::null(), PREV_SEGV.0.get());
        let _ = libc::sigaction(libc::SIGBUS, ptr::null(), PREV_BUS.0.get());
        let mut sa: libc::sigaction = MaybeUninit::zeroed().assume_init();
        sa.sa_sigaction = crash_signal_handler as *const () as usize;
        sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        libc::sigemptyset(&mut sa.sa_mask);
        libc::sigaddset(&mut sa.sa_mask, libc::SIGSEGV);
        libc::sigaddset(&mut sa.sa_mask, libc::SIGBUS);
        libc::sigaction(libc::SIGSEGV, &sa, ptr::null_mut());
        libc::sigaction(libc::SIGBUS, &sa, ptr::null_mut());
    });
}
