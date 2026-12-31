// SPDX-License-Identifier: GPL-3.0-only
#include "krait_test_assert.hpp"
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <string>
#include <vector>

#include "krait/crash_handler.hpp"
#include "krait/d3d12_xs.hpp"
#include "krait/kernelx.hpp"
#include "krait/shader/container.hpp"
#include "krait/shader/disk_cache.hpp"
#include "krait/shader/gfx10_isa.hpp"
#include "krait/shader/pipeline.hpp"
#include "krait/shader/spirv_emit.hpp"
#include "krait/shader/ssa_ir.hpp"
#include "krait/shader/hlsl_lifter.hpp"
#include "krait/telemetry.hpp"
#include "krait/xmem.hpp"
#include "vkd3d_proton_xs.h"

namespace fs = std::filesystem;
using namespace krait::shader;

namespace {

uint32_t FloatToBits(float f) {
    uint32_t u = 0;
    std::memcpy(&u, &f, 4);
    return u;
}

float BitsToFloat(uint32_t u) {
    float f = 0.0f;
    std::memcpy(&f, &u, 4);
    return f;
}

uint16_t FloatToF16(float f) {
    /* Clean IEEE 754 binary32 -> binary16 conversion for finite test constants. */
    const uint32_t bits = FloatToBits(f);
    const uint32_t sign = (bits >> 16) & 0x8000u;
    const int32_t exp = static_cast<int32_t>((bits >> 23) & 0xFFu) - 127 + 15;
    uint32_t mant = bits & 0x7FFFFFu;
    if (exp <= 0)
        return static_cast<uint16_t>(sign);
    if (exp >= 31)
        return static_cast<uint16_t>(sign | 0x7C00u);
    return static_cast<uint16_t>(sign | (static_cast<uint32_t>(exp) << 10) | (mant >> 13));
}

float F16ToFloat(uint16_t h) {
    const uint32_t sign = static_cast<uint32_t>(h & 0x8000u) << 16;
    const uint32_t exp = (h >> 10) & 0x1Fu;
    const uint32_t mant = h & 0x3FFu;
    if (exp == 0)
        return BitsToFloat(sign);
    return BitsToFloat(sign | ((exp + 112u) << 23) | (mant << 13));
}

std::vector<uint32_t> RunComputeShader(krait::D3D12DeviceXProxy* dev, const std::vector<uint32_t>& spv,
                                       const std::vector<uint32_t>& initial_words, uint32_t dispatch_x) {
    const uint64_t byte_size = initial_words.size() * 4;
    VkBuffer buf = VK_NULL_HANDLE;
    VkDeviceMemory mem = VK_NULL_HANDLE;
    VkBufferCreateInfo bci{};
    bci.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    bci.size = byte_size;
    bci.usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
    KRAIT_CHECK(vkCreateBuffer(dev->Device(), &bci, nullptr, &buf) == VK_SUCCESS);
    VkMemoryRequirements req{};
    vkGetBufferMemoryRequirements(dev->Device(), buf, &req);
    const uint32_t mt = dev->FindMemoryType(req.memoryTypeBits,
                                            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    VkMemoryAllocateInfo mai{};
    mai.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    mai.allocationSize = req.size;
    mai.memoryTypeIndex = mt;
    KRAIT_CHECK(vkAllocateMemory(dev->Device(), &mai, nullptr, &mem) == VK_SUCCESS);
    vkBindBufferMemory(dev->Device(), buf, mem, 0);

    void* mapped = nullptr;
    vkMapMemory(dev->Device(), mem, 0, byte_size, 0, &mapped);
    std::memcpy(mapped, initial_words.data(), byte_size);

    VkDescriptorSetLayoutBinding b{0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT, nullptr};
    VkDescriptorSetLayoutCreateInfo dsl_ci{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, nullptr, 0, 1, &b};
    VkDescriptorSetLayout dsl = VK_NULL_HANDLE;
    KRAIT_CHECK(vkCreateDescriptorSetLayout(dev->Device(), &dsl_ci, nullptr, &dsl) == VK_SUCCESS);
    VkPipelineLayoutCreateInfo pl_ci{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, nullptr, 0, 1, &dsl, 0, nullptr};
    VkPipelineLayout pl = VK_NULL_HANDLE;
    KRAIT_CHECK(vkCreatePipelineLayout(dev->Device(), &pl_ci, nullptr, &pl) == VK_SUCCESS);
    VkPipeline pipe = VK_NULL_HANDLE;
    KRAIT_CHECK(dev->CreateComputePipelineSpirv(spv.data(), spv.size(), "main", pl, &pipe));

    VkDescriptorPoolSize ps{VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1};
    VkDescriptorPoolCreateInfo dp_ci{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, nullptr, 0, 1, 1, &ps};
    VkDescriptorPool dp = VK_NULL_HANDLE;
    KRAIT_CHECK(vkCreateDescriptorPool(dev->Device(), &dp_ci, nullptr, &dp) == VK_SUCCESS);
    VkDescriptorSetAllocateInfo dsai{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, nullptr, dp, 1, &dsl};
    VkDescriptorSet ds = VK_NULL_HANDLE;
    KRAIT_CHECK(vkAllocateDescriptorSets(dev->Device(), &dsai, &ds) == VK_SUCCESS);
    VkDescriptorBufferInfo bi{buf, 0, byte_size};
    VkWriteDescriptorSet w{VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, nullptr, ds,  0,      0, 1,
                           VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,      nullptr, &bi, nullptr};
    vkUpdateDescriptorSets(dev->Device(), 1, &w, 0, nullptr);

    KRAIT_CHECK(dev->RunImmediate([&](VkCommandBuffer cmd) {
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipe);
        vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pl, 0, 1, &ds, 0, nullptr);
        vkCmdDispatch(cmd, dispatch_x, 1, 1);
    }));

    std::vector<uint32_t> out(initial_words.size(), 0);
    std::memcpy(out.data(), mapped, byte_size);
    vkUnmapMemory(dev->Device(), mem);
    vkDestroyDescriptorPool(dev->Device(), dp, nullptr);
    vkDestroyPipeline(dev->Device(), pipe, nullptr);
    vkDestroyPipelineLayout(dev->Device(), pl, nullptr);
    vkDestroyDescriptorSetLayout(dev->Device(), dsl, nullptr);
    vkDestroyBuffer(dev->Device(), buf, nullptr);
    vkFreeMemory(dev->Device(), mem, nullptr);
    return out;
}

std::vector<uint8_t> BuildFmaComputeKrsh() {
    /* out[tid] = in[tid] * 2.5f + 1.0f */
    Gfx10Assembler a;
    a.Emit(Gfx10Opcode::V_LSHLREV_B32, Gfx10Operand::Vgpr(4), Gfx10Operand::Int(2), Gfx10Operand::Vgpr(0));
    a.Emit(Gfx10Opcode::BUFFER_LOAD_DWORD, Gfx10Operand::Vgpr(5), Gfx10Operand::Vgpr(4), {}, {}, 0);
    a.Emit(Gfx10Opcode::V_FMA_F32, Gfx10Operand::Vgpr(6), Gfx10Operand::Vgpr(5),
           Gfx10Operand::FloatBits(FloatToBits(2.5f)), Gfx10Operand::FloatBits(FloatToBits(1.0f)));
    a.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Vgpr(4), Gfx10Operand::Vgpr(6), {}, 0);
    a.Emit(Gfx10Opcode::S_ENDPGM);
    const uint32_t wg[3] = {8, 1, 1};
    return SerializeKrshContainer(ShaderStage::Compute, 32, 4, wg, {1, 2, 3, 4}, a.Encode());
}

std::vector<uint8_t> BuildExecBranchAndLdsKrsh() {
    /* Each thread writes tid+10 to LDS[tid], barrier, reads LDS[tid], if (tid > 3) add 100. */
    Gfx10Assembler a;
    a.Emit(Gfx10Opcode::V_LSHLREV_B32, Gfx10Operand::Vgpr(4), Gfx10Operand::Int(2), Gfx10Operand::Vgpr(0));
    a.Emit(Gfx10Opcode::V_ADD_NC_U32, Gfx10Operand::Vgpr(5), Gfx10Operand::Vgpr(0), Gfx10Operand::Int(10));
    a.Emit(Gfx10Opcode::DS_WRITE_B32, {}, Gfx10Operand::Vgpr(4), Gfx10Operand::Vgpr(5));
    a.Emit(Gfx10Opcode::S_BARRIER);
    a.Emit(Gfx10Opcode::DS_READ_B32, Gfx10Operand::Vgpr(6), Gfx10Operand::Vgpr(4));
    a.Emit(Gfx10Opcode::V_CMP_GT_U32, Gfx10Operand::Vcc(), Gfx10Operand::Vgpr(0), Gfx10Operand::Int(3));
    a.Emit(Gfx10Opcode::S_AND_SAVEEXEC_B32, Gfx10Operand::Sgpr(0), Gfx10Operand::Vcc());
    const uint32_t br_idx = a.InstructionCount();
    a.Emit(Gfx10Opcode::S_CBRANCH_EXECZ);
    a.Emit(Gfx10Opcode::V_ADD_NC_U32, Gfx10Operand::Vgpr(6), Gfx10Operand::Vgpr(6), Gfx10Operand::Int(100));
    const uint32_t merge_idx = a.InstructionCount();
    a.PatchBranch(br_idx, static_cast<int32_t>(merge_idx));
    a.Emit(Gfx10Opcode::S_OR_B32, Gfx10Operand::Exec(), Gfx10Operand::Exec(), Gfx10Operand::Sgpr(0));
    a.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Vgpr(4), Gfx10Operand::Vgpr(6), {}, 0);
    a.Emit(Gfx10Opcode::S_ENDPGM);
    const uint32_t wg[3] = {8, 1, 1};
    return SerializeKrshContainer(ShaderStage::Compute, 32, 4, wg, {5, 6}, a.Encode());
}

std::vector<uint8_t> BuildVop3pKrsh() {
    /* V_PK_ADD_F16 & V_DOT2_F32_F16 */
    const uint32_t pk_a = static_cast<uint32_t>(FloatToF16(1.5f)) | (static_cast<uint32_t>(FloatToF16(2.0f)) << 16);
    const uint32_t pk_b = static_cast<uint32_t>(FloatToF16(3.0f)) | (static_cast<uint32_t>(FloatToF16(4.5f)) << 16);
    Gfx10Assembler a;
    a.Emit(Gfx10Opcode::V_PK_ADD_F16, Gfx10Operand::Vgpr(5), Gfx10Operand::Lit(pk_a), Gfx10Operand::Lit(pk_b));
    a.Emit(Gfx10Opcode::V_DOT2_F32_F16, Gfx10Operand::Vgpr(6), Gfx10Operand::Lit(pk_a), Gfx10Operand::Lit(pk_b),
           Gfx10Operand::FloatBits(FloatToBits(0.5f)));
    a.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(0), Gfx10Operand::Vgpr(5), {}, 0);
    a.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(4), Gfx10Operand::Vgpr(6), {}, 0);
    a.Emit(Gfx10Opcode::S_ENDPGM);
    const uint32_t wg[3] = {1, 1, 1};
    return SerializeKrshContainer(ShaderStage::Compute, 32, 2, wg, {}, a.Encode());
}

void TestVertexPixelPair(krait::D3D12DeviceXProxy* dev, ShaderPipeline& pipe) {
    /* Fullscreen triangle VS emitting solid cyan color via PARAM0 -> PS MRT0. */
    Gfx10Assembler vs;
    /* Use constant position cover triangle for vid==0..2 via simple conditional select. */
    vs.Emit(Gfx10Opcode::V_MOV_B32, Gfx10Operand::Vgpr(1), Gfx10Operand::FloatBits(FloatToBits(-1.0f)));
    vs.Emit(Gfx10Opcode::V_MOV_B32, Gfx10Operand::Vgpr(2), Gfx10Operand::FloatBits(FloatToBits(-1.0f)));
    vs.Emit(Gfx10Opcode::V_CMP_EQ_U32, Gfx10Operand::Vcc(), Gfx10Operand::Vgpr(0), Gfx10Operand::Int(1));
    vs.Emit(Gfx10Opcode::V_CNDMASK_B32, Gfx10Operand::Vgpr(1), Gfx10Operand::Vgpr(1),
            Gfx10Operand::FloatBits(FloatToBits(3.0f)));
    vs.Emit(Gfx10Opcode::V_CMP_EQ_U32, Gfx10Operand::Vcc(), Gfx10Operand::Vgpr(0), Gfx10Operand::Int(2));
    vs.Emit(Gfx10Opcode::V_CNDMASK_B32, Gfx10Operand::Vgpr(2), Gfx10Operand::Vgpr(2),
            Gfx10Operand::FloatBits(FloatToBits(3.0f)));
    vs.Emit4(Gfx10Opcode::EXP_POS0, {}, Gfx10Operand::Vgpr(1), Gfx10Operand::Vgpr(2),
             Gfx10Operand::FloatBits(FloatToBits(0.0f)), Gfx10Operand::FloatBits(FloatToBits(1.0f)));
    vs.Emit4(Gfx10Opcode::EXP_PARAM0, {}, Gfx10Operand::FloatBits(FloatToBits(0.0f)),
             Gfx10Operand::FloatBits(FloatToBits(1.0f)), Gfx10Operand::FloatBits(FloatToBits(1.0f)),
             Gfx10Operand::FloatBits(FloatToBits(1.0f)));
    vs.Emit(Gfx10Opcode::S_ENDPGM);
    const uint32_t wg[3] = {1, 1, 1};
    const auto vs_krsh = SerializeKrshContainer(ShaderStage::Vertex, 32, 0, wg, {}, vs.Encode());

    Gfx10Assembler ps;
    ps.Emit4(Gfx10Opcode::EXP_MRT0, {}, Gfx10Operand::Vgpr(0), Gfx10Operand::Vgpr(1), Gfx10Operand::Vgpr(2),
             Gfx10Operand::Vgpr(3));
    ps.Emit(Gfx10Opcode::S_ENDPGM);
    const auto ps_krsh = SerializeKrshContainer(ShaderStage::Pixel, 32, 0, wg, {}, ps.Encode());

    const auto vs_out = pipe.TranslateContainer(vs_krsh.data(), vs_krsh.size(), true);
    KRAIT_CHECK(vs_out.ok && !vs_out.spirv_words.empty());
    const auto ps_out = pipe.TranslateContainer(ps_krsh.data(), ps_krsh.size(), true);
    KRAIT_CHECK(ps_out.ok && !ps_out.spirv_words.empty());

    VkPipelineLayoutCreateInfo pl_ci{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, nullptr, 0, 0, nullptr, 0, nullptr};
    VkPipelineLayout pl = VK_NULL_HANDLE;
    KRAIT_CHECK(vkCreatePipelineLayout(dev->Device(), &pl_ci, nullptr, &pl) == VK_SUCCESS);
    VkPipeline gp = VK_NULL_HANDLE;
    KRAIT_CHECK(dev->CreateGraphicsPipelineSpirv(vs_out.spirv_words.data(), vs_out.spirv_words.size(),
                                                 ps_out.spirv_words.data(), ps_out.spirv_words.size(), "main",
                                                 VK_FORMAT_R8G8B8A8_UNORM, pl, &gp));

    VkImage img = VK_NULL_HANDLE;
    VkDeviceMemory imem = VK_NULL_HANDLE;
    VkImageView iv = VK_NULL_HANDLE;
    VkImageCreateInfo ici{VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
                          nullptr,
                          0,
                          VK_IMAGE_TYPE_2D,
                          VK_FORMAT_R8G8B8A8_UNORM,
                          {16, 16, 1},
                          1,
                          1,
                          VK_SAMPLE_COUNT_1_BIT,
                          VK_IMAGE_TILING_OPTIMAL,
                          VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
                          VK_SHARING_MODE_EXCLUSIVE,
                          0,
                          nullptr,
                          VK_IMAGE_LAYOUT_UNDEFINED};
    KRAIT_CHECK(vkCreateImage(dev->Device(), &ici, nullptr, &img) == VK_SUCCESS);
    VkMemoryRequirements ireq{};
    vkGetImageMemoryRequirements(dev->Device(), img, &ireq);
    VkMemoryAllocateInfo imai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, ireq.size,
                              dev->FindMemoryType(ireq.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT)};
    KRAIT_CHECK(vkAllocateMemory(dev->Device(), &imai, nullptr, &imem) == VK_SUCCESS);
    vkBindImageMemory(dev->Device(), img, imem, 0);
    VkImageViewCreateInfo ivci{
        VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, nullptr, 0, img, VK_IMAGE_VIEW_TYPE_2D, VK_FORMAT_R8G8B8A8_UNORM, {},
        {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
    KRAIT_CHECK(vkCreateImageView(dev->Device(), &ivci, nullptr, &iv) == VK_SUCCESS);

    VkBuffer rb = VK_NULL_HANDLE;
    VkDeviceMemory rb_mem = VK_NULL_HANDLE;
    VkBufferCreateInfo bci{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
                           nullptr,
                           0,
                           16 * 16 * 4,
                           VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                           VK_SHARING_MODE_EXCLUSIVE,
                           0,
                           nullptr};
    KRAIT_CHECK(vkCreateBuffer(dev->Device(), &bci, nullptr, &rb) == VK_SUCCESS);
    VkMemoryRequirements breq{};
    vkGetBufferMemoryRequirements(dev->Device(), rb, &breq);
    VkMemoryAllocateInfo bmai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, breq.size,
                              dev->FindMemoryType(breq.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                                                           VK_MEMORY_PROPERTY_HOST_COHERENT_BIT)};
    KRAIT_CHECK(vkAllocateMemory(dev->Device(), &bmai, nullptr, &rb_mem) == VK_SUCCESS);
    vkBindBufferMemory(dev->Device(), rb, rb_mem, 0);

    dev->RunImmediate([&](VkCommandBuffer cmd) {
        VkImageMemoryBarrier b1{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                                nullptr,
                                0,
                                VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                                VK_IMAGE_LAYOUT_UNDEFINED,
                                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                                VK_QUEUE_FAMILY_IGNORED,
                                VK_QUEUE_FAMILY_IGNORED,
                                img,
                                {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
        vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, 0,
                             0, nullptr, 0, nullptr, 1, &b1);
        VkRenderingAttachmentInfo att{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO,
                                      nullptr,
                                      iv,
                                      VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                                      VK_RESOLVE_MODE_NONE,
                                      VK_NULL_HANDLE,
                                      VK_IMAGE_LAYOUT_UNDEFINED,
                                      VK_ATTACHMENT_LOAD_OP_CLEAR,
                                      VK_ATTACHMENT_STORE_OP_STORE,
                                      {{{0.0f, 0.0f, 0.0f, 1.0f}}}};
        VkRenderingInfo ri{
            VK_STRUCTURE_TYPE_RENDERING_INFO, nullptr, 0, {{0, 0}, {16, 16}}, 1, 0, 1, &att, nullptr, nullptr};
        vkCmdBeginRendering(cmd, &ri);
        VkViewport vp{0, 0, 16, 16, 0, 1};
        VkRect2D sc{{0, 0}, {16, 16}};
        vkCmdSetViewport(cmd, 0, 1, &vp);
        vkCmdSetScissor(cmd, 0, 1, &sc);
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, gp);
        vkCmdDraw(cmd, 3, 1, 0, 0);
        vkCmdEndRendering(cmd);

        VkImageMemoryBarrier b2{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                                nullptr,
                                VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                                VK_ACCESS_TRANSFER_READ_BIT,
                                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                VK_QUEUE_FAMILY_IGNORED,
                                VK_QUEUE_FAMILY_IGNORED,
                                img,
                                {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
        vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0,
                             nullptr, 0, nullptr, 1, &b2);
        VkBufferImageCopy reg{0, 0, 0, {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, {0, 0, 0}, {16, 16, 1}};
        vkCmdCopyImageToBuffer(cmd, img, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, rb, 1, &reg);
    });

    uint8_t* ptr = nullptr;
    vkMapMemory(dev->Device(), rb_mem, 0, 16 * 16 * 4, 0, reinterpret_cast<void**>(&ptr));
    KRAIT_CHECK(ptr[0] == 0 && ptr[1] == 255 && ptr[2] == 255 && ptr[3] == 255);
    vkUnmapMemory(dev->Device(), rb_mem);

    vkDestroyBuffer(dev->Device(), rb, nullptr);
    vkFreeMemory(dev->Device(), rb_mem, nullptr);
    vkDestroyImageView(dev->Device(), iv, nullptr);
    vkDestroyImage(dev->Device(), img, nullptr);
    vkFreeMemory(dev->Device(), imem, nullptr);
    vkDestroyPipeline(dev->Device(), gp, nullptr);
    vkDestroyPipelineLayout(dev->Device(), pl, nullptr);
    std::cout << "[OK] " << (pipe.PreferredBackend() == ShaderBackend::DirectSpirv ? "Direct SPIR-V" : "HLSL")
              << " VS+PS pair passes spirv-val and renders golden cyan framebuffer\n";
}

} // namespace

int main(int argc, char** argv) {
    const std::string krait_run = (argc >= 2) ? argv[1] : "";
    const std::string bake_bin = (argc >= 3) ? argv[2] : "";

    krait_kernelx_init_from_env();
    const fs::path tmp_dir = fs::temp_directory_path() / ("krait_shader_corpus_" + std::to_string(::getpid()));
    fs::remove_all(tmp_dir);
    fs::create_directories(tmp_dir);

    /* 1. Lane 1 DXBC Xbox metadata chunk stripping. */
    const auto dxbc = SerializeDxbcContainer({
        {"DXIL", {1, 2, 3, 4, 5, 6, 7, 8}},
        {"XBOX", {0xDE, 0xAD, 0xBE, 0xEF}},
        {"XSGD", {0xCA, 0xFE}},
        {"RDNA", {0x11, 0x22}},
    });
    ParsedShaderContainer stripped{};
    std::string err;
    KRAIT_CHECK(ParseShaderContainer(dxbc.data(), dxbc.size(), stripped, err));
    KRAIT_CHECK(stripped.lane == ContainerLane::DxilStrip);
    KRAIT_CHECK(stripped.stripped_chunks.size() == 3);
    KRAIT_CHECK(stripped.payload_bytes.size() < dxbc.size());
    std::cout << "[OK] Lane 1 DXBC embedded-DXIL Xbox metadata stripping\n";

    /* 2. Open Vulkan device and run HLSL shader corpus. */
    KraitD3D12DeviceXHandle dev_h = nullptr;
    KRAIT_CHECK(D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, &dev_h) == KRAIT_STATUS_SUCCESS);
    auto* dev = static_cast<krait::D3D12DeviceXProxy*>(dev_h);

    ShaderPipeline pipe;
    pipe.SetPreferredBackend(ShaderBackend::Hlsl);
    const fs::path cache_file = tmp_dir / "cache_v1.bin";
    KRAIT_CHECK(pipe.OpenCache(cache_file.string()));

    ShaderPipeline pipe2;
    pipe2.SetPreferredBackend(ShaderBackend::DirectSpirv);
    const fs::path cache_file2 = tmp_dir / "cache_v2.bin";
    KRAIT_CHECK(pipe2.OpenCache(cache_file2.string()));

    /* 2a. FMA compute shader: HLSL vs Direct SPIR-V parity & compile speedup. */
    const auto fma_krsh = BuildFmaComputeKrsh();
    const auto fma_out = pipe.TranslateContainer(fma_krsh.data(), fma_krsh.size(), true);
    KRAIT_CHECK(fma_out.ok && !fma_out.cache_hit);
    const auto fma_s2 = pipe2.TranslateContainer(fma_krsh.data(), fma_krsh.size(), true);
    if (!fma_s2.ok) {
        std::cerr << "Direct SPIR-V FMA error: " << fma_s2.error << "\n";
        return 10;
    }
    KRAIT_CHECK(fma_s2.compile_ms < fma_out.compile_ms);
    std::vector<uint32_t> fma_in(8);
    for (uint32_t i = 0; i < 8; ++i)
        fma_in[i] = FloatToBits(static_cast<float>(i));
    const auto fma_res = RunComputeShader(dev, fma_out.spirv_words, fma_in, 1);
    const auto fma_res2 = RunComputeShader(dev, fma_s2.spirv_words, fma_in, 1);
    KRAIT_CHECK(fma_res == fma_res2);
    for (uint32_t i = 0; i < 8; ++i) {
        const float expected = static_cast<float>(i) * 2.5f + 1.0f;
        KRAIT_CHECK(std::fabs(BitsToFloat(fma_res[i]) - expected) < 1e-4f);
    }
    std::cout << "[OK] HLSL (" << fma_out.compile_ms << " ms) vs Direct SPIR-V (" << fma_s2.compile_ms
              << " ms) CS FMA bit-exact parity\n";

    /* 2b. EXEC-mask branch + LDS + S_BARRIER compute shader: HLSL vs Direct SPIR-V parity. */
    const auto lds_krsh = BuildExecBranchAndLdsKrsh();
    const auto lds_out = pipe.TranslateContainer(lds_krsh.data(), lds_krsh.size(), true);
    KRAIT_CHECK(lds_out.ok);
    const auto lds_s2 = pipe2.TranslateContainer(lds_krsh.data(), lds_krsh.size(), true);
    if (!lds_s2.ok) {
        std::cerr << "Direct SPIR-V LDS error: " << lds_s2.error << "\n";
        return 11;
    }
    std::vector<uint32_t> lds_in(8, 0);
    const auto lds_res = RunComputeShader(dev, lds_out.spirv_words, lds_in, 1);
    const auto lds_res2 = RunComputeShader(dev, lds_s2.spirv_words, lds_in, 1);
    KRAIT_CHECK(lds_res == lds_res2);
    for (uint32_t i = 0; i < 8; ++i) {
        const uint32_t expected = (i + 10u) + (i > 3u ? 100u : 0u);
        KRAIT_CHECK(lds_res[i] == expected);
    }
    std::cout << "[OK] HLSL vs Direct SPIR-V CS EXEC-mask branch + DS LDS + S_BARRIER bit-exact parity\n";

    /* 2c. VOP3P packed FP16 & dot2 compute shader: HLSL vs Direct SPIR-V parity. */
    const auto vop3p_krsh = BuildVop3pKrsh();
    const auto vop3p_out = pipe.TranslateContainer(vop3p_krsh.data(), vop3p_krsh.size(), true);
    KRAIT_CHECK(vop3p_out.ok);
    const auto vop3p_s2 = pipe2.TranslateContainer(vop3p_krsh.data(), vop3p_krsh.size(), true);
    if (!vop3p_s2.ok) {
        std::cerr << "Direct SPIR-V VOP3P error: " << vop3p_s2.error << "\n";
        return 12;
    }
    std::vector<uint32_t> vop3p_in(2, 0);
    const auto vop3p_res = RunComputeShader(dev, vop3p_out.spirv_words, vop3p_in, 1);
    const auto vop3p_res2 = RunComputeShader(dev, vop3p_s2.spirv_words, vop3p_in, 1);
    KRAIT_CHECK(vop3p_res == vop3p_res2);
    KRAIT_CHECK(std::fabs(F16ToFloat(static_cast<uint16_t>(vop3p_res[0] & 0xFFFFu)) - 4.5f) < 1e-2f);
    KRAIT_CHECK(std::fabs(F16ToFloat(static_cast<uint16_t>(vop3p_res[0] >> 16)) - 6.5f) < 1e-2f);
    KRAIT_CHECK(std::fabs(BitsToFloat(vop3p_res[1]) - 14.0f) < 1e-2f);
    std::cout << "[OK] HLSL vs Direct SPIR-V CS VOP3P (V_PK_ADD_F16 / V_DOT2_F32_F16) bit-exact parity\n";

    /* 2c-ii. Wave32/Wave64 subgroup shader (V_READFIRSTLANE + V_MBCNT_LO). */
    {
        Gfx10Assembler sg;
        sg.Emit(Gfx10Opcode::V_ADD_NC_U32, Gfx10Operand::Vgpr(4), Gfx10Operand::Vgpr(0), Gfx10Operand::Int(7));
        sg.Emit(Gfx10Opcode::V_READFIRSTLANE_B32, Gfx10Operand::Sgpr(0), Gfx10Operand::Vgpr(4));
        sg.Emit(Gfx10Opcode::V_MBCNT_LO_U32_B32, Gfx10Operand::Vgpr(5), Gfx10Operand::Lit(0xFFFFFFFFu));
        sg.Emit(Gfx10Opcode::V_LSHLREV_B32, Gfx10Operand::Vgpr(6), Gfx10Operand::Int(2), Gfx10Operand::Vgpr(0));
        sg.Emit(Gfx10Opcode::V_ADD_NC_U32, Gfx10Operand::Vgpr(7), Gfx10Operand::Sgpr(0), Gfx10Operand::Vgpr(5));
        sg.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Vgpr(6), Gfx10Operand::Vgpr(7), {}, 0);
        sg.Emit(Gfx10Opcode::S_ENDPGM);
        const uint32_t wg[3] = {8, 1, 1};
        const auto sg_krsh = SerializeKrshContainer(ShaderStage::Compute, 32, 2, wg, {}, sg.Encode());
        const auto sg_s2 = pipe2.TranslateContainer(sg_krsh.data(), sg_krsh.size(), true);
        if (!sg_s2.ok) {
            std::cerr << "Direct SPIR-V subgroup error: " << sg_s2.error << "\n";
            return 13;
        }
        const auto sg_res = RunComputeShader(dev, sg_s2.spirv_words, std::vector<uint32_t>(8, 0), 1);
        KRAIT_CHECK(sg_res[0] == 7u);
        std::cout << "[OK] Direct SPIR-V Wave32 subgroup ops (V_READFIRSTLANE / V_MBCNT_LO) validated & executed\n";
    }

    /* 2c-iii. Raw GFX10.3 binary ISA stream (no GFX1 magic) decode + HLSL/Direct SPIR-V parity. */
    {
        Gfx10Assembler raw_as;
        raw_as.Emit(Gfx10Opcode::V_LSHLREV_B32, Gfx10Operand::Vgpr(1), Gfx10Operand::Int(2), Gfx10Operand::Vgpr(0));
        raw_as.Emit(Gfx10Opcode::BUFFER_LOAD_DWORD, Gfx10Operand::Vgpr(2), Gfx10Operand::Vgpr(1), {}, {}, 0);
        raw_as.Emit(Gfx10Opcode::S_WAITCNT);
        raw_as.Emit(Gfx10Opcode::V_FMA_F32, Gfx10Operand::Vgpr(3), Gfx10Operand::Vgpr(2),
                    Gfx10Operand::FloatBits(FloatToBits(2.0f)), Gfx10Operand::FloatBits(FloatToBits(1.0f)));
        raw_as.Emit(Gfx10Opcode::V_MIN_F32, Gfx10Operand::Vgpr(3), Gfx10Operand::Vgpr(3),
                    Gfx10Operand::FloatBits(FloatToBits(9.0f)));
        raw_as.Emit(Gfx10Opcode::V_MAX_F32, Gfx10Operand::Vgpr(3), Gfx10Operand::Vgpr(3),
                    Gfx10Operand::FloatBits(FloatToBits(3.0f)));
        raw_as.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Vgpr(1), Gfx10Operand::Vgpr(3), {}, 0);
        raw_as.Emit(Gfx10Opcode::S_ENDPGM);
        const auto raw_bytes = raw_as.EncodeRawRdna2();
        KRAIT_CHECK(raw_bytes.size() >= 4 && std::memcmp(raw_bytes.data(), "GFX1", 4) != 0);
        std::vector<Gfx10Instruction> decoded_raw;
        std::string dec_err;
        if (!Gfx10Decoder::Decode(raw_bytes.data(), raw_bytes.size(), decoded_raw, dec_err)) {
            std::cerr << "Raw GFX10.3 decode error: " << dec_err << "\n";
            return 14;
        }
        KRAIT_CHECK(decoded_raw.size() == raw_as.InstructionCount());
        KRAIT_CHECK(decoded_raw[3].opcode == Gfx10Opcode::V_FMA_F32);
        const uint32_t wg[3] = {8, 1, 1};
        const auto raw_krsh = SerializeKrshContainer(ShaderStage::Compute, 32, 2, wg, {}, raw_bytes);
        const auto raw_hlsl = pipe.TranslateContainer(raw_krsh.data(), raw_krsh.size(), true);
        if (!raw_hlsl.ok) {
            std::cerr << "Raw GFX10.3 HLSL error: " << raw_hlsl.error << "\n";
            return 15;
        }
        std::vector<uint32_t> raw_in(8);
        for (uint32_t i = 0; i < 8; ++i)
            raw_in[i] = FloatToBits(static_cast<float>(i));
        const auto raw_res = RunComputeShader(dev, raw_hlsl.spirv_words, raw_in, 1);
        for (uint32_t i = 0; i < 8; ++i) {
            const float expected = std::max(3.0f, std::min(9.0f, static_cast<float>(i) * 2.0f + 1.0f));
            KRAIT_CHECK(std::fabs(BitsToFloat(raw_res[i]) - expected) < 1e-4f);
        }
        std::cout << "[OK] Raw GFX10.3 binary ISA decode (no GFX1 magic) + HLSL Vulkan execution parity\n";
    }

    /* 2c-iv. Direct SPIR-V structured loop (sum 1..10 = 55). */
    {
        Gfx10Assembler lp;
        lp.Emit(Gfx10Opcode::S_MOV_B32, Gfx10Operand::Sgpr(0), Gfx10Operand::Int(0)); /* sum = 0 */
        lp.Emit(Gfx10Opcode::S_MOV_B32, Gfx10Operand::Sgpr(1), Gfx10Operand::Int(1)); /* i = 1 */
        const uint32_t hdr = lp.InstructionCount();
        lp.Emit(Gfx10Opcode::S_ADD_U32, Gfx10Operand::Sgpr(0), Gfx10Operand::Sgpr(0), Gfx10Operand::Sgpr(1));
        lp.Emit(Gfx10Opcode::S_ADD_U32, Gfx10Operand::Sgpr(1), Gfx10Operand::Sgpr(1), Gfx10Operand::Int(1));
        lp.Emit(Gfx10Opcode::S_CMP_LT_U32, {}, Gfx10Operand::Sgpr(1), Gfx10Operand::Int(11));
        lp.Emit(Gfx10Opcode::S_CBRANCH_SCC1, {}, {}, {}, {}, static_cast<int32_t>(hdr));
        lp.Emit(Gfx10Opcode::V_LSHLREV_B32, Gfx10Operand::Vgpr(2), Gfx10Operand::Int(2), Gfx10Operand::Vgpr(0));
        lp.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Vgpr(2), Gfx10Operand::Sgpr(0), {}, 0);
        lp.Emit(Gfx10Opcode::S_ENDPGM);
        const uint32_t wg[3] = {1, 1, 1};
        const auto lp_krsh = SerializeKrshContainer(ShaderStage::Compute, 32, 0, wg, {}, lp.Encode());
        const auto lp_s2 = pipe2.TranslateContainer(lp_krsh.data(), lp_krsh.size(), true);
        if (!lp_s2.ok) {
            std::cerr << "Direct SPIR-V loop error: " << lp_s2.error << "\n";
            return 16;
        }
        const auto lp_res = RunComputeShader(dev, lp_s2.spirv_words, {0u}, 1);
        KRAIT_CHECK(lp_res[0] == 55u);
        std::cout << "[OK] Direct SPIR-V OpLoopMerge structured loop sum(1..10) = 55\n";
    }

    /* 2c-v. Direct SPIR-V extended ALU opcodes + IR compaction check. */
    {
        Gfx10Assembler alu;
        alu.Emit(Gfx10Opcode::S_NOP);
        alu.Emit(Gfx10Opcode::S_WAITCNT);
        alu.Emit(Gfx10Opcode::S_CMP_EQ_U32, {}, Gfx10Operand::Int(1), Gfx10Operand::Int(2)); /* dead compare */
        alu.Emit(Gfx10Opcode::S_CMP_LT_I32, {}, Gfx10Operand::Int(-3), Gfx10Operand::Int(5));
        alu.Emit(Gfx10Opcode::S_CSELECT_B32, Gfx10Operand::Sgpr(0), Gfx10Operand::Int(42), Gfx10Operand::Int(99));
        alu.Emit(Gfx10Opcode::V_ADD3_U32, Gfx10Operand::Vgpr(1), Gfx10Operand::Sgpr(0), Gfx10Operand::Int(10),
                 Gfx10Operand::Int(3)); /* 55 */
        alu.Emit(Gfx10Opcode::V_LSHL_ADD_U32, Gfx10Operand::Vgpr(2), Gfx10Operand::Int(5), Gfx10Operand::Int(2),
                 Gfx10Operand::Int(7)); /* 27 */
        alu.Emit(Gfx10Opcode::V_MOV_B32, Gfx10Operand::Vgpr(3), Gfx10Operand::FloatBits(FloatToBits(1.0f)));
        alu.Emit(Gfx10Opcode::V_FMAC_F32, Gfx10Operand::Vgpr(3), Gfx10Operand::FloatBits(FloatToBits(2.0f)),
                 Gfx10Operand::FloatBits(FloatToBits(3.0f))); /* 7.0f */
        alu.Emit(Gfx10Opcode::V_MIN_F32, Gfx10Operand::Vgpr(4), Gfx10Operand::Vgpr(3),
                 Gfx10Operand::FloatBits(FloatToBits(5.0f))); /* 5.0f */
        alu.Emit(Gfx10Opcode::V_MAX_F32, Gfx10Operand::Vgpr(4), Gfx10Operand::Vgpr(4),
                 Gfx10Operand::FloatBits(FloatToBits(6.0f))); /* 6.0f */
        alu.Emit(Gfx10Opcode::V_MED3_F32, Gfx10Operand::Vgpr(5), Gfx10Operand::FloatBits(FloatToBits(2.0f)),
                 Gfx10Operand::FloatBits(FloatToBits(9.0f)), Gfx10Operand::FloatBits(FloatToBits(4.0f)));    /* 4.0f */
        alu.Emit(Gfx10Opcode::V_SIN_F32, Gfx10Operand::Vgpr(6), Gfx10Operand::FloatBits(FloatToBits(0.0f))); /* 0.0f */
        alu.Emit(Gfx10Opcode::V_DOT4_I32_I8, Gfx10Operand::Vgpr(7), Gfx10Operand::Lit(0x01020304u),
                 Gfx10Operand::Lit(0x010101FEu), Gfx10Operand::Int(10)); /* 1 + 2 + 3 - 8 + 10 = 8 */
        alu.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(0), Gfx10Operand::Vgpr(1), {}, 0);
        alu.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(4), Gfx10Operand::Vgpr(2), {}, 0);
        alu.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(8), Gfx10Operand::Vgpr(4), {}, 0);
        alu.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(12), Gfx10Operand::Vgpr(5), {}, 0);
        alu.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(16), Gfx10Operand::Vgpr(6), {}, 0);
        alu.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(20), Gfx10Operand::Vgpr(7), {}, 0);
        alu.Emit(Gfx10Opcode::S_ENDPGM);

        ParsedShaderContainer pc{};
        pc.stage = ShaderStage::Compute;
        pc.wave_size = 32;
        pc.workgroup_size[0] = 1;
        pc.workgroup_size[1] = 1;
        pc.workgroup_size[2] = 1;
        std::vector<Gfx10Instruction> decoded;
        std::string derr;
        const auto enc = alu.Encode();
        KRAIT_CHECK(Gfx10Decoder::Decode(enc.data(), enc.size(), decoded, derr));
        IrModule ir{};
        KRAIT_CHECK(SsaIrBuilder::Build(pc, decoded, ir, derr));
        KRAIT_CHECK(ir.insts.size() < decoded.size());
        KRAIT_CHECK(ir.opt_stats.eliminated_dead_ops >= 3);

        const uint32_t wg[3] = {1, 1, 1};
        const auto alu_krsh = SerializeKrshContainer(ShaderStage::Compute, 32, 0, wg, {}, enc);
        const auto alu_s2 = pipe2.TranslateContainer(alu_krsh.data(), alu_krsh.size(), true);
        if (!alu_s2.ok) {
            std::cerr << "Direct SPIR-V ALU error: " << alu_s2.error << "\n";
            return 17;
        }
        const auto alu_res = RunComputeShader(dev, alu_s2.spirv_words, std::vector<uint32_t>(6, 0), 1);
        KRAIT_CHECK(alu_res[0] == 55u);
        KRAIT_CHECK(alu_res[1] == 27u);
        KRAIT_CHECK(std::fabs(BitsToFloat(alu_res[2]) - 6.0f) < 1e-4f);
        KRAIT_CHECK(std::fabs(BitsToFloat(alu_res[3]) - 4.0f) < 1e-4f);
        KRAIT_CHECK(std::fabs(BitsToFloat(alu_res[4]) - 0.0f) < 1e-4f);
        KRAIT_CHECK(alu_res[5] == 8u);
        std::cout << "[OK] Direct SPIR-V ALU opcodes and IR compaction (" << decoded.size() << " -> " << ir.insts.size()
                  << " insts) verified\n";
    }

    /* 2c-vi. KRSG push-constant root signature + MIMG + subgroup shuffle validation. */
    {
        std::vector<uint8_t> krsg(16, 0);
        const uint32_t hdr[4] = {0x4753524Bu, 4u, 0u, 0u};
        std::memcpy(krsg.data(), hdr, sizeof(hdr));
        Gfx10Assembler mimg;
        mimg.Emit(Gfx10Opcode::V_MOV_B32, Gfx10Operand::Vgpr(4), Gfx10Operand::Sgpr(0));
        mimg.Emit(Gfx10Opcode::V_READLANE_B32, Gfx10Operand::Sgpr(4), Gfx10Operand::Vgpr(4), Gfx10Operand::Int(0));
        mimg.Emit(Gfx10Opcode::V_PERMLANE16_B32, Gfx10Operand::Vgpr(5), Gfx10Operand::Vgpr(4), Gfx10Operand::Int(1));
        mimg.Emit(Gfx10Opcode::IMAGE_LOAD, Gfx10Operand::Vgpr(8), Gfx10Operand::Vgpr(0), {}, {}, 0);
        mimg.Emit(Gfx10Opcode::IMAGE_STORE, {}, Gfx10Operand::Vgpr(0), Gfx10Operand::Vgpr(8), {}, 1);
        mimg.Emit(Gfx10Opcode::IMAGE_SAMPLE, Gfx10Operand::Vgpr(12), Gfx10Operand::Vgpr(0), {}, {}, 2);
        mimg.Emit(Gfx10Opcode::S_ENDPGM);
        const uint32_t wg[3] = {8, 1, 1};
        const auto m_krsh = SerializeKrshContainer(ShaderStage::Compute, 32, 4, wg, krsg, mimg.Encode());
        const auto m_s2 = pipe2.TranslateContainer(m_krsh.data(), m_krsh.size(), true);
        if (!m_s2.ok) {
            std::cerr << "Direct SPIR-V MIMG/KRSG validation error: " << m_s2.error << "\n";
            return 18;
        }
        std::cout << "[OK] Direct SPIR-V KRSG push constants, MIMG load/store/sample, and shuffle validated\n";
    }

    /* 2d. VS + PS rendering pair via both HLSL and Direct SPIR-V. */
    TestVertexPixelPair(dev, pipe);
    TestVertexPixelPair(dev, pipe2);

    /* 2e. Advanced RDNA2 features: MeshEXT, VRS Tier 2, Sampler Feedback, DXR 1.1 RayQuery. */
    {
        std::string verr;
        const auto mesh_spv = DirectSpirvEmitter::EmitMeshShaderTriangleExt();
        if (!HlslLifterCompiler::ValidateSpirv(mesh_spv, verr)) {
            std::cerr << "MeshEXT validation error: " << verr << "\n";
            return 20;
        }
        const auto vrs_spv = DirectSpirvEmitter::EmitVrsTier2VertexShader();
        if (!HlslLifterCompiler::ValidateSpirv(vrs_spv, verr)) {
            std::cerr << "VRS Tier 2 validation error: " << verr << "\n";
            return 21;
        }
        const auto fb_spv = DirectSpirvEmitter::EmitSamplerFeedbackCompute(2u);
        if (!HlslLifterCompiler::ValidateSpirv(fb_spv, verr)) {
            std::cerr << "Sampler Feedback validation error: " << verr << "\n";
            return 22;
        }
        const auto fb_res = RunComputeShader(dev, fb_spv, {5u}, 1);
        KRAIT_CHECK(fb_res[0] == 2u);
        const auto rq_spv = DirectSpirvEmitter::EmitRayQueryIntersectCompute();
        if (!HlslLifterCompiler::ValidateSpirv(rq_spv, verr)) {
            std::cerr << "RayQueryKHR validation error: " << verr << "\n";
            return 23;
        }
        std::cout << "[OK] Advanced RDNA2 SPIR-V 1.6 (MeshEXT, VRS Tier 2, Sampler Feedback=min-mip 2, RayQueryKHR)\n";
    }

    /* 2f. vkd3d_proton_xs.h ABI & crash handler diagnostics & KRAIT_STATS. */
    {
        static_assert(VKD3D_PROTON_XS_ABI_VERSION == 1u, "ABI version mismatch");
        vkd3d_xs_spirv_stage st{};
        st.stage = VK_SHADER_STAGE_COMPUTE_BIT;
        st.spirv_words = fma_s2.spirv_words.data();
        st.spirv_word_count = fma_s2.spirv_words.size();
        st.entry_point = "main";
        st.subgroup_size = 32;
        KRAIT_CHECK(st.spirv_word_count > 0);

        void* test_uma = XMemVirtualAlloc(nullptr, 65536, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
                                          KRAIT_PAGE_READWRITE);
        PIXBeginEvent(nullptr, 0xFF0000FFu, "ShadowPass");
        krait::CrashContext crash_ctx{};
        crash_ctx.signal_number = 11;
        crash_ctx.fault_va = reinterpret_cast<uint64_t>(test_uma) + 128;
        crash_ctx.instruction_ptr = 0x401000;
        const std::string report = krait::FormatCrashReport(crash_ctx);
        PIXEndEvent(nullptr);
        XMemVirtualFree(test_uma, 0, KRAIT_MEM_RELEASE);
        KRAIT_CHECK(report.find("uma_region=base:") != std::string::npos);
        KRAIT_CHECK(report.find("pix_breadcrumb=ShadowPass") != std::string::npos);

        KraitRuntimeStatsSnapshot stats{};
        KRAIT_CHECK(D3D12XGetRuntimeStats(&stats) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(stats.hlsl_compile_ms > 0.0 && stats.spirv_compile_ms > 0.0);
        std::cout << "[OK] vkd3d_proton_xs.h ABI, crash report formatter, and KRAIT_STATS verified\n";
    }

    /* 3. SHA-256 disk cache reload hit & CRC32 corruption rejection. */
    {
        ShaderPipeline reload_pipe;
        reload_pipe.SetPreferredBackend(ShaderBackend::Hlsl);
        KRAIT_CHECK(reload_pipe.OpenCache(cache_file.string()));
        const auto hit = reload_pipe.TranslateContainer(fma_krsh.data(), fma_krsh.size(), false);
        KRAIT_CHECK(hit.ok && hit.cache_hit && hit.spirv_words == fma_out.spirv_words);

        ShaderPipeline reload_pipe2;
        KRAIT_CHECK(reload_pipe2.PreferredBackend() == ShaderBackend::DirectSpirv);
        KRAIT_CHECK(reload_pipe2.OpenCache(cache_file2.string()));
        const auto hit2 = reload_pipe2.TranslateContainer(fma_krsh.data(), fma_krsh.size(), false);
        KRAIT_CHECK(hit2.ok && hit2.cache_hit && hit2.spirv_words == fma_s2.spirv_words);

        /* Corrupt a byte inside a separate cache copy and verify entry rejection. */
        const fs::path bad_cache = tmp_dir / "bad_cache.bin";
        fs::copy_file(cache_file, bad_cache, fs::copy_options::overwrite_existing);
        {
            std::fstream f(bad_cache, std::ios::in | std::ios::out | std::ios::binary);
            f.seekp(60);
            const char flip = static_cast<char>(0xFF);
            f.write(&flip, 1);
        }
        ShaderDiskCache dc;
        KRAIT_CHECK(dc.Open(bad_cache.string()));
        KRAIT_CHECK(dc.Stats().corrupt_entries_skipped >= 1);
    }
    std::cout << "[OK] SHA-256 disk cache persistence, hit-rate, and CRC32 corruption rejection\n";

    /* 4. End-to-end krait-run bake over synthetic SODB + KRSH game directory. */
    if (!krait_run.empty() && !bake_bin.empty()) {
        const fs::path game_dir = tmp_dir / "game";
        const fs::path data_dir = tmp_dir / "data";
        fs::create_directories(game_dir);
        {
            std::ofstream cfg(game_dir / "MicrosoftGame.config");
            cfg << "<Game configVersion=\"1\"><TitleId>CAFEBABE</TitleId>"
                   "<ExecutableList><Executable Name=\"a.exe\" TargetDeviceFamily=\"Scarlett\" "
                   "Id=\"Game\"/></ExecutableList></Game>";
        }
        {
            std::ofstream s(game_dir / "bundle.sodb", std::ios::binary);
            const auto bundle = SerializeSodbBundle({fma_krsh, lds_krsh});
            s.write(reinterpret_cast<const char*>(bundle.data()), static_cast<std::streamsize>(bundle.size()));
        }
        {
            std::ofstream k(game_dir / "vop3p.krsh", std::ios::binary);
            k.write(reinterpret_cast<const char*>(vop3p_krsh.data()), static_cast<std::streamsize>(vop3p_krsh.size()));
        }
        const std::string cmd = "\"" + krait_run + "\" bake \"" + game_dir.string() + "\" --data-dir \"" +
                                data_dir.string() + "\" --bake-bin \"" + bake_bin + "\" --backend=hlsl --threads=2";
        KRAIT_CHECK(std::system(cmd.c_str()) == 0);
        const fs::path baked_cache = data_dir / "shaders" / "CAFEBABE" / "cache_v1.bin";
        KRAIT_CHECK(fs::exists(baked_cache));
        ShaderDiskCache dc;
        KRAIT_CHECK(dc.Open(baked_cache.string()));
        KRAIT_CHECK(dc.Stats().entry_count == 3);
        std::cout << "[OK] krait-run bake pre-translated 3 shaders across 2 worker threads\n";
    }

    /* 5. Hardening regression tests: bounds, nesting depth, cache key, raw RDNA2, disk truncation. */
    {
        /* 5a. Oversized SODB entry count rejected without OOM. */
        std::vector<uint8_t> bad_sodb(12, 0);
        std::memcpy(bad_sodb.data(), "SODB", 4);
        const uint32_t ver = 1u;
        const uint32_t huge_cnt = 0x7FFFFFFFu;
        std::memcpy(bad_sodb.data() + 4, &ver, 4);
        std::memcpy(bad_sodb.data() + 8, &huge_cnt, 4);
        std::vector<ParsedShaderContainer> sodb_out;
        std::string serr;
        KRAIT_CHECK(!ParseSodbBundle(bad_sodb.data(), bad_sodb.size(), sodb_out, serr));

        /* 5b. Deeply nested SODB (> 8 levels) rejected cleanly. */
        std::vector<uint8_t> nested = fma_krsh;
        for (int depth = 0; depth < 10; ++depth) {
            nested = SerializeSodbBundle({nested});
        }
        ParsedShaderContainer nested_out{};
        KRAIT_CHECK(!ParseShaderContainer(nested.data(), nested.size(), nested_out, serr));

        /* 5c. Oversized GFX1 instruction count rejected cleanly. */
        std::vector<uint8_t> bad_gfx1(8, 0);
        std::memcpy(bad_gfx1.data(), "GFX1", 4);
        std::memcpy(bad_gfx1.data() + 4, &huge_cnt, 4);
        std::vector<Gfx10Instruction> dec_bad;
        KRAIT_CHECK(!Gfx10Decoder::Decode(bad_gfx1.data(), bad_gfx1.size(), dec_bad, serr));

        /* 5d. ComputeShaderCacheKey distinguishes workgroup_size and wave_size. */
        const std::vector<uint8_t> dummy_isa = {1, 2, 3, 4};
        const std::vector<uint8_t> dummy_rs = {5, 6};
        const uint32_t wg_a[3] = {8, 1, 1};
        const uint32_t wg_b[3] = {16, 1, 1};
        const auto k_base = ComputeShaderCacheKey(dummy_isa, dummy_rs, ShaderStage::Compute, 1u, 0u, wg_a, 32u);
        const auto k_wg = ComputeShaderCacheKey(dummy_isa, dummy_rs, ShaderStage::Compute, 1u, 0u, wg_b, 32u);
        const auto k_wave = ComputeShaderCacheKey(dummy_isa, dummy_rs, ShaderStage::Compute, 1u, 0u, wg_a, 64u);
        KRAIT_CHECK(k_base != k_wg);
        KRAIT_CHECK(k_base != k_wave);

        /* 5e. Raw RDNA2 encode/decode roundtrip for VOP1 trig/sqrt/not and V_READLANE_B32 dst. */
        Gfx10Assembler raw_a;
        raw_a.Emit(Gfx10Opcode::V_SIN_F32, Gfx10Operand::Vgpr(1), Gfx10Operand::Vgpr(0));
        raw_a.Emit(Gfx10Opcode::V_SQRT_F32, Gfx10Operand::Vgpr(2), Gfx10Operand::Vgpr(1));
        raw_a.Emit(Gfx10Opcode::V_NOT_B32, Gfx10Operand::Vgpr(3), Gfx10Operand::Vgpr(2));
        raw_a.Emit(Gfx10Opcode::V_READLANE_B32, Gfx10Operand::Sgpr(4), Gfx10Operand::Vgpr(3), Gfx10Operand::Int(0));
        raw_a.Emit(Gfx10Opcode::S_ENDPGM);
        const auto raw_bytes = raw_a.EncodeRawRdna2();
        std::vector<Gfx10Instruction> raw_dec;
        KRAIT_CHECK(Gfx10Decoder::DecodeRawRdna2(raw_bytes.data(), raw_bytes.size(), raw_dec, serr));
        KRAIT_CHECK(raw_dec.size() == 5);
        KRAIT_CHECK(raw_dec[0].opcode == Gfx10Opcode::V_SIN_F32);
        KRAIT_CHECK(raw_dec[1].opcode == Gfx10Opcode::V_SQRT_F32);
        KRAIT_CHECK(raw_dec[2].opcode == Gfx10Opcode::V_NOT_B32);
        KRAIT_CHECK(raw_dec[3].opcode == Gfx10Opcode::V_READLANE_B32);
        KRAIT_CHECK(raw_dec[3].dst.kind == OperandKind::Sgpr && raw_dec[3].dst.value == 4);

        /* 5f. ShaderDiskCache truncates partial trailing bytes so subsequent Store persists. */
        const fs::path trunc_cache = tmp_dir / "trunc_cache.bin";
        fs::copy_file(cache_file, trunc_cache, fs::copy_options::overwrite_existing);
        const uintmax_t orig_size = fs::file_size(trunc_cache);
        {
            std::ofstream tail(trunc_cache, std::ios::binary | std::ios::app);
            const char junk[5] = {0x11, 0x22, 0x33, 0x44, 0x55};
            tail.write(junk, sizeof(junk));
        }
        KRAIT_CHECK(fs::file_size(trunc_cache) == orig_size + 5);
        const std::vector<uint8_t> extra_bytes = {0x03, 0x02, 0x23, 0x07, 0x00, 0x06, 0x01, 0x00};
        {
            ShaderDiskCache dc;
            KRAIT_CHECK(dc.Open(trunc_cache.string()));
            KRAIT_CHECK(fs::file_size(trunc_cache) == orig_size);
            KRAIT_CHECK(dc.Store(k_wave, ShaderStage::Compute, 1u, extra_bytes));
        }
        {
            ShaderDiskCache dc2;
            KRAIT_CHECK(dc2.Open(trunc_cache.string()));
            ShaderCacheEntry got_orig{};
            ShaderCacheEntry got_extra{};
            KRAIT_CHECK(dc2.Lookup(fma_out.cache_key, got_orig));
            KRAIT_CHECK(got_orig.bytes.size() == fma_out.spirv_words.size() * 4);
            KRAIT_CHECK(dc2.Lookup(k_wave, got_extra));
            KRAIT_CHECK(got_extra.bytes == extra_bytes);
        }
        std::cout << "[OK] Shader container/ISA bounds, cache key, raw RDNA2, and truncation regression tests\n";
    }

    /* 6. Extended shader hardening regressions (DXBC overlap, KRSH stage, disk cache, CFG, bindings, regs >= 32). */
    {
        /* 6a. DXBC with duplicate/overlapping chunk offsets is rejected cleanly. */
        std::vector<uint8_t> dup_dxbc(52, 0);
        std::memcpy(dup_dxbc.data(), "DXBC", 4);
        const uint32_t dxbc_ver = 1u;
        const uint32_t dxbc_total = static_cast<uint32_t>(dup_dxbc.size());
        const uint32_t dup_count = 2u;
        const uint32_t dup_off = 40u;
        const uint32_t chunk_sz = 4u;
        std::memcpy(dup_dxbc.data() + 20, &dxbc_ver, 4);
        std::memcpy(dup_dxbc.data() + 24, &dxbc_total, 4);
        std::memcpy(dup_dxbc.data() + 28, &dup_count, 4);
        std::memcpy(dup_dxbc.data() + 32, &dup_off, 4);
        std::memcpy(dup_dxbc.data() + 36, &dup_off, 4);
        std::memcpy(dup_dxbc.data() + 40, "DXIL", 4);
        std::memcpy(dup_dxbc.data() + 44, &chunk_sz, 4);
        ParsedShaderContainer dup_out{};
        std::string rerr;
        KRAIT_CHECK(!ParseShaderContainer(dup_dxbc.data(), dup_dxbc.size(), dup_out, rerr));

        /* 6b. KRSH with out-of-range stage_val is rejected cleanly. */
        auto bad_krsh = fma_krsh;
        const uint32_t bad_stage = 99u;
        std::memcpy(bad_krsh.data() + 8, &bad_stage, 4);
        KRAIT_CHECK(!ParseShaderContainer(bad_krsh.data(), bad_krsh.size(), dup_out, rerr));

        /* 6c. TranslateParsed rejects ContainerLane::Unknown. */
        ParsedShaderContainer unk{};
        unk.lane = ContainerLane::Unknown;
        const auto unk_res = pipe2.TranslateParsed(unk, false);
        KRAIT_CHECK(!unk_res.ok);

        /* 6d. ShaderDiskCache off-by-48 partial header truncation & < 8-byte recovery. */
        const fs::path hdr48_cache = tmp_dir / "hdr48_cache.bin";
        fs::copy_file(cache_file, hdr48_cache, fs::copy_options::overwrite_existing);
        const uintmax_t h_orig = fs::file_size(hdr48_cache);
        {
            std::ofstream tail(hdr48_cache, std::ios::binary | std::ios::app);
            std::vector<uint8_t> partial(48 + 4, 0u);
            const uint32_t big_sz = 1024u;
            std::memcpy(partial.data() + 40, &big_sz, 4);
            tail.write(reinterpret_cast<const char*>(partial.data()), static_cast<std::streamsize>(partial.size()));
        }
        const std::vector<uint8_t> sentinel = {0x03, 0x02, 0x23, 0x07, 0x00, 0x06, 0x01, 0x00};
        ShaderCacheKey k_sent{};
        k_sent.digest[0] = 0xABu;
        {
            ShaderDiskCache dc;
            KRAIT_CHECK(dc.Open(hdr48_cache.string()));
            KRAIT_CHECK(fs::file_size(hdr48_cache) == h_orig);
            KRAIT_CHECK(dc.Store(k_sent, ShaderStage::Compute, 1u, sentinel));
        }
        {
            ShaderDiskCache dc2;
            KRAIT_CHECK(dc2.Open(hdr48_cache.string()));
            ShaderCacheEntry got{};
            KRAIT_CHECK(dc2.Lookup(k_sent, got) && got.bytes == sentinel);
        }

        const fs::path short_cache = tmp_dir / "short_cache.bin";
        {
            std::ofstream sf(short_cache, std::ios::binary | std::ios::trunc);
            const char tiny[3] = {'K', 'R', 'S'};
            sf.write(tiny, sizeof(tiny));
        }
        {
            ShaderDiskCache dc;
            KRAIT_CHECK(dc.Open(short_cache.string()));
            KRAIT_CHECK(dc.Store(k_sent, ShaderStage::Compute, 1u, sentinel));
        }
        {
            ShaderDiskCache dc2;
            KRAIT_CHECK(dc2.Open(short_cache.string()));
            ShaderCacheEntry got{};
            KRAIT_CHECK(dc2.Lookup(k_sent, got) && got.bytes == sentinel);
        }

        /* 6e. Raw RDNA2 rejects truncated literal, unknown sub-op, unsupported format; round-trips new ops. */
        const uint8_t trunc_lit[4] = {0xFFu, 0x03u, 0x80u, 0xBEu}; /* s_mov_b32 s0, lit32 (missing lit) */
        std::vector<Gfx10Instruction> rdec;
        KRAIT_CHECK(!Gfx10Decoder::DecodeRawRdna2(trunc_lit, sizeof(trunc_lit), rdec, rerr));
        const uint8_t bad_fmt[4] = {0x00u, 0x00u, 0x00u, 0xF8u}; /* unsupported major encoding */
        KRAIT_CHECK(!Gfx10Decoder::DecodeRawRdna2(bad_fmt, sizeof(bad_fmt), rdec, rerr));

        Gfx10Assembler rtx;
        rtx.Emit(Gfx10Opcode::S_MIN_I32, Gfx10Operand::Sgpr(0), Gfx10Operand::Int(1), Gfx10Operand::Int(2));
        rtx.Emit(Gfx10Opcode::S_OR_B64, Gfx10Operand::Sgpr(2), Gfx10Operand::Sgpr(0), Gfx10Operand::Sgpr(1));
        rtx.Emit(Gfx10Opcode::BUFFER_STORE_DWORDX4, {}, Gfx10Operand::Vgpr(0), Gfx10Operand::Vgpr(4), {}, 0);
        rtx.Emit(Gfx10Opcode::S_ENDPGM);
        const auto rtx_bytes = rtx.EncodeRawRdna2();
        KRAIT_CHECK(!rtx_bytes.empty());
        KRAIT_CHECK(Gfx10Decoder::DecodeRawRdna2(rtx_bytes.data(), rtx_bytes.size(), rdec, rerr));
        KRAIT_CHECK(rdec.size() == 4);
        KRAIT_CHECK(rdec[0].opcode == Gfx10Opcode::S_MIN_I32);
        KRAIT_CHECK(rdec[1].opcode == Gfx10Opcode::S_OR_B64);
        KRAIT_CHECK(rdec[2].opcode == Gfx10Opcode::BUFFER_STORE_DWORDX4);

        /* 6f. Registers >= 32 (v40, s40) do not alias v8/s8 on both Direct SPIR-V and HLSL. */
        {
            Gfx10Assembler hr;
            hr.Emit(Gfx10Opcode::S_MOV_B32, Gfx10Operand::Sgpr(8), Gfx10Operand::Int(11));
            hr.Emit(Gfx10Opcode::S_MOV_B32, Gfx10Operand::Sgpr(40), Gfx10Operand::Int(77));
            hr.Emit(Gfx10Opcode::V_MOV_B32, Gfx10Operand::Vgpr(8), Gfx10Operand::Int(3));
            hr.Emit(Gfx10Opcode::V_MOV_B32, Gfx10Operand::Vgpr(40), Gfx10Operand::Int(5));
            hr.Emit(Gfx10Opcode::V_ADD_NC_U32, Gfx10Operand::Vgpr(1), Gfx10Operand::Sgpr(8), Gfx10Operand::Sgpr(40));
            hr.Emit(Gfx10Opcode::V_ADD_NC_U32, Gfx10Operand::Vgpr(1), Gfx10Operand::Vgpr(1), Gfx10Operand::Vgpr(8));
            hr.Emit(Gfx10Opcode::V_ADD_NC_U32, Gfx10Operand::Vgpr(1), Gfx10Operand::Vgpr(1), Gfx10Operand::Vgpr(40));
            hr.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(0), Gfx10Operand::Vgpr(1), {}, 0);
            hr.Emit(Gfx10Opcode::S_ENDPGM);
            const uint32_t wg[3] = {1, 1, 1};
            const auto hr_krsh = SerializeKrshContainer(ShaderStage::Compute, 32, 0, wg, {}, hr.Encode());
            const auto hr_spv = pipe2.TranslateContainer(hr_krsh.data(), hr_krsh.size(), true);
            const auto hr_hlsl = pipe.TranslateContainer(hr_krsh.data(), hr_krsh.size(), true);
            KRAIT_CHECK(hr_spv.ok && hr_hlsl.ok);
            const auto r_spv = RunComputeShader(dev, hr_spv.spirv_words, {0u}, 1);
            const auto r_hlsl = RunComputeShader(dev, hr_hlsl.spirv_words, {0u}, 1);
            KRAIT_CHECK(r_spv[0] == 96u && r_hlsl[0] == 96u);
        }

        /* 6g. Forward S_CBRANCH_SCC0 & S_BRANCH pass spirv-val and execute accurately. */
        {
            Gfx10Assembler fb;
            fb.Emit(Gfx10Opcode::S_MOV_B32, Gfx10Operand::Sgpr(0), Gfx10Operand::Int(10));
            fb.Emit(Gfx10Opcode::S_CMP_EQ_U32, {}, Gfx10Operand::Int(1), Gfx10Operand::Int(1)); /* scc = 1 */
            const uint32_t br0 = fb.InstructionCount();
            fb.Emit(Gfx10Opcode::S_CBRANCH_SCC0);
            fb.Emit(Gfx10Opcode::S_ADD_U32, Gfx10Operand::Sgpr(0), Gfx10Operand::Sgpr(0), Gfx10Operand::Int(5));
            fb.PatchBranch(br0, static_cast<int32_t>(fb.InstructionCount()));
            const uint32_t br1 = fb.InstructionCount();
            fb.Emit(Gfx10Opcode::S_BRANCH);
            fb.Emit(Gfx10Opcode::S_ADD_U32, Gfx10Operand::Sgpr(0), Gfx10Operand::Sgpr(0), Gfx10Operand::Int(100));
            fb.PatchBranch(br1, static_cast<int32_t>(fb.InstructionCount()));
            fb.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(0), Gfx10Operand::Sgpr(0), {}, 0);
            fb.Emit(Gfx10Opcode::S_ENDPGM);
            const uint32_t wg[3] = {1, 1, 1};
            const auto fb_krsh = SerializeKrshContainer(ShaderStage::Compute, 32, 0, wg, {}, fb.Encode());
            const auto fb_spv = pipe2.TranslateContainer(fb_krsh.data(), fb_krsh.size(), true);
            KRAIT_CHECK(fb_spv.ok);
            const auto fb_res = RunComputeShader(dev, fb_spv.spirv_words, {0u}, 1);
            KRAIT_CHECK(fb_res[0] == 15u);
        }

        /* 6h. Reject overlapping loops, out-of-bounds branches, set-0 collisions, and non-reg IMAGE_LOAD. */
        {
            Gfx10Assembler bad_br;
            bad_br.Emit(Gfx10Opcode::S_BRANCH, {}, {}, {}, {}, 99);
            bad_br.Emit(Gfx10Opcode::S_ENDPGM);
            const uint32_t wg[3] = {1, 1, 1};
            const auto bad_br_krsh = SerializeKrshContainer(ShaderStage::Compute, 32, 0, wg, {}, bad_br.Encode());
            KRAIT_CHECK(!pipe2.TranslateContainer(bad_br_krsh.data(), bad_br_krsh.size(), false).ok);

            ParsedShaderContainer pc{};
            pc.stage = ShaderStage::Compute;
            pc.wave_size = 32;
            pc.workgroup_size[0] = 1;
            pc.workgroup_size[1] = 1;
            pc.workgroup_size[2] = 1;
            IrModule ov_ir{};
            ov_ir.stage = ShaderStage::Compute;
            ov_ir.workgroup_size[0] = 1;
            ov_ir.workgroup_size[1] = 1;
            ov_ir.workgroup_size[2] = 1;
            ov_ir.insts.resize(6);
            ov_ir.loop_regions.push_back({0u, 3u, 4u});
            ov_ir.loop_regions.push_back({2u, 5u, 6u});
            KRAIT_CHECK(!DirectSpirvEmitter::EmitFromModule(ov_ir).ok);

            Gfx10Assembler coll;
            coll.Emit(Gfx10Opcode::BUFFER_STORE_DWORD, {}, Gfx10Operand::Int(0), Gfx10Operand::Int(1), {}, 0);
            coll.Emit(Gfx10Opcode::IMAGE_LOAD, Gfx10Operand::Vgpr(4), Gfx10Operand::Vgpr(0), {}, {}, 0);
            coll.Emit(Gfx10Opcode::S_ENDPGM);
            const auto coll_krsh = SerializeKrshContainer(ShaderStage::Compute, 32, 0, wg, {}, coll.Encode());
            KRAIT_CHECK(!pipe2.TranslateContainer(coll_krsh.data(), coll_krsh.size(), false).ok);

            Gfx10Assembler bad_img;
            bad_img.Emit(Gfx10Opcode::IMAGE_LOAD, Gfx10Operand::Vgpr(4), Gfx10Operand::Int(0), {}, {}, 0);
            bad_img.Emit(Gfx10Opcode::S_ENDPGM);
            const auto bad_img_krsh = SerializeKrshContainer(ShaderStage::Compute, 32, 0, wg, {}, bad_img.Encode());
            KRAIT_CHECK(!pipe2.TranslateContainer(bad_img_krsh.data(), bad_img_krsh.size(), false).ok);
        }

        /* 6i. SsaIrBuilder::Optimize updates ins.format after constant folding. */
        {
            Gfx10Assembler fold;
            fold.Emit(Gfx10Opcode::S_ADD_U32, Gfx10Operand::Sgpr(0), Gfx10Operand::Int(2), Gfx10Operand::Int(3));
            fold.Emit(Gfx10Opcode::V_ADD_NC_U32, Gfx10Operand::Vgpr(1), Gfx10Operand::Int(4), Gfx10Operand::Int(5));
            fold.Emit(Gfx10Opcode::S_ENDPGM);
            std::vector<Gfx10Instruction> fdec;
            const auto fenc = fold.Encode();
            KRAIT_CHECK(Gfx10Decoder::Decode(fenc.data(), fenc.size(), fdec, rerr));
            ParsedShaderContainer pc{};
            pc.stage = ShaderStage::Compute;
            pc.wave_size = 32;
            pc.workgroup_size[0] = 1;
            pc.workgroup_size[1] = 1;
            pc.workgroup_size[2] = 1;
            IrModule fir{};
            KRAIT_CHECK(SsaIrBuilder::Build(pc, fdec, fir, rerr));
            KRAIT_CHECK(fir.insts.size() == 3);
            KRAIT_CHECK(fir.insts[0].opcode == Gfx10Opcode::S_MOV_B32 && fir.insts[0].format == Gfx10Format::SOP1);
            KRAIT_CHECK(fir.insts[1].opcode == Gfx10Opcode::V_MOV_B32 && fir.insts[1].format == Gfx10Format::VOP1);
        }

        /* 6j. krait-shader-bake returns non-zero for nonexistent directory. */
        if (!bake_bin.empty()) {
            const std::string bad_cmd = "\"" + bake_bin + "\" \"" + (tmp_dir / "does_not_exist").string() +
                                        "\" --cache \"" + (tmp_dir / "no.bin").string() + "\" >/dev/null 2>&1";
            KRAIT_CHECK(std::system(bad_cmd.c_str()) != 0);
        }
        std::cout << "[OK] Extended shader hardening regression tests passed\n";
    }

    D3D12XRelease(dev_h);
    fs::remove_all(tmp_dir);
    return 0;
}
