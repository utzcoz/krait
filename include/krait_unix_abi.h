// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_UNIX_ABI_H
#define KRAIT_UNIX_ABI_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define KRAIT_UNIX_ABI_VERSION 1u

enum krait_kernelx_op {
    KRAIT_KX_INIT = 0,
    KRAIT_KX_UMA_REGISTER = 1,
    KRAIT_KX_UMA_UNREGISTER = 2,
    KRAIT_KX_UMA_PROTECT = 3,
    KRAIT_KX_UMA_QUERY = 4,
    KRAIT_KX_UMA_PRE_KERNEL_IO = 5,
    KRAIT_KX_UFFD_ENABLE = 6,
};

enum krait_uma_flags {
    KRAIT_UMA_NONE = 0u,
    KRAIT_UMA_MEM_GRAPHICS = 1u << 0,
    KRAIT_UMA_GPU_COHERENT = 1u << 1,
    KRAIT_UMA_GPU_READONLY = 1u << 2,
    KRAIT_UMA_GPU_OPTIMAL = 1u << 3,
    KRAIT_UMA_PAGE_64K = 1u << 4,
    KRAIT_UMA_PAGE_2M = 1u << 5,
    KRAIT_UMA_WRITE_COMBINE = 1u << 6,
};

struct krait_uma_register_params {
    uint32_t abi_version;
    uint32_t flags;
    uint64_t base_va;
    uint64_t size;
    uint32_t page_size_bytes;
    uint32_t win_protect;
    int32_t  out_status;
    int32_t  reserved;
};

struct krait_uma_query_params {
    uint32_t abi_version;
    uint32_t out_found;
    uint64_t query_va;
    uint64_t out_base_va;
    uint64_t out_size;
    uint32_t out_flags;
    uint32_t out_page_size_bytes;
    uint32_t out_win_protect;
    int32_t  out_status;
};

struct krait_uma_range_params {
    uint32_t abi_version;
    uint32_t win_protect;
    uint64_t base_va;
    uint64_t size;
    int32_t  out_status;
    int32_t  reserved;
};

#ifdef __cplusplus
static_assert(sizeof(krait_uma_register_params) == 40, "unexpected register params size");
static_assert(alignof(krait_uma_register_params) == 8, "unexpected register params align");
static_assert(sizeof(krait_uma_query_params) == 48, "unexpected query params size");
static_assert(alignof(krait_uma_query_params) == 8, "unexpected query params align");
static_assert(sizeof(krait_uma_range_params) == 32, "unexpected range params size");
static_assert(alignof(krait_uma_range_params) == 8, "unexpected range params align");
}
#endif

#endif /* KRAIT_UNIX_ABI_H */
