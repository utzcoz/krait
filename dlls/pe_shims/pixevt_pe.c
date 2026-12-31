// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern uint32_t TlsAlloc(void);
extern int32_t TlsFree(uint32_t idx);
extern void* TlsGetValue(uint32_t idx);
extern int32_t TlsSetValue(uint32_t idx, void* val);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void OutputDebugStringA(const char* msg);

#define PIX_BLOCK_QWORDS 2048u
#define PIX_FASTPATH_HEADROOM_QWORDS 64u
#define PIX_TLS_OUT_OF_INDEXES 0xFFFFFFFFu

typedef struct PixEventsThreadInfo {
    uint64_t* block;
    uint64_t* end;
    uint64_t* biased_event_memory;
    uint64_t reserved;
} PixEventsThreadInfo;

typedef struct PixTlsSlot {
    PixEventsThreadInfo info;
    uint64_t event_block[PIX_BLOCK_QWORDS];
} PixTlsSlot;

static int g_log_labels = 0;
static uint32_t g_capture_state = 0u;
static uint32_t g_pix_tls_idx = PIX_TLS_OUT_OF_INDEXES;
static PixTlsSlot g_fallback_slot;

static void reset_slot(PixTlsSlot* slot) {
    slot->info.block = slot->event_block;
    slot->info.end =
        g_capture_state ? (slot->event_block + (PIX_BLOCK_QWORDS - PIX_FASTPATH_HEADROOM_QWORDS)) : slot->event_block;
    slot->info.biased_event_memory = slot->event_block;
    slot->info.reserved = 0u;
}

static PixEventsThreadInfo* get_or_create_thread_info(void) {
    PixTlsSlot* slot;
    if (g_pix_tls_idx == PIX_TLS_OUT_OF_INDEXES) {
        if (!g_fallback_slot.info.block) {
            reset_slot(&g_fallback_slot);
        }
        return &g_fallback_slot.info;
    }
    slot = (PixTlsSlot*)TlsGetValue(g_pix_tls_idx);
    if (!slot) {
        slot = (PixTlsSlot*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(PixTlsSlot));
        if (!slot) {
            if (!g_fallback_slot.info.block) {
                reset_slot(&g_fallback_slot);
            }
            return &g_fallback_slot.info;
        }
        reset_slot(slot);
        TlsSetValue(g_pix_tls_idx, slot);
    }
    return &slot->info;
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    char val[8];
    uint32_t n;
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        g_pix_tls_idx = TlsAlloc();
        reset_slot(&g_fallback_slot);
        n = GetEnvironmentVariableA("KRAIT_PIX_LABELS", val, (uint32_t)sizeof(val));
        if (n > 0u && val[0] == '1') {
            g_log_labels = 1;
        }
        OutputDebugStringA("[krait:pixevt] loaded freestanding PE32+ shim\n");
    } else if (reason == 3u && g_pix_tls_idx != PIX_TLS_OUT_OF_INDEXES) {
        PixTlsSlot* slot = (PixTlsSlot*)TlsGetValue(g_pix_tls_idx);
        if (slot) {
            HeapFree(GetProcessHeap(), 0u, slot);
            TlsSetValue(g_pix_tls_idx, (void*)0);
        }
    } else if (reason == 0u && !reserved && g_pix_tls_idx != PIX_TLS_OUT_OF_INDEXES) {
        PixTlsSlot* slot = (PixTlsSlot*)TlsGetValue(g_pix_tls_idx);
        if (slot) {
            HeapFree(GetProcessHeap(), 0u, slot);
            TlsSetValue(g_pix_tls_idx, (void*)0);
        }
        TlsFree(g_pix_tls_idx);
        g_pix_tls_idx = PIX_TLS_OUT_OF_INDEXES;
    }
    return 1;
}

static void log_label(const char* prefix, const char* format) {
    if (g_log_labels && format) {
        OutputDebugStringA(prefix);
        OutputDebugStringA(format);
        OutputDebugStringA("\n");
    }
}

void PIXBeginEvent(void* cmd_list, uint32_t color, const char* format) {
    (void)cmd_list;
    (void)color;
    (void)format;
    /* WinPixEventRuntime callers may invoke the 2-arg overload leaving r8 uninitialized. */
    if (g_log_labels) {
        OutputDebugStringA("[krait:pix:begin]\n");
    }
}

void PIXEndEvent(void* cmd_list) {
    (void)cmd_list;
    if (g_log_labels) {
        OutputDebugStringA("[krait:pix:end]\n");
    }
}

void PIXSetMarker(void* cmd_list, uint32_t color, const char* format) {
    (void)cmd_list;
    (void)color;
    (void)format;
    if (g_log_labels) {
        OutputDebugStringA("[krait:pix:marker]\n");
    }
}

void PIXBeginEventOnCommandList(void* cmd_list, uint64_t color, const char* format) {
    (void)cmd_list;
    (void)color;
    log_label("[krait:pix:begin] ", format);
}

void PIXEndEventOnCommandList(void* cmd_list) {
    PIXEndEvent(cmd_list);
}

void PIXSetMarkerOnCommandList(void* cmd_list, uint64_t color, const char* format) {
    (void)cmd_list;
    (void)color;
    log_label("[krait:pix:marker] ", format);
}

void PIXBeginEventOnCommandQueue(void* cmd_queue, uint64_t color, const char* format) {
    (void)cmd_queue;
    (void)color;
    log_label("[krait:pix:begin] ", format);
}

void PIXEndEventOnCommandQueue(void* cmd_queue) {
    PIXEndEvent(cmd_queue);
}

void PIXSetMarkerOnCommandQueue(void* cmd_queue, uint64_t color, const char* format) {
    (void)cmd_queue;
    (void)color;
    log_label("[krait:pix:marker] ", format);
}

void PIXReportCounter(const uint16_t* name, float value) {
    (void)name;
    (void)value;
}

void PIXNotifyWakeFromFenceSignal(void* event_handle) {
    (void)event_handle;
}

PixEventsThreadInfo* PIXGetThreadInfo(void) {
    return get_or_create_thread_info();
}

uint64_t PIXEventsReplaceBlock(PixEventsThreadInfo* thread_info, uint64_t get_earliest_time) {
    PixEventsThreadInfo* cur = get_or_create_thread_info();
    (void)get_earliest_time;
    cur->biased_event_memory = cur->block;
    cur->end = g_capture_state ? (cur->block + (PIX_BLOCK_QWORDS - PIX_FASTPATH_HEADROOM_QWORDS)) : cur->block;
    cur->reserved = 0u;
    if (thread_info) {
        thread_info->block = cur->block;
        thread_info->end = cur->end;
        thread_info->biased_event_memory = cur->block;
        thread_info->reserved = 0u;
    }
    return 0u;
}

uint32_t PIXGetCaptureState(void) {
    return g_capture_state;
}

int32_t PIXBeginCapture(uint32_t capture_flags, const void* capture_parameters) {
    (void)capture_parameters;
    if (capture_flags == 0u || (capture_flags & ~3u) != 0u) {
        return (int32_t)0x80070057u; /* E_INVALIDARG */
    }
    g_capture_state |= capture_flags;
    return 0;
}

int32_t PIXEndCapture(int32_t discard) {
    (void)discard;
    g_capture_state = 0u;
    return 0;
}

void* PIXLoadLatestWinPixGpuCapturerLibrary(void) {
    return (void*)0;
}

void* PIXLoadLatestWinPixTimingCapturerLibrary(void) {
    return (void*)0;
}

int32_t PIXSetTargetWindow(void* hwnd) {
    (void)hwnd;
    return 0;
}

int32_t PIXGpuCaptureNextFrames(const uint16_t* file_name, uint32_t num_frames) {
    (void)file_name;
    if (num_frames == 0u) {
        return (int32_t)0x80070057u; /* E_INVALIDARG */
    }
    return 0;
}
