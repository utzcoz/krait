// SPDX-License-Identifier: GPL-3.0-only
#include "krait/telemetry.hpp"

#include <atomic>
#include <vector>

namespace krait {

void ResetEtwCountersInternal();

namespace {
std::atomic<PixLabelCallback> g_pix_cb{nullptr};
std::atomic<uint64_t> g_pix_markers{0};
thread_local std::vector<std::string> t_pix_stack;
} // namespace

void PixSetLabelCallback(PixLabelCallback cb) {
    g_pix_cb.store(cb, std::memory_order_release);
}

std::string PixCurrentBreadcrumb() {
    std::string out;
    for (size_t i = 0; i < t_pix_stack.size(); ++i) {
        if (i > 0) {
            out += " / ";
        }
        out += t_pix_stack[i];
    }
    return out;
}

uint64_t PixMarkerCount() {
    return g_pix_markers.load(std::memory_order_relaxed);
}

void ResetTelemetryCounters() {
    g_pix_markers.store(0, std::memory_order_relaxed);
    t_pix_stack.clear();
    ResetEtwCountersInternal();
}

} // namespace krait

extern "C" {

KRAIT_MS_ABI void PIXBeginEvent(void* cmd_list, uint32_t color, const char* format) {
    (void)cmd_list;
    const char* label = format ? format : "<unnamed>";
    krait::t_pix_stack.emplace_back(label);
    krait::g_pix_markers.fetch_add(1, std::memory_order_relaxed);
    if (auto cb = krait::g_pix_cb.load(std::memory_order_acquire)) {
        cb(1, label, color);
    }
}

KRAIT_MS_ABI void PIXEndEvent(void* cmd_list) {
    (void)cmd_list;
    if (!krait::t_pix_stack.empty()) {
        krait::t_pix_stack.pop_back();
    }
    if (auto cb = krait::g_pix_cb.load(std::memory_order_acquire)) {
        cb(2, nullptr, 0);
    }
}

KRAIT_MS_ABI void PIXSetMarker(void* cmd_list, uint32_t color, const char* format) {
    (void)cmd_list;
    const char* label = format ? format : "<marker>";
    krait::g_pix_markers.fetch_add(1, std::memory_order_relaxed);
    if (auto cb = krait::g_pix_cb.load(std::memory_order_acquire)) {
        cb(3, label, color);
    }
}

} // extern "C"
