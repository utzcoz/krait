// SPDX-License-Identifier: GPL-3.0-only
#include "krait/dstorage_xs.hpp"

#include <zlib.h>

#include <algorithm>
#include <atomic>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <mutex>
#include <unistd.h>

#include "krait/xmem.hpp"

namespace krait {

namespace {

std::mutex g_order_mu;
std::vector<uint64_t> g_exec_order;

struct DStorageFactory;
struct DStorageFile {
    std::string path;
    int fd = -1;
    int direct_fd = -1;
    uint64_t file_size = 0;
};

struct DStorageStatusArray {
    std::vector<std::atomic<int32_t>> completed;
    std::vector<std::atomic<int32_t>> results;
    explicit DStorageStatusArray(uint32_t cap) : completed(cap), results(cap) {
        for (uint32_t i = 0; i < cap; ++i) {
            completed[i].store(0, std::memory_order_relaxed);
            results[i].store(KRAIT_STATUS_SUCCESS, std::memory_order_relaxed);
        }
    }
};

enum class QueueItemKind {
    Request,
    Status,
    Signal,
};

struct QueueItem {
    QueueItemKind kind = QueueItemKind::Request;
    int32_t effective_priority = 0;
    uint64_t seq = 0;
    uint32_t age = 0;
    bool canceled = false;
    KraitDStorageRequest req{};
    DStorageStatusArray* status_arr = nullptr;
    uint32_t status_idx = 0;
    D3D12FenceXProxy* fence = nullptr;
    uint64_t fence_val = 0;
};

struct DStorageQueue {
    DStorageFactory* factory = nullptr;
    int32_t priority = KRAIT_DSTORAGE_PRIORITY_NORMAL;
    D3D12DeviceXProxy* device = nullptr;
    std::mutex mutex;
    std::vector<QueueItem> pending;
    KraitDStorageErrorRecord last_error{};
    int32_t last_status = KRAIT_STATUS_SUCCESS;
};

struct DStorageFactory {
    uint32_t staging_bytes = 64u * 1024u * 1024u;
    uint64_t max_inflight_bytes = 256ull * 1024ull * 1024ull;
    std::atomic<uint64_t> next_seq{1};
    IoUringBackend io;
    std::mutex scheduler_mu;
    std::vector<DStorageQueue*> queues;
    BcpackGpuDecoder bcpack_gpu;
    VkDevice bcpack_device = VK_NULL_HANDLE;

    DStorageFactory() {
        if (const char* env = std::getenv("KRAIT_DSTORAGE_MAX_INFLIGHT_MB")) {
            const uint64_t mb = std::strtoull(env, nullptr, 10);
            if (mb > 0)
                max_inflight_bytes = mb * 1024ull * 1024ull;
        }
    }

    bool EnsureBcpackGpu(D3D12DeviceXProxy* dev) {
        if (!dev || dev->Device() == VK_NULL_HANDLE) {
            return false;
        }
        if (bcpack_device == dev->Device() && bcpack_gpu.IsReady()) {
            return true;
        }
        bcpack_device = dev->Device();
        return bcpack_gpu.Initialize(bcpack_device);
    }
};

void ExecuteSingleRequest(DStorageFactory* factory, DStorageQueue* queue, const KraitDStorageRequest& req) {
    auto record_err = [&](int32_t code, const std::string& msg) {
        queue->last_status = code;
        queue->last_error.status_code = code;
        queue->last_error.failed_count += 1;
        queue->last_error.last_cancellation_tag = req.cancellation_tag;
        std::strncpy(queue->last_error.message, msg.c_str(), sizeof(queue->last_error.message) - 1);
    };

    auto* file = static_cast<DStorageFile*>(req.file);
    if (!file || file->fd < 0 || !req.dst_buffer || req.file_size == 0) {
        record_err(KRAIT_STATUS_INVALID_PARAMETER, "invalid DStorage request parameters");
        return;
    }

    if (req.compression == KRAIT_DSTORAGE_COMPRESSION_NONE) {
        bool used_direct = false;
        std::string err;
        if (!factory->io.ReadAt(file->fd, file->direct_fd, req.file_offset, req.dst_buffer, req.file_size, used_direct,
                                err)) {
            record_err(KRAIT_STATUS_NOT_SUPPORTED, err);
            return;
        }
        KraitRuntimeStats::Instance().RecordDstorageBytes(req.file_size);
        return;
    }

    std::vector<uint8_t> compressed(req.file_size);
    bool used_direct = false;
    std::string err;
    if (!factory->io.ReadAt(file->fd, file->direct_fd, req.file_offset, compressed.data(), req.file_size, used_direct,
                            err)) {
        record_err(KRAIT_STATUS_NOT_SUPPORTED, err);
        return;
    }

    if (req.compression == KRAIT_DSTORAGE_COMPRESSION_ZLIB) {
        UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(reinterpret_cast<uint64_t>(req.dst_buffer),
                                                                         req.dst_size);
        if (!DStorageZlibDecompress(compressed.data(), compressed.size(), static_cast<uint8_t*>(req.dst_buffer),
                                    req.dst_size)) {
            record_err(KRAIT_STATUS_INVALID_PARAMETER, "zlib decompression failed");
            return;
        }
        KraitRuntimeStats::Instance().RecordDstorageBytes(req.dst_size);
        return;
    }

    if (req.compression == KRAIT_DSTORAGE_COMPRESSION_BCPACK) {
        BcpackHeader hdr{};
        if (!BcpackParseHeader(compressed.data(), compressed.size(), hdr)) {
            record_err(KRAIT_STATUS_INVALID_PARAMETER, "invalid BCPack header");
            return;
        }

        std::vector<uint8_t> raw_blocks;
        bool decoded = false;
        if (queue->device && factory->EnsureBcpackGpu(queue->device)) {
            D3D12DeviceXProxy* dev = queue->device;
            const uint64_t src_sz = compressed.size();
            const uint64_t raw_sz = hdr.raw_size;

            auto make_buf = [&](uint64_t sz, VkBuffer& buf, VkDeviceMemory& mem, void** mapped) -> bool {
                VkBufferCreateInfo bci{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
                                       nullptr,
                                       0,
                                       sz,
                                       VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
                                       VK_SHARING_MODE_EXCLUSIVE,
                                       0,
                                       nullptr};
                if (vkCreateBuffer(dev->Device(), &bci, nullptr, &buf) != VK_SUCCESS)
                    return false;
                VkMemoryRequirements mr{};
                vkGetBufferMemoryRequirements(dev->Device(), buf, &mr);
                const uint32_t mt = dev->FindMemoryType(mr.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                                                               VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
                VkMemoryAllocateInfo mai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, mr.size, mt};
                if (vkAllocateMemory(dev->Device(), &mai, nullptr, &mem) != VK_SUCCESS)
                    return false;
                vkBindBufferMemory(dev->Device(), buf, mem, 0);
                vkMapMemory(dev->Device(), mem, 0, sz, 0, mapped);
                return true;
            };

            VkBuffer s_buf = VK_NULL_HANDLE, r_buf = VK_NULL_HANDLE, d_buf = VK_NULL_HANDLE;
            VkDeviceMemory s_mem = VK_NULL_HANDLE, r_mem = VK_NULL_HANDLE, d_mem = VK_NULL_HANDLE;
            void *s_ptr = nullptr, *r_ptr = nullptr, *d_ptr = nullptr;
            if (make_buf(src_sz, s_buf, s_mem, &s_ptr) && make_buf(raw_sz, r_buf, r_mem, &r_ptr)) {
                std::memcpy(s_ptr, compressed.data(), src_sz);
                std::memset(r_ptr, 0, raw_sz);

                const bool do_detile =
                    (req.detile_swizzle_mode != KRAIT_XG_SWIZZLE_LINEAR) && dev->GpuDetiler().IsReady();
                KraitXgTexture2DDesc xg_desc{};
                KraitXgTextureLayout xg_layout{};
                if (do_detile) {
                    xg_desc = {req.tex_width, req.tex_height, 1, 1, req.tex_format, req.detile_swizzle_mode, 0, 1};
                    AddrLibGfx10::ComputeSurfaceLayout(xg_desc, dev->ConsoleDeviceType(), xg_layout);
                    make_buf(raw_sz, d_buf, d_mem, &d_ptr);
                    std::memset(d_ptr, 0, raw_sz);
                }

                dev->RunImmediate([&](VkCommandBuffer cmd) {
                    factory->bcpack_gpu.RecordDecode(cmd, s_buf, 0, src_sz, r_buf, 0, raw_sz, hdr);
                    if (do_detile && d_buf != VK_NULL_HANDLE) {
                        VkBufferMemoryBarrier bmb{VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER,
                                                  nullptr,
                                                  VK_ACCESS_SHADER_WRITE_BIT,
                                                  VK_ACCESS_SHADER_READ_BIT,
                                                  VK_QUEUE_FAMILY_IGNORED,
                                                  VK_QUEUE_FAMILY_IGNORED,
                                                  r_buf,
                                                  0,
                                                  raw_sz};
                        vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                                             VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 0, nullptr, 1, &bmb, 0, nullptr);
                        KraitXgFormatInfo fi{};
                        AddrLibGfx10::QueryFormatInfo(req.tex_format, fi);
                        const uint32_t row_pitch = xg_layout.mips[0].width_elements * fi.bytes_per_element;
                        dev->GpuDetiler().RecordConvert(cmd, r_buf, 0, raw_sz, d_buf, 0, raw_sz, xg_desc, xg_layout, 0,
                                                        0, row_pitch, false);
                    }
                });

                const uint64_t copy_sz = std::min<uint64_t>(req.dst_size, raw_sz);
                UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(
                    reinterpret_cast<uint64_t>(req.dst_buffer), copy_sz);
                std::memcpy(req.dst_buffer, do_detile && d_ptr ? d_ptr : r_ptr, copy_sz);
                decoded = true;
            }
            if (d_ptr)
                vkUnmapMemory(dev->Device(), d_mem);
            if (d_buf)
                vkDestroyBuffer(dev->Device(), d_buf, nullptr);
            if (d_mem)
                vkFreeMemory(dev->Device(), d_mem, nullptr);
            if (r_ptr)
                vkUnmapMemory(dev->Device(), r_mem);
            if (r_buf)
                vkDestroyBuffer(dev->Device(), r_buf, nullptr);
            if (r_mem)
                vkFreeMemory(dev->Device(), r_mem, nullptr);
            if (s_ptr)
                vkUnmapMemory(dev->Device(), s_mem);
            if (s_buf)
                vkDestroyBuffer(dev->Device(), s_buf, nullptr);
            if (s_mem)
                vkFreeMemory(dev->Device(), s_mem, nullptr);
        }

        if (!decoded) {
            if (!BcpackDecodeCpu(compressed.data(), compressed.size(), raw_blocks, err)) {
                record_err(KRAIT_STATUS_INVALID_PARAMETER, err);
                return;
            }
            UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(
                reinterpret_cast<uint64_t>(req.dst_buffer), std::min<uint64_t>(req.dst_size, raw_blocks.size()));
            std::memcpy(req.dst_buffer, raw_blocks.data(), std::min<uint64_t>(req.dst_size, raw_blocks.size()));
        }
        KraitRuntimeStats::Instance().RecordDstorageBytes(hdr.raw_size);
        return;
    }

    record_err(KRAIT_STATUS_NOT_SUPPORTED, "unsupported DStorage compression format");
}

} // namespace

bool DStorageZlibCompress(const uint8_t* src, size_t src_len, std::vector<uint8_t>& out) {
    uLongf bound = compressBound(static_cast<uLong>(src_len));
    out.resize(bound);
    if (compress2(out.data(), &bound, src, static_cast<uLong>(src_len), Z_DEFAULT_COMPRESSION) != Z_OK) {
        return false;
    }
    out.resize(bound);
    return true;
}

bool DStorageZlibDecompress(const uint8_t* src, size_t src_len, uint8_t* dst, size_t dst_len) {
    uLongf out_len = static_cast<uLongf>(dst_len);
    const int rc = uncompress(dst, &out_len, src, static_cast<uLong>(src_len));
    return rc == Z_OK && out_len == dst_len;
}

void DStorageResetExecutionOrder() {
    std::lock_guard<std::mutex> lock(g_order_mu);
    g_exec_order.clear();
}

std::vector<uint64_t> DStorageGetExecutionOrder() {
    std::lock_guard<std::mutex> lock(g_order_mu);
    return g_exec_order;
}

} // namespace krait

extern "C" {

KRAIT_MS_ABI int32_t DStorageGetFactory(KraitDStorageFactoryHandle* out_factory) {
    if (!out_factory)
        return KRAIT_STATUS_INVALID_PARAMETER;
    *out_factory = new krait::DStorageFactory();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void DStorageReleaseFactory(KraitDStorageFactoryHandle factory) {
    auto* f = static_cast<krait::DStorageFactory*>(factory);
    if (f) {
        f->bcpack_gpu.Shutdown();
        delete f;
    }
}

KRAIT_MS_ABI int32_t DStorageSetStagingBufferSize(KraitDStorageFactoryHandle factory, uint32_t size_bytes) {
    if (!factory || size_bytes == 0)
        return KRAIT_STATUS_INVALID_PARAMETER;
    static_cast<krait::DStorageFactory*>(factory)->staging_bytes = size_bytes;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t DStorageOpenFile(KraitDStorageFactoryHandle factory, const char* path,
                                      KraitDStorageFileHandle* out_file) {
    (void)factory;
    if (!path || !out_file)
        return KRAIT_STATUS_INVALID_PARAMETER;
    const int fd = ::open(path, O_RDONLY);
    if (fd < 0)
        return KRAIT_STATUS_NOT_FOUND;
    const off_t sz = ::lseek(fd, 0, SEEK_END);
    if (sz < 0) {
        ::close(fd);
        return KRAIT_STATUS_NOT_SUPPORTED;
    }
    const int direct_fd = ::open(path, O_RDONLY | O_DIRECT);
    auto* f = new krait::DStorageFile{path, fd, direct_fd, static_cast<uint64_t>(sz)};
    *out_file = f;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void DStorageCloseFile(KraitDStorageFileHandle file) {
    auto* f = static_cast<krait::DStorageFile*>(file);
    if (!f)
        return;
    if (f->direct_fd >= 0)
        ::close(f->direct_fd);
    if (f->fd >= 0)
        ::close(f->fd);
    delete f;
}

KRAIT_MS_ABI int32_t DStorageCreateQueue(KraitDStorageFactoryHandle factory, int32_t priority,
                                         KraitD3D12DeviceXHandle device, KraitDStorageQueueHandle* out_queue) {
    if (!factory || !out_queue)
        return KRAIT_STATUS_INVALID_PARAMETER;
    auto* f = static_cast<krait::DStorageFactory*>(factory);
    auto* q = new krait::DStorageQueue();
    q->factory = f;
    q->priority = priority;
    q->device = static_cast<krait::D3D12DeviceXProxy*>(device);
    {
        std::lock_guard<std::mutex> lock(f->scheduler_mu);
        f->queues.push_back(q);
    }
    *out_queue = q;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void DStorageReleaseQueue(KraitDStorageQueueHandle queue) {
    auto* q = static_cast<krait::DStorageQueue*>(queue);
    if (!q)
        return;
    if (q->factory) {
        std::lock_guard<std::mutex> lock(q->factory->scheduler_mu);
        auto& qs = q->factory->queues;
        qs.erase(std::remove(qs.begin(), qs.end(), q), qs.end());
    }
    delete q;
}

KRAIT_MS_ABI int32_t DStorageCreateStatusArray(KraitDStorageFactoryHandle factory, uint32_t capacity,
                                               KraitDStorageStatusArrayHandle* out_status) {
    (void)factory;
    if (!out_status || capacity == 0)
        return KRAIT_STATUS_INVALID_PARAMETER;
    *out_status = new krait::DStorageStatusArray(capacity);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void DStorageReleaseStatusArray(KraitDStorageStatusArrayHandle status) {
    delete static_cast<krait::DStorageStatusArray*>(status);
}

KRAIT_MS_ABI int32_t DStorageIsComplete(KraitDStorageStatusArrayHandle status, uint32_t index) {
    auto* sa = static_cast<krait::DStorageStatusArray*>(status);
    if (!sa || index >= sa->completed.size())
        return 0;
    return sa->completed[index].load(std::memory_order_acquire);
}

KRAIT_MS_ABI int32_t DStorageGetHResult(KraitDStorageStatusArrayHandle status, uint32_t index) {
    auto* sa = static_cast<krait::DStorageStatusArray*>(status);
    if (!sa || index >= sa->results.size())
        return KRAIT_STATUS_INVALID_PARAMETER;
    return sa->results[index].load(std::memory_order_acquire);
}

KRAIT_MS_ABI int32_t DStorageEnqueueRequest(KraitDStorageQueueHandle queue,
                                            const struct KraitDStorageRequest* request) {
    if (!queue || !request)
        return KRAIT_STATUS_INVALID_PARAMETER;
    auto* q = static_cast<krait::DStorageQueue*>(queue);
    krait::QueueItem item{};
    item.kind = krait::QueueItemKind::Request;
    item.effective_priority = q->priority;
    item.seq = q->factory->next_seq.fetch_add(1, std::memory_order_relaxed);
    item.req = *request;
    std::lock_guard<std::mutex> lock(q->mutex);
    q->pending.push_back(item);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t DStorageEnqueueStatus(KraitDStorageQueueHandle queue, KraitDStorageStatusArrayHandle status,
                                           uint32_t index) {
    if (!queue || !status)
        return KRAIT_STATUS_INVALID_PARAMETER;
    auto* q = static_cast<krait::DStorageQueue*>(queue);
    krait::QueueItem item{};
    item.kind = krait::QueueItemKind::Status;
    item.effective_priority = q->priority;
    item.seq = q->factory->next_seq.fetch_add(1, std::memory_order_relaxed);
    item.status_arr = static_cast<krait::DStorageStatusArray*>(status);
    item.status_idx = index;
    std::lock_guard<std::mutex> lock(q->mutex);
    q->pending.push_back(item);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t DStorageEnqueueSignal(KraitDStorageQueueHandle queue, KraitD3D12FenceXHandle fence,
                                           uint64_t value) {
    if (!queue || !fence)
        return KRAIT_STATUS_INVALID_PARAMETER;
    auto* q = static_cast<krait::DStorageQueue*>(queue);
    krait::QueueItem item{};
    item.kind = krait::QueueItemKind::Signal;
    item.effective_priority = q->priority;
    item.seq = q->factory->next_seq.fetch_add(1, std::memory_order_relaxed);
    item.fence = static_cast<krait::D3D12FenceXProxy*>(fence);
    item.fence_val = value;
    std::lock_guard<std::mutex> lock(q->mutex);
    q->pending.push_back(item);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void DStorageCancelRequestsWithTag(KraitDStorageQueueHandle queue, uint64_t mask, uint64_t value) {
    if (!queue)
        return;
    auto* q = static_cast<krait::DStorageQueue*>(queue);
    std::lock_guard<std::mutex> lock(q->mutex);
    for (auto& item : q->pending) {
        if (item.kind == krait::QueueItemKind::Request && (item.req.cancellation_tag & mask) == value) {
            item.canceled = true;
        }
    }
}

KRAIT_MS_ABI void DStorageSubmit(KraitDStorageQueueHandle queue) {
    if (!queue)
        return;
    auto* q = static_cast<krait::DStorageQueue*>(queue);
    auto* f = q->factory;

    /* Collect all pending items across all factory queues ordered by priority + aging. */
    std::vector<std::pair<krait::DStorageQueue*, krait::QueueItem>> batch;
    {
        std::lock_guard<std::mutex> sched_lock(f->scheduler_mu);
        for (auto* other : f->queues) {
            std::lock_guard<std::mutex> q_lock(other->mutex);
            for (auto& item : other->pending) {
                batch.emplace_back(other, item);
            }
            other->pending.clear();
        }
    }

    std::stable_sort(batch.begin(), batch.end(), [](const auto& a, const auto& b) {
        const int32_t pa = a.second.effective_priority + static_cast<int32_t>(a.second.age / 4u);
        const int32_t pb = b.second.effective_priority + static_cast<int32_t>(b.second.age / 4u);
        if (pa != pb)
            return pa > pb;
        return a.second.seq < b.second.seq;
    });

    for (auto& [owner, item] : batch) {
        if (item.canceled) {
            continue;
        }
        if (item.kind == krait::QueueItemKind::Request) {
            krait::ExecuteSingleRequest(f, owner, item.req);
            std::lock_guard<std::mutex> lock(krait::g_order_mu);
            krait::g_exec_order.push_back(item.req.cancellation_tag);
        } else if (item.kind == krait::QueueItemKind::Status && item.status_arr) {
            if (item.status_idx < item.status_arr->completed.size()) {
                item.status_arr->results[item.status_idx].store(owner->last_status, std::memory_order_release);
                item.status_arr->completed[item.status_idx].store(1, std::memory_order_release);
            }
        } else if (item.kind == krait::QueueItemKind::Signal && item.fence) {
            item.fence->MarkCompleted(item.fence_val);
        }
    }
}

KRAIT_MS_ABI void DStorageRetrieveErrorRecord(KraitDStorageQueueHandle queue,
                                              struct KraitDStorageErrorRecord* out_record) {
    if (!queue || !out_record)
        return;
    auto* q = static_cast<krait::DStorageQueue*>(queue);
    std::lock_guard<std::mutex> lock(q->mutex);
    *out_record = q->last_error;
}

} // extern "C"
