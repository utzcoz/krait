// SPDX-License-Identifier: GPL-3.0-only
#include "krait/telemetry.hpp"

#include <atomic>

namespace krait {

namespace {
std::atomic<uint64_t> g_etw_writes{0};
std::atomic<uint64_t> g_next_handle{1};
} // namespace

uint64_t EtwEventCount() {
    return g_etw_writes.load(std::memory_order_relaxed);
}

void ResetEtwCountersInternal() {
    g_etw_writes.store(0, std::memory_order_relaxed);
}

} // namespace krait

extern "C" {

KRAIT_MS_ABI uint32_t EtwEventRegister(const void* provider_id, const void* enable_cb, void* ctx, uint64_t* handle) {
    (void)provider_id;
    (void)enable_cb;
    (void)ctx;
    if (!handle) {
        return 87u; /* ERROR_INVALID_PARAMETER */
    }
    *handle = krait::g_next_handle.fetch_add(1, std::memory_order_relaxed);
    return 0;
}

KRAIT_MS_ABI uint32_t EtwEventWrite(uint64_t handle, const void* descriptor, uint32_t count, const void* data) {
    (void)handle;
    (void)descriptor;
    (void)count;
    (void)data;
    krait::g_etw_writes.fetch_add(1, std::memory_order_relaxed);
    return 0;
}

KRAIT_MS_ABI uint32_t EtwEventUnregister(uint64_t handle) {
    (void)handle;
    return 0;
}

} // extern "C"
