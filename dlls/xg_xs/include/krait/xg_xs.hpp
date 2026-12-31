// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_XG_XS_HPP
#define KRAIT_XG_XS_HPP

#include <cstddef>
#include <cstdint>
#include <mutex>
#include <vector>

#include <vulkan/vulkan.h>

#include "krait_pe_abi.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef void* KraitXgComputerHandle;

enum KraitXgSwizzleMode : uint32_t {
    KRAIT_XG_SWIZZLE_LINEAR = 0,
    KRAIT_XG_SWIZZLE_4KB_S = 5,
    KRAIT_XG_SWIZZLE_4KB_D = 6,
    KRAIT_XG_SWIZZLE_64KB_S = 9,
    KRAIT_XG_SWIZZLE_64KB_D = 10,
    KRAIT_XG_SWIZZLE_64KB_S_T = 17,
    KRAIT_XG_SWIZZLE_64KB_D_T = 18,
    KRAIT_XG_SWIZZLE_4KB_S_X = 21,
    KRAIT_XG_SWIZZLE_64KB_S_X = 25,
    KRAIT_XG_SWIZZLE_64KB_D_X = 26,
    KRAIT_XG_SWIZZLE_64KB_R_X = 27,
};

enum KraitXgFormat : uint32_t {
    KRAIT_XG_FMT_R8_UNORM = 1,
    KRAIT_XG_FMT_R8G8_UNORM = 2,
    KRAIT_XG_FMT_R8G8B8A8_UNORM = 3,
    KRAIT_XG_FMT_B8G8R8A8_UNORM = 4,
    KRAIT_XG_FMT_R16G16B16A16_FLOAT = 5,
    KRAIT_XG_FMT_R32G32B32A32_FLOAT = 6,
    KRAIT_XG_FMT_R32_UINT = 7,
    KRAIT_XG_FMT_BC1_UNORM = 8,
    KRAIT_XG_FMT_BC3_UNORM = 9,
    KRAIT_XG_FMT_BC4_UNORM = 10,
    KRAIT_XG_FMT_BC5_UNORM = 11,
    KRAIT_XG_FMT_BC6H_UF16 = 12,
    KRAIT_XG_FMT_BC7_UNORM = 13,
    KRAIT_XG_FMT_BC2_UNORM = 14,
    KRAIT_XG_FMT_D32_FLOAT = 15,
    KRAIT_XG_FMT_D24_UNORM_S8_UINT = 16,
    KRAIT_XG_FMT_R10G10B10A2_UNORM = 17,
    KRAIT_XG_FMT_R11G11B10_FLOAT = 18,
};

enum KraitXgBindFlags : uint32_t {
    KRAIT_XG_BIND_SHADER_RESOURCE = 1u << 0,
    KRAIT_XG_BIND_RENDER_TARGET = 1u << 1,
    KRAIT_XG_BIND_DEPTH_STENCIL = 1u << 2,
    KRAIT_XG_BIND_UNORDERED_ACCESS = 1u << 3,
    KRAIT_XG_BIND_DISPLAY = 1u << 4,
};

#define KRAIT_XG_MAX_MIP_LEVELS 16u

struct KraitXgFormatInfo {
    uint32_t format;
    uint32_t bytes_per_element;
    uint32_t block_width;
    uint32_t block_height;
    uint32_t is_block_compressed;
};

struct KraitXgTexture2DDesc {
    uint32_t width;
    uint32_t height;
    uint32_t array_size;
    uint32_t mip_levels;
    uint32_t format;
    uint32_t swizzle_mode;
    uint32_t bind_flags;
    uint32_t sample_count;
};

struct KraitXgTexture3DDesc {
    uint32_t width;
    uint32_t height;
    uint32_t depth;
    uint32_t mip_levels;
    uint32_t format;
    uint32_t swizzle_mode;
    uint32_t bind_flags;
    uint32_t reserved;
};

struct KraitXgMipLayout {
    uint64_t offset_bytes;
    uint64_t slice_pitch_bytes;
    uint32_t width_pixels;
    uint32_t height_pixels;
    uint32_t width_elements;
    uint32_t height_elements;
    uint32_t padded_width_elements;
    uint32_t padded_height_elements;
    uint32_t row_pitch_bytes;
    uint32_t tile_width_elements;
    uint32_t tile_height_elements;
    uint32_t tile_bytes;
    uint32_t pipe_xor_bits;
    uint32_t reserved;
};

struct KraitXgTextureLayout {
    uint64_t total_size_bytes;
    uint64_t alignment_bytes;
    uint32_t swizzle_mode;
    uint32_t device_type;
    uint32_t mip_levels;
    uint32_t array_size;
    struct KraitXgMipLayout mips[KRAIT_XG_MAX_MIP_LEVELS];
};

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGGetFormatInfo(uint32_t format, struct KraitXgFormatInfo* out_info);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGCreateTexture2DComputer(const struct KraitXgTexture2DDesc* desc,
                                                               uint32_t device_type,
                                                               KraitXgComputerHandle* out_computer);

KRAIT_DLLEXPORT KRAIT_MS_ABI void XGReleaseTextureComputer(KraitXgComputerHandle computer);

KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t XGSuggestSwizzleMode(uint32_t format, uint32_t bind_flags, uint32_t sample_count);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGComputeTexture2DLayout(KraitXgComputerHandle computer,
                                                              struct KraitXgTextureLayout* out_layout);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGCopyTexture2DLinearToTiled(KraitXgComputerHandle computer, uint32_t mip_level,
                                                                  uint32_t array_slice, const void* linear_src,
                                                                  uint32_t linear_row_pitch, void* tiled_dst,
                                                                  uint64_t tiled_dst_size);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGCopyTexture2DTiledToLinear(KraitXgComputerHandle computer, uint32_t mip_level,
                                                                  uint32_t array_slice, const void* tiled_src,
                                                                  uint64_t tiled_src_size, void* linear_dst,
                                                                  uint32_t linear_row_pitch);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGCreateTexture3DComputer(const struct KraitXgTexture3DDesc* desc,
                                                               uint32_t device_type,
                                                               KraitXgComputerHandle* out_computer);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGComputeTexture3DLayout(KraitXgComputerHandle computer,
                                                              struct KraitXgTextureLayout* out_layout);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGCopyTexture3DLinearToTiled(KraitXgComputerHandle computer, uint32_t mip_level,
                                                                  uint32_t depth_slice, const void* linear_src,
                                                                  uint32_t linear_row_pitch, void* tiled_dst,
                                                                  uint64_t tiled_dst_size);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGCopyTexture3DTiledToLinear(KraitXgComputerHandle computer, uint32_t mip_level,
                                                                  uint32_t depth_slice, const void* tiled_src,
                                                                  uint64_t tiled_src_size, void* linear_dst,
                                                                  uint32_t linear_row_pitch);

#ifdef __cplusplus
}

namespace krait {

struct Gfx10TileParams {
    uint32_t swizzle_mode = KRAIT_XG_SWIZZLE_LINEAR;
    uint32_t bytes_per_element = 4;
    uint32_t tile_bytes = 0;
    uint32_t tile_width_elements = 1;
    uint32_t tile_height_elements = 1;
    uint32_t w_bits = 0;
    uint32_t h_bits = 0;
    uint32_t elem_bits = 0;
    uint32_t pipe_bits = 0;
    uint32_t pipe_shift = 0;
    uint32_t pipe_mask = 0;
    uint32_t variant = 0; /* 0 = standard (S), 1 = display (D), 2 = rotated (R) */
};

struct Gfx10SwizzleLut {
    std::vector<uint32_t> ox;
    std::vector<uint32_t> oy;
};

class AddrLibGfx10 {
  public:
    static constexpr uint64_t kGpuDetileThresholdBytes = 256ull * 1024ull;

    static bool QueryFormatInfo(uint32_t format, KraitXgFormatInfo& out);
    static bool ComputeTileParams(uint32_t swizzle_mode, uint32_t bytes_per_element, uint32_t device_type,
                                  Gfx10TileParams& out);
    static Gfx10SwizzleLut BuildSwizzleLut(const Gfx10TileParams& p);
    static uint32_t ComputeSwizzledElemIndex(const Gfx10TileParams& p, uint32_t lx, uint32_t ly, uint32_t tile_x,
                                             uint32_t tile_y, uint32_t base_pipe_xor);
    static uint32_t ComputePipeXorForMip(uint32_t swizzle_mode, uint32_t device_type, uint32_t mip_level,
                                         uint32_t array_slice);
    static bool ComputeSurfaceLayout(const KraitXgTexture2DDesc& desc, uint32_t device_type, KraitXgTextureLayout& out);
    static bool ComputeSurfaceLayout3D(const KraitXgTexture3DDesc& desc, uint32_t device_type,
                                       KraitXgTextureLayout& out);

    static bool CopyLinearToTiledCpu(const KraitXgTexture2DDesc& desc, const KraitXgTextureLayout& layout,
                                     uint32_t mip_level, uint32_t array_slice, const void* linear_src,
                                     uint32_t linear_row_pitch, void* tiled_dst, uint64_t tiled_dst_size);

    static bool CopyTiledToLinearCpu(const KraitXgTexture2DDesc& desc, const KraitXgTextureLayout& layout,
                                     uint32_t mip_level, uint32_t array_slice, const void* tiled_src,
                                     uint64_t tiled_src_size, void* linear_dst, uint32_t linear_row_pitch);
};

class XgGpuDetiler {
  public:
    XgGpuDetiler() = default;
    ~XgGpuDetiler();

    XgGpuDetiler(const XgGpuDetiler&) = delete;
    XgGpuDetiler& operator=(const XgGpuDetiler&) = delete;

    bool Initialize(VkDevice device);
    void Shutdown();
    bool IsReady() const { return pipeline_ != VK_NULL_HANDLE; }

    bool RecordConvert(VkCommandBuffer cmd, VkBuffer src_buffer, uint64_t src_offset, uint64_t src_range,
                       VkBuffer dst_buffer, uint64_t dst_offset, uint64_t dst_range, const KraitXgTexture2DDesc& desc,
                       const KraitXgTextureLayout& layout, uint32_t mip_level, uint32_t array_slice,
                       uint32_t linear_row_pitch, bool linear_to_tiled);

  private:
    bool AllocateDescriptorSetLocked(VkDescriptorSet& out_set);

    std::mutex mu_;
    VkDevice device_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout dsl_ = VK_NULL_HANDLE;
    VkPipelineLayout pipeline_layout_ = VK_NULL_HANDLE;
    VkPipeline pipeline_ = VK_NULL_HANDLE;
    std::vector<VkDescriptorPool> pools_;
};

} // namespace krait
#endif

#endif // KRAIT_XG_XS_HPP
