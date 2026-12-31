// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

int _fltused = 0;

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void OutputDebugStringA(const char* msg);
extern int32_t QueryPerformanceCounter(int64_t* out);
extern int32_t QueryPerformanceFrequency(int64_t* out);
extern void* CreateEventA(void* sa, int32_t manual_reset, int32_t initial_state, const char* name);
extern int32_t CloseHandle(void* h);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void* CreateFileA(const char* path, uint32_t access, uint32_t share, void* sa, uint32_t disposition,
                         uint32_t flags, void* tmpl);
extern int32_t ReadFile(void* file, void* buf, uint32_t to_read, uint32_t* read_out, void* ov);
extern int32_t SetFilePointerEx(void* file, int64_t dist, int64_t* new_pos, uint32_t method);
extern void* GetCurrentProcess(void);
extern int32_t DuplicateHandle(void* src_proc, void* src_handle, void* dst_proc, void** dst_handle, uint32_t access,
                               int32_t inherit, uint32_t options);
typedef struct GiCriticalSection {
    uint64_t opaque[5];
} GiCriticalSection;
extern void InitializeCriticalSection(GiCriticalSection* cs);
extern void EnterCriticalSection(GiCriticalSection* cs);
extern void LeaveCriticalSection(GiCriticalSection* cs);
extern void DeleteCriticalSection(GiCriticalSection* cs);

typedef struct GiKpgPacket {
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
} GiKpgPacket;

typedef struct GiGuid {
    uint32_t data1;
    uint16_t data2;
    uint16_t data3;
    uint8_t data4[8];
} GiGuid;

typedef struct GiGamepadState {
    uint32_t buttons;
    float left_trigger;
    float right_trigger;
    float left_thumbstick_x;
    float left_thumbstick_y;
    float right_thumbstick_x;
    float right_thumbstick_y;
} GiGamepadState;

typedef struct GiRumbleParams {
    float low_frequency;
    float high_frequency;
    float left_trigger;
    float right_trigger;
} GiRumbleParams;

typedef struct GiAxisMapping {
    uint32_t controller_element_kind;
    uint32_t controller_index;
    uint8_t is_inverted;
    uint8_t from_positive_only;
    uint8_t pad[2];
    uint32_t reference_element_kind;
    uint32_t reference_element_index;
} GiAxisMapping;

typedef struct GiButtonMapping {
    uint32_t controller_element_kind;
    uint32_t controller_index;
    uint8_t is_inverted;
    uint8_t pad[3];
    uint32_t switch_position_mask;
} GiButtonMapping;

typedef struct GiSwitchMapping {
    uint32_t controller_element_kind;
    uint32_t controller_index;
} GiSwitchMapping;

typedef struct GiDeviceInfo {
    uint32_t info_size;
    uint16_t vendor_id;
    uint16_t product_id;
    uint16_t revision_number;
    uint8_t interface_number;
    uint8_t collection_number;
    uint32_t usage;
    uint64_t hardware_version;
    uint64_t firmware_version;
    uint8_t device_id[32];
    uint8_t device_root_id[32];
    uint32_t device_family;
    uint32_t capabilities;
    uint32_t supported_input;
    uint32_t supported_rumble_motors;
    uint8_t reserved_tail[160];
} GiDeviceInfo;
_Static_assert(sizeof(GiDeviceInfo) == 272u, "GameInputDeviceInfo ABI size");

typedef struct GiObj {
    const void* const* vtbl;
    const void* const* v1_vtbl;
    struct GiObj* self_ptr;
    int32_t ref_count;
    uint32_t kind;
    uint64_t timestamp;
    void* event_handle;
    struct GiObj* parent_device;
} GiObj;

static const void* const g_gi_v3_vtbl[];

static GiObj* gi_from_v1(void* iface) {
    if (!iface) {
        return (GiObj*)0;
    }
    return *(GiObj**)((uint8_t*)iface + sizeof(void*));
}

static const GiGuid GI_IID_IUNKNOWN = {
    0x00000000u, 0x0000u, 0x0000u, {0xC0u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x46u}};
static const GiGuid GI_IID_V0 = {
    0x11BE2A7Eu, 0x4254u, 0x445Au, {0x9Cu, 0x09u, 0xFFu, 0xC4u, 0x0Fu, 0x00u, 0x69u, 0x18u}};
static const GiGuid GI_IID_V1 = {
    0x40FFB7E4u, 0x6150u, 0x407Au, {0xB4u, 0x39u, 0x13u, 0x2Bu, 0xADu, 0xD0u, 0x8Du, 0x2Du}};
static const GiGuid GI_IID_V2 = {
    0xB03661A3u, 0x4137u, 0x4608u, {0x97u, 0x13u, 0x30u, 0x99u, 0x2Bu, 0x5Du, 0x90u, 0x35u}};
static const GiGuid GI_IID_V3 = {
    0xC44772B4u, 0x5248u, 0x4719u, {0xA8u, 0x24u, 0x41u, 0xAAu, 0x3Cu, 0x6Eu, 0xA1u, 0x46u}};
static const GiGuid GI_IID_READING = {
    0x2156947Au, 0xE1FAu, 0x4DE0u, {0xA3u, 0x0Bu, 0xD8u, 0x12u, 0x93u, 0x1Du, 0xBDu, 0x8Du}};
static const GiGuid GI_IID_DEVICE = {
    0x31DD86FBu, 0x4C1Bu, 0x408Au, {0x86u, 0x8Fu, 0x43u, 0x9Bu, 0x3Cu, 0xD4u, 0x71u, 0x25u}};
static const GiGuid GI_IID_DISPATCHER = {
    0x415EED2Eu, 0x98CBu, 0x42C2u, {0x8Fu, 0x28u, 0xB9u, 0x46u, 0x01u, 0x07u, 0x4Eu, 0x31u}};
static const GiGuid GI_IID_FF = {
    0x51BDA05Eu, 0xF742u, 0x45D9u, {0xB0u, 0x85u, 0x94u, 0x44u, 0xAEu, 0x48u, 0x38u, 0x1Du}};
static const GiGuid GI_IID_REPORT = {
    0x61F08CF1u, 0x1FFCu, 0x40CAu, {0xA2u, 0xB8u, 0xE1u, 0xABu, 0x8Bu, 0xC5u, 0xB6u, 0xDCu}};
static const GiGuid GI_IID_MAPPER = {
    0x72A19DF2u, 0x20DDu, 0x41DBu, {0xB3u, 0x99u, 0xF2u, 0xBCu, 0xA9u, 0x6Cu, 0xE2u, 0x57u}};

static GiDeviceInfo g_default_dev_info = {
    (uint32_t)sizeof(GiDeviceInfo),
    0x045Eu,
    0x0B12u,
    0x0100u,
    0u,
    0u,
    0u,
    0u,
    0u,
    {1u},
    {1u},
    102u,
    0u,
    0x0004000Eu,
    0x0Fu,
    {0u},
};

static uint64_t g_next_token = 1u;
static GiCriticalSection g_gi_kpg_cs;
static int32_t g_gi_cs_init = 0;

static void gi_zero(void* dst, uint64_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    uint64_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static int gi_guid_eq(const GiGuid* a, const GiGuid* b) {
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

static int64_t g_gi_qpf = 0;

static uint64_t gi_now_us(void) {
    int64_t c = 0;
    int64_t f = __atomic_load_n(&g_gi_qpf, __ATOMIC_ACQUIRE);
    QueryPerformanceCounter(&c);
    if (f <= 0) {
        if (QueryPerformanceFrequency(&f) && f > 0) {
            __atomic_store_n(&g_gi_qpf, f, __ATOMIC_RELEASE);
        } else {
            return (uint64_t)c;
        }
    }
    return (uint64_t)((c / f) * 1000000LL + ((c % f) * 1000000LL) / f);
}

static GiObj* gi_alloc(const void* const* vtbl, uint32_t kind) {
    GiObj* obj = (GiObj*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(GiObj));
    if (!obj) {
        return (GiObj*)0;
    }
    obj->vtbl = vtbl;
    obj->v1_vtbl = g_gi_v3_vtbl;
    obj->self_ptr = obj;
    obj->ref_count = 1;
    obj->kind = kind;
    obj->timestamp = gi_now_us();
    obj->event_handle = (void*)0;
    obj->parent_device = (GiObj*)0;
    return obj;
}

static uint32_t gi_add_ref(GiObj* self) {
    if (!self) {
        return 0u;
    }
    return (uint32_t)__atomic_add_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
}

static uint32_t gi_release(GiObj* self) {
    int32_t rem;
    if (!self) {
        return 0u;
    }
    rem = __atomic_sub_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
    if (rem <= 0) {
        if (self->event_handle) {
            CloseHandle(self->event_handle);
        }
        if (self->parent_device) {
            gi_release(self->parent_device);
        }
        HeapFree(GetProcessHeap(), 0u, self);
        return 0u;
    }
    return (uint32_t)rem;
}

static int32_t gi_qi_common(GiObj* self, const GiGuid* riid, void** out, const GiGuid* expected) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)0;
    if (!riid) {
        return (int32_t)0x80004003u;
    }
    if (gi_guid_eq(riid, &GI_IID_IUNKNOWN) || gi_guid_eq(riid, expected)) {
        gi_add_ref(self);
        *out = self;
        return 0;
    }
    return (int32_t)0x80004002u;
}

static int32_t gi_main_qi(GiObj* self, const GiGuid* riid, void** out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)0;
    if (!riid) {
        return (int32_t)0x80004003u;
    }
    if (gi_guid_eq(riid, &GI_IID_IUNKNOWN) || gi_guid_eq(riid, &GI_IID_V0)) {
        gi_add_ref(self);
        *out = self;
        return 0;
    }
    if (gi_guid_eq(riid, &GI_IID_V1) || gi_guid_eq(riid, &GI_IID_V2) || gi_guid_eq(riid, &GI_IID_V3)) {
        gi_add_ref(self);
        *out = &self->v1_vtbl;
        return 0;
    }
    return (int32_t)0x80004002u;
}

static int32_t gi_dev_qi(GiObj* self, const GiGuid* riid, void** out) {
    return gi_qi_common(self, riid, out, &GI_IID_DEVICE);
}

static int32_t gi_rd_qi(GiObj* self, const GiGuid* riid, void** out) {
    return gi_qi_common(self, riid, out, &GI_IID_READING);
}

static int32_t gi_disp_qi(GiObj* self, const GiGuid* riid, void** out) {
    return gi_qi_common(self, riid, out, &GI_IID_DISPATCHER);
}

static int32_t gi_ff_qi(GiObj* self, const GiGuid* riid, void** out) {
    return gi_qi_common(self, riid, out, &GI_IID_FF);
}

static int32_t gi_rep_qi(GiObj* self, const GiGuid* riid, void** out) {
    return gi_qi_common(self, riid, out, &GI_IID_REPORT);
}

static int32_t gi_map_qi(GiObj* self, const GiGuid* riid, void** out) {
    return gi_qi_common(self, riid, out, &GI_IID_MAPPER);
}

static uint8_t map_axis(GiObj* self, uint32_t idx, GiAxisMapping* out) {
    (void)self;
    if (!out || idx >= 8u) {
        return 0u;
    }
    gi_zero(out, (uint64_t)sizeof(*out));
    out->controller_element_kind = 1u;
    out->controller_index = idx;
    return 1u;
}

static uint8_t map_btn(GiObj* self, uint32_t idx, GiButtonMapping* out) {
    (void)self;
    if (!out || idx >= 32u) {
        return 0u;
    }
    gi_zero(out, (uint64_t)sizeof(*out));
    out->controller_element_kind = 2u;
    out->controller_index = idx;
    return 1u;
}

static uint8_t map_sw(GiObj* self, uint32_t idx, GiSwitchMapping* out) {
    (void)self;
    if (!out || idx >= 4u) {
        return 0u;
    }
    out->controller_element_kind = 3u;
    out->controller_index = idx;
    return 1u;
}

static const void* const g_mapper_vtbl[] = {
    (const void*)gi_map_qi, (const void*)gi_add_ref, (const void*)gi_release, (const void*)map_btn,
    (const void*)map_axis,  (const void*)map_axis,   (const void*)map_btn,    (const void*)map_sw,
    (const void*)map_axis,  (const void*)map_btn,    (const void*)map_axis,   (const void*)map_btn,
    (const void*)map_axis,  (const void*)map_btn,    (const void*)map_axis,   (const void*)map_btn,
    (const void*)map_sw,
};

static const void* const g_ff_vtbl[];
static const void* const g_rep_vtbl[];
static const void* const g_dev_vtbl[];
static const void* const g_dev_v1_vtbl[];
static const void* const g_rd_vtbl[];
static const void* const g_disp_vtbl[];

static void stub_void(void) {}
static uint32_t stub_u32_zero(void) {
    return 0u;
}
static uint8_t stub_u8_one(void) {
    return 1u;
}
static uint8_t stub_u8_zero(void) {
    return 0u;
}
static int32_t stub_s_ok(void) {
    return 0;
}
static float stub_f32_one(void) {
    return 1.0f;
}

static const GiDeviceInfo* dev_get_info(GiObj* self) {
    (void)self;
    return &g_default_dev_info;
}

static int32_t dev_v1_get_info(GiObj* self, const GiDeviceInfo** out_info) {
    (void)self;
    if (!out_info) {
        return (int32_t)0x80004003u;
    }
    *out_info = &g_default_dev_info;
    return 0;
}

static uint32_t dev_get_status(GiObj* self) {
    (void)self;
    return 1u; /* Connected */
}

static void dev_set_rumble(GiObj* self, const GiRumbleParams* p) {
    (void)self;
    (void)p;
}

static int32_t dev_create_ff(GiObj* self, uint32_t motor, const void* params, GiObj** out) {
    GiObj* eff;
    (void)motor;
    (void)params;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    eff = gi_alloc(g_ff_vtbl, 0u);
    if (!eff) {
        return (int32_t)0x8007000Eu;
    }
    gi_add_ref(self);
    eff->parent_device = self;
    *out = eff;
    return 0;
}

static int32_t dev_create_report(GiObj* self, uint32_t id, uint32_t kind, GiObj** out) {
    GiObj* rep;
    (void)id;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    rep = gi_alloc(g_rep_vtbl, kind);
    if (!rep) {
        return (int32_t)0x8007000Eu;
    }
    gi_add_ref(self);
    rep->parent_device = self;
    *out = rep;
    return 0;
}

static void child_get_device(GiObj* self, GiObj** out) {
    if (!out) {
        return;
    }
    if (self && self->parent_device) {
        gi_add_ref(self->parent_device);
        *out = self->parent_device;
    } else {
        *out = gi_alloc(g_dev_vtbl, 0x0004000Eu);
    }
}

static const void* const g_ff_vtbl[] = {
    (const void*)gi_ff_qi,      (const void*)gi_add_ref,    (const void*)gi_release, (const void*)child_get_device,
    (const void*)stub_u32_zero, (const void*)stub_f32_one,  (const void*)stub_void,  (const void*)stub_void,
    (const void*)stub_u8_one,   (const void*)stub_u32_zero, (const void*)stub_void,
};

static const void* const g_rep_vtbl[] = {
    (const void*)gi_rep_qi,    (const void*)gi_add_ref,    (const void*)gi_release,    (const void*)child_get_device,
    (const void*)stub_void,    (const void*)stub_u32_zero, (const void*)stub_u32_zero, (const void*)stub_u32_zero,
    (const void*)stub_u8_zero, (const void*)stub_u8_zero,  (const void*)stub_u8_zero,  (const void*)stub_void,
};

static const void* const g_dev_vtbl[] = {
    (const void*)gi_dev_qi,      (const void*)gi_add_ref, (const void*)gi_release,        (const void*)dev_get_info,
    (const void*)dev_get_status, (const void*)stub_void,  (const void*)dev_create_ff,     (const void*)stub_u8_one,
    (const void*)stub_void,      (const void*)stub_s_ok,  (const void*)dev_set_rumble,    (const void*)stub_void,
    (const void*)stub_void,      (const void*)stub_void,  (const void*)dev_create_report, (const void*)stub_s_ok,
    (const void*)stub_s_ok,      (const void*)stub_s_ok,
};

static const void* const g_dev_v1_vtbl[] = {
    (const void*)gi_dev_qi,      (const void*)gi_add_ref, (const void*)gi_release,        (const void*)dev_v1_get_info,
    (const void*)dev_get_status, (const void*)stub_void,  (const void*)dev_create_ff,     (const void*)stub_u8_one,
    (const void*)stub_void,      (const void*)stub_s_ok,  (const void*)dev_set_rumble,    (const void*)stub_void,
    (const void*)stub_void,      (const void*)stub_void,  (const void*)dev_create_report, (const void*)stub_s_ok,
    (const void*)stub_s_ok,      (const void*)stub_s_ok,
};

static uint32_t rd_get_input_kind(GiObj* self) {
    return self ? self->kind : 0x00040000u;
}

static uint64_t rd_get_seq(GiObj* self) {
    return self ? self->timestamp : 0u;
}

static void* g_gi_kpg_handle = (void*)(intptr_t)-1;
static int32_t g_gi_kpg_env_checked = 0;
static char g_gi_kpg_path[512];

static float gi_norm_i16(int16_t v) {
    float f = (float)v / 32767.0f;
    if (f < -1.0f) {
        return -1.0f;
    }
    if (f > 1.0f) {
        return 1.0f;
    }
    return f;
}

static uint32_t gi_map_xinput_buttons(uint16_t xb) {
    uint32_t out = 0u;
    if (xb & 0x0010u) {
        out |= 0x0001u; /* Menu */
    }
    if (xb & 0x0020u) {
        out |= 0x0002u; /* View */
    }
    if (xb & 0x1000u) {
        out |= 0x0004u; /* A */
    }
    if (xb & 0x2000u) {
        out |= 0x0008u; /* B */
    }
    if (xb & 0x4000u) {
        out |= 0x0010u; /* X */
    }
    if (xb & 0x8000u) {
        out |= 0x0020u; /* Y */
    }
    if (xb & 0x0001u) {
        out |= 0x0040u; /* DPadUp */
    }
    if (xb & 0x0002u) {
        out |= 0x0080u; /* DPadDown */
    }
    if (xb & 0x0004u) {
        out |= 0x0100u; /* DPadLeft */
    }
    if (xb & 0x0008u) {
        out |= 0x0200u; /* DPadRight */
    }
    if (xb & 0x0100u) {
        out |= 0x0400u; /* LeftShoulder */
    }
    if (xb & 0x0200u) {
        out |= 0x0800u; /* RightShoulder */
    }
    if (xb & 0x0040u) {
        out |= 0x1000u; /* LeftThumbstick */
    }
    if (xb & 0x0080u) {
        out |= 0x2000u; /* RightThumbstick */
    }
    return out;
}

static uint8_t rd_get_gamepad(GiObj* self, GiGamepadState* state) {
    GiKpgPacket pkt;
    uint32_t got = 0u;
    int64_t new_pos = 0;
    (void)self;
    if (!state) {
        return 0u;
    }
    gi_zero(state, (uint64_t)sizeof(*state));

    if (g_gi_cs_init) {
        EnterCriticalSection(&g_gi_kpg_cs);
    }
    if (!g_gi_kpg_env_checked) {
        uint32_t len =
            GetEnvironmentVariableA("KRAIT_GAMEPAD_STATE_FILE", g_gi_kpg_path, (uint32_t)sizeof(g_gi_kpg_path));
        g_gi_kpg_env_checked = 1;
        if (len == 0u || len >= (uint32_t)sizeof(g_gi_kpg_path)) {
            g_gi_kpg_path[0] = '\0';
        }
    }
    if (g_gi_kpg_path[0] == '\0') {
        if (g_gi_cs_init) {
            LeaveCriticalSection(&g_gi_kpg_cs);
        }
        return 1u;
    }
    if (g_gi_kpg_handle == (void*)(intptr_t)-1) {
        g_gi_kpg_handle = CreateFileA(g_gi_kpg_path, 0x80000000u, 0x00000007u, (void*)0, 3u, 0x00000080u, (void*)0);
        if (g_gi_kpg_handle == (void*)(intptr_t)-1) {
            if (g_gi_cs_init) {
                LeaveCriticalSection(&g_gi_kpg_cs);
            }
            return 1u;
        }
    }
    gi_zero(&pkt, (uint64_t)sizeof(pkt));
    if (!SetFilePointerEx(g_gi_kpg_handle, 0, &new_pos, 0u)) {
        CloseHandle(g_gi_kpg_handle);
        g_gi_kpg_handle = (void*)(intptr_t)-1;
        if (g_gi_cs_init) {
            LeaveCriticalSection(&g_gi_kpg_cs);
        }
        return 1u;
    }
    if (ReadFile(g_gi_kpg_handle, &pkt, 64u, &got, (void*)0) && got >= 64u && pkt.magic == 0x4B504731u &&
        pkt.version == 1u && ((pkt.connected_mask & 1u) != 0u)) {
        state->buttons = gi_map_xinput_buttons(pkt.buttons);
        state->left_trigger = (float)pkt.left_trigger / 255.0f;
        state->right_trigger = (float)pkt.right_trigger / 255.0f;
        state->left_thumbstick_x = gi_norm_i16(pkt.thumb_lx);
        state->left_thumbstick_y = gi_norm_i16(pkt.thumb_ly);
        state->right_thumbstick_x = gi_norm_i16(pkt.thumb_rx);
        state->right_thumbstick_y = gi_norm_i16(pkt.thumb_ry);
    }
    if (g_gi_cs_init) {
        LeaveCriticalSection(&g_gi_kpg_cs);
    }
    return 1u;
}

static const void* const g_rd_vtbl[] = {
    (const void*)gi_rd_qi,          (const void*)gi_add_ref,     (const void*)gi_release,
    (const void*)rd_get_input_kind, (const void*)rd_get_seq,     (const void*)rd_get_seq,
    (const void*)child_get_device,  (const void*)stub_u8_zero,   (const void*)stub_u32_zero,
    (const void*)stub_u32_zero,     (const void*)stub_u32_zero,  (const void*)stub_u32_zero,
    (const void*)stub_u32_zero,     (const void*)stub_u32_zero,  (const void*)stub_u32_zero,
    (const void*)stub_u32_zero,     (const void*)stub_u32_zero,  (const void*)stub_u32_zero,
    (const void*)stub_u32_zero,     (const void*)rd_get_gamepad, (const void*)stub_u32_zero,
    (const void*)stub_u8_zero,      (const void*)stub_u8_zero,   (const void*)stub_u8_zero,
    (const void*)stub_u8_zero,      (const void*)stub_u8_zero,
};

static uint8_t disp_dispatch(GiObj* self, uint64_t quota_us) {
    (void)self;
    (void)quota_us;
    return 0u;
}

static int32_t disp_open_wait_handle(GiObj* self, void** out_handle) {
    void* dup = (void*)0;
    void* ev;
    void* proc;
    if (!out_handle) {
        return (int32_t)0x80004003u;
    }
    *out_handle = (void*)0;
    ev = __atomic_load_n(&self->event_handle, __ATOMIC_ACQUIRE);
    if (!ev) {
        void* created = CreateEventA((void*)0, 0, 0, (const char*)0);
        if (!created) {
            return (int32_t)0x8007000Eu;
        }
        void* expected = (void*)0;
        if (__atomic_compare_exchange_n(&self->event_handle, &expected, created, 0, __ATOMIC_ACQ_REL,
                                        __ATOMIC_ACQUIRE)) {
            ev = created;
        } else {
            CloseHandle(created);
            ev = expected;
        }
    }
    if (!ev) {
        return (int32_t)0x8007000Eu;
    }
    proc = GetCurrentProcess();
    if (!DuplicateHandle(proc, ev, proc, &dup, 0u, 0, 2u /* DUPLICATE_SAME_ACCESS */)) {
        return (int32_t)0x80004005u;
    }
    *out_handle = dup;
    return 0;
}

static const void* const g_disp_vtbl[] = {
    (const void*)gi_disp_qi,
    (const void*)gi_add_ref,
    (const void*)gi_release,
    (const void*)disp_dispatch,
    (const void*)disp_open_wait_handle,
};

static uint64_t gi_get_timestamp(GiObj* self) {
    (void)self;
    return gi_now_us();
}

static int32_t gi_get_current_reading_with_vtbl(GiObj* self, uint32_t kind, GiObj* dev, const void* const* dev_vtbl,
                                                GiObj** out) {
    GiObj* rd;
    (void)self;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    rd = gi_alloc(g_rd_vtbl, kind ? kind : 0x00040000u);
    if (!rd) {
        return (int32_t)0x8007000Eu;
    }
    if (dev) {
        gi_add_ref(dev);
        rd->parent_device = dev;
    } else {
        rd->parent_device = gi_alloc(dev_vtbl, 0x0004000Eu);
    }
    *out = rd;
    return 0;
}

static int32_t gi_get_current_reading(GiObj* self, uint32_t kind, GiObj* dev, GiObj** out) {
    return gi_get_current_reading_with_vtbl(self, kind, dev, g_dev_vtbl, out);
}

static int32_t gi_get_adjacent_reading(GiObj* self, GiObj* ref_reading, uint32_t kind, GiObj* dev, GiObj** out) {
    (void)self;
    (void)ref_reading;
    (void)kind;
    (void)dev;
    if (out) {
        *out = (GiObj*)0;
    }
    return (int32_t)0x838A0005u; /* GAMEINPUT_E_READING_NOT_FOUND */
}

static int32_t gi_reg_reading_cb(GiObj* self, GiObj* dev, uint32_t kind, float thresh, void* ctx, void* cb,
                                 uint64_t* token) {
    (void)self;
    (void)dev;
    (void)kind;
    (void)thresh;
    (void)ctx;
    (void)cb;
    if (token) {
        *token = __atomic_fetch_add(&g_next_token, 1u, __ATOMIC_ACQ_REL);
    }
    return 0;
}

static int32_t gi_reg_device_cb(GiObj* self, GiObj* dev, uint32_t kind, uint32_t status_filter, uint32_t enum_kind,
                                void* ctx, void* cb, uint64_t* token) {
    (void)self;
    (void)dev;
    (void)kind;
    (void)status_filter;
    (void)enum_kind;
    (void)ctx;
    (void)cb;
    if (token) {
        *token = __atomic_fetch_add(&g_next_token, 1u, __ATOMIC_ACQ_REL);
    }
    return 0;
}

static int32_t gi_reg_sysbtn_cb(GiObj* self, GiObj* dev, uint32_t btn_filter, void* ctx, void* cb, uint64_t* token) {
    (void)self;
    (void)dev;
    (void)btn_filter;
    (void)ctx;
    (void)cb;
    if (token) {
        *token = __atomic_fetch_add(&g_next_token, 1u, __ATOMIC_ACQ_REL);
    }
    return 0;
}

static int32_t gi_reg_kbd_cb(GiObj* self, GiObj* dev, void* ctx, void* cb, uint64_t* token) {
    (void)self;
    (void)dev;
    (void)ctx;
    (void)cb;
    if (token) {
        *token = __atomic_fetch_add(&g_next_token, 1u, __ATOMIC_ACQ_REL);
    }
    return 0;
}

static int32_t gi_create_aggregate_device(GiObj* self, uint32_t kind, GiObj** out) {
    (void)self;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = gi_alloc(g_dev_vtbl, kind ? kind : 0x0004000Eu);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

static int32_t gi_create_dispatcher(GiObj* self, GiObj** out) {
    GiObj* disp;
    (void)self;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    disp = gi_alloc(g_disp_vtbl, 0u);
    if (!disp) {
        return (int32_t)0x8007000Eu;
    }
    *out = disp;
    return 0;
}

static int32_t gi_find_device(GiObj* self, const void* id, GiObj** out) {
    (void)self;
    (void)id;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = gi_alloc(g_dev_vtbl, 0x0004000Eu);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

static int32_t gi_get_temporal_reading(GiObj* self, uint64_t timestamp, GiObj* dev, GiObj** out) {
    (void)timestamp;
    return gi_get_current_reading(self, 0x00040000u, dev, out);
}

static int32_t gi_v1_qi(void* self, const GiGuid* riid, void** out) {
    return gi_main_qi(gi_from_v1(self), riid, out);
}
static uint32_t gi_v1_add_ref(void* self) {
    return gi_add_ref(gi_from_v1(self));
}
static uint32_t gi_v1_release(void* self) {
    return gi_release(gi_from_v1(self));
}
static uint64_t gi_v1_get_timestamp(void* self) {
    return gi_get_timestamp(gi_from_v1(self));
}
static int32_t gi_v1_get_current_reading(void* self, uint32_t kind, GiObj* dev, GiObj** out) {
    return gi_get_current_reading_with_vtbl(gi_from_v1(self), kind, dev, g_dev_v1_vtbl, out);
}
static int32_t gi_v1_get_adjacent_reading(void* self, GiObj* ref_reading, uint32_t kind, GiObj* dev, GiObj** out) {
    return gi_get_adjacent_reading(gi_from_v1(self), ref_reading, kind, dev, out);
}
static int32_t gi_v1_reg_reading_cb(void* self, GiObj* dev, uint32_t kind, float thresh, void* ctx, void* cb,
                                    uint64_t* token) {
    return gi_reg_reading_cb(gi_from_v1(self), dev, kind, thresh, ctx, cb, token);
}
static int32_t gi_v1_reg_device_cb(void* self, GiObj* dev, uint32_t kind, uint32_t status_filter, uint32_t enum_kind,
                                   void* ctx, void* cb, uint64_t* token) {
    return gi_reg_device_cb(gi_from_v1(self), dev, kind, status_filter, enum_kind, ctx, cb, token);
}
static int32_t gi_v1_reg_kbd_cb(void* self, GiObj* dev, void* ctx, void* cb, uint64_t* token) {
    return gi_reg_kbd_cb(gi_from_v1(self), dev, ctx, cb, token);
}
static int32_t gi_v1_create_dispatcher(void* self, GiObj** out) {
    return gi_create_dispatcher(gi_from_v1(self), out);
}
static int32_t gi_v1_find_device(void* self, const void* id, GiObj** out) {
    (void)self;
    (void)id;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = gi_alloc(g_dev_v1_vtbl, 0x0004000Eu);
    return *out ? 0 : (int32_t)0x8007000Eu;
}
static int32_t gi_v2_create_aggregate_device(void* self, uint32_t kind, GiObj** out) {
    (void)self;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = gi_alloc(g_dev_v1_vtbl, kind ? kind : 0x0004000Eu);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

static const void* const g_gi_vtbl[] = {
    (const void*)gi_main_qi,
    (const void*)gi_add_ref,
    (const void*)gi_release,
    (const void*)gi_get_timestamp,
    (const void*)gi_get_current_reading,
    (const void*)gi_get_adjacent_reading,
    (const void*)gi_get_adjacent_reading,
    (const void*)gi_get_temporal_reading,
    (const void*)gi_reg_reading_cb,
    (const void*)gi_reg_device_cb,
    (const void*)gi_reg_sysbtn_cb,
    (const void*)gi_reg_kbd_cb,
    (const void*)stub_void,
    (const void*)stub_u8_one,
    (const void*)gi_create_dispatcher,
    (const void*)gi_create_aggregate_device,
    (const void*)gi_find_device,
    (const void*)gi_find_device,
    (const void*)gi_find_device,
    (const void*)gi_find_device,
    (const void*)stub_s_ok,
    (const void*)stub_void,
};

static const void* const g_gi_v3_vtbl[] = {
    (const void*)gi_v1_qi,
    (const void*)gi_v1_add_ref,
    (const void*)gi_v1_release,
    (const void*)gi_v1_get_timestamp,
    (const void*)gi_v1_get_current_reading,
    (const void*)gi_v1_get_adjacent_reading,
    (const void*)gi_v1_get_adjacent_reading,
    (const void*)gi_v1_reg_reading_cb,
    (const void*)gi_v1_reg_device_cb,
    (const void*)gi_v1_reg_kbd_cb,
    (const void*)stub_void,
    (const void*)stub_u8_one,
    (const void*)gi_v1_create_dispatcher,
    (const void*)gi_v1_find_device,
    (const void*)gi_v1_find_device,
    (const void*)stub_void,
    (const void*)gi_v2_create_aggregate_device,
    (const void*)stub_s_ok,
    (const void*)gi_v1_find_device,
};

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        InitializeCriticalSection(&g_gi_kpg_cs);
        g_gi_cs_init = 1;
        OutputDebugStringA("[krait:gameinput] loaded freestanding PE32+ shim\n");
    } else if (reason == 0u && g_gi_cs_init && !reserved) {
        EnterCriticalSection(&g_gi_kpg_cs);
        if (g_gi_kpg_handle != (void*)(intptr_t)-1) {
            CloseHandle(g_gi_kpg_handle);
            g_gi_kpg_handle = (void*)(intptr_t)-1;
        }
        LeaveCriticalSection(&g_gi_kpg_cs);
        DeleteCriticalSection(&g_gi_kpg_cs);
        g_gi_cs_init = 0;
    }
    return 1;
}

int32_t GameInputCreate(void** out_input) {
    if (!out_input) {
        return (int32_t)0x80004003u;
    }
    *out_input = gi_alloc(g_gi_vtbl, 0u);
    return *out_input ? 0 : (int32_t)0x8007000Eu;
}

int32_t GameInputInitialize(const GiGuid* riid, void** out_ppv) {
    GiObj* obj;
    int32_t hr;
    if (!out_ppv) {
        return (int32_t)0x80004003u;
    }
    *out_ppv = (void*)0;
    if (!riid) {
        return (int32_t)0x80004003u;
    }
    obj = gi_alloc(g_gi_vtbl, 0u);
    if (!obj) {
        return (int32_t)0x8007000Eu;
    }
    hr = gi_main_qi(obj, riid, out_ppv);
    gi_release(obj);
    return hr;
}

void GameInputCloseWaitHandle(void* handle) {
    if (handle) {
        CloseHandle(handle);
    }
}

int32_t GameInputDeviceCreateMapper(GiObj* device, GiObj** out_mapper) {
    GiObj* mapper;
    if (!out_mapper) {
        return (int32_t)0x80004003u;
    }
    *out_mapper = (void*)0;
    if (!device) {
        return (int32_t)0x80070057u;
    }
    mapper = gi_alloc(g_mapper_vtbl, 0u);
    if (!mapper) {
        return (int32_t)0x8007000Eu;
    }
    gi_add_ref(device);
    mapper->parent_device = device;
    *out_mapper = mapper;
    return 0;
}
