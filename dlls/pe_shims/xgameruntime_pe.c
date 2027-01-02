// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

/* Win32 kernel32.dll imports (x64 Windows ABI). */
extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, size_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* ptr);
extern int32_t CreateDirectoryA(const char* path, void* security_attrs);
extern int32_t RemoveDirectoryA(const char* path);
extern void* CreateFileA(const char* filename, uint32_t access, uint32_t share, void* sec, uint32_t disp,
                         uint32_t flags, void* tmpl);
extern int32_t ReadFile(void* file, void* buf, uint32_t to_read, uint32_t* read_bytes, void* overlapped);
extern int32_t WriteFile(void* file, const void* buf, uint32_t to_write, uint32_t* written, void* overlapped);
extern int32_t DeleteFileA(const char* filename);
extern int32_t MoveFileExA(const char* existing_name, const char* new_name, uint32_t flags);
extern int32_t GetFileSizeEx(void* file, int64_t* file_size);
extern void* FindFirstFileA(const char* pattern, void* find_data);
extern int32_t FindNextFileA(void* find_handle, void* find_data);
extern int32_t FindClose(void* find_handle);
extern int32_t CloseHandle(void* handle);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void OutputDebugStringA(const char* msg);
extern uint64_t GetTickCount64(void);
extern uint32_t GetCurrentThreadId(void);
extern uint32_t GetCurrentProcessId(void);
extern void Sleep(uint32_t ms);

typedef struct KraitCriticalSection {
    uint64_t opaque[5];
} KraitCriticalSection;

extern void InitializeCriticalSection(KraitCriticalSection* cs);
extern void EnterCriticalSection(KraitCriticalSection* cs);
extern void LeaveCriticalSection(KraitCriticalSection* cs);
extern void DeleteCriticalSection(KraitCriticalSection* cs);
extern void* CreateEventA(void* sec, int32_t manual_reset, int32_t initial_state, const char* name);
extern int32_t SetEvent(void* h);
extern int32_t ResetEvent(void* h);
extern uint32_t WaitForSingleObject(void* h, uint32_t ms);
extern uint32_t WaitForMultipleObjects(uint32_t count, const void* const* handles, int32_t wait_all, uint32_t ms);
extern void* CreateThread(void* sec, size_t stack, uint32_t (*start)(void*), void* param, uint32_t flags,
                          uint32_t* tid);

#include "krait_winhttp_decompress_pe.h"

typedef struct KraitFileTime {
    uint32_t low;
    uint32_t high;
} KraitFileTime;

typedef struct KraitWin32FindDataA {
    uint32_t attributes;
    KraitFileTime creation_time;
    KraitFileTime last_access_time;
    KraitFileTime last_write_time;
    uint32_t file_size_high;
    uint32_t file_size_low;
    uint32_t reserved0;
    uint32_t reserved1;
    char file_name[260];
    char alternate_file_name[14];
} KraitWin32FindDataA;

static void* const kInvalidHandle = (void*)(uintptr_t)-1;
static const uint32_t kGenericRead = 0x80000000u;
static const uint32_t kGenericWrite = 0x40000000u;
static const uint32_t kFileAppendData = 0x00000004u;
static const uint32_t kFileShareRead = 0x00000001u;
static const uint32_t kFileShareWrite = 0x00000002u;
static const uint32_t kCreateAlways = 2u;
static const uint32_t kOpenExisting = 3u;
static const uint32_t kOpenAlways = 4u;
static const uint32_t kFileAttrNormal = 0x00000080u;
static const uint32_t kFileAttrDirectory = 0x00000010u;
static const uint32_t kMoveFileReplaceExisting = 0x00000001u;
static const uint32_t kWaitObject0 = 0x00000000u;
static const uint32_t kWaitInfinite = 0xFFFFFFFFu;
static const uint32_t kInlineTrampolineLimit = 8u;
static const uint32_t kTqDispatchManual = 0u;
static const uint32_t kTqDispatchThreadPool = 1u;
static const uint32_t kTqDispatchSerializedThreadPool = 2u;
static const uint32_t kTqDispatchImmediate = 3u;
#define kMaxThreadPoolWorkers 4u

static const int32_t kHrOk = 0;
static const int32_t kHrNoInterface = (int32_t)0x80004002u;
static const int32_t kHrInvalidArg = (int32_t)0x80070057u;
static const int32_t kHrOutOfMemory = (int32_t)0x8007000Eu;
static const int32_t kHrNotFound = (int32_t)0x80070002u;
static const int32_t kHrNotSupported = (int32_t)0x80070032u;
static const int32_t kHrInsufficientBuffer = (int32_t)0x8007007Au;
static const int32_t kHrPending = (int32_t)0x8000000Au;
static const int32_t kHrGsContainerNotFound = (int32_t)0x80830001u;
static const int32_t kHrGsBlobNotFound = (int32_t)0x80830008u;

static const uint64_t kDefaultXuid = 2533276054864201ULL;
static const char* kDefaultGamertag = "KraitPlayer";
static const char* kDefaultLocale = "en-US";
static const char* kDefaultSandbox = "RETAIL";

typedef struct KraitAsyncBlock {
    void* queue;
    void* context;
    void (*callback)(struct KraitAsyncBlock* async);
    uint8_t internal[32];
} KraitAsyncBlock;

typedef void (*KraitTaskQueueCallback)(void* context, uint8_t canceled);
typedef void (*KraitTaskQueueMonitorCallback)(void* context, void* queue, uint32_t port);
typedef int32_t (*KraitAsyncWorkCallback)(KraitAsyncBlock* async);

typedef struct KraitSaveProvider {
    uint32_t magic;
    char root_dir[260];
} KraitSaveProvider;

typedef struct KraitSaveContainer {
    uint32_t magic;
    int32_t refs;
    KraitSaveProvider* provider;
    char name[128];
    char dir[520];
} KraitSaveContainer;

typedef struct KraitSaveOp {
    uint8_t is_delete;
    char blob_name[260];
    uint8_t* data;
    size_t size;
    struct KraitSaveOp* next;
} KraitSaveOp;

typedef struct KraitSaveUpdate {
    uint32_t magic;
    KraitSaveContainer* container;
    KraitSaveOp* ops_head;
    KraitSaveOp* ops_tail;
} KraitSaveUpdate;

typedef struct KraitGameSaveContainerInfo {
    const char* name;
    const char* display_name;
    uint32_t blob_count;
    uint32_t reserved;
    uint64_t total_size;
    int64_t last_modified_time;
    uint8_t needs_sync;
    uint8_t pad[7];
} KraitGameSaveContainerInfo;

typedef struct KraitGameSaveBlobInfo {
    const char* name;
    uint32_t size;
} KraitGameSaveBlobInfo;

typedef struct KraitGameSaveBlob {
    KraitGameSaveBlobInfo info;
    uint8_t* data;
} KraitGameSaveBlob;

typedef struct KraitXVersion {
    uint16_t major;
    uint16_t minor;
    uint16_t build;
    uint16_t revision;
} KraitXVersion;

typedef struct KraitXSystemAnalyticsInfo {
    KraitXVersion os_version;
    KraitXVersion hosting_os_version;
    char family[64];
    char form[64];
} KraitXSystemAnalyticsInfo;

_Static_assert(sizeof(KraitXVersion) == 8, "KraitXVersion must be 8 bytes");
_Static_assert(sizeof(KraitXSystemAnalyticsInfo) == 144, "KraitXSystemAnalyticsInfo must be 144 bytes");

typedef uint8_t (*KraitSaveContainerInfoCb)(const KraitGameSaveContainerInfo* container, void* context);
typedef uint8_t (*KraitSaveBlobInfoCb)(const KraitGameSaveBlobInfo* info, void* context);

typedef struct KraitUserObject {
    uint32_t magic;
    int32_t refs;
    uint64_t xuid;
} KraitUserObject;

typedef struct KraitTaskNode {
    void* context;
    KraitTaskQueueCallback cb;
    struct KraitQueueObject* owner_q;
    uint64_t due_ms;
    struct KraitTaskNode* next;
} KraitTaskNode;

typedef struct KraitWaiterNode {
    uint64_t token;
    void* queue;
    uint32_t port;
    void* wait_handle;
    void* stop_event;
    void* thread;
    void* context;
    KraitTaskQueueCallback cb;
    uint8_t stopped;
    struct KraitWaiterNode* next;
} KraitWaiterNode;

typedef struct KraitPortObject {
    uint32_t magic;
    int32_t refs;
    uint32_t mode;
    uint8_t shutdown;
    uint8_t pad[3];
    uint32_t inline_depth;
    uint32_t workers_alive;
    uint32_t workers_busy;
    uint32_t active_tids[kMaxThreadPoolWorkers];
    KraitCriticalSection cs;
    void* wake_event;
    void* worker_threads[kMaxThreadPoolWorkers];
    KraitTaskNode* head;
    KraitTaskNode* tail;
} KraitPortObject;

typedef struct KraitQueueObject {
    uint32_t magic;
    int32_t refs;
    uint8_t terminated;
    int32_t in_flight;
    KraitPortObject* ports[2];
    KraitTaskQueueMonitorCallback monitor_cb;
    void* monitor_ctx;
    KraitCriticalSection waiter_cs;
    KraitWaiterNode* waiters;
} KraitQueueObject;

typedef enum KraitAsyncOp {
    KraitAsyncOp_Begin = 0,
    KraitAsyncOp_DoWork = 1,
    KraitAsyncOp_GetResult = 2,
    KraitAsyncOp_Cancel = 3,
    KraitAsyncOp_Cleanup = 4
} KraitAsyncOp;

typedef struct KraitAsyncProviderData {
    KraitAsyncBlock* async;
    size_t buffer_size;
    void* buffer;
    void* context;
} KraitAsyncProviderData;

typedef int32_t (*KraitAsyncProvider)(KraitAsyncOp op, const KraitAsyncProviderData* data);

typedef struct KraitAsyncState {
    uint32_t magic;
    int32_t refs;
    void* context;
    const void* identity;
    KraitAsyncProvider provider;
    void* complete_event;
    int32_t status;
    size_t result_size;
    uint32_t completed;
    uint32_t result_ready;
    uint32_t callback_done;
    uint32_t callback_tid;
    uint32_t canceled;
    void* save_container_ref;
    KraitAsyncBlock* async;
    void (*callback)(KraitAsyncBlock* async);
} KraitAsyncState;

typedef struct KraitStoreLicense {
    uint32_t magic;
    uint8_t active;
} KraitStoreLicense;

typedef struct KraitSaveReadAsyncCtx {
    KraitSaveContainer* container;
    uint32_t count;
    int32_t status;
    const char* names[1];
} KraitSaveReadAsyncCtx;

typedef struct KraitSaveDeleteAsyncCtx {
    KraitSaveProvider* provider;
    char name[128];
} KraitSaveDeleteAsyncCtx;

static KraitQueueObject* g_process_queue = 0;
static uint32_t g_initialized = 0u;
static int32_t g_trace_enabled = -1;
static uint64_t g_next_token = 1u;
static char g_save_root[260];

static const uint32_t kMagicProvider = 0x4B505256u;
static const uint32_t kMagicContainer = 0x4B434E54u;
static const uint32_t kMagicUpdate = 0x4B555044u;
static const uint32_t kMagicUser = 0x4B555352u;
static const uint32_t kMagicQueue = 0x4B515545u;
static const uint32_t kMagicPort = 0x4B504F52u;
static const uint32_t kMagicLicense = 0x4B4C4943u;
static const uint32_t kMagicAsyncState = 0x4B415359u;

static void k_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static int32_t g_save_root_state = 0; /* 0=uninit, 1=initializing, 2=ready */

static void k_copy(void* dst, const void* src, size_t n) {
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

static size_t k_strlen(const char* s) {
    size_t n = 0u;
    if (!s) {
        return 0u;
    }
    while (s[n] != '\0') {
        ++n;
    }
    return n;
}

static char k_tolower(char c) {
    return (c >= 'A' && c <= 'Z') ? (char)(c + ('a' - 'A')) : c;
}

static int k_streq(const char* a, const char* b) {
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

static int k_prefix_ci(const char* text, const char* prefix) {
    size_t i = 0u;
    if (!prefix || prefix[0] == '\0') {
        return 1;
    }
    if (!text) {
        return 0;
    }
    while (prefix[i] != '\0') {
        if (text[i] == '\0' || k_tolower(text[i]) != k_tolower(prefix[i])) {
            return 0;
        }
        ++i;
    }
    return 1;
}

static void k_strcpy(char* dst, size_t cap, const char* src) {
    size_t i = 0u;
    if (cap == 0u) {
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

static void k_path_join(char* out, size_t cap, const char* a, const char* b) {
    size_t la = k_strlen(a);
    size_t lb = k_strlen(b);
    size_t pos = 0u;
    size_t i;
    if (cap == 0u) {
        return;
    }
    for (i = 0u; i < la && pos + 1u < cap; ++i) {
        out[pos++] = a[i];
    }
    if (pos > 0u && out[pos - 1u] != '\\' && out[pos - 1u] != '/' && pos + 1u < cap) {
        out[pos++] = '\\';
    }
    for (i = 0u; i < lb && pos + 1u < cap; ++i) {
        char c = b[i];
        if (c == '/') {
            c = '\\';
        }
        out[pos++] = c;
    }
    out[pos] = '\0';
}

static int64_t k_filetime_to_unix(const KraitFileTime* ft) {
    uint64_t ticks = ((uint64_t)ft->high << 32) | (uint64_t)ft->low;
    const uint64_t kEpochOffset = 116444736000000000ULL;
    if (ticks <= kEpochOffset) {
        return 0;
    }
    return (int64_t)((ticks - kEpochOffset) / 10000000ULL);
}

static void* k_alloc(size_t bytes) {
    return HeapAlloc(GetProcessHeap(), 8u /* HEAP_ZERO_MEMORY */, bytes);
}

static void k_free(void* ptr) {
    if (ptr) {
        HeapFree(GetProcessHeap(), 0u, ptr);
    }
}

static int k_trace_on(void) {
    int cached = __atomic_load_n(&g_trace_enabled, __ATOMIC_ACQUIRE);
    if (cached < 0) {
        char buf[8];
        uint32_t n = GetEnvironmentVariableA("KRAIT_GDK_TRACE", buf, (uint32_t)sizeof(buf));
        cached = (n == 1u && buf[0] == '1') ? 1 : 0;
        __atomic_store_n(&g_trace_enabled, cached, __ATOMIC_RELEASE);
    }
    return cached;
}

static void k_trace(const char* msg) {
    if (k_trace_on()) {
        OutputDebugStringA(msg);
    }
}

static void k_trace_append(char* dst, size_t cap, size_t* pos, const char* s) {
    size_t i = 0u;
    if (!s) {
        s = "<null>";
    }
    while (s[i] != '\0' && *pos + 1u < cap) {
        dst[(*pos)++] = s[i++];
    }
    dst[*pos] = '\0';
}

static void k_trace_append_hex(char* dst, size_t cap, size_t* pos, uint64_t val) {
    static const char kHex[] = "0123456789abcdef";
    int started = 0;
    int shift;
    k_trace_append(dst, cap, pos, "0x");
    for (shift = 60; shift >= 0; shift -= 4) {
        uint32_t nib = (uint32_t)((val >> (uint32_t)shift) & 0xFu);
        if (nib != 0u || started || shift == 0) {
            started = 1;
            if (*pos + 1u < cap) {
                dst[(*pos)++] = kHex[nib];
                dst[*pos] = '\0';
            }
        }
    }
}

static void k_trace_str(const char* prefix, const char* s) {
    char buf[256];
    size_t pos = 0u;
    if (!k_trace_on()) {
        return;
    }
    buf[0] = '\0';
    k_trace_append(buf, sizeof(buf), &pos, prefix);
    k_trace_append(buf, sizeof(buf), &pos, s);
    k_trace_append(buf, sizeof(buf), &pos, "\n");
    OutputDebugStringA(buf);
}

static void k_trace_hex2(const char* prefix, uint64_t a, uint64_t b) {
    char buf[160];
    size_t pos = 0u;
    if (!k_trace_on()) {
        return;
    }
    buf[0] = '\0';
    k_trace_append(buf, sizeof(buf), &pos, prefix);
    k_trace_append(buf, sizeof(buf), &pos, " a=");
    k_trace_append_hex(buf, sizeof(buf), &pos, a);
    k_trace_append(buf, sizeof(buf), &pos, " b=");
    k_trace_append_hex(buf, sizeof(buf), &pos, b);
    k_trace_append(buf, sizeof(buf), &pos, "\n");
    OutputDebugStringA(buf);
}

static void k_mkdir_recursive(const char* path) {
    char tmp[520];
    size_t i = 0u;
    size_t start = 0u;
    if (!path || path[0] == '\0') {
        return;
    }
    k_strcpy(tmp, sizeof(tmp), path);
    if (tmp[0] != '\0' && tmp[1] == ':') {
        start = (tmp[2] == '\\' || tmp[2] == '/') ? 3u : 2u;
    }
    for (i = start; tmp[i] != '\0'; ++i) {
        if (tmp[i] == '\\' || tmp[i] == '/') {
            char saved = tmp[i];
            tmp[i] = '\0';
            if (i > start) {
                CreateDirectoryA(tmp, 0);
            }
            tmp[i] = saved;
        }
    }
    CreateDirectoryA(tmp, 0);
}

static void k_mkdir_parent(const char* file_path) {
    char tmp[520];
    size_t len;
    size_t i;
    if (!file_path || file_path[0] == '\0') {
        return;
    }
    k_strcpy(tmp, sizeof(tmp), file_path);
    len = k_strlen(tmp);
    for (i = len; i > 0u; --i) {
        if (tmp[i - 1u] == '\\' || tmp[i - 1u] == '/') {
            tmp[i - 1u] = '\0';
            k_mkdir_recursive(tmp);
            return;
        }
    }
}

static int k_parse_hex_u32(const char* s, uint32_t* out) {
    uint32_t val = 0u;
    size_t i = 0u;
    size_t digits = 0u;
    if (!s || !out || s[0] == '\0') {
        return 0;
    }
    if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) {
        i = 2u;
    }
    while (s[i] != '\0') {
        char c = s[i];
        uint32_t nib;
        if (c >= '0' && c <= '9') {
            nib = (uint32_t)(c - '0');
        } else if (c >= 'a' && c <= 'f') {
            nib = (uint32_t)(c - 'a' + 10);
        } else if (c >= 'A' && c <= 'F') {
            nib = (uint32_t)(c - 'A' + 10);
        } else {
            return 0;
        }
        if (digits >= 8u) {
            return 0;
        }
        val = (val << 4) | nib;
        ++digits;
        ++i;
    }
    if (digits == 0u) {
        return 0;
    }
    *out = val;
    return 1;
}

static void k_normalize_env_path(const char* raw, char* out, size_t cap);

static void k_ensure_save_root(void) {
    if (__atomic_load_n(&g_save_root_state, __ATOMIC_ACQUIRE) == 2) {
        return;
    }
    int32_t expected = 0;
    if (__atomic_compare_exchange_n(&g_save_root_state, &expected, 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
        char raw[260];
        char root[260];
        uint32_t n = GetEnvironmentVariableA("KRAIT_SAVE_DIR", raw, (uint32_t)sizeof(raw));
        if (n == 0u || n >= (uint32_t)sizeof(raw)) {
            k_strcpy(root, sizeof(root), "D:\\saves");
        } else {
            k_normalize_env_path(raw, root, sizeof(root));
            if (root[0] == '\0') {
                k_strcpy(root, sizeof(root), "D:\\saves");
            }
        }
        k_strcpy(g_save_root, sizeof(g_save_root), root);
        k_mkdir_recursive(g_save_root);
        __atomic_store_n(&g_save_root_state, 2, __ATOMIC_RELEASE);
    } else {
        while (__atomic_load_n(&g_save_root_state, __ATOMIC_ACQUIRE) == 1) {
            Sleep(0u);
        }
    }
}

static void k_normalize_env_path(const char* raw, char* out, size_t cap) {
    if (!raw || raw[0] == '\0' || cap == 0u) {
        if (cap > 0u) {
            out[0] = '\0';
        }
        return;
    }
    if (raw[0] == '/') {
        size_t i = 0u;
        size_t pos = 0u;
        if (cap < 4u) {
            out[0] = '\0';
            return;
        }
        out[pos++] = 'Z';
        out[pos++] = ':';
        while (raw[i] != '\0' && pos + 1u < cap) {
            out[pos++] = (raw[i] == '/') ? '\\' : raw[i];
            ++i;
        }
        out[pos] = '\0';
    } else {
        k_strcpy(out, cap, raw);
    }
}

void krait_append_event_spool(const char* line) {
    char raw[260];
    char win_path[260];
    uint32_t n;
    void* fh;
    uint32_t written = 0u;
    size_t len;
    if (!line || line[0] == '\0') {
        return;
    }
    n = GetEnvironmentVariableA("KRAIT_EVENT_SPOOL", raw, (uint32_t)sizeof(raw));
    if (n == 0u || n >= (uint32_t)sizeof(raw)) {
        return;
    }
    k_normalize_env_path(raw, win_path, sizeof(win_path));
    fh = CreateFileA(win_path, kFileAppendData, kFileShareRead | kFileShareWrite, 0, kOpenAlways, kFileAttrNormal, 0);
    if (fh == kInvalidHandle) {
        return;
    }
    len = k_strlen(line);
    if (len > 0u) {
        WriteFile(fh, line, (uint32_t)len, &written, 0);
    }
    CloseHandle(fh);
}

static void k_emit_save_dirty(const char* name) {
    char msg[192];
    size_t pos = 0u;
    static const char kPrefix[] = "SAVE_DIRTY|";
    size_t i;
    if (!name) {
        name = "";
    }
    for (i = 0u; kPrefix[i] != '\0' && pos + 2u < sizeof(msg); ++i) {
        msg[pos++] = kPrefix[i];
    }
    for (i = 0u; name[i] != '\0' && pos + 2u < sizeof(msg); ++i) {
        char ch = name[i];
        msg[pos++] = (ch == '\n' || ch == '\r' || ch == '|') ? ' ' : ch;
    }
    msg[pos++] = '\n';
    msg[pos] = '\0';
    krait_append_event_spool(msg);
}

static uint64_t k_resolve_xuid(void) {
    char buf[32];
    uint32_t n = GetEnvironmentVariableA("KRAIT_XUID", buf, (uint32_t)sizeof(buf));
    uint64_t val = 0u;
    size_t i;
    if (n == 0u || n >= (uint32_t)sizeof(buf)) {
        return kDefaultXuid;
    }
    for (i = 0u; buf[i] != '\0'; ++i) {
        if (buf[i] < '0' || buf[i] > '9') {
            return kDefaultXuid;
        }
        val = val * 10u + (uint64_t)(buf[i] - '0');
    }
    return val != 0u ? val : kDefaultXuid;
}

static void k_resolve_gamertag(char* out, size_t cap) {
    char buf[64];
    uint32_t n = GetEnvironmentVariableA("KRAIT_GAMERTAG", buf, (uint32_t)sizeof(buf));
    if (n > 0u && n < (uint32_t)sizeof(buf)) {
        k_strcpy(out, cap, buf);
    } else {
        k_strcpy(out, cap, kDefaultGamertag);
    }
}

static size_t k_resolve_online_token(char* out, size_t cap) {
    char offline_buf[8];
    uint32_t on = GetEnvironmentVariableA("KRAIT_OFFLINE", offline_buf, (uint32_t)sizeof(offline_buf));
    uint32_t tn;
    if (!(on == 1u && offline_buf[0] == '0')) {
        if (cap > 0u) {
            out[0] = '\0';
        }
        return 0u;
    }
    tn = GetEnvironmentVariableA("KRAIT_XODUS_TOKEN", out, (uint32_t)cap);
    if (tn == 0u || tn >= (uint32_t)cap) {
        if (cap > 0u) {
            out[0] = '\0';
        }
        return 0u;
    }
    return (size_t)tn;
}

static volatile uint32_t g_async_lock = 0u;
static const uint32_t kAsyncFlagCompleted = 1u;
static const uint32_t kAsyncFlagCallbackDone = 2u;

static int k_gs_valid_rel_name(const char* name) {
    const char* p;
    if (!name || name[0] == '\0' || name[0] == '/' || name[0] == '\\') {
        return 0;
    }
    p = name;
    while (*p != '\0') {
        const char* seg = p;
        size_t len = 0u;
        while (*p != '\0' && *p != '/' && *p != '\\') {
            if (*p == ':') {
                return 0;
            }
            ++p;
            ++len;
        }
        if (len == 0u || (len == 1u && seg[0] == '.') || (len == 2u && seg[0] == '.' && seg[1] == '.')) {
            return 0;
        }
        if (*p == '/' || *p == '\\') {
            ++p;
            if (*p == '\0') {
                return 0;
            }
        }
    }
    return 1;
}

static void k_gs_container_ref(KraitSaveContainer* c) {
    if (c && c->magic == kMagicContainer) {
        __atomic_add_fetch(&c->refs, 1, __ATOMIC_ACQ_REL);
    }
}

static void k_gs_container_release(KraitSaveContainer* c) {
    if (!c || c->magic != kMagicContainer) {
        return;
    }
    if (__atomic_sub_fetch(&c->refs, 1, __ATOMIC_ACQ_REL) <= 0) {
        c->magic = 0u;
        k_free(c);
    }
}

static int k_gs_check_add_overflow(size_t a, size_t b, size_t* out) {
    if (b > ((size_t)-1) - a) {
        return 0;
    }
    *out = a + b;
    return 1;
}

static void k_async_lock(void) {
    while (__atomic_exchange_n(&g_async_lock, 1u, __ATOMIC_ACQUIRE) != 0u) {
        Sleep(0u);
    }
}

static void k_async_unlock(void) {
    __atomic_store_n(&g_async_lock, 0u, __ATOMIC_RELEASE);
}

static void k_async_ref(KraitAsyncState* st) {
    if (st && st->magic == kMagicAsyncState) {
        __atomic_add_fetch(&st->refs, 1, __ATOMIC_ACQ_REL);
    }
}

static void k_async_release(KraitAsyncState* st) {
    if (!st || st->magic != kMagicAsyncState) {
        return;
    }
    if (__atomic_sub_fetch(&st->refs, 1, __ATOMIC_ACQ_REL) <= 0) {
        if (st->provider) {
            KraitAsyncProviderData pdata;
            pdata.async = st->async;
            pdata.buffer_size = 0u;
            pdata.buffer = 0;
            pdata.context = st->context;
            st->provider(KraitAsyncOp_Cleanup, &pdata);
        }
        if (st->save_container_ref) {
            k_gs_container_release((KraitSaveContainer*)st->save_container_ref);
            st->save_container_ref = 0;
        }
        if (st->complete_event) {
            CloseHandle(st->complete_event);
            st->complete_event = 0;
        }
        st->magic = 0u;
        k_free(st);
    }
}

static KraitAsyncState* k_async_acquire_state(KraitAsyncBlock* async) {
    uint32_t tag = 0u;
    KraitAsyncState* st = 0;
    if (!async) {
        return 0;
    }
    k_async_lock();
    k_copy(&tag, &async->internal[24], sizeof(tag));
    if (tag == kMagicAsyncState) {
        k_copy(&st, &async->internal[0], sizeof(st));
        if (st && st->magic == kMagicAsyncState) {
            __atomic_add_fetch(&st->refs, 1, __ATOMIC_ACQ_REL);
        } else {
            st = 0;
        }
    }
    k_async_unlock();
    return st;
}

static KraitAsyncState* k_async_detach_state(KraitAsyncBlock* async) {
    uint32_t tag = 0u;
    KraitAsyncState* st = 0;
    void* zero_ptr = 0;
    if (!async) {
        return 0;
    }
    k_async_lock();
    k_copy(&tag, &async->internal[24], sizeof(tag));
    if (tag == kMagicAsyncState) {
        k_copy(&st, &async->internal[0], sizeof(st));
        if (st && st->magic == kMagicAsyncState) {
            k_copy(&async->internal[0], &zero_ptr, sizeof(zero_ptr));
        } else {
            st = 0;
        }
    }
    k_async_unlock();
    return st;
}

static int k_async_read_meta(KraitAsyncBlock* async, int32_t* status_out, size_t* size_out, uint32_t* flags_out) {
    uint32_t tag = 0u;
    int32_t status = kHrPending;
    size_t sz = 0u;
    uint32_t flags = 0u;
    if (!async) {
        return 0;
    }
    k_async_lock();
    k_copy(&tag, &async->internal[24], sizeof(tag));
    if (tag == kMagicAsyncState) {
        k_copy(&sz, &async->internal[8], sizeof(sz));
        k_copy(&status, &async->internal[16], sizeof(status));
        k_copy(&flags, &async->internal[20], sizeof(flags));
    }
    k_async_unlock();
    if (tag != kMagicAsyncState) {
        return 0;
    }
    if (status_out) {
        *status_out = status;
    }
    if (size_out) {
        *size_out = sz;
    }
    if (flags_out) {
        *flags_out = flags;
    }
    return 1;
}

typedef struct KraitAsyncCbOnly {
    void (*cb)(KraitAsyncBlock* async);
    KraitAsyncBlock* async;
} KraitAsyncCbOnly;

static void k_async_cb_only_thunk(void* context, uint8_t canceled) {
    KraitAsyncCbOnly* node = (KraitAsyncCbOnly*)context;
    void (*cb)(KraitAsyncBlock* async);
    KraitAsyncBlock* async;
    (void)canceled;
    if (!node) {
        return;
    }
    cb = node->cb;
    async = node->async;
    k_free(node);
    if (cb && async) {
        cb(async);
    }
}

static void k_async_completion_thunk(void* context, uint8_t canceled) {
    KraitAsyncState* st = (KraitAsyncState*)context;
    void (*cb)(KraitAsyncBlock* async);
    KraitAsyncBlock* async;
    KraitAsyncState* det = 0;
    void* ev;
    uint32_t flags = 0u;
    (void)canceled;
    if (!st || st->magic != kMagicAsyncState) {
        return;
    }
    cb = st->callback;
    async = st->async;
    ev = st->complete_event;
    if (async) {
        uint32_t tag = 0u;
        k_async_lock();
        k_copy(&tag, &async->internal[24], sizeof(tag));
        if (tag == kMagicAsyncState) {
            k_copy(&flags, &async->internal[20], sizeof(flags));
            flags |= kAsyncFlagCallbackDone;
            k_copy(&async->internal[20], &flags, sizeof(flags));
            if (st->result_size == 0u || st->status < 0) {
                KraitAsyncState* cur = 0;
                void* zero_ptr = 0;
                k_copy(&cur, &async->internal[0], sizeof(cur));
                if (cur == st) {
                    k_copy(&async->internal[0], &zero_ptr, sizeof(zero_ptr));
                    det = st;
                }
            }
        }
        k_async_unlock();
    }
    __atomic_store_n(&st->callback_tid, GetCurrentThreadId(), __ATOMIC_RELEASE);
    if (cb && async) {
        cb(async);
    }
    __atomic_store_n(&st->callback_tid, 0u, __ATOMIC_RELEASE);
    __atomic_store_n(&st->callback_done, 1u, __ATOMIC_RELEASE);
    if (ev) {
        SetEvent(ev);
    }
    if (det) {
        k_async_release(det);
    }
    k_async_release(st);
}

int32_t XTaskQueueSubmitCallback(void* queue, uint32_t port, void* context, KraitTaskQueueCallback cb);
void XTaskQueueCloseHandle(void* queue);

static void k_complete_async(KraitAsyncBlock* async, int32_t status, size_t result_size) {
    KraitAsyncState* st;
    KraitQueueObject* q;
    int detached_block_ref = 0;
    uint32_t flags = 0u;
    k_trace_hex2("[krait:xgameruntime] XAsyncComplete", (uint64_t)(uint32_t)status, (uint64_t)result_size);
    if (!async || status == kHrPending) {
        return;
    }
    if (status < 0) {
        result_size = 0u;
    }
    st = k_async_acquire_state(async);
    if (st && (st->provider != 0 || __atomic_load_n(&st->completed, __ATOMIC_ACQUIRE) == 0u)) {
        if (__atomic_exchange_n(&st->completed, 1u, __ATOMIC_ACQ_REL) != 0u) {
            k_async_release(st);
            return;
        }
    } else {
        uint32_t tag = kMagicAsyncState;
        void (*cb)(KraitAsyncBlock* async);
        if (st) {
            KraitAsyncState* det = k_async_detach_state(async);
            if (det) {
                k_async_release(det);
            }
            k_async_release(st);
        }
        cb = async->callback;
        q = (KraitQueueObject*)async->queue;
        k_async_lock();
        k_zero(async->internal, sizeof(async->internal));
        k_copy(&async->internal[8], &result_size, sizeof(result_size));
        k_copy(&async->internal[16], &status, sizeof(status));
        flags = kAsyncFlagCompleted | kAsyncFlagCallbackDone;
        k_copy(&async->internal[20], &flags, sizeof(flags));
        k_copy(&async->internal[24], &tag, sizeof(tag));
        k_async_unlock();
        if (cb) {
            if (q && q->magic == kMagicQueue && q->ports[1]) {
                KraitAsyncCbOnly* node = (KraitAsyncCbOnly*)k_alloc(sizeof(KraitAsyncCbOnly));
                if (node) {
                    node->cb = cb;
                    node->async = async;
                    if (XTaskQueueSubmitCallback(q, 1u /* Completion */, node, k_async_cb_only_thunk) < 0) {
                        k_free(node);
                        cb(async);
                    }
                    return;
                }
            }
            cb(async);
        }
        return;
    }
    st->status = status;
    st->result_size = result_size;
    st->async = async;
    st->callback = async->callback;
    __atomic_store_n(&st->completed, 1u, __ATOMIC_RELEASE);
    __atomic_store_n(&st->result_ready, 1u, __ATOMIC_RELEASE);

    k_async_lock();
    k_copy(&async->internal[8], &result_size, sizeof(result_size));
    k_copy(&async->internal[16], &status, sizeof(status));
    k_copy(&flags, &async->internal[20], sizeof(flags));
    flags |= kAsyncFlagCompleted;
    if (!st->callback) {
        flags |= kAsyncFlagCallbackDone;
    }
    k_copy(&async->internal[20], &flags, sizeof(flags));
    if (!st->callback && (result_size == 0u || status < 0)) {
        KraitAsyncState* cur = 0;
        void* zero_ptr = 0;
        k_copy(&cur, &async->internal[0], sizeof(cur));
        if (cur == st) {
            k_copy(&async->internal[0], &zero_ptr, sizeof(zero_ptr));
            detached_block_ref = 1;
        }
    }
    k_async_unlock();

    if (!st->callback) {
        __atomic_store_n(&st->callback_done, 1u, __ATOMIC_RELEASE);
        if (st->complete_event) {
            SetEvent(st->complete_event);
        }
    } else {
        q = (KraitQueueObject*)async->queue;
        k_async_ref(st);
        if (q && q->magic == kMagicQueue && q->ports[1]) {
            if (XTaskQueueSubmitCallback(q, 1u /* Completion */, st, k_async_completion_thunk) < 0) {
                k_async_completion_thunk(st, 1u);
            }
        } else {
            k_async_completion_thunk(st, 0u);
        }
    }
    if (detached_block_ref) {
        k_async_release(st);
    }
    k_async_release(st);
}

static void k_tq_drain_port(KraitTaskNode** head, KraitTaskNode** tail) {
    KraitTaskNode* cur = *head;
    while (cur) {
        KraitTaskNode* next = cur->next;
        if (cur->owner_q) {
            XTaskQueueCloseHandle(cur->owner_q);
        }
        k_free(cur);
        cur = next;
    }
    *head = 0;
    *tail = 0;
}

static void k_port_destroy_final(KraitPortObject* p) {
    if (p->wake_event) {
        CloseHandle(p->wake_event);
        p->wake_event = 0;
    }
    k_tq_drain_port(&p->head, &p->tail);
    p->magic = 0u;
    DeleteCriticalSection(&p->cs);
    k_free(p);
}

static int k_port_pop_ready(KraitPortObject* p, void** ctx_out, KraitTaskQueueCallback* cb_out,
                            KraitQueueObject** owner_q_out, uint32_t* wait_ms_out) {
    uint64_t now = GetTickCount64();
    KraitTaskNode* prev = 0;
    KraitTaskNode* cur = p->head;
    uint32_t min_wait = 100u;

    while (cur) {
        if (cur->due_ms == 0u || cur->due_ms <= now) {
            if (prev) {
                prev->next = cur->next;
            } else {
                p->head = cur->next;
            }
            if (p->tail == cur) {
                p->tail = prev;
            }
            *ctx_out = cur->context;
            *cb_out = cur->cb;
            if (owner_q_out) {
                *owner_q_out = cur->owner_q;
            }
            k_free(cur);
            return 1;
        }
        {
            uint64_t rem = cur->due_ms - now;
            if (rem < (uint64_t)min_wait) {
                min_wait = (uint32_t)rem;
            }
        }
        prev = cur;
        cur = cur->next;
    }
    if (wait_ms_out) {
        *wait_ms_out = (min_wait == 0u) ? 1u : min_wait;
    }
    return 0;
}

static int k_port_is_tid_active(const KraitPortObject* p, uint32_t tid) {
    uint32_t i;
    for (i = 0u; i < kMaxThreadPoolWorkers; ++i) {
        if (p->active_tids[i] == tid) {
            return 1;
        }
    }
    return 0;
}

static uint32_t k_port_worker_proc(void* param) {
    KraitPortObject* p = (KraitPortObject*)param;
    uint32_t tid = GetCurrentThreadId();
    for (;;) {
        void* ctx = 0;
        KraitTaskQueueCallback cb = 0;
        KraitQueueObject* owner_q = 0;
        uint32_t wait_ms = 100u;
        int got = 0;
        void* ev = 0;
        uint32_t tid_slot = kMaxThreadPoolWorkers;
        uint32_t i;

        EnterCriticalSection(&p->cs);
        if (p->shutdown) {
            int is_last = 0;
            if (p->wake_event) {
                SetEvent(p->wake_event);
            }
            if (p->workers_alive > 0u) {
                p->workers_alive -= 1u;
            }
            is_last = (p->workers_alive == 0u) ? 1 : 0;
            LeaveCriticalSection(&p->cs);
            /* Last exiting worker owns final teardown so caller never deletes an active critical section. */
            if (is_last) {
                k_port_destroy_final(p);
            }
            return 0u;
        }
        got = k_port_pop_ready(p, &ctx, &cb, &owner_q, &wait_ms);
        ev = p->wake_event;
        if (got) {
            p->workers_busy += 1u;
            for (i = 0u; i < kMaxThreadPoolWorkers; ++i) {
                if (p->active_tids[i] == 0u) {
                    p->active_tids[i] = tid;
                    tid_slot = i;
                    break;
                }
            }
            if (owner_q && owner_q->magic == kMagicQueue) {
                __atomic_add_fetch(&owner_q->in_flight, 1, __ATOMIC_ACQ_REL);
            } else {
                owner_q = 0;
            }
        }
        LeaveCriticalSection(&p->cs);

        if (got) {
            uint8_t canceled = (owner_q && __atomic_load_n(&owner_q->terminated, __ATOMIC_ACQUIRE)) ? 1u : 0u;
            if (cb) {
                cb(ctx, canceled);
            }
            EnterCriticalSection(&p->cs);
            if (tid_slot < kMaxThreadPoolWorkers) {
                p->active_tids[tid_slot] = 0u;
            }
            if (p->workers_busy > 0u) {
                p->workers_busy -= 1u;
            }
            LeaveCriticalSection(&p->cs);
            if (owner_q) {
                __atomic_sub_fetch(&owner_q->in_flight, 1, __ATOMIC_ACQ_REL);
                XTaskQueueCloseHandle(owner_q);
            }
            continue;
        }
        if (ev) {
            WaitForSingleObject(ev, wait_ms);
        } else {
            Sleep(wait_ms);
        }
    }
}

static void k_port_maybe_spawn_worker_locked(KraitPortObject* p) {
    uint32_t max_workers = 0u;
    uint32_t slot = kMaxThreadPoolWorkers;
    uint32_t i;
    void* h;
    if (!p || p->shutdown) {
        return;
    }
    if (p->mode == kTqDispatchManual) {
        /* Manual mode is dispatched solely by XTaskQueueDispatch. */
        return;
    } else if (p->mode == kTqDispatchThreadPool) {
        max_workers = kMaxThreadPoolWorkers;
    } else if (p->mode == kTqDispatchSerializedThreadPool || p->mode == kTqDispatchImmediate) {
        max_workers = 1u;
    } else {
        return;
    }
    if (p->workers_alive != 0u && !(p->workers_busy >= p->workers_alive && p->workers_alive < max_workers)) {
        return;
    }
    for (i = 0u; i < kMaxThreadPoolWorkers; ++i) {
        if (!p->worker_threads[i]) {
            slot = i;
            break;
        }
    }
    if (slot >= kMaxThreadPoolWorkers) {
        return;
    }
    p->workers_alive += 1u;
    h = CreateThread(0, 0u, k_port_worker_proc, p, 0u, 0);
    if (!h) {
        p->workers_alive -= 1u;
        return;
    }
    p->worker_threads[slot] = h;
}

static KraitPortObject* k_port_create(uint32_t mode) {
    KraitPortObject* p = (KraitPortObject*)k_alloc(sizeof(KraitPortObject));
    if (!p) {
        return 0;
    }
    p->magic = kMagicPort;
    p->refs = 1;
    p->mode = mode;
    p->shutdown = 0u;
    p->inline_depth = 0u;
    p->workers_alive = 0u;
    p->workers_busy = 0u;
    InitializeCriticalSection(&p->cs);
    p->wake_event = CreateEventA(0, 0, 0, 0);
    p->head = 0;
    p->tail = 0;
    return p;
}

static void k_port_ref(KraitPortObject* p) {
    if (!p || p->magic != kMagicPort) {
        return;
    }
    EnterCriticalSection(&p->cs);
    p->refs += 1;
    LeaveCriticalSection(&p->cs);
}

static void k_port_unref(KraitPortObject* p) {
    int last = 0;
    int has_workers = 0;
    void* threads[kMaxThreadPoolWorkers];
    uint32_t i;
    if (!p || p->magic != kMagicPort) {
        return;
    }
    for (i = 0u; i < kMaxThreadPoolWorkers; ++i) {
        threads[i] = 0;
    }
    EnterCriticalSection(&p->cs);
    p->refs -= 1;
    if (p->refs <= 0) {
        last = 1;
        p->shutdown = 1u;
        has_workers = (p->workers_alive > 0u) ? 1 : 0;
        for (i = 0u; i < kMaxThreadPoolWorkers; ++i) {
            threads[i] = p->worker_threads[i];
            p->worker_threads[i] = 0;
        }
        /* Signal wake_event under the lock so worker teardown cannot close it first. */
        if (p->wake_event) {
            SetEvent(p->wake_event);
        }
    }
    LeaveCriticalSection(&p->cs);

    if (!last) {
        return;
    }
    for (i = 0u; i < kMaxThreadPoolWorkers; ++i) {
        if (threads[i]) {
            CloseHandle(threads[i]);
        }
    }
    if (has_workers) {
        return;
    }
    k_port_destroy_final(p);
}

static int k_queue_try_ref(KraitQueueObject* q) {
    int32_t cur;
    if (!q || q->magic != kMagicQueue) {
        return 0;
    }
    cur = __atomic_load_n(&q->refs, __ATOMIC_ACQUIRE);
    while (cur > 0) {
        if (__atomic_compare_exchange_n(&q->refs, &cur, cur + 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
            return 1;
        }
    }
    return 0;
}

static volatile uint32_t g_process_queue_lock = 0u;

static void k_proc_queue_lock(void) {
    while (__atomic_exchange_n(&g_process_queue_lock, 1u, __ATOMIC_ACQUIRE) != 0u) {
        Sleep(0u);
    }
}

static void k_proc_queue_unlock(void) {
    __atomic_store_n(&g_process_queue_lock, 0u, __ATOMIC_RELEASE);
}

static int32_t k_port_submit(KraitPortObject* p, uint32_t delay_ms, void* ctx, KraitTaskQueueCallback cb,
                             KraitQueueObject* q, uint32_t port_idx) {
    KraitTaskNode* node;
    int notify_monitor = 0;
    if (!cb || !p || p->magic != kMagicPort) {
        return kHrInvalidArg;
    }

    EnterCriticalSection(&p->cs);
    if (p->shutdown || (q && __atomic_load_n(&q->terminated, __ATOMIC_ACQUIRE))) {
        LeaveCriticalSection(&p->cs);
        return (int32_t)0x80004004u; /* E_ABORT */
    }
    if (p->mode == kTqDispatchImmediate && delay_ms == 0u) {
        if (p->inline_depth == 0u) {
            uint32_t iters = 0u;
            int has_more = 0;
            KraitQueueObject* pinned_q = 0;
            /* Hold temporary refs across inline execution in case the callback closes its queue. */
            if (q && !k_queue_try_ref(q)) {
                LeaveCriticalSection(&p->cs);
                return (int32_t)0x80004004u; /* E_ABORT */
            }
            pinned_q = q;
            p->refs += 1;
            p->inline_depth = 1u;
            if (pinned_q) {
                __atomic_add_fetch(&pinned_q->in_flight, 1, __ATOMIC_ACQ_REL);
            }
            LeaveCriticalSection(&p->cs);

            cb(ctx, 0u);
            if (pinned_q) {
                __atomic_sub_fetch(&pinned_q->in_flight, 1, __ATOMIC_ACQ_REL);
                XTaskQueueCloseHandle(pinned_q);
            }

            while (iters < kInlineTrampolineLimit) {
                void* next_ctx = 0;
                KraitTaskQueueCallback next_cb = 0;
                KraitQueueObject* next_q = 0;
                int got = 0;
                EnterCriticalSection(&p->cs);
                if (!p->shutdown && p->head && p->head->due_ms == 0u) {
                    KraitTaskNode* n = p->head;
                    p->head = n->next;
                    if (p->tail == n) {
                        p->tail = 0;
                    }
                    next_ctx = n->context;
                    next_cb = n->cb;
                    next_q = n->owner_q;
                    k_free(n);
                    got = 1;
                    if (next_q && next_q->magic == kMagicQueue) {
                        __atomic_add_fetch(&next_q->in_flight, 1, __ATOMIC_ACQ_REL);
                    } else {
                        next_q = 0;
                    }
                }
                LeaveCriticalSection(&p->cs);
                if (!got) {
                    break;
                }
                if (next_cb) {
                    uint8_t canceled = (next_q && __atomic_load_n(&next_q->terminated, __ATOMIC_ACQUIRE)) ? 1u : 0u;
                    next_cb(next_ctx, canceled);
                }
                if (next_q) {
                    __atomic_sub_fetch(&next_q->in_flight, 1, __ATOMIC_ACQ_REL);
                    XTaskQueueCloseHandle(next_q);
                }
                iters += 1u;
            }

            EnterCriticalSection(&p->cs);
            p->inline_depth = 0u;
            has_more = (!p->shutdown && p->head != 0);
            if (has_more) {
                k_port_maybe_spawn_worker_locked(p);
                if (p->wake_event) {
                    SetEvent(p->wake_event);
                }
            }
            LeaveCriticalSection(&p->cs);
            k_port_unref(p);
            return kHrOk;
        }
        /* Re-entrant submit on Immediate port: defer asynchronously to avoid unbounded recursion. */
        node = (KraitTaskNode*)k_alloc(sizeof(KraitTaskNode));
        if (!node) {
            LeaveCriticalSection(&p->cs);
            return kHrOutOfMemory;
        }
        node->context = ctx;
        node->cb = cb;
        if (q) {
            if (!k_queue_try_ref(q)) {
                k_free(node);
                LeaveCriticalSection(&p->cs);
                return (int32_t)0x80004004u; /* E_ABORT */
            }
            node->owner_q = q;
        } else {
            node->owner_q = 0;
        }
        node->due_ms = GetTickCount64() + 1u;
        node->next = 0;
        if (p->tail) {
            p->tail->next = node;
        } else {
            p->head = node;
        }
        p->tail = node;
        k_port_maybe_spawn_worker_locked(p);
        if (p->wake_event) {
            SetEvent(p->wake_event);
        }
        {
            KraitQueueObject* mon_q = 0;
            KraitTaskQueueMonitorCallback mon_cb = 0;
            void* mon_ctx = 0;
            if (q && q->magic == kMagicQueue && q->monitor_cb && k_queue_try_ref(q)) {
                mon_q = q;
                mon_cb = q->monitor_cb;
                mon_ctx = q->monitor_ctx;
            }
            LeaveCriticalSection(&p->cs);
            if (mon_q) {
                mon_cb(mon_ctx, mon_q, port_idx);
                XTaskQueueCloseHandle(mon_q);
            }
        }
        return kHrOk;
    }

    node = (KraitTaskNode*)k_alloc(sizeof(KraitTaskNode));
    if (!node) {
        LeaveCriticalSection(&p->cs);
        return kHrOutOfMemory;
    }
    node->context = ctx;
    node->cb = cb;
    if (q) {
        if (!k_queue_try_ref(q)) {
            k_free(node);
            LeaveCriticalSection(&p->cs);
            return (int32_t)0x80004004u; /* E_ABORT */
        }
        node->owner_q = q;
    } else {
        node->owner_q = 0;
    }
    node->due_ms = delay_ms ? (GetTickCount64() + (uint64_t)delay_ms) : 0u;
    node->next = 0;
    if (p->tail) {
        p->tail->next = node;
    } else {
        p->head = node;
    }
    p->tail = node;
    k_port_maybe_spawn_worker_locked(p);
    if (p->wake_event) {
        SetEvent(p->wake_event);
    }
    notify_monitor = 1;
    {
        KraitQueueObject* mon_q = 0;
        KraitTaskQueueMonitorCallback mon_cb = 0;
        void* mon_ctx = 0;
        if (notify_monitor && q && q->magic == kMagicQueue && q->monitor_cb && k_queue_try_ref(q)) {
            mon_q = q;
            mon_cb = q->monitor_cb;
            mon_ctx = q->monitor_ctx;
        }
        LeaveCriticalSection(&p->cs);
        if (mon_q) {
            mon_cb(mon_ctx, mon_q, port_idx);
            XTaskQueueCloseHandle(mon_q);
        }
    }
    return kHrOk;
}

static uint32_t k_waiter_thread_proc(void* param) {
    KraitWaiterNode* w = (KraitWaiterNode*)param;
    void* handles[2];
    handles[0] = w->stop_event;
    handles[1] = w->wait_handle;
    for (;;) {
        uint32_t res = WaitForMultipleObjects(2u, (const void* const*)handles, 0, kWaitInfinite);
        if (res == kWaitObject0 || __atomic_load_n(&w->stopped, __ATOMIC_ACQUIRE)) {
            break;
        }
        if (res == kWaitObject0 + 1u) {
            XTaskQueueSubmitCallback(w->queue, w->port, w->context, w->cb);
            break;
        }
        break;
    }
    return 0u;
}

static void k_queue_cleanup_waiters(KraitQueueObject* q) {
    KraitWaiterNode* cur;
    EnterCriticalSection(&q->waiter_cs);
    cur = q->waiters;
    q->waiters = 0;
    LeaveCriticalSection(&q->waiter_cs);
    while (cur) {
        KraitWaiterNode* next = cur->next;
        __atomic_store_n(&cur->stopped, 1u, __ATOMIC_RELEASE);
        if (cur->stop_event) {
            SetEvent(cur->stop_event);
        }
        if (cur->thread) {
            WaitForSingleObject(cur->thread, kWaitInfinite);
            CloseHandle(cur->thread);
        }
        if (cur->stop_event) {
            CloseHandle(cur->stop_event);
        }
        k_free(cur);
        cur = next;
    }
}

static int32_t k_tq_create_with_ports(KraitPortObject* work_port, KraitPortObject* comp_port, void** queue) {
    KraitQueueObject* q;
    if (!queue) {
        return kHrInvalidArg;
    }
    q = (KraitQueueObject*)k_alloc(sizeof(KraitQueueObject));
    if (!q) {
        return kHrOutOfMemory;
    }
    q->magic = kMagicQueue;
    q->refs = 1;
    q->terminated = 0u;
    q->in_flight = 0;
    q->ports[0] = work_port;
    q->ports[1] = comp_port;
    q->monitor_cb = 0;
    q->monitor_ctx = 0;
    InitializeCriticalSection(&q->waiter_cs);
    q->waiters = 0;
    *queue = q;
    return kHrOk;
}

static int32_t k_async_begin_internal(KraitAsyncBlock* async, void* context, const void* identity, const char* name,
                                      void* provider, size_t alloc_size) {
    KraitAsyncState* st;
    size_t total_size;
    uint32_t tag = kMagicAsyncState;
    int32_t pending = kHrPending;
    KraitAsyncProvider prov = (KraitAsyncProvider)(uintptr_t)provider;
    (void)name;
    if (!async) {
        return kHrInvalidArg;
    }
    if (!k_gs_check_add_overflow(sizeof(KraitAsyncState), alloc_size, &total_size)) {
        return kHrOutOfMemory;
    }
    st = (KraitAsyncState*)k_alloc(total_size);
    if (!st) {
        return kHrOutOfMemory;
    }
    st->magic = kMagicAsyncState;
    st->refs = 2; /* 1 owned by async->internal, 1 temp ref across Begin */
    st->context = (alloc_size > 0u) ? (void*)((uint8_t*)st + sizeof(KraitAsyncState)) : context;
    st->identity = identity;
    st->provider = prov;
    st->complete_event = CreateEventA(0, 1 /* manual reset */, 0, 0);
    st->status = kHrPending;
    st->result_size = 0u;
    st->completed = 0u;
    st->result_ready = 0u;
    st->callback_done = 0u;
    st->callback_tid = 0u;
    st->canceled = 0u;
    st->save_container_ref = 0;
    st->async = async;
    st->callback = async->callback;
    k_async_lock();
    k_zero(async->internal, sizeof(async->internal));
    k_copy(&async->internal[0], &st, sizeof(st));
    k_copy(&async->internal[16], &pending, sizeof(pending));
    k_copy(&async->internal[24], &tag, sizeof(tag));
    k_async_unlock();

    if (prov) {
        KraitAsyncProviderData pdata;
        int32_t hr;
        pdata.async = async;
        pdata.buffer_size = 0u;
        pdata.buffer = 0;
        pdata.context = st->context;
        hr = prov(KraitAsyncOp_Begin, &pdata);
        if (hr < 0 && hr != kHrPending) {
            k_complete_async(async, hr, 0u);
            k_async_release(st);
            return hr;
        }
    }
    k_async_release(st);
    return kHrOk;
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        k_ensure_save_root();
        OutputDebugStringA("[krait:xgameruntime] loaded offline-first PE32+ shim\n");
    }
    return 1;
}

int32_t XGameRuntimeInitialize(void) {
    g_initialized = 1u;
    k_ensure_save_root();
    krait_winhttp_decompress_install();
    OutputDebugStringA("[krait:xgameruntime] XGameRuntimeInitialize ok\n");
    return kHrOk;
}

void XGameRuntimeUninitialize(void) {
    g_initialized = 0u;
    OutputDebugStringA("[krait:xgameruntime] XGameRuntimeUninitialize\n");
}

int32_t XTaskQueueCreate(uint32_t work_mode, uint32_t completion_mode, void** queue) {
    KraitPortObject* wp;
    KraitPortObject* cp;
    int32_t hr;
    k_trace_hex2("[krait:xgameruntime] XTaskQueueCreate", (uint64_t)work_mode, (uint64_t)completion_mode);
    if (!queue || work_mode > kTqDispatchImmediate || completion_mode > kTqDispatchImmediate) {
        return kHrInvalidArg;
    }
    wp = k_port_create(work_mode);
    cp = k_port_create(completion_mode);
    if (!wp || !cp) {
        if (wp) {
            k_port_unref(wp);
        }
        if (cp) {
            k_port_unref(cp);
        }
        return kHrOutOfMemory;
    }
    hr = k_tq_create_with_ports(wp, cp, queue);
    if (hr != kHrOk) {
        k_port_unref(wp);
        k_port_unref(cp);
    }
    return hr;
}

int32_t XTaskQueueCreateComposite(void* work_port, void* completion_port, void** queue) {
    KraitPortObject* wp = (KraitPortObject*)work_port;
    KraitPortObject* cp = (KraitPortObject*)completion_port;
    int32_t hr;
    k_trace("[krait:xgameruntime] XTaskQueueCreateComposite\n");
    if (!queue) {
        return kHrInvalidArg;
    }
    if (wp && wp->magic == kMagicPort) {
        k_port_ref(wp);
    } else {
        wp = 0;
    }
    if (cp && cp->magic == kMagicPort) {
        k_port_ref(cp);
    } else {
        cp = 0;
    }
    hr = k_tq_create_with_ports(wp, cp, queue);
    if (hr != kHrOk) {
        if (wp) {
            k_port_unref(wp);
        }
        if (cp) {
            k_port_unref(cp);
        }
    }
    return hr;
}

int32_t XTaskQueueGetPort(void* queue, uint32_t port, void** port_handle) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    if (!q || q->magic != kMagicQueue || port >= 2u || !port_handle) {
        return kHrInvalidArg;
    }
    /* XTaskQueuePortHandle is borrowed from the queue (no CloseHandle API exists). */
    *port_handle = q->ports[port];
    return q->ports[port] ? kHrOk : kHrInvalidArg;
}

int32_t XTaskQueueDuplicateHandle(void* queue, void** duplicate) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    if (!q || q->magic != kMagicQueue || !duplicate || !k_queue_try_ref(q)) {
        return kHrInvalidArg;
    }
    *duplicate = q;
    return kHrOk;
}

void XTaskQueueCloseHandle(void* queue) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    if (!q || q->magic != kMagicQueue) {
        return;
    }
    if (__atomic_sub_fetch(&q->refs, 1, __ATOMIC_ACQ_REL) <= 0) {
        __atomic_store_n(&q->terminated, 1u, __ATOMIC_RELEASE);
        k_queue_cleanup_waiters(q);
        if (q->ports[0]) {
            k_port_unref(q->ports[0]);
            q->ports[0] = 0;
        }
        if (q->ports[1]) {
            k_port_unref(q->ports[1]);
            q->ports[1] = 0;
        }
        DeleteCriticalSection(&q->waiter_cs);
        q->magic = 0u;
        k_free(q);
    }
}

int32_t XTaskQueueSubmitCallback(void* queue, uint32_t port, void* context, KraitTaskQueueCallback cb) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    KraitPortObject* p = (q && q->magic == kMagicQueue && port < 2u) ? q->ports[port] : 0;
    k_trace("[krait:xgameruntime] XTaskQueueSubmitCallback\n");
    return k_port_submit(p, 0u, context, cb, q, port);
}

int32_t XTaskQueueSubmitDelayedCallback(void* queue, uint32_t port, uint32_t delay_ms, void* context,
                                        KraitTaskQueueCallback cb) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    KraitPortObject* p = (q && q->magic == kMagicQueue && port < 2u) ? q->ports[port] : 0;
    k_trace_hex2("[krait:xgameruntime] XTaskQueueSubmitDelayedCallback", (uint64_t)port, (uint64_t)delay_ms);
    return k_port_submit(p, delay_ms, context, cb, q, port);
}

uint8_t XTaskQueueDispatch(void* queue, uint32_t port, uint32_t timeout_ms) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    KraitPortObject* p;
    void* ctx = 0;
    KraitTaskQueueCallback cb = 0;
    KraitQueueObject* owner_q = 0;
    uint32_t wait_ms = 0u;
    void* ev = 0;
    int got = 0;
    k_trace("[krait:xgameruntime] XTaskQueueDispatch\n");
    if (!q || q->magic != kMagicQueue || port >= 2u) {
        return 0u;
    }
    p = q->ports[port];
    if (!p || p->magic != kMagicPort) {
        return 0u;
    }

    EnterCriticalSection(&p->cs);
    p->refs += 1;
    got = k_port_pop_ready(p, &ctx, &cb, &owner_q, &wait_ms);
    ev = p->wake_event;
    if (got && owner_q && owner_q->magic == kMagicQueue) {
        __atomic_add_fetch(&owner_q->in_flight, 1, __ATOMIC_ACQ_REL);
    } else {
        owner_q = 0;
    }
    LeaveCriticalSection(&p->cs);
    if (!got && timeout_ms > 0u && ev) {
        int infinite = (timeout_ms == kWaitInfinite) ? 1 : 0;
        uint64_t deadline = infinite ? 0u : (GetTickCount64() + (uint64_t)timeout_ms);
        for (;;) {
            uint32_t sleep_ms;
            int stop_wait = 0;
            EnterCriticalSection(&p->cs);
            stop_wait = (p->shutdown || __atomic_load_n(&q->terminated, __ATOMIC_ACQUIRE)) ? 1 : 0;
            LeaveCriticalSection(&p->cs);
            if (stop_wait) {
                break;
            }
            if (infinite) {
                sleep_ms = wait_ms;
            } else {
                uint64_t now = GetTickCount64();
                uint64_t remaining;
                if (now >= deadline) {
                    break;
                }
                remaining = deadline - now;
                sleep_ms = (remaining < (uint64_t)wait_ms) ? (uint32_t)remaining : wait_ms;
            }
            if (sleep_ms == 0u) {
                sleep_ms = 1u;
            }
            WaitForSingleObject(ev, sleep_ms);
            EnterCriticalSection(&p->cs);
            got = k_port_pop_ready(p, &ctx, &cb, &owner_q, &wait_ms);
            if (got && owner_q && owner_q->magic == kMagicQueue) {
                __atomic_add_fetch(&owner_q->in_flight, 1, __ATOMIC_ACQ_REL);
            } else {
                owner_q = 0;
            }
            stop_wait = (!got && (p->shutdown || __atomic_load_n(&q->terminated, __ATOMIC_ACQUIRE))) ? 1 : 0;
            LeaveCriticalSection(&p->cs);
            if (got || stop_wait) {
                break;
            }
        }
    }
    if (got && cb) {
        uint8_t canceled = (owner_q && __atomic_load_n(&owner_q->terminated, __ATOMIC_ACQUIRE)) ? 1u : 0u;
        cb(ctx, canceled);
    }
    if (owner_q) {
        __atomic_sub_fetch(&owner_q->in_flight, 1, __ATOMIC_ACQ_REL);
        XTaskQueueCloseHandle(owner_q);
    }
    k_port_unref(p);
    return got ? 1u : 0u;
}

int32_t XTaskQueueTerminate(void* queue, uint8_t wait, void* context, void (*cb)(void*)) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    k_trace_hex2("[krait:xgameruntime] XTaskQueueTerminate", (uint64_t)(uintptr_t)queue, (uint64_t)wait);
    if (q && q->magic == kMagicQueue && k_queue_try_ref(q)) {
        uint32_t i;
        uint32_t self_tid = GetCurrentThreadId();
        int on_own_worker = 0;
        KraitTaskNode* canceled_head = 0;
        KraitTaskNode* canceled_tail = 0;
        __atomic_store_n(&q->terminated, 1u, __ATOMIC_RELEASE);
        k_queue_cleanup_waiters(q);
        for (i = 0u; i < 2u; ++i) {
            KraitPortObject* p = q->ports[i];
            KraitTaskNode* prev = 0;
            KraitTaskNode* cur = 0;
            if (!p || p->magic != kMagicPort) {
                continue;
            }
            EnterCriticalSection(&p->cs);
            if (k_port_is_tid_active(p, self_tid)) {
                on_own_worker = 1;
            }
            cur = p->head;
            while (cur) {
                KraitTaskNode* next = cur->next;
                if (cur->owner_q == q) {
                    if (prev) {
                        prev->next = next;
                    } else {
                        p->head = next;
                    }
                    if (p->tail == cur) {
                        p->tail = prev;
                    }
                    cur->next = 0;
                    if (canceled_tail) {
                        canceled_tail->next = cur;
                    } else {
                        canceled_head = cur;
                    }
                    canceled_tail = cur;
                } else {
                    prev = cur;
                }
                cur = next;
            }
            if (p->wake_event) {
                SetEvent(p->wake_event);
            }
            LeaveCriticalSection(&p->cs);
        }
        while (canceled_head) {
            KraitTaskNode* node = canceled_head;
            KraitTaskQueueCallback node_cb = node->cb;
            void* node_ctx = node->context;
            KraitQueueObject* owner_q = node->owner_q;
            canceled_head = node->next;
            if (node_cb) {
                node_cb(node_ctx, 1u /* canceled */);
            }
            if (owner_q) {
                XTaskQueueCloseHandle(owner_q);
            }
            k_free(node);
        }
        if (wait && !on_own_worker) {
            uint32_t spins = 0u;
            while (__atomic_load_n(&q->in_flight, __ATOMIC_ACQUIRE) > 0 && spins < 5000u) {
                Sleep(1u);
                spins += 1u;
            }
        }
        if (cb) {
            cb(context);
        }
        XTaskQueueCloseHandle(q);
        return kHrOk;
    }
    if (cb) {
        cb(context);
    }
    return kHrOk;
}

int32_t XTaskQueueRegisterWaiter(void* queue, uint32_t port, void* wait_handle, void* context,
                                 KraitTaskQueueCallback cb, uint64_t* token) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    KraitWaiterNode* w;
    if (!q || q->magic != kMagicQueue || port >= 2u || !wait_handle || !cb || !token) {
        return kHrInvalidArg;
    }
    w = (KraitWaiterNode*)k_alloc(sizeof(KraitWaiterNode));
    if (!w) {
        return kHrOutOfMemory;
    }
    w->token = __atomic_add_fetch(&g_next_token, 1u, __ATOMIC_ACQ_REL);
    w->queue = q;
    w->port = port;
    w->wait_handle = wait_handle;
    w->stop_event = CreateEventA(0, 1 /* manual reset */, 0, 0);
    if (!w->stop_event) {
        k_free(w);
        return kHrOutOfMemory;
    }
    w->context = context;
    w->cb = cb;
    w->stopped = 0u;
    EnterCriticalSection(&q->waiter_cs);
    if (__atomic_load_n(&q->terminated, __ATOMIC_ACQUIRE) != 0u) {
        LeaveCriticalSection(&q->waiter_cs);
        CloseHandle(w->stop_event);
        k_free(w);
        return (int32_t)0x80004004u; /* E_ABORT */
    }
    w->next = q->waiters;
    q->waiters = w;
    w->thread = CreateThread(0, 0u, k_waiter_thread_proc, w, 0u, 0);
    if (!w->thread) {
        q->waiters = w->next;
        LeaveCriticalSection(&q->waiter_cs);
        CloseHandle(w->stop_event);
        k_free(w);
        return kHrOutOfMemory;
    }
    LeaveCriticalSection(&q->waiter_cs);
    *token = w->token;
    return kHrOk;
}

void XTaskQueueUnregisterWaiter(void* queue, uint64_t token) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    KraitWaiterNode* prev = 0;
    KraitWaiterNode* cur = 0;
    if (!q || q->magic != kMagicQueue || token == 0u) {
        return;
    }
    EnterCriticalSection(&q->waiter_cs);
    cur = q->waiters;
    while (cur) {
        if (cur->token == token) {
            if (prev) {
                prev->next = cur->next;
            } else {
                q->waiters = cur->next;
            }
            break;
        }
        prev = cur;
        cur = cur->next;
    }
    LeaveCriticalSection(&q->waiter_cs);
    if (cur) {
        __atomic_store_n(&cur->stopped, 1u, __ATOMIC_RELEASE);
        if (cur->stop_event) {
            SetEvent(cur->stop_event);
        }
        if (cur->thread) {
            WaitForSingleObject(cur->thread, kWaitInfinite);
            CloseHandle(cur->thread);
        }
        if (cur->stop_event) {
            CloseHandle(cur->stop_event);
        }
        k_free(cur);
    }
}

int32_t XTaskQueueRegisterMonitor(void* queue, void* context, KraitTaskQueueMonitorCallback cb, uint64_t* token) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    if (q && q->magic == kMagicQueue) {
        q->monitor_cb = cb;
        q->monitor_ctx = context;
    }
    if (token) {
        *token = 1u;
    }
    return kHrOk;
}

void XTaskQueueUnregisterMonitor(void* queue, uint64_t token) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    (void)token;
    if (q && q->magic == kMagicQueue) {
        q->monitor_cb = 0;
        q->monitor_ctx = 0;
    }
}

uint8_t XTaskQueueGetCurrentProcessTaskQueue(void** queue) {
    KraitQueueObject* q = 0;
    k_trace("[krait:xgameruntime] XTaskQueueGetCurrentProcessTaskQueue\n");
    if (!queue) {
        return 0u;
    }
    k_proc_queue_lock();
    if (g_process_queue && k_queue_try_ref(g_process_queue)) {
        q = g_process_queue;
    }
    k_proc_queue_unlock();
    if (!q) {
        void* created = 0;
        if (XTaskQueueCreate(kTqDispatchThreadPool, kTqDispatchThreadPool, &created) == kHrOk) {
            KraitQueueObject* discard = (KraitQueueObject*)created;
            k_proc_queue_lock();
            if (!g_process_queue) {
                g_process_queue = (KraitQueueObject*)created;
                __atomic_add_fetch(&g_process_queue->refs, 1, __ATOMIC_ACQ_REL);
                q = g_process_queue;
                discard = 0;
            } else if (k_queue_try_ref(g_process_queue)) {
                q = g_process_queue;
            }
            k_proc_queue_unlock();
            if (discard) {
                XTaskQueueCloseHandle(discard);
            }
        }
    }
    if (!q) {
        return 0u;
    }
    *queue = q;
    return 1u;
}

void XTaskQueueSetCurrentProcessTaskQueue(void* queue) {
    KraitQueueObject* new_q = (KraitQueueObject*)queue;
    KraitQueueObject* old_q;
    if (new_q && !k_queue_try_ref(new_q)) {
        new_q = 0;
    }
    k_proc_queue_lock();
    old_q = g_process_queue;
    g_process_queue = new_q;
    k_proc_queue_unlock();
    if (old_q) {
        XTaskQueueCloseHandle(old_q);
    }
}

static int k_async_is_ready(const KraitAsyncState* st) {
    if (__atomic_load_n(&st->callback_done, __ATOMIC_ACQUIRE) != 0u) {
        return 1;
    }
    if (__atomic_load_n(&st->result_ready, __ATOMIC_ACQUIRE) != 0u &&
        __atomic_load_n(&st->callback_tid, __ATOMIC_ACQUIRE) == GetCurrentThreadId()) {
        return 1;
    }
    return 0;
}

int32_t XAsyncGetStatus(KraitAsyncBlock* async, uint8_t wait) {
    KraitAsyncState* st;
    int32_t status = kHrPending;
    uint32_t flags = 0u;
    if (!async) {
        return kHrInvalidArg;
    }
    st = k_async_acquire_state(async);
    if (st) {
        if (!k_async_is_ready(st) && wait && st->complete_event) {
            WaitForSingleObject(st->complete_event, kWaitInfinite);
        }
        status = k_async_is_ready(st) ? st->status : kHrPending;
        k_async_release(st);
        return status;
    }
    if (k_async_read_meta(async, &status, 0, &flags) && (flags & kAsyncFlagCompleted) != 0u) {
        return status;
    }
    return kHrPending;
}

int32_t XAsyncGetResultSize(KraitAsyncBlock* async, size_t* size) {
    KraitAsyncState* st;
    int32_t status = kHrPending;
    size_t sz = 0u;
    uint32_t flags = 0u;
    if (!async || !size) {
        return kHrInvalidArg;
    }
    st = k_async_acquire_state(async);
    if (st) {
        if (!__atomic_load_n(&st->result_ready, __ATOMIC_ACQUIRE)) {
            *size = 0u;
            k_async_release(st);
            return kHrPending;
        }
        *size = st->result_size;
        status = st->status;
        k_async_release(st);
        return status;
    }
    if (k_async_read_meta(async, &status, &sz, &flags) && (flags & kAsyncFlagCompleted) != 0u) {
        *size = sz;
        return status;
    }
    *size = 0u;
    return kHrPending;
}

void XAsyncCancel(KraitAsyncBlock* async) {
    KraitAsyncState* st = k_async_acquire_state(async);
    k_trace("[krait:xgameruntime] XAsyncCancel\n");
    if (!st) {
        return;
    }
    if (__atomic_load_n(&st->completed, __ATOMIC_ACQUIRE) != 0u ||
        __atomic_exchange_n(&st->canceled, 1u, __ATOMIC_ACQ_REL) != 0u) {
        k_async_release(st);
        return;
    }
    if (st->provider) {
        KraitAsyncProviderData pdata;
        pdata.async = async;
        pdata.buffer_size = 0u;
        pdata.buffer = 0;
        pdata.context = st->context;
        st->provider(KraitAsyncOp_Cancel, &pdata);
    } else {
        k_complete_async(async, (int32_t)0x80004004u, 0u);
    }
    k_async_release(st);
}

int32_t XAsyncBegin(KraitAsyncBlock* async, void* context, const void* identity, const char* name, void* provider) {
    k_trace_str("[krait:xgameruntime] XAsyncBegin ", name);
    return k_async_begin_internal(async, context, identity, name, provider, 0u);
}

int32_t XAsyncBeginAlloc(KraitAsyncBlock* async, const void* identity, const char* name, void* provider,
                         size_t alloc_size) {
    k_trace_str("[krait:xgameruntime] XAsyncBeginAlloc ", name);
    k_trace_hex2("[krait:xgameruntime] XAsyncBeginAlloc args", (uint64_t)(uintptr_t)provider, (uint64_t)alloc_size);
    return k_async_begin_internal(async, 0, identity, name, provider, alloc_size);
}

void XAsyncComplete(KraitAsyncBlock* async, int32_t result, size_t result_size) {
    k_complete_async(async, result, result_size);
}

static void k_async_dowork_thunk(void* context, uint8_t canceled) {
    KraitAsyncState* st = (KraitAsyncState*)context;
    KraitAsyncBlock* async;
    if (!st || st->magic != kMagicAsyncState) {
        return;
    }
    async = st->async;
    if (!async) {
        k_async_release(st);
        return;
    }
    if (canceled) {
        k_complete_async(async, (int32_t)0x80004004u, 0u);
        k_async_release(st);
        return;
    }
    if (st->provider) {
        KraitAsyncProviderData pdata;
        int32_t hr;
        pdata.async = async;
        pdata.buffer_size = 0u;
        pdata.buffer = 0;
        pdata.context = st->context;
        hr = st->provider(KraitAsyncOp_DoWork, &pdata);
        if (hr < 0 && hr != kHrPending && !__atomic_load_n(&st->completed, __ATOMIC_ACQUIRE)) {
            XAsyncComplete(async, hr, 0u);
        }
        k_async_release(st);
        return;
    }
    k_complete_async(async, kHrOk, 0u);
    k_async_release(st);
}

int32_t XAsyncSchedule(KraitAsyncBlock* async, uint32_t delay_ms) {
    KraitQueueObject* q;
    KraitAsyncState* st;
    int owns_proc_q = 0;
    int32_t hr;
    k_trace_hex2("[krait:xgameruntime] XAsyncSchedule", (uint64_t)(uintptr_t)async, (uint64_t)delay_ms);
    if (!async) {
        return kHrInvalidArg;
    }
    st = k_async_acquire_state(async);
    if (!st) {
        return kHrInvalidArg;
    }
    q = (KraitQueueObject*)async->queue;
    if (!q || q->magic != kMagicQueue) {
        void* proc_q = 0;
        if (XTaskQueueGetCurrentProcessTaskQueue(&proc_q)) {
            q = (KraitQueueObject*)proc_q;
            owns_proc_q = 1;
        } else {
            q = 0;
        }
    }
    if (!q || q->magic != kMagicQueue || !q->ports[0]) {
        k_async_dowork_thunk(st, 0u);
        if (owns_proc_q) {
            XTaskQueueCloseHandle(q);
        }
        return kHrOk;
    }
    hr = XTaskQueueSubmitDelayedCallback(q, 0u /* Work */, delay_ms, st, k_async_dowork_thunk);
    if (owns_proc_q) {
        XTaskQueueCloseHandle(q);
    }
    if (hr < 0) {
        k_async_release(st);
    }
    return hr;
}

static int32_t k_async_run_provider(KraitAsyncOp op, const KraitAsyncProviderData* data) {
    if (op == KraitAsyncOp_DoWork && data && data->context) {
        KraitAsyncWorkCallback work = (KraitAsyncWorkCallback)(uintptr_t)data->context;
        int32_t hr = work(data->async);
        XAsyncComplete(data->async, hr, 0u);
        return hr;
    }
    return kHrOk;
}

int32_t XAsyncRun(KraitAsyncBlock* async, KraitAsyncWorkCallback work) {
    int32_t hr;
    k_trace("[krait:xgameruntime] XAsyncRun\n");
    if (!async || !work) {
        return kHrInvalidArg;
    }
    hr = XAsyncBegin(async, (void*)(uintptr_t)work, (const void*)(uintptr_t)work, "XAsyncRun",
                     (void*)(uintptr_t)k_async_run_provider);
    if (hr < 0) {
        return hr;
    }
    return XAsyncSchedule(async, 0u);
}

int32_t XAsyncGetResult(KraitAsyncBlock* async, const void* identity, size_t buf_size, void* buf, size_t* used) {
    KraitAsyncState* st;
    int32_t meta_status = kHrPending;
    uint32_t meta_flags = 0u;
    (void)identity;
    k_trace("[krait:xgameruntime] XAsyncGetResult\n");
    if (!async) {
        return kHrInvalidArg;
    }
    st = k_async_acquire_state(async);
    k_trace_hex2("[krait:xgameruntime] XAsyncGetResult", (uint64_t)buf_size, (uint64_t)(st ? st->result_size : 0u));
    if (!st) {
        if (used) {
            *used = 0u;
        }
        if (k_async_read_meta(async, &meta_status, 0, &meta_flags)) {
            return (meta_flags & kAsyncFlagCompleted) != 0u ? meta_status : kHrPending;
        }
        return kHrPending;
    }
    if (!__atomic_load_n(&st->result_ready, __ATOMIC_ACQUIRE)) {
        k_async_release(st);
        return kHrPending;
    }
    if (st->status < 0) {
        int32_t err = st->status;
        if (used) {
            *used = 0u;
        }
        k_async_release(st);
        return err;
    }
    if (st->provider && st->result_size > 0u) {
        KraitAsyncProviderData pdata;
        int32_t hr;
        KraitAsyncState* det;
        if (!buf || buf_size < st->result_size) {
            k_async_release(st);
            return kHrInvalidArg;
        }
        pdata.async = async;
        pdata.buffer_size = buf_size;
        pdata.buffer = buf;
        pdata.context = st->context;
        hr = st->provider(KraitAsyncOp_GetResult, &pdata);
        if (used) {
            *used = st->result_size;
        }
        det = k_async_detach_state(async);
        if (det) {
            k_async_release(det);
        }
        k_async_release(st);
        return hr;
    }
    if (used) {
        *used = st->result_size;
    }
    meta_status = st->status;
    {
        KraitAsyncState* det = k_async_detach_state(async);
        if (det) {
            k_async_release(det);
        }
    }
    k_async_release(st);
    return meta_status;
}

int32_t XUserAddAsync(uint32_t options, KraitAsyncBlock* async) {
    (void)options;
    k_trace("[krait:xgameruntime] XUserAddAsync\n");
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, sizeof(void*));
    return kHrOk;
}

int32_t XUserAddResult(KraitAsyncBlock* async, void** new_user) {
    KraitUserObject* u;
    (void)async;
    OutputDebugStringA("[krait:xgameruntime] XUserAddResult ok\n");
    if (!new_user) {
        return kHrInvalidArg;
    }
    u = (KraitUserObject*)k_alloc(sizeof(KraitUserObject));
    if (!u) {
        return kHrOutOfMemory;
    }
    u->magic = kMagicUser;
    u->refs = 1;
    u->xuid = k_resolve_xuid();
    *new_user = u;
    return kHrOk;
}

int32_t XUserDuplicateHandle(void* handle, void** duplicated) {
    KraitUserObject* u = (KraitUserObject*)handle;
    if (!u || u->magic != kMagicUser || !duplicated) {
        return kHrInvalidArg;
    }
    __atomic_add_fetch(&u->refs, 1, __ATOMIC_ACQ_REL);
    *duplicated = u;
    return kHrOk;
}

void XUserCloseHandle(void* user) {
    KraitUserObject* u = (KraitUserObject*)user;
    if (!u || u->magic != kMagicUser) {
        return;
    }
    if (__atomic_sub_fetch(&u->refs, 1, __ATOMIC_ACQ_REL) <= 0) {
        u->magic = 0u;
        k_free(u);
    }
}

int32_t XUserGetId(void* user, uint64_t* user_id) {
    KraitUserObject* u = (KraitUserObject*)user;
    if (!user_id) {
        return kHrInvalidArg;
    }
    *user_id = (u && u->magic == kMagicUser) ? u->xuid : k_resolve_xuid();
    return kHrOk;
}

int32_t XUserGetLocalId(void* user, uint64_t* local_id) {
    (void)user;
    if (!local_id) {
        return kHrInvalidArg;
    }
    *local_id = 1u;
    return kHrOk;
}

int32_t XUserGetGamertag(void* user, uint32_t component, size_t buf_size, char* buf, size_t* used) {
    char gt[64];
    uint32_t n;
    size_t len;
    (void)user;
    gt[0] = '\0';
    if (component == 1u) { /* XUserGamertagComponent::Modern */
        n = GetEnvironmentVariableA("KRAIT_MODERN_GAMERTAG", gt, (uint32_t)sizeof(gt));
        if (n == 0u || n >= (uint32_t)sizeof(gt)) {
            k_resolve_gamertag(gt, sizeof(gt));
        }
    } else if (component == 2u) { /* XUserGamertagComponent::ModernSuffix */
        n = GetEnvironmentVariableA("KRAIT_MODERN_GAMERTAG_SUFFIX", gt, (uint32_t)sizeof(gt));
        if (n >= (uint32_t)sizeof(gt)) {
            gt[0] = '\0';
        }
    } else if (component == 3u) { /* XUserGamertagComponent::UniqueModern */
        n = GetEnvironmentVariableA("KRAIT_UNIQUE_MODERN_GAMERTAG", gt, (uint32_t)sizeof(gt));
        if (n == 0u || n >= (uint32_t)sizeof(gt)) {
            k_resolve_gamertag(gt, sizeof(gt));
        }
    } else { /* XUserGamertagComponent::Classic */
        k_resolve_gamertag(gt, sizeof(gt));
    }
    len = k_strlen(gt);
    if (!buf || buf_size < len + 1u) {
        if (used) {
            *used = len + 1u;
        }
        return kHrInvalidArg;
    }
    k_copy(buf, gt, len + 1u);
    if (used) {
        *used = len + 1u;
    }
    return kHrOk;
}

int32_t XUserGetState(void* user, uint32_t* state) {
    (void)user;
    if (!state) {
        return kHrInvalidArg;
    }
    *state = 0u; /* XUserState::SignedIn */
    return kHrOk;
}

int32_t XUserGetAgeGroup(void* user, uint32_t* age_group) {
    (void)user;
    if (!age_group) {
        return kHrInvalidArg;
    }
    *age_group = 3u; /* Adult */
    return kHrOk;
}

int32_t XUserGetIsGuest(void* user, uint8_t* is_guest) {
    (void)user;
    if (!is_guest) {
        return kHrInvalidArg;
    }
    *is_guest = 0u;
    return kHrOk;
}

int32_t XUserGetLocale(size_t buf_size, char* buf) {
    size_t len = k_strlen(kDefaultLocale);
    if (!buf || buf_size < len + 1u) {
        return kHrInvalidArg;
    }
    k_copy(buf, kDefaultLocale, len + 1u);
    return kHrOk;
}

/* XUserGetTokenAndSignatureData (x64): { size_t tokenSize; size_t signatureSize; const char* token; const char* sig;
 * } */
static const size_t kTokenResultBytes = 64u;
#define kMaxTokenBytes 16384u
#define kMaxSigBytes 1024u

typedef struct KraitXUserTokenAndSigUtf16Data {
    size_t token_count;
    size_t signature_count;
    const uint16_t* token;
    const uint16_t* signature;
} KraitXUserTokenAndSigUtf16Data;

_Static_assert(sizeof(KraitXUserTokenAndSigUtf16Data) == 32, "KraitXUserTokenAndSigUtf16Data must be 32 bytes");

typedef struct KraitTokenAsyncCtx {
    KraitAsyncBlock* async;
    uint32_t is_utf16;
    int32_t status_hr;
    size_t token_len;
    size_t sig_len;
    size_t body_size;
    uint8_t* body_copy;
    char auth_dir[260];
    char method[32];
    char url[1024];
    char token[kMaxTokenBytes];
    char sig[kMaxSigBytes];
} KraitTokenAsyncCtx;

static volatile uint32_t g_auth_seq = 1u;

static void k_utf16_to_ascii_buf(const uint16_t* src, char* dst, size_t cap) {
    size_t i = 0u;
    if (cap == 0u) {
        return;
    }
    if (src) {
        while (src[i] != 0u && i + 1u < cap) {
            uint16_t ch = src[i];
            dst[i] = (ch < 128u) ? (char)ch : '?';
            ++i;
        }
    }
    dst[i] = '\0';
}

static size_t k_token_struct_bytes(uint32_t is_utf16, size_t tlen, size_t slen) {
    size_t bytes;
    if (is_utf16) {
        bytes = sizeof(KraitXUserTokenAndSigUtf16Data) + (tlen + 1u + slen + 1u) * sizeof(uint16_t);
    } else {
        bytes = 32u + (tlen + 1u) + (slen + 1u);
    }
    return (bytes < kTokenResultBytes) ? kTokenResultBytes : bytes;
}

static int32_t k_hex_val(char c) {
    if (c >= '0' && c <= '9') {
        return (int32_t)(c - '0');
    }
    if (c >= 'a' && c <= 'f') {
        return (int32_t)(c - 'a' + 10);
    }
    if (c >= 'A' && c <= 'F') {
        return (int32_t)(c - 'A' + 10);
    }
    return -1;
}

static void k_append_dec_u64(char* dst, size_t cap, size_t* pos, uint64_t v) {
    char rev[24];
    size_t ri = 0u;
    if (v == 0u) {
        if (*pos + 1u < cap) {
            dst[(*pos)++] = '0';
            dst[*pos] = '\0';
        }
        return;
    }
    while (v > 0u && ri < sizeof(rev)) {
        rev[ri++] = (char)('0' + (v % 10u));
        v /= 10u;
    }
    while (ri > 0u && *pos + 1u < cap) {
        dst[(*pos)++] = rev[--ri];
    }
    dst[*pos] = '\0';
}

static void k_parse_auth_resp(const char* raw, size_t len, int32_t* out_hr, char* tok, size_t tok_cap, size_t* tok_len,
                              char* sig, size_t sig_cap, size_t* sig_len) {
    size_t pos = 0u;
    *out_hr = kHrOk;
    *tok_len = 0u;
    *sig_len = 0u;
    tok[0] = '\0';
    sig[0] = '\0';
    while (pos < len) {
        size_t start = pos;
        size_t end;
        while (pos < len && raw[pos] != '\n' && raw[pos] != '\r') {
            ++pos;
        }
        end = pos;
        while (pos < len && (raw[pos] == '\n' || raw[pos] == '\r')) {
            ++pos;
        }
        if (end - start >= 7u && k_prefix_ci(raw + start, "status=")) {
            uint32_t val = 0u;
            size_t k = start + 7u;
            if (k + 1u < end && raw[k] == '0' && (raw[k + 1u] == 'x' || raw[k + 1u] == 'X')) {
                k += 2u;
            }
            for (; k < end; ++k) {
                int32_t d = k_hex_val(raw[k]);
                if (d < 0) {
                    break;
                }
                val = (val << 4) | (uint32_t)d;
            }
            *out_hr = (int32_t)val;
        } else if (end - start >= 6u && k_prefix_ci(raw + start, "token=")) {
            size_t n = end - (start + 6u);
            if (n >= tok_cap) {
                n = tok_cap - 1u;
            }
            if (n > 0u) {
                k_copy(tok, raw + start + 6u, n);
            }
            tok[n] = '\0';
            *tok_len = n;
        } else if (end - start >= 10u && k_prefix_ci(raw + start, "signature=")) {
            size_t n = end - (start + 10u);
            if (n >= sig_cap) {
                n = sig_cap - 1u;
            }
            if (n > 0u) {
                k_copy(sig, raw + start + 10u, n);
            }
            sig[n] = '\0';
            *sig_len = n;
        }
    }
}

static void k_hex_u32(char* out, uint32_t v);
static void k_append_str(char* dst, size_t cap, size_t* pos, const char* s);
static int32_t k_gs_write_all(void* fh, const uint8_t* data, size_t size);
static int32_t k_gs_read_all(void* fh, uint8_t* dst, size_t size);
static int32_t k_is_offline_env(void);

static int k_auth_broker_exchange(KraitTokenAsyncCtx* ctx) {
    char id_buf[32];
    char req_name[64];
    char tmp_name[64];
    char resp_name[64];
    char req_path[340];
    char tmp_path[340];
    char resp_path[340];
    char hdr[1280];
    size_t pos = 0u;
    uint32_t seq = __atomic_add_fetch(&g_auth_seq, 1u, __ATOMIC_RELAXED);
    uint32_t pid = GetCurrentProcessId();
    void* fh;
    uint32_t attempt;

    id_buf[0] = '\0';
    k_append_dec_u64(id_buf, sizeof(id_buf), &pos, (uint64_t)pid);
    k_append_str(id_buf, sizeof(id_buf), &pos, "_");
    k_append_dec_u64(id_buf, sizeof(id_buf), &pos, (uint64_t)seq);

    pos = 0u;
    req_name[0] = '\0';
    k_append_str(req_name, sizeof(req_name), &pos, "req_");
    k_append_str(req_name, sizeof(req_name), &pos, id_buf);
    k_append_str(req_name, sizeof(req_name), &pos, ".req");
    pos = 0u;
    tmp_name[0] = '\0';
    k_append_str(tmp_name, sizeof(tmp_name), &pos, "req_");
    k_append_str(tmp_name, sizeof(tmp_name), &pos, id_buf);
    k_append_str(tmp_name, sizeof(tmp_name), &pos, ".tmp");
    pos = 0u;
    resp_name[0] = '\0';
    k_append_str(resp_name, sizeof(resp_name), &pos, "resp_");
    k_append_str(resp_name, sizeof(resp_name), &pos, id_buf);
    k_append_str(resp_name, sizeof(resp_name), &pos, ".resp");

    k_path_join(tmp_path, sizeof(tmp_path), ctx->auth_dir, tmp_name);
    k_path_join(req_path, sizeof(req_path), ctx->auth_dir, req_name);
    k_path_join(resp_path, sizeof(resp_path), ctx->auth_dir, resp_name);

    pos = 0u;
    hdr[0] = '\0';
    k_append_str(hdr, sizeof(hdr), &pos, "KRAIT_AUTH_REQ_V1\nmethod=");
    k_append_str(hdr, sizeof(hdr), &pos, ctx->method[0] ? ctx->method : "GET");
    k_append_str(hdr, sizeof(hdr), &pos, "\nurl=");
    k_append_str(hdr, sizeof(hdr), &pos, ctx->url);
    k_append_str(hdr, sizeof(hdr), &pos, "\nbody_len=");
    k_append_dec_u64(hdr, sizeof(hdr), &pos, (uint64_t)ctx->body_size);
    k_append_str(hdr, sizeof(hdr), &pos, "\n\n");

    fh = CreateFileA(tmp_path, kGenericWrite, 0u, 0, kCreateAlways, kFileAttrNormal, 0);
    if (fh == kInvalidHandle) {
        return 0;
    }
    if (k_gs_write_all(fh, (const uint8_t*)hdr, pos) < 0) {
        CloseHandle(fh);
        DeleteFileA(tmp_path);
        return 0;
    }
    if (ctx->body_copy && ctx->body_size > 0u) {
        if (k_gs_write_all(fh, ctx->body_copy, ctx->body_size) < 0) {
            CloseHandle(fh);
            DeleteFileA(tmp_path);
            return 0;
        }
    }
    CloseHandle(fh);
    if (!MoveFileExA(tmp_path, req_path, kMoveFileReplaceExisting)) {
        DeleteFileA(tmp_path);
        return 0;
    }

    for (attempt = 0u; attempt < 10250u; ++attempt) {
        fh = CreateFileA(resp_path, kGenericRead, kFileShareRead, 0, kOpenExisting, kFileAttrNormal, 0);
        if (fh != kInvalidHandle) {
            int64_t fsz = 0;
            size_t cap = kMaxTokenBytes + kMaxSigBytes + 256u;
            char* buf = (char*)k_alloc(cap);
            if (buf && GetFileSizeEx(fh, &fsz) && fsz > 0) {
                size_t to_read = ((size_t)fsz >= cap) ? (cap - 1u) : (size_t)fsz;
                if (k_gs_read_all(fh, (uint8_t*)buf, to_read) == kHrOk) {
                    buf[to_read] = '\0';
                    CloseHandle(fh);
                    DeleteFileA(resp_path);
                    k_parse_auth_resp(buf, to_read, &ctx->status_hr, ctx->token, sizeof(ctx->token), &ctx->token_len,
                                      ctx->sig, sizeof(ctx->sig), &ctx->sig_len);
                    k_free(buf);
                    return 1;
                }
            }
            CloseHandle(fh);
            if (buf) {
                k_free(buf);
            }
            DeleteFileA(resp_path);
            return 0;
        }
        Sleep((attempt < 250u) ? 1u : 2u);
    }
    DeleteFileA(req_path);
    return 0;
}

static uint32_t k_token_worker_proc(void* param) {
    KraitAsyncState* st = (KraitAsyncState*)param;
    KraitTokenAsyncCtx* ctx;
    size_t result_bytes;
    if (!st || !st->context) {
        k_async_release(st);
        return 0u;
    }
    ctx = (KraitTokenAsyncCtx*)st->context;
    if (!k_auth_broker_exchange(ctx)) {
        ctx->token_len = k_resolve_online_token(ctx->token, sizeof(ctx->token));
        ctx->sig[0] = '\0';
        ctx->sig_len = 0u;
        ctx->status_hr = kHrOk;
    }
    if (ctx->body_copy) {
        k_free(ctx->body_copy);
        ctx->body_copy = 0;
        ctx->body_size = 0u;
    }
    result_bytes = (ctx->status_hr < 0) ? 0u : k_token_struct_bytes(ctx->is_utf16, ctx->token_len, ctx->sig_len);
    k_complete_async(ctx->async, ctx->status_hr, result_bytes);
    k_async_release(st);
    return 0u;
}

static int32_t k_start_token_async(uint32_t is_utf16, const char* method, const char* url, size_t body_size,
                                   const void* body, KraitAsyncBlock* async) {
    char auth_dir[260];
    uint32_t ad_len;
    int32_t hr;
    KraitAsyncState* st;
    KraitTokenAsyncCtx* ctx;
    if (!async) {
        return kHrInvalidArg;
    }
    hr = k_async_begin_internal(async, 0, (const void*)(uintptr_t)k_start_token_async, "XUserGetTokenAndSignature", 0,
                                sizeof(KraitTokenAsyncCtx));
    if (hr < 0) {
        return hr;
    }
    st = k_async_acquire_state(async);
    if (!st || !st->context) {
        k_async_release(st);
        return kHrOutOfMemory;
    }
    ctx = (KraitTokenAsyncCtx*)st->context;
    k_zero(ctx, sizeof(*ctx));
    ctx->async = async;
    ctx->is_utf16 = is_utf16;
    k_strcpy(ctx->method, sizeof(ctx->method), method ? method : "GET");
    k_strcpy(ctx->url, sizeof(ctx->url), url ? url : "");

    ad_len = 0u;
    if (!k_is_offline_env()) {
        ad_len = GetEnvironmentVariableA("KRAIT_AUTH_DIR", auth_dir, (uint32_t)sizeof(auth_dir));
    }
    if (ad_len > 0u && ad_len < (uint32_t)sizeof(auth_dir)) {
        void* th;
        k_normalize_env_path(auth_dir, ctx->auth_dir, sizeof(ctx->auth_dir));
        if (ctx->auth_dir[0] == '\0') {
            k_async_release(st);
            return kHrInvalidArg;
        }
        if (body && body_size > 0u && body_size <= 1048576u) {
            ctx->body_copy = (uint8_t*)k_alloc(body_size);
            if (ctx->body_copy) {
                k_copy(ctx->body_copy, body, body_size);
                ctx->body_size = body_size;
            }
        }
        k_async_ref(st);
        th = CreateThread(0, 0u, k_token_worker_proc, st, 0u, 0);
        if (th) {
            CloseHandle(th);
            k_async_release(st);
            return kHrOk;
        }
        k_async_release(st);
    }

    if (k_is_offline_env()) {
        static const int32_t kHrGameUserOffline = (int32_t)0x89235107u;
        ctx->token[0] = '\0';
        ctx->token_len = 0u;
        ctx->sig[0] = '\0';
        ctx->sig_len = 0u;
        ctx->status_hr = kHrGameUserOffline;
        k_async_release(st);
        k_complete_async(async, kHrGameUserOffline, 0u);
        return kHrOk;
    }

    ctx->token_len = k_resolve_online_token(ctx->token, sizeof(ctx->token));
    ctx->sig[0] = '\0';
    ctx->sig_len = 0u;
    ctx->status_hr = kHrOk;
    if (ctx->body_copy) {
        k_free(ctx->body_copy);
        ctx->body_copy = 0;
        ctx->body_size = 0u;
    }
    {
        size_t bytes = k_token_struct_bytes(is_utf16, ctx->token_len, ctx->sig_len);
        k_async_release(st);
        k_complete_async(async, kHrOk, bytes);
    }
    return kHrOk;
}

static int32_t k_token_res_size(KraitAsyncBlock* async, size_t* size, uint32_t is_utf16) {
    KraitAsyncState* st;
    if (!size) {
        return kHrInvalidArg;
    }
    st = k_async_acquire_state(async);
    if (st && !__atomic_load_n(&st->result_ready, __ATOMIC_ACQUIRE)) {
        *size = 0u;
        k_async_release(st);
        return kHrPending;
    }
    if (st && st->context) {
        KraitTokenAsyncCtx* ctx = (KraitTokenAsyncCtx*)st->context;
        int32_t hr = (ctx->status_hr < 0) ? ctx->status_hr : kHrOk;
        *size = (hr < 0) ? 0u : k_token_struct_bytes(is_utf16, ctx->token_len, ctx->sig_len);
        k_async_release(st);
        return hr;
    }
    k_async_release(st);
    {
        int32_t meta_status = kHrPending;
        uint32_t meta_flags = 0u;
        if (k_async_read_meta(async, &meta_status, 0, &meta_flags) && (meta_flags & kAsyncFlagCompleted) != 0u &&
            meta_status < 0) {
            *size = 0u;
            return meta_status;
        }
    }
    {
        char* tok = (char*)k_alloc(kMaxTokenBytes);
        if (!tok) {
            return kHrOutOfMemory;
        }
        size_t tlen = k_resolve_online_token(tok, kMaxTokenBytes);
        *size = k_token_struct_bytes(is_utf16, tlen, 0u);
        k_free(tok);
    }
    return kHrOk;
}

int32_t XUserGetTokenAndSignatureAsync(void* user, uint32_t options, const char* method, const char* url,
                                       size_t header_count, const void* headers, size_t body_size, const void* body,
                                       KraitAsyncBlock* async) {
    (void)user;
    (void)options;
    (void)header_count;
    (void)headers;
    return k_start_token_async(0u, method, url, body_size, body, async);
}

int32_t XUserGetTokenAndSignatureResultSize(KraitAsyncBlock* async, size_t* size) {
    return k_token_res_size(async, size, 0u);
}

int32_t XUserGetTokenAndSignatureResult(KraitAsyncBlock* async, size_t buf_size, void* buf, void** result,
                                        size_t* used) {
    uint8_t* base = (uint8_t*)buf;
    KraitAsyncState* st = k_async_acquire_state(async);
    const char* tok_src = "";
    const char* sig_src = "";
    size_t tlen = 0u;
    size_t slen = 0u;
    char* fallback = 0;
    if (st && !__atomic_load_n(&st->result_ready, __ATOMIC_ACQUIRE)) {
        k_async_release(st);
        return kHrPending;
    }
    if (st && st->context) {
        KraitTokenAsyncCtx* ctx = (KraitTokenAsyncCtx*)st->context;
        if (ctx->status_hr < 0) {
            int32_t hr = ctx->status_hr;
            k_async_release(st);
            return hr;
        }
        tok_src = ctx->token;
        tlen = ctx->token_len;
        sig_src = ctx->sig;
        slen = ctx->sig_len;
    } else {
        int32_t meta_status = kHrPending;
        uint32_t meta_flags = 0u;
        if (k_async_read_meta(async, &meta_status, 0, &meta_flags) && (meta_flags & kAsyncFlagCompleted) != 0u &&
            meta_status < 0) {
            k_async_release(st);
            return meta_status;
        }
        fallback = (char*)k_alloc(kMaxTokenBytes);
        if (!fallback) {
            k_async_release(st);
            return kHrOutOfMemory;
        }
        tlen = k_resolve_online_token(fallback, kMaxTokenBytes);
        tok_src = fallback;
    }
    {
        size_t needed = k_token_struct_bytes(0u, tlen, slen);
        size_t tok_sz = tlen + 1u;
        size_t sig_sz = slen + 1u;
        const char* tok_ptr;
        const char* sig_ptr;
        if (!buf || buf_size < needed) {
            k_free(fallback);
            k_async_release(st);
            return kHrInsufficientBuffer;
        }
        k_zero(buf, needed);
        tok_ptr = (const char*)(base + 32u);
        if (tlen > 0u) {
            k_copy(base + 32u, tok_src, tlen + 1u);
        }
        sig_ptr = (const char*)(base + 32u + tlen + 1u);
        if (slen > 0u) {
            k_copy(base + 32u + tlen + 1u, sig_src, slen + 1u);
        }
        k_copy(base + 0u, &tok_sz, sizeof(tok_sz));
        k_copy(base + 8u, &sig_sz, sizeof(sig_sz));
        k_copy(base + 16u, &tok_ptr, sizeof(tok_ptr));
        k_copy(base + 24u, &sig_ptr, sizeof(sig_ptr));
        if (result) {
            *result = buf;
        }
        if (used) {
            *used = needed;
        }
    }
    k_free(fallback);
    if (st) {
        KraitAsyncState* det = k_async_detach_state(async);
        if (det) {
            k_async_release(det);
        }
        k_async_release(st);
    }
    return kHrOk;
}

int32_t XUserGetTokenAndSignatureUtf16Async(void* user, uint32_t options, const uint16_t* method, const uint16_t* url,
                                            size_t header_count, const void* headers, size_t body_size,
                                            const void* body, KraitAsyncBlock* async) {
    char m_buf[32];
    char u_buf[1024];
    (void)user;
    (void)options;
    (void)header_count;
    (void)headers;
    k_utf16_to_ascii_buf(method, m_buf, sizeof(m_buf));
    k_utf16_to_ascii_buf(url, u_buf, sizeof(u_buf));
    return k_start_token_async(1u, m_buf, u_buf, body_size, body, async);
}

int32_t XUserGetTokenAndSignatureUtf16ResultSize(KraitAsyncBlock* async, size_t* size) {
    return k_token_res_size(async, size, 1u);
}

int32_t XUserGetTokenAndSignatureUtf16Result(KraitAsyncBlock* async, size_t buf_size, void* buf, void** result,
                                             size_t* used) {
    uint8_t* base = (uint8_t*)buf;
    KraitAsyncState* st = k_async_acquire_state(async);
    const char* tok_src = "";
    const char* sig_src = "";
    size_t tlen = 0u;
    size_t slen = 0u;
    char* fallback = 0;
    if (st && !__atomic_load_n(&st->result_ready, __ATOMIC_ACQUIRE)) {
        k_async_release(st);
        return kHrPending;
    }
    if (st && st->context) {
        KraitTokenAsyncCtx* ctx = (KraitTokenAsyncCtx*)st->context;
        if (ctx->status_hr < 0) {
            int32_t hr = ctx->status_hr;
            k_async_release(st);
            return hr;
        }
        tok_src = ctx->token;
        tlen = ctx->token_len;
        sig_src = ctx->sig;
        slen = ctx->sig_len;
    } else {
        int32_t meta_status = kHrPending;
        uint32_t meta_flags = 0u;
        if (k_async_read_meta(async, &meta_status, 0, &meta_flags) && (meta_flags & kAsyncFlagCompleted) != 0u &&
            meta_status < 0) {
            k_async_release(st);
            return meta_status;
        }
        fallback = (char*)k_alloc(kMaxTokenBytes);
        if (!fallback) {
            k_async_release(st);
            return kHrOutOfMemory;
        }
        tlen = k_resolve_online_token(fallback, kMaxTokenBytes);
        tok_src = fallback;
    }
    {
        size_t needed = k_token_struct_bytes(1u, tlen, slen);
        KraitXUserTokenAndSigUtf16Data data;
        uint16_t* tok_dst;
        uint16_t* sig_dst;
        size_t i;
        if (!buf || buf_size < needed) {
            k_free(fallback);
            k_async_release(st);
            return kHrInsufficientBuffer;
        }
        k_zero(buf, needed);
        tok_dst = (uint16_t*)(base + sizeof(KraitXUserTokenAndSigUtf16Data));
        for (i = 0u; i < tlen; ++i) {
            tok_dst[i] = (uint16_t)(uint8_t)tok_src[i];
        }
        tok_dst[tlen] = 0u;
        sig_dst = tok_dst + tlen + 1u;
        for (i = 0u; i < slen; ++i) {
            sig_dst[i] = (uint16_t)(uint8_t)sig_src[i];
        }
        sig_dst[slen] = 0u;
        data.token_count = tlen + 1u;
        data.signature_count = slen + 1u;
        data.token = tok_dst;
        data.signature = sig_dst;
        k_copy(base, &data, sizeof(data));
        if (result) {
            *result = buf;
        }
        if (used) {
            *used = needed;
        }
    }
    k_free(fallback);
    if (st) {
        KraitAsyncState* det = k_async_detach_state(async);
        if (det) {
            k_async_release(det);
        }
        k_async_release(st);
    }
    return kHrOk;
}

int32_t XUserCheckPrivilege(void* user, uint32_t options, uint32_t privilege, uint8_t* has_privilege,
                            uint32_t* reason) {
    (void)user;
    (void)options;
    (void)privilege;
    if (has_privilege) {
        *has_privilege = 1u;
    }
    if (reason) {
        *reason = 0u;
    }
    return kHrOk;
}

int32_t XUserRegisterForChangeEvent(void* queue, void* context, void* cb, uint64_t* token) {
    (void)queue;
    (void)context;
    (void)cb;
    if (token) {
        *token = 1u;
    }
    return kHrOk;
}

uint8_t XUserUnregisterForChangeEvent(uint64_t token, uint8_t wait) {
    (void)token;
    (void)wait;
    return 1u;
}

static void k_gs_scan_container(const char* dir, const char* name, KraitGameSaveContainerInfo* out_info) {
    char pattern[560];
    KraitWin32FindDataA fd;
    void* h;
    uint32_t blob_count = 0u;
    uint64_t total_size = 0u;
    int64_t latest_mtime = 0;

    k_zero(out_info, sizeof(*out_info));
    out_info->name = name;
    out_info->display_name = name;
    k_path_join(pattern, sizeof(pattern), dir, "*");
    h = FindFirstFileA(pattern, &fd);
    if (h == kInvalidHandle) {
        return;
    }
    do {
        if ((fd.attributes & kFileAttrDirectory) != 0u || fd.file_name[0] == '.') {
            continue;
        }
        blob_count += 1u;
        total_size += ((uint64_t)fd.file_size_high << 32) | (uint64_t)fd.file_size_low;
        {
            int64_t mt = k_filetime_to_unix(&fd.last_write_time);
            if (mt > latest_mtime) {
                latest_mtime = mt;
            }
        }
    } while (FindNextFileA(h, &fd));
    FindClose(h);

    out_info->blob_count = blob_count;
    out_info->total_size = total_size;
    out_info->last_modified_time = latest_mtime;
    out_info->needs_sync = 0u;
}

static int32_t k_gs_delete_dir_contents(const char* dir) {
    char pattern[560];
    KraitWin32FindDataA fd;
    void* h;
    k_path_join(pattern, sizeof(pattern), dir, "*");
    h = FindFirstFileA(pattern, &fd);
    if (h == kInvalidHandle) {
        return kHrGsContainerNotFound;
    }
    do {
        char child[560];
        if (k_streq(fd.file_name, ".") || k_streq(fd.file_name, "..")) {
            continue;
        }
        k_path_join(child, sizeof(child), dir, fd.file_name);
        if ((fd.attributes & kFileAttrDirectory) != 0u) {
            (void)k_gs_delete_dir_contents(child);
        } else {
            DeleteFileA(child);
        }
    } while (FindNextFileA(h, &fd));
    FindClose(h);
    return RemoveDirectoryA(dir) ? kHrOk : kHrGsContainerNotFound;
}

int32_t XGameSaveInitializeProvider(void* user, const char* scid, uint8_t sync_on_demand, void** provider) {
    KraitSaveProvider* p;
    (void)user;
    (void)scid;
    (void)sync_on_demand;
    OutputDebugStringA("[krait:xgameruntime] XGameSaveInitializeProvider\n");
    if (!provider) {
        return kHrInvalidArg;
    }
    k_ensure_save_root();
    p = (KraitSaveProvider*)k_alloc(sizeof(KraitSaveProvider));
    if (!p) {
        return kHrOutOfMemory;
    }
    p->magic = kMagicProvider;
    k_strcpy(p->root_dir, sizeof(p->root_dir), g_save_root);
    *provider = p;
    return kHrOk;
}

int32_t XGameSaveInitializeProviderAsync(void* user, const char* scid, uint8_t sync_on_demand, KraitAsyncBlock* async) {
    (void)user;
    (void)scid;
    (void)sync_on_demand;
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, sizeof(void*));
    return kHrOk;
}

int32_t XGameSaveInitializeProviderResult(KraitAsyncBlock* async, void** provider) {
    (void)async;
    return XGameSaveInitializeProvider(0, 0, 0u, provider);
}

void XGameSaveCloseProvider(void* provider) {
    KraitSaveProvider* p = (KraitSaveProvider*)provider;
    if (p && p->magic == kMagicProvider) {
        p->magic = 0u;
        k_free(p);
    }
}

int32_t XGameSaveDeleteContainer(void* provider, const char* name) {
    KraitSaveProvider* p = (KraitSaveProvider*)provider;
    char dir[520];
    int32_t hr;
    if (!p || p->magic != kMagicProvider || !k_gs_valid_rel_name(name)) {
        return kHrInvalidArg;
    }
    k_path_join(dir, sizeof(dir), p->root_dir, name);
    hr = k_gs_delete_dir_contents(dir);
    if (hr == kHrOk) {
        k_emit_save_dirty(name);
    }
    return hr;
}

int32_t XGameSaveDeleteContainerAsync(void* provider, const char* name, KraitAsyncBlock* async) {
    KraitSaveProvider* p = (KraitSaveProvider*)provider;
    KraitSaveDeleteAsyncCtx* ctx;
    int32_t hr;
    if (!p || p->magic != kMagicProvider || !name || !async) {
        return kHrInvalidArg;
    }
    hr = k_async_begin_internal(async, 0, (const void*)(uintptr_t)XGameSaveDeleteContainerAsync,
                                "XGameSaveDeleteContainerAsync", 0, sizeof(KraitSaveDeleteAsyncCtx));
    if (hr < 0) {
        return hr;
    }
    {
        KraitAsyncState* st = k_async_acquire_state(async);
        if (!st || !st->context) {
            k_async_release(st);
            return kHrOutOfMemory;
        }
        ctx = (KraitSaveDeleteAsyncCtx*)st->context;
        ctx->provider = p;
        k_strcpy(ctx->name, sizeof(ctx->name), name);
        hr = XGameSaveDeleteContainer(p, ctx->name);
        k_async_release(st);
    }
    k_complete_async(async, hr, 0u);
    return kHrOk;
}

int32_t XGameSaveDeleteContainerResult(KraitAsyncBlock* async) {
    return XAsyncGetStatus(async, 0u);
}

int32_t XGameSaveGetContainerInfo(void* provider, const char* name, void* context, KraitSaveContainerInfoCb callback) {
    KraitSaveProvider* p = (KraitSaveProvider*)provider;
    KraitGameSaveContainerInfo info;
    char dir[520];
    KraitWin32FindDataA fd;
    void* h;
    if (!p || p->magic != kMagicProvider || !k_gs_valid_rel_name(name) || !callback) {
        return kHrInvalidArg;
    }
    k_path_join(dir, sizeof(dir), p->root_dir, name);
    h = FindFirstFileA(dir, &fd);
    if (h == kInvalidHandle) {
        return kHrGsContainerNotFound;
    }
    FindClose(h);
    if ((fd.attributes & kFileAttrDirectory) == 0u) {
        return kHrGsContainerNotFound;
    }
    k_gs_scan_container(dir, name, &info);
    (void)callback(&info, context);
    return kHrOk;
}

static int k_gs_enum_containers_recursive(const char* root_dir, const char* rel_slash, const char* prefix_filter,
                                          void* ctx, KraitSaveContainerInfoCb cb, uint32_t depth) {
    char pattern[560];
    KraitWin32FindDataA fd;
    void* h;
    int has_subdirs = 0;
    int has_files = 0;
    int keep_going = 1;

    if (depth > 8u) {
        return 1;
    }
    k_path_join(pattern, sizeof(pattern), root_dir, "*");
    h = FindFirstFileA(pattern, &fd);
    if (h == kInvalidHandle) {
        return 1;
    }
    do {
        if (fd.file_name[0] == '.') {
            continue;
        }
        if ((fd.attributes & kFileAttrDirectory) != 0u) {
            char child_dir[560];
            char child_rel[260];
            size_t pos = 0u;
            has_subdirs = 1;
            k_path_join(child_dir, sizeof(child_dir), root_dir, fd.file_name);
            if (rel_slash && rel_slash[0] != '\0') {
                size_t rl = k_strlen(rel_slash);
                size_t i;
                for (i = 0u; i < rl && pos + 1u < sizeof(child_rel); ++i) {
                    child_rel[pos++] = rel_slash[i];
                }
                if (pos + 1u < sizeof(child_rel)) {
                    child_rel[pos++] = '/';
                }
            }
            {
                size_t fl = k_strlen(fd.file_name);
                size_t i;
                for (i = 0u; i < fl && pos + 1u < sizeof(child_rel); ++i) {
                    child_rel[pos++] = fd.file_name[i];
                }
                child_rel[pos] = '\0';
            }
            if (!k_gs_enum_containers_recursive(child_dir, child_rel, prefix_filter, ctx, cb, depth + 1u)) {
                keep_going = 0;
                break;
            }
        } else {
            has_files = 1;
        }
    } while (FindNextFileA(h, &fd));
    FindClose(h);

    if (keep_going && rel_slash && rel_slash[0] != '\0' && (has_files || !has_subdirs)) {
        if (k_prefix_ci(rel_slash, prefix_filter)) {
            KraitGameSaveContainerInfo info;
            k_gs_scan_container(root_dir, rel_slash, &info);
            if (!cb(&info, ctx)) {
                return 0;
            }
        }
    }
    return keep_going;
}

int32_t XGameSaveEnumerateContainerInfoByName(void* provider, const char* container_name_prefix, void* ctx,
                                              KraitSaveContainerInfoCb cb) {
    KraitSaveProvider* p = (KraitSaveProvider*)provider;
    if (!p || p->magic != kMagicProvider || !cb) {
        return kHrInvalidArg;
    }
    (void)k_gs_enum_containers_recursive(p->root_dir, "", container_name_prefix, ctx, cb, 0u);
    return kHrOk;
}

int32_t XGameSaveEnumerateContainerInfo(void* provider, void* ctx, KraitSaveContainerInfoCb cb) {
    return XGameSaveEnumerateContainerInfoByName(provider, 0, ctx, cb);
}

int32_t XGameSaveCreateContainer(void* provider, const char* name, void** container) {
    KraitSaveProvider* p = (KraitSaveProvider*)provider;
    KraitSaveContainer* c;
    if (!p || p->magic != kMagicProvider || !k_gs_valid_rel_name(name) || !container) {
        return kHrInvalidArg;
    }
    c = (KraitSaveContainer*)k_alloc(sizeof(KraitSaveContainer));
    if (!c) {
        return kHrOutOfMemory;
    }
    c->magic = kMagicContainer;
    c->refs = 1;
    c->provider = p;
    k_strcpy(c->name, sizeof(c->name), name);
    k_path_join(c->dir, sizeof(c->dir), p->root_dir, name);
    k_mkdir_recursive(c->dir);
    *container = c;
    return kHrOk;
}

void XGameSaveCloseContainer(void* container) {
    k_gs_container_release((KraitSaveContainer*)container);
}

int32_t XGameSaveEnumerateBlobInfoByName(void* container, const char* blob_name_prefix, void* ctx,
                                         KraitSaveBlobInfoCb cb) {
    KraitSaveContainer* c = (KraitSaveContainer*)container;
    char pattern[560];
    KraitWin32FindDataA fd;
    void* h;
    if (!c || c->magic != kMagicContainer || !cb) {
        return kHrInvalidArg;
    }
    k_path_join(pattern, sizeof(pattern), c->dir, "*");
    h = FindFirstFileA(pattern, &fd);
    if (h == kInvalidHandle) {
        return kHrOk;
    }
    do {
        KraitGameSaveBlobInfo info;
        if ((fd.attributes & kFileAttrDirectory) != 0u) {
            continue;
        }
        if (fd.file_name[0] == '.') {
            continue;
        }
        if (!k_prefix_ci(fd.file_name, blob_name_prefix)) {
            continue;
        }
        info.name = fd.file_name;
        info.size = fd.file_size_low;
        if (!cb(&info, ctx)) {
            break;
        }
    } while (FindNextFileA(h, &fd));
    FindClose(h);
    return kHrOk;
}

int32_t XGameSaveEnumerateBlobInfo(void* container, void* ctx, KraitSaveBlobInfoCb cb) {
    return XGameSaveEnumerateBlobInfoByName(container, 0, ctx, cb);
}

static void k_gs_free_ops(KraitSaveUpdate* u) {
    KraitSaveOp* cur = u->ops_head;
    u->ops_head = 0;
    u->ops_tail = 0;
    while (cur) {
        KraitSaveOp* next = cur->next;
        if (cur->data) {
            k_free(cur->data);
        }
        k_free(cur);
        cur = next;
    }
}

static int32_t k_gs_write_all(void* fh, const uint8_t* data, size_t size) {
    static const size_t kChunkMax = 0x01000000u; /* 16 MiB */
    size_t offset = 0u;
    while (offset < size) {
        size_t rem = size - offset;
        uint32_t chunk = (rem > kChunkMax) ? (uint32_t)kChunkMax : (uint32_t)rem;
        uint32_t written = 0u;
        if (!WriteFile(fh, data + offset, chunk, &written, 0) || written == 0u) {
            return kHrOutOfMemory;
        }
        offset += (size_t)written;
    }
    return kHrOk;
}

static int32_t k_gs_read_all(void* fh, uint8_t* dst, size_t size) {
    static const size_t kChunkMax = 0x01000000u; /* 16 MiB */
    size_t offset = 0u;
    while (offset < size) {
        size_t rem = size - offset;
        uint32_t chunk = (rem > kChunkMax) ? (uint32_t)kChunkMax : (uint32_t)rem;
        uint32_t read_bytes = 0u;
        if (!ReadFile(fh, dst + offset, chunk, &read_bytes, 0) || read_bytes == 0u) {
            return kHrGsBlobNotFound;
        }
        offset += (size_t)read_bytes;
    }
    return kHrOk;
}

static uint64_t k_gs_dir_bytes(const char* dir, uint32_t depth) {
    char pattern[560];
    KraitWin32FindDataA fd;
    void* h;
    uint64_t total = 0u;
    if (!dir || dir[0] == '\0' || depth > 8u) {
        return 0u;
    }
    k_path_join(pattern, sizeof(pattern), dir, "*");
    h = FindFirstFileA(pattern, &fd);
    if (h == kInvalidHandle) {
        return 0u;
    }
    do {
        if (k_streq(fd.file_name, ".") || k_streq(fd.file_name, "..")) {
            continue;
        }
        if ((fd.attributes & kFileAttrDirectory) != 0u) {
            char child[560];
            k_path_join(child, sizeof(child), dir, fd.file_name);
            total += k_gs_dir_bytes(child, depth + 1u);
        } else {
            total += ((uint64_t)fd.file_size_high << 32) | (uint64_t)fd.file_size_low;
        }
    } while (FindNextFileA(h, &fd));
    FindClose(h);
    return total;
}

int64_t krait_gs_remaining_quota_bytes(void) {
    static const uint64_t kTotalQuota = 268435456ULL; /* 256 MiB */
    uint64_t used;
    k_ensure_save_root();
    used = k_gs_dir_bytes(g_save_root, 0u);
    if (used >= kTotalQuota) {
        return 0LL;
    }
    return (int64_t)(kTotalQuota - used);
}

static void k_gs_append_op(KraitSaveUpdate* u, KraitSaveOp* op) {
    op->next = 0;
    if (u->ops_tail) {
        u->ops_tail->next = op;
    } else {
        u->ops_head = op;
    }
    u->ops_tail = op;
}

int32_t XGameSaveCreateUpdate(void* container, const char* display_name, void** update) {
    KraitSaveContainer* c = (KraitSaveContainer*)container;
    KraitSaveUpdate* u;
    (void)display_name;
    if (!c || c->magic != kMagicContainer || !update) {
        return kHrInvalidArg;
    }
    u = (KraitSaveUpdate*)k_alloc(sizeof(KraitSaveUpdate));
    if (!u) {
        return kHrOutOfMemory;
    }
    u->magic = kMagicUpdate;
    k_gs_container_ref(c);
    u->container = c;
    u->ops_head = 0;
    u->ops_tail = 0;
    *update = u;
    return kHrOk;
}

int32_t XGameSaveSubmitBlobWrite(void* update, const char* blob_name, const uint8_t* data, size_t size) {
    KraitSaveUpdate* u = (KraitSaveUpdate*)update;
    KraitSaveOp* op;
    if (!u || u->magic != kMagicUpdate || !k_gs_valid_rel_name(blob_name)) {
        return kHrInvalidArg;
    }
    if (size > 0u && !data) {
        return kHrInvalidArg;
    }
    op = (KraitSaveOp*)k_alloc(sizeof(KraitSaveOp));
    if (!op) {
        return kHrOutOfMemory;
    }
    op->is_delete = 0u;
    k_strcpy(op->blob_name, sizeof(op->blob_name), blob_name);
    op->size = size;
    if (size > 0u) {
        op->data = (uint8_t*)k_alloc(size);
        if (!op->data) {
            k_free(op);
            return kHrOutOfMemory;
        }
        k_copy(op->data, data, size);
    } else {
        op->data = 0;
    }
    k_gs_append_op(u, op);
    return kHrOk;
}

int32_t XGameSaveSubmitBlobDelete(void* update, const char* blob_name) {
    KraitSaveUpdate* u = (KraitSaveUpdate*)update;
    KraitSaveOp* op;
    if (!u || u->magic != kMagicUpdate || !k_gs_valid_rel_name(blob_name)) {
        return kHrInvalidArg;
    }
    op = (KraitSaveOp*)k_alloc(sizeof(KraitSaveOp));
    if (!op) {
        return kHrOutOfMemory;
    }
    op->is_delete = 1u;
    k_strcpy(op->blob_name, sizeof(op->blob_name), blob_name);
    op->data = 0;
    op->size = 0u;
    k_gs_append_op(u, op);
    return kHrOk;
}

int32_t XGameSaveSubmitUpdate(void* update) {
    KraitSaveUpdate* u = (KraitSaveUpdate*)update;
    KraitSaveOp* op;
    int32_t hr = kHrOk;
    int dirty = 0;
    if (!u || u->magic != kMagicUpdate || !u->container) {
        return kHrInvalidArg;
    }
    k_mkdir_recursive(u->container->dir);
    for (op = u->ops_head; op; op = op->next) {
        char dst[560];
        k_path_join(dst, sizeof(dst), u->container->dir, op->blob_name);
        if (op->is_delete) {
            if (DeleteFileA(dst)) {
                dirty = 1;
            }
            continue;
        }
        {
            char tmp[580];
            size_t pos = 0u;
            void* fh;
            int32_t whr;
            k_append_str(tmp, sizeof(tmp), &pos, dst);
            k_append_str(tmp, sizeof(tmp), &pos, ".krait.tmp");
            k_mkdir_parent(dst);
            fh = CreateFileA(tmp, kGenericWrite, 0u, 0, kCreateAlways, kFileAttrNormal, 0);
            if (fh == kInvalidHandle) {
                hr = kHrNotFound;
                break;
            }
            whr = (op->data && op->size > 0u) ? k_gs_write_all(fh, op->data, op->size) : kHrOk;
            CloseHandle(fh);
            if (whr < 0) {
                DeleteFileA(tmp);
                hr = whr;
                break;
            }
            if (!MoveFileExA(tmp, dst, kMoveFileReplaceExisting)) {
                DeleteFileA(tmp);
                hr = kHrOutOfMemory;
                break;
            }
            dirty = 1;
        }
    }
    k_gs_free_ops(u);
    if (hr == kHrOk && dirty) {
        k_emit_save_dirty(u->container->name);
    }
    return hr;
}

int32_t XGameSaveSubmitUpdateAsync(void* update, KraitAsyncBlock* async) {
    int32_t hr;
    if (!async) {
        return kHrInvalidArg;
    }
    hr = XGameSaveSubmitUpdate(update);
    k_complete_async(async, hr, 0u);
    return kHrOk;
}

int32_t XGameSaveSubmitUpdateResult(KraitAsyncBlock* async) {
    return XAsyncGetStatus(async, 0u);
}

void XGameSaveCloseUpdate(void* update) {
    KraitSaveUpdate* u = (KraitSaveUpdate*)update;
    if (u && u->magic == kMagicUpdate) {
        KraitSaveContainer* c = u->container;
        u->container = 0;
        k_gs_free_ops(u);
        u->magic = 0u;
        k_free(u);
        k_gs_container_release(c);
    }
}

static int32_t k_gs_measure_blobs_internal(KraitSaveContainer* c, const char* const* blob_names, uint32_t req_count,
                                           size_t* out_required, uint32_t* out_found) {
    size_t required = 0u;
    uint32_t found = 0u;
    uint32_t idx;
    if (!c || c->magic != kMagicContainer || !out_required || !out_found) {
        return kHrInvalidArg;
    }
    if (req_count == 0u) {
        *out_required = 0u;
        *out_found = 0u;
        return kHrOk;
    }
    if (!blob_names) {
        return kHrInvalidArg;
    }
    if ((size_t)req_count > ((size_t)-1) / sizeof(KraitGameSaveBlob)) {
        return kHrOutOfMemory;
    }
    required = (size_t)req_count * sizeof(KraitGameSaveBlob);

    for (idx = 0u; idx < req_count; ++idx) {
        const char* bname = blob_names[idx];
        char path[520];
        void* fh;
        int64_t fsz = 0;
        size_t name_len;
        if (!k_gs_valid_rel_name(bname)) {
            continue;
        }
        k_path_join(path, sizeof(path), c->dir, bname);
        fh = CreateFileA(path, kGenericRead, kFileShareRead, 0, kOpenExisting, kFileAttrNormal, 0);
        if (fh == kInvalidHandle) {
            continue;
        }
        if (!GetFileSizeEx(fh, &fsz) || fsz < 0) {
            CloseHandle(fh);
            continue;
        }
        CloseHandle(fh);
        name_len = k_strlen(bname) + 1u;
        if (!k_gs_check_add_overflow(required, name_len, &required) ||
            !k_gs_check_add_overflow(required, (size_t)fsz, &required)) {
            return kHrOutOfMemory;
        }
        ++found;
    }

    if (found == 0u) {
        *out_required = 0u;
        *out_found = 0u;
        return kHrGsBlobNotFound;
    }
    *out_required = required;
    *out_found = found;
    return kHrOk;
}

static int32_t k_gs_read_blobs_internal(KraitSaveContainer* c, const char* const* blob_names, uint32_t req_count,
                                        size_t blobs_size, void* blobs_data, uint32_t* out_count,
                                        int allow_caller_name_ptr) {
    uint32_t written_count = 0u;
    size_t cursor;
    KraitGameSaveBlob* out_blobs;
    uint8_t* pool;
    uint32_t idx;
    if (!c || c->magic != kMagicContainer || !out_count) {
        return kHrInvalidArg;
    }
    if (req_count == 0u) {
        *out_count = 0u;
        return kHrOk;
    }
    if (!blob_names || !blobs_data) {
        return kHrInvalidArg;
    }
    if (req_count > blobs_size / sizeof(KraitGameSaveBlob)) {
        return kHrInsufficientBuffer;
    }
    out_blobs = (KraitGameSaveBlob*)blobs_data;
    pool = (uint8_t*)blobs_data;
    cursor = (size_t)req_count * sizeof(KraitGameSaveBlob);

    for (idx = 0u; idx < req_count; ++idx) {
        const char* bname = blob_names[idx];
        char path[520];
        void* fh;
        int64_t fsz = 0;
        size_t name_len;
        size_t avail;
        char* name_dst;
        uint8_t* data_dst;
        if (!k_gs_valid_rel_name(bname)) {
            continue;
        }
        k_path_join(path, sizeof(path), c->dir, bname);
        fh = CreateFileA(path, kGenericRead, kFileShareRead, 0, kOpenExisting, kFileAttrNormal, 0);
        if (fh == kInvalidHandle) {
            continue;
        }
        if (!GetFileSizeEx(fh, &fsz) || fsz < 0) {
            CloseHandle(fh);
            continue;
        }
        name_len = k_strlen(bname) + 1u;
        avail = blobs_size - cursor;
        if ((uint64_t)fsz <= (uint64_t)avail && name_len <= avail - (size_t)fsz) {
            name_dst = (char*)(pool + cursor);
            k_copy(name_dst, bname, name_len);
            cursor += name_len;
        } else if (allow_caller_name_ptr && (uint64_t)fsz <= (uint64_t)avail) {
            name_dst = (char*)bname;
        } else {
            CloseHandle(fh);
            return kHrInsufficientBuffer;
        }
        data_dst = pool + cursor;
        if (fsz > 0) {
            int32_t rhr = k_gs_read_all(fh, data_dst, (size_t)fsz);
            if (rhr < 0) {
                CloseHandle(fh);
                return rhr;
            }
        }
        CloseHandle(fh);
        cursor += (size_t)fsz;

        out_blobs[written_count].info.name = name_dst;
        out_blobs[written_count].info.size = (uint32_t)fsz;
        out_blobs[written_count].data = data_dst;
        ++written_count;
    }

    *out_count = written_count;
    return (written_count > 0u) ? kHrOk : kHrGsBlobNotFound;
}

int32_t XGameSaveReadBlobData(void* container, const char** blob_names, uint32_t* count_of_blobs, size_t blobs_size,
                              void* blobs_data) {
    k_trace("[krait:xgameruntime] XGameSaveReadBlobData\n");
    if (!count_of_blobs) {
        return kHrInvalidArg;
    }
    return k_gs_read_blobs_internal((KraitSaveContainer*)container, blob_names, *count_of_blobs, blobs_size, blobs_data,
                                    count_of_blobs, 1);
}

int32_t XGameSaveReadBlobDataAsync(void* container, const char** blob_names, uint32_t blob_count,
                                   KraitAsyncBlock* async) {
    KraitSaveContainer* c = (KraitSaveContainer*)container;
    size_t extra_bytes = sizeof(KraitSaveReadAsyncCtx);
    size_t str_bytes = 0u;
    size_t total_alloc = 0u;
    size_t required_size = 0u;
    uint32_t found_count = 0u;
    uint32_t i;
    int32_t hr;
    int32_t measure_hr = kHrOk;
    KraitSaveReadAsyncCtx* rctx;
    char* str_cursor;
    if (!c || c->magic != kMagicContainer || !async) {
        return kHrInvalidArg;
    }
    if (blob_count > 0u && !blob_names) {
        return kHrInvalidArg;
    }
    if (blob_count > 1u) {
        size_t ptr_slots = (size_t)(blob_count - 1u);
        if (ptr_slots > (((size_t)-1) - extra_bytes) / sizeof(const char*)) {
            return kHrOutOfMemory;
        }
        extra_bytes += ptr_slots * sizeof(const char*);
    }
    for (i = 0u; i < blob_count; ++i) {
        size_t blen = k_strlen(blob_names[i]);
        if (!k_gs_check_add_overflow(str_bytes, blen + 1u, &str_bytes)) {
            return kHrOutOfMemory;
        }
    }
    if (!k_gs_check_add_overflow(extra_bytes, str_bytes, &total_alloc)) {
        return kHrOutOfMemory;
    }
    hr = k_async_begin_internal(async, 0, (const void*)(uintptr_t)XGameSaveReadBlobDataAsync,
                                "XGameSaveReadBlobDataAsync", 0, total_alloc);
    if (hr < 0) {
        return hr;
    }
    {
        KraitAsyncState* st = k_async_acquire_state(async);
        if (!st || !st->context) {
            k_async_release(st);
            return kHrOutOfMemory;
        }
        rctx = (KraitSaveReadAsyncCtx*)st->context;
        k_gs_container_ref(c);
        st->save_container_ref = c;
        rctx->container = c;
        rctx->count = blob_count;
        rctx->status = kHrOk;
        str_cursor = (char*)rctx + extra_bytes;
        for (i = 0u; i < blob_count; ++i) {
            size_t len = k_strlen(blob_names[i]) + 1u;
            k_copy(str_cursor, blob_names[i] ? blob_names[i] : "", len);
            rctx->names[i] = str_cursor;
            str_cursor += len;
        }
        measure_hr = k_gs_measure_blobs_internal(c, rctx->names, rctx->count, &required_size, &found_count);
        rctx->status = measure_hr;
        k_async_release(st);
    }
    k_trace_hex2("[krait:xgameruntime] XGameSaveReadBlobDataAsync", (uint64_t)(uint32_t)measure_hr,
                 (uint64_t)required_size);
    k_complete_async(async, measure_hr, (measure_hr == kHrOk) ? required_size : 0u);
    return kHrOk;
}

int32_t XGameSaveReadBlobDataResult(KraitAsyncBlock* async, size_t blobs_size, void* blobs_data, uint32_t* count) {
    KraitAsyncState* st = k_async_acquire_state(async);
    KraitSaveReadAsyncCtx* rctx;
    int32_t hr;
    if (!st || !st->context || !count) {
        if (count) {
            *count = 0u;
        }
        k_async_release(st);
        return kHrInvalidArg;
    }
    rctx = (KraitSaveReadAsyncCtx*)st->context;
    if (rctx->status < 0) {
        hr = rctx->status;
        *count = 0u;
        {
            KraitAsyncState* det = k_async_detach_state(async);
            if (det) {
                k_async_release(det);
            }
        }
        k_async_release(st);
        return hr;
    }
    hr = k_gs_read_blobs_internal(rctx->container, rctx->names, rctx->count, blobs_size, blobs_data, count, 0);
    rctx->status = hr;
    if (hr >= 0) {
        KraitAsyncState* det = k_async_detach_state(async);
        if (det) {
            k_async_release(det);
        }
    }
    k_async_release(st);
    return hr;
}

int32_t XGameSaveGetRemainingQuota(void* provider, int64_t* remaining) {
    (void)provider;
    if (!remaining) {
        return kHrInvalidArg;
    }
    *remaining = krait_gs_remaining_quota_bytes();
    return kHrOk;
}

int32_t XGameSaveGetRemainingQuotaAsync(void* provider, KraitAsyncBlock* async) {
    (void)provider;
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, sizeof(int64_t));
    return kHrOk;
}

int32_t XGameSaveGetRemainingQuotaResult(KraitAsyncBlock* async, int64_t* remaining) {
    return XGameSaveGetRemainingQuota(async, remaining);
}

int32_t XStoreCreateContext(void* user, void** context) {
    (void)user;
    OutputDebugStringA("[krait:xgameruntime] XStoreCreateContext ok\n");
    if (!context) {
        return kHrInvalidArg;
    }
    *context = (void*)(uintptr_t)0x53544F52u;
    return kHrOk;
}

void XStoreCloseContext(void* context) {
    (void)context;
}

int32_t XStoreQueryGameLicenseAsync(void* context, KraitAsyncBlock* async) {
    (void)context;
    OutputDebugStringA("[krait:xgameruntime] XStoreQueryGameLicenseAsync\n");
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, 104u);
    return kHrOk;
}

int32_t XStoreQueryGameLicenseResult(KraitAsyncBlock* async, void* license_out) {
    uint8_t* p = (uint8_t*)license_out;
    char store_id[32];
    uint32_t n;
    int64_t expiration = 0x7FFFFFFFFFFFFFFFLL;
    (void)async;
    k_trace("[krait:xgameruntime] XStoreQueryGameLicenseResult\n");
    if (!p) {
        return kHrInvalidArg;
    }
    k_zero(p, 104u);
    n = GetEnvironmentVariableA("KRAIT_STORE_ID", store_id, (uint32_t)sizeof(store_id));
    if (n > 0u && n < (uint32_t)sizeof(store_id)) {
        k_strcpy((char*)p, 18u, store_id);
    } else {
        k_strcpy((char*)p, 18u, "0000000000000000");
    }
    p[18] = 1u; /* isActive */
    p[19] = 0u; /* isTrialOwnedByThisUser */
    p[20] = 0u; /* isDiscLicense */
    p[21] = 0u; /* isTrial */
    k_copy(p + 96, &expiration, sizeof(expiration));
    return kHrOk;
}

int32_t XStoreQueryAddOnLicensesAsync(void* context, KraitAsyncBlock* async) {
    (void)context;
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, sizeof(uint32_t));
    return kHrOk;
}

extern void krait_ext_fill_addon_licenses(uint32_t count, void* licenses);

int32_t XStoreQueryAddOnLicensesResult(KraitAsyncBlock* async, uint32_t count, void* licenses) {
    (void)async;
    krait_ext_fill_addon_licenses(count, licenses);
    return kHrOk;
}

int32_t XStoreAcquireLicenseForPackageAsync(void* context, const char* package_id, KraitAsyncBlock* async) {
    (void)context;
    (void)package_id;
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, sizeof(void*));
    return kHrOk;
}

int32_t XStoreAcquireLicenseForPackageResult(KraitAsyncBlock* async, void** handle) {
    KraitStoreLicense* lic;
    (void)async;
    if (!handle) {
        return kHrInvalidArg;
    }
    lic = (KraitStoreLicense*)k_alloc(sizeof(KraitStoreLicense));
    if (!lic) {
        return kHrOutOfMemory;
    }
    lic->magic = kMagicLicense;
    lic->active = 1u;
    *handle = lic;
    return kHrOk;
}

uint8_t XStoreIsLicenseValid(void* handle) {
    KraitStoreLicense* lic = (KraitStoreLicense*)handle;
    return (lic && lic->magic == kMagicLicense) ? lic->active : 1u;
}

void XStoreCloseLicenseHandle(void* handle) {
    KraitStoreLicense* lic = (KraitStoreLicense*)handle;
    if (lic && lic->magic == kMagicLicense) {
        lic->magic = 0u;
        k_free(lic);
    }
}

static int32_t g_offline_env_cached = -1;

static int32_t k_is_offline_env(void) {
    int32_t cached = __atomic_load_n(&g_offline_env_cached, __ATOMIC_ACQUIRE);
    if (cached < 0) {
        char buf[8];
        uint32_t n = GetEnvironmentVariableA("KRAIT_OFFLINE", buf, (uint32_t)sizeof(buf));
        cached = (n == 1u && buf[0] == '0') ? 0 : 1;
        __atomic_store_n(&g_offline_env_cached, cached, __ATOMIC_RELEASE);
    }
    return cached;
}

typedef struct KraitXNetworkingConnectivityHint {
    uint32_t connectivity_level;
    uint32_t connectivity_cost;
    uint32_t iana_interface_type;
    uint8_t network_initialized;
    uint8_t approaching_data_limit;
    uint8_t over_data_limit;
    uint8_t roaming;
} KraitXNetworkingConnectivityHint;

_Static_assert(sizeof(KraitXNetworkingConnectivityHint) == 16, "KraitXNetworkingConnectivityHint must be 16 bytes");

typedef void (*KraitConnectivityHintChangedCb)(void* context, const KraitXNetworkingConnectivityHint* hint);

typedef struct KraitConnHintReg {
    uint64_t token;
    void* context;
    KraitConnectivityHintChangedCb cb;
    volatile int32_t refs;
    volatile uint32_t unregistered;
    volatile int32_t in_flight;
    volatile uint32_t callback_tid;
    struct KraitConnHintReg* next;
} KraitConnHintReg;

static volatile uint32_t g_conn_hint_lock = 0u;
static KraitConnHintReg* g_conn_hint_head = 0;

static void k_conn_hint_lock(void) {
    while (__atomic_exchange_n(&g_conn_hint_lock, 1u, __ATOMIC_ACQUIRE) != 0u) {
        Sleep(0u);
    }
}

static void k_conn_hint_unlock(void) {
    __atomic_store_n(&g_conn_hint_lock, 0u, __ATOMIC_RELEASE);
}

static void k_conn_hint_release(KraitConnHintReg* reg) {
    if (reg && __atomic_sub_fetch(&reg->refs, 1, __ATOMIC_ACQ_REL) <= 0) {
        k_free(reg);
    }
}

int32_t XNetworkingGetConnectivityHint(void* hint_out) {
    KraitXNetworkingConnectivityHint* hint = (KraitXNetworkingConnectivityHint*)hint_out;
    if (!hint) {
        return kHrInvalidArg;
    }
    k_zero(hint, sizeof(*hint));
    hint->connectivity_level = k_is_offline_env() ? 1u : 3u; /* None / InternetAccess */
    hint->connectivity_cost = 1u;                            /* Unrestricted */
    hint->iana_interface_type = 6u;                          /* Ethernet */
    hint->network_initialized = 1u;
    k_trace_hex2("[krait:xgameruntime] XNetworkingGetConnectivityHint", (uint64_t)hint->connectivity_level,
                 (uint64_t)hint->network_initialized);
    return kHrOk;
}

static void k_conn_hint_initial_thunk(void* ctx, uint8_t canceled) {
    KraitConnHintReg* reg = (KraitConnHintReg*)ctx;
    if (!reg) {
        return;
    }
    if (!canceled && !__atomic_load_n(&reg->unregistered, __ATOMIC_ACQUIRE)) {
        __atomic_add_fetch(&reg->in_flight, 1, __ATOMIC_ACQ_REL);
        if (!__atomic_load_n(&reg->unregistered, __ATOMIC_ACQUIRE)) {
            KraitXNetworkingConnectivityHint hint;
            if (XNetworkingGetConnectivityHint(&hint) == kHrOk && reg->cb) {
                __atomic_store_n(&reg->callback_tid, GetCurrentThreadId(), __ATOMIC_RELEASE);
                reg->cb(reg->context, &hint);
                __atomic_store_n(&reg->callback_tid, 0u, __ATOMIC_RELEASE);
            }
        }
        __atomic_sub_fetch(&reg->in_flight, 1, __ATOMIC_ACQ_REL);
    }
    k_conn_hint_release(reg);
}

int32_t XNetworkingRegisterConnectivityHintChanged(void* queue, void* context, void* cb, uint64_t* token) {
    KraitConnHintReg* reg;
    uint64_t tok;
    if (!token) {
        return kHrInvalidArg;
    }
    reg = (KraitConnHintReg*)k_alloc(sizeof(KraitConnHintReg));
    if (!reg) {
        return kHrOutOfMemory;
    }
    tok = __atomic_add_fetch(&g_next_token, 1u, __ATOMIC_ACQ_REL);
    reg->token = tok;
    reg->context = context;
    reg->cb = (KraitConnectivityHintChangedCb)(uintptr_t)cb;
    reg->refs = cb ? 2 : 1;
    reg->unregistered = 0u;
    reg->in_flight = 0;
    reg->callback_tid = 0u;
    k_conn_hint_lock();
    reg->next = g_conn_hint_head;
    g_conn_hint_head = reg;
    k_conn_hint_unlock();
    *token = tok;
    k_trace_hex2("[krait:xgameruntime] XNetworkingRegisterConnectivityHintChanged", (uint64_t)(uintptr_t)queue, tok);
    if (cb) {
        void* target_q = queue;
        int release_proc_q = 0;
        if (!target_q) {
            void* proc_q = 0;
            if (XTaskQueueGetCurrentProcessTaskQueue(&proc_q)) {
                target_q = proc_q;
                release_proc_q = 1;
            }
        }
        if (target_q) {
            int32_t hr = XTaskQueueSubmitCallback(target_q, 1u /* Completion */, reg, k_conn_hint_initial_thunk);
            if (release_proc_q) {
                XTaskQueueCloseHandle(target_q);
            }
            if (hr < 0) {
                KraitConnHintReg** pp;
                k_conn_hint_lock();
                pp = &g_conn_hint_head;
                while (*pp) {
                    if (*pp == reg) {
                        *pp = reg->next;
                        break;
                    }
                    pp = &(*pp)->next;
                }
                k_conn_hint_unlock();
                __atomic_store_n(&reg->unregistered, 1u, __ATOMIC_RELEASE);
                *token = 0u;
                k_conn_hint_release(reg);
                k_conn_hint_release(reg);
                return hr;
            }
        } else {
            k_conn_hint_initial_thunk(reg, 0u);
        }
    }
    return kHrOk;
}

uint8_t XNetworkingUnregisterConnectivityHintChanged(uint64_t token, uint8_t wait) {
    KraitConnHintReg* found = 0;
    KraitConnHintReg** pp;
    k_trace_hex2("[krait:xgameruntime] XNetworkingUnregisterConnectivityHintChanged", token, (uint64_t)wait);
    if (token == 0u) {
        return 0u;
    }
    k_conn_hint_lock();
    pp = &g_conn_hint_head;
    while (*pp) {
        if ((*pp)->token == token) {
            found = *pp;
            *pp = found->next;
            break;
        }
        pp = &(*pp)->next;
    }
    k_conn_hint_unlock();
    if (!found) {
        return 0u;
    }
    __atomic_store_n(&found->unregistered, 1u, __ATOMIC_RELEASE);
    if (wait && __atomic_load_n(&found->callback_tid, __ATOMIC_ACQUIRE) != GetCurrentThreadId()) {
        uint32_t spins = 0u;
        while (__atomic_load_n(&found->in_flight, __ATOMIC_ACQUIRE) > 0 && spins < 5000u) {
            Sleep(1u);
            spins += 1u;
        }
    }
    k_conn_hint_release(found);
    return 1u;
}

static void k_fill_analytics_info(KraitXSystemAnalyticsInfo* out) {
    static const char kFamily[] = "Windows.Desktop";
    static const char kForm[] = "Unknown";
    if (!out) {
        return;
    }
    k_zero(out, sizeof(*out));
    out->os_version.major = 10u;
    out->os_version.minor = 0u;
    out->os_version.build = 22621u;
    out->os_version.revision = 0u;
    out->hosting_os_version = out->os_version;
    k_copy(out->family, kFamily, sizeof(kFamily));
    k_copy(out->form, kForm, sizeof(kForm));
}

KraitXSystemAnalyticsInfo* XSystemGetAnalyticsInfo(KraitXSystemAnalyticsInfo* info_out) {
    k_fill_analytics_info(info_out);
    return info_out;
}

uint32_t XSystemGetDeviceType(void) {
    return 1u; /* Pc */
}

int32_t XSystemGetXboxLiveSandboxId(size_t buf_size, char* buf, size_t* used) {
    size_t len = k_strlen(kDefaultSandbox);
    if (!buf || buf_size < len + 1u) {
        return kHrInvalidArg;
    }
    k_copy(buf, kDefaultSandbox, len + 1u);
    if (used) {
        *used = len + 1u;
    }
    return kHrOk;
}

uint8_t XSystemIsRemoteConnectEnabled(void) {
    return 0u;
}

int32_t XLaunchGetLaunchUri(size_t buf_size, char* buf, size_t* used) {
    if (buf && buf_size > 0u) {
        buf[0] = '\0';
    }
    if (used) {
        *used = 0u;
    }
    return kHrOk;
}

int32_t XGameGetXboxTitleId(uint32_t* title_id) {
    char env_buf[32];
    uint32_t n;
    uint32_t parsed = 0u;
    k_trace("[krait:xgameruntime] XGameGetXboxTitleId\n");
    if (!title_id) {
        return kHrInvalidArg;
    }
    n = GetEnvironmentVariableA("KRAIT_TITLE_ID", env_buf, (uint32_t)sizeof(env_buf));
    if (n > 0u && n < (uint32_t)sizeof(env_buf) && k_parse_hex_u32(env_buf, &parsed)) {
        *title_id = parsed;
    } else {
        *title_id = g_initialized ? 0x00000001u : 0u;
    }
    return kHrOk;
}

/* GUID helpers and COM infrastructure. */
typedef struct KraitGuid {
    uint32_t data1;
    uint16_t data2;
    uint16_t data3;
    uint8_t data4[8];
} KraitGuid;

static int k_guid_eq(const KraitGuid* a, const KraitGuid* b) {
    const uint8_t* pa = (const uint8_t*)a;
    const uint8_t* pb = (const uint8_t*)b;
    size_t i;
    if (!a || !b) {
        return 0;
    }
    for (i = 0u; i < sizeof(KraitGuid); ++i) {
        if (pa[i] != pb[i]) {
            return 0;
        }
    }
    return 1;
}

static void k_hex_byte(char* out, uint8_t v) {
    static const char kHex[] = "0123456789abcdef";
    out[0] = kHex[(v >> 4) & 0x0Fu];
    out[1] = kHex[v & 0x0Fu];
}

static void k_hex_u16(char* out, uint16_t v) {
    k_hex_byte(out, (uint8_t)(v >> 8));
    k_hex_byte(out + 2, (uint8_t)(v & 0xFFu));
}

static void k_hex_u32(char* out, uint32_t v) {
    k_hex_u16(out, (uint16_t)(v >> 16));
    k_hex_u16(out + 4, (uint16_t)(v & 0xFFFFu));
}

static void k_guid_format(char out[39], const KraitGuid* g) {
    if (!g) {
        k_strcpy(out, 39u, "{null}");
        return;
    }
    out[0] = '{';
    k_hex_u32(out + 1, g->data1);
    out[9] = '-';
    k_hex_u16(out + 10, g->data2);
    out[14] = '-';
    k_hex_u16(out + 15, g->data3);
    out[19] = '-';
    k_hex_byte(out + 20, g->data4[0]);
    k_hex_byte(out + 22, g->data4[1]);
    out[24] = '-';
    k_hex_byte(out + 25, g->data4[2]);
    k_hex_byte(out + 27, g->data4[3]);
    k_hex_byte(out + 29, g->data4[4]);
    k_hex_byte(out + 31, g->data4[5]);
    k_hex_byte(out + 33, g->data4[6]);
    k_hex_byte(out + 35, g->data4[7]);
    out[37] = '}';
    out[38] = '\0';
}

static void k_append_str(char* dst, size_t cap, size_t* pos, const char* s) {
    size_t i = 0u;
    if (!s) {
        return;
    }
    while (s[i] != '\0' && *pos + 1u < cap) {
        dst[(*pos)++] = s[i++];
    }
    dst[*pos] = '\0';
}

static void k_log_query_guid_force(const char* prefix, const KraitGuid* clsid, const KraitGuid* iid) {
    char msg[192];
    char cbuf[39];
    char ibuf[39];
    size_t pos = 0u;
    k_guid_format(cbuf, clsid);
    k_guid_format(ibuf, iid);
    k_append_str(msg, sizeof(msg), &pos, prefix);
    k_append_str(msg, sizeof(msg), &pos, " clsid=");
    k_append_str(msg, sizeof(msg), &pos, cbuf);
    k_append_str(msg, sizeof(msg), &pos, " iid=");
    k_append_str(msg, sizeof(msg), &pos, ibuf);
    k_append_str(msg, sizeof(msg), &pos, "\n");
    OutputDebugStringA(msg);
}

static void k_log_query_guid(const char* prefix, const KraitGuid* clsid, const KraitGuid* iid) {
    char msg[192];
    char cbuf[39];
    char ibuf[39];
    size_t pos = 0u;
    k_guid_format(cbuf, clsid);
    k_guid_format(ibuf, iid);
    k_append_str(msg, sizeof(msg), &pos, prefix);
    k_append_str(msg, sizeof(msg), &pos, " clsid=");
    k_append_str(msg, sizeof(msg), &pos, cbuf);
    k_append_str(msg, sizeof(msg), &pos, " iid=");
    k_append_str(msg, sizeof(msg), &pos, ibuf);
    k_append_str(msg, sizeof(msg), &pos, "\n");
    k_trace(msg);
}

typedef struct KraitComObject {
    const void* const* vtbl;
} KraitComObject;

static uint32_t k_com_addref(void* this_) {
    (void)this_;
    return 1u;
}

static uint32_t k_com_release(void* this_) {
    (void)this_;
    return 1u;
}

static int32_t k_stub_hr_ok(void* this_) {
    k_trace_hex2("[krait:xgameruntime] STUB hr_ok", (uint64_t)(uintptr_t)this_, 0u);
    return kHrOk;
}

static uint8_t k_stub_bool_true(void* this_) {
    k_trace_hex2("[krait:xgameruntime] STUB bool_true", (uint64_t)(uintptr_t)this_, 0u);
    return 1u;
}

static uint8_t k_stub_bool_false(void* this_) {
    k_trace_hex2("[krait:xgameruntime] STUB bool_false", (uint64_t)(uintptr_t)this_, 0u);
    return 0u;
}

static int32_t k_stub_async_ok3(void* this_, void* a1, KraitAsyncBlock* async) {
    (void)a1;
    k_trace_hex2("[krait:xgameruntime] STUB async_ok3", (uint64_t)(uintptr_t)this_, (uint64_t)(uintptr_t)async);
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, 0u);
    return kHrOk;
}

static int32_t k_stub_async_ok4(void* this_, void* a1, void* a2, KraitAsyncBlock* async) {
    (void)a1;
    (void)a2;
    k_trace_hex2("[krait:xgameruntime] STUB async_ok4", (uint64_t)(uintptr_t)this_, (uint64_t)(uintptr_t)async);
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, 0u);
    return kHrOk;
}

static int32_t k_stub_reg_token4(void* this_, void* a1, void* a2, void* a3, uint64_t* token) {
    (void)this_;
    (void)a1;
    (void)a2;
    (void)a3;
    if (token) {
        *token = 1u;
    }
    return kHrOk;
}

static void k_stub_log_slot(const char* iface, uint32_t slot, const char* kind, uint64_t arg) {
    char msg[192];
    char harg[17];
    char num[12];
    size_t pos = 0u;
    size_t ni = 0u;
    uint32_t v = slot;
    if (!k_trace_on()) {
        return;
    }
    if (v == 0u) {
        num[ni++] = '0';
    } else {
        char rev[12];
        size_t ri = 0u;
        while (v > 0u) {
            rev[ri++] = (char)('0' + (v % 10u));
            v /= 10u;
        }
        while (ri > 0u) {
            num[ni++] = rev[--ri];
        }
    }
    num[ni] = '\0';
    k_hex_u32(harg, (uint32_t)(arg >> 32));
    k_hex_u32(harg + 8, (uint32_t)(arg & 0xFFFFFFFFu));
    harg[16] = '\0';
    k_append_str(msg, sizeof(msg), &pos, "[krait:xgameruntime] STUB ");
    k_append_str(msg, sizeof(msg), &pos, iface);
    k_append_str(msg, sizeof(msg), &pos, " slot=");
    k_append_str(msg, sizeof(msg), &pos, num);
    k_append_str(msg, sizeof(msg), &pos, " (");
    k_append_str(msg, sizeof(msg), &pos, kind);
    k_append_str(msg, sizeof(msg), &pos, ") arg=0x");
    k_append_str(msg, sizeof(msg), &pos, harg);
    k_append_str(msg, sizeof(msg), &pos, "\n");
    OutputDebugStringA(msg);
}

#define K_DEF_SLOT_HR_OK(pfx, iface, slot)                                                                             \
    static int32_t k_slot_##pfx##_##slot(void* this_, void* a1) {                                                      \
        (void)this_;                                                                                                   \
        k_stub_log_slot(iface, slot, "hr_ok", (uint64_t)(uintptr_t)a1);                                                \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_BOOL_TRUE(pfx, iface, slot)                                                                         \
    static uint8_t k_slot_##pfx##_##slot(void* this_, void* a1) {                                                      \
        (void)this_;                                                                                                   \
        k_stub_log_slot(iface, slot, "bool_true", (uint64_t)(uintptr_t)a1);                                            \
        return 1u;                                                                                                     \
    }

#define K_DEF_SLOT_BOOL_FALSE(pfx, iface, slot)                                                                        \
    static uint8_t k_slot_##pfx##_##slot(void* this_, void* a1) {                                                      \
        (void)this_;                                                                                                   \
        k_stub_log_slot(iface, slot, "bool_false", (uint64_t)(uintptr_t)a1);                                           \
        return 0u;                                                                                                     \
    }

#define K_DEF_SLOT_ASYNC1(pfx, iface, slot)                                                                            \
    static int32_t k_slot_##pfx##_##slot(void* this_, KraitAsyncBlock* a) {                                            \
        (void)this_;                                                                                                   \
        k_stub_log_slot(iface, slot, "async1", (uint64_t)(uintptr_t)a);                                                \
        if (!a) {                                                                                                      \
            return kHrInvalidArg;                                                                                      \
        }                                                                                                              \
        k_complete_async(a, kHrOk, 0u);                                                                                \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_ASYNC3(pfx, iface, slot)                                                                            \
    static int32_t k_slot_##pfx##_##slot(void* this_, void* a1, KraitAsyncBlock* a) {                                  \
        (void)this_;                                                                                                   \
        k_stub_log_slot(iface, slot, "async3", (uint64_t)(uintptr_t)a1);                                               \
        if (!a) {                                                                                                      \
            return kHrInvalidArg;                                                                                      \
        }                                                                                                              \
        k_complete_async(a, kHrOk, 0u);                                                                                \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_ASYNC4(pfx, iface, slot)                                                                            \
    static int32_t k_slot_##pfx##_##slot(void* this_, void* a1, void* a2, KraitAsyncBlock* a) {                        \
        (void)this_;                                                                                                   \
        (void)a2;                                                                                                      \
        k_stub_log_slot(iface, slot, "async4", (uint64_t)(uintptr_t)a1);                                               \
        if (!a) {                                                                                                      \
            return kHrInvalidArg;                                                                                      \
        }                                                                                                              \
        k_complete_async(a, kHrOk, 0u);                                                                                \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_ASYNC5(pfx, iface, slot)                                                                            \
    static int32_t k_slot_##pfx##_##slot(void* this_, void* a1, void* a2, void* a3, KraitAsyncBlock* a) {              \
        (void)this_;                                                                                                   \
        (void)a2;                                                                                                      \
        (void)a3;                                                                                                      \
        k_stub_log_slot(iface, slot, "async5", (uint64_t)(uintptr_t)a1);                                               \
        if (!a) {                                                                                                      \
            return kHrInvalidArg;                                                                                      \
        }                                                                                                              \
        k_complete_async(a, kHrOk, 0u);                                                                                \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_ASYNC6(pfx, iface, slot)                                                                            \
    static int32_t k_slot_##pfx##_##slot(void* this_, void* a1, void* a2, void* a3, void* a4, KraitAsyncBlock* a) {    \
        (void)this_;                                                                                                   \
        (void)a2;                                                                                                      \
        (void)a3;                                                                                                      \
        (void)a4;                                                                                                      \
        k_stub_log_slot(iface, slot, "async6", (uint64_t)(uintptr_t)a1);                                               \
        if (!a) {                                                                                                      \
            return kHrInvalidArg;                                                                                      \
        }                                                                                                              \
        k_complete_async(a, kHrOk, 0u);                                                                                \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_ASYNC7(pfx, iface, slot)                                                                            \
    static int32_t k_slot_##pfx##_##slot(void* this_, void* a1, void* a2, void* a3, void* a4, void* a5,                \
                                         KraitAsyncBlock* a) {                                                         \
        (void)this_;                                                                                                   \
        (void)a2;                                                                                                      \
        (void)a3;                                                                                                      \
        (void)a4;                                                                                                      \
        (void)a5;                                                                                                      \
        k_stub_log_slot(iface, slot, "async7", (uint64_t)(uintptr_t)a1);                                               \
        if (!a) {                                                                                                      \
            return kHrInvalidArg;                                                                                      \
        }                                                                                                              \
        k_complete_async(a, kHrOk, 0u);                                                                                \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_ASYNC8(pfx, iface, slot)                                                                            \
    static int32_t k_slot_##pfx##_##slot(void* this_, void* a1, void* a2, void* a3, void* a4, void* a5, void* a6,      \
                                         KraitAsyncBlock* a) {                                                         \
        (void)this_;                                                                                                   \
        (void)a2;                                                                                                      \
        (void)a3;                                                                                                      \
        (void)a4;                                                                                                      \
        (void)a5;                                                                                                      \
        (void)a6;                                                                                                      \
        k_stub_log_slot(iface, slot, "async8", (uint64_t)(uintptr_t)a1);                                               \
        if (!a) {                                                                                                      \
            return kHrInvalidArg;                                                                                      \
        }                                                                                                              \
        k_complete_async(a, kHrOk, 0u);                                                                                \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_SIZE0(pfx, iface, slot)                                                                             \
    static int32_t k_slot_##pfx##_##slot(void* this_, KraitAsyncBlock* a, size_t* sz) {                                \
        (void)this_;                                                                                                   \
        k_stub_log_slot(iface, slot, "size0", (uint64_t)(uintptr_t)a);                                                 \
        if (sz) {                                                                                                      \
            *sz = 0u;                                                                                                  \
        }                                                                                                              \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_COUNT0(pfx, iface, slot)                                                                            \
    static int32_t k_slot_##pfx##_##slot(void* this_, KraitAsyncBlock* a, uint32_t* cnt) {                             \
        (void)this_;                                                                                                   \
        k_stub_log_slot(iface, slot, "count0", (uint64_t)(uintptr_t)a);                                                \
        if (cnt) {                                                                                                     \
            *cnt = 0u;                                                                                                 \
        }                                                                                                              \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_REG4(pfx, iface, slot)                                                                              \
    static int32_t k_slot_##pfx##_##slot(void* this_, void* a1, void* a2, void* a3, uint64_t* token) {                 \
        (void)this_;                                                                                                   \
        (void)a2;                                                                                                      \
        (void)a3;                                                                                                      \
        k_stub_log_slot(iface, slot, "reg4", (uint64_t)(uintptr_t)a1);                                                 \
        if (token) {                                                                                                   \
            *token = 1u;                                                                                               \
        }                                                                                                              \
        return kHrOk;                                                                                                  \
    }

#define K_DEF_SLOT_REG5(pfx, iface, slot)                                                                              \
    static int32_t k_slot_##pfx##_##slot(void* this_, void* a1, void* a2, void* a3, void* a4, uint64_t* tok) {         \
        (void)this_;                                                                                                   \
        (void)a2;                                                                                                      \
        (void)a3;                                                                                                      \
        (void)a4;                                                                                                      \
        k_stub_log_slot(iface, slot, "reg5", (uint64_t)(uintptr_t)a1);                                                 \
        if (tok) {                                                                                                     \
            *tok = 1u;                                                                                                 \
        }                                                                                                              \
        return kHrOk;                                                                                                  \
    }

/* All documented xgameruntime COM class and interface GUIDs. */
static const KraitGuid kIidUnknown = {
    0x00000000u, 0x0000u, 0x0000u, {0xC0u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x46u}};
static const KraitGuid kIidXThreading = {
    0x073b7dcbu, 0x1fcfu, 0x4030u, {0x94u, 0xbeu, 0xe3u, 0xc9u, 0xebu, 0x62u, 0x34u, 0x28u}};
static const KraitGuid kIidXError = {
    0x8ca467f7u, 0x22e8u, 0x4096u, {0x84u, 0x56u, 0xbbu, 0x8au, 0xa1u, 0x3fu, 0x79u, 0xd8u}};
static const KraitGuid kIidXGame1 = {
    0x973a344eu, 0x24bfu, 0x4d0fu, {0x84u, 0x57u, 0x56u, 0xc5u, 0x34u, 0x89u, 0x2bu, 0x29u}};
static const KraitGuid kIidXGame2 = {
    0x50849859u, 0x0ad8u, 0x4f81u, {0x80u, 0xe4u, 0x5bu, 0xc7u, 0x86u, 0x26u, 0xf8u, 0x52u}};
static const KraitGuid kIidXGame3 = {
    0x2549f142u, 0x6419u, 0x4a06u, {0x97u, 0xb5u, 0x93u, 0x1au, 0xabu, 0x7cu, 0x2fu, 0x34u}};
static const KraitGuid kIidXNetworking1 = {
    0x37e56907u, 0x2f10u, 0x41e8u, {0xb7u, 0x2fu, 0x36u, 0xedu, 0xb1u, 0x85u, 0x33u, 0x1au}};
static const KraitGuid kIidXNetworking2 = {
    0xbf2346b2u, 0x39afu, 0x4658u, {0xb5u, 0xeau, 0x44u, 0x71u, 0x3cu, 0x7eu, 0x83u, 0xb3u}};
static const KraitGuid kIidXUser1 = {
    0x01acd177u, 0x91f9u, 0x4763u, {0xa3u, 0x8eu, 0xccu, 0xbbu, 0x55u, 0xceu, 0x32u, 0xe0u}};
static const KraitGuid kIidXUser2 = {
    0xeb9bf948u, 0x18dcu, 0x4d82u, {0xbbu, 0xccu, 0x40u, 0xe0u, 0xa8u, 0x09u, 0xc4u, 0xc0u}};
static const KraitGuid kIidXUser3 = {
    0x1bf2f8c5u, 0xd507u, 0x4e52u, {0xbbu, 0x05u, 0xf7u, 0x26u, 0xd0u, 0xe7u, 0x11u, 0x61u}};
static const KraitGuid kIidXUser4 = {
    0x079415e3u, 0x6727u, 0x437fu, {0x8eu, 0x9du, 0x8fu, 0x8fu, 0x9bu, 0x24u, 0x39u, 0xf7u}};
static const KraitGuid kIidXUser5 = {
    0x26f3c674u, 0xa2feu, 0x44fau, {0xb6u, 0xc4u, 0xa3u, 0x23u, 0xbcu, 0x94u, 0xffu, 0x53u}};
static const KraitGuid kIidXUser6 = {
    0x5131d685u, 0x4394u, 0x4ee6u, {0x8cu, 0x18u, 0xbfu, 0xb5u, 0xd4u, 0xaeu, 0xf1u, 0xffu}};
static const KraitGuid kIidXUserGamertag = {
    0xcef4fac0u, 0x7676u, 0x4a94u, {0xa1u, 0x19u, 0x4cu, 0x43u, 0xf9u, 0xebu, 0x5bu, 0x74u}};
static const KraitGuid kIidXGameSave1 = {
    0x704c3f58u, 0xe629u, 0x4cc2u, {0xb1u, 0x97u, 0x30u, 0x51u, 0x1bu, 0x99u, 0x6fu, 0xe2u}};
static const KraitGuid kIidXGameSave2 = {
    0x704c3f58u, 0xe629u, 0x4cc2u, {0xb1u, 0x97u, 0x30u, 0x51u, 0x1bu, 0x99u, 0x6eu, 0xe2u}};
static const KraitGuid kIidXGameSave3 = {
    0x1bfff3afu, 0xf14au, 0x40a3u, {0x8eu, 0x35u, 0x9au, 0xdau, 0x90u, 0x65u, 0x93u, 0xf9u}};
static const KraitGuid kIidXGameSave4 = {
    0xab4ae4fbu, 0x6508u, 0x4950u, {0xa0u, 0x32u, 0x45u, 0xfdu, 0x4bu, 0xf8u, 0xc4u, 0x3bu}};
static const KraitGuid kIidXStore1 = {
    0x0dd112acu, 0x7c24u, 0x448cu, {0xb9u, 0x2bu, 0x39u, 0x60u, 0xfbu, 0x5bu, 0xd3u, 0x0cu}};
static const KraitGuid kIidXStore2 = {
    0x60b09f4eu, 0x1b85u, 0x45b1u, {0x82u, 0x6cu, 0x16u, 0x91u, 0x18u, 0xe2u, 0x30u, 0xe1u}};
static const KraitGuid kIidXStore3 = {
    0x2d42fea5u, 0xe71du, 0x4b76u, {0x97u, 0xcdu, 0xc5u, 0x0au, 0xfbu, 0xb3u, 0xaeu, 0x5du}};
static const KraitGuid kIidXStore4 = {
    0xde3dbdd4u, 0x0b37u, 0x4bdbu, {0xa1u, 0x0eu, 0xacu, 0xf3u, 0xa3u, 0x54u, 0xd0u, 0x6au}};
static const KraitGuid kIidXStore5 = {
    0x5c48dedfu, 0x0b67u, 0x4492u, {0xa4u, 0xb5u, 0x68u, 0x29u, 0xb8u, 0xe7u, 0x96u, 0xe1u}};
static const KraitGuid kIidXStore6 = {
    0xb09d803cu, 0x2414u, 0x4a05u, {0x82u, 0xc6u, 0x66u, 0xdfu, 0xdcu, 0x9eu, 0x9au, 0x44u}};
static const KraitGuid kIidXSystem1 = {
    0xe349bd1au, 0xfc20u, 0x4e40u, {0xb9u, 0x9cu, 0x41u, 0x78u, 0xccu, 0x6bu, 0x40u, 0x9fu}};
static const KraitGuid kIidXSystem2 = {
    0x6fd71f09u, 0x7513u, 0x49f0u, {0x89u, 0xbcu, 0xbfu, 0xafu, 0x5du, 0xf6u, 0xf8u, 0x52u}};
static const KraitGuid kIidXSystem3 = {
    0x67ce4bfcu, 0xb1d1u, 0x4ac7u, {0xbcu, 0x3au, 0xcbu, 0x92u, 0x19u, 0xa9u, 0x7au, 0x85u}};
static const KraitGuid kIidXSystem4 = {
    0xdadc2895u, 0x34b0u, 0x4ef5u, {0xa8u, 0x3eu, 0x45u, 0x11u, 0x4du, 0x62u, 0x9bu, 0x80u}};
static const KraitGuid kIidXSystem5 = {
    0x1861cf2eu, 0xe18bu, 0x4834u, {0xa9u, 0xf5u, 0xb4u, 0xa4u, 0xe6u, 0xefu, 0xb4u, 0xcfu}};
static const KraitGuid kIidXSystemAnalytics = {
    0xb884675du, 0xb738u, 0x4a9cu, {0x81u, 0x5du, 0x9au, 0x9au, 0x1eu, 0x0cu, 0x6cu, 0x9bu}};
static const KraitGuid kIidXPackageClsid = {
    0xaf406016u, 0xe850u, 0x4aa8u, {0xa8u, 0x8du, 0x2fu, 0x3du, 0xcbu, 0x9du, 0xacu, 0x7eu}};
static const KraitGuid kIidXPackage0 = {
    0xbe3f3e9fu, 0xc4b3u, 0x424du, {0x9au, 0x95u, 0xd1u, 0xafu, 0x06u, 0x05u, 0x59u, 0xa5u}};
static const KraitGuid kIidXPackage1 = {
    0x3720de07u, 0xe8e4u, 0x44a3u, {0xadu, 0x32u, 0xb3u, 0x59u, 0xe8u, 0xadu, 0xbeu, 0x55u}};
static const KraitGuid kIidXPackage2 = {
    0xf92d8712u, 0x2b27u, 0x4d8au, {0xbfu, 0x01u, 0x11u, 0xa6u, 0xf8u, 0xe3u, 0xebu, 0x42u}};
static const KraitGuid kIidXPackage3 = {
    0xe2a4734bu, 0x2f4au, 0x456du, {0xaau, 0x8fu, 0xd0u, 0x65u, 0xe0u, 0x4fu, 0xb2u, 0x09u}};
static const KraitGuid kIidXPackage4 = {
    0x0b9d556eu, 0xab70u, 0x43f4u, {0xbau, 0xa0u, 0x99u, 0x99u, 0xacu, 0x4cu, 0xb0u, 0x40u}};
static const KraitGuid kIidXGameRuntimeFeature = {
    0x8836fe87u, 0xedb9u, 0x4fe3u, {0x8du, 0xadu, 0x05u, 0xf0u, 0xd2u, 0xcdu, 0x5bu, 0x40u}};
static const KraitGuid kIidXGameUiClsid = {
    0xdfcd4649u, 0x4ff8u, 0x4043u, {0xbau, 0x07u, 0x35u, 0xd6u, 0x07u, 0xdfu, 0x98u, 0xb0u}};
static const KraitGuid kIidXGameUi1 = {
    0x6eeaa73eu, 0x9669u, 0x43adu, {0xa2u, 0xc7u, 0xd0u, 0xdau, 0x4eu, 0x1fu, 0x50u, 0xa1u}};
static const KraitGuid kIidXGameUi2 = {
    0x36a03122u, 0x9ea3u, 0x4a3au, {0xa8u, 0xa4u, 0x89u, 0x9cu, 0xfdu, 0x85u, 0xd7u, 0xdbu}};
static const KraitGuid kIidXGameUi3 = {
    0xade7eba1u, 0x2093u, 0x42ceu, {0xa5u, 0x44u, 0xa5u, 0x23u, 0xa6u, 0x67u, 0x90u, 0xe0u}};
static const KraitGuid kIidXGameUi4 = {
    0xeaf669dfu, 0x5542u, 0x4590u, {0x99u, 0xa3u, 0x8du, 0xc0u, 0x61u, 0xf8u, 0x37u, 0xccu}};
static const KraitGuid kIidXDisplayClsid = {
    0x03f0fe74u, 0xfdd9u, 0x4e5cu, {0xb6u, 0x30u, 0xf9u, 0x33u, 0x9cu, 0x47u, 0xacu, 0xc5u}};
static const KraitGuid kIidXDisplay1 = {
    0x35f07670u, 0x706eu, 0x4bfbu, {0x94u, 0x76u, 0x09u, 0x07u, 0x98u, 0xc5u, 0xebu, 0xf3u}};
static const KraitGuid kIidXGameActivationClsid = {
    0x7f0fe8b8u, 0xe075u, 0x49abu, {0x9au, 0xa7u, 0xa1u, 0xe0u, 0x65u, 0x48u, 0x9au, 0x9eu}};
static const KraitGuid kIidXGameActivation1 = {
    0x2e4f76feu, 0x0fc7u, 0x461eu, {0xabu, 0x4du, 0xa4u, 0x49u, 0x94u, 0x34u, 0xc3u, 0xcfu}};
static const KraitGuid kIidXGameEvent = {
    0xbbfbdcc7u, 0xbfe7u, 0x409bu, {0xa5u, 0xcau, 0xedu, 0xf0u, 0x54u, 0x96u, 0x0bu, 0x4du}};
static const KraitGuid kIidXGameProtocolClsid = {
    0x95fd18d2u, 0x74ddu, 0x4d7cu, {0xaau, 0x1bu, 0x0bu, 0x51u, 0x82u, 0x76u, 0x65u, 0xd6u}};
static const KraitGuid kIidXGameProtocol1 = {
    0x026b010cu, 0x06c3u, 0x4cddu, {0xbbu, 0xcbu, 0x43u, 0xf2u, 0x29u, 0xdbu, 0x1cu, 0xffu}};
static const KraitGuid kIidXPls1 = {
    0xf4faf4d4u, 0x2d04u, 0x4fceu, {0xb3u, 0xe0u, 0x47u, 0x4au, 0x71u, 0x3au, 0x3eu, 0x84u}};
static const KraitGuid kIidXPls2 = {
    0xd29411dfu, 0x0794u, 0x4553u, {0x8bu, 0x27u, 0x95u, 0xfcu, 0x02u, 0xd0u, 0xf7u, 0x5du}};
static const KraitGuid kIidXPls3 = {
    0x41a4e10cu, 0x5a7eu, 0x41d9u, {0x8cu, 0x37u, 0x37u, 0xbdu, 0xe6u, 0x2au, 0x07u, 0xd6u}};
static const KraitGuid kIidXUserDevice1 = {
    0x7d824997u, 0x10dcu, 0x45abu, {0x86u, 0xb7u, 0x27u, 0x37u, 0x76u, 0x7cu, 0x0bu, 0xf1u}};
static const KraitGuid kIidXUserDevice2 = {
    0x0cc6a956u, 0xe7e1u, 0x4fdfu, {0x93u, 0x41u, 0x9du, 0x5du, 0xa6u, 0x49u, 0xebu, 0xc8u}};
static const KraitGuid kIidXGameInvite1 = {
    0x0651aae2u, 0x4012u, 0x4077u, {0xbfu, 0x84u, 0x8bu, 0x90u, 0x97u, 0x09u, 0x0eu, 0x2cu}};
static const KraitGuid kIidXGameInvite2 = {
    0x014d1cc3u, 0xbcfeu, 0x41ffu, {0xb2u, 0xf0u, 0xe1u, 0xefu, 0x07u, 0x15u, 0x58u, 0x28u}};
static const KraitGuid kIidXAccessibility1 = {
    0x3e241977u, 0x6237u, 0x41e9u, {0x85u, 0x59u, 0x10u, 0x2cu, 0x2du, 0x99u, 0x83u, 0xf1u}};
static const KraitGuid kIidXAccessibility2 = {
    0xd722b373u, 0x8c4du, 0x4692u, {0x9eu, 0x51u, 0xd6u, 0xadu, 0x9bu, 0x37u, 0xaau, 0x7du}};
static const KraitGuid kIidXAppCapture1 = {
    0xa4f1aee2u, 0x4bf1u, 0x4485u, {0xb0u, 0x08u, 0xa7u, 0xc2u, 0x6du, 0x52u, 0xacu, 0x27u}};
static const KraitGuid kIidXAppCapture2 = {
    0x3a949778u, 0x772eu, 0x4799u, {0xbdu, 0xeau, 0x0au, 0x66u, 0x39u, 0xe9u, 0x6bu, 0xaau}};
static const KraitGuid kIidXAppCapture3 = {
    0x2bbca60au, 0x619cu, 0x4fe1u, {0x81u, 0x2eu, 0xfbu, 0x5cu, 0x1du, 0xbdu, 0xcfu, 0x51u}};
static const KraitGuid kIidXAppCapture4 = {
    0x22e672d7u, 0xb4e3u, 0x406cu, {0xbdu, 0x50u, 0x8fu, 0x0du, 0x25u, 0x23u, 0x6fu, 0x9eu}};
static const KraitGuid kIidXAppCaptureMeta = {
    0x186d5592u, 0xa72du, 0x45fbu, {0x95u, 0x60u, 0x11u, 0xaeu, 0xd0u, 0xe6u, 0x64u, 0x7au}};
static const KraitGuid kIidXGameStreamingClsid = {
    0x0a2192aau, 0xb2d5u, 0x4d58u, {0x83u, 0xbeu, 0x38u, 0x3bu, 0x6du, 0x80u, 0x79u, 0x9eu}};
static const KraitGuid kIidXGameStreaming1 = {
    0x8aff07f5u, 0xa1bfu, 0x4db8u, {0x80u, 0xa5u, 0x31u, 0xccu, 0xa0u, 0xdeu, 0x51u, 0xb7u}};
static const KraitGuid kIidXGameStreaming2 = {
    0x5f5e5169u, 0x746cu, 0x4001u, {0xadu, 0x1cu, 0xdau, 0x72u, 0x8du, 0x01u, 0xc9u, 0xebu}};
static const KraitGuid kIidXGameStreaming3 = {
    0x57786622u, 0x6605u, 0x46d0u, {0xb9u, 0x17u, 0x0fu, 0x22u, 0xbbu, 0xcdu, 0x9cu, 0x52u}};
static const KraitGuid kIidXLauncher = {
    0x1b339674u, 0x328du, 0x4283u, {0xa2u, 0x00u, 0x31u, 0x71u, 0xf1u, 0x8du, 0x36u, 0x39u}};

/* IXThreadingImpl COM vtable (31 slots). */
static int32_t k_thr_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXThreading)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}

static int32_t k_thr_async_get_status(void* this_, KraitAsyncBlock* async, uint8_t wait) {
    (void)this_;
    return XAsyncGetStatus(async, wait);
}
static int32_t k_thr_async_get_result_size(void* this_, KraitAsyncBlock* async, size_t* size) {
    (void)this_;
    return XAsyncGetResultSize(async, size);
}
static void k_thr_async_cancel(void* this_, KraitAsyncBlock* async) {
    (void)this_;
    XAsyncCancel(async);
}
static int32_t k_thr_async_run(void* this_, KraitAsyncBlock* async, KraitAsyncWorkCallback work) {
    (void)this_;
    return XAsyncRun(async, work);
}
static int32_t k_thr_async_begin(void* this_, KraitAsyncBlock* async, void* ctx, const void* id, const char* name,
                                 void* provider) {
    (void)this_;
    return XAsyncBegin(async, ctx, id, name, provider);
}
static int32_t k_thr_async_begin_alloc(void* this_, KraitAsyncBlock* async, const void* id, const char* name,
                                       void* provider, size_t alloc_size) {
    (void)this_;
    return XAsyncBeginAlloc(async, id, name, provider, alloc_size);
}
static int32_t k_thr_async_schedule(void* this_, KraitAsyncBlock* async, uint32_t delay_ms) {
    (void)this_;
    return XAsyncSchedule(async, delay_ms);
}
static void k_thr_async_complete(void* this_, KraitAsyncBlock* async, int32_t result, size_t result_size) {
    (void)this_;
    XAsyncComplete(async, result, result_size);
}
static int32_t k_thr_async_get_result(void* this_, KraitAsyncBlock* async, const void* id, size_t buf_size, void* buf,
                                      size_t* used) {
    (void)this_;
    return XAsyncGetResult(async, id, buf_size, buf, used);
}
static int32_t k_thr_tq_create(void* this_, uint32_t work_mode, uint32_t completion_mode, void** queue) {
    (void)this_;
    return XTaskQueueCreate(work_mode, completion_mode, queue);
}
static int32_t k_thr_tq_create_composite(void* this_, void* work_port, void* completion_port, void** queue) {
    (void)this_;
    return XTaskQueueCreateComposite(work_port, completion_port, queue);
}
static int32_t k_thr_tq_get_port(void* this_, void* queue, uint32_t port, void** port_handle) {
    (void)this_;
    return XTaskQueueGetPort(queue, port, port_handle);
}
static int32_t k_thr_tq_dup(void* this_, void* queue, void** duplicate) {
    (void)this_;
    return XTaskQueueDuplicateHandle(queue, duplicate);
}
static uint8_t k_thr_tq_dispatch(void* this_, void* queue, uint32_t port, uint32_t timeout_ms) {
    (void)this_;
    return XTaskQueueDispatch(queue, port, timeout_ms);
}
static void k_thr_tq_close(void* this_, void* queue) {
    (void)this_;
    XTaskQueueCloseHandle(queue);
}
static int32_t k_thr_tq_submit(void* this_, void* queue, uint32_t port, void* ctx, KraitTaskQueueCallback cb) {
    (void)this_;
    return XTaskQueueSubmitCallback(queue, port, ctx, cb);
}
static int32_t k_thr_tq_submit_delayed(void* this_, void* queue, uint32_t port, uint32_t delay_ms, void* ctx,
                                       KraitTaskQueueCallback cb) {
    (void)this_;
    return XTaskQueueSubmitDelayedCallback(queue, port, delay_ms, ctx, cb);
}
static int32_t k_thr_tq_reg_waiter(void* this_, void* queue, uint32_t port, void* wait_handle, void* ctx,
                                   KraitTaskQueueCallback cb, uint64_t* token) {
    (void)this_;
    return XTaskQueueRegisterWaiter(queue, port, wait_handle, ctx, cb, token);
}
static void k_thr_tq_unreg_waiter(void* this_, void* queue, uint64_t token) {
    (void)this_;
    XTaskQueueUnregisterWaiter(queue, token);
}
static int32_t k_thr_tq_terminate(void* this_, void* queue, uint8_t wait, void* ctx, void (*cb)(void*)) {
    (void)this_;
    return XTaskQueueTerminate(queue, wait, ctx, cb);
}
static int32_t k_thr_tq_reg_monitor(void* this_, void* queue, void* ctx, KraitTaskQueueMonitorCallback cb,
                                    uint64_t* token) {
    (void)this_;
    return XTaskQueueRegisterMonitor(queue, ctx, cb, token);
}
static void k_thr_tq_unreg_monitor(void* this_, void* queue, uint64_t token) {
    (void)this_;
    XTaskQueueUnregisterMonitor(queue, token);
}
static uint8_t k_thr_tq_get_current(void* this_, void** queue) {
    (void)this_;
    return XTaskQueueGetCurrentProcessTaskQueue(queue);
}
static void k_thr_tq_set_current(void* this_, void* queue) {
    (void)this_;
    XTaskQueueSetCurrentProcessTaskQueue(queue);
}
static int32_t k_thr_set_time_sensitive(void* this_, uint8_t is_time_sensitive) {
    (void)this_;
    (void)is_time_sensitive;
    return kHrOk;
}
static uint8_t k_thr_tq_is_empty(void* this_, void* queue, uint32_t port) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    KraitPortObject* p;
    uint8_t empty = 1u;
    (void)this_;
    if (!q || q->magic != kMagicQueue || port >= 2u) {
        return 1u;
    }
    p = q->ports[port];
    if (!p || p->magic != kMagicPort) {
        return 1u;
    }
    EnterCriticalSection(&p->cs);
    empty = (p->head == 0) ? 1u : 0u;
    LeaveCriticalSection(&p->cs);
    return empty;
}
static void k_thr_assert_not_time_sensitive(void* this_) {
    (void)this_;
}
static uint8_t k_thr_is_time_sensitive(void* this_) {
    (void)this_;
    return 0u;
}

static const void* const kThreadingVtbl[31] = {
    (const void*)(uintptr_t)k_thr_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_thr_async_get_status,
    (const void*)(uintptr_t)k_thr_async_get_result_size,
    (const void*)(uintptr_t)k_thr_async_cancel,
    (const void*)(uintptr_t)k_thr_async_run,
    (const void*)(uintptr_t)k_thr_async_begin,
    (const void*)(uintptr_t)k_thr_async_begin_alloc,
    (const void*)(uintptr_t)k_thr_async_schedule,
    (const void*)(uintptr_t)k_thr_async_complete,
    (const void*)(uintptr_t)k_thr_async_get_result,
    (const void*)(uintptr_t)k_thr_tq_create,
    (const void*)(uintptr_t)k_thr_tq_create_composite,
    (const void*)(uintptr_t)k_thr_tq_get_port,
    (const void*)(uintptr_t)k_thr_tq_dup,
    (const void*)(uintptr_t)k_thr_tq_dispatch,
    (const void*)(uintptr_t)k_thr_tq_close,
    (const void*)(uintptr_t)k_thr_tq_submit,
    (const void*)(uintptr_t)k_thr_tq_submit_delayed,
    (const void*)(uintptr_t)k_thr_tq_reg_waiter,
    (const void*)(uintptr_t)k_thr_tq_unreg_waiter,
    (const void*)(uintptr_t)k_thr_tq_terminate,
    (const void*)(uintptr_t)k_thr_tq_reg_monitor,
    (const void*)(uintptr_t)k_thr_tq_unreg_monitor,
    (const void*)(uintptr_t)k_thr_tq_get_current,
    (const void*)(uintptr_t)k_thr_tq_set_current,
    (const void*)(uintptr_t)k_thr_set_time_sensitive,
    (const void*)(uintptr_t)k_thr_tq_is_empty,
    (const void*)(uintptr_t)k_thr_assert_not_time_sensitive,
    (const void*)(uintptr_t)k_thr_is_time_sensitive,
};
static KraitComObject g_threading_obj = {kThreadingVtbl};

/* IXErrorImpl COM vtable (6 slots). */
static int32_t k_err_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXError)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static uint8_t k_err_set_callback(void* this_, void* cb, void* ctx) {
    (void)this_;
    (void)cb;
    (void)ctx;
    return 1u;
}
static void k_err_set_options(void* this_, uint32_t dbg, uint32_t non_dbg) {
    (void)this_;
    (void)dbg;
    (void)non_dbg;
}
static const void* const kErrorVtbl[6] = {
    (const void*)(uintptr_t)k_err_qi,           (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_err_set_callback, (const void*)(uintptr_t)k_err_set_options,
};
static KraitComObject g_error_obj = {kErrorVtbl};

/* IXGameImpl..IXGameImpl3 COM vtable (6 slots). */
static int32_t k_game_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXGame1) || k_guid_eq(iid, &kIidXGame2) ||
        k_guid_eq(iid, &kIidXGame3)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_game_get_title_id(void* this_, uint32_t* title_id) {
    (void)this_;
    return XGameGetXboxTitleId(title_id);
}
static const void* const kGameVtbl[6] = {
    (const void*)(uintptr_t)k_game_qi,     (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release, (const void*)(uintptr_t)k_game_get_title_id,
    (const void*)(uintptr_t)k_stub_hr_ok,  (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_game_obj = {kGameVtbl};

/* IXNetworkingImpl / IXNetworkingImpl2 COM vtable (21 slots). */
static int32_t k_net_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXNetworking1) || k_guid_eq(iid, &kIidXNetworking2)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_net_query_udp_port(void* this_, uint16_t* port) {
    (void)this_;
    if (!port) {
        return kHrInvalidArg;
    }
    *port = 3074u;
    return kHrOk;
}
static int32_t k_net_query_udp_port_async(void* this_, KraitAsyncBlock* async) {
    (void)this_;
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, sizeof(uint16_t));
    return kHrOk;
}
static int32_t k_net_query_udp_port_result(void* this_, KraitAsyncBlock* async, uint16_t* port) {
    (void)this_;
    (void)async;
    if (!port) {
        return kHrInvalidArg;
    }
    *port = 3074u;
    return kHrOk;
}
static int32_t k_net_get_connectivity_hint(void* this_, void* hint_out) {
    (void)this_;
    return XNetworkingGetConnectivityHint(hint_out);
}
static int32_t k_net_reg_conn(void* this_, void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)this_;
    return XNetworkingRegisterConnectivityHintChanged(queue, ctx, cb, token);
}
static uint8_t k_net_unreg_conn(void* this_, uint64_t token, uint8_t wait) {
    (void)this_;
    return XNetworkingUnregisterConnectivityHintChanged(token, wait);
}
static int32_t k_net_query_cfg(void* this_, uint32_t setting, uint64_t* value) {
    (void)this_;
    (void)setting;
    if (value) {
        *value = 0u;
    }
    return kHrOk;
}
static int32_t k_net_query_stats(void* this_, uint32_t type, void* stats_out) {
    (void)this_;
    (void)type;
    if (stats_out) {
        k_zero(stats_out, 40u);
    }
    return kHrOk;
}
extern int32_t XNetworkingRegisterPreferredLocalUdpMultiplayerPortChanged(void* queue, void* ctx, void* cb,
                                                                          uint64_t* token);
extern uint8_t XNetworkingUnregisterPreferredLocalUdpMultiplayerPortChanged(uint64_t token, uint8_t wait);
extern int32_t XNetworkingQuerySecurityInformationForUrlAsync(const char* url, KraitAsyncBlock* async);
extern int32_t XNetworkingQuerySecurityInformationForUrlAsyncResultSize(KraitAsyncBlock* async, size_t* size);
extern int32_t XNetworkingQuerySecurityInformationForUrlAsyncResult(KraitAsyncBlock* async, size_t buf_size,
                                                                    size_t* used, uint8_t* buf, void** info);
extern int32_t XNetworkingQuerySecurityInformationForUrlUtf16Async(const uint16_t* url, KraitAsyncBlock* async);
extern int32_t XNetworkingQuerySecurityInformationForUrlUtf16AsyncResultSize(KraitAsyncBlock* async, size_t* size);
extern int32_t XNetworkingQuerySecurityInformationForUrlUtf16AsyncResult(KraitAsyncBlock* async, size_t buf_size,
                                                                         size_t* used, uint8_t* buf, void** info);
extern int32_t XNetworkingVerifyServerCertificate(void* sec_info, uint32_t cert_count, const void* certs);
extern int32_t XUserGetGamerPictureAsync(void* user, uint32_t picture_size, KraitAsyncBlock* async);
extern int32_t XUserGetGamerPictureResultSize(KraitAsyncBlock* async, size_t* size);
extern int32_t XUserGetGamerPictureResult(KraitAsyncBlock* async, size_t buffer_size, uint8_t* buffer, size_t* used);

static int32_t k_net_reg_udp_port(void* this_, void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)this_;
    return XNetworkingRegisterPreferredLocalUdpMultiplayerPortChanged(queue, ctx, cb, token);
}
static uint8_t k_net_unreg_udp_port(void* this_, uint64_t token, uint8_t wait) {
    (void)this_;
    return XNetworkingUnregisterPreferredLocalUdpMultiplayerPortChanged(token, wait);
}
static int32_t k_net_sec_info_async(void* this_, const char* url, KraitAsyncBlock* async) {
    (void)this_;
    k_trace_str("[krait:xgameruntime] k_net_sec_info_async url=", url);
    return XNetworkingQuerySecurityInformationForUrlAsync(url, async);
}
static int32_t k_net_sec_info_result_size(void* this_, KraitAsyncBlock* async, size_t* size) {
    (void)this_;
    k_trace("[krait:xgameruntime] k_net_sec_info_result_size\n");
    return XNetworkingQuerySecurityInformationForUrlAsyncResultSize(async, size);
}
static int32_t k_net_sec_info_result(void* this_, KraitAsyncBlock* async, size_t buf_size, size_t* used, uint8_t* buf,
                                     void** info) {
    (void)this_;
    k_trace_hex2("[krait:xgameruntime] k_net_sec_info_result", (uint64_t)buf_size, (uint64_t)(uintptr_t)buf);
    return XNetworkingQuerySecurityInformationForUrlAsyncResult(async, buf_size, used, buf, info);
}
static int32_t k_net_sec_info_utf16_async(void* this_, const uint16_t* url, KraitAsyncBlock* async) {
    char u_buf[1024];
    (void)this_;
    if (k_trace_on()) {
        k_utf16_to_ascii_buf(url, u_buf, sizeof(u_buf));
        k_trace_str("[krait:xgameruntime] k_net_sec_info_utf16_async url=", u_buf);
    }
    return XNetworkingQuerySecurityInformationForUrlUtf16Async(url, async);
}
static int32_t k_net_sec_info_utf16_result_size(void* this_, KraitAsyncBlock* async, size_t* size) {
    (void)this_;
    k_trace("[krait:xgameruntime] k_net_sec_info_utf16_result_size\n");
    return XNetworkingQuerySecurityInformationForUrlUtf16AsyncResultSize(async, size);
}
static int32_t k_net_sec_info_utf16_result(void* this_, KraitAsyncBlock* async, size_t buf_size, size_t* used,
                                           uint8_t* buf, void** info) {
    (void)this_;
    k_trace_hex2("[krait:xgameruntime] k_net_sec_info_utf16_result", (uint64_t)buf_size, (uint64_t)(uintptr_t)buf);
    return XNetworkingQuerySecurityInformationForUrlUtf16AsyncResult(async, buf_size, used, buf, info);
}
static int32_t k_net_verify_cert(void* this_, void* sec_info, uint32_t cert_count, const void* certs) {
    (void)this_;
    k_trace_hex2("[krait:xgameruntime] k_net_verify_cert", (uint64_t)cert_count, (uint64_t)(uintptr_t)sec_info);
    return XNetworkingVerifyServerCertificate(sec_info, cert_count, certs);
}
static const void* const kNetworkingVtbl[21] = {
    (const void*)(uintptr_t)k_net_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_net_query_udp_port,
    (const void*)(uintptr_t)k_net_query_udp_port_async,
    (const void*)(uintptr_t)k_net_query_udp_port_result,
    (const void*)(uintptr_t)k_net_reg_udp_port,
    (const void*)(uintptr_t)k_net_unreg_udp_port,
    (const void*)(uintptr_t)k_net_sec_info_async,
    (const void*)(uintptr_t)k_net_sec_info_result_size,
    (const void*)(uintptr_t)k_net_sec_info_result,
    (const void*)(uintptr_t)k_net_sec_info_utf16_async,
    (const void*)(uintptr_t)k_net_sec_info_utf16_result_size,
    (const void*)(uintptr_t)k_net_sec_info_utf16_result,
    (const void*)(uintptr_t)k_net_verify_cert,
    (const void*)(uintptr_t)k_net_get_connectivity_hint,
    (const void*)(uintptr_t)k_net_reg_conn,
    (const void*)(uintptr_t)k_net_unreg_conn,
    (const void*)(uintptr_t)k_net_query_cfg,
    (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_net_query_stats,
};
static KraitComObject g_networking_obj = {kNetworkingVtbl};

/* IXUserGamertagImpl COM vtable (4 slots). */
static int32_t k_user_gt_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXUserGamertag)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_user_gt_get(void* this_, void* user, uint32_t component, size_t buf_size, char* buf, size_t* used) {
    (void)this_;
    return XUserGetGamertag(user, component, buf_size, buf, used);
}
static const void* const kUserGamertagVtbl[4] = {
    (const void*)(uintptr_t)k_user_gt_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_user_gt_get,
};
static KraitComObject g_user_gamertag_obj = {kUserGamertagVtbl};

/* IXUserImpl..IXUserImpl6 COM vtable (50 slots). */
static int32_t k_user_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXUser1) || k_guid_eq(iid, &kIidXUser2) ||
        k_guid_eq(iid, &kIidXUser3) || k_guid_eq(iid, &kIidXUser4) || k_guid_eq(iid, &kIidXUser5) ||
        k_guid_eq(iid, &kIidXUser6)) {
        *out = this_;
        return kHrOk;
    }
    if (k_guid_eq(iid, &kIidXUserGamertag)) {
        *out = &g_user_gamertag_obj;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_u_dup(void* this_, void* user, void** dup) {
    (void)this_;
    return XUserDuplicateHandle(user, dup);
}
static void k_u_close(void* this_, void* user) {
    (void)this_;
    XUserCloseHandle(user);
}
extern int32_t XUserCompare(void* user1, void* user2);
static int32_t k_u_compare(void* this_, void* u1, void* u2) {
    (void)this_;
    return XUserCompare(u1, u2);
}
static int32_t k_u_get_gamerpic_async(void* this_, void* user, uint32_t picture_size, KraitAsyncBlock* async) {
    (void)this_;
    return XUserGetGamerPictureAsync(user, picture_size, async);
}
static int32_t k_u_get_gamerpic_sz(void* this_, KraitAsyncBlock* async, size_t* size) {
    (void)this_;
    return XUserGetGamerPictureResultSize(async, size);
}
static int32_t k_u_get_gamerpic_res(void* this_, KraitAsyncBlock* async, size_t buffer_size, uint8_t* buffer,
                                    size_t* used) {
    (void)this_;
    return XUserGetGamerPictureResult(async, buffer_size, buffer, used);
}
static int32_t k_u_get_max_users(void* this_, uint32_t* max_users) {
    (void)this_;
    if (max_users) {
        *max_users = 1u;
    }
    return kHrOk;
}
static int32_t k_u_add_async(void* this_, uint32_t options, KraitAsyncBlock* async) {
    (void)this_;
    return XUserAddAsync(options, async);
}
static int32_t k_u_add_result(void* this_, KraitAsyncBlock* async, void** user) {
    (void)this_;
    return XUserAddResult(async, user);
}
static int32_t k_u_get_local_id(void* this_, void* user, uint64_t* local_id) {
    (void)this_;
    return XUserGetLocalId(user, local_id);
}
static int32_t k_u_find_by_local_id(void* this_, uint64_t local_id, void** user) {
    (void)this_;
    (void)local_id;
    return XUserAddResult(0, user);
}
static int32_t k_u_get_id(void* this_, void* user, uint64_t* xuid) {
    (void)this_;
    return XUserGetId(user, xuid);
}
static int32_t k_u_find_by_id(void* this_, uint64_t xuid, void** user) {
    (void)this_;
    (void)xuid;
    return XUserAddResult(0, user);
}
static int32_t k_u_get_is_guest(void* this_, void* user, uint8_t* is_guest) {
    (void)this_;
    return XUserGetIsGuest(user, is_guest);
}
static int32_t k_u_get_state(void* this_, void* user, uint32_t* state) {
    (void)this_;
    return XUserGetState(user, state);
}
static int32_t k_u_get_age_group(void* this_, void* user, uint32_t* age_group) {
    (void)this_;
    return XUserGetAgeGroup(user, age_group);
}
static int32_t k_u_check_priv(void* this_, void* user, uint32_t opts, uint32_t priv, uint8_t* has_priv,
                              uint32_t* reason) {
    (void)this_;
    return XUserCheckPrivilege(user, opts, priv, has_priv, reason);
}
static int32_t k_u_get_tok_async(void* this_, void* user, uint32_t opts, const char* method, const char* url, size_t hc,
                                 const void* h, size_t bs, const void* b, KraitAsyncBlock* async) {
    (void)this_;
    k_trace_str("[krait:xgameruntime] k_u_get_tok_async url=", url);
    return XUserGetTokenAndSignatureAsync(user, opts, method, url, hc, h, bs, b, async);
}
static int32_t k_u_get_tok_sz(void* this_, KraitAsyncBlock* async, size_t* size) {
    (void)this_;
    return XUserGetTokenAndSignatureResultSize(async, size);
}
static int32_t k_u_get_tok_res(void* this_, KraitAsyncBlock* async, size_t bs, void* buf, void** res, size_t* used) {
    (void)this_;
    k_trace_hex2("[krait:xgameruntime] k_u_get_tok_res", (uint64_t)bs, (uint64_t)(uintptr_t)buf);
    return XUserGetTokenAndSignatureResult(async, bs, buf, res, used);
}
static int32_t k_u_get_tok16_async(void* this_, void* user, uint32_t opts, const uint16_t* method, const uint16_t* url,
                                   size_t hc, const void* h, size_t bs, const void* b, KraitAsyncBlock* async) {
    char u_buf[1024];
    (void)this_;
    if (k_trace_on()) {
        k_utf16_to_ascii_buf(url, u_buf, sizeof(u_buf));
        k_trace_str("[krait:xgameruntime] k_u_get_tok16_async url=", u_buf);
    }
    return XUserGetTokenAndSignatureUtf16Async(user, opts, method, url, hc, h, bs, b, async);
}
static int32_t k_u_get_tok16_sz(void* this_, KraitAsyncBlock* async, size_t* size) {
    (void)this_;
    return XUserGetTokenAndSignatureUtf16ResultSize(async, size);
}
static int32_t k_u_get_tok16_res(void* this_, KraitAsyncBlock* async, size_t bs, void* buf, void** res, size_t* used) {
    (void)this_;
    k_trace_hex2("[krait:xgameruntime] k_u_get_tok16_res", (uint64_t)bs, (uint64_t)(uintptr_t)buf);
    return XUserGetTokenAndSignatureUtf16Result(async, bs, buf, res, used);
}
static int32_t k_u_reg_change(void* this_, void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)this_;
    return XUserRegisterForChangeEvent(queue, ctx, cb, token);
}
static uint8_t k_u_unreg_change(void* this_, uint64_t token, uint8_t wait) {
    (void)this_;
    return XUserUnregisterForChangeEvent(token, wait);
}
static int32_t k_u_get_deferral(void* this_, void** handle) {
    (void)this_;
    if (handle) {
        *handle = (void*)(uintptr_t)0x44454652u;
    }
    return kHrOk;
}
static void k_u_close_deferral(void* this_, void* handle) {
    (void)this_;
    (void)handle;
}

K_DEF_SLOT_ASYNC4(user, "user", 21)
K_DEF_SLOT_HR_OK(user, "user", 22)
K_DEF_SLOT_ASYNC4(user, "user", 29)
K_DEF_SLOT_HR_OK(user, "user", 30)
K_DEF_SLOT_ASYNC4(user, "user", 31)
K_DEF_SLOT_HR_OK(user, "user", 32)
K_DEF_SLOT_ASYNC3(user, "user", 37)
K_DEF_SLOT_HR_OK(user, "user", 38)
K_DEF_SLOT_ASYNC5(user, "user", 39)
K_DEF_SLOT_HR_OK(user, "user", 40)
K_DEF_SLOT_SIZE0(user, "user", 41)
K_DEF_SLOT_BOOL_TRUE(user, "user", 42)
K_DEF_SLOT_HR_OK(user, "user", 43)
K_DEF_SLOT_HR_OK(user, "user", 44)
K_DEF_SLOT_HR_OK(user, "user", 45)
K_DEF_SLOT_HR_OK(user, "user", 46)
K_DEF_SLOT_BOOL_FALSE(user, "user", 47)
K_DEF_SLOT_ASYNC3(user, "user", 48)
K_DEF_SLOT_HR_OK(user, "user", 49)

static const void* const kUserVtbl[50] = {
    (const void*)(uintptr_t)k_user_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_u_dup,
    (const void*)(uintptr_t)k_u_close,
    (const void*)(uintptr_t)k_u_compare,
    (const void*)(uintptr_t)k_u_get_max_users,
    (const void*)(uintptr_t)k_u_add_async,
    (const void*)(uintptr_t)k_u_add_result,
    (const void*)(uintptr_t)k_u_get_local_id,
    (const void*)(uintptr_t)k_u_find_by_local_id,
    (const void*)(uintptr_t)k_u_get_id,
    (const void*)(uintptr_t)k_u_find_by_id,
    (const void*)(uintptr_t)k_u_get_is_guest,
    (const void*)(uintptr_t)k_u_get_state,
    (const void*)(uintptr_t)k_user_gt_get,
    (const void*)(uintptr_t)k_u_get_gamerpic_async,
    (const void*)(uintptr_t)k_u_get_gamerpic_sz,
    (const void*)(uintptr_t)k_u_get_gamerpic_res,
    (const void*)(uintptr_t)k_u_get_age_group,
    (const void*)(uintptr_t)k_u_check_priv,
    (const void*)(uintptr_t)k_slot_user_21,
    (const void*)(uintptr_t)k_slot_user_22,
    (const void*)(uintptr_t)k_u_get_tok_async,
    (const void*)(uintptr_t)k_u_get_tok_sz,
    (const void*)(uintptr_t)k_u_get_tok_res,
    (const void*)(uintptr_t)k_u_get_tok16_async,
    (const void*)(uintptr_t)k_u_get_tok16_sz,
    (const void*)(uintptr_t)k_u_get_tok16_res,
    (const void*)(uintptr_t)k_slot_user_29,
    (const void*)(uintptr_t)k_slot_user_30,
    (const void*)(uintptr_t)k_slot_user_31,
    (const void*)(uintptr_t)k_slot_user_32,
    (const void*)(uintptr_t)k_u_reg_change,
    (const void*)(uintptr_t)k_u_unreg_change,
    (const void*)(uintptr_t)k_u_get_deferral,
    (const void*)(uintptr_t)k_u_close_deferral,
    (const void*)(uintptr_t)k_slot_user_37,
    (const void*)(uintptr_t)k_slot_user_38,
    (const void*)(uintptr_t)k_slot_user_39,
    (const void*)(uintptr_t)k_slot_user_40,
    (const void*)(uintptr_t)k_slot_user_41,
    (const void*)(uintptr_t)k_slot_user_42,
    (const void*)(uintptr_t)k_slot_user_43,
    (const void*)(uintptr_t)k_slot_user_44,
    (const void*)(uintptr_t)k_slot_user_45,
    (const void*)(uintptr_t)k_slot_user_46,
    (const void*)(uintptr_t)k_slot_user_47,
    (const void*)(uintptr_t)k_slot_user_48,
    (const void*)(uintptr_t)k_slot_user_49,
};
static KraitComObject g_user_obj = {kUserVtbl};

/* IXGameSaveImpl..IXGameSaveImpl4 COM vtable (40 slots). */
static int32_t k_gs_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXGameSave1) || k_guid_eq(iid, &kIidXGameSave2) ||
        k_guid_eq(iid, &kIidXGameSave3) || k_guid_eq(iid, &kIidXGameSave4)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_gs_init(void* this_, void* user, const char* scid, uint8_t sync_on_demand, void** provider) {
    (void)this_;
    return XGameSaveInitializeProvider(user, scid, sync_on_demand, provider);
}
static int32_t k_gs_init_async(void* this_, void* user, const char* scid, uint8_t sync_on_demand,
                               KraitAsyncBlock* async) {
    (void)this_;
    return XGameSaveInitializeProviderAsync(user, scid, sync_on_demand, async);
}
static int32_t k_gs_init_res(void* this_, KraitAsyncBlock* async, void** provider) {
    (void)this_;
    return XGameSaveInitializeProviderResult(async, provider);
}
static void k_gs_close_prov(void* this_, void* provider) {
    (void)this_;
    XGameSaveCloseProvider(provider);
}
static int32_t k_gs_quota(void* this_, void* provider, int64_t* remaining) {
    (void)this_;
    return XGameSaveGetRemainingQuota(provider, remaining);
}
static int32_t k_gs_quota_async(void* this_, void* provider, KraitAsyncBlock* async) {
    (void)this_;
    return XGameSaveGetRemainingQuotaAsync(provider, async);
}
static int32_t k_gs_quota_res(void* this_, KraitAsyncBlock* async, int64_t* remaining) {
    (void)this_;
    return XGameSaveGetRemainingQuotaResult(async, remaining);
}
static int32_t k_gs_del_cont(void* this_, void* provider, const char* name) {
    (void)this_;
    return XGameSaveDeleteContainer(provider, name);
}
static int32_t k_gs_del_cont_async(void* this_, void* provider, const char* name, KraitAsyncBlock* async) {
    (void)this_;
    return XGameSaveDeleteContainerAsync(provider, name, async);
}
static int32_t k_gs_del_cont_res(void* this_, KraitAsyncBlock* async) {
    (void)this_;
    return XGameSaveDeleteContainerResult(async);
}
static int32_t k_gs_get_cont_info(void* this_, void* provider, const char* name, void* context,
                                  KraitSaveContainerInfoCb callback) {
    (void)this_;
    return XGameSaveGetContainerInfo(provider, name, context, callback);
}
static int32_t k_gs_enum_cont(void* this_, void* provider, void* ctx, KraitSaveContainerInfoCb cb) {
    (void)this_;
    return XGameSaveEnumerateContainerInfo(provider, ctx, cb);
}
static int32_t k_gs_enum_cont_by_name(void* this_, void* provider, const char* prefix, void* ctx,
                                      KraitSaveContainerInfoCb cb) {
    (void)this_;
    return XGameSaveEnumerateContainerInfoByName(provider, prefix, ctx, cb);
}
static int32_t k_gs_create_cont(void* this_, void* provider, const char* name, void** container) {
    (void)this_;
    return XGameSaveCreateContainer(provider, name, container);
}
static void k_gs_close_cont(void* this_, void* container) {
    (void)this_;
    XGameSaveCloseContainer(container);
}
static int32_t k_gs_enum_blob(void* this_, void* container, void* ctx, KraitSaveBlobInfoCb cb) {
    (void)this_;
    return XGameSaveEnumerateBlobInfo(container, ctx, cb);
}
static int32_t k_gs_enum_blob_by_name(void* this_, void* container, const char* prefix, void* ctx,
                                      KraitSaveBlobInfoCb cb) {
    (void)this_;
    return XGameSaveEnumerateBlobInfoByName(container, prefix, ctx, cb);
}
static int32_t k_gs_read_blob(void* this_, void* container, const char** names, uint32_t* count, size_t size,
                              void* data) {
    (void)this_;
    return XGameSaveReadBlobData(container, names, count, size, data);
}
static int32_t k_gs_read_blob_async(void* this_, void* container, const char** names, uint32_t count,
                                    KraitAsyncBlock* async) {
    (void)this_;
    return XGameSaveReadBlobDataAsync(container, names, count, async);
}
static int32_t k_gs_read_blob_res(void* this_, KraitAsyncBlock* async, size_t size, void* data, uint32_t* count) {
    (void)this_;
    return XGameSaveReadBlobDataResult(async, size, data, count);
}
static int32_t k_gs_create_upd(void* this_, void* container, const char* name, void** update) {
    (void)this_;
    return XGameSaveCreateUpdate(container, name, update);
}
static void k_gs_close_upd(void* this_, void* update) {
    (void)this_;
    XGameSaveCloseUpdate(update);
}
static int32_t k_gs_write(void* this_, void* update, const char* blob_name, const uint8_t* data, size_t size) {
    (void)this_;
    return XGameSaveSubmitBlobWrite(update, blob_name, data, size);
}
static int32_t k_gs_del(void* this_, void* update, const char* blob_name) {
    (void)this_;
    return XGameSaveSubmitBlobDelete(update, blob_name);
}
static int32_t k_gs_submit(void* this_, void* update) {
    (void)this_;
    return XGameSaveSubmitUpdate(update);
}
static int32_t k_gs_submit_async(void* this_, void* update, KraitAsyncBlock* async) {
    (void)this_;
    return XGameSaveSubmitUpdateAsync(update, async);
}
static int32_t k_gs_submit_res(void* this_, KraitAsyncBlock* async) {
    (void)this_;
    return XGameSaveSubmitUpdateResult(async);
}
static int32_t k_gs_files_folder_async(void* this_, void* user, const char* scid, KraitAsyncBlock* async) {
    (void)this_;
    (void)user;
    (void)scid;
    k_ensure_save_root();
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, k_strlen(g_save_root) + 1u);
    return kHrOk;
}
static int32_t k_gs_files_folder_res(void* this_, KraitAsyncBlock* async, size_t buf_size, char* buf) {
    size_t len;
    (void)this_;
    (void)async;
    k_ensure_save_root();
    len = k_strlen(g_save_root) + 1u;
    if (!buf || buf_size < len) {
        return kHrInsufficientBuffer;
    }
    k_copy(buf, g_save_root, len);
    return kHrOk;
}
static int32_t k_gs_files_quota(void* this_, void* user, const char* scid, int64_t* remaining) {
    (void)this_;
    (void)user;
    (void)scid;
    if (!remaining) {
        return kHrInvalidArg;
    }
    *remaining = krait_gs_remaining_quota_bytes();
    return kHrOk;
}

static const void* const kGameSaveVtbl[40] = {
    (const void*)(uintptr_t)k_gs_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_gs_init,
    (const void*)(uintptr_t)k_gs_init_async,
    (const void*)(uintptr_t)k_gs_init_res,
    (const void*)(uintptr_t)k_gs_close_prov,
    (const void*)(uintptr_t)k_gs_quota,
    (const void*)(uintptr_t)k_gs_quota_async,
    (const void*)(uintptr_t)k_gs_quota_res,
    (const void*)(uintptr_t)k_gs_del_cont,
    (const void*)(uintptr_t)k_gs_del_cont_async,
    (const void*)(uintptr_t)k_gs_del_cont_res,
    (const void*)(uintptr_t)k_gs_get_cont_info,
    (const void*)(uintptr_t)k_gs_enum_cont,
    (const void*)(uintptr_t)k_gs_enum_cont_by_name,
    (const void*)(uintptr_t)k_gs_create_cont,
    (const void*)(uintptr_t)k_gs_close_cont,
    (const void*)(uintptr_t)k_gs_enum_blob,
    (const void*)(uintptr_t)k_gs_enum_blob_by_name,
    (const void*)(uintptr_t)k_gs_read_blob,
    (const void*)(uintptr_t)k_gs_read_blob_async,
    (const void*)(uintptr_t)k_gs_read_blob_res,
    (const void*)(uintptr_t)k_gs_create_upd,
    (const void*)(uintptr_t)k_gs_close_upd,
    (const void*)(uintptr_t)k_gs_write,
    (const void*)(uintptr_t)k_gs_del,
    (const void*)(uintptr_t)k_gs_submit,
    (const void*)(uintptr_t)k_gs_submit_async,
    (const void*)(uintptr_t)k_gs_submit_res,
    (const void*)(uintptr_t)k_gs_files_folder_async,
    (const void*)(uintptr_t)k_gs_files_folder_res,
    (const void*)(uintptr_t)k_gs_files_quota,
    (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_gamesave_obj = {kGameSaveVtbl};

/* IXStoreImpl..IXStoreImpl6 COM vtable (84 slots). */
static int32_t k_store_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXStore1) || k_guid_eq(iid, &kIidXStore2) ||
        k_guid_eq(iid, &kIidXStore3) || k_guid_eq(iid, &kIidXStore4) || k_guid_eq(iid, &kIidXStore5) ||
        k_guid_eq(iid, &kIidXStore6)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_st_create(void* this_, void* user, void** ctx) {
    (void)this_;
    k_trace("[krait:xgameruntime] k_st_create\n");
    return XStoreCreateContext(user, ctx);
}
static void k_st_close(void* this_, void* ctx) {
    (void)this_;
    XStoreCloseContext(ctx);
}
static int32_t k_st_acq_pkg_async(void* this_, void* ctx, const char* pkg_id, KraitAsyncBlock* async) {
    (void)this_;
    return XStoreAcquireLicenseForPackageAsync(ctx, pkg_id, async);
}
static int32_t k_st_acq_pkg_res(void* this_, KraitAsyncBlock* async, void** handle) {
    (void)this_;
    return XStoreAcquireLicenseForPackageResult(async, handle);
}
static uint8_t k_st_is_lic_valid(void* this_, void* handle) {
    (void)this_;
    return XStoreIsLicenseValid(handle);
}
static void k_st_close_lic(void* this_, void* handle) {
    (void)this_;
    XStoreCloseLicenseHandle(handle);
}
static int32_t k_st_q_game_lic_async(void* this_, void* ctx, KraitAsyncBlock* async) {
    (void)this_;
    k_trace("[krait:xgameruntime] k_st_q_game_lic_async\n");
    return XStoreQueryGameLicenseAsync(ctx, async);
}
static int32_t k_st_q_game_lic_res(void* this_, KraitAsyncBlock* async, void* lic_out) {
    (void)this_;
    k_trace("[krait:xgameruntime] k_st_q_game_lic_res\n");
    return XStoreQueryGameLicenseResult(async, lic_out);
}
static int32_t k_st_q_addon_async(void* this_, void* ctx, KraitAsyncBlock* async) {
    (void)this_;
    return XStoreQueryAddOnLicensesAsync(ctx, async);
}
static int32_t k_st_q_addon_res(void* this_, KraitAsyncBlock* async, uint32_t count, void* lic) {
    (void)this_;
    return XStoreQueryAddOnLicensesResult(async, count, lic);
}
extern int32_t XStoreQueryProductsResult(KraitAsyncBlock* async, void** query_handle);
extern int32_t XStoreEnumerateProductsQuery(void* query_handle, void* ctx, void* cb);
extern uint8_t XStoreProductsQueryHasMorePages(void* query_handle);
extern void XStoreCloseProductsQueryHandle(void* query_handle);
extern int32_t XStoreQueryAddOnLicensesResultCount(KraitAsyncBlock* async, uint32_t* count);
extern int32_t XStoreQueryGameAndDlcPackageUpdatesAsync(void* ctx, KraitAsyncBlock* async);
extern int32_t XStoreQueryGameAndDlcPackageUpdatesResultCount(KraitAsyncBlock* async, uint32_t* count);
extern int32_t XStoreQueryGameAndDlcPackageUpdatesResult(KraitAsyncBlock* async, uint32_t count, void* updates);
extern uint8_t XPackageIsPackagedProcess(void);

static int32_t k_st_enum_products(void* this_, void* query_handle, void* ctx, void* cb) {
    (void)this_;
    return XStoreEnumerateProductsQuery(query_handle, ctx, cb);
}
static uint8_t k_st_has_more_pages(void* this_, void* query_handle) {
    (void)this_;
    return XStoreProductsQueryHasMorePages(query_handle);
}
static void k_st_close_products_query(void* this_, void* query_handle) {
    (void)this_;
    XStoreCloseProductsQueryHandle(query_handle);
}
static int32_t k_st_q_addon_count(void* this_, KraitAsyncBlock* async, uint32_t* count) {
    (void)this_;
    return XStoreQueryAddOnLicensesResultCount(async, count);
}
static int32_t k_st_q_updates_async(void* this_, void* ctx, KraitAsyncBlock* async) {
    (void)this_;
    return XStoreQueryGameAndDlcPackageUpdatesAsync(ctx, async);
}
static int32_t k_st_q_updates_count(void* this_, KraitAsyncBlock* async, uint32_t* count) {
    (void)this_;
    return XStoreQueryGameAndDlcPackageUpdatesResultCount(async, count);
}
static int32_t k_st_q_updates_res(void* this_, KraitAsyncBlock* async, uint32_t count, void* updates) {
    (void)this_;
    return XStoreQueryGameAndDlcPackageUpdatesResult(async, count, updates);
}
static int32_t k_st_query_handle_res(void* this_, KraitAsyncBlock* async, void** query_handle) {
    (void)this_;
    k_trace("[krait:xgameruntime] k_st_query_handle_res\n");
    return XStoreQueryProductsResult(async, query_handle);
}
K_DEF_SLOT_ASYNC5(store, "store", 5)
K_DEF_SLOT_ASYNC8(store, "store", 7)
K_DEF_SLOT_ASYNC5(store, "store", 9)
K_DEF_SLOT_ASYNC3(store, "store", 11)
K_DEF_SLOT_ASYNC5(store, "store", 13)
K_DEF_SLOT_ASYNC3(store, "store", 17)
K_DEF_SLOT_ASYNC4(store, "store", 24)
K_DEF_SLOT_ASYNC4(store, "store", 26)
K_DEF_SLOT_ASYNC4(store, "store", 33)
K_DEF_SLOT_ASYNC6(store, "store", 35)
extern int32_t XStoreGetUserCollectionsIdAsync(void* ctx, const char* service_ticket, const char* publisher_user_id,
                                               KraitAsyncBlock* async);
extern int32_t XStoreGetUserCollectionsIdResultSize(KraitAsyncBlock* async, size_t* size);
extern int32_t XStoreGetUserCollectionsIdResult(KraitAsyncBlock* async, size_t size, char* value);
extern int32_t XStoreGetUserPurchaseIdAsync(void* ctx, const char* service_ticket, const char* publisher_user_id,
                                            KraitAsyncBlock* async);
extern int32_t XStoreGetUserPurchaseIdResultSize(KraitAsyncBlock* async, size_t* size);
extern int32_t XStoreGetUserPurchaseIdResult(KraitAsyncBlock* async, size_t size, char* value);
extern int32_t XStoreQueryLicenseTokenAsync(void* ctx, const char** product_ids, size_t product_ids_count,
                                            const char* custom_developer_string, KraitAsyncBlock* async);
extern int32_t XStoreQueryLicenseTokenResultSize(KraitAsyncBlock* async, size_t* size);
extern int32_t XStoreQueryLicenseTokenResult(KraitAsyncBlock* async, size_t size, char* value);

static int32_t k_st_get_col_id_async(void* this_, void* ctx, const char* st, const char* puid, KraitAsyncBlock* async) {
    (void)this_;
    return XStoreGetUserCollectionsIdAsync(ctx, st, puid, async);
}
static int32_t k_st_get_col_id_sz(void* this_, KraitAsyncBlock* async, size_t* size) {
    (void)this_;
    return XStoreGetUserCollectionsIdResultSize(async, size);
}
static int32_t k_st_get_col_id_res(void* this_, KraitAsyncBlock* async, size_t size, char* value) {
    (void)this_;
    return XStoreGetUserCollectionsIdResult(async, size, value);
}
static int32_t k_st_get_pur_id_async(void* this_, void* ctx, const char* st, const char* puid, KraitAsyncBlock* async) {
    (void)this_;
    return XStoreGetUserPurchaseIdAsync(ctx, st, puid, async);
}
static int32_t k_st_get_pur_id_sz(void* this_, KraitAsyncBlock* async, size_t* size) {
    (void)this_;
    return XStoreGetUserPurchaseIdResultSize(async, size);
}
static int32_t k_st_get_pur_id_res(void* this_, KraitAsyncBlock* async, size_t size, char* value) {
    (void)this_;
    return XStoreGetUserPurchaseIdResult(async, size, value);
}
static int32_t k_st_q_lic_tok_async(void* this_, void* ctx, const char** product_ids, size_t product_ids_count,
                                    const char* custom_dev_str, KraitAsyncBlock* async) {
    (void)this_;
    return XStoreQueryLicenseTokenAsync(ctx, product_ids, product_ids_count, custom_dev_str, async);
}
static int32_t k_st_q_lic_tok_sz(void* this_, KraitAsyncBlock* async, size_t* size) {
    (void)this_;
    return XStoreQueryLicenseTokenResultSize(async, size);
}
static int32_t k_st_q_lic_tok_res(void* this_, KraitAsyncBlock* async, size_t size, char* value) {
    (void)this_;
    return XStoreQueryLicenseTokenResult(async, size, value);
}

K_DEF_SLOT_HR_OK(store, "store", 36)
K_DEF_SLOT_HR_OK(store, "store", 46)
K_DEF_SLOT_HR_OK(store, "store", 47)
K_DEF_SLOT_HR_OK(store, "store", 48)
K_DEF_SLOT_ASYNC6(store, "store", 49)
K_DEF_SLOT_HR_OK(store, "store", 50)
K_DEF_SLOT_ASYNC3(store, "store", 51)
K_DEF_SLOT_ASYNC7(store, "store", 53)
K_DEF_SLOT_HR_OK(store, "store", 54)
K_DEF_SLOT_ASYNC5(store, "store", 58)
K_DEF_SLOT_HR_OK(store, "store", 59)
K_DEF_SLOT_ASYNC5(store, "store", 60)
K_DEF_SLOT_HR_OK(store, "store", 61)
K_DEF_SLOT_ASYNC5(store, "store", 62)
K_DEF_SLOT_COUNT0(store, "store", 63)
K_DEF_SLOT_HR_OK(store, "store", 64)
K_DEF_SLOT_HR_OK(store, "store", 65)
K_DEF_SLOT_REG5(store, "store", 66)
K_DEF_SLOT_BOOL_TRUE(store, "store", 67)
K_DEF_SLOT_REG5(store, "store", 68)
K_DEF_SLOT_BOOL_TRUE(store, "store", 69)
K_DEF_SLOT_BOOL_FALSE(store, "store", 70)
K_DEF_SLOT_ASYNC4(store, "store", 71)
K_DEF_SLOT_HR_OK(store, "store", 72)
K_DEF_SLOT_ASYNC5(store, "store", 73)
K_DEF_SLOT_HR_OK(store, "store", 74)
K_DEF_SLOT_ASYNC4(store, "store", 75)
K_DEF_SLOT_HR_OK(store, "store", 76)
K_DEF_SLOT_ASYNC6(store, "store", 77)
K_DEF_SLOT_ASYNC5(store, "store", 79)
K_DEF_SLOT_COUNT0(store, "store", 80)
K_DEF_SLOT_HR_OK(store, "store", 81)
K_DEF_SLOT_ASYNC6(store, "store", 82)
K_DEF_SLOT_HR_OK(store, "store", 83)

extern int32_t XStoreCanAcquireLicenseForPackageResult(KraitAsyncBlock* async, void* result);
extern int32_t XStoreCanAcquireLicenseForStoreIdResult(KraitAsyncBlock* async, void* result);
extern int32_t XStoreQueryConsumableBalanceRemainingResult(KraitAsyncBlock* async, void* result);
extern int32_t XStoreAcquireLicenseForDurablesResult(KraitAsyncBlock* async, void** handle);
static int32_t k_st_can_acq_pkg_res(void* this_, KraitAsyncBlock* async, void* result) {
    (void)this_;
    return XStoreCanAcquireLicenseForPackageResult(async, result);
}
static int32_t k_st_can_acq_store_res(void* this_, KraitAsyncBlock* async, void* result) {
    (void)this_;
    return XStoreCanAcquireLicenseForStoreIdResult(async, result);
}
static int32_t k_st_q_cons_bal_res(void* this_, KraitAsyncBlock* async, void* result) {
    (void)this_;
    return XStoreQueryConsumableBalanceRemainingResult(async, result);
}
static int32_t k_st_acq_dur_res(void* this_, KraitAsyncBlock* async, void** handle) {
    (void)this_;
    return XStoreAcquireLicenseForDurablesResult(async, handle);
}

static const void* const kStoreVtbl[84] = {
    (const void*)(uintptr_t)k_store_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_st_create,
    (const void*)(uintptr_t)k_st_close,
    (const void*)(uintptr_t)k_slot_store_5,
    (const void*)(uintptr_t)k_st_query_handle_res,
    (const void*)(uintptr_t)k_slot_store_7,
    (const void*)(uintptr_t)k_st_query_handle_res,
    (const void*)(uintptr_t)k_slot_store_9,
    (const void*)(uintptr_t)k_st_query_handle_res,
    (const void*)(uintptr_t)k_slot_store_11,
    (const void*)(uintptr_t)k_st_query_handle_res,
    (const void*)(uintptr_t)k_slot_store_13,
    (const void*)(uintptr_t)k_st_query_handle_res,
    (const void*)(uintptr_t)k_st_enum_products,
    (const void*)(uintptr_t)k_st_has_more_pages,
    (const void*)(uintptr_t)k_slot_store_17,
    (const void*)(uintptr_t)k_st_query_handle_res,
    (const void*)(uintptr_t)k_st_close_products_query,
    (const void*)(uintptr_t)k_st_acq_pkg_async,
    (const void*)(uintptr_t)k_st_acq_pkg_res,
    (const void*)(uintptr_t)k_st_is_lic_valid,
    (const void*)(uintptr_t)k_st_close_lic,
    (const void*)(uintptr_t)k_slot_store_24,
    (const void*)(uintptr_t)k_st_can_acq_pkg_res,
    (const void*)(uintptr_t)k_slot_store_26,
    (const void*)(uintptr_t)k_st_can_acq_store_res,
    (const void*)(uintptr_t)k_st_q_game_lic_async,
    (const void*)(uintptr_t)k_st_q_game_lic_res,
    (const void*)(uintptr_t)k_st_q_addon_async,
    (const void*)(uintptr_t)k_st_q_addon_count,
    (const void*)(uintptr_t)k_st_q_addon_res,
    (const void*)(uintptr_t)k_slot_store_33,
    (const void*)(uintptr_t)k_st_q_cons_bal_res,
    (const void*)(uintptr_t)k_slot_store_35,
    (const void*)(uintptr_t)k_slot_store_36,
    (const void*)(uintptr_t)k_st_get_col_id_async,
    (const void*)(uintptr_t)k_st_get_col_id_sz,
    (const void*)(uintptr_t)k_st_get_col_id_res,
    (const void*)(uintptr_t)k_st_get_pur_id_async,
    (const void*)(uintptr_t)k_st_get_pur_id_sz,
    (const void*)(uintptr_t)k_st_get_pur_id_res,
    (const void*)(uintptr_t)k_st_q_lic_tok_async,
    (const void*)(uintptr_t)k_st_q_lic_tok_sz,
    (const void*)(uintptr_t)k_st_q_lic_tok_res,
    (const void*)(uintptr_t)k_slot_store_46,
    (const void*)(uintptr_t)k_slot_store_47,
    (const void*)(uintptr_t)k_slot_store_48,
    (const void*)(uintptr_t)k_slot_store_49,
    (const void*)(uintptr_t)k_slot_store_50,
    (const void*)(uintptr_t)k_slot_store_51,
    (const void*)(uintptr_t)k_st_acq_dur_res,
    (const void*)(uintptr_t)k_slot_store_53,
    (const void*)(uintptr_t)k_slot_store_54,
    (const void*)(uintptr_t)k_st_q_updates_async,
    (const void*)(uintptr_t)k_st_q_updates_count,
    (const void*)(uintptr_t)k_st_q_updates_res,
    (const void*)(uintptr_t)k_slot_store_58,
    (const void*)(uintptr_t)k_slot_store_59,
    (const void*)(uintptr_t)k_slot_store_60,
    (const void*)(uintptr_t)k_slot_store_61,
    (const void*)(uintptr_t)k_slot_store_62,
    (const void*)(uintptr_t)k_slot_store_63,
    (const void*)(uintptr_t)k_slot_store_64,
    (const void*)(uintptr_t)k_slot_store_65,
    (const void*)(uintptr_t)k_slot_store_66,
    (const void*)(uintptr_t)k_slot_store_67,
    (const void*)(uintptr_t)k_slot_store_68,
    (const void*)(uintptr_t)k_slot_store_69,
    (const void*)(uintptr_t)k_slot_store_70,
    (const void*)(uintptr_t)k_slot_store_71,
    (const void*)(uintptr_t)k_slot_store_72,
    (const void*)(uintptr_t)k_slot_store_73,
    (const void*)(uintptr_t)k_slot_store_74,
    (const void*)(uintptr_t)k_slot_store_75,
    (const void*)(uintptr_t)k_slot_store_76,
    (const void*)(uintptr_t)k_slot_store_77,
    (const void*)(uintptr_t)k_st_query_handle_res,
    (const void*)(uintptr_t)k_slot_store_79,
    (const void*)(uintptr_t)k_slot_store_80,
    (const void*)(uintptr_t)k_slot_store_81,
    (const void*)(uintptr_t)k_slot_store_82,
    (const void*)(uintptr_t)k_slot_store_83,
};
static KraitComObject g_store_obj = {kStoreVtbl};

/* IXSystemImpl..IXSystemImpl5 COM vtable (9 slots). */
static int32_t k_sys_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXSystem1) || k_guid_eq(iid, &kIidXSystem2) ||
        k_guid_eq(iid, &kIidXSystem3) || k_guid_eq(iid, &kIidXSystem4) || k_guid_eq(iid, &kIidXSystem5)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_sys_console_id(void* this_, size_t buf_size, char* buf, size_t* used) {
    static const char kId[] = "KRAIT00000000001";
    (void)this_;
    if (!buf || buf_size < sizeof(kId)) {
        return kHrInvalidArg;
    }
    k_copy(buf, kId, sizeof(kId));
    if (used) {
        *used = sizeof(kId);
    }
    return kHrOk;
}
static int32_t k_sys_sandbox_id(void* this_, size_t buf_size, char* buf, size_t* used) {
    (void)this_;
    return XSystemGetXboxLiveSandboxId(buf_size, buf, used);
}
static int32_t k_sys_app_dev_id(void* this_, size_t buf_size, char* buf, size_t* used) {
    static const char kId[] = "00000000-0000-0000-0000-000000000001";
    (void)this_;
    if (!buf || buf_size < sizeof(kId)) {
        return kHrInvalidArg;
    }
    k_copy(buf, kId, sizeof(kId));
    if (used) {
        *used = sizeof(kId);
    }
    return kHrOk;
}
static const void* const kSystemVtbl[9] = {
    (const void*)(uintptr_t)k_sys_qi,         (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,    (const void*)(uintptr_t)k_sys_console_id,
    (const void*)(uintptr_t)k_sys_sandbox_id, (const void*)(uintptr_t)k_sys_app_dev_id,
    (const void*)(uintptr_t)k_stub_hr_ok,     (const void*)(uintptr_t)k_stub_bool_true,
    (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_system_obj = {kSystemVtbl};

/* IXSystemAnalyticsImpl COM vtable (4 slots). */
static int32_t k_sysa_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXSystemAnalytics)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static KraitXSystemAnalyticsInfo* k_sysa_get_info(void* this_, KraitXSystemAnalyticsInfo* info_out) {
    (void)this_;
    k_fill_analytics_info(info_out);
    return info_out;
}
static const void* const kSystemAnalyticsVtbl[4] = {
    (const void*)(uintptr_t)k_sysa_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_sysa_get_info,
};
static KraitComObject g_system_analytics_obj = {kSystemAnalyticsVtbl};

/* IXPackageImpl..IXPackageImpl4 COM vtable (42 slots). */
static int32_t k_pkg_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXPackageClsid) || k_guid_eq(iid, &kIidXPackage0) ||
        k_guid_eq(iid, &kIidXPackage1) || k_guid_eq(iid, &kIidXPackage2) || k_guid_eq(iid, &kIidXPackage3) ||
        k_guid_eq(iid, &kIidXPackage4)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_pkg_get_current_id(void* this_, size_t buf_size, char* buf) {
    static const char kPkgId[] = "Krait.Title.Package";
    (void)this_;
    if (!buf || buf_size < sizeof(kPkgId)) {
        return kHrInvalidArg;
    }
    k_copy(buf, kPkgId, sizeof(kPkgId));
    return kHrOk;
}
static uint8_t k_pkg_is_packaged(void* this_) {
    (void)this_;
    return XPackageIsPackagedProcess();
}
static int32_t k_pkg_get_user_locale(void* this_, size_t buf_size, char* buf) {
    (void)this_;
    return XUserGetLocale(buf_size, buf);
}
K_DEF_SLOT_HR_OK(pkg, "pkg", 7)
K_DEF_SLOT_BOOL_FALSE(pkg, "pkg", 8)
K_DEF_SLOT_REG4(pkg, "pkg", 9)
K_DEF_SLOT_BOOL_TRUE(pkg, "pkg", 10)
K_DEF_SLOT_HR_OK(pkg, "pkg", 12)
K_DEF_SLOT_HR_OK(pkg, "pkg", 13)
K_DEF_SLOT_HR_OK(pkg, "pkg", 14)
K_DEF_SLOT_HR_OK(pkg, "pkg", 15)
K_DEF_SLOT_ASYNC6(pkg, "pkg", 16)
K_DEF_SLOT_HR_OK(pkg, "pkg", 18)
K_DEF_SLOT_HR_OK(pkg, "pkg", 19)
K_DEF_SLOT_HR_OK(pkg, "pkg", 20)
K_DEF_SLOT_REG4(pkg, "pkg", 21)
K_DEF_SLOT_BOOL_TRUE(pkg, "pkg", 22)
K_DEF_SLOT_HR_OK(pkg, "pkg", 23)
K_DEF_SLOT_HR_OK(pkg, "pkg", 24)
K_DEF_SLOT_HR_OK(pkg, "pkg", 25)
K_DEF_SLOT_HR_OK(pkg, "pkg", 26)
K_DEF_SLOT_HR_OK(pkg, "pkg", 27)
K_DEF_SLOT_HR_OK(pkg, "pkg", 28)
K_DEF_SLOT_REG4(pkg, "pkg", 29)
K_DEF_SLOT_HR_OK(pkg, "pkg", 30)
K_DEF_SLOT_HR_OK(pkg, "pkg", 31)
K_DEF_SLOT_HR_OK(pkg, "pkg", 32)
K_DEF_SLOT_HR_OK(pkg, "pkg", 33)
K_DEF_SLOT_HR_OK(pkg, "pkg", 34)
K_DEF_SLOT_HR_OK(pkg, "pkg", 35)
K_DEF_SLOT_REG4(pkg, "pkg", 36)
K_DEF_SLOT_ASYNC4(pkg, "pkg", 37)
K_DEF_SLOT_HR_OK(pkg, "pkg", 39)
K_DEF_SLOT_REG4(pkg, "pkg", 40)
K_DEF_SLOT_HR_OK(pkg, "pkg", 41)

extern int32_t XPackageCreateInstallationMonitor(const char* pkg_id, uint32_t selector_count, const void* selectors,
                                                 uint32_t min_interval_ms, void* queue, void** monitor);
extern void XPackageGetInstallationProgress(void* monitor, void* progress);
extern int32_t XPackageInstallChunksResult(KraitAsyncBlock* async, void** monitor);
extern int32_t XPackageMountWithUiResult(KraitAsyncBlock* async, void** mount_handle);
static int32_t k_pkg_create_mon(void* this_, const char* pkg_id, uint32_t selector_count, const void* selectors,
                                uint32_t min_interval_ms, void* queue, void** monitor) {
    (void)this_;
    return XPackageCreateInstallationMonitor(pkg_id, selector_count, selectors, min_interval_ms, queue, monitor);
}
static void k_pkg_get_progress(void* this_, void* monitor, void* progress) {
    (void)this_;
    XPackageGetInstallationProgress(monitor, progress);
}
static int32_t k_pkg_install_res(void* this_, KraitAsyncBlock* async, void** monitor) {
    (void)this_;
    return XPackageInstallChunksResult(async, monitor);
}
static int32_t k_pkg_mount_ui_res(void* this_, KraitAsyncBlock* async, void** mount_handle) {
    (void)this_;
    return XPackageMountWithUiResult(async, mount_handle);
}

static const void* const kPackageVtbl[42] = {
    (const void*)(uintptr_t)k_pkg_qi,           (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,      (const void*)(uintptr_t)k_pkg_get_current_id,
    (const void*)(uintptr_t)k_pkg_is_packaged,  (const void*)(uintptr_t)k_pkg_create_mon,
    (const void*)(uintptr_t)k_pkg_get_progress, (const void*)(uintptr_t)k_slot_pkg_7,
    (const void*)(uintptr_t)k_slot_pkg_8,       (const void*)(uintptr_t)k_slot_pkg_9,
    (const void*)(uintptr_t)k_slot_pkg_10,      (const void*)(uintptr_t)k_pkg_get_user_locale,
    (const void*)(uintptr_t)k_slot_pkg_12,      (const void*)(uintptr_t)k_slot_pkg_13,
    (const void*)(uintptr_t)k_slot_pkg_14,      (const void*)(uintptr_t)k_slot_pkg_15,
    (const void*)(uintptr_t)k_slot_pkg_16,      (const void*)(uintptr_t)k_pkg_install_res,
    (const void*)(uintptr_t)k_slot_pkg_18,      (const void*)(uintptr_t)k_slot_pkg_19,
    (const void*)(uintptr_t)k_slot_pkg_20,      (const void*)(uintptr_t)k_slot_pkg_21,
    (const void*)(uintptr_t)k_slot_pkg_22,      (const void*)(uintptr_t)k_slot_pkg_23,
    (const void*)(uintptr_t)k_slot_pkg_24,      (const void*)(uintptr_t)k_slot_pkg_25,
    (const void*)(uintptr_t)k_slot_pkg_26,      (const void*)(uintptr_t)k_slot_pkg_27,
    (const void*)(uintptr_t)k_slot_pkg_28,      (const void*)(uintptr_t)k_slot_pkg_29,
    (const void*)(uintptr_t)k_slot_pkg_30,      (const void*)(uintptr_t)k_slot_pkg_31,
    (const void*)(uintptr_t)k_slot_pkg_32,      (const void*)(uintptr_t)k_slot_pkg_33,
    (const void*)(uintptr_t)k_slot_pkg_34,      (const void*)(uintptr_t)k_slot_pkg_35,
    (const void*)(uintptr_t)k_slot_pkg_36,      (const void*)(uintptr_t)k_slot_pkg_37,
    (const void*)(uintptr_t)k_pkg_mount_ui_res, (const void*)(uintptr_t)k_slot_pkg_39,
    (const void*)(uintptr_t)k_slot_pkg_40,      (const void*)(uintptr_t)k_slot_pkg_41,
};
static KraitComObject g_package_obj = {kPackageVtbl};

/* IXGameRuntimeFeatureImpl COM vtable (4 slots). */
static int32_t k_feat_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXGameRuntimeFeature)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static uint8_t k_feat_is_available(void* this_, uint32_t feature) {
    (void)this_;
    (void)feature;
    k_trace("[krait:xgameruntime] XGameRuntimeIsFeatureAvailable -> true\n");
    return 1u;
}
static const void* const kFeatureVtbl[4] = {
    (const void*)(uintptr_t)k_feat_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_feat_is_available,
};
static KraitComObject g_feature_obj = {kFeatureVtbl};

/* IXGameUiImpl..IXGameUiImpl4 COM vtable (51 slots; all Show*Async take async as arg 1). */
static int32_t k_ui_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXGameUiClsid) || k_guid_eq(iid, &kIidXGameUi1) ||
        k_guid_eq(iid, &kIidXGameUi2) || k_guid_eq(iid, &kIidXGameUi3) || k_guid_eq(iid, &kIidXGameUi4)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_ui_msg_dialog_res(void* this_, KraitAsyncBlock* async, uint32_t* button) {
    (void)this_;
    (void)async;
    if (button) {
        *button = 0u;
    }
    return kHrOk;
}
K_DEF_SLOT_ASYNC1(gameui, "gameui", 3)
K_DEF_SLOT_ASYNC1(gameui, "gameui", 5)
K_DEF_SLOT_HR_OK(gameui, "gameui", 6)
K_DEF_SLOT_ASYNC1(gameui, "gameui", 7)
K_DEF_SLOT_HR_OK(gameui, "gameui", 8)
K_DEF_SLOT_ASYNC1(gameui, "gameui", 9)
K_DEF_SLOT_HR_OK(gameui, "gameui", 10)
K_DEF_SLOT_ASYNC1(gameui, "gameui", 11)
K_DEF_SLOT_COUNT0(gameui, "gameui", 12)
K_DEF_SLOT_HR_OK(gameui, "gameui", 13)
K_DEF_SLOT_ASYNC1(gameui, "gameui", 14)
K_DEF_SLOT_HR_OK(gameui, "gameui", 15)
K_DEF_SLOT_HR_OK(gameui, "gameui", 16)
K_DEF_SLOT_ASYNC1(gameui, "gameui", 17)
K_DEF_SLOT_SIZE0(gameui, "gameui", 18)
K_DEF_SLOT_HR_OK(gameui, "gameui", 19)
K_DEF_SLOT_HR_OK(gameui, "gameui", 20)
K_DEF_SLOT_HR_OK(gameui, "gameui", 21)
K_DEF_SLOT_HR_OK(gameui, "gameui", 22)
K_DEF_SLOT_HR_OK(gameui, "gameui", 23)
K_DEF_SLOT_ASYNC1(gameui, "gameui", 24)
K_DEF_SLOT_SIZE0(gameui, "gameui", 25)
K_DEF_SLOT_HR_OK(gameui, "gameui", 26)
K_DEF_SLOT_ASYNC1(gameui, "gameui", 27)
K_DEF_SLOT_HR_OK(gameui, "gameui", 28)
K_DEF_SLOT_HR_OK(gameui, "gameui", 29)
K_DEF_SLOT_ASYNC1(gameui, "gameui", 30)
K_DEF_SLOT_HR_OK(gameui, "gameui", 31)
K_DEF_SLOT_HR_OK(gameui, "gameui", 32)
K_DEF_SLOT_HR_OK(gameui, "gameui", 33)
K_DEF_SLOT_HR_OK(gameui, "gameui", 34)
K_DEF_SLOT_HR_OK(gameui, "gameui", 35)
K_DEF_SLOT_HR_OK(gameui, "gameui", 36)
K_DEF_SLOT_HR_OK(gameui, "gameui", 37)
K_DEF_SLOT_HR_OK(gameui, "gameui", 38)
K_DEF_SLOT_HR_OK(gameui, "gameui", 39)
K_DEF_SLOT_ASYNC1(gameui, "gameui", 40)
K_DEF_SLOT_HR_OK(gameui, "gameui", 41)
K_DEF_SLOT_HR_OK(gameui, "gameui", 42)
K_DEF_SLOT_HR_OK(gameui, "gameui", 43)
K_DEF_SLOT_HR_OK(gameui, "gameui", 44)
K_DEF_SLOT_HR_OK(gameui, "gameui", 45)
K_DEF_SLOT_HR_OK(gameui, "gameui", 46)
K_DEF_SLOT_HR_OK(gameui, "gameui", 47)
K_DEF_SLOT_HR_OK(gameui, "gameui", 48)
K_DEF_SLOT_HR_OK(gameui, "gameui", 49)
K_DEF_SLOT_HR_OK(gameui, "gameui", 50)

static const void* const kGameUiVtbl[51] = {
    (const void*)(uintptr_t)k_ui_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_slot_gameui_3,
    (const void*)(uintptr_t)k_ui_msg_dialog_res,
    (const void*)(uintptr_t)k_slot_gameui_5,
    (const void*)(uintptr_t)k_slot_gameui_6,
    (const void*)(uintptr_t)k_slot_gameui_7,
    (const void*)(uintptr_t)k_slot_gameui_8,
    (const void*)(uintptr_t)k_slot_gameui_9,
    (const void*)(uintptr_t)k_slot_gameui_10,
    (const void*)(uintptr_t)k_slot_gameui_11,
    (const void*)(uintptr_t)k_slot_gameui_12,
    (const void*)(uintptr_t)k_slot_gameui_13,
    (const void*)(uintptr_t)k_slot_gameui_14,
    (const void*)(uintptr_t)k_slot_gameui_15,
    (const void*)(uintptr_t)k_slot_gameui_16,
    (const void*)(uintptr_t)k_slot_gameui_17,
    (const void*)(uintptr_t)k_slot_gameui_18,
    (const void*)(uintptr_t)k_slot_gameui_19,
    (const void*)(uintptr_t)k_slot_gameui_20,
    (const void*)(uintptr_t)k_slot_gameui_21,
    (const void*)(uintptr_t)k_slot_gameui_22,
    (const void*)(uintptr_t)k_slot_gameui_23,
    (const void*)(uintptr_t)k_slot_gameui_24,
    (const void*)(uintptr_t)k_slot_gameui_25,
    (const void*)(uintptr_t)k_slot_gameui_26,
    (const void*)(uintptr_t)k_slot_gameui_27,
    (const void*)(uintptr_t)k_slot_gameui_28,
    (const void*)(uintptr_t)k_slot_gameui_29,
    (const void*)(uintptr_t)k_slot_gameui_30,
    (const void*)(uintptr_t)k_slot_gameui_31,
    (const void*)(uintptr_t)k_slot_gameui_32,
    (const void*)(uintptr_t)k_slot_gameui_33,
    (const void*)(uintptr_t)k_slot_gameui_34,
    (const void*)(uintptr_t)k_slot_gameui_35,
    (const void*)(uintptr_t)k_slot_gameui_36,
    (const void*)(uintptr_t)k_slot_gameui_37,
    (const void*)(uintptr_t)k_slot_gameui_38,
    (const void*)(uintptr_t)k_slot_gameui_39,
    (const void*)(uintptr_t)k_slot_gameui_40,
    (const void*)(uintptr_t)k_slot_gameui_41,
    (const void*)(uintptr_t)k_slot_gameui_42,
    (const void*)(uintptr_t)k_slot_gameui_43,
    (const void*)(uintptr_t)k_slot_gameui_44,
    (const void*)(uintptr_t)k_slot_gameui_45,
    (const void*)(uintptr_t)k_slot_gameui_46,
    (const void*)(uintptr_t)k_slot_gameui_47,
    (const void*)(uintptr_t)k_slot_gameui_48,
    (const void*)(uintptr_t)k_slot_gameui_49,
    (const void*)(uintptr_t)k_slot_gameui_50,
};
static KraitComObject g_gameui_obj = {kGameUiVtbl};

/* IXDisplayImpl COM vtable (5 slots). */
static int32_t k_disp_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXDisplayClsid) || k_guid_eq(iid, &kIidXDisplay1)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static const void* const kDisplayVtbl[5] = {
    (const void*)(uintptr_t)k_disp_qi,         (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,     (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_bool_false,
};
static KraitComObject g_display_obj = {kDisplayVtbl};

/* IXGameActivationImpl COM vtable (6 slots). */
static int32_t k_act_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXGameActivationClsid) ||
        k_guid_eq(iid, &kIidXGameActivation1)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static const void* const kActivationVtbl[6] = {
    (const void*)(uintptr_t)k_act_qi,         (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,    (const void*)(uintptr_t)k_stub_reg_token4,
    (const void*)(uintptr_t)k_stub_bool_true, (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_activation_obj = {kActivationVtbl};

/* IXGameEventImpl COM vtable (4 slots). */
static int32_t k_evt_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXGameEvent)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static const void* const kEventVtbl[4] = {
    (const void*)(uintptr_t)k_evt_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_event_obj = {kEventVtbl};

/* IXGameProtocolImpl COM vtable (5 slots). */
static int32_t k_proto_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXGameProtocolClsid) ||
        k_guid_eq(iid, &kIidXGameProtocol1)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
extern int32_t XGameProtocolRegisterForActivation(void* queue, void* ctx, void* cb, uint64_t* token);
extern uint8_t XGameProtocolUnregisterForActivation(uint64_t token, uint8_t wait);
extern int32_t XGameInviteRegisterForEvent(void* queue, void* ctx, void* cb, uint64_t* token);
extern uint8_t XGameInviteUnregisterForEvent(uint64_t token, uint8_t wait);
extern int32_t XGameInviteRegisterForPendingEvent(void* queue, void* ctx, void* cb, uint64_t* token);
extern uint8_t XGameInviteUnregisterForPendingEvent(uint64_t token, uint8_t wait);

static int32_t k_proto_reg(void* this_, void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)this_;
    return XGameProtocolRegisterForActivation(queue, ctx, cb, token);
}
static uint8_t k_proto_unreg(void* this_, uint64_t token, uint8_t wait) {
    (void)this_;
    return XGameProtocolUnregisterForActivation(token, wait);
}
static const void* const kProtocolVtbl[5] = {
    (const void*)(uintptr_t)k_proto_qi,  (const void*)(uintptr_t)k_com_addref,  (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_proto_reg, (const void*)(uintptr_t)k_proto_unreg,
};
static KraitComObject g_protocol_obj = {kProtocolVtbl};

/* IXPersistentLocalStorageImpl..IXPersistentLocalStorageImpl3 COM vtable (9 slots). */
static int32_t k_pls_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXPls1) || k_guid_eq(iid, &kIidXPls2) ||
        k_guid_eq(iid, &kIidXPls3)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_pls_get_path_size(void* this_, size_t* path_size) {
    (void)this_;
    k_ensure_save_root();
    if (!path_size) {
        return kHrInvalidArg;
    }
    *path_size = k_strlen(g_save_root) + 1u;
    return kHrOk;
}
static int32_t k_pls_get_path(void* this_, size_t path_size, char* path, size_t* used) {
    size_t len;
    (void)this_;
    k_ensure_save_root();
    len = k_strlen(g_save_root) + 1u;
    if (!path || path_size < len) {
        return kHrInsufficientBuffer;
    }
    k_copy(path, g_save_root, len);
    if (used) {
        *used = len;
    }
    return kHrOk;
}
static int32_t k_pls_get_space_info(void* this_, void* space_info) {
    uint64_t* u64 = (uint64_t*)space_info;
    (void)this_;
    if (!space_info) {
        return kHrInvalidArg;
    }
    u64[0] = 268435456ULL;
    u64[1] = 268435456ULL;
    u64[2] = 0ULL;
    u64[3] = 268435456ULL;
    return kHrOk;
}
static const void* const kPlsVtbl[9] = {
    (const void*)(uintptr_t)k_pls_qi,         (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,    (const void*)(uintptr_t)k_pls_get_path_size,
    (const void*)(uintptr_t)k_pls_get_path,   (const void*)(uintptr_t)k_pls_get_space_info,
    (const void*)(uintptr_t)k_stub_async_ok3, (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_pls_obj = {kPlsVtbl};

/* IXUserDeviceImpl / IXUserDeviceImpl2 COM vtable (11 slots). */
static int32_t k_udev_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXUserDevice1) || k_guid_eq(iid, &kIidXUserDevice2)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_udev_find_for_device(void* this_, const void* device_id, void** user) {
    (void)this_;
    (void)device_id;
    return XUserAddResult(0, user);
}
static const void* const kUserDeviceVtbl[11] = {
    (const void*)(uintptr_t)k_udev_qi,         (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,     (const void*)(uintptr_t)k_udev_find_for_device,
    (const void*)(uintptr_t)k_stub_reg_token4, (const void*)(uintptr_t)k_stub_bool_true,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_reg_token4,
    (const void*)(uintptr_t)k_stub_bool_true,  (const void*)(uintptr_t)k_stub_async_ok4,
    (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_user_device_obj = {kUserDeviceVtbl};

/* IXGameInviteImpl / IXGameInviteImpl2 COM vtable (8 slots). */
static int32_t k_inv_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXGameInvite1) || k_guid_eq(iid, &kIidXGameInvite2)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_inv_reg(void* this_, void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)this_;
    return XGameInviteRegisterForEvent(queue, ctx, cb, token);
}
static uint8_t k_inv_unreg(void* this_, uint64_t token, uint8_t wait) {
    (void)this_;
    return XGameInviteUnregisterForEvent(token, wait);
}
static int32_t k_inv_reg_pending(void* this_, void* queue, void* ctx, void* cb, uint64_t* token) {
    (void)this_;
    return XGameInviteRegisterForPendingEvent(queue, ctx, cb, token);
}
static uint8_t k_inv_unreg_pending(void* this_, uint64_t token, uint8_t wait) {
    (void)this_;
    return XGameInviteUnregisterForPendingEvent(token, wait);
}
static const void* const kInviteVtbl[8] = {
    (const void*)(uintptr_t)k_inv_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_inv_reg,
    (const void*)(uintptr_t)k_inv_unreg,
    (const void*)(uintptr_t)k_inv_reg_pending,
    (const void*)(uintptr_t)k_inv_unreg_pending,
    (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_invite_obj = {kInviteVtbl};

/* IXAccessibilityImpl / IXAccessibilityImpl2 COM vtable (22 slots). */
static int32_t k_acc_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXAccessibility1) || k_guid_eq(iid, &kIidXAccessibility2)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_acc_cc_props(void* this_, void* props) {
    (void)this_;
    if (props) {
        uint32_t scale_bits = 0x3F800000u; /* IEEE-754 1.0f */
        k_zero(props, 28u);
        k_copy((uint8_t*)props + 20u, &scale_bits, sizeof(scale_bits));
    }
    return kHrOk;
}
static int32_t k_acc_hc_mode(void* this_, uint32_t* mode) {
    (void)this_;
    if (mode) {
        *mode = 0u; /* XHighContrastMode::Off */
    }
    return kHrOk;
}
static const void* const kAccessibilityVtbl[22] = {
    (const void*)(uintptr_t)k_acc_qi,       (const void*)(uintptr_t)k_com_addref, (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_acc_cc_props, (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_acc_hc_mode,
    (const void*)(uintptr_t)k_stub_hr_ok,   (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,   (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,   (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,   (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,   (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_accessibility_obj = {kAccessibilityVtbl};

/* IXAppCaptureImpl..IXAppCaptureImpl4 COM vtable (18 slots). */
static int32_t k_cap_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXAppCapture1) || k_guid_eq(iid, &kIidXAppCapture2) ||
        k_guid_eq(iid, &kIidXAppCapture3) || k_guid_eq(iid, &kIidXAppCapture4)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static const void* const kAppCaptureVtbl[18] = {
    (const void*)(uintptr_t)k_cap_qi,     (const void*)(uintptr_t)k_com_addref, (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok, (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_app_capture_obj = {kAppCaptureVtbl};

/* IXAppCaptureMetadataImpl COM vtable (19 slots). */
static int32_t k_capm_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXAppCaptureMeta)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static const void* const kAppCaptureMetaVtbl[19] = {
    (const void*)(uintptr_t)k_capm_qi,         (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,     (const void*)(uintptr_t)k_stub_bool_false,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_reg_token4, (const void*)(uintptr_t)k_stub_bool_true,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_reg_token4,
    (const void*)(uintptr_t)k_stub_bool_true,
};
static KraitComObject g_app_capture_meta_obj = {kAppCaptureMetaVtbl};

/* IXGameStreamingImpl..IXGameStreamingImpl3 COM vtable (35 slots). */
static int32_t k_stream_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXGameStreamingClsid) ||
        k_guid_eq(iid, &kIidXGameStreaming1) || k_guid_eq(iid, &kIidXGameStreaming2) ||
        k_guid_eq(iid, &kIidXGameStreaming3)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static uint32_t k_stream_zero_u32(void* this_) {
    (void)this_;
    return 0u;
}
static const void* const kGameStreamingVtbl[35] = {
    (const void*)(uintptr_t)k_stream_qi,       (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,     (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_bool_false,
    (const void*)(uintptr_t)k_stub_reg_token4, (const void*)(uintptr_t)k_stub_bool_true,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stream_zero_u32,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stream_zero_u32,
    (const void*)(uintptr_t)k_stub_reg_token4, (const void*)(uintptr_t)k_stub_bool_true,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stream_zero_u32,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_bool_false,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stream_zero_u32,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,      (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_stub_hr_ok,
};
static KraitComObject g_game_streaming_obj = {kGameStreamingVtbl};

/* IXLauncherImpl COM vtable (6 slots). */
static int32_t k_launch_qi(void* this_, const KraitGuid* iid, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    if (k_guid_eq(iid, &kIidUnknown) || k_guid_eq(iid, &kIidXLauncher)) {
        *out = this_;
        return kHrOk;
    }
    *out = 0;
    return kHrNoInterface;
}
static int32_t k_launch_acquire_deferral(void* this_, void** handle) {
    (void)this_;
    if (handle) {
        *handle = (void*)(uintptr_t)0x44495350u;
    }
    return kHrOk;
}
static void k_launch_close_deferral(void* this_, void* handle) {
    (void)this_;
    (void)handle;
}
static const void* const kLauncherVtbl[6] = {
    (const void*)(uintptr_t)k_launch_qi,
    (const void*)(uintptr_t)k_com_addref,
    (const void*)(uintptr_t)k_com_release,
    (const void*)(uintptr_t)k_stub_hr_ok,
    (const void*)(uintptr_t)k_launch_acquire_deferral,
    (const void*)(uintptr_t)k_launch_close_deferral,
};
static KraitComObject g_launcher_obj = {kLauncherVtbl};

/* GDK runtime bootstrap exports resolved by XGameRuntime.lib thunks. */
int32_t InitializeApiImpl(uint32_t gdk_ver, uint32_t gs_ver) {
    (void)gdk_ver;
    (void)gs_ver;
    g_initialized = 1u;
    k_ensure_save_root();
    OutputDebugStringA("[krait:xgameruntime] InitializeApiImpl ok\n");
    return kHrOk;
}

int32_t InitializeApiImplEx(uint32_t gdk_ver, uint32_t gs_ver, char mode) {
    (void)gdk_ver;
    (void)gs_ver;
    (void)mode;
    g_initialized = 1u;
    k_ensure_save_root();
    krait_winhttp_decompress_install();
    OutputDebugStringA("[krait:xgameruntime] InitializeApiImplEx ok\n");
    k_trace_hex2("[krait:xgameruntime] OBJ user/store", (uint64_t)(uintptr_t)&g_user_obj,
                 (uint64_t)(uintptr_t)&g_store_obj);
    k_trace_hex2("[krait:xgameruntime] OBJ net/gamesave", (uint64_t)(uintptr_t)&g_networking_obj,
                 (uint64_t)(uintptr_t)&g_gamesave_obj);
    k_trace_hex2("[krait:xgameruntime] OBJ pkg/thr", (uint64_t)(uintptr_t)&g_package_obj,
                 (uint64_t)(uintptr_t)&g_threading_obj);
    return kHrOk;
}

int32_t InitializeApiImplEx2(uint32_t gdk_ver, uint32_t gs_ver, char mode, const void* options) {
    (void)gdk_ver;
    (void)gs_ver;
    (void)mode;
    (void)options;
    g_initialized = 1u;
    k_ensure_save_root();
    krait_winhttp_decompress_install();
    OutputDebugStringA("[krait:xgameruntime] InitializeApiImplEx2 ok\n");
    return kHrOk;
}

int32_t UninitializeApiImpl(void) {
    g_initialized = 0u;
    OutputDebugStringA("[krait:xgameruntime] UninitializeApiImpl\n");
    return kHrOk;
}

int32_t XErrorReport(int32_t status, const char* message) {
    char buf[256];
    char hex[9];
    size_t pos = 0u;
    k_hex_u32(hex, (uint32_t)status);
    hex[8] = '\0';
    k_append_str(buf, sizeof(buf), &pos, "[krait:xgameruntime] XErrorReport hr=0x");
    k_append_str(buf, sizeof(buf), &pos, hex);
    if (message) {
        k_append_str(buf, sizeof(buf), &pos, " msg=");
        k_append_str(buf, sizeof(buf), &pos, message);
    }
    k_append_str(buf, sizeof(buf), &pos, "\n");
    OutputDebugStringA(buf);
    return kHrOk;
}

int32_t QueryApiImpl(const KraitGuid* class_id, const KraitGuid* interface_id, void** out) {
    if (!out) {
        return kHrInvalidArg;
    }
    *out = 0;
    k_log_query_guid("[krait:xgameruntime] QueryApiImpl", class_id, interface_id);

    if (k_guid_eq(class_id, &kIidXThreading)) {
        return k_thr_qi(&g_threading_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXError)) {
        return k_err_qi(&g_error_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXGame1)) {
        return k_game_qi(&g_game_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXNetworking1)) {
        return k_net_qi(&g_networking_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXUser1)) {
        return k_user_qi(&g_user_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXGameSave1)) {
        return k_gs_qi(&g_gamesave_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXStore1)) {
        return k_store_qi(&g_store_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXSystem1)) {
        return k_sys_qi(&g_system_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXSystemAnalytics)) {
        return k_sysa_qi(&g_system_analytics_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXPackageClsid)) {
        return k_pkg_qi(&g_package_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXGameRuntimeFeature)) {
        return k_feat_qi(&g_feature_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXGameUiClsid)) {
        return k_ui_qi(&g_gameui_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXDisplayClsid)) {
        return k_disp_qi(&g_display_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXGameActivationClsid)) {
        return k_act_qi(&g_activation_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXGameEvent)) {
        return k_evt_qi(&g_event_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXGameProtocolClsid)) {
        return k_proto_qi(&g_protocol_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXPls1)) {
        return k_pls_qi(&g_pls_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXUserDevice1)) {
        return k_udev_qi(&g_user_device_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXGameInvite1)) {
        return k_inv_qi(&g_invite_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXAccessibility1)) {
        return k_acc_qi(&g_accessibility_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXAppCapture1)) {
        return k_cap_qi(&g_app_capture_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXAppCaptureMeta)) {
        return k_capm_qi(&g_app_capture_meta_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXGameStreamingClsid)) {
        return k_stream_qi(&g_game_streaming_obj, interface_id, out);
    }
    if (k_guid_eq(class_id, &kIidXLauncher)) {
        return k_launch_qi(&g_launcher_obj, interface_id, out);
    }

    k_log_query_guid_force("[krait:xgameruntime] QueryApiImpl UNSUPPORTED", class_id, interface_id);
    return kHrNotSupported;
}
