// SPDX-License-Identifier: GPL-3.0-only

const ISA_MAGIC: u32 = 0x3158_4647; // "GFX1"

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Gfx10Format {
    Sop1,
    Sop2,
    Sopc,
    Sopk,
    Sopp,
    Vop1,
    Vop2,
    Vopc,
    Vop3,
    Vop3p,
    Smem,
    Mubuf,
    Mimg,
    Ds,
    Exp,
}

#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Gfx10Opcode {
    Unknown = 0,

    // SOP1
    S_MOV_B32,
    S_NOT_B32,
    S_AND_SAVEEXEC_B32,
    S_AND_SAVEEXEC_B64,
    S_MOV_B64,

    // SOP2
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

    // SOPC
    S_CMP_EQ_I32,
    S_CMP_LG_I32,
    S_CMP_GT_I32,
    S_CMP_LT_I32,
    S_CMP_EQ_U32,
    S_CMP_LT_U32,
    S_CMP_GT_U32,

    // SOPK
    S_MOVK_I32,
    S_ADDK_I32,
    S_MULK_I32,
    S_CMPK_EQ_I32,
    S_CMPK_LT_I32,

    // SOPP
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

    // VOP1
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

    // VOP2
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

    // VOPC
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

    // VOP3
    V_FMA_F32,
    V_MAD_F32,
    V_MUL_LO_U32,
    V_ADD3_U32,
    V_LSHL_ADD_U32,
    V_MED3_F32,
    V_READLANE_B32,
    V_PERMLANE16_B32,
    V_MBCNT_LO_U32_B32,

    // VOP3P
    V_PK_ADD_F16,
    V_PK_MUL_F16,
    V_PK_FMA_F16,
    V_PK_ADD_U16,
    V_DOT2_F32_F16,
    V_DOT4_I32_I8,

    // SMEM
    S_LOAD_DWORD,
    S_LOAD_DWORDX2,
    S_LOAD_DWORDX4,
    S_BUFFER_LOAD_DWORD,

    // MUBUF
    BUFFER_LOAD_DWORD,
    BUFFER_LOAD_DWORDX4,
    BUFFER_STORE_DWORD,
    BUFFER_STORE_DWORDX4,
    BUFFER_ATOMIC_ADD,

    // MIMG
    IMAGE_LOAD,
    IMAGE_STORE,
    IMAGE_SAMPLE,
    IMAGE_BVH_INTERSECT_RAY,

    // DS
    DS_WRITE_B32,
    DS_READ_B32,
    DS_ADD_U32,
    DS_SWIZZLE_B32,

    // EXP
    EXP_MRT0,
    EXP_MRT1,
    EXP_MRTZ,
    EXP_POS0,
    EXP_PARAM0,
    EXP_PARAM1,
    EXP_PRIM,
}

impl Gfx10Opcode {
    pub fn from_u16(raw: u16) -> Option<Self> {
        const TABLE: &[Gfx10Opcode] = &[
            Gfx10Opcode::Unknown,
            Gfx10Opcode::S_MOV_B32,
            Gfx10Opcode::S_NOT_B32,
            Gfx10Opcode::S_AND_SAVEEXEC_B32,
            Gfx10Opcode::S_AND_SAVEEXEC_B64,
            Gfx10Opcode::S_MOV_B64,
            Gfx10Opcode::S_ADD_U32,
            Gfx10Opcode::S_SUB_U32,
            Gfx10Opcode::S_ADD_I32,
            Gfx10Opcode::S_SUB_I32,
            Gfx10Opcode::S_MIN_I32,
            Gfx10Opcode::S_MAX_I32,
            Gfx10Opcode::S_AND_B32,
            Gfx10Opcode::S_OR_B32,
            Gfx10Opcode::S_XOR_B32,
            Gfx10Opcode::S_AND_B64,
            Gfx10Opcode::S_OR_B64,
            Gfx10Opcode::S_XOR_B64,
            Gfx10Opcode::S_LSHL_B32,
            Gfx10Opcode::S_LSHR_B32,
            Gfx10Opcode::S_ASHR_I32,
            Gfx10Opcode::S_MUL_I32,
            Gfx10Opcode::S_CSELECT_B32,
            Gfx10Opcode::S_CMP_EQ_I32,
            Gfx10Opcode::S_CMP_LG_I32,
            Gfx10Opcode::S_CMP_GT_I32,
            Gfx10Opcode::S_CMP_LT_I32,
            Gfx10Opcode::S_CMP_EQ_U32,
            Gfx10Opcode::S_CMP_LT_U32,
            Gfx10Opcode::S_CMP_GT_U32,
            Gfx10Opcode::S_MOVK_I32,
            Gfx10Opcode::S_ADDK_I32,
            Gfx10Opcode::S_MULK_I32,
            Gfx10Opcode::S_CMPK_EQ_I32,
            Gfx10Opcode::S_CMPK_LT_I32,
            Gfx10Opcode::S_NOP,
            Gfx10Opcode::S_ENDPGM,
            Gfx10Opcode::S_BRANCH,
            Gfx10Opcode::S_CBRANCH_SCC0,
            Gfx10Opcode::S_CBRANCH_SCC1,
            Gfx10Opcode::S_CBRANCH_VCCZ,
            Gfx10Opcode::S_CBRANCH_VCCNZ,
            Gfx10Opcode::S_CBRANCH_EXECZ,
            Gfx10Opcode::S_CBRANCH_EXECNZ,
            Gfx10Opcode::S_BARRIER,
            Gfx10Opcode::S_WAITCNT,
            Gfx10Opcode::V_MOV_B32,
            Gfx10Opcode::V_CVT_F32_I32,
            Gfx10Opcode::V_CVT_F32_U32,
            Gfx10Opcode::V_CVT_I32_F32,
            Gfx10Opcode::V_CVT_U32_F32,
            Gfx10Opcode::V_RCP_F32,
            Gfx10Opcode::V_RSQ_F32,
            Gfx10Opcode::V_SQRT_F32,
            Gfx10Opcode::V_FLOOR_F32,
            Gfx10Opcode::V_FRACT_F32,
            Gfx10Opcode::V_SIN_F32,
            Gfx10Opcode::V_COS_F32,
            Gfx10Opcode::V_NOT_B32,
            Gfx10Opcode::V_READFIRSTLANE_B32,
            Gfx10Opcode::V_CNDMASK_B32,
            Gfx10Opcode::V_ADD_F32,
            Gfx10Opcode::V_SUB_F32,
            Gfx10Opcode::V_SUBREV_F32,
            Gfx10Opcode::V_MUL_LEGACY_F32,
            Gfx10Opcode::V_MUL_F32,
            Gfx10Opcode::V_MIN_F32,
            Gfx10Opcode::V_MAX_F32,
            Gfx10Opcode::V_MIN_I32,
            Gfx10Opcode::V_MAX_I32,
            Gfx10Opcode::V_MIN_U32,
            Gfx10Opcode::V_MAX_U32,
            Gfx10Opcode::V_LSHRREV_B32,
            Gfx10Opcode::V_ASHRREV_I32,
            Gfx10Opcode::V_LSHLREV_B32,
            Gfx10Opcode::V_AND_B32,
            Gfx10Opcode::V_OR_B32,
            Gfx10Opcode::V_XOR_B32,
            Gfx10Opcode::V_FMAC_F32,
            Gfx10Opcode::V_ADD_NC_U32,
            Gfx10Opcode::V_SUB_NC_U32,
            Gfx10Opcode::V_CMP_LT_F32,
            Gfx10Opcode::V_CMP_EQ_F32,
            Gfx10Opcode::V_CMP_LE_F32,
            Gfx10Opcode::V_CMP_GT_F32,
            Gfx10Opcode::V_CMP_GE_F32,
            Gfx10Opcode::V_CMP_LT_I32,
            Gfx10Opcode::V_CMP_EQ_I32,
            Gfx10Opcode::V_CMP_GT_I32,
            Gfx10Opcode::V_CMP_LT_U32,
            Gfx10Opcode::V_CMP_EQ_U32,
            Gfx10Opcode::V_CMP_GT_U32,
            Gfx10Opcode::V_FMA_F32,
            Gfx10Opcode::V_MAD_F32,
            Gfx10Opcode::V_MUL_LO_U32,
            Gfx10Opcode::V_ADD3_U32,
            Gfx10Opcode::V_LSHL_ADD_U32,
            Gfx10Opcode::V_MED3_F32,
            Gfx10Opcode::V_READLANE_B32,
            Gfx10Opcode::V_PERMLANE16_B32,
            Gfx10Opcode::V_MBCNT_LO_U32_B32,
            Gfx10Opcode::V_PK_ADD_F16,
            Gfx10Opcode::V_PK_MUL_F16,
            Gfx10Opcode::V_PK_FMA_F16,
            Gfx10Opcode::V_PK_ADD_U16,
            Gfx10Opcode::V_DOT2_F32_F16,
            Gfx10Opcode::V_DOT4_I32_I8,
            Gfx10Opcode::S_LOAD_DWORD,
            Gfx10Opcode::S_LOAD_DWORDX2,
            Gfx10Opcode::S_LOAD_DWORDX4,
            Gfx10Opcode::S_BUFFER_LOAD_DWORD,
            Gfx10Opcode::BUFFER_LOAD_DWORD,
            Gfx10Opcode::BUFFER_LOAD_DWORDX4,
            Gfx10Opcode::BUFFER_STORE_DWORD,
            Gfx10Opcode::BUFFER_STORE_DWORDX4,
            Gfx10Opcode::BUFFER_ATOMIC_ADD,
            Gfx10Opcode::IMAGE_LOAD,
            Gfx10Opcode::IMAGE_STORE,
            Gfx10Opcode::IMAGE_SAMPLE,
            Gfx10Opcode::IMAGE_BVH_INTERSECT_RAY,
            Gfx10Opcode::DS_WRITE_B32,
            Gfx10Opcode::DS_READ_B32,
            Gfx10Opcode::DS_ADD_U32,
            Gfx10Opcode::DS_SWIZZLE_B32,
            Gfx10Opcode::EXP_MRT0,
            Gfx10Opcode::EXP_MRT1,
            Gfx10Opcode::EXP_MRTZ,
            Gfx10Opcode::EXP_POS0,
            Gfx10Opcode::EXP_PARAM0,
            Gfx10Opcode::EXP_PARAM1,
            Gfx10Opcode::EXP_PRIM,
        ];
        if raw == 0 {
            return None;
        }
        let op = *TABLE.get(raw as usize)?;
        debug_assert_eq!(op as u16, raw);
        Some(op)
    }

    pub fn is_branch(self) -> bool {
        matches!(
            self,
            Self::S_BRANCH
                | Self::S_CBRANCH_SCC0
                | Self::S_CBRANCH_SCC1
                | Self::S_CBRANCH_VCCZ
                | Self::S_CBRANCH_VCCNZ
                | Self::S_CBRANCH_EXECZ
                | Self::S_CBRANCH_EXECNZ
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum OperandKind {
    #[default]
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
}

impl OperandKind {
    pub fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::Sgpr),
            2 => Some(Self::Vgpr),
            3 => Some(Self::InlineInt),
            4 => Some(Self::InlineFloat),
            5 => Some(Self::Literal),
            6 => Some(Self::Exec),
            7 => Some(Self::Vcc),
            8 => Some(Self::Scc),
            9 => Some(Self::M0),
            10 => Some(Self::Null),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gfx10Operand {
    pub kind: OperandKind,
    pub value: i32,
}

impl Gfx10Operand {
    pub const fn none() -> Self {
        Self {
            kind: OperandKind::None,
            value: 0,
        }
    }
    pub const fn sgpr(idx: u32) -> Self {
        Self {
            kind: OperandKind::Sgpr,
            value: idx as i32,
        }
    }
    pub const fn vgpr(idx: u32) -> Self {
        Self {
            kind: OperandKind::Vgpr,
            value: idx as i32,
        }
    }
    pub const fn int(v: i32) -> Self {
        Self {
            kind: OperandKind::InlineInt,
            value: v,
        }
    }
    pub const fn float_bits(bits: u32) -> Self {
        Self {
            kind: OperandKind::InlineFloat,
            value: bits as i32,
        }
    }
    pub const fn lit(bits: u32) -> Self {
        Self {
            kind: OperandKind::Literal,
            value: bits as i32,
        }
    }
    pub const fn exec() -> Self {
        Self {
            kind: OperandKind::Exec,
            value: 0,
        }
    }
    pub const fn vcc() -> Self {
        Self {
            kind: OperandKind::Vcc,
            value: 0,
        }
    }
    pub const fn scc() -> Self {
        Self {
            kind: OperandKind::Scc,
            value: 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Gfx10Instruction {
    pub pc_index: u32,
    pub format: Gfx10Format,
    pub opcode: Gfx10Opcode,
    pub dst: Gfx10Operand,
    pub src: [Gfx10Operand; 4],
    pub src_count: u8,
    pub imm: i32,
    pub flags: u32,
}

impl Default for Gfx10Instruction {
    fn default() -> Self {
        Self {
            pc_index: 0,
            format: Gfx10Format::Sopp,
            opcode: Gfx10Opcode::S_NOP,
            dst: Gfx10Operand::none(),
            src: [Gfx10Operand::none(); 4],
            src_count: 0,
            imm: 0,
            flags: 0,
        }
    }
}

fn read_u32_le(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

fn needs_literal(op: Gfx10Operand) -> bool {
    matches!(
        op.kind,
        OperandKind::InlineInt | OperandKind::InlineFloat | OperandKind::Literal
    )
}

fn encode_raw_src(op: Gfx10Operand) -> (u32, Option<u32>) {
    match op.kind {
        OperandKind::Sgpr => ((op.value & 0x7F) as u32, None),
        OperandKind::Vgpr => (256 + (op.value & 0xFF) as u32, None),
        OperandKind::Exec => (126, None),
        OperandKind::Vcc => (106, None),
        OperandKind::Scc => (253, None),
        OperandKind::M0 => (124, None),
        OperandKind::Null => (125, None),
        OperandKind::InlineInt => {
            if (0..=64).contains(&op.value) {
                (128 + op.value as u32, None)
            } else if (-16..=-1).contains(&op.value) {
                (192 + (-op.value) as u32, None)
            } else {
                (255, Some(op.value as u32))
            }
        }
        OperandKind::InlineFloat | OperandKind::Literal => match op.value as u32 {
            0x0000_0000 => (128, None),
            0x3F00_0000 => (240, None),
            0xBF00_0000 => (241, None),
            0x3F80_0000 => (242, None),
            0xBF80_0000 => (243, None),
            0x4000_0000 => (244, None),
            0xC000_0000 => (245, None),
            0x4080_0000 => (246, None),
            0xC080_0000 => (247, None),
            bits => (255, Some(bits)),
        },
        OperandKind::None => (128, None),
    }
}

fn decode_raw_src(
    code: u32,
    data: &[u8],
    pos: &mut usize,
    shared_lit: &mut Option<u32>,
) -> Result<Gfx10Operand, String> {
    if (256..=511).contains(&code) {
        return Ok(Gfx10Operand::vgpr(code - 256));
    }
    if code <= 105 {
        return Ok(Gfx10Operand::sgpr(code));
    }
    match code {
        106 => Ok(Gfx10Operand::vcc()),
        124 => Ok(Gfx10Operand {
            kind: OperandKind::M0,
            value: 0,
        }),
        125 => Ok(Gfx10Operand {
            kind: OperandKind::Null,
            value: 0,
        }),
        126 => Ok(Gfx10Operand::exec()),
        253 => Ok(Gfx10Operand::scc()),
        128..=192 => Ok(Gfx10Operand::int((code - 128) as i32)),
        193..=208 => Ok(Gfx10Operand::int(-((code - 192) as i32))),
        240 => Ok(Gfx10Operand::float_bits(0x3F00_0000)),
        241 => Ok(Gfx10Operand::float_bits(0xBF00_0000)),
        242 => Ok(Gfx10Operand::float_bits(0x3F80_0000)),
        243 => Ok(Gfx10Operand::float_bits(0xBF80_0000)),
        244 => Ok(Gfx10Operand::float_bits(0x4000_0000)),
        245 => Ok(Gfx10Operand::float_bits(0xC000_0000)),
        246 => Ok(Gfx10Operand::float_bits(0x4080_0000)),
        247 => Ok(Gfx10Operand::float_bits(0xC080_0000)),
        255 => {
            if let Some(lit) = *shared_lit {
                Ok(Gfx10Operand::lit(lit))
            } else {
                if *pos + 4 > data.len() {
                    return Err("truncated RDNA2 literal word".to_owned());
                }
                let lit = read_u32_le(data, *pos);
                *pos += 4;
                *shared_lit = Some(lit);
                Ok(Gfx10Operand::lit(lit))
            }
        }
        _ => Err("unsupported or reserved RDNA2 source operand code".to_owned()),
    }
}

fn try_raw_sub_op(op: Gfx10Opcode) -> Option<u32> {
    use Gfx10Opcode::*;
    Some(match op {
        S_MOV_B32 => 0x03,
        S_MOV_B64 => 0x04,
        S_NOT_B32 => 0x1E,
        S_AND_SAVEEXEC_B32 => 0x3C,
        S_AND_SAVEEXEC_B64 => 0x24,
        S_ADD_U32 => 0x00,
        S_SUB_U32 => 0x01,
        S_ADD_I32 => 0x02,
        S_SUB_I32 => 0x03,
        S_MIN_I32 => 0x06,
        S_MAX_I32 => 0x08,
        S_CSELECT_B32 => 0x0A,
        S_AND_B32 => 0x0E,
        S_AND_B64 => 0x0F,
        S_OR_B32 => 0x10,
        S_OR_B64 => 0x11,
        S_XOR_B32 => 0x12,
        S_XOR_B64 => 0x13,
        S_LSHL_B32 => 0x1C,
        S_LSHR_B32 => 0x1E,
        S_ASHR_I32 => 0x20,
        S_MUL_I32 => 0x2C,
        S_NOP => 0x00,
        S_ENDPGM => 0x01,
        S_BRANCH => 0x02,
        S_CBRANCH_SCC0 => 0x04,
        S_CBRANCH_SCC1 => 0x05,
        S_CBRANCH_VCCZ => 0x06,
        S_CBRANCH_VCCNZ => 0x07,
        S_CBRANCH_EXECZ => 0x08,
        S_CBRANCH_EXECNZ => 0x09,
        S_BARRIER => 0x0A,
        S_WAITCNT => 0x0C,
        V_MOV_B32 => 0x01,
        V_READFIRSTLANE_B32 => 0x02,
        V_CVT_F32_I32 => 0x05,
        V_CVT_F32_U32 => 0x06,
        V_CVT_U32_F32 => 0x07,
        V_CVT_I32_F32 => 0x08,
        V_FRACT_F32 => 0x20,
        V_FLOOR_F32 => 0x24,
        V_SIN_F32 => 0x29,
        V_COS_F32 => 0x2A,
        V_RCP_F32 => 0x2B,
        V_RSQ_F32 => 0x2E,
        V_SQRT_F32 => 0x33,
        V_NOT_B32 => 0x37,
        V_CNDMASK_B32 => 0x01,
        V_ADD_F32 => 0x03,
        V_SUB_F32 => 0x04,
        V_SUBREV_F32 => 0x05,
        V_MUL_LEGACY_F32 => 0x07,
        V_MUL_F32 => 0x08,
        V_MIN_F32 => 0x0F,
        V_MAX_F32 => 0x10,
        V_MIN_I32 => 0x11,
        V_MAX_I32 => 0x12,
        V_MIN_U32 => 0x13,
        V_MAX_U32 => 0x14,
        V_LSHRREV_B32 => 0x18,
        V_ASHRREV_I32 => 0x19,
        V_LSHLREV_B32 => 0x1A,
        V_AND_B32 => 0x1B,
        V_OR_B32 => 0x1C,
        V_XOR_B32 => 0x1D,
        V_ADD_NC_U32 => 0x25,
        V_SUB_NC_U32 => 0x26,
        V_FMAC_F32 => 0x2B,
        V_MAD_F32 => 0x141,
        V_FMA_F32 => 0x14B,
        V_MED3_F32 => 0x158,
        V_MUL_LO_U32 => 0x169,
        V_READLANE_B32 => 0x360,
        V_ADD3_U32 => 0x36D,
        V_LSHL_ADD_U32 => 0x36E,
        V_MBCNT_LO_U32_B32 => 0x371,
        V_PERMLANE16_B32 => 0x377,
        BUFFER_LOAD_DWORD => 0x0C,
        BUFFER_LOAD_DWORDX4 => 0x0E,
        BUFFER_STORE_DWORD => 0x1C,
        BUFFER_STORE_DWORDX4 => 0x1E,
        BUFFER_ATOMIC_ADD => 0x32,
        // SOPC
        S_CMP_EQ_I32 => 0x00,
        S_CMP_LG_I32 => 0x01,
        S_CMP_GT_I32 => 0x02,
        S_CMP_LT_I32 => 0x04,
        S_CMP_EQ_U32 => 0x06,
        S_CMP_GT_U32 => 0x08,
        S_CMP_LT_U32 => 0x0A,
        // SOPK
        S_MOVK_I32 => 0x00,
        S_CMPK_EQ_I32 => 0x02,
        S_CMPK_LT_I32 => 0x06,
        S_ADDK_I32 => 0x0F,
        S_MULK_I32 => 0x10,
        // VOPC
        V_CMP_LT_F32 => 0x11,
        V_CMP_EQ_F32 => 0x12,
        V_CMP_LE_F32 => 0x13,
        V_CMP_GT_F32 => 0x14,
        V_CMP_GE_F32 => 0x16,
        V_CMP_LT_I32 => 0x81,
        V_CMP_EQ_I32 => 0x82,
        V_CMP_GT_I32 => 0x84,
        V_CMP_LT_U32 => 0xC1,
        V_CMP_EQ_U32 => 0xC2,
        V_CMP_GT_U32 => 0xC4,
        // VOP3P
        V_PK_ADD_F16 => 0x03,
        V_PK_MUL_F16 => 0x04,
        V_PK_FMA_F16 => 0x05,
        V_PK_ADD_U16 => 0x0E,
        V_DOT2_F32_F16 => 0x13,
        V_DOT4_I32_I8 => 0x1C,
        // SMEM
        S_LOAD_DWORD => 0x00,
        S_LOAD_DWORDX2 => 0x01,
        S_LOAD_DWORDX4 => 0x02,
        S_BUFFER_LOAD_DWORD => 0x08,
        // MIMG
        IMAGE_LOAD => 0x00,
        IMAGE_STORE => 0x08,
        IMAGE_SAMPLE => 0x20,
        IMAGE_BVH_INTERSECT_RAY => 0x66,
        // DS
        DS_ADD_U32 => 0x00,
        DS_WRITE_B32 => 0x0D,
        DS_READ_B32 => 0x36,
        DS_SWIZZLE_B32 => 0x3D,
        // EXP
        EXP_MRT0 => 0x00,
        EXP_MRT1 => 0x01,
        EXP_MRTZ => 0x08,
        EXP_POS0 => 0x0C,
        EXP_PRIM => 0x14,
        EXP_PARAM0 => 0x20,
        EXP_PARAM1 => 0x21,
        _ => return None,
    })
}

fn decode_sopc_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x00 => S_CMP_EQ_I32,
        0x01 => S_CMP_LG_I32,
        0x02 => S_CMP_GT_I32,
        0x04 => S_CMP_LT_I32,
        0x06 => S_CMP_EQ_U32,
        0x08 => S_CMP_GT_U32,
        0x0A => S_CMP_LT_U32,
        _ => return None,
    })
}

fn decode_sopk_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x00 => S_MOVK_I32,
        0x02 => S_CMPK_EQ_I32,
        0x06 => S_CMPK_LT_I32,
        0x0F => S_ADDK_I32,
        0x10 => S_MULK_I32,
        _ => return None,
    })
}

fn decode_vopc_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x11 => V_CMP_LT_F32,
        0x12 => V_CMP_EQ_F32,
        0x13 => V_CMP_LE_F32,
        0x14 => V_CMP_GT_F32,
        0x16 => V_CMP_GE_F32,
        0x81 => V_CMP_LT_I32,
        0x82 => V_CMP_EQ_I32,
        0x84 => V_CMP_GT_I32,
        0xC1 => V_CMP_LT_U32,
        0xC2 => V_CMP_EQ_U32,
        0xC4 => V_CMP_GT_U32,
        _ => return None,
    })
}

fn decode_vop3p_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x03 => V_PK_ADD_F16,
        0x04 => V_PK_MUL_F16,
        0x05 => V_PK_FMA_F16,
        0x0E => V_PK_ADD_U16,
        0x13 => V_DOT2_F32_F16,
        0x1C => V_DOT4_I32_I8,
        _ => return None,
    })
}

fn decode_smem_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x00 => S_LOAD_DWORD,
        0x01 => S_LOAD_DWORDX2,
        0x02 => S_LOAD_DWORDX4,
        0x08 => S_BUFFER_LOAD_DWORD,
        _ => return None,
    })
}

fn decode_mimg_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x00 => IMAGE_LOAD,
        0x08 => IMAGE_STORE,
        0x20 => IMAGE_SAMPLE,
        0x66 => IMAGE_BVH_INTERSECT_RAY,
        _ => return None,
    })
}

fn decode_ds_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x00 => DS_ADD_U32,
        0x0D => DS_WRITE_B32,
        0x36 => DS_READ_B32,
        0x3D => DS_SWIZZLE_B32,
        _ => return None,
    })
}

fn decode_exp_tgt(tgt: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match tgt {
        0x00 => EXP_MRT0,
        0x01 => EXP_MRT1,
        0x08 => EXP_MRTZ,
        0x0C => EXP_POS0,
        0x14 => EXP_PRIM,
        0x20 => EXP_PARAM0,
        0x21 => EXP_PARAM1,
        _ => return None,
    })
}

fn decode_sop1_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x03 => S_MOV_B32,
        0x04 => S_MOV_B64,
        0x1E => S_NOT_B32,
        0x24 => S_AND_SAVEEXEC_B64,
        0x3C => S_AND_SAVEEXEC_B32,
        _ => return None,
    })
}

fn decode_sop2_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x00 => S_ADD_U32,
        0x01 => S_SUB_U32,
        0x02 => S_ADD_I32,
        0x03 => S_SUB_I32,
        0x06 => S_MIN_I32,
        0x08 => S_MAX_I32,
        0x0A => S_CSELECT_B32,
        0x0E => S_AND_B32,
        0x0F => S_AND_B64,
        0x10 => S_OR_B32,
        0x11 => S_OR_B64,
        0x12 => S_XOR_B32,
        0x13 => S_XOR_B64,
        0x1C => S_LSHL_B32,
        0x1E => S_LSHR_B32,
        0x20 => S_ASHR_I32,
        0x2C => S_MUL_I32,
        _ => return None,
    })
}

fn decode_sopp_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x00 => S_NOP,
        0x01 => S_ENDPGM,
        0x02 => S_BRANCH,
        0x04 => S_CBRANCH_SCC0,
        0x05 => S_CBRANCH_SCC1,
        0x06 => S_CBRANCH_VCCZ,
        0x07 => S_CBRANCH_VCCNZ,
        0x08 => S_CBRANCH_EXECZ,
        0x09 => S_CBRANCH_EXECNZ,
        0x0A => S_BARRIER,
        0x0C => S_WAITCNT,
        _ => return None,
    })
}

fn decode_vop1_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x01 => V_MOV_B32,
        0x02 => V_READFIRSTLANE_B32,
        0x05 => V_CVT_F32_I32,
        0x06 => V_CVT_F32_U32,
        0x07 => V_CVT_U32_F32,
        0x08 => V_CVT_I32_F32,
        0x20 => V_FRACT_F32,
        0x24 => V_FLOOR_F32,
        0x29 => V_SIN_F32,
        0x2A => V_COS_F32,
        0x2B => V_RCP_F32,
        0x2E => V_RSQ_F32,
        0x33 => V_SQRT_F32,
        0x37 => V_NOT_B32,
        _ => return None,
    })
}

fn decode_vop2_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x01 => V_CNDMASK_B32,
        0x03 => V_ADD_F32,
        0x04 => V_SUB_F32,
        0x05 => V_SUBREV_F32,
        0x07 => V_MUL_LEGACY_F32,
        0x08 => V_MUL_F32,
        0x0F => V_MIN_F32,
        0x10 => V_MAX_F32,
        0x11 => V_MIN_I32,
        0x12 => V_MAX_I32,
        0x13 => V_MIN_U32,
        0x14 => V_MAX_U32,
        0x18 => V_LSHRREV_B32,
        0x19 => V_ASHRREV_I32,
        0x1A => V_LSHLREV_B32,
        0x1B => V_AND_B32,
        0x1C => V_OR_B32,
        0x1D => V_XOR_B32,
        0x25 => V_ADD_NC_U32,
        0x26 => V_SUB_NC_U32,
        0x2B => V_FMAC_F32,
        _ => return None,
    })
}

fn decode_vop3_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x141 => V_MAD_F32,
        0x14B => V_FMA_F32,
        0x158 => V_MED3_F32,
        0x169 => V_MUL_LO_U32,
        0x360 => V_READLANE_B32,
        0x36D => V_ADD3_U32,
        0x36E => V_LSHL_ADD_U32,
        0x371 => V_MBCNT_LO_U32_B32,
        0x377 => V_PERMLANE16_B32,
        _ => return None,
    })
}

fn decode_mubuf_op(op: u32) -> Option<Gfx10Opcode> {
    use Gfx10Opcode::*;
    Some(match op {
        0x0C => BUFFER_LOAD_DWORD,
        0x0E => BUFFER_LOAD_DWORDX4,
        0x1C => BUFFER_STORE_DWORD,
        0x1E => BUFFER_STORE_DWORDX4,
        0x32 => BUFFER_ATOMIC_ADD,
        _ => return None,
    })
}

#[derive(Debug, Default)]
pub struct Gfx10Assembler {
    insts: Vec<Gfx10Instruction>,
}

impl Gfx10Assembler {
    pub fn new() -> Self {
        Self { insts: Vec::new() }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit(
        &mut self,
        op: Gfx10Opcode,
        dst: Gfx10Operand,
        s0: Gfx10Operand,
        s1: Gfx10Operand,
        s2: Gfx10Operand,
        imm: i32,
        flags: u32,
    ) {
        let src_count = if s2.kind != OperandKind::None {
            3
        } else if s1.kind != OperandKind::None {
            2
        } else if s0.kind != OperandKind::None {
            1
        } else {
            0
        };
        self.insts.push(Gfx10Instruction {
            pc_index: self.insts.len() as u32,
            format: Gfx10Decoder::format_of(op),
            opcode: op,
            dst,
            src: [s0, s1, s2, Gfx10Operand::none()],
            src_count,
            imm,
            flags,
        });
    }

    pub fn emit_op(&mut self, op: Gfx10Opcode) {
        self.emit(
            op,
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            Gfx10Operand::none(),
            0,
            0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit4(
        &mut self,
        op: Gfx10Opcode,
        dst: Gfx10Operand,
        s0: Gfx10Operand,
        s1: Gfx10Operand,
        s2: Gfx10Operand,
        s3: Gfx10Operand,
        imm: i32,
        flags: u32,
    ) {
        self.insts.push(Gfx10Instruction {
            pc_index: self.insts.len() as u32,
            format: Gfx10Decoder::format_of(op),
            opcode: op,
            dst,
            src: [s0, s1, s2, s3],
            src_count: 4,
            imm,
            flags,
        });
    }

    pub fn instruction_count(&self) -> u32 {
        self.insts.len() as u32
    }

    pub fn patch_branch(&mut self, inst_index: u32, target_inst_index: i32) {
        if let Some(ins) = self.insts.get_mut(inst_index as usize) {
            ins.imm = target_inst_index;
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.insts.len() * 28);
        out.extend_from_slice(&ISA_MAGIC.to_le_bytes());
        out.extend_from_slice(&(self.insts.len() as u32).to_le_bytes());

        for ins in &self.insts {
            let hdr = ((ins.opcode as u32) & 0xFFFF)
                | (((ins.format as u32) & 0xF) << 16)
                | (((ins.src_count as u32) & 0x7) << 20);
            let mut kind_mask = (ins.dst.kind as u32) & 0xF;
            let mut lit_mask = 0u32;
            for (i, src) in ins.src.iter().enumerate() {
                kind_mask |= ((src.kind as u32) & 0xF) << (4 + i * 4);
                if needs_literal(*src) {
                    lit_mask |= 1 << i;
                }
            }
            out.extend_from_slice(&hdr.to_le_bytes());
            out.extend_from_slice(&kind_mask.to_le_bytes());
            out.extend_from_slice(&(ins.dst.value as u32).to_le_bytes());
            out.extend_from_slice(&(ins.imm as u32).to_le_bytes());
            out.extend_from_slice(&ins.flags.to_le_bytes());
            out.extend_from_slice(&lit_mask.to_le_bytes());
            for src in ins.src.iter().take(ins.src_count as usize) {
                out.extend_from_slice(&(src.value as u32).to_le_bytes());
            }
        }
        out
    }

    pub fn encode_raw_rdna2(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.insts.len() * 8);
        let push_shared_lit = |buf: &mut Vec<u8>, lits: [Option<u32>; 3]| -> bool {
            let mut chosen: Option<u32> = None;
            for lit in lits.into_iter().flatten() {
                if let Some(prev) = chosen {
                    if prev != lit {
                        return false;
                    }
                } else {
                    chosen = Some(lit);
                }
            }
            if let Some(word) = chosen {
                buf.extend_from_slice(&word.to_le_bytes());
            }
            true
        };

        for ins in &self.insts {
            let Some(subop) = try_raw_sub_op(ins.opcode) else {
                return Vec::new();
            };
            let dst_raw = if ins.dst.kind == OperandKind::Vgpr {
                (ins.dst.value & 0xFF) as u32
            } else {
                (ins.dst.value & 0x7F) as u32
            };
            match ins.format {
                Gfx10Format::Sopp => {
                    let dw =
                        (0x17Fu32 << 23) | ((subop & 0x7F) << 16) | ((ins.imm as u32) & 0xFFFF);
                    out.extend_from_slice(&dw.to_le_bytes());
                }
                Gfx10Format::Sop1 => {
                    let (s0, l0) = encode_raw_src(ins.src[0]);
                    let dw = (0x17Du32 << 23)
                        | ((dst_raw & 0x7F) << 16)
                        | ((subop & 0xFF) << 8)
                        | (s0 & 0xFF);
                    out.extend_from_slice(&dw.to_le_bytes());
                    if !push_shared_lit(&mut out, [l0, None, None]) {
                        return Vec::new();
                    }
                }
                Gfx10Format::Sop2 => {
                    let (s0, l0) = encode_raw_src(ins.src[0]);
                    let (s1, l1) = encode_raw_src(ins.src[1]);
                    let dw = (0x2u32 << 30)
                        | ((subop & 0x7F) << 23)
                        | ((dst_raw & 0x7F) << 16)
                        | ((s1 & 0xFF) << 8)
                        | (s0 & 0xFF);
                    out.extend_from_slice(&dw.to_le_bytes());
                    if !push_shared_lit(&mut out, [l0, l1, None]) {
                        return Vec::new();
                    }
                }
                Gfx10Format::Vop1 => {
                    let (s0, l0) = encode_raw_src(ins.src[0]);
                    let dw = (0x3Fu32 << 25)
                        | ((dst_raw & 0xFF) << 17)
                        | ((subop & 0xFF) << 9)
                        | (s0 & 0x1FF);
                    out.extend_from_slice(&dw.to_le_bytes());
                    if !push_shared_lit(&mut out, [l0, None, None]) {
                        return Vec::new();
                    }
                }
                Gfx10Format::Vop2 => {
                    if ins.src[1].kind != OperandKind::Vgpr {
                        let (s0, l0) = encode_raw_src(ins.src[0]);
                        let (s1, l1) = encode_raw_src(ins.src[1]);
                        let op = 0x100 + (subop & 0x3F);
                        let dw0 = (0x35u32 << 26) | (op << 16) | (dst_raw & 0xFF);
                        let dw1 = (s0 & 0x1FF) | ((s1 & 0x1FF) << 9);
                        out.extend_from_slice(&dw0.to_le_bytes());
                        out.extend_from_slice(&dw1.to_le_bytes());
                        if !push_shared_lit(&mut out, [l0, l1, None]) {
                            return Vec::new();
                        }
                    } else {
                        let (s0, l0) = encode_raw_src(ins.src[0]);
                        let v1 = (ins.src[1].value & 0xFF) as u32;
                        let dw = ((subop & 0x3F) << 25)
                            | ((dst_raw & 0xFF) << 17)
                            | (v1 << 9)
                            | (s0 & 0x1FF);
                        out.extend_from_slice(&dw.to_le_bytes());
                        if !push_shared_lit(&mut out, [l0, None, None]) {
                            return Vec::new();
                        }
                    }
                }
                Gfx10Format::Vop3 => {
                    let (s0, l0) = encode_raw_src(ins.src[0]);
                    let (s1, l1) = encode_raw_src(ins.src[1]);
                    let (s2, l2) = encode_raw_src(ins.src[2]);
                    let dw0 = (0x35u32 << 26) | ((subop & 0x3FF) << 16) | (dst_raw & 0xFF);
                    let dw1 = (s0 & 0x1FF) | ((s1 & 0x1FF) << 9) | ((s2 & 0x1FF) << 18);
                    out.extend_from_slice(&dw0.to_le_bytes());
                    out.extend_from_slice(&dw1.to_le_bytes());
                    if !push_shared_lit(&mut out, [l0, l1, l2]) {
                        return Vec::new();
                    }
                }
                Gfx10Format::Mubuf => {
                    let vaddr = (ins.src[0].value & 0xFF) as u32;
                    let is_store_or_atomic = matches!(
                        ins.opcode,
                        Gfx10Opcode::BUFFER_STORE_DWORD
                            | Gfx10Opcode::BUFFER_STORE_DWORDX4
                            | Gfx10Opcode::BUFFER_ATOMIC_ADD
                    );
                    let vdata = if is_store_or_atomic {
                        (ins.src[1].value & 0xFF) as u32
                    } else {
                        dst_raw & 0xFF
                    };
                    let dw0 = (0x38u32 << 26) | ((subop & 0x7F) << 18) | ((ins.imm as u32) & 0xFFF);
                    let dw1 = vaddr | (vdata << 8) | ((dst_raw & 0xFF) << 24);
                    out.extend_from_slice(&dw0.to_le_bytes());
                    out.extend_from_slice(&dw1.to_le_bytes());
                }
                Gfx10Format::Sopc => {
                    let (s0, l0) = encode_raw_src(ins.src[0]);
                    let (s1, l1) = encode_raw_src(ins.src[1]);
                    let dw = (0x17Eu32 << 23)
                        | ((subop & 0x7F) << 16)
                        | ((s1 & 0xFF) << 8)
                        | (s0 & 0xFF);
                    out.extend_from_slice(&dw.to_le_bytes());
                    if !push_shared_lit(&mut out, [l0, l1, None]) {
                        return Vec::new();
                    }
                }
                Gfx10Format::Sopk => {
                    let dw = (0xBu32 << 28)
                        | ((subop & 0x1F) << 23)
                        | ((dst_raw & 0x7F) << 16)
                        | ((ins.imm as u32) & 0xFFFF);
                    out.extend_from_slice(&dw.to_le_bytes());
                }
                Gfx10Format::Vopc => {
                    let (s0, l0) = encode_raw_src(ins.src[0]);
                    let v1 = (ins.src[1].value & 0xFF) as u32;
                    let dw = (0x3Eu32 << 25) | ((subop & 0xFF) << 17) | (v1 << 9) | (s0 & 0x1FF);
                    out.extend_from_slice(&dw.to_le_bytes());
                    if !push_shared_lit(&mut out, [l0, None, None]) {
                        return Vec::new();
                    }
                }
                Gfx10Format::Vop3p => {
                    let (s0, l0) = encode_raw_src(ins.src[0]);
                    let (s1, l1) = encode_raw_src(ins.src[1]);
                    let (s2, l2) = encode_raw_src(ins.src[2]);
                    let dw0 = (0x33u32 << 26) | ((subop & 0x7F) << 16) | (dst_raw & 0xFF);
                    let dw1 = (s0 & 0x1FF) | ((s1 & 0x1FF) << 9) | ((s2 & 0x1FF) << 18);
                    out.extend_from_slice(&dw0.to_le_bytes());
                    out.extend_from_slice(&dw1.to_le_bytes());
                    if !push_shared_lit(&mut out, [l0, l1, l2]) {
                        return Vec::new();
                    }
                }
                Gfx10Format::Smem => {
                    let sbase = (ins.src[0].value & 0x3F) as u32;
                    let dw0 =
                        (0x3Du32 << 26) | ((subop & 0xFF) << 18) | ((dst_raw & 0x7F) << 6) | sbase;
                    let dw1 = (ins.imm as u32) & 0x1F_FFFF;
                    out.extend_from_slice(&dw0.to_le_bytes());
                    out.extend_from_slice(&dw1.to_le_bytes());
                }
                Gfx10Format::Mimg => {
                    let vaddr = (ins.src[0].value & 0xFF) as u32;
                    let vdata = if ins.opcode == Gfx10Opcode::IMAGE_STORE {
                        (ins.src[1].value & 0xFF) as u32
                    } else {
                        dst_raw & 0xFF
                    };
                    let dw0 = (0x3Cu32 << 26) | ((subop & 0x7F) << 18);
                    let dw1 = vaddr | (vdata << 8) | ((dst_raw & 0xFF) << 24);
                    out.extend_from_slice(&dw0.to_le_bytes());
                    out.extend_from_slice(&dw1.to_le_bytes());
                }
                Gfx10Format::Ds => {
                    let addr = (ins.src[0].value & 0xFF) as u32;
                    let data0 = (ins.src[1].value & 0xFF) as u32;
                    let dw0 =
                        (0x36u32 << 26) | ((subop & 0xFF) << 18) | ((ins.imm as u32) & 0xFFFF);
                    let dw1 = addr | (data0 << 8) | ((dst_raw & 0xFF) << 24);
                    out.extend_from_slice(&dw0.to_le_bytes());
                    out.extend_from_slice(&dw1.to_le_bytes());
                }
                Gfx10Format::Exp => {
                    let v0 = (ins.src[0].value & 0xFF) as u32;
                    let v1 = (ins.src[1].value & 0xFF) as u32;
                    let v2 = (ins.src[2].value & 0xFF) as u32;
                    let v3 = (ins.src[3].value & 0xFF) as u32;
                    let dw0 = (0x3Eu32 << 26) | ((subop & 0x3F) << 4) | 0x0F;
                    let dw1 = v0 | (v1 << 8) | (v2 << 16) | (v3 << 24);
                    out.extend_from_slice(&dw0.to_le_bytes());
                    out.extend_from_slice(&dw1.to_le_bytes());
                }
            }
        }
        out
    }
}

pub struct Gfx10Decoder;

impl Gfx10Decoder {
    pub fn format_of(op: Gfx10Opcode) -> Gfx10Format {
        use Gfx10Opcode::*;
        match op {
            S_MOV_B32 | S_NOT_B32 | S_AND_SAVEEXEC_B32 | S_AND_SAVEEXEC_B64 | S_MOV_B64 => {
                Gfx10Format::Sop1
            }
            S_ADD_U32 | S_SUB_U32 | S_ADD_I32 | S_SUB_I32 | S_MIN_I32 | S_MAX_I32 | S_AND_B32
            | S_OR_B32 | S_XOR_B32 | S_AND_B64 | S_OR_B64 | S_XOR_B64 | S_LSHL_B32 | S_LSHR_B32
            | S_ASHR_I32 | S_MUL_I32 | S_CSELECT_B32 => Gfx10Format::Sop2,
            S_CMP_EQ_I32 | S_CMP_LG_I32 | S_CMP_GT_I32 | S_CMP_LT_I32 | S_CMP_EQ_U32
            | S_CMP_LT_U32 | S_CMP_GT_U32 => Gfx10Format::Sopc,
            S_MOVK_I32 | S_ADDK_I32 | S_MULK_I32 | S_CMPK_EQ_I32 | S_CMPK_LT_I32 => {
                Gfx10Format::Sopk
            }
            S_NOP | S_ENDPGM | S_BRANCH | S_CBRANCH_SCC0 | S_CBRANCH_SCC1 | S_CBRANCH_VCCZ
            | S_CBRANCH_VCCNZ | S_CBRANCH_EXECZ | S_CBRANCH_EXECNZ | S_BARRIER | S_WAITCNT => {
                Gfx10Format::Sopp
            }
            V_MOV_B32 | V_CVT_F32_I32 | V_CVT_F32_U32 | V_CVT_I32_F32 | V_CVT_U32_F32
            | V_RCP_F32 | V_RSQ_F32 | V_SQRT_F32 | V_FLOOR_F32 | V_FRACT_F32 | V_SIN_F32
            | V_COS_F32 | V_NOT_B32 | V_READFIRSTLANE_B32 => Gfx10Format::Vop1,
            V_CNDMASK_B32 | V_ADD_F32 | V_SUB_F32 | V_SUBREV_F32 | V_MUL_LEGACY_F32 | V_MUL_F32
            | V_MIN_F32 | V_MAX_F32 | V_MIN_I32 | V_MAX_I32 | V_MIN_U32 | V_MAX_U32
            | V_LSHRREV_B32 | V_ASHRREV_I32 | V_LSHLREV_B32 | V_AND_B32 | V_OR_B32 | V_XOR_B32
            | V_FMAC_F32 | V_ADD_NC_U32 | V_SUB_NC_U32 => Gfx10Format::Vop2,
            V_CMP_LT_F32 | V_CMP_EQ_F32 | V_CMP_LE_F32 | V_CMP_GT_F32 | V_CMP_GE_F32
            | V_CMP_LT_I32 | V_CMP_EQ_I32 | V_CMP_GT_I32 | V_CMP_LT_U32 | V_CMP_EQ_U32
            | V_CMP_GT_U32 => Gfx10Format::Vopc,
            V_FMA_F32 | V_MAD_F32 | V_MUL_LO_U32 | V_ADD3_U32 | V_LSHL_ADD_U32 | V_MED3_F32
            | V_READLANE_B32 | V_PERMLANE16_B32 | V_MBCNT_LO_U32_B32 => Gfx10Format::Vop3,
            V_PK_ADD_F16 | V_PK_MUL_F16 | V_PK_FMA_F16 | V_PK_ADD_U16 | V_DOT2_F32_F16
            | V_DOT4_I32_I8 => Gfx10Format::Vop3p,
            S_LOAD_DWORD | S_LOAD_DWORDX2 | S_LOAD_DWORDX4 | S_BUFFER_LOAD_DWORD => {
                Gfx10Format::Smem
            }
            BUFFER_LOAD_DWORD | BUFFER_LOAD_DWORDX4 | BUFFER_STORE_DWORD | BUFFER_STORE_DWORDX4
            | BUFFER_ATOMIC_ADD => Gfx10Format::Mubuf,
            IMAGE_LOAD | IMAGE_STORE | IMAGE_SAMPLE | IMAGE_BVH_INTERSECT_RAY => Gfx10Format::Mimg,
            DS_WRITE_B32 | DS_READ_B32 | DS_ADD_U32 | DS_SWIZZLE_B32 => Gfx10Format::Ds,
            EXP_MRT0 | EXP_MRT1 | EXP_MRTZ | EXP_POS0 | EXP_PARAM0 | EXP_PARAM1 | EXP_PRIM => {
                Gfx10Format::Exp
            }
            Unknown => Gfx10Format::Sopp,
        }
    }

    pub fn opcode_name(op: Gfx10Opcode) -> &'static str {
        use Gfx10Opcode::*;
        match op {
            S_MOV_B32 => "s_mov_b32",
            S_AND_SAVEEXEC_B32 => "s_and_saveexec_b32",
            S_AND_SAVEEXEC_B64 => "s_and_saveexec_b64",
            S_OR_B32 => "s_or_b32",
            S_OR_B64 => "s_or_b64",
            S_BARRIER => "s_barrier",
            S_ENDPGM => "s_endpgm",
            S_BRANCH => "s_branch",
            S_CBRANCH_EXECZ => "s_cbranch_execz",
            V_ADD_F32 => "v_add_f32",
            V_MUL_F32 => "v_mul_f32",
            V_FMA_F32 => "v_fma_f32",
            V_PK_ADD_F16 => "v_pk_add_f16",
            V_DOT2_F32_F16 => "v_dot2_f32_f16",
            V_READFIRSTLANE_B32 => "v_readfirstlane_b32",
            V_MBCNT_LO_U32_B32 => "v_mbcnt_lo_u32_b32",
            BUFFER_LOAD_DWORD => "buffer_load_dword",
            BUFFER_STORE_DWORD => "buffer_store_dword",
            BUFFER_ATOMIC_ADD => "buffer_atomic_add",
            IMAGE_BVH_INTERSECT_RAY => "image_bvh_intersect_ray",
            DS_WRITE_B32 => "ds_write_b32",
            DS_READ_B32 => "ds_read_b32",
            EXP_POS0 => "exp_pos0",
            EXP_PARAM0 => "exp_param0",
            EXP_MRT0 => "exp_mrt0",
            EXP_PRIM => "exp_prim",
            _ => "gfx10_op",
        }
    }

    pub fn decode_raw_rdna2(data: &[u8]) -> Result<Vec<Gfx10Instruction>, String> {
        if data.len() < 4 || (data.len() % 4) != 0 {
            return Err("raw RDNA2 microcode must be non-empty and 4-byte aligned".to_owned());
        }
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos + 4 <= data.len() {
            let dw0 = read_u32_le(data, pos);
            pos += 4;
            let mut ins = Gfx10Instruction {
                pc_index: out.len() as u32,
                ..Default::default()
            };
            let mut shared_lit: Option<u32> = None;

            if (dw0 >> 23) == 0x17F {
                ins.format = Gfx10Format::Sopp;
                ins.opcode = decode_sopp_op((dw0 >> 16) & 0x7F)
                    .ok_or_else(|| "unknown raw RDNA2 SOPP opcode".to_owned())?;
                ins.imm = (dw0 & 0xFFFF) as u16 as i16 as i32;
            } else if (dw0 >> 23) == 0x17E {
                ins.format = Gfx10Format::Sopc;
                ins.opcode = decode_sopc_op((dw0 >> 16) & 0x7F)
                    .ok_or_else(|| "unknown raw RDNA2 SOPC opcode".to_owned())?;
                ins.src[0] = decode_raw_src(dw0 & 0xFF, data, &mut pos, &mut shared_lit)?;
                ins.src[1] = decode_raw_src((dw0 >> 8) & 0xFF, data, &mut pos, &mut shared_lit)?;
                ins.src_count = 2;
            } else if (dw0 >> 28) == 0xB {
                ins.format = Gfx10Format::Sopk;
                ins.opcode = decode_sopk_op((dw0 >> 23) & 0x1F)
                    .ok_or_else(|| "unknown raw RDNA2 SOPK opcode".to_owned())?;
                ins.dst = Gfx10Operand::sgpr((dw0 >> 16) & 0x7F);
                ins.imm = (dw0 & 0xFFFF) as u16 as i16 as i32;
            } else if (dw0 >> 23) == 0x17D {
                ins.format = Gfx10Format::Sop1;
                ins.opcode = decode_sop1_op((dw0 >> 8) & 0xFF)
                    .ok_or_else(|| "unknown raw RDNA2 SOP1 opcode".to_owned())?;
                ins.dst = Gfx10Operand::sgpr((dw0 >> 16) & 0x7F);
                ins.src[0] = decode_raw_src(dw0 & 0xFF, data, &mut pos, &mut shared_lit)?;
                ins.src_count = 1;
            } else if (dw0 >> 30) == 0x2 && (dw0 >> 28) != 0xB {
                ins.format = Gfx10Format::Sop2;
                ins.opcode = decode_sop2_op((dw0 >> 23) & 0x7F)
                    .ok_or_else(|| "unknown raw RDNA2 SOP2 opcode".to_owned())?;
                ins.dst = Gfx10Operand::sgpr((dw0 >> 16) & 0x7F);
                ins.src[0] = decode_raw_src(dw0 & 0xFF, data, &mut pos, &mut shared_lit)?;
                ins.src[1] = decode_raw_src((dw0 >> 8) & 0xFF, data, &mut pos, &mut shared_lit)?;
                ins.src_count = 2;
            } else if (dw0 >> 25) == 0x3F {
                ins.format = Gfx10Format::Vop1;
                ins.opcode = decode_vop1_op((dw0 >> 9) & 0xFF)
                    .ok_or_else(|| "unknown raw RDNA2 VOP1 opcode".to_owned())?;
                ins.dst = if ins.opcode == Gfx10Opcode::V_READFIRSTLANE_B32 {
                    Gfx10Operand::sgpr((dw0 >> 17) & 0x7F)
                } else {
                    Gfx10Operand::vgpr((dw0 >> 17) & 0xFF)
                };
                ins.src[0] = decode_raw_src(dw0 & 0x1FF, data, &mut pos, &mut shared_lit)?;
                ins.src_count = 1;
            } else if (dw0 >> 25) == 0x3E {
                ins.format = Gfx10Format::Vopc;
                ins.opcode = decode_vopc_op((dw0 >> 17) & 0xFF)
                    .ok_or_else(|| "unknown raw RDNA2 VOPC opcode".to_owned())?;
                ins.src[0] = decode_raw_src(dw0 & 0x1FF, data, &mut pos, &mut shared_lit)?;
                ins.src[1] = Gfx10Operand::vgpr((dw0 >> 9) & 0xFF);
                ins.src_count = 2;
            } else if (dw0 >> 31) == 0 && (dw0 >> 25) != 0x3E {
                ins.format = Gfx10Format::Vop2;
                ins.opcode = decode_vop2_op((dw0 >> 25) & 0x3F)
                    .ok_or_else(|| "unknown raw RDNA2 VOP2 opcode".to_owned())?;
                ins.dst = Gfx10Operand::vgpr((dw0 >> 17) & 0xFF);
                ins.src[0] = decode_raw_src(dw0 & 0x1FF, data, &mut pos, &mut shared_lit)?;
                ins.src[1] = Gfx10Operand::vgpr((dw0 >> 9) & 0xFF);
                ins.src_count = 2;
            } else if (dw0 >> 26) == 0x33 {
                if pos + 4 > data.len() {
                    return Err("truncated VOP3P instruction".to_owned());
                }
                let dw1 = read_u32_le(data, pos);
                pos += 4;
                ins.format = Gfx10Format::Vop3p;
                ins.opcode = decode_vop3p_op((dw0 >> 16) & 0x7F)
                    .ok_or_else(|| "unknown raw RDNA2 VOP3P opcode".to_owned())?;
                ins.dst = Gfx10Operand::vgpr(dw0 & 0xFF);
                ins.src[0] = decode_raw_src(dw1 & 0x1FF, data, &mut pos, &mut shared_lit)?;
                ins.src[1] = decode_raw_src((dw1 >> 9) & 0x1FF, data, &mut pos, &mut shared_lit)?;
                ins.src[2] = decode_raw_src((dw1 >> 18) & 0x1FF, data, &mut pos, &mut shared_lit)?;
                ins.src_count = 3;
            } else if (dw0 >> 26) == 0x3D {
                if pos + 4 > data.len() {
                    return Err("truncated SMEM instruction".to_owned());
                }
                let dw1 = read_u32_le(data, pos);
                pos += 4;
                ins.format = Gfx10Format::Smem;
                ins.opcode = decode_smem_op((dw0 >> 18) & 0xFF)
                    .ok_or_else(|| "unknown raw RDNA2 SMEM opcode".to_owned())?;
                ins.dst = Gfx10Operand::sgpr((dw0 >> 6) & 0x7F);
                ins.src[0] = Gfx10Operand::sgpr(dw0 & 0x3F);
                ins.src_count = 1;
                ins.imm = (dw1 & 0x1F_FFFF) as i32;
            } else if (dw0 >> 26) == 0x3C {
                if pos + 4 > data.len() {
                    return Err("truncated MIMG instruction".to_owned());
                }
                let dw1 = read_u32_le(data, pos);
                pos += 4;
                ins.format = Gfx10Format::Mimg;
                ins.opcode = decode_mimg_op((dw0 >> 18) & 0x7F)
                    .ok_or_else(|| "unknown raw RDNA2 MIMG opcode".to_owned())?;
                let vaddr = dw1 & 0xFF;
                let vdata = (dw1 >> 8) & 0xFF;
                if ins.opcode == Gfx10Opcode::IMAGE_STORE {
                    ins.dst = Gfx10Operand::vgpr((dw1 >> 24) & 0xFF);
                    ins.src[0] = Gfx10Operand::vgpr(vaddr);
                    ins.src[1] = Gfx10Operand::vgpr(vdata);
                    ins.src_count = 2;
                } else {
                    ins.dst = Gfx10Operand::vgpr(vdata);
                    ins.src[0] = Gfx10Operand::vgpr(vaddr);
                    ins.src_count = 1;
                }
            } else if (dw0 >> 26) == 0x36 {
                if pos + 4 > data.len() {
                    return Err("truncated DS instruction".to_owned());
                }
                let dw1 = read_u32_le(data, pos);
                pos += 4;
                ins.format = Gfx10Format::Ds;
                ins.opcode = decode_ds_op((dw0 >> 18) & 0xFF)
                    .ok_or_else(|| "unknown raw RDNA2 DS opcode".to_owned())?;
                ins.imm = (dw0 & 0xFFFF) as u16 as i16 as i32;
                ins.dst = Gfx10Operand::vgpr((dw1 >> 24) & 0xFF);
                ins.src[0] = Gfx10Operand::vgpr(dw1 & 0xFF);
                ins.src[1] = Gfx10Operand::vgpr((dw1 >> 8) & 0xFF);
                ins.src_count = 2;
            } else if (dw0 >> 26) == 0x3E {
                if pos + 4 > data.len() {
                    return Err("truncated EXP instruction".to_owned());
                }
                let dw1 = read_u32_le(data, pos);
                pos += 4;
                ins.format = Gfx10Format::Exp;
                ins.opcode = decode_exp_tgt((dw0 >> 4) & 0x3F)
                    .ok_or_else(|| "unknown raw RDNA2 EXP target".to_owned())?;
                ins.src[0] = Gfx10Operand::vgpr(dw1 & 0xFF);
                ins.src[1] = Gfx10Operand::vgpr((dw1 >> 8) & 0xFF);
                ins.src[2] = Gfx10Operand::vgpr((dw1 >> 16) & 0xFF);
                ins.src[3] = Gfx10Operand::vgpr((dw1 >> 24) & 0xFF);
                ins.src_count = 4;
            } else if (dw0 >> 26) == 0x37 || (dw0 >> 26) == 0x3A {
                // FLAT (0x37) and MTBUF (0x3A) lowered cleanly to MUBUF load/store.
                if pos + 4 > data.len() {
                    return Err("truncated FLAT/MTBUF instruction".to_owned());
                }
                let dw1 = read_u32_le(data, pos);
                pos += 4;
                let is_store = if (dw0 >> 26) == 0x37 {
                    ((dw0 >> 18) & 0x7F) >= 0x1C
                } else {
                    ((dw0 >> 15) & 0x07) >= 4
                };
                ins.format = Gfx10Format::Mubuf;
                ins.opcode = if is_store {
                    Gfx10Opcode::BUFFER_STORE_DWORD
                } else {
                    Gfx10Opcode::BUFFER_LOAD_DWORD
                };
                ins.imm = (dw0 & 0xFFF) as i32;
                ins.src[0] = Gfx10Operand::vgpr(dw1 & 0xFF);
                if is_store {
                    ins.dst = Gfx10Operand::vgpr((dw1 >> 24) & 0xFF);
                    ins.src[1] = Gfx10Operand::vgpr((dw1 >> 8) & 0xFF);
                    ins.src_count = 2;
                } else {
                    ins.dst = Gfx10Operand::vgpr((dw1 >> 8) & 0xFF);
                    ins.src_count = 1;
                }
            } else if (dw0 >> 26) == 0x35 {
                if pos + 4 > data.len() {
                    return Err("truncated VOP3 instruction".to_owned());
                }
                let dw1 = read_u32_le(data, pos);
                pos += 4;
                let vop3_op = (dw0 >> 16) & 0x3FF;
                ins.dst = Gfx10Operand::vgpr(dw0 & 0xFF);
                if (0x100..0x140).contains(&vop3_op) {
                    ins.format = Gfx10Format::Vop2;
                    ins.opcode = decode_vop2_op(vop3_op - 0x100)
                        .ok_or_else(|| "unknown raw RDNA2 VOP3-encoded VOP2 opcode".to_owned())?;
                    ins.src[0] = decode_raw_src(dw1 & 0x1FF, data, &mut pos, &mut shared_lit)?;
                    ins.src[1] =
                        decode_raw_src((dw1 >> 9) & 0x1FF, data, &mut pos, &mut shared_lit)?;
                    ins.src_count = 2;
                } else {
                    ins.format = Gfx10Format::Vop3;
                    ins.opcode = decode_vop3_op(vop3_op)
                        .ok_or_else(|| "unknown raw RDNA2 VOP3 opcode".to_owned())?;
                    if ins.opcode == Gfx10Opcode::V_READLANE_B32 {
                        ins.dst = Gfx10Operand::sgpr(dw0 & 0x7F);
                    }
                    ins.src[0] = decode_raw_src(dw1 & 0x1FF, data, &mut pos, &mut shared_lit)?;
                    ins.src[1] =
                        decode_raw_src((dw1 >> 9) & 0x1FF, data, &mut pos, &mut shared_lit)?;
                    ins.src[2] =
                        decode_raw_src((dw1 >> 18) & 0x1FF, data, &mut pos, &mut shared_lit)?;
                    ins.src_count = 3;
                }
            } else if (dw0 >> 26) == 0x38 {
                if pos + 4 > data.len() {
                    return Err("truncated MUBUF instruction".to_owned());
                }
                let dw1 = read_u32_le(data, pos);
                pos += 4;
                ins.format = Gfx10Format::Mubuf;
                ins.opcode = decode_mubuf_op((dw0 >> 18) & 0x7F)
                    .ok_or_else(|| "unknown raw RDNA2 MUBUF opcode".to_owned())?;
                ins.imm = (dw0 & 0xFFF) as i32;
                let vaddr = dw1 & 0xFF;
                let vdata = (dw1 >> 8) & 0xFF;
                if matches!(
                    ins.opcode,
                    Gfx10Opcode::BUFFER_STORE_DWORD
                        | Gfx10Opcode::BUFFER_STORE_DWORDX4
                        | Gfx10Opcode::BUFFER_ATOMIC_ADD
                ) {
                    ins.dst = Gfx10Operand::vgpr((dw1 >> 24) & 0xFF);
                    ins.src[0] = Gfx10Operand::vgpr(vaddr);
                    ins.src[1] = Gfx10Operand::vgpr(vdata);
                    ins.src_count = 2;
                } else {
                    ins.dst = Gfx10Operand::vgpr(vdata);
                    ins.src[0] = Gfx10Operand::vgpr(vaddr);
                    ins.src_count = 1;
                }
            } else {
                return Err("unsupported raw RDNA2 instruction format".to_owned());
            }
            out.push(ins);
        }
        Ok(out)
    }

    pub fn decode(data: &[u8]) -> Result<Vec<Gfx10Instruction>, String> {
        if data.len() < 4 {
            return Err("GFX10 instruction stream too small".to_owned());
        }
        if data.len() < 8 || read_u32_le(data, 0) != ISA_MAGIC {
            return Self::decode_raw_rdna2(data);
        }
        let count = read_u32_le(data, 4) as usize;
        if count > (data.len() - 8) / 24 {
            return Err("GFX10 instruction count exceeds buffer bounds".to_owned());
        }
        let mut pos = 8usize;
        let mut out = Vec::with_capacity(count);
        for idx in 0..count {
            if pos + 24 > data.len() {
                return Err("truncated GFX10 instruction header".to_owned());
            }
            let hdr = read_u32_le(data, pos);
            let kind_mask = read_u32_le(data, pos + 4);
            let dst_val = read_u32_le(data, pos + 8);
            let imm = read_u32_le(data, pos + 12) as i32;
            let flags = read_u32_le(data, pos + 16);
            pos += 24;

            let Some(opcode) = Gfx10Opcode::from_u16((hdr & 0xFFFF) as u16) else {
                return Err("invalid GFX10 opcode".to_owned());
            };
            let src_count = ((hdr >> 20) & 0x7) as u8;
            if src_count > 4 {
                return Err("invalid GFX10 source operand count".to_owned());
            }
            let Some(dst_kind) = OperandKind::from_u8((kind_mask & 0xF) as u8) else {
                return Err("invalid GFX10 destination operand kind".to_owned());
            };

            let mut ins = Gfx10Instruction {
                pc_index: idx as u32,
                format: Self::format_of(opcode),
                opcode,
                dst: Gfx10Operand {
                    kind: dst_kind,
                    value: dst_val as i32,
                },
                src: [Gfx10Operand::none(); 4],
                src_count,
                imm,
                flags,
            };

            if pos + (src_count as usize) * 4 > data.len() {
                return Err("truncated GFX10 source operand array".to_owned());
            }
            for (s, dst_src) in ins.src.iter_mut().enumerate().take(src_count as usize) {
                let Some(sk) = OperandKind::from_u8(((kind_mask >> (4 + s * 4)) & 0xF) as u8)
                else {
                    return Err("invalid GFX10 source operand kind".to_owned());
                };
                *dst_src = Gfx10Operand {
                    kind: sk,
                    value: read_u32_le(data, pos) as i32,
                };
                pos += 4;
            }
            out.push(ins);
        }
        Ok(out)
    }
}
