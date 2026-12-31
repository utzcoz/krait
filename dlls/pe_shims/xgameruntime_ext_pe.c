// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

int _fltused = 0;

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, size_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* ptr);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void* CreateFileA(const char* name, uint32_t access, uint32_t share, void* sec, uint32_t disp, uint32_t flags,
                         void* tmpl);
extern int32_t GetFileSizeEx(void* file, int64_t* size);
extern int32_t ReadFile(void* file, void* buf, uint32_t len, uint32_t* read_bytes, void* overlapped);
extern int32_t CloseHandle(void* handle);
extern int32_t CreateDirectoryA(const char* path, void* security_attrs);
extern void* FindFirstFileA(const char* pattern, void* find_data);
extern int32_t FindNextFileA(void* handle, void* find_data);
extern int32_t FindClose(void* handle);
extern void OutputDebugStringA(const char* msg);
extern uint64_t GetTickCount64(void);
extern void Sleep(uint32_t ms);
extern uint32_t TlsAlloc(void);
extern void* TlsGetValue(uint32_t index);
extern int32_t TlsSetValue(uint32_t index, void* value);

typedef struct KraitAsyncBlock {
    void* queue;
    void* context;
    void (*callback)(struct KraitAsyncBlock* async);
    uint8_t internal[32];
} KraitAsyncBlock;

typedef struct KraitXVersionExt {
    uint16_t major;
    uint16_t minor;
    uint16_t build;
    uint16_t revision;
} KraitXVersionExt;

typedef struct KraitXSystemRuntimeInfo {
    KraitXVersionExt runtime_version;
    KraitXVersionExt available_version;
} KraitXSystemRuntimeInfo;

typedef struct KraitXPackageInstallationProgress {
    uint64_t total_bytes;
    uint64_t installed_bytes;
    uint64_t launch_bytes;
    uint8_t launchable;
    uint8_t completed;
    uint8_t reserved[6];
} KraitXPackageInstallationProgress;

typedef struct KraitXNetworkingSecurityInformation {
    uint32_t enabled_http_security_protocol_flags;
    uint32_t pad;
    size_t thumbprint_count;
    void* thumbprints;
} KraitXNetworkingSecurityInformation;

typedef struct KraitXAppCaptureLocalResult {
    void* clip_handle;
    size_t file_size_in_bytes;
    uint16_t clip_start_timestamp[8];
    uint64_t duration_in_ms;
    uint32_t width;
    uint32_t height;
    uint32_t encoding;
    uint32_t color_format;
} KraitXAppCaptureLocalResult;

typedef struct KraitXNetworkingStatisticsBuffer {
    uint64_t values[5];
} KraitXNetworkingStatisticsBuffer;

typedef struct KraitXGameUiWebAuthResultData {
    int32_t response_status;
    uint32_t pad;
    size_t completion_uri_size;
    const char* completion_uri;
} KraitXGameUiWebAuthResultData;

_Static_assert(sizeof(KraitXVersionExt) == 8, "KraitXVersionExt must be 8 bytes");
_Static_assert(sizeof(KraitXSystemRuntimeInfo) == 16, "KraitXSystemRuntimeInfo must be 16 bytes");
_Static_assert(sizeof(KraitXPackageInstallationProgress) == 32, "KraitXPackageInstallationProgress must be 32 bytes");
_Static_assert(sizeof(KraitXNetworkingSecurityInformation) == 24,
               "KraitXNetworkingSecurityInformation must be 24 bytes");
_Static_assert(sizeof(KraitXAppCaptureLocalResult) == 56, "KraitXAppCaptureLocalResult must be 56 bytes");
_Static_assert(sizeof(KraitXNetworkingStatisticsBuffer) == 40, "KraitXNetworkingStatisticsBuffer must be 40 bytes");
_Static_assert(sizeof(KraitXGameUiWebAuthResultData) == 24, "KraitXGameUiWebAuthResultData must be 24 bytes");

extern void XAsyncComplete(KraitAsyncBlock* async, int32_t result, size_t result_size);
extern int32_t XAsyncGetStatus(KraitAsyncBlock* async, uint8_t wait);
extern void krait_append_event_spool(const char* line);
extern int32_t XUserAddResult(KraitAsyncBlock* async, void** new_user);
extern int32_t XGameSaveGetRemainingQuota(void* provider, int64_t* remaining);
extern int64_t krait_gs_remaining_quota_bytes(void);
extern int32_t XTaskQueueSubmitCallback(void* queue, uint32_t port, void* context,
                                        void (*callback)(void* context, uint8_t canceled));
extern void XStoreCloseContext(void* context);
extern int32_t XGameGetXboxTitleId(uint32_t* title_id);
extern int32_t XGameRuntimeInitialize(void);
extern int32_t XUserFindForDevice(const uint8_t* device_id, void** out_user);

typedef struct KraitXGameRuntimeOptions {
    uint32_t options;
    uint32_t pad;
    const char* game_config_source;
} KraitXGameRuntimeOptions;

typedef struct KraitXPackageDetails {
    const char* package_identifier;
    KraitXVersionExt version;
    uint32_t kind;
    uint32_t pad0;
    const char* display_name;
    const char* description;
    const char* publisher;
    const char* store_id;
    uint8_t installing;
    uint8_t pad1[7];
    uint32_t index;
    uint32_t count;
} KraitXPackageDetails;

typedef uint8_t (*KraitXPackageEnumCb)(void* context, const KraitXPackageDetails* details);

_Static_assert(sizeof(KraitXGameRuntimeOptions) == 16, "KraitXGameRuntimeOptions must be 16 bytes");

static const int32_t kExtHrOk = 0;
static const int32_t kExtHrInvalidArg = (int32_t)0x80070057u;
static const int32_t kExtHrOutOfMemory = (int32_t)0x8007000Eu;
static const int32_t kExtHrNotFound = (int32_t)0x80070002u;
static const int32_t kExtHrInsufficientBuffer = (int32_t)0x8007007Au;
static const int32_t kExtHrCanceled = (int32_t)0x800704C7u;

static const uint32_t kExtMagicSpeech = 0x53504348u;
static const uint32_t kExtMagicStream = 0x5354524Du;
static const uint32_t kExtMagicQuery = 0x50515259u;
static const uint32_t kExtMagicMount = 0x4D4E5448u;
static const uint32_t kExtMagicMonitor = 0x4D4F4E48u;
static const uint32_t kExtMagicCapStream = 0x43415053u;
static const uint32_t kExtMagicTextEntry = 0x54455854u;

static uint64_t g_ext_next_token = 0x2000u;
static uint32_t g_ext_next_hyp = 1u;
static uint32_t g_ext_cc_enabled = 0u;
static uint32_t g_ext_streaming_init = 0u;
static uint32_t g_ext_capture_enabled = 1u;
static uint32_t g_ext_thread_ts = 0u;
static uint32_t g_ext_ts_tls = 0xFFFFFFFFu;
static uint32_t g_ext_full_dl_bw = 0u;
static char g_ext_game_dir_override[384];
static char g_ext_last_mount_pkg[256];

static void ext_zero(void* dst, size_t n);
static void ext_copy(void* dst, const void* src, size_t n);
static size_t ext_strlen(const char* s);
static int32_t ext_copy_str(char* dst, size_t dst_size, const char* src, size_t* used);
static void ext_get_storage_dir(const char* env_name, const char* fallback, char* out, size_t out_sz);

static int32_t ext_ascii_eq_ci(const char* a, const char* b) {
    if (!a || !b) {
        return 0;
    }
    while (*a && *b) {
        char ca = *a;
        char cb = *b;
        if (ca >= 'A' && ca <= 'Z') {
            ca = (char)(ca + ('a' - 'A'));
        }
        if (cb >= 'A' && cb <= 'Z') {
            cb = (char)(cb + ('a' - 'A'));
        }
        if (ca != cb) {
            return 0;
        }
        ++a;
        ++b;
    }
    return (*a == '\0' && *b == '\0') ? 1 : 0;
}

static const char* ext_strstr_c(const char* hay, const char* needle) {
    size_t nlen;
    size_t i;
    if (!hay || !needle) {
        return 0;
    }
    nlen = ext_strlen(needle);
    if (nlen == 0u) {
        return hay;
    }
    for (i = 0u; hay[i] != '\0'; ++i) {
        size_t j = 0u;
        while (j < nlen && hay[i + j] == needle[j]) {
            ++j;
        }
        if (j == nlen) {
            return hay + i;
        }
    }
    return 0;
}

static void ext_dlc_parse_config(const char* dir_path, const char* dir_name, char* pkg_id, size_t pkg_sz,
                                 char* store_id, size_t store_sz, char* disp_name, size_t disp_sz) {
    char cfg_path[448];
    char buf[2048];
    void* fh;
    uint32_t got = 0u;
    size_t pos = 0u;
    size_t i = 0u;
    ext_copy_str(pkg_id, pkg_sz, dir_name, 0);
    pos = ext_strlen(pkg_id);
    {
        const char* sfx = "_1.0.0.0_x64__krait";
        for (i = 0u; sfx[i] != '\0' && pos + 1u < pkg_sz; ++i) {
            pkg_id[pos++] = sfx[i];
        }
        if (pkg_sz > 0u) {
            pkg_id[pos] = '\0';
        }
    }
    ext_copy_str(store_id, store_sz, dir_name, 0);
    ext_copy_str(disp_name, disp_sz, dir_name, 0);
    pos = 0u;
    for (i = 0u; dir_path[i] != '\0' && pos + 1u < sizeof(cfg_path); ++i) {
        cfg_path[pos++] = dir_path[i];
    }
    {
        const char* rel = "\\MicrosoftGame.config";
        for (i = 0u; rel[i] != '\0' && pos + 1u < sizeof(cfg_path); ++i) {
            cfg_path[pos++] = rel[i];
        }
        cfg_path[pos] = '\0';
    }
    fh = CreateFileA(cfg_path, 0x80000000u, 1u, 0, 3u, 0x80u, 0);
    if (fh == (void*)(intptr_t)-1) {
        return;
    }
    if (ReadFile(fh, buf, (uint32_t)(sizeof(buf) - 1u), &got, 0) && got > 0u) {
        const char* p;
        buf[got] = '\0';
        p = ext_strstr_c(buf, "<Identity");
        if (p) {
            const char* n = ext_strstr_c(p, "Name=\"");
            const char* end_tag = ext_strstr_c(p, ">");
            if (n && (!end_tag || n < end_tag)) {
                char idbuf[160];
                size_t k = 0u;
                n += 6;
                while (n[k] != '\0' && n[k] != '"' && k + 1u < sizeof(idbuf)) {
                    idbuf[k] = n[k];
                    ++k;
                }
                idbuf[k] = '\0';
                if (k > 0u) {
                    const char* sfx = "_1.0.0.0_x64__krait";
                    ext_copy_str(pkg_id, pkg_sz, idbuf, 0);
                    pos = ext_strlen(pkg_id);
                    for (i = 0u; sfx[i] != '\0' && pos + 1u < pkg_sz; ++i) {
                        pkg_id[pos++] = sfx[i];
                    }
                    if (pkg_sz > 0u) {
                        pkg_id[pos] = '\0';
                    }
                }
            }
        }
        p = ext_strstr_c(buf, "<StoreId>");
        if (p) {
            size_t k = 0u;
            p += 9;
            while (p[k] != '\0' && p[k] != '<' && k + 1u < store_sz) {
                store_id[k] = p[k];
                ++k;
            }
            if (store_sz > 0u) {
                store_id[k] = '\0';
            }
        }
        p = ext_strstr_c(buf, "DefaultDisplayName=\"");
        if (p) {
            size_t k = 0u;
            p += 20;
            while (p[k] != '\0' && p[k] != '"' && k + 1u < disp_sz) {
                disp_name[k] = p[k];
                ++k;
            }
            if (disp_sz > 0u) {
                disp_name[k] = '\0';
            }
        }
    }
    CloseHandle(fh);
}

static void ext_resolve_game_dir(char* out, size_t out_sz) {
    if (g_ext_game_dir_override[0] != '\0') {
        ext_copy_str(out, out_sz, g_ext_game_dir_override, 0);
    } else {
        ext_get_storage_dir("KRAIT_GAME_DIR", "C:\\krait_game", out, out_sz);
    }
}

static void ext_join_path(char* out, size_t out_sz, const char* base, const char* leaf) {
    size_t pos = 0u;
    size_t i = 0u;
    if (out_sz == 0u) {
        return;
    }
    while (base[i] != '\0' && pos + 1u < out_sz) {
        out[pos++] = base[i++];
    }
    if (pos > 0u && out[pos - 1u] != '\\' && pos + 1u < out_sz) {
        out[pos++] = '\\';
    }
    i = 0u;
    while (leaf[i] != '\0' && pos + 1u < out_sz) {
        out[pos++] = leaf[i++];
    }
    out[pos] = '\0';
}

typedef struct ExtDlcEntry {
    char pkg_id[224];
    char store_id[96];
    char disp_name[160];
    char dir_name[160];
    char path[384];
} ExtDlcEntry;

static uint32_t ext_scan_dlc_root(const char* root, ExtDlcEntry* out, uint32_t max_out, uint32_t cur) {
    char pattern[416];
    uint8_t fd[592];
    void* fh;
    ext_join_path(pattern, sizeof(pattern), root, "*");
    fh = FindFirstFileA(pattern, fd);
    if (fh == (void*)(intptr_t)-1) {
        return cur;
    }
    do {
        uint32_t attrs = *(const uint32_t*)(const void*)fd;
        const char* name = (const char*)(fd + 44);
        if ((attrs & 0x10u) != 0u && name[0] != '\0' &&
            !(name[0] == '.' && (name[1] == '\0' || (name[1] == '.' && name[2] == '\0')))) {
            if (cur < max_out) {
                ExtDlcEntry* e = &out[cur];
                ext_copy_str(e->dir_name, sizeof(e->dir_name), name, 0);
                ext_join_path(e->path, sizeof(e->path), root, name);
                ext_dlc_parse_config(e->path, e->dir_name, e->pkg_id, sizeof(e->pkg_id), e->store_id,
                                     sizeof(e->store_id), e->disp_name, sizeof(e->disp_name));
                ++cur;
            }
        }
    } while (cur < max_out && FindNextFileA(fh, fd));
    FindClose(fh);
    return cur;
}

static uint32_t ext_discover_dlc(ExtDlcEntry* out, uint32_t max_out) {
    char env_dir[384];
    char game_dir[384];
    char dlc_sub[416];
    uint32_t count = 0u;
    if (GetEnvironmentVariableA("KRAIT_DLC_DIR", env_dir, (uint32_t)sizeof(env_dir)) > 0u) {
        ext_get_storage_dir("KRAIT_DLC_DIR", "", env_dir, sizeof(env_dir));
        if (env_dir[0] != '\0') {
            count = ext_scan_dlc_root(env_dir, out, max_out, count);
        }
    }
    ext_resolve_game_dir(game_dir, sizeof(game_dir));
    ext_join_path(dlc_sub, sizeof(dlc_sub), game_dir, "DLC");
    count = ext_scan_dlc_root(dlc_sub, out, max_out, count);
    return count;
}

uint32_t krait_ext_count_local_dlc(void) {
    ExtDlcEntry entries[16];
    return ext_discover_dlc(entries, 16u);
}

void krait_ext_fill_addon_licenses(uint32_t count, void* licenses) {
    ExtDlcEntry entries[16];
    uint32_t total;
    uint32_t n;
    uint32_t i;
    int64_t expiration = 0x7FFFFFFFFFFFFFFFLL;
    if (!licenses || count == 0u) {
        return;
    }
    total = ext_discover_dlc(entries, 16u);
    n = count < total ? count : total;
    for (i = 0u; i < n; ++i) {
        uint8_t* p = (uint8_t*)licenses + (size_t)i * 96u;
        ext_zero(p, 96u);
        ext_copy_str((char*)p, 18u, entries[i].store_id, 0);
        ext_copy_str((char*)(p + 18u), 64u, entries[i].dir_name, 0);
        p[82] = 1u;
        ext_copy(p + 88u, &expiration, sizeof(expiration));
    }
}
static int32_t g_ext_ts_tls_state = 0; /* 0=uninit, 1=initing, 2=ready */
static uint32_t g_ext_error_options = 0u;
static void* g_ext_error_callback = 0;

/* Minimal valid 1x1 RGBA PNG. */
static const uint8_t kExtMiniPng[67] = {
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00,
    0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
    0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
};

/* Minimal valid 16-bit mono 16kHz PCM RIFF/WAVE header + 16 silent samples (76 bytes). */
static const uint8_t kExtMiniWav[76] = {
    'R',  'I',  'F',  'F',  0x44, 0x00, 0x00, 0x00, 'W',  'A',  'V',  'E',  'f',  'm',  't',  ' ',  0x10, 0x00, 0x00,
    0x00, 0x01, 0x00, 0x01, 0x00, 0x80, 0x3E, 0x00, 0x00, 0x00, 0x7D, 0x00, 0x00, 0x02, 0x00, 0x10, 0x00, 'd',  'a',
    't',  'a',  0x20, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
};

static void ext_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    for (size_t i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static void ext_copy(void* dst, const void* src, size_t n) {
    uint8_t* d = (uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    size_t i = 0u;
    if (!d || !s || n == 0u) {
        return;
    }
    while (i + sizeof(uint64_t) <= n) {
        uint64_t word;
        __builtin_memcpy(&word, s + i, sizeof(word));
        __builtin_memcpy(d + i, &word, sizeof(word));
        i += sizeof(uint64_t);
    }
    while (i < n) {
        d[i] = s[i];
        ++i;
    }
}

static size_t ext_strlen(const char* s) {
    size_t n = 0u;
    if (!s) {
        return 0u;
    }
    while (s[n] != '\0') {
        ++n;
    }
    return n;
}

static int32_t ext_copy_str(char* dst, size_t dst_size, const char* src, size_t* used) {
    size_t len = ext_strlen(src);
    if (used) {
        *used = len + 1u;
    }
    if (!dst || dst_size == 0u) {
        return kExtHrInvalidArg;
    }
    if (len + 1u > dst_size) {
        return kExtHrInsufficientBuffer;
    }
    ext_copy(dst, src, len + 1u);
    return kExtHrOk;
}

static int32_t ext_copy_wstr(uint16_t* dst, size_t dst_chars, const char* ascii_src, size_t* used) {
    size_t len = ext_strlen(ascii_src);
    if (used) {
        *used = len + 1u;
    }
    if (!dst || dst_chars == 0u) {
        return kExtHrInvalidArg;
    }
    if (len + 1u > dst_chars) {
        return kExtHrInsufficientBuffer;
    }
    for (size_t i = 0u; i < len; ++i) {
        dst[i] = (uint16_t)(uint8_t)ascii_src[i];
    }
    dst[len] = 0u;
    return kExtHrOk;
}

static void* ext_alloc(size_t bytes) {
    void* heap = GetProcessHeap();
    void* p;
    if (!heap) {
        return 0;
    }
    p = HeapAlloc(heap, 8u /* HEAP_ZERO_MEMORY */, bytes ? bytes : 1u);
    return p;
}

static void ext_free(void* p) {
    void* heap = GetProcessHeap();
    if (heap && p) {
        HeapFree(heap, 0u, p);
    }
}

static uint64_t ext_alloc_token(void) {
    return __atomic_fetch_add(&g_ext_next_token, 1u, __ATOMIC_RELAXED);
}

static void ext_mkdir_recursive(const char* path) {
    char tmp[384];
    size_t i = 0u;
    if (!path || path[0] == '\0') {
        return;
    }
    while (path[i] != '\0' && i + 1u < sizeof(tmp)) {
        tmp[i] = path[i];
        if (tmp[i] == '\\' && i > 2u) {
            tmp[i] = '\0';
            CreateDirectoryA(tmp, 0);
            tmp[i] = '\\';
        }
        ++i;
    }
    tmp[i] = '\0';
    CreateDirectoryA(tmp, 0);
}

static void ext_get_storage_dir(const char* env_name, const char* fallback, char* out, size_t out_sz) {
    char raw[384];
    uint32_t n = GetEnvironmentVariableA(env_name, raw, (uint32_t)sizeof(raw));
    if (n == 0u || n >= (uint32_t)sizeof(raw)) {
        ext_copy_str(out, out_sz, fallback, 0);
    } else if (raw[0] == '/') {
        size_t i = 0u;
        size_t pos = 0u;
        if (out_sz > 2u) {
            out[pos++] = 'Z';
            out[pos++] = ':';
        }
        while (raw[i] != '\0' && pos + 1u < out_sz) {
            out[pos++] = (raw[i] == '/') ? '\\' : raw[i];
            ++i;
        }
        if (out_sz > 0u) {
            out[pos] = '\0';
        }
    } else {
        ext_copy_str(out, out_sz, raw, 0);
    }
    ext_mkdir_recursive(out);
}

/* ============================================================================
 * XAppBroadcast (5)
 * ============================================================================ */

int32_t XAppBroadcastGetStatus(void* user, uint32_t* status) {
    (void)user;
    if (!status) {
        return kExtHrInvalidArg;
    }
    *status = 0u;
    return kExtHrOk;
}

uint8_t XAppBroadcastIsAppBroadcasting(void) {
    return 0u;
}

int32_t XAppBroadcastRegisterIsAppBroadcastingChanged(void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)queue;
    (void)ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

int32_t XAppBroadcastShowUI(void* user) {
    (void)user;
    return kExtHrOk;
}

uint8_t XAppBroadcastUnregisterIsAppBroadcastingChanged(uint64_t token, uint8_t wait) {
    (void)wait;
    return token != 0u ? 1u : 0u;
}

/* ============================================================================
 * XAppCapture (23)
 * ============================================================================ */

typedef struct ExtCapStream {
    uint32_t magic;
    uint64_t offset;
} ExtCapStream;

int32_t XAppCaptureCloseLocalStream(void* handle) {
    ExtCapStream* s = (ExtCapStream*)handle;
    if (!s || s->magic != kExtMagicCapStream) {
        return kExtHrInvalidArg;
    }
    s->magic = 0u;
    ext_free(s);
    return kExtHrOk;
}

int32_t XAppCaptureCloseScreenshotStream(void* handle) {
    return XAppCaptureCloseLocalStream(handle);
}

int32_t XAppCaptureDisableRecord(void) {
    g_ext_capture_enabled = 0u;
    return kExtHrOk;
}

int32_t XAppCaptureEnableRecord(void) {
    g_ext_capture_enabled = 1u;
    return kExtHrOk;
}

int32_t XAppCaptureGetVideoCaptureSettings(void* settings) {
    if (!settings) {
        return kExtHrInvalidArg;
    }
    ext_zero(settings, 24u);
    return kExtHrOk;
}

int32_t XAppCaptureMetadataAddDoubleEvent(const char* name, double value, uint32_t type) {
    (void)name;
    (void)value;
    (void)type;
    return kExtHrOk;
}

int32_t XAppCaptureMetadataAddInt32Event(const char* name, int32_t value, uint32_t type) {
    (void)name;
    (void)value;
    (void)type;
    return kExtHrOk;
}

int32_t XAppCaptureMetadataAddStringEvent(const char* name, const char* value, uint32_t type) {
    (void)name;
    (void)value;
    (void)type;
    return kExtHrOk;
}

int32_t XAppCaptureMetadataRemainingStorageBytesAvailable(uint64_t* value) {
    if (!value) {
        return kExtHrInvalidArg;
    }
    *value = 1024u * 1024u;
    return kExtHrOk;
}

int32_t XAppCaptureMetadataStartDoubleState(const char* name, double value, uint32_t type) {
    (void)name;
    (void)value;
    (void)type;
    return kExtHrOk;
}

int32_t XAppCaptureMetadataStartInt32State(const char* name, int32_t value, uint32_t type) {
    (void)name;
    (void)value;
    (void)type;
    return kExtHrOk;
}

int32_t XAppCaptureMetadataStartStringState(const char* name, const char* value, uint32_t type) {
    (void)name;
    (void)value;
    (void)type;
    return kExtHrOk;
}

int32_t XAppCaptureMetadataStopAllStates(void) {
    return kExtHrOk;
}

int32_t XAppCaptureMetadataStopState(const char* name) {
    (void)name;
    return kExtHrOk;
}

int32_t XAppCaptureOpenScreenshotStream(const char* local_id, uint32_t type, void** handle, uint64_t* total_bytes) {
    ExtCapStream* s;
    (void)local_id;
    (void)type;
    if (!handle) {
        return kExtHrInvalidArg;
    }
    s = (ExtCapStream*)ext_alloc(sizeof(ExtCapStream));
    if (!s) {
        return kExtHrOutOfMemory;
    }
    s->magic = kExtMagicCapStream;
    s->offset = 0u;
    *handle = s;
    if (total_bytes) {
        *total_bytes = sizeof(kExtMiniPng);
    }
    return kExtHrOk;
}

int32_t XAppCaptureReadLocalStream(void* handle, size_t start_offset, uint32_t bytes_to_read, void* buffer,
                                   uint32_t* bytes_written) {
    ExtCapStream* s = (ExtCapStream*)handle;
    size_t avail = 0u;
    if (!s || s->magic != kExtMagicCapStream || !buffer) {
        return kExtHrInvalidArg;
    }
    if (start_offset < sizeof(kExtMiniPng)) {
        avail = sizeof(kExtMiniPng) - start_offset;
        if (avail > bytes_to_read) {
            avail = bytes_to_read;
        }
        ext_copy(buffer, kExtMiniPng + start_offset, avail);
    }
    s->offset = start_offset + avail;
    if (bytes_written) {
        *bytes_written = (uint32_t)avail;
    }
    return kExtHrOk;
}

int32_t XAppCaptureReadScreenshotStream(void* handle, uint64_t start_offset, uint32_t bytes_to_read, void* buffer,
                                        uint32_t* bytes_written) {
    return XAppCaptureReadLocalStream(handle, (size_t)start_offset, bytes_to_read, buffer, bytes_written);
}

int32_t XAppCaptureRecordDiagnosticClip(int64_t start_time, uint32_t duration_ms, const char* file_prefix,
                                        void* result) {
    (void)start_time;
    (void)duration_ms;
    (void)file_prefix;
    if (result) {
        ext_zero(result, 256u);
    }
    return kExtHrOk;
}

int32_t XAppCaptureRecordTimespan(const int64_t* start_time, uint32_t duration_ms, void* result) {
    (void)start_time;
    (void)duration_ms;
    if (result) {
        ext_zero(result, sizeof(KraitXAppCaptureLocalResult));
    }
    return kExtHrOk;
}

int32_t XAppCaptureRegisterMetadataPurged(void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)queue;
    (void)ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

int32_t XAppCaptureTakeDiagnosticScreenshot(uint8_t gamescreen_only, uint32_t capture_flags,
                                            const char* filename_prefix, void* result) {
    (void)gamescreen_only;
    (void)capture_flags;
    (void)filename_prefix;
    if (result) {
        ext_zero(result, 256u);
    }
    return kExtHrOk;
}

int32_t XAppCaptureTakeScreenshot(void* user, char* local_id) {
    (void)user;
    if (local_id) {
        ext_copy_str(local_id, 64u, "krait-shot-0001", 0);
    }
    return kExtHrOk;
}

uint8_t XAppCaptureUnRegisterMetadataPurged(uint64_t token, uint8_t wait) {
    (void)wait;
    return token != 0u ? 1u : 0u;
}

/* ============================================================================
 * XClosedCaption (2) & XHighContrast (1)
 * ============================================================================ */

typedef struct KraitXClosedCaptionProperties {
    uint32_t background_color;
    uint32_t font_color;
    uint32_t window_color;
    uint32_t font_edge_attribute;
    uint32_t font_style;
    uint32_t font_scale_bits; /* IEEE-754 float font_scale */
    uint8_t enabled;
    uint8_t pad[3];
} KraitXClosedCaptionProperties;
_Static_assert(sizeof(KraitXClosedCaptionProperties) == 28u, "XClosedCaptionProperties ABI size");

typedef struct KraitXDisplayHdrModeInfo {
    float min_tone_map_luminance;
    float max_tone_map_luminance;
    float max_full_frame_tone_map_luminance;
} KraitXDisplayHdrModeInfo;
_Static_assert(sizeof(KraitXDisplayHdrModeInfo) == 12u, "XDisplayHdrModeInfo ABI size");

typedef struct KraitXStoreConsumableResult {
    uint32_t quantity;
} KraitXStoreConsumableResult;
_Static_assert(sizeof(KraitXStoreConsumableResult) == 4u, "XStoreConsumableResult ABI size");

int32_t XClosedCaptionGetProperties(void* props) {
    KraitXClosedCaptionProperties* out = (KraitXClosedCaptionProperties*)props;
    if (!out) {
        return kExtHrInvalidArg;
    }
    ext_zero(out, sizeof(*out));
    out->font_scale_bits = 0x3F800000u; /* 1.0f */
    out->enabled = (uint8_t)(g_ext_cc_enabled != 0u ? 1u : 0u);
    return kExtHrOk;
}

int32_t XClosedCaptionSetEnabled(uint8_t enabled) {
    g_ext_cc_enabled = enabled ? 1u : 0u;
    return kExtHrOk;
}

int32_t XHighContrastGetMode(uint32_t* mode) {
    if (!mode) {
        return kExtHrInvalidArg;
    }
    *mode = 0u;
    return kExtHrOk;
}

/* ============================================================================
 * XDisplay (3) & XError (2)
 * ============================================================================ */

int32_t XDisplayAcquireTimeoutDeferral(void** handle) {
    if (!handle) {
        return kExtHrInvalidArg;
    }
    *handle = (void*)(uintptr_t)0x44535031u;
    return kExtHrOk;
}

void XDisplayCloseTimeoutDeferralHandle(void* handle) {
    (void)handle;
}

int32_t XDisplayTryEnableHdrMode(uint32_t* result, void* limits) {
    if (result) {
        *result = 0u; /* XDisplayHdrModeResult::Unknown/SDR */
    }
    if (limits) {
        ext_zero(limits, sizeof(KraitXDisplayHdrModeInfo));
    }
    return kExtHrOk;
}

void XErrorSetCallback(void* callback, void* context) {
    (void)context;
    g_ext_error_callback = callback;
}

void XErrorSetOptions(uint32_t options_debugger_present, uint32_t options_debugger_not_present) {
    (void)options_debugger_not_present;
    g_ext_error_options = options_debugger_present;
}

/* ============================================================================
 * XGameEvent (1), XGameInvite (2), XGameProtocol (2), XGameRuntime (1)
 * ============================================================================ */

int32_t XGameEventWrite(void* user, const char* name, const char* dimensions, const char* measurements) {
    (void)user;
    (void)name;
    (void)dimensions;
    (void)measurements;
    return kExtHrOk;
}

typedef void (*KraitInviteEventCb)(void* context, const char* invite_uri);
typedef void (*KraitProtocolActivationCb)(void* context, const char* protocol_uri);

typedef struct KraitCallbackEntry {
    uint64_t token;
    void* queue;
    void* ctx;
    void* cb;
    char uri[512];
} KraitCallbackEntry;

typedef struct KraitCallbackDispatch {
    void* cb;
    void* ctx;
    char uri[512];
} KraitCallbackDispatch;

#define kExtMaxCbEntries 16u
static volatile uint32_t g_ext_cb_lock = 0u;
static KraitCallbackEntry g_invite_cbs[kExtMaxCbEntries];
static KraitCallbackEntry g_invite_pending_cbs[kExtMaxCbEntries];
static KraitCallbackEntry g_protocol_cbs[kExtMaxCbEntries];

static void ext_cb_lock(void) {
    while (__atomic_exchange_n(&g_ext_cb_lock, 1u, __ATOMIC_ACQUIRE) != 0u) {
        Sleep(0u);
    }
}

static void ext_cb_unlock(void) {
    __atomic_store_n(&g_ext_cb_lock, 0u, __ATOMIC_RELEASE);
}

static void ext_fire_invite_trampoline(void* context, uint8_t canceled) {
    KraitCallbackDispatch* d = (KraitCallbackDispatch*)context;
    KraitInviteEventCb cb;
    void* ctx;
    char uri[512];
    size_t i;
    if (!d) {
        return;
    }
    cb = (KraitInviteEventCb)(uintptr_t)d->cb;
    ctx = d->ctx;
    for (i = 0u; i < sizeof(uri); ++i) {
        uri[i] = d->uri[i];
    }
    uri[sizeof(uri) - 1u] = '\0';
    ext_free(d);
    if (!canceled && cb) {
        cb(ctx, uri);
    }
}

static void ext_fire_protocol_trampoline(void* context, uint8_t canceled) {
    KraitCallbackDispatch* d = (KraitCallbackDispatch*)context;
    KraitProtocolActivationCb cb;
    void* ctx;
    char uri[512];
    size_t i;
    if (!d) {
        return;
    }
    cb = (KraitProtocolActivationCb)(uintptr_t)d->cb;
    ctx = d->ctx;
    for (i = 0u; i < sizeof(uri); ++i) {
        uri[i] = d->uri[i];
    }
    uri[sizeof(uri) - 1u] = '\0';
    ext_free(d);
    if (!canceled && cb) {
        cb(ctx, uri);
    }
}

static int32_t ext_register_uri_cb(KraitCallbackEntry* table, const char* env_name, void* queue, void* ctx, void* cb,
                                   uint64_t* token, void (*trampoline)(void*, uint8_t)) {
    uint32_t i;
    char uri_buf[512];
    uint32_t uri_len;
    int32_t found = 0;
    if (!token) {
        return kExtHrInvalidArg;
    }
    uri_len = cb ? GetEnvironmentVariableA(env_name, uri_buf, (uint32_t)sizeof(uri_buf)) : 0u;
    if (uri_len >= (uint32_t)sizeof(uri_buf)) {
        uri_len = 0u;
    }
    ext_cb_lock();
    for (i = 0u; i < kExtMaxCbEntries; ++i) {
        if (table[i].token == 0u) {
            uint64_t tok = ext_alloc_token();
            table[i].token = tok;
            table[i].queue = queue;
            table[i].ctx = ctx;
            table[i].cb = cb;
            table[i].uri[0] = '\0';
            if (uri_len > 0u) {
                size_t k;
                for (k = 0u; k <= (size_t)uri_len && k + 1u < sizeof(table[i].uri); ++k) {
                    table[i].uri[k] = uri_buf[k];
                }
                table[i].uri[sizeof(table[i].uri) - 1u] = '\0';
            }
            *token = tok;
            found = 1;
            break;
        }
    }
    ext_cb_unlock();
    if (!found) {
        return kExtHrOutOfMemory;
    }
    if (cb && uri_len > 0u) {
        KraitCallbackDispatch* d = (KraitCallbackDispatch*)ext_alloc(sizeof(KraitCallbackDispatch));
        if (d) {
            size_t k;
            d->cb = cb;
            d->ctx = ctx;
            for (k = 0u; k <= (size_t)uri_len && k + 1u < sizeof(d->uri); ++k) {
                d->uri[k] = uri_buf[k];
            }
            d->uri[sizeof(d->uri) - 1u] = '\0';
            if (queue) {
                if (XTaskQueueSubmitCallback(queue, 1u /* Completion */, d, trampoline) < 0) {
                    ext_free(d);
                }
            } else {
                trampoline(d, 0u);
            }
        }
    }
    return kExtHrOk;
}

static uint8_t ext_unregister_uri_cb(KraitCallbackEntry* table, uint64_t token) {
    uint32_t i;
    uint8_t removed = 0u;
    if (token == 0u) {
        return 0u;
    }
    ext_cb_lock();
    for (i = 0u; i < kExtMaxCbEntries; ++i) {
        if (table[i].token == token) {
            table[i].token = 0u;
            table[i].queue = 0;
            table[i].ctx = 0;
            table[i].cb = 0;
            table[i].uri[0] = '\0';
            removed = 1u;
            break;
        }
    }
    ext_cb_unlock();
    return removed;
}

int32_t XGameInviteRegisterForEvent(void* queue, void* ctx, void* cb, uint64_t* token) {
    return ext_register_uri_cb(g_invite_cbs, "KRAIT_INVITE_URI", queue, ctx, cb, token, ext_fire_invite_trampoline);
}

uint8_t XGameInviteUnregisterForEvent(uint64_t token, uint8_t wait) {
    (void)wait;
    return ext_unregister_uri_cb(g_invite_cbs, token);
}

int32_t XGameInviteRegisterForPendingEvent(void* queue, void* ctx, void* cb, uint64_t* token) {
    return ext_register_uri_cb(g_invite_pending_cbs, "KRAIT_INVITE_URI", queue, ctx, cb, token,
                               ext_fire_invite_trampoline);
}

uint8_t XGameInviteUnregisterForPendingEvent(uint64_t token, uint8_t wait) {
    (void)wait;
    return ext_unregister_uri_cb(g_invite_pending_cbs, token);
}

int32_t XGameProtocolRegisterForActivation(void* queue, void* ctx, void* cb, uint64_t* token) {
    return ext_register_uri_cb(g_protocol_cbs, "KRAIT_LAUNCH_URI", queue, ctx, cb, token, ext_fire_protocol_trampoline);
}

uint8_t XGameProtocolUnregisterForActivation(uint64_t token, uint8_t wait) {
    (void)wait;
    return ext_unregister_uri_cb(g_protocol_cbs, token);
}

uint8_t XGameRuntimeIsFeatureAvailable(uint32_t feature) {
    (void)feature;
    return 1u;
}

/* ============================================================================
 * XGameSaveFiles (3)
 * ============================================================================ */

int32_t XGameSaveFilesGetFolderWithUiAsync(void* user, const char* scid, KraitAsyncBlock* async) {
    char dir[260];
    (void)user;
    (void)scid;
    if (!async) {
        return kExtHrInvalidArg;
    }
    ext_get_storage_dir("KRAIT_SAVE_DIR", "D:\\saves", dir, sizeof(dir));
    XAsyncComplete(async, kExtHrOk, ext_strlen(dir) + 1u);
    return kExtHrOk;
}

int32_t XGameSaveFilesGetFolderWithUiResult(KraitAsyncBlock* async, size_t folder_size, char* folder) {
    char dir[260];
    (void)async;
    ext_get_storage_dir("KRAIT_SAVE_DIR", "D:\\saves", dir, sizeof(dir));
    return ext_copy_str(folder, folder_size, dir, 0);
}

int32_t XGameSaveFilesGetRemainingQuota(void* user, const char* scid, int64_t* remaining_bytes) {
    (void)user;
    (void)scid;
    if (!remaining_bytes) {
        return kExtHrInvalidArg;
    }
    *remaining_bytes = krait_gs_remaining_quota_bytes();
    return kExtHrOk;
}

/* ============================================================================
 * XGameStreaming (30)
 * ============================================================================ */

uint32_t XGameStreamingGetClientCount(void) {
    return 0u;
}

int32_t XGameStreamingGetClientIPAddress(uint64_t client, size_t size, char* ip) {
    (void)client;
    (void)size;
    if (ip && size > 0u) {
        ip[0] = '\0';
    }
    return kExtHrNotFound;
}

int32_t XGameStreamingGetClients(uint32_t count, uint64_t* clients, uint32_t* used) {
    (void)count;
    (void)clients;
    if (used) {
        *used = 0u;
    }
    return kExtHrOk;
}

uint32_t XGameStreamingGetConnectionState(uint64_t client) {
    (void)client;
    return 0u; /* Disconnected */
}

int32_t XGameStreamingGetDisplayDetails(uint64_t client, uint32_t max_supported_pixels, float widest_aspect,
                                        float tallest_aspect, void* details) {
    (void)client;
    (void)max_supported_pixels;
    (void)widest_aspect;
    (void)tallest_aspect;
    if (!details) {
        return kExtHrInvalidArg;
    }
    ext_zero(details, 32u);
    return kExtHrOk;
}

int32_t XGameStreamingGetLastFrameDisplayed(uint64_t client, uint64_t* token) {
    (void)client;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = 0u;
    return kExtHrOk;
}

int32_t XGameStreamingGetServerLocationName(size_t size, char* name) {
    return ext_copy_str(name, size, "local", 0);
}

size_t XGameStreamingGetServerLocationNameSize(void) {
    return 6u;
}

int32_t XGameStreamingGetSessionId(uint64_t client, size_t size, char* session_id) {
    (void)client;
    return ext_copy_str(session_id, size, "", 0);
}

int32_t XGameStreamingGetStreamAddedLatency(uint64_t client, uint32_t* avg_us, uint32_t* std_dev_us) {
    (void)client;
    if (avg_us) {
        *avg_us = 0u;
    }
    if (std_dev_us) {
        *std_dev_us = 0u;
    }
    return kExtHrOk;
}

int32_t XGameStreamingGetStreamPhysicalDimensions(uint64_t client, uint32_t* width_mm, uint32_t* height_mm) {
    (void)client;
    if (width_mm) {
        *width_mm = 0u;
    }
    if (height_mm) {
        *height_mm = 0u;
    }
    return kExtHrOk;
}

int32_t XGameStreamingGetTouchBundleVersion(uint64_t client, void* version, size_t name_size, char* name) {
    (void)client;
    if (version) {
        ext_zero(version, sizeof(KraitXVersionExt));
    }
    if (name && name_size > 0u) {
        name[0] = '\0';
    }
    return kExtHrOk;
}

size_t XGameStreamingGetTouchBundleVersionNameSize(uint64_t client) {
    (void)client;
    return 1u;
}

void XGameStreamingHideTouchControls(void) {}

void XGameStreamingHideTouchControlsOnClient(uint64_t client) {
    (void)client;
}

int32_t XGameStreamingInitialize(void) {
    g_ext_streaming_init = 1u;
    return kExtHrOk;
}

uint8_t XGameStreamingIsStreaming(void) {
    return 0u;
}

int32_t XGameStreamingIsTouchInputEnabled(uint64_t client, uint8_t* enabled) {
    (void)client;
    if (!enabled) {
        return kExtHrInvalidArg;
    }
    *enabled = 0u;
    return kExtHrOk;
}

int32_t XGameStreamingRegisterClientPropertiesChanged(uint64_t client, void* queue, void* ctx, void* cb,
                                                      uint64_t* token) {
    (void)client;
    (void)queue;
    (void)ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

int32_t XGameStreamingRegisterConnectionStateChanged(void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)queue;
    (void)ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

int32_t XGameStreamingSetResolution(uint32_t width, uint32_t height) {
    (void)width;
    (void)height;
    return kExtHrOk;
}

void XGameStreamingShowTouchControlLayout(const char* layout) {
    (void)layout;
}

void XGameStreamingShowTouchControlLayoutOnClient(uint64_t client, const char* layout) {
    (void)client;
    (void)layout;
}

int32_t XGameStreamingShowTouchControlsWithStateUpdate(const char* layout, uint32_t count, const void* ops) {
    (void)layout;
    (void)count;
    (void)ops;
    return kExtHrOk;
}

int32_t XGameStreamingShowTouchControlsWithStateUpdateOnClient(uint64_t client, const char* layout, uint32_t count,
                                                               const void* ops) {
    (void)client;
    (void)layout;
    (void)count;
    (void)ops;
    return kExtHrOk;
}

void XGameStreamingUninitialize(void) {
    g_ext_streaming_init = 0u;
}

uint8_t XGameStreamingUnregisterClientPropertiesChanged(uint64_t client, uint64_t token, uint8_t wait) {
    (void)client;
    (void)wait;
    return token != 0u ? 1u : 0u;
}

uint8_t XGameStreamingUnregisterConnectionStateChanged(uint64_t token, uint8_t wait) {
    (void)wait;
    return token != 0u ? 1u : 0u;
}

int32_t XGameStreamingUpdateTouchControlsState(uint32_t count, const void* ops) {
    (void)count;
    (void)ops;
    return kExtHrOk;
}

int32_t XGameStreamingUpdateTouchControlsStateOnClient(uint64_t client, uint32_t count, const void* ops) {
    (void)client;
    (void)count;
    (void)ops;
    return kExtHrOk;
}

/* ============================================================================
 * XGameUi (29)
 * ============================================================================ */

typedef struct ExtTextEntryHandle {
    uint32_t magic;
    char text[256];
    uint32_t cursor;
    uint32_t sel_start;
    uint32_t sel_len;
} ExtTextEntryHandle;

int32_t XGameUiSetNotificationPositionHint(uint32_t position) {
    (void)position;
    return kExtHrOk;
}

int32_t XGameUiShowAchievementsAsync(KraitAsyncBlock* async, void* user, uint32_t title_id) {
    (void)user;
    (void)title_id;
    if (!async) {
        return kExtHrInvalidArg;
    }
    krait_append_event_spool("ACH_SHOW_UI\n");
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XGameUiShowAchievementsResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XGameUiShowErrorDialogAsync(KraitAsyncBlock* async, int32_t error_code, const char* context) {
    (void)error_code;
    (void)context;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XGameUiShowErrorDialogResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XGameUiShowMessageDialogAsync(KraitAsyncBlock* async, const char* title, const char* content,
                                      const char* first_button, const char* second_button, const char* third_button,
                                      uint32_t default_button, uint32_t cancel_button) {
    (void)title;
    (void)content;
    (void)first_button;
    (void)second_button;
    (void)third_button;
    (void)default_button;
    (void)cancel_button;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, sizeof(uint32_t));
    return kExtHrOk;
}

int32_t XGameUiShowMessageDialogResult(KraitAsyncBlock* async, uint32_t* result_button) {
    (void)async;
    if (result_button) {
        *result_button = 0u;
    }
    return kExtHrOk;
}

int32_t XGameUiShowMultiplayerActivityGameInviteAsync(KraitAsyncBlock* async, void* user) {
    (void)user;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XGameUiShowMultiplayerActivityGameInviteResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XGameUiShowPlayerPickerAsync(KraitAsyncBlock* async, void* user, const char* prompt, uint32_t select_from_count,
                                     const uint64_t* select_from, uint32_t preselected_count,
                                     const uint64_t* preselected, uint32_t min_count, uint32_t max_count) {
    (void)user;
    (void)prompt;
    (void)select_from_count;
    (void)select_from;
    (void)preselected_count;
    (void)preselected;
    (void)min_count;
    (void)max_count;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XGameUiShowPlayerPickerResultCount(KraitAsyncBlock* async, uint32_t* count) {
    (void)async;
    if (count) {
        *count = 0u;
    }
    return kExtHrOk;
}

int32_t XGameUiShowPlayerPickerResult(KraitAsyncBlock* async, uint32_t count, uint64_t* players, uint32_t* used) {
    (void)async;
    (void)count;
    (void)players;
    if (used) {
        *used = 0u;
    }
    return kExtHrOk;
}

int32_t XGameUiShowPlayerProfileCardAsync(KraitAsyncBlock* async, void* user, uint64_t target_player) {
    (void)user;
    (void)target_player;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XGameUiShowPlayerProfileCardResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XGameUiShowSendGameInviteAsync(KraitAsyncBlock* async, void* user, const char* session_cfg,
                                       const char* template_name, const char* session_name,
                                       const char* activation_context, const char* custom_string) {
    (void)user;
    (void)session_cfg;
    (void)template_name;
    (void)session_name;
    (void)activation_context;
    (void)custom_string;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XGameUiShowSendGameInviteResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XGameUiShowTextEntryAsync(KraitAsyncBlock* async, const char* title, const char* description,
                                  const char* default_text, uint32_t input_scope, uint32_t max_length) {
    (void)title;
    (void)description;
    (void)default_text;
    (void)input_scope;
    (void)max_length;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrCanceled, 1u);
    return kExtHrOk;
}

int32_t XGameUiShowTextEntryResultSize(KraitAsyncBlock* async, uint32_t* size) {
    (void)async;
    if (size) {
        *size = 1u;
    }
    return kExtHrOk;
}

int32_t XGameUiShowTextEntryResult(KraitAsyncBlock* async, uint32_t size, char* buffer, uint32_t* used) {
    (void)async;
    if (buffer && size > 0u) {
        buffer[0] = '\0';
    }
    if (used) {
        *used = 1u;
    }
    return kExtHrCanceled;
}

int32_t XGameUiShowWebAuthenticationAsync(KraitAsyncBlock* async, void* user, const char* request_uri,
                                          const char* completion_uri) {
    (void)user;
    (void)request_uri;
    (void)completion_uri;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrCanceled, 0u);
    return kExtHrOk;
}

int32_t XGameUiShowWebAuthenticationWithOptionsAsync(KraitAsyncBlock* async, void* user, const char* request_uri,
                                                     const char* completion_uri, uint32_t options) {
    (void)options;
    return XGameUiShowWebAuthenticationAsync(async, user, request_uri, completion_uri);
}

int32_t XGameUiShowWebAuthenticationResultSize(KraitAsyncBlock* async, size_t* size) {
    int32_t st;
    if (!async || !size) {
        return kExtHrInvalidArg;
    }
    st = XAsyncGetStatus(async, 0u);
    if (st < 0) {
        *size = 0u;
        return st;
    }
    *size = sizeof(KraitXGameUiWebAuthResultData);
    return kExtHrOk;
}

int32_t XGameUiShowWebAuthenticationResult(KraitAsyncBlock* async, size_t buf_size, void* buf, void** result,
                                           size_t* used) {
    int32_t st;
    if (!async) {
        return kExtHrInvalidArg;
    }
    st = XAsyncGetStatus(async, 0u);
    if (st < 0) {
        if (used) {
            *used = 0u;
        }
        if (result) {
            *result = 0;
        }
        return st;
    }
    if (used) {
        *used = sizeof(KraitXGameUiWebAuthResultData);
    }
    if (!buf || buf_size < sizeof(KraitXGameUiWebAuthResultData)) {
        if (result) {
            *result = 0;
        }
        return kExtHrInsufficientBuffer;
    }
    ext_zero(buf, sizeof(KraitXGameUiWebAuthResultData));
    if (result) {
        *result = buf;
    }
    return kExtHrOk;
}

int32_t XGameUiTextEntryOpen(const void* options, uint32_t max_length, const char* initial_text,
                             uint32_t cursor_position, void** handle) {
    ExtTextEntryHandle* h;
    (void)options;
    (void)max_length;
    if (!handle) {
        return kExtHrInvalidArg;
    }
    h = (ExtTextEntryHandle*)ext_alloc(sizeof(ExtTextEntryHandle));
    if (!h) {
        return kExtHrOutOfMemory;
    }
    h->magic = kExtMagicTextEntry;
    if (initial_text) {
        size_t len = ext_strlen(initial_text);
        if (len > sizeof(h->text) - 1u) {
            len = sizeof(h->text) - 1u;
        }
        ext_copy(h->text, initial_text, len);
        h->text[len] = '\0';
    }
    h->cursor = cursor_position;
    *handle = h;
    return kExtHrOk;
}

void XGameUiTextEntryClose(void* handle) {
    ExtTextEntryHandle* h = (ExtTextEntryHandle*)handle;
    if (h && h->magic == kExtMagicTextEntry) {
        h->magic = 0u;
        ext_free(h);
    }
}

int32_t XGameUiTextEntryGetExtents(void* handle, void* extents) {
    ExtTextEntryHandle* h = (ExtTextEntryHandle*)handle;
    if (!h || h->magic != kExtMagicTextEntry || !extents) {
        return kExtHrInvalidArg;
    }
    ext_zero(extents, 16u);
    return kExtHrOk;
}

int32_t XGameUiTextEntryGetState(void* handle, uint32_t* change_type, uint32_t* cursor_pos, uint32_t* sel_pos,
                                 uint32_t* sel_len, uint32_t buf_size, char* buf) {
    ExtTextEntryHandle* h = (ExtTextEntryHandle*)handle;
    if (!h || h->magic != kExtMagicTextEntry) {
        return kExtHrInvalidArg;
    }
    if (change_type) {
        *change_type = 0u;
    }
    if (cursor_pos) {
        *cursor_pos = h->cursor;
    }
    if (sel_pos) {
        *sel_pos = h->sel_start;
    }
    if (sel_len) {
        *sel_len = h->sel_len;
    }
    if (buf && buf_size > 0u) {
        ext_copy_str(buf, buf_size, h->text, 0);
    }
    return kExtHrOk;
}

int32_t XGameUiTextEntryUpdatePositionHint(void* handle, uint32_t position_hint) {
    (void)handle;
    (void)position_hint;
    return kExtHrOk;
}

int32_t XGameUiTextEntryUpdateVisibility(void* handle, uint32_t visibility_flags) {
    (void)handle;
    (void)visibility_flags;
    return kExtHrOk;
}

/* ============================================================================
 * XLaunch (3)
 * ============================================================================ */

void XLaunchNewGame(const char* exe_path, const char* args, void* default_user) {
    (void)exe_path;
    (void)args;
    (void)default_user;
}

int32_t XLaunchRestartOnCrash(const char* args, uint32_t reserved) {
    (void)args;
    (void)reserved;
    return kExtHrOk;
}

int32_t XLaunchUri(void* user, const char* uri) {
    (void)user;
    (void)uri;
    return kExtHrOk;
}

/* ============================================================================
 * XNetworking (14)
 * ============================================================================ */

int32_t XNetworkingQueryConfigurationSetting(uint32_t setting, uint64_t* value) {
    (void)setting;
    if (!value) {
        return kExtHrInvalidArg;
    }
    *value = 0u;
    return kExtHrOk;
}

int32_t XNetworkingQueryPreferredLocalUdpMultiplayerPort(uint16_t* port) {
    if (!port) {
        return kExtHrInvalidArg;
    }
    *port = 3074u;
    return kExtHrOk;
}

int32_t XNetworkingQueryPreferredLocalUdpMultiplayerPortAsync(KraitAsyncBlock* async) {
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, sizeof(uint16_t));
    return kExtHrOk;
}

int32_t XNetworkingQueryPreferredLocalUdpMultiplayerPortAsyncResult(KraitAsyncBlock* async, uint16_t* port) {
    (void)async;
    return XNetworkingQueryPreferredLocalUdpMultiplayerPort(port);
}

int32_t XNetworkingQuerySecurityInformationForUrlAsync(const char* url, KraitAsyncBlock* async) {
    (void)url;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, sizeof(KraitXNetworkingSecurityInformation));
    return kExtHrOk;
}

int32_t XNetworkingQuerySecurityInformationForUrlAsyncResultSize(KraitAsyncBlock* async, size_t* size) {
    (void)async;
    if (!size) {
        return kExtHrInvalidArg;
    }
    *size = sizeof(KraitXNetworkingSecurityInformation);
    return kExtHrOk;
}

int32_t XNetworkingQuerySecurityInformationForUrlAsyncResult(KraitAsyncBlock* async, size_t buf_size, size_t* used,
                                                             uint8_t* buf, void** info) {
    KraitXNetworkingSecurityInformation* sec;
    (void)async;
    if (used) {
        *used = sizeof(KraitXNetworkingSecurityInformation);
    }
    if (!buf || buf_size < sizeof(KraitXNetworkingSecurityInformation)) {
        return kExtHrInsufficientBuffer;
    }
    ext_zero(buf, sizeof(KraitXNetworkingSecurityInformation));
    sec = (KraitXNetworkingSecurityInformation*)buf;
    sec->enabled_http_security_protocol_flags = 0x00000800u; /* WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 */
    sec->thumbprint_count = 0u;
    sec->thumbprints = 0;
    if (info) {
        *info = buf;
    }
    return kExtHrOk;
}

int32_t XNetworkingQuerySecurityInformationForUrlUtf16Async(const uint16_t* url, KraitAsyncBlock* async) {
    (void)url;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, sizeof(KraitXNetworkingSecurityInformation));
    return kExtHrOk;
}

int32_t XNetworkingQuerySecurityInformationForUrlUtf16AsyncResultSize(KraitAsyncBlock* async, size_t* size) {
    return XNetworkingQuerySecurityInformationForUrlAsyncResultSize(async, size);
}

int32_t XNetworkingQuerySecurityInformationForUrlUtf16AsyncResult(KraitAsyncBlock* async, size_t buf_size, size_t* used,
                                                                  uint8_t* buf, void** info) {
    return XNetworkingQuerySecurityInformationForUrlAsyncResult(async, buf_size, used, buf, info);
}

int32_t XNetworkingQueryStatistics(uint32_t stat_type, void* value) {
    (void)stat_type;
    if (!value) {
        return kExtHrInvalidArg;
    }
    ext_zero(value, sizeof(KraitXNetworkingStatisticsBuffer));
    return kExtHrOk;
}

int32_t XNetworkingRegisterPreferredLocalUdpMultiplayerPortChanged(void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)queue;
    (void)ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

uint8_t XNetworkingUnregisterPreferredLocalUdpMultiplayerPortChanged(uint64_t token, uint8_t wait) {
    (void)wait;
    return token != 0u ? 1u : 0u;
}

int32_t XNetworkingVerifyServerCertificate(void* sec_info, uint32_t cert_count, const void* certs) {
    (void)sec_info;
    (void)cert_count;
    (void)certs;
    return kExtHrOk;
}

/* ============================================================================
 * XPackage (28)
 * ============================================================================ */

typedef struct ExtMountHandle {
    uint32_t magic;
    char path[260];
} ExtMountHandle;

typedef struct ExtMonitorHandle {
    uint32_t magic;
    uint32_t complete;
} ExtMonitorHandle;

int32_t XPackageChangeChunkInstallOrder(const char* pkg_id, uint32_t chunk_count, const uint32_t* chunk_ids) {
    (void)pkg_id;
    (void)chunk_count;
    (void)chunk_ids;
    return kExtHrOk;
}

void XPackageCloseInstallationMonitorHandle(void* handle) {
    ExtMonitorHandle* m = (ExtMonitorHandle*)handle;
    if (m && m->magic == kExtMagicMonitor) {
        m->magic = 0u;
        ext_free(m);
    }
}

void XPackageCloseMountHandle(void* handle) {
    ExtMountHandle* m = (ExtMountHandle*)handle;
    if (m && m->magic == kExtMagicMount) {
        m->magic = 0u;
        ext_free(m);
    }
}

int32_t XPackageCreateInstallationMonitor(const char* pkg_id, uint32_t selector_count, const void* selectors,
                                          uint32_t min_interval_ms, void* queue, void** monitor) {
    ExtMonitorHandle* m;
    (void)pkg_id;
    (void)selector_count;
    (void)selectors;
    (void)min_interval_ms;
    (void)queue;
    if (!monitor) {
        return kExtHrInvalidArg;
    }
    m = (ExtMonitorHandle*)ext_alloc(sizeof(ExtMonitorHandle));
    if (!m) {
        return kExtHrOutOfMemory;
    }
    m->magic = kExtMagicMonitor;
    m->complete = 1u;
    *monitor = m;
    return kExtHrOk;
}

int32_t XPackageEnumerateChunkAvailability(const char* pkg_id, uint32_t type, uint32_t selector_count,
                                           const void* selectors, void* ctx, void* cb) {
    (void)pkg_id;
    (void)type;
    (void)selector_count;
    (void)selectors;
    (void)ctx;
    (void)cb;
    return kExtHrOk;
}

int32_t XPackageEnumerateFeatures(const char* pkg_id, void* ctx, void* cb) {
    (void)pkg_id;
    (void)ctx;
    (void)cb;
    return kExtHrOk;
}

int32_t XPackageEnumeratePackages(uint32_t kind, uint32_t scope, void* ctx, void* cb) {
    KraitXPackageEnumCb fn = (KraitXPackageEnumCb)cb;
    KraitXPackageDetails d;
    (void)scope;
    if (!fn) {
        return kExtHrOk;
    }
    ext_zero(&d, sizeof(d));
    d.version.major = 1u;
    d.publisher = "Krait";
    d.description = "";
    if (kind == 0u) {
        d.package_identifier = "Krait.LocalPackage_1.0.0.0_x64__krait";
        d.kind = 0u;
        d.display_name = "KraitLocalGame";
        d.store_id = "";
        d.index = 0u;
        d.count = 1u;
        (void)fn(ctx, &d);
    } else if (kind == 1u) {
        ExtDlcEntry entries[16];
        uint32_t total = ext_discover_dlc(entries, 16u);
        uint32_t i;
        for (i = 0u; i < total; ++i) {
            d.package_identifier = entries[i].pkg_id;
            d.kind = 1u;
            d.display_name = entries[i].disp_name;
            d.store_id = entries[i].store_id;
            d.index = i;
            d.count = total;
            if (fn(ctx, &d) == 0u) {
                break;
            }
        }
    }
    return kExtHrOk;
}

int32_t XPackageEstimateDownloadSize(const char* pkg_id, uint32_t selector_count, const void* selectors,
                                     uint64_t* download_size, uint8_t* should_present_user_confirmation) {
    (void)pkg_id;
    (void)selector_count;
    (void)selectors;
    if (download_size) {
        *download_size = 0u;
    }
    if (should_present_user_confirmation) {
        *should_present_user_confirmation = 0u;
    }
    return kExtHrOk;
}

int32_t XPackageFindChunkAvailability(const char* pkg_id, uint32_t selector_count, const void* selectors,
                                      uint32_t* availability) {
    (void)pkg_id;
    (void)selector_count;
    (void)selectors;
    if (availability) {
        *availability = 0u; /* Ready */
    }
    return kExtHrOk;
}

int32_t XPackageGetCurrentProcessPackageIdentifier(size_t buf_size, char* buf) {
    return ext_copy_str(buf, buf_size, "Krait.LocalPackage_1.0.0.0_x64__krait", 0);
}

void XPackageGetInstallationProgress(void* monitor, KraitXPackageInstallationProgress* progress) {
    (void)monitor;
    if (progress) {
        ext_zero(progress, sizeof(*progress));
        progress->total_bytes = 1048576u;
        progress->installed_bytes = 1048576u;
        progress->launch_bytes = 1048576u;
        progress->launchable = 1u;
        progress->completed = 1u;
    }
}

int32_t XPackageGetMountPath(void* mount_handle, size_t path_size, char* path) {
    ExtMountHandle* m = (ExtMountHandle*)mount_handle;
    if (!m || m->magic != kExtMagicMount) {
        return kExtHrInvalidArg;
    }
    return ext_copy_str(path, path_size, m->path, 0);
}

int32_t XPackageGetMountPathSize(void* mount_handle, size_t* path_size) {
    ExtMountHandle* m = (ExtMountHandle*)mount_handle;
    if (!m || m->magic != kExtMagicMount || !path_size) {
        return kExtHrInvalidArg;
    }
    *path_size = ext_strlen(m->path) + 1u;
    return kExtHrOk;
}

int32_t XPackageGetUserLocale(size_t buf_size, char* buf) {
    return ext_copy_str(buf, buf_size, "en-US", 0);
}

int32_t XPackageGetWriteStats(void* stats) {
    if (!stats) {
        return kExtHrInvalidArg;
    }
    ext_zero(stats, 32u);
    return kExtHrOk;
}

int32_t XPackageInstallChunks(const char* pkg_id, uint32_t selector_count, const void* selectors,
                              uint32_t minimum_update_interval_ms, uint8_t suppress_user_confirmation, void* queue,
                              void** monitor) {
    (void)suppress_user_confirmation;
    return XPackageCreateInstallationMonitor(pkg_id, selector_count, selectors, minimum_update_interval_ms, queue,
                                             monitor);
}

int32_t XPackageInstallChunksAsync(const char* pkg_id, uint32_t selector_count, const void* selectors,
                                   uint32_t minimum_update_interval_ms, uint8_t suppress_user_confirmation,
                                   KraitAsyncBlock* async) {
    (void)pkg_id;
    (void)selector_count;
    (void)selectors;
    (void)minimum_update_interval_ms;
    (void)suppress_user_confirmation;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, sizeof(void*));
    return kExtHrOk;
}

int32_t XPackageInstallChunksResult(KraitAsyncBlock* async, void** monitor) {
    (void)async;
    return XPackageCreateInstallationMonitor(0, 0u, 0, 0u, 0, monitor);
}

uint8_t XPackageIsPackagedProcess(void) {
    return 1u;
}

int32_t XPackageMountWithUiAsync(const char* pkg_id, KraitAsyncBlock* async) {
    if (!async) {
        return kExtHrInvalidArg;
    }
    if (pkg_id && pkg_id[0] != '\0') {
        ext_copy_str(g_ext_last_mount_pkg, sizeof(g_ext_last_mount_pkg), pkg_id, 0);
    } else {
        g_ext_last_mount_pkg[0] = '\0';
    }
    XAsyncComplete(async, kExtHrOk, sizeof(void*));
    return kExtHrOk;
}

int32_t XPackageMountWithUiResult(KraitAsyncBlock* async, void** mount_handle) {
    ExtMountHandle* m;
    (void)async;
    if (!mount_handle) {
        return kExtHrInvalidArg;
    }
    m = (ExtMountHandle*)ext_alloc(sizeof(ExtMountHandle));
    if (!m) {
        return kExtHrOutOfMemory;
    }
    m->magic = kExtMagicMount;
    ext_resolve_game_dir(m->path, sizeof(m->path));
    if (g_ext_last_mount_pkg[0] != '\0') {
        ExtDlcEntry entries[16];
        uint32_t total = ext_discover_dlc(entries, 16u);
        uint32_t i;
        for (i = 0u; i < total; ++i) {
            if (ext_ascii_eq_ci(entries[i].pkg_id, g_ext_last_mount_pkg) ||
                ext_ascii_eq_ci(entries[i].store_id, g_ext_last_mount_pkg) ||
                ext_ascii_eq_ci(entries[i].dir_name, g_ext_last_mount_pkg)) {
                ext_copy_str(m->path, sizeof(m->path), entries[i].path, 0);
                break;
            }
        }
    }
    *mount_handle = m;
    return kExtHrOk;
}

int32_t XPackageRegisterInstallationProgressChanged(void* monitor, void* ctx, void* cb, uint64_t* token) {
    (void)monitor;
    (void)ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

int32_t XPackageRegisterPackageInstalled(void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)queue;
    (void)ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

int32_t XPackageUninstallChunks(const char* pkg_id, uint32_t selector_count, const void* selectors) {
    (void)pkg_id;
    (void)selector_count;
    (void)selectors;
    return kExtHrOk;
}

uint8_t XPackageUninstallPackage(const char* pkg_id) {
    (void)pkg_id;
    return 1u;
}

int32_t XPackageUninstallUWPInstance(const char* pkg_name) {
    (void)pkg_name;
    return kExtHrOk;
}

uint8_t XPackageUnregisterInstallationProgressChanged(void* monitor, uint64_t token, uint8_t wait) {
    (void)monitor;
    (void)wait;
    return token != 0u ? 1u : 0u;
}

uint8_t XPackageUnregisterPackageInstalled(uint64_t token, uint8_t wait) {
    (void)wait;
    return token != 0u ? 1u : 0u;
}

uint8_t XPackageUpdateInstallationMonitor(void* monitor) {
    ExtMonitorHandle* m = (ExtMonitorHandle*)monitor;
    return (m && m->magic == kExtMagicMonitor) ? 1u : 0u;
}

/* ============================================================================
 * XPersistentLocalStorage (5)
 * ============================================================================ */

int32_t XPersistentLocalStorageGetPath(size_t path_size, char* path, size_t* used) {
    char dir[260];
    ext_get_storage_dir("KRAIT_PLS_DIR", "C:\\krait_pls", dir, sizeof(dir));
    return ext_copy_str(path, path_size, dir, used);
}

int32_t XPersistentLocalStorageGetPathSize(size_t* path_size) {
    char dir[260];
    if (!path_size) {
        return kExtHrInvalidArg;
    }
    ext_get_storage_dir("KRAIT_PLS_DIR", "C:\\krait_pls", dir, sizeof(dir));
    *path_size = ext_strlen(dir) + 1u;
    return kExtHrOk;
}

int32_t XPersistentLocalStorageGetSpaceInfo(void* info) {
    uint64_t* fields = (uint64_t*)info;
    if (!info) {
        return kExtHrInvalidArg;
    }
    fields[0] = 1024ULL * 1024ULL * 1024ULL;
    fields[1] = 1024ULL * 1024ULL * 1024ULL;
    fields[2] = 0ULL;
    fields[3] = 1024ULL * 1024ULL * 1024ULL;
    return kExtHrOk;
}

int32_t XPersistentLocalStoragePromptUserForSpaceAsync(uint64_t requested_bytes, KraitAsyncBlock* async) {
    (void)requested_bytes;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XPersistentLocalStoragePromptUserForSpaceResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

/* ============================================================================
 * XSpeechSynthesizer (10)
 * ============================================================================ */

typedef struct ExtSpeechHandle {
    uint32_t magic;
} ExtSpeechHandle;

typedef struct ExtSpeechStream {
    uint32_t magic;
    size_t size;
} ExtSpeechStream;

int32_t XSpeechSynthesizerCreate(void** handle) {
    ExtSpeechHandle* h;
    if (!handle) {
        return kExtHrInvalidArg;
    }
    h = (ExtSpeechHandle*)ext_alloc(sizeof(ExtSpeechHandle));
    if (!h) {
        return kExtHrOutOfMemory;
    }
    h->magic = kExtMagicSpeech;
    *handle = h;
    return kExtHrOk;
}

int32_t XSpeechSynthesizerCloseHandle(void* handle) {
    ExtSpeechHandle* h = (ExtSpeechHandle*)handle;
    if (!h || h->magic != kExtMagicSpeech) {
        return kExtHrInvalidArg;
    }
    h->magic = 0u;
    ext_free(h);
    return kExtHrOk;
}

int32_t XSpeechSynthesizerCreateStreamFromText(void* synth, const char* text, void** stream) {
    ExtSpeechHandle* h = (ExtSpeechHandle*)synth;
    ExtSpeechStream* s;
    (void)text;
    if (!h || h->magic != kExtMagicSpeech || !stream) {
        return kExtHrInvalidArg;
    }
    s = (ExtSpeechStream*)ext_alloc(sizeof(ExtSpeechStream));
    if (!s) {
        return kExtHrOutOfMemory;
    }
    s->magic = kExtMagicStream;
    s->size = sizeof(kExtMiniWav);
    *stream = s;
    return kExtHrOk;
}

int32_t XSpeechSynthesizerCreateStreamFromSsml(void* synth, const char* ssml, void** stream) {
    return XSpeechSynthesizerCreateStreamFromText(synth, ssml, stream);
}

int32_t XSpeechSynthesizerGetStreamDataSize(void* stream, size_t* size) {
    ExtSpeechStream* s = (ExtSpeechStream*)stream;
    if (!s || s->magic != kExtMagicStream || !size) {
        return kExtHrInvalidArg;
    }
    *size = s->size;
    return kExtHrOk;
}

int32_t XSpeechSynthesizerGetStreamData(void* stream, size_t buffer_size, void* buffer, size_t* written) {
    ExtSpeechStream* s = (ExtSpeechStream*)stream;
    if (!s || s->magic != kExtMagicStream || !buffer) {
        return kExtHrInvalidArg;
    }
    if (buffer_size < s->size) {
        return kExtHrInsufficientBuffer;
    }
    ext_copy(buffer, kExtMiniWav, s->size);
    if (written) {
        *written = s->size;
    }
    return kExtHrOk;
}

int32_t XSpeechSynthesizerCloseStreamHandle(void* stream) {
    ExtSpeechStream* s = (ExtSpeechStream*)stream;
    if (!s || s->magic != kExtMagicStream) {
        return kExtHrInvalidArg;
    }
    s->magic = 0u;
    ext_free(s);
    return kExtHrOk;
}

int32_t XSpeechSynthesizerEnumerateInstalledVoices(void* ctx, void* cb) {
    (void)ctx;
    (void)cb;
    return kExtHrOk;
}

int32_t XSpeechSynthesizerSetCustomVoice(void* synth, const char* voice_id) {
    (void)synth;
    (void)voice_id;
    return kExtHrOk;
}

int32_t XSpeechSynthesizerSetDefaultVoice(void* synth) {
    (void)synth;
    return kExtHrOk;
}

/* ============================================================================
 * XSpeechToText (6)
 * ============================================================================ */

int32_t XSpeechToTextBeginHypothesisString(const char* speaker, const char* content, uint32_t format,
                                           uint32_t* hypothesis_id) {
    (void)speaker;
    (void)content;
    (void)format;
    if (!hypothesis_id) {
        return kExtHrInvalidArg;
    }
    *hypothesis_id = __atomic_fetch_add(&g_ext_next_hyp, 1u, __ATOMIC_RELAXED);
    return kExtHrOk;
}

int32_t XSpeechToTextCancelHypothesisString(uint32_t hypothesis_id) {
    (void)hypothesis_id;
    return kExtHrOk;
}

int32_t XSpeechToTextFinalizeHypothesisString(uint32_t hypothesis_id, const char* content) {
    (void)hypothesis_id;
    (void)content;
    return kExtHrOk;
}

int32_t XSpeechToTextSendString(const char* speaker, const char* content, uint32_t format) {
    (void)speaker;
    (void)content;
    (void)format;
    return kExtHrOk;
}

int32_t XSpeechToTextSetPositionHint(uint32_t position_hint) {
    (void)position_hint;
    return kExtHrOk;
}

int32_t XSpeechToTextUpdateHypothesisString(uint32_t hypothesis_id, const char* content) {
    (void)hypothesis_id;
    (void)content;
    return kExtHrOk;
}

/* ============================================================================
 * XStore (62)
 * ============================================================================ */

typedef struct ExtProductsQuery {
    uint32_t magic;
} ExtProductsQuery;

static int32_t ext_store_complete_ok(KraitAsyncBlock* async, size_t size) {
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, size);
    return kExtHrOk;
}

static int32_t ext_store_create_query_handle(void** out_query) {
    ExtProductsQuery* q;
    if (!out_query) {
        return kExtHrInvalidArg;
    }
    q = (ExtProductsQuery*)ext_alloc(sizeof(ExtProductsQuery));
    if (!q) {
        return kExtHrOutOfMemory;
    }
    q->magic = kExtMagicQuery;
    *out_query = q;
    return kExtHrOk;
}

int32_t XStoreAcquireLicenseForDurablesAsync(void* ctx, const char* store_id, KraitAsyncBlock* async) {
    (void)ctx;
    (void)store_id;
    return ext_store_complete_ok(async, sizeof(void*));
}

int32_t XStoreAcquireLicenseForDurablesResult(KraitAsyncBlock* async, void** handle) {
    (void)async;
    if (!handle) {
        return kExtHrInvalidArg;
    }
    *handle = (void*)(uintptr_t)0x4C494331u;
    return kExtHrOk;
}

int32_t XStoreCanAcquireLicenseForPackageAsync(void* ctx, const char* pkg_id, KraitAsyncBlock* async) {
    (void)ctx;
    (void)pkg_id;
    return ext_store_complete_ok(async, 20u);
}

int32_t XStoreCanAcquireLicenseForPackageResult(KraitAsyncBlock* async, void* result) {
    (void)async;
    if (result) {
        ext_zero(result, 20u);
        ((uint32_t*)result)[4] = 1u; /* status = Licensable */
    }
    return kExtHrOk;
}

int32_t XStoreCanAcquireLicenseForStoreIdAsync(void* ctx, const char* store_id, KraitAsyncBlock* async) {
    return XStoreCanAcquireLicenseForPackageAsync(ctx, store_id, async);
}

int32_t XStoreCanAcquireLicenseForStoreIdResult(KraitAsyncBlock* async, void* result) {
    return XStoreCanAcquireLicenseForPackageResult(async, result);
}

void XStoreCloseContextHandle(void* ctx) {
    XStoreCloseContext(ctx);
}

void XStoreCloseProductsQueryHandle(void* query_handle) {
    ExtProductsQuery* q = (ExtProductsQuery*)query_handle;
    if (q && q->magic == kExtMagicQuery) {
        q->magic = 0u;
        ext_free(q);
    }
}

int32_t XStoreDownloadAndInstallPackageUpdatesAsync(void* ctx, uint32_t count, const char** pkg_ids,
                                                    KraitAsyncBlock* async) {
    (void)ctx;
    (void)count;
    (void)pkg_ids;
    return ext_store_complete_ok(async, 0u);
}

int32_t XStoreDownloadAndInstallPackageUpdatesResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XStoreDownloadAndInstallPackagesAsync(void* ctx, uint32_t count, const char** store_ids,
                                              KraitAsyncBlock* async) {
    (void)ctx;
    (void)count;
    (void)store_ids;
    return ext_store_complete_ok(async, 0u);
}

int32_t XStoreDownloadAndInstallPackagesResultCount(KraitAsyncBlock* async, uint32_t* count) {
    (void)async;
    if (count) {
        *count = 0u;
    }
    return kExtHrOk;
}

int32_t XStoreDownloadAndInstallPackagesResult(KraitAsyncBlock* async, uint32_t count, char (*pkg_ids)[32]) {
    (void)async;
    (void)count;
    (void)pkg_ids;
    return kExtHrOk;
}

int32_t XStoreDownloadPackageUpdatesAsync(void* ctx, uint32_t count, const char** pkg_ids, KraitAsyncBlock* async) {
    (void)ctx;
    (void)count;
    (void)pkg_ids;
    return ext_store_complete_ok(async, 0u);
}

int32_t XStoreDownloadPackageUpdatesResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XStoreEnumerateProductsQuery(void* query_handle, void* ctx, void* cb) {
    ExtProductsQuery* q = (ExtProductsQuery*)query_handle;
    (void)ctx;
    (void)cb;
    if (!q || q->magic != kExtMagicQuery) {
        return kExtHrInvalidArg;
    }
    return kExtHrOk;
}

int32_t XStoreGetUserCollectionsIdAsync(void* ctx, const char* service_ticket, const char* publisher_user_id,
                                        KraitAsyncBlock* async) {
    (void)ctx;
    (void)service_ticket;
    (void)publisher_user_id;
    return ext_store_complete_ok(async, 16u);
}

int32_t XStoreGetUserCollectionsIdResultSize(KraitAsyncBlock* async, size_t* size) {
    (void)async;
    if (size) {
        *size = 16u;
    }
    return kExtHrOk;
}

int32_t XStoreGetUserCollectionsIdResult(KraitAsyncBlock* async, size_t size, char* value) {
    (void)async;
    return ext_copy_str(value, size, "offline-col-id", 0);
}

int32_t XStoreGetUserPurchaseIdAsync(void* ctx, const char* service_ticket, const char* publisher_user_id,
                                     KraitAsyncBlock* async) {
    (void)ctx;
    (void)service_ticket;
    (void)publisher_user_id;
    return ext_store_complete_ok(async, 16u);
}

int32_t XStoreGetUserPurchaseIdResultSize(KraitAsyncBlock* async, size_t* size) {
    (void)async;
    if (size) {
        *size = 16u;
    }
    return kExtHrOk;
}

int32_t XStoreGetUserPurchaseIdResult(KraitAsyncBlock* async, size_t size, char* value) {
    (void)async;
    return ext_copy_str(value, size, "offline-pur-id", 0);
}

uint8_t XStoreIsAvailabilityPurchasable(const void* availability) {
    (void)availability;
    return 0u;
}

uint8_t XStoreProductsQueryHasMorePages(void* query_handle) {
    (void)query_handle;
    return 0u;
}

int32_t XStoreProductsQueryNextPageAsync(void* query_handle, KraitAsyncBlock* async) {
    (void)query_handle;
    return ext_store_complete_ok(async, sizeof(void*));
}

int32_t XStoreProductsQueryNextPageResult(KraitAsyncBlock* async, void** query_handle) {
    (void)async;
    return ext_store_create_query_handle(query_handle);
}

int32_t XStoreQueryAddOnLicensesResultCount(KraitAsyncBlock* async, uint32_t* count) {
    (void)async;
    if (count) {
        *count = krait_ext_count_local_dlc();
    }
    return kExtHrOk;
}

int32_t XStoreQueryAssociatedProductsAsync(void* ctx, uint32_t product_kinds, uint8_t max_items_to_retrieve_per_page,
                                           KraitAsyncBlock* async) {
    (void)ctx;
    (void)product_kinds;
    (void)max_items_to_retrieve_per_page;
    return ext_store_complete_ok(async, sizeof(void*));
}

int32_t XStoreQueryAssociatedProductsResult(KraitAsyncBlock* async, void** query_handle) {
    (void)async;
    return ext_store_create_query_handle(query_handle);
}

int32_t XStoreQueryConsumableBalanceRemainingAsync(void* ctx, const char* store_id, KraitAsyncBlock* async) {
    (void)ctx;
    (void)store_id;
    return ext_store_complete_ok(async, sizeof(KraitXStoreConsumableResult));
}

int32_t XStoreQueryConsumableBalanceRemainingResult(KraitAsyncBlock* async, void* result) {
    (void)async;
    if (result) {
        ext_zero(result, sizeof(KraitXStoreConsumableResult));
    }
    return kExtHrOk;
}

int32_t XStoreQueryEntitledProductsAsync(void* ctx, uint32_t product_kinds, uint8_t max_items_to_retrieve_per_page,
                                         KraitAsyncBlock* async) {
    (void)ctx;
    (void)product_kinds;
    (void)max_items_to_retrieve_per_page;
    return ext_store_complete_ok(async, sizeof(void*));
}

int32_t XStoreQueryEntitledProductsResult(KraitAsyncBlock* async, void** query_handle) {
    (void)async;
    return ext_store_create_query_handle(query_handle);
}

int32_t XStoreQueryGameAndDlcPackageUpdatesAsync(void* ctx, KraitAsyncBlock* async) {
    (void)ctx;
    return ext_store_complete_ok(async, 0u);
}

int32_t XStoreQueryGameAndDlcPackageUpdatesResultCount(KraitAsyncBlock* async, uint32_t* count) {
    (void)async;
    if (count) {
        *count = 0u;
    }
    return kExtHrOk;
}

int32_t XStoreQueryGameAndDlcPackageUpdatesResult(KraitAsyncBlock* async, uint32_t count, void* updates) {
    (void)async;
    (void)count;
    (void)updates;
    return kExtHrOk;
}

int32_t XStoreQueryLicenseTokenAsync(void* ctx, const char** product_ids, size_t product_ids_count,
                                     const char* custom_developer_string, KraitAsyncBlock* async) {
    (void)ctx;
    (void)product_ids;
    (void)product_ids_count;
    (void)custom_developer_string;
    return ext_store_complete_ok(async, 16u);
}

int32_t XStoreQueryLicenseTokenResultSize(KraitAsyncBlock* async, size_t* size) {
    (void)async;
    if (size) {
        *size = 16u;
    }
    return kExtHrOk;
}

int32_t XStoreQueryLicenseTokenResult(KraitAsyncBlock* async, size_t size, char* value) {
    (void)async;
    return ext_copy_str(value, size, "offline-lic-tok", 0);
}

int32_t XStoreQueryPackageIdentifier(const char* store_id, size_t size, char* pkg_id) {
    (void)store_id;
    return ext_copy_str(pkg_id, size, "Krait.LocalPackage_1.0.0.0_x64__krait", 0);
}

int32_t XStoreQueryProductForCurrentGameAsync(void* ctx, KraitAsyncBlock* async) {
    (void)ctx;
    return ext_store_complete_ok(async, sizeof(void*));
}

int32_t XStoreQueryProductForCurrentGameResult(KraitAsyncBlock* async, void** query_handle) {
    (void)async;
    return ext_store_create_query_handle(query_handle);
}

int32_t XStoreQueryProductForPackageAsync(void* ctx, uint32_t product_kinds, const char* pkg_id,
                                          KraitAsyncBlock* async) {
    (void)ctx;
    (void)product_kinds;
    (void)pkg_id;
    return ext_store_complete_ok(async, sizeof(void*));
}

int32_t XStoreQueryProductForPackageResult(KraitAsyncBlock* async, void** query_handle) {
    (void)async;
    return ext_store_create_query_handle(query_handle);
}

int32_t XStoreQueryProductsAsync(void* ctx, uint32_t product_kinds, uint32_t store_ids_count, const char** store_ids,
                                 uint32_t action_filters_count, const char** action_filters, KraitAsyncBlock* async) {
    (void)ctx;
    (void)product_kinds;
    (void)store_ids_count;
    (void)store_ids;
    (void)action_filters_count;
    (void)action_filters;
    return ext_store_complete_ok(async, sizeof(void*));
}

int32_t XStoreQueryProductsResult(KraitAsyncBlock* async, void** query_handle) {
    (void)async;
    return ext_store_create_query_handle(query_handle);
}

int32_t XStoreRegisterGameLicenseChanged(void* ctx, void* queue, void* cb_ctx, void* cb, uint64_t* token) {
    (void)ctx;
    (void)queue;
    (void)cb_ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

int32_t XStoreRegisterPackageLicenseLost(void* license_handle, void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)license_handle;
    (void)queue;
    (void)ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

int32_t XStoreReportConsumableFulfillmentAsync(void* ctx, const char* store_id, uint32_t quantity,
                                               const void* tracking_id, KraitAsyncBlock* async) {
    (void)ctx;
    (void)store_id;
    (void)quantity;
    (void)tracking_id;
    return ext_store_complete_ok(async, sizeof(KraitXStoreConsumableResult));
}

int32_t XStoreReportConsumableFulfillmentResult(KraitAsyncBlock* async, void* result) {
    (void)async;
    if (result) {
        ext_zero(result, sizeof(KraitXStoreConsumableResult));
    }
    return kExtHrOk;
}

int32_t XStoreShowAssociatedProductsUIAsync(void* ctx, const char* store_id, uint32_t product_kinds,
                                            KraitAsyncBlock* async) {
    (void)ctx;
    (void)store_id;
    (void)product_kinds;
    return ext_store_complete_ok(async, 0u);
}

int32_t XStoreShowAssociatedProductsUIResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XStoreShowProductPageUIAsync(void* ctx, const char* store_id, KraitAsyncBlock* async) {
    (void)ctx;
    (void)store_id;
    return ext_store_complete_ok(async, 0u);
}

int32_t XStoreShowProductPageUIResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XStoreShowPurchaseUIAsync(void* ctx, const char* store_id, const char* name, const char* extended_json,
                                  KraitAsyncBlock* async) {
    (void)ctx;
    (void)store_id;
    (void)name;
    (void)extended_json;
    return ext_store_complete_ok(async, 0u);
}

int32_t XStoreShowPurchaseUIResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XStoreShowRateAndReviewUIAsync(void* ctx, KraitAsyncBlock* async) {
    (void)ctx;
    return ext_store_complete_ok(async, 4u);
}

int32_t XStoreShowRateAndReviewUIResult(KraitAsyncBlock* async, uint8_t* updated) {
    (void)async;
    if (updated) {
        *updated = 0u;
    }
    return kExtHrOk;
}

int32_t XStoreShowRedeemTokenUIAsync(void* ctx, const char* token, uint32_t count, const char** allowed_store_ids,
                                     uint8_t disallow_csv_redemption, KraitAsyncBlock* async) {
    (void)ctx;
    (void)token;
    (void)count;
    (void)allowed_store_ids;
    (void)disallow_csv_redemption;
    return ext_store_complete_ok(async, 0u);
}

int32_t XStoreShowRedeemTokenUIResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

uint8_t XStoreUnregisterGameLicenseChanged(void* ctx, uint64_t token, uint8_t wait) {
    (void)ctx;
    (void)wait;
    return token != 0u ? 1u : 0u;
}

uint8_t XStoreUnregisterPackageLicenseLost(void* license_handle, uint64_t token, uint8_t wait) {
    (void)license_handle;
    (void)wait;
    return token != 0u ? 1u : 0u;
}

/* ============================================================================
 * XSystem (5) & XThread (3)
 * ============================================================================ */

int32_t XSystemGetAppSpecificDeviceId(size_t size, char* buf, size_t* used) {
    return ext_copy_str(buf, size, "KRAIT-DEVICE-0001", used);
}

int32_t XSystemGetConsoleId(size_t size, char* buf, size_t* used) {
    return ext_copy_str(buf, size, "KRAIT-CONSOLE-0001", used);
}

KraitXSystemRuntimeInfo* XSystemGetRuntimeInfo(KraitXSystemRuntimeInfo* info_out) {
    if (!info_out) {
        return 0;
    }
    ext_zero(info_out, sizeof(*info_out));
    info_out->runtime_version.major = 10u;
    info_out->runtime_version.minor = 0u;
    info_out->runtime_version.build = 22621u;
    info_out->runtime_version.revision = 0u;
    info_out->available_version = info_out->runtime_version;
    return info_out;
}

int32_t XSystemHandleTrack(void* track_fn, void* ctx, uint64_t* token) {
    (void)track_fn;
    (void)ctx;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

uint8_t XSystemIsHandleValid(void* handle) {
    return handle != 0 ? 1u : 0u;
}

void XThreadAssertNotTimeSensitive(void) {}

static uint32_t ext_ts_tls_slot(void) {
    if (__atomic_load_n(&g_ext_ts_tls_state, __ATOMIC_ACQUIRE) != 2) {
        int32_t expected = 0;
        if (__atomic_compare_exchange_n(&g_ext_ts_tls_state, &expected, 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
            g_ext_ts_tls = TlsAlloc();
            __atomic_store_n(&g_ext_ts_tls_state, 2, __ATOMIC_RELEASE);
        } else {
            while (__atomic_load_n(&g_ext_ts_tls_state, __ATOMIC_ACQUIRE) == 1) {
                Sleep(0u);
            }
        }
    }
    return g_ext_ts_tls;
}

uint8_t XThreadIsTimeSensitive(void) {
    uint32_t slot = ext_ts_tls_slot();
    if (slot != 0xFFFFFFFFu) {
        return TlsGetValue(slot) != 0 ? 1u : 0u;
    }
    return __atomic_load_n(&g_ext_thread_ts, __ATOMIC_ACQUIRE) != 0u ? 1u : 0u;
}

int32_t XThreadSetTimeSensitive(uint8_t is_time_sensitive) {
    uint32_t slot = ext_ts_tls_slot();
    if (slot != 0xFFFFFFFFu) {
        TlsSetValue(slot, (void*)(uintptr_t)(is_time_sensitive ? 1u : 0u));
        return kExtHrOk;
    }
    __atomic_store_n(&g_ext_thread_ts, is_time_sensitive ? 1u : 0u, __ATOMIC_RELEASE);
    return kExtHrOk;
}

/* ============================================================================
 * XUser (26)
 * ============================================================================ */

int32_t XUserAddByIdWithUiAsync(uint64_t user_id, KraitAsyncBlock* async) {
    (void)user_id;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, sizeof(void*));
    return kExtHrOk;
}

int32_t XUserAddByIdWithUiResult(KraitAsyncBlock* async, void** new_user) {
    return XUserAddResult(async, new_user);
}

void XUserCloseSignOutDeferralHandle(void* handle) {
    (void)handle;
}

int32_t XUserCompare(void* user1, void* user2) {
    return user1 == user2 ? 0 : (user1 < user2 ? -1 : 1);
}

int32_t XUserFindControllerForUserWithUiAsync(void* user, KraitAsyncBlock* async) {
    (void)user;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 32u);
    return kExtHrOk;
}

int32_t XUserFindControllerForUserWithUiResult(KraitAsyncBlock* async, uint8_t* device_id) {
    (void)async;
    if (!device_id) {
        return kExtHrInvalidArg;
    }
    ext_zero(device_id, 32u);
    ext_copy(device_id, "KRAIT-GI", 8u);
    return kExtHrOk;
}

int32_t XUserFindForDevice(const uint8_t* device_id, void** handle) {
    (void)device_id;
    return XUserAddResult(0, handle);
}

int32_t XUserFindUserById(uint64_t user_id, void** handle) {
    (void)user_id;
    return XUserAddResult(0, handle);
}

int32_t XUserFindUserByLocalId(uint64_t local_id, void** handle) {
    (void)local_id;
    return XUserAddResult(0, handle);
}

int32_t XUserGetDefaultAudioEndpointUtf16(uint32_t role, uint32_t usage, size_t size, uint16_t* endpoint,
                                          size_t* used) {
    (void)role;
    (void)usage;
    return ext_copy_wstr(endpoint, size, "KraitDefaultAudio", used);
}

static uint8_t* g_gamerpic_bytes = 0;
static size_t g_gamerpic_len = 0u;
static int32_t g_gamerpic_state = 0; /* 0=uninit, 1=loading, 2=ready */

static void ext_load_gamerpic(const uint8_t** out_data, size_t* out_len) {
    static const uint32_t kExtGenericRead = 0x80000000u;
    static const uint32_t kExtFileShareRead = 0x00000001u;
    static const uint32_t kExtOpenExisting = 3u;
    static const uint32_t kExtFileAttrNormal = 0x00000080u;
    static const size_t kMaxGamerpicBytes = 2u * 1024u * 1024u;
    static void* const kExtInvalidHandle = (void*)(intptr_t)-1;

    if (__atomic_load_n(&g_gamerpic_state, __ATOMIC_ACQUIRE) != 2) {
        int32_t expected = 0;
        if (__atomic_compare_exchange_n(&g_gamerpic_state, &expected, 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
            char path[512];
            uint32_t n = GetEnvironmentVariableA("KRAIT_GAMERPIC_FILE", path, (uint32_t)sizeof(path));
            if (n > 0u && n < (uint32_t)sizeof(path)) {
                void* fh =
                    CreateFileA(path, kExtGenericRead, kExtFileShareRead, 0, kExtOpenExisting, kExtFileAttrNormal, 0);
                if (fh != kExtInvalidHandle) {
                    int64_t fsz = 0;
                    if (GetFileSizeEx(fh, &fsz) && fsz > 0 && (size_t)fsz <= kMaxGamerpicBytes) {
                        size_t total = (size_t)fsz;
                        uint8_t* buf = (uint8_t*)ext_alloc(total);
                        if (buf) {
                            size_t off = 0u;
                            int ok = 1;
                            while (off < total) {
                                uint32_t chunk = (total - off > 1048576u) ? 1048576u : (uint32_t)(total - off);
                                uint32_t got = 0u;
                                if (!ReadFile(fh, buf + off, chunk, &got, 0) || got == 0u) {
                                    ok = 0;
                                    break;
                                }
                                off += (size_t)got;
                            }
                            if (ok && off == total) {
                                g_gamerpic_bytes = buf;
                                g_gamerpic_len = total;
                            } else {
                                ext_free(buf);
                            }
                        }
                    }
                    CloseHandle(fh);
                }
            }
            __atomic_store_n(&g_gamerpic_state, 2, __ATOMIC_RELEASE);
        } else {
            while (__atomic_load_n(&g_gamerpic_state, __ATOMIC_ACQUIRE) == 1) {
                Sleep(0u);
            }
        }
    }

    if (g_gamerpic_bytes && g_gamerpic_len > 0u) {
        *out_data = g_gamerpic_bytes;
        *out_len = g_gamerpic_len;
    } else {
        *out_data = kExtMiniPng;
        *out_len = sizeof(kExtMiniPng);
    }
}

int32_t XUserGetGamerPictureAsync(void* user, uint32_t picture_size, KraitAsyncBlock* async) {
    const uint8_t* data;
    size_t len;
    (void)user;
    (void)picture_size;
    if (!async) {
        return kExtHrInvalidArg;
    }
    ext_load_gamerpic(&data, &len);
    XAsyncComplete(async, kExtHrOk, len);
    return kExtHrOk;
}

int32_t XUserGetGamerPictureResultSize(KraitAsyncBlock* async, size_t* size) {
    const uint8_t* data;
    size_t len;
    (void)async;
    if (!size) {
        return kExtHrInvalidArg;
    }
    ext_load_gamerpic(&data, &len);
    *size = len;
    return kExtHrOk;
}

int32_t XUserGetGamerPictureResult(KraitAsyncBlock* async, size_t buffer_size, uint8_t* buffer, size_t* used) {
    const uint8_t* data;
    size_t len;
    (void)async;
    ext_load_gamerpic(&data, &len);
    if (used) {
        *used = len;
    }
    if (!buffer || buffer_size < len) {
        return kExtHrInsufficientBuffer;
    }
    ext_copy(buffer, data, len);
    return kExtHrOk;
}

int32_t XUserGetMaxUsers(uint32_t* max_users) {
    if (!max_users) {
        return kExtHrInvalidArg;
    }
    *max_users = 16u;
    return kExtHrOk;
}

int32_t XUserGetSignOutDeferral(void** handle) {
    if (!handle) {
        return kExtHrInvalidArg;
    }
    *handle = (void*)(uintptr_t)0x5349474Eu;
    return kExtHrOk;
}

uint8_t XUserIsStoreUser(void* user) {
    return user != 0 ? 1u : 0u;
}

int32_t XUserRegisterForDefaultAudioEndpointUtf16Changed(void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)queue;
    (void)ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

int32_t XUserRegisterForDeviceAssociationChanged(void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)queue;
    (void)ctx;
    (void)cb;
    if (!token) {
        return kExtHrInvalidArg;
    }
    *token = ext_alloc_token();
    return kExtHrOk;
}

int32_t XUserResolveIssueWithUiAsync(void* user, const char* url, KraitAsyncBlock* async) {
    (void)user;
    (void)url;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XUserResolveIssueWithUiResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XUserResolveIssueWithUiUtf16Async(void* user, const uint16_t* url, KraitAsyncBlock* async) {
    (void)user;
    (void)url;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XUserResolveIssueWithUiUtf16Result(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

int32_t XUserResolvePrivilegeWithUiAsync(void* user, uint32_t options, uint32_t privilege, KraitAsyncBlock* async) {
    (void)user;
    (void)options;
    (void)privilege;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XUserResolvePrivilegeWithUiResult(KraitAsyncBlock* async) {
    (void)async;
    return kExtHrOk;
}

uint8_t XUserUnregisterForDefaultAudioEndpointUtf16Changed(uint64_t token, uint8_t wait) {
    (void)wait;
    return token != 0u ? 1u : 0u;
}

uint8_t XUserUnregisterForDeviceAssociationChanged(uint64_t token, uint8_t wait) {
    (void)wait;
    return token != 0u ? 1u : 0u;
}

int32_t XGameRuntimeInitializeWithOptions(const KraitXGameRuntimeOptions* options) {
    int32_t hr = XGameRuntimeInitialize();
    if (hr != kExtHrOk) {
        return hr;
    }
    if (options && options->game_config_source && options->game_config_source[0] != '\0') {
        ext_copy_str(g_ext_game_dir_override, sizeof(g_ext_game_dir_override), options->game_config_source, 0);
    }
    return kExtHrOk;
}

int32_t XStoreShowGiftingUIAsync(void* ctx, const char* store_id, const char* name, const char* extended_json,
                                 KraitAsyncBlock* async) {
    (void)ctx;
    (void)store_id;
    (void)name;
    (void)extended_json;
    if (!async) {
        return kExtHrInvalidArg;
    }
    XAsyncComplete(async, kExtHrOk, 0u);
    return kExtHrOk;
}

int32_t XStoreShowGiftingUIResult(KraitAsyncBlock* async) {
    return async ? kExtHrOk : kExtHrInvalidArg;
}

int32_t XSystemAllowFullDownloadBandwidth(uint8_t enable) {
    g_ext_full_dl_bw = enable ? 1u : 0u;
    return kExtHrOk;
}

int32_t XGameGetClientId(size_t buf_size, char* buf, size_t* used) {
    char env_cid[128];
    uint32_t n = GetEnvironmentVariableA("KRAIT_CLIENT_ID", env_cid, (uint32_t)sizeof(env_cid));
    if (n > 0u && n < (uint32_t)sizeof(env_cid)) {
        return ext_copy_str(buf, buf_size, env_cid, used);
    }
    return ext_copy_str(buf, buf_size, "00000000-0000-4000-8000-4B5241495431", used);
}

int32_t XDisplayGetHdrMode(uint32_t* out_mode, KraitXDisplayHdrModeInfo* out_info) {
    char env_hdr[16];
    uint32_t n;
    if (!out_mode) {
        return kExtHrInvalidArg;
    }
    n = GetEnvironmentVariableA("KRAIT_HDR_ENABLED", env_hdr, (uint32_t)sizeof(env_hdr));
    if (n > 0u && env_hdr[0] == '1') {
        *out_mode = 1u;
        if (out_info) {
            out_info->min_tone_map_luminance = 0.005f;
            out_info->max_tone_map_luminance = 1000.0f;
            out_info->max_full_frame_tone_map_luminance = 400.0f;
        }
    } else {
        *out_mode = 0u;
        if (out_info) {
            ext_zero(out_info, sizeof(*out_info));
        }
    }
    return kExtHrOk;
}

int32_t XUserFindUserByDevice(const uint8_t* device_id, void** out_user) {
    return XUserFindForDevice(device_id, out_user);
}

static void ext_resolve_msa_token(char* out, size_t out_sz) {
    uint32_t n = GetEnvironmentVariableA("KRAIT_XBL_TOKEN", out, (uint32_t)out_sz);
    if (n == 0u || n >= (uint32_t)out_sz) {
        ext_copy_str(out, out_sz, "krait-local-msa-token", 0);
    }
}

int32_t XUserGetMsaTokenSilentlyAsync(void* user, const char* scope, KraitAsyncBlock* async) {
    char tok[512];
    (void)scope;
    if (!user || !async) {
        return kExtHrInvalidArg;
    }
    ext_resolve_msa_token(tok, sizeof(tok));
    XAsyncComplete(async, kExtHrOk, ext_strlen(tok) + 1u);
    return kExtHrOk;
}

int32_t XUserGetMsaTokenSilentlyResultSize(KraitAsyncBlock* async, size_t* size) {
    char tok[512];
    if (!async || !size) {
        return kExtHrInvalidArg;
    }
    ext_resolve_msa_token(tok, sizeof(tok));
    *size = ext_strlen(tok) + 1u;
    return kExtHrOk;
}

int32_t XUserGetMsaTokenSilentlyResult(KraitAsyncBlock* async, size_t buf_size, char* buf, size_t* used) {
    char tok[512];
    if (!async) {
        return kExtHrInvalidArg;
    }
    ext_resolve_msa_token(tok, sizeof(tok));
    return ext_copy_str(buf, buf_size, tok, used);
}
