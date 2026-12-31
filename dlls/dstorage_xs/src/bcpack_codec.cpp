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

bool BcpackValidatePacket(const uint8_t* packet, size_t packet_size, BcpackHeader& out_header, std::string& error) {
    if (!BcpackParseHeader(packet, packet_size, out_header) || out_header.stream_count > kMaxStreams) {
        error = "invalid BCPack header";
        return false;
    }
    uint32_t expected_block_bytes = 0u;
    if (!IsSupportedBcFormat(out_header.xg_format, expected_block_bytes) ||
        out_header.block_bytes != expected_block_bytes) {
        error = "unsupported BCPack format or block size";
        return false;
    }
    constexpr uint64_t kMaxRawBytes = 512ull * 1024ull * 1024ull;
    if (out_header.width == 0u || out_header.height == 0u || out_header.raw_size > kMaxRawBytes) {
        error = "invalid BCPack dimensions or raw size";
        return false;
    }
    const uint64_t w_blk = (static_cast<uint64_t>(out_header.width) + 3ull) / 4ull;
    const uint64_t h_blk = (static_cast<uint64_t>(out_header.height) + 3ull) / 4ull;
    const uint64_t max_w = ((w_blk + 127ull) / 128ull) * 128ull;
    const uint64_t max_h = ((h_blk + 127ull) / 128ull) * 128ull;
    if (max_w > UINT64_MAX / max_h || (max_w * max_h) > UINT64_MAX / expected_block_bytes) {
        error = "BCPack surface size overflow";
        return false;
    }
    const uint64_t max_surface_bytes = std::max<uint64_t>(65536ull, max_w * max_h * expected_block_bytes);
    if (out_header.raw_size > max_surface_bytes) {
        error = "BCPack raw size exceeds texture bounds";
        return false;
    }

    const size_t tables_base = 32u + static_cast<size_t>(out_header.stream_count) * 20u;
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

    uint32_t running = 0u;
    for (size_t s = 0; s < 256; ++s) {
        if (cum[s] != running) {
            error = "invalid BCPack cumulative frequency table";
            return false;
        }
        running += freqs[s];
    }
    if (running != kRansScale) {
        error = "invalid BCPack frequency table sum";
        return false;
    }
    for (uint32_t slot = 0; slot < kRansScale; ++slot) {
        const uint8_t sym = slot_to_sym[slot];
        const uint32_t f = freqs[sym];
        const uint32_t c = cum[sym];
        if (f == 0u || slot < c || slot >= c + f) {
            error = "invalid BCPack slot lookup table";
            return false;
        }
    }

    for (uint32_t sid = 0; sid < out_header.stream_count; ++sid) {
        const uint8_t* e = packet + 32u + static_cast<size_t>(sid) * 20u;
        const uint32_t out_off = ReadU32(e + 0);
        const uint32_t out_len = ReadU32(e + 4);
        const uint32_t data_off = ReadU32(e + 8);
        const uint32_t data_len = ReadU32(e + 12);
        if ((out_off & 3u) != 0u ||
            static_cast<uint64_t>(out_off) + static_cast<uint64_t>(out_len) > out_header.raw_size ||
            static_cast<uint64_t>(data_off) + static_cast<uint64_t>(data_len) > packet_size) {
            error = "BCPack stream out of bounds";
            return false;
        }
    }
    return true;
}

bool BcpackDecodeCpu(const uint8_t* packet, size_t packet_size, std::vector<uint8_t>& out_raw_blocks,
                     std::string& error) {
    BcpackHeader hdr{};
    if (!BcpackValidatePacket(packet, packet_size, hdr, error)) {
        return false;
    }
    const size_t tables_base = 32u + static_cast<size_t>(hdr.stream_count) * 20u;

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

    constexpr uint32_t kSetsPerPool = 64u;
    VkDescriptorPoolSize ps{VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, kSetsPerPool * 2u};
    VkDescriptorPoolCreateInfo dp_ci{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, nullptr, 0, kSetsPerPool, 1, &ps};
    VkDescriptorPool pool = VK_NULL_HANDLE;
    if (vkCreateDescriptorPool(device_, &dp_ci, nullptr, &pool) != VK_SUCCESS) {
        Shutdown();
        return false;
    }
    pools_.push_back(pool);
    return true;
}

void BcpackGpuDecoder::Shutdown() {
    std::lock_guard<std::mutex> lock(mu_);
    if (device_ != VK_NULL_HANDLE) {
        for (VkDescriptorPool p : pools_) {
            if (p != VK_NULL_HANDLE)
                vkDestroyDescriptorPool(device_, p, nullptr);
        }
        if (pipeline_ != VK_NULL_HANDLE)
            vkDestroyPipeline(device_, pipeline_, nullptr);
        if (pipeline_layout_ != VK_NULL_HANDLE)
            vkDestroyPipelineLayout(device_, pipeline_layout_, nullptr);
        if (dsl_ != VK_NULL_HANDLE)
            vkDestroyDescriptorSetLayout(device_, dsl_, nullptr);
    }
    pools_.clear();
    pipeline_ = VK_NULL_HANDLE;
    pipeline_layout_ = VK_NULL_HANDLE;
    dsl_ = VK_NULL_HANDLE;
    device_ = VK_NULL_HANDLE;
}

bool BcpackGpuDecoder::AllocateDescriptorSetLocked(VkDescriptorSet& out_set) {
    out_set = VK_NULL_HANDLE;
    if (device_ == VK_NULL_HANDLE || dsl_ == VK_NULL_HANDLE) {
        return false;
    }
    if (!pools_.empty()) {
        VkDescriptorSetAllocateInfo ai{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, nullptr, pools_.back(), 1u,
                                       &dsl_};
        const VkResult rc = vkAllocateDescriptorSets(device_, &ai, &out_set);
        if (rc == VK_SUCCESS) {
            return true;
        }
        if (rc != VK_ERROR_OUT_OF_POOL_MEMORY && rc != VK_ERROR_FRAGMENTED_POOL) {
            return false;
        }
    }
    constexpr uint32_t kSetsPerPool = 64u;
    VkDescriptorPoolSize ps{VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, kSetsPerPool * 2u};
    VkDescriptorPoolCreateInfo dp_ci{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, nullptr, 0, kSetsPerPool, 1, &ps};
    VkDescriptorPool pool = VK_NULL_HANDLE;
    if (vkCreateDescriptorPool(device_, &dp_ci, nullptr, &pool) != VK_SUCCESS) {
        return false;
    }
    pools_.push_back(pool);
    VkDescriptorSetAllocateInfo ai{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, nullptr, pool, 1u, &dsl_};
    return vkAllocateDescriptorSets(device_, &ai, &out_set) == VK_SUCCESS;
}

bool BcpackGpuDecoder::RecordDecode(VkCommandBuffer cmd, VkBuffer src_packet_buf, uint64_t src_offset,
                                    uint64_t src_size, VkBuffer dst_raw_buf, uint64_t dst_offset, uint64_t dst_size,
                                    const BcpackHeader& header) {
    if (!IsReady() || cmd == VK_NULL_HANDLE || src_packet_buf == VK_NULL_HANDLE || dst_raw_buf == VK_NULL_HANDLE ||
        header.stream_count == 0u || header.stream_count > kMaxStreams || header.raw_size == 0u) {
        return false;
    }
    const uint64_t min_src = 32ull + static_cast<uint64_t>(header.stream_count) * 20ull + 512ull + 512ull + kRansScale;
    if (src_size < min_src || dst_size < header.raw_size) {
        return false;
    }
    VkDescriptorSet set = VK_NULL_HANDLE;
    {
        std::lock_guard<std::mutex> lock(mu_);
        if (!AllocateDescriptorSetLocked(set)) {
            return false;
        }
        VkDescriptorBufferInfo s_info{src_packet_buf, src_offset, src_size};
        VkDescriptorBufferInfo d_info{dst_raw_buf, dst_offset, dst_size};
        VkWriteDescriptorSet writes[2]{};
        writes[0] = {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, nullptr, set,     0,      0, 1,
                     VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,      nullptr, &s_info, nullptr};
        writes[1] = {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, nullptr, set,     1,      0, 1,
                     VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,      nullptr, &d_info, nullptr};
        vkUpdateDescriptorSets(device_, 2, writes, 0, nullptr);
    }

    BcpackPushConstants pc{header.stream_count, header.raw_size, header.block_bytes, 0u};
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline_layout_, 0, 1, &set, 0, nullptr);
    vkCmdPushConstants(cmd, pipeline_layout_, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(pc), &pc);
    vkCmdDispatch(cmd, (header.stream_count + 63u) / 64u, 1u, 1u);
    return true;
}

} // namespace krait
