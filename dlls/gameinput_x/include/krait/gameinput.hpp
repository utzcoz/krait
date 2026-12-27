// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_GAMEINPUT_HPP
#define KRAIT_GAMEINPUT_HPP

#include <cstdint>

#include "krait_pe_abi.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef void* KraitGameInputHandle;

enum KraitGamepadButtons : uint32_t {
    KRAIT_BTN_NONE = 0u,
    KRAIT_BTN_MENU = 1u << 0,
    KRAIT_BTN_VIEW = 1u << 1,
    KRAIT_BTN_A = 1u << 2,
    KRAIT_BTN_B = 1u << 3,
    KRAIT_BTN_X = 1u << 4,
    KRAIT_BTN_Y = 1u << 5,
    KRAIT_BTN_DPAD_UP = 1u << 6,
    KRAIT_BTN_DPAD_DOWN = 1u << 7,
    KRAIT_BTN_DPAD_LEFT = 1u << 8,
    KRAIT_BTN_DPAD_RIGHT = 1u << 9,
    KRAIT_BTN_LEFT_SHOULDER = 1u << 10,
    KRAIT_BTN_RIGHT_SHOULDER = 1u << 11,
    KRAIT_BTN_LEFT_THUMB = 1u << 12,
    KRAIT_BTN_RIGHT_THUMB = 1u << 13,
    KRAIT_BTN_SHARE = 1u << 14,
};

struct KraitGamepadState {
    uint32_t buttons;
    float left_trigger;
    float right_trigger;
    float left_thumbstick_x;
    float left_thumbstick_y;
    float right_thumbstick_x;
    float right_thumbstick_y;
    uint64_t timestamp_ns;
};

struct KraitRumbleParams {
    float low_frequency;
    float high_frequency;
    float left_trigger;
    float right_trigger;
};

struct KraitMouseState {
    uint32_t buttons;
    int64_t position_x;
    int64_t position_y;
    int64_t wheel_x;
    int64_t wheel_y;
};

struct KraitKeyboardState {
    uint8_t keys[256];
};

typedef void(KRAIT_MS_ABI* KraitDeviceStatusCallback)(uint64_t callback_token, void* context, uint32_t device_id,
                                                      uint32_t connected);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t GameInputCreate(KraitGameInputHandle* out_input);
KRAIT_DLLEXPORT KRAIT_MS_ABI void GameInputRelease(KraitGameInputHandle input);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t GameInputGetCurrentGamepadReading(KraitGameInputHandle input, uint32_t device_id,
                                                                       struct KraitGamepadState* out_state);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t GameInputSetRumbleState(KraitGameInputHandle input, uint32_t device_id,
                                                             const struct KraitRumbleParams* params);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t GameInputRegisterDeviceCallback(KraitGameInputHandle input, void* context,
                                                                     KraitDeviceStatusCallback callback,
                                                                     uint64_t* out_token);
KRAIT_DLLEXPORT KRAIT_MS_ABI void GameInputUnregisterDeviceCallback(KraitGameInputHandle input, uint64_t token);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t GameInputEnumerateEvdevDevices(void);

#ifdef __cplusplus
}

namespace krait {

class VirtualGamepad {
  public:
    static uint32_t Attach();
    static void Detach(uint32_t device_id);
    static void InjectState(uint32_t device_id, const KraitGamepadState& state);
    static KraitRumbleParams LastRumble(uint32_t device_id);
    static void SetDeadzone(float radius);
};

} // namespace krait
#endif

#endif /* KRAIT_GAMEINPUT_HPP */
