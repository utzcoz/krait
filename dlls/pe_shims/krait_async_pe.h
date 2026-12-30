/* SPDX-License-Identifier: GPL-3.0-only */
#ifndef KRAIT_ASYNC_PE_H
#define KRAIT_ASYNC_PE_H

#include <stddef.h>
#include <stdint.h>

#define KRAIT_ASYNC_MAGIC 0x4B415359u /* 'KASY' */
#define KRAIT_ASYNC_FLAG_COMPLETED 1u
#define KRAIT_ASYNC_FLAG_CALLBACK_DONE 2u

typedef struct KraitPeAsyncBlock {
    void* queue;
    void* context;
    void (*callback)(struct KraitPeAsyncBlock* async);
    uint8_t internal[32];
} KraitPeAsyncBlock;

static inline void krait_pe_write_u32_le(volatile uint8_t* dst, uint32_t v) {
    dst[0] = (uint8_t)(v & 0xFFu);
    dst[1] = (uint8_t)((v >> 8) & 0xFFu);
    dst[2] = (uint8_t)((v >> 16) & 0xFFu);
    dst[3] = (uint8_t)((v >> 24) & 0xFFu);
}

static inline void krait_pe_write_u64_le(volatile uint8_t* dst, uint64_t v) {
    krait_pe_write_u32_le(dst, (uint32_t)(v & 0xFFFFFFFFu));
    krait_pe_write_u32_le(dst + 4, (uint32_t)(v >> 32));
}

static inline void krait_pe_async_complete(KraitPeAsyncBlock* async, int32_t hr, uint64_t result_size) {
    volatile uint8_t* p;
    uint32_t flags;
    size_t i;
    if (!async) {
        return;
    }
    if (hr < 0) {
        result_size = 0u;
    }
    p = (volatile uint8_t*)async->internal;
    for (i = 0u; i < sizeof(async->internal); ++i) {
        p[i] = 0u;
    }
    krait_pe_write_u64_le(p + 8, result_size);
    krait_pe_write_u32_le(p + 16, (uint32_t)hr);
    flags = KRAIT_ASYNC_FLAG_COMPLETED | (async->callback ? 0u : KRAIT_ASYNC_FLAG_CALLBACK_DONE);
    krait_pe_write_u32_le(p + 20, flags);
    krait_pe_write_u32_le(p + 24, KRAIT_ASYNC_MAGIC);
    __atomic_thread_fence(__ATOMIC_RELEASE);
    if (async->callback) {
        async->callback(async);
        flags |= KRAIT_ASYNC_FLAG_CALLBACK_DONE;
        krait_pe_write_u32_le(p + 20, flags);
        __atomic_thread_fence(__ATOMIC_RELEASE);
    }
}

#endif /* KRAIT_ASYNC_PE_H */
