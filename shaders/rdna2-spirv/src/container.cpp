// SPDX-License-Identifier: GPL-3.0-only
#include "krait/shader/container.hpp"

#include <openssl/evp.h>

#include <algorithm>
#include <climits>
#include <cstring>

namespace krait::shader {

namespace {

uint32_t ReadU32(const uint8_t* p) {
    uint32_t v = 0;
    std::memcpy(&v, p, sizeof(v));
    return v;
}

void WriteU32(std::vector<uint8_t>& out, uint32_t v) {
    const uint8_t* b = reinterpret_cast<const uint8_t*>(&v);
    out.insert(out.end(), b, b + sizeof(v));
}

} // namespace

std::string ShaderCacheKey::ToHex() const {
    static const char kHex[] = "0123456789abcdef";
    std::string out;
    out.reserve(64);
    for (uint8_t b : digest) {
        out.push_back(kHex[(b >> 4) & 0xFu]);
        out.push_back(kHex[b & 0xFu]);
    }
    return out;
}

size_t ShaderCacheKeyHash::operator()(const ShaderCacheKey& k) const noexcept {
    size_t h = 0;
    std::memcpy(&h, k.digest.data(), sizeof(h));
    return h;
}

const char* ShaderStageName(ShaderStage stage) {
    switch (stage) {
    case ShaderStage::Vertex:
        return "vs";
    case ShaderStage::Hull:
        return "hs";
    case ShaderStage::Domain:
        return "ds";
    case ShaderStage::Geometry:
        return "gs";
    case ShaderStage::Pixel:
        return "ps";
    case ShaderStage::Compute:
        return "cs";
    case ShaderStage::Amplification:
        return "as";
    case ShaderStage::Mesh:
        return "ms";
    case ShaderStage::RayTracing:
        return "rt";
    }
    return "unknown";
}

bool IsXboxMetadataChunk(const char fourcc[4]) {
    return std::memcmp(fourcc, "XBOX", 4) == 0 || std::memcmp(fourcc, "XSGD", 4) == 0 ||
           std::memcmp(fourcc, "RDNA", 4) == 0 || std::memcmp(fourcc, "SODB", 4) == 0;
}

std::vector<uint8_t> SerializeDxbcContainer(const std::vector<std::pair<std::string, std::vector<uint8_t>>>& chunks) {
    std::vector<uint8_t> out;
    if (chunks.size() > (static_cast<size_t>(UINT32_MAX) - 32u) / 4u) {
        return out;
    }
    const uint32_t header_size = 32u + static_cast<uint32_t>(chunks.size()) * 4u;
    std::vector<uint32_t> offsets;
    offsets.reserve(chunks.size());

    uint32_t cursor = header_size;
    for (const auto& [tag, bytes] : chunks) {
        (void)tag;
        if (bytes.size() > static_cast<size_t>(UINT32_MAX) - 8u) {
            return {};
        }
        const uint32_t chunk_total = 8u + static_cast<uint32_t>(bytes.size());
        if (chunk_total > UINT32_MAX - cursor) {
            return {};
        }
        offsets.push_back(cursor);
        cursor += chunk_total;
    }

    out.insert(out.end(), {'D', 'X', 'B', 'C'});
    for (int i = 0; i < 4; ++i) {
        WriteU32(out, 0u); /* 16-byte hash slot. */
    }
    WriteU32(out, 1u); /* Version. */
    WriteU32(out, cursor);
    WriteU32(out, static_cast<uint32_t>(chunks.size()));
    for (uint32_t off : offsets) {
        WriteU32(out, off);
    }
    for (const auto& [tag, bytes] : chunks) {
        for (size_t i = 0; i < 4; ++i) {
            out.push_back(i < tag.size() ? static_cast<uint8_t>(tag[i]) : static_cast<uint8_t>(' '));
        }
        WriteU32(out, static_cast<uint32_t>(bytes.size()));
        out.insert(out.end(), bytes.begin(), bytes.end());
    }
    return out;
}

bool StripXboxDxbcChunks(const uint8_t* data, size_t size, ParsedShaderContainer& out, std::string& error) {
    if (!data || size < 32 || std::memcmp(data, "DXBC", 4) != 0) {
        error = "invalid DXBC header";
        return false;
    }
    const uint32_t chunk_count = ReadU32(data + 28);
    if (chunk_count > (size - 32u) / 4u) {
        error = "truncated DXBC chunk offset table";
        return false;
    }

    const size_t min_chunk_off = 32u + static_cast<size_t>(chunk_count) * 4u;
    std::vector<std::pair<size_t, size_t>> ranges;
    ranges.reserve(chunk_count);

    out = {};
    out.lane = ContainerLane::DxilStrip;
    std::vector<std::pair<std::string, std::vector<uint8_t>>> kept;
    bool has_dxil = false;
    uint64_t kept_total = 32u;

    for (uint32_t i = 0; i < chunk_count; ++i) {
        const uint32_t off = ReadU32(data + 32u + static_cast<size_t>(i) * 4u);
        if (static_cast<size_t>(off) < min_chunk_off || static_cast<size_t>(off) > size ||
            size - static_cast<size_t>(off) < 8u) {
            error = "DXBC chunk offset out of bounds";
            return false;
        }
        const char* cc = reinterpret_cast<const char*>(data + off);
        const uint32_t csize = ReadU32(data + off + 4u);
        if (static_cast<size_t>(csize) > size - static_cast<size_t>(off) - 8u) {
            error = "DXBC chunk exceeds container bounds";
            return false;
        }
        const size_t start = static_cast<size_t>(off);
        const size_t end = start + 8u + static_cast<size_t>(csize);
        ranges.emplace_back(start, end);

        std::string tag(cc, 4);
        if (IsXboxMetadataChunk(cc)) {
            out.stripped_chunks.push_back(tag);
            continue;
        }
        const uint64_t add = 4ull + 8ull + static_cast<uint64_t>(csize);
        if (add > UINT32_MAX - kept_total || kept_total + add > size) {
            error = "DXBC kept chunks exceed container bounds";
            return false;
        }
        kept_total += add;
        if (tag == "DXIL" || tag == "SHDR" || tag == "SHEX") {
            has_dxil = true;
        }
        std::vector<uint8_t> payload(data + off + 8u, data + off + 8u + csize);
        kept.emplace_back(std::move(tag), std::move(payload));
    }

    std::sort(ranges.begin(), ranges.end());
    for (size_t i = 1; i < ranges.size(); ++i) {
        if (ranges[i].first < ranges[i - 1].second) {
            error = "overlapping or duplicate DXBC chunks";
            return false;
        }
    }

    if (!has_dxil) {
        error = "DXBC container lacks DXIL/DXBC shader bytecode chunk";
        return false;
    }
    out.payload_bytes = SerializeDxbcContainer(kept);
    if (out.payload_bytes.empty()) {
        error = "DXBC serialization overflow";
        return false;
    }
    return true;
}

std::vector<uint8_t> SerializeKrshContainer(ShaderStage stage, uint32_t wave_size, uint32_t user_sgpr_count,
                                            const uint32_t workgroup_size[3], const std::vector<uint8_t>& root_sig,
                                            const std::vector<uint8_t>& isa_bytes) {
    std::vector<uint8_t> out;
    out.reserve(36 + root_sig.size() + isa_bytes.size());
    out.insert(out.end(), {'K', 'R', 'S', 'H'});
    WriteU32(out, 1u); /* format version */
    WriteU32(out, static_cast<uint32_t>(stage));
    WriteU32(out, wave_size == 64u ? 64u : 32u);
    WriteU32(out, user_sgpr_count);
    WriteU32(out, workgroup_size ? workgroup_size[0] : 1u);
    WriteU32(out, workgroup_size ? workgroup_size[1] : 1u);
    WriteU32(out, workgroup_size ? workgroup_size[2] : 1u);
    WriteU32(out, static_cast<uint32_t>(root_sig.size()));
    WriteU32(out, static_cast<uint32_t>(isa_bytes.size()));
    out.insert(out.end(), root_sig.begin(), root_sig.end());
    out.insert(out.end(), isa_bytes.begin(), isa_bytes.end());
    return out;
}

std::vector<uint8_t> SerializeSodbBundle(const std::vector<std::vector<uint8_t>>& krsh_entries) {
    std::vector<uint8_t> out;
    out.insert(out.end(), {'S', 'O', 'D', 'B'});
    WriteU32(out, 1u);
    WriteU32(out, static_cast<uint32_t>(krsh_entries.size()));
    for (const auto& entry : krsh_entries) {
        WriteU32(out, static_cast<uint32_t>(entry.size()));
        out.insert(out.end(), entry.begin(), entry.end());
    }
    return out;
}

constexpr int kMaxSodbDepth = 8;

bool ParseShaderContainerDepth(const uint8_t* data, size_t size, ParsedShaderContainer& out, std::string& error,
                               int depth);

bool ParseSodbBundleDepth(const uint8_t* data, size_t size, std::vector<ParsedShaderContainer>& out, std::string& error,
                          int depth) {
    if (depth > kMaxSodbDepth) {
        error = "SODB nesting depth exceeded";
        return false;
    }
    if (!data || size < 12 || std::memcmp(data, "SODB", 4) != 0) {
        error = "invalid SODB magic";
        return false;
    }
    const uint32_t version = ReadU32(data + 4);
    if (version != 1u) {
        error = "unsupported SODB version";
        return false;
    }
    const uint32_t count = ReadU32(data + 8);
    if (count > (size - 12u) / 4u) {
        error = "SODB entry count exceeds buffer bounds";
        return false;
    }
    size_t pos = 12;
    out.clear();
    out.reserve(count);
    for (uint32_t i = 0; i < count; ++i) {
        if (pos + 4 > size) {
            error = "truncated SODB entry length";
            return false;
        }
        const uint32_t len = ReadU32(data + pos);
        pos += 4;
        if (static_cast<uint64_t>(pos) + static_cast<uint64_t>(len) > size) {
            error = "truncated SODB entry payload";
            return false;
        }
        ParsedShaderContainer parsed{};
        if (!ParseShaderContainerDepth(data + pos, len, parsed, error, depth + 1)) {
            return false;
        }
        out.push_back(std::move(parsed));
        pos += len;
    }
    return true;
}

bool ParseSodbBundle(const uint8_t* data, size_t size, std::vector<ParsedShaderContainer>& out, std::string& error) {
    return ParseSodbBundleDepth(data, size, out, error, 0);
}

bool ParseShaderContainerDepth(const uint8_t* data, size_t size, ParsedShaderContainer& out, std::string& error,
                               int depth) {
    if (depth > kMaxSodbDepth) {
        error = "shader container nesting depth exceeded";
        return false;
    }
    if (!data || size < 4) {
        error = "shader container too small";
        return false;
    }
    if (std::memcmp(data, "DXBC", 4) == 0) {
        return StripXboxDxbcChunks(data, size, out, error);
    }
    if (std::memcmp(data, "KRSH", 4) == 0) {
        if (size < 40) {
            error = "truncated KRSH header";
            return false;
        }
        const uint32_t version = ReadU32(data + 4);
        if (version != 1u) {
            error = "unsupported KRSH version";
            return false;
        }
        const uint32_t stage_val = ReadU32(data + 8);
        if (stage_val > static_cast<uint32_t>(ShaderStage::RayTracing)) {
            error = "invalid KRSH shader stage";
            return false;
        }
        const uint32_t wave = ReadU32(data + 12);
        const uint32_t sgprs = ReadU32(data + 16);
        const uint32_t wx = ReadU32(data + 20);
        const uint32_t wy = ReadU32(data + 24);
        const uint32_t wz = ReadU32(data + 28);
        const uint32_t rs_len = ReadU32(data + 32);
        const uint32_t isa_len = ReadU32(data + 36);
        if (40u + static_cast<uint64_t>(rs_len) + static_cast<uint64_t>(isa_len) > size) {
            error = "KRSH payload exceeds buffer bounds";
            return false;
        }
        out = {};
        out.lane = ContainerLane::Rdna2Isa;
        out.stage = static_cast<ShaderStage>(stage_val);
        out.wave_size = wave == 64u ? 64u : 32u;
        out.user_sgpr_count = sgprs;
        out.workgroup_size[0] = wx > 0 ? wx : 1u;
        out.workgroup_size[1] = wy > 0 ? wy : 1u;
        out.workgroup_size[2] = wz > 0 ? wz : 1u;
        out.root_sig_bytes.assign(data + 40, data + 40 + rs_len);
        out.payload_bytes.assign(data + 40 + rs_len, data + 40 + rs_len + isa_len);
        return true;
    }
    if (std::memcmp(data, "SODB", 4) == 0) {
        std::vector<ParsedShaderContainer> entries;
        if (!ParseSodbBundleDepth(data, size, entries, error, depth + 1) || entries.empty()) {
            if (error.empty())
                error = "empty SODB bundle";
            return false;
        }
        out = std::move(entries[0]);
        return true;
    }
    error = "unrecognized shader container magic";
    return false;
}

bool ParseShaderContainer(const uint8_t* data, size_t size, ParsedShaderContainer& out, std::string& error) {
    return ParseShaderContainerDepth(data, size, out, error, 0);
}

ShaderCacheKey ComputeShaderCacheKey(const std::vector<uint8_t>& isa_bytes, const std::vector<uint8_t>& root_sig_bytes,
                                     ShaderStage stage, uint32_t recompiler_version, uint32_t backend_flags,
                                     const uint32_t workgroup_size[3], uint32_t wave_size) {
    EVP_MD_CTX* ctx = EVP_MD_CTX_new();
    EVP_DigestInit_ex(ctx, EVP_sha256(), nullptr);
    const uint32_t stage_u32 = static_cast<uint32_t>(stage);
    const uint64_t isa_len = static_cast<uint64_t>(isa_bytes.size());
    const uint64_t rs_len = static_cast<uint64_t>(root_sig_bytes.size());
    const uint32_t wg[3] = {
        workgroup_size ? workgroup_size[0] : 1u,
        workgroup_size ? workgroup_size[1] : 1u,
        workgroup_size ? workgroup_size[2] : 1u,
    };
    EVP_DigestUpdate(ctx, &isa_len, sizeof(isa_len));
    EVP_DigestUpdate(ctx, isa_bytes.data(), isa_bytes.size());
    EVP_DigestUpdate(ctx, &rs_len, sizeof(rs_len));
    EVP_DigestUpdate(ctx, root_sig_bytes.data(), root_sig_bytes.size());
    EVP_DigestUpdate(ctx, &stage_u32, sizeof(stage_u32));
    EVP_DigestUpdate(ctx, &recompiler_version, sizeof(recompiler_version));
    EVP_DigestUpdate(ctx, &backend_flags, sizeof(backend_flags));
    EVP_DigestUpdate(ctx, wg, sizeof(wg));
    EVP_DigestUpdate(ctx, &wave_size, sizeof(wave_size));

    ShaderCacheKey key{};
    unsigned int out_len = 0;
    EVP_DigestFinal_ex(ctx, key.digest.data(), &out_len);
    EVP_MD_CTX_free(ctx);
    return key;
}

} // namespace krait::shader
