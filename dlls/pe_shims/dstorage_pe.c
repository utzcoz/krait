// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

#include "krait_gdeflate_pe.h"

#ifdef KRAIT_DSTORAGE_HOST_TEST
#include <string.h>
#ifndef DS_CRITICAL_SECTION_DEFINED
#define DS_CRITICAL_SECTION_DEFINED
typedef struct DsCriticalSection {
    uint64_t opaque[5];
} DsCriticalSection;
#endif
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
extern uint32_t WaitForSingleObject(void* h, uint32_t ms);
extern int32_t CloseHandle(void* h);
extern void InitializeCriticalSection(DsCriticalSection* cs);
extern void EnterCriticalSection(DsCriticalSection* cs);
extern void LeaveCriticalSection(DsCriticalSection* cs);
extern void DeleteCriticalSection(DsCriticalSection* cs);
#else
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
extern uint32_t WaitForSingleObject(void* h, uint32_t ms);
extern int32_t CloseHandle(void* h);
typedef struct DsCriticalSection {
    uint64_t opaque[5];
} DsCriticalSection;
extern void InitializeCriticalSection(DsCriticalSection* cs);
extern void EnterCriticalSection(DsCriticalSection* cs);
extern void LeaveCriticalSection(DsCriticalSection* cs);
extern void DeleteCriticalSection(DsCriticalSection* cs);
#endif

#define DS_E_NOTIMPL ((int32_t)0x80004001u)
#define DS_E_NOINTERFACE ((int32_t)0x80004002u)
#define DS_E_POINTER ((int32_t)0x80004003u)
#define DS_E_FAIL ((int32_t)0x80004005u)
#define DS_E_HANDLE ((int32_t)0x80070006u)
#define DS_E_OUTOFMEMORY ((int32_t)0x8007000Eu)
#define DS_E_INVALIDARG ((int32_t)0x80070057u)
#define DS_E_FILE_NOT_FOUND ((int32_t)0x80070002u)
#define DS_E_HANDLE_EOF ((int32_t)0x80070026u)
#define DS_E_INSUFFICIENT_BUFFER ((int32_t)0x8007007Au)

#define DS_FMT_NONE 0u
#define DS_FMT_GDEFLATE 1u
#define DS_FMT_ZLIB 3u
#define DS_FMT_CUSTOM_BASE 0x80u

#define DS_SUPPORT_NONE 0u
#define DS_SUPPORT_CPU_FALLBACK 4u

#define DS_GET_FLAG_SELECT_CUSTOM 1u
#define DS_GET_FLAG_SELECT_BUILTIN 2u
#define DS_GET_FLAG_SELECT_ALL 3u

#define DS_DEST_MEMORY 0u
#define DS_DEST_BUFFER 1u
#define DS_DEST_TEXTURE_REGION 2u
#define DS_DEST_MULTIPLE_SUBRESOURCES 3u
#define DS_DEST_TILES 4u
#define DS_DEST_MULTIPLE_SUBRESOURCES_RANGE 5u

#define DS_MAX_CUSTOM_PENDING 64u

static const uint8_t DS_IID_IUNKNOWN[16] = {
    0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0xC0u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x46u,
};
static const uint8_t DS_IID_FACTORY[16] = {
    0x0Cu, 0xEAu, 0x24u, 0x69u, 0xCDu, 0xC3u, 0x26u, 0x48u, 0xB1u, 0x0Au, 0xF6u, 0x4Fu, 0x4Eu, 0xD9u, 0x27u, 0xC1u,
};
static const uint8_t DS_IID_CUSTOM_Q[16] = {
    0x2Fu, 0x9Bu, 0x17u, 0x97u, 0x21u, 0x2Cu, 0xCAu, 0x49u, 0x82u, 0x91u, 0x4Eu, 0x1Bu, 0xF4u, 0xA1u, 0x60u, 0xDFu,
};
static const uint8_t DS_IID_CUSTOM_Q1[16] = {
    0xC9u, 0xC6u, 0x47u, 0x0Du, 0x1Au, 0xE6u, 0x06u, 0x47u, 0x93u, 0xB4u, 0x68u, 0xBFu, 0xE3u, 0xF4u, 0xAAu, 0x4Au,
};
static const uint8_t DS_IID_D3D12_DEVICE[16] = {
    0xF1u, 0x19u, 0x98u, 0x18u, 0xB6u, 0x1Du, 0x57u, 0x4Bu, 0xBEu, 0x54u, 0x18u, 0x21u, 0x33u, 0x9Bu, 0x85u, 0xF7u,
};
static const uint8_t DS_IID_D3D12_CMD_QUEUE[16] = {
    0xA6u, 0x70u, 0xC8u, 0x0Eu, 0x7Eu, 0x5Du, 0x22u, 0x4Cu, 0x8Cu, 0xFCu, 0x5Bu, 0xAAu, 0xE0u, 0x76u, 0x16u, 0xEDu,
};
static const uint8_t DS_IID_D3D12_CMD_ALLOC[16] = {
    0xE4u, 0xDEu, 0x02u, 0x61u, 0x59u, 0xAFu, 0x09u, 0x4Bu, 0xB9u, 0x99u, 0xB4u, 0x4Du, 0x73u, 0xF0u, 0x9Bu, 0x24u,
};
static const uint8_t DS_IID_D3D12_CMD_LIST[16] = {
    0x0Fu, 0x0Du, 0x16u, 0x5Bu, 0x1Bu, 0xACu, 0x85u, 0x41u, 0x8Bu, 0xA8u, 0xB3u, 0xAEu, 0x42u, 0xA5u, 0xA4u, 0x55u,
};
static const uint8_t DS_IID_D3D12_RESOURCE[16] = {
    0xBEu, 0x42u, 0x64u, 0x69u, 0x2Eu, 0xA7u, 0x59u, 0x40u, 0xBCu, 0x79u, 0x5Bu, 0x5Cu, 0x98u, 0x04u, 0x0Fu, 0xADu,
};
static const uint8_t DS_IID_D3D12_FENCE[16] = {
    0xCFu, 0x3Du, 0x75u, 0x0Au, 0xD8u, 0xC4u, 0x91u, 0x4Bu, 0xADu, 0xF6u, 0xBEu, 0x5Au, 0x60u, 0xD9u, 0x5Au, 0x76u,
};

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

static void ds_write_u16_le(volatile uint8_t* dst, uint16_t v) {
    dst[0] = (uint8_t)(v & 0xFFu);
    dst[1] = (uint8_t)((v >> 8) & 0xFFu);
}

static int ds_guid_eq(const void* a, const uint8_t* b) {
    const uint8_t* pa = (const uint8_t*)a;
    uint32_t i;
    if (!pa || !b) {
        return 0;
    }
    for (i = 0u; i < 16u; ++i) {
        if (pa[i] != b[i]) {
            return 0;
        }
    }
    return 1;
}

static void* ds_codec_alloc(uint64_t bytes) {
    return HeapAlloc(GetProcessHeap(), 0u, bytes);
}

static void ds_codec_free(void* ptr) {
    if (ptr) {
        HeapFree(GetProcessHeap(), 0u, ptr);
    }
}

typedef struct DsD3D12HeapProps {
    uint32_t type;
    uint32_t cpu_page_property;
    uint32_t memory_pool_preference;
    uint32_t creation_node_mask;
    uint32_t visible_node_mask;
} DsD3D12HeapProps;

typedef struct DsD3D12ResourceDesc {
    uint32_t dimension;
    uint32_t pad0;
    uint64_t alignment;
    uint64_t width;
    uint32_t height;
    uint16_t depth_or_array_size;
    uint16_t mip_levels;
    uint32_t format;
    uint32_t sample_count;
    uint32_t sample_quality;
    uint32_t layout;
    uint32_t flags;
    uint32_t pad1;
} DsD3D12ResourceDesc;
_Static_assert(sizeof(DsD3D12ResourceDesc) == 56u, "D3D12_RESOURCE_DESC Win64 ABI size");

typedef struct DsD3D12CmdQueueDesc {
    uint32_t type;
    int32_t priority;
    uint32_t flags;
    uint32_t node_mask;
} DsD3D12CmdQueueDesc;

typedef struct DsD3D12Range {
    uint64_t begin;
    uint64_t end;
} DsD3D12Range;

typedef struct DsD3D12Box {
    uint32_t left;
    uint32_t top;
    uint32_t front;
    uint32_t right;
    uint32_t bottom;
    uint32_t back;
} DsD3D12Box;

typedef struct DsD3D12PlacedFootprint {
    uint64_t offset;
    uint32_t format;
    uint32_t width;
    uint32_t height;
    uint32_t depth;
    uint32_t row_pitch;
    uint32_t pad;
} DsD3D12PlacedFootprint;
_Static_assert(sizeof(DsD3D12PlacedFootprint) == 32u, "D3D12_PLACED_SUBRESOURCE_FOOTPRINT Win64 ABI size");

typedef struct DsD3D12TexCopyLoc {
    void* resource;
    uint32_t type;
    uint32_t pad;
    union {
        uint32_t subresource_index;
        DsD3D12PlacedFootprint placed_footprint;
    } u;
} DsD3D12TexCopyLoc;
_Static_assert(sizeof(DsD3D12TexCopyLoc) == 48u, "D3D12_TEXTURE_COPY_LOCATION Win64 ABI size");

typedef struct DsQueueDesc {
    uint64_t source_type;
    uint16_t capacity;
    int8_t priority;
    uint8_t pad[5];
    const char* name;
    void* device;
} DsQueueDesc;
_Static_assert(sizeof(DsQueueDesc) == 32u, "DSTORAGE_QUEUE_DESC Win64 ABI size");

typedef struct DsCustomDecompressionRequest {
    uint64_t id;
    uint8_t compression_format;
    uint8_t reserved[3];
    uint32_t flags;
    uint64_t src_size;
    const void* src_buffer;
    uint64_t dst_size;
    void* dst_buffer;
} DsCustomDecompressionRequest;
_Static_assert(sizeof(DsCustomDecompressionRequest) == 48u, "DSTORAGE_CUSTOM_DECOMPRESSION_REQUEST Win64 ABI size");

typedef struct DsCustomDecompressionResult {
    uint64_t id;
    int32_t result;
    uint32_t pad;
} DsCustomDecompressionResult;
_Static_assert(sizeof(DsCustomDecompressionResult) == 16u, "DSTORAGE_CUSTOM_DECOMPRESSION_RESULT Win64 ABI size");

typedef struct DsObj DsObj;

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
        struct {
            void* resource;
            uint64_t offset;
            uint32_t size;
            uint32_t pad;
        } buffer;
        struct {
            void* resource;
            uint32_t subresource_index;
            DsD3D12Box region;
        } texture;
        struct {
            void* resource;
            uint32_t first_subresource;
            uint32_t pad;
        } multiple_subresources;
        struct {
            void* resource;
            uint32_t first_subresource;
            uint32_t num_subresources;
        } multiple_subresources_range;
        uint8_t raw[40];
    } dest;
    uint32_t uncompressed_size;
    uint32_t pad;
    uint64_t cancellation_tag;
    const char* name;
} DsRequest;
_Static_assert(sizeof(DsRequest) == 104u, "DSTORAGE_REQUEST Win64 ABI size");

typedef struct DsPendingCustom {
    int in_use;
    DsCustomDecompressionRequest req;
    void* owned_src;
    void* owned_dst;
    DsObj* owner_queue;
    uint64_t dest_type;
    DsRequest orig_req;
} DsPendingCustom;

typedef struct DsCustomQueueState {
    DsCriticalSection cs;
    void* event_handle;
    uint64_t next_id;
    DsPendingCustom items[DS_MAX_CUSTOM_PENDING];
} DsCustomQueueState;

struct DsObj {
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
    /* Factory state */
    uint32_t debug_flags;
    uint32_t staging_buffer_size;
    DsCustomQueueState* custom_q;
    DsObj* parent_factory;
    /* Queue state */
    DsQueueDesc desc;
    void* d3d12_device;
    void* copy_queue;
    void* copy_alloc;
    void* copy_list;
    void* copy_fence;
    void* copy_event;
    uint64_t copy_fence_val;
    uint32_t pending_custom_inflight;
};

typedef uint32_t (*DsComAddRefFn)(void* obj);
typedef uint32_t (*DsComReleaseFn)(void* obj);
typedef int32_t (*DsComQiFn)(void* obj, const void* riid, void** out);
typedef int32_t (*DsDevCreateCmdQueueFn)(void* dev, const DsD3D12CmdQueueDesc* desc, const void* riid, void** out);
typedef int32_t (*DsDevCreateCmdAllocFn)(void* dev, uint32_t type, const void* riid, void** out);
typedef int32_t (*DsDevCreateCmdListFn)(void* dev, uint32_t mask, uint32_t type, void* alloc, void* pso,
                                        const void* riid, void** out);
typedef int32_t (*DsDevCreateCommittedFn)(void* dev, const DsD3D12HeapProps* hp, uint32_t hf,
                                          const DsD3D12ResourceDesc* rd, uint32_t state, const void* clear,
                                          const void* riid, void** out);
typedef int32_t (*DsDevCreateFenceFn)(void* dev, uint64_t init, uint32_t flags, const void* riid, void** out);
typedef void (*DsDevGetFootprintsFn)(void* dev, const DsD3D12ResourceDesc* rd, uint32_t first, uint32_t num,
                                     uint64_t base_off, DsD3D12PlacedFootprint* layouts, uint32_t* num_rows,
                                     uint64_t* row_sizes, uint64_t* total_bytes);
typedef int32_t (*DsResGetDeviceFn)(void* res, const void* riid, void** out);
typedef int32_t (*DsResMapFn)(void* res, uint32_t subres, const DsD3D12Range* range, void** out);
typedef void (*DsResUnmapFn)(void* res, uint32_t subres, const DsD3D12Range* written);
typedef void (*DsResGetDescFn)(void* res, DsD3D12ResourceDesc* out_desc);
typedef int32_t (*DsAllocResetFn)(void* alloc);
typedef int32_t (*DsListCloseFn)(void* list);
typedef int32_t (*DsListResetFn)(void* list, void* alloc, void* pso);
typedef void (*DsListCopyBufFn)(void* list, void* dst, uint64_t dst_off, void* src, uint64_t src_off, uint64_t bytes);
typedef void (*DsListCopyTexFn)(void* list, const DsD3D12TexCopyLoc* dst, uint32_t dst_x, uint32_t dst_y,
                                uint32_t dst_z, const DsD3D12TexCopyLoc* src, const DsD3D12Box* src_box);
typedef void (*DsQueueExecFn)(void* q, uint32_t num, void* const* lists);
typedef int32_t (*DsQueueSignalFn)(void* q, void* fence, uint64_t value);
typedef uint64_t (*DsFenceGetValFn)(void* fence);
typedef int32_t (*DsFenceSetEventFn)(void* fence, uint64_t value, void* event_h);
typedef int32_t (*DsFenceSignalFn)(void* fence, uint64_t value);

static uint8_t g_ds_config[64];
static int32_t g_ds_config_set = 0;

static void ds_com_addref(void* obj) {
    if (!obj) {
        return;
    }
    void** vtbl = *(void***)obj;
    if (vtbl && vtbl[1]) {
        ((DsComAddRefFn)(uintptr_t)vtbl[1])(obj);
    }
}

static void ds_com_release(void* obj) {
    if (!obj) {
        return;
    }
    void** vtbl = *(void***)obj;
    if (vtbl && vtbl[2]) {
        ((DsComReleaseFn)(uintptr_t)vtbl[2])(obj);
    }
}

static const void* const g_file_vtbl[5];
static const void* const g_queue_vtbl[15];
static const void* const g_status_vtbl[5];
static const void* const g_factory_vtbl[8];
static const void* const g_custom_q_vtbl[7];
static const void* const g_codec_vtbl[6];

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
    if (self->vtbl == g_custom_q_vtbl && self->parent_factory) {
        return ds_release(self->parent_factory);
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
        if (self->copy_event) {
            CloseHandle(self->copy_event);
        }
        if (self->copy_fence) {
            ds_com_release(self->copy_fence);
        }
        if (self->copy_list) {
            ds_com_release(self->copy_list);
        }
        if (self->copy_alloc) {
            ds_com_release(self->copy_alloc);
        }
        if (self->copy_queue) {
            ds_com_release(self->copy_queue);
        }
        if (self->d3d12_device) {
            ds_com_release(self->d3d12_device);
        }
        if (self->parent_factory && self->vtbl == g_queue_vtbl) {
            ds_release(self->parent_factory);
        }
        if (self->custom_q && self->vtbl == g_factory_vtbl) {
            uint32_t i;
            for (i = 0u; i < DS_MAX_CUSTOM_PENDING; ++i) {
                if (self->custom_q->items[i].in_use) {
                    if (self->custom_q->items[i].owned_src) {
                        ds_codec_free(self->custom_q->items[i].owned_src);
                    }
                    if (self->custom_q->items[i].owned_dst) {
                        ds_codec_free(self->custom_q->items[i].owned_dst);
                    }
                }
            }
            if (self->custom_q->event_handle) {
                CloseHandle(self->custom_q->event_handle);
            }
            DeleteCriticalSection(&self->custom_q->cs);
            HeapFree(GetProcessHeap(), 0u, self->custom_q);
        }
        HeapFree(GetProcessHeap(), 0u, self);
        return 0u;
    }
    return (uint32_t)rem;
}

static DsObj* ds_alloc(const void* const* vtbl) {
    DsObj* obj = (DsObj*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(DsObj));
    if (!obj) {
        return (DsObj*)0;
    }
    ds_zero(obj, (uint64_t)sizeof(DsObj));
    obj->vtbl = vtbl;
    obj->ref_count = 1;
    obj->file_handle = (void*)(intptr_t)-1;
    obj->codec_format = DS_FMT_NONE;
    obj->num_threads = 1u;
    obj->staging_buffer_size = 32u * 1024u * 1024u;
    return obj;
}

static int32_t ds_qi(DsObj* self, const void* riid, void** out) {
    if (!out) {
        return DS_E_POINTER;
    }
    *out = (void*)0;
    if (!self) {
        return DS_E_POINTER;
    }
    if (self->vtbl == g_factory_vtbl) {
        if (riid && (ds_guid_eq(riid, DS_IID_CUSTOM_Q) || ds_guid_eq(riid, DS_IID_CUSTOM_Q1))) {
            DsObj* wrapper = (DsObj*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(DsObj));
            if (!wrapper) {
                return DS_E_OUTOFMEMORY;
            }
            ds_zero(wrapper, (uint64_t)sizeof(DsObj));
            wrapper->vtbl = g_custom_q_vtbl;
            wrapper->ref_count = 1;
            wrapper->parent_factory = self;
            wrapper->custom_q = self->custom_q;
            ds_add_ref(self);
            *out = wrapper;
            return 0;
        }
        if (riid && !ds_guid_eq(riid, DS_IID_IUNKNOWN) && !ds_guid_eq(riid, DS_IID_FACTORY)) {
            return DS_E_NOINTERFACE;
        }
    } else if (self->vtbl == g_custom_q_vtbl) {
        if (riid && ds_guid_eq(riid, DS_IID_FACTORY) && self->parent_factory) {
            ds_add_ref(self->parent_factory);
            *out = self->parent_factory;
            return 0;
        }
        if (riid && !ds_guid_eq(riid, DS_IID_IUNKNOWN) && !ds_guid_eq(riid, DS_IID_CUSTOM_Q) &&
            !ds_guid_eq(riid, DS_IID_CUSTOM_Q1)) {
            return DS_E_NOINTERFACE;
        }
    }
    ds_add_ref(self);
    *out = self;
    return 0;
}

static uint32_t custom_q_add_ref(DsObj* self) {
    if (!self) {
        return 0u;
    }
    return (uint32_t)__atomic_add_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
}

static uint32_t custom_q_release(DsObj* self) {
    int32_t rem;
    if (!self) {
        return 0u;
    }
    rem = __atomic_sub_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
    if (rem <= 0) {
        DsObj* parent = self->parent_factory;
        HeapFree(GetProcessHeap(), 0u, self);
        if (parent) {
            ds_release(parent);
        }
        return 0u;
    }
    return (uint32_t)rem;
}

static int32_t ds_ok(void) {
    return 0;
}
static void ds_void(void) {}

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
    uint32_t attr = 0x80u;
    uint32_t hi;
    uint32_t lo;
    volatile uint8_t* d = (volatile uint8_t*)info;
    uint32_t i;
    if (!self || !info) {
        return DS_E_INVALIDARG;
    }
    ds_zero(info, 52u);
    if (self->file_handle == (void*)(intptr_t)-1) {
        return DS_E_HANDLE;
    }
    if (!GetFileSizeEx(self->file_handle, &sz)) {
        return DS_E_FAIL;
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

static void ds_wait_fence(void* fence, uint64_t value) {
    void** vtbl;
    uint64_t completed;
    void* ev;
    if (!fence) {
        return;
    }
    vtbl = *(void***)fence;
    if (!vtbl || !vtbl[8]) {
        return;
    }
    completed = ((DsFenceGetValFn)(uintptr_t)vtbl[8])(fence);
    if (completed >= value) {
        return;
    }
    if (vtbl[9]) {
        ev = CreateEventA((void*)0, 0, 0, (const char*)0);
        if (ev) {
            if (((DsFenceSetEventFn)(uintptr_t)vtbl[9])(fence, value, ev) >= 0) {
                WaitForSingleObject(ev, 5000u);
            }
            CloseHandle(ev);
        }
    }
}

static int queue_ensure_d3d12_copy(DsObj* self, void* target_resource) {
    void** dev_vtbl;
    DsD3D12CmdQueueDesc qd;
    if (!self) {
        return 0;
    }
    if (!self->d3d12_device && target_resource) {
        void** rvtbl = *(void***)target_resource;
        if (rvtbl && rvtbl[7]) {
            void* dev = (void*)0;
            if (((DsResGetDeviceFn)(uintptr_t)rvtbl[7])(target_resource, DS_IID_D3D12_DEVICE, &dev) >= 0 && dev) {
                self->d3d12_device = dev;
            }
        }
    }
    if (!self->d3d12_device) {
        return 0;
    }
    if (self->copy_queue && self->copy_alloc && self->copy_list && self->copy_fence && self->copy_event) {
        return 1;
    }
    dev_vtbl = *(void***)self->d3d12_device;
    if (!dev_vtbl || !dev_vtbl[8] || !dev_vtbl[9] || !dev_vtbl[12] || !dev_vtbl[27] || !dev_vtbl[36]) {
        return 0;
    }
    ds_zero(&qd, (uint64_t)sizeof(qd));
    qd.type = 3u; /* D3D12_COMMAND_LIST_TYPE_COPY */
    if (!self->copy_queue && ((DsDevCreateCmdQueueFn)(uintptr_t)dev_vtbl[8])(
                                 self->d3d12_device, &qd, DS_IID_D3D12_CMD_QUEUE, &self->copy_queue) < 0) {
        return 0;
    }
    if (!self->copy_alloc && ((DsDevCreateCmdAllocFn)(uintptr_t)dev_vtbl[9])(
                                 self->d3d12_device, 3u, DS_IID_D3D12_CMD_ALLOC, &self->copy_alloc) < 0) {
        return 0;
    }
    if (!self->copy_list) {
        if (((DsDevCreateCmdListFn)(uintptr_t)dev_vtbl[12])(self->d3d12_device, 0u, 3u, self->copy_alloc, (void*)0,
                                                            DS_IID_D3D12_CMD_LIST, &self->copy_list) < 0) {
            return 0;
        }
        void** lvtbl = *(void***)self->copy_list;
        if (lvtbl && lvtbl[9]) {
            ((DsListCloseFn)(uintptr_t)lvtbl[9])(self->copy_list);
        }
    }
    if (!self->copy_fence && ((DsDevCreateFenceFn)(uintptr_t)dev_vtbl[36])(self->d3d12_device, 0u, 0u,
                                                                           DS_IID_D3D12_FENCE, &self->copy_fence) < 0) {
        return 0;
    }
    if (!self->copy_event) {
        self->copy_event = CreateEventA((void*)0, 0, 0, (const char*)0);
        if (!self->copy_event) {
            return 0;
        }
    }
    return 1;
}

static void* ds_create_upload_buffer(void* device, uint64_t size) {
    void** dev_vtbl;
    DsD3D12HeapProps hp;
    DsD3D12ResourceDesc rd;
    void* upload = (void*)0;
    if (!device || size == 0u) {
        return (void*)0;
    }
    dev_vtbl = *(void***)device;
    if (!dev_vtbl || !dev_vtbl[27]) {
        return (void*)0;
    }
    ds_zero(&hp, (uint64_t)sizeof(hp));
    hp.type = 2u; /* D3D12_HEAP_TYPE_UPLOAD */
    hp.creation_node_mask = 1u;
    hp.visible_node_mask = 1u;
    ds_zero(&rd, (uint64_t)sizeof(rd));
    rd.dimension = 1u; /* D3D12_RESOURCE_DIMENSION_BUFFER */
    rd.width = size;
    rd.height = 1u;
    rd.depth_or_array_size = 1u;
    rd.mip_levels = 1u;
    rd.sample_count = 1u;
    rd.layout = 1u; /* D3D12_TEXTURE_LAYOUT_ROW_MAJOR */
    if (((DsDevCreateCommittedFn)(uintptr_t)dev_vtbl[27])(device, &hp, 0u, &rd, 0x00000AC3u, (void*)0,
                                                          DS_IID_D3D12_RESOURCE, &upload) < 0) {
        return (void*)0;
    }
    return upload;
}

static int32_t ds_exec_and_wait(DsObj* self) {
    void** qvtbl = *(void***)self->copy_queue;
    void** fvtbl = *(void***)self->copy_fence;
    void* lists[1];
    uint64_t target_val;
    int32_t hr;
    if (!qvtbl || !qvtbl[10] || !qvtbl[14] || !fvtbl || !fvtbl[8] || !fvtbl[9]) {
        return DS_E_FAIL;
    }
    lists[0] = self->copy_list;
    ((DsQueueExecFn)(uintptr_t)qvtbl[10])(self->copy_queue, 1u, lists);
    target_val = ++self->copy_fence_val;
    hr = ((DsQueueSignalFn)(uintptr_t)qvtbl[14])(self->copy_queue, self->copy_fence, target_val);
    if (hr < 0) {
        return hr;
    }
    if (((DsFenceGetValFn)(uintptr_t)fvtbl[8])(self->copy_fence) < target_val) {
        if (((DsFenceSetEventFn)(uintptr_t)fvtbl[9])(self->copy_fence, target_val, self->copy_event) >= 0) {
            WaitForSingleObject(self->copy_event, 5000u);
        }
    }
    return 0;
}

static int32_t ds_upload_to_buffer(DsObj* self, void* dst_res, uint64_t dst_offset, const uint8_t* data,
                                   uint64_t size) {
    void** rvtbl;
    if (!dst_res || !data) {
        return DS_E_INVALIDARG;
    }
    if (size == 0u) {
        return 0;
    }
    if (queue_ensure_d3d12_copy(self, dst_res)) {
        void* upload = ds_create_upload_buffer(self->d3d12_device, size);
        if (upload) {
            void** uvtbl = *(void***)upload;
            void** avtbl = *(void***)self->copy_alloc;
            void** lvtbl = *(void***)self->copy_list;
            void* mapped = (void*)0;
            DsD3D12Range empty_r = {0u, 0u};
            if (uvtbl && uvtbl[8] && uvtbl[9] && avtbl && avtbl[8] && lvtbl && lvtbl[9] && lvtbl[10] && lvtbl[15] &&
                ((DsResMapFn)(uintptr_t)uvtbl[8])(upload, 0u, &empty_r, &mapped) >= 0 && mapped) {
                int32_t hr;
                ds_copy(mapped, data, size);
                ((DsResUnmapFn)(uintptr_t)uvtbl[9])(upload, 0u, (const DsD3D12Range*)0);
                ((DsAllocResetFn)(uintptr_t)avtbl[8])(self->copy_alloc);
                ((DsListResetFn)(uintptr_t)lvtbl[10])(self->copy_list, self->copy_alloc, (void*)0);
                ((DsListCopyBufFn)(uintptr_t)lvtbl[15])(self->copy_list, dst_res, dst_offset, upload, 0u, size);
                ((DsListCloseFn)(uintptr_t)lvtbl[9])(self->copy_list);
                hr = ds_exec_and_wait(self);
                ds_com_release(upload);
                return hr;
            }
            ds_com_release(upload);
        }
    }
    /* Fallback: direct CPU Map/Unmap when resource is host-visible or copy queue unavailable. */
    rvtbl = *(void***)dst_res;
    if (rvtbl && rvtbl[8] && rvtbl[9]) {
        void* mapped = (void*)0;
        DsD3D12Range empty_r = {0u, 0u};
        if (((DsResMapFn)(uintptr_t)rvtbl[8])(dst_res, 0u, &empty_r, &mapped) >= 0 && mapped) {
            ds_copy((uint8_t*)mapped + dst_offset, data, size);
            ((DsResUnmapFn)(uintptr_t)rvtbl[9])(dst_res, 0u, (const DsD3D12Range*)0);
            return 0;
        }
    }
    return DS_E_FAIL;
}

static int32_t ds_upload_to_texture(DsObj* self, void* dst_res, uint32_t first_subres, uint32_t num_subres,
                                    int has_region, uint32_t dst_x, uint32_t dst_y, uint32_t dst_z, const uint8_t* data,
                                    uint64_t data_sz) {
    void** rvtbl;
    void** dev_vtbl;
    void** uvtbl;
    void** avtbl;
    void** lvtbl;
    DsD3D12ResourceDesc rd;
    uint32_t total_subres;
    uint32_t actual_num;
    DsD3D12PlacedFootprint* layouts;
    uint32_t* num_rows;
    uint64_t* row_sizes;
    uint64_t total_bytes = 0u;
    void* upload = (void*)0;
    void* mapped = (void*)0;
    DsD3D12Range empty_r = {0u, 0u};
    uint64_t src_cursor = 0u;
    uint32_t s;
    int32_t hr;
    if (!dst_res || !data) {
        return DS_E_INVALIDARG;
    }
    if (!queue_ensure_d3d12_copy(self, dst_res)) {
        return DS_E_FAIL;
    }
    rvtbl = *(void***)dst_res;
    dev_vtbl = *(void***)self->d3d12_device;
    if (!rvtbl || !rvtbl[10] || !dev_vtbl || !dev_vtbl[38]) {
        return DS_E_FAIL;
    }
    ds_zero(&rd, (uint64_t)sizeof(rd));
    ((DsResGetDescFn)(uintptr_t)rvtbl[10])(dst_res, &rd);
    if (rd.dimension < 2u || rd.mip_levels == 0u) {
        return DS_E_INVALIDARG;
    }
    total_subres = (rd.dimension == 4u) ? (uint32_t)rd.mip_levels : (uint32_t)rd.mip_levels * rd.depth_or_array_size;
    if (first_subres >= total_subres) {
        return DS_E_INVALIDARG;
    }
    actual_num = (num_subres == 0u) ? (total_subres - first_subres) : num_subres;
    if (first_subres + actual_num > total_subres) {
        return DS_E_INVALIDARG;
    }
    layouts = (DsD3D12PlacedFootprint*)ds_codec_alloc((uint64_t)actual_num * sizeof(DsD3D12PlacedFootprint));
    num_rows = (uint32_t*)ds_codec_alloc((uint64_t)actual_num * sizeof(uint32_t));
    row_sizes = (uint64_t*)ds_codec_alloc((uint64_t)actual_num * sizeof(uint64_t));
    if (!layouts || !num_rows || !row_sizes) {
        ds_codec_free(layouts);
        ds_codec_free(num_rows);
        ds_codec_free(row_sizes);
        return DS_E_OUTOFMEMORY;
    }
    ((DsDevGetFootprintsFn)(uintptr_t)dev_vtbl[38])(self->d3d12_device, &rd, first_subres, actual_num, 0u, layouts,
                                                    num_rows, row_sizes, &total_bytes);
    if (total_bytes == 0u) {
        ds_codec_free(layouts);
        ds_codec_free(num_rows);
        ds_codec_free(row_sizes);
        return DS_E_FAIL;
    }
    upload = ds_create_upload_buffer(self->d3d12_device, total_bytes);
    if (!upload) {
        ds_codec_free(layouts);
        ds_codec_free(num_rows);
        ds_codec_free(row_sizes);
        return DS_E_OUTOFMEMORY;
    }
    uvtbl = *(void***)upload;
    avtbl = *(void***)self->copy_alloc;
    lvtbl = *(void***)self->copy_list;
    if (!uvtbl || !uvtbl[8] || !uvtbl[9] || !avtbl || !avtbl[8] || !lvtbl || !lvtbl[9] || !lvtbl[10] || !lvtbl[16] ||
        ((DsResMapFn)(uintptr_t)uvtbl[8])(upload, 0u, &empty_r, &mapped) < 0 || !mapped) {
        ds_com_release(upload);
        ds_codec_free(layouts);
        ds_codec_free(num_rows);
        ds_codec_free(row_sizes);
        return DS_E_FAIL;
    }

    for (s = 0u; s < actual_num; ++s) {
        uint32_t d;
        uint32_t depth = layouts[s].depth ? layouts[s].depth : 1u;
        uint32_t rows = num_rows[s];
        uint64_t rsz = row_sizes[s];
        uint64_t pitch = (uint64_t)layouts[s].row_pitch;
        uint64_t base_off = layouts[s].offset;
        for (d = 0u; d < depth; ++d) {
            uint32_t r;
            for (r = 0u; r < rows; ++r) {
                uint64_t dst_off = base_off + ((uint64_t)d * rows + r) * pitch;
                if (src_cursor + rsz <= data_sz && dst_off + rsz <= total_bytes) {
                    ds_copy((uint8_t*)mapped + dst_off, data + src_cursor, rsz);
                } else if (src_cursor < data_sz && dst_off < total_bytes) {
                    uint64_t avail = data_sz - src_cursor;
                    if (avail > rsz) {
                        avail = rsz;
                    }
                    if (avail > total_bytes - dst_off) {
                        avail = total_bytes - dst_off;
                    }
                    ds_copy((uint8_t*)mapped + dst_off, data + src_cursor, avail);
                }
                src_cursor += rsz;
            }
        }
    }
    ((DsResUnmapFn)(uintptr_t)uvtbl[9])(upload, 0u, (const DsD3D12Range*)0);
    ((DsAllocResetFn)(uintptr_t)avtbl[8])(self->copy_alloc);
    ((DsListResetFn)(uintptr_t)lvtbl[10])(self->copy_list, self->copy_alloc, (void*)0);
    for (s = 0u; s < actual_num; ++s) {
        DsD3D12TexCopyLoc dst_loc;
        DsD3D12TexCopyLoc src_loc;
        ds_zero(&dst_loc, (uint64_t)sizeof(dst_loc));
        ds_zero(&src_loc, (uint64_t)sizeof(src_loc));
        dst_loc.resource = dst_res;
        dst_loc.type = 0u; /* D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX */
        dst_loc.u.subresource_index = first_subres + s;
        src_loc.resource = upload;
        src_loc.type = 1u; /* D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT */
        ds_copy(&src_loc.u.placed_footprint, &layouts[s], (uint64_t)sizeof(DsD3D12PlacedFootprint));
        ((DsListCopyTexFn)(uintptr_t)lvtbl[16])(self->copy_list, &dst_loc, has_region ? dst_x : 0u,
                                                has_region ? dst_y : 0u, has_region ? dst_z : 0u, &src_loc,
                                                (const DsD3D12Box*)0);
    }
    ((DsListCloseFn)(uintptr_t)lvtbl[9])(self->copy_list);
    hr = ds_exec_and_wait(self);
    ds_com_release(upload);
    ds_codec_free(layouts);
    ds_codec_free(num_rows);
    ds_codec_free(row_sizes);
    return hr;
}

static int32_t ds_deliver_bytes(DsObj* self, const DsRequest* req, const uint8_t* data, uint64_t size) {
    uint64_t dest_type = (req->flags >> 1) & 0x7Fu;
    if (dest_type == DS_DEST_MEMORY) {
        if (!req->dest.memory.buffer || size > req->dest.memory.size) {
            return DS_E_INSUFFICIENT_BUFFER;
        }
        ds_copy(req->dest.memory.buffer, data, size);
        return 0;
    }
    if (dest_type == DS_DEST_BUFFER) {
        uint64_t copy_sz = size;
        if (req->dest.buffer.size > 0u && req->dest.buffer.size < copy_sz) {
            return DS_E_INSUFFICIENT_BUFFER;
        }
        return ds_upload_to_buffer(self, req->dest.buffer.resource, req->dest.buffer.offset, data, copy_sz);
    }
    if (dest_type == DS_DEST_TEXTURE_REGION) {
        return ds_upload_to_texture(self, req->dest.texture.resource, req->dest.texture.subresource_index, 1u, 1,
                                    req->dest.texture.region.left, req->dest.texture.region.top,
                                    req->dest.texture.region.front, data, size);
    }
    if (dest_type == DS_DEST_MULTIPLE_SUBRESOURCES) {
        return ds_upload_to_texture(self, req->dest.multiple_subresources.resource,
                                    req->dest.multiple_subresources.first_subresource, 0u, 0, 0u, 0u, 0u, data, size);
    }
    if (dest_type == DS_DEST_MULTIPLE_SUBRESOURCES_RANGE) {
        return ds_upload_to_texture(self, req->dest.multiple_subresources_range.resource,
                                    req->dest.multiple_subresources_range.first_subresource,
                                    req->dest.multiple_subresources_range.num_subresources, 0, 0u, 0u, 0u, data, size);
    }
    return DS_E_NOTIMPL;
}

static int32_t ds_read_source(const DsRequest* req, uint8_t** out_buf, uint64_t* out_sz, int* out_owned) {
    uint64_t source_type = req->flags & 0x1u;
    *out_buf = (uint8_t*)0;
    *out_sz = 0u;
    *out_owned = 0;
    if (source_type == 1u) {
        if (req->source.memory.size > 0u && !req->source.memory.buffer) {
            return DS_E_INVALIDARG;
        }
        *out_buf = (uint8_t*)(uintptr_t)req->source.memory.buffer;
        *out_sz = (uint64_t)req->source.memory.size;
        return 0;
    }
    if (source_type == 0u) {
        DsObj* fobj = req->source.file.source;
        uint32_t total = req->source.file.size;
        uint8_t* buf;
        uint8_t* dst;
        uint32_t rem;
        int64_t new_pos = 0;
        if (!fobj || fobj->vtbl != g_file_vtbl) {
            return DS_E_HANDLE;
        }
        if (total == 0u) {
            return 0;
        }
        buf = (uint8_t*)ds_codec_alloc((uint64_t)total);
        if (!buf) {
            return DS_E_OUTOFMEMORY;
        }
        if (fobj->file_cs_init) {
            EnterCriticalSection(&fobj->file_cs);
        }
        if (fobj->file_handle == (void*)(intptr_t)-1) {
            if (fobj->file_cs_init) {
                LeaveCriticalSection(&fobj->file_cs);
            }
            ds_codec_free(buf);
            return DS_E_HANDLE;
        }
        if (!SetFilePointerEx(fobj->file_handle, (int64_t)req->source.file.offset, &new_pos, 0u)) {
            if (fobj->file_cs_init) {
                LeaveCriticalSection(&fobj->file_cs);
            }
            ds_codec_free(buf);
            return DS_E_FAIL;
        }
        dst = buf;
        rem = total;
        while (rem > 0u) {
            uint32_t got = 0u;
            if (!ReadFile(fobj->file_handle, dst, rem, &got, (void*)0) || got == 0u) {
                if (fobj->file_cs_init) {
                    LeaveCriticalSection(&fobj->file_cs);
                }
                ds_codec_free(buf);
                return DS_E_HANDLE_EOF;
            }
            dst += got;
            rem -= got;
        }
        if (fobj->file_cs_init) {
            LeaveCriticalSection(&fobj->file_cs);
        }
        *out_buf = buf;
        *out_sz = (uint64_t)total;
        *out_owned = 1;
        return 0;
    }
    return DS_E_INVALIDARG;
}

static int32_t custom_q_enqueue(DsObj* queue, const DsRequest* req, const uint8_t* src, uint64_t src_sz) {
    DsCustomQueueState* cq;
    uint32_t i;
    uint64_t dst_sz;
    uint8_t* src_copy = (uint8_t*)0;
    uint8_t* dst_buf = (uint8_t*)0;
    if (!queue || !queue->parent_factory || !queue->parent_factory->custom_q) {
        return DS_E_NOTIMPL;
    }
    dst_sz = (uint64_t)req->uncompressed_size;
    if (dst_sz == 0u && ((req->flags >> 1) & 0x7Fu) == DS_DEST_MEMORY) {
        dst_sz = (uint64_t)req->dest.memory.size;
    }
    if (src_sz > 0u) {
        src_copy = (uint8_t*)ds_codec_alloc(src_sz);
        if (!src_copy) {
            return DS_E_OUTOFMEMORY;
        }
        ds_copy(src_copy, src, src_sz);
    }
    if (dst_sz > 0u) {
        dst_buf = (uint8_t*)ds_codec_alloc(dst_sz);
        if (!dst_buf) {
            ds_codec_free(src_copy);
            return DS_E_OUTOFMEMORY;
        }
    }
    cq = queue->parent_factory->custom_q;
    EnterCriticalSection(&cq->cs);
    for (i = 0u; i < DS_MAX_CUSTOM_PENDING; ++i) {
        if (!cq->items[i].in_use) {
            DsPendingCustom* slot = &cq->items[i];
            ds_zero(slot, (uint64_t)sizeof(*slot));
            slot->in_use = 1;
            slot->req.id = ++cq->next_id;
            slot->req.compression_format = req->compression_format;
            slot->req.flags = 0u;
            slot->req.src_size = src_sz;
            slot->req.src_buffer = src_copy;
            slot->req.dst_size = dst_sz;
            slot->req.dst_buffer = dst_buf;
            slot->owned_src = src_copy;
            slot->owned_dst = dst_buf;
            slot->owner_queue = queue;
            slot->dest_type = (req->flags >> 1) & 0x7Fu;
            ds_copy(&slot->orig_req, req, (uint64_t)sizeof(DsRequest));
            __atomic_add_fetch(&queue->pending_custom_inflight, 1u, __ATOMIC_ACQ_REL);
            if (cq->event_handle) {
                SetEvent(cq->event_handle);
            }
            LeaveCriticalSection(&cq->cs);
            return 0;
        }
    }
    LeaveCriticalSection(&cq->cs);
    ds_codec_free(src_copy);
    ds_codec_free(dst_buf);
    return DS_E_OUTOFMEMORY;
}

static void queue_enqueue_request(DsObj* self, const DsRequest* req) {
    uint64_t dest_type;
    uint8_t* src_buf = (uint8_t*)0;
    uint64_t src_sz = 0u;
    int src_owned = 0;
    int32_t hr;
    if (!self || !req) {
        return;
    }
    dest_type = (req->flags >> 1) & 0x7Fu;
    if (dest_type == DS_DEST_TILES) {
        queue_record_error(self, DS_E_NOTIMPL);
        return;
    }
    if (dest_type == DS_DEST_MEMORY && (!req->dest.memory.buffer || req->dest.memory.size == 0u)) {
        uint32_t src_len = ((req->flags & 1u) != 0u) ? req->source.memory.size : req->source.file.size;
        if (src_len > 0u) {
            queue_record_error(self, DS_E_INVALIDARG);
        }
        return;
    }
    hr = ds_read_source(req, &src_buf, &src_sz, &src_owned);
    if (hr < 0) {
        queue_record_error(self, hr);
        return;
    }
    if (req->compression_format == DS_FMT_NONE) {
        hr = ds_deliver_bytes(self, req, src_buf, src_sz);
        if (hr < 0) {
            queue_record_error(self, hr);
        }
    } else if (req->compression_format == DS_FMT_GDEFLATE) {
        uint64_t expected = krait_gdeflate_expected_len(src_buf, src_sz);
        uint64_t dst_cap = req->uncompressed_size ? (uint64_t)req->uncompressed_size : expected;
        uint8_t* dec = (uint8_t*)0;
        uint64_t out_sz = 0u;
        if (expected == 0u && src_sz > 8u) {
            hr = DS_E_INVALIDARG;
        } else if (dst_cap < expected) {
            hr = DS_E_INSUFFICIENT_BUFFER;
        } else if (expected == 0u) {
            hr = ds_deliver_bytes(self, req, (const uint8_t*)"", 0u);
        } else {
            dec = (uint8_t*)ds_codec_alloc(expected);
            if (!dec) {
                hr = DS_E_OUTOFMEMORY;
            } else if (!krait_gdeflate_decompress(src_buf, src_sz, dec, expected, &out_sz, ds_codec_alloc,
                                                  ds_codec_free)) {
                hr = DS_E_FAIL;
            } else {
                hr = ds_deliver_bytes(self, req, dec, out_sz);
            }
            ds_codec_free(dec);
        }
        if (hr < 0) {
            queue_record_error(self, hr);
        }
    } else if (req->compression_format == DS_FMT_ZLIB) {
        uint64_t dst_cap = req->uncompressed_size ? (uint64_t)req->uncompressed_size
                                                  : ((dest_type == DS_DEST_MEMORY) ? req->dest.memory.size : 0u);
        uint8_t* dec = dst_cap ? (uint8_t*)ds_codec_alloc(dst_cap) : (uint8_t*)0;
        uint64_t out_sz = 0u;
        if (!dec) {
            hr = dst_cap ? DS_E_OUTOFMEMORY : DS_E_INVALIDARG;
        } else if (!krait_zlib_decompress(src_buf, src_sz, dec, dst_cap, &out_sz, ds_codec_alloc, ds_codec_free)) {
            hr = DS_E_FAIL;
        } else {
            hr = ds_deliver_bytes(self, req, dec, out_sz);
        }
        ds_codec_free(dec);
        if (hr < 0) {
            queue_record_error(self, hr);
        }
    } else if (req->compression_format >= DS_FMT_CUSTOM_BASE) {
        hr = custom_q_enqueue(self, req, src_buf, src_sz);
        if (hr < 0) {
            queue_record_error(self, hr);
        }
    } else {
        queue_record_error(self, DS_E_NOTIMPL);
    }
    if (src_owned && src_buf) {
        ds_codec_free(src_buf);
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
    ds_zero(record, 112u);
    if (!self) {
        return;
    }
    uint32_t count = __atomic_exchange_n(&self->failure_count, 0u, __ATOMIC_ACQ_REL);
    int32_t first_hr = __atomic_exchange_n(&self->first_failure_hr, 0, __ATOMIC_ACQ_REL);
    if (count > 0u) {
        ds_write_u32_le(d + 0u, count);
        ds_write_u32_le(d + 8u, (uint32_t)first_hr);
        ds_write_u32_le(d + 12u, 1u);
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
    uint16_t cap = 64u;
    volatile uint8_t* d = (volatile uint8_t*)info;
    if (!info) {
        return;
    }
    ds_zero(info, 40u);
    if (self) {
        ds_copy(info, &self->desc, (uint64_t)sizeof(DsQueueDesc));
        cap = self->desc.capacity > 1u ? (uint16_t)(self->desc.capacity - 1u) : 64u;
    }
    ds_write_u16_le(d + 32u, cap);
    ds_write_u16_le(d + 34u, 0u);
}

static void queue_enqueue_set_event(DsObj* self, void* event_handle) {
    (void)self;
    if (event_handle) {
        SetEvent(event_handle);
    }
}

static uint32_t queue_get_compression_support(DsObj* self, uint32_t format) {
    (void)self;
    if (format == DS_FMT_GDEFLATE || format == DS_FMT_ZLIB) {
        return DS_SUPPORT_CPU_FALLBACK;
    }
    return DS_SUPPORT_NONE;
}

static void queue_enqueue_requests(DsObj* self, const DsRequest* requests, uint32_t num_requests, void* fence,
                                   uint64_t value, uint32_t flag) {
    uint32_t i;
    (void)flag;
    if (!self || (!requests && num_requests > 0u)) {
        return;
    }
    if (fence) {
        ds_wait_fence(fence, value);
    }
    for (i = 0u; i < num_requests; ++i) {
        queue_enqueue_request(self, &requests[i]);
    }
}

static void* custom_q_get_event(DsObj* self) {
    if (!self || !self->custom_q) {
        return (void*)0;
    }
    if (!self->custom_q->event_handle) {
        self->custom_q->event_handle = CreateEventA((void*)0, 1, 0, (const char*)0);
    }
    return self->custom_q->event_handle;
}

static int32_t custom_q_get_requests1(DsObj* self, uint32_t flags, uint32_t max_requests,
                                      DsCustomDecompressionRequest* requests, uint32_t* num_requests) {
    DsCustomQueueState* cq;
    uint32_t copied = 0u;
    uint32_t i;
    if (num_requests) {
        *num_requests = 0u;
    }
    if (!self || !self->custom_q || !num_requests || (max_requests > 0u && !requests)) {
        return DS_E_INVALIDARG;
    }
    if (flags == 0u) {
        flags = DS_GET_FLAG_SELECT_ALL;
    }
    cq = self->custom_q;
    EnterCriticalSection(&cq->cs);
    for (i = 0u; i < DS_MAX_CUSTOM_PENDING && copied < max_requests; ++i) {
        DsPendingCustom* item = &cq->items[i];
        int is_custom;
        if (!item->in_use) {
            continue;
        }
        is_custom = item->req.compression_format >= DS_FMT_CUSTOM_BASE;
        if (is_custom && !(flags & DS_GET_FLAG_SELECT_CUSTOM)) {
            continue;
        }
        if (!is_custom && !(flags & DS_GET_FLAG_SELECT_BUILTIN)) {
            continue;
        }
        ds_copy(&requests[copied], &item->req, (uint64_t)sizeof(DsCustomDecompressionRequest));
        copied++;
    }
    LeaveCriticalSection(&cq->cs);
    *num_requests = copied;
    return 0;
}

static int32_t custom_q_get_requests(DsObj* self, uint32_t max_requests, DsCustomDecompressionRequest* requests,
                                     uint32_t* num_requests) {
    return custom_q_get_requests1(self, DS_GET_FLAG_SELECT_ALL, max_requests, requests, num_requests);
}

static int32_t custom_q_set_results(DsObj* self, uint32_t num_results, const DsCustomDecompressionResult* results) {
    DsCustomQueueState* cq;
    uint32_t r;
    int any_left = 0;
    if (!self || !self->custom_q || (num_results > 0u && !results)) {
        return DS_E_INVALIDARG;
    }
    cq = self->custom_q;
    EnterCriticalSection(&cq->cs);
    for (r = 0u; r < num_results; ++r) {
        uint32_t i;
        for (i = 0u; i < DS_MAX_CUSTOM_PENDING; ++i) {
            DsPendingCustom* item = &cq->items[i];
            if (!item->in_use || item->req.id != results[r].id) {
                continue;
            }
            if (results[r].result < 0) {
                queue_record_error(item->owner_queue, results[r].result);
            } else {
                int32_t dhr = ds_deliver_bytes(item->owner_queue, &item->orig_req, (const uint8_t*)item->owned_dst,
                                               item->req.dst_size);
                if (dhr < 0) {
                    queue_record_error(item->owner_queue, dhr);
                }
            }
            if (item->owner_queue) {
                __atomic_sub_fetch(&item->owner_queue->pending_custom_inflight, 1u, __ATOMIC_ACQ_REL);
            }
            ds_codec_free(item->owned_src);
            ds_codec_free(item->owned_dst);
            ds_zero(item, (uint64_t)sizeof(*item));
            break;
        }
    }
    for (r = 0u; r < DS_MAX_CUSTOM_PENDING; ++r) {
        if (cq->items[r].in_use) {
            any_left = 1;
            break;
        }
    }
    if (!any_left && cq->event_handle) {
        ResetEvent(cq->event_handle);
    }
    LeaveCriticalSection(&cq->cs);
    return 0;
}

static const void* const g_file_vtbl[5] = {
    (const void*)ds_qi,      (const void*)ds_add_ref,    (const void*)ds_release,
    (const void*)file_close, (const void*)file_get_info,
};

static const void* const g_status_vtbl[5] = {
    (const void*)ds_qi,         (const void*)ds_add_ref, (const void*)ds_release, (const void*)status_is_complete,
    (const void*)status_get_hr,
};

static const void* const g_queue_vtbl[15] = {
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
    (const void*)queue_enqueue_requests,
};

static const void* const g_custom_q_vtbl[7] = {
    (const void*)ds_qi,
    (const void*)custom_q_add_ref,
    (const void*)custom_q_release,
    (const void*)custom_q_get_event,
    (const void*)custom_q_get_requests,
    (const void*)custom_q_set_results,
    (const void*)custom_q_get_requests1,
};

static int32_t codec_decompress(DsObj* self, const void* src, uint64_t src_sz, void* dst, uint64_t dst_sz,
                                uint64_t* out_sz) {
    if (!self || !src || (dst_sz > 0u && !dst)) {
        return DS_E_INVALIDARG;
    }
    if (self->codec_format == DS_FMT_NONE) {
        uint64_t n = src_sz < dst_sz ? src_sz : dst_sz;
        ds_copy(dst, src, n);
        if (out_sz) {
            *out_sz = n;
        }
        return 0;
    }
    if (self->codec_format == DS_FMT_GDEFLATE) {
        uint64_t decoded = 0u;
        if (!krait_gdeflate_decompress((const uint8_t*)src, src_sz, (uint8_t*)dst, dst_sz, &decoded, ds_codec_alloc,
                                       ds_codec_free)) {
            return DS_E_INVALIDARG;
        }
        if (out_sz) {
            *out_sz = decoded;
        }
        return 0;
    }
    if (self->codec_format == DS_FMT_ZLIB) {
        uint64_t decoded = 0u;
        if (!krait_zlib_decompress((const uint8_t*)src, src_sz, (uint8_t*)dst, dst_sz, &decoded, ds_codec_alloc,
                                   ds_codec_free)) {
            return DS_E_INVALIDARG;
        }
        if (out_sz) {
            *out_sz = decoded;
        }
        return 0;
    }
    return DS_E_NOTIMPL;
}

static uint64_t codec_compress_bound(DsObj* self, uint64_t uncompressed_size) {
    if (!self) {
        return 0u;
    }
    if (self->codec_format == DS_FMT_GDEFLATE) {
        return krait_gdeflate_compress_bound(uncompressed_size);
    }
    if (self->codec_format == DS_FMT_ZLIB) {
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
    (void)setting;
    if (!self || (src_sz > 0u && !src) || !dst) {
        return DS_E_INVALIDARG;
    }
    if (self->codec_format == DS_FMT_NONE) {
        if (dst_sz < src_sz) {
            return DS_E_INVALIDARG;
        }
        ds_copy(dst, src, src_sz);
        if (out_sz) {
            *out_sz = src_sz;
        }
        return 0;
    }
    if (self->codec_format == DS_FMT_GDEFLATE) {
        uint64_t written = 0u;
        if (!krait_gdeflate_compress((const uint8_t*)src, src_sz, (uint8_t*)dst, dst_sz, &written, ds_codec_alloc,
                                     ds_codec_free)) {
            return DS_E_INVALIDARG;
        }
        if (out_sz) {
            *out_sz = written;
        }
        return 0;
    }
    return DS_E_NOTIMPL;
}

static const void* const g_codec_vtbl[6] = {
    (const void*)ds_qi,          (const void*)ds_add_ref,       (const void*)ds_release,
    (const void*)codec_compress, (const void*)codec_decompress, (const void*)codec_compress_bound,
};

static int32_t factory_create_queue(DsObj* self, const void* desc, const void* riid, void** out) {
    DsObj* qobj;
    (void)riid;
    if (!out) {
        return DS_E_POINTER;
    }
    *out = (void*)0;
    qobj = ds_alloc(g_queue_vtbl);
    if (!qobj) {
        return DS_E_OUTOFMEMORY;
    }
    if (desc) {
        ds_copy(&qobj->desc, desc, (uint64_t)sizeof(DsQueueDesc));
        if (qobj->desc.device) {
            qobj->d3d12_device = qobj->desc.device;
            ds_com_addref(qobj->d3d12_device);
        }
    }
    if (self) {
        qobj->parent_factory = self;
        ds_add_ref(self);
    }
    *out = qobj;
    return 0;
}

static int32_t factory_open_file(DsObj* self, const uint16_t* path_w, const void* riid, void** out) {
    void* h;
    DsObj* fobj;
    (void)self;
    (void)riid;
    if (!out) {
        return DS_E_POINTER;
    }
    *out = (void*)0;
    if (!path_w) {
        return DS_E_INVALIDARG;
    }
    h = CreateFileW(path_w, 0x80000000u, 1u, (void*)0, 3u, 0x80u, (void*)0);
    if (h == (void*)(intptr_t)-1) {
        return DS_E_FILE_NOT_FOUND;
    }
    fobj = ds_alloc(g_file_vtbl);
    if (!fobj) {
        CloseHandle(h);
        return DS_E_OUTOFMEMORY;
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
        return DS_E_POINTER;
    }
    *out = (void*)0;
    sobj = ds_alloc(g_status_vtbl);
    if (!sobj) {
        return DS_E_OUTOFMEMORY;
    }
    if (cap > 0u) {
        sobj->status_hrs = (int32_t*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)cap * sizeof(int32_t));
        sobj->status_done = (uint8_t*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)cap);
        if (!sobj->status_hrs || !sobj->status_done) {
            ds_release(sobj);
            return DS_E_OUTOFMEMORY;
        }
        sobj->status_cap = cap;
    }
    *out = sobj;
    return 0;
}

static void factory_set_debug_flags(DsObj* self, uint32_t flags) {
    if (self) {
        self->debug_flags = flags;
    }
}

static int32_t factory_set_staging_size(DsObj* self, uint32_t size) {
    if (!self || size == 0u) {
        return DS_E_INVALIDARG;
    }
    self->staging_buffer_size = size;
    return ds_ok();
}

static const void* const g_factory_vtbl[8] = {
    (const void*)ds_qi,
    (const void*)ds_add_ref,
    (const void*)ds_release,
    (const void*)factory_create_queue,
    (const void*)factory_open_file,
    (const void*)factory_create_status,
    (const void*)factory_set_debug_flags,
    (const void*)factory_set_staging_size,
};

#ifndef KRAIT_DSTORAGE_HOST_TEST
int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:dstorage] loaded freestanding PE32+ DirectStorage 1.2/1.3 shim\n");
    }
    return 1;
}
#endif

int32_t DStorageGetFactory(const void* riid, void** out) {
    DsObj* fobj;
    DsCustomQueueState* cq;
    if (!out) {
        return DS_E_POINTER;
    }
    *out = (void*)0;
    fobj = ds_alloc(g_factory_vtbl);
    if (!fobj) {
        return DS_E_OUTOFMEMORY;
    }
    cq = (DsCustomQueueState*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(DsCustomQueueState));
    if (!cq) {
        ds_release(fobj);
        return DS_E_OUTOFMEMORY;
    }
    ds_zero(cq, (uint64_t)sizeof(*cq));
    InitializeCriticalSection(&cq->cs);
    cq->event_handle = CreateEventA((void*)0, 1, 0, (const char*)0);
    fobj->custom_q = cq;
    if (riid && !ds_guid_eq(riid, DS_IID_IUNKNOWN) && !ds_guid_eq(riid, DS_IID_FACTORY)) {
        int32_t hr = ds_qi(fobj, riid, out);
        ds_release(fobj);
        return hr;
    }
    *out = fobj;
    return 0;
}

int32_t DStorageSetConfiguration(const void* cfg) {
    if (!cfg) {
        return DS_E_INVALIDARG;
    }
    ds_copy(g_ds_config, cfg, 28u);
    g_ds_config_set = 1;
    return 0;
}

int32_t DStorageSetConfiguration1(const void* cfg) {
    if (!cfg) {
        return DS_E_INVALIDARG;
    }
    ds_copy(g_ds_config, cfg, 32u);
    g_ds_config_set = 1;
    return 0;
}

int32_t DStorageCreateCompressionCodec(uint32_t fmt, uint32_t threads, const void* riid, void** out) {
    DsObj* cobj;
    (void)riid;
    if (!out) {
        return DS_E_POINTER;
    }
    *out = (void*)0;
    if (fmt != DS_FMT_NONE && fmt != DS_FMT_GDEFLATE && fmt != DS_FMT_ZLIB) {
        return DS_E_NOTIMPL;
    }
    cobj = ds_alloc(g_codec_vtbl);
    if (!cobj) {
        return DS_E_OUTOFMEMORY;
    }
    cobj->codec_format = fmt;
    cobj->num_threads = threads == 0u ? 1u : threads;
    *out = cobj;
    return 0;
}
