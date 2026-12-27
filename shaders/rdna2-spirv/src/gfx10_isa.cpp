// SPDX-License-Identifier: GPL-3.0-only
#include "krait/shader/gfx10_isa.hpp"

#include <cstring>

namespace krait::shader {

namespace {

constexpr uint32_t kIsaMagic = 0x31584647u; /* "GFX1" */

void AppendU32(std::vector<uint8_t>& out, uint32_t v) {
    const uint8_t* b = reinterpret_cast<const uint8_t*>(&v);
    out.insert(out.end(), b, b + 4);
}

uint32_t ReadU32(const uint8_t* p) {
    uint32_t v = 0;
    std::memcpy(&v, p, 4);
    return v;
}

uint32_t PackOperand(const Gfx10Operand& op) {
    if (op.kind == OperandKind::None) return 0u;
    if (op.kind == OperandKind::Sgpr) return static_cast<uint32_t>(op.value & 0x7Fu);
    if (op.kind == OperandKind::Vgpr) return 256u + static_cast<uint32_t>(op.value & 0xFFu);
    if (op.kind == OperandKind::Exec) return 126u;
    if (op.kind == OperandKind::Vcc) return 106u;
    if (op.kind == OperandKind::Scc) return 253u;
    if (op.kind == OperandKind::M0) return 124u;
    if (op.kind == OperandKind::Null) return 125u;
    return 255u; /* literal follows */
}

bool NeedsLiteral(const Gfx10Operand& op) {
    return op.kind == OperandKind::InlineInt || op.kind == OperandKind::InlineFloat || op.kind == OperandKind::Literal;
}

} // namespace

Gfx10Format Gfx10Decoder::FormatOf(Gfx10Opcode op) {
    switch (op) {
        case Gfx10Opcode::S_MOV_B32:
        case Gfx10Opcode::S_NOT_B32:
        case Gfx10Opcode::S_AND_SAVEEXEC_B32:
        case Gfx10Opcode::S_AND_SAVEEXEC_B64:
        case Gfx10Opcode::S_MOV_B64:
            return Gfx10Format::SOP1;
        case Gfx10Opcode::S_ADD_U32:
        case Gfx10Opcode::S_SUB_U32:
        case Gfx10Opcode::S_ADD_I32:
        case Gfx10Opcode::S_SUB_I32:
        case Gfx10Opcode::S_MIN_I32:
        case Gfx10Opcode::S_MAX_I32:
        case Gfx10Opcode::S_AND_B32:
        case Gfx10Opcode::S_OR_B32:
        case Gfx10Opcode::S_XOR_B32:
        case Gfx10Opcode::S_AND_B64:
        case Gfx10Opcode::S_OR_B64:
        case Gfx10Opcode::S_XOR_B64:
        case Gfx10Opcode::S_LSHL_B32:
        case Gfx10Opcode::S_LSHR_B32:
        case Gfx10Opcode::S_ASHR_I32:
        case Gfx10Opcode::S_MUL_I32:
        case Gfx10Opcode::S_CSELECT_B32:
            return Gfx10Format::SOP2;
        case Gfx10Opcode::S_CMP_EQ_I32:
        case Gfx10Opcode::S_CMP_LG_I32:
        case Gfx10Opcode::S_CMP_GT_I32:
        case Gfx10Opcode::S_CMP_LT_I32:
        case Gfx10Opcode::S_CMP_EQ_U32:
        case Gfx10Opcode::S_CMP_LT_U32:
        case Gfx10Opcode::S_CMP_GT_U32:
            return Gfx10Format::SOPC;
        case Gfx10Opcode::S_MOVK_I32:
        case Gfx10Opcode::S_ADDK_I32:
        case Gfx10Opcode::S_MULK_I32:
        case Gfx10Opcode::S_CMPK_EQ_I32:
        case Gfx10Opcode::S_CMPK_LT_I32:
            return Gfx10Format::SOPK;
        case Gfx10Opcode::S_NOP:
        case Gfx10Opcode::S_ENDPGM:
        case Gfx10Opcode::S_BRANCH:
        case Gfx10Opcode::S_CBRANCH_SCC0:
        case Gfx10Opcode::S_CBRANCH_SCC1:
        case Gfx10Opcode::S_CBRANCH_VCCZ:
        case Gfx10Opcode::S_CBRANCH_VCCNZ:
        case Gfx10Opcode::S_CBRANCH_EXECZ:
        case Gfx10Opcode::S_CBRANCH_EXECNZ:
        case Gfx10Opcode::S_BARRIER:
        case Gfx10Opcode::S_WAITCNT:
            return Gfx10Format::SOPP;
        case Gfx10Opcode::V_MOV_B32:
        case Gfx10Opcode::V_CVT_F32_I32:
        case Gfx10Opcode::V_CVT_F32_U32:
        case Gfx10Opcode::V_CVT_I32_F32:
        case Gfx10Opcode::V_CVT_U32_F32:
        case Gfx10Opcode::V_RCP_F32:
        case Gfx10Opcode::V_RSQ_F32:
        case Gfx10Opcode::V_SQRT_F32:
        case Gfx10Opcode::V_FLOOR_F32:
        case Gfx10Opcode::V_FRACT_F32:
        case Gfx10Opcode::V_SIN_F32:
        case Gfx10Opcode::V_COS_F32:
        case Gfx10Opcode::V_NOT_B32:
        case Gfx10Opcode::V_READFIRSTLANE_B32:
            return Gfx10Format::VOP1;
        case Gfx10Opcode::V_CNDMASK_B32:
        case Gfx10Opcode::V_ADD_F32:
        case Gfx10Opcode::V_SUB_F32:
        case Gfx10Opcode::V_SUBREV_F32:
        case Gfx10Opcode::V_MUL_LEGACY_F32:
        case Gfx10Opcode::V_MUL_F32:
        case Gfx10Opcode::V_MIN_F32:
        case Gfx10Opcode::V_MAX_F32:
        case Gfx10Opcode::V_MIN_I32:
        case Gfx10Opcode::V_MAX_I32:
        case Gfx10Opcode::V_MIN_U32:
        case Gfx10Opcode::V_MAX_U32:
        case Gfx10Opcode::V_LSHRREV_B32:
        case Gfx10Opcode::V_ASHRREV_I32:
        case Gfx10Opcode::V_LSHLREV_B32:
        case Gfx10Opcode::V_AND_B32:
        case Gfx10Opcode::V_OR_B32:
        case Gfx10Opcode::V_XOR_B32:
        case Gfx10Opcode::V_FMAC_F32:
        case Gfx10Opcode::V_ADD_NC_U32:
        case Gfx10Opcode::V_SUB_NC_U32:
            return Gfx10Format::VOP2;
        case Gfx10Opcode::V_CMP_LT_F32:
        case Gfx10Opcode::V_CMP_EQ_F32:
        case Gfx10Opcode::V_CMP_LE_F32:
        case Gfx10Opcode::V_CMP_GT_F32:
        case Gfx10Opcode::V_CMP_GE_F32:
        case Gfx10Opcode::V_CMP_LT_I32:
        case Gfx10Opcode::V_CMP_EQ_I32:
        case Gfx10Opcode::V_CMP_GT_I32:
        case Gfx10Opcode::V_CMP_LT_U32:
        case Gfx10Opcode::V_CMP_EQ_U32:
        case Gfx10Opcode::V_CMP_GT_U32:
            return Gfx10Format::VOPC;
        case Gfx10Opcode::V_FMA_F32:
        case Gfx10Opcode::V_MAD_F32:
        case Gfx10Opcode::V_MUL_LO_U32:
        case Gfx10Opcode::V_ADD3_U32:
        case Gfx10Opcode::V_LSHL_ADD_U32:
        case Gfx10Opcode::V_MED3_F32:
        case Gfx10Opcode::V_READLANE_B32:
        case Gfx10Opcode::V_PERMLANE16_B32:
        case Gfx10Opcode::V_MBCNT_LO_U32_B32:
            return Gfx10Format::VOP3;
        case Gfx10Opcode::V_PK_ADD_F16:
        case Gfx10Opcode::V_PK_MUL_F16:
        case Gfx10Opcode::V_PK_FMA_F16:
        case Gfx10Opcode::V_PK_ADD_U16:
        case Gfx10Opcode::V_DOT2_F32_F16:
        case Gfx10Opcode::V_DOT4_I32_I8:
            return Gfx10Format::VOP3P;
        case Gfx10Opcode::S_LOAD_DWORD:
        case Gfx10Opcode::S_LOAD_DWORDX2:
        case Gfx10Opcode::S_LOAD_DWORDX4:
        case Gfx10Opcode::S_BUFFER_LOAD_DWORD:
            return Gfx10Format::SMEM;
        case Gfx10Opcode::BUFFER_LOAD_DWORD:
        case Gfx10Opcode::BUFFER_LOAD_DWORDX4:
        case Gfx10Opcode::BUFFER_STORE_DWORD:
        case Gfx10Opcode::BUFFER_STORE_DWORDX4:
        case Gfx10Opcode::BUFFER_ATOMIC_ADD:
            return Gfx10Format::MUBUF;
        case Gfx10Opcode::IMAGE_LOAD:
        case Gfx10Opcode::IMAGE_STORE:
        case Gfx10Opcode::IMAGE_SAMPLE:
        case Gfx10Opcode::IMAGE_BVH_INTERSECT_RAY:
            return Gfx10Format::MIMG;
        case Gfx10Opcode::DS_WRITE_B32:
        case Gfx10Opcode::DS_READ_B32:
        case Gfx10Opcode::DS_ADD_U32:
        case Gfx10Opcode::DS_SWIZZLE_B32:
            return Gfx10Format::DS;
        case Gfx10Opcode::EXP_MRT0:
        case Gfx10Opcode::EXP_MRT1:
        case Gfx10Opcode::EXP_MRTZ:
        case Gfx10Opcode::EXP_POS0:
        case Gfx10Opcode::EXP_PARAM0:
        case Gfx10Opcode::EXP_PARAM1:
        case Gfx10Opcode::EXP_PRIM:
            return Gfx10Format::EXP;
        default:
            return Gfx10Format::SOPP;
    }
}

const char* Gfx10Decoder::OpcodeName(Gfx10Opcode op) {
    switch (op) {
        case Gfx10Opcode::S_MOV_B32: return "s_mov_b32";
        case Gfx10Opcode::S_AND_SAVEEXEC_B32: return "s_and_saveexec_b32";
        case Gfx10Opcode::S_AND_SAVEEXEC_B64: return "s_and_saveexec_b64";
        case Gfx10Opcode::S_OR_B32: return "s_or_b32";
        case Gfx10Opcode::S_OR_B64: return "s_or_b64";
        case Gfx10Opcode::S_BARRIER: return "s_barrier";
        case Gfx10Opcode::S_ENDPGM: return "s_endpgm";
        case Gfx10Opcode::S_BRANCH: return "s_branch";
        case Gfx10Opcode::S_CBRANCH_EXECZ: return "s_cbranch_execz";
        case Gfx10Opcode::V_ADD_F32: return "v_add_f32";
        case Gfx10Opcode::V_MUL_F32: return "v_mul_f32";
        case Gfx10Opcode::V_FMA_F32: return "v_fma_f32";
        case Gfx10Opcode::V_PK_ADD_F16: return "v_pk_add_f16";
        case Gfx10Opcode::V_DOT2_F32_F16: return "v_dot2_f32_f16";
        case Gfx10Opcode::V_READFIRSTLANE_B32: return "v_readfirstlane_b32";
        case Gfx10Opcode::V_MBCNT_LO_U32_B32: return "v_mbcnt_lo_u32_b32";
        case Gfx10Opcode::BUFFER_LOAD_DWORD: return "buffer_load_dword";
        case Gfx10Opcode::BUFFER_STORE_DWORD: return "buffer_store_dword";
        case Gfx10Opcode::BUFFER_ATOMIC_ADD: return "buffer_atomic_add";
        case Gfx10Opcode::IMAGE_BVH_INTERSECT_RAY: return "image_bvh_intersect_ray";
        case Gfx10Opcode::DS_WRITE_B32: return "ds_write_b32";
        case Gfx10Opcode::DS_READ_B32: return "ds_read_b32";
        case Gfx10Opcode::EXP_POS0: return "exp_pos0";
        case Gfx10Opcode::EXP_PARAM0: return "exp_param0";
        case Gfx10Opcode::EXP_MRT0: return "exp_mrt0";
        case Gfx10Opcode::EXP_PRIM: return "exp_prim";
        default: return "gfx10_op";
    }
}

void Gfx10Assembler::Emit(
    Gfx10Opcode op,
    Gfx10Operand dst,
    Gfx10Operand s0,
    Gfx10Operand s1,
    Gfx10Operand s2,
    int32_t imm,
    uint32_t flags) {
    Gfx10Instruction inst{};
    inst.pc_index = static_cast<uint32_t>(insts_.size());
    inst.format = Gfx10Decoder::FormatOf(op);
    inst.opcode = op;
    inst.dst = dst;
    inst.src[0] = s0;
    inst.src[1] = s1;
    inst.src[2] = s2;
    inst.src_count = (s2.kind != OperandKind::None) ? 3 : (s1.kind != OperandKind::None) ? 2 : (s0.kind != OperandKind::None) ? 1 : 0;
    inst.imm = imm;
    inst.flags = flags;
    insts_.push_back(inst);
}

void Gfx10Assembler::Emit4(
    Gfx10Opcode op,
    Gfx10Operand dst,
    Gfx10Operand s0,
    Gfx10Operand s1,
    Gfx10Operand s2,
    Gfx10Operand s3,
    int32_t imm,
    uint32_t flags) {
    Gfx10Instruction inst{};
    inst.pc_index = static_cast<uint32_t>(insts_.size());
    inst.format = Gfx10Decoder::FormatOf(op);
    inst.opcode = op;
    inst.dst = dst;
    inst.src[0] = s0;
    inst.src[1] = s1;
    inst.src[2] = s2;
    inst.src[3] = s3;
    inst.src_count = 4;
    inst.imm = imm;
    inst.flags = flags;
    insts_.push_back(inst);
}

void Gfx10Assembler::PatchBranch(uint32_t inst_index, int32_t target_inst_index) {
    if (inst_index < insts_.size()) {
        insts_[inst_index].imm = target_inst_index;
    }
}

std::vector<uint8_t> Gfx10Assembler::Encode() const {
    std::vector<uint8_t> out;
    out.reserve(8 + insts_.size() * 28);
    AppendU32(out, kIsaMagic);
    AppendU32(out, static_cast<uint32_t>(insts_.size()));

    for (const auto& ins : insts_) {
        const uint32_t hdr =
            (static_cast<uint32_t>(ins.opcode) & 0xFFFFu) |
            ((static_cast<uint32_t>(ins.format) & 0xFu) << 16) |
            ((static_cast<uint32_t>(ins.src_count) & 0x7u) << 20);
        uint32_t kind_mask = static_cast<uint32_t>(ins.dst.kind) & 0xFu;
        for (int i = 0; i < 4; ++i) {
            kind_mask |= (static_cast<uint32_t>(ins.src[i].kind) & 0xFu) << (4 + i * 4);
        }
        AppendU32(out, hdr);
        AppendU32(out, kind_mask);
        AppendU32(out, static_cast<uint32_t>(ins.dst.value));
        AppendU32(out, static_cast<uint32_t>(ins.imm));
        AppendU32(out, ins.flags);
        uint32_t lit_mask = 0u;
        for (int i = 0; i < 4; ++i) {
            if (NeedsLiteral(ins.src[i])) {
                lit_mask |= (1u << i);
            }
            (void)PackOperand(ins.src[i]);
        }
        AppendU32(out, lit_mask);
        for (uint8_t i = 0; i < ins.src_count; ++i) {
            AppendU32(out, static_cast<uint32_t>(ins.src[i].value));
        }
    }
    return out;
}

bool Gfx10Decoder::Decode(const uint8_t* data, size_t size, std::vector<Gfx10Instruction>& out, std::string& error) {
    if (!data || size < 8) {
        error = "GFX10 instruction stream too small";
        return false;
    }
    if (ReadU32(data) != kIsaMagic) {
        error = "invalid GFX10 instruction stream magic";
        return false;
    }
    const uint32_t count = ReadU32(data + 4);
    size_t pos = 8;
    out.clear();
    out.reserve(count);

    for (uint32_t idx = 0; idx < count; ++idx) {
        if (pos + 24 > size) {
            error = "truncated GFX10 instruction header";
            return false;
        }
        const uint32_t hdr = ReadU32(data + pos);
        const uint32_t kind_mask = ReadU32(data + pos + 4);
        const uint32_t dst_val = ReadU32(data + pos + 8);
        const int32_t imm = static_cast<int32_t>(ReadU32(data + pos + 12));
        const uint32_t flags = ReadU32(data + pos + 16);
        pos += 24;

        Gfx10Instruction ins{};
        ins.pc_index = idx;
        ins.opcode = static_cast<Gfx10Opcode>(hdr & 0xFFFFu);
        ins.format = static_cast<Gfx10Format>((hdr >> 16) & 0xFu);
        ins.src_count = static_cast<uint8_t>((hdr >> 20) & 0x7u);
        if (ins.src_count > 4) {
            error = "invalid GFX10 source operand count";
            return false;
        }
        ins.dst.kind = static_cast<OperandKind>(kind_mask & 0xFu);
        ins.dst.value = static_cast<int32_t>(dst_val);
        ins.imm = imm;
        ins.flags = flags;

        if (pos + static_cast<size_t>(ins.src_count) * 4u > size) {
            error = "truncated GFX10 source operand array";
            return false;
        }
        for (uint8_t s = 0; s < ins.src_count; ++s) {
            ins.src[s].kind = static_cast<OperandKind>((kind_mask >> (4 + s * 4)) & 0xFu);
            ins.src[s].value = static_cast<int32_t>(ReadU32(data + pos));
            pos += 4;
        }
        out.push_back(ins);
    }
    return true;
}

} // namespace krait::shader
