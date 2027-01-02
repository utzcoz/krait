// SPDX-License-Identifier: GPL-3.0-only
#define _POSIX_C_SOURCE 200809L
#define KRAIT_DSTORAGE_HOST_TEST 1

#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../../dlls/pe_shims/krait_winhttp_decompress_pe.h"

/* ---- Mock kernel32 layer with allocation leak tracking ---- */
typedef struct MockFile {
    const uint8_t* data;
    uint64_t size;
    uint64_t pos;
} MockFile;

typedef struct MockEvent {
    int signaled;
    int manual_reset;
} MockEvent;

static int64_t g_live_allocs = 0;
static MockFile g_mock_file;
static const uint8_t* g_mock_file_data = NULL;
static uint64_t g_mock_file_size = 0u;

void* GetProcessHeap(void) {
    return (void*)(uintptr_t)0x1;
}

void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes) {
    void* p;
    (void)heap;
    if (bytes == 0u) {
        bytes = 1u;
    }
    p = malloc((size_t)bytes);
    if (!p) {
        return NULL;
    }
    if (flags & 8u) {
        memset(p, 0, (size_t)bytes);
    }
    g_live_allocs++;
    return p;
}

int32_t HeapFree(void* heap, uint32_t flags, void* mem) {
    (void)heap;
    (void)flags;
    if (!mem) {
        return 1;
    }
    free(mem);
    g_live_allocs--;
    return 1;
}

void OutputDebugStringA(const char* msg) {
    (void)msg;
}

void* CreateFileW(const uint16_t* path, uint32_t access, uint32_t share, void* sa, uint32_t disp, uint32_t flags,
                  void* tmpl) {
    (void)path;
    (void)access;
    (void)share;
    (void)sa;
    (void)disp;
    (void)flags;
    (void)tmpl;
    if (!g_mock_file_data) {
        return (void*)(intptr_t)-1;
    }
    g_mock_file.data = g_mock_file_data;
    g_mock_file.size = g_mock_file_size;
    g_mock_file.pos = 0u;
    return &g_mock_file;
}

int32_t ReadFile(void* h, void* buf, uint32_t n, uint32_t* rd, void* ov) {
    MockFile* f = (MockFile*)h;
    uint64_t avail;
    uint32_t take;
    (void)ov;
    if (!f || !buf || !rd) {
        return 0;
    }
    if (f->pos >= f->size) {
        *rd = 0u;
        return 1;
    }
    avail = f->size - f->pos;
    take = (avail < (uint64_t)n) ? (uint32_t)avail : n;
    memcpy(buf, f->data + f->pos, take);
    f->pos += take;
    *rd = take;
    return 1;
}

int32_t SetFilePointerEx(void* h, int64_t dist, int64_t* new_pos, uint32_t method) {
    MockFile* f = (MockFile*)h;
    int64_t base = (method == 1u) ? (int64_t)f->pos : (method == 2u) ? (int64_t)f->size : 0;
    int64_t target = base + dist;
    if (!f || target < 0 || (uint64_t)target > f->size) {
        return 0;
    }
    f->pos = (uint64_t)target;
    if (new_pos) {
        *new_pos = target;
    }
    return 1;
}

int32_t GetFileSizeEx(void* h, int64_t* sz) {
    MockFile* f = (MockFile*)h;
    if (!f || !sz) {
        return 0;
    }
    *sz = (int64_t)f->size;
    return 1;
}

void* CreateEventA(void* sa, int32_t manual, int32_t init, const char* name) {
    MockEvent* ev;
    (void)sa;
    (void)name;
    ev = (MockEvent*)HeapAlloc(GetProcessHeap(), 8u, sizeof(MockEvent));
    ev->signaled = init ? 1 : 0;
    ev->manual_reset = manual ? 1 : 0;
    return ev;
}

int32_t SetEvent(void* h) {
    MockEvent* ev = (MockEvent*)h;
    if (ev) {
        ev->signaled = 1;
    }
    return 1;
}

int32_t ResetEvent(void* h) {
    MockEvent* ev = (MockEvent*)h;
    if (ev) {
        ev->signaled = 0;
    }
    return 1;
}

uint32_t WaitForSingleObject(void* h, uint32_t ms) {
    MockEvent* ev = (MockEvent*)h;
    (void)ms;
    if (!ev) {
        return 0xFFFFFFFFu;
    }
    if (!ev->manual_reset && ev->signaled) {
        ev->signaled = 0;
    }
    return 0u;
}

int32_t CloseHandle(void* h) {
    if (h == &g_mock_file) {
        return 1;
    }
    if (h && h != (void*)(intptr_t)-1) {
        HeapFree(GetProcessHeap(), 0u, h);
    }
    return 1;
}

#define DS_CRITICAL_SECTION_DEFINED
typedef struct DsCriticalSection {
    uint64_t opaque[5];
} DsCriticalSection;

void InitializeCriticalSection(DsCriticalSection* cs) {
    (void)cs;
}
void EnterCriticalSection(DsCriticalSection* cs) {
    (void)cs;
}
void LeaveCriticalSection(DsCriticalSection* cs) {
    (void)cs;
}
void DeleteCriticalSection(DsCriticalSection* cs) {
    (void)cs;
}

#include "../../dlls/pe_shims/dstorage_pe.c"

/* ---- Mock D3D12 COM graph ---- */
typedef struct MockD3D12Obj MockD3D12Obj;
typedef struct MockD3D12State {
    uint32_t buf_copies;
    uint32_t tex_copies;
    uint32_t cmd_execs;
    uint64_t wait_fence_val;
    uint8_t last_buf_data[1024];
    uint64_t last_buf_size;
    uint64_t last_buf_off;
    uint32_t last_tex_subres[8];
    uint32_t last_tex_x[8];
    uint32_t last_tex_y[8];
    uint8_t last_tex_payload[4096];
    uint64_t last_tex_payload_sz;
    uint32_t last_tex_row_pitch[8];
} MockD3D12State;

struct MockD3D12Obj {
    const void* const* vtbl;
    int32_t refs;
    MockD3D12State* st;
    DsD3D12ResourceDesc rdesc;
    uint8_t* mem;
    uint64_t mem_sz;
    uint64_t fence_val;
};

static MockD3D12Obj* g_mock_dev_global = NULL;

static uint32_t m_addref(MockD3D12Obj* self) {
    return (uint32_t)(++self->refs);
}

static uint32_t m_release(MockD3D12Obj* self) {
    int32_t r = --self->refs;
    if (r <= 0) {
        if (self->mem) {
            HeapFree(GetProcessHeap(), 0u, self->mem);
        }
        HeapFree(GetProcessHeap(), 0u, self);
        return 0u;
    }
    return (uint32_t)r;
}

static int32_t m_qi(MockD3D12Obj* self, const void* riid, void** out) {
    (void)riid;
    *out = self;
    m_addref(self);
    return 0;
}

static int32_t m_get_dev(MockD3D12Obj* self, const void* riid, void** out) {
    (void)self;
    (void)riid;
    *out = g_mock_dev_global;
    m_addref(g_mock_dev_global);
    return 0;
}

static int32_t m_map(MockD3D12Obj* self, uint32_t subres, const DsD3D12Range* range, void** out) {
    (void)subres;
    (void)range;
    *out = self->mem;
    return 0;
}

static void m_unmap(MockD3D12Obj* self, uint32_t subres, const DsD3D12Range* range) {
    (void)self;
    (void)subres;
    (void)range;
}

static void m_get_desc(MockD3D12Obj* self, DsD3D12ResourceDesc* out) {
    *out = self->rdesc;
}

static uint64_t m_fence_get(MockD3D12Obj* self) {
    return self->fence_val;
}

static int32_t m_fence_event(MockD3D12Obj* self, uint64_t val, void* ev) {
    self->st->wait_fence_val = val;
    if (self->fence_val >= val && ev) {
        SetEvent(ev);
    }
    return 0;
}

static int32_t m_fence_signal(MockD3D12Obj* self, uint64_t val) {
    self->fence_val = val;
    return 0;
}

static int32_t m_noop_hr(void) {
    return 0;
}

static int32_t m_list_reset(void* list, void* alloc, void* pso) {
    (void)list;
    (void)alloc;
    (void)pso;
    return 0;
}

static void m_copy_buf(MockD3D12Obj* list, MockD3D12Obj* dst, uint64_t dst_off, MockD3D12Obj* src, uint64_t src_off,
                       uint64_t bytes) {
    (void)dst;
    assert(bytes <= sizeof(list->st->last_buf_data));
    memcpy(list->st->last_buf_data, src->mem + src_off, (size_t)bytes);
    list->st->last_buf_size = bytes;
    list->st->last_buf_off = dst_off;
    list->st->buf_copies++;
}

static void m_copy_tex(MockD3D12Obj* list, const DsD3D12TexCopyLoc* dst, uint32_t x, uint32_t y, uint32_t z,
                       const DsD3D12TexCopyLoc* src, const DsD3D12Box* box) {
    MockD3D12Obj* upload = (MockD3D12Obj*)src->resource;
    uint32_t idx = list->st->tex_copies;
    (void)z;
    (void)box;
    if (idx < 8u) {
        list->st->last_tex_subres[idx] = dst->u.subresource_index;
        list->st->last_tex_x[idx] = x;
        list->st->last_tex_y[idx] = y;
        list->st->last_tex_row_pitch[idx] = src->u.placed_footprint.row_pitch;
    }
    if (upload && upload->mem && upload->mem_sz <= sizeof(list->st->last_tex_payload)) {
        memcpy(list->st->last_tex_payload, upload->mem, (size_t)upload->mem_sz);
        list->st->last_tex_payload_sz = upload->mem_sz;
    }
    list->st->tex_copies++;
}

static void m_exec(MockD3D12Obj* q, uint32_t num, void* const* lists) {
    (void)num;
    (void)lists;
    q->st->cmd_execs++;
}

static int32_t m_q_signal(MockD3D12Obj* q, MockD3D12Obj* fence, uint64_t val) {
    (void)q;
    fence->fence_val = val;
    return 0;
}

static const void* const g_m_res_vtbl[] = {
    (const void*)m_qi,  (const void*)m_addref, (const void*)m_release,  (const void*)0,
    (const void*)0,     (const void*)0,        (const void*)0,          (const void*)m_get_dev,
    (const void*)m_map, (const void*)m_unmap,  (const void*)m_get_desc,
};

static const void* const g_m_fence_vtbl[] = {
    (const void*)m_qi,
    (const void*)m_addref,
    (const void*)m_release,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)m_get_dev,
    (const void*)m_fence_get,
    (const void*)m_fence_event,
    (const void*)m_fence_signal,
};

static const void* const g_m_alloc_vtbl[] = {
    (const void*)m_qi, (const void*)m_addref, (const void*)m_release, (const void*)0,         (const void*)0,
    (const void*)0,    (const void*)0,        (const void*)m_get_dev, (const void*)m_noop_hr,
};

static const void* const g_m_list_vtbl[] = {
    (const void*)m_qi,
    (const void*)m_addref,
    (const void*)m_release,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)m_get_dev,
    (const void*)0,
    (const void*)m_noop_hr,
    (const void*)m_list_reset,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)m_copy_buf,
    (const void*)m_copy_tex,
};

static const void* const g_m_queue_vtbl[] = {
    (const void*)m_qi,   (const void*)m_addref, (const void*)m_release, (const void*)0, (const void*)0,
    (const void*)0,      (const void*)0,        (const void*)m_get_dev, (const void*)0, (const void*)0,
    (const void*)m_exec, (const void*)0,        (const void*)0,         (const void*)0, (const void*)m_q_signal,
};

static MockD3D12Obj* m_alloc_obj(const void* const* vtbl, MockD3D12State* st) {
    MockD3D12Obj* o = (MockD3D12Obj*)HeapAlloc(GetProcessHeap(), 8u, sizeof(MockD3D12Obj));
    o->vtbl = vtbl;
    o->refs = 1;
    o->st = st;
    return o;
}

static int32_t m_create_q(MockD3D12Obj* dev, const DsD3D12CmdQueueDesc* d, const void* riid, void** out) {
    (void)d;
    (void)riid;
    *out = m_alloc_obj(g_m_queue_vtbl, dev->st);
    return 0;
}

static int32_t m_create_a(MockD3D12Obj* dev, uint32_t type, const void* riid, void** out) {
    (void)type;
    (void)riid;
    *out = m_alloc_obj(g_m_alloc_vtbl, dev->st);
    return 0;
}

static int32_t m_create_l(MockD3D12Obj* dev, uint32_t mask, uint32_t type, void* a, void* pso, const void* riid,
                          void** out) {
    (void)mask;
    (void)type;
    (void)a;
    (void)pso;
    (void)riid;
    *out = m_alloc_obj(g_m_list_vtbl, dev->st);
    return 0;
}

static int32_t m_create_res(MockD3D12Obj* dev, const DsD3D12HeapProps* hp, uint32_t hf, const DsD3D12ResourceDesc* rd,
                            uint32_t state, const void* cv, const void* riid, void** out) {
    MockD3D12Obj* o;
    (void)hp;
    (void)hf;
    (void)state;
    (void)cv;
    (void)riid;
    o = m_alloc_obj(g_m_res_vtbl, dev->st);
    o->rdesc = *rd;
    o->mem_sz = rd->width;
    o->mem = (uint8_t*)HeapAlloc(GetProcessHeap(), 8u, rd->width);
    *out = o;
    return 0;
}

static int32_t m_create_fence(MockD3D12Obj* dev, uint64_t init, uint32_t flags, const void* riid, void** out) {
    MockD3D12Obj* o;
    (void)flags;
    (void)riid;
    o = m_alloc_obj(g_m_fence_vtbl, dev->st);
    o->fence_val = init;
    *out = o;
    return 0;
}

static void m_get_footprints(MockD3D12Obj* dev, const DsD3D12ResourceDesc* rd, uint32_t first, uint32_t num,
                             uint64_t base_off, DsD3D12PlacedFootprint* layouts, uint32_t* num_rows,
                             uint64_t* row_sizes, uint64_t* total_bytes) {
    uint64_t cursor = base_off;
    uint32_t i;
    (void)dev;
    for (i = 0u; i < num; ++i) {
        uint32_t mip = first + i;
        uint32_t w = (uint32_t)(rd->width >> mip);
        uint32_t h = rd->height >> mip;
        uint32_t rsz;
        uint32_t pitch;
        if (w == 0u) {
            w = 1u;
        }
        if (h == 0u) {
            h = 1u;
        }
        rsz = w * 4u;
        pitch = (rsz + 255u) & ~255u;
        layouts[i].offset = cursor;
        layouts[i].format = rd->format;
        layouts[i].width = w;
        layouts[i].height = h;
        layouts[i].depth = 1u;
        layouts[i].row_pitch = pitch;
        layouts[i].pad = 0u;
        num_rows[i] = h;
        row_sizes[i] = rsz;
        cursor += ((uint64_t)pitch * h + 511u) & ~511u;
    }
    *total_bytes = cursor - base_off;
}

static const void* const g_m_dev_vtbl[39] = {
    (const void*)m_qi,
    (const void*)m_addref,
    (const void*)m_release,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)m_create_q,
    (const void*)m_create_a,
    (const void*)0,
    (const void*)0,
    (const void*)m_create_l,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)m_create_res,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)0,
    (const void*)m_create_fence,
    (const void*)0,
    (const void*)m_get_footprints,
};

static void test_gdeflate_codec(void) {
    const uint64_t sizes[] = {0u, 1u, 31u, 32u, 33u, 512u, 65536u, 65537u, 153600u};
    size_t si;
    for (si = 0u; si < sizeof(sizes) / sizeof(sizes[0]); ++si) {
        uint64_t sz = sizes[si];
        uint8_t* src = sz ? (uint8_t*)malloc((size_t)sz) : NULL;
        uint64_t cap = krait_gdeflate_compress_bound(sz);
        uint8_t* comp = (uint8_t*)malloc((size_t)cap);
        uint8_t* dec = sz ? (uint8_t*)malloc((size_t)sz) : NULL;
        uint64_t comp_sz = 0u;
        uint64_t dec_sz = 0u;
        uint64_t i;
        assert(cap >= 8u);
        for (i = 0u; i < sz; ++i) {
            src[i] = (uint8_t)((i * 29u + (i >> 6) * 13u) & 0xFFu);
        }
        assert(krait_gdeflate_compress(src, sz, comp, cap, &comp_sz, ds_codec_alloc, ds_codec_free) == 1);
        assert(comp[0] == 0x04u && comp[1] == 0xFBu);
        assert(krait_gdeflate_expected_len(comp, comp_sz) == sz);
        assert(krait_gdeflate_decompress(comp, comp_sz, dec, sz, &dec_sz, ds_codec_alloc, ds_codec_free) == 1);
        assert(dec_sz == sz);
        if (sz > 0u) {
            assert(memcmp(src, dec, (size_t)sz) == 0);
        }
        /* Reject corrupted header magic. */
        comp[0] = 0xFFu;
        assert(krait_gdeflate_decompress(comp, comp_sz, dec, sz, &dec_sz, ds_codec_alloc, ds_codec_free) == 0);
        free(src);
        free(comp);
        free(dec);
    }
    /* Minimal valid RFC 1950 zlib stored stream for "hello" */
    static const uint8_t zlib_hello[] = {
        0x78u, 0x01u, 0x01u, 0x05u, 0x00u, 0xFAu, 0xFFu, 'h', 'e', 'l', 'l', 'o', 0x06u, 0x2Cu, 0x02u, 0x15u,
    };
    uint8_t zout[16];
    uint64_t zlen = 0u;
    assert(krait_zlib_decompress(zlib_hello, sizeof(zlib_hello), zout, sizeof(zout), &zlen, ds_codec_alloc,
                                 ds_codec_free) == 1);
    assert(zlen == 5u && memcmp(zout, "hello", 5u) == 0);
    /* Corrupt Adler-32 must fail. */
    {
        uint8_t bad[sizeof(zlib_hello)];
        memcpy(bad, zlib_hello, sizeof(zlib_hello));
        bad[sizeof(bad) - 1u] ^= 0x01u;
        assert(krait_zlib_decompress(bad, sizeof(bad), zout, sizeof(zout), &zlen, ds_codec_alloc, ds_codec_free) == 0);
    }
    /* Minimal valid RFC 1950 zlib static-Huffman stream for "hello world" (fixed codes). */
    static const uint8_t zlib_static[] = {
        0x78u, 0x9Cu, 0xCBu, 0x48u, 0xCDu, 0xC9u, 0xC9u, 0x57u, 0x28u, 0xCFu,
        0x2Fu, 0xCAu, 0x49u, 0x01u, 0x00u, 0x1Au, 0x0Bu, 0x04u, 0x5Du,
    };
    assert(krait_zlib_decompress(zlib_static, sizeof(zlib_static), zout, sizeof(zout), &zlen, ds_codec_alloc,
                                 ds_codec_free) == 1);
    assert(zlen == 11u && memcmp(zout, "hello world", 11u) == 0);

    /* Cross-codec wire compatibility: Rust-encoded GDeflate Static & Dynamic 32-stream tiles. */
    static const uint8_t rust_gdeflate_static[] = {
        0x04u, 0xFBu, 0x01u, 0x00u, 0x81u, 0x02u, 0x00u, 0x00u, 0xC8u, 0x00u, 0x00u, 0x00u, 0xF3u, 0x06u, 0x00u, 0x00u,
        0x45u, 0x00u, 0x00u, 0x00u, 0x89u, 0x00u, 0x00u, 0x00u, 0x99u, 0x00u, 0x00u, 0x00u, 0x25u, 0x00u, 0x00u, 0x00u,
        0xEEu, 0x00u, 0x00u, 0x00u, 0x2Eu, 0x00u, 0x00u, 0x00u, 0xA9u, 0x00u, 0x00u, 0x00u, 0x69u, 0x00u, 0x00u, 0x00u,
        0x39u, 0x00u, 0x00u, 0x00u, 0x89u, 0x00u, 0x00u, 0x00u, 0x25u, 0x00u, 0x00u, 0x00u, 0xA9u, 0x00u, 0x00u, 0x00u,
        0xC6u, 0x00u, 0x00u, 0x00u, 0x46u, 0x00u, 0x00u, 0x00u, 0x8Au, 0x00u, 0x00u, 0x00u, 0x83u, 0x8Du, 0x0Fu, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u,
    };
    static const uint8_t rust_gdeflate_dynamic[] = {
        0x04u, 0xFBu, 0x01u, 0x00u, 0x81u, 0x02u, 0x00u, 0x00u, 0x04u, 0x01u, 0x00u, 0x00u, 0xCDu, 0xC7u, 0x31u, 0xCBu,
        0xF4u, 0x16u, 0x00u, 0x00u, 0x5Bu, 0xA1u, 0x00u, 0x00u, 0x52u, 0x03u, 0x00u, 0x00u, 0x10u, 0x00u, 0x00u, 0x00u,
        0x58u, 0x21u, 0x03u, 0x00u, 0x90u, 0x02u, 0x00u, 0x00u, 0xA8u, 0x04u, 0x00u, 0x00u, 0xA8u, 0x00u, 0x00u, 0x00u,
        0x30u, 0x00u, 0x00u, 0x00u, 0x38u, 0x04u, 0x00u, 0x00u, 0x01u, 0x00u, 0x00u, 0x00u, 0x98u, 0x22u, 0x01u, 0x00u,
        0x25u, 0x00u, 0x00u, 0x00u, 0x38u, 0x30u, 0x00u, 0x00u, 0x40u, 0x00u, 0x00u, 0x00u, 0xF0u, 0xCDu, 0x00u, 0x00u,
        0xEDu, 0x00u, 0x00u, 0x00u, 0x01u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x01u, 0x00u, 0x00u, 0x00u,
        0x01u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x27u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x01u, 0x00u, 0x00u, 0x00u, 0x1Fu, 0x00u, 0x00u, 0x00u, 0xFBu, 0x03u, 0x00u, 0x00u, 0x01u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x6Bu, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0xD1u, 0x01u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
        0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u, 0x00u,
    };
    {
        uint8_t expected[160];
        uint8_t out[160];
        uint64_t out_len = 0u;
        size_t i;
        static const char kPattern[] = "KraitGDeflate32!";
        for (i = 0u; i < sizeof(expected); ++i) {
            expected[i] = (uint8_t)kPattern[i % 16u];
        }
        assert(krait_gdeflate_decompress(rust_gdeflate_static, sizeof(rust_gdeflate_static), out, sizeof(out), &out_len,
                                         ds_codec_alloc, ds_codec_free) == 1);
        assert(out_len == sizeof(expected) && memcmp(out, expected, sizeof(expected)) == 0);
        memset(out, 0, sizeof(out));
        out_len = 0u;
        assert(krait_gdeflate_decompress(rust_gdeflate_dynamic, sizeof(rust_gdeflate_dynamic), out, sizeof(out),
                                         &out_len, ds_codec_alloc, ds_codec_free) == 1);
        assert(out_len == sizeof(expected) && memcmp(out, expected, sizeof(expected)) == 0);
    }
}

static void test_dstorage_com_abi(void) {
    uint8_t cfg[32];
    DsObj* factory = NULL;
    DsObj* cq = NULL;
    DsObj* cq1 = NULL;
    DsObj* back_factory = NULL;
    void* bad_iface = NULL;
    DsObj* queue = NULL;
    DsObj* status = NULL;
    DsObj* codec = NULL;
    DsQueueDesc qd;
    uint8_t qinfo[40];
    MockD3D12State mstate;
    MockD3D12Obj* mdev;
    MockD3D12Obj* mbuf;
    MockD3D12Obj* mtex;
    MockD3D12Obj* mfence;
    uint8_t src_bytes[128];
    uint8_t comp_buf[1024];
    uint64_t comp_sz = 0u;
    uint8_t dst_mem[128];
    uint8_t dst_mem2[128];
    DsRequest reqs[2];
    DsRequest req_buf;
    DsRequest req_tex;
    DsRequest req_custom;
    DsRequest req_tiles;
    DsCustomDecompressionRequest creqs[4];
    uint32_t creq_cnt = 0u;
    DsCustomDecompressionResult cres;
    uint8_t err_rec[112];
    uint32_t i;
    static const uint8_t bad_iid[16] = {1u, 2u, 3u, 4u};
    static const uint16_t dummy_wpath[] = {'f', 'o', 'o', 0u};
    DsObj* file_obj = NULL;

    memset(cfg, 0, sizeof(cfg));
    assert(DStorageSetConfiguration(NULL) == DS_E_INVALIDARG);
    assert(DStorageSetConfiguration1(NULL) == DS_E_INVALIDARG);
    assert(DStorageSetConfiguration(cfg) == 0);
    assert(DStorageSetConfiguration1(cfg) == 0);

    assert(DStorageGetFactory(DS_IID_FACTORY, (void**)&factory) == 0);
    assert(factory != NULL);
    assert(ds_qi(factory, bad_iid, &bad_iface) == DS_E_NOINTERFACE && bad_iface == NULL);
    assert(ds_qi(factory, DS_IID_CUSTOM_Q, (void**)&cq) == 0 && cq != NULL);
    assert(ds_qi(factory, DS_IID_CUSTOM_Q1, (void**)&cq1) == 0 && cq1 != NULL);
    assert(ds_qi(cq1, DS_IID_FACTORY, (void**)&back_factory) == 0 && back_factory == factory);
    ds_release(back_factory);

    factory_set_debug_flags(factory, 0x3u);
    assert(factory->debug_flags == 0x3u);
    assert(factory_set_staging_size(factory, 0u) == DS_E_INVALIDARG);
    assert(factory_set_staging_size(factory, 16u * 1024u * 1024u) == 0);

    memset(&mstate, 0, sizeof(mstate));
    mdev = m_alloc_obj(g_m_dev_vtbl, &mstate);
    g_mock_dev_global = mdev;
    mbuf = m_alloc_obj(g_m_res_vtbl, &mstate);
    mbuf->rdesc.dimension = 1u;
    mbuf->rdesc.width = 256u;
    mtex = m_alloc_obj(g_m_res_vtbl, &mstate);
    mtex->rdesc.dimension = 3u; /* TEXTURE2D */
    mtex->rdesc.width = 4u;
    mtex->rdesc.height = 4u;
    mtex->rdesc.depth_or_array_size = 1u;
    mtex->rdesc.mip_levels = 3u;
    mtex->rdesc.format = 28u;
    mfence = m_alloc_obj(g_m_fence_vtbl, &mstate);
    mfence->fence_val = 5u;

    memset(&qd, 0, sizeof(qd));
    qd.source_type = 1u; /* MEMORY */
    qd.capacity = 32u;
    qd.priority = 1;
    qd.device = mdev;
    assert(factory_create_queue(factory, &qd, NULL, (void**)&queue) == 0);
    queue_query_info(queue, qinfo);
    assert(krait_read_u16_le(qinfo + 32u) == 31u);
    assert(queue_get_compression_support(queue, DS_FMT_NONE) == 0u);
    assert(queue_get_compression_support(queue, DS_FMT_GDEFLATE) == DS_SUPPORT_CPU_FALLBACK);
    assert(queue_get_compression_support(queue, DS_FMT_ZLIB) == DS_SUPPORT_CPU_FALLBACK);
    assert(queue_get_compression_support(queue, DS_FMT_CUSTOM_BASE) == 0u);

    for (i = 0u; i < sizeof(src_bytes); ++i) {
        src_bytes[i] = (uint8_t)(i * 7u + 3u);
    }
    assert(DStorageCreateCompressionCodec(DS_FMT_GDEFLATE, 2u, NULL, (void**)&codec) == 0);
    assert(codec_compress(codec, src_bytes, sizeof(src_bytes), 0u, comp_buf, sizeof(comp_buf), &comp_sz) == 0);
    {
        uint8_t cdec[128];
        uint64_t cdec_sz = 0u;
        assert(codec_compress_bound(codec, sizeof(src_bytes)) >= comp_sz);
        assert(codec_decompress(codec, comp_buf, comp_sz, cdec, sizeof(cdec), &cdec_sz) == 0);
        assert(cdec_sz == sizeof(src_bytes) && memcmp(cdec, src_bytes, sizeof(src_bytes)) == 0);
    }
    ds_release(codec);

    assert(factory_create_status(factory, 4u, NULL, NULL, (void**)&status) == 0);
    /* EnqueueRequests batch (1 uncompressed + 1 GDeflate) with fence wait. */
    memset(reqs, 0, sizeof(reqs));
    reqs[0].compression_format = DS_FMT_NONE;
    reqs[0].flags = 1u; /* MEMORY source, MEMORY dest */
    reqs[0].source.memory.buffer = src_bytes;
    reqs[0].source.memory.size = sizeof(src_bytes);
    reqs[0].dest.memory.buffer = dst_mem;
    reqs[0].dest.memory.size = sizeof(dst_mem);
    reqs[0].uncompressed_size = sizeof(src_bytes);

    reqs[1].compression_format = DS_FMT_GDEFLATE;
    reqs[1].flags = 1u;
    reqs[1].source.memory.buffer = comp_buf;
    reqs[1].source.memory.size = (uint32_t)comp_sz;
    reqs[1].dest.memory.buffer = dst_mem2;
    reqs[1].dest.memory.size = sizeof(dst_mem2);
    reqs[1].uncompressed_size = sizeof(src_bytes);

    queue_enqueue_requests(queue, reqs, 2u, mfence, 10u, 0u);
    assert(mstate.wait_fence_val == 10u);
    queue_enqueue_status(queue, status, 0u);
    assert(status_is_complete(status, 0u) == 1u && status_get_hr(status, 0u) == 0);
    assert(memcmp(dst_mem, src_bytes, sizeof(src_bytes)) == 0);
    assert(memcmp(dst_mem2, src_bytes, sizeof(src_bytes)) == 0);

    /* File source + GDeflate -> GPU BUFFER upload. */
    g_mock_file_data = comp_buf;
    g_mock_file_size = comp_sz;
    assert(factory_open_file(factory, dummy_wpath, NULL, (void**)&file_obj) == 0);
    memset(&req_buf, 0, sizeof(req_buf));
    req_buf.compression_format = DS_FMT_GDEFLATE;
    req_buf.flags = (DS_DEST_BUFFER << 1); /* FILE source, BUFFER dest */
    req_buf.source.file.source = file_obj;
    req_buf.source.file.size = (uint32_t)comp_sz;
    req_buf.dest.buffer.resource = mbuf;
    req_buf.dest.buffer.offset = 32u;
    req_buf.dest.buffer.size = sizeof(src_bytes);
    req_buf.uncompressed_size = sizeof(src_bytes);
    queue_enqueue_request(queue, &req_buf);
    assert(mstate.buf_copies == 1u && mstate.last_buf_off == 32u && mstate.last_buf_size == sizeof(src_bytes));
    assert(memcmp(mstate.last_buf_data, src_bytes, sizeof(src_bytes)) == 0);
    file_close(file_obj);
    ds_release(file_obj);
    g_mock_file_data = NULL;

    /* TEXTURE_REGION upload (subresource 0, 4x4 RGBA8 = 64 bytes -> padded to 256B row pitch). */
    memset(&req_tex, 0, sizeof(req_tex));
    req_tex.compression_format = DS_FMT_NONE;
    req_tex.flags = 1u | (DS_DEST_TEXTURE_REGION << 1);
    req_tex.source.memory.buffer = src_bytes;
    req_tex.source.memory.size = 64u;
    req_tex.dest.texture.resource = mtex;
    req_tex.dest.texture.subresource_index = 0u;
    req_tex.dest.texture.region.left = 1u;
    req_tex.dest.texture.region.top = 2u;
    req_tex.uncompressed_size = 64u;
    queue_enqueue_request(queue, &req_tex);
    assert(mstate.tex_copies == 1u && mstate.last_tex_x[0] == 1u && mstate.last_tex_y[0] == 2u);
    assert(mstate.last_tex_row_pitch[0] == 256u);
    assert(memcmp(mstate.last_tex_payload, src_bytes, 16u) == 0);
    assert(memcmp(mstate.last_tex_payload + 256u, src_bytes + 16u, 16u) == 0);

    /* MULTIPLE_SUBRESOURCES_RANGE upload (mips 0..2). */
    mstate.tex_copies = 0u;
    memset(&req_tex, 0, sizeof(req_tex));
    req_tex.compression_format = DS_FMT_NONE;
    req_tex.flags = 1u | (DS_DEST_MULTIPLE_SUBRESOURCES_RANGE << 1);
    req_tex.source.memory.buffer = src_bytes;
    req_tex.source.memory.size = 80u;
    req_tex.dest.multiple_subresources_range.resource = mtex;
    req_tex.dest.multiple_subresources_range.first_subresource = 0u;
    req_tex.dest.multiple_subresources_range.num_subresources = 2u;
    req_tex.uncompressed_size = 80u;
    queue_enqueue_request(queue, &req_tex);
    assert(mstate.tex_copies == 2u && mstate.last_tex_subres[0] == 0u && mstate.last_tex_subres[1] == 1u);

    /* Custom decompression queue end-to-end (GetRequests1 filtering + SetRequestResults). */
    memset(dst_mem, 0, sizeof(dst_mem));
    memset(&req_custom, 0, sizeof(req_custom));
    req_custom.compression_format = DS_FMT_CUSTOM_BASE;
    req_custom.flags = 1u;
    req_custom.source.memory.buffer = src_bytes;
    req_custom.source.memory.size = 32u;
    req_custom.dest.memory.buffer = dst_mem;
    req_custom.dest.memory.size = 32u;
    req_custom.uncompressed_size = 32u;
    queue_enqueue_request(queue, &req_custom);
    assert(((MockEvent*)custom_q_get_event(cq1))->signaled == 1);
    assert(custom_q_get_requests1(cq1, DS_GET_FLAG_SELECT_BUILTIN, 4u, creqs, &creq_cnt) == 0 && creq_cnt == 0u);
    assert(custom_q_get_requests1(cq1, DS_GET_FLAG_SELECT_CUSTOM, 4u, creqs, &creq_cnt) == 0 && creq_cnt == 1u);
    assert(creqs[0].src_size == 32u && creqs[0].dst_size == 32u);
    for (i = 0u; i < 32u; ++i) {
        ((uint8_t*)creqs[0].dst_buffer)[i] = (uint8_t)(((const uint8_t*)creqs[0].src_buffer)[i] ^ 0x5Au);
    }
    cres.id = creqs[0].id;
    cres.result = 0;
    cres.pad = 0u;
    assert(custom_q_set_results(cq1, 1u, &cres) == 0);
    assert(((MockEvent*)custom_q_get_event(cq1))->signaled == 0);
    for (i = 0u; i < 32u; ++i) {
        assert(dst_mem[i] == (uint8_t)(src_bytes[i] ^ 0x5Au));
    }

    /* TILES destination records E_NOTIMPL cleanly. */
    memset(&req_tiles, 0, sizeof(req_tiles));
    req_tiles.flags = 1u | (DS_DEST_TILES << 1);
    queue_enqueue_request(queue, &req_tiles);
    queue_retrieve_error_record(queue, err_rec);
    assert(krait_read_u32_le(err_rec + 0u) == 1u);
    assert((int32_t)krait_read_u32_le(err_rec + 8u) == DS_E_NOTIMPL);

    ds_release(status);
    ds_release(queue);
    custom_q_release(cq1);
    custom_q_release(cq);
    ds_release(factory);
    m_release(mfence);
    m_release(mtex);
    m_release(mbuf);
    m_release(mdev);
    g_mock_dev_global = NULL;
    assert(g_live_allocs == 0);
}

static void test_gzip_and_winhttp_helpers(void) {
    /* Stored RFC 1951 block for "hello" (5 bytes). */
    static const uint8_t kRawHello[] = {0x01u, 0x05u, 0x00u, 0xFAu, 0xFFu, 'h', 'e', 'l', 'l', 'o'};
    /* Stored RFC 1951 block for " world!" (7 bytes). */
    static const uint8_t kRawWorld[] = {0x01u, 0x07u, 0x00u, 0xF8u, 0xFFu, ' ', 'w', 'o', 'r', 'l', 'd', '!'};
    static const uint8_t kDigits[] = "123456789";
    uint8_t gz[128];
    uint8_t gz_bad[128];
    uint8_t gz_multi[256];
    uint8_t out[64];
    uint64_t out_len = 0u;
    uint64_t consumed = 0u;
    uint64_t exp_len = 0u;
    size_t pos = 0u;
    size_t hdr_start = 0u;
    uint32_t crc;
    uint32_t hcrc;

    assert(krait_crc32(kDigits, 9u) == 0xCBF43926u);

    /* Raw inflate: buffer too small returns -1, exact buffer returns 1 and exact consumed bytes. */
    assert(krait_inflate_raw(kRawHello, sizeof(kRawHello), out, 3u, &out_len, &consumed, ds_codec_alloc,
                             ds_codec_free) == -1);
    assert(krait_inflate_raw(kRawHello, sizeof(kRawHello), out, sizeof(out), &out_len, &consumed, ds_codec_alloc,
                             ds_codec_free) == 1);
    assert(out_len == 5u && consumed == sizeof(kRawHello));
    assert(memcmp(out, "hello", 5u) == 0);

    /* Standard gzip member for "hello". */
    crc = krait_crc32((const uint8_t*)"hello", 5u);
    pos = 0u;
    gz[pos++] = 0x1Fu;
    gz[pos++] = 0x8Bu;
    gz[pos++] = 0x08u;
    gz[pos++] = 0x00u;
    gz[pos++] = 0u;
    gz[pos++] = 0u;
    gz[pos++] = 0u;
    gz[pos++] = 0u;
    gz[pos++] = 0u;
    gz[pos++] = 0xFFu;
    memcpy(gz + pos, kRawHello, sizeof(kRawHello));
    pos += sizeof(kRawHello);
    gz[pos++] = (uint8_t)(crc & 0xFFu);
    gz[pos++] = (uint8_t)((crc >> 8) & 0xFFu);
    gz[pos++] = (uint8_t)((crc >> 16) & 0xFFu);
    gz[pos++] = (uint8_t)((crc >> 24) & 0xFFu);
    gz[pos++] = 5u;
    gz[pos++] = 0u;
    gz[pos++] = 0u;
    gz[pos++] = 0u;

    assert(krait_gzip_expected_len(gz, pos, &exp_len) == 1 && exp_len == 5u);
    assert(krait_gzip_decompress(gz, pos, out, 2u, &out_len, ds_codec_alloc, ds_codec_free) == -1);
    assert(krait_gzip_decompress(gz, pos, out, sizeof(out), &out_len, ds_codec_alloc, ds_codec_free) == 1);
    assert(out_len == 5u && memcmp(out, "hello", 5u) == 0);

    /* Corrupt CRC rejected. */
    memcpy(gz_bad, gz, pos);
    gz_bad[pos - 8u] ^= 0x01u;
    assert(krait_gzip_decompress(gz_bad, pos, out, sizeof(out), &out_len, ds_codec_alloc, ds_codec_free) == 0);

    /* Gzip member with FEXTRA + FNAME + FCOMMENT + FHCRC. */
    {
        size_t pos2 = 0u;
        uint32_t crc2 = krait_crc32((const uint8_t*)" world!", 7u);
        uint8_t gz2[128];
        hdr_start = 0u;
        gz2[pos2++] = 0x1Fu;
        gz2[pos2++] = 0x8Bu;
        gz2[pos2++] = 0x08u;
        gz2[pos2++] = 0x1Eu; /* FHCRC | FEXTRA | FNAME | FCOMMENT */
        gz2[pos2++] = 0u;
        gz2[pos2++] = 0u;
        gz2[pos2++] = 0u;
        gz2[pos2++] = 0u;
        gz2[pos2++] = 0u;
        gz2[pos2++] = 0x03u;
        gz2[pos2++] = 2u; /* FEXTRA XLEN=2 */
        gz2[pos2++] = 0u;
        gz2[pos2++] = 'A';
        gz2[pos2++] = 'B';
        gz2[pos2++] = 't'; /* FNAME="t" */
        gz2[pos2++] = 0u;
        gz2[pos2++] = 'c'; /* FCOMMENT="c" */
        gz2[pos2++] = 0u;
        hcrc = krait_crc32(gz2 + hdr_start, pos2 - hdr_start) & 0xFFFFu;
        gz2[pos2++] = (uint8_t)(hcrc & 0xFFu);
        gz2[pos2++] = (uint8_t)((hcrc >> 8) & 0xFFu);
        memcpy(gz2 + pos2, kRawWorld, sizeof(kRawWorld));
        pos2 += sizeof(kRawWorld);
        gz2[pos2++] = (uint8_t)(crc2 & 0xFFu);
        gz2[pos2++] = (uint8_t)((crc2 >> 8) & 0xFFu);
        gz2[pos2++] = (uint8_t)((crc2 >> 16) & 0xFFu);
        gz2[pos2++] = (uint8_t)((crc2 >> 24) & 0xFFu);
        gz2[pos2++] = 7u;
        gz2[pos2++] = 0u;
        gz2[pos2++] = 0u;
        gz2[pos2++] = 0u;

        assert(krait_gzip_decompress(gz2, pos2, out, sizeof(out), &out_len, ds_codec_alloc, ds_codec_free) == 1);
        assert(out_len == 7u && memcmp(out, " world!", 7u) == 0);

        /* Multi-member concatenated gzip stream. */
        memcpy(gz_multi, gz, pos);
        memcpy(gz_multi + pos, gz2, pos2);
        assert(krait_gzip_decompress(gz_multi, pos + pos2, out, sizeof(out), &out_len, ds_codec_alloc, ds_codec_free) ==
               1);
        assert(out_len == 12u && memcmp(out, "hello world!", 12u) == 0);
    }

    /* WinHTTP Content-Encoding parser. */
    {
        static const uint16_t kGz[] = {' ', 'G', 'Z', 'i', 'p', '\t', 0};
        static const uint16_t kDef[] = {'d', 'e', 'f', 'l', 'a', 't', 'e', 0};
        static const uint16_t kBr[] = {'b', 'r', 0};
        assert(krait_winhttp_parse_encoding_w(kGz) == 1);
        assert(krait_winhttp_parse_encoding_w(kDef) == 2);
        assert(krait_winhttp_parse_encoding_w(kBr) == 0);
        assert(krait_winhttp_parse_encoding_w(NULL) == 0);
    }

    /* WinHTTP raw header stripping (CRLF and double-NUL). */
    {
        static const uint16_t kCrlf[] = {
            'H',  'T',  'T',  'P',  '/', '1', '.', '1', ' ', '2', '0', '0', '\r', '\n', 'C',  'o',  'n',  't',
            'e',  'n',  't',  '-',  'E', 'n', 'c', 'o', 'd', 'i', 'n', 'g', ':',  ' ',  'g',  'z',  'i',  'p',
            '\r', '\n', 'c',  'o',  'n', 't', 'e', 'n', 't', '-', 'l', 'e', 'n',  'g',  't',  'h',  ':',  ' ',
            '9',  '9',  '\r', '\n', 'X', '-', 'T', 'e', 's', 't', ':', ' ', '1',  '\r', '\n', '\r', '\n', 0};
        static const uint16_t kWantCrlf[] = {'H', 'T', 'T', 'P', '/', '1', '.', '1', ' ', '2',  '0',  '0',  '\r', '\n',
                                             'X', '-', 'T', 'e', 's', 't', ':', ' ', '1', '\r', '\n', '\r', '\n', 0};
        static const uint16_t kNul[] = {'H', 'T', 'T', 'P', '/', '1', '.', '1', ' ', '2', '0', '0', 0,   'C', 'o', 'n',
                                        't', 'e', 'n', 't', '-', 'E', 'n', 'c', 'o', 'd', 'i', 'n', 'g', ':', ' ', 'g',
                                        'z', 'i', 'p', 0,   'C', 'o', 'n', 't', 'e', 'n', 't', '-', 'L', 'e', 'n', 'g',
                                        't', 'h', ':', ' ', '1', '2', 0,   'A', ':', ' ', 'b', 0,   0};
        static const uint16_t kWantNul[] = {'H', 'T', 'T', 'P', '/', '1', '.', '1', ' ', '2',
                                            '0', '0', 0,   'A', ':', ' ', 'b', 0,   0};
        uint16_t dst[128];
        size_t n;
        memset(dst, 0xAA, sizeof(dst));
        n = krait_winhttp_strip_headers_w(kCrlf, sizeof(kCrlf) / 2u, dst, 128u, 1);
        assert(n == (sizeof(kWantCrlf) / 2u) - 1u);
        assert(memcmp(dst, kWantCrlf, sizeof(kWantCrlf)) == 0);

        memset(dst, 0xAA, sizeof(dst));
        n = krait_winhttp_strip_headers_w(kNul, sizeof(kNul) / 2u, dst, 128u, 0);
        assert(n == (sizeof(kWantNul) / 2u) - 1u);
        assert(memcmp(dst, kWantNul, sizeof(kWantNul)) == 0);
    }
    assert(g_live_allocs == 0);
}

int main(void) {
    test_gdeflate_codec();
    test_dstorage_com_abi();
    test_gzip_and_winhttp_helpers();
    printf("dstorage_gdeflate_unit_test: ALL PASSED\n");
    return 0;
}
