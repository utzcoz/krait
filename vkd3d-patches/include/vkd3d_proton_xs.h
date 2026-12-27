/* SPDX-License-Identifier: LGPL-2.1-or-later */
#ifndef VKD3D_PROTON_XS_H
#define VKD3D_PROTON_XS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define VKD3D_PROTON_XS_ABI_VERSION 1u

struct vkd3d_xs_spirv_stage {
    uint32_t stage; /* VkShaderStageFlagBits */
    const uint32_t* spirv_words;
    size_t spirv_word_count;
    const char* entry_point; /* Typically "main" */
    uint32_t subgroup_size;  /* 32, 64, or 0 (driver default) */
};

struct vkd3d_xs_uma_import_desc {
    uint64_t host_va;
    uint64_t size_bytes;
    uint32_t coherent;
    uint32_t reserved;
};

struct vkd3d_xs_presentx_config {
    uint32_t width;
    uint32_t height;
    uint32_t swap_interval; /* 0 = IMMEDIATE/MAILBOX, >=1 = FIFO */
    uint32_t hdr_enabled;
    uint32_t max_luminance_nits;
    uint32_t min_luminance_nits;
};

typedef struct IVkd3dProtonXsDevice IVkd3dProtonXsDevice;

typedef struct IVkd3dProtonXsDeviceVtbl {
    int32_t (*CreateGraphicsPipelineStateSpirv)(IVkd3dProtonXsDevice* iface, uint32_t stage_count,
                                                const struct vkd3d_xs_spirv_stage* stages, void** ppv_pipeline);

    int32_t (*CreateComputePipelineStateSpirv)(IVkd3dProtonXsDevice* iface, const struct vkd3d_xs_spirv_stage* stage,
                                               void** ppv_pipeline);

    int32_t (*ImportUmaHostMemory)(IVkd3dProtonXsDevice* iface, const struct vkd3d_xs_uma_import_desc* desc,
                                   uint64_t* out_device_address);

    int32_t (*ConfigurePresentXSwapchain)(IVkd3dProtonXsDevice* iface, const struct vkd3d_xs_presentx_config* config);
} IVkd3dProtonXsDeviceVtbl;

struct IVkd3dProtonXsDevice {
    const IVkd3dProtonXsDeviceVtbl* lpVtbl;
};

#ifdef __cplusplus
}
#endif

#endif /* VKD3D_PROTON_XS_H */
