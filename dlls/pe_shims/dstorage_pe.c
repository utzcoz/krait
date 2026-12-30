// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void OutputDebugStringA(const char* msg);
extern void* CreateFileW(const uint16_t* path, uint32_t access, uint32_t share, void* sa, uint32_t disp, uint32_t flags,
                         void* tmpl);
extern int32_t ReadFile(void* h, void* buf, uint32_t n, uint32_t* rd, void* ov);
extern int32_t GetFileSizeEx(void* h, int64_t* sz);
extern void* CreateEventA(void* sa, int32_t manual, int32_t init, const char* name);
extern int32_t SetEvent(void* h);
extern int32_t CloseHandle(void* h);

static void ds_zero(void* dst, uint64_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    uint64_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

typedef struct DsObj {
    const void* const* vtbl;
    int32_t ref_count;
    void* file_handle;
    void* error_event;
    uint32_t codec_format;
    uint32_t num_threads;
} DsObj;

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
        if (self->error_event) {
            CloseHandle(self->error_event);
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
static uint8_t ds_true(void) {
    return 1u;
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
    if (self && self->file_handle != (void*)(intptr_t)-1) {
        CloseHandle(self->file_handle);
        self->file_handle = (void*)(intptr_t)-1;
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
    (void)self;
    if (record) {
        ds_zero(record, 64u); /* DSTORAGE_ERROR_RECORD zeroed with FailureCount == 0 */
    }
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
    (const void*)ds_qi, (const void*)ds_add_ref, (const void*)ds_release, (const void*)ds_true, (const void*)ds_ok,
};

static const void* const g_queue_vtbl[] = {
    (const void*)ds_qi,
    (const void*)ds_add_ref,
    (const void*)ds_release,
    (const void*)ds_void,
    (const void*)ds_void,
    (const void*)ds_void,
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
    (const void*)ds_qi,          (const void*)ds_add_ref,           (const void*)ds_release,
    (const void*)codec_compress, (const void*)codec_compress_bound, (const void*)codec_decompress,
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
    *out = fobj;
    return 0;
}

static int32_t factory_create_status(DsObj* self, uint32_t cap, const char* name, const void* riid, void** out) {
    (void)self;
    (void)cap;
    (void)name;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = ds_alloc(g_status_vtbl);
    return *out ? 0 : (int32_t)0x8007000Eu;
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
