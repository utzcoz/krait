// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_DSTORAGE_XS_HPP
#define KRAIT_DSTORAGE_XS_HPP

#include <cstdint>
#include <mutex>
#include <string>
#include <vector>

#include "krait/bcpack_codec.hpp"
#include "krait/d3d12_xs.hpp"
#include "krait_pe_abi.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef void* KraitDStorageFactoryHandle;
typedef void* KraitDStorageFileHandle;
typedef void* KraitDStorageQueueHandle;
typedef void* KraitDStorageStatusArrayHandle;
typedef void* KraitDStorageCodecHandle;

enum KraitDStoragePriority : int32_t {
    KRAIT_DSTORAGE_PRIORITY_SCRATCH = -2,
    KRAIT_DSTORAGE_PRIORITY_LOW = -1,
    KRAIT_DSTORAGE_PRIORITY_NORMAL = 0,
    KRAIT_DSTORAGE_PRIORITY_HIGH = 1,
    KRAIT_DSTORAGE_PRIORITY_REALTIME = 2,
};

enum KraitDStorageCompression : uint32_t {
    KRAIT_DSTORAGE_COMPRESSION_NONE = 0,
    KRAIT_DSTORAGE_COMPRESSION_ZLIB = 1,
    KRAIT_DSTORAGE_COMPRESSION_BCPACK = 2,
    KRAIT_DSTORAGE_COMPRESSION_GDEFLATE = 3,
};

struct KraitDStorageConfiguration {
    uint32_t num_submit_threads;
    uint32_t num_builtin_cpu_decompression_threads;
    uint32_t force_mapping_layer;
    uint32_t disable_bypass_io;
    uint32_t disable_telemetry;
    uint32_t disable_gpu_decompression_metacommand;
    uint32_t disable_gpu_decompression;
};

struct KraitDStorageRequest {
    KraitDStorageFileHandle file;
    uint64_t file_offset;
    uint32_t file_size;
    uint32_t compression;
    void* dst_buffer;
    uint32_t dst_size;
    uint32_t detile_swizzle_mode; /* Non-zero enables addrlib GFX10.3 detiling after BCPack. */
    uint32_t tex_width;
    uint32_t tex_height;
    uint32_t tex_format;
    uint32_t reserved;
    uint64_t cancellation_tag;
    KraitD3D12ResourceXHandle dst_resource;
    uint64_t dst_offset;
};

struct KraitDStorageErrorRecord {
    int32_t status_code;
    uint32_t failed_count;
    uint64_t last_cancellation_tag;
    char message[128];
};

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageGetFactory(KraitDStorageFactoryHandle* out_factory);
KRAIT_DLLEXPORT KRAIT_MS_ABI void DStorageReleaseFactory(KraitDStorageFactoryHandle factory);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageSetConfiguration(const struct KraitDStorageConfiguration* config);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageSetConfiguration1(const struct KraitDStorageConfiguration* config);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageCreateCompressionCodec(uint32_t compression_format, uint32_t num_threads,
                                                                    KraitDStorageCodecHandle* out_codec);
KRAIT_DLLEXPORT KRAIT_MS_ABI void DStorageReleaseCodec(KraitDStorageCodecHandle codec);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint64_t DStorageCodecCompressBufferBound(KraitDStorageCodecHandle codec,
                                                                       uint64_t uncompressed_size);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageCodecCompressBuffer(KraitDStorageCodecHandle codec, const void* src,
                                                                 uint64_t src_size, void* dst, uint64_t dst_size,
                                                                 uint64_t* out_size);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageCodecDecompressBuffer(KraitDStorageCodecHandle codec, const void* src,
                                                                   uint64_t src_size, void* dst, uint64_t dst_size,
                                                                   uint64_t* out_size);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageSetStagingBufferSize(KraitDStorageFactoryHandle factory,
                                                                  uint32_t size_bytes);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageOpenFile(KraitDStorageFactoryHandle factory, const char* path,
                                                      KraitDStorageFileHandle* out_file);
KRAIT_DLLEXPORT KRAIT_MS_ABI void DStorageCloseFile(KraitDStorageFileHandle file);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageCreateQueue(KraitDStorageFactoryHandle factory, int32_t priority,
                                                         KraitD3D12DeviceXHandle device,
                                                         KraitDStorageQueueHandle* out_queue);
KRAIT_DLLEXPORT KRAIT_MS_ABI void DStorageReleaseQueue(KraitDStorageQueueHandle queue);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageCreateStatusArray(KraitDStorageFactoryHandle factory, uint32_t capacity,
                                                               KraitDStorageStatusArrayHandle* out_status);
KRAIT_DLLEXPORT KRAIT_MS_ABI void DStorageReleaseStatusArray(KraitDStorageStatusArrayHandle status);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageIsComplete(KraitDStorageStatusArrayHandle status, uint32_t index);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageGetHResult(KraitDStorageStatusArrayHandle status, uint32_t index);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageEnqueueRequest(KraitDStorageQueueHandle queue,
                                                            const struct KraitDStorageRequest* request);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageEnqueueStatus(KraitDStorageQueueHandle queue,
                                                           KraitDStorageStatusArrayHandle status, uint32_t index);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t DStorageEnqueueSignal(KraitDStorageQueueHandle queue, KraitD3D12FenceXHandle fence,
                                                           uint64_t value);
KRAIT_DLLEXPORT KRAIT_MS_ABI void DStorageCancelRequestsWithTag(KraitDStorageQueueHandle queue, uint64_t mask,
                                                                uint64_t value);
KRAIT_DLLEXPORT KRAIT_MS_ABI void DStorageSubmit(KraitDStorageQueueHandle queue);
KRAIT_DLLEXPORT KRAIT_MS_ABI void DStorageRetrieveErrorRecord(KraitDStorageQueueHandle queue,
                                                              struct KraitDStorageErrorRecord* out_record);

#ifdef __cplusplus
}

namespace krait {

class IoUringBackend {
  public:
    IoUringBackend();
    ~IoUringBackend();

    IoUringBackend(const IoUringBackend&) = delete;
    IoUringBackend& operator=(const IoUringBackend&) = delete;
    IoUringBackend(IoUringBackend&&) = delete;
    IoUringBackend& operator=(IoUringBackend&&) = delete;

    bool UsingIoUring() const { return ring_fd_ >= 0; }
    bool HasFixedBuffers() const { return fixed_buffers_registered_; }
    bool LastReadUsedFixedBuffers() const;
    bool ReadAt(int fd, int direct_fd, uint64_t offset, void* dst, size_t size, bool& out_used_direct,
                std::string& error);

  private:
    static constexpr uint32_t kFixedBufferCount = 4u;
    static constexpr size_t kFixedBufferSize = 256u * 1024u;

    bool InitRing(uint32_t entries);
    void ShutdownRing();
    void ShutdownRingUnlocked();

    std::mutex ring_mu_;
    uint64_t next_user_data_ = 1u;
    int ring_fd_ = -1;
    void* sq_ring_ = nullptr;
    size_t sq_ring_sz_ = 0;
    void* cq_ring_ = nullptr;
    size_t cq_ring_sz_ = 0;
    void* sqes_ = nullptr;
    size_t sqes_sz_ = 0;
    uint32_t sq_entries_ = 0;
    uint32_t off_sq_head_ = 0;
    uint32_t off_sq_tail_ = 0;
    uint32_t off_sq_mask_ = 0;
    uint32_t off_sq_array_ = 0;
    uint32_t off_cq_head_ = 0;
    uint32_t off_cq_tail_ = 0;
    uint32_t off_cq_mask_ = 0;
    uint32_t off_cq_cqes_ = 0;
    void* fixed_bufs_[kFixedBufferCount]{};
    bool fixed_buffers_registered_ = false;
};

/* Helpers for direct testing of scheduling and zlib/GDeflate/BCPack codecs. */
bool DStorageZlibCompress(const uint8_t* src, size_t src_len, std::vector<uint8_t>& out);
bool DStorageZlibDecompress(const uint8_t* src, size_t src_len, uint8_t* dst, size_t dst_len);
bool DStorageGDeflateCompress(const uint8_t* src, size_t src_len, std::vector<uint8_t>& out);
bool DStorageGDeflateDecompress(const uint8_t* src, size_t src_len, uint8_t* dst, size_t dst_len);
void DStorageResetExecutionOrder();
std::vector<uint64_t> DStorageGetExecutionOrder();
bool DStorageLastReadUsedIoUring();
bool DStorageLastReadUsedFixedBuffers();
uint32_t DStorageLastParallelBatchSize();

} // namespace krait
#endif

#endif // KRAIT_DSTORAGE_XS_HPP
