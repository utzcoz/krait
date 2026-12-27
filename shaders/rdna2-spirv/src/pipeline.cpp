// SPDX-License-Identifier: GPL-3.0-only
#include "krait/shader/pipeline.hpp"

#include <cstdlib>
#include <cstring>

#include "krait/d3d12_xs.hpp"
#include "krait/shader/gfx10_isa.hpp"
#include "krait/shader/hlsl_lifter.hpp"

namespace krait::shader {

ShaderPipeline::ShaderPipeline() {
    if (const char* env = std::getenv("KRAIT_SHADER_BACKEND")) {
        if (std::strcmp(env, "spirv") == 0) {
            preferred_backend_ = ShaderBackend::DirectSpirv;
        } else {
            preferred_backend_ = ShaderBackend::Hlsl;
        }
    }
}

bool ShaderPipeline::OpenCache(const std::string& cache_file_path) {
    cache_open_ = cache_.Open(cache_file_path);
    return cache_open_;
}

ShaderCompileOutput ShaderPipeline::TranslateContainer(
    const uint8_t* data,
    size_t size,
    bool validate_with_spirv_val) {
    ShaderCompileOutput out{};
    ParsedShaderContainer parsed{};
    if (!ParseShaderContainer(data, size, parsed, out.error)) {
        return out;
    }
    return TranslateParsed(parsed, validate_with_spirv_val);
}

ShaderCompileOutput ShaderPipeline::TranslateParsed(
    const ParsedShaderContainer& parsed,
    bool validate_with_spirv_val) {
    ShaderCompileOutput out{};
    out.lane = parsed.lane;
    out.stage = parsed.stage;
    out.wave_size = parsed.wave_size;

    if (parsed.lane == ContainerLane::DxilStrip) {
        out.dxil_bytes = parsed.payload_bytes;
        out.ok = true;
        return out;
    }

    const uint32_t backend_flags = static_cast<uint32_t>(ShaderBackend::Hlsl);
    out.backend_used = ShaderBackend::Hlsl;
    out.cache_key = ComputeShaderCacheKey(
        parsed.payload_bytes, parsed.root_sig_bytes, parsed.stage, kRecompilerVersion, backend_flags);

    if (cache_open_) {
        ShaderCacheEntry entry{};
        if (cache_.Lookup(out.cache_key, entry) && !entry.bytes.empty() && (entry.bytes.size() % 4) == 0) {
            out.spirv_words.resize(entry.bytes.size() / 4);
            std::memcpy(out.spirv_words.data(), entry.bytes.data(), entry.bytes.size());
            out.cache_hit = true;
            out.ok = true;
            KraitRuntimeStats::Instance().RecordShaderCacheHit();
            return out;
        }
        KraitRuntimeStats::Instance().RecordShaderCacheMiss();
    }

    std::vector<Gfx10Instruction> insts;
    if (!Gfx10Decoder::Decode(parsed.payload_bytes.data(), parsed.payload_bytes.size(), insts, out.error)) {
        return out;
    }

    HlslCompileResult res = HlslLifterCompiler::CompileToSpirv(parsed, insts, validate_with_spirv_val);
    out.hlsl_debug = std::move(res.hlsl_source);
    out.compile_ms = res.compile_ms;
    KraitRuntimeStats::Instance().RecordHlslCompileMs(res.compile_ms);
    if (!res.ok) {
        out.error = std::move(res.error);
        return out;
    }

    out.spirv_words = std::move(res.spirv_words);
    if (cache_open_) {
        std::vector<uint8_t> raw(out.spirv_words.size() * 4);
        std::memcpy(raw.data(), out.spirv_words.data(), raw.size());
        cache_.Store(out.cache_key, parsed.stage, backend_flags, raw);
    }
    out.ok = true;
    return out;
}

} // namespace krait::shader
