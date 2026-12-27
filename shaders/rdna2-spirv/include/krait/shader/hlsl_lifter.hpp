// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_SHADER_HLSL_LIFTER_HPP
#define KRAIT_SHADER_HLSL_LIFTER_HPP

#include <cstdint>
#include <string>
#include <vector>

#include "krait/shader/container.hpp"
#include "krait/shader/gfx10_isa.hpp"

namespace krait::shader {

struct HlslCompileResult {
    bool ok = false;
    std::string hlsl_source;
    std::vector<uint32_t> spirv_words;
    std::string compiler_used;
    std::string error;
    double compile_ms = 0.0;
};

class HlslLifterCompiler {
  public:
    static bool LiftToHlsl(const ParsedShaderContainer& container, const std::vector<Gfx10Instruction>& insts,
                           std::string& out_hlsl, std::string& error);

    static HlslCompileResult CompileToSpirv(const ParsedShaderContainer& container,
                                            const std::vector<Gfx10Instruction>& insts,
                                            bool validate_with_spirv_val = true);

    static bool HasLibDxCompiler();
    static bool CompileHlslWithDxc(const std::string& hlsl, ShaderStage stage, bool emit_spirv,
                                   std::vector<uint8_t>& out_bytes, std::string& error);
    static bool CompileHlslWithGlslang(const std::string& hlsl, ShaderStage stage, std::vector<uint32_t>& out_spirv,
                                       std::string& error);
    static bool ValidateSpirv(const std::vector<uint32_t>& words, std::string& error);
};

} // namespace krait::shader

#endif // KRAIT_SHADER_HLSL_LIFTER_HPP
