// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_SHADER_PIPELINE_HPP
#define KRAIT_SHADER_PIPELINE_HPP

#include <cstdint>
#include <string>
#include <vector>

#include "krait/shader/container.hpp"
#include "krait/shader/disk_cache.hpp"

namespace krait::shader {

enum class ShaderBackend : uint32_t {
    Hlsl = 1,
    DirectSpirv = 2,
};

struct ShaderCompileOutput {
    bool ok = false;
    ContainerLane lane = ContainerLane::Unknown;
    ShaderStage stage = ShaderStage::Compute;
    ShaderBackend backend_used = ShaderBackend::Hlsl;
    uint32_t wave_size = 32;
    bool cache_hit = false;
    double compile_ms = 0.0;
    ShaderCacheKey cache_key{};
    std::vector<uint8_t> dxil_bytes;     /* Populated for Lane 1 DXIL pass-through. */
    std::vector<uint32_t> spirv_words;   /* Populated for Lane 2/3 RDNA2 ISA. */
    std::string hlsl_debug;
    std::string error;
};

class ShaderPipeline {
public:
    static constexpr uint32_t kRecompilerVersion = 1u;

    ShaderPipeline();

    bool OpenCache(const std::string& cache_file_path);
    void SetPreferredBackend(ShaderBackend backend) { preferred_backend_ = backend; }
    ShaderBackend PreferredBackend() const { return preferred_backend_; }
    ShaderDiskCache& Cache() { return cache_; }

    ShaderCompileOutput TranslateContainer(
        const uint8_t* data,
        size_t size,
        bool validate_with_spirv_val = true);

    ShaderCompileOutput TranslateParsed(
        const ParsedShaderContainer& parsed,
        bool validate_with_spirv_val = true);

private:
    ShaderBackend preferred_backend_ = ShaderBackend::DirectSpirv;
    ShaderDiskCache cache_;
    bool cache_open_ = false;
};

} // namespace krait::shader

#endif // KRAIT_SHADER_PIPELINE_HPP
