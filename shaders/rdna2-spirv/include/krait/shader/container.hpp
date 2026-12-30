// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_SHADER_CONTAINER_HPP
#define KRAIT_SHADER_CONTAINER_HPP

#include <array>
#include <cstdint>
#include <string>
#include <vector>

namespace krait::shader {

enum class ShaderStage : uint32_t {
    Vertex = 0,
    Hull = 1,
    Domain = 2,
    Geometry = 3,
    Pixel = 4,
    Compute = 5,
    Amplification = 6,
    Mesh = 7,
    RayTracing = 8,
};

enum class ContainerLane : uint32_t {
    Unknown = 0,
    DxilStrip = 1,
    Rdna2Isa = 2,
};

struct ShaderCacheKey {
    std::array<uint8_t, 32> digest{};
    bool operator==(const ShaderCacheKey& o) const { return digest == o.digest; }
    std::string ToHex() const;
};

struct ShaderCacheKeyHash {
    size_t operator()(const ShaderCacheKey& k) const noexcept;
};

struct ParsedShaderContainer {
    ContainerLane lane = ContainerLane::Unknown;
    ShaderStage stage = ShaderStage::Compute;
    uint32_t wave_size = 32;
    uint32_t user_sgpr_count = 0;
    uint32_t workgroup_size[3] = {64, 1, 1};
    std::vector<uint8_t> root_sig_bytes;
    std::vector<uint8_t> payload_bytes; /* Clean DXBC (Lane 1) or raw GFX10.3 ISA (Lane 2/3). */
    std::vector<std::string> stripped_chunks;
};

bool IsXboxMetadataChunk(const char fourcc[4]);
std::vector<uint8_t> SerializeDxbcContainer(const std::vector<std::pair<std::string, std::vector<uint8_t>>>& chunks);
bool StripXboxDxbcChunks(const uint8_t* data, size_t size, ParsedShaderContainer& out, std::string& error);

std::vector<uint8_t> SerializeKrshContainer(ShaderStage stage, uint32_t wave_size, uint32_t user_sgpr_count,
                                            const uint32_t workgroup_size[3], const std::vector<uint8_t>& root_sig,
                                            const std::vector<uint8_t>& isa_bytes);

std::vector<uint8_t> SerializeSodbBundle(const std::vector<std::vector<uint8_t>>& krsh_entries);
bool ParseSodbBundle(const uint8_t* data, size_t size, std::vector<ParsedShaderContainer>& out, std::string& error);

bool ParseShaderContainer(const uint8_t* data, size_t size, ParsedShaderContainer& out, std::string& error);

ShaderCacheKey ComputeShaderCacheKey(const std::vector<uint8_t>& isa_bytes, const std::vector<uint8_t>& root_sig_bytes,
                                     ShaderStage stage, uint32_t recompiler_version, uint32_t backend_flags,
                                     const uint32_t workgroup_size[3] = nullptr, uint32_t wave_size = 32);

const char* ShaderStageName(ShaderStage stage);

} // namespace krait::shader

#endif // KRAIT_SHADER_CONTAINER_HPP
