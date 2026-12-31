// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern uint32_t TlsAlloc(void);
extern int32_t TlsFree(uint32_t idx);
extern void* TlsGetValue(uint32_t idx);
extern int32_t TlsSetValue(uint32_t idx, void* val);
extern void OutputDebugStringA(const char* msg);

#define ETW_TLS_OUT_OF_INDEXES 0xFFFFFFFFu

static uint64_t g_next_handle = 1u;
static uint64_t g_next_trace_handle = 1u;
static uint64_t g_next_activity = 1u;
static uint32_t g_etw_tls_idx = ETW_TLS_OUT_OF_INDEXES;
static uint8_t g_fallback_activity_id[16];

static void zero_bytes(uint8_t* dst, uint32_t n) {
    volatile uint8_t* p = dst;
    uint32_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static void copy_bytes(uint8_t* dst, const uint8_t* src, uint32_t n) {
    volatile uint8_t* d = dst;
    const volatile uint8_t* s = src;
    uint32_t i;
    for (i = 0u; i < n; ++i) {
        d[i] = s[i];
    }
}

static void make_activity_id(uint8_t out[16]) {
    uint64_t seq = __atomic_fetch_add(&g_next_activity, 1u, __ATOMIC_ACQ_REL);
    uint32_t i;
    zero_bytes(out, 16u);
    for (i = 0u; i < 8u; ++i) {
        out[i] = (uint8_t)((seq >> (i * 8u)) & 0xFFu);
    }
    out[7] = (uint8_t)(0x40u | (out[7] & 0x0Fu));
    out[8] = 0x80u;
    out[9] = 0x4Bu;
    out[10] = 0x52u;
    out[11] = 0x41u;
    out[12] = 0x49u;
    out[13] = 0x54u;
}

static uint8_t* get_thread_activity_id(void) {
    uint8_t* id;
    if (g_etw_tls_idx == ETW_TLS_OUT_OF_INDEXES) {
        return g_fallback_activity_id;
    }
    id = (uint8_t*)TlsGetValue(g_etw_tls_idx);
    if (!id) {
        id = (uint8_t*)HeapAlloc(GetProcessHeap(), 8u, 16u);
        if (!id) {
            return g_fallback_activity_id;
        }
        TlsSetValue(g_etw_tls_idx, id);
    }
    return id;
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        g_etw_tls_idx = TlsAlloc();
        zero_bytes(g_fallback_activity_id, 16u);
        OutputDebugStringA("[krait:etwplus] loaded freestanding PE32+ shim\n");
    } else if (reason == 3u && g_etw_tls_idx != ETW_TLS_OUT_OF_INDEXES) {
        uint8_t* id = (uint8_t*)TlsGetValue(g_etw_tls_idx);
        if (id) {
            HeapFree(GetProcessHeap(), 0u, id);
            TlsSetValue(g_etw_tls_idx, (void*)0);
        }
    } else if (reason == 0u && !reserved && g_etw_tls_idx != ETW_TLS_OUT_OF_INDEXES) {
        uint8_t* id = (uint8_t*)TlsGetValue(g_etw_tls_idx);
        if (id) {
            HeapFree(GetProcessHeap(), 0u, id);
            TlsSetValue(g_etw_tls_idx, (void*)0);
        }
        TlsFree(g_etw_tls_idx);
        g_etw_tls_idx = ETW_TLS_OUT_OF_INDEXES;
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
    *handle = __atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL);
    return 0u;
}

uint32_t EtwEventUnregister(uint64_t handle) {
    (void)handle;
    return 0u;
}

uint32_t EtwEventWrite(uint64_t handle, const void* descriptor, uint32_t count, const void* data) {
    (void)handle;
    (void)descriptor;
    (void)count;
    (void)data;
    return 0u;
}

uint32_t EtwEventWriteTransfer(uint64_t handle, const void* descriptor, const void* activity_id,
                               const void* related_activity_id, uint32_t count, const void* data) {
    (void)handle;
    (void)descriptor;
    (void)activity_id;
    (void)related_activity_id;
    (void)count;
    (void)data;
    return 0u;
}

uint32_t EtwEventWriteString(uint64_t handle, uint8_t level, uint64_t keyword, const uint16_t* message) {
    (void)handle;
    (void)level;
    (void)keyword;
    (void)message;
    return 0u;
}

uint32_t EtwEventWriteEx(uint64_t handle, const void* descriptor, uint64_t filter, uint32_t flags,
                         const void* activity_id, const void* related_activity_id, uint32_t count, const void* data) {
    (void)handle;
    (void)descriptor;
    (void)filter;
    (void)flags;
    (void)activity_id;
    (void)related_activity_id;
    (void)count;
    (void)data;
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

uint32_t EtwEventActivityIdControl(uint32_t control_code, uint8_t* activity_id) {
    uint8_t* cur;
    uint8_t tmp[16];
    if (!activity_id) {
        return 87u; /* ERROR_INVALID_PARAMETER */
    }
    cur = get_thread_activity_id();
    switch (control_code) {
    case 1u: /* GET_ID */
        copy_bytes(activity_id, cur, 16u);
        return 0u;
    case 2u: /* SET_ID */
        copy_bytes(cur, activity_id, 16u);
        return 0u;
    case 3u: /* CREATE_ID */
        make_activity_id(activity_id);
        return 0u;
    case 4u: /* GET_SET_ID */
        copy_bytes(tmp, cur, 16u);
        copy_bytes(cur, activity_id, 16u);
        copy_bytes(activity_id, tmp, 16u);
        return 0u;
    case 5u: /* CREATE_SET_ID */
        copy_bytes(tmp, cur, 16u);
        make_activity_id(cur);
        copy_bytes(activity_id, tmp, 16u);
        return 0u;
    default:
        return 87u;
    }
}

uint32_t EtwEventSetInformation(uint64_t handle, uint32_t information_class, const void* event_information,
                                uint32_t information_length) {
    (void)handle;
    (void)information_class;
    if (information_length > 0u && !event_information) {
        return 87u;
    }
    return 0u;
}

uint32_t EtwRegisterTraceGuidsW(const void* request_address, void* request_context, const void* control_guid,
                                uint32_t guid_count, const void* trace_guid_reg, const uint16_t* mof_image_path,
                                const uint16_t* mof_resource_name, uint64_t* registration_handle) {
    (void)request_address;
    (void)request_context;
    (void)control_guid;
    (void)guid_count;
    (void)trace_guid_reg;
    (void)mof_image_path;
    (void)mof_resource_name;
    if (!registration_handle) {
        return 87u;
    }
    *registration_handle = __atomic_fetch_add(&g_next_trace_handle, 1u, __ATOMIC_ACQ_REL);
    return 0u;
}

uint32_t EtwRegisterTraceGuidsA(const void* request_address, void* request_context, const void* control_guid,
                                uint32_t guid_count, const void* trace_guid_reg, const char* mof_image_path,
                                const char* mof_resource_name, uint64_t* registration_handle) {
    (void)request_address;
    (void)request_context;
    (void)control_guid;
    (void)guid_count;
    (void)trace_guid_reg;
    (void)mof_image_path;
    (void)mof_resource_name;
    if (!registration_handle) {
        return 87u;
    }
    *registration_handle = __atomic_fetch_add(&g_next_trace_handle, 1u, __ATOMIC_ACQ_REL);
    return 0u;
}

uint32_t EtwUnregisterTraceGuids(uint64_t registration_handle) {
    (void)registration_handle;
    return 0u;
}

uint32_t EtwTraceMessage(uint64_t logger_handle, uint32_t message_flags, const void* message_guid,
                         uint16_t message_number) {
    (void)logger_handle;
    (void)message_flags;
    (void)message_guid;
    (void)message_number;
    return 0u;
}
