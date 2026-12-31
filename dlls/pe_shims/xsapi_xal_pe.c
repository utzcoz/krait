// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

#include "krait_async_pe.h"

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, size_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* ptr);
extern int32_t CreateDirectoryA(const char* path, void* security_attrs);
extern void* CreateFileA(const char* filename, uint32_t access, uint32_t share, void* sec, uint32_t disp,
                         uint32_t flags, void* tmpl);
extern int32_t ReadFile(void* file, void* buf, uint32_t to_read, uint32_t* read_bytes, void* overlapped);
extern int32_t WriteFile(void* file, const void* buf, uint32_t to_write, uint32_t* written, void* overlapped);
extern int32_t CloseHandle(void* handle);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void OutputDebugStringA(const char* msg);
typedef struct KraitXsCriticalSection {
    uint64_t opaque[5];
} KraitXsCriticalSection;
extern void InitializeCriticalSection(KraitXsCriticalSection* cs);
extern void EnterCriticalSection(KraitXsCriticalSection* cs);
extern void LeaveCriticalSection(KraitXsCriticalSection* cs);
extern void DeleteCriticalSection(KraitXsCriticalSection* cs);

static void* const kXsInvalidHandle = (void*)(uintptr_t)-1;
static const uint32_t kXsGenericRead = 0x80000000u;
static const uint32_t kXsGenericWrite = 0x40000000u;
static const uint32_t kXsFileAppendData = 0x00000004u;
static const uint32_t kXsFileShareRead = 0x00000001u;
static const uint32_t kXsFileShareWrite = 0x00000002u;
static const uint32_t kXsCreateAlways = 2u;
static const uint32_t kXsOpenExisting = 3u;
static const uint32_t kXsOpenAlways = 4u;
static const uint32_t kXsFileAttrNormal = 0x00000080u;
static const int32_t kXsHrOk = 0;
static const int32_t kXsHrInvalidArg = (int32_t)0x80070057u;
static const uint64_t kXsDefaultXuid = 2533276054864201ULL;

typedef struct KraitXblAsyncBlock {
    void* queue;
    void* context;
    void (*callback)(struct KraitXblAsyncBlock* async);
    uint8_t internal[32];
} KraitXblAsyncBlock;

typedef struct KraitXblInitArgs {
    void* queue;
    const char* scid;
} KraitXblInitArgs;

typedef struct KraitXblAchievementEntry {
    char id[96];
    uint32_t percent;
    uint32_t unlocked;
} KraitXblAchievementEntry;

typedef struct KraitXblAchievementProgression {
    const void* requirements;
    size_t requirements_count;
    int64_t time_unlocked;
} KraitXblAchievementProgression;

typedef struct KraitXblAchievementTimeWindow {
    int64_t start_date;
    int64_t end_date;
} KraitXblAchievementTimeWindow;

typedef struct KraitXblAchievementRecord {
    const char* id;
    const char* service_configuration_id;
    const char* name;
    const void* title_associations;
    size_t title_associations_count;
    uint32_t progress_state;
    uint32_t _pad0;
    KraitXblAchievementProgression progression;
    const void* media_assets;
    size_t media_assets_count;
    const char* const* platforms_available_on;
    size_t platforms_available_on_count;
    uint8_t is_secret;
    uint8_t _pad1[7];
    const char* unlocked_description;
    const char* locked_description;
    const char* product_id;
    uint32_t achievement_type;
    uint32_t participation_type;
    KraitXblAchievementTimeWindow available;
    const void* rewards;
    size_t rewards_count;
    uint64_t estimated_unlock_time;
    const char* deep_link;
    uint8_t is_revoked;
    uint8_t _pad2[7];
} KraitXblAchievementRecord;
_Static_assert(sizeof(KraitXblAchievementRecord) >= 176u, "XblAchievement ABI size");

typedef struct KraitXblUserProfile {
    uint64_t xbox_user_id;
    char app_display_name[32];
    char app_display_picture_resize_uri[225];
    char game_display_name[32];
    char game_display_picture_resize_uri[225];
    char gamerscore[16];
    char gamertag[16];
    char modern_gamertag[97];
    char modern_gamertag_suffix[15];
    char unique_modern_gamertag[101];
} KraitXblUserProfile;
_Static_assert(sizeof(KraitXblUserProfile) == 768u, "XblUserProfile ABI size");

#define KRAIT_XS_MAX_ACH 256u
#define KRAIT_XS_ACH_TSV_CAP 16384u
#define KRAIT_XS_CTX_SLOTS 64u

typedef struct KraitXblContextSlot {
    void* handle;
    void* user;
    uint32_t ref_count;
} KraitXblContextSlot;

static uint64_t g_next_handle = 1u;
static char g_xbl_scid[64] = "00000000-0000-0000-0000-000000000000";
static KraitXblAchievementEntry g_xbl_ach[KRAIT_XS_MAX_ACH];
static uint32_t g_xbl_ach_count = 0u;
static KraitXblAchievementRecord g_xbl_ach_recs[KRAIT_XS_MAX_ACH];
static uint32_t g_xbl_ach_loaded = 0u;
static KraitXblContextSlot g_xbl_ctx_slots[KRAIT_XS_CTX_SLOTS];

static size_t xs_strlen(const char* s) {
    size_t n = 0u;
    if (!s) {
        return 0u;
    }
    while (s[n] != '\0') {
        ++n;
    }
    return n;
}

static void xs_strcpy(char* dst, size_t cap, const char* src) {
    size_t i = 0u;
    if (!dst || cap == 0u) {
        return;
    }
    if (src) {
        while (src[i] != '\0' && i + 1u < cap) {
            dst[i] = src[i];
            ++i;
        }
    }
    dst[i] = '\0';
}

static int xs_streq(const char* a, const char* b) {
    size_t i = 0u;
    if (!a || !b) {
        return 0;
    }
    while (a[i] != '\0' && b[i] != '\0') {
        if (a[i] != b[i]) {
            return 0;
        }
        ++i;
    }
    return a[i] == b[i];
}

static void xs_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static void xs_copy(void* dst, const void* src, size_t n) {
    volatile uint8_t* d = (volatile uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    size_t i;
    for (i = 0u; i < n; ++i) {
        d[i] = s[i];
    }
}

static void xs_append_str(char* dst, size_t cap, size_t* pos, const char* src) {
    size_t i = 0u;
    if (!src) {
        return;
    }
    while (src[i] != '\0' && *pos + 1u < cap) {
        dst[*pos] = src[i];
        (*pos)++;
        ++i;
    }
    if (*pos < cap) {
        dst[*pos] = '\0';
    }
}

static void xs_append_u32(char* dst, size_t cap, size_t* pos, uint32_t value) {
    char tmp[16];
    size_t n = 0u;
    if (value == 0u) {
        xs_append_str(dst, cap, pos, "0");
        return;
    }
    while (value > 0u && n < sizeof(tmp)) {
        tmp[n++] = (char)('0' + (value % 10u));
        value /= 10u;
    }
    while (n > 0u && *pos + 1u < cap) {
        dst[*pos] = tmp[--n];
        (*pos)++;
    }
    if (*pos < cap) {
        dst[*pos] = '\0';
    }
}

static void xs_normalize_env_path(const char* raw, char* out, size_t cap) {
    if (!raw || raw[0] == '\0' || cap < 4u) {
        if (cap > 0u) {
            out[0] = '\0';
        }
        return;
    }
    if (raw[0] == '/') {
        size_t i = 0u;
        size_t pos = 0u;
        out[pos++] = 'Z';
        out[pos++] = ':';
        while (raw[i] != '\0' && pos + 1u < cap) {
            out[pos++] = (raw[i] == '/') ? '\\' : raw[i];
            ++i;
        }
        out[pos] = '\0';
    } else {
        xs_strcpy(out, cap, raw);
    }
}

static uint64_t xs_resolve_xuid(void) {
    char buf[32];
    uint32_t n = GetEnvironmentVariableA("KRAIT_XUID", buf, (uint32_t)sizeof(buf));
    uint64_t val = 0u;
    size_t i;
    if (n == 0u || n >= (uint32_t)sizeof(buf)) {
        return kXsDefaultXuid;
    }
    for (i = 0u; buf[i] != '\0'; ++i) {
        if (buf[i] < '0' || buf[i] > '9') {
            return kXsDefaultXuid;
        }
        val = val * 10u + (uint64_t)(buf[i] - '0');
    }
    return val != 0u ? val : kXsDefaultXuid;
}

static void xs_resolve_gamertag(char* out, size_t cap) {
    char buf[64];
    uint32_t n = GetEnvironmentVariableA("KRAIT_GAMERTAG", buf, (uint32_t)sizeof(buf));
    if (n > 0u && n < (uint32_t)sizeof(buf)) {
        xs_strcpy(out, cap, buf);
    } else {
        xs_strcpy(out, cap, "KraitPlayer");
    }
}

static void xs_append_spool(const char* line) {
    char raw[260];
    char path[260];
    uint32_t n = GetEnvironmentVariableA("KRAIT_EVENT_SPOOL", raw, (uint32_t)sizeof(raw));
    void* fh;
    uint32_t written = 0u;
    if (n == 0u || n >= (uint32_t)sizeof(raw) || !line) {
        return;
    }
    xs_normalize_env_path(raw, path, sizeof(path));
    fh = CreateFileA(path, kXsFileAppendData, kXsFileShareRead | kXsFileShareWrite, 0, kXsOpenAlways, kXsFileAttrNormal,
                     0);
    if (fh == kXsInvalidHandle) {
        return;
    }
    WriteFile(fh, line, (uint32_t)xs_strlen(line), &written, 0);
    CloseHandle(fh);
}

static int xs_get_tsv_path(char* out, size_t cap) {
    char raw[260];
    char dir[260];
    uint32_t n = GetEnvironmentVariableA("KRAIT_ACHIEVEMENTS_DIR", raw, (uint32_t)sizeof(raw));
    size_t pos = 0u;
    if (n == 0u || n >= (uint32_t)sizeof(raw)) {
        return 0;
    }
    xs_normalize_env_path(raw, dir, sizeof(dir));
    CreateDirectoryA(dir, 0);
    out[0] = '\0';
    xs_append_str(out, cap, &pos, dir);
    if (pos > 0u && out[pos - 1u] != '\\') {
        xs_append_str(out, cap, &pos, "\\");
    }
    xs_append_str(out, cap, &pos, "pe_achievements.tsv");
    return 1;
}

static void xs_upsert_ach_mem(const char* id, uint32_t percent) {
    uint32_t i;
    uint32_t pct = percent > 100u ? 100u : percent;
    if (!id || id[0] == '\0') {
        return;
    }
    for (i = 0u; i < g_xbl_ach_count; ++i) {
        if (xs_streq(g_xbl_ach[i].id, id)) {
            if (pct >= g_xbl_ach[i].percent) {
                g_xbl_ach[i].percent = pct;
                if (pct >= 100u) {
                    g_xbl_ach[i].unlocked = 1u;
                }
            }
            return;
        }
    }
    if (g_xbl_ach_count < KRAIT_XS_MAX_ACH) {
        xs_strcpy(g_xbl_ach[g_xbl_ach_count].id, sizeof(g_xbl_ach[g_xbl_ach_count].id), id);
        g_xbl_ach[g_xbl_ach_count].percent = pct;
        g_xbl_ach[g_xbl_ach_count].unlocked = (pct >= 100u) ? 1u : 0u;
        g_xbl_ach_count++;
    }
}

static void xs_load_ach_tsv_locked(void) {
    char path[300];
    char* buf;
    void* fh;
    uint32_t nread = 0u;
    size_t i = 0u;
    g_xbl_ach_loaded = 1u;
    if (!xs_get_tsv_path(path, sizeof(path))) {
        return;
    }
    fh = CreateFileA(path, kXsGenericRead, kXsFileShareRead, 0, kXsOpenExisting, kXsFileAttrNormal, 0);
    if (fh == kXsInvalidHandle) {
        return;
    }
    buf = (char*)HeapAlloc(GetProcessHeap(), 8u, KRAIT_XS_ACH_TSV_CAP);
    if (!buf) {
        CloseHandle(fh);
        return;
    }
    if (!ReadFile(fh, buf, (uint32_t)(KRAIT_XS_ACH_TSV_CAP - 1u), &nread, 0)) {
        HeapFree(GetProcessHeap(), 0u, buf);
        CloseHandle(fh);
        return;
    }
    CloseHandle(fh);
    buf[nread] = '\0';
    while (i < nread) {
        char id[96];
        size_t id_pos = 0u;
        uint32_t pct = 0u;
        while (i < nread && buf[i] != '\t' && buf[i] != '\n' && buf[i] != '\r') {
            if (id_pos + 1u < sizeof(id)) {
                id[id_pos++] = buf[i];
            }
            ++i;
        }
        id[id_pos] = '\0';
        if (i < nread && buf[i] == '\t') {
            ++i;
            while (i < nread && buf[i] >= '0' && buf[i] <= '9') {
                pct = pct * 10u + (uint32_t)(buf[i] - '0');
                ++i;
            }
        }
        while (i < nread && buf[i] != '\n') {
            ++i;
        }
        if (i < nread && buf[i] == '\n') {
            ++i;
        }
        if (id_pos > 0u) {
            xs_upsert_ach_mem(id, pct);
        }
    }
    HeapFree(GetProcessHeap(), 0u, buf);
}

static void xs_save_ach_tsv_locked(void) {
    char path[300];
    char* buf;
    size_t pos = 0u;
    uint32_t i;
    void* fh;
    uint32_t written = 0u;
    if (!xs_get_tsv_path(path, sizeof(path))) {
        return;
    }
    buf = (char*)HeapAlloc(GetProcessHeap(), 8u, KRAIT_XS_ACH_TSV_CAP);
    if (!buf) {
        return;
    }
    buf[0] = '\0';
    for (i = 0u; i < g_xbl_ach_count; ++i) {
        xs_append_str(buf, KRAIT_XS_ACH_TSV_CAP, &pos, g_xbl_ach[i].id);
        xs_append_str(buf, KRAIT_XS_ACH_TSV_CAP, &pos, "\t");
        xs_append_u32(buf, KRAIT_XS_ACH_TSV_CAP, &pos, g_xbl_ach[i].percent);
        xs_append_str(buf, KRAIT_XS_ACH_TSV_CAP, &pos, "\n");
    }
    fh = CreateFileA(path, kXsGenericWrite, 0u, 0, kXsCreateAlways, kXsFileAttrNormal, 0);
    if (fh != kXsInvalidHandle) {
        if (pos > 0u) {
            WriteFile(fh, buf, (uint32_t)pos, &written, 0);
        }
        CloseHandle(fh);
    }
    HeapFree(GetProcessHeap(), 0u, buf);
}

#define KRAIT_XS_ASYNC_RING 32u

typedef struct KraitXsAsyncSlot {
    KraitXblAsyncBlock* async;
    void* result_ptr;
    uint8_t is_heap_alloc;
} KraitXsAsyncSlot;

static KraitXsAsyncSlot g_xs_async_slots[KRAIT_XS_ASYNC_RING];
static uint32_t g_xs_async_cursor = 0u;
static KraitXsCriticalSection g_xs_cs;
static int32_t g_xs_cs_init = 0;

static void xs_complete_async_owned(KraitXblAsyncBlock* async, int32_t hr, uint64_t result_size, void* result_ptr,
                                    uint8_t is_heap_alloc) {
    uint32_t slot;
    void* evicted = 0;
    if (!async) {
        if (is_heap_alloc && result_ptr) {
            HeapFree(GetProcessHeap(), 0u, result_ptr);
        }
        return;
    }
    if (g_xs_cs_init) {
        EnterCriticalSection(&g_xs_cs);
    }
    slot = g_xs_async_cursor % KRAIT_XS_ASYNC_RING;
    g_xs_async_cursor += 1u;
    if (g_xs_async_slots[slot].is_heap_alloc && g_xs_async_slots[slot].result_ptr) {
        evicted = g_xs_async_slots[slot].result_ptr;
    }
    g_xs_async_slots[slot].async = async;
    g_xs_async_slots[slot].result_ptr = result_ptr;
    g_xs_async_slots[slot].is_heap_alloc = is_heap_alloc;
    if (g_xs_cs_init) {
        LeaveCriticalSection(&g_xs_cs);
    }
    if (evicted) {
        HeapFree(GetProcessHeap(), 0u, evicted);
    }
    krait_pe_async_complete((KraitPeAsyncBlock*)async, hr, result_size);
}

static void xs_complete_async(KraitXblAsyncBlock* async, int32_t hr, void* result_ptr) {
    xs_complete_async_owned(async, hr, 0u, result_ptr, 0u);
}

static int32_t xs_zero_struct_result(size_t buf_size, void* buf, void** out_result, size_t* out_used,
                                     size_t struct_size) {
    if (out_result) {
        *out_result = (void*)0;
    }
    if (out_used) {
        *out_used = 0u;
    }
    if (!buf || buf_size < struct_size) {
        return (int32_t)0x8007007Au;
    }
    xs_zero(buf, struct_size);
    if (out_result) {
        *out_result = buf;
    }
    if (out_used) {
        *out_used = struct_size;
    }
    return kXsHrOk;
}

static int32_t xs_empty_array_result(size_t buf_size, void* buf, void** out_result, size_t* out_count,
                                     size_t* out_used) {
    if (buf && buf_size > 0u) {
        xs_zero(buf, buf_size < 64u ? buf_size : 64u);
    }
    if (out_result) {
        *out_result = (void*)0;
    }
    if (out_count) {
        *out_count = 0u;
    }
    if (out_used) {
        *out_used = 0u;
    }
    return kXsHrOk;
}

static void* xs_async_take_result(KraitXblAsyncBlock* async) {
    uint32_t i;
    void* ptr = 0;
    if (!async) {
        return 0;
    }
    if (g_xs_cs_init) {
        EnterCriticalSection(&g_xs_cs);
    }
    for (i = 0u; i < KRAIT_XS_ASYNC_RING; ++i) {
        if (g_xs_async_slots[i].async == async) {
            ptr = g_xs_async_slots[i].result_ptr;
            g_xs_async_slots[i].async = 0;
            g_xs_async_slots[i].result_ptr = 0;
            g_xs_async_slots[i].is_heap_alloc = 0u;
            break;
        }
    }
    if (g_xs_cs_init) {
        LeaveCriticalSection(&g_xs_cs);
    }
    return ptr;
}

static void xs_lock(void) {
    if (g_xs_cs_init) {
        EnterCriticalSection(&g_xs_cs);
    }
}

static void xs_unlock(void) {
    if (g_xs_cs_init) {
        LeaveCriticalSection(&g_xs_cs);
    }
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    if (reason == 1u) {
        InitializeCriticalSection(&g_xs_cs);
        g_xs_cs_init = 1;
        OutputDebugStringA("[krait:xsapi_xal] loaded freestanding PE32+ shim\n");
    } else if (reason == 0u && g_xs_cs_init && !reserved) {
        uint32_t i;
        EnterCriticalSection(&g_xs_cs);
        for (i = 0u; i < KRAIT_XS_ASYNC_RING; ++i) {
            if (g_xs_async_slots[i].is_heap_alloc && g_xs_async_slots[i].result_ptr) {
                HeapFree(GetProcessHeap(), 0u, g_xs_async_slots[i].result_ptr);
            }
            g_xs_async_slots[i].async = 0;
            g_xs_async_slots[i].result_ptr = 0;
            g_xs_async_slots[i].is_heap_alloc = 0u;
        }
        LeaveCriticalSection(&g_xs_cs);
        DeleteCriticalSection(&g_xs_cs);
        g_xs_cs_init = 0;
    }
    return 1;
}

int32_t XblAchievementsGetAchievementAsync(void* context, uint64_t xuid, const char* scid, const char* achievement_id,
                                           KraitXblAsyncBlock* async) {
    (void)xuid;
    (void)scid;
    (void)achievement_id;
    if (!context || !async) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    if (!g_xbl_ach_loaded) {
        xs_load_ach_tsv_locked();
    }
    xs_unlock();
    xs_complete_async(async, kXsHrOk, (void*)(uintptr_t)1u);
    return kXsHrOk;
}
int32_t XblAchievementsGetAchievementResult(KraitXblAsyncBlock* async, void** out_result) {
    if (!async || !out_result) {
        return kXsHrInvalidArg;
    }
    *out_result = xs_async_take_result(async);
    if (!*out_result) {
        *out_result = (void*)(uintptr_t)1u;
    }
    return kXsHrOk;
}
int32_t XblAchievementsGetAchievementsForTitleIdAsync(void* context, uint64_t xuid, uint32_t title_id,
                                                      uint32_t ach_type, uint8_t unlocked_only, uint32_t order_by,
                                                      uint32_t skip_items, uint32_t max_items,
                                                      KraitXblAsyncBlock* async) {
    (void)xuid;
    (void)title_id;
    (void)ach_type;
    (void)unlocked_only;
    (void)order_by;
    (void)skip_items;
    (void)max_items;
    if (!context || !async) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    if (!g_xbl_ach_loaded) {
        xs_load_ach_tsv_locked();
    }
    xs_unlock();
    xs_complete_async(async, kXsHrOk, (void*)(uintptr_t)1u);
    return kXsHrOk;
}
int32_t XblAchievementsGetAchievementsForTitleIdResult(KraitXblAsyncBlock* async, void** out_result) {
    return XblAchievementsGetAchievementResult(async, out_result);
}
void XblAchievementsResultCloseHandle(void* h) {
    (void)h;
}
int32_t XblAchievementsResultDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return kXsHrOk;
}
int32_t XblAchievementsResultGetAchievements(void* result, const KraitXblAchievementRecord** out_achievements,
                                             size_t* out_count) {
    uint32_t i;
    if (!result || !out_count) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    if (!g_xbl_ach_loaded) {
        xs_load_ach_tsv_locked();
    }
    for (i = 0u; i < g_xbl_ach_count; ++i) {
        xs_zero(&g_xbl_ach_recs[i], sizeof(g_xbl_ach_recs[i]));
        g_xbl_ach_recs[i].id = g_xbl_ach[i].id;
        g_xbl_ach_recs[i].service_configuration_id = g_xbl_scid;
        g_xbl_ach_recs[i].name = g_xbl_ach[i].id;
        g_xbl_ach_recs[i].progress_state = g_xbl_ach[i].unlocked ? 1u : 2u;
        g_xbl_ach_recs[i].unlocked_description = "";
        g_xbl_ach_recs[i].locked_description = "";
        g_xbl_ach_recs[i].product_id = "";
        g_xbl_ach_recs[i].deep_link = "";
    }
    *out_count = (size_t)g_xbl_ach_count;
    if (out_achievements) {
        *out_achievements = g_xbl_ach_count > 0u ? g_xbl_ach_recs : 0;
    }
    xs_unlock();
    return kXsHrOk;
}
int32_t XblAchievementsResultGetNextAsync(void* result, uint32_t max_items, KraitXblAsyncBlock* async) {
    (void)max_items;
    if (!result || !async) {
        return kXsHrInvalidArg;
    }
    xs_complete_async(async, kXsHrOk, (void*)(uintptr_t)1u);
    return kXsHrOk;
}
int32_t XblAchievementsResultGetNextResult(KraitXblAsyncBlock* async, void** out_result) {
    return XblAchievementsGetAchievementResult(async, out_result);
}
int32_t XblAchievementsResultHasNext(void* result, uint8_t* has_next) {
    if (!result || !has_next) {
        return kXsHrInvalidArg;
    }
    *has_next = 0u;
    return kXsHrOk;
}
int32_t XblAchievementsUpdateAchievementAsync(void* context, uint64_t xuid, const char* achievement_id,
                                              uint32_t percent_complete, KraitXblAsyncBlock* async) {
    char msg[192];
    size_t pos = 0u;
    uint32_t pct = percent_complete > 100u ? 100u : percent_complete;
    (void)xuid;
    if (!context || !achievement_id || !async) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    if (!g_xbl_ach_loaded) {
        xs_load_ach_tsv_locked();
    }
    xs_upsert_ach_mem(achievement_id, pct);
    xs_save_ach_tsv_locked();
    xs_unlock();
    msg[0] = '\0';
    xs_append_str(msg, sizeof(msg), &pos, "ACH_UPDATE|");
    xs_append_str(msg, sizeof(msg), &pos, achievement_id);
    xs_append_str(msg, sizeof(msg), &pos, "|");
    xs_append_u32(msg, sizeof(msg), &pos, pct);
    xs_append_str(msg, sizeof(msg), &pos, "\n");
    xs_append_spool(msg);
    xs_complete_async(async, kXsHrOk, 0);
    return kXsHrOk;
}
int32_t XblAchievementsUpdateAchievementForTitleIdAsync(void* context, uint64_t xuid, uint32_t title_id,
                                                        const char* scid, const char* achievement_id,
                                                        uint32_t percent_complete, KraitXblAsyncBlock* async) {
    (void)title_id;
    (void)scid;
    return XblAchievementsUpdateAchievementAsync(context, xuid, achievement_id, percent_complete, async);
}
int32_t XblAddServiceCallRoutedHandler(void) {
    return 0;
}
int32_t XblCleanupAsync(KraitXblAsyncBlock* p0) {
    xs_complete_async(p0, 0, (void*)(uintptr_t)1u);
    return 0;
}
void XblContextCloseHandle(void* h) {
    uint32_t i;
    if (!h) {
        return;
    }
    xs_lock();
    for (i = 0u; i < KRAIT_XS_CTX_SLOTS; ++i) {
        if (g_xbl_ctx_slots[i].handle == h && g_xbl_ctx_slots[i].ref_count > 0u) {
            g_xbl_ctx_slots[i].ref_count--;
            if (g_xbl_ctx_slots[i].ref_count == 0u) {
                g_xbl_ctx_slots[i].handle = 0;
                g_xbl_ctx_slots[i].user = 0;
            }
            break;
        }
    }
    xs_unlock();
}
int32_t XblContextCreateHandle(void* u, void** out) {
    void* h;
    uint32_t i;
    if (!out) {
        return kXsHrInvalidArg;
    }
    h = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    xs_lock();
    for (i = 0u; i < KRAIT_XS_CTX_SLOTS; ++i) {
        if (g_xbl_ctx_slots[i].ref_count == 0u) {
            g_xbl_ctx_slots[i].handle = h;
            g_xbl_ctx_slots[i].user = u;
            g_xbl_ctx_slots[i].ref_count = 1u;
            break;
        }
    }
    xs_unlock();
    *out = h;
    return kXsHrOk;
}
int32_t XblContextDuplicateHandle(void* h, void** out) {
    uint32_t i;
    if (!out) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    for (i = 0u; i < KRAIT_XS_CTX_SLOTS; ++i) {
        if (g_xbl_ctx_slots[i].handle == h && g_xbl_ctx_slots[i].ref_count > 0u) {
            g_xbl_ctx_slots[i].ref_count++;
            break;
        }
    }
    xs_unlock();
    *out = h;
    return kXsHrOk;
}
int32_t XblContextGetUser(void* context, void** out_user) {
    uint32_t i;
    void* found = 0;
    if (!out_user) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    for (i = 0u; i < KRAIT_XS_CTX_SLOTS; ++i) {
        if (g_xbl_ctx_slots[i].handle == context && g_xbl_ctx_slots[i].ref_count > 0u) {
            found = g_xbl_ctx_slots[i].user;
            break;
        }
    }
    xs_unlock();
    *out_user = found ? found : (void*)(uintptr_t)0x58555352u;
    return kXsHrOk;
}
int32_t XblContextGetXboxUserId(void* context, uint64_t* out_xuid) {
    (void)context;
    if (!out_xuid) {
        return kXsHrInvalidArg;
    }
    *out_xuid = xs_resolve_xuid();
    return kXsHrOk;
}
int32_t XblContextSettingsGetHttpRetryDelay(void* context, uint32_t* out_delay) {
    (void)context;
    if (!out_delay) {
        return kXsHrInvalidArg;
    }
    *out_delay = 2u;
    return kXsHrOk;
}
int32_t XblContextSettingsGetHttpTimeoutWindow(void* context, uint32_t* out_window) {
    (void)context;
    if (!out_window) {
        return kXsHrInvalidArg;
    }
    *out_window = 20u;
    return kXsHrOk;
}
int32_t XblContextSettingsGetLongHttpTimeout(void* context, uint32_t* out_timeout) {
    (void)context;
    if (!out_timeout) {
        return kXsHrInvalidArg;
    }
    *out_timeout = 300u;
    return kXsHrOk;
}
int32_t XblContextSettingsGetUseCrossPlatformQosServers(void* context, uint8_t* out_value) {
    (void)context;
    if (!out_value) {
        return kXsHrInvalidArg;
    }
    *out_value = 0u;
    return kXsHrOk;
}
int32_t XblContextSettingsGetWebsocketTimeoutWindow(void* context, uint32_t* out_window) {
    (void)context;
    if (!out_window) {
        return kXsHrInvalidArg;
    }
    *out_window = 20u;
    return kXsHrOk;
}
int32_t XblContextSettingsSetHttpRetryDelay(void) {
    return 0;
}
int32_t XblContextSettingsSetHttpTimeoutWindow(void) {
    return 0;
}
int32_t XblContextSettingsSetLongHttpTimeout(void) {
    return 0;
}
int32_t XblContextSettingsSetUseCrossPlatformQosServers(void) {
    return 0;
}
int32_t XblContextSettingsSetWebsocketTimeoutWindow(void) {
    return 0;
}
int32_t XblDisableAssertsForXboxLiveThrottlingInDevSandboxes(void) {
    return 0;
}
int32_t XblEventsWriteInGameEvent(void* context, const char* event_name, const char* dimensions_json,
                                  const char* measurements_json) {
    char msg[256];
    size_t pos = 0u;
    (void)dimensions_json;
    (void)measurements_json;
    if (!context || !event_name) {
        return kXsHrInvalidArg;
    }
    msg[0] = '\0';
    xs_append_str(msg, sizeof(msg), &pos, "GAME_EVENT|");
    xs_append_str(msg, sizeof(msg), &pos, event_name);
    xs_append_str(msg, sizeof(msg), &pos, "|1\n");
    xs_append_spool(msg);
    return kXsHrOk;
}
int32_t XblFormatSecureDeviceAddress(const char* dev_id, void* out_addr) {
    (void)dev_id;
    if (!out_addr) {
        return kXsHrInvalidArg;
    }
    xs_zero(out_addr, 32u);
    return kXsHrOk;
}
void* XblGetAsyncQueue(void) {
    return (void*)0;
}
uint32_t XblGetErrorCondition(int32_t hr) {
    return hr == 0 ? 0u : 1u;
}
int32_t XblGetScid(const char** out) {
    if (!out) {
        return kXsHrInvalidArg;
    }
    *out = g_xbl_scid;
    return kXsHrOk;
}
void XblHttpCallCloseHandle(void* h) {
    (void)h;
}
int32_t XblHttpCallCreate(void* ctx, const char* method, const char* url, void** out_call) {
    (void)ctx;
    (void)method;
    (void)url;
    if (!out_call) {
        return kXsHrInvalidArg;
    }
    *out_call = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    return kXsHrOk;
}
int32_t XblHttpCallDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblHttpCallGetHeader(void* call, const char* name, const char** value) {
    (void)call;
    (void)name;
    if (value) {
        *value = (const char*)0;
    }
    return kXsHrOk;
}
int32_t XblHttpCallGetHeaderAtIndex(void* call, uint32_t idx, const char** name, const char** value) {
    (void)call;
    (void)idx;
    if (name) {
        *name = (const char*)0;
    }
    if (value) {
        *value = (const char*)0;
    }
    return kXsHrInvalidArg;
}
int32_t XblHttpCallGetNetworkErrorCode(void* call, int32_t* net_err, uint32_t* plat_err) {
    (void)call;
    if (net_err) {
        *net_err = 0;
    }
    if (plat_err) {
        *plat_err = 0u;
    }
    return kXsHrOk;
}
int32_t XblHttpCallGetNumHeaders(void* call, uint32_t* count) {
    (void)call;
    if (count) {
        *count = 0u;
    }
    return kXsHrOk;
}
int32_t XblHttpCallGetPlatformNetworkErrorMessage(void* call, const char** msg) {
    (void)call;
    if (msg) {
        *msg = "";
    }
    return kXsHrOk;
}
int32_t XblHttpCallGetRequestUrl(void* call, const char** url) {
    (void)call;
    if (url) {
        *url = "";
    }
    return kXsHrOk;
}
int32_t XblHttpCallGetResponseBodyBytes(void* call, size_t buf_size, uint8_t* buf, size_t* used) {
    (void)call;
    if (buf && buf_size >= 2u) {
        buf[0] = '{';
        buf[1] = '}';
        if (used) {
            *used = 2u;
        }
    } else if (used) {
        *used = 0u;
    }
    return kXsHrOk;
}
int32_t XblHttpCallGetResponseBodyBytesSize(void* call, size_t* size) {
    (void)call;
    if (size) {
        *size = 2u;
    }
    return kXsHrOk;
}
int32_t XblHttpCallGetResponseString(void* call, const char** str) {
    (void)call;
    if (str) {
        *str = "{}";
    }
    return kXsHrOk;
}
int32_t XblHttpCallGetStatusCode(void* call, uint32_t* status) {
    (void)call;
    if (status) {
        *status = 200u;
    }
    return kXsHrOk;
}
int32_t XblHttpCallPerformAsync(void* p0, uint32_t p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblHttpCallRequestSetHeader(void) {
    return 0;
}
int32_t XblHttpCallRequestSetLongHttpCall(void) {
    return 0;
}
int32_t XblHttpCallRequestSetRequestBodyBytes(void) {
    return 0;
}
int32_t XblHttpCallRequestSetRequestBodyString(void) {
    return 0;
}
int32_t XblHttpCallRequestSetRetryAllowed(void) {
    return 0;
}
int32_t XblHttpCallRequestSetRetryCacheId(void) {
    return 0;
}
int32_t XblHttpCallSetTracing(void) {
    return 0;
}
int32_t XblInitialize(const KraitXblInitArgs* args) {
    char env_scid[64];
    uint32_t n;
    if (args && args->scid && args->scid[0] != '\0') {
        xs_strcpy(g_xbl_scid, sizeof(g_xbl_scid), args->scid);
    } else {
        n = GetEnvironmentVariableA("KRAIT_SCID", env_scid, (uint32_t)sizeof(env_scid));
        if (n > 0u && n < (uint32_t)sizeof(env_scid)) {
            xs_strcpy(g_xbl_scid, sizeof(g_xbl_scid), env_scid);
        }
    }
    xs_lock();
    xs_load_ach_tsv_locked();
    xs_unlock();
    return kXsHrOk;
}
int32_t XblLeaderboardGetLeaderboardAsync(void* p0, const void* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblLeaderboardGetLeaderboardResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3, size_t* p4) {
    (void)p0;
    return xs_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t XblLeaderboardGetLeaderboardResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblLeaderboardResultGetNextAsync(const void* p0, uint32_t p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblLeaderboardResultGetNextResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3, size_t* p4) {
    (void)p0;
    return xs_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t XblLeaderboardResultGetNextResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblMatchmakingCreateMatchTicketAsync(void* p0, void* p1, const char* p2, uint64_t p3, uint32_t p4,
                                             const char* p5, KraitXblAsyncBlock* p6) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    (void)p5;
    xs_complete_async(p6, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMatchmakingCreateMatchTicketResult(KraitXblAsyncBlock* p0, char* p1) {
    (void)p0;
    (void)p1;
    return 0;
}
int32_t XblMatchmakingDeleteMatchTicketAsync(void* p0, const char* p1, const char* p2, const char* p3,
                                             KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMatchmakingGetHopperStatisticsAsync(void* p0, const char* p1, const char* p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMatchmakingGetHopperStatisticsResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3, size_t* p4) {
    (void)p0;
    return xs_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t XblMatchmakingGetHopperStatisticsResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblMatchmakingGetMatchTicketDetailsAsync(void* p0, const char* p1, const char* p2, const char* p3,
                                                 KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMatchmakingGetMatchTicketDetailsResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3,
                                                  size_t* p4) {
    (void)p0;
    return xs_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t XblMatchmakingGetMatchTicketDetailsResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblMemGetFunctions(void) {
    return 0;
}
int32_t XblMemSetFunctions(void) {
    return 0;
}
int32_t XblMultiplayerActivityDeleteActivityAsync(void* p0, KraitXblAsyncBlock* p1) {
    (void)p0;
    xs_complete_async(p1, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerActivityFlushRecentPlayersAsync(void* p0, KraitXblAsyncBlock* p1) {
    (void)p0;
    xs_complete_async(p1, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerActivityGetActivityAsync(void* p0, const uint64_t* p1, size_t p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerActivityGetActivityResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3, size_t* p4,
                                                size_t* p5) {
    (void)p0;
    return xs_empty_array_result(p1, p2, p3, p4, p5);
}
int32_t XblMultiplayerActivityGetActivityResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblMultiplayerActivitySendInvitesAsync(void* p0, const uint64_t* p1, size_t p2, uint8_t p3, const char* p4,
                                               KraitXblAsyncBlock* p5) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    xs_complete_async(p5, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerActivitySetActivityAsync(void* p0, const void* p1, uint8_t p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerActivityUpdateRecentPlayers(void) {
    return 0;
}
int32_t XblMultiplayerAddConnectionIdChangedHandler(void) {
    return 0;
}
int32_t XblMultiplayerAddSessionChangedHandler(void) {
    return 0;
}
int32_t XblMultiplayerAddSubscriptionLostHandler(void) {
    return 0;
}
int32_t XblMultiplayerClearActivityAsync(void* p0, const char* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerCreateSearchHandleAsync(void* p0, const void* p1, const void* p2, size_t p3, const void* p4,
                                              size_t p5, const void* p6, size_t p7, KraitXblAsyncBlock* p8) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    (void)p5;
    (void)p6;
    (void)p7;
    xs_complete_async(p8, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerCreateSearchHandleResult(KraitXblAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t XblMultiplayerDeleteSearchHandleAsync(void* p0, const char* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerEventArgsFindMatchCompleted(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsMember(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsMembers(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsMembersCount(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsPerformQoSMeasurements(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsPropertiesJson(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsTournamentGameSessionReady(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsTournamentRegistrationStateChanged(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsXuid(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesForSocialGroupAsync(void* p0, const char* p1, uint64_t p2, const char* p3,
                                                       KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerGetActivitiesForSocialGroupResult(KraitXblAsyncBlock* p0, size_t p1, void* p2) {
    (void)p0;
    (void)p1;
    (void)p2;
    return 0;
}
int32_t XblMultiplayerGetActivitiesForSocialGroupResultCount(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XblMultiplayerGetActivitiesForUsersAsync(void* p0, const char* p1, const uint64_t* p2, size_t p3,
                                                 KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerGetActivitiesForUsersResult(KraitXblAsyncBlock* p0, size_t p1, void* p2) {
    (void)p0;
    (void)p1;
    (void)p2;
    return 0;
}
int32_t XblMultiplayerGetActivitiesForUsersResultCount(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForSocialGroupAsync(void* p0, const char* p1, uint64_t p2,
                                                                     const char* p3, KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForSocialGroupResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2,
                                                                      void** p3, size_t* p4, size_t* p5) {
    (void)p0;
    if (p5) {
        *p5 = 16u;
    }
    if (!p2 || p1 < 16u) {
        return (int32_t)0xC0000017u;
    }
    xs_zero(p2, 16u);
    if (p3) {
        *p3 = NULL;
    }
    if (p4) {
        *p4 = 0u;
    }
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForSocialGroupResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForUsersAsync(void* p0, const char* p1, const uint64_t* p2, size_t p3,
                                                               KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForUsersResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2,
                                                                void** p3, size_t* p4, size_t* p5) {
    (void)p0;
    if (p5) {
        *p5 = 16u;
    }
    if (!p2 || p1 < 16u) {
        return (int32_t)0xC0000017u;
    }
    xs_zero(p2, 16u);
    if (p3) {
        *p3 = NULL;
    }
    if (p4) {
        *p4 = 0u;
    }
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForUsersResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblMultiplayerGetSearchHandlesAsync(void* p0, const char* p1, const char* p2, const char* p3, const char* p4,
                                            uint8_t p5, size_t p6, size_t p7, const char* p8, KraitXblAsyncBlock* p9) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    (void)p5;
    (void)p6;
    (void)p7;
    (void)p8;
    xs_complete_async(p9, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerGetSearchHandlesResult(KraitXblAsyncBlock* p0, void** p1, size_t p2) {
    (void)p0;
    (void)p1;
    (void)p2;
    return 0;
}
int32_t XblMultiplayerGetSearchHandlesResultCount(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XblMultiplayerGetSessionAsync(void* p0, const void* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerGetSessionByHandleAsync(void* p0, const char* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerGetSessionByHandleResult(KraitXblAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t XblMultiplayerGetSessionResult(KraitXblAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t XblMultiplayerManagerAutoFillMembersDuringMatchmaking(void) {
    return 0;
}
int32_t XblMultiplayerManagerCancelMatch(void) {
    return 0;
}
int32_t XblMultiplayerManagerDoWork(const void** events, size_t* count) {
    if (events) {
        *events = (const void*)0;
    }
    if (count) {
        *count = 0u;
    }
    return 0;
}
int32_t XblMultiplayerManagerEstimatedMatchWaitTime(void) {
    return 0;
}
int32_t XblMultiplayerManagerFindMatch(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionActive(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionConstants(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionCorrelationId(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionIsHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionMembers(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionMembersCount(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionPropertiesJson(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionSessionReference(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionSetProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionSetSynchronizedHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionSetSynchronizedProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerInitialize(void) {
    return 0;
}
int32_t XblMultiplayerManagerJoinGame(void) {
    return 0;
}
int32_t XblMultiplayerManagerJoinGameFromLobby(void) {
    return 0;
}
int32_t XblMultiplayerManagerJoinLobby(void) {
    return 0;
}
int32_t XblMultiplayerManagerJoinability(void) {
    return 0;
}
int32_t XblMultiplayerManagerLeaveGame(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionAddLocalUser(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionConstants(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionCorrelationId(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionDeleteLocalMemberProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionInviteFriends(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionInviteUsers(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionIsHost(void) {
    return 0;
}
void* XblMultiplayerManagerLobbySessionLastTournamentTeamResult(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionLocalMembers(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionLocalMembersCount(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionMembers(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionMembersCount(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionPropertiesJson(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionRemoveLocalUser(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSessionReference(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSetLocalMemberConnectionAddress(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSetLocalMemberProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSetProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSetSynchronizedHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSetSynchronizedProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerMatchStatus(void) {
    return 0;
}
int32_t XblMultiplayerManagerMemberAreMembersOnSameDevice(void) {
    return 0;
}
int32_t XblMultiplayerManagerSetAutoFillMembersDuringMatchmaking(void) {
    return 0;
}
int32_t XblMultiplayerManagerSetJoinability(void) {
    return 0;
}
int32_t XblMultiplayerManagerSetQosMeasurements(void) {
    return 0;
}
int32_t XblMultiplayerQuerySessionsAsync(void* p0, const void* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerQuerySessionsResult(KraitXblAsyncBlock* p0, size_t p1, void* p2) {
    (void)p0;
    (void)p1;
    (void)p2;
    return 0;
}
int32_t XblMultiplayerQuerySessionsResultCount(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XblMultiplayerRemoveConnectionIdChangedHandler(void) {
    return 0;
}
int32_t XblMultiplayerRemoveSessionChangedHandler(void) {
    return 0;
}
int32_t XblMultiplayerRemoveSubscriptionLostHandler(void) {
    return 0;
}
void XblMultiplayerSearchHandleCloseHandle(void* h) {
    (void)h;
}
int32_t XblMultiplayerSearchHandleDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblMultiplayerSearchHandleGetCreationTime(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetCustomSessionPropertiesJson(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetId(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetJoinRestriction(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetMemberCounts(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetNumberAttributes(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetSessionClosed(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetSessionOwnerXuids(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetSessionReference(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetStringAttributes(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetTags(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetVisibility(void) {
    return 0;
}
int32_t XblMultiplayerSendInvitesAsync(void* p0, const void* p1, const uint64_t* p2, size_t p3, uint32_t p4,
                                       const char* p5, const char* p6, KraitXblAsyncBlock* p7) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    (void)p5;
    (void)p6;
    xs_complete_async(p7, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerSendInvitesResult(KraitXblAsyncBlock* p0, size_t p1, void* p2) {
    (void)p0;
    (void)p1;
    (void)p2;
    return 0;
}
int32_t XblMultiplayerSessionAddMemberReservation(void) {
    return 0;
}
int32_t XblMultiplayerSessionArbitrationServer(void) {
    return 0;
}
int32_t XblMultiplayerSessionArbitrationStatus(void) {
    return 0;
}
void XblMultiplayerSessionCloseHandle(void* h) {
    (void)h;
}
int32_t XblMultiplayerSessionCompare(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetArbitrationTimeouts(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetCapabilities(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetCloudComputePackageJson(void) {
    return 0;
}
void XblMultiplayerSessionConstantsSetMaxMembersInSession(void* h, uint32_t m) {
    (void)h;
    (void)m;
}
int32_t XblMultiplayerSessionConstantsSetMeasurementServerAddressesJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetMemberInitialization(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetPeerToHostRequirements(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetPeerToPeerRequirements(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetQosConnectivityMetrics(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetTimeouts(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetVisibility(void) {
    return 0;
}
void* XblMultiplayerSessionCreateHandle(uint64_t xuid, const void* session_ref, const void* init_args) {
    (void)xuid;
    (void)session_ref;
    (void)init_args;
    return (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
}
const void* XblMultiplayerSessionCurrentUser(void* session) {
    (void)session;
    return (const void*)0;
}
int32_t XblMultiplayerSessionCurrentUserDeleteCustomPropertyJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetCustomPropertyJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetEncounters(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetGroups(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetMembersInGroup(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetQosMeasurements(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetRoles(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetSecureDeviceAddressBase64(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetServerQosMeasurements(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetStatus(void) {
    return 0;
}
int32_t XblMultiplayerSessionDeleteCustomPropertyJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
const char* XblMultiplayerSessionEtag(void* session) {
    (void)session;
    return "";
}
const void* XblMultiplayerSessionGetInfo(void* session) {
    (void)session;
    return (const void*)0;
}
const void* XblMultiplayerSessionGetInitializationInfo(void* session) {
    (void)session;
    return (const void*)0;
}
const void* XblMultiplayerSessionGetMember(void* session, uint32_t member_id) {
    (void)session;
    (void)member_id;
    return (const void*)0;
}
int32_t XblMultiplayerSessionGetRoleByName(void* session, const char* role_type_name, const char* role_name,
                                           const void** out_role) {
    (void)session;
    (void)role_type_name;
    (void)role_name;
    if (out_role) {
        *out_role = (const void*)0;
    }
    return (int32_t)0x80070490u; /* HRESULT_FROM_WIN32(ERROR_NOT_FOUND) */
}
int32_t XblMultiplayerSessionHostCandidates(void* session, const char* const** out_tokens, size_t* out_count) {
    (void)session;
    if (out_tokens) {
        *out_tokens = (const char* const*)0;
    }
    if (out_count) {
        *out_count = 0u;
    }
    return kXsHrOk;
}
int32_t XblMultiplayerSessionJoin(void) {
    return 0;
}
int32_t XblMultiplayerSessionLeave(void) {
    return 0;
}
const void* XblMultiplayerSessionMatchmakingServer(void* session) {
    (void)session;
    return (const void*)0;
}
int32_t XblMultiplayerSessionMembers(void* session, const void** out_members, size_t* out_count) {
    (void)session;
    if (out_members) {
        *out_members = (const void*)0;
    }
    if (out_count) {
        *out_count = 0u;
    }
    return kXsHrOk;
}
uint32_t XblMultiplayerSessionMembersAccepted(void* session) {
    (void)session;
    return 0u;
}
int32_t XblMultiplayerSessionPropertiesSetJoinRestriction(void) {
    return 0;
}
int32_t XblMultiplayerSessionPropertiesSetKeywords(void) {
    return 0;
}
int32_t XblMultiplayerSessionPropertiesSetReadRestriction(void) {
    return 0;
}
int32_t XblMultiplayerSessionPropertiesSetTurnCollection(void) {
    return 0;
}
static const uint8_t g_empty_session_ref[160] = {0};

const char* XblMultiplayerSessionRawServersJson(void* session) {
    (void)session;
    return "{}";
}
int32_t XblMultiplayerSessionReferenceCreate(void) {
    return 0;
}
int32_t XblMultiplayerSessionReferenceIsValid(void) {
    return 0;
}
int32_t XblMultiplayerSessionReferenceParseFromUriPath(void) {
    return 0;
}
int32_t XblMultiplayerSessionReferenceToUriPath(void) {
    return 0;
}
int32_t XblMultiplayerSessionRoleTypes(void* session, const void** out_roles, size_t* out_count) {
    (void)session;
    if (out_roles) {
        *out_roles = (const void*)0;
    }
    if (out_count) {
        *out_count = 0u;
    }
    return kXsHrOk;
}
const void* XblMultiplayerSessionSessionConstants(void* session) {
    (void)session;
    return (const void*)0;
}
const void* XblMultiplayerSessionSessionProperties(void* session) {
    (void)session;
    return (const void*)0;
}
const void* XblMultiplayerSessionSessionReference(void* session) {
    (void)session;
    return g_empty_session_ref;
}
int32_t XblMultiplayerSessionSetAllocateCloudCompute(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetClosed(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetCustomPropertyJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetHostDeviceToken(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetInitializationSucceeded(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetLocked(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetMatchmakingResubmit(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetMatchmakingServerConnectionPath(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetMatchmakingTargetSessionConstantsJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetMutableRoleSettings(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetRawServersJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetServerConnectionStringCandidates(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetSessionChangeSubscription(void) {
    return 0;
}
uint32_t XblMultiplayerSessionSubscribedChangeTypes(void* session) {
    (void)session;
    return 0u;
}
int64_t XblMultiplayerSessionTimeOfSession(void* session) {
    (void)session;
    return 0LL;
}
const void* XblMultiplayerSessionTournamentsServer(void* session) {
    (void)session;
    return (const void*)0;
}
int32_t XblMultiplayerSessionWriteStatus(void* session) {
    (void)session;
    return 0;
}
int32_t XblMultiplayerSetActivityAsync(void* p0, const void* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerSetSubscriptionsEnabled(void) {
    return 0;
}
int32_t XblMultiplayerSetTransferHandleAsync(void* p0, void* p1, void* p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerSetTransferHandleResult(KraitXblAsyncBlock* p0, char* p1) {
    (void)p0;
    (void)p1;
    return 0;
}
int32_t XblMultiplayerSubscriptionsEnabled(void) {
    return 0;
}
int32_t XblMultiplayerWriteSessionAsync(void* p0, void* p1, uint32_t p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerWriteSessionByHandleAsync(void* p0, void* p1, uint32_t p2, const char* p3,
                                                KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblMultiplayerWriteSessionByHandleResult(KraitXblAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t XblMultiplayerWriteSessionResult(KraitXblAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t XblPresenceAddDevicePresenceChangedHandler(void) {
    return 0;
}
int32_t XblPresenceAddTitlePresenceChangedHandler(void) {
    return 0;
}
int32_t XblPresenceGetPresenceAsync(void* p0, uint64_t p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblPresenceGetPresenceForMultipleUsersAsync(void* p0, const uint64_t* p1, size_t p2, const void* p3,
                                                    KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblPresenceGetPresenceForMultipleUsersResult(KraitXblAsyncBlock* p0, void** p1, size_t p2) {
    (void)p0;
    (void)p1;
    (void)p2;
    return 0;
}
int32_t XblPresenceGetPresenceForMultipleUsersResultCount(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XblPresenceGetPresenceForSocialGroupAsync(void* p0, const char* p1, const uint64_t* p2, const void* p3,
                                                  KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblPresenceGetPresenceForSocialGroupResult(KraitXblAsyncBlock* p0, void** p1, size_t p2) {
    (void)p0;
    (void)p1;
    (void)p2;
    return 0;
}
int32_t XblPresenceGetPresenceForSocialGroupResultCount(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XblPresenceGetPresenceResult(KraitXblAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
void XblPresenceRecordCloseHandle(void* h) {
    (void)h;
}
int32_t XblPresenceRecordDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblPresenceRecordGetDeviceRecords(void) {
    return 0;
}
int32_t XblPresenceRecordGetUserState(void) {
    return 0;
}
int32_t XblPresenceRecordGetXuid(void) {
    return 0;
}
int32_t XblPresenceRemoveDevicePresenceChangedHandler(void) {
    return 0;
}
int32_t XblPresenceRemoveTitlePresenceChangedHandler(void) {
    return 0;
}
int32_t XblPresenceSetPresenceAsync(void* p0, uint8_t p1, const void* p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblPresenceSubscribeToDevicePresenceChange(void) {
    return 0;
}
int32_t XblPresenceSubscribeToTitlePresenceChange(void) {
    return 0;
}
int32_t XblPresenceUnsubscribeFromDevicePresenceChange(void) {
    return 0;
}
int32_t XblPresenceUnsubscribeFromTitlePresenceChange(void) {
    return 0;
}
int32_t XblPrivacyBatchCheckPermissionAsync(void* p0, const uint32_t* p1, size_t p2, const uint64_t* p3, size_t p4,
                                            const uint32_t* p5, size_t p6, KraitXblAsyncBlock* p7) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    (void)p5;
    (void)p6;
    xs_complete_async(p7, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblPrivacyBatchCheckPermissionResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3, size_t* p4,
                                             size_t* p5) {
    (void)p0;
    return xs_empty_array_result(p1, p2, p3, p4, p5);
}
int32_t XblPrivacyBatchCheckPermissionResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblPrivacyCheckPermissionAsync(void* p0, uint32_t p1, uint64_t p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async_owned(p3, 0, 32u, (void*)(uintptr_t)1u, 0u);
    return 0;
}
int32_t XblPrivacyCheckPermissionForAnonymousUserAsync(void* p0, uint32_t p1, uint32_t p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async_owned(p3, 0, 32u, (void*)(uintptr_t)1u, 0u);
    return 0;
}
int32_t XblPrivacyCheckPermissionForAnonymousUserResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3,
                                                        size_t* p4) {
    int32_t hr;
    (void)p0;
    hr = xs_zero_struct_result(p1, p2, p3, p4, 32u);
    if (hr == 0 && p2) {
        p2[0] = 1u;
    }
    return hr;
}
int32_t XblPrivacyCheckPermissionForAnonymousUserResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 32u;
    }
    return 0;
}
int32_t XblPrivacyCheckPermissionResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3, size_t* p4) {
    int32_t hr;
    (void)p0;
    hr = xs_zero_struct_result(p1, p2, p3, p4, 32u);
    if (hr == 0 && p2) {
        p2[0] = 1u;
    }
    return hr;
}
int32_t XblPrivacyCheckPermissionResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 32u;
    }
    return 0;
}
int32_t XblPrivacyGetAvoidListAsync(void* p0, KraitXblAsyncBlock* p1) {
    (void)p0;
    xs_complete_async(p1, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblPrivacyGetAvoidListResult(KraitXblAsyncBlock* p0, size_t p1, uint64_t* p2) {
    if (p2 && p1 > 0u) {
        *p2 = 0u;
    }
    (void)p0;
    return 0;
}
int32_t XblPrivacyGetAvoidListResultCount(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XblPrivacyGetMuteListAsync(void* p0, KraitXblAsyncBlock* p1) {
    (void)p0;
    xs_complete_async(p1, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblPrivacyGetMuteListResult(KraitXblAsyncBlock* p0, size_t p1, uint64_t* p2) {
    if (p2 && p1 > 0u) {
        *p2 = 0u;
    }
    (void)p0;
    return 0;
}
int32_t XblPrivacyGetMuteListResultCount(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XblProfileGetUserProfileAsync(void* context, uint64_t xuid, KraitXblAsyncBlock* async) {
    KraitXblUserProfile* prof;
    char gt[16];
    if (!context || !async) {
        return kXsHrInvalidArg;
    }
    prof = (KraitXblUserProfile*)HeapAlloc(GetProcessHeap(), 8u, sizeof(KraitXblUserProfile));
    if (prof) {
        xs_zero(prof, sizeof(*prof));
        prof->xbox_user_id = (xuid != 0u) ? xuid : xs_resolve_xuid();
        xs_resolve_gamertag(gt, sizeof(gt));
        xs_strcpy(prof->app_display_name, sizeof(prof->app_display_name), gt);
        xs_strcpy(prof->game_display_name, sizeof(prof->game_display_name), gt);
        xs_strcpy(prof->gamerscore, sizeof(prof->gamerscore), "0");
        xs_strcpy(prof->gamertag, sizeof(prof->gamertag), gt);
        xs_strcpy(prof->modern_gamertag, sizeof(prof->modern_gamertag), gt);
        xs_strcpy(prof->unique_modern_gamertag, sizeof(prof->unique_modern_gamertag), gt);
    }
    xs_complete_async_owned(async, kXsHrOk, sizeof(KraitXblUserProfile), prof, prof ? 1u : 0u);
    return kXsHrOk;
}
int32_t XblProfileGetUserProfileResult(KraitXblAsyncBlock* async, KraitXblUserProfile* out_profile) {
    KraitXblUserProfile* prof;
    if (!async || !out_profile) {
        return kXsHrInvalidArg;
    }
    prof = (KraitXblUserProfile*)xs_async_take_result(async);
    if (prof) {
        xs_copy(out_profile, prof, sizeof(*out_profile));
        HeapFree(GetProcessHeap(), 0u, prof);
    } else {
        char gt[16];
        xs_zero(out_profile, sizeof(*out_profile));
        out_profile->xbox_user_id = xs_resolve_xuid();
        xs_resolve_gamertag(gt, sizeof(gt));
        xs_strcpy(out_profile->app_display_name, sizeof(out_profile->app_display_name), gt);
        xs_strcpy(out_profile->game_display_name, sizeof(out_profile->game_display_name), gt);
        xs_strcpy(out_profile->gamerscore, sizeof(out_profile->gamerscore), "0");
        xs_strcpy(out_profile->gamertag, sizeof(out_profile->gamertag), gt);
        xs_strcpy(out_profile->modern_gamertag, sizeof(out_profile->modern_gamertag), gt);
        xs_strcpy(out_profile->unique_modern_gamertag, sizeof(out_profile->unique_modern_gamertag), gt);
    }
    return kXsHrOk;
}
int32_t XblProfileGetUserProfilesAsync(void* p0, const uint64_t* p1, size_t p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblProfileGetUserProfilesForSocialGroupAsync(void* p0, const char* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblProfileGetUserProfilesForSocialGroupResult(KraitXblAsyncBlock* p0, size_t p1, void* p2) {
    (void)p0;
    (void)p1;
    (void)p2;
    return 0;
}
int32_t XblProfileGetUserProfilesForSocialGroupResultCount(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XblProfileGetUserProfilesResult(KraitXblAsyncBlock* p0, size_t p1, void* p2) {
    (void)p0;
    (void)p1;
    (void)p2;
    return 0;
}
int32_t XblProfileGetUserProfilesResultCount(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XblRealTimeActivityActivate(void) {
    return 0;
}
int32_t XblRealTimeActivityAddConnectionStateChangeHandler(void) {
    return 0;
}
int32_t XblRealTimeActivityAddResyncHandler(void) {
    return 0;
}
int32_t XblRealTimeActivityAddSubscriptionErrorHandler(void) {
    return 0;
}
int32_t XblRealTimeActivityDeactivate(void) {
    return 0;
}
int32_t XblRealTimeActivityRemoveConnectionStateChangeHandler(void) {
    return 0;
}
int32_t XblRealTimeActivityRemoveResyncHandler(void) {
    return 0;
}
int32_t XblRealTimeActivityRemoveSubscriptionErrorHandler(void) {
    return 0;
}
int32_t XblRealTimeActivitySubscriptionGetId(void) {
    return 0;
}
int32_t XblRealTimeActivitySubscriptionGetState(void) {
    return 0;
}
int32_t XblRemoveServiceCallRoutedHandler(void) {
    return 0;
}
int32_t XblSetOverrideConfiguration(void) {
    return 0;
}
int32_t XblSocialAddSocialRelationshipChangedHandler(void) {
    return 0;
}
int32_t XblSocialGetSocialRelationshipsAsync(void* p0, uint64_t p1, uint32_t p2, size_t p3, size_t p4,
                                             KraitXblAsyncBlock* p5) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    xs_complete_async(p5, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblSocialGetSocialRelationshipsResult(KraitXblAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t XblSocialManagerAddLocalUser(void) {
    return 0;
}
int32_t XblSocialManagerCreateSocialUserGroupFromFilters(void) {
    return 0;
}
int32_t XblSocialManagerCreateSocialUserGroupFromList(void) {
    return 0;
}
int32_t XblSocialManagerDestroySocialUserGroup(void) {
    return 0;
}
int32_t XblSocialManagerDoWork(const void** events, size_t* count) {
    if (events) {
        *events = (const void*)0;
    }
    if (count) {
        *count = 0u;
    }
    return 0;
}
int32_t XblSocialManagerGetLocalUserCount(void) {
    return 0;
}
int32_t XblSocialManagerGetLocalUsers(void) {
    return 0;
}
uint8_t XblSocialManagerPresenceRecordIsUserPlayingTitle(void* r, uint32_t t) {
    (void)r;
    (void)t;
    return 0u;
}
int32_t XblSocialManagerRemoveLocalUser(void) {
    return 0;
}
int32_t XblSocialManagerSetRichPresencePollingStatus(void) {
    return 0;
}
int32_t XblSocialManagerUpdateSocialUserGroup(void) {
    return 0;
}
int32_t XblSocialManagerUserGroupGetFilters(void* group, uint32_t* out_presence, uint32_t* out_relationship) {
    (void)group;
    if (out_presence) {
        *out_presence = 0u;
    }
    if (out_relationship) {
        *out_relationship = 0u;
    }
    return kXsHrOk;
}
int32_t XblSocialManagerUserGroupGetLocalUser(void* group, void** out_user) {
    (void)group;
    if (!out_user) {
        return kXsHrInvalidArg;
    }
    *out_user = (void*)(uintptr_t)0x58555352u;
    return kXsHrOk;
}
int32_t XblSocialManagerUserGroupGetType(void* group, uint32_t* out_type) {
    (void)group;
    if (!out_type) {
        return kXsHrInvalidArg;
    }
    *out_type = 0u;
    return kXsHrOk;
}
int32_t XblSocialManagerUserGroupGetUsers(void* group, const void** out_users, size_t* out_count) {
    (void)group;
    if (out_users) {
        *out_users = (const void*)0;
    }
    if (out_count) {
        *out_count = 0u;
    }
    return kXsHrOk;
}
int32_t XblSocialManagerUserGroupGetUsersTrackedByGroup(void* group, const uint64_t** out_xuids, size_t* out_count) {
    (void)group;
    if (out_xuids) {
        *out_xuids = (const uint64_t*)0;
    }
    if (out_count) {
        *out_count = 0u;
    }
    return kXsHrOk;
}
void XblSocialRelationshipResultCloseHandle(void* h) {
    (void)h;
}
int32_t XblSocialRelationshipResultDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblSocialRelationshipResultGetNextAsync(void* p0, size_t p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblSocialRelationshipResultGetNextResult(KraitXblAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t XblSocialRelationshipResultGetRelationships(void* h, const void** out_rels, size_t* out_count) {
    (void)h;
    if (out_rels) {
        *out_rels = (const void*)0;
    }
    if (out_count) {
        *out_count = 0u;
    }
    return kXsHrOk;
}
int32_t XblSocialRelationshipResultGetTotalCount(void* h, size_t* out_count) {
    (void)h;
    if (out_count) {
        *out_count = 0u;
    }
    return kXsHrOk;
}
int32_t XblSocialRelationshipResultHasNext(void* h, uint8_t* out_has_next) {
    (void)h;
    if (out_has_next) {
        *out_has_next = 0u;
    }
    return kXsHrOk;
}
int32_t XblSocialRemoveSocialRelationshipChangedHandler(void) {
    return 0;
}
int32_t XblSocialSubmitBatchReputationFeedbackAsync(void* p0, const void* p1, size_t p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblSocialSubmitReputationFeedbackAsync(void* p0, uint64_t p1, uint32_t p2, const void* p3, const char* p4,
                                               const char* p5, KraitXblAsyncBlock* p6) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    (void)p5;
    xs_complete_async(p6, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblSocialSubscribeToSocialRelationshipChange(void) {
    return 0;
}
int32_t XblSocialUnsubscribeFromSocialRelationshipChange(void) {
    return 0;
}
int32_t XblStringVerifyStringAsync(void* p0, const char* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblStringVerifyStringResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3, size_t* p4) {
    (void)p0;
    return xs_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t XblStringVerifyStringResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblStringVerifyStringsAsync(void* p0, const void* const* p1, size_t p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblStringVerifyStringsResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3, size_t* p4,
                                     size_t* p5) {
    (void)p0;
    return xs_empty_array_result(p1, p2, p3, p4, p5);
}
int32_t XblStringVerifyStringsResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblTitleManagedStatsDeleteStatsAsync(void* p0, const char* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblTitleManagedStatsUpdateStatsAsync(void* p0, const char* p1, const char* p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblTitleManagedStatsWriteAsync(void* p0, uint64_t p1, const char* p2, const char* p3, KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
void XblTitleStorageBlobMetadataResultCloseHandle(void* h) {
    (void)h;
}
int32_t XblTitleStorageBlobMetadataResultDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblTitleStorageBlobMetadataResultGetItems(void* h, const void** out_items, size_t* out_count) {
    (void)h;
    if (out_items) {
        *out_items = (const void*)0;
    }
    if (out_count) {
        *out_count = 0u;
    }
    return kXsHrOk;
}
int32_t XblTitleStorageBlobMetadataResultGetNextAsync(void* p0, uint32_t p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblTitleStorageBlobMetadataResultGetNextResult(KraitXblAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t XblTitleStorageBlobMetadataResultHasNext(void* h, uint8_t* out_has_next) {
    (void)h;
    if (out_has_next) {
        *out_has_next = 0u;
    }
    return kXsHrOk;
}
int32_t XblTitleStorageDeleteBlobAsync(void* p0, const void* p1, uint8_t p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblTitleStorageDownloadBlobAsync(void* p0, const void* p1, uint8_t* p2, size_t p3, uint32_t p4, const char* p5,
                                         size_t p6, KraitXblAsyncBlock* p7) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    (void)p5;
    (void)p6;
    xs_complete_async(p7, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblTitleStorageDownloadBlobResult(KraitXblAsyncBlock* p0, void* p1) {
    (void)p0;
    (void)p1;
    return 0;
}
int32_t XblTitleStorageGetBlobMetadataAsync(void* p0, const char* p1, uint32_t p2, const char* p3, uint64_t p4,
                                            uint32_t p5, uint32_t p6, KraitXblAsyncBlock* p7) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    (void)p5;
    (void)p6;
    xs_complete_async(p7, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblTitleStorageGetBlobMetadataResult(KraitXblAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t XblTitleStorageGetQuotaAsync(void* p0, const char* p1, uint32_t p2, KraitXblAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    xs_complete_async(p3, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblTitleStorageGetQuotaResult(KraitXblAsyncBlock* p0, size_t* p1, size_t* p2) {
    if (p1) {
        *p1 = 0u;
    }
    if (p2) {
        *p2 = 0u;
    }
    (void)p0;
    return 0;
}
int32_t XblTitleStorageUploadBlobAsync(void* p0, const void* p1, const uint8_t* p2, size_t p3, uint32_t p4, size_t p5,
                                       KraitXblAsyncBlock* p6) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    (void)p5;
    xs_complete_async(p6, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblTitleStorageUploadBlobResult(KraitXblAsyncBlock* p0, void* p1) {
    (void)p0;
    (void)p1;
    return 0;
}
int32_t XblUserStatisticsAddStatisticChangedHandler(void) {
    return 0;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsAsync(void* p0, const uint64_t* p1, size_t p2, const char* p3,
                                                        const void* const* p4, size_t p5, KraitXblAsyncBlock* p6) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    (void)p5;
    xs_complete_async(p6, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsAsync(void* p0, const uint64_t* p1,
                                                                                        size_t p2, const void* p3,
                                                                                        size_t p4,
                                                                                        KraitXblAsyncBlock* p5) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    xs_complete_async(p5, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsResult(KraitXblAsyncBlock* p0,
                                                                                         size_t p1, uint8_t* p2,
                                                                                         void** p3, size_t* p4,
                                                                                         size_t* p5) {
    int32_t hr;
    (void)p0;
    hr = xs_zero_struct_result(p1, p2, p3, p5, 64u);
    if (hr == 0 && p4) {
        *p4 = 1u;
    }
    return hr;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsResultSize(KraitXblAsyncBlock* p0,
                                                                                             size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3,
                                                         size_t* p4, size_t* p5) {
    int32_t hr;
    (void)p0;
    hr = xs_zero_struct_result(p1, p2, p3, p5, 64u);
    if (hr == 0 && p4) {
        *p4 = 1u;
    }
    return hr;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblUserStatisticsGetSingleUserStatisticAsync(void* p0, uint64_t p1, const char* p2, const char* p3,
                                                     KraitXblAsyncBlock* p4) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    xs_complete_async(p4, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblUserStatisticsGetSingleUserStatisticResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3,
                                                      size_t* p4) {
    (void)p0;
    return xs_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t XblUserStatisticsGetSingleUserStatisticResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblUserStatisticsGetSingleUserStatisticsAsync(void* p0, uint64_t p1, const char* p2, const void* const* p3,
                                                      size_t p4, KraitXblAsyncBlock* p5) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    (void)p4;
    xs_complete_async(p5, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XblUserStatisticsGetSingleUserStatisticsResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, void** p3,
                                                       size_t* p4) {
    (void)p0;
    return xs_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t XblUserStatisticsGetSingleUserStatisticsResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t XblUserStatisticsRemoveStatisticChangedHandler(void) {
    return 0;
}
int32_t XblUserStatisticsSubscribeToStatisticChange(void) {
    return 0;
}
int32_t XblUserStatisticsUnsubscribeFromStatisticChange(void) {
    return 0;
}
int32_t XblWrapper_XblInitialize(const char* scid, void* queue) {
    KraitXblInitArgs args;
    args.queue = queue;
    args.scid = scid;
    return XblInitialize(&args);
}

int32_t XalAddUserWithUiAsync(void* p0, KraitXblAsyncBlock* p1) {
    (void)p0;
    xs_complete_async(p1, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XalAddUserWithUiResult(KraitXblAsyncBlock* p0, void** new_user) {
    (void)p0;
    if (new_user) {
        *new_user = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t XalCleanupAsync(KraitXblAsyncBlock* p0) {
    xs_complete_async(p0, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XalCleanupResult(KraitXblAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t XalFindUserByLocalId(uint64_t local_id, void** out_user) {
    (void)local_id;
    if (!out_user) {
        return kXsHrInvalidArg;
    }
    *out_user = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    return kXsHrOk;
}
uint8_t XalGetDeviceUserIsPresent(void) {
    return 1u;
}
uint32_t XalGetMaxUsers(void) {
    return 4u;
}
int32_t XalGetVersion(uint32_t* ma, uint32_t* mi, uint32_t* b) {
    if (ma) {
        *ma = 2u;
    }
    if (mi) {
        *mi = 0u;
    }
    if (b) {
        *b = 0u;
    }
    return 0;
}
int32_t XalInitialize(void) {
    return 0;
}
int32_t XalMemGetFunctions(void** out_alloc, void** out_free) {
    if (out_alloc) {
        *out_alloc = (void*)0;
    }
    if (out_free) {
        *out_free = (void*)0;
    }
    return kXsHrOk;
}
int32_t XalMemSetFunctions(void) {
    return 0;
}
int32_t XalPlatformStorageClearResult(void* p0, int32_t p1) {
    (void)p0;
    (void)p1;
    return 0;
}
int32_t XalPlatformStorageReadResult(void* p0, int32_t p1, size_t p2, const uint8_t* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    (void)p3;
    return 0;
}
int32_t XalPlatformStorageSetEventHandlers(void) {
    return 0;
}
int32_t XalPlatformStorageWriteResult(void* p0, int32_t p1) {
    (void)p0;
    (void)p1;
    return 0;
}
int32_t XalPlatformWebSetEventHandler(void) {
    return 0;
}
int32_t XalPlatformWebShowUrlResult(void* p0, int32_t p1, const char* p2) {
    (void)p0;
    (void)p1;
    (void)p2;
    return 0;
}
int32_t XalSignOutUserAsync(void* p0, KraitXblAsyncBlock* p1) {
    (void)p0;
    xs_complete_async(p1, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XalSignOutUserResult(KraitXblAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t XalTryAddDefaultUserSilentlyAsync(void* p0, KraitXblAsyncBlock* p1) {
    (void)p0;
    xs_complete_async(p1, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XalTryAddDefaultUserSilentlyResult(KraitXblAsyncBlock* p0, void** new_user) {
    (void)p0;
    if (new_user) {
        *new_user = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t XalUserCheckPrivilege(void* user, uint32_t privilege, uint8_t* has_privilege, uint32_t* reason) {
    (void)user;
    (void)privilege;
    if (has_privilege) {
        *has_privilege = 1u;
    }
    if (reason) {
        *reason = 0u;
    }
    return 0;
}
void XalUserCloseHandle(void* h) {
    (void)h;
}
int32_t XalUserCompare(void* u1, void* u2) {
    return (u1 == u2) ? 0 : ((uintptr_t)u1 < (uintptr_t)u2 ? -1 : 1);
}
int32_t XalUserDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XalUserGetAgeGroup(void* user, uint32_t* age_group) {
    (void)user;
    if (age_group) {
        *age_group = 3u; /* XalAgeGroup::Adult */
    }
    return 0;
}
int32_t XalUserGetGamerPictureAsync(void* p0, uint32_t p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XalUserGetGamerPictureResult(KraitXblAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    if (p3) {
        *p3 = 0u;
    }
    return 0;
}
int32_t XalUserGetGamerPictureResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 0u;
    }
    return 0;
}
int32_t XalUserGetGamertag(void* user, uint32_t component, size_t buf_size, char* buf, size_t* used) {
    char gt[16];
    size_t len;
    (void)user;
    (void)component;
    xs_resolve_gamertag(gt, sizeof(gt));
    len = xs_strlen(gt) + 1u;
    if (used) {
        *used = len;
    }
    if (!buf || buf_size < len) {
        return (int32_t)0x8007007Au;
    }
    xs_copy(buf, gt, len);
    return 0;
}
int32_t XalUserGetId(void* user, uint64_t* id) {
    (void)user;
    if (id) {
        *id = xs_resolve_xuid();
    }
    return 0;
}
int32_t XalUserGetIsGuest(void* user, uint8_t* is_guest) {
    (void)user;
    if (is_guest) {
        *is_guest = 0u;
    }
    return 0;
}
int32_t XalUserGetLocalId(void* user, uint64_t* local_id) {
    (void)user;
    if (local_id) {
        *local_id = 1u;
    }
    return 0;
}
int32_t XalUserGetState(void* user, uint32_t* state) {
    (void)user;
    if (state) {
        *state = 0u; /* XalUserState::SignedIn */
    }
    return 0;
}
int32_t XalUserGetTokenAndSignatureSilentlyAsync(void* user, const void* args, KraitXblAsyncBlock* async) {
    (void)user;
    (void)args;
    xs_complete_async_owned(async, 0, 40u, (void*)(uintptr_t)1u, 0u);
    return 0;
}
int32_t XalUserGetTokenAndSignatureSilentlyResult(KraitXblAsyncBlock* async, size_t buf_size, void* buf, void** result,
                                                  size_t* used) {
    uint8_t* base = (uint8_t*)buf;
    size_t one = 1u;
    const char* tok_ptr;
    const char* sig_ptr;
    (void)async;
    if (result) {
        *result = (void*)0;
    }
    if (used) {
        *used = 0u;
    }
    if (!buf || buf_size < 40u) {
        return (int32_t)0x8007007Au;
    }
    xs_zero(buf, 40u);
    tok_ptr = (const char*)(base + 32u);
    sig_ptr = (const char*)(base + 33u);
    xs_copy(base + 0u, &one, sizeof(one));
    xs_copy(base + 8u, &one, sizeof(one));
    xs_copy(base + 16u, &tok_ptr, sizeof(tok_ptr));
    xs_copy(base + 24u, &sig_ptr, sizeof(sig_ptr));
    if (result) {
        *result = buf;
    }
    if (used) {
        *used = 40u;
    }
    return 0;
}
int32_t XalUserGetTokenAndSignatureSilentlyResultSize(KraitXblAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 40u;
    }
    return 0;
}
int32_t XalUserIsDevice(void* user, uint8_t* is_device) {
    (void)user;
    if (is_device) {
        *is_device = 0u;
    }
    return 0;
}
int32_t XalUserRegisterForChangeEvent(void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)queue;
    (void)ctx;
    (void)cb;
    if (token) {
        *token = __atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL);
    }
    return 0;
}
int32_t XalUserResolveIssueWithUiAsync(void* p0, const char* p1, KraitXblAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    xs_complete_async(p2, 0, (void*)(uintptr_t)1u);
    return 0;
}
int32_t XalUserResolveIssueWithUiResult(KraitXblAsyncBlock* p0) {
    (void)p0;
    return 0;
}
uint8_t XalUserUnregisterForChangeEvent(uint64_t token, uint8_t wait) {
    (void)wait;
    return token != 0u ? 1u : 0u;
}

typedef struct KraitXblAchMgrEvent {
    const void* event_args;
    uint32_t event_type;
    uint32_t pad;
    uint64_t xbox_user_id;
} KraitXblAchMgrEvent;

typedef struct KraitXblAchMgrResult {
    uint32_t ref_count;
    uint32_t count;
    KraitXblAchievementRecord records[KRAIT_XS_MAX_ACH];
} KraitXblAchMgrResult;

static uint64_t g_ach_mgr_users[16];
static uint32_t g_ach_mgr_user_cnt = 0u;
static KraitXblAchMgrEvent g_ach_mgr_pending[64];
static uint32_t g_ach_mgr_pending_cnt = 0u;
static KraitXblAchMgrEvent g_ach_mgr_last[64];
static uint32_t g_ach_mgr_last_cnt = 0u;
static uint32_t g_notif_subscribed = 0u;

static void xs_ach_mgr_push_event(uint32_t ev_type, uint64_t xuid) {
    if (g_ach_mgr_pending_cnt < 64u) {
        g_ach_mgr_pending[g_ach_mgr_pending_cnt].event_args = 0;
        g_ach_mgr_pending[g_ach_mgr_pending_cnt].event_type = ev_type;
        g_ach_mgr_pending[g_ach_mgr_pending_cnt].pad = 0u;
        g_ach_mgr_pending[g_ach_mgr_pending_cnt].xbox_user_id = xuid;
        ++g_ach_mgr_pending_cnt;
    }
}

static KraitXblAchMgrResult* xs_ach_mgr_snapshot_locked(const char* filter_id, int32_t state_filter) {
    KraitXblAchMgrResult* res = (KraitXblAchMgrResult*)HeapAlloc(GetProcessHeap(), 8u, sizeof(KraitXblAchMgrResult));
    uint32_t i;
    if (!res) {
        return 0;
    }
    res->ref_count = 1u;
    res->count = 0u;
    if (!g_xbl_ach_loaded) {
        xs_load_ach_tsv_locked();
    }
    for (i = 0u; i < g_xbl_ach_count; ++i) {
        uint32_t st = g_xbl_ach[i].unlocked ? 1u : (g_xbl_ach[i].percent > 0u ? 3u : 2u);
        if (filter_id && !xs_streq(g_xbl_ach[i].id, filter_id)) {
            continue;
        }
        if (state_filter >= 0 && (int32_t)st != state_filter) {
            continue;
        }
        xs_zero(&res->records[res->count], sizeof(res->records[res->count]));
        res->records[res->count].id = g_xbl_ach[i].id;
        res->records[res->count].service_configuration_id = g_xbl_scid;
        res->records[res->count].name = g_xbl_ach[i].id;
        res->records[res->count].progress_state = st;
        res->records[res->count].unlocked_description = "";
        res->records[res->count].locked_description = "";
        res->records[res->count].product_id = "";
        res->records[res->count].deep_link = "";
        ++res->count;
    }
    return res;
}

int32_t XblAchievementsManagerAddLocalUser(void* user, void* queue) {
    uint64_t xuid;
    uint32_t i;
    uint32_t found = 0u;
    (void)queue;
    if (!user) {
        return kXsHrInvalidArg;
    }
    xuid = xs_resolve_xuid();
    xs_lock();
    if (!g_xbl_ach_loaded) {
        xs_load_ach_tsv_locked();
    }
    for (i = 0u; i < g_ach_mgr_user_cnt; ++i) {
        if (g_ach_mgr_users[i] == xuid) {
            found = 1u;
            break;
        }
    }
    if (!found && g_ach_mgr_user_cnt < 16u) {
        g_ach_mgr_users[g_ach_mgr_user_cnt++] = xuid;
        xs_ach_mgr_push_event(0u, xuid);
    }
    xs_unlock();
    return kXsHrOk;
}

int32_t XblAchievementsManagerRemoveLocalUser(void* user) {
    uint64_t xuid;
    uint32_t i;
    if (!user) {
        return kXsHrInvalidArg;
    }
    xuid = xs_resolve_xuid();
    xs_lock();
    for (i = 0u; i < g_ach_mgr_user_cnt; ++i) {
        if (g_ach_mgr_users[i] == xuid) {
            g_ach_mgr_users[i] = g_ach_mgr_users[--g_ach_mgr_user_cnt];
            break;
        }
    }
    xs_unlock();
    return kXsHrOk;
}

uint8_t XblAchievementsManagerIsUserInitialized(uint64_t xbox_user_id) {
    uint32_t i;
    uint8_t found = 0u;
    xs_lock();
    for (i = 0u; i < g_ach_mgr_user_cnt; ++i) {
        if (g_ach_mgr_users[i] == xbox_user_id) {
            found = 1u;
            break;
        }
    }
    xs_unlock();
    return found;
}

int32_t XblAchievementsManagerDoWork(const KraitXblAchMgrEvent** out_events, size_t* out_count) {
    uint32_t i;
    if (!out_events || !out_count) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    for (i = 0u; i < g_ach_mgr_pending_cnt; ++i) {
        g_ach_mgr_last[i] = g_ach_mgr_pending[i];
    }
    g_ach_mgr_last_cnt = g_ach_mgr_pending_cnt;
    g_ach_mgr_pending_cnt = 0u;
    *out_count = (size_t)g_ach_mgr_last_cnt;
    *out_events = g_ach_mgr_last_cnt > 0u ? g_ach_mgr_last : 0;
    xs_unlock();
    return kXsHrOk;
}

int32_t XblAchievementsManagerGetAchievement(uint64_t xbox_user_id, const char* achievement_id, void** out_result) {
    KraitXblAchMgrResult* res;
    (void)xbox_user_id;
    if (!achievement_id || !out_result) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    res = xs_ach_mgr_snapshot_locked(achievement_id, -1);
    xs_unlock();
    if (!res) {
        return (int32_t)0x8007000Eu;
    }
    *out_result = res;
    return kXsHrOk;
}

int32_t XblAchievementsManagerGetAchievements(uint64_t xbox_user_id, uint32_t sort_field, uint32_t sort_order,
                                              void** out_result) {
    KraitXblAchMgrResult* res;
    (void)xbox_user_id;
    (void)sort_field;
    (void)sort_order;
    if (!out_result) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    res = xs_ach_mgr_snapshot_locked(0, -1);
    xs_unlock();
    if (!res) {
        return (int32_t)0x8007000Eu;
    }
    *out_result = res;
    return kXsHrOk;
}

int32_t XblAchievementsManagerGetAchievementsByState(uint64_t xbox_user_id, uint32_t sort_field, uint32_t sort_order,
                                                     uint32_t state, void** out_result) {
    KraitXblAchMgrResult* res;
    (void)xbox_user_id;
    (void)sort_field;
    (void)sort_order;
    if (!out_result) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    res = xs_ach_mgr_snapshot_locked(0, (int32_t)state);
    xs_unlock();
    if (!res) {
        return (int32_t)0x8007000Eu;
    }
    *out_result = res;
    return kXsHrOk;
}

int32_t XblAchievementsManagerUpdateAchievement(uint64_t xbox_user_id, const char* achievement_id,
                                                uint8_t percent_complete) {
    char msg[192];
    size_t pos = 0u;
    uint32_t pct = percent_complete > 100u ? 100u : (uint32_t)percent_complete;
    uint64_t uid = xbox_user_id != 0u ? xbox_user_id : xs_resolve_xuid();
    if (!achievement_id) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    if (!g_xbl_ach_loaded) {
        xs_load_ach_tsv_locked();
    }
    xs_upsert_ach_mem(achievement_id, pct);
    xs_save_ach_tsv_locked();
    xs_ach_mgr_push_event(pct >= 100u ? 2u : 1u, uid);
    xs_unlock();
    msg[0] = '\0';
    xs_append_str(msg, sizeof(msg), &pos, "ACH_UPDATE|");
    xs_append_str(msg, sizeof(msg), &pos, achievement_id);
    xs_append_str(msg, sizeof(msg), &pos, "|");
    xs_append_u32(msg, sizeof(msg), &pos, pct);
    xs_append_str(msg, sizeof(msg), &pos, "\n");
    xs_append_spool(msg);
    return kXsHrOk;
}

int32_t XblAchievementsManagerResultGetAchievements(void* result, const KraitXblAchievementRecord** out_achievements,
                                                    size_t* out_count) {
    KraitXblAchMgrResult* res = (KraitXblAchMgrResult*)result;
    if (!res || !out_count) {
        return kXsHrInvalidArg;
    }
    *out_count = (size_t)res->count;
    if (out_achievements) {
        *out_achievements = res->count > 0u ? res->records : 0;
    }
    return kXsHrOk;
}

int32_t XblAchievementsManagerResultDuplicateHandle(void* result, void** out_dup) {
    KraitXblAchMgrResult* res = (KraitXblAchMgrResult*)result;
    if (!res || !out_dup) {
        return kXsHrInvalidArg;
    }
    __atomic_fetch_add(&res->ref_count, 1u, __ATOMIC_ACQ_REL);
    *out_dup = res;
    return kXsHrOk;
}

void XblAchievementsManagerResultCloseHandle(void* result) {
    KraitXblAchMgrResult* res = (KraitXblAchMgrResult*)result;
    if (!res) {
        return;
    }
    if (__atomic_sub_fetch(&res->ref_count, 1u, __ATOMIC_ACQ_REL) == 0u) {
        HeapFree(GetProcessHeap(), 0u, res);
    }
}

int32_t XblNotificationSubscribeToNotificationsAsync(void* context, const char* registration_token,
                                                     const char* channel_uri, KraitXblAsyncBlock* async) {
    (void)registration_token;
    (void)channel_uri;
    if (!context || !async) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    g_notif_subscribed = 1u;
    xs_unlock();
    xs_complete_async(async, kXsHrOk, 0);
    return kXsHrOk;
}

int32_t XblNotificationUnsubscribeFromNotificationsAsync(void* context, KraitXblAsyncBlock* async) {
    if (!context || !async) {
        return kXsHrInvalidArg;
    }
    xs_lock();
    g_notif_subscribed = 0u;
    xs_unlock();
    xs_complete_async(async, kXsHrOk, 0);
    return kXsHrOk;
}
