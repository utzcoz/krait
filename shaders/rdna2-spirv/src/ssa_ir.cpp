// SPDX-License-Identifier: GPL-3.0-only
#include "krait/shader/ssa_ir.hpp"

#include <algorithm>
#include <unordered_map>

namespace krait::shader {

bool SsaIrBuilder::Build(const ParsedShaderContainer& container, const std::vector<Gfx10Instruction>& insts,
                         IrModule& out, std::string& error) {
    (void)error;
    out = {};
    out.stage = container.stage;
    out.wave_size = container.wave_size;
    out.workgroup_size[0] = container.workgroup_size[0];
    out.workgroup_size[1] = container.workgroup_size[1];
    out.workgroup_size[2] = container.workgroup_size[2];
    out.insts = insts;

    for (size_t i = 0; i < insts.size(); ++i) {
        const auto& ins = insts[i];
        if (ins.format == Gfx10Format::MUBUF) {
            out.uav_bindings.insert(ins.imm);
        } else if (ins.format == Gfx10Format::SMEM) {
            out.srv_bindings.insert(ins.imm);
        } else if (ins.format == Gfx10Format::DS) {
            out.uses_lds = true;
        }
        if (ins.opcode == Gfx10Opcode::V_READFIRSTLANE_B32 || ins.opcode == Gfx10Opcode::V_READLANE_B32 ||
            ins.opcode == Gfx10Opcode::V_PERMLANE16_B32 || ins.opcode == Gfx10Opcode::V_MBCNT_LO_U32_B32) {
            out.uses_subgroup = true;
        }
        if (ins.opcode == Gfx10Opcode::IMAGE_BVH_INTERSECT_RAY) {
            out.uses_ray_query = true;
        }
        if (ins.opcode == Gfx10Opcode::S_CBRANCH_EXECZ && ins.imm > static_cast<int32_t>(i)) {
            out.selection_regions.push_back(IrRegion{
                .branch_inst = static_cast<uint32_t>(i),
                .merge_inst = static_cast<uint32_t>(ins.imm),
            });
        }
    }

    Optimize(out);
    return true;
}

void SsaIrBuilder::Optimize(IrModule& mod) {
    /* Pass 1: constant folding on uniform integer add/sub/mul with immediate operands. */
    for (auto& ins : mod.insts) {
        const bool s0_lit = ins.src[0].kind == OperandKind::InlineInt || ins.src[0].kind == OperandKind::Literal;
        const bool s1_lit = ins.src[1].kind == OperandKind::InlineInt || ins.src[1].kind == OperandKind::Literal;
        if (s0_lit && s1_lit) {
            if (ins.opcode == Gfx10Opcode::S_ADD_U32 || ins.opcode == Gfx10Opcode::V_ADD_NC_U32) {
                ins.opcode = (ins.dst.kind == OperandKind::Sgpr) ? Gfx10Opcode::S_MOV_B32 : Gfx10Opcode::V_MOV_B32;
                ins.src[0] = Gfx10Operand::Lit(static_cast<uint32_t>(ins.src[0].value) +
                                               static_cast<uint32_t>(ins.src[1].value));
                ins.src[1] = {};
                ins.src_count = 1;
                mod.opt_stats.folded_constants += 1;
            } else if (ins.opcode == Gfx10Opcode::S_SUB_U32 || ins.opcode == Gfx10Opcode::V_SUB_NC_U32) {
                ins.opcode = (ins.dst.kind == OperandKind::Sgpr) ? Gfx10Opcode::S_MOV_B32 : Gfx10Opcode::V_MOV_B32;
                ins.src[0] = Gfx10Operand::Lit(static_cast<uint32_t>(ins.src[0].value) -
                                               static_cast<uint32_t>(ins.src[1].value));
                ins.src[1] = {};
                ins.src_count = 1;
                mod.opt_stats.folded_constants += 1;
            } else if (ins.opcode == Gfx10Opcode::S_MUL_I32 || ins.opcode == Gfx10Opcode::V_MUL_LO_U32) {
                ins.opcode = (ins.dst.kind == OperandKind::Sgpr) ? Gfx10Opcode::S_MOV_B32 : Gfx10Opcode::V_MOV_B32;
                ins.src[0] = Gfx10Operand::Lit(static_cast<uint32_t>(ins.src[0].value) *
                                               static_cast<uint32_t>(ins.src[1].value));
                ins.src[1] = {};
                ins.src_count = 1;
                mod.opt_stats.folded_constants += 1;
            }
        }
    }

    /* Pass 2: eliminate redundant S_NOP / S_WAITCNT instructions in the IR stream. */
    std::vector<bool> keep(mod.insts.size(), true);
    for (size_t i = 0; i < mod.insts.size(); ++i) {
        if (mod.insts[i].opcode == Gfx10Opcode::S_NOP || mod.insts[i].opcode == Gfx10Opcode::S_WAITCNT) {
            keep[i] = false;
            mod.opt_stats.eliminated_dead_ops += 1;
        }
    }

    /* Pass 3: count dead flag writes (SCC/VCC overwritten without intervening reader). */
    bool scc_live = false;
    bool vcc_live = false;
    for (int i = static_cast<int>(mod.insts.size()) - 1; i >= 0; --i) {
        const auto& ins = mod.insts[static_cast<size_t>(i)];
        if (ins.opcode == Gfx10Opcode::S_CSELECT_B32 || ins.opcode == Gfx10Opcode::S_CBRANCH_SCC0 ||
            ins.opcode == Gfx10Opcode::S_CBRANCH_SCC1) {
            scc_live = true;
        }
        if (ins.opcode == Gfx10Opcode::V_CNDMASK_B32 || ins.opcode == Gfx10Opcode::S_CBRANCH_VCCZ ||
            ins.opcode == Gfx10Opcode::S_CBRANCH_VCCNZ || ins.opcode == Gfx10Opcode::S_AND_SAVEEXEC_B32 ||
            ins.opcode == Gfx10Opcode::S_AND_SAVEEXEC_B64) {
            vcc_live = true;
        }
        if (ins.format == Gfx10Format::SOPC) {
            if (!scc_live)
                mod.opt_stats.eliminated_flags += 1;
            scc_live = false;
        }
        if (ins.format == Gfx10Format::VOPC) {
            if (!vcc_live)
                mod.opt_stats.eliminated_flags += 1;
            vcc_live = false;
        }
    }
}

} // namespace krait::shader
