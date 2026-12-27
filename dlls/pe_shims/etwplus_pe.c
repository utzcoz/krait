// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

extern void OutputDebugStringA(const char* msg);

static uint64_t g_next_handle = 1u;

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:etwplus] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

uint32_t EtwEventRegister(const void* provider_id, const void* enable_cb, void* ctx, uint64_t* handle) {
    (void)provider_id;
    (void)enable_cb;
    (void)ctx;
    if (!handle) {
        return 87u; /* ERROR_INVALID_PARAMETER */
    }
    *handle = g_next_handle++;
    return 0u;
}

uint32_t EtwEventWrite(uint64_t handle, const void* descriptor, uint32_t count, const void* data) {
    (void)handle;
    (void)descriptor;
    (void)count;
    (void)data;
    return 0u;
}

uint32_t EtwEventUnregister(uint64_t handle) {
    (void)handle;
    return 0u;
}

uint8_t EtwEventEnabled(uint64_t handle, const void* descriptor) {
    (void)handle;
    (void)descriptor;
    return 0u;
}

uint8_t EtwEventProviderEnabled(uint64_t handle, uint8_t level, uint64_t keyword) {
    (void)handle;
    (void)level;
    (void)keyword;
    return 0u;
}
