// SPDX-License-Identifier: GPL-3.0-only
#include "krait/gameinput.hpp"

#include <dlfcn.h>
#include <fcntl.h>
#include <linux/input.h>
#include <sys/ioctl.h>
#include <time.h>
#include <unistd.h>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <deque>
#include <filesystem>
#include <memory>
#include <mutex>
#include <unordered_map>
#include <vector>

namespace fs = std::filesystem;

namespace {

using EvdevInputId = struct input_id;

struct DeviceRecord {
    uint32_t id = 0;
    bool connected = false;
    KraitGameInputDeviceInfo info{};
    KraitGamepadState state{};
    KraitKeyboardState kb_state{};
    KraitMouseState mouse_state{};
    KraitRumbleParams rumble{};
};

struct CallbackEntry {
    uint64_t token = 0;
    void* context = nullptr;
    KraitDeviceStatusCallback cb = nullptr;
};

struct ReadingCallbackEntry {
    uint64_t token = 0;
    uint32_t device_id = 0;
    uint32_t kind_mask = 0;
    void* context = nullptr;
    KraitReadingCallback cb = nullptr;
};

struct QueuedReadingEvent {
    ReadingCallbackEntry entry{};
    uint32_t device_id = 0;
    uint32_t kind = 0;
    uint64_t timestamp_ns = 0;
};

struct GameInputDispatcherObj {
    std::mutex mu;
    std::deque<QueuedReadingEvent> queue;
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
std::vector<ReadingCallbackEntry> g_reading_callbacks;
std::vector<std::shared_ptr<GameInputDispatcherObj>> g_dispatchers;

uint64_t MonotonicNowNs() {
    timespec ts{};
    ::clock_gettime(CLOCK_MONOTONIC_RAW, &ts);
    return static_cast<uint64_t>(ts.tv_sec) * 1000000000ULL + static_cast<uint64_t>(ts.tv_nsec);
}

float ClampUnit(float v) {
    return std::isfinite(v) ? std::clamp(v, 0.0f, 1.0f) : 0.0f;
}

void ApplyRadialDeadzone(float& x, float& y, float deadzone) {
    if (!std::isfinite(x) || !std::isfinite(y)) {
        x = 0.0f;
        y = 0.0f;
        return;
    }
    const float dz = std::isfinite(deadzone) ? std::clamp(deadzone, 0.0f, 0.9f) : 0.08f;
    const float mag = std::hypot(x, y);
    if (!std::isfinite(mag) || mag <= dz) {
        x = 0.0f;
        y = 0.0f;
        return;
    }
    const float clamped = std::min(mag, 1.0f);
    const float scaled = (clamped - dz) / (1.0f - dz);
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

void NotifyReadingCallbacks(uint32_t device_id, uint32_t kind, uint64_t timestamp_ns) {
    std::vector<ReadingCallbackEntry> matched;
    std::vector<std::shared_ptr<GameInputDispatcherObj>> dispatchers;
    {
        std::lock_guard lock(g_input_mutex);
        for (const auto& entry : g_reading_callbacks) {
            if ((entry.device_id == 0u || entry.device_id == device_id) && (entry.kind_mask & kind) != 0u) {
                matched.push_back(entry);
            }
        }
        dispatchers = g_dispatchers;
    }
    if (matched.empty()) {
        return;
    }
    if (!dispatchers.empty()) {
        for (const auto& disp : dispatchers) {
            std::lock_guard dlock(disp->mu);
            for (const auto& entry : matched) {
                disp->queue.push_back(QueuedReadingEvent{entry, device_id, kind, timestamp_ns});
            }
        }
        return;
    }
    for (const auto& entry : matched) {
        if (entry.cb) {
            entry.cb(entry.token, entry.context, device_id, kind, timestamp_ns);
        }
    }
}

[[gnu::noinline]] int32_t GetDeviceInfoImpl(KraitGameInputHandle input, uint32_t device_id,
                                            KraitGameInputDeviceInfo* out_info) {
    if (!input || !out_info) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard lock(g_input_mutex);
    auto it = g_devices.find(device_id);
    if (it == g_devices.end()) {
        return KRAIT_STATUS_NOT_FOUND;
    }
    *out_info = it->second.info;
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] int32_t GetKeyboardReadingImpl(KraitGameInputHandle input, uint32_t device_id,
                                                 KraitKeyboardState* out_state) {
    if (!input || !out_state) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard lock(g_input_mutex);
    auto it = g_devices.find(device_id);
    if (it == g_devices.end() || !it->second.connected) {
        return KRAIT_STATUS_NOT_FOUND;
    }
    *out_state = it->second.kb_state;
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] int32_t GetMouseReadingImpl(KraitGameInputHandle input, uint32_t device_id,
                                              KraitMouseState* out_state) {
    if (!input || !out_state) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard lock(g_input_mutex);
    auto it = g_devices.find(device_id);
    if (it == g_devices.end() || !it->second.connected) {
        return KRAIT_STATUS_NOT_FOUND;
    }
    *out_state = it->second.mouse_state;
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] int32_t RegisterReadingCbImpl(KraitGameInputHandle input, uint32_t device_id, uint32_t kind_mask,
                                                void* context, KraitReadingCallback callback, uint64_t* out_token) {
    if (!input || !callback || !out_token || kind_mask == 0u) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard lock(g_input_mutex);
    const uint64_t token = g_next_token++;
    g_reading_callbacks.push_back(ReadingCallbackEntry{token, device_id, kind_mask, context, callback});
    *out_token = token;
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] void UnregisterReadingCbImpl(uint64_t token) {
    std::vector<std::shared_ptr<GameInputDispatcherObj>> dispatchers;
    {
        std::lock_guard lock(g_input_mutex);
        g_reading_callbacks.erase(std::remove_if(g_reading_callbacks.begin(), g_reading_callbacks.end(),
                                                 [token](const ReadingCallbackEntry& e) { return e.token == token; }),
                                  g_reading_callbacks.end());
        dispatchers = g_dispatchers;
    }
    for (const auto& disp : dispatchers) {
        std::lock_guard dlock(disp->mu);
        disp->queue.erase(std::remove_if(disp->queue.begin(), disp->queue.end(),
                                         [token](const QueuedReadingEvent& ev) { return ev.entry.token == token; }),
                          disp->queue.end());
    }
}

[[gnu::noinline]] int32_t CreateDispatcherImpl(KraitGameInputHandle input,
                                               KraitGameInputDispatcherHandle* out_dispatcher) {
    if (!input || !out_dispatcher) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto disp = std::make_shared<GameInputDispatcherObj>();
    auto* raw = disp.get();
    {
        std::lock_guard lock(g_input_mutex);
        g_dispatchers.push_back(std::move(disp));
    }
    *out_dispatcher = raw;
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] int32_t DispatchEventsImpl(KraitGameInputDispatcherHandle dispatcher, uint64_t quota_us,
                                             uint32_t* out_dispatched_count) {
    if (!dispatcher) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::shared_ptr<GameInputDispatcherObj> disp;
    {
        std::lock_guard lock(g_input_mutex);
        for (const auto& d : g_dispatchers) {
            if (d.get() == dispatcher) {
                disp = d;
                break;
            }
        }
    }
    if (!disp) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const uint64_t start_ns = MonotonicNowNs();
    uint64_t deadline_ns = UINT64_MAX;
    if (quota_us > 0u) {
        const uint64_t quota_ns = quota_us > (UINT64_MAX / 1000ULL) ? UINT64_MAX : (quota_us * 1000ULL);
        deadline_ns = (quota_ns > UINT64_MAX - start_ns) ? UINT64_MAX : (start_ns + quota_ns);
    }
    uint32_t dispatched = 0;
    for (;;) {
        QueuedReadingEvent ev{};
        {
            std::lock_guard dlock(disp->mu);
            if (disp->queue.empty()) {
                break;
            }
            ev = disp->queue.front();
            disp->queue.pop_front();
        }
        bool still_registered = false;
        {
            std::lock_guard lock(g_input_mutex);
            for (const auto& entry : g_reading_callbacks) {
                if (entry.token == ev.entry.token) {
                    still_registered = true;
                    break;
                }
            }
        }
        if (still_registered && ev.entry.cb) {
            ev.entry.cb(ev.entry.token, ev.entry.context, ev.device_id, ev.kind, ev.timestamp_ns);
            ++dispatched;
        }
        if (MonotonicNowNs() >= deadline_ns) {
            break;
        }
    }
    if (out_dispatched_count) {
        *out_dispatched_count = dispatched;
    }
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] void ReleaseDispatcherImpl(KraitGameInputDispatcherHandle dispatcher) {
    if (!dispatcher) {
        return;
    }
    std::shared_ptr<GameInputDispatcherObj> held;
    {
        std::lock_guard lock(g_input_mutex);
        for (auto it = g_dispatchers.begin(); it != g_dispatchers.end(); ++it) {
            if (it->get() == dispatcher) {
                held = std::move(*it);
                g_dispatchers.erase(it);
                break;
            }
        }
    }
    held.reset();
}

[[gnu::noinline]] int32_t ProbeBackendNameImpl(char* out_buf, uint32_t buf_size) {
    if (!out_buf || buf_size == 0u) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const char* name = "evdev";
    if (void* sdl = ::dlopen("libSDL3.so.0", RTLD_LAZY | RTLD_LOCAL)) {
        if (::dlsym(sdl, "SDL_Init") != nullptr) {
            name = "sdl3";
        }
        ::dlclose(sdl);
    }
    std::strncpy(out_buf, name, buf_size - 1u);
    out_buf[buf_size - 1u] = '\0';
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] uint32_t EnumerateEvdevImpl() {
    std::error_code ec;
    const fs::path input_dir("/dev/input");
    if (!fs::is_directory(input_dir, ec)) {
        return 0;
    }
    uint32_t count = 0;
    for (const auto& entry : fs::directory_iterator(input_dir, ec)) {
        const std::string name = entry.path().filename().string();
        if (!name.starts_with("event")) {
            continue;
        }
        ++count;
        const int fd = ::open(entry.path().c_str(), O_RDONLY | O_NONBLOCK);
        if (fd >= 0) {
            char dev_name[64]{};
            EvdevInputId id{};
            unsigned long ev_bits = 0;
            (void)::ioctl(fd, EVIOCGNAME(sizeof(dev_name)), dev_name);
            (void)::ioctl(fd, EVIOCGID, &id);
            (void)::ioctl(fd, EVIOCGBIT(0, sizeof(ev_bits)), &ev_bits);
            ::close(fd);
        }
    }
    return count;
}

} // namespace

namespace krait {

uint32_t VirtualGamepad::Attach() {
    uint32_t id = 0;
    {
        std::lock_guard lock(g_input_mutex);
        id = g_next_device_id++;
        DeviceRecord rec{};
        rec.id = id;
        rec.connected = true;
        rec.info.device_id = id;
        rec.info.supported_kinds =
            KRAIT_GAMEINPUT_KIND_GAMEPAD | KRAIT_GAMEINPUT_KIND_KEYBOARD | KRAIT_GAMEINPUT_KIND_MOUSE;
        rec.info.vendor_id = 0x045Eu;
        rec.info.product_id = 0x0B12u;
        rec.info.connected = 1u;
        std::strncpy(rec.info.display_name, "Krait Virtual Xbox Controller", sizeof(rec.info.display_name) - 1u);
        g_devices[id] = rec;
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

void VirtualGamepad::SetDeviceInfo(uint32_t device_id, const KraitGameInputDeviceInfo& info) {
    std::lock_guard lock(g_input_mutex);
    auto it = g_devices.find(device_id);
    if (it == g_devices.end()) {
        return;
    }
    it->second.info = info;
    it->second.info.device_id = device_id;
}

void VirtualGamepad::InjectState(uint32_t device_id, const KraitGamepadState& state) {
    uint64_t ts = 0;
    {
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
        ts = s.timestamp_ns;
        it->second.state = s;
    }
    NotifyReadingCallbacks(device_id, KRAIT_GAMEINPUT_KIND_GAMEPAD, ts);
}

void VirtualGamepad::InjectKeyboardState(uint32_t device_id, const KraitKeyboardState& state) {
    uint64_t ts = MonotonicNowNs();
    {
        std::lock_guard lock(g_input_mutex);
        auto it = g_devices.find(device_id);
        if (it == g_devices.end()) {
            return;
        }
        it->second.kb_state = state;
    }
    NotifyReadingCallbacks(device_id, KRAIT_GAMEINPUT_KIND_KEYBOARD, ts);
}

void VirtualGamepad::InjectMouseState(uint32_t device_id, const KraitMouseState& state) {
    uint64_t ts = MonotonicNowNs();
    {
        std::lock_guard lock(g_input_mutex);
        auto it = g_devices.find(device_id);
        if (it == g_devices.end()) {
            return;
        }
        it->second.mouse_state = state;
    }
    NotifyReadingCallbacks(device_id, KRAIT_GAMEINPUT_KIND_MOUSE, ts);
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
    g_deadzone = std::isfinite(radius) ? std::clamp(radius, 0.0f, 0.9f) : 0.08f;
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

KRAIT_MS_ABI int32_t GameInputGetDeviceInfo(KraitGameInputHandle input, uint32_t device_id,
                                            KraitGameInputDeviceInfo* out_info) {
    return GetDeviceInfoImpl(input, device_id, out_info);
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

KRAIT_MS_ABI int32_t GameInputGetCurrentKeyboardReading(KraitGameInputHandle input, uint32_t device_id,
                                                        KraitKeyboardState* out_state) {
    return GetKeyboardReadingImpl(input, device_id, out_state);
}

KRAIT_MS_ABI int32_t GameInputGetCurrentMouseReading(KraitGameInputHandle input, uint32_t device_id,
                                                     KraitMouseState* out_state) {
    return GetMouseReadingImpl(input, device_id, out_state);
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

KRAIT_MS_ABI int32_t GameInputRegisterReadingCallback(KraitGameInputHandle input, uint32_t device_id,
                                                      uint32_t kind_mask, void* context, KraitReadingCallback callback,
                                                      uint64_t* out_token) {
    return RegisterReadingCbImpl(input, device_id, kind_mask, context, callback, out_token);
}

KRAIT_MS_ABI void GameInputUnregisterReadingCallback(KraitGameInputHandle input, uint64_t token) {
    (void)input;
    UnregisterReadingCbImpl(token);
}

KRAIT_MS_ABI int32_t GameInputCreateDispatcher(KraitGameInputHandle input,
                                               KraitGameInputDispatcherHandle* out_dispatcher) {
    return CreateDispatcherImpl(input, out_dispatcher);
}

KRAIT_MS_ABI int32_t GameInputDispatchEvents(KraitGameInputDispatcherHandle dispatcher, uint64_t quota_us,
                                             uint32_t* out_dispatched_count) {
    return DispatchEventsImpl(dispatcher, quota_us, out_dispatched_count);
}

KRAIT_MS_ABI void GameInputReleaseDispatcher(KraitGameInputDispatcherHandle dispatcher) {
    ReleaseDispatcherImpl(dispatcher);
}

KRAIT_MS_ABI int32_t GameInputProbeBackendName(char* out_buf, uint32_t buf_size) {
    return ProbeBackendNameImpl(out_buf, buf_size);
}

KRAIT_MS_ABI uint32_t GameInputEnumerateEvdevDevices(void) {
    return EnumerateEvdevImpl();
}

} // extern "C"
