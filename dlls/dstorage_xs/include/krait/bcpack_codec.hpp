// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_BCPACK_CODEC_HPP
#define KRAIT_BCPACK_CODEC_HPP

#include <cstddef>
#include <cstdint>
#include <mutex>
#include <string>
#include <vector>

#include <vulkan/vulkan.h>

#include "krait/xg_xs.hpp"

namespace krait {

struct BcpackHeader {
    char magic[4];      /* "BCPK" */
    uint32_t version;   /* 1 */
    uint32_t xg_format; /* BC1/BC3/BC4/BC5/BC6H/BC7 */
    uint32_t width;
    uint32_t height;
    uint32_t block_bytes;
    uint32_t raw_size;
    uint32_t stream_count;
};

struct BcpackStreamEntry {
    uint32_t out_offset;
    uint32_t out_len;
    uint32_t data_offset;
    uint32_t data_len;
    uint32_t initial_state;
};

bool BcpackEncode(uint32_t xg_format, uint32_t width, uint32_t height, const uint8_t* raw_bc_blocks, size_t raw_size,
                  std::vector<uint8_t>& out_packet, std::string& error);

bool BcpackParseHeader(const uint8_t* packet, size_t packet_size, BcpackHeader& out_header);

bool BcpackValidatePacket(const uint8_t* packet, size_t packet_size, BcpackHeader& out_header, std::string& error);

bool BcpackDecodeCpu(const uint8_t* packet, size_t packet_size, std::vector<uint8_t>& out_raw_blocks,
                     std::string& error);

class BcpackGpuDecoder {
  public:
    BcpackGpuDecoder() = default;
    ~BcpackGpuDecoder();

    BcpackGpuDecoder(const BcpackGpuDecoder&) = delete;
    BcpackGpuDecoder& operator=(const BcpackGpuDecoder&) = delete;

    bool Initialize(VkDevice device);
    void Shutdown();
    bool IsReady() const { return pipeline_ != VK_NULL_HANDLE; }

    bool RecordDecode(VkCommandBuffer cmd, VkBuffer src_packet_buf, uint64_t src_offset, uint64_t src_size,
                      VkBuffer dst_raw_buf, uint64_t dst_offset, uint64_t dst_size, const BcpackHeader& header);

  private:
    bool AllocateDescriptorSetLocked(VkDescriptorSet& out_set);

    std::mutex mu_;
    VkDevice device_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout dsl_ = VK_NULL_HANDLE;
    VkPipelineLayout pipeline_layout_ = VK_NULL_HANDLE;
    VkPipeline pipeline_ = VK_NULL_HANDLE;
    std::vector<VkDescriptorPool> pools_;
};

} // namespace krait

#endif // KRAIT_BCPACK_CODEC_HPP
