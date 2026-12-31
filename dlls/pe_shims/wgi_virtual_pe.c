// SPDX-License-Identifier: GPL-3.0-only
//
// File-backed virtual Windows.Gaming.Input PE32+ shim for opt-in in-prefix playtesting.
// Reads the 64-byte little-endian KPG1 gamepad state file named by
// KRAIT_GAMEPAD_STATE_FILE without opening any host input device nodes.

#include <stdint.h>

int _fltused = 0;

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void* CreateFileA(const char* path, uint32_t access, uint32_t share, void* sa, uint32_t disposition,
                         uint32_t flags, void* tmpl);
extern int32_t ReadFile(void* file, void* buf, uint32_t to_read, uint32_t* read_out, void* ov);
extern int32_t SetFilePointerEx(void* file, int64_t dist, int64_t* new_pos, uint32_t method);
extern int32_t CloseHandle(void* handle);
extern int32_t QueryPerformanceCounter(int64_t* count);
extern int32_t QueryPerformanceFrequency(int64_t* freq);
extern void OutputDebugStringA(const char* msg);
typedef struct WgiCriticalSection {
    uint64_t opaque[5];
} WgiCriticalSection;
extern void InitializeCriticalSection(WgiCriticalSection* cs);
extern void EnterCriticalSection(WgiCriticalSection* cs);
extern void LeaveCriticalSection(WgiCriticalSection* cs);
extern void DeleteCriticalSection(WgiCriticalSection* cs);

extern int32_t WindowsCreateString(const uint16_t* source, uint32_t len, void** out_hstr);
extern int32_t WindowsDeleteString(void* hstr);
extern const uint16_t* WindowsGetStringRawBuffer(void* hstr, uint32_t* out_len);
extern uint32_t WindowsGetStringLen(void* hstr);

#define S_OK 0
#define S_FALSE 1
#define E_NOINTERFACE ((int32_t)0x80004002u)
#define E_POINTER ((int32_t)0x80004003u)
#define E_OUTOFMEMORY ((int32_t)0x8007000Eu)
#define E_INVALIDARG ((int32_t)0x80070057u)
#define E_BOUNDS ((int32_t)0x8000000Bu)
#define E_NOTIMPL ((int32_t)0x80004001u)
#define CLASS_E_CLASSNOTAVAILABLE ((int32_t)0x80040111u)

#define KPG_MAGIC 0x4B504731u
#define KPG_VERSION 1u
#define KPG_FILE_SIZE 64u
#define MAX_SLOTS 4u
#define MAX_HANDLERS 16u

#define GENERIC_READ 0x80000000u
#define FILE_SHARE_ALL 0x00000007u
#define OPEN_EXISTING 3u
#define FILE_ATTRIBUTE_NORMAL 0x00000080u
#define INVALID_HANDLE ((void*)(intptr_t)(-1))

#define HEAP_ZERO_MEMORY 0x00000008u

/* XInput button bitmask in KPG1. */
#define XI_DPAD_UP 0x0001u
#define XI_DPAD_DOWN 0x0002u
#define XI_DPAD_LEFT 0x0004u
#define XI_DPAD_RIGHT 0x0008u
#define XI_START 0x0010u
#define XI_BACK 0x0020u
#define XI_LEFT_THUMB 0x0040u
#define XI_RIGHT_THUMB 0x0080u
#define XI_LEFT_SHOULDER 0x0100u
#define XI_RIGHT_SHOULDER 0x0200u
#define XI_A 0x1000u
#define XI_B 0x2000u
#define XI_X 0x4000u
#define XI_Y 0x8000u

/* WGI GamepadButtons bitmask. */
#define WGI_BTN_MENU 0x00000001u
#define WGI_BTN_VIEW 0x00000002u
#define WGI_BTN_A 0x00000004u
#define WGI_BTN_B 0x00000008u
#define WGI_BTN_X 0x00000010u
#define WGI_BTN_Y 0x00000020u
#define WGI_BTN_DPAD_UP 0x00000040u
#define WGI_BTN_DPAD_DOWN 0x00000080u
#define WGI_BTN_DPAD_LEFT 0x00000100u
#define WGI_BTN_DPAD_RIGHT 0x00000200u
#define WGI_BTN_LB 0x00000400u
#define WGI_BTN_RB 0x00000800u
#define WGI_BTN_LTHUMB 0x00001000u
#define WGI_BTN_RTHUMB 0x00002000u

/* WGI GameControllerSwitchPosition values. */
#define WGI_SW_CENTER 0
#define WGI_SW_UP 1
#define WGI_SW_UP_RIGHT 2
#define WGI_SW_RIGHT 3
#define WGI_SW_DOWN_RIGHT 4
#define WGI_SW_DOWN 5
#define WGI_SW_DOWN_LEFT 6
#define WGI_SW_LEFT 7
#define WGI_SW_UP_LEFT 8

/* WGI GameControllerButtonLabel values (Xbox layout). */
#define WGI_LABEL_NONE 0
#define WGI_LABEL_XBOX_BACK 1
#define WGI_LABEL_XBOX_START 2
#define WGI_LABEL_XBOX_MENU 3
#define WGI_LABEL_XBOX_VIEW 4
#define WGI_LABEL_XBOX_UP 5
#define WGI_LABEL_XBOX_DOWN 6
#define WGI_LABEL_XBOX_LEFT 7
#define WGI_LABEL_XBOX_RIGHT 8
#define WGI_LABEL_XBOX_A 9
#define WGI_LABEL_XBOX_B 10
#define WGI_LABEL_XBOX_X 11
#define WGI_LABEL_XBOX_Y 12
#define WGI_LABEL_XBOX_LB 13
#define WGI_LABEL_XBOX_LT 14
#define WGI_LABEL_XBOX_LS 15
#define WGI_LABEL_XBOX_RB 16
#define WGI_LABEL_XBOX_RT 17
#define WGI_LABEL_XBOX_RS 18

/* WGI GameControllerSwitchKind_EightWay. */
#define WGI_SWITCH_KIND_EIGHT_WAY 3

typedef struct WgiGuid {
    uint32_t data1;
    uint16_t data2;
    uint16_t data3;
    uint8_t data4[8];
} WgiGuid;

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

typedef struct WgiGamepadVibration {
    double left_motor;
    double right_motor;
    double left_trigger;
    double right_trigger;
} WgiGamepadVibration;

typedef struct WgiGamepadReading {
    uint64_t timestamp;
    uint32_t buttons;
    uint32_t pad;
    double left_trigger;
    double right_trigger;
    double left_thumbstick_x;
    double left_thumbstick_y;
    double right_thumbstick_x;
    double right_thumbstick_y;
} WgiGamepadReading;

typedef struct WgiEventToken {
    int64_t value;
} WgiEventToken;

typedef int32_t (*WgiEventHandlerInvokeFn)(void* self, void* sender, void* arg);

typedef struct WgiEventHandlerVtbl {
    void* qi;
    uint32_t (*add_ref)(void* self);
    uint32_t (*release)(void* self);
    WgiEventHandlerInvokeFn invoke;
} WgiEventHandlerVtbl;

typedef struct WgiEventHandler {
    const WgiEventHandlerVtbl* vtbl;
} WgiEventHandler;

typedef struct WgiHandlerSlot {
    int32_t used;
    int64_t token;
    WgiEventHandler* handler;
} WgiHandlerSlot;

/* Standard WinRT / COM IIDs. */
static const WgiGuid IID_IUNKNOWN = {
    0x00000000u, 0x0000u, 0x0000u, {0xC0u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x46u}};
static const WgiGuid IID_IINSPECTABLE = {
    0xAF86E2E0u, 0xB12Du, 0x4C6Au, {0x9Cu, 0x5Au, 0xD7u, 0xAAu, 0x65u, 0x10u, 0x1Eu, 0x90u}};
static const WgiGuid IID_IACTIVATION_FACTORY = {
    0x00000035u, 0x0000u, 0x0000u, {0xC0u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x46u}};
static const WgiGuid IID_IAGILE_OBJECT = {
    0x94EA2B94u, 0xE9CCu, 0x49E0u, {0xC0u, 0xFFu, 0xEEu, 0x64u, 0xCAu, 0x8Fu, 0x5Bu, 0x90u}};

/* Windows.Gaming.Input IIDs. */
static const WgiGuid IID_IGAMEPAD = {
    0xBC7BB43Cu, 0x0A69u, 0x3903u, {0x9Eu, 0x9Du, 0xA5u, 0x0Fu, 0x86u, 0xA4u, 0x5Du, 0xE5u}};
static const WgiGuid IID_IGAMEPAD2 = {
    0x3C1689BDu, 0x5915u, 0x4245u, {0xB0u, 0xC0u, 0xC8u, 0x9Fu, 0xAEu, 0x03u, 0x08u, 0xFFu}};
static const WgiGuid IID_IGAMEPAD_STATICS = {
    0x8BBCE529u, 0xD49Cu, 0x39E9u, {0x95u, 0x60u, 0xE4u, 0x7Du, 0xDEu, 0x96u, 0xB7u, 0xC8u}};
static const WgiGuid IID_IGAMEPAD_STATICS2 = {
    0x42676DC5u, 0x0856u, 0x47C4u, {0x92u, 0x13u, 0xB3u, 0x95u, 0x50u, 0x4Cu, 0x3Au, 0x3Cu}};
static const WgiGuid IID_IGAME_CONTROLLER = {
    0x1BAF6522u, 0x5F64u, 0x42C5u, {0x82u, 0x67u, 0xB9u, 0xFEu, 0x22u, 0x15u, 0xBFu, 0xBDu}};
static const WgiGuid IID_IGAME_CONTROLLER_BATTERY_INFO = {
    0xDCECC681u, 0x3963u, 0x4DA6u, {0x95u, 0x5Du, 0x55u, 0x3Fu, 0x3Bu, 0x6Fu, 0x61u, 0x61u}};
static const WgiGuid IID_IRAW_GAME_CONTROLLER = {
    0x7CAD6D91u, 0xA7E1u, 0x4F71u, {0x9Au, 0x78u, 0x33u, 0xE9u, 0xC5u, 0xDFu, 0xEAu, 0x62u}};
static const WgiGuid IID_IRAW_GAME_CONTROLLER2 = {
    0x43C0C035u, 0xBB73u, 0x4756u, {0xA7u, 0x87u, 0x3Eu, 0xD6u, 0xBEu, 0xA6u, 0x17u, 0xBDu}};
static const WgiGuid IID_IRAW_GAME_CONTROLLER_STATICS = {
    0xEB8D0792u, 0xE95Au, 0x4B19u, {0xAFu, 0xC7u, 0x0Au, 0x59u, 0xF8u, 0xBFu, 0x75u, 0x9Eu}};
static const WgiGuid IID_IARCADE_STICK_STATICS = {
    0x5C37B8C8u, 0x37B1u, 0x4AD8u, {0x94u, 0x58u, 0x20u, 0x0Fu, 0x1Au, 0x30u, 0x01u, 0x8Eu}};
static const WgiGuid IID_IRACING_WHEEL_STATICS = {
    0x3AC12CD5u, 0x581Bu, 0x4936u, {0x9Fu, 0x94u, 0x69u, 0xF1u, 0xE6u, 0x51u, 0x4Cu, 0x7Du}};
static const WgiGuid IID_IFLIGHT_STICK_STATICS = {
    0x5514924Au, 0xFECCu, 0x435Eu, {0x83u, 0xDCu, 0x5Cu, 0xECu, 0x8Au, 0x18u, 0xA5u, 0x20u}};
static const WgiGuid IID_IUINAV_STATICS = {
    0x2F14930Au, 0xF6F8u, 0x4A48u, {0x8Du, 0x89u, 0x94u, 0x78u, 0x6Cu, 0xCAu, 0x0Cu, 0x2Eu}};

/* Exact WinRT v5 parameterized collection IIDs. */
static const WgiGuid IID_IVECTOR_VIEW_GAMEPAD = {
    0xEB97BB69u, 0x09C9u, 0x5A99u, {0x86u, 0xB2u, 0x3Eu, 0x36u, 0x08u, 0x52u, 0x84u, 0xD4u}};
static const WgiGuid IID_IITERABLE_GAMEPAD = {
    0x47132BA0u, 0x6B17u, 0x5CD2u, {0xA8u, 0xBDu, 0xB5u, 0xD3u, 0x44u, 0x3Cu, 0xCBu, 0x13u}};
static const WgiGuid IID_IITERATOR_GAMEPAD = {
    0x246737E8u, 0x12BCu, 0x5C64u, {0xAFu, 0x52u, 0x06u, 0xDBu, 0x4Bu, 0x13u, 0xFAu, 0x2Fu}};
static const WgiGuid IID_IVECTOR_VIEW_RAW = {
    0x779CC322u, 0x40C0u, 0x55C1u, {0x8Du, 0xC5u, 0xCCu, 0x6Eu, 0x3Au, 0xFEu, 0x02u, 0xCFu}};
static const WgiGuid IID_IITERABLE_RAW = {
    0x8F2F08CCu, 0xF4F4u, 0x5539u, {0x93u, 0x57u, 0x1Fu, 0x07u, 0x33u, 0x4Du, 0x38u, 0x1Fu}};
static const WgiGuid IID_IITERATOR_RAW = {
    0x51CC88DCu, 0x66FBu, 0x55EAu, {0x9Au, 0x1Bu, 0xAAu, 0xDCu, 0xD7u, 0x1Cu, 0xC0u, 0x8Eu}};
static const WgiGuid IID_IVECTOR_VIEW_FFMOTOR = {
    0x5BFC5070u, 0x101Du, 0x5FBBu, {0x8Du, 0x5Fu, 0xCEu, 0x5Cu, 0x23u, 0xBEu, 0xCDu, 0xD9u}};
static const WgiGuid IID_IVECTOR_VIEW_HAPTICS = {
    0xE4CA9193u, 0xC656u, 0x5C9Au, {0xBBu, 0xAAu, 0xEBu, 0xE8u, 0xEDu, 0xC0u, 0x31u, 0x74u}};
static const WgiGuid IID_IITERABLE_HAPTICS = {
    0x71A1C4C8u, 0xDC82u, 0x5261u, {0xB3u, 0xC1u, 0x2Fu, 0xE3u, 0xF0u, 0xE9u, 0xC3u, 0x08u}};

static void* g_state_handle = INVALID_HANDLE;
static int32_t g_env_checked = 0;
static char g_state_path[512];
static int64_t g_next_token = 1;
static WgiCriticalSection g_wgi_cs;
static int32_t g_wgi_cs_init = 0;

static WgiHandlerSlot g_gp_added[MAX_HANDLERS];
static WgiHandlerSlot g_gp_removed[MAX_HANDLERS];
static WgiHandlerSlot g_raw_added[MAX_HANDLERS];
static WgiHandlerSlot g_raw_removed[MAX_HANDLERS];

/* Forward declarations for interface vtables. */
typedef struct WgiControllerObj WgiControllerObj;
typedef struct WgiVectorViewObj WgiVectorViewObj;
typedef struct WgiIteratorObj WgiIteratorObj;
typedef struct WgiFactoryObj WgiFactoryObj;

/* Multi-interface tear-off controller representing one virtual Xbox slot. */
typedef struct WgiControllerIface {
    const void* const* vtbl;
    WgiControllerObj* parent;
} WgiControllerIface;

struct WgiControllerObj {
    WgiControllerIface gamepad;
    WgiControllerIface gamepad2;
    WgiControllerIface game_controller;
    WgiControllerIface battery_info;
    WgiControllerIface raw;
    WgiControllerIface raw2;
    int32_t ref_count;
    uint32_t slot;
    WgiGamepadVibration vibration;
};

#define VEC_KIND_GAMEPAD 0u
#define VEC_KIND_RAW 1u
#define VEC_KIND_EMPTY 2u

struct WgiVectorViewObj {
    const void* const* vec_vtbl;
    const void* const* iter_vtbl;
    WgiVectorViewObj* self_ptr;
    int32_t ref_count;
    uint32_t kind;
    uint32_t count;
    uint32_t slots[MAX_SLOTS];
};

struct WgiIteratorObj {
    const void* const* vtbl;
    int32_t ref_count;
    uint32_t kind;
    uint32_t count;
    uint32_t pos;
    uint32_t slots[MAX_SLOTS];
};

#define FAC_KIND_GAMEPAD 0u
#define FAC_KIND_RAW 1u
#define FAC_KIND_ARCADE 2u
#define FAC_KIND_WHEEL 3u
#define FAC_KIND_FLIGHT 4u
#define FAC_KIND_UINAV 5u

typedef struct WgiFactoryIface {
    const void* const* vtbl;
    WgiFactoryObj* parent;
} WgiFactoryIface;

struct WgiFactoryObj {
    WgiFactoryIface primary;
    WgiFactoryIface statics;
    WgiFactoryIface statics2;
    int32_t ref_count;
    uint32_t kind;
};

static WgiControllerObj g_slots[MAX_SLOTS];
static WgiFactoryObj g_factories[6];
static int32_t g_globals_init = 0;

static void wgi_zero(void* dst, uint64_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    uint64_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static int32_t wgi_guid_eq(const WgiGuid* a, const WgiGuid* b) {
    uint32_t i;
    if (!a || !b) {
        return 0;
    }
    if (a->data1 != b->data1 || a->data2 != b->data2 || a->data3 != b->data3) {
        return 0;
    }
    for (i = 0u; i < 8u; ++i) {
        if (a->data4[i] != b->data4[i]) {
            return 0;
        }
    }
    return 1;
}

static int32_t wgi_wstr_eq(const uint16_t* a, uint32_t alen, const uint16_t* b) {
    uint32_t i;
    for (i = 0u; i < alen; ++i) {
        if (b[i] == 0u || a[i] != b[i]) {
            return 0;
        }
    }
    return b[alen] == 0u;
}

static int32_t wgi_make_hstr(const uint16_t* s, void** out) {
    uint32_t len = 0u;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    while (s[len] != 0u) {
        len++;
    }
    return WindowsCreateString(s, len, out);
}

static uint64_t wgi_now_100ns(void) {
    int64_t c = 0;
    int64_t f = 0;
    QueryPerformanceCounter(&c);
    QueryPerformanceFrequency(&f);
    if (f <= 0) {
        return (uint64_t)c;
    }
    return (uint64_t)((c / f) * 10000000LL + ((c % f) * 10000000LL) / f);
}

static int32_t wgi_read_kpg(KpgGamepadPacket* out) {
    uint32_t read_bytes = 0u;
    int64_t new_pos = 0;
    if (!out) {
        return 0;
    }
    wgi_zero(out, (uint64_t)sizeof(*out));

    if (g_wgi_cs_init) {
        EnterCriticalSection(&g_wgi_cs);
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
        if (g_wgi_cs_init) {
            LeaveCriticalSection(&g_wgi_cs);
        }
        return 0;
    }

    if (g_state_handle == INVALID_HANDLE) {
        void* h = CreateFileA(g_state_path, GENERIC_READ, FILE_SHARE_ALL, (void*)0, OPEN_EXISTING,
                              FILE_ATTRIBUTE_NORMAL, (void*)0);
        if (h == INVALID_HANDLE) {
            if (g_wgi_cs_init) {
                LeaveCriticalSection(&g_wgi_cs);
            }
            return 0;
        }
        g_state_handle = h;
    }

    if (!SetFilePointerEx(g_state_handle, 0, &new_pos, 0u)) {
        CloseHandle(g_state_handle);
        g_state_handle = INVALID_HANDLE;
        if (g_wgi_cs_init) {
            LeaveCriticalSection(&g_wgi_cs);
        }
        return 0;
    }
    if (!ReadFile(g_state_handle, out, KPG_FILE_SIZE, &read_bytes, (void*)0) || read_bytes < KPG_FILE_SIZE) {
        CloseHandle(g_state_handle);
        g_state_handle = INVALID_HANDLE;
        if (g_wgi_cs_init) {
            LeaveCriticalSection(&g_wgi_cs);
        }
        return 0;
    }
    if (g_wgi_cs_init) {
        LeaveCriticalSection(&g_wgi_cs);
    }
    if (out->magic != KPG_MAGIC || out->version != KPG_VERSION) {
        return 0;
    }
    return 1;
}

static uint32_t wgi_map_buttons(uint16_t xi) {
    uint32_t out = 0u;
    if (xi & XI_START) {
        out |= WGI_BTN_MENU;
    }
    if (xi & XI_BACK) {
        out |= WGI_BTN_VIEW;
    }
    if (xi & XI_A) {
        out |= WGI_BTN_A;
    }
    if (xi & XI_B) {
        out |= WGI_BTN_B;
    }
    if (xi & XI_X) {
        out |= WGI_BTN_X;
    }
    if (xi & XI_Y) {
        out |= WGI_BTN_Y;
    }
    if (xi & XI_DPAD_UP) {
        out |= WGI_BTN_DPAD_UP;
    }
    if (xi & XI_DPAD_DOWN) {
        out |= WGI_BTN_DPAD_DOWN;
    }
    if (xi & XI_DPAD_LEFT) {
        out |= WGI_BTN_DPAD_LEFT;
    }
    if (xi & XI_DPAD_RIGHT) {
        out |= WGI_BTN_DPAD_RIGHT;
    }
    if (xi & XI_LEFT_SHOULDER) {
        out |= WGI_BTN_LB;
    }
    if (xi & XI_RIGHT_SHOULDER) {
        out |= WGI_BTN_RB;
    }
    if (xi & XI_LEFT_THUMB) {
        out |= WGI_BTN_LTHUMB;
    }
    if (xi & XI_RIGHT_THUMB) {
        out |= WGI_BTN_RTHUMB;
    }
    return out;
}

static double wgi_norm_axis(int16_t raw) {
    double v = (double)raw / 32767.0;
    if (v < -1.0) {
        return -1.0;
    }
    if (v > 1.0) {
        return 1.0;
    }
    return v;
}

static int32_t wgi_map_dpad_switch(uint16_t xi) {
    int32_t up = (xi & XI_DPAD_UP) ? 1 : 0;
    int32_t down = (xi & XI_DPAD_DOWN) ? 1 : 0;
    int32_t left = (xi & XI_DPAD_LEFT) ? 1 : 0;
    int32_t right = (xi & XI_DPAD_RIGHT) ? 1 : 0;
    if (up && right) {
        return WGI_SW_UP_RIGHT;
    }
    if (up && left) {
        return WGI_SW_UP_LEFT;
    }
    if (down && right) {
        return WGI_SW_DOWN_RIGHT;
    }
    if (down && left) {
        return WGI_SW_DOWN_LEFT;
    }
    if (up) {
        return WGI_SW_UP;
    }
    if (down) {
        return WGI_SW_DOWN;
    }
    if (left) {
        return WGI_SW_LEFT;
    }
    if (right) {
        return WGI_SW_RIGHT;
    }
    return WGI_SW_CENTER;
}

static void wgi_fill_reading(uint32_t slot, WgiGamepadReading* reading) {
    KpgGamepadPacket pkt;
    wgi_zero(reading, (uint64_t)sizeof(*reading));
    reading->timestamp = wgi_now_100ns();
    if (!wgi_read_kpg(&pkt) || ((pkt.connected_mask & (1u << slot)) == 0u)) {
        return;
    }
    reading->buttons = wgi_map_buttons(pkt.buttons);
    reading->left_trigger = (double)pkt.left_trigger / 255.0;
    reading->right_trigger = (double)pkt.right_trigger / 255.0;
    reading->left_thumbstick_x = wgi_norm_axis(pkt.thumb_lx);
    reading->left_thumbstick_y = wgi_norm_axis(pkt.thumb_ly);
    reading->right_thumbstick_x = wgi_norm_axis(pkt.thumb_rx);
    reading->right_thumbstick_y = wgi_norm_axis(pkt.thumb_ry);
}

static uint32_t wgi_collect_connected(uint32_t out_slots[MAX_SLOTS]) {
    KpgGamepadPacket pkt;
    uint32_t count = 0u;
    uint32_t i;
    if (!wgi_read_kpg(&pkt)) {
        return 0u;
    }
    for (i = 0u; i < MAX_SLOTS; ++i) {
        if ((pkt.connected_mask & (1u << i)) != 0u) {
            out_slots[count++] = i;
        }
    }
    return count;
}

/* ----- IInspectable helpers ----- */
static int32_t wgi_insp_get_iids(void* self, uint32_t* count, WgiGuid** iids) {
    (void)self;
    if (!count || !iids) {
        return E_POINTER;
    }
    *count = 0u;
    *iids = (WgiGuid*)0;
    return S_OK;
}

static int32_t wgi_insp_trust_level(void* self, int32_t* level) {
    (void)self;
    if (!level) {
        return E_POINTER;
    }
    *level = 0; /* BaseTrust */
    return S_OK;
}

static int32_t wgi_gamepad_rc_name(void* self, void** name) {
    static const uint16_t k_name[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm', 'i', 'n', 'g', '.',
                                      'I', 'n', 'p', 'u', 't', '.', 'G', 'a', 'm', 'e', 'p', 'a', 'd', 0};
    (void)self;
    return wgi_make_hstr(k_name, name);
}

static int32_t wgi_raw_rc_name(void* self, void** name) {
    static const uint16_t k_name[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm', 'i', 'n',
                                      'g', '.', 'I', 'n', 'p', 'u', 't', '.', 'R', 'a', 'w', 'G', 'a',
                                      'm', 'e', 'C', 'o', 'n', 't', 'r', 'o', 'l', 'l', 'e', 'r', 0};
    (void)self;
    return wgi_make_hstr(k_name, name);
}

static int32_t wgi_generic_rc_name(void* self, void** name) {
    static const uint16_t k_name[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm',
                                      'i', 'n', 'g', '.', 'I', 'n', 'p', 'u', 't', 0};
    (void)self;
    return wgi_make_hstr(k_name, name);
}

/* ----- Virtual Controller object ----- */
static void wgi_init_globals(void);

static int32_t wgi_ctrl_qi_parent(WgiControllerObj* c, const WgiGuid* riid, void** out) {
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    if (!riid) {
        return E_POINTER;
    }
    if (wgi_guid_eq(riid, &IID_IUNKNOWN) || wgi_guid_eq(riid, &IID_IINSPECTABLE) ||
        wgi_guid_eq(riid, &IID_IAGILE_OBJECT) || wgi_guid_eq(riid, &IID_IGAMEPAD)) {
        *out = &c->gamepad;
        return S_OK;
    }
    if (wgi_guid_eq(riid, &IID_IGAMEPAD2)) {
        *out = &c->gamepad2;
        return S_OK;
    }
    if (wgi_guid_eq(riid, &IID_IGAME_CONTROLLER)) {
        *out = &c->game_controller;
        return S_OK;
    }
    if (wgi_guid_eq(riid, &IID_IGAME_CONTROLLER_BATTERY_INFO)) {
        *out = &c->battery_info;
        return S_OK;
    }
    if (wgi_guid_eq(riid, &IID_IRAW_GAME_CONTROLLER)) {
        *out = &c->raw;
        return S_OK;
    }
    if (wgi_guid_eq(riid, &IID_IRAW_GAME_CONTROLLER2)) {
        *out = &c->raw2;
        return S_OK;
    }
    return E_NOINTERFACE;
}

static int32_t wgi_ctrl_qi(void* self, const WgiGuid* riid, void** out) {
    WgiControllerIface* iface = (WgiControllerIface*)self;
    return wgi_ctrl_qi_parent(iface->parent, riid, out);
}

static uint32_t wgi_static_addref(void* self) {
    (void)self;
    return 1u;
}

static uint32_t wgi_static_release(void* self) {
    (void)self;
    return 1u;
}

static WgiVectorViewObj* wgi_alloc_vector_view(uint32_t kind, uint32_t count, const uint32_t slots[MAX_SLOTS]);

static int32_t wgi_gp_get_vibration(void* self, WgiGamepadVibration* out) {
    WgiControllerIface* iface = (WgiControllerIface*)self;
    if (!out) {
        return E_POINTER;
    }
    *out = iface->parent->vibration;
    return S_OK;
}

static int32_t wgi_gp_put_vibration(void* self, const WgiGamepadVibration* vib) {
    WgiControllerIface* iface = (WgiControllerIface*)self;
    if (vib) {
        iface->parent->vibration = *vib;
    }
    return S_OK;
}

static int32_t wgi_gp_get_reading(void* self, WgiGamepadReading* out) {
    WgiControllerIface* iface = (WgiControllerIface*)self;
    if (!out) {
        return E_POINTER;
    }
    wgi_fill_reading(iface->parent->slot, out);
    return S_OK;
}

static int32_t wgi_gp2_get_btn_label(void* self, uint32_t button, int32_t* label) {
    (void)self;
    if (!label) {
        return E_POINTER;
    }
    switch (button) {
    case WGI_BTN_MENU:
        *label = WGI_LABEL_XBOX_MENU;
        break;
    case WGI_BTN_VIEW:
        *label = WGI_LABEL_XBOX_VIEW;
        break;
    case WGI_BTN_A:
        *label = WGI_LABEL_XBOX_A;
        break;
    case WGI_BTN_B:
        *label = WGI_LABEL_XBOX_B;
        break;
    case WGI_BTN_X:
        *label = WGI_LABEL_XBOX_X;
        break;
    case WGI_BTN_Y:
        *label = WGI_LABEL_XBOX_Y;
        break;
    case WGI_BTN_DPAD_UP:
        *label = WGI_LABEL_XBOX_UP;
        break;
    case WGI_BTN_DPAD_DOWN:
        *label = WGI_LABEL_XBOX_DOWN;
        break;
    case WGI_BTN_DPAD_LEFT:
        *label = WGI_LABEL_XBOX_LEFT;
        break;
    case WGI_BTN_DPAD_RIGHT:
        *label = WGI_LABEL_XBOX_RIGHT;
        break;
    case WGI_BTN_LB:
        *label = WGI_LABEL_XBOX_LB;
        break;
    case WGI_BTN_RB:
        *label = WGI_LABEL_XBOX_RB;
        break;
    case WGI_BTN_LTHUMB:
        *label = WGI_LABEL_XBOX_LS;
        break;
    case WGI_BTN_RTHUMB:
        *label = WGI_LABEL_XBOX_RS;
        break;
    default:
        *label = WGI_LABEL_NONE;
        break;
    }
    return S_OK;
}

static int32_t wgi_gc_add_event_noop(void* self, void* handler, WgiEventToken* token) {
    (void)self;
    (void)handler;
    if (!token) {
        return E_POINTER;
    }
    token->value = __atomic_fetch_add(&g_next_token, 1, __ATOMIC_ACQ_REL);
    return S_OK;
}

static int32_t wgi_gc_remove_event_noop(void* self, WgiEventToken token) {
    (void)self;
    (void)token;
    return S_OK;
}

static int32_t wgi_gc_get_headset(void* self, void** out) {
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    return S_OK;
}

static int32_t wgi_gc_get_is_wireless(void* self, uint8_t* out) {
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = 0u;
    return S_OK;
}

static int32_t wgi_gc_get_user(void* self, void** out) {
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    return S_OK;
}

static int32_t wgi_batt_try_get_report(void* self, void** out) {
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    return S_OK;
}

static int32_t wgi_raw_axis_count(void* self, int32_t* out) {
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = 6;
    return S_OK;
}

static int32_t wgi_raw_button_count(void* self, int32_t* out) {
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = 10;
    return S_OK;
}

static int32_t wgi_raw_get_ff_motors(void* self, void** out) {
    uint32_t empty[MAX_SLOTS] = {0u, 0u, 0u, 0u};
    WgiVectorViewObj* vv;
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    vv = wgi_alloc_vector_view(VEC_KIND_EMPTY, 0u, empty);
    if (!vv) {
        *out = (void*)0;
        return E_OUTOFMEMORY;
    }
    *out = vv;
    return S_OK;
}

static int32_t wgi_raw_hw_pid(void* self, uint16_t* out) {
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = 0x0B12u;
    return S_OK;
}

static int32_t wgi_raw_hw_vid(void* self, uint16_t* out) {
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = 0x045Eu;
    return S_OK;
}

static int32_t wgi_raw_switch_count(void* self, int32_t* out) {
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = 1;
    return S_OK;
}

static int32_t wgi_raw_btn_label(void* self, int32_t idx, int32_t* out) {
    static const int32_t k_labels[10] = {
        WGI_LABEL_XBOX_A,  WGI_LABEL_XBOX_B,    WGI_LABEL_XBOX_X,    WGI_LABEL_XBOX_Y,  WGI_LABEL_XBOX_LB,
        WGI_LABEL_XBOX_RB, WGI_LABEL_XBOX_VIEW, WGI_LABEL_XBOX_MENU, WGI_LABEL_XBOX_LS, WGI_LABEL_XBOX_RS,
    };
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (idx >= 0 && idx < 10) ? k_labels[idx] : WGI_LABEL_NONE;
    return S_OK;
}

static int32_t wgi_raw_get_reading(void* self, uint32_t btn_len, uint8_t* btns, uint32_t sw_len, int32_t* sws,
                                   uint32_t ax_len, double* axs, uint64_t* ts) {
    WgiControllerIface* iface = (WgiControllerIface*)self;
    KpgGamepadPacket pkt;
    uint32_t i;
    uint16_t b = 0u;
    int32_t connected = 0;

    if (ts) {
        *ts = wgi_now_100ns();
    }
    connected = wgi_read_kpg(&pkt) && ((pkt.connected_mask & (1u << iface->parent->slot)) != 0u);
    if (connected) {
        b = pkt.buttons;
    }
    if (btns && btn_len > 0u) {
        static const uint16_t k_btn_masks[10] = {
            XI_A,    XI_B,     XI_X,          XI_Y,           XI_LEFT_SHOULDER, XI_RIGHT_SHOULDER,
            XI_BACK, XI_START, XI_LEFT_THUMB, XI_RIGHT_THUMB,
        };
        for (i = 0u; i < btn_len; ++i) {
            btns[i] = (i < 10u && (b & k_btn_masks[i]) != 0u) ? 1u : 0u;
        }
    }
    if (sws && sw_len > 0u) {
        sws[0] = connected ? wgi_map_dpad_switch(b) : WGI_SW_CENTER;
        for (i = 1u; i < sw_len; ++i) {
            sws[i] = WGI_SW_CENTER;
        }
    }
    if (axs && ax_len > 0u) {
        double vals[6] = {0.5, 0.5, 0.0, 0.5, 0.5, 0.0};
        if (connected) {
            vals[0] = (wgi_norm_axis(pkt.thumb_lx) + 1.0) * 0.5;
            vals[1] = (1.0 - wgi_norm_axis(pkt.thumb_ly)) * 0.5;
            vals[2] = (double)pkt.left_trigger / 255.0;
            vals[3] = (wgi_norm_axis(pkt.thumb_rx) + 1.0) * 0.5;
            vals[4] = (1.0 - wgi_norm_axis(pkt.thumb_ry)) * 0.5;
            vals[5] = (double)pkt.right_trigger / 255.0;
        }
        for (i = 0u; i < ax_len; ++i) {
            axs[i] = (i < 6u) ? vals[i] : 0.0;
        }
    }
    return S_OK;
}

static int32_t wgi_raw_switch_kind(void* self, int32_t idx, int32_t* out) {
    (void)self;
    (void)idx;
    if (!out) {
        return E_POINTER;
    }
    *out = WGI_SWITCH_KIND_EIGHT_WAY;
    return S_OK;
}

static int32_t wgi_raw2_get_haptics(void* self, void** out) {
    return wgi_raw_get_ff_motors(self, out);
}

static int32_t wgi_raw2_non_roamable_id(void* self, void** out) {
    WgiControllerIface* iface = (WgiControllerIface*)self;
    uint16_t buf[12] = {'K', 'R', 'A', 'I', 'T', '-', 'W', 'G', 'I', '-', (uint16_t)('0' + iface->parent->slot), 0};
    return wgi_make_hstr(buf, out);
}

static int32_t wgi_raw2_display_name(void* self, void** out) {
    static const uint16_t k_name[] = {'X', 'b', 'o', 'x', ' ', 'W', 'i', 'r', 'e', 'l', 'e', 's', 's',
                                      ' ', 'C', 'o', 'n', 't', 'r', 'o', 'l', 'l', 'e', 'r', 0};
    (void)self;
    return wgi_make_hstr(k_name, out);
}

static const void* const g_vtbl_igamepad[9] = {
    (const void*)wgi_ctrl_qi,          (const void*)wgi_static_addref,    (const void*)wgi_static_release,
    (const void*)wgi_insp_get_iids,    (const void*)wgi_gamepad_rc_name,  (const void*)wgi_insp_trust_level,
    (const void*)wgi_gp_get_vibration, (const void*)wgi_gp_put_vibration, (const void*)wgi_gp_get_reading,
};

static const void* const g_vtbl_igamepad2[7] = {
    (const void*)wgi_ctrl_qi,           (const void*)wgi_static_addref,   (const void*)wgi_static_release,
    (const void*)wgi_insp_get_iids,     (const void*)wgi_gamepad_rc_name, (const void*)wgi_insp_trust_level,
    (const void*)wgi_gp2_get_btn_label,
};

static const void* const g_vtbl_igame_controller[15] = {
    (const void*)wgi_ctrl_qi,           (const void*)wgi_static_addref,
    (const void*)wgi_static_release,    (const void*)wgi_insp_get_iids,
    (const void*)wgi_generic_rc_name,   (const void*)wgi_insp_trust_level,
    (const void*)wgi_gc_add_event_noop, (const void*)wgi_gc_remove_event_noop,
    (const void*)wgi_gc_add_event_noop, (const void*)wgi_gc_remove_event_noop,
    (const void*)wgi_gc_add_event_noop, (const void*)wgi_gc_remove_event_noop,
    (const void*)wgi_gc_get_headset,    (const void*)wgi_gc_get_is_wireless,
    (const void*)wgi_gc_get_user,
};

static const void* const g_vtbl_ibattery_info[7] = {
    (const void*)wgi_ctrl_qi,
    (const void*)wgi_static_addref,
    (const void*)wgi_static_release,
    (const void*)wgi_insp_get_iids,
    (const void*)wgi_generic_rc_name,
    (const void*)wgi_insp_trust_level,
    (const void*)wgi_batt_try_get_report,
};

static const void* const g_vtbl_iraw[15] = {
    (const void*)wgi_ctrl_qi,        (const void*)wgi_static_addref,    (const void*)wgi_static_release,
    (const void*)wgi_insp_get_iids,  (const void*)wgi_raw_rc_name,      (const void*)wgi_insp_trust_level,
    (const void*)wgi_raw_axis_count, (const void*)wgi_raw_button_count, (const void*)wgi_raw_get_ff_motors,
    (const void*)wgi_raw_hw_pid,     (const void*)wgi_raw_hw_vid,       (const void*)wgi_raw_switch_count,
    (const void*)wgi_raw_btn_label,  (const void*)wgi_raw_get_reading,  (const void*)wgi_raw_switch_kind,
};

static const void* const g_vtbl_iraw2[9] = {
    (const void*)wgi_ctrl_qi,          (const void*)wgi_static_addref,        (const void*)wgi_static_release,
    (const void*)wgi_insp_get_iids,    (const void*)wgi_raw_rc_name,          (const void*)wgi_insp_trust_level,
    (const void*)wgi_raw2_get_haptics, (const void*)wgi_raw2_non_roamable_id, (const void*)wgi_raw2_display_name,
};

/* ----- IIterator<T> ----- */
static int32_t wgi_iter_qi(void* self, const WgiGuid* riid, void** out) {
    WgiIteratorObj* it = (WgiIteratorObj*)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    if (!riid) {
        return E_POINTER;
    }
    if (wgi_guid_eq(riid, &IID_IUNKNOWN) || wgi_guid_eq(riid, &IID_IINSPECTABLE) ||
        wgi_guid_eq(riid, &IID_IAGILE_OBJECT) ||
        (it->kind == VEC_KIND_GAMEPAD && wgi_guid_eq(riid, &IID_IITERATOR_GAMEPAD)) ||
        (it->kind == VEC_KIND_RAW && wgi_guid_eq(riid, &IID_IITERATOR_RAW))) {
        __atomic_add_fetch(&it->ref_count, 1, __ATOMIC_ACQ_REL);
        *out = it;
        return S_OK;
    }
    return E_NOINTERFACE;
}

static uint32_t wgi_iter_addref(void* self) {
    WgiIteratorObj* it = (WgiIteratorObj*)self;
    return (uint32_t)__atomic_add_fetch(&it->ref_count, 1, __ATOMIC_ACQ_REL);
}

static uint32_t wgi_iter_release(void* self) {
    WgiIteratorObj* it = (WgiIteratorObj*)self;
    int32_t rem = __atomic_sub_fetch(&it->ref_count, 1, __ATOMIC_ACQ_REL);
    if (rem <= 0) {
        HeapFree(GetProcessHeap(), 0u, it);
        return 0u;
    }
    return (uint32_t)rem;
}

static void* wgi_slot_iface(uint32_t kind, uint32_t slot) {
    if (kind == VEC_KIND_RAW) {
        return &g_slots[slot].raw;
    }
    return &g_slots[slot].gamepad;
}

static int32_t wgi_iter_current(void* self, void** out) {
    WgiIteratorObj* it = (WgiIteratorObj*)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    if (it->pos >= it->count) {
        return E_BOUNDS;
    }
    *out = wgi_slot_iface(it->kind, it->slots[it->pos]);
    return S_OK;
}

static int32_t wgi_iter_has_current(void* self, uint8_t* out) {
    WgiIteratorObj* it = (WgiIteratorObj*)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (it->pos < it->count) ? 1u : 0u;
    return S_OK;
}

static int32_t wgi_iter_move_next(void* self, uint8_t* out) {
    WgiIteratorObj* it = (WgiIteratorObj*)self;
    if (!out) {
        return E_POINTER;
    }
    if (it->pos < it->count) {
        it->pos++;
    }
    *out = (it->pos < it->count) ? 1u : 0u;
    return S_OK;
}

static int32_t wgi_iter_get_many(void* self, uint32_t cap, void** items, uint32_t* actual) {
    WgiIteratorObj* it = (WgiIteratorObj*)self;
    uint32_t n = 0u;
    if (!actual) {
        return E_POINTER;
    }
    while (n < cap && it->pos < it->count) {
        if (items) {
            items[n] = wgi_slot_iface(it->kind, it->slots[it->pos]);
        }
        it->pos++;
        n++;
    }
    *actual = n;
    return S_OK;
}

static const void* const g_vtbl_iiterator[10] = {
    (const void*)wgi_iter_qi,       (const void*)wgi_iter_addref,      (const void*)wgi_iter_release,
    (const void*)wgi_insp_get_iids, (const void*)wgi_generic_rc_name,  (const void*)wgi_insp_trust_level,
    (const void*)wgi_iter_current,  (const void*)wgi_iter_has_current, (const void*)wgi_iter_move_next,
    (const void*)wgi_iter_get_many,
};

/* ----- IVectorView<T> + IIterable<T> ----- */
static int32_t wgi_vec_qi_obj(WgiVectorViewObj* vv, const WgiGuid* riid, void** out) {
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    if (!riid) {
        return E_POINTER;
    }
    if (wgi_guid_eq(riid, &IID_IUNKNOWN) || wgi_guid_eq(riid, &IID_IINSPECTABLE) ||
        wgi_guid_eq(riid, &IID_IAGILE_OBJECT) ||
        (vv->kind == VEC_KIND_GAMEPAD && wgi_guid_eq(riid, &IID_IVECTOR_VIEW_GAMEPAD)) ||
        (vv->kind == VEC_KIND_RAW && wgi_guid_eq(riid, &IID_IVECTOR_VIEW_RAW)) ||
        (vv->kind == VEC_KIND_EMPTY &&
         (wgi_guid_eq(riid, &IID_IVECTOR_VIEW_FFMOTOR) || wgi_guid_eq(riid, &IID_IVECTOR_VIEW_HAPTICS)))) {
        __atomic_add_fetch(&vv->ref_count, 1, __ATOMIC_ACQ_REL);
        *out = &vv->vec_vtbl;
        return S_OK;
    }
    if ((vv->kind == VEC_KIND_GAMEPAD && wgi_guid_eq(riid, &IID_IITERABLE_GAMEPAD)) ||
        (vv->kind == VEC_KIND_RAW && wgi_guid_eq(riid, &IID_IITERABLE_RAW)) ||
        (vv->kind == VEC_KIND_EMPTY && wgi_guid_eq(riid, &IID_IITERABLE_HAPTICS))) {
        __atomic_add_fetch(&vv->ref_count, 1, __ATOMIC_ACQ_REL);
        *out = &vv->iter_vtbl;
        return S_OK;
    }
    return E_NOINTERFACE;
}

static int32_t wgi_vec_qi(void* self, const WgiGuid* riid, void** out) {
    return wgi_vec_qi_obj((WgiVectorViewObj*)self, riid, out);
}

static uint32_t wgi_vec_addref(void* self) {
    WgiVectorViewObj* vv = (WgiVectorViewObj*)self;
    return (uint32_t)__atomic_add_fetch(&vv->ref_count, 1, __ATOMIC_ACQ_REL);
}

static uint32_t wgi_vec_release(void* self) {
    WgiVectorViewObj* vv = (WgiVectorViewObj*)self;
    int32_t rem = __atomic_sub_fetch(&vv->ref_count, 1, __ATOMIC_ACQ_REL);
    if (rem <= 0) {
        HeapFree(GetProcessHeap(), 0u, vv);
        return 0u;
    }
    return (uint32_t)rem;
}

static int32_t wgi_vec_get_at(void* self, uint32_t index, void** out) {
    WgiVectorViewObj* vv = (WgiVectorViewObj*)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    if (index >= vv->count) {
        return E_BOUNDS;
    }
    *out = wgi_slot_iface(vv->kind, vv->slots[index]);
    return S_OK;
}

static int32_t wgi_vec_get_size(void* self, uint32_t* out) {
    WgiVectorViewObj* vv = (WgiVectorViewObj*)self;
    if (!out) {
        return E_POINTER;
    }
    *out = vv->count;
    return S_OK;
}

static int32_t wgi_vec_index_of(void* self, void* value, uint32_t* index, uint8_t* found) {
    WgiVectorViewObj* vv = (WgiVectorViewObj*)self;
    uint32_t i;
    if (!index || !found) {
        return E_POINTER;
    }
    *index = 0u;
    *found = 0u;
    for (i = 0u; i < vv->count; ++i) {
        if (wgi_slot_iface(vv->kind, vv->slots[i]) == value) {
            *index = i;
            *found = 1u;
            return S_OK;
        }
    }
    return S_OK;
}

static int32_t wgi_vec_get_many(void* self, uint32_t start, uint32_t cap, void** items, uint32_t* actual) {
    WgiVectorViewObj* vv = (WgiVectorViewObj*)self;
    uint32_t n = 0u;
    if (!actual) {
        return E_POINTER;
    }
    if (start >= vv->count) {
        *actual = 0u;
        return S_OK;
    }
    while (n < cap && n < vv->count - start) {
        if (items) {
            items[n] = wgi_slot_iface(vv->kind, vv->slots[start + n]);
        }
        n++;
    }
    *actual = n;
    return S_OK;
}

static WgiVectorViewObj* wgi_iter_to_parent(void* self) {
    return *(WgiVectorViewObj**)((uint8_t*)self + sizeof(void*));
}

static int32_t wgi_iterable_qi(void* self, const WgiGuid* riid, void** out) {
    return wgi_vec_qi_obj(wgi_iter_to_parent(self), riid, out);
}

static uint32_t wgi_iterable_addref(void* self) {
    return wgi_vec_addref(wgi_iter_to_parent(self));
}

static uint32_t wgi_iterable_release(void* self) {
    return wgi_vec_release(wgi_iter_to_parent(self));
}

static int32_t wgi_iterable_first(void* self, void** out) {
    WgiVectorViewObj* vv = wgi_iter_to_parent(self);
    WgiIteratorObj* it;
    uint32_t i;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    it = (WgiIteratorObj*)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, (uint64_t)sizeof(WgiIteratorObj));
    if (!it) {
        return E_OUTOFMEMORY;
    }
    it->vtbl = g_vtbl_iiterator;
    it->ref_count = 1;
    it->kind = vv->kind;
    it->count = vv->count;
    it->pos = 0u;
    for (i = 0u; i < vv->count && i < MAX_SLOTS; ++i) {
        it->slots[i] = vv->slots[i];
    }
    *out = it;
    return S_OK;
}

static const void* const g_vtbl_ivector_view[10] = {
    (const void*)wgi_vec_qi,        (const void*)wgi_vec_addref,      (const void*)wgi_vec_release,
    (const void*)wgi_insp_get_iids, (const void*)wgi_generic_rc_name, (const void*)wgi_insp_trust_level,
    (const void*)wgi_vec_get_at,    (const void*)wgi_vec_get_size,    (const void*)wgi_vec_index_of,
    (const void*)wgi_vec_get_many,
};

static const void* const g_vtbl_iiterable[7] = {
    (const void*)wgi_iterable_qi,    (const void*)wgi_iterable_addref, (const void*)wgi_iterable_release,
    (const void*)wgi_insp_get_iids,  (const void*)wgi_generic_rc_name, (const void*)wgi_insp_trust_level,
    (const void*)wgi_iterable_first,
};

static WgiVectorViewObj* wgi_alloc_vector_view(uint32_t kind, uint32_t count, const uint32_t slots[MAX_SLOTS]) {
    WgiVectorViewObj* vv;
    uint32_t i;
    vv = (WgiVectorViewObj*)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, (uint64_t)sizeof(WgiVectorViewObj));
    if (!vv) {
        return (WgiVectorViewObj*)0;
    }
    vv->vec_vtbl = g_vtbl_ivector_view;
    vv->iter_vtbl = g_vtbl_iiterable;
    vv->self_ptr = vv;
    vv->ref_count = 1;
    vv->kind = kind;
    vv->count = count;
    for (i = 0u; i < count && i < MAX_SLOTS; ++i) {
        vv->slots[i] = slots[i];
    }
    return vv;
}

/* ----- Activation factories & statics ----- */
static int32_t wgi_add_handler(WgiHandlerSlot* table, WgiEventHandler* handler, WgiEventToken* token,
                               uint32_t ctrl_kind) {
    uint32_t i;
    uint32_t slots[MAX_SLOTS];
    uint32_t count;
    if (!token) {
        return E_POINTER;
    }
    token->value = __atomic_fetch_add(&g_next_token, 1, __ATOMIC_ACQ_REL);
    if (!handler) {
        return S_OK;
    }
    if (g_wgi_cs_init) {
        EnterCriticalSection(&g_wgi_cs);
    }
    for (i = 0u; i < MAX_HANDLERS; ++i) {
        if (!table[i].used) {
            table[i].used = 1;
            table[i].token = token->value;
            table[i].handler = handler;
            if (handler->vtbl && handler->vtbl->add_ref) {
                handler->vtbl->add_ref(handler);
            }
            break;
        }
    }
    if (g_wgi_cs_init) {
        LeaveCriticalSection(&g_wgi_cs);
    }
    /* Notify newly registered listener of already-connected virtual slots. */
    count = wgi_collect_connected(slots);
    if (handler->vtbl && handler->vtbl->invoke) {
        int held_ref = 0;
        if (handler->vtbl->add_ref) {
            handler->vtbl->add_ref(handler);
            held_ref = 1;
        }
        for (i = 0u; i < count; ++i) {
            handler->vtbl->invoke(handler, (void*)0, wgi_slot_iface(ctrl_kind, slots[i]));
        }
        if (held_ref && handler->vtbl->release) {
            handler->vtbl->release(handler);
        }
    }
    return S_OK;
}

static int32_t wgi_remove_handler(WgiHandlerSlot* table, WgiEventToken token) {
    uint32_t i;
    WgiEventHandler* to_release = (WgiEventHandler*)0;
    if (g_wgi_cs_init) {
        EnterCriticalSection(&g_wgi_cs);
    }
    for (i = 0u; i < MAX_HANDLERS; ++i) {
        if (table[i].used && table[i].token == token.value) {
            to_release = table[i].handler;
            table[i].used = 0;
            table[i].token = 0;
            table[i].handler = (WgiEventHandler*)0;
            break;
        }
    }
    if (g_wgi_cs_init) {
        LeaveCriticalSection(&g_wgi_cs);
    }
    if (to_release && to_release->vtbl && to_release->vtbl->release) {
        to_release->vtbl->release(to_release);
    }
    return S_OK;
}

static int32_t wgi_fac_qi(void* self, const WgiGuid* riid, void** out) {
    WgiFactoryIface* iface = (WgiFactoryIface*)self;
    WgiFactoryObj* f = iface->parent;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    if (!riid) {
        return E_POINTER;
    }
    if (wgi_guid_eq(riid, &IID_IUNKNOWN) || wgi_guid_eq(riid, &IID_IINSPECTABLE) ||
        wgi_guid_eq(riid, &IID_IAGILE_OBJECT) || wgi_guid_eq(riid, &IID_IACTIVATION_FACTORY)) {
        *out = &f->primary;
        return S_OK;
    }
    if (f->kind == FAC_KIND_GAMEPAD && wgi_guid_eq(riid, &IID_IGAMEPAD_STATICS)) {
        *out = &f->statics;
        return S_OK;
    }
    if (f->kind == FAC_KIND_GAMEPAD && wgi_guid_eq(riid, &IID_IGAMEPAD_STATICS2)) {
        *out = &f->statics2;
        return S_OK;
    }
    if (f->kind == FAC_KIND_RAW && wgi_guid_eq(riid, &IID_IRAW_GAME_CONTROLLER_STATICS)) {
        *out = &f->statics;
        return S_OK;
    }
    if (f->kind == FAC_KIND_ARCADE && wgi_guid_eq(riid, &IID_IARCADE_STICK_STATICS)) {
        *out = &f->statics;
        return S_OK;
    }
    if (f->kind == FAC_KIND_WHEEL && wgi_guid_eq(riid, &IID_IRACING_WHEEL_STATICS)) {
        *out = &f->statics;
        return S_OK;
    }
    if (f->kind == FAC_KIND_FLIGHT && wgi_guid_eq(riid, &IID_IFLIGHT_STICK_STATICS)) {
        *out = &f->statics;
        return S_OK;
    }
    if (f->kind == FAC_KIND_UINAV && wgi_guid_eq(riid, &IID_IUINAV_STATICS)) {
        *out = &f->statics;
        return S_OK;
    }
    return E_NOINTERFACE;
}

static int32_t wgi_fac_activate(void* self, void** out) {
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    return E_NOTIMPL;
}

static int32_t wgi_gp_stat_add_added(void* self, void* handler, WgiEventToken* token) {
    (void)self;
    return wgi_add_handler(g_gp_added, (WgiEventHandler*)handler, token, VEC_KIND_GAMEPAD);
}

static int32_t wgi_gp_stat_rem_added(void* self, WgiEventToken token) {
    (void)self;
    return wgi_remove_handler(g_gp_added, token);
}

static int32_t wgi_gp_stat_add_removed(void* self, void* handler, WgiEventToken* token) {
    (void)self;
    (void)handler;
    if (!token) {
        return E_POINTER;
    }
    token->value = __atomic_fetch_add(&g_next_token, 1, __ATOMIC_ACQ_REL);
    return S_OK;
}

static int32_t wgi_gp_stat_rem_removed(void* self, WgiEventToken token) {
    (void)self;
    return wgi_remove_handler(g_gp_removed, token);
}

static int32_t wgi_gp_stat_get_gamepads(void* self, void** out) {
    uint32_t slots[MAX_SLOTS];
    uint32_t count;
    WgiVectorViewObj* vv;
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    count = wgi_collect_connected(slots);
    vv = wgi_alloc_vector_view(VEC_KIND_GAMEPAD, count, slots);
    if (!vv) {
        *out = (void*)0;
        return E_OUTOFMEMORY;
    }
    *out = vv;
    return S_OK;
}

static int32_t wgi_gp_stat2_from_gc(void* self, void* gc, void** out) {
    uint32_t i;
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    if (!gc) {
        return S_OK;
    }
    for (i = 0u; i < MAX_SLOTS; ++i) {
        if (gc == &g_slots[i].gamepad || gc == &g_slots[i].game_controller || gc == &g_slots[i].raw) {
            *out = &g_slots[i].gamepad;
            return S_OK;
        }
    }
    return S_OK;
}

static int32_t wgi_raw_stat_add_added(void* self, void* handler, WgiEventToken* token) {
    (void)self;
    return wgi_add_handler(g_raw_added, (WgiEventHandler*)handler, token, VEC_KIND_RAW);
}

static int32_t wgi_raw_stat_rem_added(void* self, WgiEventToken token) {
    (void)self;
    return wgi_remove_handler(g_raw_added, token);
}

static int32_t wgi_raw_stat_add_removed(void* self, void* handler, WgiEventToken* token) {
    (void)self;
    (void)handler;
    if (!token) {
        return E_POINTER;
    }
    token->value = __atomic_fetch_add(&g_next_token, 1, __ATOMIC_ACQ_REL);
    return S_OK;
}

static int32_t wgi_raw_stat_rem_removed(void* self, WgiEventToken token) {
    (void)self;
    return wgi_remove_handler(g_raw_removed, token);
}

static int32_t wgi_raw_stat_get_ctrls(void* self, void** out) {
    uint32_t slots[MAX_SLOTS];
    uint32_t count;
    WgiVectorViewObj* vv;
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    count = wgi_collect_connected(slots);
    vv = wgi_alloc_vector_view(VEC_KIND_RAW, count, slots);
    if (!vv) {
        *out = (void*)0;
        return E_OUTOFMEMORY;
    }
    *out = vv;
    return S_OK;
}

static int32_t wgi_raw_stat_from_gc(void* self, void* gc, void** out) {
    uint32_t i;
    (void)self;
    if (!out) {
        return E_POINTER;
    }
    *out = (void*)0;
    if (!gc) {
        return S_OK;
    }
    for (i = 0u; i < MAX_SLOTS; ++i) {
        if (gc == &g_slots[i].gamepad || gc == &g_slots[i].game_controller || gc == &g_slots[i].raw) {
            *out = &g_slots[i].raw;
            return S_OK;
        }
    }
    return S_OK;
}

static int32_t wgi_empty_stat_get_all(void* self, void** out) {
    return wgi_raw_get_ff_motors(self, out);
}

static const void* const g_vtbl_activation_factory[7] = {
    (const void*)wgi_fac_qi,        (const void*)wgi_static_addref,   (const void*)wgi_static_release,
    (const void*)wgi_insp_get_iids, (const void*)wgi_generic_rc_name, (const void*)wgi_insp_trust_level,
    (const void*)wgi_fac_activate,
};

static const void* const g_vtbl_gp_statics[11] = {
    (const void*)wgi_fac_qi,
    (const void*)wgi_static_addref,
    (const void*)wgi_static_release,
    (const void*)wgi_insp_get_iids,
    (const void*)wgi_gamepad_rc_name,
    (const void*)wgi_insp_trust_level,
    (const void*)wgi_gp_stat_add_added,
    (const void*)wgi_gp_stat_rem_added,
    (const void*)wgi_gp_stat_add_removed,
    (const void*)wgi_gp_stat_rem_removed,
    (const void*)wgi_gp_stat_get_gamepads,
};

static const void* const g_vtbl_gp_statics2[7] = {
    (const void*)wgi_fac_qi,           (const void*)wgi_static_addref,   (const void*)wgi_static_release,
    (const void*)wgi_insp_get_iids,    (const void*)wgi_gamepad_rc_name, (const void*)wgi_insp_trust_level,
    (const void*)wgi_gp_stat2_from_gc,
};

static const void* const g_vtbl_raw_statics[12] = {
    (const void*)wgi_fac_qi,
    (const void*)wgi_static_addref,
    (const void*)wgi_static_release,
    (const void*)wgi_insp_get_iids,
    (const void*)wgi_raw_rc_name,
    (const void*)wgi_insp_trust_level,
    (const void*)wgi_raw_stat_add_added,
    (const void*)wgi_raw_stat_rem_added,
    (const void*)wgi_raw_stat_add_removed,
    (const void*)wgi_raw_stat_rem_removed,
    (const void*)wgi_raw_stat_get_ctrls,
    (const void*)wgi_raw_stat_from_gc,
};

static const void* const g_vtbl_empty_statics[11] = {
    (const void*)wgi_fac_qi,
    (const void*)wgi_static_addref,
    (const void*)wgi_static_release,
    (const void*)wgi_insp_get_iids,
    (const void*)wgi_generic_rc_name,
    (const void*)wgi_insp_trust_level,
    (const void*)wgi_gc_add_event_noop,
    (const void*)wgi_gc_remove_event_noop,
    (const void*)wgi_gc_add_event_noop,
    (const void*)wgi_gc_remove_event_noop,
    (const void*)wgi_empty_stat_get_all,
};

static void wgi_init_globals(void) {
    uint32_t i;
    if (g_globals_init) {
        return;
    }
    for (i = 0u; i < MAX_SLOTS; ++i) {
        wgi_zero(&g_slots[i], (uint64_t)sizeof(WgiControllerObj));
        g_slots[i].slot = i;
        g_slots[i].ref_count = 1;
        g_slots[i].gamepad.vtbl = g_vtbl_igamepad;
        g_slots[i].gamepad.parent = &g_slots[i];
        g_slots[i].gamepad2.vtbl = g_vtbl_igamepad2;
        g_slots[i].gamepad2.parent = &g_slots[i];
        g_slots[i].game_controller.vtbl = g_vtbl_igame_controller;
        g_slots[i].game_controller.parent = &g_slots[i];
        g_slots[i].battery_info.vtbl = g_vtbl_ibattery_info;
        g_slots[i].battery_info.parent = &g_slots[i];
        g_slots[i].raw.vtbl = g_vtbl_iraw;
        g_slots[i].raw.parent = &g_slots[i];
        g_slots[i].raw2.vtbl = g_vtbl_iraw2;
        g_slots[i].raw2.parent = &g_slots[i];
    }
    for (i = 0u; i < 6u; ++i) {
        wgi_zero(&g_factories[i], (uint64_t)sizeof(WgiFactoryObj));
        g_factories[i].kind = i;
        g_factories[i].ref_count = 1;
        g_factories[i].primary.vtbl = g_vtbl_activation_factory;
        g_factories[i].primary.parent = &g_factories[i];
        g_factories[i].statics.parent = &g_factories[i];
        g_factories[i].statics2.vtbl = g_vtbl_gp_statics2;
        g_factories[i].statics2.parent = &g_factories[i];
        if (i == FAC_KIND_GAMEPAD) {
            g_factories[i].statics.vtbl = g_vtbl_gp_statics;
        } else if (i == FAC_KIND_RAW) {
            g_factories[i].statics.vtbl = g_vtbl_raw_statics;
        } else {
            g_factories[i].statics.vtbl = g_vtbl_empty_statics;
        }
    }
    g_globals_init = 1;
}

int32_t DllMain(void* instance, uint32_t reason, void* reserved) {
    (void)instance;
    (void)reserved;
    if (reason == 1u) {
        InitializeCriticalSection(&g_wgi_cs);
        g_wgi_cs_init = 1;
        wgi_init_globals();
    } else if (reason == 0u && g_wgi_cs_init && !reserved) {
        EnterCriticalSection(&g_wgi_cs);
        if (g_state_handle != INVALID_HANDLE) {
            CloseHandle(g_state_handle);
            g_state_handle = INVALID_HANDLE;
        }
        LeaveCriticalSection(&g_wgi_cs);
        DeleteCriticalSection(&g_wgi_cs);
        g_wgi_cs_init = 0;
    }
    return 1;
}

int32_t DllCanUnloadNow(void) {
    return S_FALSE;
}

int32_t DllGetActivationFactory(void* activatable_class_id, void** factory) {
    static const uint16_t k_cls_gamepad[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm', 'i', 'n', 'g', '.',
                                             'I', 'n', 'p', 'u', 't', '.', 'G', 'a', 'm', 'e', 'p', 'a', 'd', 0};
    static const uint16_t k_cls_raw[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm', 'i', 'n',
                                         'g', '.', 'I', 'n', 'p', 'u', 't', '.', 'R', 'a', 'w', 'G', 'a',
                                         'm', 'e', 'C', 'o', 'n', 't', 'r', 'o', 'l', 'l', 'e', 'r', 0};
    static const uint16_t k_cls_arcade[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm',
                                            'i', 'n', 'g', '.', 'I', 'n', 'p', 'u', 't', '.', 'A',
                                            'r', 'c', 'a', 'd', 'e', 'S', 't', 'i', 'c', 'k', 0};
    static const uint16_t k_cls_wheel[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm',
                                           'i', 'n', 'g', '.', 'I', 'n', 'p', 'u', 't', '.', 'R',
                                           'a', 'c', 'i', 'n', 'g', 'W', 'h', 'e', 'e', 'l', 0};
    static const uint16_t k_cls_flight[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm',
                                            'i', 'n', 'g', '.', 'I', 'n', 'p', 'u', 't', '.', 'F',
                                            'l', 'i', 'g', 'h', 't', 'S', 't', 'i', 'c', 'k', 0};
    static const uint16_t k_cls_uinav[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm', 'i', 'n', 'g', '.',
                                           'I', 'n', 'p', 'u', 't', '.', 'U', 'I', 'N', 'a', 'v', 'i', 'g', 'a', 't',
                                           'i', 'o', 'n', 'C', 'o', 'n', 't', 'r', 'o', 'l', 'l', 'e', 'r', 0};
    uint32_t len = 0u;
    const uint16_t* raw;

    wgi_init_globals();
    if (!factory) {
        return E_POINTER;
    }
    *factory = (void*)0;
    if (!activatable_class_id) {
        return E_INVALIDARG;
    }
    raw = WindowsGetStringRawBuffer(activatable_class_id, &len);
    if (!raw || len == 0u) {
        return E_INVALIDARG;
    }
    if (wgi_wstr_eq(raw, len, k_cls_gamepad)) {
        *factory = &g_factories[FAC_KIND_GAMEPAD].primary;
        return S_OK;
    }
    if (wgi_wstr_eq(raw, len, k_cls_raw)) {
        *factory = &g_factories[FAC_KIND_RAW].primary;
        return S_OK;
    }
    if (wgi_wstr_eq(raw, len, k_cls_arcade)) {
        *factory = &g_factories[FAC_KIND_ARCADE].primary;
        return S_OK;
    }
    if (wgi_wstr_eq(raw, len, k_cls_wheel)) {
        *factory = &g_factories[FAC_KIND_WHEEL].primary;
        return S_OK;
    }
    if (wgi_wstr_eq(raw, len, k_cls_flight)) {
        *factory = &g_factories[FAC_KIND_FLIGHT].primary;
        return S_OK;
    }
    if (wgi_wstr_eq(raw, len, k_cls_uinav)) {
        *factory = &g_factories[FAC_KIND_UINAV].primary;
        return S_OK;
    }
    return CLASS_E_CLASSNOTAVAILABLE;
}

int32_t DllGetClassObject(const WgiGuid* rclsid, const WgiGuid* riid, void** out) {
    (void)rclsid;
    (void)riid;
    if (out) {
        *out = (void*)0;
    }
    return CLASS_E_CLASSNOTAVAILABLE;
}
