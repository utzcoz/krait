// SPDX-License-Identifier: GPL-3.0-only
#include "krait/telemetry.hpp"

#include <atomic>
#include <memory>
#include <mutex>
#include <thread>
#include <unordered_map>
#include <vector>

namespace krait {

void ResetEtwCountersInternal();

namespace {

struct PixState {
    std::mutex mutex;
    std::unordered_map<std::thread::id, std::vector<std::string>> stacks;
};

std::shared_ptr<PixState> GetPixState() {
    static auto state = std::make_shared<PixState>();
    return state;
}

struct ThreadStackCleanup {
    std::shared_ptr<PixState> state;
    std::thread::id tid;
    explicit ThreadStackCleanup(std::shared_ptr<PixState> st) : state(std::move(st)), tid(std::this_thread::get_id()) {}
    ~ThreadStackCleanup() {
        if (state) {
            std::lock_guard<std::mutex> lock(state->mutex);
            state->stacks.erase(tid);
        }
    }
};

std::atomic<PixLabelCallback> g_pix_cb{nullptr};
std::atomic<uint64_t> g_pix_markers{0};

[[gnu::noinline]] void PixBeginEventImpl(uint32_t color, const char* format) {
    const char* label = format ? format : "<unnamed>";
    {
        auto st = GetPixState();
        thread_local ThreadStackCleanup cleanup(st);
        std::lock_guard<std::mutex> lock(st->mutex);
        st->stacks[cleanup.tid].emplace_back(label);
    }
    g_pix_markers.fetch_add(1, std::memory_order_relaxed);
    if (auto cb = g_pix_cb.load(std::memory_order_acquire)) {
        cb(1, label, color);
    }
}

[[gnu::noinline]] void PixEndEventImpl() {
    bool popped = false;
    {
        auto st = GetPixState();
        std::lock_guard<std::mutex> lock(st->mutex);
        auto it = st->stacks.find(std::this_thread::get_id());
        if (it != st->stacks.end() && !it->second.empty()) {
            it->second.pop_back();
            popped = true;
            if (it->second.empty()) {
                st->stacks.erase(it);
            }
        }
    }
    if (popped) {
        if (auto cb = g_pix_cb.load(std::memory_order_acquire)) {
            cb(2, nullptr, 0);
        }
    }
}

[[gnu::noinline]] void PixSetMarkerImpl(uint32_t color, const char* format) {
    const char* label = format ? format : "<marker>";
    g_pix_markers.fetch_add(1, std::memory_order_relaxed);
    if (auto cb = g_pix_cb.load(std::memory_order_acquire)) {
        cb(3, label, color);
    }
}

} // namespace

void PixSetLabelCallback(PixLabelCallback cb) {
    g_pix_cb.store(cb, std::memory_order_release);
}

std::string PixCurrentBreadcrumb() {
    auto st = GetPixState();
    std::lock_guard<std::mutex> lock(st->mutex);
    auto it = st->stacks.find(std::this_thread::get_id());
    if (it == st->stacks.end() || it->second.empty()) {
        return {};
    }
    std::string out;
    const auto& stack = it->second;
    for (size_t i = 0; i < stack.size(); ++i) {
        if (i > 0) {
            out += " / ";
        }
        out += stack[i];
    }
    return out;
}

uint64_t PixMarkerCount() {
    return g_pix_markers.load(std::memory_order_relaxed);
}

void ResetTelemetryCounters() {
    g_pix_markers.store(0, std::memory_order_relaxed);
    {
        auto st = GetPixState();
        std::lock_guard<std::mutex> lock(st->mutex);
        st->stacks.erase(std::this_thread::get_id());
    }
    ResetEtwCountersInternal();
}

} // namespace krait

extern "C" {

KRAIT_MS_ABI void PIXBeginEvent(void* cmd_list, uint32_t color, const char* format) {
    (void)cmd_list;
    krait::PixBeginEventImpl(color, format);
}

KRAIT_MS_ABI void PIXEndEvent(void* cmd_list) {
    (void)cmd_list;
    krait::PixEndEventImpl();
}

KRAIT_MS_ABI void PIXSetMarker(void* cmd_list, uint32_t color, const char* format) {
    (void)cmd_list;
    krait::PixSetMarkerImpl(color, format);
}

} // extern "C"
