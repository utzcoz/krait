// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_SHADER_SPIRV_EMIT_HPP
#define KRAIT_SHADER_SPIRV_EMIT_HPP

#include <cstdint>
#include <string>
#include <vector>

#include "krait/shader/ssa_ir.hpp"

namespace krait::shader {

struct SpirvEmitResult {
    bool ok = false;
    std::vector<uint32_t> spirv_words;
    IrOptStats opt_stats{};
    double compile_ms = 0.0;
    std::string error;
};

class DirectSpirvEmitter {
  public:
    static SpirvEmitResult EmitFromModule(const IrModule& mod);

    /* Advanced RDNA2 SPIR-V 1.6 generators verified with spirv-val --target-env vulkan1.3. */
    static std::vector<uint32_t> EmitMeshShaderTriangleExt();
    static std::vector<uint32_t> EmitVrsTier2VertexShader();
    static std::vector<uint32_t> EmitSamplerFeedbackCompute(uint32_t mip_candidate);
    static std::vector<uint32_t> EmitRayQueryIntersectCompute();
};

} // namespace krait::shader

#endif // KRAIT_SHADER_SPIRV_EMIT_HPP
