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
    if (op.kind == OperandKind::None)
        return 0u;
    if (op.kind == OperandKind::Sgpr)
        return static_cast<uint32_t>(op.value & 0x7Fu);
    if (op.kind == OperandKind::Vgpr)
        return 256u + static_cast<uint32_t>(op.value & 0xFFu);
    if (op.kind == OperandKind::Exec)
        return 126u;
    if (op.kind == OperandKind::Vcc)
        return 106u;
    if (op.kind == OperandKind::Scc)
        return 253u;
    if (op.kind == OperandKind::M0)
        return 124u;
    if (op.kind == OperandKind::Null)
        return 125u;
    return 255u; /* literal follows */
}

bool NeedsLiteral(const Gfx10Operand& op) {
    return op.kind == OperandKind::InlineInt || op.kind == OperandKind::InlineFloat || op.kind == OperandKind::Literal;
}

uint32_t EncodeRawSrc(const Gfx10Operand& op, bool& needs_lit, uint32_t& lit_word) {
    needs_lit = false;
    switch (op.kind) {
    case OperandKind::Sgpr:
        return static_cast<uint32_t>(op.value & 0x7Fu);
    case OperandKind::Vgpr:
        return 256u + static_cast<uint32_t>(op.value & 0xFFu);
    case OperandKind::Exec:
        return 126u;
    case OperandKind::Vcc:
        return 106u;
    case OperandKind::Scc:
        return 253u;
    case OperandKind::M0:
        return 124u;
    case OperandKind::Null:
        return 125u;
    case OperandKind::InlineInt:
        if (op.value >= 0 && op.value <= 64) {
            return 128u + static_cast<uint32_t>(op.value);
        }
        if (op.value >= -16 && op.value <= -1) {
            return 192u + static_cast<uint32_t>(-op.value);
        }
        needs_lit = true;
        lit_word = static_cast<uint32_t>(op.value);
        return 255u;
    case OperandKind::InlineFloat:
    case OperandKind::Literal:
        if (static_cast<uint32_t>(op.value) == 0u)
            return 128u;
        if (static_cast<uint32_t>(op.value) == 0x3F000000u)
            return 240u;
        if (static_cast<uint32_t>(op.value) == 0xBF000000u)
            return 241u;
        if (static_cast<uint32_t>(op.value) == 0x3F800000u)
            return 242u;
        if (static_cast<uint32_t>(op.value) == 0xBF800000u)
            return 243u;
        if (static_cast<uint32_t>(op.value) == 0x40000000u)
            return 244u;
        if (static_cast<uint32_t>(op.value) == 0xC0000000u)
            return 245u;
        if (static_cast<uint32_t>(op.value) == 0x40800000u)
            return 246u;
        if (static_cast<uint32_t>(op.value) == 0xC0800000u)
            return 247u;
        needs_lit = true;
        lit_word = static_cast<uint32_t>(op.value);
        return 255u;
    default:
        return 128u;
    }
}

Gfx10Operand DecodeRawSrc(uint32_t code, const uint8_t* data, size_t size, size_t& pos) {
    if (code >= 256u && code <= 511u) {
        return Gfx10Operand::Vgpr(code - 256u);
    }
    if (code <= 105u) {
        return Gfx10Operand::Sgpr(code);
    }
    if (code == 106u)
        return Gfx10Operand::Vcc();
    if (code == 124u)
        return {OperandKind::M0, 0};
    if (code == 125u)
        return {OperandKind::Null, 0};
    if (code == 126u)
        return Gfx10Operand::Exec();
    if (code == 253u)
        return Gfx10Operand::Scc();
    if (code >= 128u && code <= 192u) {
        return Gfx10Operand::Int(static_cast<int32_t>(code - 128u));
    }
    if (code >= 193u && code <= 208u) {
        return Gfx10Operand::Int(-static_cast<int32_t>(code - 192u));
    }
    if (code == 240u)
        return Gfx10Operand::FloatBits(0x3F000000u);
    if (code == 241u)
        return Gfx10Operand::FloatBits(0xBF000000u);
    if (code == 242u)
        return Gfx10Operand::FloatBits(0x3F800000u);
    if (code == 243u)
        return Gfx10Operand::FloatBits(0xBF800000u);
    if (code == 244u)
        return Gfx10Operand::FloatBits(0x40000000u);
    if (code == 245u)
        return Gfx10Operand::FloatBits(0xC0000000u);
    if (code == 246u)
        return Gfx10Operand::FloatBits(0x40800000u);
    if (code == 247u)
        return Gfx10Operand::FloatBits(0xC0800000u);
    if (code == 255u && pos + 4 <= size) {
        const uint32_t lit = ReadU32(data + pos);
        pos += 4;
        return Gfx10Operand::Lit(lit);
    }
    return Gfx10Operand::Int(0);
}

uint32_t RawOpCode(Gfx10Opcode op) {
    return static_cast<uint32_t>(op);
}

/* Map Krait opcode IDs into clean compact sub-opcode slots per GFX10.3 hardware format. */
uint32_t RawSubOp(Gfx10Opcode op) {
    switch (op) {
    case Gfx10Opcode::S_MOV_B32:
        return 0x03u;
    case Gfx10Opcode::S_MOV_B64:
        return 0x04u;
    case Gfx10Opcode::S_NOT_B32:
        return 0x1Eu;
    case Gfx10Opcode::S_AND_SAVEEXEC_B32:
        return 0x3Cu;
    case Gfx10Opcode::S_AND_SAVEEXEC_B64:
        return 0x24u;
    case Gfx10Opcode::S_ADD_U32:
        return 0x00u;
    case Gfx10Opcode::S_SUB_U32:
        return 0x01u;
    case Gfx10Opcode::S_ADD_I32:
        return 0x02u;
    case Gfx10Opcode::S_SUB_I32:
        return 0x03u;
    case Gfx10Opcode::S_AND_B32:
        return 0x0Eu;
    case Gfx10Opcode::S_OR_B32:
        return 0x10u;
    case Gfx10Opcode::S_XOR_B32:
        return 0x12u;
    case Gfx10Opcode::S_LSHL_B32:
        return 0x1Cu;
    case Gfx10Opcode::S_LSHR_B32:
        return 0x1Eu;
    case Gfx10Opcode::S_ASHR_I32:
        return 0x20u;
    case Gfx10Opcode::S_MUL_I32:
        return 0x2Cu;
    case Gfx10Opcode::S_CSELECT_B32:
        return 0x0Au;
    case Gfx10Opcode::S_NOP:
        return 0x00u;
    case Gfx10Opcode::S_ENDPGM:
        return 0x01u;
    case Gfx10Opcode::S_BRANCH:
        return 0x02u;
    case Gfx10Opcode::S_CBRANCH_SCC0:
        return 0x04u;
    case Gfx10Opcode::S_CBRANCH_SCC1:
        return 0x05u;
    case Gfx10Opcode::S_CBRANCH_VCCZ:
        return 0x06u;
    case Gfx10Opcode::S_CBRANCH_VCCNZ:
        return 0x07u;
    case Gfx10Opcode::S_CBRANCH_EXECZ:
        return 0x08u;
    case Gfx10Opcode::S_CBRANCH_EXECNZ:
        return 0x09u;
    case Gfx10Opcode::S_BARRIER:
        return 0x0Au;
    case Gfx10Opcode::S_WAITCNT:
        return 0x0Cu;
    case Gfx10Opcode::V_MOV_B32:
        return 0x01u;
    case Gfx10Opcode::V_READFIRSTLANE_B32:
        return 0x02u;
    case Gfx10Opcode::V_CVT_F32_I32:
        return 0x05u;
    case Gfx10Opcode::V_CVT_F32_U32:
        return 0x06u;
    case Gfx10Opcode::V_CVT_U32_F32:
        return 0x07u;
    case Gfx10Opcode::V_CVT_I32_F32:
        return 0x08u;
    case Gfx10Opcode::V_FRACT_F32:
        return 0x20u;
    case Gfx10Opcode::V_FLOOR_F32:
        return 0x24u;
    case Gfx10Opcode::V_SIN_F32:
        return 0x29u;
    case Gfx10Opcode::V_COS_F32:
        return 0x2Au;
    case Gfx10Opcode::V_RCP_F32:
        return 0x2Bu;
    case Gfx10Opcode::V_RSQ_F32:
        return 0x2Eu;
    case Gfx10Opcode::V_SQRT_F32:
        return 0x33u;
    case Gfx10Opcode::V_NOT_B32:
        return 0x37u;
    case Gfx10Opcode::V_CNDMASK_B32:
        return 0x01u;
    case Gfx10Opcode::V_ADD_F32:
        return 0x03u;
    case Gfx10Opcode::V_SUB_F32:
        return 0x04u;
    case Gfx10Opcode::V_SUBREV_F32:
        return 0x05u;
    case Gfx10Opcode::V_MUL_LEGACY_F32:
        return 0x07u;
    case Gfx10Opcode::V_MUL_F32:
        return 0x08u;
    case Gfx10Opcode::V_MIN_F32:
        return 0x0Fu;
    case Gfx10Opcode::V_MAX_F32:
        return 0x10u;
    case Gfx10Opcode::V_MIN_I32:
        return 0x11u;
    case Gfx10Opcode::V_MAX_I32:
        return 0x12u;
    case Gfx10Opcode::V_MIN_U32:
        return 0x13u;
    case Gfx10Opcode::V_MAX_U32:
        return 0x14u;
    case Gfx10Opcode::V_LSHRREV_B32:
        return 0x18u;
    case Gfx10Opcode::V_ASHRREV_I32:
        return 0x19u;
    case Gfx10Opcode::V_LSHLREV_B32:
        return 0x1Au;
    case Gfx10Opcode::V_AND_B32:
        return 0x1Bu;
    case Gfx10Opcode::V_OR_B32:
        return 0x1Cu;
    case Gfx10Opcode::V_XOR_B32:
        return 0x1Du;
    case Gfx10Opcode::V_ADD_NC_U32:
        return 0x25u;
    case Gfx10Opcode::V_SUB_NC_U32:
        return 0x26u;
    case Gfx10Opcode::V_FMAC_F32:
        return 0x2Bu;
    case Gfx10Opcode::V_MAD_F32:
        return 0x141u;
    case Gfx10Opcode::V_FMA_F32:
        return 0x14Bu;
    case Gfx10Opcode::V_MED3_F32:
        return 0x158u;
    case Gfx10Opcode::V_MUL_LO_U32:
        return 0x169u;
    case Gfx10Opcode::V_READLANE_B32:
        return 0x360u;
    case Gfx10Opcode::V_ADD3_U32:
        return 0x36Du;
    case Gfx10Opcode::V_LSHL_ADD_U32:
        return 0x36Eu;
    case Gfx10Opcode::V_MBCNT_LO_U32_B32:
        return 0x371u;
    case Gfx10Opcode::V_PERMLANE16_B32:
        return 0x377u;
    case Gfx10Opcode::BUFFER_LOAD_DWORD:
        return 0x0Cu;
    case Gfx10Opcode::BUFFER_STORE_DWORD:
        return 0x1Cu;
    case Gfx10Opcode::BUFFER_ATOMIC_ADD:
        return 0x32u;
    default:
        return RawOpCode(op) & 0x7Fu;
    }
}

Gfx10Opcode DecodeSop1Op(uint32_t op) {
    switch (op) {
    case 0x03u:
        return Gfx10Opcode::S_MOV_B32;
    case 0x04u:
        return Gfx10Opcode::S_MOV_B64;
    case 0x1Eu:
        return Gfx10Opcode::S_NOT_B32;
    case 0x24u:
        return Gfx10Opcode::S_AND_SAVEEXEC_B64;
    case 0x3Cu:
        return Gfx10Opcode::S_AND_SAVEEXEC_B32;
    default:
        return Gfx10Opcode::S_MOV_B32;
    }
}

Gfx10Opcode DecodeSop2Op(uint32_t op) {
    switch (op) {
    case 0x00u:
        return Gfx10Opcode::S_ADD_U32;
    case 0x01u:
        return Gfx10Opcode::S_SUB_U32;
    case 0x02u:
        return Gfx10Opcode::S_ADD_I32;
    case 0x03u:
        return Gfx10Opcode::S_SUB_I32;
    case 0x0Au:
        return Gfx10Opcode::S_CSELECT_B32;
    case 0x0Eu:
        return Gfx10Opcode::S_AND_B32;
    case 0x10u:
        return Gfx10Opcode::S_OR_B32;
    case 0x12u:
        return Gfx10Opcode::S_XOR_B32;
    case 0x1Cu:
        return Gfx10Opcode::S_LSHL_B32;
    case 0x1Eu:
        return Gfx10Opcode::S_LSHR_B32;
    case 0x20u:
        return Gfx10Opcode::S_ASHR_I32;
    case 0x2Cu:
        return Gfx10Opcode::S_MUL_I32;
    default:
        return Gfx10Opcode::S_ADD_U32;
    }
}

Gfx10Opcode DecodeSoppOp(uint32_t op) {
    switch (op) {
    case 0x00u:
        return Gfx10Opcode::S_NOP;
    case 0x01u:
        return Gfx10Opcode::S_ENDPGM;
    case 0x02u:
        return Gfx10Opcode::S_BRANCH;
    case 0x04u:
        return Gfx10Opcode::S_CBRANCH_SCC0;
    case 0x05u:
        return Gfx10Opcode::S_CBRANCH_SCC1;
    case 0x06u:
        return Gfx10Opcode::S_CBRANCH_VCCZ;
    case 0x07u:
        return Gfx10Opcode::S_CBRANCH_VCCNZ;
    case 0x08u:
        return Gfx10Opcode::S_CBRANCH_EXECZ;
    case 0x09u:
        return Gfx10Opcode::S_CBRANCH_EXECNZ;
    case 0x0Au:
        return Gfx10Opcode::S_BARRIER;
    case 0x0Cu:
        return Gfx10Opcode::S_WAITCNT;
    default:
        return Gfx10Opcode::S_NOP;
    }
}

Gfx10Opcode DecodeVop1Op(uint32_t op) {
    switch (op) {
    case 0x01u:
        return Gfx10Opcode::V_MOV_B32;
    case 0x02u:
        return Gfx10Opcode::V_READFIRSTLANE_B32;
    case 0x05u:
        return Gfx10Opcode::V_CVT_F32_I32;
    case 0x06u:
        return Gfx10Opcode::V_CVT_F32_U32;
    case 0x07u:
        return Gfx10Opcode::V_CVT_U32_F32;
    case 0x08u:
        return Gfx10Opcode::V_CVT_I32_F32;
    case 0x20u:
        return Gfx10Opcode::V_FRACT_F32;
    case 0x24u:
        return Gfx10Opcode::V_FLOOR_F32;
    case 0x29u:
        return Gfx10Opcode::V_SIN_F32;
    case 0x2Au:
        return Gfx10Opcode::V_COS_F32;
    case 0x2Bu:
        return Gfx10Opcode::V_RCP_F32;
    case 0x2Eu:
        return Gfx10Opcode::V_RSQ_F32;
    case 0x33u:
        return Gfx10Opcode::V_SQRT_F32;
    case 0x37u:
        return Gfx10Opcode::V_NOT_B32;
    default:
        return Gfx10Opcode::V_MOV_B32;
    }
}

Gfx10Opcode DecodeVop2Op(uint32_t op) {
    switch (op) {
    case 0x01u:
        return Gfx10Opcode::V_CNDMASK_B32;
    case 0x03u:
        return Gfx10Opcode::V_ADD_F32;
    case 0x04u:
        return Gfx10Opcode::V_SUB_F32;
    case 0x05u:
        return Gfx10Opcode::V_SUBREV_F32;
    case 0x07u:
        return Gfx10Opcode::V_MUL_LEGACY_F32;
    case 0x08u:
        return Gfx10Opcode::V_MUL_F32;
    case 0x0Fu:
        return Gfx10Opcode::V_MIN_F32;
    case 0x10u:
        return Gfx10Opcode::V_MAX_F32;
    case 0x11u:
        return Gfx10Opcode::V_MIN_I32;
    case 0x12u:
        return Gfx10Opcode::V_MAX_I32;
    case 0x13u:
        return Gfx10Opcode::V_MIN_U32;
    case 0x14u:
        return Gfx10Opcode::V_MAX_U32;
    case 0x18u:
        return Gfx10Opcode::V_LSHRREV_B32;
    case 0x19u:
        return Gfx10Opcode::V_ASHRREV_I32;
    case 0x1Au:
        return Gfx10Opcode::V_LSHLREV_B32;
    case 0x1Bu:
        return Gfx10Opcode::V_AND_B32;
    case 0x1Cu:
        return Gfx10Opcode::V_OR_B32;
    case 0x1Du:
        return Gfx10Opcode::V_XOR_B32;
    case 0x25u:
        return Gfx10Opcode::V_ADD_NC_U32;
    case 0x26u:
        return Gfx10Opcode::V_SUB_NC_U32;
    case 0x2Bu:
        return Gfx10Opcode::V_FMAC_F32;
    default:
        return Gfx10Opcode::V_ADD_NC_U32;
    }
}

Gfx10Opcode DecodeVop3Op(uint32_t op) {
    switch (op) {
    case 0x141u:
        return Gfx10Opcode::V_MAD_F32;
    case 0x14Bu:
        return Gfx10Opcode::V_FMA_F32;
    case 0x158u:
        return Gfx10Opcode::V_MED3_F32;
    case 0x169u:
        return Gfx10Opcode::V_MUL_LO_U32;
    case 0x360u:
        return Gfx10Opcode::V_READLANE_B32;
    case 0x36Du:
        return Gfx10Opcode::V_ADD3_U32;
    case 0x36Eu:
        return Gfx10Opcode::V_LSHL_ADD_U32;
    case 0x371u:
        return Gfx10Opcode::V_MBCNT_LO_U32_B32;
    case 0x377u:
        return Gfx10Opcode::V_PERMLANE16_B32;
    default:
        return Gfx10Opcode::V_FMA_F32;
    }
}

Gfx10Opcode DecodeMubufOp(uint32_t op) {
    switch (op) {
    case 0x0Cu:
        return Gfx10Opcode::BUFFER_LOAD_DWORD;
    case 0x1Cu:
        return Gfx10Opcode::BUFFER_STORE_DWORD;
    case 0x32u:
        return Gfx10Opcode::BUFFER_ATOMIC_ADD;
    default:
        return Gfx10Opcode::BUFFER_LOAD_DWORD;
    }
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
    case Gfx10Opcode::S_MOV_B32:
        return "s_mov_b32";
    case Gfx10Opcode::S_AND_SAVEEXEC_B32:
        return "s_and_saveexec_b32";
    case Gfx10Opcode::S_AND_SAVEEXEC_B64:
        return "s_and_saveexec_b64";
    case Gfx10Opcode::S_OR_B32:
        return "s_or_b32";
    case Gfx10Opcode::S_OR_B64:
        return "s_or_b64";
    case Gfx10Opcode::S_BARRIER:
        return "s_barrier";
    case Gfx10Opcode::S_ENDPGM:
        return "s_endpgm";
    case Gfx10Opcode::S_BRANCH:
        return "s_branch";
    case Gfx10Opcode::S_CBRANCH_EXECZ:
        return "s_cbranch_execz";
    case Gfx10Opcode::V_ADD_F32:
        return "v_add_f32";
    case Gfx10Opcode::V_MUL_F32:
        return "v_mul_f32";
    case Gfx10Opcode::V_FMA_F32:
        return "v_fma_f32";
    case Gfx10Opcode::V_PK_ADD_F16:
        return "v_pk_add_f16";
    case Gfx10Opcode::V_DOT2_F32_F16:
        return "v_dot2_f32_f16";
    case Gfx10Opcode::V_READFIRSTLANE_B32:
        return "v_readfirstlane_b32";
    case Gfx10Opcode::V_MBCNT_LO_U32_B32:
        return "v_mbcnt_lo_u32_b32";
    case Gfx10Opcode::BUFFER_LOAD_DWORD:
        return "buffer_load_dword";
    case Gfx10Opcode::BUFFER_STORE_DWORD:
        return "buffer_store_dword";
    case Gfx10Opcode::BUFFER_ATOMIC_ADD:
        return "buffer_atomic_add";
    case Gfx10Opcode::IMAGE_BVH_INTERSECT_RAY:
        return "image_bvh_intersect_ray";
    case Gfx10Opcode::DS_WRITE_B32:
        return "ds_write_b32";
    case Gfx10Opcode::DS_READ_B32:
        return "ds_read_b32";
    case Gfx10Opcode::EXP_POS0:
        return "exp_pos0";
    case Gfx10Opcode::EXP_PARAM0:
        return "exp_param0";
    case Gfx10Opcode::EXP_MRT0:
        return "exp_mrt0";
    case Gfx10Opcode::EXP_PRIM:
        return "exp_prim";
    default:
        return "gfx10_op";
    }
}

void Gfx10Assembler::Emit(Gfx10Opcode op, Gfx10Operand dst, Gfx10Operand s0, Gfx10Operand s1, Gfx10Operand s2,
                          int32_t imm, uint32_t flags) {
    Gfx10Instruction inst{};
    inst.pc_index = static_cast<uint32_t>(insts_.size());
    inst.format = Gfx10Decoder::FormatOf(op);
    inst.opcode = op;
    inst.dst = dst;
    inst.src[0] = s0;
    inst.src[1] = s1;
    inst.src[2] = s2;
    inst.src_count = (s2.kind != OperandKind::None)   ? 3
                     : (s1.kind != OperandKind::None) ? 2
                     : (s0.kind != OperandKind::None) ? 1
                                                      : 0;
    inst.imm = imm;
    inst.flags = flags;
    insts_.push_back(inst);
}

void Gfx10Assembler::Emit4(Gfx10Opcode op, Gfx10Operand dst, Gfx10Operand s0, Gfx10Operand s1, Gfx10Operand s2,
                           Gfx10Operand s3, int32_t imm, uint32_t flags) {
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
        const uint32_t hdr = (static_cast<uint32_t>(ins.opcode) & 0xFFFFu) |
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

std::vector<uint8_t> Gfx10Assembler::EncodeRawRdna2() const {
    std::vector<uint8_t> out;
    out.reserve(insts_.size() * 8);
    for (const auto& ins : insts_) {
        bool l0 = false, l1 = false, l2 = false;
        uint32_t lit0 = 0, lit1 = 0, lit2 = 0;
        const uint32_t dst_raw = ins.dst.kind == OperandKind::Vgpr ? static_cast<uint32_t>(ins.dst.value & 0xFFu)
                                                                   : static_cast<uint32_t>(ins.dst.value & 0x7Fu);
        switch (ins.format) {
        case Gfx10Format::SOPP: {
            const uint32_t op = RawSubOp(ins.opcode) & 0x7Fu;
            const uint32_t dw = (0x17Fu << 23) | (op << 16) | (static_cast<uint32_t>(ins.imm) & 0xFFFFu);
            AppendU32(out, dw);
            break;
        }
        case Gfx10Format::SOP1: {
            const uint32_t s0 = EncodeRawSrc(ins.src[0], l0, lit0) & 0xFFu;
            const uint32_t op = RawSubOp(ins.opcode) & 0xFFu;
            const uint32_t dw = (0x17Du << 23) | ((dst_raw & 0x7Fu) << 16) | (op << 8) | s0;
            AppendU32(out, dw);
            if (l0)
                AppendU32(out, lit0);
            break;
        }
        case Gfx10Format::SOP2: {
            const uint32_t s0 = EncodeRawSrc(ins.src[0], l0, lit0) & 0xFFu;
            const uint32_t s1 = EncodeRawSrc(ins.src[1], l1, lit1) & 0xFFu;
            const uint32_t op = RawSubOp(ins.opcode) & 0x7Fu;
            const uint32_t dw = (0x2u << 30) | (op << 23) | ((dst_raw & 0x7Fu) << 16) | (s1 << 8) | s0;
            AppendU32(out, dw);
            if (l0)
                AppendU32(out, lit0);
            if (l1)
                AppendU32(out, lit1);
            break;
        }
        case Gfx10Format::VOP1: {
            const uint32_t s0 = EncodeRawSrc(ins.src[0], l0, lit0) & 0x1FFu;
            const uint32_t op = RawSubOp(ins.opcode) & 0xFFu;
            const uint32_t dw = (0x3Fu << 25) | ((dst_raw & 0xFFu) << 17) | (op << 9) | s0;
            AppendU32(out, dw);
            if (l0)
                AppendU32(out, lit0);
            break;
        }
        case Gfx10Format::VOP2: {
            if (ins.src[1].kind != OperandKind::Vgpr) {
                const uint32_t s0 = EncodeRawSrc(ins.src[0], l0, lit0) & 0x1FFu;
                const uint32_t s1 = EncodeRawSrc(ins.src[1], l1, lit1) & 0x1FFu;
                const uint32_t op = 0x100u + (RawSubOp(ins.opcode) & 0x3Fu);
                const uint32_t dw0 = (0x35u << 26) | (op << 16) | (dst_raw & 0xFFu);
                const uint32_t dw1 = s0 | (s1 << 9);
                AppendU32(out, dw0);
                AppendU32(out, dw1);
                if (l0)
                    AppendU32(out, lit0);
                if (l1)
                    AppendU32(out, lit1);
                break;
            }
            const uint32_t s0 = EncodeRawSrc(ins.src[0], l0, lit0) & 0x1FFu;
            const uint32_t v1 = static_cast<uint32_t>(ins.src[1].value & 0xFFu);
            const uint32_t op = RawSubOp(ins.opcode) & 0x3Fu;
            const uint32_t dw = (op << 25) | ((dst_raw & 0xFFu) << 17) | (v1 << 9) | s0;
            AppendU32(out, dw);
            if (l0)
                AppendU32(out, lit0);
            break;
        }
        case Gfx10Format::VOP3: {
            const uint32_t s0 = EncodeRawSrc(ins.src[0], l0, lit0) & 0x1FFu;
            const uint32_t s1 = EncodeRawSrc(ins.src[1], l1, lit1) & 0x1FFu;
            const uint32_t s2 = EncodeRawSrc(ins.src[2], l2, lit2) & 0x1FFu;
            const uint32_t op = RawSubOp(ins.opcode) & 0x3FFu;
            const uint32_t dw0 = (0x35u << 26) | (op << 16) | (dst_raw & 0xFFu);
            const uint32_t dw1 = s0 | (s1 << 9) | (s2 << 18);
            AppendU32(out, dw0);
            AppendU32(out, dw1);
            if (l0)
                AppendU32(out, lit0);
            if (l1)
                AppendU32(out, lit1);
            if (l2)
                AppendU32(out, lit2);
            break;
        }
        case Gfx10Format::MUBUF: {
            const uint32_t op = RawSubOp(ins.opcode) & 0x7Fu;
            const uint32_t vaddr = static_cast<uint32_t>(ins.src[0].value & 0xFFu);
            const uint32_t vdata =
                (ins.opcode == Gfx10Opcode::BUFFER_STORE_DWORD || ins.opcode == Gfx10Opcode::BUFFER_ATOMIC_ADD)
                    ? static_cast<uint32_t>(ins.src[1].value & 0xFFu)
                    : (dst_raw & 0xFFu);
            const uint32_t dw0 = (0x38u << 26) | (op << 18) | (static_cast<uint32_t>(ins.imm) & 0xFFFu);
            const uint32_t dw1 = vaddr | (vdata << 8) | ((dst_raw & 0xFFu) << 24);
            AppendU32(out, dw0);
            AppendU32(out, dw1);
            break;
        }
        default: {
            const uint32_t dw = (0x17Fu << 23) | (0x00u << 16);
            AppendU32(out, dw);
            break;
        }
        }
    }
    return out;
}

bool Gfx10Decoder::DecodeRawRdna2(const uint8_t* data, size_t size, std::vector<Gfx10Instruction>& out,
                                  std::string& error) {
    if (!data || size < 4 || (size % 4) != 0) {
        error = "raw RDNA2 microcode must be non-empty and 4-byte aligned";
        return false;
    }
    out.clear();
    size_t pos = 0;
    while (pos + 4 <= size) {
        const uint32_t dw0 = ReadU32(data + pos);
        pos += 4;
        Gfx10Instruction ins{};
        ins.pc_index = static_cast<uint32_t>(out.size());

        if ((dw0 >> 23) == 0x17Fu) {
            ins.format = Gfx10Format::SOPP;
            ins.opcode = DecodeSoppOp((dw0 >> 16) & 0x7Fu);
            ins.imm = static_cast<int16_t>(dw0 & 0xFFFFu);
        } else if ((dw0 >> 23) == 0x17Du) {
            ins.format = Gfx10Format::SOP1;
            ins.opcode = DecodeSop1Op((dw0 >> 8) & 0xFFu);
            ins.dst = Gfx10Operand::Sgpr((dw0 >> 16) & 0x7Fu);
            ins.src[0] = DecodeRawSrc(dw0 & 0xFFu, data, size, pos);
            ins.src_count = 1;
        } else if ((dw0 >> 30) == 0x2u && (dw0 >> 28) != 0xBu) {
            ins.format = Gfx10Format::SOP2;
            ins.opcode = DecodeSop2Op((dw0 >> 23) & 0x7Fu);
            ins.dst = Gfx10Operand::Sgpr((dw0 >> 16) & 0x7Fu);
            ins.src[0] = DecodeRawSrc(dw0 & 0xFFu, data, size, pos);
            ins.src[1] = DecodeRawSrc((dw0 >> 8) & 0xFFu, data, size, pos);
            ins.src_count = 2;
        } else if ((dw0 >> 25) == 0x3Fu) {
            ins.format = Gfx10Format::VOP1;
            ins.opcode = DecodeVop1Op((dw0 >> 9) & 0xFFu);
            ins.dst = (ins.opcode == Gfx10Opcode::V_READFIRSTLANE_B32) ? Gfx10Operand::Sgpr((dw0 >> 17) & 0x7Fu)
                                                                       : Gfx10Operand::Vgpr((dw0 >> 17) & 0xFFu);
            ins.src[0] = DecodeRawSrc(dw0 & 0x1FFu, data, size, pos);
            ins.src_count = 1;
        } else if ((dw0 >> 31) == 0u && (dw0 >> 25) != 0x3Eu) {
            ins.format = Gfx10Format::VOP2;
            ins.opcode = DecodeVop2Op((dw0 >> 25) & 0x3Fu);
            ins.dst = Gfx10Operand::Vgpr((dw0 >> 17) & 0xFFu);
            ins.src[0] = DecodeRawSrc(dw0 & 0x1FFu, data, size, pos);
            ins.src[1] = Gfx10Operand::Vgpr((dw0 >> 9) & 0xFFu);
            ins.src_count = 2;
        } else if ((dw0 >> 26) == 0x35u) {
            if (pos + 4 > size) {
                error = "truncated VOP3 instruction";
                return false;
            }
            const uint32_t dw1 = ReadU32(data + pos);
            pos += 4;
            const uint32_t vop3_op = (dw0 >> 16) & 0x3FFu;
            ins.dst = Gfx10Operand::Vgpr(dw0 & 0xFFu);
            if (vop3_op >= 0x100u && vop3_op < 0x140u) {
                ins.format = Gfx10Format::VOP2;
                ins.opcode = DecodeVop2Op(vop3_op - 0x100u);
                ins.src[0] = DecodeRawSrc(dw1 & 0x1FFu, data, size, pos);
                ins.src[1] = DecodeRawSrc((dw1 >> 9) & 0x1FFu, data, size, pos);
                ins.src_count = 2;
            } else {
                ins.format = Gfx10Format::VOP3;
                ins.opcode = DecodeVop3Op(vop3_op);
                if (ins.opcode == Gfx10Opcode::V_READLANE_B32) {
                    ins.dst = Gfx10Operand::Sgpr(dw0 & 0x7Fu);
                }
                ins.src[0] = DecodeRawSrc(dw1 & 0x1FFu, data, size, pos);
                ins.src[1] = DecodeRawSrc((dw1 >> 9) & 0x1FFu, data, size, pos);
                ins.src[2] = DecodeRawSrc((dw1 >> 18) & 0x1FFu, data, size, pos);
                ins.src_count = 3;
            }
        } else if ((dw0 >> 26) == 0x38u) {
            if (pos + 4 > size) {
                error = "truncated MUBUF instruction";
                return false;
            }
            const uint32_t dw1 = ReadU32(data + pos);
            pos += 4;
            ins.format = Gfx10Format::MUBUF;
            ins.opcode = DecodeMubufOp((dw0 >> 18) & 0x7Fu);
            ins.imm = static_cast<int32_t>(dw0 & 0xFFFu);
            const uint32_t vaddr = dw1 & 0xFFu;
            const uint32_t vdata = (dw1 >> 8) & 0xFFu;
            if (ins.opcode == Gfx10Opcode::BUFFER_STORE_DWORD || ins.opcode == Gfx10Opcode::BUFFER_ATOMIC_ADD) {
                ins.dst = Gfx10Operand::Vgpr((dw1 >> 24) & 0xFFu);
                ins.src[0] = Gfx10Operand::Vgpr(vaddr);
                ins.src[1] = Gfx10Operand::Vgpr(vdata);
                ins.src_count = 2;
            } else {
                ins.dst = Gfx10Operand::Vgpr(vdata);
                ins.src[0] = Gfx10Operand::Vgpr(vaddr);
                ins.src_count = 1;
            }
        } else {
            ins.format = Gfx10Format::SOPP;
            ins.opcode = Gfx10Opcode::S_NOP;
        }
        out.push_back(ins);
    }
    return true;
}

bool Gfx10Decoder::Decode(const uint8_t* data, size_t size, std::vector<Gfx10Instruction>& out, std::string& error) {
    if (!data || size < 4) {
        error = "GFX10 instruction stream too small";
        return false;
    }
    if (size < 8 || ReadU32(data) != kIsaMagic) {
        return DecodeRawRdna2(data, size, out, error);
    }
    const uint32_t count = ReadU32(data + 4);
    if (count > (size - 8u) / 24u) {
        error = "GFX10 instruction count exceeds buffer bounds";
        return false;
    }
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
        ins.format = Gfx10Decoder::FormatOf(ins.opcode);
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
