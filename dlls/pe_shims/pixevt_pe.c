// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void OutputDebugStringA(const char* msg);

static int g_log_labels = 0;

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    char val[8];
    uint32_t n;
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        n = GetEnvironmentVariableA("KRAIT_PIX_LABELS", val, (uint32_t)sizeof(val));
        if (n > 0u && val[0] == '1') {
            g_log_labels = 1;
        }
        OutputDebugStringA("[krait:pixevt] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

void PIXBeginEvent(void* cmd_list, uint32_t color, const char* format) {
    (void)cmd_list;
    (void)color;
    if (g_log_labels && format) {
        OutputDebugStringA("[krait:pix:begin] ");
        OutputDebugStringA(format);
        OutputDebugStringA("\n");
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
    if (g_log_labels && format) {
        OutputDebugStringA("[krait:pix:marker] ");
        OutputDebugStringA(format);
        OutputDebugStringA("\n");
    }
}

void PIXReportCounter(const char* name, float value) {
    (void)name;
    (void)value;
}

void PIXNotifyWakeFromFenceSignal(void* event_handle) {
    (void)event_handle;
}
