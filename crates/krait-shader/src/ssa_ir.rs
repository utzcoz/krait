// SPDX-License-Identifier: GPL-3.0-only
use std::collections::BTreeSet;

use crate::container::{ParsedShaderContainer, ShaderStage};
use crate::gfx10_isa::{Gfx10Decoder, Gfx10Format, Gfx10Instruction, Gfx10Opcode, OperandKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum IrType {
    Void = 0,
    Bool,
    U32,
    I32,
    F32,
    U64,
    Vec2F32,
    Vec4F32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct IrOptStats {
    pub folded_constants: u32,
    pub eliminated_flags: u32,
    pub eliminated_dead_ops: u32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct IrRegion {
    pub branch_inst: u32,
    pub merge_inst: u32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct IrLoopRegion {
    pub header_inst: u32,
    pub latch_inst: u32,
    pub merge_inst: u32,
}

#[derive(Debug, Clone, Default)]
pub struct IrRootSignature {
    pub push_constant_dwords: u32,
    pub srv_slots: Vec<u32>,
    pub uav_slots: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct IrModule {
    pub stage: ShaderStage,
    pub wave_size: u32,
    pub workgroup_size: [u32; 3],
    pub uav_bindings: BTreeSet<i32>,
    pub srv_bindings: BTreeSet<i32>,
    pub storage_image_bindings: BTreeSet<i32>,
    pub sampled_image_bindings: BTreeSet<i32>,
    pub uses_lds: bool,
    pub uses_subgroup: bool,
    pub uses_shuffle: bool,
    pub uses_ray_query: bool,
    pub uses_vrs: bool,
    pub uses_sampler_feedback: bool,
    pub uses_mrt1: bool,
    pub uses_mrtz: bool,
    pub uses_param1: bool,
    pub insts: Vec<Gfx10Instruction>,
    pub selection_regions: Vec<IrRegion>,
    pub loop_regions: Vec<IrLoopRegion>,
    pub root_sig: IrRootSignature,
    pub opt_stats: IrOptStats,
}

impl Default for IrModule {
    fn default() -> Self {
        Self {
            stage: ShaderStage::Compute,
            wave_size: 32,
            workgroup_size: [1, 1, 1],
            uav_bindings: BTreeSet::new(),
            srv_bindings: BTreeSet::new(),
            storage_image_bindings: BTreeSet::new(),
            sampled_image_bindings: BTreeSet::new(),
            uses_lds: false,
            uses_subgroup: false,
            uses_shuffle: false,
            uses_ray_query: false,
            uses_vrs: false,
            uses_sampler_feedback: false,
            uses_mrt1: false,
            uses_mrtz: false,
            uses_param1: false,
            insts: Vec::new(),
            selection_regions: Vec::new(),
            loop_regions: Vec::new(),
            root_sig: IrRootSignature::default(),
            opt_stats: IrOptStats::default(),
        }
    }
}

fn read_u32_le(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

fn recompute_control_flow_regions(module: &mut IrModule) {
    module.selection_regions.clear();
    module.loop_regions.clear();
    for (i, ins) in module.insts.iter().enumerate() {
        if ins.opcode.is_branch() && ins.imm > i as i32 {
            module.selection_regions.push(IrRegion {
                branch_inst: i as u32,
                merge_inst: ins.imm as u32,
            });
        } else if ins.opcode.is_branch() && ins.imm >= 0 && ins.imm <= i as i32 {
            module.loop_regions.push(IrLoopRegion {
                header_inst: ins.imm as u32,
                latch_inst: i as u32,
                merge_inst: (i + 1) as u32,
            });
        }
    }
}

fn parse_root_signature(bytes: &[u8], out: &mut IrRootSignature) {
    const KRSG_MAGIC: u32 = 0x4753_524B;
    if bytes.len() < 16 || read_u32_le(bytes, 0) != KRSG_MAGIC {
        return;
    }
    let push_dw = read_u32_le(bytes, 4).min(32);
    let srv_count = read_u32_le(bytes, 8);
    let uav_count = read_u32_le(bytes, 12);
    out.push_constant_dwords = push_dw;
    let mut pos = 16usize;
    for _ in 0..srv_count {
        if pos + 4 > bytes.len() {
            break;
        }
        out.srv_slots.push(read_u32_le(bytes, pos));
        pos += 4;
    }
    for _ in 0..uav_count {
        if pos + 4 > bytes.len() {
            break;
        }
        out.uav_slots.push(read_u32_le(bytes, pos));
        pos += 4;
    }
}

pub struct SsaIrBuilder;

impl SsaIrBuilder {
    pub fn build(
        container: &ParsedShaderContainer,
        insts: &[Gfx10Instruction],
    ) -> Result<IrModule, String> {
        let mut out = IrModule {
            stage: container.stage,
            wave_size: container.wave_size,
            workgroup_size: container.workgroup_size,
            insts: insts.to_vec(),
            ..Default::default()
        };

        parse_root_signature(&container.root_sig_bytes, &mut out.root_sig);
        for &slot in &out.root_sig.srv_slots {
            out.srv_bindings.insert(slot as i32);
        }
        for &slot in &out.root_sig.uav_slots {
            out.uav_bindings.insert(slot as i32);
        }

        for ins in insts {
            if ins.opcode.is_branch() && (ins.imm < 0 || (ins.imm as usize) > insts.len()) {
                return Err("branch target out of bounds".to_owned());
            }
            match ins.format {
                Gfx10Format::Mubuf => {
                    if ins.imm < 0 {
                        return Err("negative descriptor binding slot".to_owned());
                    }
                    out.uav_bindings.insert(ins.imm);
                }
                Gfx10Format::Smem => {
                    if ins.imm < 0 {
                        return Err("negative descriptor binding slot".to_owned());
                    }
                    out.srv_bindings.insert(ins.imm);
                }
                Gfx10Format::Ds => {
                    out.uses_lds = true;
                }
                _ => {}
            }
            match ins.opcode {
                Gfx10Opcode::IMAGE_LOAD | Gfx10Opcode::IMAGE_STORE => {
                    if ins.imm < 0 {
                        return Err("negative descriptor binding slot".to_owned());
                    }
                    out.storage_image_bindings.insert(ins.imm);
                }
                Gfx10Opcode::IMAGE_SAMPLE => {
                    if ins.imm < 0 {
                        return Err("negative descriptor binding slot".to_owned());
                    }
                    out.sampled_image_bindings.insert(ins.imm);
                }
                _ => {}
            }
            if matches!(
                ins.opcode,
                Gfx10Opcode::V_READFIRSTLANE_B32
                    | Gfx10Opcode::V_READLANE_B32
                    | Gfx10Opcode::V_PERMLANE16_B32
                    | Gfx10Opcode::V_MBCNT_LO_U32_B32
                    | Gfx10Opcode::DS_SWIZZLE_B32
            ) {
                out.uses_subgroup = true;
            }
            if matches!(
                ins.opcode,
                Gfx10Opcode::V_PERMLANE16_B32 | Gfx10Opcode::DS_SWIZZLE_B32
            ) {
                out.uses_shuffle = true;
            }
            if ins.opcode == Gfx10Opcode::IMAGE_BVH_INTERSECT_RAY {
                out.uses_ray_query = true;
            }
            match ins.opcode {
                Gfx10Opcode::EXP_MRT1 => out.uses_mrt1 = true,
                Gfx10Opcode::EXP_MRTZ => out.uses_mrtz = true,
                Gfx10Opcode::EXP_PARAM1 => out.uses_param1 = true,
                _ => {}
            }
        }

        Self::optimize(&mut out);
        Ok(out)
    }

    pub fn optimize(module: &mut IrModule) {
        let len = module.insts.len();
        // Constant folding on uniform integer add/sub/mul with immediate operands.
        // Preserve S_ADD_U32 / S_SUB_U32 whenever a later instruction may observe SCC.
        for i in 0..len {
            let op = module.insts[i].opcode;
            let s0_lit = matches!(
                module.insts[i].src[0].kind,
                OperandKind::InlineInt | OperandKind::Literal
            );
            let s1_lit = matches!(
                module.insts[i].src[1].kind,
                OperandKind::InlineInt | OperandKind::Literal
            );
            if !(s0_lit && s1_lit) {
                continue;
            }
            if matches!(op, Gfx10Opcode::S_ADD_U32 | Gfx10Opcode::S_SUB_U32) {
                let mut scc_live = false;
                for later in &module.insts[i + 1..] {
                    if matches!(
                        later.opcode,
                        Gfx10Opcode::S_CBRANCH_SCC0
                            | Gfx10Opcode::S_CBRANCH_SCC1
                            | Gfx10Opcode::S_CSELECT_B32
                    ) {
                        scc_live = true;
                        break;
                    }
                    if matches!(
                        later.opcode,
                        Gfx10Opcode::S_ADD_U32
                            | Gfx10Opcode::S_SUB_U32
                            | Gfx10Opcode::S_ADD_I32
                            | Gfx10Opcode::S_SUB_I32
                            | Gfx10Opcode::S_AND_B32
                            | Gfx10Opcode::S_OR_B32
                            | Gfx10Opcode::S_XOR_B32
                            | Gfx10Opcode::S_CMP_EQ_I32
                            | Gfx10Opcode::S_CMP_LG_I32
                            | Gfx10Opcode::S_CMP_GT_I32
                            | Gfx10Opcode::S_CMP_LT_I32
                            | Gfx10Opcode::S_CMP_EQ_U32
                            | Gfx10Opcode::S_CMP_LT_U32
                            | Gfx10Opcode::S_CMP_GT_U32
                            | Gfx10Opcode::S_CMPK_EQ_I32
                            | Gfx10Opcode::S_CMPK_LT_I32
                    ) {
                        break;
                    }
                }
                if scc_live {
                    continue;
                }
            }
            let ins = &mut module.insts[i];
            let a = ins.src[0].value as u32;
            let b = ins.src[1].value as u32;
            let folded = match op {
                Gfx10Opcode::S_ADD_U32 | Gfx10Opcode::V_ADD_NC_U32 => Some(a.wrapping_add(b)),
                Gfx10Opcode::S_SUB_U32 | Gfx10Opcode::V_SUB_NC_U32 => Some(a.wrapping_sub(b)),
                Gfx10Opcode::S_MUL_I32 | Gfx10Opcode::V_MUL_LO_U32 => Some(a.wrapping_mul(b)),
                _ => None,
            };
            if let Some(val) = folded {
                ins.opcode = if ins.dst.kind == OperandKind::Sgpr {
                    Gfx10Opcode::S_MOV_B32
                } else {
                    Gfx10Opcode::V_MOV_B32
                };
                ins.format = Gfx10Decoder::format_of(ins.opcode);
                ins.src[0] = crate::gfx10_isa::Gfx10Operand::lit(val);
                ins.src[1] = crate::gfx10_isa::Gfx10Operand::none();
                ins.src_count = 1;
                module.opt_stats.folded_constants += 1;
            }
        }

        let old_size = module.insts.len();
        let mut keep = vec![true; old_size];

        // Eliminate redundant S_NOP / S_WAITCNT instructions.
        let mut has_branch = false;
        for (i, ins) in module.insts.iter().enumerate() {
            if ins.opcode.is_branch() {
                has_branch = true;
            }
            if matches!(ins.opcode, Gfx10Opcode::S_NOP | Gfx10Opcode::S_WAITCNT) {
                keep[i] = false;
                module.opt_stats.eliminated_dead_ops += 1;
            }
        }

        // Backward flag liveness for SCC/VCC (removes dead compares when acyclic).
        let mut scc_live = false;
        let mut vcc_live = false;
        for i in (0..old_size).rev() {
            let ins = &module.insts[i];
            for src in ins.src.iter().take((ins.src_count as usize).min(4)) {
                if src.kind == OperandKind::Scc {
                    scc_live = true;
                }
                if src.kind == OperandKind::Vcc {
                    vcc_live = true;
                }
            }
            if matches!(
                ins.opcode,
                Gfx10Opcode::S_CSELECT_B32
                    | Gfx10Opcode::S_CBRANCH_SCC0
                    | Gfx10Opcode::S_CBRANCH_SCC1
            ) {
                scc_live = true;
            }
            if matches!(
                ins.opcode,
                Gfx10Opcode::V_CNDMASK_B32
                    | Gfx10Opcode::S_CBRANCH_VCCZ
                    | Gfx10Opcode::S_CBRANCH_VCCNZ
                    | Gfx10Opcode::S_AND_SAVEEXEC_B32
                    | Gfx10Opcode::S_AND_SAVEEXEC_B64
            ) {
                vcc_live = true;
            }
            if ins.format == Gfx10Format::Sopc
                || matches!(
                    ins.opcode,
                    Gfx10Opcode::S_CMPK_EQ_I32 | Gfx10Opcode::S_CMPK_LT_I32
                )
            {
                if !scc_live {
                    module.opt_stats.eliminated_flags += 1;
                    if !has_branch && keep[i] {
                        keep[i] = false;
                        module.opt_stats.eliminated_dead_ops += 1;
                    }
                }
                scc_live = false;
            }
            if ins.format == Gfx10Format::Vopc {
                if !vcc_live {
                    module.opt_stats.eliminated_flags += 1;
                    if !has_branch && keep[i] {
                        keep[i] = false;
                        module.opt_stats.eliminated_dead_ops += 1;
                    }
                }
                vcc_live = false;
            }
        }

        // Compact eliminated instructions and remap branch targets.
        let mut old_to_new = vec![0u32; old_size + 1];
        let mut compacted = Vec::with_capacity(old_size);
        for (i, &is_kept) in keep.iter().enumerate() {
            old_to_new[i] = compacted.len() as u32;
            if is_kept {
                let mut ins = module.insts[i];
                ins.pc_index = compacted.len() as u32;
                compacted.push(ins);
            }
        }
        old_to_new[old_size] = compacted.len() as u32;

        for ins in &mut compacted {
            if ins.opcode.is_branch() && ins.imm >= 0 && (ins.imm as usize) <= old_size {
                ins.imm = old_to_new[ins.imm as usize] as i32;
            }
        }
        module.insts = compacted;
        recompute_control_flow_regions(module);
    }
}
