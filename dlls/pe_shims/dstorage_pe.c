// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void OutputDebugStringA(const char* msg);
extern void* CreateFileW(const uint16_t* path, uint32_t access, uint32_t share, void* sa, uint32_t disp, uint32_t flags,
                         void* tmpl);
extern int32_t ReadFile(void* h, void* buf, uint32_t n, uint32_t* rd, void* ov);
extern int32_t SetFilePointerEx(void* h, int64_t dist, int64_t* new_pos, uint32_t method);
extern int32_t GetFileSizeEx(void* h, int64_t* sz);
extern void* CreateEventA(void* sa, int32_t manual, int32_t init, const char* name);
extern int32_t SetEvent(void* h);
extern int32_t ResetEvent(void* h);
extern int32_t CloseHandle(void* h);
typedef struct DsCriticalSection {
    uint64_t opaque[5];
} DsCriticalSection;
extern void InitializeCriticalSection(DsCriticalSection* cs);
extern void EnterCriticalSection(DsCriticalSection* cs);
extern void LeaveCriticalSection(DsCriticalSection* cs);
extern void DeleteCriticalSection(DsCriticalSection* cs);

static void ds_zero(void* dst, uint64_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    uint64_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static void ds_copy(void* dst, const void* src, uint64_t n) {
    uint8_t* d = (uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    uint64_t i = 0u;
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

static void ds_write_u32_le(volatile uint8_t* dst, uint32_t v) {
    uint32_t i;
    for (i = 0u; i < 4u; ++i) {
        dst[i] = (uint8_t)((v >> (i * 8u)) & 0xFFu);
    }
}

typedef struct DsObj {
    const void* const* vtbl;
    int32_t ref_count;
    void* file_handle;
    DsCriticalSection file_cs;
    int32_t file_cs_init;
    void* error_event;
    uint32_t codec_format;
    uint32_t num_threads;
    uint32_t failure_count;
    int32_t first_failure_hr;
    uint32_t status_cap;
    int32_t* status_hrs;
    uint8_t* status_done;
} DsObj;

typedef struct DsRequest {
    uint8_t compression_format;
    uint8_t reserved1[7];
    uint64_t flags;
    union {
        struct {
            const void* buffer;
            uint32_t size;
            uint32_t pad;
        } memory;
        struct {
            DsObj* source;
            uint64_t offset;
            uint32_t size;
            uint32_t pad;
        } file;
    } source;
    union {
        struct {
            void* buffer;
            uint32_t size;
            uint32_t pad;
        } memory;
        uint8_t raw[40];
    } dest;
    uint32_t uncompressed_size;
    uint32_t pad;
    uint64_t cancellation_tag;
    const char* name;
} DsRequest;
_Static_assert(sizeof(DsRequest) == 104u, "DSTORAGE_REQUEST Win64 ABI size");

typedef int32_t (*DsFenceSignalFn)(void* fence, uint64_t value);

static uint32_t ds_add_ref(DsObj* self) {
    if (!self) {
        return 0u;
    }
    return (uint32_t)__atomic_add_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
}

static uint32_t ds_release(DsObj* self) {
    int32_t rem;
    if (!self) {
        return 0u;
    }
    rem = __atomic_sub_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
    if (rem <= 0) {
        if (self->file_handle && self->file_handle != (void*)(intptr_t)-1) {
            CloseHandle(self->file_handle);
        }
        if (self->file_cs_init) {
            DeleteCriticalSection(&self->file_cs);
            self->file_cs_init = 0;
        }
        if (self->error_event) {
            CloseHandle(self->error_event);
        }
        if (self->status_hrs) {
            HeapFree(GetProcessHeap(), 0u, self->status_hrs);
        }
        if (self->status_done) {
            HeapFree(GetProcessHeap(), 0u, self->status_done);
        }
        HeapFree(GetProcessHeap(), 0u, self);
        return 0u;
    }
    return (uint32_t)rem;
}

static int32_t ds_qi(DsObj* self, const void* riid, void** out) {
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)0;
    if (!self) {
        return (int32_t)0x80004003u;
    }
    ds_add_ref(self);
    *out = self;
    return 0;
}

static int32_t ds_ok(void) {
    return 0;
}
static void ds_void(void) {}

static const void* const g_file_vtbl[];
static const void* const g_queue_vtbl[];
static const void* const g_status_vtbl[];
static const void* const g_factory_vtbl[];
static const void* const g_codec_vtbl[];

static DsObj* ds_alloc(const void* const* vtbl) {
    DsObj* obj = (DsObj*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(DsObj));
    if (!obj) {
        return (DsObj*)0;
    }
    obj->vtbl = vtbl;
    obj->ref_count = 1;
    obj->file_handle = (void*)(intptr_t)-1;
    obj->error_event = (void*)0;
    obj->codec_format = 0u;
    obj->num_threads = 1u;
    return obj;
}

static void file_close(DsObj* self) {
    if (!self) {
        return;
    }
    if (self->file_cs_init) {
        EnterCriticalSection(&self->file_cs);
    }
    if (self->file_handle != (void*)(intptr_t)-1) {
        CloseHandle(self->file_handle);
        self->file_handle = (void*)(intptr_t)-1;
    }
    if (self->file_cs_init) {
        LeaveCriticalSection(&self->file_cs);
    }
}

static int32_t file_get_info(DsObj* self, uint8_t* info) {
    int64_t sz = 0;
    uint32_t attr = 0x80u; /* FILE_ATTRIBUTE_NORMAL */
    uint32_t hi;
    uint32_t lo;
    volatile uint8_t* d = (volatile uint8_t*)info;
    uint32_t i;
    if (!self || !info) {
        return (int32_t)0x80070057u;
    }
    ds_zero(info, 52u); /* sizeof(BY_HANDLE_FILE_INFORMATION) */
    if (self->file_handle == (void*)(intptr_t)-1) {
        return (int32_t)0x80070006u;
    }
    if (!GetFileSizeEx(self->file_handle, &sz)) {
        return (int32_t)0x80004005u;
    }
    hi = (uint32_t)((uint64_t)sz >> 32);
    lo = (uint32_t)((uint64_t)sz & 0xFFFFFFFFu);
    for (i = 0u; i < 4u; ++i) {
        d[i] = (uint8_t)((attr >> (i * 8u)) & 0xFFu);
        d[32u + i] = (uint8_t)((hi >> (i * 8u)) & 0xFFu);
        d[36u + i] = (uint8_t)((lo >> (i * 8u)) & 0xFFu);
    }
    return 0;
}

static void queue_record_error(DsObj* self, int32_t hr) {
    if (!self || hr >= 0) {
        return;
    }
    int32_t expected_hr = 0;
    __atomic_compare_exchange_n(&self->first_failure_hr, &expected_hr, hr, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE);
    __atomic_add_fetch(&self->failure_count, 1u, __ATOMIC_ACQ_REL);
    void* ev = __atomic_load_n(&self->error_event, __ATOMIC_ACQUIRE);
    if (ev) {
        SetEvent(ev);
    }
}

static void queue_enqueue_request(DsObj* self, const DsRequest* req) {
    uint64_t source_type;
    uint64_t dest_type;
    if (!self || !req) {
        return;
    }
    source_type = req->flags & 0x1u;
    dest_type = (req->flags >> 1) & 0x7Fu;
    if (req->compression_format != 0u || dest_type != 0u) {
        queue_record_error(self, (int32_t)0x80004001u); /* E_NOTIMPL */
        return;
    }
    if (!req->dest.memory.buffer || req->dest.memory.size == 0u) {
        if (req->source.file.size > 0u) {
            queue_record_error(self, (int32_t)0x80070057u);
        }
        return;
    }
    if (source_type == 1u) {
        uint32_t n = req->source.memory.size;
        if (!req->source.memory.buffer || n > req->dest.memory.size) {
            queue_record_error(self, (int32_t)0x80070057u);
            return;
        }
        ds_copy(req->dest.memory.buffer, req->source.memory.buffer, (uint64_t)n);
        return;
    }
    if (source_type == 0u) {
        DsObj* fobj = req->source.file.source;
        uint32_t rem = req->source.file.size;
        uint8_t* dst = (uint8_t*)req->dest.memory.buffer;
        int64_t new_pos = 0;
        if (!fobj || fobj->vtbl != g_file_vtbl) {
            queue_record_error(self, (int32_t)0x80070006u);
            return;
        }
        if (rem > req->dest.memory.size) {
            queue_record_error(self, (int32_t)0x8007007Au);
            return;
        }
        if (fobj->file_cs_init) {
            EnterCriticalSection(&fobj->file_cs);
        }
        if (fobj->file_handle == (void*)(intptr_t)-1) {
            if (fobj->file_cs_init) {
                LeaveCriticalSection(&fobj->file_cs);
            }
            queue_record_error(self, (int32_t)0x80070006u);
            return;
        }
        if (!SetFilePointerEx(fobj->file_handle, (int64_t)req->source.file.offset, &new_pos, 0u)) {
            if (fobj->file_cs_init) {
                LeaveCriticalSection(&fobj->file_cs);
            }
            queue_record_error(self, (int32_t)0x80004005u);
            return;
        }
        while (rem > 0u) {
            uint32_t got = 0u;
            if (!ReadFile(fobj->file_handle, dst, rem, &got, (void*)0) || got == 0u) {
                if (fobj->file_cs_init) {
                    LeaveCriticalSection(&fobj->file_cs);
                }
                queue_record_error(self, (int32_t)0x80070026u); /* ERROR_HANDLE_EOF */
                return;
            }
            dst += got;
            rem -= got;
        }
        if (fobj->file_cs_init) {
            LeaveCriticalSection(&fobj->file_cs);
        }
    }
}

static void queue_enqueue_status(DsObj* self, DsObj* status_array, uint32_t index) {
    if (!self || !status_array || status_array->vtbl != g_status_vtbl || index >= status_array->status_cap) {
        return;
    }
    if (status_array->status_hrs) {
        uint32_t count = __atomic_load_n(&self->failure_count, __ATOMIC_ACQUIRE);
        int32_t first_hr = __atomic_load_n(&self->first_failure_hr, __ATOMIC_ACQUIRE);
        status_array->status_hrs[index] = (count > 0u) ? first_hr : 0;
    }
    if (status_array->status_done) {
        __atomic_store_n(&status_array->status_done[index], 1u, __ATOMIC_RELEASE);
    }
}

static void queue_enqueue_signal(DsObj* self, void* fence, uint64_t value) {
    void** vtbl;
    (void)self;
    if (!fence) {
        return;
    }
    vtbl = *(void***)fence;
    if (vtbl && vtbl[10]) {
        int32_t hr = ((DsFenceSignalFn)(uintptr_t)vtbl[10])(fence, value);
        if (hr < 0) {
            queue_record_error(self, hr);
        }
    }
}

static void* queue_get_error_event(DsObj* self) {
    if (!self) {
        return (void*)0;
    }
    if (!self->error_event) {
        self->error_event = CreateEventA((void*)0, 1, 0, (const char*)0);
    }
    return self->error_event;
}

static void queue_retrieve_error_record(DsObj* self, void* record) {
    volatile uint8_t* d = (volatile uint8_t*)record;
    if (!record) {
        return;
    }
    /* DSTORAGE_ERROR_RECORD layout (112 bytes cleared for FailureCount + FirstFailure header). */
    ds_zero(record, 112u);
    if (!self) {
        return;
    }
    uint32_t count = __atomic_exchange_n(&self->failure_count, 0u, __ATOMIC_ACQ_REL);
    int32_t first_hr = __atomic_exchange_n(&self->first_failure_hr, 0, __ATOMIC_ACQ_REL);
    if (count > 0u) {
        ds_write_u32_le(d + 0u, count);
        ds_write_u32_le(d + 8u, (uint32_t)first_hr);
        ds_write_u32_le(d + 12u, 1u); /* DSTORAGE_COMMAND_TYPE_REQUEST */
    }
    void* ev = __atomic_load_n(&self->error_event, __ATOMIC_ACQUIRE);
    if (ev) {
        ResetEvent(ev);
    }
}

static uint8_t status_is_complete(DsObj* self, uint32_t index) {
    if (!self || index >= self->status_cap || !self->status_done) {
        return 1u;
    }
    return __atomic_load_n(&self->status_done[index], __ATOMIC_ACQUIRE);
}

static int32_t status_get_hr(DsObj* self, uint32_t index) {
    if (!self || index >= self->status_cap || !self->status_hrs) {
        return 0;
    }
    return self->status_hrs[index];
}

static void queue_query_info(DsObj* self, uint8_t* info) {
    uint32_t cap = 64u;
    volatile uint8_t* d = (volatile uint8_t*)info;
    uint32_t i;
    (void)self;
    if (!info) {
        return;
    }
    /* DSTORAGE_QUEUE_INFO: Desc (32B) + EmptySlotCount (u32) + RequestCountUntilAutoSubmit (u32) */
    ds_zero(info, 40u);
    for (i = 0u; i < 4u; ++i) {
        d[32u + i] = (uint8_t)((cap >> (i * 8u)) & 0xFFu);
    }
}

static void queue_enqueue_set_event(DsObj* self, void* event_handle) {
    (void)self;
    if (event_handle) {
        SetEvent(event_handle);
    }
}

static uint32_t queue_get_compression_support(DsObj* self, uint32_t format) {
    (void)self;
    (void)format;
    return 0u; /* DSTORAGE_COMPRESSION_SUPPORT_NONE */
}

static const void* const g_file_vtbl[] = {
    (const void*)ds_qi,      (const void*)ds_add_ref,    (const void*)ds_release,
    (const void*)file_close, (const void*)file_get_info,
};

static const void* const g_status_vtbl[] = {
    (const void*)ds_qi,         (const void*)ds_add_ref, (const void*)ds_release, (const void*)status_is_complete,
    (const void*)status_get_hr,
};

static const void* const g_queue_vtbl[] = {
    (const void*)ds_qi,
    (const void*)ds_add_ref,
    (const void*)ds_release,
    (const void*)queue_enqueue_request,
    (const void*)queue_enqueue_status,
    (const void*)queue_enqueue_signal,
    (const void*)ds_void,
    (const void*)ds_void,
    (const void*)ds_void,
    (const void*)queue_get_error_event,
    (const void*)queue_retrieve_error_record,
    (const void*)queue_query_info,
    (const void*)queue_enqueue_set_event,
    (const void*)queue_get_compression_support,
};

static int32_t codec_decompress(DsObj* self, const void* src, uint64_t src_sz, void* dst, uint64_t dst_sz,
                                uint64_t* out_sz) {
    volatile uint8_t* d = (volatile uint8_t*)dst;
    const volatile uint8_t* s = (const volatile uint8_t*)src;
    uint64_t i;
    uint64_t n = src_sz < dst_sz ? src_sz : dst_sz;
    (void)self;
    if (!src || !dst) {
        return (int32_t)0x80070057u;
    }
    for (i = 0u; i < n; ++i) {
        d[i] = s[i];
    }
    if (out_sz) {
        *out_sz = n;
    }
    return 0;
}

static uint64_t codec_compress_bound(DsObj* self, uint64_t uncompressed_size) {
    if (!self) {
        return 0u;
    }
    if (self->codec_format == 1u || self->codec_format == 3u) {
        uint64_t tiles = (uncompressed_size + 65535u) / 65536u;
        if (tiles == 0u) {
            tiles = 1u;
        }
        return 8u + tiles * 4u + uncompressed_size + tiles * 64u;
    }
    return uncompressed_size;
}

static int32_t codec_compress(DsObj* self, const void* src, uint64_t src_sz, uint32_t setting, void* dst,
                              uint64_t dst_sz, uint64_t* out_sz) {
    volatile uint8_t* d = (volatile uint8_t*)dst;
    const volatile uint8_t* s = (const volatile uint8_t*)src;
    uint64_t i;
    (void)self;
    (void)setting;
    if (!src || !dst || dst_sz < src_sz) {
        return (int32_t)0x80070057u;
    }
    for (i = 0u; i < src_sz; ++i) {
        d[i] = s[i];
    }
    if (out_sz) {
        *out_sz = src_sz;
    }
    return 0;
}

static const void* const g_codec_vtbl[] = {
    (const void*)ds_qi,          (const void*)ds_add_ref,       (const void*)ds_release,
    (const void*)codec_compress, (const void*)codec_decompress, (const void*)codec_compress_bound,
};

static int32_t factory_create_queue(DsObj* self, const void* desc, const void* riid, void** out) {
    (void)self;
    (void)desc;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = ds_alloc(g_queue_vtbl);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

static int32_t factory_open_file(DsObj* self, const uint16_t* path_w, const void* riid, void** out) {
    void* h;
    DsObj* fobj;
    (void)self;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)0;
    if (!path_w) {
        return (int32_t)0x80070057u;
    }
    h = CreateFileW(path_w, 0x80000000u, 1u, (void*)0, 3u, 0x80u, (void*)0);
    if (h == (void*)(intptr_t)-1) {
        return (int32_t)0x80070002u;
    }
    fobj = ds_alloc(g_file_vtbl);
    if (!fobj) {
        CloseHandle(h);
        return (int32_t)0x8007000Eu;
    }
    fobj->file_handle = h;
    InitializeCriticalSection(&fobj->file_cs);
    fobj->file_cs_init = 1;
    *out = fobj;
    return 0;
}

static int32_t factory_create_status(DsObj* self, uint32_t cap, const char* name, const void* riid, void** out) {
    DsObj* sobj;
    (void)self;
    (void)name;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)0;
    sobj = ds_alloc(g_status_vtbl);
    if (!sobj) {
        return (int32_t)0x8007000Eu;
    }
    if (cap > 0u) {
        sobj->status_hrs = (int32_t*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)cap * sizeof(int32_t));
        sobj->status_done = (uint8_t*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)cap);
        if (!sobj->status_hrs || !sobj->status_done) {
            ds_release(sobj);
            return (int32_t)0x8007000Eu;
        }
        sobj->status_cap = cap;
    }
    *out = sobj;
    return 0;
}

static const void* const g_factory_vtbl[] = {
    (const void*)ds_qi,
    (const void*)ds_add_ref,
    (const void*)ds_release,
    (const void*)factory_create_queue,
    (const void*)factory_open_file,
    (const void*)factory_create_status,
    (const void*)ds_ok,
    (const void*)ds_ok,
};

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:dstorage] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

int32_t DStorageGetFactory(const void* riid, void** out) {
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = ds_alloc(g_factory_vtbl);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t DStorageSetConfiguration(const void* cfg) {
    (void)cfg;
    return 0;
}
int32_t DStorageSetConfiguration1(const void* cfg) {
    (void)cfg;
    return 0;
}

int32_t DStorageCreateCompressionCodec(uint32_t fmt, uint32_t threads, const void* riid, void** out) {
    DsObj* cobj;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)0;
    cobj = ds_alloc(g_codec_vtbl);
    if (!cobj) {
        return (int32_t)0x8007000Eu;
    }
    cobj->codec_format = fmt;
    cobj->num_threads = threads == 0u ? 1u : threads;
    *out = cobj;
    return 0;
}
