// SPDX-License-Identifier: GPL-3.0-only

use crate::lock_or_recover;
use ash::ext::external_memory_host;
use ash::vk::{self, Handle};
use krait_kernelx::log::{KraitLogger, LogChannel, LogLevel};
use krait_xmem::{PageRange, UmaRegionRegistry};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UmaTier {
    Tier1ZeroCopy = 1,
    Tier2ShadowDirty = 2,
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UmaTrackerMode {
    MprotectSigsegv = 1,
    UserfaultfdWp = 2,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct UmaManagerStats {
    pub upload_bytes: u64,
    pub readback_bytes: u64,
    pub fault_count: u64,
    pub flush_batches: u64,
    pub active_regions: u64,
    pub tier: u32,
    pub tracker: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct UmaBufferBinding {
    pub base_va: u64,
    pub size: u64,
    pub buffer: vk::Buffer,
    pub memory: vk::DeviceMemory,
    pub device_addr: vk::DeviceAddress,
    pub tier: UmaTier,
}

const MAX_SIGNAL_REGIONS: usize = 128;

// Verified Linux x86_64 userfaultfd ABI constants.
const UFFD_API: u64 = 0xAA;
const UFFD_FEATURE_PAGEFAULT_FLAG_WP: u64 = 0x1;
const UFFD_EVENT_PAGEFAULT: u8 = 0x12;
const UFFD_USER_MODE_ONLY: libc::c_int = 1;
const UFFDIO_REGISTER_MODE_WP: u64 = 0x2;
const UFFDIO_WRITEPROTECT_MODE_WP: u64 = 0x1;
const UFFDIO_API: libc::c_ulong = 0xc018_aa3f;
const UFFDIO_REGISTER: libc::c_ulong = 0xc020_aa00;
const UFFDIO_UNREGISTER: libc::c_ulong = 0x8010_aa01;
const UFFDIO_WRITEPROTECT: libc::c_ulong = 0xc018_aa06;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct UffdioRange {
    start: u64,
    len: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct UffdioApi {
    api: u64,
    features: u64,
    ioctls: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct UffdioRegister {
    range: UffdioRange,
    mode: u64,
    ioctls: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct UffdioWriteProtect {
    range: UffdioRange,
    mode: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UffdMsg {
    event: u8,
    reserved1: u8,
    reserved2: u16,
    reserved3: u32,
    pad0: u64,
    pagefault_address: u64,
    pad1: u64,
}

const _: () = assert!(core::mem::size_of::<UffdioRange>() == 16);
const _: () = assert!(core::mem::size_of::<UffdioApi>() == 24);
const _: () = assert!(core::mem::size_of::<UffdioRegister>() == 32);
const _: () = assert!(core::mem::size_of::<UffdioWriteProtect>() == 24);
const _: () = assert!(core::mem::size_of::<UffdMsg>() == 32);

struct SignalRegionSlot {
    active: AtomicBool,
    readers: AtomicUsize,
    base_va: AtomicU64,
    size: AtomicU64,
    host_page_size: AtomicU32,
    word_count: AtomicUsize,
    dirty_words: AtomicPtr<AtomicU64>,
}

impl SignalRegionSlot {
    const fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            readers: AtomicUsize::new(0),
            base_va: AtomicU64::new(0),
            size: AtomicU64::new(0),
            host_page_size: AtomicU32::new(4096),
            word_count: AtomicUsize::new(0),
            dirty_words: AtomicPtr::new(core::ptr::null_mut()),
        }
    }
}

#[allow(clippy::declare_interior_mutable_const)]
const EMPTY_SLOT: SignalRegionSlot = SignalRegionSlot::new();

static SIGNAL_SLOTS: [SignalRegionSlot; MAX_SIGNAL_REGIONS] = [EMPTY_SLOT; MAX_SIGNAL_REGIONS];
static SIGNAL_FAULT_COUNT: AtomicU64 = AtomicU64::new(0);
static PREV_SIGACTION: AtomicPtr<libc::sigaction> = AtomicPtr::new(core::ptr::null_mut());
static SIG_LOCK: Mutex<bool> = Mutex::new(false);

extern "C" fn uma_sigsegv_handler(
    sig: libc::c_int,
    info: *mut libc::siginfo_t,
    ucontext: *mut c_void,
) {
    const SEGV_ACCERR: libc::c_int = 2;
    let saved_errno = unsafe { *libc::__errno_location() };
    if !info.is_null() && unsafe { (*info).si_code } == SEGV_ACCERR {
        let fault_addr = unsafe { (*info).si_addr() } as u64;
        if fault_addr != 0 {
            for slot in &SIGNAL_SLOTS {
                if !slot.active.load(Ordering::SeqCst) {
                    continue;
                }
                slot.readers.fetch_add(1, Ordering::SeqCst);
                if !slot.active.load(Ordering::SeqCst) {
                    slot.readers.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let base = slot.base_va.load(Ordering::Relaxed);
                let size = slot.size.load(Ordering::Relaxed);
                if fault_addr >= base && fault_addr < base.saturating_add(size) {
                    let ps = slot.host_page_size.load(Ordering::Relaxed) as u64;
                    let aligned_page = fault_addr & !(ps - 1);
                    let mp_rc = unsafe {
                        libc::mprotect(
                            aligned_page as *mut c_void,
                            ps as usize,
                            libc::PROT_READ | libc::PROT_WRITE,
                        )
                    };
                    if mp_rc != 0 {
                        slot.readers.fetch_sub(1, Ordering::SeqCst);
                        break;
                    }
                    let page_idx = (fault_addr - base) / ps;
                    let word_idx = (page_idx / 64) as usize;
                    let bit = 1u64 << (page_idx % 64);
                    let words = slot.dirty_words.load(Ordering::Acquire);
                    if !words.is_null() && word_idx < slot.word_count.load(Ordering::Relaxed) {
                        unsafe {
                            (*words.add(word_idx)).fetch_or(bit, Ordering::Release);
                        }
                    }
                    SIGNAL_FAULT_COUNT.fetch_add(1, Ordering::Relaxed);
                    slot.readers.fetch_sub(1, Ordering::SeqCst);
                    unsafe { *libc::__errno_location() = saved_errno };
                    return;
                }
                slot.readers.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }

    // Read previous sigaction lock-free (async-signal-safe).
    let prev_ptr = PREV_SIGACTION.load(Ordering::Acquire);
    unsafe { *libc::__errno_location() = saved_errno };
    if !prev_ptr.is_null() {
        let prev = unsafe { *prev_ptr };
        let handler = prev.sa_sigaction;
        if (prev.sa_flags & libc::SA_SIGINFO) != 0 && handler != 0 {
            let f: extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut c_void) =
                unsafe { core::mem::transmute(handler) };
            f(sig, info, ucontext);
            return;
        }
        if handler == libc::SIG_IGN {
            return;
        }
        if handler != libc::SIG_DFL && handler != 0 {
            let f: extern "C" fn(libc::c_int) = unsafe { core::mem::transmute(handler) };
            f(sig);
            return;
        }
    }
    unsafe {
        libc::signal(libc::SIGSEGV, libc::SIG_DFL);
        libc::raise(libc::SIGSEGV);
    }
}

fn ensure_sigsegv_handler_installed() {
    let mut guard = lock_or_recover(&SIG_LOCK);
    if *guard {
        return;
    }
    // Query and publish the previous sigaction before installing our handler.
    let mut prev: libc::sigaction = unsafe { core::mem::zeroed() };
    if unsafe { libc::sigaction(libc::SIGSEGV, core::ptr::null(), &mut prev) } == 0 {
        let leaked = Box::into_raw(Box::new(prev));
        PREV_SIGACTION.store(leaked, Ordering::Release);
    }
    let mut sa: libc::sigaction = unsafe { core::mem::zeroed() };
    sa.sa_sigaction = uma_sigsegv_handler as *const () as usize;
    sa.sa_flags = libc::SA_SIGINFO;
    unsafe {
        libc::sigemptyset(&mut sa.sa_mask);
    }
    if unsafe { libc::sigaction(libc::SIGSEGV, &sa, core::ptr::null_mut()) } == 0 {
        *guard = true;
    }
}

fn allocate_signal_slot(base_va: u64, size: u64, host_page_size: u32) -> i32 {
    let ps = u64::from(host_page_size.max(1));
    let pages = size.div_ceil(ps) as usize;
    let word_count = pages.div_ceil(64).max(1);
    let mut vec = Vec::with_capacity(word_count);
    for _ in 0..word_count {
        vec.push(AtomicU64::new(0));
    }
    let boxed: Box<[AtomicU64]> = vec.into_boxed_slice();
    let raw_ptr = Box::into_raw(boxed).cast::<AtomicU64>();

    let _guard = lock_or_recover(&SIG_LOCK);
    for (idx, slot) in SIGNAL_SLOTS.iter().enumerate() {
        if !slot.active.load(Ordering::Relaxed) {
            slot.base_va.store(base_va, Ordering::Relaxed);
            slot.size.store(size, Ordering::Relaxed);
            slot.host_page_size.store(host_page_size, Ordering::Relaxed);
            slot.word_count.store(word_count, Ordering::Relaxed);
            slot.dirty_words.store(raw_ptr, Ordering::Release);
            slot.active.store(true, Ordering::SeqCst);
            return idx as i32;
        }
    }
    unsafe {
        let slice_ptr = core::ptr::slice_from_raw_parts_mut(raw_ptr, word_count);
        drop(Box::from_raw(slice_ptr));
    }
    -1
}

fn release_signal_slot(slot_idx: i32) {
    if slot_idx < 0 || (slot_idx as usize) >= MAX_SIGNAL_REGIONS {
        return;
    }
    let (raw_ptr, word_count) = {
        let _guard = lock_or_recover(&SIG_LOCK);
        let slot = &SIGNAL_SLOTS[slot_idx as usize];
        slot.active.store(false, Ordering::SeqCst);
        while slot.readers.load(Ordering::SeqCst) != 0 {
            core::hint::spin_loop();
        }
        let ptr = slot
            .dirty_words
            .swap(core::ptr::null_mut(), Ordering::AcqRel);
        let wc = slot.word_count.swap(0, Ordering::Relaxed);
        slot.base_va.store(0, Ordering::Relaxed);
        slot.size.store(0, Ordering::Relaxed);
        (ptr, wc)
    };
    if !raw_ptr.is_null() && word_count > 0 {
        unsafe {
            let slice_ptr = core::ptr::slice_from_raw_parts_mut(raw_ptr, word_count);
            drop(Box::from_raw(slice_ptr));
        }
    }
}

fn host_page_size() -> u32 {
    let ps = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if ps > 0 {
        ps as u32
    } else {
        4096
    }
}

struct TrackedRegion {
    base_va: u64,
    size: u64,
    host_page_size: u32,
    tier: UmaTier,
    gpu_buffer: vk::Buffer,
    gpu_memory: vk::DeviceMemory,
    gpu_device_addr: vk::DeviceAddress,
    staging_buffer: vk::Buffer,
    staging_memory: vk::DeviceMemory,
    staging_mapped: *mut u8,
    signal_slot: i32,
    write_protected: bool,
    uffd_registered: bool,
}

// `staging_mapped` is protected by `UmaMemoryManager::regions` mutex.
unsafe impl Send for TrackedRegion {}

pub struct UmaMemoryManager {
    device: Option<ash::Device>,
    queue: vk::Queue,
    queue_mutex: Arc<Mutex<()>>,
    internal_cmd_pool: vk::CommandPool,
    mem_props: vk::PhysicalDeviceMemoryProperties,
    ext_host_mem: Option<external_memory_host::Device>,
    has_external_host_mem: bool,
    has_bda: bool,
    min_host_ptr_alignment: u64,
    active_tier: UmaTier,
    tracker_mode: UmaTrackerMode,
    force_tier2: bool,
    uffd_fd: i32,
    uffd_stop: Arc<AtomicBool>,
    uffd_thread: Option<JoinHandle<()>>,
    regions: Mutex<HashMap<u64, TrackedRegion>>,
    upload_bytes: AtomicU64,
    readback_bytes: AtomicU64,
    flush_batches: AtomicU64,
}

impl Default for UmaMemoryManager {
    fn default() -> Self {
        Self::new()
    }
}

impl UmaMemoryManager {
    pub fn new() -> Self {
        Self {
            device: None,
            queue: vk::Queue::null(),
            queue_mutex: Arc::new(Mutex::new(())),
            internal_cmd_pool: vk::CommandPool::null(),
            mem_props: vk::PhysicalDeviceMemoryProperties::default(),
            ext_host_mem: None,
            has_external_host_mem: false,
            has_bda: false,
            min_host_ptr_alignment: 4096,
            active_tier: UmaTier::Tier2ShadowDirty,
            tracker_mode: UmaTrackerMode::MprotectSigsegv,
            force_tier2: false,
            uffd_fd: -1,
            uffd_stop: Arc::new(AtomicBool::new(false)),
            uffd_thread: None,
            regions: Mutex::new(HashMap::new()),
            upload_bytes: AtomicU64::new(0),
            readback_bytes: AtomicU64::new(0),
            flush_batches: AtomicU64::new(0),
        }
    }

    pub fn signal_fault_count() -> u64 {
        SIGNAL_FAULT_COUNT.load(Ordering::Relaxed)
    }

    pub fn reset_signal_fault_count() {
        SIGNAL_FAULT_COUNT.store(0, Ordering::Relaxed);
    }

    pub fn active_tier(&self) -> UmaTier {
        self.active_tier
    }

    pub fn active_tracker(&self) -> UmaTrackerMode {
        self.tracker_mode
    }

    fn try_enable_userfaultfd(&mut self) -> bool {
        let fd = unsafe {
            libc::syscall(
                libc::SYS_userfaultfd,
                libc::O_CLOEXEC | libc::O_NONBLOCK | UFFD_USER_MODE_ONLY,
            )
        };
        if fd < 0 {
            return false;
        }
        let uffd_fd = fd as i32;
        let mut api = UffdioApi {
            api: UFFD_API,
            features: UFFD_FEATURE_PAGEFAULT_FLAG_WP,
            ioctls: 0,
        };
        if unsafe { libc::ioctl(uffd_fd, UFFDIO_API, &mut api) } != 0 {
            unsafe {
                libc::close(uffd_fd);
            }
            return false;
        }
        self.uffd_fd = uffd_fd;
        self.uffd_stop.store(false, Ordering::Relaxed);
        let stop = Arc::clone(&self.uffd_stop);
        let handle = std::thread::spawn(move || {
            let ps = host_page_size() as u64;
            while !stop.load(Ordering::Acquire) {
                let mut pfd = libc::pollfd {
                    fd: uffd_fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                let pr = unsafe { libc::poll(&mut pfd, 1, 20) };
                if pr <= 0 || (pfd.revents & libc::POLLIN) == 0 {
                    continue;
                }
                let mut msg = UffdMsg {
                    event: 0,
                    reserved1: 0,
                    reserved2: 0,
                    reserved3: 0,
                    pad0: 0,
                    pagefault_address: 0,
                    pad1: 0,
                };
                let n = unsafe {
                    libc::read(
                        uffd_fd,
                        (&mut msg as *mut UffdMsg).cast::<c_void>(),
                        core::mem::size_of::<UffdMsg>(),
                    )
                };
                if n != core::mem::size_of::<UffdMsg>() as isize
                    || msg.event != UFFD_EVENT_PAGEFAULT
                {
                    continue;
                }
                let aligned = msg.pagefault_address & !(ps - 1);
                UmaRegionRegistry::instance().mark_cpu_dirty_range(aligned, ps);
                let wp = UffdioWriteProtect {
                    range: UffdioRange {
                        start: aligned,
                        len: ps,
                    },
                    mode: 0,
                };
                unsafe {
                    libc::ioctl(uffd_fd, UFFDIO_WRITEPROTECT, &wp);
                }
                SIGNAL_FAULT_COUNT.fetch_add(1, Ordering::Relaxed);
            }
        });
        self.uffd_thread = Some(handle);
        true
    }

    fn stop_userfaultfd(&mut self) {
        if self.uffd_fd < 0 {
            return;
        }
        self.uffd_stop.store(true, Ordering::Release);
        if let Some(handle) = self.uffd_thread.take() {
            let _ = handle.join();
        }
        unsafe {
            libc::close(self.uffd_fd);
        }
        self.uffd_fd = -1;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn initialize(
        &mut self,
        instance: &ash::Instance,
        phys_dev: vk::PhysicalDevice,
        device: ash::Device,
        queue: vk::Queue,
        queue_family: u32,
        queue_mutex: Arc<Mutex<()>>,
        has_external_host_mem: bool,
        has_buffer_device_address: bool,
        min_host_ptr_alignment: u64,
    ) -> bool {
        self.shutdown();
        self.queue_mutex = queue_mutex;
        self.mem_props = unsafe { instance.get_physical_device_memory_properties(phys_dev) };
        self.has_external_host_mem = has_external_host_mem;
        self.has_bda = has_buffer_device_address;
        self.min_host_ptr_alignment = if min_host_ptr_alignment > 0 {
            min_host_ptr_alignment
        } else {
            4096
        };
        if has_external_host_mem {
            self.ext_host_mem = Some(external_memory_host::Device::new(instance, &device));
        }

        let mode_env = std::env::var("KRAIT_UMA_MODE").unwrap_or_default();
        self.force_tier2 = mode_env == "tier2";
        let force_tier1 = mode_env == "tier1";
        self.active_tier = if !self.force_tier2
            && (force_tier1 || (self.has_external_host_mem && self.ext_host_mem.is_some()))
        {
            UmaTier::Tier1ZeroCopy
        } else {
            UmaTier::Tier2ShadowDirty
        };

        ensure_sigsegv_handler_installed();

        let tracker_env = std::env::var("KRAIT_UMA_TRACKER").unwrap_or_default();
        self.tracker_mode = if tracker_env == "uffd" && self.try_enable_userfaultfd() {
            UmaTrackerMode::UserfaultfdWp
        } else {
            UmaTrackerMode::MprotectSigsegv
        };

        let pool_ci = vk::CommandPoolCreateInfo::default()
            .queue_family_index(queue_family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let pool = match unsafe { device.create_command_pool(&pool_ci, None) } {
            Ok(p) => p,
            Err(_) => {
                self.shutdown();
                return false;
            }
        };
        self.device = Some(device);
        self.queue = queue;
        self.internal_cmd_pool = pool;

        let tier_str = if self.active_tier == UmaTier::Tier1ZeroCopy {
            "tier1"
        } else {
            "tier2"
        };
        let tracker_str = if self.tracker_mode == UmaTrackerMode::UserfaultfdWp {
            "uffd"
        } else {
            "mprotect"
        };
        KraitLogger::instance().log(
            LogChannel::Uma,
            LogLevel::Info,
            &format!("UMA manager initialized tier={tier_str} tracker={tracker_str}"),
        );
        true
    }

    pub fn shutdown(&mut self) {
        let dev_opt = self.device.as_ref();
        let uffd_fd = self.uffd_fd;
        {
            let mut regions = lock_or_recover(&self.regions);
            for (_, mut reg) in regions.drain() {
                Self::destroy_region_inner(dev_opt, uffd_fd, &mut reg);
            }
        }
        self.stop_userfaultfd();
        if let Some(dev) = self.device.take() {
            if self.internal_cmd_pool != vk::CommandPool::null() {
                unsafe {
                    dev.destroy_command_pool(self.internal_cmd_pool, None);
                }
            }
        }
        self.internal_cmd_pool = vk::CommandPool::null();
        self.queue = vk::Queue::null();
        self.ext_host_mem = None;
    }

    fn find_memory_type(&self, type_filter: u32, props: vk::MemoryPropertyFlags) -> Option<u32> {
        (0..self.mem_props.memory_type_count).find(|&i| {
            (type_filter & (1u32 << i)) != 0
                && (self.mem_props.memory_types[i as usize].property_flags & props) == props
        })
    }

    fn create_buffer(
        &self,
        size: u64,
        usage: vk::BufferUsageFlags,
        props: vk::MemoryPropertyFlags,
    ) -> Option<(vk::Buffer, vk::DeviceMemory)> {
        let dev = self.device.as_ref()?;
        let bci = vk::BufferCreateInfo::default()
            .size(size)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let buf = unsafe { dev.create_buffer(&bci, None) }.ok()?;
        let req = unsafe { dev.get_buffer_memory_requirements(buf) };
        let Some(mem_type) = self.find_memory_type(req.memory_type_bits, props) else {
            unsafe {
                dev.destroy_buffer(buf, None);
            }
            return None;
        };

        let mut flags_info =
            vk::MemoryAllocateFlagsInfo::default().flags(vk::MemoryAllocateFlags::DEVICE_ADDRESS);
        let mut mai = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mem_type);
        if self.has_bda && usage.contains(vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS) {
            mai = mai.push_next(&mut flags_info);
        }
        let Ok(mem) = (unsafe { dev.allocate_memory(&mai, None) }) else {
            unsafe {
                dev.destroy_buffer(buf, None);
            }
            return None;
        };
        if unsafe { dev.bind_buffer_memory(buf, mem, 0) }.is_err() {
            unsafe {
                dev.free_memory(mem, None);
                dev.destroy_buffer(buf, None);
            }
            return None;
        }
        Some((buf, mem))
    }

    fn try_map_tier1_host_pointer(&self, base_va: u64, size: u64) -> Option<TrackedRegion> {
        let dev = self.device.as_ref()?;
        let ext = self.ext_host_mem.as_ref()?;
        if !self.has_external_host_mem
            || !base_va.is_multiple_of(self.min_host_ptr_alignment)
            || !size.is_multiple_of(self.min_host_ptr_alignment)
        {
            return None;
        }

        let host_ptr = base_va as *mut c_void;
        let mut host_props = vk::MemoryHostPointerPropertiesEXT::default();
        let res = unsafe {
            (ext.fp().get_memory_host_pointer_properties_ext)(
                dev.handle(),
                vk::ExternalMemoryHandleTypeFlags::HOST_ALLOCATION_EXT,
                host_ptr,
                &mut host_props,
            )
        };
        if res != vk::Result::SUCCESS {
            return None;
        }

        let mut ext_buf = vk::ExternalMemoryBufferCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::HOST_ALLOCATION_EXT);
        let mut usage = vk::BufferUsageFlags::TRANSFER_SRC
            | vk::BufferUsageFlags::TRANSFER_DST
            | vk::BufferUsageFlags::STORAGE_BUFFER
            | vk::BufferUsageFlags::UNIFORM_BUFFER
            | vk::BufferUsageFlags::VERTEX_BUFFER
            | vk::BufferUsageFlags::INDEX_BUFFER;
        if self.has_bda {
            usage |= vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS;
        }
        let bci = vk::BufferCreateInfo::default()
            .push_next(&mut ext_buf)
            .size(size)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let buf = unsafe { dev.create_buffer(&bci, None) }.ok()?;
        let req = unsafe { dev.get_buffer_memory_requirements(buf) };
        if req.size > size {
            unsafe {
                dev.destroy_buffer(buf, None);
            }
            return None;
        }
        let type_mask = req.memory_type_bits & host_props.memory_type_bits;
        let Some(mem_type) = self.find_memory_type(
            type_mask,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        ) else {
            unsafe {
                dev.destroy_buffer(buf, None);
            }
            return None;
        };

        let mut import_info = vk::ImportMemoryHostPointerInfoEXT::default()
            .handle_type(vk::ExternalMemoryHandleTypeFlags::HOST_ALLOCATION_EXT)
            .host_pointer(host_ptr);
        let mut flags_info =
            vk::MemoryAllocateFlagsInfo::default().flags(vk::MemoryAllocateFlags::DEVICE_ADDRESS);
        let mut mai = vk::MemoryAllocateInfo::default()
            .push_next(&mut import_info)
            .allocation_size(size)
            .memory_type_index(mem_type);
        if self.has_bda {
            mai = mai.push_next(&mut flags_info);
        }
        let Ok(mem) = (unsafe { dev.allocate_memory(&mai, None) }) else {
            unsafe {
                dev.destroy_buffer(buf, None);
            }
            return None;
        };
        if unsafe { dev.bind_buffer_memory(buf, mem, 0) }.is_err() {
            unsafe {
                dev.free_memory(mem, None);
                dev.destroy_buffer(buf, None);
            }
            return None;
        }
        let device_addr = if self.has_bda {
            let bda = vk::BufferDeviceAddressInfo::default().buffer(buf);
            unsafe { dev.get_buffer_device_address(&bda) }
        } else {
            0
        };
        Some(TrackedRegion {
            base_va,
            size,
            host_page_size: host_page_size(),
            tier: UmaTier::Tier1ZeroCopy,
            gpu_buffer: buf,
            gpu_memory: mem,
            gpu_device_addr: device_addr,
            staging_buffer: vk::Buffer::null(),
            staging_memory: vk::DeviceMemory::null(),
            staging_mapped: core::ptr::null_mut(),
            signal_slot: -1,
            write_protected: false,
            uffd_registered: false,
        })
    }

    fn map_tier2_shadow(&self, base_va: u64, size: u64) -> Option<TrackedRegion> {
        let dev = self.device.as_ref()?;
        let mut gpu_usage = vk::BufferUsageFlags::TRANSFER_SRC
            | vk::BufferUsageFlags::TRANSFER_DST
            | vk::BufferUsageFlags::STORAGE_BUFFER
            | vk::BufferUsageFlags::UNIFORM_BUFFER
            | vk::BufferUsageFlags::VERTEX_BUFFER
            | vk::BufferUsageFlags::INDEX_BUFFER;
        if self.has_bda {
            gpu_usage |= vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS;
        }
        let (gpu_buf, gpu_mem) = self
            .create_buffer(size, gpu_usage, vk::MemoryPropertyFlags::DEVICE_LOCAL)
            .or_else(|| {
                self.create_buffer(
                    size,
                    gpu_usage,
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                )
            })?;

        let Some((staging_buf, staging_mem)) = self.create_buffer(
            size,
            vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::TRANSFER_DST,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        ) else {
            unsafe {
                dev.free_memory(gpu_mem, None);
                dev.destroy_buffer(gpu_buf, None);
            }
            return None;
        };

        let Ok(mapped) =
            (unsafe { dev.map_memory(staging_mem, 0, size, vk::MemoryMapFlags::empty()) })
        else {
            unsafe {
                dev.destroy_buffer(staging_buf, None);
                dev.free_memory(staging_mem, None);
                dev.destroy_buffer(gpu_buf, None);
                dev.free_memory(gpu_mem, None);
            }
            return None;
        };

        let device_addr = if self.has_bda {
            let bda = vk::BufferDeviceAddressInfo::default().buffer(gpu_buf);
            unsafe { dev.get_buffer_device_address(&bda) }
        } else {
            0
        };

        let ps = host_page_size();
        let signal_slot = allocate_signal_slot(base_va, size, ps);
        if signal_slot >= 0 {
            let slot = &SIGNAL_SLOTS[signal_slot as usize];
            let pages = size.div_ceil(u64::from(ps)) as usize;
            let wc = slot.word_count.load(Ordering::Relaxed);
            let words = slot.dirty_words.load(Ordering::Acquire);
            for i in 0..wc {
                let mask = if i + 1 == wc && !pages.is_multiple_of(64) {
                    (1u64 << (pages % 64)) - 1
                } else {
                    !0u64
                };
                unsafe {
                    (*words.add(i)).store(mask, Ordering::Release);
                }
            }
        }

        let mut uffd_registered = false;
        if self.tracker_mode == UmaTrackerMode::UserfaultfdWp && self.uffd_fd >= 0 {
            let mut ureg = UffdioRegister {
                range: UffdioRange {
                    start: base_va,
                    len: size,
                },
                mode: UFFDIO_REGISTER_MODE_WP,
                ioctls: 0,
            };
            if unsafe { libc::ioctl(self.uffd_fd, UFFDIO_REGISTER, &mut ureg) } == 0 {
                uffd_registered = true;
            }
        }

        Some(TrackedRegion {
            base_va,
            size,
            host_page_size: ps,
            tier: UmaTier::Tier2ShadowDirty,
            gpu_buffer: gpu_buf,
            gpu_memory: gpu_mem,
            gpu_device_addr: device_addr,
            staging_buffer: staging_buf,
            staging_memory: staging_mem,
            staging_mapped: mapped.cast::<u8>(),
            signal_slot,
            write_protected: false,
            uffd_registered,
        })
    }

    fn arm_write_protect(uffd_fd: i32, reg: &mut TrackedRegion) {
        if reg.tier != UmaTier::Tier2ShadowDirty {
            return;
        }
        if reg.uffd_registered && uffd_fd >= 0 {
            let wp = UffdioWriteProtect {
                range: UffdioRange {
                    start: reg.base_va,
                    len: reg.size,
                },
                mode: UFFDIO_WRITEPROTECT_MODE_WP,
            };
            unsafe {
                libc::ioctl(uffd_fd, UFFDIO_WRITEPROTECT, &wp);
            }
            reg.write_protected = true;
            return;
        }
        if reg.signal_slot < 0 {
            return;
        }
        if unsafe {
            libc::mprotect(
                reg.base_va as *mut c_void,
                reg.size as usize,
                libc::PROT_READ,
            )
        } == 0
        {
            reg.write_protected = true;
        }
    }

    fn disarm_write_protect(uffd_fd: i32, reg: &mut TrackedRegion) {
        if reg.tier != UmaTier::Tier2ShadowDirty {
            return;
        }
        Self::disarm_write_protect_range(uffd_fd, reg, reg.base_va, reg.size);
        reg.write_protected = false;
    }

    fn page_aligned_subrange(reg: &TrackedRegion, va: u64, size: u64) -> Option<(u64, u64)> {
        if size == 0 || reg.size == 0 {
            return None;
        }
        let ps = u64::from(reg.host_page_size.max(1));
        let reg_end = reg.base_va.checked_add(reg.size)?;
        let req_end = va.checked_add(size)?;
        let start = va.max(reg.base_va) & !(ps - 1);
        let end = req_end
            .min(reg_end)
            .div_ceil(ps)
            .checked_mul(ps)?
            .min(reg_end);
        if end <= start {
            None
        } else {
            Some((start, end - start))
        }
    }

    fn arm_write_protect_range(uffd_fd: i32, reg: &TrackedRegion, va: u64, size: u64) {
        if reg.tier != UmaTier::Tier2ShadowDirty {
            return;
        }
        let Some((start, len)) = Self::page_aligned_subrange(reg, va, size) else {
            return;
        };
        if reg.uffd_registered && uffd_fd >= 0 {
            let wp = UffdioWriteProtect {
                range: UffdioRange { start, len },
                mode: UFFDIO_WRITEPROTECT_MODE_WP,
            };
            unsafe {
                libc::ioctl(uffd_fd, UFFDIO_WRITEPROTECT, &wp);
            }
            return;
        }
        if reg.signal_slot < 0 {
            return;
        }
        unsafe {
            libc::mprotect(start as *mut c_void, len as usize, libc::PROT_READ);
        }
    }

    fn disarm_write_protect_range(uffd_fd: i32, reg: &TrackedRegion, va: u64, size: u64) {
        if reg.tier != UmaTier::Tier2ShadowDirty {
            return;
        }
        let Some((start, len)) = Self::page_aligned_subrange(reg, va, size) else {
            return;
        };
        if reg.uffd_registered && uffd_fd >= 0 {
            let wp = UffdioWriteProtect {
                range: UffdioRange { start, len },
                mode: 0,
            };
            unsafe {
                libc::ioctl(uffd_fd, UFFDIO_WRITEPROTECT, &wp);
            }
        } else {
            unsafe {
                libc::mprotect(
                    start as *mut c_void,
                    len as usize,
                    libc::PROT_READ | libc::PROT_WRITE,
                );
            }
        }
    }

    fn destroy_region_inner(dev: Option<&ash::Device>, uffd_fd: i32, reg: &mut TrackedRegion) {
        if reg.tier == UmaTier::Tier2ShadowDirty && reg.write_protected {
            Self::disarm_write_protect(uffd_fd, reg);
        }
        if reg.uffd_registered && uffd_fd >= 0 {
            let range = UffdioRange {
                start: reg.base_va,
                len: reg.size,
            };
            unsafe {
                libc::ioctl(uffd_fd, UFFDIO_UNREGISTER, &range);
            }
            reg.uffd_registered = false;
        }
        if reg.signal_slot >= 0 {
            release_signal_slot(reg.signal_slot);
            reg.signal_slot = -1;
        }
        if let Some(d) = dev {
            unsafe {
                if !reg.staging_mapped.is_null() && reg.staging_memory != vk::DeviceMemory::null() {
                    d.unmap_memory(reg.staging_memory);
                }
                if reg.staging_buffer != vk::Buffer::null() {
                    d.destroy_buffer(reg.staging_buffer, None);
                }
                if reg.staging_memory != vk::DeviceMemory::null() {
                    d.free_memory(reg.staging_memory, None);
                }
                if reg.gpu_buffer != vk::Buffer::null() {
                    d.destroy_buffer(reg.gpu_buffer, None);
                }
                if reg.gpu_memory != vk::DeviceMemory::null() {
                    d.free_memory(reg.gpu_memory, None);
                }
            }
        }
        reg.staging_mapped = core::ptr::null_mut();
        reg.staging_buffer = vk::Buffer::null();
        reg.staging_memory = vk::DeviceMemory::null();
        reg.gpu_buffer = vk::Buffer::null();
        reg.gpu_memory = vk::DeviceMemory::null();
        reg.gpu_device_addr = 0;
    }

    pub fn ensure_region_mapped(&self, any_va: u64) -> Option<UmaBufferBinding> {
        let snap = UmaRegionRegistry::instance().lookup(any_va)?;
        let mut regions = lock_or_recover(&self.regions);
        if let std::collections::hash_map::Entry::Vacant(e) = regions.entry(snap.base_va) {
            let reg = if !self.force_tier2 && self.active_tier == UmaTier::Tier1ZeroCopy {
                self.try_map_tier1_host_pointer(snap.base_va, snap.size)
                    .or_else(|| self.map_tier2_shadow(snap.base_va, snap.size))
            } else {
                self.map_tier2_shadow(snap.base_va, snap.size)
            }?;
            UmaRegionRegistry::instance().bind_vulkan_buffer(
                reg.base_va,
                reg.gpu_buffer.as_raw(),
                reg.gpu_device_addr,
            );
            e.insert(reg);
        }
        let r = regions.get(&snap.base_va)?;
        Some(UmaBufferBinding {
            base_va: r.base_va,
            size: r.size,
            buffer: r.gpu_buffer,
            memory: r.gpu_memory,
            device_addr: r.gpu_device_addr,
            tier: r.tier,
        })
    }

    pub fn flush_dirty_uploads(&self, cmd: vk::CommandBuffer) -> bool {
        let Some(dev) = self.device.as_ref() else {
            return false;
        };
        let mut regions = lock_or_recover(&self.regions);
        let mut any_uploaded = false;
        let mut copies = Vec::<vk::BufferCopy>::new();
        let mut registry_ranges = Vec::<PageRange>::new();
        let mut dirty_intervals = Vec::<(u64, u64)>::new();

        for reg in regions.values_mut() {
            if reg.tier != UmaTier::Tier2ShadowDirty || reg.staging_mapped.is_null() {
                continue;
            }
            copies.clear();
            registry_ranges.clear();
            dirty_intervals.clear();

            // Arm write-protection once for newly tracked regions; for already-protected regions,
            // only re-arm pages that actually faulted/dirtied to avoid whole-region TLB shootdowns.
            if !reg.write_protected {
                Self::arm_write_protect(self.uffd_fd, reg);
            }

            UmaRegionRegistry::instance().drain_dirty_ranges(reg.base_va, &mut registry_ranges);
            for pr in &registry_ranges {
                if pr.size == 0 {
                    continue;
                }
                let start = pr.offset.min(reg.size);
                let end = pr.offset.saturating_add(pr.size).min(reg.size);
                if start < end {
                    dirty_intervals.push((start, end));
                }
            }

            if reg.signal_slot >= 0 {
                let slot = &SIGNAL_SLOTS[reg.signal_slot as usize];
                let wc = slot.word_count.load(Ordering::Relaxed);
                let words = slot.dirty_words.load(Ordering::Acquire);
                let ps = u64::from(reg.host_page_size);
                let total_pages = reg.size.div_ceil(ps) as usize;
                for wi in 0..wc {
                    if words.is_null() {
                        break;
                    }
                    let mut bits = unsafe { (*words.add(wi)).swap(0, Ordering::AcqRel) };
                    if bits == 0 {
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
                        let p_end = p_start.saturating_add(ps).min(reg.size);
                        if p_start < p_end {
                            dirty_intervals.push((p_start, p_end));
                        }
                    }
                }
            } else if !reg.uffd_registered && reg.size > 0 {
                dirty_intervals.push((0, reg.size));
            }

            if !dirty_intervals.is_empty() {
                dirty_intervals.sort_unstable_by_key(|&(start, _)| start);
                let (mut cur_start, mut cur_end) = dirty_intervals[0];
                for &(next_start, next_end) in &dirty_intervals[1..] {
                    if next_start <= cur_end {
                        cur_end = cur_end.max(next_end);
                    } else {
                        let len = cur_end - cur_start;
                        Self::arm_write_protect_range(
                            self.uffd_fd,
                            reg,
                            reg.base_va + cur_start,
                            len,
                        );
                        unsafe {
                            core::ptr::copy_nonoverlapping(
                                (reg.base_va + cur_start) as *const u8,
                                reg.staging_mapped.add(cur_start as usize),
                                len as usize,
                            );
                        }
                        copies.push(
                            vk::BufferCopy::default()
                                .src_offset(cur_start)
                                .dst_offset(cur_start)
                                .size(len),
                        );
                        self.upload_bytes.fetch_add(len, Ordering::Relaxed);
                        cur_start = next_start;
                        cur_end = next_end;
                    }
                }
                let len = cur_end - cur_start;
                Self::arm_write_protect_range(self.uffd_fd, reg, reg.base_va + cur_start, len);
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        (reg.base_va + cur_start) as *const u8,
                        reg.staging_mapped.add(cur_start as usize),
                        len as usize,
                    );
                }
                copies.push(
                    vk::BufferCopy::default()
                        .src_offset(cur_start)
                        .dst_offset(cur_start)
                        .size(len),
                );
                self.upload_bytes.fetch_add(len, Ordering::Relaxed);
            }

            if !copies.is_empty() {
                unsafe {
                    dev.cmd_copy_buffer(cmd, reg.staging_buffer, reg.gpu_buffer, &copies);
                    let barrier = [vk::MemoryBarrier::default()
                        .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                        .dst_access_mask(
                            vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE,
                        )];
                    dev.cmd_pipeline_barrier(
                        cmd,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::PipelineStageFlags::ALL_COMMANDS,
                        vk::DependencyFlags::empty(),
                        &barrier,
                        &[],
                        &[],
                    );
                }
                any_uploaded = true;
                self.flush_batches.fetch_add(1, Ordering::Relaxed);
            }
        }
        any_uploaded
    }

    pub fn readback_gpu_to_host(&self, va: u64, size: u64) -> bool {
        let Some(req_end) = va.checked_add(size) else {
            return false;
        };
        if size == 0 {
            return false;
        }
        let Some(dev) = self.device.as_ref() else {
            return false;
        };
        let mut regions = lock_or_recover(&self.regions);
        let Some(target) = regions.values_mut().find(|reg| {
            va >= reg.base_va
                && reg
                    .base_va
                    .checked_add(reg.size)
                    .is_some_and(|reg_end| req_end <= reg_end)
        }) else {
            return false;
        };
        if target.tier == UmaTier::Tier1ZeroCopy {
            self.readback_bytes.fetch_add(size, Ordering::Relaxed);
            return true;
        }

        let cbai = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.internal_cmd_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let Ok(mut cmds) = (unsafe { dev.allocate_command_buffers(&cbai) }) else {
            return false;
        };
        let cmd = cmds.pop().unwrap();
        let bi = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        let offset = va - target.base_va;
        unsafe {
            let _ = dev.begin_command_buffer(cmd, &bi);
            let pre = [vk::MemoryBarrier::default()
                .src_access_mask(
                    vk::AccessFlags::MEMORY_WRITE
                        | vk::AccessFlags::TRANSFER_WRITE
                        | vk::AccessFlags::SHADER_WRITE,
                )
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)];
            dev.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &pre,
                &[],
                &[],
            );
            let copy = [vk::BufferCopy::default()
                .src_offset(offset)
                .dst_offset(offset)
                .size(size)];
            dev.cmd_copy_buffer(cmd, target.gpu_buffer, target.staging_buffer, &copy);
            let post = [vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::HOST_READ)];
            dev.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &post,
                &[],
                &[],
            );
            let _ = dev.end_command_buffer(cmd);
        }

        let fci = vk::FenceCreateInfo::default();
        let Ok(fence) = (unsafe { dev.create_fence(&fci, None) }) else {
            unsafe {
                dev.free_command_buffers(self.internal_cmd_pool, &[cmd]);
            }
            return false;
        };
        let submit_cmds = [cmd];
        let si = [vk::SubmitInfo::default().command_buffers(&submit_cmds)];
        let sr = {
            let _q_guard = lock_or_recover(&self.queue_mutex);
            unsafe { dev.queue_submit(self.queue, &si, fence) }
        };
        if sr.is_ok() {
            let _ = unsafe { dev.wait_for_fences(&[fence], true, u64::MAX) };
        }
        unsafe {
            dev.destroy_fence(fence, None);
            dev.free_command_buffers(self.internal_cmd_pool, &[cmd]);
        }
        if sr.is_err() {
            return false;
        }

        let was_protected = target.write_protected;
        if was_protected {
            Self::disarm_write_protect_range(self.uffd_fd, target, va, size);
        }
        unsafe {
            core::ptr::copy_nonoverlapping(
                target.staging_mapped.add(offset as usize),
                va as *mut u8,
                size as usize,
            );
        }
        if was_protected {
            Self::arm_write_protect_range(self.uffd_fd, target, va, size);
        }
        self.readback_bytes.fetch_add(size, Ordering::Relaxed);
        true
    }

    pub fn unmap_region(&self, base_va: u64) {
        let mut regions = lock_or_recover(&self.regions);
        if let Some(mut reg) = regions.remove(&base_va) {
            Self::destroy_region_inner(self.device.as_ref(), self.uffd_fd, &mut reg);
        }
    }

    pub fn get_stats(&self) -> UmaManagerStats {
        let regions = lock_or_recover(&self.regions);
        UmaManagerStats {
            upload_bytes: self.upload_bytes.load(Ordering::Relaxed),
            readback_bytes: self.readback_bytes.load(Ordering::Relaxed),
            fault_count: Self::signal_fault_count(),
            flush_batches: self.flush_batches.load(Ordering::Relaxed),
            active_regions: regions.len() as u64,
            tier: self.active_tier as u32,
            tracker: self.tracker_mode as u32,
        }
    }
}

impl Drop for UmaMemoryManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}
