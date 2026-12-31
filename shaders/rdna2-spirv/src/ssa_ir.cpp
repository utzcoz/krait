// SPDX-License-Identifier: GPL-3.0-only
#include "krait/shader/ssa_ir.hpp"

#include <algorithm>
#include <cstring>
#include <unordered_map>

namespace krait::shader {

namespace {

uint32_t ReadLeU32(const uint8_t* p) {
    uint32_t v = 0;
    std::memcpy(&v, p, 4);
    return v;
}

bool IsBranchOpcode(Gfx10Opcode op) {
    switch (op) {
    case Gfx10Opcode::S_BRANCH:
    case Gfx10Opcode::S_CBRANCH_SCC0:
    case Gfx10Opcode::S_CBRANCH_SCC1:
    case Gfx10Opcode::S_CBRANCH_VCCZ:
    case Gfx10Opcode::S_CBRANCH_VCCNZ:
    case Gfx10Opcode::S_CBRANCH_EXECZ:
    case Gfx10Opcode::S_CBRANCH_EXECNZ:
        return true;
    default:
        return false;
    }
}

void RecomputeControlFlowRegions(IrModule& mod) {
    mod.selection_regions.clear();
    mod.loop_regions.clear();
    for (size_t i = 0; i < mod.insts.size(); ++i) {
        const auto& ins = mod.insts[i];
        if (IsBranchOpcode(ins.opcode) && ins.imm > static_cast<int32_t>(i)) {
            mod.selection_regions.push_back(IrRegion{
                .branch_inst = static_cast<uint32_t>(i),
                .merge_inst = static_cast<uint32_t>(ins.imm),
            });
        } else if (IsBranchOpcode(ins.opcode) && ins.imm >= 0 && ins.imm <= static_cast<int32_t>(i)) {
            mod.loop_regions.push_back(IrLoopRegion{
                .header_inst = static_cast<uint32_t>(ins.imm),
                .latch_inst = static_cast<uint32_t>(i),
                .merge_inst = static_cast<uint32_t>(i + 1),
            });
        }
    }
}

void ParseRootSignature(const std::vector<uint8_t>& bytes, IrRootSignature& out) {
    /* Compact KRSG header: magic(4) push_dwords(4) srv_count(4) uav_count(4) srv_slots[] uav_slots[] */
    constexpr uint32_t kKrsgMagic = 0x4753524Bu;
    if (bytes.size() < 16 || ReadLeU32(bytes.data()) != kKrsgMagic) {
        return;
    }
    const uint32_t push_dw = std::min<uint32_t>(ReadLeU32(bytes.data() + 4), 32u);
    const uint32_t srv_count = ReadLeU32(bytes.data() + 8);
    const uint32_t uav_count = ReadLeU32(bytes.data() + 12);
    out.push_constant_dwords = push_dw;
    size_t pos = 16;
    for (uint32_t i = 0; i < srv_count && pos + 4 <= bytes.size(); ++i, pos += 4) {
        out.srv_slots.push_back(ReadLeU32(bytes.data() + pos));
    }
    for (uint32_t i = 0; i < uav_count && pos + 4 <= bytes.size(); ++i, pos += 4) {
        out.uav_slots.push_back(ReadLeU32(bytes.data() + pos));
    }
}

} // namespace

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

    ParseRootSignature(container.root_sig_bytes, out.root_sig);
    for (uint32_t slot : out.root_sig.srv_slots) {
        out.srv_bindings.insert(static_cast<int32_t>(slot));
    }
    for (uint32_t slot : out.root_sig.uav_slots) {
        out.uav_bindings.insert(static_cast<int32_t>(slot));
    }

    for (const auto& ins : insts) {
        if (IsBranchOpcode(ins.opcode) && (ins.imm < 0 || static_cast<size_t>(ins.imm) > insts.size())) {
            error = "branch target out of bounds";
            return false;
        }
        if (ins.format == Gfx10Format::MUBUF) {
            if (ins.imm < 0) {
                error = "negative descriptor binding slot";
                return false;
            }
            out.uav_bindings.insert(ins.imm);
        } else if (ins.format == Gfx10Format::SMEM) {
            if (ins.imm < 0) {
                error = "negative descriptor binding slot";
                return false;
            }
            out.srv_bindings.insert(ins.imm);
        } else if (ins.format == Gfx10Format::DS) {
            out.uses_lds = true;
        }
        if (ins.opcode == Gfx10Opcode::IMAGE_LOAD || ins.opcode == Gfx10Opcode::IMAGE_STORE) {
            if (ins.imm < 0) {
                error = "negative descriptor binding slot";
                return false;
            }
            out.storage_image_bindings.insert(ins.imm);
        } else if (ins.opcode == Gfx10Opcode::IMAGE_SAMPLE) {
            if (ins.imm < 0) {
                error = "negative descriptor binding slot";
                return false;
            }
            out.sampled_image_bindings.insert(ins.imm);
        }
        if (ins.opcode == Gfx10Opcode::V_READFIRSTLANE_B32 || ins.opcode == Gfx10Opcode::V_READLANE_B32 ||
            ins.opcode == Gfx10Opcode::V_PERMLANE16_B32 || ins.opcode == Gfx10Opcode::V_MBCNT_LO_U32_B32 ||
            ins.opcode == Gfx10Opcode::DS_SWIZZLE_B32) {
            out.uses_subgroup = true;
        }
        if (ins.opcode == Gfx10Opcode::V_PERMLANE16_B32 || ins.opcode == Gfx10Opcode::DS_SWIZZLE_B32) {
            out.uses_shuffle = true;
        }
        if (ins.opcode == Gfx10Opcode::IMAGE_BVH_INTERSECT_RAY) {
            out.uses_ray_query = true;
        }
        if (ins.opcode == Gfx10Opcode::EXP_MRT1) {
            out.uses_mrt1 = true;
        } else if (ins.opcode == Gfx10Opcode::EXP_MRTZ) {
            out.uses_mrtz = true;
        } else if (ins.opcode == Gfx10Opcode::EXP_PARAM1) {
            out.uses_param1 = true;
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
                ins.format = Gfx10Decoder::FormatOf(ins.opcode);
                ins.src[0] = Gfx10Operand::Lit(static_cast<uint32_t>(ins.src[0].value) +
                                               static_cast<uint32_t>(ins.src[1].value));
                ins.src[1] = {};
                ins.src_count = 1;
                mod.opt_stats.folded_constants += 1;
            } else if (ins.opcode == Gfx10Opcode::S_SUB_U32 || ins.opcode == Gfx10Opcode::V_SUB_NC_U32) {
                ins.opcode = (ins.dst.kind == OperandKind::Sgpr) ? Gfx10Opcode::S_MOV_B32 : Gfx10Opcode::V_MOV_B32;
                ins.format = Gfx10Decoder::FormatOf(ins.opcode);
                ins.src[0] = Gfx10Operand::Lit(static_cast<uint32_t>(ins.src[0].value) -
                                               static_cast<uint32_t>(ins.src[1].value));
                ins.src[1] = {};
                ins.src_count = 1;
                mod.opt_stats.folded_constants += 1;
            } else if (ins.opcode == Gfx10Opcode::S_MUL_I32 || ins.opcode == Gfx10Opcode::V_MUL_LO_U32) {
                ins.opcode = (ins.dst.kind == OperandKind::Sgpr) ? Gfx10Opcode::S_MOV_B32 : Gfx10Opcode::V_MOV_B32;
                ins.format = Gfx10Decoder::FormatOf(ins.opcode);
                ins.src[0] = Gfx10Operand::Lit(static_cast<uint32_t>(ins.src[0].value) *
                                               static_cast<uint32_t>(ins.src[1].value));
                ins.src[1] = {};
                ins.src_count = 1;
                mod.opt_stats.folded_constants += 1;
            }
        }
    }

    const size_t old_size = mod.insts.size();
    std::vector<bool> keep(old_size, true);

    /* Pass 2: eliminate redundant S_NOP / S_WAITCNT instructions from the IR stream. */
    bool has_branch = false;
    for (size_t i = 0; i < old_size; ++i) {
        if (IsBranchOpcode(mod.insts[i].opcode)) {
            has_branch = true;
        }
        if (mod.insts[i].opcode == Gfx10Opcode::S_NOP || mod.insts[i].opcode == Gfx10Opcode::S_WAITCNT) {
            keep[i] = false;
            mod.opt_stats.eliminated_dead_ops += 1;
        }
    }

    /* Pass 3: backward flag liveness for SCC/VCC (removes dead compares when acyclic). */
    bool scc_live = false;
    bool vcc_live = false;
    for (int i = static_cast<int>(old_size) - 1; i >= 0; --i) {
        const auto& ins = mod.insts[static_cast<size_t>(i)];
        for (uint8_t s = 0; s < ins.src_count && s < 4; ++s) {
            if (ins.src[s].kind == OperandKind::Scc) {
                scc_live = true;
            }
            if (ins.src[s].kind == OperandKind::Vcc) {
                vcc_live = true;
            }
        }
        if (ins.opcode == Gfx10Opcode::S_CSELECT_B32 || ins.opcode == Gfx10Opcode::S_CBRANCH_SCC0 ||
            ins.opcode == Gfx10Opcode::S_CBRANCH_SCC1) {
            scc_live = true;
        }
        if (ins.opcode == Gfx10Opcode::V_CNDMASK_B32 || ins.opcode == Gfx10Opcode::S_CBRANCH_VCCZ ||
            ins.opcode == Gfx10Opcode::S_CBRANCH_VCCNZ || ins.opcode == Gfx10Opcode::S_AND_SAVEEXEC_B32 ||
            ins.opcode == Gfx10Opcode::S_AND_SAVEEXEC_B64) {
            vcc_live = true;
        }
        if (ins.format == Gfx10Format::SOPC || ins.opcode == Gfx10Opcode::S_CMPK_EQ_I32 ||
            ins.opcode == Gfx10Opcode::S_CMPK_LT_I32) {
            if (!scc_live) {
                mod.opt_stats.eliminated_flags += 1;
                if (!has_branch && keep[static_cast<size_t>(i)]) {
                    keep[static_cast<size_t>(i)] = false;
                    mod.opt_stats.eliminated_dead_ops += 1;
                }
            }
            scc_live = false;
        }
        if (ins.format == Gfx10Format::VOPC) {
            if (!vcc_live) {
                mod.opt_stats.eliminated_flags += 1;
                if (!has_branch && keep[static_cast<size_t>(i)]) {
                    keep[static_cast<size_t>(i)] = false;
                    mod.opt_stats.eliminated_dead_ops += 1;
                }
            }
            vcc_live = false;
        }
    }

    /* Pass 4: compact eliminated instructions and remap branch target indices. */
    std::vector<uint32_t> old_to_new(old_size + 1, 0u);
    std::vector<Gfx10Instruction> compacted;
    compacted.reserve(old_size);
    for (size_t i = 0; i < old_size; ++i) {
        old_to_new[i] = static_cast<uint32_t>(compacted.size());
        if (keep[i]) {
            Gfx10Instruction ins = mod.insts[i];
            ins.pc_index = static_cast<uint32_t>(compacted.size());
            compacted.push_back(ins);
        }
    }
    old_to_new[old_size] = static_cast<uint32_t>(compacted.size());

    for (auto& ins : compacted) {
        if (IsBranchOpcode(ins.opcode) && ins.imm >= 0 && static_cast<size_t>(ins.imm) <= old_size) {
            ins.imm = static_cast<int32_t>(old_to_new[static_cast<size_t>(ins.imm)]);
        }
    }
    mod.insts = std::move(compacted);
    RecomputeControlFlowRegions(mod);
}

} // namespace krait::shader
