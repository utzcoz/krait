// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

extern void OutputDebugStringA(const char* msg);

static uint64_t g_next_handle = 1u;
static uint64_t g_next_trace_handle = 1u;
static uint64_t g_next_activity = 1u;
static uint8_t g_activity_id[16];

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
    uint64_t seq = g_next_activity++;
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

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        zero_bytes(g_activity_id, 16u);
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
    uint8_t tmp[16];
    if (!activity_id) {
        return 87u; /* ERROR_INVALID_PARAMETER */
    }
    switch (control_code) {
    case 1u: /* GET_ID */
        copy_bytes(activity_id, g_activity_id, 16u);
        return 0u;
    case 2u: /* SET_ID */
        copy_bytes(g_activity_id, activity_id, 16u);
        return 0u;
    case 3u: /* CREATE_ID */
        make_activity_id(activity_id);
        return 0u;
    case 4u: /* GET_SET_ID */
        copy_bytes(tmp, g_activity_id, 16u);
        copy_bytes(g_activity_id, activity_id, 16u);
        copy_bytes(activity_id, tmp, 16u);
        return 0u;
    case 5u: /* CREATE_SET_ID */
        copy_bytes(tmp, g_activity_id, 16u);
        make_activity_id(g_activity_id);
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
    *registration_handle = g_next_trace_handle++;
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
    *registration_handle = g_next_trace_handle++;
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
