// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_SHADER_SSA_IR_HPP
#define KRAIT_SHADER_SSA_IR_HPP

#include <cstdint>
#include <set>
#include <string>
#include <vector>

#include "krait/shader/container.hpp"
#include "krait/shader/gfx10_isa.hpp"

namespace krait::shader {

enum class IrType : uint8_t {
    Void = 0,
    Bool,
    U32,
    I32,
    F32,
    U64,
    Vec2F32,
    Vec4F32,
};

struct IrOptStats {
    uint32_t folded_constants = 0;
    uint32_t eliminated_flags = 0;
    uint32_t eliminated_dead_ops = 0;
};

struct IrRegion {
    uint32_t branch_inst = 0;
    uint32_t merge_inst = 0;
};

struct IrLoopRegion {
    uint32_t header_inst = 0;
    uint32_t latch_inst = 0;
    uint32_t merge_inst = 0;
};

struct IrRootSignature {
    uint32_t push_constant_dwords = 0;
    std::vector<uint32_t> srv_slots;
    std::vector<uint32_t> uav_slots;
};

struct IrModule {
    ShaderStage stage = ShaderStage::Compute;
    uint32_t wave_size = 32;
    uint32_t workgroup_size[3] = {1, 1, 1};
    std::set<int32_t> uav_bindings;
    std::set<int32_t> srv_bindings;
    std::set<int32_t> storage_image_bindings;
    std::set<int32_t> sampled_image_bindings;
    bool uses_lds = false;
    bool uses_subgroup = false;
    bool uses_shuffle = false;
    bool uses_ray_query = false;
    bool uses_vrs = false;
    bool uses_sampler_feedback = false;
    bool uses_mrt1 = false;
    bool uses_mrtz = false;
    bool uses_param1 = false;
    std::vector<Gfx10Instruction> insts;
    std::vector<IrRegion> selection_regions;
    std::vector<IrLoopRegion> loop_regions;
    IrRootSignature root_sig{};
    IrOptStats opt_stats{};
};

class SsaIrBuilder {
  public:
    static bool Build(const ParsedShaderContainer& container, const std::vector<Gfx10Instruction>& insts, IrModule& out,
                      std::string& error);

    static void Optimize(IrModule& mod);
};

} // namespace krait::shader

#endif // KRAIT_SHADER_SSA_IR_HPP
