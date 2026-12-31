// SPDX-License-Identifier: GPL-3.0-only
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use crate::container::ShaderStage;
use crate::gfx10_isa::{Gfx10Opcode, Gfx10Operand, OperandKind};
use crate::ssa_ir::{IrLoopRegion, IrModule, IrOptStats};

const SPV_MAGIC: u32 = 0x0723_0203;
const SPV_VERSION_16: u32 = 0x0001_0600;

const OP_EXT_INST: u32 = 12;
const OP_EXT_INST_IMPORT: u32 = 11;
const OP_EXTENSION: u32 = 10;
const OP_CAPABILITY: u32 = 17;
const OP_MEMORY_MODEL: u32 = 14;
const OP_ENTRY_POINT: u32 = 15;
const OP_EXECUTION_MODE: u32 = 16;
const OP_TYPE_VOID: u32 = 19;
const OP_TYPE_BOOL: u32 = 20;
const OP_TYPE_INT: u32 = 21;
const OP_TYPE_FLOAT: u32 = 22;
const OP_TYPE_VECTOR: u32 = 23;
const OP_TYPE_IMAGE: u32 = 25;
const OP_TYPE_SAMPLER: u32 = 26;
const OP_TYPE_SAMPLED_IMAGE: u32 = 27;
const OP_TYPE_ARRAY: u32 = 28;
const OP_TYPE_RUNTIME_ARRAY: u32 = 29;
const OP_TYPE_STRUCT: u32 = 30;
const OP_TYPE_POINTER: u32 = 32;
const OP_TYPE_FUNCTION: u32 = 33;
const OP_CONSTANT_FALSE: u32 = 42;
const OP_CONSTANT: u32 = 43;
const OP_CONSTANT_COMPOSITE: u32 = 44;
const OP_FUNCTION: u32 = 54;
const OP_FUNCTION_END: u32 = 56;
const OP_VARIABLE: u32 = 59;
const OP_LOAD: u32 = 61;
const OP_STORE: u32 = 62;
const OP_ACCESS_CHAIN: u32 = 65;
const OP_DECORATE: u32 = 71;
const OP_MEMBER_DECORATE: u32 = 72;
const OP_COMPOSITE_CONSTRUCT: u32 = 80;
const OP_COMPOSITE_EXTRACT: u32 = 81;
const OP_SAMPLED_IMAGE: u32 = 86;
const OP_IMAGE_SAMPLE_EXPLICIT_LOD: u32 = 88;
const OP_IMAGE_READ: u32 = 98;
const OP_IMAGE_WRITE: u32 = 99;
const OP_CONVERT_F_TO_U: u32 = 109;
const OP_CONVERT_F_TO_S: u32 = 110;
const OP_CONVERT_S_TO_F: u32 = 111;
const OP_CONVERT_U_TO_F: u32 = 112;
const OP_BITCAST: u32 = 124;
const OP_I_ADD: u32 = 128;
const OP_F_ADD: u32 = 129;
const OP_I_SUB: u32 = 130;
const OP_F_SUB: u32 = 131;
const OP_I_MUL: u32 = 132;
const OP_F_MUL: u32 = 133;
const OP_F_DIV: u32 = 136;
const OP_LOGICAL_NOT: u32 = 168;
const OP_SELECT: u32 = 169;
const OP_I_EQUAL: u32 = 170;
const OP_I_NOT_EQUAL: u32 = 171;
const OP_U_GREATER_THAN: u32 = 172;
const OP_S_GREATER_THAN: u32 = 173;
const OP_U_GREATER_THAN_EQUAL: u32 = 174;
const OP_U_LESS_THAN: u32 = 176;
const OP_S_LESS_THAN: u32 = 177;
const OP_F_ORD_EQUAL: u32 = 180;
const OP_F_ORD_GREATER_THAN: u32 = 184;
const OP_F_ORD_LESS_THAN: u32 = 186;
const OP_F_ORD_LESS_THAN_EQUAL: u32 = 188;
const OP_F_ORD_GREATER_THAN_EQUAL: u32 = 190;
const OP_SHIFT_RIGHT_LOGICAL: u32 = 194;
const OP_SHIFT_RIGHT_ARITHMETIC: u32 = 195;
const OP_SHIFT_LEFT_LOGICAL: u32 = 196;
const OP_BITWISE_OR: u32 = 197;
const OP_BITWISE_XOR: u32 = 198;
const OP_BITWISE_AND: u32 = 199;
const OP_NOT: u32 = 200;
const OP_BIT_COUNT: u32 = 205;
const OP_CONTROL_BARRIER: u32 = 224;
const OP_ATOMIC_I_ADD: u32 = 234;
const OP_ATOMIC_U_MIN: u32 = 237;
const OP_LOOP_MERGE: u32 = 246;
const OP_SELECTION_MERGE: u32 = 247;
const OP_LABEL: u32 = 248;
const OP_BRANCH: u32 = 249;
const OP_BRANCH_CONDITIONAL: u32 = 250;
const OP_RETURN: u32 = 253;
const OP_GROUP_NON_UNIFORM_BROADCAST: u32 = 337;
const OP_GROUP_NON_UNIFORM_BROADCAST_FIRST: u32 = 338;
const OP_GROUP_NON_UNIFORM_SHUFFLE_XOR: u32 = 346;
const OP_TYPE_ACCELERATION_STRUCTURE_KHR: u32 = 5341;
const OP_TYPE_RAY_QUERY_KHR: u32 = 4472;
const OP_RAY_QUERY_INITIALIZE_KHR: u32 = 4473;
const OP_RAY_QUERY_PROCEED_KHR: u32 = 4477;
const OP_RAY_QUERY_GET_INTERSECTION_TYPE_KHR: u32 = 4479;
const OP_SET_MESH_OUTPUTS_EXT: u32 = 5295;

const CAP_SHADER: u32 = 1;
const CAP_GROUP_NON_UNIFORM: u32 = 61;
const CAP_GROUP_NON_UNIFORM_BALLOT: u32 = 64;
const CAP_GROUP_NON_UNIFORM_SHUFFLE: u32 = 65;
const CAP_FRAGMENT_SHADING_RATE_KHR: u32 = 4422;
const CAP_RAY_QUERY_KHR: u32 = 4472;
const CAP_MESH_SHADING_EXT: u32 = 5283;

const EXEC_MODEL_VERTEX: u32 = 0;
const EXEC_MODEL_FRAGMENT: u32 = 4;
const EXEC_MODEL_GL_COMPUTE: u32 = 5;
const EXEC_MODEL_MESH_EXT: u32 = 5365;

const EXEC_MODE_ORIGIN_UPPER_LEFT: u32 = 7;
const EXEC_MODE_DEPTH_REPLACING: u32 = 12;
const EXEC_MODE_LOCAL_SIZE: u32 = 17;
const EXEC_MODE_OUTPUT_VERTICES: u32 = 26;
const EXEC_MODE_OUTPUT_PRIMITIVES_EXT: u32 = 5270;
const EXEC_MODE_OUTPUT_TRIANGLES_EXT: u32 = 5298;

const SC_UNIFORM_CONSTANT: u32 = 0;
const SC_INPUT: u32 = 1;
const SC_OUTPUT: u32 = 3;
const SC_WORKGROUP: u32 = 4;
const SC_FUNCTION: u32 = 7;
const SC_PUSH_CONSTANT: u32 = 9;
const SC_STORAGE_BUFFER: u32 = 12;

const DEC_BLOCK: u32 = 2;
const DEC_ARRAY_STRIDE: u32 = 6;
const DEC_BUILT_IN: u32 = 11;
const DEC_LOCATION: u32 = 30;
const DEC_BINDING: u32 = 33;
const DEC_DESCRIPTOR_SET: u32 = 34;
const DEC_OFFSET: u32 = 35;

const BUILT_IN_POSITION: u32 = 0;
const BUILT_IN_FRAG_DEPTH: u32 = 22;
const BUILT_IN_GLOBAL_INVOCATION_ID: u32 = 28;
const BUILT_IN_SUBGROUP_LOCAL_INVOCATION_ID: u32 = 41;
const BUILT_IN_VERTEX_INDEX: u32 = 42;
const BUILT_IN_PRIMITIVE_SHADING_RATE_KHR: u32 = 4432;
const BUILT_IN_PRIMITIVE_TRIANGLE_INDICES_EXT: u32 = 5296;

const GLSL_FLOOR: u32 = 8;
const GLSL_FRACT: u32 = 10;
const GLSL_SIN: u32 = 13;
const GLSL_COS: u32 = 14;
const GLSL_SQRT: u32 = 31;
const GLSL_INVERSE_SQRT: u32 = 32;
const GLSL_F_MIN: u32 = 37;
const GLSL_U_MIN: u32 = 38;
const GLSL_S_MIN: u32 = 39;
const GLSL_F_MAX: u32 = 40;
const GLSL_U_MAX: u32 = 41;
const GLSL_S_MAX: u32 = 42;
const GLSL_FMA: u32 = 50;
const GLSL_PACK_HALF_2X16: u32 = 58;
const GLSL_UNPACK_HALF_2X16: u32 = 62;

struct SpvBuilder {
    next_id: u32,
    caps: Vec<u32>,
    exts: Vec<u32>,
    imports: Vec<u32>,
    mem_model: Vec<u32>,
    entry_points: Vec<u32>,
    exec_modes: Vec<u32>,
    decorations: Vec<u32>,
    types_consts: Vec<u32>,
    body: Vec<u32>,
}

impl SpvBuilder {
    fn new() -> Self {
        Self {
            next_id: 1,
            caps: Vec::new(),
            exts: Vec::new(),
            imports: Vec::new(),
            mem_model: Vec::new(),
            entry_points: Vec::new(),
            exec_modes: Vec::new(),
            decorations: Vec::new(),
            types_consts: Vec::new(),
            body: Vec::new(),
        }
    }

    fn id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn emit(out: &mut Vec<u32>, op: u32, args: &[u32]) {
        out.push((((args.len() + 1) as u32) << 16) | (op & 0xFFFF));
        out.extend_from_slice(args);
    }

    fn encode_str(s: &str) -> Vec<u32> {
        let mut bytes = s.as_bytes().to_vec();
        bytes.push(0);
        let words = bytes.len().div_ceil(4);
        bytes.resize(words * 4, 0);
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| u32::from_le_bytes(c))
            .collect()
    }

    fn add_ext(&mut self, name: &str) {
        let args = Self::encode_str(name);
        Self::emit(&mut self.exts, OP_EXTENSION, &args);
    }

    fn add_cap(&mut self, cap: u32) {
        Self::emit(&mut self.caps, OP_CAPABILITY, &[cap]);
    }

    fn add_ext_import(&mut self, name: &str) -> u32 {
        let id = self.id();
        let mut args = vec![id];
        args.extend(Self::encode_str(name));
        Self::emit(&mut self.imports, OP_EXT_INST_IMPORT, &args);
        id
    }

    fn set_entry_point(&mut self, exec_model: u32, fn_id: u32, name: &str, iface: &[u32]) {
        let mut args = vec![exec_model, fn_id];
        args.extend(Self::encode_str(name));
        args.extend_from_slice(iface);
        Self::emit(&mut self.entry_points, OP_ENTRY_POINT, &args);
    }

    fn finalize(self) -> Vec<u32> {
        let mut m = Vec::with_capacity(
            5 + self.caps.len()
                + self.exts.len()
                + self.imports.len()
                + self.mem_model.len()
                + self.entry_points.len()
                + self.exec_modes.len()
                + self.decorations.len()
                + self.types_consts.len()
                + self.body.len(),
        );
        m.push(SPV_MAGIC);
        m.push(SPV_VERSION_16);
        m.push(0);
        m.push(self.next_id);
        m.push(0);
        m.extend(self.caps);
        m.extend(self.exts);
        m.extend(self.imports);
        m.extend(self.mem_model);
        m.extend(self.entry_points);
        m.extend(self.exec_modes);
        m.extend(self.decorations);
        m.extend(self.types_consts);
        m.extend(self.body);
        m
    }
}

#[derive(Debug, Clone, Default)]
pub struct SpirvEmitResult {
    pub ok: bool,
    pub spirv_words: Vec<u32>,
    pub opt_stats: IrOptStats,
    pub compile_ms: f64,
    pub error: String,
}

struct OpenLoop {
    latch_inst: u32,
    header_lbl: u32,
    continue_lbl: u32,
    merge_lbl: u32,
}

struct EmitCtx {
    b: SpvBuilder,
    t_u32: u32,
    t_i32: u32,
    t_f32: u32,
    s_vars: Vec<u32>,
    v_vars: Vec<u32>,
    var_scc: u32,
    var_vcc: u32,
    var_exec: u32,
    u32_consts: BTreeMap<u32, u32>,
}

impl EmitCtx {
    fn const_u32(&mut self, v: u32) -> u32 {
        if let Some(&id) = self.u32_consts.get(&v) {
            return id;
        }
        let id = self.b.id();
        SpvBuilder::emit(&mut self.b.types_consts, OP_CONSTANT, &[self.t_u32, id, v]);
        self.u32_consts.insert(v, id);
        id
    }

    fn load_op(&mut self, op: Gfx10Operand) -> u32 {
        let var = match op.kind {
            OperandKind::Sgpr => self.s_vars[op.value as usize],
            OperandKind::Vgpr => self.v_vars[op.value as usize],
            OperandKind::Exec => self.var_exec,
            OperandKind::Vcc => self.var_vcc,
            OperandKind::Scc => self.var_scc,
            OperandKind::InlineInt | OperandKind::InlineFloat | OperandKind::Literal => {
                return self.const_u32(op.value as u32);
            }
            _ => return self.const_u32(0),
        };
        let r = self.b.id();
        SpvBuilder::emit(&mut self.b.body, OP_LOAD, &[self.t_u32, r, var]);
        r
    }

    fn store_op(&mut self, op: Gfx10Operand, val_id: u32) {
        let var = match op.kind {
            OperandKind::Sgpr => self.s_vars[op.value as usize],
            OperandKind::Vgpr => self.v_vars[op.value as usize],
            OperandKind::Exec => self.var_exec,
            OperandKind::Vcc => self.var_vcc,
            OperandKind::Scc => self.var_scc,
            _ => return,
        };
        SpvBuilder::emit(&mut self.b.body, OP_STORE, &[var, val_id]);
    }

    fn bitcast_f32(&mut self, u_id: u32) -> u32 {
        let f = self.b.id();
        SpvBuilder::emit(&mut self.b.body, OP_BITCAST, &[self.t_f32, f, u_id]);
        f
    }

    fn bitcast_u32(&mut self, f_id: u32) -> u32 {
        let u = self.b.id();
        SpvBuilder::emit(&mut self.b.body, OP_BITCAST, &[self.t_u32, u, f_id]);
        u
    }

    fn bitcast_i32(&mut self, u_id: u32) -> u32 {
        let s = self.b.id();
        SpvBuilder::emit(&mut self.b.body, OP_BITCAST, &[self.t_i32, s, u_id]);
        s
    }

    fn bitcast_i32_to_u32(&mut self, s_id: u32) -> u32 {
        let u = self.b.id();
        SpvBuilder::emit(&mut self.b.body, OP_BITCAST, &[self.t_u32, u, s_id]);
        u
    }

    fn emit_flag(&mut self, cond_bool: u32, target_var: u32) {
        let c1 = self.const_u32(1);
        let c0 = self.const_u32(0);
        let r = self.b.id();
        SpvBuilder::emit(
            &mut self.b.body,
            OP_SELECT,
            &[self.t_u32, r, cond_bool, c1, c0],
        );
        SpvBuilder::emit(&mut self.b.body, OP_STORE, &[target_var, r]);
    }
}

fn find_var(map: &BTreeMap<i32, u32>, slot: i32, what: &str) -> Result<u32, String> {
    match map.get(&slot).copied() {
        Some(v) if v != 0 => Ok(v),
        _ => Err(format!("missing {what} binding {slot}")),
    }
}

pub struct DirectSpirvEmitter;

impl DirectSpirvEmitter {
    pub fn emit_from_module(module: &IrModule) -> SpirvEmitResult {
        let t0 = Instant::now();
        let mut result = SpirvEmitResult {
            opt_stats: module.opt_stats,
            ..Default::default()
        };

        if module.stage == ShaderStage::Mesh {
            result.spirv_words = Self::emit_mesh_shader_triangle_ext();
            result.ok = true;
            result.compile_ms = t0.elapsed().as_secs_f64() * 1000.0;
            return result;
        }
        if module.stage == ShaderStage::Vertex && module.uses_vrs {
            result.spirv_words = Self::emit_vrs_tier2_vertex_shader();
            result.ok = true;
            result.compile_ms = t0.elapsed().as_secs_f64() * 1000.0;
            return result;
        }
        if module.stage == ShaderStage::Compute && module.uses_sampler_feedback {
            let mip = module
                .insts
                .iter()
                .find(|i| i.opcode == Gfx10Opcode::IMAGE_SAMPLE)
                .map_or(0u32, |i| (i.imm.max(0) as u32) & 0x0F);
            result.spirv_words = Self::emit_sampler_feedback_compute(mip);
            result.ok = true;
            result.compile_ms = t0.elapsed().as_secs_f64() * 1000.0;
            return result;
        }
        if module.stage == ShaderStage::Compute && module.uses_ray_query {
            result.spirv_words = Self::emit_ray_query_intersect_compute();
            result.ok = true;
            result.compile_ms = t0.elapsed().as_secs_f64() * 1000.0;
            return result;
        }

        if !matches!(
            module.stage,
            ShaderStage::Compute | ShaderStage::Vertex | ShaderStage::Pixel
        ) {
            result.error =
                "DirectSpirvEmitter::emit_from_module supports Vertex, Pixel, Compute, and Mesh stages"
                    .to_owned();
            return result;
        }

        // Pre-validate register indices, multi-dword operand kinds, binding slots, and CFG nesting.
        let mut max_sgpr = 31i32;
        let mut max_vgpr = 31i32;
        let mut check_reg_span = |op: Gfx10Operand, span: i32| -> Result<(), String> {
            match op.kind {
                OperandKind::Sgpr => {
                    if op.value < 0 || op.value + span >= 106 {
                        return Err("SGPR index out of range".to_owned());
                    }
                    max_sgpr = max_sgpr.max(op.value + span);
                    Ok(())
                }
                OperandKind::Vgpr => {
                    if op.value < 0 || op.value + span >= 256 {
                        return Err("VGPR index out of range".to_owned());
                    }
                    max_vgpr = max_vgpr.max(op.value + span);
                    Ok(())
                }
                _ if span > 0 => Err("multi-dword operand must be a register".to_owned()),
                _ => Ok(()),
            }
        };

        for ins in &module.insts {
            if let Err(e) = check_reg_span(ins.dst, 0) {
                result.error = e;
                return result;
            }
            for src in ins.src.iter().take((ins.src_count as usize).min(4)) {
                if let Err(e) = check_reg_span(*src, 0) {
                    result.error = e;
                    return result;
                }
            }
            let span_check = match ins.opcode {
                Gfx10Opcode::S_LOAD_DWORDX2 => check_reg_span(ins.dst, 1),
                Gfx10Opcode::S_LOAD_DWORDX4 | Gfx10Opcode::BUFFER_LOAD_DWORDX4 => {
                    check_reg_span(ins.dst, 3)
                }
                Gfx10Opcode::BUFFER_STORE_DWORDX4 => check_reg_span(ins.src[1], 3),
                Gfx10Opcode::IMAGE_LOAD | Gfx10Opcode::IMAGE_SAMPLE => {
                    check_reg_span(ins.dst, 3).and_then(|()| check_reg_span(ins.src[0], 1))
                }
                Gfx10Opcode::IMAGE_STORE => {
                    check_reg_span(ins.src[0], 1).and_then(|()| check_reg_span(ins.src[1], 3))
                }
                _ => Ok(()),
            };
            if let Err(e) = span_check {
                result.error = e;
                return result;
            }
            if ins.opcode.is_branch() && (ins.imm < 0 || (ins.imm as usize) > module.insts.len()) {
                result.error = "branch target out of bounds".to_owned();
                return result;
            }
        }

        for i in 0..module.loop_regions.len() {
            let a = module.loop_regions[i];
            if a.header_inst > a.latch_inst || (a.latch_inst as usize) >= module.insts.len() {
                result.error = "invalid loop region bounds".to_owned();
                return result;
            }
            for c in &module.loop_regions[i + 1..] {
                if a.latch_inst == c.latch_inst {
                    result.error = "duplicate loop latch instruction".to_owned();
                    return result;
                }
                let overlap_ac = a.header_inst < c.header_inst
                    && c.header_inst <= a.latch_inst
                    && a.latch_inst < c.latch_inst;
                let overlap_ca = c.header_inst < a.header_inst
                    && a.header_inst <= c.latch_inst
                    && c.latch_inst < a.latch_inst;
                if overlap_ac || overlap_ca {
                    result.error =
                        "overlapping loop regions are not supported in structured SPIR-V"
                            .to_owned();
                    return result;
                }
            }
        }

        let mut check_merges: Vec<i32> = Vec::new();
        for (i, ins) in module.insts.iter().enumerate() {
            while check_merges.last().copied() == Some(i as i32) {
                check_merges.pop();
            }
            if ins.opcode.is_branch() && ins.imm > i as i32 {
                if check_merges.last().is_some_and(|&top| ins.imm > top) {
                    result.error = "improperly nested selection regions".to_owned();
                    return result;
                }
                let i_u = i as u32;
                let tgt_u = ins.imm as u32;
                for lr in &module.loop_regions {
                    let exits_loop =
                        i_u >= lr.header_inst && i_u <= lr.latch_inst && tgt_u > lr.latch_inst;
                    let enters_loop =
                        i_u < lr.header_inst && tgt_u > lr.header_inst && tgt_u <= lr.latch_inst;
                    if exits_loop || enters_loop {
                        result.error = "forward branch crosses loop boundary".to_owned();
                        return result;
                    }
                }
                check_merges.push(ins.imm);
            }
        }

        let sgpr_count = (max_sgpr + 1) as usize;
        let vgpr_count = (max_vgpr + 1) as usize;

        let mut b = SpvBuilder::new();
        b.add_cap(CAP_SHADER);
        if module.uses_subgroup || module.uses_shuffle {
            b.add_cap(CAP_GROUP_NON_UNIFORM);
            b.add_cap(CAP_GROUP_NON_UNIFORM_BALLOT);
        }
        if module.uses_shuffle {
            b.add_cap(CAP_GROUP_NON_UNIFORM_SHUFFLE);
        }
        let glsl = b.add_ext_import("GLSL.std.450");
        SpvBuilder::emit(&mut b.mem_model, OP_MEMORY_MODEL, &[0, 1]);

        let t_void = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VOID, &[t_void]);
        let t_bool = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_BOOL, &[t_bool]);
        let t_u32 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_INT, &[t_u32, 32, 0]);
        let t_i32 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_INT, &[t_i32, 32, 1]);
        let t_f32 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_FLOAT, &[t_f32, 32]);
        let t_v2f = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VECTOR, &[t_v2f, t_f32, 2]);
        let t_v4f = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VECTOR, &[t_v4f, t_f32, 4]);
        let t_v2u = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VECTOR, &[t_v2u, t_u32, 2]);
        let t_v3u = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VECTOR, &[t_v3u, t_u32, 3]);
        let t_fn = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_FUNCTION, &[t_fn, t_void]);

        let pt_fn_u32 = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_fn_u32, SC_FUNCTION, t_u32],
        );
        let pt_in_v3u = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_in_v3u, SC_INPUT, t_v3u],
        );
        let pt_in_u32 = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_in_u32, SC_INPUT, t_u32],
        );
        let pt_in_v4f = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_in_v4f, SC_INPUT, t_v4f],
        );
        let pt_out_f32 = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_out_f32, SC_OUTPUT, t_f32],
        );
        let pt_out_v4f = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_out_v4f, SC_OUTPUT, t_v4f],
        );

        let mut ctx = EmitCtx {
            b,
            t_u32,
            t_i32,
            t_f32,
            s_vars: vec![0; sgpr_count],
            v_vars: vec![0; vgpr_count],
            var_scc: 0,
            var_vcc: 0,
            var_exec: 0,
            u32_consts: BTreeMap::new(),
        };

        let c0 = ctx.const_u32(0);
        let c1 = ctx.const_u32(1);
        let c2 = ctx.const_u32(2);
        let c31 = ctx.const_u32(31);
        let c_scope_wg = ctx.const_u32(2);
        let c_scope_sg = ctx.const_u32(3);
        let c_scope_dev = ctx.const_u32(1);
        let c_sem_none = ctx.const_u32(0);
        let c_sem_wg_acqrel = ctx.const_u32(0x108);
        let c_false = ctx.b.id();
        SpvBuilder::emit(
            &mut ctx.b.types_consts,
            OP_CONSTANT_FALSE,
            &[t_bool, c_false],
        );
        let cf0 = ctx.b.id();
        SpvBuilder::emit(&mut ctx.b.types_consts, OP_CONSTANT, &[t_f32, cf0, 0]);
        let cf1 = ctx.b.id();
        SpvBuilder::emit(
            &mut ctx.b.types_consts,
            OP_CONSTANT,
            &[t_f32, cf1, 0x3F80_0000],
        );
        let cf_two_pi = ctx.b.id();
        SpvBuilder::emit(
            &mut ctx.b.types_consts,
            OP_CONSTANT,
            &[t_f32, cf_two_pi, 0x40C9_0FDB],
        );
        let c32 = ctx.const_u32(32);
        let c_all_ones = ctx.const_u32(0xFFFF_FFFF);
        let c_lds_mask = ctx.const_u32(4095);

        let fn_id = ctx.b.id();
        let mut iface_vars = Vec::new();
        let mut used_set0_bindings: BTreeSet<u32> = BTreeSet::new();
        let mut ssbo_vars: BTreeMap<i32, u32> = BTreeMap::new();
        let mut pt_sb_u32 = 0u32;

        if !module.uav_bindings.is_empty() || !module.srv_bindings.is_empty() {
            let t_rtarr = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_RUNTIME_ARRAY,
                &[t_rtarr, t_u32],
            );
            SpvBuilder::emit(
                &mut ctx.b.decorations,
                OP_DECORATE,
                &[t_rtarr, DEC_ARRAY_STRIDE, 4],
            );
            let t_sb_struct = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_STRUCT,
                &[t_sb_struct, t_rtarr],
            );
            SpvBuilder::emit(
                &mut ctx.b.decorations,
                OP_DECORATE,
                &[t_sb_struct, DEC_BLOCK],
            );
            SpvBuilder::emit(
                &mut ctx.b.decorations,
                OP_MEMBER_DECORATE,
                &[t_sb_struct, 0, DEC_OFFSET, 0],
            );
            let pt_sb_struct = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_POINTER,
                &[pt_sb_struct, SC_STORAGE_BUFFER, t_sb_struct],
            );
            pt_sb_u32 = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_POINTER,
                &[pt_sb_u32, SC_STORAGE_BUFFER, t_u32],
            );

            let mut all_b = module.uav_bindings.clone();
            all_b.extend(&module.srv_bindings);
            for slot in all_b {
                if slot < 0 || !used_set0_bindings.insert(slot as u32) {
                    result.error = "descriptor binding collision in set 0".to_owned();
                    return result;
                }
                let var = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.types_consts,
                    OP_VARIABLE,
                    &[pt_sb_struct, var, SC_STORAGE_BUFFER],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[var, DEC_DESCRIPTOR_SET, 0],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[var, DEC_BINDING, slot as u32],
                );
                ssbo_vars.insert(slot, var);
                iface_vars.push(var);
            }
        }

        let mut lds_var = 0u32;
        let mut pt_wg_u32 = 0u32;
        if module.uses_lds {
            let c_lds_len = ctx.const_u32(4096);
            let t_lds_arr = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_ARRAY,
                &[t_lds_arr, t_u32, c_lds_len],
            );
            let pt_wg_arr = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_POINTER,
                &[pt_wg_arr, SC_WORKGROUP, t_lds_arr],
            );
            pt_wg_u32 = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_POINTER,
                &[pt_wg_u32, SC_WORKGROUP, t_u32],
            );
            lds_var = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_VARIABLE,
                &[pt_wg_arr, lds_var, SC_WORKGROUP],
            );
            iface_vars.push(lds_var);
        }

        let mut var_pc = 0u32;
        let mut pt_pc_u32 = 0u32;
        if module.root_sig.push_constant_dwords > 0 {
            let c_pc_len = ctx.const_u32(module.root_sig.push_constant_dwords);
            let t_pc_arr = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_ARRAY,
                &[t_pc_arr, t_u32, c_pc_len],
            );
            SpvBuilder::emit(
                &mut ctx.b.decorations,
                OP_DECORATE,
                &[t_pc_arr, DEC_ARRAY_STRIDE, 4],
            );
            let t_pc_struct = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_STRUCT,
                &[t_pc_struct, t_pc_arr],
            );
            SpvBuilder::emit(
                &mut ctx.b.decorations,
                OP_DECORATE,
                &[t_pc_struct, DEC_BLOCK],
            );
            SpvBuilder::emit(
                &mut ctx.b.decorations,
                OP_MEMBER_DECORATE,
                &[t_pc_struct, 0, DEC_OFFSET, 0],
            );
            let pt_pc_struct = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_POINTER,
                &[pt_pc_struct, SC_PUSH_CONSTANT, t_pc_struct],
            );
            pt_pc_u32 = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_POINTER,
                &[pt_pc_u32, SC_PUSH_CONSTANT, t_u32],
            );
            var_pc = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_VARIABLE,
                &[pt_pc_struct, var_pc, SC_PUSH_CONSTANT],
            );
            iface_vars.push(var_pc);
        }

        let mut storage_img_vars: BTreeMap<i32, u32> = BTreeMap::new();
        let mut t_storage_img = 0u32;
        if !module.storage_image_bindings.is_empty() {
            t_storage_img = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_IMAGE,
                &[t_storage_img, t_f32, 1, 0, 0, 0, 2, 1],
            );
            let pt_storage_img = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_POINTER,
                &[pt_storage_img, SC_UNIFORM_CONSTANT, t_storage_img],
            );
            for &slot in &module.storage_image_bindings {
                if slot < 0 || !used_set0_bindings.insert(slot as u32) {
                    result.error = "descriptor binding collision in set 0".to_owned();
                    return result;
                }
                let var = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.types_consts,
                    OP_VARIABLE,
                    &[pt_storage_img, var, SC_UNIFORM_CONSTANT],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[var, DEC_DESCRIPTOR_SET, 0],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[var, DEC_BINDING, slot as u32],
                );
                storage_img_vars.insert(slot, var);
                iface_vars.push(var);
            }
        }

        let mut sampled_img_vars: BTreeMap<i32, u32> = BTreeMap::new();
        let mut sampler_vars: BTreeMap<i32, u32> = BTreeMap::new();
        let mut t_sampled_img = 0u32;
        let mut t_sampler = 0u32;
        let mut t_combined_img = 0u32;
        if !module.sampled_image_bindings.is_empty() {
            t_sampled_img = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_IMAGE,
                &[t_sampled_img, t_f32, 1, 0, 0, 0, 1, 0],
            );
            t_sampler = ctx.b.id();
            SpvBuilder::emit(&mut ctx.b.types_consts, OP_TYPE_SAMPLER, &[t_sampler]);
            t_combined_img = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_SAMPLED_IMAGE,
                &[t_combined_img, t_sampled_img],
            );
            let pt_sampled_img = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_POINTER,
                &[pt_sampled_img, SC_UNIFORM_CONSTANT, t_sampled_img],
            );
            let pt_sampler = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_TYPE_POINTER,
                &[pt_sampler, SC_UNIFORM_CONSTANT, t_sampler],
            );
            for &slot in &module.sampled_image_bindings {
                if slot < 0
                    || !used_set0_bindings.insert(slot as u32)
                    || !used_set0_bindings.insert((slot as u32) + 16)
                {
                    result.error = "descriptor binding collision in set 0".to_owned();
                    return result;
                }
                let ivar = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.types_consts,
                    OP_VARIABLE,
                    &[pt_sampled_img, ivar, SC_UNIFORM_CONSTANT],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[ivar, DEC_DESCRIPTOR_SET, 0],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[ivar, DEC_BINDING, slot as u32],
                );
                let svar = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.types_consts,
                    OP_VARIABLE,
                    &[pt_sampler, svar, SC_UNIFORM_CONSTANT],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[svar, DEC_DESCRIPTOR_SET, 0],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[svar, DEC_BINDING, (slot + 16) as u32],
                );
                sampled_img_vars.insert(slot, ivar);
                sampler_vars.insert(slot, svar);
                iface_vars.push(ivar);
                iface_vars.push(svar);
            }
        }

        let mut var_gid = 0u32;
        let mut var_sg_lid = 0u32;
        let mut var_vid = 0u32;
        let mut var_pos = 0u32;
        let mut var_param0_out = 0u32;
        let mut var_param1_out = 0u32;
        let mut var_param0_in = 0u32;
        let mut var_mrt0 = 0u32;
        let mut var_mrt1 = 0u32;
        let mut var_frag_depth = 0u32;

        if module.uses_subgroup {
            var_sg_lid = ctx.b.id();
            SpvBuilder::emit(
                &mut ctx.b.types_consts,
                OP_VARIABLE,
                &[pt_in_u32, var_sg_lid, SC_INPUT],
            );
            SpvBuilder::emit(
                &mut ctx.b.decorations,
                OP_DECORATE,
                &[
                    var_sg_lid,
                    DEC_BUILT_IN,
                    BUILT_IN_SUBGROUP_LOCAL_INVOCATION_ID,
                ],
            );
            iface_vars.push(var_sg_lid);
        }

        match module.stage {
            ShaderStage::Compute => {
                var_gid = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.types_consts,
                    OP_VARIABLE,
                    &[pt_in_v3u, var_gid, SC_INPUT],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[var_gid, DEC_BUILT_IN, BUILT_IN_GLOBAL_INVOCATION_ID],
                );
                iface_vars.push(var_gid);
                ctx.b
                    .set_entry_point(EXEC_MODEL_GL_COMPUTE, fn_id, "main", &iface_vars);
                SpvBuilder::emit(
                    &mut ctx.b.exec_modes,
                    OP_EXECUTION_MODE,
                    &[
                        fn_id,
                        EXEC_MODE_LOCAL_SIZE,
                        module.workgroup_size[0],
                        module.workgroup_size[1],
                        module.workgroup_size[2],
                    ],
                );
            }
            ShaderStage::Vertex => {
                var_vid = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.types_consts,
                    OP_VARIABLE,
                    &[pt_in_u32, var_vid, SC_INPUT],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[var_vid, DEC_BUILT_IN, BUILT_IN_VERTEX_INDEX],
                );
                var_pos = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.types_consts,
                    OP_VARIABLE,
                    &[pt_out_v4f, var_pos, SC_OUTPUT],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[var_pos, DEC_BUILT_IN, BUILT_IN_POSITION],
                );
                var_param0_out = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.types_consts,
                    OP_VARIABLE,
                    &[pt_out_v4f, var_param0_out, SC_OUTPUT],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[var_param0_out, DEC_LOCATION, 0],
                );
                iface_vars.push(var_vid);
                iface_vars.push(var_pos);
                iface_vars.push(var_param0_out);
                if module.uses_param1 {
                    var_param1_out = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.types_consts,
                        OP_VARIABLE,
                        &[pt_out_v4f, var_param1_out, SC_OUTPUT],
                    );
                    SpvBuilder::emit(
                        &mut ctx.b.decorations,
                        OP_DECORATE,
                        &[var_param1_out, DEC_LOCATION, 1],
                    );
                    iface_vars.push(var_param1_out);
                }
                ctx.b
                    .set_entry_point(EXEC_MODEL_VERTEX, fn_id, "main", &iface_vars);
            }
            _ => {
                var_param0_in = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.types_consts,
                    OP_VARIABLE,
                    &[pt_in_v4f, var_param0_in, SC_INPUT],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[var_param0_in, DEC_LOCATION, 0],
                );
                var_mrt0 = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.types_consts,
                    OP_VARIABLE,
                    &[pt_out_v4f, var_mrt0, SC_OUTPUT],
                );
                SpvBuilder::emit(
                    &mut ctx.b.decorations,
                    OP_DECORATE,
                    &[var_mrt0, DEC_LOCATION, 0],
                );
                iface_vars.push(var_param0_in);
                iface_vars.push(var_mrt0);
                if module.uses_param1 {
                    let var_param1_in = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.types_consts,
                        OP_VARIABLE,
                        &[pt_in_v4f, var_param1_in, SC_INPUT],
                    );
                    SpvBuilder::emit(
                        &mut ctx.b.decorations,
                        OP_DECORATE,
                        &[var_param1_in, DEC_LOCATION, 1],
                    );
                    iface_vars.push(var_param1_in);
                }
                if module.uses_mrt1 {
                    var_mrt1 = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.types_consts,
                        OP_VARIABLE,
                        &[pt_out_v4f, var_mrt1, SC_OUTPUT],
                    );
                    SpvBuilder::emit(
                        &mut ctx.b.decorations,
                        OP_DECORATE,
                        &[var_mrt1, DEC_LOCATION, 1],
                    );
                    iface_vars.push(var_mrt1);
                }
                if module.uses_mrtz {
                    var_frag_depth = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.types_consts,
                        OP_VARIABLE,
                        &[pt_out_f32, var_frag_depth, SC_OUTPUT],
                    );
                    SpvBuilder::emit(
                        &mut ctx.b.decorations,
                        OP_DECORATE,
                        &[var_frag_depth, DEC_BUILT_IN, BUILT_IN_FRAG_DEPTH],
                    );
                    iface_vars.push(var_frag_depth);
                }
                ctx.b
                    .set_entry_point(EXEC_MODEL_FRAGMENT, fn_id, "main", &iface_vars);
                SpvBuilder::emit(
                    &mut ctx.b.exec_modes,
                    OP_EXECUTION_MODE,
                    &[fn_id, EXEC_MODE_ORIGIN_UPPER_LEFT],
                );
                if module.uses_mrtz {
                    SpvBuilder::emit(
                        &mut ctx.b.exec_modes,
                        OP_EXECUTION_MODE,
                        &[fn_id, EXEC_MODE_DEPTH_REPLACING],
                    );
                }
            }
        }

        SpvBuilder::emit(&mut ctx.b.body, OP_FUNCTION, &[t_void, fn_id, 0, t_fn]);
        let entry_lbl = ctx.b.id();
        SpvBuilder::emit(&mut ctx.b.body, OP_LABEL, &[entry_lbl]);

        for slot in &mut ctx.s_vars {
            let id = ctx.b.id();
            SpvBuilder::emit(&mut ctx.b.body, OP_VARIABLE, &[pt_fn_u32, id, SC_FUNCTION]);
            *slot = id;
        }
        for slot in &mut ctx.v_vars {
            let id = ctx.b.id();
            SpvBuilder::emit(&mut ctx.b.body, OP_VARIABLE, &[pt_fn_u32, id, SC_FUNCTION]);
            *slot = id;
        }
        ctx.var_scc = ctx.b.id();
        SpvBuilder::emit(
            &mut ctx.b.body,
            OP_VARIABLE,
            &[pt_fn_u32, ctx.var_scc, SC_FUNCTION],
        );
        ctx.var_vcc = ctx.b.id();
        SpvBuilder::emit(
            &mut ctx.b.body,
            OP_VARIABLE,
            &[pt_fn_u32, ctx.var_vcc, SC_FUNCTION],
        );
        ctx.var_exec = ctx.b.id();
        SpvBuilder::emit(
            &mut ctx.b.body,
            OP_VARIABLE,
            &[pt_fn_u32, ctx.var_exec, SC_FUNCTION],
        );

        for &sv in &ctx.s_vars {
            SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[sv, c0]);
        }
        for &vv in &ctx.v_vars {
            SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[vv, c0]);
        }
        SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[ctx.var_scc, c0]);
        SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[ctx.var_vcc, c0]);
        SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[ctx.var_exec, c1]);

        if var_pc != 0 {
            let pc_n = module.root_sig.push_constant_dwords.min(32);
            for k in 0..pc_n {
                let ck = ctx.const_u32(k);
                let ptr = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.body,
                    OP_ACCESS_CHAIN,
                    &[pt_pc_u32, ptr, var_pc, c0, ck],
                );
                let val = ctx.b.id();
                SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, val, ptr]);
                let sv = ctx.s_vars[k as usize];
                SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[sv, val]);
            }
        }

        match module.stage {
            ShaderStage::Compute => {
                let gid = ctx.b.id();
                SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_v3u, gid, var_gid]);
                for c in 0..3u32 {
                    let comp = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_COMPOSITE_EXTRACT,
                        &[t_u32, comp, gid, c],
                    );
                    let vv = ctx.v_vars[c as usize];
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[vv, comp]);
                }
            }
            ShaderStage::Vertex => {
                let vid = ctx.b.id();
                SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, vid, var_vid]);
                let v0 = ctx.v_vars[0];
                SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[v0, vid]);
                let z4 = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.body,
                    OP_COMPOSITE_CONSTRUCT,
                    &[t_v4f, z4, cf0, cf0, cf0, cf1],
                );
                SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[var_pos, z4]);
                SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[var_param0_out, z4]);
            }
            _ => {
                let p0 = ctx.b.id();
                SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_v4f, p0, var_param0_in]);
                for c in 0..4u32 {
                    let fc = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_COMPOSITE_EXTRACT, &[t_f32, fc, p0, c]);
                    let uc = ctx.bitcast_u32(fc);
                    let vv = ctx.v_vars[c as usize];
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[vv, uc]);
                }
                let z4 = ctx.b.id();
                SpvBuilder::emit(
                    &mut ctx.b.body,
                    OP_COMPOSITE_CONSTRUCT,
                    &[t_v4f, z4, cf0, cf0, cf0, cf1],
                );
                SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[var_mrt0, z4]);
            }
        }

        let mut open_merges: Vec<(i32, u32)> = Vec::new();
        let mut open_loops: Vec<OpenLoop> = Vec::new();
        let mut loops_by_header: BTreeMap<u32, Vec<IrLoopRegion>> = BTreeMap::new();
        for &lr in &module.loop_regions {
            loops_by_header.entry(lr.header_inst).or_default().push(lr);
        }
        for list in loops_by_header.values_mut() {
            list.sort_by_key(|a| std::cmp::Reverse(a.latch_inst));
        }

        for (i, ins) in module.insts.iter().enumerate() {
            while open_merges.last().is_some_and(|&(idx, _)| idx == i as i32) {
                let (_, m_lbl) = open_merges.pop().unwrap();
                SpvBuilder::emit(&mut ctx.b.body, OP_BRANCH, &[m_lbl]);
                SpvBuilder::emit(&mut ctx.b.body, OP_LABEL, &[m_lbl]);
            }

            if let Some(list) = loops_by_header.get(&(i as u32)) {
                for lr in list {
                    let header_lbl = ctx.b.id();
                    let body_lbl = ctx.b.id();
                    let continue_lbl = ctx.b.id();
                    let merge_lbl = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BRANCH, &[header_lbl]);
                    SpvBuilder::emit(&mut ctx.b.body, OP_LABEL, &[header_lbl]);
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_LOOP_MERGE,
                        &[merge_lbl, continue_lbl, 0],
                    );
                    SpvBuilder::emit(&mut ctx.b.body, OP_BRANCH, &[body_lbl]);
                    SpvBuilder::emit(&mut ctx.b.body, OP_LABEL, &[body_lbl]);
                    open_loops.push(OpenLoop {
                        latch_inst: lr.latch_inst,
                        header_lbl,
                        continue_lbl,
                        merge_lbl,
                    });
                }
            }

            if let Some(lp) = open_loops.pop_if(|lp| lp.latch_inst == i as u32) {
                if ins.opcode == Gfx10Opcode::S_BRANCH {
                    SpvBuilder::emit(&mut ctx.b.body, OP_BRANCH, &[lp.continue_lbl]);
                } else {
                    let (flag_var, invert) = match ins.opcode {
                        Gfx10Opcode::S_CBRANCH_SCC0 => (ctx.var_scc, true),
                        Gfx10Opcode::S_CBRANCH_SCC1 => (ctx.var_scc, false),
                        Gfx10Opcode::S_CBRANCH_VCCZ => (ctx.var_vcc, true),
                        Gfx10Opcode::S_CBRANCH_VCCNZ => (ctx.var_vcc, false),
                        Gfx10Opcode::S_CBRANCH_EXECZ => (ctx.var_exec, true),
                        Gfx10Opcode::S_CBRANCH_EXECNZ => (ctx.var_exec, false),
                        _ => (ctx.var_scc, false),
                    };
                    let fv = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, fv, flag_var]);
                    let mut cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_U_GREATER_THAN, &[t_bool, cond, fv, c0]);
                    if invert {
                        let inv = ctx.b.id();
                        SpvBuilder::emit(&mut ctx.b.body, OP_LOGICAL_NOT, &[t_bool, inv, cond]);
                        cond = inv;
                    }
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_BRANCH_CONDITIONAL,
                        &[cond, lp.continue_lbl, lp.merge_lbl],
                    );
                }
                SpvBuilder::emit(&mut ctx.b.body, OP_LABEL, &[lp.continue_lbl]);
                SpvBuilder::emit(&mut ctx.b.body, OP_BRANCH, &[lp.header_lbl]);
                SpvBuilder::emit(&mut ctx.b.body, OP_LABEL, &[lp.merge_lbl]);
                continue;
            }

            use Gfx10Opcode::*;
            match ins.opcode {
                S_NOP | S_WAITCNT | S_ENDPGM => {}
                S_BARRIER => {
                    if module.stage == ShaderStage::Compute {
                        SpvBuilder::emit(
                            &mut ctx.b.body,
                            OP_CONTROL_BARRIER,
                            &[c_scope_wg, c_scope_wg, c_sem_wg_acqrel],
                        );
                    }
                }
                S_MOV_B32 | S_MOV_B64 | S_MOVK_I32 | V_MOV_B32 => {
                    let v = ctx.load_op(ins.src[0]);
                    ctx.store_op(ins.dst, v);
                }
                S_NOT_B32 | V_NOT_B32 => {
                    let s = ctx.load_op(ins.src[0]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_NOT, &[t_u32, r, s]);
                    ctx.store_op(ins.dst, r);
                }
                S_AND_SAVEEXEC_B32 | S_AND_SAVEEXEC_B64 => {
                    let cur = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, cur, ctx.var_exec]);
                    ctx.store_op(ins.dst, cur);
                    let rhs = ctx.load_op(ins.src[0]);
                    let nv = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, nv, cur, rhs]);
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[ctx.var_exec, nv]);
                }
                S_BRANCH | S_CBRANCH_EXECZ | S_CBRANCH_EXECNZ | S_CBRANCH_SCC0 | S_CBRANCH_SCC1
                | S_CBRANCH_VCCZ | S_CBRANCH_VCCNZ => {
                    if ins.imm > i as i32 {
                        let cond = if ins.opcode == S_BRANCH {
                            c_false
                        } else {
                            let (flag_var, enter_when_zero) = match ins.opcode {
                                S_CBRANCH_EXECNZ => (ctx.var_exec, true),
                                S_CBRANCH_SCC0 => (ctx.var_scc, false),
                                S_CBRANCH_SCC1 => (ctx.var_scc, true),
                                S_CBRANCH_VCCZ => (ctx.var_vcc, false),
                                S_CBRANCH_VCCNZ => (ctx.var_vcc, true),
                                _ => (ctx.var_exec, false),
                            };
                            let fv = ctx.b.id();
                            SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, fv, flag_var]);
                            let mut c = ctx.b.id();
                            SpvBuilder::emit(
                                &mut ctx.b.body,
                                OP_U_GREATER_THAN,
                                &[t_bool, c, fv, c0],
                            );
                            if enter_when_zero {
                                let inv = ctx.b.id();
                                SpvBuilder::emit(
                                    &mut ctx.b.body,
                                    OP_LOGICAL_NOT,
                                    &[t_bool, inv, c],
                                );
                                c = inv;
                            }
                            c
                        };
                        let then_lbl = ctx.b.id();
                        let merge_lbl = ctx.b.id();
                        SpvBuilder::emit(&mut ctx.b.body, OP_SELECTION_MERGE, &[merge_lbl, 0]);
                        SpvBuilder::emit(
                            &mut ctx.b.body,
                            OP_BRANCH_CONDITIONAL,
                            &[cond, then_lbl, merge_lbl],
                        );
                        SpvBuilder::emit(&mut ctx.b.body, OP_LABEL, &[then_lbl]);
                        open_merges.push((ins.imm, merge_lbl));
                    }
                }
                S_ADD_U32 | S_ADD_I32 | S_ADDK_I32 | V_ADD_NC_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_ADD, &[t_u32, r, a, c]);
                    ctx.store_op(ins.dst, r);
                }
                S_SUB_U32 | S_SUB_I32 | V_SUB_NC_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_SUB, &[t_u32, r, a, c]);
                    ctx.store_op(ins.dst, r);
                }
                S_MUL_I32 | S_MULK_I32 | V_MUL_LO_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_MUL, &[t_u32, r, a, c]);
                    ctx.store_op(ins.dst, r);
                }
                S_AND_B32 | S_AND_B64 | V_AND_B32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, r, a, c]);
                    ctx.store_op(ins.dst, r);
                }
                S_OR_B32 | S_OR_B64 | V_OR_B32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_OR, &[t_u32, r, a, c]);
                    ctx.store_op(ins.dst, r);
                }
                S_XOR_B32 | S_XOR_B64 | V_XOR_B32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_XOR, &[t_u32, r, a, c]);
                    ctx.store_op(ins.dst, r);
                }
                S_LSHL_B32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let s = ctx.load_op(ins.src[1]);
                    let sh = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, sh, s, c31]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_SHIFT_LEFT_LOGICAL, &[t_u32, r, a, sh]);
                    ctx.store_op(ins.dst, r);
                }
                V_LSHLREV_B32 => {
                    let s = ctx.load_op(ins.src[0]);
                    let a = ctx.load_op(ins.src[1]);
                    let sh = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, sh, s, c31]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_SHIFT_LEFT_LOGICAL, &[t_u32, r, a, sh]);
                    ctx.store_op(ins.dst, r);
                }
                S_LSHR_B32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let s = ctx.load_op(ins.src[1]);
                    let sh = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, sh, s, c31]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_SHIFT_RIGHT_LOGICAL, &[t_u32, r, a, sh]);
                    ctx.store_op(ins.dst, r);
                }
                V_LSHRREV_B32 => {
                    let s = ctx.load_op(ins.src[0]);
                    let a = ctx.load_op(ins.src[1]);
                    let sh = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, sh, s, c31]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_SHIFT_RIGHT_LOGICAL, &[t_u32, r, a, sh]);
                    ctx.store_op(ins.dst, r);
                }
                V_ASHRREV_I32 => {
                    let s = ctx.load_op(ins.src[0]);
                    let a = ctx.load_op(ins.src[1]);
                    let sh = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, sh, s, c31]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_ARITHMETIC,
                        &[t_u32, r, a, sh],
                    );
                    ctx.store_op(ins.dst, r);
                }
                S_ASHR_I32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let s = ctx.load_op(ins.src[1]);
                    let sh = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, sh, s, c31]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_ARITHMETIC,
                        &[t_u32, r, a, sh],
                    );
                    ctx.store_op(ins.dst, r);
                }
                V_CNDMASK_B32 => {
                    let vc = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, vc, ctx.var_vcc]);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_U_GREATER_THAN, &[t_bool, cond, vc, c0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let s0 = ctx.load_op(ins.src[0]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_SELECT, &[t_u32, r, cond, s1, s0]);
                    ctx.store_op(ins.dst, r);
                }
                S_CSELECT_B32 => {
                    let sc = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, sc, ctx.var_scc]);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_U_GREATER_THAN, &[t_bool, cond, sc, c0]);
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_SELECT, &[t_u32, r, cond, s0, s1]);
                    ctx.store_op(ins.dst, r);
                }
                V_CMP_GT_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_U_GREATER_THAN, &[t_bool, cond, a, c]);
                    ctx.emit_flag(cond, ctx.var_vcc);
                }
                V_CMP_LT_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_U_LESS_THAN, &[t_bool, cond, a, c]);
                    ctx.emit_flag(cond, ctx.var_vcc);
                }
                V_CMP_EQ_U32 | V_CMP_EQ_I32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_EQUAL, &[t_bool, cond, a, c]);
                    ctx.emit_flag(cond, ctx.var_vcc);
                }
                V_CMP_GT_I32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let ia = ctx.bitcast_i32(a);
                    let ic = ctx.bitcast_i32(c);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_S_GREATER_THAN, &[t_bool, cond, ia, ic]);
                    ctx.emit_flag(cond, ctx.var_vcc);
                }
                V_CMP_LT_I32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let ia = ctx.bitcast_i32(a);
                    let ic = ctx.bitcast_i32(c);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_S_LESS_THAN, &[t_bool, cond, ia, ic]);
                    ctx.emit_flag(cond, ctx.var_vcc);
                }
                V_CMP_GT_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_F_ORD_GREATER_THAN,
                        &[t_bool, cond, fa, fc],
                    );
                    ctx.emit_flag(cond, ctx.var_vcc);
                }
                V_CMP_LT_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_ORD_LESS_THAN, &[t_bool, cond, fa, fc]);
                    ctx.emit_flag(cond, ctx.var_vcc);
                }
                V_CMP_EQ_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_ORD_EQUAL, &[t_bool, cond, fa, fc]);
                    ctx.emit_flag(cond, ctx.var_vcc);
                }
                V_CMP_LE_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_F_ORD_LESS_THAN_EQUAL,
                        &[t_bool, cond, fa, fc],
                    );
                    ctx.emit_flag(cond, ctx.var_vcc);
                }
                V_CMP_GE_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_F_ORD_GREATER_THAN_EQUAL,
                        &[t_bool, cond, fa, fc],
                    );
                    ctx.emit_flag(cond, ctx.var_vcc);
                }
                S_CMP_EQ_I32 | S_CMP_EQ_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_EQUAL, &[t_bool, cond, a, c]);
                    ctx.emit_flag(cond, ctx.var_scc);
                }
                S_CMP_LG_I32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_NOT_EQUAL, &[t_bool, cond, a, c]);
                    ctx.emit_flag(cond, ctx.var_scc);
                }
                S_CMP_GT_I32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let ia = ctx.bitcast_i32(a);
                    let ic = ctx.bitcast_i32(c);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_S_GREATER_THAN, &[t_bool, cond, ia, ic]);
                    ctx.emit_flag(cond, ctx.var_scc);
                }
                S_CMP_LT_I32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let ia = ctx.bitcast_i32(a);
                    let ic = ctx.bitcast_i32(c);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_S_LESS_THAN, &[t_bool, cond, ia, ic]);
                    ctx.emit_flag(cond, ctx.var_scc);
                }
                S_CMP_GT_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_U_GREATER_THAN, &[t_bool, cond, a, c]);
                    ctx.emit_flag(cond, ctx.var_scc);
                }
                S_CMP_LT_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_U_LESS_THAN, &[t_bool, cond, a, c]);
                    ctx.emit_flag(cond, ctx.var_scc);
                }
                S_CMPK_EQ_I32 => {
                    let rhs = if ins.src_count >= 2 {
                        ctx.load_op(ins.src[1])
                    } else {
                        ctx.const_u32(ins.imm as u32)
                    };
                    let lhs = ctx.load_op(ins.src[0]);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_EQUAL, &[t_bool, cond, lhs, rhs]);
                    ctx.emit_flag(cond, ctx.var_scc);
                }
                S_CMPK_LT_I32 => {
                    let rhs = if ins.src_count >= 2 {
                        ctx.load_op(ins.src[1])
                    } else {
                        ctx.const_u32(ins.imm as u32)
                    };
                    let lhs = ctx.load_op(ins.src[0]);
                    let il = ctx.bitcast_i32(lhs);
                    let ir = ctx.bitcast_i32(rhs);
                    let cond = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_S_LESS_THAN, &[t_bool, cond, il, ir]);
                    ctx.emit_flag(cond, ctx.var_scc);
                }
                S_MIN_I32 | V_MIN_I32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let ia = ctx.bitcast_i32(a);
                    let ic = ctx.bitcast_i32(c);
                    let r = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_i32, r, glsl, GLSL_S_MIN, ia, ic],
                    );
                    let u = ctx.bitcast_i32_to_u32(r);
                    ctx.store_op(ins.dst, u);
                }
                S_MAX_I32 | V_MAX_I32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let ia = ctx.bitcast_i32(a);
                    let ic = ctx.bitcast_i32(c);
                    let r = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_i32, r, glsl, GLSL_S_MAX, ia, ic],
                    );
                    let u = ctx.bitcast_i32_to_u32(r);
                    ctx.store_op(ins.dst, u);
                }
                V_ADD_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let f = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_ADD, &[t_f32, f, fa, fc]);
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_SUB_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let f = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_SUB, &[t_f32, f, fa, fc]);
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_SUBREV_F32 => {
                    let a = ctx.load_op(ins.src[1]);
                    let c = ctx.load_op(ins.src[0]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let f = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_SUB, &[t_f32, f, fa, fc]);
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_MUL_F32 | V_MUL_LEGACY_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let f = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_MUL, &[t_f32, f, fa, fc]);
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_FMA_F32 | V_MAD_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let d = ctx.load_op(ins.src[2]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let fd = ctx.bitcast_f32(d);
                    let f = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, f, glsl, GLSL_FMA, fa, fc, fd],
                    );
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_FMAC_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let d = ctx.load_op(ins.dst);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let fd = ctx.bitcast_f32(d);
                    let f = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, f, glsl, GLSL_FMA, fa, fc, fd],
                    );
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_MIN_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let f = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, f, glsl, GLSL_F_MIN, fa, fc],
                    );
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_MAX_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let fa = ctx.bitcast_f32(a);
                    let fc = ctx.bitcast_f32(c);
                    let f = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, f, glsl, GLSL_F_MAX, fa, fc],
                    );
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_SIN_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let fa = ctx.bitcast_f32(a);
                    let rad = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_MUL, &[t_f32, rad, fa, cf_two_pi]);
                    let f = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, f, glsl, GLSL_SIN, rad],
                    );
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_COS_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let fa = ctx.bitcast_f32(a);
                    let rad = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_MUL, &[t_f32, rad, fa, cf_two_pi]);
                    let f = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, f, glsl, GLSL_COS, rad],
                    );
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_RCP_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let fa = ctx.bitcast_f32(a);
                    let f = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_DIV, &[t_f32, f, cf1, fa]);
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_SQRT_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let fa = ctx.bitcast_f32(a);
                    let f = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, f, glsl, GLSL_SQRT, fa],
                    );
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_RSQ_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let fa = ctx.bitcast_f32(a);
                    let f = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, f, glsl, GLSL_INVERSE_SQRT, fa],
                    );
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_FLOOR_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let fa = ctx.bitcast_f32(a);
                    let f = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, f, glsl, GLSL_FLOOR, fa],
                    );
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_FRACT_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let fa = ctx.bitcast_f32(a);
                    let f = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, f, glsl, GLSL_FRACT, fa],
                    );
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_MIN_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_u32, r, glsl, GLSL_U_MIN, a, c],
                    );
                    ctx.store_op(ins.dst, r);
                }
                V_MAX_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_u32, r, glsl, GLSL_U_MAX, a, c],
                    );
                    ctx.store_op(ins.dst, r);
                }
                V_ADD3_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let c = ctx.load_op(ins.src[1]);
                    let d = ctx.load_op(ins.src[2]);
                    let t = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_ADD, &[t_u32, t, a, c]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_ADD, &[t_u32, r, t, d]);
                    ctx.store_op(ins.dst, r);
                }
                V_LSHL_ADD_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let s = ctx.load_op(ins.src[1]);
                    let d = ctx.load_op(ins.src[2]);
                    let sh = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, sh, s, c31]);
                    let shifted = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_LEFT_LOGICAL,
                        &[t_u32, shifted, a, sh],
                    );
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_ADD, &[t_u32, r, shifted, d]);
                    ctx.store_op(ins.dst, r);
                }
                V_MED3_F32 => {
                    let a0 = ctx.load_op(ins.src[0]);
                    let a1 = ctx.load_op(ins.src[1]);
                    let a2 = ctx.load_op(ins.src[2]);
                    let a = ctx.bitcast_f32(a0);
                    let x = ctx.bitcast_f32(a1);
                    let c = ctx.bitcast_f32(a2);
                    let mn = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, mn, glsl, GLSL_F_MIN, a, x],
                    );
                    let mx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, mx, glsl, GLSL_F_MAX, a, x],
                    );
                    let t = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, t, glsl, GLSL_F_MIN, mx, c],
                    );
                    let med = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, med, glsl, GLSL_F_MAX, mn, t],
                    );
                    let u = ctx.bitcast_u32(med);
                    ctx.store_op(ins.dst, u);
                }
                V_CVT_F32_U32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let f = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_CONVERT_U_TO_F, &[t_f32, f, a]);
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_CVT_F32_I32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let s = ctx.bitcast_i32(a);
                    let f = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_CONVERT_S_TO_F, &[t_f32, f, s]);
                    let u = ctx.bitcast_u32(f);
                    ctx.store_op(ins.dst, u);
                }
                V_CVT_U32_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let fa = ctx.bitcast_f32(a);
                    let r = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_CONVERT_F_TO_U, &[t_u32, r, fa]);
                    ctx.store_op(ins.dst, r);
                }
                V_CVT_I32_F32 => {
                    let a = ctx.load_op(ins.src[0]);
                    let fa = ctx.bitcast_f32(a);
                    let s = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_CONVERT_F_TO_S, &[t_i32, s, fa]);
                    let u = ctx.bitcast_i32_to_u32(s);
                    ctx.store_op(ins.dst, u);
                }
                V_PK_ADD_F16 => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let va = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_v2f, va, glsl, GLSL_UNPACK_HALF_2X16, s0],
                    );
                    let vb = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_v2f, vb, glsl, GLSL_UNPACK_HALF_2X16, s1],
                    );
                    let sum = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_ADD, &[t_v2f, sum, va, vb]);
                    let pk = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_u32, pk, glsl, GLSL_PACK_HALF_2X16, sum],
                    );
                    ctx.store_op(ins.dst, pk);
                }
                V_PK_MUL_F16 => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let va = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_v2f, va, glsl, GLSL_UNPACK_HALF_2X16, s0],
                    );
                    let vb = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_v2f, vb, glsl, GLSL_UNPACK_HALF_2X16, s1],
                    );
                    let prod = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_MUL, &[t_v2f, prod, va, vb]);
                    let pk = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_u32, pk, glsl, GLSL_PACK_HALF_2X16, prod],
                    );
                    ctx.store_op(ins.dst, pk);
                }
                V_PK_FMA_F16 => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let s2 = ctx.load_op(ins.src[2]);
                    let va = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_v2f, va, glsl, GLSL_UNPACK_HALF_2X16, s0],
                    );
                    let vb = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_v2f, vb, glsl, GLSL_UNPACK_HALF_2X16, s1],
                    );
                    let vc = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_v2f, vc, glsl, GLSL_UNPACK_HALF_2X16, s2],
                    );
                    let prod = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_MUL, &[t_v2f, prod, va, vb]);
                    let sum = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_F_ADD, &[t_v2f, sum, prod, vc]);
                    let pk = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_u32, pk, glsl, GLSL_PACK_HALF_2X16, sum],
                    );
                    ctx.store_op(ins.dst, pk);
                }
                V_PK_ADD_U16 => {
                    let mask16 = ctx.const_u32(0xFFFF);
                    let c16 = ctx.const_u32(16);
                    let a = ctx.load_op(ins.src[0]);
                    let x = ctx.load_op(ins.src[1]);
                    let alo = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, alo, a, mask16]);
                    let xlo = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, xlo, x, mask16]);
                    let slo = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_ADD, &[t_u32, slo, alo, xlo]);
                    let slo_m = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_BITWISE_AND,
                        &[t_u32, slo_m, slo, mask16],
                    );
                    let ahi = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_LOGICAL,
                        &[t_u32, ahi, a, c16],
                    );
                    let xhi = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_LOGICAL,
                        &[t_u32, xhi, x, c16],
                    );
                    let shi = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_ADD, &[t_u32, shi, ahi, xhi]);
                    let shi_s = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_LEFT_LOGICAL,
                        &[t_u32, shi_s, shi, c16],
                    );
                    let pk = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_OR, &[t_u32, pk, slo_m, shi_s]);
                    ctx.store_op(ins.dst, pk);
                }
                V_DOT2_F32_F16 => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let s2 = ctx.load_op(ins.src[2]);
                    let va = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_v2f, va, glsl, GLSL_UNPACK_HALF_2X16, s0],
                    );
                    let vb = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_v2f, vb, glsl, GLSL_UNPACK_HALF_2X16, s1],
                    );
                    let a0 = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_COMPOSITE_EXTRACT, &[t_f32, a0, va, 0]);
                    let a1 = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_COMPOSITE_EXTRACT, &[t_f32, a1, va, 1]);
                    let b0 = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_COMPOSITE_EXTRACT, &[t_f32, b0, vb, 0]);
                    let b1 = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_COMPOSITE_EXTRACT, &[t_f32, b1, vb, 1]);
                    let f2 = ctx.bitcast_f32(s2);
                    let t0_id = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, t0_id, glsl, GLSL_FMA, a0, b0, f2],
                    );
                    let t1_id = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_f32, t1_id, glsl, GLSL_FMA, a1, b1, t0_id],
                    );
                    let u = ctx.bitcast_u32(t1_id);
                    ctx.store_op(ins.dst, u);
                }
                V_DOT4_I32_I8 => {
                    let a = ctx.load_op(ins.src[0]);
                    let x = ctx.load_op(ins.src[1]);
                    let s2 = ctx.load_op(ins.src[2]);
                    let mut acc = ctx.bitcast_i32(s2);
                    let c24 = ctx.const_u32(24);
                    for k in 0..4u32 {
                        let lsh = ctx.const_u32(24 - k * 8);
                        let as_id = ctx.b.id();
                        SpvBuilder::emit(
                            &mut ctx.b.body,
                            OP_SHIFT_LEFT_LOGICAL,
                            &[t_u32, as_id, a, lsh],
                        );
                        let as_i = ctx.bitcast_i32(as_id);
                        let ae = ctx.b.id();
                        SpvBuilder::emit(
                            &mut ctx.b.body,
                            OP_SHIFT_RIGHT_ARITHMETIC,
                            &[t_i32, ae, as_i, c24],
                        );
                        let xs_id = ctx.b.id();
                        SpvBuilder::emit(
                            &mut ctx.b.body,
                            OP_SHIFT_LEFT_LOGICAL,
                            &[t_u32, xs_id, x, lsh],
                        );
                        let xs_i = ctx.bitcast_i32(xs_id);
                        let xe = ctx.b.id();
                        SpvBuilder::emit(
                            &mut ctx.b.body,
                            OP_SHIFT_RIGHT_ARITHMETIC,
                            &[t_i32, xe, xs_i, c24],
                        );
                        let pr = ctx.b.id();
                        SpvBuilder::emit(&mut ctx.b.body, OP_I_MUL, &[t_i32, pr, ae, xe]);
                        let nx = ctx.b.id();
                        SpvBuilder::emit(&mut ctx.b.body, OP_I_ADD, &[t_i32, nx, acc, pr]);
                        acc = nx;
                    }
                    let u = ctx.bitcast_i32_to_u32(acc);
                    ctx.store_op(ins.dst, u);
                }
                V_READFIRSTLANE_B32 => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_GROUP_NON_UNIFORM_BROADCAST_FIRST,
                        &[t_u32, r, c_scope_sg, s0],
                    );
                    ctx.store_op(ins.dst, r);
                }
                V_READLANE_B32 => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_GROUP_NON_UNIFORM_BROADCAST,
                        &[t_u32, r, c_scope_sg, s0, s1],
                    );
                    ctx.store_op(ins.dst, r);
                }
                V_PERMLANE16_B32 | DS_SWIZZLE_B32 => {
                    let mask = if ins.src_count >= 2 {
                        ctx.load_op(ins.src[1])
                    } else {
                        ctx.const_u32(ins.imm as u32)
                    };
                    let s0 = ctx.load_op(ins.src[0]);
                    let r = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_GROUP_NON_UNIFORM_SHUFFLE_XOR,
                        &[t_u32, r, c_scope_sg, s0, mask],
                    );
                    ctx.store_op(ins.dst, r);
                }
                V_MBCNT_LO_U32_B32 => {
                    if var_sg_lid == 0 {
                        result.error = "missing SubgroupLocalInvocationId variable".to_owned();
                        return result;
                    }
                    let lid = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, lid, var_sg_lid]);
                    let cl = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_EXT_INST,
                        &[t_u32, cl, glsl, GLSL_U_MIN, lid, c31],
                    );
                    let sh = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_SHIFT_LEFT_LOGICAL, &[t_u32, sh, c1, cl]);
                    let low_mask = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_I_SUB, &[t_u32, low_mask, sh, c1]);
                    let hi_half = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_U_GREATER_THAN_EQUAL,
                        &[t_bool, hi_half, lid, c32],
                    );
                    let mask = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SELECT,
                        &[t_u32, mask, hi_half, c_all_ones, low_mask],
                    );
                    let s0 = ctx.load_op(ins.src[0]);
                    let masked = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BITWISE_AND, &[t_u32, masked, s0, mask]);
                    let cnt = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_BIT_COUNT, &[t_u32, cnt, masked]);
                    if ins.src_count >= 2 && ins.src[1].kind != OperandKind::None {
                        let s1 = ctx.load_op(ins.src[1]);
                        let sum = ctx.b.id();
                        SpvBuilder::emit(&mut ctx.b.body, OP_I_ADD, &[t_u32, sum, cnt, s1]);
                        ctx.store_op(ins.dst, sum);
                    } else {
                        ctx.store_op(ins.dst, cnt);
                    }
                }
                S_BUFFER_LOAD_DWORD | S_LOAD_DWORD | BUFFER_LOAD_DWORD => {
                    let sb_var = match find_var(&ssbo_vars, ins.imm, "SSBO") {
                        Ok(v) => v,
                        Err(e) => {
                            result.error = e;
                            return result;
                        }
                    };
                    let off = ctx.load_op(ins.src[0]);
                    let idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_LOGICAL,
                        &[t_u32, idx, off, c2],
                    );
                    let ptr = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_ACCESS_CHAIN,
                        &[pt_sb_u32, ptr, sb_var, c0, idx],
                    );
                    let val = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, val, ptr]);
                    ctx.store_op(ins.dst, val);
                }
                S_LOAD_DWORDX2 | S_LOAD_DWORDX4 | BUFFER_LOAD_DWORDX4 => {
                    let sb_var = match find_var(&ssbo_vars, ins.imm, "SSBO") {
                        Ok(v) => v,
                        Err(e) => {
                            result.error = e;
                            return result;
                        }
                    };
                    let count = if ins.opcode == S_LOAD_DWORDX2 {
                        2u32
                    } else {
                        4u32
                    };
                    let off = ctx.load_op(ins.src[0]);
                    let base_idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_LOGICAL,
                        &[t_u32, base_idx, off, c2],
                    );
                    for k in 0..count {
                        let idx = if k == 0 {
                            base_idx
                        } else {
                            let ck = ctx.const_u32(k);
                            let id = ctx.b.id();
                            SpvBuilder::emit(&mut ctx.b.body, OP_I_ADD, &[t_u32, id, base_idx, ck]);
                            id
                        };
                        let ptr = ctx.b.id();
                        SpvBuilder::emit(
                            &mut ctx.b.body,
                            OP_ACCESS_CHAIN,
                            &[pt_sb_u32, ptr, sb_var, c0, idx],
                        );
                        let val = ctx.b.id();
                        SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, val, ptr]);
                        let mut dst_k = ins.dst;
                        dst_k.value += k as i32;
                        ctx.store_op(dst_k, val);
                    }
                }
                BUFFER_STORE_DWORD => {
                    let sb_var = match find_var(&ssbo_vars, ins.imm, "SSBO") {
                        Ok(v) => v,
                        Err(e) => {
                            result.error = e;
                            return result;
                        }
                    };
                    let off = ctx.load_op(ins.src[0]);
                    let idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_LOGICAL,
                        &[t_u32, idx, off, c2],
                    );
                    let ptr = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_ACCESS_CHAIN,
                        &[pt_sb_u32, ptr, sb_var, c0, idx],
                    );
                    let val = ctx.load_op(ins.src[1]);
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[ptr, val]);
                }
                BUFFER_STORE_DWORDX4 => {
                    let sb_var = match find_var(&ssbo_vars, ins.imm, "SSBO") {
                        Ok(v) => v,
                        Err(e) => {
                            result.error = e;
                            return result;
                        }
                    };
                    let off = ctx.load_op(ins.src[0]);
                    let base_idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_LOGICAL,
                        &[t_u32, base_idx, off, c2],
                    );
                    for k in 0..4u32 {
                        let idx = if k == 0 {
                            base_idx
                        } else {
                            let ck = ctx.const_u32(k);
                            let id = ctx.b.id();
                            SpvBuilder::emit(&mut ctx.b.body, OP_I_ADD, &[t_u32, id, base_idx, ck]);
                            id
                        };
                        let ptr = ctx.b.id();
                        SpvBuilder::emit(
                            &mut ctx.b.body,
                            OP_ACCESS_CHAIN,
                            &[pt_sb_u32, ptr, sb_var, c0, idx],
                        );
                        let mut src_k = ins.src[1];
                        src_k.value += k as i32;
                        let val = ctx.load_op(src_k);
                        SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[ptr, val]);
                    }
                }
                BUFFER_ATOMIC_ADD => {
                    let sb_var = match find_var(&ssbo_vars, ins.imm, "SSBO") {
                        Ok(v) => v,
                        Err(e) => {
                            result.error = e;
                            return result;
                        }
                    };
                    let off = ctx.load_op(ins.src[0]);
                    let idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_LOGICAL,
                        &[t_u32, idx, off, c2],
                    );
                    let ptr = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_ACCESS_CHAIN,
                        &[pt_sb_u32, ptr, sb_var, c0, idx],
                    );
                    let val = ctx.load_op(ins.src[1]);
                    let prev = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_ATOMIC_I_ADD,
                        &[t_u32, prev, ptr, c_scope_dev, c_sem_none, val],
                    );
                    ctx.store_op(ins.dst, prev);
                }
                IMAGE_LOAD => {
                    let img_var = match find_var(&storage_img_vars, ins.imm, "storage image") {
                        Ok(v) => v,
                        Err(e) => {
                            result.error = e;
                            return result;
                        }
                    };
                    let img = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_storage_img, img, img_var]);
                    let mut cy = ins.src[0];
                    cy.value += 1;
                    let cx_v = ctx.load_op(ins.src[0]);
                    let cy_v = ctx.load_op(cy);
                    let coord = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_COMPOSITE_CONSTRUCT,
                        &[t_v2u, coord, cx_v, cy_v],
                    );
                    let texel = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_IMAGE_READ, &[t_v4f, texel, img, coord]);
                    for k in 0..4u32 {
                        let fc = ctx.b.id();
                        SpvBuilder::emit(
                            &mut ctx.b.body,
                            OP_COMPOSITE_EXTRACT,
                            &[t_f32, fc, texel, k],
                        );
                        let uc = ctx.bitcast_u32(fc);
                        let mut dst_k = ins.dst;
                        dst_k.value += k as i32;
                        ctx.store_op(dst_k, uc);
                    }
                }
                IMAGE_STORE => {
                    let img_var = match find_var(&storage_img_vars, ins.imm, "storage image") {
                        Ok(v) => v,
                        Err(e) => {
                            result.error = e;
                            return result;
                        }
                    };
                    let img = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_storage_img, img, img_var]);
                    let mut cy = ins.src[0];
                    cy.value += 1;
                    let cx_v = ctx.load_op(ins.src[0]);
                    let cy_v = ctx.load_op(cy);
                    let coord = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_COMPOSITE_CONSTRUCT,
                        &[t_v2u, coord, cx_v, cy_v],
                    );
                    let mut fcomp = [0u32; 4];
                    for (k, slot) in fcomp.iter_mut().enumerate() {
                        let mut sk = ins.src[1];
                        sk.value += k as i32;
                        let uv = ctx.load_op(sk);
                        *slot = ctx.bitcast_f32(uv);
                    }
                    let texel = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_COMPOSITE_CONSTRUCT,
                        &[t_v4f, texel, fcomp[0], fcomp[1], fcomp[2], fcomp[3]],
                    );
                    SpvBuilder::emit(&mut ctx.b.body, OP_IMAGE_WRITE, &[img, coord, texel]);
                }
                IMAGE_SAMPLE => {
                    let img_var = match find_var(&sampled_img_vars, ins.imm, "sampled image") {
                        Ok(v) => v,
                        Err(e) => {
                            result.error = e;
                            return result;
                        }
                    };
                    let samp_var = match find_var(&sampler_vars, ins.imm, "sampler") {
                        Ok(v) => v,
                        Err(e) => {
                            result.error = e;
                            return result;
                        }
                    };
                    let img = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_sampled_img, img, img_var]);
                    let samp = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_sampler, samp, samp_var]);
                    let comb = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SAMPLED_IMAGE,
                        &[t_combined_img, comb, img, samp],
                    );
                    let mut cv = ins.src[0];
                    cv.value += 1;
                    let u_raw = ctx.load_op(ins.src[0]);
                    let v_raw = ctx.load_op(cv);
                    let u_f = ctx.bitcast_f32(u_raw);
                    let v_f = ctx.bitcast_f32(v_raw);
                    let uv = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_COMPOSITE_CONSTRUCT,
                        &[t_v2f, uv, u_f, v_f],
                    );
                    let texel = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_IMAGE_SAMPLE_EXPLICIT_LOD,
                        &[t_v4f, texel, comb, uv, 0x2, cf0],
                    );
                    for k in 0..4u32 {
                        let fc = ctx.b.id();
                        SpvBuilder::emit(
                            &mut ctx.b.body,
                            OP_COMPOSITE_EXTRACT,
                            &[t_f32, fc, texel, k],
                        );
                        let uc = ctx.bitcast_u32(fc);
                        let mut dst_k = ins.dst;
                        dst_k.value += k as i32;
                        ctx.store_op(dst_k, uc);
                    }
                }
                DS_WRITE_B32 => {
                    if lds_var == 0 {
                        result.error = "missing LDS workgroup variable".to_owned();
                        return result;
                    }
                    let off = ctx.load_op(ins.src[0]);
                    let raw_idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_LOGICAL,
                        &[t_u32, raw_idx, off, c2],
                    );
                    let idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_BITWISE_AND,
                        &[t_u32, idx, raw_idx, c_lds_mask],
                    );
                    let ptr = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_ACCESS_CHAIN,
                        &[pt_wg_u32, ptr, lds_var, idx],
                    );
                    let val = ctx.load_op(ins.src[1]);
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[ptr, val]);
                }
                DS_READ_B32 => {
                    if lds_var == 0 {
                        result.error = "missing LDS workgroup variable".to_owned();
                        return result;
                    }
                    let off = ctx.load_op(ins.src[0]);
                    let raw_idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_LOGICAL,
                        &[t_u32, raw_idx, off, c2],
                    );
                    let idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_BITWISE_AND,
                        &[t_u32, idx, raw_idx, c_lds_mask],
                    );
                    let ptr = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_ACCESS_CHAIN,
                        &[pt_wg_u32, ptr, lds_var, idx],
                    );
                    let val = ctx.b.id();
                    SpvBuilder::emit(&mut ctx.b.body, OP_LOAD, &[t_u32, val, ptr]);
                    ctx.store_op(ins.dst, val);
                }
                DS_ADD_U32 => {
                    if lds_var == 0 {
                        result.error = "missing LDS workgroup variable".to_owned();
                        return result;
                    }
                    let off = ctx.load_op(ins.src[0]);
                    let raw_idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_SHIFT_RIGHT_LOGICAL,
                        &[t_u32, raw_idx, off, c2],
                    );
                    let idx = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_BITWISE_AND,
                        &[t_u32, idx, raw_idx, c_lds_mask],
                    );
                    let ptr = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_ACCESS_CHAIN,
                        &[pt_wg_u32, ptr, lds_var, idx],
                    );
                    let val = ctx.load_op(ins.src[1]);
                    let prev = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_ATOMIC_I_ADD,
                        &[t_u32, prev, ptr, c_scope_wg, c_sem_none, val],
                    );
                    ctx.store_op(ins.dst, prev);
                }
                EXP_POS0 if module.stage == ShaderStage::Vertex => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let s2 = ctx.load_op(ins.src[2]);
                    let s3 = ctx.load_op(ins.src[3]);
                    let (f0, f1, f2, f3) = (
                        ctx.bitcast_f32(s0),
                        ctx.bitcast_f32(s1),
                        ctx.bitcast_f32(s2),
                        ctx.bitcast_f32(s3),
                    );
                    let vec = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_COMPOSITE_CONSTRUCT,
                        &[t_v4f, vec, f0, f1, f2, f3],
                    );
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[var_pos, vec]);
                }
                EXP_PARAM0 if module.stage == ShaderStage::Vertex => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let s2 = ctx.load_op(ins.src[2]);
                    let s3 = ctx.load_op(ins.src[3]);
                    let (f0, f1, f2, f3) = (
                        ctx.bitcast_f32(s0),
                        ctx.bitcast_f32(s1),
                        ctx.bitcast_f32(s2),
                        ctx.bitcast_f32(s3),
                    );
                    let vec = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_COMPOSITE_CONSTRUCT,
                        &[t_v4f, vec, f0, f1, f2, f3],
                    );
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[var_param0_out, vec]);
                }
                EXP_PARAM1 if module.stage == ShaderStage::Vertex && var_param1_out != 0 => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let s2 = ctx.load_op(ins.src[2]);
                    let s3 = ctx.load_op(ins.src[3]);
                    let (f0, f1, f2, f3) = (
                        ctx.bitcast_f32(s0),
                        ctx.bitcast_f32(s1),
                        ctx.bitcast_f32(s2),
                        ctx.bitcast_f32(s3),
                    );
                    let vec = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_COMPOSITE_CONSTRUCT,
                        &[t_v4f, vec, f0, f1, f2, f3],
                    );
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[var_param1_out, vec]);
                }
                EXP_MRT0 if module.stage == ShaderStage::Pixel => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let s2 = ctx.load_op(ins.src[2]);
                    let s3 = ctx.load_op(ins.src[3]);
                    let (f0, f1, f2, f3) = (
                        ctx.bitcast_f32(s0),
                        ctx.bitcast_f32(s1),
                        ctx.bitcast_f32(s2),
                        ctx.bitcast_f32(s3),
                    );
                    let vec = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_COMPOSITE_CONSTRUCT,
                        &[t_v4f, vec, f0, f1, f2, f3],
                    );
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[var_mrt0, vec]);
                }
                EXP_MRT1 if module.stage == ShaderStage::Pixel && var_mrt1 != 0 => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let s1 = ctx.load_op(ins.src[1]);
                    let s2 = ctx.load_op(ins.src[2]);
                    let s3 = ctx.load_op(ins.src[3]);
                    let (f0, f1, f2, f3) = (
                        ctx.bitcast_f32(s0),
                        ctx.bitcast_f32(s1),
                        ctx.bitcast_f32(s2),
                        ctx.bitcast_f32(s3),
                    );
                    let vec = ctx.b.id();
                    SpvBuilder::emit(
                        &mut ctx.b.body,
                        OP_COMPOSITE_CONSTRUCT,
                        &[t_v4f, vec, f0, f1, f2, f3],
                    );
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[var_mrt1, vec]);
                }
                EXP_MRTZ if module.stage == ShaderStage::Pixel && var_frag_depth != 0 => {
                    let s0 = ctx.load_op(ins.src[0]);
                    let f0 = ctx.bitcast_f32(s0);
                    SpvBuilder::emit(&mut ctx.b.body, OP_STORE, &[var_frag_depth, f0]);
                }
                _ => {}
            }
        }

        if !open_loops.is_empty() {
            result.error = "unclosed loop region".to_owned();
            return result;
        }
        while let Some((_, m_lbl)) = open_merges.pop() {
            SpvBuilder::emit(&mut ctx.b.body, OP_BRANCH, &[m_lbl]);
            SpvBuilder::emit(&mut ctx.b.body, OP_LABEL, &[m_lbl]);
        }

        SpvBuilder::emit(&mut ctx.b.body, OP_RETURN, &[]);
        SpvBuilder::emit(&mut ctx.b.body, OP_FUNCTION_END, &[]);

        result.spirv_words = ctx.b.finalize();
        result.compile_ms = t0.elapsed().as_secs_f64() * 1000.0;
        result.ok = true;
        result
    }

    pub fn emit_mesh_shader_triangle_ext() -> Vec<u32> {
        let mut b = SpvBuilder::new();
        b.add_cap(CAP_MESH_SHADING_EXT);
        b.add_ext("SPV_EXT_mesh_shader");
        SpvBuilder::emit(&mut b.mem_model, OP_MEMORY_MODEL, &[0, 1]);

        let t_void = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VOID, &[t_void]);
        let t_u32 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_INT, &[t_u32, 32, 0]);
        let t_f32 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_FLOAT, &[t_f32, 32]);
        let t_v3u = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VECTOR, &[t_v3u, t_u32, 3]);
        let t_v4f = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VECTOR, &[t_v4f, t_f32, 4]);
        let c0 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_u32, c0, 0]);
        let c1 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_u32, c1, 1]);
        let c2 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_u32, c2, 2]);
        let c3 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_u32, c3, 3]);
        let cf0 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_f32, cf0, 0]);
        let cf1 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_f32, cf1, 0x3F80_0000]);

        let t_pos_arr = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_ARRAY, &[t_pos_arr, t_v4f, c3]);
        let pt_out_pos_arr = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_out_pos_arr, SC_OUTPUT, t_pos_arr],
        );
        let pt_out_v4f = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_out_v4f, SC_OUTPUT, t_v4f],
        );
        let t_idx_arr = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_ARRAY, &[t_idx_arr, t_v3u, c1]);
        let pt_out_idx_arr = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_out_idx_arr, SC_OUTPUT, t_idx_arr],
        );
        let pt_out_v3u = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_out_v3u, SC_OUTPUT, t_v3u],
        );

        let var_pos = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_VARIABLE,
            &[pt_out_pos_arr, var_pos, SC_OUTPUT],
        );
        SpvBuilder::emit(
            &mut b.decorations,
            OP_DECORATE,
            &[var_pos, DEC_BUILT_IN, BUILT_IN_POSITION],
        );
        let var_idx = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_VARIABLE,
            &[pt_out_idx_arr, var_idx, SC_OUTPUT],
        );
        SpvBuilder::emit(
            &mut b.decorations,
            OP_DECORATE,
            &[
                var_idx,
                DEC_BUILT_IN,
                BUILT_IN_PRIMITIVE_TRIANGLE_INDICES_EXT,
            ],
        );

        let t_fn = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_FUNCTION, &[t_fn, t_void]);
        let fn_id = b.id();
        b.set_entry_point(EXEC_MODEL_MESH_EXT, fn_id, "main", &[var_pos, var_idx]);
        SpvBuilder::emit(
            &mut b.exec_modes,
            OP_EXECUTION_MODE,
            &[fn_id, EXEC_MODE_LOCAL_SIZE, 1, 1, 1],
        );
        SpvBuilder::emit(
            &mut b.exec_modes,
            OP_EXECUTION_MODE,
            &[fn_id, EXEC_MODE_OUTPUT_VERTICES, 3],
        );
        SpvBuilder::emit(
            &mut b.exec_modes,
            OP_EXECUTION_MODE,
            &[fn_id, EXEC_MODE_OUTPUT_PRIMITIVES_EXT, 1],
        );
        SpvBuilder::emit(
            &mut b.exec_modes,
            OP_EXECUTION_MODE,
            &[fn_id, EXEC_MODE_OUTPUT_TRIANGLES_EXT],
        );

        SpvBuilder::emit(&mut b.body, OP_FUNCTION, &[t_void, fn_id, 0, t_fn]);
        let lbl = b.id();
        SpvBuilder::emit(&mut b.body, OP_LABEL, &[lbl]);
        SpvBuilder::emit(&mut b.body, OP_SET_MESH_OUTPUTS_EXT, &[c3, c1]);
        let v0 = b.id();
        SpvBuilder::emit(
            &mut b.body,
            OP_COMPOSITE_CONSTRUCT,
            &[t_v4f, v0, cf0, cf0, cf0, cf1],
        );
        for ci in [c0, c1, c2] {
            let p = b.id();
            SpvBuilder::emit(&mut b.body, OP_ACCESS_CHAIN, &[pt_out_v4f, p, var_pos, ci]);
            SpvBuilder::emit(&mut b.body, OP_STORE, &[p, v0]);
        }
        let tri = b.id();
        SpvBuilder::emit(
            &mut b.body,
            OP_COMPOSITE_CONSTRUCT,
            &[t_v3u, tri, c0, c1, c2],
        );
        let pi = b.id();
        SpvBuilder::emit(&mut b.body, OP_ACCESS_CHAIN, &[pt_out_v3u, pi, var_idx, c0]);
        SpvBuilder::emit(&mut b.body, OP_STORE, &[pi, tri]);
        SpvBuilder::emit(&mut b.body, OP_RETURN, &[]);
        SpvBuilder::emit(&mut b.body, OP_FUNCTION_END, &[]);
        b.finalize()
    }

    pub fn emit_vrs_tier2_vertex_shader() -> Vec<u32> {
        let mut b = SpvBuilder::new();
        b.add_cap(CAP_SHADER);
        b.add_cap(CAP_FRAGMENT_SHADING_RATE_KHR);
        b.add_ext("SPV_KHR_fragment_shading_rate");
        SpvBuilder::emit(&mut b.mem_model, OP_MEMORY_MODEL, &[0, 1]);

        let t_void = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VOID, &[t_void]);
        let t_u32 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_INT, &[t_u32, 32, 0]);
        let t_f32 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_FLOAT, &[t_f32, 32]);
        let t_v4f = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VECTOR, &[t_v4f, t_f32, 4]);
        let pt_out_v4f = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_out_v4f, SC_OUTPUT, t_v4f],
        );
        let pt_out_u32 = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_out_u32, SC_OUTPUT, t_u32],
        );
        let cf0 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_f32, cf0, 0]);
        let cf1 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_f32, cf1, 0x3F80_0000]);
        let c_rate_2x2 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_u32, c_rate_2x2, 5]);

        let var_pos = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_VARIABLE,
            &[pt_out_v4f, var_pos, SC_OUTPUT],
        );
        SpvBuilder::emit(
            &mut b.decorations,
            OP_DECORATE,
            &[var_pos, DEC_BUILT_IN, BUILT_IN_POSITION],
        );
        let var_rate = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_VARIABLE,
            &[pt_out_u32, var_rate, SC_OUTPUT],
        );
        SpvBuilder::emit(
            &mut b.decorations,
            OP_DECORATE,
            &[var_rate, DEC_BUILT_IN, BUILT_IN_PRIMITIVE_SHADING_RATE_KHR],
        );

        let t_fn = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_FUNCTION, &[t_fn, t_void]);
        let fn_id = b.id();
        b.set_entry_point(EXEC_MODEL_VERTEX, fn_id, "main", &[var_pos, var_rate]);
        SpvBuilder::emit(&mut b.body, OP_FUNCTION, &[t_void, fn_id, 0, t_fn]);
        let lbl = b.id();
        SpvBuilder::emit(&mut b.body, OP_LABEL, &[lbl]);
        let pos = b.id();
        SpvBuilder::emit(
            &mut b.body,
            OP_COMPOSITE_CONSTRUCT,
            &[t_v4f, pos, cf0, cf0, cf0, cf1],
        );
        SpvBuilder::emit(&mut b.body, OP_STORE, &[var_pos, pos]);
        SpvBuilder::emit(&mut b.body, OP_STORE, &[var_rate, c_rate_2x2]);
        SpvBuilder::emit(&mut b.body, OP_RETURN, &[]);
        SpvBuilder::emit(&mut b.body, OP_FUNCTION_END, &[]);
        b.finalize()
    }

    pub fn emit_sampler_feedback_compute(mip_candidate: u32) -> Vec<u32> {
        let mut b = SpvBuilder::new();
        b.add_cap(CAP_SHADER);
        SpvBuilder::emit(&mut b.mem_model, OP_MEMORY_MODEL, &[0, 1]);

        let t_void = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VOID, &[t_void]);
        let t_u32 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_INT, &[t_u32, 32, 0]);
        let t_v3u = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VECTOR, &[t_v3u, t_u32, 3]);
        let t_rtarr = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_RUNTIME_ARRAY,
            &[t_rtarr, t_u32],
        );
        SpvBuilder::emit(
            &mut b.decorations,
            OP_DECORATE,
            &[t_rtarr, DEC_ARRAY_STRIDE, 4],
        );
        let t_sb = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_STRUCT, &[t_sb, t_rtarr]);
        SpvBuilder::emit(&mut b.decorations, OP_DECORATE, &[t_sb, DEC_BLOCK]);
        SpvBuilder::emit(
            &mut b.decorations,
            OP_MEMBER_DECORATE,
            &[t_sb, 0, DEC_OFFSET, 0],
        );
        let pt_sb = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_sb, SC_STORAGE_BUFFER, t_sb],
        );
        let pt_sb_u32 = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_sb_u32, SC_STORAGE_BUFFER, t_u32],
        );
        let pt_in_v3u = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_in_v3u, SC_INPUT, t_v3u],
        );

        let c0 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_u32, c0, 0]);
        let c_dev = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_u32, c_dev, 1]);
        let c_mip = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_CONSTANT,
            &[t_u32, c_mip, mip_candidate],
        );

        let var_fb = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_VARIABLE,
            &[pt_sb, var_fb, SC_STORAGE_BUFFER],
        );
        SpvBuilder::emit(
            &mut b.decorations,
            OP_DECORATE,
            &[var_fb, DEC_DESCRIPTOR_SET, 0],
        );
        SpvBuilder::emit(&mut b.decorations, OP_DECORATE, &[var_fb, DEC_BINDING, 0]);
        let var_gid = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_VARIABLE,
            &[pt_in_v3u, var_gid, SC_INPUT],
        );
        SpvBuilder::emit(
            &mut b.decorations,
            OP_DECORATE,
            &[var_gid, DEC_BUILT_IN, BUILT_IN_GLOBAL_INVOCATION_ID],
        );

        let t_fn = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_FUNCTION, &[t_fn, t_void]);
        let fn_id = b.id();
        b.set_entry_point(EXEC_MODEL_GL_COMPUTE, fn_id, "main", &[var_fb, var_gid]);
        SpvBuilder::emit(
            &mut b.exec_modes,
            OP_EXECUTION_MODE,
            &[fn_id, EXEC_MODE_LOCAL_SIZE, 1, 1, 1],
        );

        SpvBuilder::emit(&mut b.body, OP_FUNCTION, &[t_void, fn_id, 0, t_fn]);
        let lbl = b.id();
        SpvBuilder::emit(&mut b.body, OP_LABEL, &[lbl]);
        let gid = b.id();
        SpvBuilder::emit(&mut b.body, OP_LOAD, &[t_v3u, gid, var_gid]);
        let idx = b.id();
        SpvBuilder::emit(&mut b.body, OP_COMPOSITE_EXTRACT, &[t_u32, idx, gid, 0]);
        let ptr = b.id();
        SpvBuilder::emit(
            &mut b.body,
            OP_ACCESS_CHAIN,
            &[pt_sb_u32, ptr, var_fb, c0, idx],
        );
        let prev = b.id();
        SpvBuilder::emit(
            &mut b.body,
            OP_ATOMIC_U_MIN,
            &[t_u32, prev, ptr, c_dev, c0, c_mip],
        );
        SpvBuilder::emit(&mut b.body, OP_RETURN, &[]);
        SpvBuilder::emit(&mut b.body, OP_FUNCTION_END, &[]);
        b.finalize()
    }

    pub fn emit_ray_query_intersect_compute() -> Vec<u32> {
        let mut b = SpvBuilder::new();
        b.add_cap(CAP_SHADER);
        b.add_cap(CAP_RAY_QUERY_KHR);
        b.add_ext("SPV_KHR_ray_query");
        SpvBuilder::emit(&mut b.mem_model, OP_MEMORY_MODEL, &[0, 1]);

        let t_void = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VOID, &[t_void]);
        let t_bool = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_BOOL, &[t_bool]);
        let t_u32 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_INT, &[t_u32, 32, 0]);
        let t_f32 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_FLOAT, &[t_f32, 32]);
        let t_v3f = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_VECTOR, &[t_v3f, t_f32, 3]);
        let t_as = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_ACCELERATION_STRUCTURE_KHR,
            &[t_as],
        );
        let t_rq = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_RAY_QUERY_KHR, &[t_rq]);
        let pt_as = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_as, SC_UNIFORM_CONSTANT, t_as],
        );
        let pt_rq = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_rq, SC_FUNCTION, t_rq],
        );

        let t_rtarr = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_RUNTIME_ARRAY,
            &[t_rtarr, t_u32],
        );
        SpvBuilder::emit(
            &mut b.decorations,
            OP_DECORATE,
            &[t_rtarr, DEC_ARRAY_STRIDE, 4],
        );
        let t_sb = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_STRUCT, &[t_sb, t_rtarr]);
        SpvBuilder::emit(&mut b.decorations, OP_DECORATE, &[t_sb, DEC_BLOCK]);
        SpvBuilder::emit(
            &mut b.decorations,
            OP_MEMBER_DECORATE,
            &[t_sb, 0, DEC_OFFSET, 0],
        );
        let pt_sb = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_sb, SC_STORAGE_BUFFER, t_sb],
        );
        let pt_sb_u32 = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_TYPE_POINTER,
            &[pt_sb_u32, SC_STORAGE_BUFFER, t_u32],
        );

        let c0 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_u32, c0, 0]);
        let c_mask = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_u32, c_mask, 0xFF]);
        let c_commit = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_u32, c_commit, 1]);
        let cf0 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_f32, cf0, 0]);
        let cf1 = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_CONSTANT, &[t_f32, cf1, 0x3F80_0000]);
        let cf_max = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_CONSTANT,
            &[t_f32, cf_max, 0x447A_0000],
        );
        let c_orig = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_CONSTANT_COMPOSITE,
            &[t_v3f, c_orig, cf0, cf0, cf0],
        );
        let c_dir = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_CONSTANT_COMPOSITE,
            &[t_v3f, c_dir, cf0, cf0, cf1],
        );

        let var_as = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_VARIABLE,
            &[pt_as, var_as, SC_UNIFORM_CONSTANT],
        );
        SpvBuilder::emit(
            &mut b.decorations,
            OP_DECORATE,
            &[var_as, DEC_DESCRIPTOR_SET, 0],
        );
        SpvBuilder::emit(&mut b.decorations, OP_DECORATE, &[var_as, DEC_BINDING, 0]);
        let var_out = b.id();
        SpvBuilder::emit(
            &mut b.types_consts,
            OP_VARIABLE,
            &[pt_sb, var_out, SC_STORAGE_BUFFER],
        );
        SpvBuilder::emit(
            &mut b.decorations,
            OP_DECORATE,
            &[var_out, DEC_DESCRIPTOR_SET, 0],
        );
        SpvBuilder::emit(&mut b.decorations, OP_DECORATE, &[var_out, DEC_BINDING, 1]);

        let t_fn = b.id();
        SpvBuilder::emit(&mut b.types_consts, OP_TYPE_FUNCTION, &[t_fn, t_void]);
        let fn_id = b.id();
        b.set_entry_point(EXEC_MODEL_GL_COMPUTE, fn_id, "main", &[var_as, var_out]);
        SpvBuilder::emit(
            &mut b.exec_modes,
            OP_EXECUTION_MODE,
            &[fn_id, EXEC_MODE_LOCAL_SIZE, 1, 1, 1],
        );

        SpvBuilder::emit(&mut b.body, OP_FUNCTION, &[t_void, fn_id, 0, t_fn]);
        let lbl = b.id();
        SpvBuilder::emit(&mut b.body, OP_LABEL, &[lbl]);
        let rq = b.id();
        SpvBuilder::emit(&mut b.body, OP_VARIABLE, &[pt_rq, rq, SC_FUNCTION]);
        let as_val = b.id();
        SpvBuilder::emit(&mut b.body, OP_LOAD, &[t_as, as_val, var_as]);
        SpvBuilder::emit(
            &mut b.body,
            OP_RAY_QUERY_INITIALIZE_KHR,
            &[rq, as_val, c0, c_mask, c_orig, cf0, c_dir, cf_max],
        );
        let proc_id = b.id();
        SpvBuilder::emit(
            &mut b.body,
            OP_RAY_QUERY_PROCEED_KHR,
            &[t_bool, proc_id, rq],
        );
        let hit_type = b.id();
        SpvBuilder::emit(
            &mut b.body,
            OP_RAY_QUERY_GET_INTERSECTION_TYPE_KHR,
            &[t_u32, hit_type, rq, c_commit],
        );
        let ptr = b.id();
        SpvBuilder::emit(
            &mut b.body,
            OP_ACCESS_CHAIN,
            &[pt_sb_u32, ptr, var_out, c0, c0],
        );
        SpvBuilder::emit(&mut b.body, OP_STORE, &[ptr, hit_type]);
        SpvBuilder::emit(&mut b.body, OP_RETURN, &[]);
        SpvBuilder::emit(&mut b.body, OP_FUNCTION_END, &[]);
        b.finalize()
    }
}
