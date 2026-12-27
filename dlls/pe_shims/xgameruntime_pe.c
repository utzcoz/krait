// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

/* Win32 kernel32.dll imports (x64 Windows ABI). */
extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, size_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* ptr);
extern int32_t CreateDirectoryA(const char* path, void* security_attrs);
extern void* CreateFileA(const char* filename, uint32_t access, uint32_t share, void* sec, uint32_t disp,
                         uint32_t flags, void* tmpl);
extern int32_t ReadFile(void* file, void* buf, uint32_t to_read, uint32_t* read_bytes, void* overlapped);
extern int32_t WriteFile(void* file, const void* buf, uint32_t to_write, uint32_t* written, void* overlapped);
extern int32_t GetFileSizeEx(void* file, int64_t* file_size);
extern int32_t CloseHandle(void* handle);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void OutputDebugStringA(const char* msg);
extern uint64_t GetTickCount64(void);
extern void Sleep(uint32_t ms);

static void* const kInvalidHandle = (void*)(uintptr_t)-1;
static const uint32_t kGenericRead = 0x80000000u;
static const uint32_t kGenericWrite = 0x40000000u;
static const uint32_t kFileShareRead = 0x00000001u;
static const uint32_t kCreateAlways = 2u;
static const uint32_t kOpenExisting = 3u;
static const uint32_t kFileAttrNormal = 0x00000080u;
static const int32_t kHrOk = 0;
static const int32_t kHrInvalidArg = (int32_t)0x80070057u;
static const int32_t kHrOutOfMemory = (int32_t)0x8007000Eu;
static const int32_t kHrNotFound = (int32_t)0x80070002u;
static const int32_t kHrPending = (int32_t)0x8000000Au;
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

typedef struct KraitSaveProvider {
    uint32_t magic;
    char root_dir[260];
} KraitSaveProvider;

typedef struct KraitSaveContainer {
    uint32_t magic;
    KraitSaveProvider* provider;
    char dir[260];
} KraitSaveContainer;

typedef struct KraitSaveUpdate {
    uint32_t magic;
    KraitSaveContainer* container;
} KraitSaveUpdate;

typedef struct KraitUserObject {
    uint32_t magic;
    int32_t refs;
    uint64_t xuid;
} KraitUserObject;

typedef struct KraitQueueObject {
    uint32_t magic;
    int32_t refs;
    uint8_t terminated;
} KraitQueueObject;

typedef struct KraitStoreLicense {
    uint32_t magic;
    uint8_t active;
} KraitStoreLicense;

static KraitQueueObject* g_process_queue = 0;
static uint32_t g_initialized = 0u;
static char g_save_root[260];
static const uint32_t kMagicProvider = 0x4B505256u;
static const uint32_t kMagicContainer = 0x4B434E54u;
static const uint32_t kMagicUpdate = 0x4B555044u;
static const uint32_t kMagicUser = 0x4B555352u;
static const uint32_t kMagicQueue = 0x4B515545u;
static const uint32_t kMagicLicense = 0x4B4C4943u;

static void k_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static void k_copy(void* dst, const void* src, size_t n) {
    volatile uint8_t* d = (volatile uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    size_t i;
    for (i = 0u; i < n; ++i) {
        d[i] = s[i];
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

static void* k_alloc(size_t bytes) {
    void* p = HeapAlloc(GetProcessHeap(), 8u /* HEAP_ZERO_MEMORY */, bytes);
    return p;
}

static void k_free(void* ptr) {
    if (ptr) {
        HeapFree(GetProcessHeap(), 0u, ptr);
    }
}

static void k_ensure_save_root(void) {
    uint32_t n;
    if (g_save_root[0] != '\0') {
        return;
    }
    n = GetEnvironmentVariableA("KRAIT_SAVE_DIR", g_save_root, (uint32_t)sizeof(g_save_root));
    if (n == 0u || n >= (uint32_t)sizeof(g_save_root)) {
        k_strcpy(g_save_root, sizeof(g_save_root), "D:\\saves");
    }
    CreateDirectoryA(g_save_root, 0);
}

static void k_complete_async(KraitAsyncBlock* async, int32_t status, size_t result_size) {
    if (!async) {
        return;
    }
    k_copy(&async->internal[0], &status, sizeof(status));
    k_copy(&async->internal[8], &result_size, sizeof(result_size));
    async->internal[16] = 1u;
    if (async->callback) {
        async->callback(async);
    }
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
    OutputDebugStringA("[krait:xgameruntime] XGameRuntimeInitialize ok\n");
    return kHrOk;
}

void XGameRuntimeUninitialize(void) {
    g_initialized = 0u;
    OutputDebugStringA("[krait:xgameruntime] XGameRuntimeUninitialize\n");
}

int32_t XTaskQueueCreate(uint32_t work_mode, uint32_t completion_mode, void** queue) {
    KraitQueueObject* q;
    (void)work_mode;
    (void)completion_mode;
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
    *queue = q;
    return kHrOk;
}

int32_t XTaskQueueDuplicateHandle(void* queue, void** duplicate) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    if (!q || q->magic != kMagicQueue || !duplicate) {
        return kHrInvalidArg;
    }
    q->refs += 1;
    *duplicate = q;
    return kHrOk;
}

void XTaskQueueCloseHandle(void* queue) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    if (!q || q->magic != kMagicQueue) {
        return;
    }
    q->refs -= 1;
    if (q->refs <= 0) {
        if (g_process_queue == q) {
            g_process_queue = 0;
        }
        q->magic = 0u;
        k_free(q);
    }
}

int32_t XTaskQueueSubmitCallback(void* queue, uint32_t port, void* context, KraitTaskQueueCallback cb) {
    (void)queue;
    (void)port;
    if (!cb) {
        return kHrInvalidArg;
    }
    cb(context, 0u);
    return kHrOk;
}

int32_t XTaskQueueSubmitDelayedCallback(void* queue, uint32_t port, uint32_t delay_ms, void* context,
                                        KraitTaskQueueCallback cb) {
    (void)queue;
    (void)port;
    if (!cb) {
        return kHrInvalidArg;
    }
    if (delay_ms > 0u) {
        Sleep(delay_ms);
    }
    cb(context, 0u);
    return kHrOk;
}

uint8_t XTaskQueueDispatch(void* queue, uint32_t port, uint32_t timeout_ms) {
    (void)queue;
    (void)port;
    (void)timeout_ms;
    return 1u;
}

int32_t XTaskQueueTerminate(void* queue, uint8_t wait, void* context, void (*cb)(void*)) {
    KraitQueueObject* q = (KraitQueueObject*)queue;
    (void)wait;
    if (q && q->magic == kMagicQueue) {
        q->terminated = 1u;
    }
    if (cb) {
        cb(context);
    }
    return kHrOk;
}

uint8_t XTaskQueueGetCurrentProcessTaskQueue(void** queue) {
    if (!queue) {
        return 0u;
    }
    if (!g_process_queue) {
        void* created = 0;
        if (XTaskQueueCreate(0u, 0u, &created) == kHrOk) {
            g_process_queue = (KraitQueueObject*)created;
        }
    }
    if (!g_process_queue) {
        return 0u;
    }
    g_process_queue->refs += 1;
    *queue = g_process_queue;
    return 1u;
}

void XTaskQueueSetCurrentProcessTaskQueue(void* queue) {
    g_process_queue = (KraitQueueObject*)queue;
}

int32_t XAsyncGetStatus(KraitAsyncBlock* async, uint8_t wait) {
    int32_t status = kHrOk;
    (void)wait;
    if (!async) {
        return kHrInvalidArg;
    }
    if (async->internal[16] == 0u) {
        return kHrPending;
    }
    k_copy(&status, &async->internal[0], sizeof(status));
    return status;
}

int32_t XAsyncGetResultSize(KraitAsyncBlock* async, size_t* size) {
    size_t sz = 0u;
    if (!async || !size) {
        return kHrInvalidArg;
    }
    k_copy(&sz, &async->internal[8], sizeof(sz));
    *size = sz;
    return kHrOk;
}

int32_t XAsyncBegin(KraitAsyncBlock* async, void* context, const void* identity, const char* name, void* provider) {
    (void)context;
    (void)identity;
    (void)name;
    (void)provider;
    if (!async) {
        return kHrInvalidArg;
    }
    k_zero(async->internal, sizeof(async->internal));
    return kHrOk;
}

void XAsyncComplete(KraitAsyncBlock* async, int32_t result, size_t result_size) {
    k_complete_async(async, result, result_size);
}

int32_t XAsyncSchedule(KraitAsyncBlock* async, uint32_t delay_ms) {
    if (!async) {
        return kHrInvalidArg;
    }
    if (delay_ms > 0u) {
        Sleep(delay_ms);
    }
    k_complete_async(async, kHrOk, 0u);
    return kHrOk;
}

int32_t XUserAddAsync(uint32_t options, KraitAsyncBlock* async) {
    (void)options;
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, sizeof(void*));
    return kHrOk;
}

int32_t XUserAddResult(KraitAsyncBlock* async, void** new_user) {
    KraitUserObject* u;
    (void)async;
    if (!new_user) {
        return kHrInvalidArg;
    }
    u = (KraitUserObject*)k_alloc(sizeof(KraitUserObject));
    if (!u) {
        return kHrOutOfMemory;
    }
    u->magic = kMagicUser;
    u->refs = 1;
    u->xuid = kDefaultXuid;
    *new_user = u;
    return kHrOk;
}

int32_t XUserDuplicateHandle(void* handle, void** duplicated) {
    KraitUserObject* u = (KraitUserObject*)handle;
    if (!u || u->magic != kMagicUser || !duplicated) {
        return kHrInvalidArg;
    }
    u->refs += 1;
    *duplicated = u;
    return kHrOk;
}

void XUserCloseHandle(void* user) {
    KraitUserObject* u = (KraitUserObject*)user;
    if (!u || u->magic != kMagicUser) {
        return;
    }
    u->refs -= 1;
    if (u->refs <= 0) {
        u->magic = 0u;
        k_free(u);
    }
}

int32_t XUserGetId(void* user, uint64_t* user_id) {
    KraitUserObject* u = (KraitUserObject*)user;
    if (!user_id) {
        return kHrInvalidArg;
    }
    *user_id = (u && u->magic == kMagicUser) ? u->xuid : kDefaultXuid;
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
    size_t len = k_strlen(kDefaultGamertag);
    (void)user;
    (void)component;
    if (!buf || buf_size < len + 1u) {
        return kHrInvalidArg;
    }
    k_copy(buf, kDefaultGamertag, len + 1u);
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

int32_t XUserGetTokenAndSignatureAsync(void* user, uint32_t options, const char* method, const char* url,
                                       size_t header_count, const void* headers, size_t body_size, const void* body,
                                       KraitAsyncBlock* async) {
    (void)user;
    (void)options;
    (void)method;
    (void)url;
    (void)header_count;
    (void)headers;
    (void)body_size;
    (void)body;
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, 32u);
    return kHrOk;
}

int32_t XUserGetTokenAndSignatureResultSize(KraitAsyncBlock* async, size_t* size) {
    (void)async;
    if (!size) {
        return kHrInvalidArg;
    }
    *size = 32u;
    return kHrOk;
}

int32_t XUserGetTokenAndSignatureResult(KraitAsyncBlock* async, size_t buf_size, void* buf, void** result,
                                        size_t* used) {
    (void)async;
    if (!buf || buf_size < 32u) {
        return kHrInvalidArg;
    }
    k_zero(buf, 32u);
    if (result) {
        *result = buf;
    }
    if (used) {
        *used = 32u;
    }
    return kHrOk;
}

int32_t XUserGetTokenAndSignatureUtf16Async(void* user, uint32_t options, const uint16_t* method, const uint16_t* url,
                                            size_t header_count, const void* headers, size_t body_size,
                                            const void* body, KraitAsyncBlock* async) {
    (void)user;
    (void)options;
    (void)method;
    (void)url;
    (void)header_count;
    (void)headers;
    (void)body_size;
    (void)body;
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, 32u);
    return kHrOk;
}

int32_t XUserGetTokenAndSignatureUtf16ResultSize(KraitAsyncBlock* async, size_t* size) {
    return XUserGetTokenAndSignatureResultSize(async, size);
}

int32_t XUserGetTokenAndSignatureUtf16Result(KraitAsyncBlock* async, size_t buf_size, void* buf, void** result,
                                             size_t* used) {
    return XUserGetTokenAndSignatureResult(async, buf_size, buf, result, used);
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

int32_t XGameSaveInitializeProvider(void* user, const char* scid, uint8_t sync_on_demand, void** provider) {
    KraitSaveProvider* p;
    (void)user;
    (void)scid;
    (void)sync_on_demand;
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

int32_t XGameSaveCreateContainer(void* provider, const char* name, void** container) {
    KraitSaveProvider* p = (KraitSaveProvider*)provider;
    KraitSaveContainer* c;
    if (!p || p->magic != kMagicProvider || !name || !container) {
        return kHrInvalidArg;
    }
    c = (KraitSaveContainer*)k_alloc(sizeof(KraitSaveContainer));
    if (!c) {
        return kHrOutOfMemory;
    }
    c->magic = kMagicContainer;
    c->provider = p;
    k_path_join(c->dir, sizeof(c->dir), p->root_dir, name);
    CreateDirectoryA(c->dir, 0);
    *container = c;
    return kHrOk;
}

void XGameSaveCloseContainer(void* container) {
    KraitSaveContainer* c = (KraitSaveContainer*)container;
    if (c && c->magic == kMagicContainer) {
        c->magic = 0u;
        k_free(c);
    }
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
    u->container = c;
    *update = u;
    return kHrOk;
}

int32_t XGameSaveSubmitBlobWrite(void* update, const char* blob_name, const uint8_t* data, size_t size) {
    KraitSaveUpdate* u = (KraitSaveUpdate*)update;
    char path[520];
    void* fh;
    uint32_t written = 0u;
    if (!u || u->magic != kMagicUpdate || !blob_name) {
        return kHrInvalidArg;
    }
    k_path_join(path, sizeof(path), u->container->dir, blob_name);
    fh = CreateFileA(path, kGenericWrite, 0u, 0, kCreateAlways, kFileAttrNormal, 0);
    if (fh == kInvalidHandle) {
        return kHrNotFound;
    }
    if (data && size > 0u) {
        WriteFile(fh, data, (uint32_t)size, &written, 0);
    }
    CloseHandle(fh);
    return kHrOk;
}

int32_t XGameSaveSubmitBlobDelete(void* update, const char* blob_name) {
    (void)update;
    (void)blob_name;
    return kHrOk;
}

int32_t XGameSaveSubmitUpdate(void* update) {
    (void)update;
    return kHrOk;
}

int32_t XGameSaveSubmitUpdateAsync(void* update, KraitAsyncBlock* async) {
    (void)update;
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, 0u);
    return kHrOk;
}

int32_t XGameSaveSubmitUpdateResult(KraitAsyncBlock* async) {
    return XAsyncGetStatus(async, 0u);
}

void XGameSaveCloseUpdate(void* update) {
    KraitSaveUpdate* u = (KraitSaveUpdate*)update;
    if (u && u->magic == kMagicUpdate) {
        u->magic = 0u;
        k_free(u);
    }
}

int32_t XGameSaveReadBlobData(void* container, const char** blob_names, uint32_t blob_count, uint32_t* count_of_blobs,
                              size_t blobs_size, void* blobs_data) {
    KraitSaveContainer* c = (KraitSaveContainer*)container;
    char path[520];
    void* fh;
    int64_t fsz = 0;
    uint32_t read_bytes = 0u;
    (void)blob_count;
    if (!c || c->magic != kMagicContainer || !blob_names || !blob_names[0]) {
        return kHrInvalidArg;
    }
    k_path_join(path, sizeof(path), c->dir, blob_names[0]);
    fh = CreateFileA(path, kGenericRead, kFileShareRead, 0, kOpenExisting, kFileAttrNormal, 0);
    if (fh == kInvalidHandle) {
        return kHrNotFound;
    }
    GetFileSizeEx(fh, &fsz);
    if (blobs_data && fsz > 0 && (size_t)fsz <= blobs_size) {
        ReadFile(fh, blobs_data, (uint32_t)fsz, &read_bytes, 0);
    }
    CloseHandle(fh);
    if (count_of_blobs) {
        *count_of_blobs = 1u;
    }
    return kHrOk;
}

int32_t XGameSaveReadBlobDataAsync(void* container, const char** blob_names, uint32_t blob_count,
                                   KraitAsyncBlock* async) {
    (void)container;
    (void)blob_names;
    (void)blob_count;
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, 0u);
    return kHrOk;
}

int32_t XGameSaveReadBlobDataResult(KraitAsyncBlock* async, size_t blobs_size, void* blobs_data, uint32_t* count) {
    (void)async;
    (void)blobs_size;
    (void)blobs_data;
    if (count) {
        *count = 0u;
    }
    return kHrOk;
}

int32_t XGameSaveGetRemainingQuota(void* provider, int64_t* remaining) {
    (void)provider;
    if (!remaining) {
        return kHrInvalidArg;
    }
    *remaining = 268435456LL; /* 256 MiB */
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

int32_t XGameSaveEnumerateContainerInfo(void* provider, void* ctx, void* cb) {
    (void)provider;
    (void)ctx;
    (void)cb;
    return kHrOk;
}

int32_t XGameSaveEnumerateBlobInfo(void* container, void* ctx, void* cb) {
    (void)container;
    (void)ctx;
    (void)cb;
    return kHrOk;
}

int32_t XStoreCreateContext(void* user, void** context) {
    (void)user;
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
    if (!async) {
        return kHrInvalidArg;
    }
    k_complete_async(async, kHrOk, 64u);
    return kHrOk;
}

int32_t XStoreQueryGameLicenseResult(KraitAsyncBlock* async, void* license_out) {
    uint8_t* p = (uint8_t*)license_out;
    (void)async;
    if (!p) {
        return kHrInvalidArg;
    }
    k_zero(p, 64u);
    p[0] = 1u; /* isActive */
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

int32_t XStoreQueryAddOnLicensesResult(KraitAsyncBlock* async, uint32_t count, void* licenses) {
    (void)async;
    (void)count;
    (void)licenses;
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

int32_t XNetworkingGetConnectivityHint(void* hint_out) {
    uint8_t* p = (uint8_t*)hint_out;
    if (!p) {
        return kHrInvalidArg;
    }
    k_zero(p, 16u);
    return kHrOk;
}

int32_t XNetworkingRegisterConnectivityHintChanged(void* queue, void* context, void* cb, uint64_t* token) {
    (void)queue;
    (void)context;
    (void)cb;
    if (token) {
        *token = 1u;
    }
    return kHrOk;
}

uint8_t XNetworkingUnregisterConnectivityHintChanged(uint64_t token, uint8_t wait) {
    (void)token;
    (void)wait;
    return 1u;
}

int32_t XSystemGetAnalyticsInfo(void* info_out) {
    if (!info_out) {
        return kHrInvalidArg;
    }
    k_zero(info_out, 32u);
    return kHrOk;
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
    (void)buf_size;
    if (buf) {
        buf[0] = '\0';
    }
    if (used) {
        *used = 0u;
    }
    return kHrOk;
}

int32_t XGameGetXboxTitleId(uint32_t* title_id) {
    (void)GetTickCount64;
    if (!title_id) {
        return kHrInvalidArg;
    }
    *title_id = g_initialized ? 0x00000001u : 0u;
    return kHrOk;
}
