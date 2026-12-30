// SPDX-License-Identifier: GPL-3.0-only
#include "krait/bcpack_codec.hpp"

#include <algorithm>
#include <array>
#include <cstdint>
#include <cstring>

#include "bcpack_decode_spv.hpp"

namespace krait {

namespace {

constexpr uint32_t kRansScaleBits = 12u;
constexpr uint32_t kRansScale = 1u << kRansScaleBits; /* 4096 */
constexpr uint32_t kRansL = 1u << 23;
constexpr uint32_t kMaxStreams = 64u;

uint32_t ReadU32(const uint8_t* p) {
    uint32_t v = 0;
    std::memcpy(&v, p, 4);
    return v;
}

void WriteU32(std::vector<uint8_t>& out, uint32_t v) {
    const uint8_t* b = reinterpret_cast<const uint8_t*>(&v);
    out.insert(out.end(), b, b + 4);
}

void WriteU16(std::vector<uint8_t>& out, uint16_t v) {
    out.push_back(static_cast<uint8_t>(v & 0xFFu));
    out.push_back(static_cast<uint8_t>((v >> 8) & 0xFFu));
}

bool IsSupportedBcFormat(uint32_t xg_fmt, uint32_t& out_block_bytes) {
    switch (xg_fmt) {
    case KRAIT_XG_FMT_BC1_UNORM:
    case KRAIT_XG_FMT_BC4_UNORM:
        out_block_bytes = 8u;
        return true;
    case KRAIT_XG_FMT_BC3_UNORM:
    case KRAIT_XG_FMT_BC5_UNORM:
    case KRAIT_XG_FMT_BC6H_UF16:
    case KRAIT_XG_FMT_BC7_UNORM:
        out_block_bytes = 16u;
        return true;
    default:
        return false;
    }
}

/* Normalize raw 256-symbol histogram to sum exactly to 4096 (nonzero for present symbols). */
void BuildNormalizedFreqs(const uint8_t* data, size_t size, std::array<uint16_t, 256>& freqs,
                          std::array<uint16_t, 256>& cum) {
    std::array<uint64_t, 256> counts{};
    for (size_t i = 0; i < size; ++i) {
        counts[data[i]] += 1;
    }
    freqs.fill(0);
    uint32_t total = 0;
    size_t max_sym = 0;
    uint64_t max_count = 0;
    for (size_t s = 0; s < 256; ++s) {
        if (counts[s] == 0)
            continue;
        uint32_t f = static_cast<uint32_t>((counts[s] * kRansScale) / size);
        if (f == 0)
            f = 1;
        freqs[s] = static_cast<uint16_t>(f);
        total += f;
        if (counts[s] > max_count) {
            max_count = counts[s];
            max_sym = s;
        }
    }
    while (total > kRansScale) {
        bool reduced = false;
        for (size_t s = 0; s < 256 && total > kRansScale; ++s) {
            if (freqs[s] > 1) {
                freqs[s] -= 1;
                total -= 1;
                reduced = true;
            }
        }
        if (!reduced)
            break;
    }
    if (total < kRansScale) {
        freqs[max_sym] = static_cast<uint16_t>(freqs[max_sym] + (kRansScale - total));
    }
    uint16_t running = 0;
    for (size_t s = 0; s < 256; ++s) {
        cum[s] = running;
        running = static_cast<uint16_t>(running + freqs[s]);
    }
}

struct BcpackPushConstants {
    uint32_t stream_count;
    uint32_t out_byte_size;
    uint32_t block_bytes;
    uint32_t pad0;
};

} // namespace

bool BcpackEncode(uint32_t xg_format, uint32_t width, uint32_t height, const uint8_t* raw_bc_blocks, size_t raw_size,
                  std::vector<uint8_t>& out_packet, std::string& error) {
    uint32_t block_bytes = 0;
    if (!IsSupportedBcFormat(xg_format, block_bytes)) {
        error = "unsupported BCPack format";
        return false;
    }
    if (!raw_bc_blocks || raw_size == 0 || (raw_size % 4u) != 0u || raw_size > UINT32_MAX) {
        error = "invalid BCPack input buffer size";
        return false;
    }

    std::array<uint16_t, 256> freqs{};
    std::array<uint16_t, 256> cum{};
    BuildNormalizedFreqs(raw_bc_blocks, raw_size, freqs, cum);

    std::array<uint8_t, kRansScale> slot_to_sym{};
    for (size_t s = 0; s < 256; ++s) {
        for (uint16_t j = 0; j < freqs[s]; ++j) {
            slot_to_sym[cum[s] + j] = static_cast<uint8_t>(s);
        }
    }

    const uint32_t total_words = static_cast<uint32_t>(raw_size / 4u);
    const uint32_t stream_count = std::min(kMaxStreams, std::max(1u, total_words));
    const uint32_t words_per_stream = (total_words + stream_count - 1u) / stream_count;

    std::vector<BcpackStreamEntry> entries;
    entries.reserve(stream_count);
    std::vector<std::vector<uint8_t>> stream_bytes(stream_count);

    for (uint32_t sid = 0; sid < stream_count; ++sid) {
        const uint32_t start_word = std::min(total_words, sid * words_per_stream);
        const uint32_t end_word = std::min(total_words, start_word + words_per_stream);
        const uint32_t out_off = start_word * 4u;
        const uint32_t out_len = (end_word > start_word) ? (end_word - start_word) * 4u : 0u;

        uint32_t state = kRansL;
        std::vector<uint8_t> rev;
        /* Encode symbols in reverse order so decoder reads forward. */
        for (uint32_t i = out_len; i > 0; --i) {
            const uint8_t sym = raw_bc_blocks[out_off + i - 1u];
            const uint32_t f = freqs[sym];
            const uint32_t c = cum[sym];
            const uint32_t max_state = ((kRansL >> kRansScaleBits) << 8) * f;
            while (state >= max_state) {
                rev.push_back(static_cast<uint8_t>(state & 0xFFu));
                state >>= 8;
            }
            state = ((state / f) << kRansScaleBits) + (state % f) + c;
        }
        std::reverse(rev.begin(), rev.end());
        stream_bytes[sid] = std::move(rev);
        entries.push_back(BcpackStreamEntry{
            .out_offset = out_off,
            .out_len = out_len,
            .data_offset = 0,
            .data_len = static_cast<uint32_t>(stream_bytes[sid].size()),
            .initial_state = state,
        });
    }

    const uint32_t tables_offset = 32u + stream_count * 20u;
    const uint32_t data_base = tables_offset + 512u + 512u + kRansScale;
    uint32_t cursor = data_base;
    for (uint32_t sid = 0; sid < stream_count; ++sid) {
        entries[sid].data_offset = cursor;
        cursor += entries[sid].data_len;
    }

    out_packet.clear();
    out_packet.reserve(((cursor + 3u) & ~3u));
    out_packet.insert(out_packet.end(), {'B', 'C', 'P', 'K'});
    WriteU32(out_packet, 1u);
    WriteU32(out_packet, xg_format);
    WriteU32(out_packet, width);
    WriteU32(out_packet, height);
    WriteU32(out_packet, block_bytes);
    WriteU32(out_packet, static_cast<uint32_t>(raw_size));
    WriteU32(out_packet, stream_count);

    for (const auto& e : entries) {
        WriteU32(out_packet, e.out_offset);
        WriteU32(out_packet, e.out_len);
        WriteU32(out_packet, e.data_offset);
        WriteU32(out_packet, e.data_len);
        WriteU32(out_packet, e.initial_state);
    }
    for (uint16_t f : freqs) {
        WriteU16(out_packet, f);
    }
    for (uint16_t c : cum) {
        WriteU16(out_packet, c);
    }
    out_packet.insert(out_packet.end(), slot_to_sym.begin(), slot_to_sym.end());
    for (const auto& sb : stream_bytes) {
        out_packet.insert(out_packet.end(), sb.begin(), sb.end());
    }
    while ((out_packet.size() & 3u) != 0u) {
        out_packet.push_back(0u);
    }
    return true;
}

bool BcpackParseHeader(const uint8_t* packet, size_t packet_size, BcpackHeader& out_header) {
    if (!packet || packet_size < 32 || std::memcmp(packet, "BCPK", 4) != 0) {
        return false;
    }
    std::memcpy(out_header.magic, packet, 4);
    out_header.version = ReadU32(packet + 4);
    out_header.xg_format = ReadU32(packet + 8);
    out_header.width = ReadU32(packet + 12);
    out_header.height = ReadU32(packet + 16);
    out_header.block_bytes = ReadU32(packet + 20);
    out_header.raw_size = ReadU32(packet + 24);
    out_header.stream_count = ReadU32(packet + 28);
    return out_header.version == 1u && out_header.stream_count > 0 && out_header.raw_size > 0;
}

bool BcpackDecodeCpu(const uint8_t* packet, size_t packet_size, std::vector<uint8_t>& out_raw_blocks,
                     std::string& error) {
    BcpackHeader hdr{};
    if (!BcpackParseHeader(packet, packet_size, hdr) || hdr.stream_count > kMaxStreams) {
        error = "invalid BCPack header";
        return false;
    }
    const size_t tables_base = 32u + static_cast<size_t>(hdr.stream_count) * 20u;
    const size_t min_size = tables_base + 512u + 512u + kRansScale;
    if (packet_size < min_size) {
        error = "truncated BCPack tables";
        return false;
    }

    std::array<uint16_t, 256> freqs{};
    std::array<uint16_t, 256> cum{};
    std::memcpy(freqs.data(), packet + tables_base, 512u);
    std::memcpy(cum.data(), packet + tables_base + 512u, 512u);
    const uint8_t* slot_to_sym = packet + tables_base + 1024u;

    out_raw_blocks.assign(hdr.raw_size, 0u);
    for (uint32_t sid = 0; sid < hdr.stream_count; ++sid) {
        const uint8_t* e = packet + 32u + static_cast<size_t>(sid) * 20u;
        const uint32_t out_off = ReadU32(e + 0);
        const uint32_t out_len = ReadU32(e + 4);
        const uint32_t data_off = ReadU32(e + 8);
        const uint32_t data_len = ReadU32(e + 12);
        uint32_t state = ReadU32(e + 16);

        if (static_cast<uint64_t>(out_off) + static_cast<uint64_t>(out_len) > hdr.raw_size ||
            static_cast<uint64_t>(data_off) + static_cast<uint64_t>(data_len) > packet_size) {
            error = "BCPack stream out of bounds";
            return false;
        }
        size_t ptr = data_off;
        const size_t data_end = static_cast<size_t>(data_off) + data_len;
        for (uint32_t i = 0; i < out_len; ++i) {
            const uint32_t slot = state & (kRansScale - 1u);
            const uint8_t sym = slot_to_sym[slot];
            const uint32_t f = freqs[sym];
            const uint32_t c = cum[sym];
            state = f * (state >> kRansScaleBits) + slot - c;
            while (state < kRansL && ptr < data_end) {
                state = (state << 8) | packet[ptr++];
            }
            out_raw_blocks[out_off + i] = sym;
        }
    }
    return true;
}

BcpackGpuDecoder::~BcpackGpuDecoder() {
    Shutdown();
}

bool BcpackGpuDecoder::Initialize(VkDevice device) {
    Shutdown();
    device_ = device;
    if (device_ == VK_NULL_HANDLE) {
        return false;
    }

    VkDescriptorSetLayoutBinding bindings[2]{};
    bindings[0] = {0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT, nullptr};
    bindings[1] = {1, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT, nullptr};
    VkDescriptorSetLayoutCreateInfo dsl_ci{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, nullptr, 0, 2,
                                           bindings};
    if (vkCreateDescriptorSetLayout(device_, &dsl_ci, nullptr, &dsl_) != VK_SUCCESS) {
        Shutdown();
        return false;
    }

    VkPushConstantRange pcr{VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(BcpackPushConstants)};
    VkPipelineLayoutCreateInfo pl_ci{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, nullptr, 0, 1, &dsl_, 1, &pcr};
    if (vkCreatePipelineLayout(device_, &pl_ci, nullptr, &pipeline_layout_) != VK_SUCCESS) {
        Shutdown();
        return false;
    }

    VkShaderModuleCreateInfo sm_ci{VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, nullptr, 0, sizeof(kBcpackDecodeSpv),
                                   kBcpackDecodeSpv};
    VkShaderModule mod = VK_NULL_HANDLE;
    if (vkCreateShaderModule(device_, &sm_ci, nullptr, &mod) != VK_SUCCESS) {
        Shutdown();
        return false;
    }
    VkComputePipelineCreateInfo cp_ci{};
    cp_ci.sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO;
    cp_ci.stage.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    cp_ci.stage.stage = VK_SHADER_STAGE_COMPUTE_BIT;
    cp_ci.stage.module = mod;
    cp_ci.stage.pName = "main";
    cp_ci.layout = pipeline_layout_;
    const VkResult res = vkCreateComputePipelines(device_, VK_NULL_HANDLE, 1, &cp_ci, nullptr, &pipeline_);
    vkDestroyShaderModule(device_, mod, nullptr);
    if (res != VK_SUCCESS) {
        Shutdown();
        return false;
    }

    constexpr uint32_t kMaxSets = 64;
    VkDescriptorPoolSize ps{VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, kMaxSets * 2};
    VkDescriptorPoolCreateInfo dp_ci{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, nullptr, 0, kMaxSets, 1, &ps};
    if (vkCreateDescriptorPool(device_, &dp_ci, nullptr, &pool_) != VK_SUCCESS) {
        Shutdown();
        return false;
    }
    std::vector<VkDescriptorSetLayout> layouts(kMaxSets, dsl_);
    sets_.resize(kMaxSets, VK_NULL_HANDLE);
    VkDescriptorSetAllocateInfo ai{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, nullptr, pool_, kMaxSets,
                                   layouts.data()};
    if (vkAllocateDescriptorSets(device_, &ai, sets_.data()) != VK_SUCCESS) {
        Shutdown();
        return false;
    }
    next_set_ = 0;
    return true;
}

void BcpackGpuDecoder::Shutdown() {
    if (device_ != VK_NULL_HANDLE) {
        if (pool_ != VK_NULL_HANDLE)
            vkDestroyDescriptorPool(device_, pool_, nullptr);
        if (pipeline_ != VK_NULL_HANDLE)
            vkDestroyPipeline(device_, pipeline_, nullptr);
        if (pipeline_layout_ != VK_NULL_HANDLE)
            vkDestroyPipelineLayout(device_, pipeline_layout_, nullptr);
        if (dsl_ != VK_NULL_HANDLE)
            vkDestroyDescriptorSetLayout(device_, dsl_, nullptr);
    }
    pool_ = VK_NULL_HANDLE;
    pipeline_ = VK_NULL_HANDLE;
    pipeline_layout_ = VK_NULL_HANDLE;
    dsl_ = VK_NULL_HANDLE;
    sets_.clear();
    next_set_ = 0;
    device_ = VK_NULL_HANDLE;
}

bool BcpackGpuDecoder::RecordDecode(VkCommandBuffer cmd, VkBuffer src_packet_buf, uint64_t src_offset,
                                    uint64_t src_size, VkBuffer dst_raw_buf, uint64_t dst_offset, uint64_t dst_size,
                                    const BcpackHeader& header) {
    if (!IsReady() || header.stream_count == 0) {
        return false;
    }
    VkDescriptorSet set = sets_[next_set_ % sets_.size()];
    next_set_ = (next_set_ + 1u) % sets_.size();

    VkDescriptorBufferInfo s_info{src_packet_buf, src_offset, src_size};
    VkDescriptorBufferInfo d_info{dst_raw_buf, dst_offset, dst_size};
    VkWriteDescriptorSet writes[2]{};
    writes[0] = {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, nullptr, set,     0,      0, 1,
                 VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,      nullptr, &s_info, nullptr};
    writes[1] = {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, nullptr, set,     1,      0, 1,
                 VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,      nullptr, &d_info, nullptr};
    vkUpdateDescriptorSets(device_, 2, writes, 0, nullptr);

    BcpackPushConstants pc{header.stream_count, header.raw_size, header.block_bytes, 0u};
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline_layout_, 0, 1, &set, 0, nullptr);
    vkCmdPushConstants(cmd, pipeline_layout_, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(pc), &pc);
    vkCmdDispatch(cmd, (header.stream_count + 63u) / 64u, 1u, 1u);
    return true;
}

} // namespace krait
