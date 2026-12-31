// SPDX-License-Identifier: GPL-3.0-only
#include "krait/dstorage_xs.hpp"

#include <algorithm>
#include <atomic>
#include <cerrno>
#include <climits>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <linux/io_uring.h>
#include <mutex>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <unistd.h>

#include "krait/xmem.hpp"

namespace krait {

namespace {

std::atomic<bool> g_last_used_io_uring{false};
std::atomic<bool> g_last_used_fixed_buffers{false};

inline uint32_t LoadAcquireU32(const void* ptr) {
    return __atomic_load_n(static_cast<const uint32_t*>(ptr), __ATOMIC_ACQUIRE);
}

inline void StoreReleaseU32(void* ptr, uint32_t val) {
    __atomic_store_n(static_cast<uint32_t*>(ptr), val, __ATOMIC_RELEASE);
}

bool IsAligned4K(uint64_t v) {
    return (v & 4095ull) == 0ull;
}

} // namespace

bool DStorageLastReadUsedIoUring() {
    return g_last_used_io_uring.load(std::memory_order_relaxed);
}

bool DStorageLastReadUsedFixedBuffers() {
    return g_last_used_fixed_buffers.load(std::memory_order_relaxed);
}

bool IoUringBackend::LastReadUsedFixedBuffers() const {
    return g_last_used_fixed_buffers.load(std::memory_order_relaxed);
}

IoUringBackend::IoUringBackend() {
    InitRing(16u);
}

IoUringBackend::~IoUringBackend() {
    ShutdownRing();
}

bool IoUringBackend::InitRing(uint32_t entries) {
    io_uring_params params{};
    const long fd = ::syscall(__NR_io_uring_setup, entries, &params);
    if (fd < 0) {
        ring_fd_ = -1;
        return false;
    }
    ring_fd_ = static_cast<int>(fd);

    sq_ring_sz_ = params.sq_off.array + params.sq_entries * sizeof(uint32_t);
    cq_ring_sz_ = params.cq_off.cqes + params.cq_entries * sizeof(struct io_uring_cqe);
    if (params.features & IORING_FEAT_SINGLE_MMAP) {
        const size_t max_sz = sq_ring_sz_ > cq_ring_sz_ ? sq_ring_sz_ : cq_ring_sz_;
        sq_ring_sz_ = max_sz;
        cq_ring_sz_ = max_sz;
    }

    sq_ring_ =
        ::mmap(nullptr, sq_ring_sz_, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_POPULATE, ring_fd_, IORING_OFF_SQ_RING);
    if (sq_ring_ == MAP_FAILED) {
        sq_ring_ = nullptr;
        ShutdownRingUnlocked();
        return false;
    }
    if (params.features & IORING_FEAT_SINGLE_MMAP) {
        cq_ring_ = sq_ring_;
    } else {
        cq_ring_ = ::mmap(nullptr, cq_ring_sz_, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_POPULATE, ring_fd_,
                          IORING_OFF_CQ_RING);
        if (cq_ring_ == MAP_FAILED) {
            cq_ring_ = nullptr;
            ShutdownRingUnlocked();
            return false;
        }
    }

    sqes_sz_ = params.sq_entries * sizeof(struct io_uring_sqe);
    sqes_ = ::mmap(nullptr, sqes_sz_, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_POPULATE, ring_fd_, IORING_OFF_SQES);
    if (sqes_ == MAP_FAILED) {
        sqes_ = nullptr;
        ShutdownRingUnlocked();
        return false;
    }

    sq_entries_ = params.sq_entries;
    off_sq_head_ = params.sq_off.head;
    off_sq_tail_ = params.sq_off.tail;
    off_sq_mask_ = params.sq_off.ring_mask;
    off_sq_array_ = params.sq_off.array;
    off_cq_head_ = params.cq_off.head;
    off_cq_tail_ = params.cq_off.tail;
    off_cq_mask_ = params.cq_off.ring_mask;
    off_cq_cqes_ = params.cq_off.cqes;

    iovec iovs[kFixedBufferCount]{};
    bool alloc_ok = true;
    for (uint32_t i = 0; i < kFixedBufferCount; ++i) {
        if (::posix_memalign(&fixed_bufs_[i], 4096u, kFixedBufferSize) != 0 || !fixed_bufs_[i]) {
            alloc_ok = false;
            break;
        }
        iovs[i].iov_base = fixed_bufs_[i];
        iovs[i].iov_len = kFixedBufferSize;
    }
    if (alloc_ok &&
        ::syscall(__NR_io_uring_register, ring_fd_, IORING_REGISTER_BUFFERS, iovs, kFixedBufferCount) == 0) {
        fixed_buffers_registered_ = true;
    } else {
        fixed_buffers_registered_ = false;
        for (uint32_t i = 0; i < kFixedBufferCount; ++i) {
            std::free(fixed_bufs_[i]);
            fixed_bufs_[i] = nullptr;
        }
    }
    return true;
}

void IoUringBackend::ShutdownRing() {
    std::lock_guard<std::mutex> lock(ring_mu_);
    ShutdownRingUnlocked();
}

void IoUringBackend::ShutdownRingUnlocked() {
    if (ring_fd_ >= 0 && fixed_buffers_registered_) {
        ::syscall(__NR_io_uring_register, ring_fd_, IORING_UNREGISTER_BUFFERS, nullptr, 0);
        fixed_buffers_registered_ = false;
    }
    for (uint32_t i = 0; i < kFixedBufferCount; ++i) {
        if (fixed_bufs_[i]) {
            std::free(fixed_bufs_[i]);
            fixed_bufs_[i] = nullptr;
        }
    }
    if (sqes_)
        ::munmap(sqes_, sqes_sz_);
    if (cq_ring_ && cq_ring_ != sq_ring_)
        ::munmap(cq_ring_, cq_ring_sz_);
    if (sq_ring_)
        ::munmap(sq_ring_, sq_ring_sz_);
    if (ring_fd_ >= 0)
        ::close(ring_fd_);
    sqes_ = nullptr;
    cq_ring_ = nullptr;
    sq_ring_ = nullptr;
    sq_entries_ = 0u;
    ring_fd_ = -1;
}

bool IoUringBackend::ReadAt(int fd, int direct_fd, uint64_t offset, void* dst, size_t size, bool& out_used_direct,
                            std::string& error) {
    out_used_direct = false;
    if (size == 0) {
        return true;
    }
    if (!dst || size > UINT32_MAX || size > static_cast<size_t>(INT64_MAX) ||
        offset > static_cast<uint64_t>(INT64_MAX) - size) {
        error = !dst ? "null destination buffer" : "read offset/size exceeds supported limit";
        return false;
    }

    /* Mandatory safeguard for UFFD_USER_MODE_ONLY and Tier 2 dirty-page tracking. */
    UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(reinterpret_cast<uint64_t>(dst),
                                                                     static_cast<uint64_t>(size));

    const bool can_direct =
        direct_fd >= 0 && IsAligned4K(offset) && IsAligned4K(size) && IsAligned4K(reinterpret_cast<uint64_t>(dst));

    auto try_uring = [&](int use_fd, bool& used_fixed) -> ssize_t {
        used_fixed = false;
        std::lock_guard<std::mutex> lock(ring_mu_);
        if (ring_fd_ < 0 || sq_entries_ == 0u)
            return -ENOSYS;

        uint8_t* sq_base = static_cast<uint8_t*>(sq_ring_);
        uint8_t* cq_base = static_cast<uint8_t*>(cq_ring_);
        const uint32_t sq_head = LoadAcquireU32(sq_base + off_sq_head_);
        const uint32_t tail = LoadAcquireU32(sq_base + off_sq_tail_);
        if (tail - sq_head >= sq_entries_) {
            return -EBUSY;
        }
        const uint32_t sq_mask = *reinterpret_cast<const uint32_t*>(sq_base + off_sq_mask_);
        const uint32_t index = tail & sq_mask;

        const bool use_fixed = fixed_buffers_registered_ && size <= kFixedBufferSize && fixed_bufs_[0] != nullptr;
        const uint64_t req_id = next_user_data_++;
        auto* sqe = reinterpret_cast<struct io_uring_sqe*>(sqes_) + index;
        std::memset(sqe, 0, sizeof(*sqe));
        sqe->opcode = use_fixed ? IORING_OP_READ_FIXED : IORING_OP_READ;
        sqe->fd = use_fd;
        sqe->off = offset;
        sqe->addr = use_fixed ? reinterpret_cast<uint64_t>(fixed_bufs_[0]) : reinterpret_cast<uint64_t>(dst);
        sqe->len = static_cast<uint32_t>(size);
        sqe->buf_index = 0u;
        sqe->user_data = req_id;

        auto* sq_array = reinterpret_cast<uint32_t*>(sq_base + off_sq_array_);
        sq_array[index] = index;
        const uint32_t new_tail = tail + 1u;
        StoreReleaseU32(sq_base + off_sq_tail_, new_tail);

        const uint32_t cq_mask = *reinterpret_cast<const uint32_t*>(cq_base + off_cq_mask_);
        const auto* cqes = reinterpret_cast<const struct io_uring_cqe*>(cq_base + off_cq_cqes_);

        for (int attempt = 0; attempt < 64; ++attempt) {
            const uint32_t cur_sq_head = LoadAcquireU32(sq_base + off_sq_head_);
            const uint32_t to_submit = new_tail - cur_sq_head;
            const long ret =
                ::syscall(__NR_io_uring_enter, ring_fd_, to_submit, 1u, IORING_ENTER_GETEVENTS, nullptr, 0);
            if (ret < 0) {
                if (errno == EINTR) {
                    continue;
                }
                return -errno;
            }
            uint32_t cq_head = LoadAcquireU32(cq_base + off_cq_head_);
            const uint32_t cq_tail = LoadAcquireU32(cq_base + off_cq_tail_);
            while (cq_head != cq_tail) {
                const struct io_uring_cqe cqe = cqes[cq_head & cq_mask];
                cq_head += 1u;
                StoreReleaseU32(cq_base + off_cq_head_, cq_head);
                if (cqe.user_data != req_id) {
                    continue;
                }
                if (use_fixed && cqe.res > 0) {
                    const size_t copy_n = std::min<size_t>(static_cast<size_t>(cqe.res), size);
                    std::memcpy(dst, fixed_bufs_[0], copy_n);
                    used_fixed = true;
                }
                return cqe.res;
            }
        }
        return -EIO;
    };

    if (can_direct) {
        bool used_fixed = false;
        const ssize_t ur = try_uring(direct_fd, used_fixed);
        if (ur == static_cast<ssize_t>(size)) {
            out_used_direct = true;
            g_last_used_io_uring.store(true, std::memory_order_relaxed);
            g_last_used_fixed_buffers.store(used_fixed, std::memory_order_relaxed);
            return true;
        }
        if (ur == -ENOSYS || ur == -EPERM) {
            const ssize_t pr = ::pread(direct_fd, dst, size, static_cast<off_t>(offset));
            if (pr == static_cast<ssize_t>(size)) {
                out_used_direct = true;
                g_last_used_io_uring.store(false, std::memory_order_relaxed);
                g_last_used_fixed_buffers.store(false, std::memory_order_relaxed);
                return true;
            }
        }
        /* Fall back transparently to buffered I/O (e.g. tmpfs/fuse-overlayfs returning EINVAL). */
    }

    bool used_fixed = false;
    const ssize_t ur = try_uring(fd, used_fixed);
    if (ur == static_cast<ssize_t>(size)) {
        g_last_used_io_uring.store(true, std::memory_order_relaxed);
        g_last_used_fixed_buffers.store(used_fixed, std::memory_order_relaxed);
        return true;
    }
    size_t done = 0;
    while (done < size) {
        const ssize_t n =
            ::pread(fd, static_cast<uint8_t*>(dst) + done, size - done, static_cast<off_t>(offset + done));
        if (n < 0 && errno == EINTR) {
            continue;
        }
        if (n <= 0) {
            error = "pread failed";
            return false;
        }
        done += static_cast<size_t>(n);
    }
    g_last_used_io_uring.store(false, std::memory_order_relaxed);
    g_last_used_fixed_buffers.store(false, std::memory_order_relaxed);
    return true;
}

} // namespace krait
