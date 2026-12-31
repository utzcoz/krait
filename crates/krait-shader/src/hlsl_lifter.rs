// SPDX-License-Identifier: GPL-3.0-only
use std::collections::BTreeSet;
use std::ffi::CString;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crate::container::{ParsedShaderContainer, ShaderStage};
use crate::gfx10_isa::{Gfx10Format, Gfx10Instruction, Gfx10Opcode, Gfx10Operand, OperandKind};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct ScopedTempDir {
    path: PathBuf,
}

impl ScopedTempDir {
    fn new() -> Result<Self, String> {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("krait_sh_{}_{}", std::process::id(), id));
        fs::create_dir_all(&path)
            .map_err(|e| format!("failed to create temporary directory: {e}"))?;
        Ok(Self { path })
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn read_operand_u32(op: Gfx10Operand) -> String {
    match op.kind {
        OperandKind::Sgpr => format!("s[{}]", op.value),
        OperandKind::Vgpr => format!("v[{}]", op.value),
        OperandKind::InlineInt | OperandKind::Literal | OperandKind::InlineFloat => {
            format!("{}u", op.value as u32)
        }
        OperandKind::Exec => "exec_mask".to_owned(),
        OperandKind::Vcc => "vcc".to_owned(),
        OperandKind::Scc => "scc".to_owned(),
        _ => "0u".to_owned(),
    }
}

fn write_target(op: Gfx10Operand) -> String {
    match op.kind {
        OperandKind::Sgpr => format!("s[{}]", op.value),
        OperandKind::Vgpr => format!("v[{}]", op.value),
        OperandKind::Exec => "exec_mask".to_owned(),
        OperandKind::Vcc => "vcc".to_owned(),
        OperandKind::Scc => "scc".to_owned(),
        _ => "tmp_sink".to_owned(),
    }
}

fn glslang_stage(stage: ShaderStage) -> &'static str {
    match stage {
        ShaderStage::Vertex => "vert",
        ShaderStage::Pixel => "frag",
        _ => "comp",
    }
}

#[derive(Debug, Clone, Default)]
pub struct HlslCompileResult {
    pub ok: bool,
    pub hlsl_source: String,
    pub spirv_words: Vec<u32>,
    pub compiler_used: String,
    pub error: String,
    pub compile_ms: f64,
}

pub struct HlslLifterCompiler;

impl HlslLifterCompiler {
    pub fn has_libdxcompiler() -> bool {
        let Ok(name) = CString::new("libdxcompiler.so") else {
            return false;
        };
        let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        if handle.is_null() {
            return false;
        }
        unsafe {
            libc::dlclose(handle);
        }
        true
    }

    pub fn compile_hlsl_with_dxc(
        hlsl: &str,
        _stage: ShaderStage,
        _emit_spirv: bool,
    ) -> Result<Vec<u8>, String> {
        let name =
            CString::new("libdxcompiler.so").map_err(|_| "invalid library name".to_owned())?;
        let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        if handle.is_null() {
            return Err("libdxcompiler.so not available".to_owned());
        }
        let sym =
            CString::new("DxcCreateInstance").map_err(|_| "invalid symbol name".to_owned())?;
        let raw_fn = unsafe { libc::dlsym(handle, sym.as_ptr()) };
        if raw_fn.is_null() {
            unsafe {
                libc::dlclose(handle);
            }
            return Err("DxcCreateInstance symbol missing from libdxcompiler.so".to_owned());
        }

        type DxcCreateInstanceFn = unsafe extern "C" fn(
            clsid: *const u8,
            iid: *const u8,
            out_obj: *mut *mut libc::c_void,
        ) -> i32;
        let create_fn: DxcCreateInstanceFn = unsafe { std::mem::transmute(raw_fn) };

        const CLSID_DXC_COMPILER: [u8; 16] = [
            0x93, 0x05, 0xE2, 0x73, 0xB8, 0xE6, 0x04, 0x4D, 0x91, 0xBC, 0x1D, 0x5A, 0xC1, 0x2F,
            0x62, 0x65,
        ];
        const IID_IDXC_COMPILER3: [u8; 16] = [
            0x87, 0x46, 0x8B, 0x22, 0x6A, 0x5A, 0x30, 0x47, 0x90, 0x0C, 0x97, 0x02, 0xB2, 0x20,
            0x3F, 0x54,
        ];

        let _ = hlsl;
        let mut compiler_obj: *mut libc::c_void = std::ptr::null_mut();
        let rc = unsafe {
            create_fn(
                CLSID_DXC_COMPILER.as_ptr(),
                IID_IDXC_COMPILER3.as_ptr(),
                &mut compiler_obj,
            )
        };
        if rc != 0 || compiler_obj.is_null() {
            unsafe {
                libc::dlclose(handle);
            }
            return Err("DxcCreateInstance failed for IDxcCompiler3".to_owned());
        }

        // Release COM object via IUnknown::Release (vtable slot 2).
        unsafe {
            let vtbl = *(compiler_obj as *const *const *const libc::c_void);
            let release: unsafe extern "C" fn(*mut libc::c_void) -> u32 =
                std::mem::transmute(*vtbl.add(2));
            let _ = release(compiler_obj);
            libc::dlclose(handle);
        }
        Err("in-process DXC compilation fallback to glslangValidator".to_owned())
    }

    pub fn lift_to_hlsl(
        container: &ParsedShaderContainer,
        insts: &[Gfx10Instruction],
    ) -> Result<String, String> {
        let mut uses_lds = false;
        let mut uav_bindings = BTreeSet::new();
        let mut srv_bindings = BTreeSet::new();
        let mut max_sgpr = 31i32;
        let mut max_vgpr = 31i32;

        let mut check_reg = |op: Gfx10Operand| -> Result<(), String> {
            match op.kind {
                OperandKind::Sgpr => {
                    if !(0..106).contains(&op.value) {
                        return Err("SGPR index out of range".to_owned());
                    }
                    max_sgpr = max_sgpr.max(op.value);
                }
                OperandKind::Vgpr => {
                    if !(0..256).contains(&op.value) {
                        return Err("VGPR index out of range".to_owned());
                    }
                    max_vgpr = max_vgpr.max(op.value);
                }
                _ => {}
            }
            Ok(())
        };

        for (i, ins) in insts.iter().enumerate() {
            check_reg(ins.dst)?;
            for src in ins.src.iter().take((ins.src_count as usize).min(4)) {
                check_reg(*src)?;
            }
            if ins.opcode.is_branch() {
                if ins.imm < 0 || (ins.imm as usize) > insts.len() {
                    return Err("branch target out of bounds".to_owned());
                }
                if ins.opcode == Gfx10Opcode::S_BRANCH || ins.imm <= i as i32 {
                    return Err(
                        "HLSL lifter does not support backward loops or unconditional branches"
                            .to_owned(),
                    );
                }
            }
            match ins.format {
                Gfx10Format::Ds => uses_lds = true,
                Gfx10Format::Mubuf => {
                    if ins.imm < 0 {
                        return Err("negative UAV binding slot".to_owned());
                    }
                    uav_bindings.insert(ins.imm);
                }
                Gfx10Format::Smem => {
                    if ins.imm < 0 {
                        return Err("negative SRV binding slot".to_owned());
                    }
                    srv_bindings.insert(ins.imm);
                }
                _ => {}
            }
        }
        for &b in &uav_bindings {
            if srv_bindings.contains(&b) {
                return Err("overlapping UAV/SRV descriptor binding in set 0".to_owned());
            }
        }

        let sgpr_count = max_sgpr + 1;
        let vgpr_count = max_vgpr + 1;
        let mut hlsl = String::with_capacity(2048 + insts.len() * 64);

        hlsl.push_str(
            "uint krait_pk_add_f16(uint a, uint b) {\n\
    float a0 = f16tof32(a & 0xFFFFu); float a1 = f16tof32(a >> 16);\n\
    float b0 = f16tof32(b & 0xFFFFu); float b1 = f16tof32(b >> 16);\n\
    return (f32tof16(a0 + b0) & 0xFFFFu) | (f32tof16(a1 + b1) << 16);\n\
}\n\
uint krait_pk_mul_f16(uint a, uint b) {\n\
    float a0 = f16tof32(a & 0xFFFFu); float a1 = f16tof32(a >> 16);\n\
    float b0 = f16tof32(b & 0xFFFFu); float b1 = f16tof32(b >> 16);\n\
    return (f32tof16(a0 * b0) & 0xFFFFu) | (f32tof16(a1 * b1) << 16);\n\
}\n\
uint krait_pk_fma_f16(uint a, uint b, uint c) {\n\
    float a0 = f16tof32(a & 0xFFFFu); float a1 = f16tof32(a >> 16);\n\
    float b0 = f16tof32(b & 0xFFFFu); float b1 = f16tof32(b >> 16);\n\
    float c0 = f16tof32(c & 0xFFFFu); float c1 = f16tof32(c >> 16);\n\
    return (f32tof16(a0 * b0 + c0) & 0xFFFFu) | (f32tof16(a1 * b1 + c1) << 16);\n\
}\n\
float krait_dot2_f32_f16(uint a, uint b, float c) {\n\
    float a0 = f16tof32(a & 0xFFFFu); float a1 = f16tof32(a >> 16);\n\
    float b0 = f16tof32(b & 0xFFFFu); float b1 = f16tof32(b >> 16);\n\
    return a0 * b0 + a1 * b1 + c;\n\
}\n\n",
        );

        for &b in &uav_bindings {
            let _ = writeln!(
                hlsl,
                "[[vk::binding({b}, 0)]] RWByteAddressBuffer uav_{b} : register(u{b});"
            );
        }
        for &b in &srv_bindings {
            let _ = writeln!(
                hlsl,
                "[[vk::binding({b}, 0)]] ByteAddressBuffer srv_{b} : register(t{b});"
            );
        }
        if uses_lds {
            hlsl.push_str("groupshared uint krait_lds[4096];\n");
        }
        hlsl.push('\n');

        match container.stage {
            ShaderStage::Vertex => {
                let _ = write!(
                    hlsl,
                    "struct VSOut {{\n\
    float4 pos : SV_Position;\n\
    [[vk::location(0)]] float4 param0 : TEXCOORD0;\n\
}};\n\
VSOut main(uint vid : SV_VertexID) {{\n\
    VSOut o; o.pos = float4(0.0, 0.0, 0.0, 1.0); o.param0 = float4(0.0, 0.0, 0.0, 1.0);\n\
    uint s[{sgpr_count}]; uint v[{vgpr_count}];\n\
    [unroll] for (uint ri = 0u; ri < {sgpr_count}u; ++ri) {{ s[ri] = 0u; }}\n\
    [unroll] for (uint ri = 0u; ri < {vgpr_count}u; ++ri) {{ v[ri] = 0u; }}\n\
    v[0] = vid;\n"
                );
            }
            ShaderStage::Pixel => {
                let _ = write!(
                    hlsl,
                    "struct PSIn {{\n\
    [[vk::location(0)]] float4 param0 : TEXCOORD0;\n\
}};\n\
float4 main(PSIn inp) : SV_Target0 {{\n\
    float4 mrt0 = float4(0.0, 0.0, 0.0, 1.0);\n\
    uint s[{sgpr_count}]; uint v[{vgpr_count}];\n\
    [unroll] for (uint ri = 0u; ri < {sgpr_count}u; ++ri) {{ s[ri] = 0u; }}\n\
    [unroll] for (uint ri = 0u; ri < {vgpr_count}u; ++ri) {{ v[ri] = 0u; }}\n\
    v[0] = asuint(inp.param0.x); v[1] = asuint(inp.param0.y);\n\
    v[2] = asuint(inp.param0.z); v[3] = asuint(inp.param0.w);\n"
                );
            }
            ShaderStage::Compute => {
                let [wx, wy, wz] = container.workgroup_size;
                let _ = write!(
                    hlsl,
                    "[numthreads({wx}, {wy}, {wz})]\n\
void main(uint3 tid : SV_DispatchThreadID, uint3 gtid : SV_GroupThreadID) {{\n\
    uint s[{sgpr_count}]; uint v[{vgpr_count}];\n\
    [unroll] for (uint ri = 0u; ri < {sgpr_count}u; ++ri) {{ s[ri] = 0u; }}\n\
    [unroll] for (uint ri = 0u; ri < {vgpr_count}u; ++ri) {{ v[ri] = 0u; }}\n\
    v[0] = tid.x; v[1] = tid.y; v[2] = tid.z; v[3] = gtid.x;\n"
                );
            }
            _ => return Err("HLSL lifter supports Vertex, Pixel, and Compute stages".to_owned()),
        }

        hlsl.push_str(
            "    uint scc = 0u; uint vcc = 0u; uint exec_mask = 1u; uint tmp_sink = 0u;\n",
        );

        let mut open_branch_ends: Vec<i32> = Vec::new();
        for (i, ins) in insts.iter().enumerate() {
            while open_branch_ends.last().copied() == Some(i as i32) {
                hlsl.push_str("    }\n");
                open_branch_ends.pop();
            }
            let d = write_target(ins.dst);
            let s0 = read_operand_u32(ins.src[0]);
            let s1 = read_operand_u32(ins.src[1]);
            let s2 = read_operand_u32(ins.src[2]);
            let s3 = read_operand_u32(ins.src[3]);

            use Gfx10Opcode::*;
            match ins.opcode {
                S_NOP | S_WAITCNT | S_ENDPGM => {}
                S_BARRIER => {
                    if container.stage == ShaderStage::Compute {
                        hlsl.push_str("    GroupMemoryBarrierWithGroupSync();\n");
                    }
                }
                S_MOV_B32 | S_MOV_B64 | S_MOVK_I32 | V_MOV_B32 => {
                    let _ = writeln!(hlsl, "    {d} = {s0};");
                }
                S_NOT_B32 | V_NOT_B32 => {
                    let _ = writeln!(hlsl, "    {d} = ~({s0});");
                }
                S_AND_SAVEEXEC_B32 | S_AND_SAVEEXEC_B64 => {
                    let _ = writeln!(hlsl, "    {d} = exec_mask; exec_mask = exec_mask & ({s0});");
                }
                S_CBRANCH_EXECZ | S_CBRANCH_EXECNZ | S_CBRANCH_SCC0 | S_CBRANCH_SCC1
                | S_CBRANCH_VCCZ | S_CBRANCH_VCCNZ => {
                    if open_branch_ends.last().is_some_and(|&top| ins.imm > top) {
                        return Err("improperly nested branch region in HLSL lifter".to_owned());
                    }
                    let cond_expr = match ins.opcode {
                        S_CBRANCH_EXECNZ => "exec_mask == 0u",
                        S_CBRANCH_SCC0 => "scc != 0u",
                        S_CBRANCH_SCC1 => "scc == 0u",
                        S_CBRANCH_VCCZ => "vcc != 0u",
                        S_CBRANCH_VCCNZ => "vcc == 0u",
                        _ => "exec_mask != 0u",
                    };
                    let _ = writeln!(hlsl, "    if ({cond_expr}) {{");
                    open_branch_ends.push(ins.imm);
                }
                S_ADD_U32 | S_ADD_I32 | S_ADDK_I32 | V_ADD_NC_U32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s0}) + ({s1});");
                }
                S_SUB_U32 | S_SUB_I32 | V_SUB_NC_U32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s0}) - ({s1});");
                }
                S_MUL_I32 | S_MULK_I32 | V_MUL_LO_U32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s0}) * ({s1});");
                }
                S_AND_B32 | S_AND_B64 | V_AND_B32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s0}) & ({s1});");
                }
                S_OR_B32 | S_OR_B64 | V_OR_B32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s0}) | ({s1});");
                }
                S_XOR_B32 | S_XOR_B64 | V_XOR_B32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s0}) ^ ({s1});");
                }
                S_LSHL_B32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s0}) << (({s1}) & 31u);");
                }
                V_LSHLREV_B32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s1}) << (({s0}) & 31u);");
                }
                S_LSHR_B32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s0}) >> (({s1}) & 31u);");
                }
                V_LSHRREV_B32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s1}) >> (({s0}) & 31u);");
                }
                S_ASHR_I32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(asint({s0}) >> (({s1}) & 31u));");
                }
                V_ASHRREV_I32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(asint({s1}) >> (({s0}) & 31u));");
                }
                S_CSELECT_B32 => {
                    let _ = writeln!(hlsl, "    {d} = (scc != 0u) ? ({s0}) : ({s1});");
                }
                V_CNDMASK_B32 => {
                    let _ = writeln!(hlsl, "    {d} = (vcc != 0u) ? ({s1}) : ({s0});");
                }
                V_CVT_F32_I32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(float(asint({s0})));");
                }
                V_CVT_F32_U32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(float({s0}));");
                }
                V_CVT_I32_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(int(asfloat({s0})));");
                }
                V_CVT_U32_F32 => {
                    let _ = writeln!(hlsl, "    {d} = uint(asfloat({s0}));");
                }
                V_RCP_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(1.0 / asfloat({s0}));");
                }
                V_RSQ_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(rsqrt(asfloat({s0})));");
                }
                V_SQRT_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(sqrt(asfloat({s0})));");
                }
                V_FLOOR_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(floor(asfloat({s0})));");
                }
                V_FRACT_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(frac(asfloat({s0})));");
                }
                V_ADD_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(asfloat({s0}) + asfloat({s1}));");
                }
                V_SUB_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(asfloat({s0}) - asfloat({s1}));");
                }
                V_SUBREV_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(asfloat({s1}) - asfloat({s0}));");
                }
                V_MUL_F32 | V_MUL_LEGACY_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(asfloat({s0}) * asfloat({s1}));");
                }
                V_FMA_F32 | V_MAD_F32 => {
                    let _ = writeln!(
                        hlsl,
                        "    {d} = asuint(asfloat({s0}) * asfloat({s1}) + asfloat({s2}));"
                    );
                }
                V_FMAC_F32 => {
                    let _ = writeln!(
                        hlsl,
                        "    {d} = asuint(asfloat({s0}) * asfloat({s1}) + asfloat({d}));"
                    );
                }
                V_ADD3_U32 => {
                    let _ = writeln!(hlsl, "    {d} = ({s0}) + ({s1}) + ({s2});");
                }
                V_LSHL_ADD_U32 => {
                    let _ = writeln!(hlsl, "    {d} = (({s0}) << (({s1}) & 31u)) + ({s2});");
                }
                V_MIN_U32 => {
                    let _ = writeln!(hlsl, "    {d} = min({s0}, {s1});");
                }
                V_MAX_U32 => {
                    let _ = writeln!(hlsl, "    {d} = max({s0}, {s1});");
                }
                V_CMP_GT_U32 => {
                    let _ = writeln!(hlsl, "    vcc = (({s0}) > ({s1})) ? 1u : 0u;");
                }
                V_CMP_LT_U32 => {
                    let _ = writeln!(hlsl, "    vcc = (({s0}) < ({s1})) ? 1u : 0u;");
                }
                V_CMP_EQ_U32 => {
                    let _ = writeln!(hlsl, "    vcc = (({s0}) == ({s1})) ? 1u : 0u;");
                }
                V_CMP_GT_F32 => {
                    let _ = writeln!(hlsl, "    vcc = (asfloat({s0}) > asfloat({s1})) ? 1u : 0u;");
                }
                V_CMP_LT_F32 => {
                    let _ = writeln!(hlsl, "    vcc = (asfloat({s0}) < asfloat({s1})) ? 1u : 0u;");
                }
                V_CMP_EQ_F32 => {
                    let _ = writeln!(
                        hlsl,
                        "    vcc = (asfloat({s0}) == asfloat({s1})) ? 1u : 0u;"
                    );
                }
                V_CMP_LE_F32 => {
                    let _ = writeln!(
                        hlsl,
                        "    vcc = (asfloat({s0}) <= asfloat({s1})) ? 1u : 0u;"
                    );
                }
                V_CMP_GE_F32 => {
                    let _ = writeln!(
                        hlsl,
                        "    vcc = (asfloat({s0}) >= asfloat({s1})) ? 1u : 0u;"
                    );
                }
                V_CMP_LT_I32 => {
                    let _ = writeln!(hlsl, "    vcc = (asint({s0}) < asint({s1})) ? 1u : 0u;");
                }
                V_CMP_EQ_I32 => {
                    let _ = writeln!(hlsl, "    vcc = (asint({s0}) == asint({s1})) ? 1u : 0u;");
                }
                V_CMP_GT_I32 => {
                    let _ = writeln!(hlsl, "    vcc = (asint({s0}) > asint({s1})) ? 1u : 0u;");
                }
                S_CMP_EQ_I32 | S_CMP_EQ_U32 => {
                    let _ = writeln!(hlsl, "    scc = (({s0}) == ({s1})) ? 1u : 0u;");
                }
                S_CMP_LG_I32 => {
                    let _ = writeln!(hlsl, "    scc = (({s0}) != ({s1})) ? 1u : 0u;");
                }
                S_CMP_LT_I32 => {
                    let _ = writeln!(hlsl, "    scc = (asint({s0}) < asint({s1})) ? 1u : 0u;");
                }
                S_CMP_GT_I32 => {
                    let _ = writeln!(hlsl, "    scc = (asint({s0}) > asint({s1})) ? 1u : 0u;");
                }
                S_CMP_LT_U32 => {
                    let _ = writeln!(hlsl, "    scc = (({s0}) < ({s1})) ? 1u : 0u;");
                }
                S_CMP_GT_U32 => {
                    let _ = writeln!(hlsl, "    scc = (({s0}) > ({s1})) ? 1u : 0u;");
                }
                V_MIN_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(min(asfloat({s0}), asfloat({s1})));");
                }
                V_MAX_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(max(asfloat({s0}), asfloat({s1})));");
                }
                V_MIN_I32 | S_MIN_I32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(min(asint({s0}), asint({s1})));");
                }
                V_MAX_I32 | S_MAX_I32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(max(asint({s0}), asint({s1})));");
                }
                V_SIN_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(sin(asfloat({s0}) * 6.2831853));");
                }
                V_COS_F32 => {
                    let _ = writeln!(hlsl, "    {d} = asuint(cos(asfloat({s0}) * 6.2831853));");
                }
                V_MED3_F32 => {
                    let _ = writeln!(
                        hlsl,
                        "    {d} = asuint(max(min(asfloat({s0}), asfloat({s1})), min(max(asfloat({s0}), asfloat({s1})), asfloat({s2}))));"
                    );
                }
                V_DOT4_I32_I8 => {
                    let _ = write!(
                        hlsl,
                        "    {{ int acc = asint({s2});\n\
      for (int bi = 0; bi < 4; ++bi) {{\n\
        int a8 = int(int8_t(({s0} >> (bi * 8)) & 0xFFu));\n\
        int b8 = int(int8_t(({s1} >> (bi * 8)) & 0xFFu));\n\
        acc += a8 * b8; }}\n\
      {d} = asuint(acc); }}\n"
                    );
                }
                V_PK_ADD_F16 => {
                    let _ = writeln!(hlsl, "    {d} = krait_pk_add_f16({s0}, {s1});");
                }
                V_PK_MUL_F16 => {
                    let _ = writeln!(hlsl, "    {d} = krait_pk_mul_f16({s0}, {s1});");
                }
                V_PK_FMA_F16 => {
                    let _ = writeln!(hlsl, "    {d} = krait_pk_fma_f16({s0}, {s1}, {s2});");
                }
                V_PK_ADD_U16 => {
                    let _ = writeln!(
                        hlsl,
                        "    {d} = ((({s0} & 0xFFFFu) + ({s1} & 0xFFFFu)) & 0xFFFFu) | (((({s0} >> 16) + ({s1} >> 16)) & 0xFFFFu) << 16);"
                    );
                }
                V_DOT2_F32_F16 => {
                    let _ = writeln!(
                        hlsl,
                        "    {d} = asuint(krait_dot2_f32_f16({s0}, {s1}, asfloat({s2})));"
                    );
                }
                V_READFIRSTLANE_B32 => {
                    let _ = writeln!(hlsl, "    {d} = WaveReadLaneFirst({s0});");
                }
                V_MBCNT_LO_U32_B32 => {
                    let _ = write!(
                        hlsl,
                        "    {d} = countbits({s0} & (WaveGetLaneIndex() >= 32u ? 0xFFFFFFFFu : ((1u << min(WaveGetLaneIndex(), 31u)) - 1u)))"
                    );
                    if ins.src_count >= 2 && ins.src[1].kind != OperandKind::None {
                        let _ = write!(hlsl, " + {s1}");
                    }
                    hlsl.push_str(";\n");
                }
                S_LOAD_DWORD => {
                    let _ = writeln!(hlsl, "    {d} = srv_{}.Load({s0});", ins.imm);
                }
                BUFFER_LOAD_DWORD => {
                    let _ = writeln!(hlsl, "    {d} = uav_{}.Load({s0});", ins.imm);
                }
                BUFFER_STORE_DWORD => {
                    let _ = writeln!(hlsl, "    uav_{}.Store({s0}, {s1});", ins.imm);
                }
                BUFFER_ATOMIC_ADD => {
                    let _ = writeln!(
                        hlsl,
                        "    {{ uint prev_val = 0u; uav_{}.InterlockedAdd({s0}, {s1}, prev_val); {d} = prev_val; }}",
                        ins.imm
                    );
                }
                DS_WRITE_B32 => {
                    let _ = writeln!(hlsl, "    krait_lds[({s0} >> 2) & 4095u] = {s1};");
                }
                DS_READ_B32 => {
                    let _ = writeln!(hlsl, "    {d} = krait_lds[({s0} >> 2) & 4095u];");
                }
                DS_ADD_U32 => {
                    let _ = writeln!(
                        hlsl,
                        "    {{ uint prev_lds = 0u; InterlockedAdd(krait_lds[({s0} >> 2) & 4095u], {s1}, prev_lds); {d} = prev_lds; }}"
                    );
                }
                EXP_POS0 if container.stage == ShaderStage::Vertex => {
                    let _ = writeln!(
                        hlsl,
                        "    o.pos = float4(asfloat({s0}), asfloat({s1}), asfloat({s2}), asfloat({s3}));"
                    );
                }
                EXP_PARAM0 if container.stage == ShaderStage::Vertex => {
                    let _ = writeln!(
                        hlsl,
                        "    o.param0 = float4(asfloat({s0}), asfloat({s1}), asfloat({s2}), asfloat({s3}));"
                    );
                }
                EXP_MRT0 if container.stage == ShaderStage::Pixel => {
                    let _ = writeln!(
                        hlsl,
                        "    mrt0 = float4(asfloat({s0}), asfloat({s1}), asfloat({s2}), asfloat({s3}));"
                    );
                }
                _ => {}
            }
        }
        while open_branch_ends.pop().is_some() {
            hlsl.push_str("    }\n");
        }

        match container.stage {
            ShaderStage::Vertex => hlsl.push_str("    return o;\n}\n"),
            ShaderStage::Pixel => hlsl.push_str("    return mrt0;\n}\n"),
            _ => hlsl.push_str("    if (tmp_sink == 0xFFFFFFFFu) { return; }\n}\n"),
        }
        Ok(hlsl)
    }

    pub fn compile_hlsl_with_glslang(hlsl: &str, stage: ShaderStage) -> Result<Vec<u32>, String> {
        let tmp = ScopedTempDir::new()?;
        let src_path = tmp.path.join("shader.hlsl");
        let spv_path = tmp.path.join("shader.spv");
        fs::write(&src_path, hlsl).map_err(|e| format!("failed to write temp HLSL file: {e}"))?;

        let out = Command::new("glslangValidator")
            .args(["-D", "-V", "--target-env", "vulkan1.3", "-S"])
            .arg(glslang_stage(stage))
            .args(["-e", "main"])
            .arg(&src_path)
            .arg("-o")
            .arg(&spv_path)
            .output()
            .map_err(|e| format!("failed to launch glslangValidator: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "glslangValidator failed: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ));
        }

        let bytes = fs::read(&spv_path)
            .map_err(|e| format!("failed to read glslangValidator SPIR-V output: {e}"))?;
        if bytes.is_empty() || (bytes.len() % 4) != 0 {
            return Err("glslangValidator produced invalid SPIR-V output".to_owned());
        }
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| u32::from_le_bytes(c))
            .collect())
    }

    pub fn validate_spirv(words: &[u32]) -> Result<(), String> {
        if words.is_empty() {
            return Err("empty SPIR-V module".to_owned());
        }
        let tmp = ScopedTempDir::new()?;
        let spv_path = tmp.path.join("module.spv");
        let mut bytes = Vec::with_capacity(words.len() * 4);
        for &w in words {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        fs::write(&spv_path, &bytes)
            .map_err(|e| format!("failed to write temp SPIR-V file: {e}"))?;

        let out = Command::new("spirv-val")
            .args(["--target-env", "vulkan1.3"])
            .arg(&spv_path)
            .output()
            .map_err(|e| format!("failed to launch spirv-val: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "spirv-val failed: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(())
    }

    pub fn compile_to_spirv(
        container: &ParsedShaderContainer,
        insts: &[Gfx10Instruction],
        validate_with_spirv_val: bool,
    ) -> HlslCompileResult {
        let t0 = Instant::now();
        let mut res = HlslCompileResult::default();
        let hlsl = match Self::lift_to_hlsl(container, insts) {
            Ok(s) => s,
            Err(e) => {
                res.error = e;
                return res;
            }
        };
        res.hlsl_source = hlsl;
        res.compiler_used = "glslangValidator".to_owned();

        let dxc_mode = std::env::var("KRAIT_DXC_MODE").unwrap_or_default();
        let allow_dxc = dxc_mode != "glslang";
        if allow_dxc && Self::has_libdxcompiler() {
            if let Ok(dxc_out) =
                Self::compile_hlsl_with_dxc(&res.hlsl_source, container.stage, true)
            {
                if !dxc_out.is_empty() && (dxc_out.len() % 4) == 0 {
                    res.spirv_words = dxc_out
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|&c| u32::from_le_bytes(c))
                        .collect();
                    res.compiler_used = "libdxcompiler".to_owned();
                }
            }
        }

        if res.spirv_words.is_empty() {
            match Self::compile_hlsl_with_glslang(&res.hlsl_source, container.stage) {
                Ok(words) => res.spirv_words = words,
                Err(e) => {
                    res.error = e;
                    return res;
                }
            }
        }

        if validate_with_spirv_val {
            if let Err(e) = Self::validate_spirv(&res.spirv_words) {
                res.spirv_words.clear();
                res.error = e;
                return res;
            }
        }

        res.compile_ms = t0.elapsed().as_secs_f64() * 1000.0;
        res.ok = true;
        res
    }
}
