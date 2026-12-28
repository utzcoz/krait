// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void OutputDebugStringA(const char* msg);

typedef struct PixEventsThreadInfo {
    uint64_t* block;
    uint64_t* end;
    uint64_t* biased_event_memory;
    uint64_t reserved;
} PixEventsThreadInfo;

static int g_log_labels = 0;
static uint32_t g_capture_state = 0u;
static uint64_t g_event_block[64];
static PixEventsThreadInfo g_thread_info;

static void reset_thread_info(void) {
    g_thread_info.block = g_event_block;
    g_thread_info.end = g_event_block + 64u;
    g_thread_info.biased_event_memory = g_event_block;
    g_thread_info.reserved = 0u;
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    char val[8];
    uint32_t n;
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        reset_thread_info();
        n = GetEnvironmentVariableA("KRAIT_PIX_LABELS", val, (uint32_t)sizeof(val));
        if (n > 0u && val[0] == '1') {
            g_log_labels = 1;
        }
        OutputDebugStringA("[krait:pixevt] loaded freestanding PE32+ shim\n");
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
    log_label("[krait:pix:begin] ", format);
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
    log_label("[krait:pix:marker] ", format);
}

void PIXBeginEventOnCommandList(void* cmd_list, uint64_t color, const char* format) {
    PIXBeginEvent(cmd_list, (uint32_t)color, format);
}

void PIXEndEventOnCommandList(void* cmd_list) {
    PIXEndEvent(cmd_list);
}

void PIXSetMarkerOnCommandList(void* cmd_list, uint64_t color, const char* format) {
    PIXSetMarker(cmd_list, (uint32_t)color, format);
}

void PIXBeginEventOnCommandQueue(void* cmd_queue, uint64_t color, const char* format) {
    PIXBeginEvent(cmd_queue, (uint32_t)color, format);
}

void PIXEndEventOnCommandQueue(void* cmd_queue) {
    PIXEndEvent(cmd_queue);
}

void PIXSetMarkerOnCommandQueue(void* cmd_queue, uint64_t color, const char* format) {
    PIXSetMarker(cmd_queue, (uint32_t)color, format);
}

void PIXReportCounter(const uint16_t* name, float value) {
    (void)name;
    (void)value;
}

void PIXNotifyWakeFromFenceSignal(void* event_handle) {
    (void)event_handle;
}

PixEventsThreadInfo* PIXGetThreadInfo(void) {
    if (!g_thread_info.block) {
        reset_thread_info();
    }
    return &g_thread_info;
}

uint64_t PIXEventsReplaceBlock(PixEventsThreadInfo* thread_info, uint64_t get_earliest_time) {
    (void)get_earliest_time;
    reset_thread_info();
    if (thread_info) {
        thread_info->block = g_thread_info.block;
        thread_info->end = g_thread_info.end;
        thread_info->biased_event_memory = g_thread_info.biased_event_memory;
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
