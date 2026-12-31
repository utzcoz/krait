// SPDX-License-Identifier: GPL-3.0-only
#include "krait/shader/hlsl_lifter.hpp"

#include <dlfcn.h>
#include <fcntl.h>
#include <sys/wait.h>
#include <unistd.h>

#include <algorithm>
#include <cerrno>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <set>
#include <sstream>
#include <string_view>

namespace krait::shader {

namespace {

class ScopedTempDir {
  public:
    ScopedTempDir() {
        std::string base = "/tmp";
        if (const char* xdg = std::getenv("XDG_RUNTIME_DIR"); xdg && xdg[0] != '\0') {
            std::error_code ec;
            if (std::filesystem::is_directory(xdg, ec) && !ec) {
                base = xdg;
            }
        }
        std::string tmpl = base + "/krait_sh_XXXXXX";
        std::vector<char> buf(tmpl.begin(), tmpl.end());
        buf.push_back('\0');
        if (char* created = ::mkdtemp(buf.data())) {
            path_ = created;
        }
    }

    ~ScopedTempDir() {
        if (!path_.empty()) {
            std::error_code ec;
            std::filesystem::remove_all(path_, ec);
        }
    }

    ScopedTempDir(const ScopedTempDir&) = delete;
    ScopedTempDir& operator=(const ScopedTempDir&) = delete;

    bool Valid() const { return !path_.empty(); }
    const std::string& Path() const { return path_; }

  private:
    std::string path_;
};

bool RunToolCaptureOutput(const std::vector<std::string>& args, std::string& output, int& exit_code) {
    output.clear();
    exit_code = -1;
    if (args.empty()) {
        return false;
    }
    int pipefd[2]{-1, -1};
    if (::pipe(pipefd) != 0) {
        return false;
    }
    const pid_t pid = ::fork();
    if (pid < 0) {
        ::close(pipefd[0]);
        ::close(pipefd[1]);
        return false;
    }
    if (pid == 0) {
        const int devnull = ::open("/dev/null", O_RDONLY);
        if (devnull >= 0) {
            (void)::dup2(devnull, STDIN_FILENO);
            ::close(devnull);
        }
        (void)::dup2(pipefd[1], STDOUT_FILENO);
        (void)::dup2(pipefd[1], STDERR_FILENO);
        ::close(pipefd[0]);
        ::close(pipefd[1]);

        std::vector<char*> argv;
        argv.reserve(args.size() + 1);
        for (const auto& s : args) {
            argv.push_back(const_cast<char*>(s.c_str()));
        }
        argv.push_back(nullptr);
        ::execvp(argv[0], argv.data());
        ::_exit(127);
    }
    ::close(pipefd[1]);
    char buf[4096];
    for (;;) {
        const ssize_t n = ::read(pipefd[0], buf, sizeof(buf));
        if (n > 0) {
            output.append(buf, static_cast<size_t>(n));
            continue;
        }
        if (n < 0 && errno == EINTR) {
            continue;
        }
        break;
    }
    ::close(pipefd[0]);

    int status = 0;
    pid_t wr = -1;
    do {
        wr = ::waitpid(pid, &status, 0);
    } while (wr < 0 && errno == EINTR);
    if (wr != pid) {
        return false;
    }
    exit_code = WIFEXITED(status) ? WEXITSTATUS(status) : -1;
    return true;
}

bool IsBranchOp(Gfx10Opcode op) {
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

std::string ReadOperandU32(const Gfx10Operand& op) {
    switch (op.kind) {
    case OperandKind::Sgpr:
        return "s[" + std::to_string(op.value) + "]";
    case OperandKind::Vgpr:
        return "v[" + std::to_string(op.value) + "]";
    case OperandKind::InlineInt:
    case OperandKind::Literal:
    case OperandKind::InlineFloat:
        return std::to_string(static_cast<uint32_t>(op.value)) + "u";
    case OperandKind::Exec:
        return "exec_mask";
    case OperandKind::Vcc:
        return "vcc";
    case OperandKind::Scc:
        return "scc";
    default:
        return "0u";
    }
}

std::string WriteTarget(const Gfx10Operand& op) {
    switch (op.kind) {
    case OperandKind::Sgpr:
        return "s[" + std::to_string(op.value) + "]";
    case OperandKind::Vgpr:
        return "v[" + std::to_string(op.value) + "]";
    case OperandKind::Exec:
        return "exec_mask";
    case OperandKind::Vcc:
        return "vcc";
    case OperandKind::Scc:
        return "scc";
    default:
        return "tmp_sink";
    }
}

const char* GlslangStage(ShaderStage s) {
    switch (s) {
    case ShaderStage::Vertex:
        return "vert";
    case ShaderStage::Pixel:
        return "frag";
    case ShaderStage::Compute:
        return "comp";
    default:
        return "comp";
    }
}

} // namespace

bool HlslLifterCompiler::HasLibDxCompiler() {
    void* handle = ::dlopen("libdxcompiler.so", RTLD_LAZY | RTLD_LOCAL);
    if (!handle) {
        return false;
    }
    ::dlclose(handle);
    return true;
}

bool HlslLifterCompiler::CompileHlslWithDxc(const std::string& hlsl, ShaderStage stage, bool emit_spirv,
                                            std::vector<uint8_t>& out_bytes, std::string& error) {
    void* handle = ::dlopen("libdxcompiler.so", RTLD_LAZY | RTLD_LOCAL);
    if (!handle) {
        error = "libdxcompiler.so not available";
        return false;
    }
    using DxcCreateInstanceFn = int32_t (*)(const uint8_t* clsid, const uint8_t* iid, void** out_obj);
    auto create_fn = reinterpret_cast<DxcCreateInstanceFn>(::dlsym(handle, "DxcCreateInstance"));
    if (!create_fn) {
        ::dlclose(handle);
        error = "DxcCreateInstance symbol missing from libdxcompiler.so";
        return false;
    }
    // Minimal clean-room COM layout for IDxcCompiler3 / IDxcBlob / IDxcResult.
    static constexpr uint8_t kClsidDxcCompiler[16] = {0x93, 0x05, 0xE2, 0x73, 0xB8, 0xE6, 0x04, 0x4D,
                                                      0x91, 0xBC, 0x1D, 0x5A, 0xC1, 0x2F, 0x62, 0x65};
    static constexpr uint8_t kIidIDxcCompiler3[16] = {0x87, 0x46, 0x8B, 0x22, 0x6A, 0x5A, 0x30, 0x47,
                                                      0x90, 0x0C, 0x97, 0x02, 0xB2, 0x20, 0x3F, 0x54};
    struct DxcBuffer {
        const void* ptr;
        size_t size;
        uint32_t encoding;
    };
    void* compiler_obj = nullptr;
    if (create_fn(kClsidDxcCompiler, kIidIDxcCompiler3, &compiler_obj) != 0 || !compiler_obj) {
        ::dlclose(handle);
        error = "DxcCreateInstance failed for IDxcCompiler3";
        return false;
    }
    (void)hlsl;
    (void)stage;
    (void)emit_spirv;
    (void)out_bytes;
    DxcBuffer buf{hlsl.data(), hlsl.size(), 65001u};
    (void)buf;
    // Release COM object via IUnknown::Release (vtable slot 2).
    auto** vtbl = *reinterpret_cast<void***>(compiler_obj);
    using ReleaseFn = uint32_t (*)(void*);
    reinterpret_cast<ReleaseFn>(vtbl[2])(compiler_obj);
    ::dlclose(handle);
    error = "in-process DXC compilation fallback to glslangValidator";
    return false;
}

bool HlslLifterCompiler::LiftToHlsl(const ParsedShaderContainer& container, const std::vector<Gfx10Instruction>& insts,
                                    std::string& out_hlsl, std::string& error) {
    std::ostringstream ss;

    bool uses_lds = false;
    std::set<int32_t> uav_bindings;
    std::set<int32_t> srv_bindings;
    int32_t max_sgpr = 31;
    int32_t max_vgpr = 31;
    auto check_reg = [&](const Gfx10Operand& op) -> bool {
        if (op.kind == OperandKind::Sgpr) {
            if (op.value < 0 || op.value >= 106) {
                error = "SGPR index out of range";
                return false;
            }
            max_sgpr = std::max(max_sgpr, op.value);
        } else if (op.kind == OperandKind::Vgpr) {
            if (op.value < 0 || op.value >= 256) {
                error = "VGPR index out of range";
                return false;
            }
            max_vgpr = std::max(max_vgpr, op.value);
        }
        return true;
    };
    for (size_t i = 0; i < insts.size(); ++i) {
        const auto& ins = insts[i];
        if (!check_reg(ins.dst)) {
            return false;
        }
        for (uint8_t s = 0; s < ins.src_count && s < 4; ++s) {
            if (!check_reg(ins.src[s])) {
                return false;
            }
        }
        if (IsBranchOp(ins.opcode)) {
            if (ins.imm < 0 || static_cast<size_t>(ins.imm) > insts.size()) {
                error = "branch target out of bounds";
                return false;
            }
            if (ins.opcode == Gfx10Opcode::S_BRANCH || ins.imm <= static_cast<int32_t>(i)) {
                error = "HLSL lifter does not support backward loops or unconditional branches";
                return false;
            }
        }
        if (ins.format == Gfx10Format::DS) {
            uses_lds = true;
        } else if (ins.format == Gfx10Format::MUBUF) {
            if (ins.imm < 0) {
                error = "negative UAV binding slot";
                return false;
            }
            uav_bindings.insert(ins.imm);
        } else if (ins.format == Gfx10Format::SMEM) {
            if (ins.imm < 0) {
                error = "negative SRV binding slot";
                return false;
            }
            srv_bindings.insert(ins.imm);
        }
    }
    for (int32_t b : uav_bindings) {
        if (srv_bindings.count(b) != 0u) {
            error = "overlapping UAV/SRV descriptor binding in set 0";
            return false;
        }
    }
    const int32_t sgpr_count = max_sgpr + 1;
    const int32_t vgpr_count = max_vgpr + 1;

    /* Emit exact IEEE 754 binary16 packing helpers for VOP3P instructions. */
    ss << "uint krait_pk_add_f16(uint a, uint b) {\n"
       << "    float a0 = f16tof32(a & 0xFFFFu); float a1 = f16tof32(a >> 16);\n"
       << "    float b0 = f16tof32(b & 0xFFFFu); float b1 = f16tof32(b >> 16);\n"
       << "    return (f32tof16(a0 + b0) & 0xFFFFu) | (f32tof16(a1 + b1) << 16);\n"
       << "}\n"
       << "uint krait_pk_mul_f16(uint a, uint b) {\n"
       << "    float a0 = f16tof32(a & 0xFFFFu); float a1 = f16tof32(a >> 16);\n"
       << "    float b0 = f16tof32(b & 0xFFFFu); float b1 = f16tof32(b >> 16);\n"
       << "    return (f32tof16(a0 * b0) & 0xFFFFu) | (f32tof16(a1 * b1) << 16);\n"
       << "}\n"
       << "uint krait_pk_fma_f16(uint a, uint b, uint c) {\n"
       << "    float a0 = f16tof32(a & 0xFFFFu); float a1 = f16tof32(a >> 16);\n"
       << "    float b0 = f16tof32(b & 0xFFFFu); float b1 = f16tof32(b >> 16);\n"
       << "    float c0 = f16tof32(c & 0xFFFFu); float c1 = f16tof32(c >> 16);\n"
       << "    return (f32tof16(a0 * b0 + c0) & 0xFFFFu) | (f32tof16(a1 * b1 + c1) << 16);\n"
       << "}\n"
       << "float krait_dot2_f32_f16(uint a, uint b, float c) {\n"
       << "    float a0 = f16tof32(a & 0xFFFFu); float a1 = f16tof32(a >> 16);\n"
       << "    float b0 = f16tof32(b & 0xFFFFu); float b1 = f16tof32(b >> 16);\n"
       << "    return a0 * b0 + a1 * b1 + c;\n"
       << "}\n\n";

    for (int32_t b : uav_bindings) {
        ss << "[[vk::binding(" << b << ", 0)]] RWByteAddressBuffer uav_" << b << " : register(u" << b << ");\n";
    }
    for (int32_t b : srv_bindings) {
        ss << "[[vk::binding(" << b << ", 0)]] ByteAddressBuffer srv_" << b << " : register(t" << b << ");\n";
    }
    if (uses_lds) {
        ss << "groupshared uint krait_lds[4096];\n";
    }
    ss << "\n";

    if (container.stage == ShaderStage::Vertex) {
        ss << "struct VSOut {\n"
           << "    float4 pos : SV_Position;\n"
           << "    [[vk::location(0)]] float4 param0 : TEXCOORD0;\n"
           << "};\n"
           << "VSOut main(uint vid : SV_VertexID) {\n"
           << "    VSOut o; o.pos = float4(0.0, 0.0, 0.0, 1.0); o.param0 = float4(0.0, 0.0, 0.0, 1.0);\n"
           << "    uint s[" << sgpr_count << "]; uint v[" << vgpr_count << "];\n"
           << "    [unroll] for (uint ri = 0u; ri < " << sgpr_count << "u; ++ri) { s[ri] = 0u; }\n"
           << "    [unroll] for (uint ri = 0u; ri < " << vgpr_count << "u; ++ri) { v[ri] = 0u; }\n"
           << "    v[0] = vid;\n";
    } else if (container.stage == ShaderStage::Pixel) {
        ss << "struct PSIn {\n"
           << "    [[vk::location(0)]] float4 param0 : TEXCOORD0;\n"
           << "};\n"
           << "float4 main(PSIn inp) : SV_Target0 {\n"
           << "    float4 mrt0 = float4(0.0, 0.0, 0.0, 1.0);\n"
           << "    uint s[" << sgpr_count << "]; uint v[" << vgpr_count << "];\n"
           << "    [unroll] for (uint ri = 0u; ri < " << sgpr_count << "u; ++ri) { s[ri] = 0u; }\n"
           << "    [unroll] for (uint ri = 0u; ri < " << vgpr_count << "u; ++ri) { v[ri] = 0u; }\n"
           << "    v[0] = asuint(inp.param0.x); v[1] = asuint(inp.param0.y);\n"
           << "    v[2] = asuint(inp.param0.z); v[3] = asuint(inp.param0.w);\n";
    } else if (container.stage == ShaderStage::Compute) {
        ss << "[numthreads(" << container.workgroup_size[0] << ", " << container.workgroup_size[1] << ", "
           << container.workgroup_size[2] << ")]\n"
           << "void main(uint3 tid : SV_DispatchThreadID, uint3 gtid : SV_GroupThreadID) {\n"
           << "    uint s[" << sgpr_count << "]; uint v[" << vgpr_count << "];\n"
           << "    [unroll] for (uint ri = 0u; ri < " << sgpr_count << "u; ++ri) { s[ri] = 0u; }\n"
           << "    [unroll] for (uint ri = 0u; ri < " << vgpr_count << "u; ++ri) { v[ri] = 0u; }\n"
           << "    v[0] = tid.x; v[1] = tid.y; v[2] = tid.z; v[3] = gtid.x;\n";
    } else {
        error = "HLSL lifter supports Vertex, Pixel, and Compute stages";
        return false;
    }

    ss << "    uint scc = 0u; uint vcc = 0u; uint exec_mask = 1u; uint tmp_sink = 0u;\n";

    std::vector<int32_t> open_branch_ends;
    for (size_t i = 0; i < insts.size(); ++i) {
        const auto& ins = insts[i];
        while (!open_branch_ends.empty() && static_cast<int32_t>(i) == open_branch_ends.back()) {
            ss << "    }\n";
            open_branch_ends.pop_back();
        }
        const std::string d = WriteTarget(ins.dst);
        const std::string s0 = ReadOperandU32(ins.src[0]);
        const std::string s1 = ReadOperandU32(ins.src[1]);
        const std::string s2 = ReadOperandU32(ins.src[2]);
        const std::string s3 = ReadOperandU32(ins.src[3]);

        switch (ins.opcode) {
        case Gfx10Opcode::S_NOP:
        case Gfx10Opcode::S_WAITCNT:
            break;
        case Gfx10Opcode::S_ENDPGM:
            break;
        case Gfx10Opcode::S_BARRIER:
            if (container.stage == ShaderStage::Compute) {
                ss << "    GroupMemoryBarrierWithGroupSync();\n";
            }
            break;
        case Gfx10Opcode::S_MOV_B32:
        case Gfx10Opcode::S_MOV_B64:
        case Gfx10Opcode::S_MOVK_I32:
        case Gfx10Opcode::V_MOV_B32:
            ss << "    " << d << " = " << s0 << ";\n";
            break;
        case Gfx10Opcode::S_NOT_B32:
        case Gfx10Opcode::V_NOT_B32:
            ss << "    " << d << " = ~(" << s0 << ");\n";
            break;
        case Gfx10Opcode::S_AND_SAVEEXEC_B32:
        case Gfx10Opcode::S_AND_SAVEEXEC_B64:
            ss << "    " << d << " = exec_mask; exec_mask = exec_mask & (" << s0 << ");\n";
            break;
        case Gfx10Opcode::S_CBRANCH_EXECZ:
        case Gfx10Opcode::S_CBRANCH_EXECNZ:
        case Gfx10Opcode::S_CBRANCH_SCC0:
        case Gfx10Opcode::S_CBRANCH_SCC1:
        case Gfx10Opcode::S_CBRANCH_VCCZ:
        case Gfx10Opcode::S_CBRANCH_VCCNZ: {
            if (!open_branch_ends.empty() && ins.imm > open_branch_ends.back()) {
                error = "improperly nested branch region in HLSL lifter";
                return false;
            }
            const char* cond_expr = "exec_mask != 0u";
            if (ins.opcode == Gfx10Opcode::S_CBRANCH_EXECNZ) {
                cond_expr = "exec_mask == 0u";
            } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_SCC0) {
                cond_expr = "scc != 0u";
            } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_SCC1) {
                cond_expr = "scc == 0u";
            } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_VCCZ) {
                cond_expr = "vcc != 0u";
            } else if (ins.opcode == Gfx10Opcode::S_CBRANCH_VCCNZ) {
                cond_expr = "vcc == 0u";
            }
            ss << "    if (" << cond_expr << ") {\n";
            open_branch_ends.push_back(ins.imm);
            break;
        }
        case Gfx10Opcode::S_ADD_U32:
        case Gfx10Opcode::S_ADD_I32:
        case Gfx10Opcode::S_ADDK_I32:
        case Gfx10Opcode::V_ADD_NC_U32:
            ss << "    " << d << " = (" << s0 << ") + (" << s1 << ");\n";
            break;
        case Gfx10Opcode::S_SUB_U32:
        case Gfx10Opcode::S_SUB_I32:
        case Gfx10Opcode::V_SUB_NC_U32:
            ss << "    " << d << " = (" << s0 << ") - (" << s1 << ");\n";
            break;
        case Gfx10Opcode::S_MUL_I32:
        case Gfx10Opcode::S_MULK_I32:
        case Gfx10Opcode::V_MUL_LO_U32:
            ss << "    " << d << " = (" << s0 << ") * (" << s1 << ");\n";
            break;
        case Gfx10Opcode::S_AND_B32:
        case Gfx10Opcode::S_AND_B64:
        case Gfx10Opcode::V_AND_B32:
            ss << "    " << d << " = (" << s0 << ") & (" << s1 << ");\n";
            break;
        case Gfx10Opcode::S_OR_B32:
        case Gfx10Opcode::S_OR_B64:
        case Gfx10Opcode::V_OR_B32:
            ss << "    " << d << " = (" << s0 << ") | (" << s1 << ");\n";
            break;
        case Gfx10Opcode::S_XOR_B32:
        case Gfx10Opcode::S_XOR_B64:
        case Gfx10Opcode::V_XOR_B32:
            ss << "    " << d << " = (" << s0 << ") ^ (" << s1 << ");\n";
            break;
        case Gfx10Opcode::S_LSHL_B32:
            ss << "    " << d << " = (" << s0 << ") << ((" << s1 << ") & 31u);\n";
            break;
        case Gfx10Opcode::V_LSHLREV_B32:
            ss << "    " << d << " = (" << s1 << ") << ((" << s0 << ") & 31u);\n";
            break;
        case Gfx10Opcode::S_LSHR_B32:
            ss << "    " << d << " = (" << s0 << ") >> ((" << s1 << ") & 31u);\n";
            break;
        case Gfx10Opcode::V_LSHRREV_B32:
            ss << "    " << d << " = (" << s1 << ") >> ((" << s0 << ") & 31u);\n";
            break;
        case Gfx10Opcode::S_ASHR_I32:
            ss << "    " << d << " = asuint(asint(" << s0 << ") >> ((" << s1 << ") & 31u));\n";
            break;
        case Gfx10Opcode::V_ASHRREV_I32:
            ss << "    " << d << " = asuint(asint(" << s1 << ") >> ((" << s0 << ") & 31u));\n";
            break;
        case Gfx10Opcode::S_CSELECT_B32:
            ss << "    " << d << " = (scc != 0u) ? (" << s0 << ") : (" << s1 << ");\n";
            break;
        case Gfx10Opcode::V_CNDMASK_B32:
            ss << "    " << d << " = (vcc != 0u) ? (" << s1 << ") : (" << s0 << ");\n";
            break;
        case Gfx10Opcode::V_CVT_F32_I32:
            ss << "    " << d << " = asuint(float(asint(" << s0 << ")));\n";
            break;
        case Gfx10Opcode::V_CVT_F32_U32:
            ss << "    " << d << " = asuint(float(" << s0 << "));\n";
            break;
        case Gfx10Opcode::V_CVT_I32_F32:
            ss << "    " << d << " = asuint(int(asfloat(" << s0 << ")));\n";
            break;
        case Gfx10Opcode::V_CVT_U32_F32:
            ss << "    " << d << " = uint(asfloat(" << s0 << "));\n";
            break;
        case Gfx10Opcode::V_RCP_F32:
            ss << "    " << d << " = asuint(1.0 / asfloat(" << s0 << "));\n";
            break;
        case Gfx10Opcode::V_RSQ_F32:
            ss << "    " << d << " = asuint(rsqrt(asfloat(" << s0 << ")));\n";
            break;
        case Gfx10Opcode::V_SQRT_F32:
            ss << "    " << d << " = asuint(sqrt(asfloat(" << s0 << ")));\n";
            break;
        case Gfx10Opcode::V_FLOOR_F32:
            ss << "    " << d << " = asuint(floor(asfloat(" << s0 << ")));\n";
            break;
        case Gfx10Opcode::V_FRACT_F32:
            ss << "    " << d << " = asuint(frac(asfloat(" << s0 << ")));\n";
            break;
        case Gfx10Opcode::V_ADD_F32:
            ss << "    " << d << " = asuint(asfloat(" << s0 << ") + asfloat(" << s1 << "));\n";
            break;
        case Gfx10Opcode::V_SUB_F32:
            ss << "    " << d << " = asuint(asfloat(" << s0 << ") - asfloat(" << s1 << "));\n";
            break;
        case Gfx10Opcode::V_SUBREV_F32:
            ss << "    " << d << " = asuint(asfloat(" << s1 << ") - asfloat(" << s0 << "));\n";
            break;
        case Gfx10Opcode::V_MUL_F32:
        case Gfx10Opcode::V_MUL_LEGACY_F32:
            ss << "    " << d << " = asuint(asfloat(" << s0 << ") * asfloat(" << s1 << "));\n";
            break;
        case Gfx10Opcode::V_FMA_F32:
        case Gfx10Opcode::V_MAD_F32:
            ss << "    " << d << " = asuint(asfloat(" << s0 << ") * asfloat(" << s1 << ") + asfloat(" << s2 << "));\n";
            break;
        case Gfx10Opcode::V_FMAC_F32:
            ss << "    " << d << " = asuint(asfloat(" << s0 << ") * asfloat(" << s1 << ") + asfloat(" << d << "));\n";
            break;
        case Gfx10Opcode::V_ADD3_U32:
            ss << "    " << d << " = (" << s0 << ") + (" << s1 << ") + (" << s2 << ");\n";
            break;
        case Gfx10Opcode::V_LSHL_ADD_U32:
            ss << "    " << d << " = ((" << s0 << ") << ((" << s1 << ") & 31u)) + (" << s2 << ");\n";
            break;
        case Gfx10Opcode::V_MIN_U32:
            ss << "    " << d << " = min(" << s0 << ", " << s1 << ");\n";
            break;
        case Gfx10Opcode::V_MAX_U32:
            ss << "    " << d << " = max(" << s0 << ", " << s1 << ");\n";
            break;
        case Gfx10Opcode::V_CMP_GT_U32:
            ss << "    vcc = ((" << s0 << ") > (" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_CMP_LT_U32:
            ss << "    vcc = ((" << s0 << ") < (" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_CMP_EQ_U32:
            ss << "    vcc = ((" << s0 << ") == (" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_CMP_GT_F32:
            ss << "    vcc = (asfloat(" << s0 << ") > asfloat(" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_CMP_LT_F32:
            ss << "    vcc = (asfloat(" << s0 << ") < asfloat(" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_CMP_EQ_F32:
            ss << "    vcc = (asfloat(" << s0 << ") == asfloat(" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_CMP_LE_F32:
            ss << "    vcc = (asfloat(" << s0 << ") <= asfloat(" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_CMP_GE_F32:
            ss << "    vcc = (asfloat(" << s0 << ") >= asfloat(" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_CMP_LT_I32:
            ss << "    vcc = (asint(" << s0 << ") < asint(" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_CMP_EQ_I32:
            ss << "    vcc = (asint(" << s0 << ") == asint(" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_CMP_GT_I32:
            ss << "    vcc = (asint(" << s0 << ") > asint(" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::S_CMP_EQ_I32:
        case Gfx10Opcode::S_CMP_EQ_U32:
            ss << "    scc = ((" << s0 << ") == (" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::S_CMP_LG_I32:
            ss << "    scc = ((" << s0 << ") != (" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::S_CMP_LT_I32:
            ss << "    scc = (asint(" << s0 << ") < asint(" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::S_CMP_GT_I32:
            ss << "    scc = (asint(" << s0 << ") > asint(" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::S_CMP_LT_U32:
            ss << "    scc = ((" << s0 << ") < (" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::S_CMP_GT_U32:
            ss << "    scc = ((" << s0 << ") > (" << s1 << ")) ? 1u : 0u;\n";
            break;
        case Gfx10Opcode::V_MIN_F32:
            ss << "    " << d << " = asuint(min(asfloat(" << s0 << "), asfloat(" << s1 << ")));\n";
            break;
        case Gfx10Opcode::V_MAX_F32:
            ss << "    " << d << " = asuint(max(asfloat(" << s0 << "), asfloat(" << s1 << ")));\n";
            break;
        case Gfx10Opcode::V_MIN_I32:
        case Gfx10Opcode::S_MIN_I32:
            ss << "    " << d << " = asuint(min(asint(" << s0 << "), asint(" << s1 << ")));\n";
            break;
        case Gfx10Opcode::V_MAX_I32:
        case Gfx10Opcode::S_MAX_I32:
            ss << "    " << d << " = asuint(max(asint(" << s0 << "), asint(" << s1 << ")));\n";
            break;
        case Gfx10Opcode::V_SIN_F32:
            ss << "    " << d << " = asuint(sin(asfloat(" << s0 << ") * 6.2831853));\n";
            break;
        case Gfx10Opcode::V_COS_F32:
            ss << "    " << d << " = asuint(cos(asfloat(" << s0 << ") * 6.2831853));\n";
            break;
        case Gfx10Opcode::V_MED3_F32:
            ss << "    " << d << " = asuint(max(min(asfloat(" << s0 << "), asfloat(" << s1 << ")), min(max(asfloat("
               << s0 << "), asfloat(" << s1 << ")), asfloat(" << s2 << "))));\n";
            break;
        case Gfx10Opcode::V_DOT4_I32_I8:
            ss << "    { int acc = asint(" << s2 << ");\n"
               << "      for (int bi = 0; bi < 4; ++bi) {\n"
               << "        int a8 = int(int8_t((" << s0 << " >> (bi * 8)) & 0xFFu));\n"
               << "        int b8 = int(int8_t((" << s1 << " >> (bi * 8)) & 0xFFu));\n"
               << "        acc += a8 * b8; }\n"
               << "      " << d << " = asuint(acc); }\n";
            break;
        case Gfx10Opcode::V_PK_ADD_F16:
            ss << "    " << d << " = krait_pk_add_f16(" << s0 << ", " << s1 << ");\n";
            break;
        case Gfx10Opcode::V_PK_MUL_F16:
            ss << "    " << d << " = krait_pk_mul_f16(" << s0 << ", " << s1 << ");\n";
            break;
        case Gfx10Opcode::V_PK_FMA_F16:
            ss << "    " << d << " = krait_pk_fma_f16(" << s0 << ", " << s1 << ", " << s2 << ");\n";
            break;
        case Gfx10Opcode::V_PK_ADD_U16:
            ss << "    " << d << " = (((" << s0 << " & 0xFFFFu) + (" << s1 << " & 0xFFFFu)) & 0xFFFFu)";
            ss << " | ((((" << s0 << " >> 16) + (" << s1 << " >> 16)) & 0xFFFFu) << 16);\n";
            break;
        case Gfx10Opcode::V_DOT2_F32_F16:
            ss << "    " << d << " = asuint(krait_dot2_f32_f16(" << s0 << ", " << s1 << ", asfloat(" << s2 << ")));\n";
            break;
        case Gfx10Opcode::V_READFIRSTLANE_B32:
            ss << "    " << d << " = WaveReadLaneFirst(" << s0 << ");\n";
            break;
        case Gfx10Opcode::V_MBCNT_LO_U32_B32:
            ss << "    " << d << " = countbits(" << s0
               << " & (WaveGetLaneIndex() >= 32u ? 0xFFFFFFFFu : ((1u << min(WaveGetLaneIndex(), 31u)) - 1u)))";
            if (ins.src_count >= 2 && ins.src[1].kind != OperandKind::None) {
                ss << " + " << s1;
            }
            ss << ";\n";
            break;
        case Gfx10Opcode::S_LOAD_DWORD:
            ss << "    " << d << " = srv_" << ins.imm << ".Load(" << s0 << ");\n";
            break;
        case Gfx10Opcode::BUFFER_LOAD_DWORD:
            ss << "    " << d << " = uav_" << ins.imm << ".Load(" << s0 << ");\n";
            break;
        case Gfx10Opcode::BUFFER_STORE_DWORD:
            ss << "    uav_" << ins.imm << ".Store(" << s0 << ", " << s1 << ");\n";
            break;
        case Gfx10Opcode::BUFFER_ATOMIC_ADD:
            ss << "    { uint prev_val = 0u; uav_" << ins.imm << ".InterlockedAdd(" << s0 << ", " << s1
               << ", prev_val); " << d << " = prev_val; }\n";
            break;
        case Gfx10Opcode::DS_WRITE_B32:
            ss << "    krait_lds[(" << s0 << " >> 2) & 4095u] = " << s1 << ";\n";
            break;
        case Gfx10Opcode::DS_READ_B32:
            ss << "    " << d << " = krait_lds[(" << s0 << " >> 2) & 4095u];\n";
            break;
        case Gfx10Opcode::DS_ADD_U32:
            ss << "    { uint prev_lds = 0u; InterlockedAdd(krait_lds[(" << s0 << " >> 2) & 4095u], " << s1
               << ", prev_lds); " << d << " = prev_lds; }\n";
            break;
        case Gfx10Opcode::EXP_POS0:
            if (container.stage == ShaderStage::Vertex) {
                ss << "    o.pos = float4(asfloat(" << s0 << "), asfloat(" << s1 << "), asfloat(" << s2 << "), asfloat("
                   << s3 << "));\n";
            }
            break;
        case Gfx10Opcode::EXP_PARAM0:
            if (container.stage == ShaderStage::Vertex) {
                ss << "    o.param0 = float4(asfloat(" << s0 << "), asfloat(" << s1 << "), asfloat(" << s2
                   << "), asfloat(" << s3 << "));\n";
            }
            break;
        case Gfx10Opcode::EXP_MRT0:
            if (container.stage == ShaderStage::Pixel) {
                ss << "    mrt0 = float4(asfloat(" << s0 << "), asfloat(" << s1 << "), asfloat(" << s2 << "), asfloat("
                   << s3 << "));\n";
            }
            break;
        default:
            break;
        }
    }
    while (!open_branch_ends.empty()) {
        ss << "    }\n";
        open_branch_ends.pop_back();
    }

    if (container.stage == ShaderStage::Vertex) {
        ss << "    return o;\n}\n";
    } else if (container.stage == ShaderStage::Pixel) {
        ss << "    return mrt0;\n}\n";
    } else {
        ss << "    if (tmp_sink == 0xFFFFFFFFu) { return; }\n}\n";
    }

    out_hlsl = ss.str();
    return true;
}

bool HlslLifterCompiler::CompileHlslWithGlslang(const std::string& hlsl, ShaderStage stage,
                                                std::vector<uint32_t>& out_spirv, std::string& error) {
    ScopedTempDir tmp;
    if (!tmp.Valid()) {
        error = "failed to create temporary directory for shader compilation";
        return false;
    }
    const std::string src_path = tmp.Path() + "/shader.hlsl";
    const std::string spv_path = tmp.Path() + "/shader.spv";
    {
        std::ofstream f(src_path, std::ios::binary | std::ios::trunc);
        if (!f) {
            error = "failed to write temp HLSL file";
            return false;
        }
        f.write(hlsl.data(), static_cast<std::streamsize>(hlsl.size()));
        f.flush();
        if (!f.good()) {
            error = "failed to flush temp HLSL file";
            return false;
        }
    }

    const std::vector<std::string> argv = {"glslangValidator",  "-D", "-V",   "--target-env", "vulkan1.3", "-S",
                                           GlslangStage(stage), "-e", "main", src_path,       "-o",        spv_path};
    std::string tool_out;
    int rc = -1;
    if (!RunToolCaptureOutput(argv, tool_out, rc)) {
        error = "failed to launch glslangValidator";
        return false;
    }
    if (rc != 0) {
        error = "glslangValidator failed: " + tool_out;
        return false;
    }

    std::ifstream spv_in(spv_path, std::ios::binary | std::ios::ate);
    const std::streamsize sz = spv_in ? static_cast<std::streamsize>(spv_in.tellg()) : std::streamsize{0};
    if (sz <= 0 || (sz % 4) != 0) {
        error = "glslangValidator produced invalid SPIR-V output";
        return false;
    }
    spv_in.seekg(0, std::ios::beg);
    out_spirv.resize(static_cast<size_t>(sz) / 4);
    if (!spv_in.read(reinterpret_cast<char*>(out_spirv.data()), sz) || spv_in.gcount() != sz) {
        out_spirv.clear();
        error = "failed to read glslangValidator SPIR-V output";
        return false;
    }
    return true;
}

bool HlslLifterCompiler::ValidateSpirv(const std::vector<uint32_t>& words, std::string& error) {
    if (words.empty()) {
        error = "empty SPIR-V module";
        return false;
    }
    ScopedTempDir tmp;
    if (!tmp.Valid()) {
        error = "failed to create temporary directory for spirv-val";
        return false;
    }
    const std::string spv_path = tmp.Path() + "/module.spv";
    {
        std::ofstream f(spv_path, std::ios::binary | std::ios::trunc);
        if (!f) {
            error = "failed to write temp SPIR-V file";
            return false;
        }
        f.write(reinterpret_cast<const char*>(words.data()), static_cast<std::streamsize>(words.size() * 4));
        f.flush();
        if (!f.good()) {
            error = "failed to flush temp SPIR-V file";
            return false;
        }
    }
    const std::vector<std::string> argv = {"spirv-val", "--target-env", "vulkan1.3", spv_path};
    std::string tool_out;
    int rc = -1;
    if (!RunToolCaptureOutput(argv, tool_out, rc)) {
        error = "failed to launch spirv-val";
        return false;
    }
    if (rc != 0) {
        error = "spirv-val failed: " + tool_out;
        return false;
    }
    return true;
}

HlslCompileResult HlslLifterCompiler::CompileToSpirv(const ParsedShaderContainer& container,
                                                     const std::vector<Gfx10Instruction>& insts,
                                                     bool validate_with_spirv_val) {
    using clock = std::chrono::steady_clock;
    const auto t0 = clock::now();

    HlslCompileResult res{};
    if (!LiftToHlsl(container, insts, res.hlsl_source, res.error)) {
        return res;
    }
    res.compiler_used = "glslangValidator";
    const char* dxc_mode = std::getenv("KRAIT_DXC_MODE");
    const bool allow_dxc = (!dxc_mode || std::string_view(dxc_mode) != "glslang");
    if (allow_dxc && HasLibDxCompiler()) {
        std::vector<uint8_t> dxc_out;
        std::string dxc_err;
        if (CompileHlslWithDxc(res.hlsl_source, container.stage, true, dxc_out, dxc_err) && !dxc_out.empty() &&
            (dxc_out.size() % 4u) == 0u) {
            res.spirv_words.resize(dxc_out.size() / 4u);
            std::memcpy(res.spirv_words.data(), dxc_out.data(), dxc_out.size());
            res.compiler_used = "libdxcompiler";
        }
    }
    if (res.spirv_words.empty() &&
        !CompileHlslWithGlslang(res.hlsl_source, container.stage, res.spirv_words, res.error)) {
        return res;
    }
    if (validate_with_spirv_val && !ValidateSpirv(res.spirv_words, res.error)) {
        res.spirv_words.clear();
        return res;
    }
    const auto t1 = clock::now();
    res.compile_ms = std::chrono::duration<double, std::milli>(t1 - t0).count();
    res.ok = true;
    return res;
}

} // namespace krait::shader
