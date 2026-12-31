// SPDX-License-Identifier: GPL-3.0-only
#include "krait/shader/spirv_emit.hpp"

#include <algorithm>
#include <chrono>
#include <cstring>
#include <map>
#include <set>

namespace krait::shader {

namespace {

/* Core SPIR-V 1.6 opcodes and constants used by the direct emitter. */
constexpr uint32_t kSpvMagic = 0x07230203u;
constexpr uint32_t kSpvVersion16 = 0x00010600u;

enum SpvOp : uint32_t {
    OpExtInst = 12,
    OpExtInstImport = 11,
    OpExtension = 10,
    OpCapability = 17,
    OpMemoryModel = 14,
    OpEntryPoint = 15,
    OpExecutionMode = 16,
    OpTypeVoid = 19,
    OpTypeBool = 20,
    OpTypeInt = 21,
    OpTypeFloat = 22,
    OpTypeVector = 23,
    OpTypeImage = 25,
    OpTypeSampler = 26,
    OpTypeSampledImage = 27,
    OpTypeArray = 28,
    OpTypeRuntimeArray = 29,
    OpTypeStruct = 30,
    OpTypePointer = 32,
    OpTypeFunction = 33,
    OpConstantFalse = 42,
    OpConstant = 43,
    OpConstantComposite = 44,
    OpFunction = 54,
    OpFunctionEnd = 56,
    OpVariable = 59,
    OpLoad = 61,
    OpStore = 62,
    OpAccessChain = 65,
    OpDecorate = 71,
    OpMemberDecorate = 72,
    OpCompositeConstruct = 80,
    OpCompositeExtract = 81,
    OpSampledImage = 86,
    OpImageSampleExplicitLod = 88,
    OpImageRead = 98,
    OpImageWrite = 99,
    OpBitcast = 124,
    OpConvertFToU = 109,
    OpConvertFToS = 110,
    OpConvertSToF = 111,
    OpConvertUToF = 112,
    OpIAdd = 128,
    OpFAdd = 129,
    OpISub = 130,
    OpFSub = 131,
    OpIMul = 132,
    OpFMul = 133,
    OpFDiv = 136,
    OpControlBarrier = 224,
    OpAtomicIAdd = 234,
    OpAtomicUMin = 237,
    OpLogicalNot = 168,
    OpSelect = 169,
    OpIEqual = 170,
    OpINotEqual = 171,
    OpUGreaterThan = 172,
    OpSGreaterThan = 173,
    OpUGreaterThanEqual = 174,
    OpULessThan = 176,
    OpSLessThan = 177,
    OpFOrdEqual = 180,
    OpFOrdGreaterThan = 184,
    OpFOrdLessThan = 186,
    OpFOrdLessThanEqual = 188,
    OpFOrdGreaterThanEqual = 190,
    OpShiftRightLogical = 194,
    OpShiftRightArithmetic = 195,
    OpShiftLeftLogical = 196,
    OpBitwiseOr = 197,
    OpBitwiseXor = 198,
    OpBitwiseAnd = 199,
    OpNot = 200,
    OpBitCount = 205,
    OpLoopMerge = 246,
    OpSelectionMerge = 247,
    OpLabel = 248,
    OpBranch = 249,
    OpBranchConditional = 250,
    OpReturn = 253,
    OpGroupNonUniformBroadcast = 337,
    OpGroupNonUniformBroadcastFirst = 338,
    OpGroupNonUniformShuffleXor = 346,
    OpTypeAccelerationStructureKHR = 5341,
    OpTypeRayQueryKHR = 4472,
    OpRayQueryInitializeKHR = 4473,
    OpRayQueryProceedKHR = 4477,
    OpRayQueryGetIntersectionTypeKHR = 4479,
    OpSetMeshOutputsEXT = 5295,
};

constexpr uint32_t CapShader = 1;
constexpr uint32_t CapGroupNonUniform = 61;
constexpr uint32_t CapGroupNonUniformBallot = 64;
constexpr uint32_t CapGroupNonUniformShuffle = 65;
constexpr uint32_t CapFragmentShadingRateKHR = 4422;
constexpr uint32_t CapRayQueryKHR = 4472;
constexpr uint32_t CapMeshShadingEXT = 5283;

constexpr uint32_t ExecModelVertex = 0;
constexpr uint32_t ExecModelFragment = 4;
constexpr uint32_t ExecModelGLCompute = 5;
constexpr uint32_t ExecModelMeshEXT = 5365;

constexpr uint32_t ExecModeOriginUpperLeft = 7;
constexpr uint32_t ExecModeDepthReplacing = 12;
constexpr uint32_t ExecModeLocalSize = 17;
constexpr uint32_t ExecModeOutputVertices = 26;
constexpr uint32_t ExecModeOutputPrimitivesEXT = 5270;
constexpr uint32_t ExecModeOutputTrianglesEXT = 5298;

constexpr uint32_t SC_Input = 1;
constexpr uint32_t SC_Output = 3;
constexpr uint32_t SC_Workgroup = 4;
constexpr uint32_t SC_Function = 7;
constexpr uint32_t SC_PushConstant = 9;
constexpr uint32_t SC_StorageBuffer = 12;
constexpr uint32_t SC_UniformConstant = 0;

constexpr uint32_t DecBlock = 2;
constexpr uint32_t DecArrayStride = 6;
constexpr uint32_t DecBuiltIn = 11;
constexpr uint32_t DecLocation = 30;
constexpr uint32_t DecBinding = 33;
constexpr uint32_t DecDescriptorSet = 34;
constexpr uint32_t DecOffset = 35;

constexpr uint32_t BuiltInPosition = 0;
constexpr uint32_t BuiltInFragDepth = 22;
constexpr uint32_t BuiltInGlobalInvocationId = 28;
constexpr uint32_t BuiltInSubgroupLocalInvocationId = 41;
constexpr uint32_t BuiltInVertexIndex = 42;
constexpr uint32_t BuiltInPrimitiveShadingRateKHR = 4432;
constexpr uint32_t BuiltInPrimitiveTriangleIndicesEXT = 5296;

/* GLSL.std.450 extended instruction numbers */
constexpr uint32_t GlslFloor = 8;
constexpr uint32_t GlslFract = 10;
constexpr uint32_t GlslSin = 13;
constexpr uint32_t GlslCos = 14;
constexpr uint32_t GlslSqrt = 31;
constexpr uint32_t GlslInverseSqrt = 32;
constexpr uint32_t GlslFMin = 37;
constexpr uint32_t GlslUMin = 38;
constexpr uint32_t GlslSMin = 39;
constexpr uint32_t GlslFMax = 40;
constexpr uint32_t GlslUMax = 41;
constexpr uint32_t GlslSMax = 42;
constexpr uint32_t GlslFma = 50;
constexpr uint32_t GlslPackHalf2x16 = 58;
constexpr uint32_t GlslUnpackHalf2x16 = 62;

struct SpvBuilder {
    uint32_t next_id = 1;
    std::vector<uint32_t> caps;
    std::vector<uint32_t> exts;
    std::vector<uint32_t> imports;
    std::vector<uint32_t> mem_model;
    std::vector<uint32_t> entry_points;
    std::vector<uint32_t> exec_modes;
    std::vector<uint32_t> decorations;
    std::vector<uint32_t> types_consts;
    std::vector<uint32_t> body;

    uint32_t Id() { return next_id++; }

    static void Emit(std::vector<uint32_t>& out, uint32_t op, const std::vector<uint32_t>& args) {
        out.push_back((static_cast<uint32_t>(args.size() + 1) << 16) | (op & 0xFFFFu));
        out.insert(out.end(), args.begin(), args.end());
    }

    static std::vector<uint32_t> EncodeStr(const char* s) {
        const size_t len = std::strlen(s) + 1;
        const size_t words = (len + 3) / 4;
        std::vector<uint32_t> out(words, 0);
        std::memcpy(out.data(), s, len);
        return out;
    }

    void AddExt(const char* name) { Emit(exts, OpExtension, EncodeStr(name)); }

    void AddCap(uint32_t c) { Emit(caps, OpCapability, {c}); }

    uint32_t AddExtImport(const char* name) {
        const uint32_t id = Id();
        std::vector<uint32_t> args = {id};
        auto st = EncodeStr(name);
        args.insert(args.end(), st.begin(), st.end());
        Emit(imports, OpExtInstImport, args);
        return id;
    }

    void SetEntryPoint(uint32_t exec_model, uint32_t fn_id, const char* name, const std::vector<uint32_t>& iface) {
        std::vector<uint32_t> args = {exec_model, fn_id};
        auto st = EncodeStr(name);
        args.insert(args.end(), st.begin(), st.end());
        args.insert(args.end(), iface.begin(), iface.end());
        Emit(entry_points, OpEntryPoint, args);
    }

    std::vector<uint32_t> Finalize() const {
        std::vector<uint32_t> m;
        m.reserve(5 + caps.size() + exts.size() + imports.size() + mem_model.size() + entry_points.size() +
                  exec_modes.size() + decorations.size() + types_consts.size() + body.size());
        m.push_back(kSpvMagic);
        m.push_back(kSpvVersion16);
        m.push_back(0u);
        m.push_back(next_id);
        m.push_back(0u);
        m.insert(m.end(), caps.begin(), caps.end());
        m.insert(m.end(), exts.begin(), exts.end());
        m.insert(m.end(), imports.begin(), imports.end());
        m.insert(m.end(), mem_model.begin(), mem_model.end());
        m.insert(m.end(), entry_points.begin(), entry_points.end());
        m.insert(m.end(), exec_modes.begin(), exec_modes.end());
        m.insert(m.end(), decorations.begin(), decorations.end());
        m.insert(m.end(), types_consts.begin(), types_consts.end());
        m.insert(m.end(), body.begin(), body.end());
        return m;
    }
};

} // namespace

SpirvEmitResult DirectSpirvEmitter::EmitFromModule(const IrModule& mod) {
    using clock = std::chrono::steady_clock;
    const auto t0 = clock::now();

    SpirvEmitResult result{};
    result.opt_stats = mod.opt_stats;
    if (mod.stage != ShaderStage::Compute && mod.stage != ShaderStage::Vertex && mod.stage != ShaderStage::Pixel) {
        result.error = "DirectSpirvEmitter::EmitFromModule supports Vertex, Pixel, and Compute stages";
        return result;
    }

    auto is_branch_op = [](Gfx10Opcode op) {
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
    };

    /* Pre-validate register indices, multi-dword operand kinds, binding slots, and CFG nesting. */
    int32_t max_sgpr = 31;
    int32_t max_vgpr = 31;
    auto check_reg_span = [&](const Gfx10Operand& op, int32_t span) -> bool {
        if (op.kind == OperandKind::Sgpr) {
            if (op.value < 0 || op.value + span >= 106) {
                result.error = "SGPR index out of range";
                return false;
            }
            max_sgpr = std::max(max_sgpr, op.value + span);
            return true;
        }
        if (op.kind == OperandKind::Vgpr) {
            if (op.value < 0 || op.value + span >= 256) {
                result.error = "VGPR index out of range";
                return false;
            }
            max_vgpr = std::max(max_vgpr, op.value + span);
            return true;
        }
        if (span > 0) {
            result.error = "multi-dword operand must be a register";
            return false;
        }
        return true;
    };

    for (size_t i = 0; i < mod.insts.size(); ++i) {
        const auto& ins = mod.insts[i];
        if (!check_reg_span(ins.dst, 0)) {
            return result;
        }
        for (uint8_t s = 0; s < ins.src_count && s < 4; ++s) {
            if (!check_reg_span(ins.src[s], 0)) {
                return result;
            }
        }
        switch (ins.opcode) {
        case Gfx10Opcode::S_LOAD_DWORDX2:
            if (!check_reg_span(ins.dst, 1))
                return result;
            break;
        case Gfx10Opcode::S_LOAD_DWORDX4:
        case Gfx10Opcode::BUFFER_LOAD_DWORDX4:
            if (!check_reg_span(ins.dst, 3))
                return result;
            break;
        case Gfx10Opcode::BUFFER_STORE_DWORDX4:
            if (!check_reg_span(ins.src[1], 3))
                return result;
            break;
        case Gfx10Opcode::IMAGE_LOAD:
        case Gfx10Opcode::IMAGE_SAMPLE:
            if (!check_reg_span(ins.dst, 3) || !check_reg_span(ins.src[0], 1))
                return result;
            break;
        case Gfx10Opcode::IMAGE_STORE:
            if (!check_reg_span(ins.src[0], 1) || !check_reg_span(ins.src[1], 3))
                return result;
            break;
        default:
            break;
        }
        if (is_branch_op(ins.opcode) && (ins.imm < 0 || static_cast<size_t>(ins.imm) > mod.insts.size())) {
            result.error = "branch target out of bounds";
            return result;
        }
    }

    for (size_t i = 0; i < mod.loop_regions.size(); ++i) {
        const auto& a = mod.loop_regions[i];
        if (a.header_inst > a.latch_inst || a.latch_inst >= mod.insts.size()) {
            result.error = "invalid loop region bounds";
            return result;
        }
        for (size_t j = i + 1; j < mod.loop_regions.size(); ++j) {
            const auto& c = mod.loop_regions[j];
            if (a.latch_inst == c.latch_inst) {
                result.error = "duplicate loop latch instruction";
                return result;
            }
            const bool overlap_ac =
                a.header_inst < c.header_inst && c.header_inst <= a.latch_inst && a.latch_inst < c.latch_inst;
            const bool overlap_ca =
                c.header_inst < a.header_inst && a.header_inst <= c.latch_inst && c.latch_inst < a.latch_inst;
            if (overlap_ac || overlap_ca) {
                result.error = "overlapping loop regions are not supported in structured SPIR-V";
                return result;
            }
        }
    }

    std::vector<int32_t> check_merges;
    for (size_t i = 0; i < mod.insts.size(); ++i) {
        while (!check_merges.empty() && static_cast<int32_t>(i) == check_merges.back()) {
            check_merges.pop_back();
        }
        const auto& ins = mod.insts[i];
        if (is_branch_op(ins.opcode) && ins.imm > static_cast<int32_t>(i)) {
            if (!check_merges.empty() && ins.imm > check_merges.back()) {
                result.error = "improperly nested selection regions";
                return result;
            }
            for (const auto& lr : mod.loop_regions) {
                const bool exits_loop =
                    i >= lr.header_inst && i <= lr.latch_inst && static_cast<uint32_t>(ins.imm) > lr.latch_inst;
                const bool enters_loop = i<lr.header_inst&& static_cast<uint32_t>(ins.imm)> lr.header_inst &&
                                         static_cast<uint32_t>(ins.imm) <= lr.latch_inst;
                if (exits_loop || enters_loop) {
                    result.error = "forward branch crosses loop boundary";
                    return result;
                }
            }
            check_merges.push_back(ins.imm);
        }
    }

    const size_t sgpr_count = static_cast<size_t>(max_sgpr + 1);
    const size_t vgpr_count = static_cast<size_t>(max_vgpr + 1);

    SpvBuilder b;
    b.AddCap(CapShader);
    if (mod.uses_subgroup || mod.uses_shuffle) {
        b.AddCap(CapGroupNonUniform);
        b.AddCap(CapGroupNonUniformBallot);
    }
    if (mod.uses_shuffle) {
        b.AddCap(CapGroupNonUniformShuffle);
    }
    const uint32_t glsl = b.AddExtImport("GLSL.std.450");
    SpvBuilder::Emit(b.mem_model, OpMemoryModel, {0u /* Logical */, 1u /* GLSL450 */});

    /* Basic types. */
    const uint32_t t_void = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVoid, {t_void});
    const uint32_t t_bool = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeBool, {t_bool});
    const uint32_t t_u32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeInt, {t_u32, 32, 0});
    const uint32_t t_i32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeInt, {t_i32, 32, 1});
    const uint32_t t_f32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeFloat, {t_f32, 32});
    const uint32_t t_v2f = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVector, {t_v2f, t_f32, 2});
    const uint32_t t_v4f = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVector, {t_v4f, t_f32, 4});
    const uint32_t t_v2u = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVector, {t_v2u, t_u32, 2});
    const uint32_t t_v3u = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVector, {t_v3u, t_u32, 3});
    const uint32_t t_fn = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeFunction, {t_fn, t_void});

    const uint32_t pt_fn_u32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_fn_u32, SC_Function, t_u32});
    const uint32_t pt_in_v3u = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_in_v3u, SC_Input, t_v3u});
    const uint32_t pt_in_u32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_in_u32, SC_Input, t_u32});
    const uint32_t pt_in_v4f = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_in_v4f, SC_Input, t_v4f});
    const uint32_t pt_out_f32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_out_f32, SC_Output, t_f32});
    const uint32_t pt_out_v4f = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_out_v4f, SC_Output, t_v4f});

    std::map<uint32_t, uint32_t> u32_consts;
    auto const_u32 = [&](uint32_t v) -> uint32_t {
        auto it = u32_consts.find(v);
        if (it != u32_consts.end())
            return it->second;
        const uint32_t id = b.Id();
        SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, id, v});
        u32_consts[v] = id;
        return id;
    };
    const uint32_t c0 = const_u32(0u);
    const uint32_t c1 = const_u32(1u);
    const uint32_t c2 = const_u32(2u);
    const uint32_t c31 = const_u32(31u);
    const uint32_t c_scope_wg = const_u32(2u);
    const uint32_t c_scope_sg = const_u32(3u);
    const uint32_t c_scope_dev = const_u32(1u);
    const uint32_t c_sem_none = const_u32(0u);
    const uint32_t c_sem_wg_acqrel = const_u32(0x108u); /* AcquireRelease | WorkgroupMemory */
    const uint32_t c_false = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstantFalse, {t_bool, c_false});
    const uint32_t cf0 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_f32, cf0, 0x00000000u});
    const uint32_t cf1 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_f32, cf1, 0x3F800000u});
    const uint32_t cf_two_pi = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_f32, cf_two_pi, 0x40C90FDBu});
    const uint32_t c32 = const_u32(32u);
    const uint32_t c_all_ones = const_u32(0xFFFFFFFFu);
    const uint32_t c_lds_mask = const_u32(4095u);

    const uint32_t fn_id = b.Id();
    std::vector<uint32_t> iface_vars;

    /* Storage buffer bindings (MUBUF / SMEM). */
    std::set<uint32_t> used_set0_bindings;
    std::map<int32_t, uint32_t> ssbo_vars;
    uint32_t pt_sb_u32 = 0;
    if (!mod.uav_bindings.empty() || !mod.srv_bindings.empty()) {
        const uint32_t t_rtarr = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypeRuntimeArray, {t_rtarr, t_u32});
        SpvBuilder::Emit(b.decorations, OpDecorate, {t_rtarr, DecArrayStride, 4u});
        const uint32_t t_sb_struct = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypeStruct, {t_sb_struct, t_rtarr});
        SpvBuilder::Emit(b.decorations, OpDecorate, {t_sb_struct, DecBlock});
        SpvBuilder::Emit(b.decorations, OpMemberDecorate, {t_sb_struct, 0u, DecOffset, 0u});
        const uint32_t pt_sb_struct = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_sb_struct, SC_StorageBuffer, t_sb_struct});
        pt_sb_u32 = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_sb_u32, SC_StorageBuffer, t_u32});

        std::set<int32_t> all_b = mod.uav_bindings;
        all_b.insert(mod.srv_bindings.begin(), mod.srv_bindings.end());
        for (int32_t slot : all_b) {
            if (slot < 0 || !used_set0_bindings.insert(static_cast<uint32_t>(slot)).second) {
                result.error = "descriptor binding collision in set 0";
                return result;
            }
            const uint32_t var = b.Id();
            SpvBuilder::Emit(b.types_consts, OpVariable, {pt_sb_struct, var, SC_StorageBuffer});
            SpvBuilder::Emit(b.decorations, OpDecorate, {var, DecDescriptorSet, 0u});
            SpvBuilder::Emit(b.decorations, OpDecorate, {var, DecBinding, static_cast<uint32_t>(slot)});
            ssbo_vars[slot] = var;
            iface_vars.push_back(var);
        }
    }

    /* LDS workgroup memory for DS instructions. */
    uint32_t lds_var = 0;
    uint32_t pt_wg_u32 = 0;
    if (mod.uses_lds) {
        const uint32_t c_lds_len = const_u32(4096u);
        const uint32_t t_lds_arr = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypeArray, {t_lds_arr, t_u32, c_lds_len});
        const uint32_t pt_wg_arr = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_wg_arr, SC_Workgroup, t_lds_arr});
        pt_wg_u32 = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_wg_u32, SC_Workgroup, t_u32});
        lds_var = b.Id();
        SpvBuilder::Emit(b.types_consts, OpVariable, {pt_wg_arr, lds_var, SC_Workgroup});
        iface_vars.push_back(lds_var);
    }

    /* Push constants from KRSG root signature ABI. */
    uint32_t var_pc = 0;
    uint32_t pt_pc_u32 = 0;
    if (mod.root_sig.push_constant_dwords > 0) {
        const uint32_t c_pc_len = const_u32(mod.root_sig.push_constant_dwords);
        const uint32_t t_pc_arr = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypeArray, {t_pc_arr, t_u32, c_pc_len});
        SpvBuilder::Emit(b.decorations, OpDecorate, {t_pc_arr, DecArrayStride, 4u});
        const uint32_t t_pc_struct = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypeStruct, {t_pc_struct, t_pc_arr});
        SpvBuilder::Emit(b.decorations, OpDecorate, {t_pc_struct, DecBlock});
        SpvBuilder::Emit(b.decorations, OpMemberDecorate, {t_pc_struct, 0u, DecOffset, 0u});
        const uint32_t pt_pc_struct = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_pc_struct, SC_PushConstant, t_pc_struct});
        pt_pc_u32 = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_pc_u32, SC_PushConstant, t_u32});
        var_pc = b.Id();
        SpvBuilder::Emit(b.types_consts, OpVariable, {pt_pc_struct, var_pc, SC_PushConstant});
        iface_vars.push_back(var_pc);
    }

    /* Storage and sampled 2D image bindings (MIMG). */
    std::map<int32_t, uint32_t> storage_img_vars;
    uint32_t t_storage_img = 0;
    if (!mod.storage_image_bindings.empty()) {
        t_storage_img = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypeImage, {t_storage_img, t_f32, 1u, 0u, 0u, 0u, 2u, 1u /* Rgba32f */});
        const uint32_t pt_storage_img = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_storage_img, SC_UniformConstant, t_storage_img});
        for (int32_t slot : mod.storage_image_bindings) {
            if (slot < 0 || !used_set0_bindings.insert(static_cast<uint32_t>(slot)).second) {
                result.error = "descriptor binding collision in set 0";
                return result;
            }
            const uint32_t var = b.Id();
            SpvBuilder::Emit(b.types_consts, OpVariable, {pt_storage_img, var, SC_UniformConstant});
            SpvBuilder::Emit(b.decorations, OpDecorate, {var, DecDescriptorSet, 0u});
            SpvBuilder::Emit(b.decorations, OpDecorate, {var, DecBinding, static_cast<uint32_t>(slot)});
            storage_img_vars[slot] = var;
            iface_vars.push_back(var);
        }
    }

    std::map<int32_t, uint32_t> sampled_img_vars;
    std::map<int32_t, uint32_t> sampler_vars;
    uint32_t t_sampled_img = 0;
    uint32_t t_sampler = 0;
    uint32_t t_combined_img = 0;
    if (!mod.sampled_image_bindings.empty()) {
        t_sampled_img = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypeImage, {t_sampled_img, t_f32, 1u, 0u, 0u, 0u, 1u, 0u /* Unknown */});
        t_sampler = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypeSampler, {t_sampler});
        t_combined_img = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypeSampledImage, {t_combined_img, t_sampled_img});
        const uint32_t pt_sampled_img = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_sampled_img, SC_UniformConstant, t_sampled_img});
        const uint32_t pt_sampler = b.Id();
        SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_sampler, SC_UniformConstant, t_sampler});
        for (int32_t slot : mod.sampled_image_bindings) {
            if (slot < 0 || !used_set0_bindings.insert(static_cast<uint32_t>(slot)).second ||
                !used_set0_bindings.insert(static_cast<uint32_t>(slot) + 16u).second) {
                result.error = "descriptor binding collision in set 0";
                return result;
            }
            const uint32_t ivar = b.Id();
            SpvBuilder::Emit(b.types_consts, OpVariable, {pt_sampled_img, ivar, SC_UniformConstant});
            SpvBuilder::Emit(b.decorations, OpDecorate, {ivar, DecDescriptorSet, 0u});
            SpvBuilder::Emit(b.decorations, OpDecorate, {ivar, DecBinding, static_cast<uint32_t>(slot)});
            const uint32_t svar = b.Id();
            SpvBuilder::Emit(b.types_consts, OpVariable, {pt_sampler, svar, SC_UniformConstant});
            SpvBuilder::Emit(b.decorations, OpDecorate, {svar, DecDescriptorSet, 0u});
            SpvBuilder::Emit(b.decorations, OpDecorate, {svar, DecBinding, static_cast<uint32_t>(slot + 16)});
            sampled_img_vars[slot] = ivar;
            sampler_vars[slot] = svar;
            iface_vars.push_back(ivar);
            iface_vars.push_back(svar);
        }
    }

    /* Stage I/O built-ins & variables. */
    uint32_t var_gid = 0, var_sg_lid = 0, var_vid = 0, var_pos = 0;
    uint32_t var_param0_out = 0, var_param1_out = 0, var_param0_in = 0, var_param1_in = 0;
    uint32_t var_mrt0 = 0, var_mrt1 = 0, var_frag_depth = 0;
    if (mod.uses_subgroup) {
        var_sg_lid = b.Id();
        SpvBuilder::Emit(b.types_consts, OpVariable, {pt_in_u32, var_sg_lid, SC_Input});
        SpvBuilder::Emit(b.decorations, OpDecorate, {var_sg_lid, DecBuiltIn, BuiltInSubgroupLocalInvocationId});
        iface_vars.push_back(var_sg_lid);
    }
    if (mod.stage == ShaderStage::Compute) {
        var_gid = b.Id();
        SpvBuilder::Emit(b.types_consts, OpVariable, {pt_in_v3u, var_gid, SC_Input});
        SpvBuilder::Emit(b.decorations, OpDecorate, {var_gid, DecBuiltIn, BuiltInGlobalInvocationId});
        iface_vars.push_back(var_gid);
        b.SetEntryPoint(ExecModelGLCompute, fn_id, "main", iface_vars);
        SpvBuilder::Emit(
            b.exec_modes, OpExecutionMode,
            {fn_id, ExecModeLocalSize, mod.workgroup_size[0], mod.workgroup_size[1], mod.workgroup_size[2]});
    } else if (mod.stage == ShaderStage::Vertex) {
        var_vid = b.Id();
        SpvBuilder::Emit(b.types_consts, OpVariable, {pt_in_u32, var_vid, SC_Input});
        SpvBuilder::Emit(b.decorations, OpDecorate, {var_vid, DecBuiltIn, BuiltInVertexIndex});
        var_pos = b.Id();
        SpvBuilder::Emit(b.types_consts, OpVariable, {pt_out_v4f, var_pos, SC_Output});
        SpvBuilder::Emit(b.decorations, OpDecorate, {var_pos, DecBuiltIn, BuiltInPosition});
        var_param0_out = b.Id();
        SpvBuilder::Emit(b.types_consts, OpVariable, {pt_out_v4f, var_param0_out, SC_Output});
        SpvBuilder::Emit(b.decorations, OpDecorate, {var_param0_out, DecLocation, 0u});
        iface_vars.push_back(var_vid);
        iface_vars.push_back(var_pos);
        iface_vars.push_back(var_param0_out);
        if (mod.uses_param1) {
            var_param1_out = b.Id();
            SpvBuilder::Emit(b.types_consts, OpVariable, {pt_out_v4f, var_param1_out, SC_Output});
            SpvBuilder::Emit(b.decorations, OpDecorate, {var_param1_out, DecLocation, 1u});
            iface_vars.push_back(var_param1_out);
        }
        b.SetEntryPoint(ExecModelVertex, fn_id, "main", iface_vars);
    } else {
        var_param0_in = b.Id();
        SpvBuilder::Emit(b.types_consts, OpVariable, {pt_in_v4f, var_param0_in, SC_Input});
        SpvBuilder::Emit(b.decorations, OpDecorate, {var_param0_in, DecLocation, 0u});
        var_mrt0 = b.Id();
        SpvBuilder::Emit(b.types_consts, OpVariable, {pt_out_v4f, var_mrt0, SC_Output});
        SpvBuilder::Emit(b.decorations, OpDecorate, {var_mrt0, DecLocation, 0u});
        iface_vars.push_back(var_param0_in);
        iface_vars.push_back(var_mrt0);
        if (mod.uses_param1) {
            var_param1_in = b.Id();
            SpvBuilder::Emit(b.types_consts, OpVariable, {pt_in_v4f, var_param1_in, SC_Input});
            SpvBuilder::Emit(b.decorations, OpDecorate, {var_param1_in, DecLocation, 1u});
            iface_vars.push_back(var_param1_in);
        }
        if (mod.uses_mrt1) {
            var_mrt1 = b.Id();
            SpvBuilder::Emit(b.types_consts, OpVariable, {pt_out_v4f, var_mrt1, SC_Output});
            SpvBuilder::Emit(b.decorations, OpDecorate, {var_mrt1, DecLocation, 1u});
            iface_vars.push_back(var_mrt1);
        }
        if (mod.uses_mrtz) {
            var_frag_depth = b.Id();
            SpvBuilder::Emit(b.types_consts, OpVariable, {pt_out_f32, var_frag_depth, SC_Output});
            SpvBuilder::Emit(b.decorations, OpDecorate, {var_frag_depth, DecBuiltIn, BuiltInFragDepth});
            iface_vars.push_back(var_frag_depth);
        }
        b.SetEntryPoint(ExecModelFragment, fn_id, "main", iface_vars);
        SpvBuilder::Emit(b.exec_modes, OpExecutionMode, {fn_id, ExecModeOriginUpperLeft});
        if (mod.uses_mrtz) {
            SpvBuilder::Emit(b.exec_modes, OpExecutionMode, {fn_id, ExecModeDepthReplacing});
        }
    }

    /* Emit function prologue + local register file. */
    SpvBuilder::Emit(b.body, OpFunction, {t_void, fn_id, 0u, t_fn});
    SpvBuilder::Emit(b.body, OpLabel, {b.Id()});

    std::vector<uint32_t> s_vars(sgpr_count, 0u);
    std::vector<uint32_t> v_vars(vgpr_count, 0u);
    for (size_t i = 0; i < sgpr_count; ++i) {
        s_vars[i] = b.Id();
        SpvBuilder::Emit(b.body, OpVariable, {pt_fn_u32, s_vars[i], SC_Function});
    }
    for (size_t i = 0; i < vgpr_count; ++i) {
        v_vars[i] = b.Id();
        SpvBuilder::Emit(b.body, OpVariable, {pt_fn_u32, v_vars[i], SC_Function});
    }
    const uint32_t var_scc = b.Id();
    SpvBuilder::Emit(b.body, OpVariable, {pt_fn_u32, var_scc, SC_Function});
    const uint32_t var_vcc = b.Id();
    SpvBuilder::Emit(b.body, OpVariable, {pt_fn_u32, var_vcc, SC_Function});
    const uint32_t var_exec = b.Id();
    SpvBuilder::Emit(b.body, OpVariable, {pt_fn_u32, var_exec, SC_Function});
    for (size_t i = 0; i < sgpr_count; ++i) {
        SpvBuilder::Emit(b.body, OpStore, {s_vars[i], c0});
    }
    for (size_t i = 0; i < vgpr_count; ++i) {
        SpvBuilder::Emit(b.body, OpStore, {v_vars[i], c0});
    }
    SpvBuilder::Emit(b.body, OpStore, {var_scc, c0});
    SpvBuilder::Emit(b.body, OpStore, {var_vcc, c0});
    SpvBuilder::Emit(b.body, OpStore, {var_exec, c1});

    /* Preload user SGPRs s[0..N-1] from push-constant root signature block. */
    if (var_pc != 0) {
        const uint32_t pc_n = std::min<uint32_t>(mod.root_sig.push_constant_dwords, 32u);
        for (uint32_t k = 0; k < pc_n; ++k) {
            const uint32_t ck = const_u32(k);
            const uint32_t ptr = b.Id();
            SpvBuilder::Emit(b.body, OpAccessChain, {pt_pc_u32, ptr, var_pc, c0, ck});
            const uint32_t val = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_u32, val, ptr});
            SpvBuilder::Emit(b.body, OpStore, {s_vars[k], val});
        }
    }

    if (mod.stage == ShaderStage::Compute) {
        const uint32_t gid = b.Id();
        SpvBuilder::Emit(b.body, OpLoad, {t_v3u, gid, var_gid});
        const uint32_t gx = b.Id();
        SpvBuilder::Emit(b.body, OpCompositeExtract, {t_u32, gx, gid, 0u});
        const uint32_t gy = b.Id();
        SpvBuilder::Emit(b.body, OpCompositeExtract, {t_u32, gy, gid, 1u});
        const uint32_t gz = b.Id();
        SpvBuilder::Emit(b.body, OpCompositeExtract, {t_u32, gz, gid, 2u});
        SpvBuilder::Emit(b.body, OpStore, {v_vars[0], gx});
        SpvBuilder::Emit(b.body, OpStore, {v_vars[1], gy});
        SpvBuilder::Emit(b.body, OpStore, {v_vars[2], gz});
    } else if (mod.stage == ShaderStage::Vertex) {
        const uint32_t vid = b.Id();
        SpvBuilder::Emit(b.body, OpLoad, {t_u32, vid, var_vid});
        SpvBuilder::Emit(b.body, OpStore, {v_vars[0], vid});
        const uint32_t z4 = b.Id();
        SpvBuilder::Emit(b.body, OpCompositeConstruct, {t_v4f, z4, cf0, cf0, cf0, cf1});
        SpvBuilder::Emit(b.body, OpStore, {var_pos, z4});
        SpvBuilder::Emit(b.body, OpStore, {var_param0_out, z4});
    } else {
        const uint32_t p0 = b.Id();
        SpvBuilder::Emit(b.body, OpLoad, {t_v4f, p0, var_param0_in});
        for (uint32_t c = 0; c < 4; ++c) {
            const uint32_t fc = b.Id();
            SpvBuilder::Emit(b.body, OpCompositeExtract, {t_f32, fc, p0, c});
            const uint32_t uc = b.Id();
            SpvBuilder::Emit(b.body, OpBitcast, {t_u32, uc, fc});
            SpvBuilder::Emit(b.body, OpStore, {v_vars[c], uc});
        }
        const uint32_t z4 = b.Id();
        SpvBuilder::Emit(b.body, OpCompositeConstruct, {t_v4f, z4, cf0, cf0, cf0, cf1});
        SpvBuilder::Emit(b.body, OpStore, {var_mrt0, z4});
    }

    auto load_op = [&](const Gfx10Operand& op) -> uint32_t {
        uint32_t var = 0;
        switch (op.kind) {
        case OperandKind::Sgpr:
            var = s_vars[static_cast<size_t>(op.value)];
            break;
        case OperandKind::Vgpr:
            var = v_vars[static_cast<size_t>(op.value)];
            break;
        case OperandKind::Exec:
            var = var_exec;
            break;
        case OperandKind::Vcc:
            var = var_vcc;
            break;
        case OperandKind::Scc:
            var = var_scc;
            break;
        case OperandKind::InlineInt:
        case OperandKind::InlineFloat:
        case OperandKind::Literal:
            return const_u32(static_cast<uint32_t>(op.value));
        default:
            return c0;
        }
        const uint32_t r = b.Id();
        SpvBuilder::Emit(b.body, OpLoad, {t_u32, r, var});
        return r;
    };

    auto store_op = [&](const Gfx10Operand& op, uint32_t val_id) {
        uint32_t var = 0;
        switch (op.kind) {
        case OperandKind::Sgpr:
            var = s_vars[static_cast<size_t>(op.value)];
            break;
        case OperandKind::Vgpr:
            var = v_vars[static_cast<size_t>(op.value)];
            break;
        case OperandKind::Exec:
            var = var_exec;
            break;
        case OperandKind::Vcc:
            var = var_vcc;
            break;
        case OperandKind::Scc:
            var = var_scc;
            break;
        default:
            return;
        }
        SpvBuilder::Emit(b.body, OpStore, {var, val_id});
    };

    auto find_var = [&](const std::map<int32_t, uint32_t>& m, int32_t slot, const char* what, uint32_t& out) -> bool {
        auto it = m.find(slot);
        if (it == m.end() || it->second == 0u) {
            result.error = std::string("missing ") + what + " binding " + std::to_string(slot);
            return false;
        }
        out = it->second;
        return true;
    };

    auto to_f32 = [&](uint32_t u_id) -> uint32_t {
        const uint32_t f = b.Id();
        SpvBuilder::Emit(b.body, OpBitcast, {t_f32, f, u_id});
        return f;
    };
    auto to_u32 = [&](uint32_t f_id) -> uint32_t {
        const uint32_t u = b.Id();
        SpvBuilder::Emit(b.body, OpBitcast, {t_u32, u, f_id});
        return u;
    };

    auto emit_i32 = [&](uint32_t u_id) -> uint32_t {
        const uint32_t s = b.Id();
        SpvBuilder::Emit(b.body, OpBitcast, {t_i32, s, u_id});
        return s;
    };
    auto emit_u32_from_i32 = [&](uint32_t s_id) -> uint32_t {
        const uint32_t u = b.Id();
        SpvBuilder::Emit(b.body, OpBitcast, {t_u32, u, s_id});
        return u;
    };
    auto emit_flag = [&](uint32_t cond_bool, uint32_t target_var) {
        const uint32_t r = b.Id();
        SpvBuilder::Emit(b.body, OpSelect, {t_u32, r, cond_bool, c1, c0});
        SpvBuilder::Emit(b.body, OpStore, {target_var, r});
    };

    struct OpenLoop {
        uint32_t latch_inst = 0;
        uint32_t header_lbl = 0;
        uint32_t continue_lbl = 0;
        uint32_t merge_lbl = 0;
    };
    std::vector<std::pair<int32_t, uint32_t>> open_merges; /* (merge_inst_idx, merge_label_id) */
    std::vector<OpenLoop> open_loops;
    std::map<uint32_t, std::vector<IrLoopRegion>> loops_by_header;
    for (const auto& lr : mod.loop_regions) {
        loops_by_header[lr.header_inst].push_back(lr);
    }
    for (auto& [hdr, list] : loops_by_header) {
        (void)hdr;
        std::sort(list.begin(), list.end(),
                  [](const IrLoopRegion& a, const IrLoopRegion& b) { return a.latch_inst > b.latch_inst; });
    }

    for (size_t i = 0; i < mod.insts.size(); ++i) {
        while (!open_merges.empty() && static_cast<int32_t>(i) == open_merges.back().first) {
            const uint32_t m_lbl = open_merges.back().second;
            open_merges.pop_back();
            SpvBuilder::Emit(b.body, OpBranch, {m_lbl});
            SpvBuilder::Emit(b.body, OpLabel, {m_lbl});
        }

        if (auto lit = loops_by_header.find(static_cast<uint32_t>(i)); lit != loops_by_header.end()) {
            for (const auto& lr : lit->second) {
                const uint32_t header_lbl = b.Id();
                const uint32_t body_lbl = b.Id();
                const uint32_t continue_lbl = b.Id();
                const uint32_t merge_lbl = b.Id();
                SpvBuilder::Emit(b.body, OpBranch, {header_lbl});
                SpvBuilder::Emit(b.body, OpLabel, {header_lbl});
                SpvBuilder::Emit(b.body, OpLoopMerge, {merge_lbl, continue_lbl, 0u});
                SpvBuilder::Emit(b.body, OpBranch, {body_lbl});
                SpvBuilder::Emit(b.body, OpLabel, {body_lbl});
                open_loops.push_back(OpenLoop{lr.latch_inst, header_lbl, continue_lbl, merge_lbl});
            }
        }

        const auto& ins = mod.insts[i];
        if (!open_loops.empty() && static_cast<uint32_t>(i) == open_loops.back().latch_inst) {
            const OpenLoop lp = open_loops.back();
            open_loops.pop_back();
            if (ins.opcode == Gfx10Opcode::S_BRANCH) {
                SpvBuilder::Emit(b.body, OpBranch, {lp.continue_lbl});
            } else {
                uint32_t flag_var = var_scc;
                bool invert = false;
                if (ins.opcode == Gfx10Opcode::S_CBRANCH_SCC0) {
                    flag_var = var_scc;
                    invert = true;
                } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_SCC1) {
                    flag_var = var_scc;
                    invert = false;
                } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_VCCZ) {
                    flag_var = var_vcc;
                    invert = true;
                } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_VCCNZ) {
                    flag_var = var_vcc;
                    invert = false;
                } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_EXECZ) {
                    flag_var = var_exec;
                    invert = true;
                } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_EXECNZ) {
                    flag_var = var_exec;
                    invert = false;
                }
                const uint32_t fv = b.Id();
                SpvBuilder::Emit(b.body, OpLoad, {t_u32, fv, flag_var});
                uint32_t cond = b.Id();
                SpvBuilder::Emit(b.body, OpUGreaterThan, {t_bool, cond, fv, c0});
                if (invert) {
                    const uint32_t inv = b.Id();
                    SpvBuilder::Emit(b.body, OpLogicalNot, {t_bool, inv, cond});
                    cond = inv;
                }
                SpvBuilder::Emit(b.body, OpBranchConditional, {cond, lp.continue_lbl, lp.merge_lbl});
            }
            SpvBuilder::Emit(b.body, OpLabel, {lp.continue_lbl});
            SpvBuilder::Emit(b.body, OpBranch, {lp.header_lbl});
            SpvBuilder::Emit(b.body, OpLabel, {lp.merge_lbl});
            continue;
        }

        switch (ins.opcode) {
        case Gfx10Opcode::S_NOP:
        case Gfx10Opcode::S_WAITCNT:
        case Gfx10Opcode::S_ENDPGM:
            break;
        case Gfx10Opcode::S_BARRIER:
            if (mod.stage == ShaderStage::Compute) {
                SpvBuilder::Emit(b.body, OpControlBarrier, {c_scope_wg, c_scope_wg, c_sem_wg_acqrel});
            }
            break;
        case Gfx10Opcode::S_MOV_B32:
        case Gfx10Opcode::S_MOV_B64:
        case Gfx10Opcode::S_MOVK_I32:
        case Gfx10Opcode::V_MOV_B32:
            store_op(ins.dst, load_op(ins.src[0]));
            break;
        case Gfx10Opcode::S_NOT_B32:
        case Gfx10Opcode::V_NOT_B32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpNot, {t_u32, r, load_op(ins.src[0])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_AND_SAVEEXEC_B32:
        case Gfx10Opcode::S_AND_SAVEEXEC_B64: {
            const uint32_t cur = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_u32, cur, var_exec});
            store_op(ins.dst, cur);
            const uint32_t nv = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, nv, cur, load_op(ins.src[0])});
            SpvBuilder::Emit(b.body, OpStore, {var_exec, nv});
            break;
        }
        case Gfx10Opcode::S_BRANCH:
        case Gfx10Opcode::S_CBRANCH_EXECZ:
        case Gfx10Opcode::S_CBRANCH_EXECNZ:
        case Gfx10Opcode::S_CBRANCH_SCC0:
        case Gfx10Opcode::S_CBRANCH_SCC1:
        case Gfx10Opcode::S_CBRANCH_VCCZ:
        case Gfx10Opcode::S_CBRANCH_VCCNZ: {
            if (ins.imm > static_cast<int32_t>(i)) {
                uint32_t cond = c_false;
                if (ins.opcode != Gfx10Opcode::S_BRANCH) {
                    uint32_t flag_var = var_exec;
                    bool enter_when_zero = false;
                    if (ins.opcode == Gfx10Opcode::S_CBRANCH_EXECNZ) {
                        flag_var = var_exec;
                        enter_when_zero = true;
                    } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_SCC0) {
                        flag_var = var_scc;
                        enter_when_zero = false;
                    } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_SCC1) {
                        flag_var = var_scc;
                        enter_when_zero = true;
                    } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_VCCZ) {
                        flag_var = var_vcc;
                        enter_when_zero = false;
                    } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_VCCNZ) {
                        flag_var = var_vcc;
                        enter_when_zero = true;
                    }
                    const uint32_t fv = b.Id();
                    SpvBuilder::Emit(b.body, OpLoad, {t_u32, fv, flag_var});
                    cond = b.Id();
                    SpvBuilder::Emit(b.body, OpUGreaterThan, {t_bool, cond, fv, c0});
                    if (enter_when_zero) {
                        const uint32_t inv = b.Id();
                        SpvBuilder::Emit(b.body, OpLogicalNot, {t_bool, inv, cond});
                        cond = inv;
                    }
                }
                const uint32_t then_lbl = b.Id();
                const uint32_t merge_lbl = b.Id();
                SpvBuilder::Emit(b.body, OpSelectionMerge, {merge_lbl, 0u});
                SpvBuilder::Emit(b.body, OpBranchConditional, {cond, then_lbl, merge_lbl});
                SpvBuilder::Emit(b.body, OpLabel, {then_lbl});
                open_merges.emplace_back(ins.imm, merge_lbl);
            }
            break;
        }
        case Gfx10Opcode::S_ADD_U32:
        case Gfx10Opcode::S_ADD_I32:
        case Gfx10Opcode::S_ADDK_I32:
        case Gfx10Opcode::V_ADD_NC_U32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpIAdd, {t_u32, r, load_op(ins.src[0]), load_op(ins.src[1])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_SUB_U32:
        case Gfx10Opcode::S_SUB_I32:
        case Gfx10Opcode::V_SUB_NC_U32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpISub, {t_u32, r, load_op(ins.src[0]), load_op(ins.src[1])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_MUL_I32:
        case Gfx10Opcode::S_MULK_I32:
        case Gfx10Opcode::V_MUL_LO_U32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpIMul, {t_u32, r, load_op(ins.src[0]), load_op(ins.src[1])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_AND_B32:
        case Gfx10Opcode::S_AND_B64:
        case Gfx10Opcode::V_AND_B32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, r, load_op(ins.src[0]), load_op(ins.src[1])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_OR_B32:
        case Gfx10Opcode::S_OR_B64:
        case Gfx10Opcode::V_OR_B32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseOr, {t_u32, r, load_op(ins.src[0]), load_op(ins.src[1])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_XOR_B32:
        case Gfx10Opcode::S_XOR_B64:
        case Gfx10Opcode::V_XOR_B32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseXor, {t_u32, r, load_op(ins.src[0]), load_op(ins.src[1])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_LSHL_B32: {
            const uint32_t sh = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, sh, load_op(ins.src[1]), c31});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpShiftLeftLogical, {t_u32, r, load_op(ins.src[0]), sh});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_LSHLREV_B32: {
            const uint32_t sh = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, sh, load_op(ins.src[0]), c31});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpShiftLeftLogical, {t_u32, r, load_op(ins.src[1]), sh});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_LSHR_B32: {
            const uint32_t sh = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, sh, load_op(ins.src[1]), c31});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, r, load_op(ins.src[0]), sh});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_LSHRREV_B32: {
            const uint32_t sh = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, sh, load_op(ins.src[0]), c31});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, r, load_op(ins.src[1]), sh});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_ASHRREV_I32: {
            const uint32_t sh = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, sh, load_op(ins.src[0]), c31});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightArithmetic, {t_u32, r, load_op(ins.src[1]), sh});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_CNDMASK_B32: {
            const uint32_t vc = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_u32, vc, var_vcc});
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpUGreaterThan, {t_bool, cond, vc, c0});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpSelect, {t_u32, r, cond, load_op(ins.src[1]), load_op(ins.src[0])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_CMP_GT_U32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpUGreaterThan, {t_bool, cond, load_op(ins.src[0]), load_op(ins.src[1])});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpSelect, {t_u32, r, cond, c1, c0});
            SpvBuilder::Emit(b.body, OpStore, {var_vcc, r});
            break;
        }
        case Gfx10Opcode::V_CMP_LT_U32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpULessThan, {t_bool, cond, load_op(ins.src[0]), load_op(ins.src[1])});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpSelect, {t_u32, r, cond, c1, c0});
            SpvBuilder::Emit(b.body, OpStore, {var_vcc, r});
            break;
        }
        case Gfx10Opcode::V_CMP_EQ_U32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpIEqual, {t_bool, cond, load_op(ins.src[0]), load_op(ins.src[1])});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpSelect, {t_u32, r, cond, c1, c0});
            SpvBuilder::Emit(b.body, OpStore, {var_vcc, r});
            break;
        }
        case Gfx10Opcode::V_CMP_GT_F32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpFOrdGreaterThan,
                             {t_bool, cond, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1]))});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpSelect, {t_u32, r, cond, c1, c0});
            SpvBuilder::Emit(b.body, OpStore, {var_vcc, r});
            break;
        }
        case Gfx10Opcode::S_MIN_I32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst,
                             {t_i32, r, glsl, GlslSMin, emit_i32(load_op(ins.src[0])), emit_i32(load_op(ins.src[1]))});
            store_op(ins.dst, emit_u32_from_i32(r));
            break;
        }
        case Gfx10Opcode::S_MAX_I32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst,
                             {t_i32, r, glsl, GlslSMax, emit_i32(load_op(ins.src[0])), emit_i32(load_op(ins.src[1]))});
            store_op(ins.dst, emit_u32_from_i32(r));
            break;
        }
        case Gfx10Opcode::S_CSELECT_B32: {
            const uint32_t sc = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_u32, sc, var_scc});
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpUGreaterThan, {t_bool, cond, sc, c0});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpSelect, {t_u32, r, cond, load_op(ins.src[0]), load_op(ins.src[1])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_ASHR_I32: {
            const uint32_t sh = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, sh, load_op(ins.src[1]), c31});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightArithmetic, {t_u32, r, load_op(ins.src[0]), sh});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_CMP_EQ_I32:
        case Gfx10Opcode::S_CMP_EQ_U32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpIEqual, {t_bool, cond, load_op(ins.src[0]), load_op(ins.src[1])});
            emit_flag(cond, var_scc);
            break;
        }
        case Gfx10Opcode::S_CMP_LG_I32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpINotEqual, {t_bool, cond, load_op(ins.src[0]), load_op(ins.src[1])});
            emit_flag(cond, var_scc);
            break;
        }
        case Gfx10Opcode::S_CMP_GT_I32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpSGreaterThan,
                             {t_bool, cond, emit_i32(load_op(ins.src[0])), emit_i32(load_op(ins.src[1]))});
            emit_flag(cond, var_scc);
            break;
        }
        case Gfx10Opcode::S_CMP_LT_I32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpSLessThan,
                             {t_bool, cond, emit_i32(load_op(ins.src[0])), emit_i32(load_op(ins.src[1]))});
            emit_flag(cond, var_scc);
            break;
        }
        case Gfx10Opcode::S_CMP_GT_U32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpUGreaterThan, {t_bool, cond, load_op(ins.src[0]), load_op(ins.src[1])});
            emit_flag(cond, var_scc);
            break;
        }
        case Gfx10Opcode::S_CMP_LT_U32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpULessThan, {t_bool, cond, load_op(ins.src[0]), load_op(ins.src[1])});
            emit_flag(cond, var_scc);
            break;
        }
        case Gfx10Opcode::S_CMPK_EQ_I32: {
            const uint32_t rhs = (ins.src_count >= 2) ? load_op(ins.src[1]) : const_u32(static_cast<uint32_t>(ins.imm));
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpIEqual, {t_bool, cond, load_op(ins.src[0]), rhs});
            emit_flag(cond, var_scc);
            break;
        }
        case Gfx10Opcode::S_CMPK_LT_I32: {
            const uint32_t rhs = (ins.src_count >= 2) ? load_op(ins.src[1]) : const_u32(static_cast<uint32_t>(ins.imm));
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpSLessThan, {t_bool, cond, emit_i32(load_op(ins.src[0])), emit_i32(rhs)});
            emit_flag(cond, var_scc);
            break;
        }
        case Gfx10Opcode::V_CMP_LT_F32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpFOrdLessThan,
                             {t_bool, cond, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1]))});
            emit_flag(cond, var_vcc);
            break;
        }
        case Gfx10Opcode::V_CMP_EQ_F32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpFOrdEqual,
                             {t_bool, cond, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1]))});
            emit_flag(cond, var_vcc);
            break;
        }
        case Gfx10Opcode::V_CMP_LE_F32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpFOrdLessThanEqual,
                             {t_bool, cond, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1]))});
            emit_flag(cond, var_vcc);
            break;
        }
        case Gfx10Opcode::V_CMP_GE_F32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpFOrdGreaterThanEqual,
                             {t_bool, cond, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1]))});
            emit_flag(cond, var_vcc);
            break;
        }
        case Gfx10Opcode::V_CMP_LT_I32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpSLessThan,
                             {t_bool, cond, emit_i32(load_op(ins.src[0])), emit_i32(load_op(ins.src[1]))});
            emit_flag(cond, var_vcc);
            break;
        }
        case Gfx10Opcode::V_CMP_EQ_I32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpIEqual, {t_bool, cond, load_op(ins.src[0]), load_op(ins.src[1])});
            emit_flag(cond, var_vcc);
            break;
        }
        case Gfx10Opcode::V_CMP_GT_I32: {
            const uint32_t cond = b.Id();
            SpvBuilder::Emit(b.body, OpSGreaterThan,
                             {t_bool, cond, emit_i32(load_op(ins.src[0])), emit_i32(load_op(ins.src[1]))});
            emit_flag(cond, var_vcc);
            break;
        }
        case Gfx10Opcode::V_SUBREV_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpFSub, {t_f32, f, to_f32(load_op(ins.src[1])), to_f32(load_op(ins.src[0]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_FMAC_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst,
                             {t_f32, f, glsl, GlslFma, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1])),
                              to_f32(load_op(ins.dst))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_MIN_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst,
                             {t_f32, f, glsl, GlslFMin, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_MAX_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst,
                             {t_f32, f, glsl, GlslFMax, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_MIN_I32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst,
                             {t_i32, r, glsl, GlslSMin, emit_i32(load_op(ins.src[0])), emit_i32(load_op(ins.src[1]))});
            store_op(ins.dst, emit_u32_from_i32(r));
            break;
        }
        case Gfx10Opcode::V_MAX_I32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst,
                             {t_i32, r, glsl, GlslSMax, emit_i32(load_op(ins.src[0])), emit_i32(load_op(ins.src[1]))});
            store_op(ins.dst, emit_u32_from_i32(r));
            break;
        }
        case Gfx10Opcode::V_SIN_F32: {
            const uint32_t rad = b.Id();
            SpvBuilder::Emit(b.body, OpFMul, {t_f32, rad, to_f32(load_op(ins.src[0])), cf_two_pi});
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, f, glsl, GlslSin, rad});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_COS_F32: {
            const uint32_t rad = b.Id();
            SpvBuilder::Emit(b.body, OpFMul, {t_f32, rad, to_f32(load_op(ins.src[0])), cf_two_pi});
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, f, glsl, GlslCos, rad});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_ADD3_U32: {
            const uint32_t t = b.Id();
            SpvBuilder::Emit(b.body, OpIAdd, {t_u32, t, load_op(ins.src[0]), load_op(ins.src[1])});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpIAdd, {t_u32, r, t, load_op(ins.src[2])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_LSHL_ADD_U32: {
            const uint32_t sh = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, sh, load_op(ins.src[1]), c31});
            const uint32_t shifted = b.Id();
            SpvBuilder::Emit(b.body, OpShiftLeftLogical, {t_u32, shifted, load_op(ins.src[0]), sh});
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpIAdd, {t_u32, r, shifted, load_op(ins.src[2])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_MED3_F32: {
            const uint32_t a = to_f32(load_op(ins.src[0]));
            const uint32_t x = to_f32(load_op(ins.src[1]));
            const uint32_t c = to_f32(load_op(ins.src[2]));
            const uint32_t mn = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, mn, glsl, GlslFMin, a, x});
            const uint32_t mx = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, mx, glsl, GlslFMax, a, x});
            const uint32_t t = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, t, glsl, GlslFMin, mx, c});
            const uint32_t med = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, med, glsl, GlslFMax, mn, t});
            store_op(ins.dst, to_u32(med));
            break;
        }
        case Gfx10Opcode::V_PK_FMA_F16: {
            const uint32_t va = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_v2f, va, glsl, GlslUnpackHalf2x16, load_op(ins.src[0])});
            const uint32_t vb = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_v2f, vb, glsl, GlslUnpackHalf2x16, load_op(ins.src[1])});
            const uint32_t vc = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_v2f, vc, glsl, GlslUnpackHalf2x16, load_op(ins.src[2])});
            const uint32_t prod = b.Id();
            SpvBuilder::Emit(b.body, OpFMul, {t_v2f, prod, va, vb});
            const uint32_t sum = b.Id();
            SpvBuilder::Emit(b.body, OpFAdd, {t_v2f, sum, prod, vc});
            const uint32_t pk = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_u32, pk, glsl, GlslPackHalf2x16, sum});
            store_op(ins.dst, pk);
            break;
        }
        case Gfx10Opcode::V_PK_ADD_U16: {
            const uint32_t mask16 = const_u32(0xFFFFu);
            const uint32_t c16 = const_u32(16u);
            const uint32_t a = load_op(ins.src[0]);
            const uint32_t x = load_op(ins.src[1]);
            const uint32_t alo = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, alo, a, mask16});
            const uint32_t xlo = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, xlo, x, mask16});
            const uint32_t slo = b.Id();
            SpvBuilder::Emit(b.body, OpIAdd, {t_u32, slo, alo, xlo});
            const uint32_t slo_m = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, slo_m, slo, mask16});
            const uint32_t ahi = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, ahi, a, c16});
            const uint32_t xhi = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, xhi, x, c16});
            const uint32_t shi = b.Id();
            SpvBuilder::Emit(b.body, OpIAdd, {t_u32, shi, ahi, xhi});
            const uint32_t shi_s = b.Id();
            SpvBuilder::Emit(b.body, OpShiftLeftLogical, {t_u32, shi_s, shi, c16});
            const uint32_t pk = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseOr, {t_u32, pk, slo_m, shi_s});
            store_op(ins.dst, pk);
            break;
        }
        case Gfx10Opcode::V_DOT4_I32_I8: {
            const uint32_t a = load_op(ins.src[0]);
            const uint32_t x = load_op(ins.src[1]);
            uint32_t acc = emit_i32(load_op(ins.src[2]));
            const uint32_t c24 = const_u32(24u);
            for (uint32_t k = 0; k < 4; ++k) {
                const uint32_t lsh = const_u32(24u - k * 8u);
                const uint32_t as = b.Id();
                SpvBuilder::Emit(b.body, OpShiftLeftLogical, {t_u32, as, a, lsh});
                const uint32_t ae = b.Id();
                SpvBuilder::Emit(b.body, OpShiftRightArithmetic, {t_i32, ae, emit_i32(as), c24});
                const uint32_t xs = b.Id();
                SpvBuilder::Emit(b.body, OpShiftLeftLogical, {t_u32, xs, x, lsh});
                const uint32_t xe = b.Id();
                SpvBuilder::Emit(b.body, OpShiftRightArithmetic, {t_i32, xe, emit_i32(xs), c24});
                const uint32_t pr = b.Id();
                SpvBuilder::Emit(b.body, OpIMul, {t_i32, pr, ae, xe});
                const uint32_t nx = b.Id();
                SpvBuilder::Emit(b.body, OpIAdd, {t_i32, nx, acc, pr});
                acc = nx;
            }
            store_op(ins.dst, emit_u32_from_i32(acc));
            break;
        }
        case Gfx10Opcode::V_READLANE_B32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpGroupNonUniformBroadcast,
                             {t_u32, r, c_scope_sg, load_op(ins.src[0]), load_op(ins.src[1])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_PERMLANE16_B32:
        case Gfx10Opcode::DS_SWIZZLE_B32: {
            const uint32_t mask =
                (ins.src_count >= 2) ? load_op(ins.src[1]) : const_u32(static_cast<uint32_t>(ins.imm));
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpGroupNonUniformShuffleXor, {t_u32, r, c_scope_sg, load_op(ins.src[0]), mask});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::S_LOAD_DWORDX2: {
            uint32_t sb_var = 0u;
            if (!find_var(ssbo_vars, ins.imm, "SSBO", sb_var))
                return result;
            const uint32_t base_idx = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, base_idx, load_op(ins.src[0]), c2});
            for (uint32_t k = 0; k < 2; ++k) {
                const uint32_t idx = (k == 0) ? base_idx : b.Id();
                if (k > 0) {
                    SpvBuilder::Emit(b.body, OpIAdd, {t_u32, idx, base_idx, const_u32(k)});
                }
                const uint32_t ptr = b.Id();
                SpvBuilder::Emit(b.body, OpAccessChain, {pt_sb_u32, ptr, sb_var, c0, idx});
                const uint32_t val = b.Id();
                SpvBuilder::Emit(b.body, OpLoad, {t_u32, val, ptr});
                Gfx10Operand dst_k = ins.dst;
                dst_k.value = ins.dst.value + static_cast<int32_t>(k);
                store_op(dst_k, val);
            }
            break;
        }
        case Gfx10Opcode::S_LOAD_DWORDX4:
        case Gfx10Opcode::BUFFER_LOAD_DWORDX4: {
            uint32_t sb_var = 0u;
            if (!find_var(ssbo_vars, ins.imm, "SSBO", sb_var))
                return result;
            const uint32_t base_idx = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, base_idx, load_op(ins.src[0]), c2});
            for (uint32_t k = 0; k < 4; ++k) {
                const uint32_t idx = (k == 0) ? base_idx : b.Id();
                if (k > 0) {
                    SpvBuilder::Emit(b.body, OpIAdd, {t_u32, idx, base_idx, const_u32(k)});
                }
                const uint32_t ptr = b.Id();
                SpvBuilder::Emit(b.body, OpAccessChain, {pt_sb_u32, ptr, sb_var, c0, idx});
                const uint32_t val = b.Id();
                SpvBuilder::Emit(b.body, OpLoad, {t_u32, val, ptr});
                Gfx10Operand dst_k = ins.dst;
                dst_k.value = ins.dst.value + static_cast<int32_t>(k);
                store_op(dst_k, val);
            }
            break;
        }
        case Gfx10Opcode::BUFFER_STORE_DWORDX4: {
            uint32_t sb_var = 0u;
            if (!find_var(ssbo_vars, ins.imm, "SSBO", sb_var))
                return result;
            const uint32_t base_idx = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, base_idx, load_op(ins.src[0]), c2});
            for (uint32_t k = 0; k < 4; ++k) {
                const uint32_t idx = (k == 0) ? base_idx : b.Id();
                if (k > 0) {
                    SpvBuilder::Emit(b.body, OpIAdd, {t_u32, idx, base_idx, const_u32(k)});
                }
                const uint32_t ptr = b.Id();
                SpvBuilder::Emit(b.body, OpAccessChain, {pt_sb_u32, ptr, sb_var, c0, idx});
                Gfx10Operand src_k = ins.src[1];
                src_k.value = ins.src[1].value + static_cast<int32_t>(k);
                SpvBuilder::Emit(b.body, OpStore, {ptr, load_op(src_k)});
            }
            break;
        }
        case Gfx10Opcode::IMAGE_LOAD: {
            uint32_t img_var = 0u;
            if (!find_var(storage_img_vars, ins.imm, "storage image", img_var))
                return result;
            const uint32_t img = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_storage_img, img, img_var});
            Gfx10Operand cy = ins.src[0];
            cy.value = cy.value + 1;
            const uint32_t coord = b.Id();
            SpvBuilder::Emit(b.body, OpCompositeConstruct, {t_v2u, coord, load_op(ins.src[0]), load_op(cy)});
            const uint32_t texel = b.Id();
            SpvBuilder::Emit(b.body, OpImageRead, {t_v4f, texel, img, coord});
            for (uint32_t k = 0; k < 4; ++k) {
                const uint32_t fc = b.Id();
                SpvBuilder::Emit(b.body, OpCompositeExtract, {t_f32, fc, texel, k});
                Gfx10Operand dst_k = ins.dst;
                dst_k.value = ins.dst.value + static_cast<int32_t>(k);
                store_op(dst_k, to_u32(fc));
            }
            break;
        }
        case Gfx10Opcode::IMAGE_STORE: {
            uint32_t img_var = 0u;
            if (!find_var(storage_img_vars, ins.imm, "storage image", img_var))
                return result;
            const uint32_t img = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_storage_img, img, img_var});
            Gfx10Operand cy = ins.src[0];
            cy.value = cy.value + 1;
            const uint32_t coord = b.Id();
            SpvBuilder::Emit(b.body, OpCompositeConstruct, {t_v2u, coord, load_op(ins.src[0]), load_op(cy)});
            uint32_t fcomp[4]{};
            for (uint32_t k = 0; k < 4; ++k) {
                Gfx10Operand sk = ins.src[1];
                sk.value = ins.src[1].value + static_cast<int32_t>(k);
                fcomp[k] = to_f32(load_op(sk));
            }
            const uint32_t texel = b.Id();
            SpvBuilder::Emit(b.body, OpCompositeConstruct, {t_v4f, texel, fcomp[0], fcomp[1], fcomp[2], fcomp[3]});
            SpvBuilder::Emit(b.body, OpImageWrite, {img, coord, texel});
            break;
        }
        case Gfx10Opcode::IMAGE_SAMPLE: {
            uint32_t img_var = 0u;
            uint32_t samp_var = 0u;
            if (!find_var(sampled_img_vars, ins.imm, "sampled image", img_var) ||
                !find_var(sampler_vars, ins.imm, "sampler", samp_var))
                return result;
            const uint32_t img = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_sampled_img, img, img_var});
            const uint32_t samp = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_sampler, samp, samp_var});
            const uint32_t comb = b.Id();
            SpvBuilder::Emit(b.body, OpSampledImage, {t_combined_img, comb, img, samp});
            Gfx10Operand cv = ins.src[0];
            cv.value = cv.value + 1;
            const uint32_t uv = b.Id();
            SpvBuilder::Emit(b.body, OpCompositeConstruct,
                             {t_v2f, uv, to_f32(load_op(ins.src[0])), to_f32(load_op(cv))});
            const uint32_t texel = b.Id();
            SpvBuilder::Emit(b.body, OpImageSampleExplicitLod, {t_v4f, texel, comb, uv, 0x2u /* Lod */, cf0});
            for (uint32_t k = 0; k < 4; ++k) {
                const uint32_t fc = b.Id();
                SpvBuilder::Emit(b.body, OpCompositeExtract, {t_f32, fc, texel, k});
                Gfx10Operand dst_k = ins.dst;
                dst_k.value = ins.dst.value + static_cast<int32_t>(k);
                store_op(dst_k, to_u32(fc));
            }
            break;
        }
        case Gfx10Opcode::V_ADD_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpFAdd, {t_f32, f, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_SUB_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpFSub, {t_f32, f, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_MUL_F32:
        case Gfx10Opcode::V_MUL_LEGACY_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpFMul, {t_f32, f, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_FMA_F32:
        case Gfx10Opcode::V_MAD_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst,
                             {t_f32, f, glsl, GlslFma, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1])),
                              to_f32(load_op(ins.src[2]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_RCP_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpFDiv, {t_f32, f, cf1, to_f32(load_op(ins.src[0]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_SQRT_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, f, glsl, GlslSqrt, to_f32(load_op(ins.src[0]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_RSQ_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, f, glsl, GlslInverseSqrt, to_f32(load_op(ins.src[0]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_FLOOR_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, f, glsl, GlslFloor, to_f32(load_op(ins.src[0]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_FRACT_F32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, f, glsl, GlslFract, to_f32(load_op(ins.src[0]))});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_MIN_U32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_u32, r, glsl, GlslUMin, load_op(ins.src[0]), load_op(ins.src[1])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_MAX_U32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_u32, r, glsl, GlslUMax, load_op(ins.src[0]), load_op(ins.src[1])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_CVT_F32_U32: {
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpConvertUToF, {t_f32, f, load_op(ins.src[0])});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_CVT_F32_I32: {
            const uint32_t s = b.Id();
            SpvBuilder::Emit(b.body, OpBitcast, {t_i32, s, load_op(ins.src[0])});
            const uint32_t f = b.Id();
            SpvBuilder::Emit(b.body, OpConvertSToF, {t_f32, f, s});
            store_op(ins.dst, to_u32(f));
            break;
        }
        case Gfx10Opcode::V_CVT_U32_F32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpConvertFToU, {t_u32, r, to_f32(load_op(ins.src[0]))});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_CVT_I32_F32: {
            const uint32_t s = b.Id();
            SpvBuilder::Emit(b.body, OpConvertFToS, {t_i32, s, to_f32(load_op(ins.src[0]))});
            const uint32_t u = b.Id();
            SpvBuilder::Emit(b.body, OpBitcast, {t_u32, u, s});
            store_op(ins.dst, u);
            break;
        }
        case Gfx10Opcode::V_PK_ADD_F16: {
            const uint32_t va = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_v2f, va, glsl, GlslUnpackHalf2x16, load_op(ins.src[0])});
            const uint32_t vb = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_v2f, vb, glsl, GlslUnpackHalf2x16, load_op(ins.src[1])});
            const uint32_t sum = b.Id();
            SpvBuilder::Emit(b.body, OpFAdd, {t_v2f, sum, va, vb});
            const uint32_t pk = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_u32, pk, glsl, GlslPackHalf2x16, sum});
            store_op(ins.dst, pk);
            break;
        }
        case Gfx10Opcode::V_PK_MUL_F16: {
            const uint32_t va = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_v2f, va, glsl, GlslUnpackHalf2x16, load_op(ins.src[0])});
            const uint32_t vb = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_v2f, vb, glsl, GlslUnpackHalf2x16, load_op(ins.src[1])});
            const uint32_t prod = b.Id();
            SpvBuilder::Emit(b.body, OpFMul, {t_v2f, prod, va, vb});
            const uint32_t pk = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_u32, pk, glsl, GlslPackHalf2x16, prod});
            store_op(ins.dst, pk);
            break;
        }
        case Gfx10Opcode::V_DOT2_F32_F16: {
            const uint32_t va = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_v2f, va, glsl, GlslUnpackHalf2x16, load_op(ins.src[0])});
            const uint32_t vb = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_v2f, vb, glsl, GlslUnpackHalf2x16, load_op(ins.src[1])});
            const uint32_t a0 = b.Id();
            SpvBuilder::Emit(b.body, OpCompositeExtract, {t_f32, a0, va, 0u});
            const uint32_t a1 = b.Id();
            SpvBuilder::Emit(b.body, OpCompositeExtract, {t_f32, a1, va, 1u});
            const uint32_t b0 = b.Id();
            SpvBuilder::Emit(b.body, OpCompositeExtract, {t_f32, b0, vb, 0u});
            const uint32_t b1 = b.Id();
            SpvBuilder::Emit(b.body, OpCompositeExtract, {t_f32, b1, vb, 1u});
            const uint32_t t0 = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, t0, glsl, GlslFma, a0, b0, to_f32(load_op(ins.src[2]))});
            const uint32_t t1 = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_f32, t1, glsl, GlslFma, a1, b1, t0});
            store_op(ins.dst, to_u32(t1));
            break;
        }
        case Gfx10Opcode::V_READFIRSTLANE_B32: {
            const uint32_t r = b.Id();
            SpvBuilder::Emit(b.body, OpGroupNonUniformBroadcastFirst, {t_u32, r, c_scope_sg, load_op(ins.src[0])});
            store_op(ins.dst, r);
            break;
        }
        case Gfx10Opcode::V_MBCNT_LO_U32_B32: {
            if (var_sg_lid == 0u) {
                result.error = "missing SubgroupLocalInvocationId variable";
                return result;
            }
            const uint32_t lid = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_u32, lid, var_sg_lid});
            const uint32_t cl = b.Id();
            SpvBuilder::Emit(b.body, OpExtInst, {t_u32, cl, glsl, GlslUMin, lid, c31});
            const uint32_t sh = b.Id();
            SpvBuilder::Emit(b.body, OpShiftLeftLogical, {t_u32, sh, c1, cl});
            const uint32_t low_mask = b.Id();
            SpvBuilder::Emit(b.body, OpISub, {t_u32, low_mask, sh, c1});
            const uint32_t hi_half = b.Id();
            SpvBuilder::Emit(b.body, OpUGreaterThanEqual, {t_bool, hi_half, lid, c32});
            const uint32_t mask = b.Id();
            SpvBuilder::Emit(b.body, OpSelect, {t_u32, mask, hi_half, c_all_ones, low_mask});
            const uint32_t masked = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, masked, load_op(ins.src[0]), mask});
            const uint32_t cnt = b.Id();
            SpvBuilder::Emit(b.body, OpBitCount, {t_u32, cnt, masked});
            if (ins.src_count >= 2 && ins.src[1].kind != OperandKind::None) {
                const uint32_t sum = b.Id();
                SpvBuilder::Emit(b.body, OpIAdd, {t_u32, sum, cnt, load_op(ins.src[1])});
                store_op(ins.dst, sum);
            } else {
                store_op(ins.dst, cnt);
            }
            break;
        }
        case Gfx10Opcode::S_BUFFER_LOAD_DWORD:
        case Gfx10Opcode::S_LOAD_DWORD:
        case Gfx10Opcode::BUFFER_LOAD_DWORD: {
            uint32_t sb_var = 0u;
            if (!find_var(ssbo_vars, ins.imm, "SSBO", sb_var))
                return result;
            const uint32_t idx = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, idx, load_op(ins.src[0]), c2});
            const uint32_t ptr = b.Id();
            SpvBuilder::Emit(b.body, OpAccessChain, {pt_sb_u32, ptr, sb_var, c0, idx});
            const uint32_t val = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_u32, val, ptr});
            store_op(ins.dst, val);
            break;
        }
        case Gfx10Opcode::BUFFER_STORE_DWORD: {
            uint32_t sb_var = 0u;
            if (!find_var(ssbo_vars, ins.imm, "SSBO", sb_var))
                return result;
            const uint32_t idx = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, idx, load_op(ins.src[0]), c2});
            const uint32_t ptr = b.Id();
            SpvBuilder::Emit(b.body, OpAccessChain, {pt_sb_u32, ptr, sb_var, c0, idx});
            SpvBuilder::Emit(b.body, OpStore, {ptr, load_op(ins.src[1])});
            break;
        }
        case Gfx10Opcode::BUFFER_ATOMIC_ADD: {
            uint32_t sb_var = 0u;
            if (!find_var(ssbo_vars, ins.imm, "SSBO", sb_var))
                return result;
            const uint32_t idx = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, idx, load_op(ins.src[0]), c2});
            const uint32_t ptr = b.Id();
            SpvBuilder::Emit(b.body, OpAccessChain, {pt_sb_u32, ptr, sb_var, c0, idx});
            const uint32_t prev = b.Id();
            SpvBuilder::Emit(b.body, OpAtomicIAdd, {t_u32, prev, ptr, c_scope_dev, c_sem_none, load_op(ins.src[1])});
            store_op(ins.dst, prev);
            break;
        }
        case Gfx10Opcode::DS_WRITE_B32: {
            if (lds_var == 0u) {
                result.error = "missing LDS workgroup variable";
                return result;
            }
            const uint32_t raw_idx = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, raw_idx, load_op(ins.src[0]), c2});
            const uint32_t idx = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, idx, raw_idx, c_lds_mask});
            const uint32_t ptr = b.Id();
            SpvBuilder::Emit(b.body, OpAccessChain, {pt_wg_u32, ptr, lds_var, idx});
            SpvBuilder::Emit(b.body, OpStore, {ptr, load_op(ins.src[1])});
            break;
        }
        case Gfx10Opcode::DS_READ_B32: {
            if (lds_var == 0u) {
                result.error = "missing LDS workgroup variable";
                return result;
            }
            const uint32_t raw_idx = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, raw_idx, load_op(ins.src[0]), c2});
            const uint32_t idx = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, idx, raw_idx, c_lds_mask});
            const uint32_t ptr = b.Id();
            SpvBuilder::Emit(b.body, OpAccessChain, {pt_wg_u32, ptr, lds_var, idx});
            const uint32_t val = b.Id();
            SpvBuilder::Emit(b.body, OpLoad, {t_u32, val, ptr});
            store_op(ins.dst, val);
            break;
        }
        case Gfx10Opcode::DS_ADD_U32: {
            if (lds_var == 0u) {
                result.error = "missing LDS workgroup variable";
                return result;
            }
            const uint32_t raw_idx = b.Id();
            SpvBuilder::Emit(b.body, OpShiftRightLogical, {t_u32, raw_idx, load_op(ins.src[0]), c2});
            const uint32_t idx = b.Id();
            SpvBuilder::Emit(b.body, OpBitwiseAnd, {t_u32, idx, raw_idx, c_lds_mask});
            const uint32_t ptr = b.Id();
            SpvBuilder::Emit(b.body, OpAccessChain, {pt_wg_u32, ptr, lds_var, idx});
            const uint32_t prev = b.Id();
            SpvBuilder::Emit(b.body, OpAtomicIAdd, {t_u32, prev, ptr, c_scope_wg, c_sem_none, load_op(ins.src[1])});
            store_op(ins.dst, prev);
            break;
        }
        case Gfx10Opcode::EXP_POS0:
            if (mod.stage == ShaderStage::Vertex) {
                const uint32_t vec = b.Id();
                SpvBuilder::Emit(b.body, OpCompositeConstruct,
                                 {t_v4f, vec, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1])),
                                  to_f32(load_op(ins.src[2])), to_f32(load_op(ins.src[3]))});
                SpvBuilder::Emit(b.body, OpStore, {var_pos, vec});
            }
            break;
        case Gfx10Opcode::EXP_PARAM0:
            if (mod.stage == ShaderStage::Vertex) {
                const uint32_t vec = b.Id();
                SpvBuilder::Emit(b.body, OpCompositeConstruct,
                                 {t_v4f, vec, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1])),
                                  to_f32(load_op(ins.src[2])), to_f32(load_op(ins.src[3]))});
                SpvBuilder::Emit(b.body, OpStore, {var_param0_out, vec});
            }
            break;
        case Gfx10Opcode::EXP_PARAM1:
            if (mod.stage == ShaderStage::Vertex && var_param1_out != 0) {
                const uint32_t vec = b.Id();
                SpvBuilder::Emit(b.body, OpCompositeConstruct,
                                 {t_v4f, vec, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1])),
                                  to_f32(load_op(ins.src[2])), to_f32(load_op(ins.src[3]))});
                SpvBuilder::Emit(b.body, OpStore, {var_param1_out, vec});
            }
            break;
        case Gfx10Opcode::EXP_MRT0:
            if (mod.stage == ShaderStage::Pixel) {
                const uint32_t vec = b.Id();
                SpvBuilder::Emit(b.body, OpCompositeConstruct,
                                 {t_v4f, vec, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1])),
                                  to_f32(load_op(ins.src[2])), to_f32(load_op(ins.src[3]))});
                SpvBuilder::Emit(b.body, OpStore, {var_mrt0, vec});
            }
            break;
        case Gfx10Opcode::EXP_MRT1:
            if (mod.stage == ShaderStage::Pixel && var_mrt1 != 0) {
                const uint32_t vec = b.Id();
                SpvBuilder::Emit(b.body, OpCompositeConstruct,
                                 {t_v4f, vec, to_f32(load_op(ins.src[0])), to_f32(load_op(ins.src[1])),
                                  to_f32(load_op(ins.src[2])), to_f32(load_op(ins.src[3]))});
                SpvBuilder::Emit(b.body, OpStore, {var_mrt1, vec});
            }
            break;
        case Gfx10Opcode::EXP_MRTZ:
            if (mod.stage == ShaderStage::Pixel && var_frag_depth != 0) {
                SpvBuilder::Emit(b.body, OpStore, {var_frag_depth, to_f32(load_op(ins.src[0]))});
            }
            break;
        default:
            break;
        }
    }

    if (!open_loops.empty()) {
        result.error = "unclosed loop region";
        return result;
    }

    while (!open_merges.empty()) {
        const uint32_t m_lbl = open_merges.back().second;
        open_merges.pop_back();
        SpvBuilder::Emit(b.body, OpBranch, {m_lbl});
        SpvBuilder::Emit(b.body, OpLabel, {m_lbl});
    }

    SpvBuilder::Emit(b.body, OpReturn, {});
    SpvBuilder::Emit(b.body, OpFunctionEnd, {});

    result.spirv_words = b.Finalize();
    const auto t1 = clock::now();
    result.compile_ms = std::chrono::duration<double, std::milli>(t1 - t0).count();
    result.ok = true;
    return result;
}

std::vector<uint32_t> DirectSpirvEmitter::EmitMeshShaderTriangleExt() {
    SpvBuilder b;
    b.AddCap(CapMeshShadingEXT);
    b.AddExt("SPV_EXT_mesh_shader");
    SpvBuilder::Emit(b.mem_model, OpMemoryModel, {0u, 1u});

    const uint32_t t_void = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVoid, {t_void});
    const uint32_t t_u32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeInt, {t_u32, 32, 0});
    const uint32_t t_f32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeFloat, {t_f32, 32});
    const uint32_t t_v3u = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVector, {t_v3u, t_u32, 3});
    const uint32_t t_v4f = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVector, {t_v4f, t_f32, 4});
    const uint32_t c0 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c0, 0u});
    const uint32_t c1 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c1, 1u});
    const uint32_t c2 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c2, 2u});
    const uint32_t c3 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c3, 3u});
    const uint32_t cf0 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_f32, cf0, 0u});
    const uint32_t cf1 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_f32, cf1, 0x3F800000u});

    const uint32_t t_pos_arr = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeArray, {t_pos_arr, t_v4f, c3});
    const uint32_t pt_out_pos_arr = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_out_pos_arr, SC_Output, t_pos_arr});
    const uint32_t pt_out_v4f = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_out_v4f, SC_Output, t_v4f});
    const uint32_t t_idx_arr = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeArray, {t_idx_arr, t_v3u, c1});
    const uint32_t pt_out_idx_arr = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_out_idx_arr, SC_Output, t_idx_arr});
    const uint32_t pt_out_v3u = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_out_v3u, SC_Output, t_v3u});

    const uint32_t var_pos = b.Id();
    SpvBuilder::Emit(b.types_consts, OpVariable, {pt_out_pos_arr, var_pos, SC_Output});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_pos, DecBuiltIn, BuiltInPosition});
    const uint32_t var_idx = b.Id();
    SpvBuilder::Emit(b.types_consts, OpVariable, {pt_out_idx_arr, var_idx, SC_Output});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_idx, DecBuiltIn, BuiltInPrimitiveTriangleIndicesEXT});

    const uint32_t t_fn = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeFunction, {t_fn, t_void});
    const uint32_t fn_id = b.Id();
    b.SetEntryPoint(ExecModelMeshEXT, fn_id, "main", {var_pos, var_idx});
    SpvBuilder::Emit(b.exec_modes, OpExecutionMode, {fn_id, ExecModeLocalSize, 1u, 1u, 1u});
    SpvBuilder::Emit(b.exec_modes, OpExecutionMode, {fn_id, ExecModeOutputVertices, 3u});
    SpvBuilder::Emit(b.exec_modes, OpExecutionMode, {fn_id, ExecModeOutputPrimitivesEXT, 1u});
    SpvBuilder::Emit(b.exec_modes, OpExecutionMode, {fn_id, ExecModeOutputTrianglesEXT});

    SpvBuilder::Emit(b.body, OpFunction, {t_void, fn_id, 0u, t_fn});
    SpvBuilder::Emit(b.body, OpLabel, {b.Id()});
    SpvBuilder::Emit(b.body, OpSetMeshOutputsEXT, {c3, c1});
    const uint32_t v0 = b.Id();
    SpvBuilder::Emit(b.body, OpCompositeConstruct, {t_v4f, v0, cf0, cf0, cf0, cf1});
    for (uint32_t i = 0; i < 3; ++i) {
        const uint32_t ci = (i == 0) ? c0 : (i == 1) ? c1 : c2;
        const uint32_t p = b.Id();
        SpvBuilder::Emit(b.body, OpAccessChain, {pt_out_v4f, p, var_pos, ci});
        SpvBuilder::Emit(b.body, OpStore, {p, v0});
    }
    const uint32_t tri = b.Id();
    SpvBuilder::Emit(b.body, OpCompositeConstruct, {t_v3u, tri, c0, c1, c2});
    const uint32_t pi = b.Id();
    SpvBuilder::Emit(b.body, OpAccessChain, {pt_out_v3u, pi, var_idx, c0});
    SpvBuilder::Emit(b.body, OpStore, {pi, tri});
    SpvBuilder::Emit(b.body, OpReturn, {});
    SpvBuilder::Emit(b.body, OpFunctionEnd, {});
    return b.Finalize();
}

std::vector<uint32_t> DirectSpirvEmitter::EmitVrsTier2VertexShader() {
    SpvBuilder b;
    b.AddCap(CapShader);
    b.AddCap(CapFragmentShadingRateKHR);
    b.AddExt("SPV_KHR_fragment_shading_rate");
    SpvBuilder::Emit(b.mem_model, OpMemoryModel, {0u, 1u});

    const uint32_t t_void = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVoid, {t_void});
    const uint32_t t_u32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeInt, {t_u32, 32, 0});
    const uint32_t t_f32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeFloat, {t_f32, 32});
    const uint32_t t_v4f = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVector, {t_v4f, t_f32, 4});
    const uint32_t pt_out_v4f = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_out_v4f, SC_Output, t_v4f});
    const uint32_t pt_out_u32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_out_u32, SC_Output, t_u32});
    const uint32_t cf0 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_f32, cf0, 0u});
    const uint32_t cf1 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_f32, cf1, 0x3F800000u});
    const uint32_t c_rate_2x2 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c_rate_2x2, 5u /* 2x2 rate */});

    const uint32_t var_pos = b.Id();
    SpvBuilder::Emit(b.types_consts, OpVariable, {pt_out_v4f, var_pos, SC_Output});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_pos, DecBuiltIn, BuiltInPosition});
    const uint32_t var_rate = b.Id();
    SpvBuilder::Emit(b.types_consts, OpVariable, {pt_out_u32, var_rate, SC_Output});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_rate, DecBuiltIn, BuiltInPrimitiveShadingRateKHR});

    const uint32_t t_fn = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeFunction, {t_fn, t_void});
    const uint32_t fn_id = b.Id();
    b.SetEntryPoint(ExecModelVertex, fn_id, "main", {var_pos, var_rate});
    SpvBuilder::Emit(b.body, OpFunction, {t_void, fn_id, 0u, t_fn});
    SpvBuilder::Emit(b.body, OpLabel, {b.Id()});
    const uint32_t pos = b.Id();
    SpvBuilder::Emit(b.body, OpCompositeConstruct, {t_v4f, pos, cf0, cf0, cf0, cf1});
    SpvBuilder::Emit(b.body, OpStore, {var_pos, pos});
    SpvBuilder::Emit(b.body, OpStore, {var_rate, c_rate_2x2});
    SpvBuilder::Emit(b.body, OpReturn, {});
    SpvBuilder::Emit(b.body, OpFunctionEnd, {});
    return b.Finalize();
}

std::vector<uint32_t> DirectSpirvEmitter::EmitSamplerFeedbackCompute(uint32_t mip_candidate) {
    SpvBuilder b;
    b.AddCap(CapShader);
    SpvBuilder::Emit(b.mem_model, OpMemoryModel, {0u, 1u});

    const uint32_t t_void = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVoid, {t_void});
    const uint32_t t_u32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeInt, {t_u32, 32, 0});
    const uint32_t t_v3u = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVector, {t_v3u, t_u32, 3});
    const uint32_t t_rtarr = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeRuntimeArray, {t_rtarr, t_u32});
    SpvBuilder::Emit(b.decorations, OpDecorate, {t_rtarr, DecArrayStride, 4u});
    const uint32_t t_sb = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeStruct, {t_sb, t_rtarr});
    SpvBuilder::Emit(b.decorations, OpDecorate, {t_sb, DecBlock});
    SpvBuilder::Emit(b.decorations, OpMemberDecorate, {t_sb, 0u, DecOffset, 0u});
    const uint32_t pt_sb = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_sb, SC_StorageBuffer, t_sb});
    const uint32_t pt_sb_u32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_sb_u32, SC_StorageBuffer, t_u32});
    const uint32_t pt_in_v3u = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_in_v3u, SC_Input, t_v3u});

    const uint32_t c0 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c0, 0u});
    const uint32_t c_dev = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c_dev, 1u});
    const uint32_t c_mip = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c_mip, mip_candidate});

    const uint32_t var_fb = b.Id();
    SpvBuilder::Emit(b.types_consts, OpVariable, {pt_sb, var_fb, SC_StorageBuffer});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_fb, DecDescriptorSet, 0u});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_fb, DecBinding, 0u});
    const uint32_t var_gid = b.Id();
    SpvBuilder::Emit(b.types_consts, OpVariable, {pt_in_v3u, var_gid, SC_Input});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_gid, DecBuiltIn, BuiltInGlobalInvocationId});

    const uint32_t t_fn = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeFunction, {t_fn, t_void});
    const uint32_t fn_id = b.Id();
    b.SetEntryPoint(ExecModelGLCompute, fn_id, "main", {var_fb, var_gid});
    SpvBuilder::Emit(b.exec_modes, OpExecutionMode, {fn_id, ExecModeLocalSize, 1u, 1u, 1u});

    SpvBuilder::Emit(b.body, OpFunction, {t_void, fn_id, 0u, t_fn});
    SpvBuilder::Emit(b.body, OpLabel, {b.Id()});
    const uint32_t gid = b.Id();
    SpvBuilder::Emit(b.body, OpLoad, {t_v3u, gid, var_gid});
    const uint32_t idx = b.Id();
    SpvBuilder::Emit(b.body, OpCompositeExtract, {t_u32, idx, gid, 0u});
    const uint32_t ptr = b.Id();
    SpvBuilder::Emit(b.body, OpAccessChain, {pt_sb_u32, ptr, var_fb, c0, idx});
    const uint32_t prev = b.Id();
    SpvBuilder::Emit(b.body, OpAtomicUMin, {t_u32, prev, ptr, c_dev, c0, c_mip});
    (void)prev;
    SpvBuilder::Emit(b.body, OpReturn, {});
    SpvBuilder::Emit(b.body, OpFunctionEnd, {});
    return b.Finalize();
}

std::vector<uint32_t> DirectSpirvEmitter::EmitRayQueryIntersectCompute() {
    SpvBuilder b;
    b.AddCap(CapShader);
    b.AddCap(CapRayQueryKHR);
    b.AddExt("SPV_KHR_ray_query");
    SpvBuilder::Emit(b.mem_model, OpMemoryModel, {0u, 1u});

    const uint32_t t_void = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVoid, {t_void});
    const uint32_t t_bool = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeBool, {t_bool});
    const uint32_t t_u32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeInt, {t_u32, 32, 0});
    const uint32_t t_f32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeFloat, {t_f32, 32});
    const uint32_t t_v3f = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeVector, {t_v3f, t_f32, 3});
    const uint32_t t_as = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeAccelerationStructureKHR, {t_as});
    const uint32_t t_rq = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeRayQueryKHR, {t_rq});
    const uint32_t pt_as = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_as, SC_UniformConstant, t_as});
    const uint32_t pt_rq = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_rq, SC_Function, t_rq});

    const uint32_t t_rtarr = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeRuntimeArray, {t_rtarr, t_u32});
    SpvBuilder::Emit(b.decorations, OpDecorate, {t_rtarr, DecArrayStride, 4u});
    const uint32_t t_sb = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeStruct, {t_sb, t_rtarr});
    SpvBuilder::Emit(b.decorations, OpDecorate, {t_sb, DecBlock});
    SpvBuilder::Emit(b.decorations, OpMemberDecorate, {t_sb, 0u, DecOffset, 0u});
    const uint32_t pt_sb = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_sb, SC_StorageBuffer, t_sb});
    const uint32_t pt_sb_u32 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypePointer, {pt_sb_u32, SC_StorageBuffer, t_u32});

    const uint32_t c0 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c0, 0u});
    const uint32_t c_mask = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c_mask, 0xFFu});
    const uint32_t c_commit = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_u32, c_commit, 1u});
    const uint32_t cf0 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_f32, cf0, 0u});
    const uint32_t cf1 = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_f32, cf1, 0x3F800000u});
    const uint32_t cf_max = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstant, {t_f32, cf_max, 0x447A0000u /* 1000.0f */});
    const uint32_t c_orig = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstantComposite, {t_v3f, c_orig, cf0, cf0, cf0});
    const uint32_t c_dir = b.Id();
    SpvBuilder::Emit(b.types_consts, OpConstantComposite, {t_v3f, c_dir, cf0, cf0, cf1});

    const uint32_t var_as = b.Id();
    SpvBuilder::Emit(b.types_consts, OpVariable, {pt_as, var_as, SC_UniformConstant});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_as, DecDescriptorSet, 0u});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_as, DecBinding, 0u});
    const uint32_t var_out = b.Id();
    SpvBuilder::Emit(b.types_consts, OpVariable, {pt_sb, var_out, SC_StorageBuffer});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_out, DecDescriptorSet, 0u});
    SpvBuilder::Emit(b.decorations, OpDecorate, {var_out, DecBinding, 1u});

    const uint32_t t_fn = b.Id();
    SpvBuilder::Emit(b.types_consts, OpTypeFunction, {t_fn, t_void});
    const uint32_t fn_id = b.Id();
    b.SetEntryPoint(ExecModelGLCompute, fn_id, "main", {var_as, var_out});
    SpvBuilder::Emit(b.exec_modes, OpExecutionMode, {fn_id, ExecModeLocalSize, 1u, 1u, 1u});

    SpvBuilder::Emit(b.body, OpFunction, {t_void, fn_id, 0u, t_fn});
    SpvBuilder::Emit(b.body, OpLabel, {b.Id()});
    const uint32_t rq = b.Id();
    SpvBuilder::Emit(b.body, OpVariable, {pt_rq, rq, SC_Function});
    const uint32_t as_val = b.Id();
    SpvBuilder::Emit(b.body, OpLoad, {t_as, as_val, var_as});
    SpvBuilder::Emit(b.body, OpRayQueryInitializeKHR, {rq, as_val, c0, c_mask, c_orig, cf0, c_dir, cf_max});
    const uint32_t proc = b.Id();
    SpvBuilder::Emit(b.body, OpRayQueryProceedKHR, {t_bool, proc, rq});
    (void)proc;
    const uint32_t hit_type = b.Id();
    SpvBuilder::Emit(b.body, OpRayQueryGetIntersectionTypeKHR, {t_u32, hit_type, rq, c_commit});
    const uint32_t ptr = b.Id();
    SpvBuilder::Emit(b.body, OpAccessChain, {pt_sb_u32, ptr, var_out, c0, c0});
    SpvBuilder::Emit(b.body, OpStore, {ptr, hit_type});
    SpvBuilder::Emit(b.body, OpReturn, {});
    SpvBuilder::Emit(b.body, OpFunctionEnd, {});
    return b.Finalize();
}

} // namespace krait::shader
