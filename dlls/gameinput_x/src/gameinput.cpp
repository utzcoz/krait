// SPDX-License-Identifier: GPL-3.0-only
#include "krait/gameinput.hpp"

#include <linux/input.h>
#include <time.h>

#include <algorithm>
#include <cmath>
#include <filesystem>
#include <mutex>
#include <unordered_map>
#include <vector>

namespace fs = std::filesystem;

namespace {

struct DeviceRecord {
    uint32_t id = 0;
    bool connected = false;
    KraitGamepadState state{};
    KraitRumbleParams rumble{};
};

struct CallbackEntry {
    uint64_t token = 0;
    void* context = nullptr;
    KraitDeviceStatusCallback cb = nullptr;
};

struct GameInputObj {
    uint32_t ref = 1;
};

std::mutex g_input_mutex;
uint32_t g_next_device_id = 1;
uint64_t g_next_token = 1;
float g_deadzone = 0.08f;
std::unordered_map<uint32_t, DeviceRecord> g_devices;
std::vector<CallbackEntry> g_callbacks;

uint64_t MonotonicNowNs() {
    struct timespec ts{};
    ::clock_gettime(CLOCK_MONOTONIC_RAW, &ts);
    return static_cast<uint64_t>(ts.tv_sec) * 1000000000ULL + static_cast<uint64_t>(ts.tv_nsec);
}

float ClampUnit(float v) {
    return std::clamp(v, 0.0f, 1.0f);
}

void ApplyRadialDeadzone(float& x, float& y, float deadzone) {
    const float mag = std::sqrt(x * x + y * y);
    if (mag <= deadzone) {
        x = 0.0f;
        y = 0.0f;
        return;
    }
    const float clamped = std::min(mag, 1.0f);
    const float scaled = (clamped - deadzone) / (1.0f - deadzone);
    const float scale = scaled / mag;
    x *= scale;
    y *= scale;
}

void NotifyCallbacks(uint32_t device_id, uint32_t connected) {
    std::vector<CallbackEntry> snapshot;
    {
        std::lock_guard lock(g_input_mutex);
        snapshot = g_callbacks;
    }
    for (const auto& entry : snapshot) {
        if (entry.cb) {
            entry.cb(entry.token, entry.context, device_id, connected);
        }
    }
}

} // namespace

namespace krait {

uint32_t VirtualGamepad::Attach() {
    uint32_t id = 0;
    {
        std::lock_guard lock(g_input_mutex);
        id = g_next_device_id++;
        g_devices[id] = DeviceRecord{id, true, {}, {}};
    }
    NotifyCallbacks(id, 1u);
    return id;
}

void VirtualGamepad::Detach(uint32_t device_id) {
    bool existed = false;
    {
        std::lock_guard lock(g_input_mutex);
        existed = g_devices.erase(device_id) > 0;
    }
    if (existed) {
        NotifyCallbacks(device_id, 0u);
    }
}

void VirtualGamepad::InjectState(uint32_t device_id, const KraitGamepadState& state) {
    std::lock_guard lock(g_input_mutex);
    auto it = g_devices.find(device_id);
    if (it == g_devices.end()) {
        return;
    }
    KraitGamepadState s = state;
    s.left_trigger = ClampUnit(s.left_trigger);
    s.right_trigger = ClampUnit(s.right_trigger);
    ApplyRadialDeadzone(s.left_thumbstick_x, s.left_thumbstick_y, g_deadzone);
    ApplyRadialDeadzone(s.right_thumbstick_x, s.right_thumbstick_y, g_deadzone);
    if (s.timestamp_ns == 0) {
        s.timestamp_ns = MonotonicNowNs();
    }
    it->second.state = s;
}

KraitRumbleParams VirtualGamepad::LastRumble(uint32_t device_id) {
    std::lock_guard lock(g_input_mutex);
    auto it = g_devices.find(device_id);
    if (it == g_devices.end()) {
        return KraitRumbleParams{};
    }
    return it->second.rumble;
}

void VirtualGamepad::SetDeadzone(float radius) {
    std::lock_guard lock(g_input_mutex);
    g_deadzone = std::clamp(radius, 0.0f, 0.9f);
}

} // namespace krait

extern "C" {

KRAIT_MS_ABI int32_t GameInputCreate(KraitGameInputHandle* out_input) {
    if (!out_input) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_input = new GameInputObj();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void GameInputRelease(KraitGameInputHandle input) {
    delete static_cast<GameInputObj*>(input);
}

KRAIT_MS_ABI int32_t GameInputGetCurrentGamepadReading(KraitGameInputHandle input, uint32_t device_id,
                                                       KraitGamepadState* out_state) {
    if (!input || !out_state) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard lock(g_input_mutex);
    auto it = g_devices.find(device_id);
    if (it == g_devices.end() || !it->second.connected) {
        return KRAIT_STATUS_NOT_FOUND;
    }
    *out_state = it->second.state;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t GameInputSetRumbleState(KraitGameInputHandle input, uint32_t device_id,
                                             const KraitRumbleParams* params) {
    if (!input || !params) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard lock(g_input_mutex);
    auto it = g_devices.find(device_id);
    if (it == g_devices.end() || !it->second.connected) {
        return KRAIT_STATUS_NOT_FOUND;
    }
    it->second.rumble = KraitRumbleParams{
        ClampUnit(params->low_frequency),
        ClampUnit(params->high_frequency),
        ClampUnit(params->left_trigger),
        ClampUnit(params->right_trigger),
    };
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t GameInputRegisterDeviceCallback(KraitGameInputHandle input, void* context,
                                                     KraitDeviceStatusCallback callback, uint64_t* out_token) {
    if (!input || !callback || !out_token) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard lock(g_input_mutex);
    const uint64_t token = g_next_token++;
    g_callbacks.push_back(CallbackEntry{token, context, callback});
    *out_token = token;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void GameInputUnregisterDeviceCallback(KraitGameInputHandle input, uint64_t token) {
    (void)input;
    std::lock_guard lock(g_input_mutex);
    g_callbacks.erase(std::remove_if(g_callbacks.begin(), g_callbacks.end(),
                                     [token](const CallbackEntry& e) { return e.token == token; }),
                      g_callbacks.end());
}

KRAIT_MS_ABI uint32_t GameInputEnumerateEvdevDevices(void) {
    std::error_code ec;
    const fs::path input_dir("/dev/input");
    if (!fs::is_directory(input_dir, ec)) {
        return 0;
    }
    uint32_t count = 0;
    for (const auto& entry : fs::directory_iterator(input_dir, ec)) {
        const std::string name = entry.path().filename().string();
        if (name.starts_with("event")) {
            ++count;
        }
    }
    return count;
}

} // extern "C"
