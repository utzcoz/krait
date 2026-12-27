// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_SHADER_GFX10_ISA_HPP
#define KRAIT_SHADER_GFX10_ISA_HPP

#include <cstdint>
#include <string>
#include <vector>

namespace krait::shader {

enum class Gfx10Format : uint8_t {
    SOP1,
    SOP2,
    SOPC,
    SOPK,
    SOPP,
    VOP1,
    VOP2,
    VOPC,
    VOP3,
    VOP3P,
    SMEM,
    MUBUF,
    MIMG,
    DS,
    EXP,
};

enum class Gfx10Opcode : uint16_t {
    Unknown = 0,

    /* SOP1 */
    S_MOV_B32,
    S_NOT_B32,
    S_AND_SAVEEXEC_B32,
    S_AND_SAVEEXEC_B64,
    S_MOV_B64,

    /* SOP2 */
    S_ADD_U32,
    S_SUB_U32,
    S_ADD_I32,
    S_SUB_I32,
    S_MIN_I32,
    S_MAX_I32,
    S_AND_B32,
    S_OR_B32,
    S_XOR_B32,
    S_AND_B64,
    S_OR_B64,
    S_XOR_B64,
    S_LSHL_B32,
    S_LSHR_B32,
    S_ASHR_I32,
    S_MUL_I32,
    S_CSELECT_B32,

    /* SOPC */
    S_CMP_EQ_I32,
    S_CMP_LG_I32,
    S_CMP_GT_I32,
    S_CMP_LT_I32,
    S_CMP_EQ_U32,
    S_CMP_LT_U32,
    S_CMP_GT_U32,

    /* SOPK */
    S_MOVK_I32,
    S_ADDK_I32,
    S_MULK_I32,
    S_CMPK_EQ_I32,
    S_CMPK_LT_I32,

    /* SOPP */
    S_NOP,
    S_ENDPGM,
    S_BRANCH,
    S_CBRANCH_SCC0,
    S_CBRANCH_SCC1,
    S_CBRANCH_VCCZ,
    S_CBRANCH_VCCNZ,
    S_CBRANCH_EXECZ,
    S_CBRANCH_EXECNZ,
    S_BARRIER,
    S_WAITCNT,

    /* VOP1 */
    V_MOV_B32,
    V_CVT_F32_I32,
    V_CVT_F32_U32,
    V_CVT_I32_F32,
    V_CVT_U32_F32,
    V_RCP_F32,
    V_RSQ_F32,
    V_SQRT_F32,
    V_FLOOR_F32,
    V_FRACT_F32,
    V_SIN_F32,
    V_COS_F32,
    V_NOT_B32,
    V_READFIRSTLANE_B32,

    /* VOP2 */
    V_CNDMASK_B32,
    V_ADD_F32,
    V_SUB_F32,
    V_SUBREV_F32,
    V_MUL_LEGACY_F32,
    V_MUL_F32,
    V_MIN_F32,
    V_MAX_F32,
    V_MIN_I32,
    V_MAX_I32,
    V_MIN_U32,
    V_MAX_U32,
    V_LSHRREV_B32,
    V_ASHRREV_I32,
    V_LSHLREV_B32,
    V_AND_B32,
    V_OR_B32,
    V_XOR_B32,
    V_FMAC_F32,
    V_ADD_NC_U32,
    V_SUB_NC_U32,

    /* VOPC */
    V_CMP_LT_F32,
    V_CMP_EQ_F32,
    V_CMP_LE_F32,
    V_CMP_GT_F32,
    V_CMP_GE_F32,
    V_CMP_LT_I32,
    V_CMP_EQ_I32,
    V_CMP_GT_I32,
    V_CMP_LT_U32,
    V_CMP_EQ_U32,
    V_CMP_GT_U32,

    /* VOP3 */
    V_FMA_F32,
    V_MAD_F32,
    V_MUL_LO_U32,
    V_ADD3_U32,
    V_LSHL_ADD_U32,
    V_MED3_F32,
    V_READLANE_B32,
    V_PERMLANE16_B32,
    V_MBCNT_LO_U32_B32,

    /* VOP3P */
    V_PK_ADD_F16,
    V_PK_MUL_F16,
    V_PK_FMA_F16,
    V_PK_ADD_U16,
    V_DOT2_F32_F16,
    V_DOT4_I32_I8,

    /* SMEM */
    S_LOAD_DWORD,
    S_LOAD_DWORDX2,
    S_LOAD_DWORDX4,
    S_BUFFER_LOAD_DWORD,

    /* MUBUF */
    BUFFER_LOAD_DWORD,
    BUFFER_LOAD_DWORDX4,
    BUFFER_STORE_DWORD,
    BUFFER_STORE_DWORDX4,
    BUFFER_ATOMIC_ADD,

    /* MIMG */
    IMAGE_LOAD,
    IMAGE_STORE,
    IMAGE_SAMPLE,
    IMAGE_BVH_INTERSECT_RAY,

    /* DS */
    DS_WRITE_B32,
    DS_READ_B32,
    DS_ADD_U32,
    DS_SWIZZLE_B32,

    /* EXP */
    EXP_MRT0,
    EXP_MRT1,
    EXP_MRTZ,
    EXP_POS0,
    EXP_PARAM0,
    EXP_PARAM1,
    EXP_PRIM,
};

enum class OperandKind : uint8_t {
    None = 0,
    Sgpr,
    Vgpr,
    InlineInt,
    InlineFloat,
    Literal,
    Exec,
    Vcc,
    Scc,
    M0,
    Null,
};

struct Gfx10Operand {
    OperandKind kind = OperandKind::None;
    int32_t value = 0; /* register index or integer literal / raw float bits */

    static Gfx10Operand Sgpr(uint32_t idx) { return {OperandKind::Sgpr, static_cast<int32_t>(idx)}; }
    static Gfx10Operand Vgpr(uint32_t idx) { return {OperandKind::Vgpr, static_cast<int32_t>(idx)}; }
    static Gfx10Operand Int(int32_t v) { return {OperandKind::InlineInt, v}; }
    static Gfx10Operand FloatBits(uint32_t bits) { return {OperandKind::InlineFloat, static_cast<int32_t>(bits)}; }
    static Gfx10Operand Lit(uint32_t bits) { return {OperandKind::Literal, static_cast<int32_t>(bits)}; }
    static Gfx10Operand Exec() { return {OperandKind::Exec, 0}; }
    static Gfx10Operand Vcc() { return {OperandKind::Vcc, 0}; }
    static Gfx10Operand Scc() { return {OperandKind::Scc, 0}; }
};

struct Gfx10Instruction {
    uint32_t pc_index = 0;
    Gfx10Format format = Gfx10Format::SOPP;
    Gfx10Opcode opcode = Gfx10Opcode::S_NOP;
    Gfx10Operand dst{};
    Gfx10Operand src[4]{};
    uint8_t src_count = 0;
    int32_t imm = 0;    /* branch target delta (insts), binding slot, offset, export target, etc. */
    uint32_t flags = 0; /* extra encoding flags (e.g. export en-mask, sampler/resource slot). */
};

/* Clean-room compact binary encoding for GFX10.3 instruction streams. */
class Gfx10Assembler {
  public:
    void Emit(Gfx10Opcode op, Gfx10Operand dst = {}, Gfx10Operand s0 = {}, Gfx10Operand s1 = {}, Gfx10Operand s2 = {},
              int32_t imm = 0, uint32_t flags = 0);
    void Emit4(Gfx10Opcode op, Gfx10Operand dst, Gfx10Operand s0, Gfx10Operand s1, Gfx10Operand s2, Gfx10Operand s3,
               int32_t imm = 0, uint32_t flags = 0);
    uint32_t InstructionCount() const { return static_cast<uint32_t>(insts_.size()); }
    void PatchBranch(uint32_t inst_index, int32_t target_inst_index);
    std::vector<uint8_t> Encode() const;
    std::vector<uint8_t> EncodeRawRdna2() const;

  private:
    std::vector<Gfx10Instruction> insts_;
};

class Gfx10Decoder {
  public:
    static bool Decode(const uint8_t* data, size_t size, std::vector<Gfx10Instruction>& out, std::string& error);
    static bool DecodeRawRdna2(const uint8_t* data, size_t size, std::vector<Gfx10Instruction>& out,
                               std::string& error);
    static Gfx10Format FormatOf(Gfx10Opcode op);
    static const char* OpcodeName(Gfx10Opcode op);
};

} // namespace krait::shader

#endif // KRAIT_SHADER_GFX10_ISA_HPP
