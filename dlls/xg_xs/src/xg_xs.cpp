// SPDX-License-Identifier: GPL-3.0-only
#include "krait/xg_xs.hpp"

#include <algorithm>
#include <climits>
#include <cstring>
#include <memory>

#include "xg_detile_spv.hpp"

namespace krait {

namespace {

struct DetilePushConstants {
    uint32_t width_elems;
    uint32_t height_elems;
    uint32_t bytes_per_elem;
    uint32_t linear_row_pitch;
    uint32_t tiled_row_tiles;
    uint32_t tile_width_elems;
    uint32_t tile_height_elems;
    uint32_t tile_bytes;
    uint32_t w_bits;
    uint32_t h_bits;
    uint32_t variant;
    uint32_t pipe_shift;
    uint32_t pipe_mask;
    uint32_t base_pipe_xor;
    uint32_t direction;
    uint32_t tiled_row_pitch;
};

struct XgTextureComputer {
    KraitXgTexture2DDesc desc{};
    KraitXgTextureLayout layout{};
    bool is_3d = false;
    uint32_t depth = 1u;
};

} // namespace

XgGpuDetiler::~XgGpuDetiler() {
    Shutdown();
}

bool XgGpuDetiler::Initialize(VkDevice device) {
    Shutdown();
    device_ = device;
    if (device_ == VK_NULL_HANDLE) {
        return false;
    }

    VkDescriptorSetLayoutBinding bindings[2]{};
    bindings[0].binding = 0;
    bindings[0].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    bindings[0].descriptorCount = 1;
    bindings[0].stageFlags = VK_SHADER_STAGE_COMPUTE_BIT;
    bindings[1].binding = 1;
    bindings[1].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    bindings[1].descriptorCount = 1;
    bindings[1].stageFlags = VK_SHADER_STAGE_COMPUTE_BIT;

    VkDescriptorSetLayoutCreateInfo dsl_ci{};
    dsl_ci.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    dsl_ci.bindingCount = 2;
    dsl_ci.pBindings = bindings;
    if (vkCreateDescriptorSetLayout(device_, &dsl_ci, nullptr, &dsl_) != VK_SUCCESS) {
        Shutdown();
        return false;
    }

    VkPushConstantRange pcr{};
    pcr.stageFlags = VK_SHADER_STAGE_COMPUTE_BIT;
    pcr.offset = 0;
    pcr.size = sizeof(DetilePushConstants);

    VkPipelineLayoutCreateInfo pl_ci{};
    pl_ci.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pl_ci.setLayoutCount = 1;
    pl_ci.pSetLayouts = &dsl_;
    pl_ci.pushConstantRangeCount = 1;
    pl_ci.pPushConstantRanges = &pcr;
    if (vkCreatePipelineLayout(device_, &pl_ci, nullptr, &pipeline_layout_) != VK_SUCCESS) {
        Shutdown();
        return false;
    }

    VkShaderModuleCreateInfo sm_ci{};
    sm_ci.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    sm_ci.codeSize = sizeof(kXgDetileSpv);
    sm_ci.pCode = kXgDetileSpv;

    VkShaderModule mod = VK_NULL_HANDLE;
    if (vkCreateShaderModule(device_, &sm_ci, nullptr, &mod) != VK_SUCCESS) {
        Shutdown();
        return false;
    }

    VkComputePipelineCreateInfo cp_ci{};
    cp_ci.sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO;
    cp_ci.stage.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    cp_ci.stage.stage = VK_SHADER_STAGE_COMPUTE_BIT;
    cp_ci.stage.module = mod;
    cp_ci.stage.pName = "main";
    cp_ci.layout = pipeline_layout_;

    const VkResult res = vkCreateComputePipelines(device_, VK_NULL_HANDLE, 1, &cp_ci, nullptr, &pipeline_);
    vkDestroyShaderModule(device_, mod, nullptr);
    if (res != VK_SUCCESS) {
        Shutdown();
        return false;
    }

    constexpr uint32_t kSetsPerPool = 64u;
    VkDescriptorPoolSize pool_size{};
    pool_size.type = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    pool_size.descriptorCount = kSetsPerPool * 2u;

    VkDescriptorPoolCreateInfo pool_ci{};
    pool_ci.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    pool_ci.maxSets = kSetsPerPool;
    pool_ci.poolSizeCount = 1;
    pool_ci.pPoolSizes = &pool_size;
    VkDescriptorPool pool = VK_NULL_HANDLE;
    if (vkCreateDescriptorPool(device_, &pool_ci, nullptr, &pool) != VK_SUCCESS) {
        Shutdown();
        return false;
    }
    pools_.push_back(pool);
    return true;
}

void XgGpuDetiler::Shutdown() {
    std::lock_guard<std::mutex> lock(mu_);
    if (device_ != VK_NULL_HANDLE) {
        for (VkDescriptorPool p : pools_) {
            if (p != VK_NULL_HANDLE) {
                vkDestroyDescriptorPool(device_, p, nullptr);
            }
        }
        if (pipeline_ != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, pipeline_, nullptr);
        }
        if (pipeline_layout_ != VK_NULL_HANDLE) {
            vkDestroyPipelineLayout(device_, pipeline_layout_, nullptr);
        }
        if (dsl_ != VK_NULL_HANDLE) {
            vkDestroyDescriptorSetLayout(device_, dsl_, nullptr);
        }
    }
    pools_.clear();
    pipeline_ = VK_NULL_HANDLE;
    pipeline_layout_ = VK_NULL_HANDLE;
    dsl_ = VK_NULL_HANDLE;
    device_ = VK_NULL_HANDLE;
}

bool XgGpuDetiler::AllocateDescriptorSetLocked(VkDescriptorSet& out_set) {
    out_set = VK_NULL_HANDLE;
    if (device_ == VK_NULL_HANDLE || dsl_ == VK_NULL_HANDLE) {
        return false;
    }
    if (!pools_.empty()) {
        VkDescriptorSetAllocateInfo alloc_ci{};
        alloc_ci.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        alloc_ci.descriptorPool = pools_.back();
        alloc_ci.descriptorSetCount = 1u;
        alloc_ci.pSetLayouts = &dsl_;
        const VkResult rc = vkAllocateDescriptorSets(device_, &alloc_ci, &out_set);
        if (rc == VK_SUCCESS) {
            return true;
        }
        if (rc != VK_ERROR_OUT_OF_POOL_MEMORY && rc != VK_ERROR_FRAGMENTED_POOL) {
            return false;
        }
    }
    constexpr uint32_t kSetsPerPool = 64u;
    VkDescriptorPoolSize pool_size{};
    pool_size.type = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    pool_size.descriptorCount = kSetsPerPool * 2u;

    VkDescriptorPoolCreateInfo pool_ci{};
    pool_ci.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    pool_ci.maxSets = kSetsPerPool;
    pool_ci.poolSizeCount = 1;
    pool_ci.pPoolSizes = &pool_size;
    VkDescriptorPool pool = VK_NULL_HANDLE;
    if (vkCreateDescriptorPool(device_, &pool_ci, nullptr, &pool) != VK_SUCCESS) {
        return false;
    }
    pools_.push_back(pool);
    VkDescriptorSetAllocateInfo alloc_ci{};
    alloc_ci.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
    alloc_ci.descriptorPool = pool;
    alloc_ci.descriptorSetCount = 1u;
    alloc_ci.pSetLayouts = &dsl_;
    return vkAllocateDescriptorSets(device_, &alloc_ci, &out_set) == VK_SUCCESS;
}

bool XgGpuDetiler::RecordConvert(VkCommandBuffer cmd, VkBuffer src_buffer, uint64_t src_offset, uint64_t src_range,
                                 VkBuffer dst_buffer, uint64_t dst_offset, uint64_t dst_range,
                                 const KraitXgTexture2DDesc& desc, const KraitXgTextureLayout& layout,
                                 uint32_t mip_level, uint32_t array_slice, uint32_t linear_row_pitch,
                                 bool linear_to_tiled) {
    if (!IsReady() || cmd == VK_NULL_HANDLE || src_buffer == VK_NULL_HANDLE || dst_buffer == VK_NULL_HANDLE ||
        mip_level >= layout.mip_levels || array_slice >= layout.array_size) {
        return false;
    }
    KraitXgFormatInfo fmt{};
    Gfx10TileParams tp{};
    if (!AddrLibGfx10::QueryFormatInfo(desc.format, fmt) ||
        !AddrLibGfx10::ComputeTileParams(layout.swizzle_mode, fmt.bytes_per_element, layout.device_type, tp)) {
        return false;
    }
    if ((fmt.bytes_per_element & 3u) != 0u) {
        return false;
    }

    const KraitXgMipLayout& m = layout.mips[mip_level];
    if (m.width_elements == 0u || m.height_elements == 0u || (m.reserved != 0u && array_slice >= m.reserved)) {
        return false;
    }
    const uint64_t min_row_bytes = static_cast<uint64_t>(m.width_elements) * fmt.bytes_per_element;
    if ((linear_row_pitch & 3u) != 0u || static_cast<uint64_t>(linear_row_pitch) < min_row_bytes) {
        return false;
    }
    if (layout.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR &&
        ((m.row_pitch_bytes & 3u) != 0u || static_cast<uint64_t>(m.row_pitch_bytes) < min_row_bytes)) {
        return false;
    }
    const uint64_t linear_required = static_cast<uint64_t>(linear_row_pitch) * m.height_elements;
    const uint64_t tiled_required = m.slice_pitch_bytes;
    if (linear_required == 0u || linear_required > UINT32_MAX || tiled_required == 0u || tiled_required > UINT32_MAX) {
        return false;
    }
    const uint64_t min_src = linear_to_tiled ? linear_required : tiled_required;
    const uint64_t min_dst = linear_to_tiled ? tiled_required : linear_required;
    if (src_range < min_src || dst_range < min_dst) {
        return false;
    }

    VkDescriptorSet set = VK_NULL_HANDLE;
    {
        std::lock_guard<std::mutex> lock(mu_);
        if (!AllocateDescriptorSetLocked(set)) {
            return false;
        }
        VkDescriptorBufferInfo src_info{src_buffer, src_offset, src_range};
        VkDescriptorBufferInfo dst_info{dst_buffer, dst_offset, dst_range};
        VkWriteDescriptorSet writes[2]{};
        writes[0].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        writes[0].dstSet = set;
        writes[0].dstBinding = 0;
        writes[0].descriptorCount = 1;
        writes[0].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
        writes[0].pBufferInfo = &src_info;
        writes[1].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        writes[1].dstSet = set;
        writes[1].dstBinding = 1;
        writes[1].descriptorCount = 1;
        writes[1].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
        writes[1].pBufferInfo = &dst_info;
        vkUpdateDescriptorSets(device_, 2, writes, 0, nullptr);
    }

    DetilePushConstants pc{};
    pc.width_elems = m.width_elements;
    pc.height_elems = m.height_elements;
    pc.bytes_per_elem = fmt.bytes_per_element;
    pc.linear_row_pitch = linear_row_pitch;
    pc.tiled_row_tiles = (tp.tile_width_elements > 0u) ? (m.padded_width_elements / tp.tile_width_elements) : 1u;
    pc.tile_width_elems = tp.tile_width_elements;
    pc.tile_height_elems = tp.tile_height_elements;
    pc.tile_bytes = tp.tile_bytes;
    pc.w_bits = tp.w_bits;
    pc.h_bits = tp.h_bits;
    pc.variant = tp.variant;
    pc.pipe_shift = tp.pipe_shift;
    pc.pipe_mask = tp.pipe_mask;
    pc.base_pipe_xor =
        AddrLibGfx10::ComputePipeXorForMip(layout.swizzle_mode, layout.device_type, mip_level, array_slice);
    pc.direction = linear_to_tiled ? 0u : 1u;
    pc.tiled_row_pitch = (layout.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR) ? m.row_pitch_bytes : 0u;

    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline_layout_, 0, 1, &set, 0, nullptr);
    vkCmdPushConstants(cmd, pipeline_layout_, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(pc), &pc);

    const uint32_t gx = (m.width_elements + 7u) / 8u;
    const uint32_t gy = (m.height_elements + 7u) / 8u;
    vkCmdDispatch(cmd, gx, gy, 1u);
    return true;
}

} // namespace krait

extern "C" {

KRAIT_MS_ABI int32_t XGGetFormatInfo(uint32_t format, struct KraitXgFormatInfo* out_info) {
    if (!out_info) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    return krait::AddrLibGfx10::QueryFormatInfo(format, *out_info) ? KRAIT_STATUS_SUCCESS : KRAIT_STATUS_NOT_SUPPORTED;
}

KRAIT_MS_ABI int32_t XGCreateTexture2DComputer(const struct KraitXgTexture2DDesc* desc, uint32_t device_type,
                                               KraitXgComputerHandle* out_computer) {
    if (!desc || !out_computer) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto computer = std::make_unique<krait::XgTextureComputer>();
    computer->desc = *desc;
    if (!krait::AddrLibGfx10::ComputeSurfaceLayout(*desc, device_type, computer->layout)) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_computer = computer.release();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void XGReleaseTextureComputer(KraitXgComputerHandle computer) {
    delete static_cast<krait::XgTextureComputer*>(computer);
}

KRAIT_MS_ABI uint32_t XGSuggestSwizzleMode(uint32_t format, uint32_t bind_flags, uint32_t sample_count) {
    if (sample_count > 1u) {
        return KRAIT_XG_SWIZZLE_64KB_R_X;
    }
    if (bind_flags & KRAIT_XG_BIND_DISPLAY) {
        return KRAIT_XG_SWIZZLE_64KB_D_X;
    }
    if (bind_flags & (KRAIT_XG_BIND_RENDER_TARGET | KRAIT_XG_BIND_DEPTH_STENCIL)) {
        return KRAIT_XG_SWIZZLE_64KB_R_X;
    }
    KraitXgFormatInfo info{};
    if (krait::AddrLibGfx10::QueryFormatInfo(format, info) && info.is_block_compressed) {
        return KRAIT_XG_SWIZZLE_64KB_S_X;
    }
    return KRAIT_XG_SWIZZLE_64KB_R_X;
}

KRAIT_MS_ABI int32_t XGComputeTexture2DLayout(KraitXgComputerHandle computer, struct KraitXgTextureLayout* out_layout) {
    if (!computer || !out_layout) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_layout = static_cast<const krait::XgTextureComputer*>(computer)->layout;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XGCopyTexture2DLinearToTiled(KraitXgComputerHandle computer, uint32_t mip_level,
                                                  uint32_t array_slice, const void* linear_src,
                                                  uint32_t linear_row_pitch, void* tiled_dst, uint64_t tiled_dst_size) {
    if (!computer) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* c = static_cast<const krait::XgTextureComputer*>(computer);
    return krait::AddrLibGfx10::CopyLinearToTiledCpu(c->desc, c->layout, mip_level, array_slice, linear_src,
                                                     linear_row_pitch, tiled_dst, tiled_dst_size)
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t XGCopyTexture2DTiledToLinear(KraitXgComputerHandle computer, uint32_t mip_level,
                                                  uint32_t array_slice, const void* tiled_src, uint64_t tiled_src_size,
                                                  void* linear_dst, uint32_t linear_row_pitch) {
    if (!computer) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* c = static_cast<const krait::XgTextureComputer*>(computer);
    return krait::AddrLibGfx10::CopyTiledToLinearCpu(c->desc, c->layout, mip_level, array_slice, tiled_src,
                                                     tiled_src_size, linear_dst, linear_row_pitch)
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t XGCreateTexture3DComputer(const struct KraitXgTexture3DDesc* desc, uint32_t device_type,
                                               KraitXgComputerHandle* out_computer) {
    if (!desc || !out_computer) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto computer = std::make_unique<krait::XgTextureComputer>();
    computer->desc = {desc->width,  desc->height,       desc->depth,      desc->mip_levels,
                      desc->format, desc->swizzle_mode, desc->bind_flags, 1u};
    computer->is_3d = true;
    computer->depth = desc->depth;
    if (!krait::AddrLibGfx10::ComputeSurfaceLayout3D(*desc, device_type, computer->layout)) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_computer = computer.release();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XGComputeTexture3DLayout(KraitXgComputerHandle computer, struct KraitXgTextureLayout* out_layout) {
    return XGComputeTexture2DLayout(computer, out_layout);
}

KRAIT_MS_ABI int32_t XGCopyTexture3DLinearToTiled(KraitXgComputerHandle computer, uint32_t mip_level,
                                                  uint32_t depth_slice, const void* linear_src,
                                                  uint32_t linear_row_pitch, void* tiled_dst, uint64_t tiled_dst_size) {
    if (!computer) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* c = static_cast<const krait::XgTextureComputer*>(computer);
    if (c->is_3d && mip_level < c->layout.mip_levels) {
        const uint32_t mip_d = std::max(1u, c->depth >> mip_level);
        if (depth_slice >= mip_d) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
    }
    return XGCopyTexture2DLinearToTiled(computer, mip_level, depth_slice, linear_src, linear_row_pitch, tiled_dst,
                                        tiled_dst_size);
}

KRAIT_MS_ABI int32_t XGCopyTexture3DTiledToLinear(KraitXgComputerHandle computer, uint32_t mip_level,
                                                  uint32_t depth_slice, const void* tiled_src, uint64_t tiled_src_size,
                                                  void* linear_dst, uint32_t linear_row_pitch) {
    if (!computer) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const auto* c = static_cast<const krait::XgTextureComputer*>(computer);
    if (c->is_3d && mip_level < c->layout.mip_levels) {
        const uint32_t mip_d = std::max(1u, c->depth >> mip_level);
        if (depth_slice >= mip_d) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
    }
    return XGCopyTexture2DTiledToLinear(computer, mip_level, depth_slice, tiled_src, tiled_src_size, linear_dst,
                                        linear_row_pitch);
}

} // extern "C"
