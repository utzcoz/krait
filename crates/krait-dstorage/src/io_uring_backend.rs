// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use krait_xmem::UmaRegionRegistry;

const FIXED_BUFFER_COUNT: usize = 4;
const FIXED_BUFFER_SIZE: usize = 256 * 1024;

const IORING_FEAT_SINGLE_MMAP: u32 = 1 << 0;
const IORING_OFF_SQ_RING: libc::off_t = 0;
const IORING_OFF_CQ_RING: libc::off_t = 0x0800_0000;
const IORING_OFF_SQES: libc::off_t = 0x1000_0000;

const IORING_REGISTER_BUFFERS: libc::c_uint = 0;
const IORING_UNREGISTER_BUFFERS: libc::c_uint = 1;

const IORING_OP_READ_FIXED: u8 = 4;
const IORING_OP_READ: u8 = 22;

const IORING_ENTER_GETEVENTS: libc::c_uint = 1;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct IoSqringOffsets {
    head: u32,
    tail: u32,
    ring_mask: u32,
    ring_entries: u32,
    flags: u32,
    dropped: u32,
    array: u32,
    resv1: u32,
    user_addr: u64,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct IoCqringOffsets {
    head: u32,
    tail: u32,
    ring_mask: u32,
    ring_entries: u32,
    overflow: u32,
    cqes: u32,
    flags: u32,
    resv1: u32,
    user_addr: u64,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct IoUringParams {
    sq_entries: u32,
    cq_entries: u32,
    flags: u32,
    sq_thread_cpu: u32,
    sq_thread_idle: u32,
    features: u32,
    wq_fd: u32,
    resv: [u32; 3],
    sq_off: IoSqringOffsets,
    cq_off: IoCqringOffsets,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct IoUringSqe {
    opcode: u8,
    flags: u8,
    ioprio: u16,
    fd: i32,
    off: u64,
    addr: u64,
    len: u32,
    rw_flags: u32,
    user_data: u64,
    buf_index: u16,
    personality: u16,
    splice_fd_in: i32,
    addr3: u64,
    __pad2: [u64; 1],
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct IoUringCqe {
    user_data: u64,
    res: i32,
    flags: u32,
}

const _: () = assert!(core::mem::size_of::<IoSqringOffsets>() == 40);
const _: () = assert!(core::mem::size_of::<IoCqringOffsets>() == 40);
const _: () = assert!(core::mem::size_of::<IoUringParams>() == 120);
const _: () = assert!(core::mem::size_of::<IoUringSqe>() == 64);
const _: () = assert!(core::mem::size_of::<IoUringCqe>() == 16);

static LAST_USED_IO_URING: AtomicBool = AtomicBool::new(false);
static LAST_USED_FIXED_BUFFERS: AtomicBool = AtomicBool::new(false);

pub fn dstorage_last_read_used_io_uring() -> bool {
    LAST_USED_IO_URING.load(Ordering::Relaxed)
}

pub fn dstorage_last_read_used_fixed_buffers() -> bool {
    LAST_USED_FIXED_BUFFERS.load(Ordering::Relaxed)
}

#[inline]
unsafe fn load_acquire_u32(ptr: *const u8) -> u32 {
    (*(ptr.cast::<AtomicU32>())).load(Ordering::Acquire)
}

#[inline]
unsafe fn store_release_u32(ptr: *mut u8, val: u32) {
    (*(ptr.cast::<AtomicU32>())).store(val, Ordering::Release);
}

#[inline]
fn is_aligned_4k(v: u64) -> bool {
    (v & 4095) == 0
}

struct RingInner {
    next_user_data: u64,
    ring_fd: i32,
    sq_ring: *mut u8,
    sq_ring_sz: usize,
    cq_ring: *mut u8,
    cq_ring_sz: usize,
    sqes: *mut IoUringSqe,
    sqes_sz: usize,
    sq_entries: u32,
    off_sq_head: usize,
    off_sq_tail: usize,
    off_sq_mask: usize,
    off_sq_array: usize,
    off_cq_head: usize,
    off_cq_tail: usize,
    off_cq_mask: usize,
    off_cq_cqes: usize,
    fixed_bufs: [*mut u8; FIXED_BUFFER_COUNT],
    fixed_buffers_registered: bool,
    next_buf_idx: usize,
}

unsafe impl Send for RingInner {}

impl RingInner {
    fn empty() -> Self {
        Self {
            next_user_data: 1,
            ring_fd: -1,
            sq_ring: std::ptr::null_mut(),
            sq_ring_sz: 0,
            cq_ring: std::ptr::null_mut(),
            cq_ring_sz: 0,
            sqes: std::ptr::null_mut(),
            sqes_sz: 0,
            sq_entries: 0,
            off_sq_head: 0,
            off_sq_tail: 0,
            off_sq_mask: 0,
            off_sq_array: 0,
            off_cq_head: 0,
            off_cq_tail: 0,
            off_cq_mask: 0,
            off_cq_cqes: 0,
            fixed_bufs: [std::ptr::null_mut(); FIXED_BUFFER_COUNT],
            fixed_buffers_registered: false,
            next_buf_idx: 0,
        }
    }

    fn init_ring(&mut self, entries: u32) -> bool {
        let mut params = IoUringParams::default();
        let fd = unsafe { libc::syscall(libc::SYS_io_uring_setup, entries, &mut params) };
        if fd < 0 {
            self.ring_fd = -1;
            return false;
        }
        self.ring_fd = fd as i32;

        self.sq_ring_sz = (params.sq_off.array as usize)
            + (params.sq_entries as usize) * core::mem::size_of::<u32>();
        self.cq_ring_sz = (params.cq_off.cqes as usize)
            + (params.cq_entries as usize) * core::mem::size_of::<IoUringCqe>();
        if (params.features & IORING_FEAT_SINGLE_MMAP) != 0 {
            let max_sz = self.sq_ring_sz.max(self.cq_ring_sz);
            self.sq_ring_sz = max_sz;
            self.cq_ring_sz = max_sz;
        }

        let sq_ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                self.sq_ring_sz,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED | libc::MAP_POPULATE,
                self.ring_fd,
                IORING_OFF_SQ_RING,
            )
        };
        if sq_ptr == libc::MAP_FAILED {
            self.shutdown();
            return false;
        }
        self.sq_ring = sq_ptr.cast::<u8>();

        if (params.features & IORING_FEAT_SINGLE_MMAP) != 0 {
            self.cq_ring = self.sq_ring;
        } else {
            let cq_ptr = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    self.cq_ring_sz,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED | libc::MAP_POPULATE,
                    self.ring_fd,
                    IORING_OFF_CQ_RING,
                )
            };
            if cq_ptr == libc::MAP_FAILED {
                self.shutdown();
                return false;
            }
            self.cq_ring = cq_ptr.cast::<u8>();
        }

        self.sqes_sz = (params.sq_entries as usize) * core::mem::size_of::<IoUringSqe>();
        let sqes_ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                self.sqes_sz,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED | libc::MAP_POPULATE,
                self.ring_fd,
                IORING_OFF_SQES,
            )
        };
        if sqes_ptr == libc::MAP_FAILED {
            self.shutdown();
            return false;
        }
        self.sqes = sqes_ptr.cast::<IoUringSqe>();

        self.sq_entries = params.sq_entries;
        self.off_sq_head = params.sq_off.head as usize;
        self.off_sq_tail = params.sq_off.tail as usize;
        self.off_sq_mask = params.sq_off.ring_mask as usize;
        self.off_sq_array = params.sq_off.array as usize;
        self.off_cq_head = params.cq_off.head as usize;
        self.off_cq_tail = params.cq_off.tail as usize;
        self.off_cq_mask = params.cq_off.ring_mask as usize;
        self.off_cq_cqes = params.cq_off.cqes as usize;

        let mut iovs = [libc::iovec {
            iov_base: std::ptr::null_mut(),
            iov_len: 0,
        }; FIXED_BUFFER_COUNT];
        let mut alloc_ok = true;
        for (i, slot) in self.fixed_bufs.iter_mut().enumerate() {
            let mut buf: *mut c_void = std::ptr::null_mut();
            let rc = unsafe { libc::posix_memalign(&mut buf, 4096, FIXED_BUFFER_SIZE) };
            if rc != 0 || buf.is_null() {
                alloc_ok = false;
                break;
            }
            *slot = buf.cast::<u8>();
            iovs[i].iov_base = buf;
            iovs[i].iov_len = FIXED_BUFFER_SIZE;
        }

        if alloc_ok
            && unsafe {
                libc::syscall(
                    libc::SYS_io_uring_register,
                    self.ring_fd,
                    IORING_REGISTER_BUFFERS,
                    iovs.as_ptr(),
                    FIXED_BUFFER_COUNT as libc::c_uint,
                )
            } == 0
        {
            self.fixed_buffers_registered = true;
        } else {
            self.fixed_buffers_registered = false;
            for slot in &mut self.fixed_bufs {
                if !slot.is_null() {
                    unsafe {
                        libc::free(slot.cast::<c_void>());
                    }
                    *slot = std::ptr::null_mut();
                }
            }
        }
        true
    }

    fn shutdown(&mut self) {
        if self.ring_fd >= 0 && self.fixed_buffers_registered {
            unsafe {
                libc::syscall(
                    libc::SYS_io_uring_register,
                    self.ring_fd,
                    IORING_UNREGISTER_BUFFERS,
                    std::ptr::null::<c_void>(),
                    0 as libc::c_uint,
                );
            }
            self.fixed_buffers_registered = false;
        }
        for slot in &mut self.fixed_bufs {
            if !slot.is_null() {
                unsafe {
                    libc::free(slot.cast::<c_void>());
                }
                *slot = std::ptr::null_mut();
            }
        }
        if !self.sqes.is_null() {
            unsafe {
                libc::munmap(self.sqes.cast::<c_void>(), self.sqes_sz);
            }
        }
        if !self.cq_ring.is_null() && self.cq_ring != self.sq_ring {
            unsafe {
                libc::munmap(self.cq_ring.cast::<c_void>(), self.cq_ring_sz);
            }
        }
        if !self.sq_ring.is_null() {
            unsafe {
                libc::munmap(self.sq_ring.cast::<c_void>(), self.sq_ring_sz);
            }
        }
        if self.ring_fd >= 0 {
            unsafe {
                libc::close(self.ring_fd);
            }
        }
        self.sqes = std::ptr::null_mut();
        self.cq_ring = std::ptr::null_mut();
        self.sq_ring = std::ptr::null_mut();
        self.sq_entries = 0;
        self.ring_fd = -1;
    }

    unsafe fn try_uring(
        &mut self,
        use_fd: i32,
        offset: u64,
        dst: *mut u8,
        size: usize,
    ) -> (isize, bool) {
        if self.ring_fd < 0 || self.sq_entries == 0 {
            return (-(libc::ENOSYS as isize), false);
        }

        let sq_base = self.sq_ring;
        let cq_base = self.cq_ring;
        let sq_head = load_acquire_u32(sq_base.add(self.off_sq_head));
        let tail = load_acquire_u32(sq_base.add(self.off_sq_tail));
        if tail.wrapping_sub(sq_head) >= self.sq_entries {
            return (-(libc::EBUSY as isize), false);
        }

        let sq_mask = *sq_base.add(self.off_sq_mask).cast::<u32>();
        let index = tail & sq_mask;

        let buf_idx = self.next_buf_idx % FIXED_BUFFER_COUNT;
        let buf_ptr = self.fixed_bufs[buf_idx];
        let use_fixed =
            self.fixed_buffers_registered && size <= FIXED_BUFFER_SIZE && !buf_ptr.is_null();
        if use_fixed {
            self.next_buf_idx = (buf_idx + 1) % FIXED_BUFFER_COUNT;
        }
        let req_id = self.next_user_data;
        self.next_user_data = self.next_user_data.wrapping_add(1);

        let sqe = self.sqes.add(index as usize);
        *sqe = IoUringSqe {
            opcode: if use_fixed {
                IORING_OP_READ_FIXED
            } else {
                IORING_OP_READ
            },
            fd: use_fd,
            off: offset,
            addr: if use_fixed {
                buf_ptr as u64
            } else {
                dst as u64
            },
            len: size as u32,
            user_data: req_id,
            buf_index: if use_fixed { buf_idx as u16 } else { 0 },
            ..Default::default()
        };

        let sq_array = sq_base.add(self.off_sq_array).cast::<u32>();
        *sq_array.add(index as usize) = index;
        let new_tail = tail.wrapping_add(1);
        store_release_u32(sq_base.add(self.off_sq_tail), new_tail);

        let cq_mask = *cq_base.add(self.off_cq_mask).cast::<u32>();
        let cqes = cq_base.add(self.off_cq_cqes).cast::<IoUringCqe>();

        for _ in 0..64 {
            let cur_sq_head = load_acquire_u32(sq_base.add(self.off_sq_head));
            let to_submit = new_tail.wrapping_sub(cur_sq_head);
            let ret = libc::syscall(
                libc::SYS_io_uring_enter,
                self.ring_fd,
                to_submit,
                1u32,
                IORING_ENTER_GETEVENTS,
                std::ptr::null::<c_void>(),
                0usize,
            );
            if ret < 0 {
                let err = *libc::__errno_location();
                if err == libc::EINTR {
                    continue;
                }
                return (-(err as isize), false);
            }

            let mut cq_head = load_acquire_u32(cq_base.add(self.off_cq_head));
            let cq_tail = load_acquire_u32(cq_base.add(self.off_cq_tail));
            while cq_head != cq_tail {
                let cqe = *cqes.add((cq_head & cq_mask) as usize);
                cq_head = cq_head.wrapping_add(1);
                store_release_u32(cq_base.add(self.off_cq_head), cq_head);
                if cqe.user_data != req_id {
                    continue;
                }
                let mut used_fixed = false;
                if use_fixed && cqe.res > 0 {
                    let copy_n = (cqe.res as usize).min(size);
                    std::ptr::copy_nonoverlapping(buf_ptr, dst, copy_n);
                    used_fixed = true;
                }
                return (cqe.res as isize, used_fixed);
            }
        }
        (-(libc::EIO as isize), false)
    }
}

impl Drop for RingInner {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub struct IoUringBackend {
    inner: Mutex<RingInner>,
}

impl Default for IoUringBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl IoUringBackend {
    pub fn new() -> Self {
        let mut inner = RingInner::empty();
        inner.init_ring(16);
        Self {
            inner: Mutex::new(inner),
        }
    }

    pub fn using_io_uring(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).ring_fd >= 0
    }

    pub fn has_fixed_buffers(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fixed_buffers_registered
    }

    pub fn last_read_used_fixed_buffers(&self) -> bool {
        dstorage_last_read_used_fixed_buffers()
    }

    pub unsafe fn read_at(
        &self,
        fd: i32,
        direct_fd: i32,
        offset: u64,
        dst: *mut u8,
        size: usize,
    ) -> Result<bool, String> {
        if size == 0 {
            return Ok(false);
        }
        if dst.is_null()
            || size > u32::MAX as usize
            || size > i64::MAX as usize
            || offset > (i64::MAX as u64) - (size as u64)
        {
            return Err(if dst.is_null() {
                "null destination buffer".to_owned()
            } else {
                "read offset/size exceeds supported limit".to_owned()
            });
        }

        // Ensure Tier 2 dirty-page tracking or userfaultfd regions are writable before kernel I/O.
        UmaRegionRegistry::instance()
            .mark_cpu_range_writable_before_kernel_io(dst as u64, size as u64);

        let use_fixed_eligible = size <= FIXED_BUFFER_SIZE;
        let can_direct = direct_fd >= 0
            && is_aligned_4k(offset)
            && is_aligned_4k(size as u64)
            && (use_fixed_eligible || is_aligned_4k(dst as u64));

        if can_direct {
            let (ur, used_fixed) = {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.try_uring(direct_fd, offset, dst, size)
            };
            if ur == size as isize {
                LAST_USED_IO_URING.store(true, Ordering::Relaxed);
                LAST_USED_FIXED_BUFFERS.store(used_fixed, Ordering::Relaxed);
                return Ok(true);
            }
            if ur == -(libc::ENOSYS as isize) || ur == -(libc::EPERM as isize) {
                let pr = libc::pread(direct_fd, dst.cast::<c_void>(), size, offset as libc::off_t);
                if pr == size as isize {
                    LAST_USED_IO_URING.store(false, Ordering::Relaxed);
                    LAST_USED_FIXED_BUFFERS.store(false, Ordering::Relaxed);
                    return Ok(true);
                }
            }
        }

        let (ur, used_fixed) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.try_uring(fd, offset, dst, size)
        };
        if ur == size as isize {
            LAST_USED_IO_URING.store(true, Ordering::Relaxed);
            LAST_USED_FIXED_BUFFERS.store(used_fixed, Ordering::Relaxed);
            return Ok(false);
        }

        let mut done = 0usize;
        while done < size {
            let n = libc::pread(
                fd,
                dst.add(done).cast::<c_void>(),
                size - done,
                (offset + done as u64) as libc::off_t,
            );
            if n < 0 && *libc::__errno_location() == libc::EINTR {
                continue;
            }
            if n <= 0 {
                return Err("pread failed".to_owned());
            }
            done += n as usize;
        }
        LAST_USED_IO_URING.store(false, Ordering::Relaxed);
        LAST_USED_FIXED_BUFFERS.store(false, Ordering::Relaxed);
        Ok(false)
    }
}
