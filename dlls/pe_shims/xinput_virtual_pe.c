// SPDX-License-Identifier: GPL-3.0-only
//
// File-backed virtual XInput PE32+ shim for opt-in in-prefix playtesting.
// Reads the 64-byte little-endian KPG1 gamepad state file named by
// KRAIT_GAMEPAD_STATE_FILE without opening any host input device nodes.

#include <stdint.h>

extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void* CreateFileA(const char* path, uint32_t access, uint32_t share, void* sa, uint32_t disposition,
                         uint32_t flags, void* tmpl);
extern int32_t ReadFile(void* file, void* buf, uint32_t to_read, uint32_t* read_out, void* ov);
extern int32_t SetFilePointerEx(void* file, int64_t dist, int64_t* new_pos, uint32_t method);
extern int32_t CloseHandle(void* handle);
extern void OutputDebugStringA(const char* msg);
typedef struct XiCriticalSection {
    uint64_t opaque[5];
} XiCriticalSection;
extern void InitializeCriticalSection(XiCriticalSection* cs);
extern void EnterCriticalSection(XiCriticalSection* cs);
extern void LeaveCriticalSection(XiCriticalSection* cs);
extern void DeleteCriticalSection(XiCriticalSection* cs);
static XiCriticalSection g_xi_cs;
static int32_t g_xi_cs_init = 0;

#define KPG_MAGIC 0x4B504731u
#define KPG_VERSION 1u
#define KPG_FILE_SIZE 64u

#define ERROR_SUCCESS 0u
#define ERROR_DEVICE_NOT_CONNECTED 1167u
#define ERROR_EMPTY 4306u
#define ERROR_BAD_ARGUMENTS 160u

#define GENERIC_READ 0x80000000u
#define FILE_SHARE_ALL 0x00000007u
#define OPEN_EXISTING 3u
#define FILE_ATTRIBUTE_NORMAL 0x00000080u
#define INVALID_HANDLE ((void*)(intptr_t)(-1))

#define XINPUT_GAMEPAD_GUIDE 0x0400u

typedef struct KpgGamepadPacket {
    uint32_t magic;
    uint32_t version;
    uint32_t packet_number;
    uint32_t connected_mask;
    uint16_t buttons;
    uint8_t left_trigger;
    uint8_t right_trigger;
    int16_t thumb_lx;
    int16_t thumb_ly;
    int16_t thumb_rx;
    int16_t thumb_ry;
    uint8_t reserved[36];
} KpgGamepadPacket;

typedef struct XInputGamepad {
    uint16_t wButtons;
    uint8_t bLeftTrigger;
    uint8_t bRightTrigger;
    int16_t sThumbLX;
    int16_t sThumbLY;
    int16_t sThumbRX;
    int16_t sThumbRY;
} XInputGamepad;

typedef struct XInputState {
    uint32_t dwPacketNumber;
    XInputGamepad Gamepad;
} XInputState;

typedef struct XInputVibration {
    uint16_t wLeftMotorSpeed;
    uint16_t wRightMotorSpeed;
} XInputVibration;

typedef struct XInputCapabilities {
    uint8_t Type;
    uint8_t SubType;
    uint16_t Flags;
    XInputGamepad Gamepad;
    XInputVibration Vibration;
} XInputCapabilities;

typedef struct XInputCapabilitiesEx {
    XInputCapabilities Capabilities;
    uint16_t vendorId;
    uint16_t productId;
    uint16_t revisionId;
    uint32_t a4;
} XInputCapabilitiesEx;

typedef struct XInputBatteryInformation {
    uint8_t BatteryType;
    uint8_t BatteryLevel;
} XInputBatteryInformation;

typedef struct XInputKeystroke {
    uint16_t VirtualKey;
    uint16_t Unicode;
    uint16_t Flags;
    uint8_t UserIndex;
    uint8_t HidCode;
} XInputKeystroke;

typedef struct XiGuid {
    uint32_t Data1;
    uint16_t Data2;
    uint16_t Data3;
    uint8_t Data4[8];
} XiGuid;

static volatile int32_t g_xinput_enabled = 1;
static void* g_state_handle = (void*)(intptr_t)-1;
static int32_t g_env_checked = 0;
static char g_state_path[512];

static void xi_zero(void* dst, uint64_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    uint64_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static int32_t xi_read_kpg(KpgGamepadPacket* out) {
    uint32_t read_bytes = 0u;
    int64_t new_pos = 0;
    if (!out) {
        return 0;
    }
    xi_zero(out, (uint64_t)sizeof(*out));

    if (g_xi_cs_init) {
        EnterCriticalSection(&g_xi_cs);
    }
    if (!g_env_checked) {
        uint32_t len =
            GetEnvironmentVariableA("KRAIT_GAMEPAD_STATE_FILE", g_state_path, (uint32_t)sizeof(g_state_path));
        g_env_checked = 1;
        if (len == 0u || len >= (uint32_t)sizeof(g_state_path)) {
            g_state_path[0] = '\0';
        }
    }
    if (g_state_path[0] == '\0') {
        if (g_xi_cs_init) {
            LeaveCriticalSection(&g_xi_cs);
        }
        return 0;
    }

    if (g_state_handle == INVALID_HANDLE) {
        void* h = CreateFileA(g_state_path, GENERIC_READ, FILE_SHARE_ALL, (void*)0, OPEN_EXISTING,
                              FILE_ATTRIBUTE_NORMAL, (void*)0);
        if (h == INVALID_HANDLE) {
            if (g_xi_cs_init) {
                LeaveCriticalSection(&g_xi_cs);
            }
            return 0;
        }
        g_state_handle = h;
    }

    if (!SetFilePointerEx(g_state_handle, 0, &new_pos, 0u)) {
        CloseHandle(g_state_handle);
        g_state_handle = INVALID_HANDLE;
        if (g_xi_cs_init) {
            LeaveCriticalSection(&g_xi_cs);
        }
        return 0;
    }
    if (!ReadFile(g_state_handle, out, KPG_FILE_SIZE, &read_bytes, (void*)0) || read_bytes < KPG_FILE_SIZE) {
        CloseHandle(g_state_handle);
        g_state_handle = INVALID_HANDLE;
        if (g_xi_cs_init) {
            LeaveCriticalSection(&g_xi_cs);
        }
        return 0;
    }
    if (g_xi_cs_init) {
        LeaveCriticalSection(&g_xi_cs);
    }
    if (out->magic != KPG_MAGIC || out->version != KPG_VERSION) {
        return 0;
    }
    return 1;
}

static uint32_t xi_get_state_impl(uint32_t user_index, XInputState* state, int32_t include_guide) {
    KpgGamepadPacket pkt;
    if (!state) {
        return ERROR_BAD_ARGUMENTS;
    }
    if (user_index >= 4u) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if (!xi_read_kpg(&pkt) || ((pkt.connected_mask & (1u << user_index)) == 0u)) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }

    state->dwPacketNumber = pkt.packet_number;
    if (!g_xinput_enabled) {
        xi_zero(&state->Gamepad, (uint64_t)sizeof(state->Gamepad));
        return ERROR_SUCCESS;
    }
    state->Gamepad.wButtons = include_guide ? pkt.buttons : (uint16_t)(pkt.buttons & ~XINPUT_GAMEPAD_GUIDE);
    state->Gamepad.bLeftTrigger = pkt.left_trigger;
    state->Gamepad.bRightTrigger = pkt.right_trigger;
    state->Gamepad.sThumbLX = pkt.thumb_lx;
    state->Gamepad.sThumbLY = pkt.thumb_ly;
    state->Gamepad.sThumbRX = pkt.thumb_rx;
    state->Gamepad.sThumbRY = pkt.thumb_ry;
    return ERROR_SUCCESS;
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        InitializeCriticalSection(&g_xi_cs);
        g_xi_cs_init = 1;
        OutputDebugStringA("[krait:xinput] loaded virtual playtest XInput shim\n");
    } else if (reason == 0u && !reserved && g_xi_cs_init) {
        EnterCriticalSection(&g_xi_cs);
        if (g_state_handle != INVALID_HANDLE) {
            CloseHandle(g_state_handle);
            g_state_handle = INVALID_HANDLE;
        }
        LeaveCriticalSection(&g_xi_cs);
        DeleteCriticalSection(&g_xi_cs);
        g_xi_cs_init = 0;
    }
    return 1;
}

uint32_t XInputGetState(uint32_t user_index, XInputState* state) {
    return xi_get_state_impl(user_index, state, 0);
}

uint32_t XInputGetStateEx(uint32_t user_index, XInputState* state) {
    return xi_get_state_impl(user_index, state, 1);
}

uint32_t XInputSetState(uint32_t user_index, const XInputVibration* vibration) {
    KpgGamepadPacket pkt;
    if (!vibration) {
        return ERROR_BAD_ARGUMENTS;
    }
    if (user_index >= 4u) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if (!xi_read_kpg(&pkt) || ((pkt.connected_mask & (1u << user_index)) == 0u)) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    return ERROR_SUCCESS;
}

uint32_t XInputGetCapabilities(uint32_t user_index, uint32_t flags, XInputCapabilities* caps) {
    KpgGamepadPacket pkt;
    (void)flags;
    if (!caps) {
        return ERROR_BAD_ARGUMENTS;
    }
    if (user_index >= 4u) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if (!xi_read_kpg(&pkt) || ((pkt.connected_mask & (1u << user_index)) == 0u)) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    xi_zero(caps, (uint64_t)sizeof(*caps));
    caps->Type = 1u;
    caps->SubType = 1u;
    caps->Flags = 0u;
    caps->Gamepad.wButtons = 0xF3FFu;
    caps->Gamepad.bLeftTrigger = 0xFFu;
    caps->Gamepad.bRightTrigger = 0xFFu;
    caps->Gamepad.sThumbLX = (int16_t)-64;
    caps->Gamepad.sThumbLY = (int16_t)-64;
    caps->Gamepad.sThumbRX = (int16_t)-64;
    caps->Gamepad.sThumbRY = (int16_t)-64;
    caps->Vibration.wLeftMotorSpeed = 0xFFFFu;
    caps->Vibration.wRightMotorSpeed = 0xFFFFu;
    return ERROR_SUCCESS;
}

uint32_t XInputGetCapabilitiesEx(uint32_t unk, uint32_t user_index, uint32_t flags, XInputCapabilitiesEx* caps_ex) {
    uint32_t rc;
    (void)unk;
    if (!caps_ex) {
        return ERROR_BAD_ARGUMENTS;
    }
    xi_zero(caps_ex, (uint64_t)sizeof(*caps_ex));
    rc = XInputGetCapabilities(user_index, flags, &caps_ex->Capabilities);
    if (rc != ERROR_SUCCESS) {
        return rc;
    }
    caps_ex->vendorId = 0x045Eu;
    caps_ex->productId = 0x028Eu;
    caps_ex->revisionId = 0x0110u;
    return ERROR_SUCCESS;
}

void XInputEnable(int32_t enable) {
    g_xinput_enabled = enable ? 1 : 0;
}

uint32_t XInputGetBatteryInformation(uint32_t user_index, uint8_t dev_type, XInputBatteryInformation* info) {
    KpgGamepadPacket pkt;
    (void)dev_type;
    if (!info) {
        return ERROR_BAD_ARGUMENTS;
    }
    if (user_index >= 4u) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if (!xi_read_kpg(&pkt) || ((pkt.connected_mask & (1u << user_index)) == 0u)) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    info->BatteryType = 1u;  /* BATTERY_TYPE_WIRED */
    info->BatteryLevel = 3u; /* BATTERY_LEVEL_FULL */
    return ERROR_SUCCESS;
}

uint32_t XInputGetKeystroke(uint32_t user_index, uint32_t reserved, XInputKeystroke* keystroke) {
    KpgGamepadPacket pkt;
    (void)reserved;
    if (!keystroke) {
        return ERROR_BAD_ARGUMENTS;
    }
    if (user_index == 0xFFu) {
        if (!xi_read_kpg(&pkt) || pkt.connected_mask == 0u) {
            return ERROR_DEVICE_NOT_CONNECTED;
        }
        xi_zero(keystroke, (uint64_t)sizeof(*keystroke));
        return ERROR_EMPTY;
    }
    if (user_index >= 4u) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if (!xi_read_kpg(&pkt) || ((pkt.connected_mask & (1u << user_index)) == 0u)) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    xi_zero(keystroke, (uint64_t)sizeof(*keystroke));
    return ERROR_EMPTY;
}

uint32_t XInputGetAudioDeviceIds(uint32_t user_index, uint16_t* render_id, uint32_t* render_count, uint16_t* capture_id,
                                 uint32_t* capture_count) {
    KpgGamepadPacket pkt;
    if (user_index >= 4u) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if (!xi_read_kpg(&pkt) || ((pkt.connected_mask & (1u << user_index)) == 0u)) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if (render_id && render_count && *render_count > 0u) {
        render_id[0] = 0u;
    }
    if (render_count) {
        *render_count = 0u;
    }
    if (capture_id && capture_count && *capture_count > 0u) {
        capture_id[0] = 0u;
    }
    if (capture_count) {
        *capture_count = 0u;
    }
    return ERROR_SUCCESS;
}

uint32_t XInputGetDSoundAudioDeviceGuids(uint32_t user_index, XiGuid* render_guid, XiGuid* capture_guid) {
    KpgGamepadPacket pkt;
    if (user_index >= 4u) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if (!xi_read_kpg(&pkt) || ((pkt.connected_mask & (1u << user_index)) == 0u)) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if (render_guid) {
        xi_zero(render_guid, (uint64_t)sizeof(*render_guid));
    }
    if (capture_guid) {
        xi_zero(capture_guid, (uint64_t)sizeof(*capture_guid));
    }
    return ERROR_SUCCESS;
}
