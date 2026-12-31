// SPDX-License-Identifier: GPL-3.0-only
#include "krait/dstorage_xs.hpp"

#include <zlib.h>

#include <algorithm>
#include <atomic>
#include <climits>
#include <condition_variable>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <functional>
#include <memory>
#include <mutex>
#include <queue>
#include <thread>
#include <unistd.h>
#include <unordered_set>

#include "krait/xmem.hpp"

namespace krait {

namespace {

std::mutex g_order_mu;
std::vector<uint64_t> g_exec_order;
std::atomic<uint32_t> g_last_parallel_batch_size{0};

class WorkerPool {
  public:
    explicit WorkerPool(size_t num_threads) {
        threads_.reserve(num_threads);
        for (size_t i = 0; i < num_threads; ++i) {
            threads_.emplace_back([this]() {
                for (;;) {
                    std::function<void()> task;
                    {
                        std::unique_lock<std::mutex> lock(mu_);
                        cv_.wait(lock, [this]() { return stopping_ || !tasks_.empty(); });
                        if (stopping_ && tasks_.empty()) {
                            return;
                        }
                        task = std::move(tasks_.front());
                        tasks_.pop();
                    }
                    task();
                    {
                        std::lock_guard<std::mutex> lock(mu_);
                        if (--pending_ == 0) {
                            done_cv_.notify_all();
                        }
                    }
                }
            });
        }
    }

    ~WorkerPool() {
        {
            std::lock_guard<std::mutex> lock(mu_);
            stopping_ = true;
        }
        cv_.notify_all();
        for (auto& t : threads_) {
            if (t.joinable()) {
                t.join();
            }
        }
    }

    void Enqueue(std::function<void()> fn) {
        {
            std::lock_guard<std::mutex> lock(mu_);
            tasks_.push(std::move(fn));
            ++pending_;
        }
        cv_.notify_one();
    }

    void WaitAll() {
        std::unique_lock<std::mutex> lock(mu_);
        done_cv_.wait(lock, [this]() { return pending_ == 0; });
    }

  private:
    std::mutex mu_;
    std::condition_variable cv_;
    std::condition_variable done_cv_;
    std::queue<std::function<void()>> tasks_;
    size_t pending_ = 0;
    bool stopping_ = false;
    std::vector<std::thread> threads_;
};

struct DStorageFactory;
struct DStorageFile {
    std::string path;
    int fd = -1;
    int direct_fd = -1;
    uint64_t file_size = 0;
    std::atomic<uint32_t> ref_count{1u};

    ~DStorageFile() {
        if (direct_fd >= 0) {
            ::close(direct_fd);
            direct_fd = -1;
        }
        if (fd >= 0) {
            ::close(fd);
            fd = -1;
        }
    }
};

struct DStorageStatusArray {
    std::vector<std::atomic<int32_t>> completed;
    std::vector<std::atomic<int32_t>> results;
    std::atomic<uint32_t> ref_count{1u};
    explicit DStorageStatusArray(uint32_t cap) : completed(cap), results(cap) {
        for (uint32_t i = 0; i < cap; ++i) {
            completed[i].store(0, std::memory_order_relaxed);
            results[i].store(KRAIT_STATUS_SUCCESS, std::memory_order_relaxed);
        }
    }
};

std::shared_ptr<DStorageFile> RetainFileRef(DStorageFile* file) {
    if (!file) {
        return nullptr;
    }
    file->ref_count.fetch_add(1u, std::memory_order_relaxed);
    return std::shared_ptr<DStorageFile>(file, [](DStorageFile* f) {
        if (f && f->ref_count.fetch_sub(1u, std::memory_order_acq_rel) == 1u) {
            delete f;
        }
    });
}

void ReleaseFileRef(DStorageFile* file) {
    if (file && file->ref_count.fetch_sub(1u, std::memory_order_acq_rel) == 1u) {
        delete file;
    }
}

std::shared_ptr<DStorageStatusArray> RetainStatusRef(DStorageStatusArray* sa) {
    if (!sa) {
        return nullptr;
    }
    sa->ref_count.fetch_add(1u, std::memory_order_relaxed);
    return std::shared_ptr<DStorageStatusArray>(sa, [](DStorageStatusArray* s) {
        if (s && s->ref_count.fetch_sub(1u, std::memory_order_acq_rel) == 1u) {
            delete s;
        }
    });
}

void ReleaseStatusRef(DStorageStatusArray* sa) {
    if (sa && sa->ref_count.fetch_sub(1u, std::memory_order_acq_rel) == 1u) {
        delete sa;
    }
}

std::shared_ptr<D3D12ResourceXProxy> RetainResourceRef(D3D12ResourceXProxy* res) {
    if (!res) {
        return nullptr;
    }
    res->AddRef();
    return std::shared_ptr<D3D12ResourceXProxy>(res, [](D3D12ResourceXProxy* r) {
        if (r) {
            r->Release();
        }
    });
}

std::shared_ptr<D3D12FenceXProxy> RetainFenceRef(D3D12FenceXProxy* fence) {
    if (!fence) {
        return nullptr;
    }
    fence->AddRef();
    return std::shared_ptr<D3D12FenceXProxy>(fence, [](D3D12FenceXProxy* f) {
        if (f) {
            f->Release();
        }
    });
}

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
    std::shared_ptr<DStorageFile> file_ref;
    std::shared_ptr<D3D12ResourceXProxy> dst_res_ref;
    std::shared_ptr<DStorageStatusArray> status_arr;
    uint32_t status_idx = 0;
    std::shared_ptr<D3D12FenceXProxy> fence;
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
    WorkerPool workers{4};
    std::mutex scheduler_mu;
    std::vector<std::shared_ptr<DStorageQueue>> queues;
    std::vector<std::pair<std::shared_ptr<DStorageQueue>, QueueItem>> pending_pool;
    std::mutex bcpack_mu;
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

void RecordBufferToImageUpload(VkCommandBuffer cmd, VkBuffer src_buf, VkDeviceSize src_off, D3D12ResourceXProxy* res,
                               uint32_t width, uint32_t height) {
    const VkImageLayout old_layout = res->CurrentLayout();
    VkImageMemoryBarrier to_dst{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                                nullptr,
                                0,
                                VK_ACCESS_TRANSFER_WRITE_BIT,
                                old_layout,
                                VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                VK_QUEUE_FAMILY_IGNORED,
                                VK_QUEUE_FAMILY_IGNORED,
                                res->Image(),
                                {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
    vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, nullptr, 0,
                         nullptr, 1, &to_dst);

    VkBufferImageCopy region{};
    region.bufferOffset = src_off;
    region.bufferRowLength = 0;
    region.bufferImageHeight = 0;
    region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    region.imageOffset = {0, 0, 0};
    region.imageExtent = {width, height, 1};
    vkCmdCopyBufferToImage(cmd, src_buf, res->Image(), VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);

    VkImageMemoryBarrier to_srv{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                                nullptr,
                                VK_ACCESS_TRANSFER_WRITE_BIT,
                                VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_TRANSFER_READ_BIT,
                                VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                VK_QUEUE_FAMILY_IGNORED,
                                VK_QUEUE_FAMILY_IGNORED,
                                res->Image(),
                                {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
    vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0, nullptr, 0,
                         nullptr, 1, &to_srv);
    res->SetCurrentLayout(VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
}

bool UploadBytesToResource(D3D12DeviceXProxy* dev, D3D12ResourceXProxy* res, uint64_t dst_offset, const void* data,
                           size_t size, uint32_t tex_w, uint32_t tex_h) {
    if (!dev || !res || !data || size == 0) {
        return false;
    }
    VkBufferCreateInfo bci{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
                           nullptr,
                           0,
                           size,
                           VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
                           VK_SHARING_MODE_EXCLUSIVE,
                           0,
                           nullptr};
    VkBuffer stg = VK_NULL_HANDLE;
    VkDeviceMemory mem = VK_NULL_HANDLE;
    void* ptr = nullptr;
    if (vkCreateBuffer(dev->Device(), &bci, nullptr, &stg) != VK_SUCCESS) {
        return false;
    }
    VkMemoryRequirements mr{};
    vkGetBufferMemoryRequirements(dev->Device(), stg, &mr);
    const uint32_t mt = dev->FindMemoryType(mr.memoryTypeBits,
                                            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    if (mt == UINT32_MAX) {
        vkDestroyBuffer(dev->Device(), stg, nullptr);
        return false;
    }
    VkMemoryAllocateInfo mai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, mr.size, mt};
    if (vkAllocateMemory(dev->Device(), &mai, nullptr, &mem) != VK_SUCCESS) {
        vkDestroyBuffer(dev->Device(), stg, nullptr);
        return false;
    }
    if (vkBindBufferMemory(dev->Device(), stg, mem, 0) != VK_SUCCESS ||
        vkMapMemory(dev->Device(), mem, 0, size, 0, &ptr) != VK_SUCCESS || !ptr) {
        vkDestroyBuffer(dev->Device(), stg, nullptr);
        vkFreeMemory(dev->Device(), mem, nullptr);
        return false;
    }
    std::memcpy(ptr, data, size);
    vkUnmapMemory(dev->Device(), mem);

    const uint32_t w = tex_w > 0 ? tex_w : res->Desc().width;
    const uint32_t h = tex_h > 0 ? tex_h : res->Desc().height;
    const bool ok = dev->RunImmediate([&](VkCommandBuffer cmd) {
        if (res->Image() != VK_NULL_HANDLE) {
            RecordBufferToImageUpload(cmd, stg, 0, res, w, h);
        } else if (res->Buffer() != VK_NULL_HANDLE) {
            VkBufferCopy copy{0, res->BufferOffset() + dst_offset, size};
            vkCmdCopyBuffer(cmd, stg, res->Buffer(), 1, &copy);
        }
    });

    vkDestroyBuffer(dev->Device(), stg, nullptr);
    vkFreeMemory(dev->Device(), mem, nullptr);
    return ok;
}

void ExecuteSingleRequest(DStorageFactory* factory, DStorageQueue* queue, const KraitDStorageRequest& req) {
    auto record_err = [&](int32_t code, const std::string& msg) {
        std::lock_guard<std::mutex> lock(queue->mutex);
        queue->last_status = code;
        queue->last_error.status_code = code;
        queue->last_error.failed_count += 1;
        queue->last_error.last_cancellation_tag = req.cancellation_tag;
        std::strncpy(queue->last_error.message, msg.c_str(), sizeof(queue->last_error.message) - 1);
        queue->last_error.message[sizeof(queue->last_error.message) - 1] = '\0';
    };

    auto* file = static_cast<DStorageFile*>(req.file);
    auto* dst_res = static_cast<D3D12ResourceXProxy*>(req.dst_resource);
    if (!file || file->fd < 0 || (!req.dst_buffer && !dst_res) || req.file_size == 0) {
        record_err(KRAIT_STATUS_INVALID_PARAMETER, "invalid DStorage request parameters");
        return;
    }

    if (req.compression == KRAIT_DSTORAGE_COMPRESSION_NONE) {
        bool used_direct = false;
        std::string err;
        if (dst_res && !req.dst_buffer) {
            std::vector<uint8_t> staging(req.file_size);
            if (!factory->io.ReadAt(file->fd, file->direct_fd, req.file_offset, staging.data(), req.file_size,
                                    used_direct, err)) {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, err);
                return;
            }
            if (!UploadBytesToResource(queue->device, dst_res, req.dst_offset, staging.data(), staging.size(),
                                       req.tex_width, req.tex_height)) {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                return;
            }
        } else {
            if (req.file_size > req.dst_size) {
                record_err(KRAIT_STATUS_INVALID_PARAMETER, "destination buffer too small");
                return;
            }
            if (!factory->io.ReadAt(file->fd, file->direct_fd, req.file_offset, req.dst_buffer, req.file_size,
                                    used_direct, err)) {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, err);
                return;
            }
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
        if (dst_res && !req.dst_buffer) {
            std::vector<uint8_t> decoded(req.dst_size);
            if (!DStorageZlibDecompress(compressed.data(), compressed.size(), decoded.data(), decoded.size())) {
                record_err(KRAIT_STATUS_INVALID_PARAMETER, "zlib decompression failed");
                return;
            }
            if (!UploadBytesToResource(queue->device, dst_res, req.dst_offset, decoded.data(), decoded.size(),
                                       req.tex_width, req.tex_height)) {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                return;
            }
        } else {
            UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(reinterpret_cast<uint64_t>(req.dst_buffer),
                                                                             req.dst_size);
            if (!DStorageZlibDecompress(compressed.data(), compressed.size(), static_cast<uint8_t*>(req.dst_buffer),
                                        req.dst_size)) {
                record_err(KRAIT_STATUS_INVALID_PARAMETER, "zlib decompression failed");
                return;
            }
        }
        KraitRuntimeStats::Instance().RecordDstorageBytes(req.dst_size);
        return;
    }

    if (req.compression == KRAIT_DSTORAGE_COMPRESSION_GDEFLATE) {
        if (dst_res && !req.dst_buffer) {
            std::vector<uint8_t> decoded(req.dst_size);
            if (!DStorageGDeflateDecompress(compressed.data(), compressed.size(), decoded.data(), decoded.size())) {
                record_err(KRAIT_STATUS_INVALID_PARAMETER, "GDeflate decompression failed");
                return;
            }
            if (!UploadBytesToResource(queue->device, dst_res, req.dst_offset, decoded.data(), decoded.size(),
                                       req.tex_width, req.tex_height)) {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                return;
            }
        } else {
            UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(reinterpret_cast<uint64_t>(req.dst_buffer),
                                                                             req.dst_size);
            if (!DStorageGDeflateDecompress(compressed.data(), compressed.size(), static_cast<uint8_t*>(req.dst_buffer),
                                            req.dst_size)) {
                record_err(KRAIT_STATUS_INVALID_PARAMETER, "GDeflate decompression failed");
                return;
            }
        }
        KraitRuntimeStats::Instance().RecordDstorageBytes(req.dst_size);
        return;
    }

    if (req.compression == KRAIT_DSTORAGE_COMPRESSION_BCPACK) {
        BcpackHeader hdr{};
        if (!BcpackValidatePacket(compressed.data(), compressed.size(), hdr, err)) {
            record_err(KRAIT_STATUS_INVALID_PARAMETER, err);
            return;
        }

        std::vector<uint8_t> raw_blocks;
        bool decoded = false;
        if (queue->device) {
            std::lock_guard<std::mutex> bp_lock(factory->bcpack_mu);
            if (factory->EnsureBcpackGpu(queue->device)) {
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
                    const uint32_t mt = dev->FindMemoryType(
                        mr.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
                    if (mt == UINT32_MAX) {
                        vkDestroyBuffer(dev->Device(), buf, nullptr);
                        buf = VK_NULL_HANDLE;
                        return false;
                    }
                    VkMemoryAllocateInfo mai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, mr.size, mt};
                    if (vkAllocateMemory(dev->Device(), &mai, nullptr, &mem) != VK_SUCCESS) {
                        vkDestroyBuffer(dev->Device(), buf, nullptr);
                        buf = VK_NULL_HANDLE;
                        return false;
                    }
                    if (vkBindBufferMemory(dev->Device(), buf, mem, 0) != VK_SUCCESS ||
                        vkMapMemory(dev->Device(), mem, 0, sz, 0, mapped) != VK_SUCCESS || !*mapped) {
                        vkDestroyBuffer(dev->Device(), buf, nullptr);
                        vkFreeMemory(dev->Device(), mem, nullptr);
                        buf = VK_NULL_HANDLE;
                        mem = VK_NULL_HANDLE;
                        *mapped = nullptr;
                        return false;
                    }
                    return true;
                };

                VkBuffer s_buf = VK_NULL_HANDLE, r_buf = VK_NULL_HANDLE, d_buf = VK_NULL_HANDLE;
                VkDeviceMemory s_mem = VK_NULL_HANDLE, r_mem = VK_NULL_HANDLE, d_mem = VK_NULL_HANDLE;
                void *s_ptr = nullptr, *r_ptr = nullptr, *d_ptr = nullptr;
                if (make_buf(src_sz, s_buf, s_mem, &s_ptr) && make_buf(raw_sz, r_buf, r_mem, &r_ptr)) {
                    std::memcpy(s_ptr, compressed.data(), src_sz);
                    std::memset(r_ptr, 0, raw_sz);

                    const bool want_detile =
                        (req.detile_swizzle_mode != KRAIT_XG_SWIZZLE_LINEAR) && dev->GpuDetiler().IsReady();
                    KraitXgTexture2DDesc xg_desc{};
                    KraitXgTextureLayout xg_layout{};
                    KraitXgFormatInfo fi{};
                    uint32_t detile_row_pitch = 0u;
                    uint64_t detile_bytes = 0u;
                    bool detile_buf_ok = false;
                    if (want_detile && req.tex_width > 0u && req.tex_height > 0u) {
                        xg_desc = {req.tex_width, req.tex_height, 1, 1, req.tex_format, req.detile_swizzle_mode, 0, 1};
                        if (AddrLibGfx10::QueryFormatInfo(req.tex_format, fi) &&
                            AddrLibGfx10::ComputeSurfaceLayout(xg_desc, dev->ConsoleDeviceType(), xg_layout)) {
                            const uint64_t rp64 =
                                static_cast<uint64_t>(xg_layout.mips[0].width_elements) * fi.bytes_per_element;
                            const uint64_t db64 = rp64 * xg_layout.mips[0].height_elements;
                            if (rp64 > 0u && rp64 <= UINT32_MAX && (rp64 & 3u) == 0u && db64 > 0u &&
                                db64 <= UINT32_MAX && xg_layout.mips[0].slice_pitch_bytes <= raw_sz &&
                                make_buf(db64, d_buf, d_mem, &d_ptr)) {
                                detile_row_pitch = static_cast<uint32_t>(rp64);
                                detile_bytes = db64;
                                std::memset(d_ptr, 0, static_cast<size_t>(detile_bytes));
                                detile_buf_ok = true;
                            }
                        }
                    }

                    const uint64_t out_bytes = detile_buf_ok ? detile_bytes : raw_sz;
                    const VkBuffer out_buf = detile_buf_ok ? d_buf : r_buf;
                    bool rec_ok = true;
                    const bool run_ok = dev->RunImmediate([&](VkCommandBuffer cmd) {
                        if (!factory->bcpack_gpu.RecordDecode(cmd, s_buf, 0, src_sz, r_buf, 0, raw_sz, hdr)) {
                            rec_ok = false;
                            return;
                        }
                        if (detile_buf_ok) {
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
                                                 VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 0, nullptr, 1, &bmb, 0,
                                                 nullptr);
                            if (!dev->GpuDetiler().RecordConvert(cmd, r_buf, 0, raw_sz, d_buf, 0, detile_bytes, xg_desc,
                                                                 xg_layout, 0, 0, detile_row_pitch, false)) {
                                rec_ok = false;
                                return;
                            }
                        }
                        if (dst_res) {
                            VkBufferMemoryBarrier xfer_bmb{VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER,
                                                           nullptr,
                                                           VK_ACCESS_SHADER_WRITE_BIT,
                                                           VK_ACCESS_TRANSFER_READ_BIT,
                                                           VK_QUEUE_FAMILY_IGNORED,
                                                           VK_QUEUE_FAMILY_IGNORED,
                                                           out_buf,
                                                           0,
                                                           out_bytes};
                            vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                                                 VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, nullptr, 1, &xfer_bmb, 0,
                                                 nullptr);
                            if (dst_res->Image() != VK_NULL_HANDLE) {
                                const uint32_t w = req.tex_width > 0 ? req.tex_width : dst_res->Desc().width;
                                const uint32_t h = req.tex_height > 0 ? req.tex_height : dst_res->Desc().height;
                                RecordBufferToImageUpload(cmd, out_buf, 0, dst_res, w, h);
                            } else if (dst_res->Buffer() != VK_NULL_HANDLE) {
                                const uint64_t copy_sz =
                                    req.dst_size > 0 ? std::min<uint64_t>(req.dst_size, out_bytes) : out_bytes;
                                VkBufferCopy copy{0, dst_res->BufferOffset() + req.dst_offset, copy_sz};
                                vkCmdCopyBuffer(cmd, out_buf, dst_res->Buffer(), 1, &copy);
                            }
                        }
                    });

                    if (run_ok && rec_ok) {
                        if (req.dst_buffer) {
                            const uint64_t copy_sz = std::min<uint64_t>(req.dst_size, out_bytes);
                            UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(
                                reinterpret_cast<uint64_t>(req.dst_buffer), copy_sz);
                            std::memcpy(req.dst_buffer, detile_buf_ok ? d_ptr : r_ptr, static_cast<size_t>(copy_sz));
                        }
                        decoded = true;
                    }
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
        }

        if (!decoded) {
            if (!BcpackDecodeCpu(compressed.data(), compressed.size(), raw_blocks, err)) {
                record_err(KRAIT_STATUS_INVALID_PARAMETER, err);
                return;
            }
            if (req.detile_swizzle_mode != KRAIT_XG_SWIZZLE_LINEAR && req.tex_width > 0 && req.tex_height > 0) {
                KraitXgTexture2DDesc xg_desc{req.tex_width,  req.tex_height,          1, 1,
                                             req.tex_format, req.detile_swizzle_mode, 0, 1};
                KraitXgTextureLayout xg_layout{};
                KraitXgFormatInfo fi{};
                const uint32_t dev_type =
                    queue->device ? queue->device->ConsoleDeviceType() : KRAIT_CONSOLE_DEVICE_SERIES_X;
                if (AddrLibGfx10::QueryFormatInfo(req.tex_format, fi) &&
                    AddrLibGfx10::ComputeSurfaceLayout(xg_desc, dev_type, xg_layout)) {
                    const uint32_t row_pitch = xg_layout.mips[0].width_elements * fi.bytes_per_element;
                    std::vector<uint8_t> linear_out(static_cast<size_t>(row_pitch) * xg_layout.mips[0].height_elements,
                                                    0u);
                    if (AddrLibGfx10::CopyTiledToLinearCpu(xg_desc, xg_layout, 0, 0, raw_blocks.data(),
                                                           raw_blocks.size(), linear_out.data(), row_pitch)) {
                        raw_blocks.swap(linear_out);
                    }
                }
            }
            if (req.dst_buffer) {
                const uint64_t copy_sz = std::min<uint64_t>(req.dst_size, raw_blocks.size());
                UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(
                    reinterpret_cast<uint64_t>(req.dst_buffer), copy_sz);
                std::memcpy(req.dst_buffer, raw_blocks.data(), copy_sz);
            }
            if (dst_res && !UploadBytesToResource(queue->device, dst_res, req.dst_offset, raw_blocks.data(),
                                                  raw_blocks.size(), req.tex_width, req.tex_height)) {
                record_err(KRAIT_STATUS_NOT_SUPPORTED, "GPU resource upload failed");
                return;
            }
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

uint32_t DStorageLastParallelBatchSize() {
    return g_last_parallel_batch_size.load(std::memory_order_relaxed);
}

[[gnu::noinline]] static void SubmitQueueImpl(DStorageQueue* q) {
    auto* f = q->factory;
    std::vector<std::pair<std::shared_ptr<DStorageQueue>, QueueItem>> all_items;
    {
        std::lock_guard<std::mutex> sched_lock(f->scheduler_mu);
        all_items.swap(f->pending_pool);
        for (auto& other : f->queues) {
            std::lock_guard<std::mutex> q_lock(other->mutex);
            for (auto& item : other->pending) {
                all_items.emplace_back(other, item);
            }
            other->pending.clear();
        }
    }

    while (!all_items.empty()) {
        std::stable_sort(all_items.begin(), all_items.end(), [](const auto& a, const auto& b) {
            const int32_t pa = a.second.effective_priority + static_cast<int32_t>(a.second.age);
            const int32_t pb = b.second.effective_priority + static_cast<int32_t>(b.second.age);
            if (pa != pb)
                return pa > pb;
            return a.second.seq < b.second.seq;
        });

        /* Select a bounded wave within max_inflight_bytes; preserve per-queue barrier ordering. */
        std::vector<std::pair<std::shared_ptr<DStorageQueue>, QueueItem>> wave;
        std::vector<std::pair<std::shared_ptr<DStorageQueue>, QueueItem>> deferred;
        std::unordered_set<const DStorageQueue*> deferred_queues;
        uint64_t inflight = 0;
        for (auto& entry : all_items) {
            const uint64_t cost = (entry.second.kind == QueueItemKind::Request)
                                      ? std::max<uint64_t>(entry.second.req.file_size, entry.second.req.dst_size)
                                      : 0u;
            const bool queue_deferred = deferred_queues.count(entry.first.get()) != 0u;
            if (!queue_deferred && (wave.empty() || inflight + cost <= f->max_inflight_bytes)) {
                inflight += cost;
                wave.push_back(std::move(entry));
            } else {
                deferred_queues.insert(entry.first.get());
                entry.second.age += 1u;
                deferred.push_back(std::move(entry));
            }
        }
        all_items.swap(deferred);

        for (size_t i = 0; i < wave.size();) {
            if (wave[i].second.canceled) {
                ++i;
                continue;
            }
            /* Dispatch consecutive same-priority Zlib CPU requests in parallel on the worker pool. */
            if (wave[i].second.kind == QueueItemKind::Request &&
                wave[i].second.req.compression == KRAIT_DSTORAGE_COMPRESSION_ZLIB &&
                wave[i].second.req.dst_buffer != nullptr && wave[i].second.req.dst_resource == nullptr) {
                const int32_t prio = wave[i].second.effective_priority;
                size_t j = i + 1;
                while (j < wave.size() && !wave[j].second.canceled && wave[j].second.kind == QueueItemKind::Request &&
                       wave[j].second.effective_priority == prio &&
                       wave[j].second.req.compression == KRAIT_DSTORAGE_COMPRESSION_ZLIB &&
                       wave[j].second.req.dst_buffer != nullptr && wave[j].second.req.dst_resource == nullptr) {
                    ++j;
                }
                const size_t batch_len = j - i;
                if (batch_len >= 2) {
                    struct BatchLatch {
                        std::mutex mu;
                        std::condition_variable cv;
                        size_t remaining = 0;
                    };
                    auto latch = std::make_shared<BatchLatch>();
                    latch->remaining = batch_len;
                    g_last_parallel_batch_size.store(static_cast<uint32_t>(batch_len), std::memory_order_relaxed);
                    for (size_t k = i; k < j; ++k) {
                        std::shared_ptr<DStorageQueue> owner = wave[k].first;
                        QueueItem item_copy = wave[k].second;
                        f->workers.Enqueue([f, owner, item_copy, latch]() {
                            ExecuteSingleRequest(f, owner.get(), item_copy.req);
                            std::lock_guard<std::mutex> llock(latch->mu);
                            if (--latch->remaining == 0u) {
                                latch->cv.notify_all();
                            }
                        });
                    }
                    {
                        std::unique_lock<std::mutex> llock(latch->mu);
                        latch->cv.wait(llock, [&latch]() { return latch->remaining == 0u; });
                    }
                    std::lock_guard<std::mutex> lock(g_order_mu);
                    for (size_t k = i; k < j; ++k) {
                        g_exec_order.push_back(wave[k].second.req.cancellation_tag);
                    }
                    i = j;
                    continue;
                }
            }

            auto& [owner, item] = wave[i];
            if (item.kind == QueueItemKind::Request) {
                ExecuteSingleRequest(f, owner.get(), item.req);
                std::lock_guard<std::mutex> lock(g_order_mu);
                g_exec_order.push_back(item.req.cancellation_tag);
            } else if (item.kind == QueueItemKind::Status && item.status_arr) {
                if (item.status_idx < item.status_arr->completed.size()) {
                    std::lock_guard<std::mutex> ql(owner->mutex);
                    item.status_arr->results[item.status_idx].store(owner->last_status, std::memory_order_release);
                    item.status_arr->completed[item.status_idx].store(1, std::memory_order_release);
                    owner->last_status = KRAIT_STATUS_SUCCESS;
                }
            } else if (item.kind == QueueItemKind::Signal && item.fence) {
                item.fence->MarkCompleted(item.fence_val);
            }
            ++i;
        }
    }
}

namespace {

constexpr uint8_t kGDeflateMagic0 = 0x04u;
constexpr uint8_t kGDeflateMagic1 = 0xFBu;
constexpr size_t kGDeflateTileSize = 64u * 1024u;

struct DStorageCodec {
    uint32_t format = KRAIT_DSTORAGE_COMPRESSION_NONE;
    uint32_t num_threads = 1u;
};

std::mutex g_config_mu;
KraitDStorageConfiguration g_dstorage_config{};

void AppendU16Le(std::vector<uint8_t>& out, uint16_t v) {
    out.push_back(static_cast<uint8_t>(v & 0xFFu));
    out.push_back(static_cast<uint8_t>((v >> 8) & 0xFFu));
}

void AppendU32Le(std::vector<uint8_t>& out, uint32_t v) {
    out.push_back(static_cast<uint8_t>(v & 0xFFu));
    out.push_back(static_cast<uint8_t>((v >> 8) & 0xFFu));
    out.push_back(static_cast<uint8_t>((v >> 16) & 0xFFu));
    out.push_back(static_cast<uint8_t>((v >> 24) & 0xFFu));
}

uint16_t ReadU16Le(const uint8_t* p) {
    return static_cast<uint16_t>(p[0]) | (static_cast<uint16_t>(p[1]) << 8);
}

uint32_t ReadU32Le(const uint8_t* p) {
    return static_cast<uint32_t>(p[0]) | (static_cast<uint32_t>(p[1]) << 8) | (static_cast<uint32_t>(p[2]) << 16) |
           (static_cast<uint32_t>(p[3]) << 24);
}

bool RawDeflateTile(const uint8_t* src, size_t src_len, std::vector<uint8_t>& out) {
    z_stream zs{};
    if (deflateInit2(&zs, Z_DEFAULT_COMPRESSION, Z_DEFLATED, -MAX_WBITS, 8, Z_DEFAULT_STRATEGY) != Z_OK) {
        return false;
    }
    const uLong bound = deflateBound(&zs, static_cast<uLong>(src_len));
    out.resize(bound);
    zs.next_in = const_cast<Bytef*>(src);
    zs.avail_in = static_cast<uInt>(src_len);
    zs.next_out = out.data();
    zs.avail_out = static_cast<uInt>(out.size());
    const int rc = deflate(&zs, Z_FINISH);
    out.resize(zs.total_out);
    deflateEnd(&zs);
    return rc == Z_STREAM_END;
}

bool RawInflateTile(const uint8_t* src, size_t src_len, uint8_t* dst, size_t dst_len) {
    if (src_len > UINT32_MAX || dst_len > UINT32_MAX) {
        return false;
    }
    z_stream zs{};
    if (inflateInit2(&zs, -MAX_WBITS) != Z_OK) {
        return false;
    }
    zs.next_in = const_cast<Bytef*>(src);
    zs.avail_in = static_cast<uInt>(src_len);
    zs.next_out = dst;
    zs.avail_out = static_cast<uInt>(dst_len);
    const int rc = inflate(&zs, Z_FINISH);
    const uLong produced = zs.total_out;
    inflateEnd(&zs);
    return rc == Z_STREAM_END && produced == dst_len;
}

} // namespace

bool DStorageGDeflateCompress(const uint8_t* src, size_t src_len, std::vector<uint8_t>& out) {
    out.clear();
    if (src_len > 0 && !src) {
        return false;
    }
    const size_t num_tiles = src_len == 0 ? 1u : (src_len + kGDeflateTileSize - 1u) / kGDeflateTileSize;
    if (num_tiles > 0xFFFFu) {
        return false;
    }
    const size_t rem = src_len % kGDeflateTileSize;
    const uint32_t last_tile_size = src_len == 0 ? 0u : static_cast<uint32_t>(rem == 0 ? kGDeflateTileSize : rem);

    std::vector<std::vector<uint8_t>> tiles(num_tiles);
    for (size_t i = 0; i < num_tiles; ++i) {
        const size_t off = i * kGDeflateTileSize;
        const size_t len = src_len == 0 ? 0u : std::min(kGDeflateTileSize, src_len - off);
        if (!RawDeflateTile(src + off, len, tiles[i])) {
            return false;
        }
    }

    const size_t header_bytes = 8u + num_tiles * 4u;
    out.reserve(header_bytes + src_len);
    out.push_back(kGDeflateMagic0);
    out.push_back(kGDeflateMagic1);
    AppendU16Le(out, static_cast<uint16_t>(num_tiles));
    AppendU32Le(out, last_tile_size & 0x3FFFFu);

    uint32_t rel_off = 0u;
    for (size_t i = 0; i < num_tiles; ++i) {
        AppendU32Le(out, rel_off);
        if (tiles[i].size() > UINT32_MAX - rel_off) {
            out.clear();
            return false;
        }
        rel_off += static_cast<uint32_t>(tiles[i].size());
    }
    for (const auto& t : tiles) {
        out.insert(out.end(), t.begin(), t.end());
    }
    return true;
}

bool DStorageGDeflateDecompress(const uint8_t* src, size_t src_len, uint8_t* dst, size_t dst_len) {
    if (!src || src_len < 12u || (dst_len > 0 && !dst)) {
        return false;
    }
    if (src[0] != kGDeflateMagic0 || src[1] != kGDeflateMagic1) {
        return false;
    }
    const size_t num_tiles = ReadU16Le(src + 2);
    if (num_tiles == 0) {
        return false;
    }
    const uint32_t last_tile_size = ReadU32Le(src + 4) & 0x3FFFFu;
    if (last_tile_size > kGDeflateTileSize) {
        return false;
    }
    const size_t header_bytes = 8u + num_tiles * 4u;
    if (src_len < header_bytes) {
        return false;
    }
    const size_t expected_len = (num_tiles - 1u) * kGDeflateTileSize + static_cast<size_t>(last_tile_size);
    if (expected_len > dst_len) {
        return false;
    }

    const size_t payload_size = src_len - header_bytes;
    if (payload_size > UINT32_MAX) {
        return false;
    }
    const uint8_t* payload = src + header_bytes;
    std::vector<uint32_t> offsets(num_tiles + 1u);
    for (size_t i = 0; i < num_tiles; ++i) {
        offsets[i] = ReadU32Le(src + 8u + i * 4u);
        if (offsets[i] > payload_size || (i > 0 && offsets[i] < offsets[i - 1])) {
            return false;
        }
    }
    offsets[num_tiles] = static_cast<uint32_t>(payload_size);
    if (offsets[num_tiles] < offsets[num_tiles - 1]) {
        return false;
    }

    std::atomic<bool> all_ok{true};
    auto decode_tile = [&](size_t idx) {
        const size_t c_off = offsets[idx];
        const size_t c_len = offsets[idx + 1] - c_off;
        const size_t d_off = idx * kGDeflateTileSize;
        const size_t d_len = (idx + 1u == num_tiles) ? static_cast<size_t>(last_tile_size) : kGDeflateTileSize;
        if (!RawInflateTile(payload + c_off, c_len, dst + d_off, d_len)) {
            all_ok.store(false, std::memory_order_release);
        }
    };

    if (num_tiles == 1u) {
        decode_tile(0u);
    } else {
        std::vector<std::thread> threads;
        const size_t worker_count = std::min<size_t>(num_tiles, 4u);
        threads.reserve(worker_count);
        for (size_t w = 0; w < worker_count; ++w) {
            threads.emplace_back([w, worker_count, num_tiles, &decode_tile]() {
                for (size_t t = w; t < num_tiles; t += worker_count) {
                    decode_tile(t);
                }
            });
        }
        for (auto& th : threads) {
            if (th.joinable()) {
                th.join();
            }
        }
    }
    return all_ok.load(std::memory_order_acquire);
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

KRAIT_MS_ABI int32_t DStorageSetConfiguration(const struct KraitDStorageConfiguration* config) {
    if (!config)
        return KRAIT_STATUS_INVALID_PARAMETER;
    std::lock_guard<std::mutex> lock(krait::g_config_mu);
    krait::g_dstorage_config = *config;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t DStorageSetConfiguration1(const struct KraitDStorageConfiguration* config) {
    return DStorageSetConfiguration(config);
}

KRAIT_MS_ABI int32_t DStorageCreateCompressionCodec(uint32_t compression_format, uint32_t num_threads,
                                                    KraitDStorageCodecHandle* out_codec) {
    if (!out_codec)
        return KRAIT_STATUS_INVALID_PARAMETER;
    if (compression_format != KRAIT_DSTORAGE_COMPRESSION_NONE &&
        compression_format != KRAIT_DSTORAGE_COMPRESSION_ZLIB &&
        compression_format != KRAIT_DSTORAGE_COMPRESSION_GDEFLATE) {
        return KRAIT_STATUS_NOT_SUPPORTED;
    }
    auto* codec = new krait::DStorageCodec();
    codec->format = compression_format;
    codec->num_threads = num_threads == 0 ? 1u : num_threads;
    *out_codec = codec;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void DStorageReleaseCodec(KraitDStorageCodecHandle codec) {
    delete static_cast<krait::DStorageCodec*>(codec);
}

KRAIT_MS_ABI uint64_t DStorageCodecCompressBufferBound(KraitDStorageCodecHandle codec, uint64_t uncompressed_size) {
    auto* c = static_cast<krait::DStorageCodec*>(codec);
    if (!c)
        return 0;
    if (c->format == KRAIT_DSTORAGE_COMPRESSION_GDEFLATE) {
        if (uncompressed_size > UINT64_MAX - (krait::kGDeflateTileSize - 1u)) {
            return 0;
        }
        const uint64_t tiles = uncompressed_size == 0
                                   ? 1u
                                   : (uncompressed_size + krait::kGDeflateTileSize - 1u) / krait::kGDeflateTileSize;
        if (tiles > 0xFFFFu) {
            return 0;
        }
        const uint64_t overhead = 8u + tiles * (4u + 64u);
        if (uncompressed_size > UINT64_MAX - overhead) {
            return 0;
        }
        return uncompressed_size + overhead;
    }
    if (c->format == KRAIT_DSTORAGE_COMPRESSION_ZLIB) {
        if (uncompressed_size > static_cast<uint64_t>(UINT32_MAX)) {
            return 0;
        }
        return static_cast<uint64_t>(compressBound(static_cast<uLong>(uncompressed_size)));
    }
    return uncompressed_size;
}

KRAIT_MS_ABI int32_t DStorageCodecCompressBuffer(KraitDStorageCodecHandle codec, const void* src, uint64_t src_size,
                                                 void* dst, uint64_t dst_size, uint64_t* out_size) {
    auto* c = static_cast<krait::DStorageCodec*>(codec);
    if (!c || (src_size > 0 && !src) || !dst || !out_size)
        return KRAIT_STATUS_INVALID_PARAMETER;
    if (c->format == KRAIT_DSTORAGE_COMPRESSION_NONE) {
        if (dst_size < src_size)
            return KRAIT_STATUS_INVALID_PARAMETER;
        if (src_size > 0)
            std::memcpy(dst, src, static_cast<size_t>(src_size));
        *out_size = src_size;
        return KRAIT_STATUS_SUCCESS;
    }
    std::vector<uint8_t> tmp;
    const bool ok =
        (c->format == KRAIT_DSTORAGE_COMPRESSION_GDEFLATE)
            ? krait::DStorageGDeflateCompress(static_cast<const uint8_t*>(src), static_cast<size_t>(src_size), tmp)
            : krait::DStorageZlibCompress(static_cast<const uint8_t*>(src), static_cast<size_t>(src_size), tmp);
    if (!ok || tmp.size() > dst_size)
        return KRAIT_STATUS_INVALID_PARAMETER;
    std::memcpy(dst, tmp.data(), tmp.size());
    *out_size = static_cast<uint64_t>(tmp.size());
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t DStorageCodecDecompressBuffer(KraitDStorageCodecHandle codec, const void* src, uint64_t src_size,
                                                   void* dst, uint64_t dst_size, uint64_t* out_size) {
    auto* c = static_cast<krait::DStorageCodec*>(codec);
    if (!c || !src || (dst_size > 0 && !dst) || !out_size)
        return KRAIT_STATUS_INVALID_PARAMETER;
    if (c->format == KRAIT_DSTORAGE_COMPRESSION_NONE) {
        if (dst_size < src_size)
            return KRAIT_STATUS_INVALID_PARAMETER;
        if (src_size > 0)
            std::memcpy(dst, src, static_cast<size_t>(src_size));
        *out_size = src_size;
        return KRAIT_STATUS_SUCCESS;
    }
    if (c->format == KRAIT_DSTORAGE_COMPRESSION_GDEFLATE) {
        if (!src || src_size < 12u || (dst_size > 0 && !dst)) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        const size_t num_tiles = krait::ReadU16Le(static_cast<const uint8_t*>(src) + 2);
        const uint32_t last_tile_size = krait::ReadU32Le(static_cast<const uint8_t*>(src) + 4) & 0x3FFFFu;
        if (num_tiles == 0) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        const uint64_t expected_len =
            (num_tiles - 1u) * krait::kGDeflateTileSize + static_cast<uint64_t>(last_tile_size);
        if (!krait::DStorageGDeflateDecompress(static_cast<const uint8_t*>(src), static_cast<size_t>(src_size),
                                               static_cast<uint8_t*>(dst), static_cast<size_t>(dst_size))) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        *out_size = expected_len;
        return KRAIT_STATUS_SUCCESS;
    }
    const bool ok = krait::DStorageZlibDecompress(static_cast<const uint8_t*>(src), static_cast<size_t>(src_size),
                                                  static_cast<uint8_t*>(dst), static_cast<size_t>(dst_size));
    if (!ok)
        return KRAIT_STATUS_INVALID_PARAMETER;
    *out_size = dst_size;
    return KRAIT_STATUS_SUCCESS;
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
    krait::ReleaseFileRef(static_cast<krait::DStorageFile*>(file));
}

KRAIT_MS_ABI int32_t DStorageCreateQueue(KraitDStorageFactoryHandle factory, int32_t priority,
                                         KraitD3D12DeviceXHandle device, KraitDStorageQueueHandle* out_queue) {
    if (!factory || !out_queue)
        return KRAIT_STATUS_INVALID_PARAMETER;
    auto* f = static_cast<krait::DStorageFactory*>(factory);
    auto q = std::make_shared<krait::DStorageQueue>();
    q->factory = f;
    q->priority = priority;
    q->device = static_cast<krait::D3D12DeviceXProxy*>(device);
    auto* raw = q.get();
    {
        std::lock_guard<std::mutex> lock(f->scheduler_mu);
        f->queues.push_back(std::move(q));
    }
    *out_queue = raw;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void DStorageReleaseQueue(KraitDStorageQueueHandle queue) {
    auto* q = static_cast<krait::DStorageQueue*>(queue);
    if (!q || !q->factory)
        return;
    std::shared_ptr<krait::DStorageQueue> held;
    {
        std::lock_guard<std::mutex> lock(q->factory->scheduler_mu);
        auto& qs = q->factory->queues;
        for (auto it = qs.begin(); it != qs.end(); ++it) {
            if (it->get() == q) {
                held = std::move(*it);
                qs.erase(it);
                break;
            }
        }
    }
    held.reset();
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
    krait::ReleaseStatusRef(static_cast<krait::DStorageStatusArray*>(status));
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
    item.file_ref = krait::RetainFileRef(static_cast<krait::DStorageFile*>(request->file));
    item.dst_res_ref = krait::RetainResourceRef(static_cast<krait::D3D12ResourceXProxy*>(request->dst_resource));
    std::lock_guard<std::mutex> lock(q->mutex);
    q->pending.push_back(std::move(item));
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t DStorageEnqueueStatus(KraitDStorageQueueHandle queue, KraitDStorageStatusArrayHandle status,
                                           uint32_t index) {
    if (!queue || !status)
        return KRAIT_STATUS_INVALID_PARAMETER;
    auto* sa = static_cast<krait::DStorageStatusArray*>(status);
    if (index >= sa->completed.size()) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* q = static_cast<krait::DStorageQueue*>(queue);
    krait::QueueItem item{};
    item.kind = krait::QueueItemKind::Status;
    item.effective_priority = q->priority;
    item.seq = q->factory->next_seq.fetch_add(1, std::memory_order_relaxed);
    item.status_arr = krait::RetainStatusRef(sa);
    item.status_idx = index;
    std::lock_guard<std::mutex> lock(q->mutex);
    q->pending.push_back(std::move(item));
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
    item.fence = krait::RetainFenceRef(static_cast<krait::D3D12FenceXProxy*>(fence));
    item.fence_val = value;
    std::lock_guard<std::mutex> lock(q->mutex);
    q->pending.push_back(std::move(item));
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
    krait::SubmitQueueImpl(static_cast<krait::DStorageQueue*>(queue));
}

KRAIT_MS_ABI void DStorageRetrieveErrorRecord(KraitDStorageQueueHandle queue,
                                              struct KraitDStorageErrorRecord* out_record) {
    if (!queue || !out_record)
        return;
    auto* q = static_cast<krait::DStorageQueue*>(queue);
    std::lock_guard<std::mutex> lock(q->mutex);
    *out_record = q->last_error;
    q->last_error = {};
    q->last_status = KRAIT_STATUS_SUCCESS;
}

} // extern "C"
