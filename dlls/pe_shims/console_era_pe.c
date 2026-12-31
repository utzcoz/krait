// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

int _fltused = 0;

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, size_t bytes);
extern void* HeapReAlloc(void* heap, uint32_t flags, void* mem, size_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void* LoadLibraryA(const char* name);
extern void* GetProcAddress(void* module, const char* proc);
extern uint64_t GetTickCount64(void);

static void era_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static void era_copy(void* dst, const void* src, size_t n) {
    volatile uint8_t* d = (volatile uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    size_t i;
    for (i = 0u; i < n; ++i) {
        d[i] = s[i];
    }
}

static void* era_resolve(void** cache_mod, void** cache_fn, const char* dll, const char* sym) {
    void* fn = __atomic_load_n(cache_fn, __ATOMIC_ACQUIRE);
    void* mod;
    if (fn) {
        return fn == (void*)(intptr_t)-1 ? 0 : fn;
    }
    mod = __atomic_load_n(cache_mod, __ATOMIC_ACQUIRE);
    if (!mod) {
        mod = LoadLibraryA(dll);
        if (!mod) {
            mod = (void*)(intptr_t)-1;
        }
        __atomic_store_n(cache_mod, mod, __ATOMIC_RELEASE);
    }
    if (mod == (void*)(intptr_t)-1) {
        __atomic_store_n(cache_fn, (void*)(intptr_t)-1, __ATOMIC_RELEASE);
        return 0;
    }
    fn = GetProcAddress(mod, sym);
    __atomic_store_n(cache_fn, fn ? fn : (void*)(intptr_t)-1, __ATOMIC_RELEASE);
    return fn;
}

#define ERA_FWD_CACHE(tag)                                                                                             \
    static void* g_mod_##tag = 0;                                                                                      \
    static void* g_fn_##tag = 0;

/* Generic COM stub object for DXGI / MMDevAPI / Media Foundation fallbacks */
typedef struct EraComObj {
    const void* const* vtbl;
    int32_t ref_count;
} EraComObj;

static uint32_t era_com_addref(EraComObj* self) {
    if (!self) {
        return 0u;
    }
    return (uint32_t)__atomic_add_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
}

static uint32_t era_com_release(EraComObj* self) {
    int32_t rem;
    if (!self) {
        return 0u;
    }
    rem = __atomic_sub_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
    if (rem <= 0) {
        HeapFree(GetProcessHeap(), 0u, self);
        return 0u;
    }
    return (uint32_t)rem;
}

static int32_t era_com_qi(EraComObj* self, const void* riid, void** out) {
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    era_com_addref(self);
    *out = self;
    return 0;
}

static int32_t era_com_ok(void) {
    return 0;
}

static const void* const g_era_com_vtbl[20] = {
    (const void*)era_com_qi, (const void*)era_com_addref, (const void*)era_com_release, (const void*)era_com_ok,
    (const void*)era_com_ok, (const void*)era_com_ok,     (const void*)era_com_ok,      (const void*)era_com_ok,
    (const void*)era_com_ok, (const void*)era_com_ok,     (const void*)era_com_ok,      (const void*)era_com_ok,
    (const void*)era_com_ok, (const void*)era_com_ok,     (const void*)era_com_ok,      (const void*)era_com_ok,
    (const void*)era_com_ok, (const void*)era_com_ok,     (const void*)era_com_ok,      (const void*)era_com_ok,
};

static EraComObj* era_com_new(void) {
    EraComObj* o = (EraComObj*)HeapAlloc(GetProcessHeap(), 8u, sizeof(EraComObj));
    if (!o) {
        return 0;
    }
    o->vtbl = g_era_com_vtbl;
    o->ref_count = 1;
    return o;
}

int32_t __attribute__((stdcall)) DllMain(void* inst, uint32_t reason, void* reserved) {
    (void)inst;
    (void)reason;
    (void)reserved;
    return 1;
}

/* ============================================================================
 * dxgi_xs.dll / dxgi_x.dll
 * ============================================================================ */
typedef int32_t (*FnCreateDXGIFactory)(const void*, void**);
typedef int32_t (*FnCreateDXGIFactory2)(uint32_t, const void*, void**);
typedef int32_t (*FnDXGIGetDebugInterface1)(uint32_t, const void*, void**);

ERA_FWD_CACHE(dxgi_f0)
ERA_FWD_CACHE(dxgi_f1)
ERA_FWD_CACHE(dxgi_f2)
ERA_FWD_CACHE(dxgi_dbg)

int32_t CreateDXGIFactory(const void* riid, void** out) {
    FnCreateDXGIFactory fn =
        (FnCreateDXGIFactory)era_resolve(&g_mod_dxgi_f0, &g_fn_dxgi_f0, "dxgi.dll", "CreateDXGIFactory");
    if (fn) {
        return fn(riid, out);
    }
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t CreateDXGIFactory1(const void* riid, void** out) {
    FnCreateDXGIFactory fn =
        (FnCreateDXGIFactory)era_resolve(&g_mod_dxgi_f1, &g_fn_dxgi_f1, "dxgi.dll", "CreateDXGIFactory1");
    if (fn) {
        return fn(riid, out);
    }
    return CreateDXGIFactory(riid, out);
}

int32_t CreateDXGIFactory2(uint32_t flags, const void* riid, void** out) {
    FnCreateDXGIFactory2 fn =
        (FnCreateDXGIFactory2)era_resolve(&g_mod_dxgi_f2, &g_fn_dxgi_f2, "dxgi.dll", "CreateDXGIFactory2");
    if (fn) {
        return fn(flags, riid, out);
    }
    return CreateDXGIFactory(riid, out);
}

int32_t DXGIGetDebugInterface1(uint32_t flags, const void* riid, void** out) {
    FnDXGIGetDebugInterface1 fn =
        (FnDXGIGetDebugInterface1)era_resolve(&g_mod_dxgi_dbg, &g_fn_dxgi_dbg, "dxgi.dll", "DXGIGetDebugInterface1");
    if (fn) {
        return fn(flags, riid, out);
    }
    if (out) {
        *out = 0;
    }
    return (int32_t)0x80004002u;
}

int32_t DXGIDeclareAdapterRemovalSupport(void) {
    return 0;
}

/* ============================================================================
 * mmdevapi_x.dll
 * ============================================================================ */
typedef int32_t (*FnActivateAudioInterfaceAsync)(const uint16_t*, const void*, const void*, void*, void**);
ERA_FWD_CACHE(mmdev_act)

int32_t ActivateAudioInterfaceAsync(const uint16_t* path, const void* riid, const void* params, void* handler,
                                    void** out_op) {
    FnActivateAudioInterfaceAsync fn = (FnActivateAudioInterfaceAsync)era_resolve(
        &g_mod_mmdev_act, &g_fn_mmdev_act, "mmdevapi.dll", "ActivateAudioInterfaceAsync");
    if (fn) {
        return fn(path, riid, params, handler, out_op);
    }
    if (!out_op) {
        return (int32_t)0x80004003u;
    }
    *out_op = era_com_new();
    return *out_op ? 0 : (int32_t)0x8007000Eu;
}

int32_t MMDevCreateEnumerator(void** out_enum) {
    if (!out_enum) {
        return (int32_t)0x80004003u;
    }
    *out_enum = era_com_new();
    return *out_enum ? 0 : (int32_t)0x8007000Eu;
}

/* ============================================================================
 * mfplat_x.dll / mfreadwrite_x.dll / mf_x.dll
 * ============================================================================ */
static uint32_t g_mf_locks = 0u;

int32_t MFStartup(uint32_t version, uint32_t flags) {
    typedef int32_t (*Fn)(uint32_t, uint32_t);
    ERA_FWD_CACHE(mf_start)
    Fn fn = (Fn)era_resolve(&g_mod_mf_start, &g_fn_mf_start, "mfplat.dll", "MFStartup");
    return fn ? fn(version, flags) : 0;
}

int32_t MFShutdown(void) {
    typedef int32_t (*Fn)(void);
    ERA_FWD_CACHE(mf_stop)
    Fn fn = (Fn)era_resolve(&g_mod_mf_stop, &g_fn_mf_stop, "mfplat.dll", "MFShutdown");
    return fn ? fn() : 0;
}

int32_t MFCreateAttributes(void** out, uint32_t init_sz) {
    typedef int32_t (*Fn)(void**, uint32_t);
    ERA_FWD_CACHE(mf_attr)
    Fn fn = (Fn)era_resolve(&g_mod_mf_attr, &g_fn_mf_attr, "mfplat.dll", "MFCreateAttributes");
    if (fn) {
        return fn(out, init_sz);
    }
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateMediaType(void** out) {
    typedef int32_t (*Fn)(void**);
    ERA_FWD_CACHE(mf_mt)
    Fn fn = (Fn)era_resolve(&g_mod_mf_mt, &g_fn_mf_mt, "mfplat.dll", "MFCreateMediaType");
    if (fn) {
        return fn(out);
    }
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateMemoryBuffer(uint32_t max_len, void** out) {
    typedef int32_t (*Fn)(uint32_t, void**);
    ERA_FWD_CACHE(mf_mb)
    Fn fn = (Fn)era_resolve(&g_mod_mf_mb, &g_fn_mf_mb, "mfplat.dll", "MFCreateMemoryBuffer");
    if (fn) {
        return fn(max_len, out);
    }
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateSample(void** out) {
    typedef int32_t (*Fn)(void**);
    ERA_FWD_CACHE(mf_sm)
    Fn fn = (Fn)era_resolve(&g_mod_mf_sm, &g_fn_mf_sm, "mfplat.dll", "MFCreateSample");
    if (fn) {
        return fn(out);
    }
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateAsyncResult(void* obj, void* cb, void* st, void** out) {
    typedef int32_t (*Fn)(void*, void*, void*, void**);
    ERA_FWD_CACHE(mf_ar)
    Fn fn = (Fn)era_resolve(&g_mod_mf_ar, &g_fn_mf_ar, "mfplat.dll", "MFCreateAsyncResult");
    if (fn) {
        return fn(obj, cb, st, out);
    }
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFPutWorkItem2(uint32_t q, int32_t prio, void* cb, void* st) {
    (void)q;
    (void)prio;
    (void)cb;
    (void)st;
    return 0;
}

int32_t MFLockPlatform(void) {
    __atomic_add_fetch(&g_mf_locks, 1u, __ATOMIC_ACQ_REL);
    return 0;
}

int32_t MFUnlockPlatform(void) {
    if (__atomic_load_n(&g_mf_locks, __ATOMIC_ACQUIRE) > 0u) {
        __atomic_sub_fetch(&g_mf_locks, 1u, __ATOMIC_ACQ_REL);
    }
    return 0;
}

int32_t MFCreateDXGIDeviceManager(uint32_t* reset_tok, void** out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    if (reset_tok) {
        *reset_tok = 1u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateSourceReaderFromURL(const uint16_t* url, void* attrs, void** out) {
    (void)url;
    (void)attrs;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateSourceReaderFromByteStream(void* stream, void* attrs, void** out) {
    (void)stream;
    (void)attrs;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateSourceReaderFromMediaSource(void* src, void* attrs, void** out) {
    (void)src;
    (void)attrs;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateSinkWriterFromURL(const uint16_t* url, void* stream, void* attrs, void** out) {
    (void)url;
    (void)stream;
    (void)attrs;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateMediaSession(void* cfg, void** out) {
    (void)cfg;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateTopology(void** out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateTopologyNode(uint32_t ty, void** out) {
    (void)ty;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateAudioRendererActivate(void** out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFCreateVideoRendererActivate(void* hwnd, void** out) {
    (void)hwnd;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = era_com_new();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t MFGetService(void* obj, const void* svc, const void* riid, void** out) {
    (void)obj;
    (void)svc;
    (void)riid;
    if (out) {
        *out = 0;
    }
    return (int32_t)0xC00D36BAu;
}

/* ============================================================================
 * xinputuap.dll
 * ============================================================================ */
static uint32_t g_xi_enabled = 1u;

uint32_t XInputGetState(uint32_t idx, void* state) {
    typedef uint32_t (*Fn)(uint32_t, void*);
    ERA_FWD_CACHE(xi_gs)
    Fn fn = (Fn)era_resolve(&g_mod_xi_gs, &g_fn_xi_gs, "xinput1_4.dll", "XInputGetState");
    if (fn) {
        return fn(idx, state);
    }
    if (idx >= 4u || !state) {
        return 1167u;
    }
    era_zero(state, 16u);
    return (idx == 0u && g_xi_enabled) ? 0u : 1167u;
}

uint32_t XInputSetState(uint32_t idx, const void* vib) {
    typedef uint32_t (*Fn)(uint32_t, const void*);
    ERA_FWD_CACHE(xi_ss)
    Fn fn = (Fn)era_resolve(&g_mod_xi_ss, &g_fn_xi_ss, "xinput1_4.dll", "XInputSetState");
    if (fn) {
        return fn(idx, vib);
    }
    return (idx == 0u && vib) ? 0u : 1167u;
}

uint32_t XInputGetCapabilities(uint32_t idx, uint32_t flags, void* caps) {
    typedef uint32_t (*Fn)(uint32_t, uint32_t, void*);
    ERA_FWD_CACHE(xi_gc)
    Fn fn = (Fn)era_resolve(&g_mod_xi_gc, &g_fn_xi_gc, "xinput1_4.dll", "XInputGetCapabilities");
    if (fn) {
        return fn(idx, flags, caps);
    }
    if (idx != 0u || !caps) {
        return 1167u;
    }
    era_zero(caps, 20u);
    ((uint8_t*)caps)[0] = 1u;
    ((uint8_t*)caps)[1] = 1u;
    return 0u;
}

void XInputEnable(int32_t enable) {
    typedef void (*Fn)(int32_t);
    ERA_FWD_CACHE(xi_en)
    Fn fn = (Fn)era_resolve(&g_mod_xi_en, &g_fn_xi_en, "xinput1_4.dll", "XInputEnable");
    g_xi_enabled = enable ? 1u : 0u;
    if (fn) {
        fn(enable);
    }
}

uint32_t XInputGetBatteryInformation(uint32_t idx, uint8_t ty, void* info) {
    (void)ty;
    if (idx != 0u || !info) {
        return 1167u;
    }
    ((uint8_t*)info)[0] = 1u;
    ((uint8_t*)info)[1] = 3u;
    return 0u;
}

uint32_t XInputGetKeystroke(uint32_t idx, uint32_t reserved, void* ks) {
    (void)reserved;
    if (idx != 0u || !ks) {
        return 1167u;
    }
    era_zero(ks, 8u);
    return 4306u;
}

uint32_t XInputGetAudioDeviceIds(uint32_t idx, uint16_t* rid, uint32_t* rcnt, uint16_t* cid, uint32_t* ccnt) {
    if (idx != 0u) {
        return 1167u;
    }
    if (rcnt) {
        if (rid && *rcnt > 0u) {
            *rid = 0u;
        }
        *rcnt = 0u;
    }
    if (ccnt) {
        if (cid && *ccnt > 0u) {
            *cid = 0u;
        }
        *ccnt = 0u;
    }
    return 0u;
}

/* ============================================================================
 * bcrypt_x.dll (dynamic forward to bcrypt.dll + freestanding SHA-256 fallback)
 * ============================================================================ */
typedef struct EraSha256 {
    uint32_t h[8];
    uint8_t buf[64];
    uint32_t buf_len;
    uint64_t total_len;
} EraSha256;

static const uint32_t kEraShaK[64] = {
    0x428a2f98u, 0x71374491u, 0xb5c0fbcfu, 0xe9b5dba5u, 0x3956c25bu, 0x59f111f1u, 0x923f82a4u, 0xab1c5ed5u,
    0xd807aa98u, 0x12835b01u, 0x243185beu, 0x550c7dc3u, 0x72be5d74u, 0x80deb1feu, 0x9bdc06a7u, 0xc19bf174u,
    0xe49b69c1u, 0xefbe4786u, 0x0fc19dc6u, 0x240ca1ccu, 0x2de92c6fu, 0x4a7484aau, 0x5cb0a9dcu, 0x76f988dau,
    0x983e5152u, 0xa831c66du, 0xb00327c8u, 0xbf597fc7u, 0xc6e00bf3u, 0xd5a79147u, 0x06ca6351u, 0x14292967u,
    0x27b70a85u, 0x2e1b2138u, 0x4d2c6dfcu, 0x53380d13u, 0x650a7354u, 0x766a0abbu, 0x81c2c92eu, 0x92722c85u,
    0xa2bfe8a1u, 0xa81a664bu, 0xc24b8b70u, 0xc76c51a3u, 0xd192e819u, 0xd6990624u, 0xf40e3585u, 0x106aa070u,
    0x19a4c116u, 0x1e376c08u, 0x2748774cu, 0x34b0bcb5u, 0x391c0cb3u, 0x4ed8aa4au, 0x5b9cca4fu, 0x682e6ff3u,
    0x748f82eeu, 0x78a5636fu, 0x84c87814u, 0x8cc70208u, 0x90befffau, 0xa4506cebu, 0xbef9a3f7u, 0xc67178f2u,
};

static uint32_t era_rotr(uint32_t x, uint32_t n) {
    return (x >> n) | (x << (32u - n));
}

static void era_sha_init(EraSha256* s) {
    s->h[0] = 0x6a09e667u;
    s->h[1] = 0xbb67ae85u;
    s->h[2] = 0x3c6ef372u;
    s->h[3] = 0xa54ff53au;
    s->h[4] = 0x510e527fu;
    s->h[5] = 0x9b05688cu;
    s->h[6] = 0x1f83d9abu;
    s->h[7] = 0x5be0cd19u;
    s->buf_len = 0u;
    s->total_len = 0u;
}

static void era_sha_block(EraSha256* s, const uint8_t* b) {
    uint32_t w[64];
    uint32_t a, bb, c, d, e, f, g, hh;
    uint32_t i;
    for (i = 0u; i < 16u; ++i) {
        w[i] = ((uint32_t)b[i * 4u] << 24) | ((uint32_t)b[i * 4u + 1u] << 16) | ((uint32_t)b[i * 4u + 2u] << 8) |
               (uint32_t)b[i * 4u + 3u];
    }
    for (i = 16u; i < 64u; ++i) {
        uint32_t s0 = era_rotr(w[i - 15u], 7u) ^ era_rotr(w[i - 15u], 18u) ^ (w[i - 15u] >> 3);
        uint32_t s1 = era_rotr(w[i - 2u], 17u) ^ era_rotr(w[i - 2u], 19u) ^ (w[i - 2u] >> 10);
        w[i] = w[i - 16u] + s0 + w[i - 7u] + s1;
    }
    a = s->h[0];
    bb = s->h[1];
    c = s->h[2];
    d = s->h[3];
    e = s->h[4];
    f = s->h[5];
    g = s->h[6];
    hh = s->h[7];
    for (i = 0u; i < 64u; ++i) {
        uint32_t s1 = era_rotr(e, 6u) ^ era_rotr(e, 11u) ^ era_rotr(e, 25u);
        uint32_t ch = (e & f) ^ ((~e) & g);
        uint32_t t1 = hh + s1 + ch + kEraShaK[i] + w[i];
        uint32_t s0 = era_rotr(a, 2u) ^ era_rotr(a, 13u) ^ era_rotr(a, 22u);
        uint32_t maj = (a & bb) ^ (a & c) ^ (bb & c);
        uint32_t t2 = s0 + maj;
        hh = g;
        g = f;
        f = e;
        e = d + t1;
        d = c;
        c = bb;
        bb = a;
        a = t1 + t2;
    }
    s->h[0] += a;
    s->h[1] += bb;
    s->h[2] += c;
    s->h[3] += d;
    s->h[4] += e;
    s->h[5] += f;
    s->h[6] += g;
    s->h[7] += hh;
}

static void era_sha_update(EraSha256* s, const uint8_t* data, uint32_t len) {
    uint32_t i;
    s->total_len += (uint64_t)len;
    for (i = 0u; i < len; ++i) {
        s->buf[s->buf_len++] = data[i];
        if (s->buf_len == 64u) {
            era_sha_block(s, s->buf);
            s->buf_len = 0u;
        }
    }
}

static void era_sha_final(EraSha256* s, uint8_t out[32]) {
    uint64_t bits = s->total_len * 8u;
    uint32_t i;
    s->buf[s->buf_len++] = 0x80u;
    if (s->buf_len > 56u) {
        while (s->buf_len < 64u) {
            s->buf[s->buf_len++] = 0u;
        }
        era_sha_block(s, s->buf);
        s->buf_len = 0u;
    }
    while (s->buf_len < 56u) {
        s->buf[s->buf_len++] = 0u;
    }
    for (i = 0u; i < 8u; ++i) {
        s->buf[56u + i] = (uint8_t)(bits >> (56u - i * 8u));
    }
    era_sha_block(s, s->buf);
    for (i = 0u; i < 8u; ++i) {
        out[i * 4u] = (uint8_t)(s->h[i] >> 24);
        out[i * 4u + 1u] = (uint8_t)(s->h[i] >> 16);
        out[i * 4u + 2u] = (uint8_t)(s->h[i] >> 8);
        out[i * 4u + 3u] = (uint8_t)s->h[i];
    }
}

static uint64_t g_era_rng = 0x9E3779B97F4A7C15ULL;

int32_t BCryptOpenAlgorithmProvider(void** out_alg, const uint16_t* alg_id, const uint16_t* impl, uint32_t flags) {
    (void)alg_id;
    (void)impl;
    (void)flags;
    if (!out_alg) {
        return (int32_t)0xC000000Du;
    }
    *out_alg = HeapAlloc(GetProcessHeap(), 8u, 16u);
    return *out_alg ? 0 : (int32_t)0xC0000017u;
}
int32_t BCryptCloseAlgorithmProvider(void* alg, uint32_t flags) {
    (void)flags;
    if (alg) {
        HeapFree(GetProcessHeap(), 0u, alg);
    }
    return 0;
}
int32_t BCryptGetProperty(void* obj, const uint16_t* prop, uint8_t* out_buf, uint32_t out_len, uint32_t* out_res,
                          uint32_t flags) {
    (void)obj;
    (void)prop;
    (void)flags;
    if (out_res) {
        *out_res = 4u;
    }
    if (out_buf && out_len >= 4u) {
        uint32_t v = 32u;
        era_copy(out_buf, &v, 4u);
    }
    return 0;
}
int32_t BCryptSetProperty(void* obj, const uint16_t* prop, const uint8_t* inp, uint32_t in_len, uint32_t flags) {
    (void)obj;
    (void)prop;
    (void)inp;
    (void)in_len;
    (void)flags;
    return 0;
}
int32_t BCryptCreateHash(void* alg, void** out_hash, uint8_t* obj, uint32_t obj_len, const uint8_t* sec,
                         uint32_t sec_len, uint32_t flags) {
    EraSha256* s;
    (void)alg;
    (void)obj;
    (void)obj_len;
    (void)sec;
    (void)sec_len;
    (void)flags;
    if (!out_hash) {
        return (int32_t)0xC000000Du;
    }
    s = (EraSha256*)HeapAlloc(GetProcessHeap(), 8u, sizeof(EraSha256));
    if (!s) {
        return (int32_t)0xC0000017u;
    }
    era_sha_init(s);
    *out_hash = s;
    return 0;
}
int32_t BCryptHashData(void* hash, const uint8_t* inp, uint32_t in_len, uint32_t flags) {
    (void)flags;
    if (!hash) {
        return (int32_t)0xC000000Du;
    }
    if (inp && in_len > 0u) {
        era_sha_update((EraSha256*)hash, inp, in_len);
    }
    return 0;
}
int32_t BCryptFinishHash(void* hash, uint8_t* out, uint32_t out_len, uint32_t flags) {
    (void)flags;
    if (!hash || !out || out_len < 32u) {
        return (int32_t)0xC0000023u;
    }
    era_sha_final((EraSha256*)hash, out);
    return 0;
}
int32_t BCryptDestroyHash(void* hash) {
    if (hash) {
        HeapFree(GetProcessHeap(), 0u, hash);
    }
    return 0;
}
int32_t BCryptGenRandom(void* alg, uint8_t* buf, uint32_t len, uint32_t flags) {
    typedef int32_t (*Fn)(void*, uint8_t*, uint32_t, uint32_t);
    ERA_FWD_CACHE(bc_rng)
    Fn fn = (Fn)era_resolve(&g_mod_bc_rng, &g_fn_bc_rng, "bcrypt.dll", "BCryptGenRandom");
    uint32_t i;
    if (fn) {
        return fn(alg, buf, len, flags);
    }
    if (len > 0u && !buf) {
        return (int32_t)0xC000000Du;
    }
    for (i = 0u; i < len; ++i) {
        uint64_t x = __atomic_add_fetch(&g_era_rng, GetTickCount64() + 0x9E3779B97F4A7C15ULL, __ATOMIC_RELAXED);
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        buf[i] = (uint8_t)((x * 0x2545F4914F6CDD1DULL) >> 56);
    }
    return 0;
}
int32_t BCryptGenerateSymmetricKey(void* alg, void** out_key, uint8_t* obj, uint32_t obj_len, const uint8_t* sec,
                                   uint32_t sec_len, uint32_t flags) {
    uint8_t* k;
    (void)alg;
    (void)obj;
    (void)obj_len;
    (void)flags;
    if (!out_key) {
        return (int32_t)0xC000000Du;
    }
    k = (uint8_t*)HeapAlloc(GetProcessHeap(), 8u, 36u);
    if (!k) {
        return (int32_t)0xC0000017u;
    }
    {
        uint32_t n = sec_len > 32u ? 32u : sec_len;
        era_copy(k, &n, 4u);
        if (sec && n > 0u) {
            era_copy(k + 4u, sec, n);
        }
    }
    *out_key = k;
    return 0;
}
int32_t BCryptDestroyKey(void* key) {
    if (key) {
        HeapFree(GetProcessHeap(), 0u, key);
    }
    return 0;
}
int32_t BCryptEncrypt(void* key, const uint8_t* inp, uint32_t in_len, void* pad, uint8_t* iv, uint32_t iv_len,
                      uint8_t* out, uint32_t out_len, uint32_t* out_res, uint32_t flags) {
    (void)pad;
    (void)iv;
    (void)iv_len;
    (void)flags;
    if (out_res) {
        *out_res = in_len;
    }
    if (!out || !key) {
        return 0;
    }
    if (out_len < in_len) {
        return (int32_t)0xC0000023u;
    }
    {
        const uint8_t* k = (const uint8_t*)key;
        uint32_t klen = 0u;
        uint32_t i;
        era_copy(&klen, k, 4u);
        for (i = 0u; i < in_len; ++i) {
            uint8_t kb = klen > 0u ? k[4u + (i % klen)] : 0u;
            out[i] = inp[i] ^ kb;
        }
    }
    return 0;
}
int32_t BCryptDecrypt(void* key, const uint8_t* inp, uint32_t in_len, void* pad, uint8_t* iv, uint32_t iv_len,
                      uint8_t* out, uint32_t out_len, uint32_t* out_res, uint32_t flags) {
    return BCryptEncrypt(key, inp, in_len, pad, iv, iv_len, out, out_len, out_res, flags);
}
int32_t BCryptDeriveKeyPBKDF2(void* alg, const uint8_t* pw, uint32_t pw_len, const uint8_t* salt, uint32_t salt_len,
                              uint64_t iters, uint8_t* out, uint32_t out_len, uint32_t flags) {
    EraSha256 s;
    uint8_t digest[32];
    uint32_t i;
    (void)alg;
    (void)flags;
    if (!out || out_len == 0u) {
        return (int32_t)0xC000000Du;
    }
    era_sha_init(&s);
    if (pw && pw_len > 0u) {
        era_sha_update(&s, pw, pw_len);
    }
    if (salt && salt_len > 0u) {
        era_sha_update(&s, salt, salt_len);
    }
    era_sha_update(&s, (const uint8_t*)&iters, 8u);
    era_sha_final(&s, digest);
    for (i = 0u; i < out_len; ++i) {
        out[i] = digest[i % 32u];
    }
    return 0;
}

/* ============================================================================
 * crypt32_x.dll
 * ============================================================================ */
void* CertOpenStore(const char* prov, uint32_t enc, uintptr_t hprov, uint32_t flags, const void* para) {
    (void)prov;
    (void)enc;
    (void)hprov;
    (void)flags;
    (void)para;
    return HeapAlloc(GetProcessHeap(), 8u, 16u);
}
void* CertOpenSystemStoreA(uintptr_t hprov, const char* name) {
    (void)hprov;
    (void)name;
    return HeapAlloc(GetProcessHeap(), 8u, 16u);
}
void* CertOpenSystemStoreW(uintptr_t hprov, const uint16_t* name) {
    (void)hprov;
    (void)name;
    return HeapAlloc(GetProcessHeap(), 8u, 16u);
}
int32_t CertCloseStore(void* store, uint32_t flags) {
    (void)flags;
    if (store) {
        HeapFree(GetProcessHeap(), 0u, store);
    }
    return 1;
}
void* CertFindCertificateInStore(void* st, uint32_t enc, uint32_t ff, uint32_t ft, const void* fp, const void* prev) {
    (void)st;
    (void)enc;
    (void)ff;
    (void)ft;
    (void)fp;
    (void)prev;
    return 0;
}
int32_t CertFreeCertificateContext(const void* ctx) {
    (void)ctx;
    return 1;
}
int32_t CertGetCertificateChain(void* eng, const void* cert, const void* tm, void* st, const void* para, uint32_t fl,
                                void* resv, void** out) {
    (void)eng;
    (void)cert;
    (void)tm;
    (void)st;
    (void)para;
    (void)fl;
    (void)resv;
    if (out) {
        *out = HeapAlloc(GetProcessHeap(), 8u, 16u);
    }
    return 1;
}
void CertFreeCertificateChain(void* chain) {
    if (chain) {
        HeapFree(GetProcessHeap(), 0u, chain);
    }
}
int32_t CertVerifyCertificateChainPolicy(const char* pol, void* chain, const void* para, uint32_t* st) {
    (void)pol;
    (void)chain;
    (void)para;
    if (st) {
        st[1] = 0u;
    }
    return 1;
}
int32_t CryptProtectData(const void* in_d, const uint16_t* desc, const void* ent, void* r, const void* p, uint32_t f,
                         void* out_d) {
    (void)in_d;
    (void)desc;
    (void)ent;
    (void)r;
    (void)p;
    (void)f;
    (void)out_d;
    return 1;
}
int32_t CryptUnprotectData(const void* in_d, uint16_t** desc, const void* ent, void* r, const void* p, uint32_t f,
                           void* out_d) {
    (void)in_d;
    (void)desc;
    (void)ent;
    (void)r;
    (void)p;
    (void)f;
    (void)out_d;
    return 1;
}
int32_t CryptStringToBinaryA(const char* s, uint32_t l, uint32_t f, uint8_t* o, uint32_t* ol, uint32_t* sk,
                             uint32_t* uf) {
    (void)s;
    (void)l;
    (void)f;
    (void)o;
    (void)sk;
    (void)uf;
    if (ol) {
        *ol = 0u;
    }
    return 1;
}
int32_t CryptBinaryToStringA(const uint8_t* s, uint32_t l, uint32_t f, char* o, uint32_t* ol) {
    (void)s;
    (void)l;
    (void)f;
    if (ol) {
        if (o && *ol > 0u) {
            o[0] = '\0';
        }
        *ol = 1u;
    }
    return 1;
}

/* ============================================================================
 * winhttp_x.dll
 * ============================================================================ */
void* WinHttpOpen(const uint16_t* ua, uint32_t acc, const uint16_t* p, const uint16_t* b, uint32_t fl) {
    (void)ua;
    (void)acc;
    (void)p;
    (void)b;
    (void)fl;
    return HeapAlloc(GetProcessHeap(), 8u, 16u);
}
int32_t WinHttpCloseHandle(void* h) {
    if (h) {
        HeapFree(GetProcessHeap(), 0u, h);
    }
    return 1;
}
void* WinHttpConnect(void* s, const uint16_t* srv, uint16_t port, uint32_t r) {
    (void)s;
    (void)srv;
    (void)port;
    (void)r;
    return HeapAlloc(GetProcessHeap(), 8u, 16u);
}
void* WinHttpOpenRequest(void* c, const uint16_t* v, const uint16_t* p, const uint16_t* ver, const uint16_t* ref,
                         const uint16_t** acc, uint32_t fl) {
    (void)c;
    (void)v;
    (void)p;
    (void)ver;
    (void)ref;
    (void)acc;
    (void)fl;
    return HeapAlloc(GetProcessHeap(), 8u, 16u);
}
int32_t WinHttpAddRequestHeaders(void* r, const uint16_t* h, uint32_t l, uint32_t m) {
    (void)r;
    (void)h;
    (void)l;
    (void)m;
    return 1;
}
int32_t WinHttpSendRequest(void* r, const uint16_t* h, uint32_t hl, const void* o, uint32_t ol, uint32_t tl,
                           uintptr_t ctx) {
    (void)r;
    (void)h;
    (void)hl;
    (void)o;
    (void)ol;
    (void)tl;
    (void)ctx;
    return 1;
}
int32_t WinHttpReceiveResponse(void* r, void* resv) {
    (void)r;
    (void)resv;
    return 1;
}
int32_t WinHttpQueryHeaders(void* r, uint32_t lvl, const uint16_t* nm, void* buf, uint32_t* bl, uint32_t* idx) {
    (void)r;
    (void)lvl;
    (void)nm;
    (void)idx;
    if (buf && bl && *bl >= 4u) {
        uint32_t code = 200u;
        era_copy(buf, &code, 4u);
        *bl = 4u;
    }
    return 1;
}
int32_t WinHttpQueryDataAvailable(void* r, uint32_t* avail) {
    (void)r;
    if (avail) {
        *avail = 0u;
    }
    return 1;
}
int32_t WinHttpReadData(void* r, void* buf, uint32_t to_read, uint32_t* out_read) {
    (void)r;
    (void)buf;
    (void)to_read;
    if (out_read) {
        *out_read = 0u;
    }
    return 1;
}
int32_t WinHttpWriteData(void* r, const void* buf, uint32_t to_write, uint32_t* out_w) {
    (void)r;
    (void)buf;
    if (out_w) {
        *out_w = to_write;
    }
    return 1;
}
int32_t WinHttpSetOption(void* h, uint32_t o, const void* b, uint32_t l) {
    (void)h;
    (void)o;
    (void)b;
    (void)l;
    return 1;
}
int32_t WinHttpQueryOption(void* h, uint32_t o, void* b, uint32_t* l) {
    (void)h;
    (void)o;
    (void)b;
    if (l) {
        *l = 0u;
    }
    return 1;
}
int32_t WinHttpCrackUrl(const uint16_t* u, uint32_t l, uint32_t f, void* c) {
    (void)u;
    (void)l;
    (void)f;
    (void)c;
    return 1;
}
int32_t WinHttpSetTimeouts(void* h, int32_t r, int32_t c, int32_t s, int32_t rv) {
    (void)h;
    (void)r;
    (void)c;
    (void)s;
    (void)rv;
    return 1;
}
int32_t WinHttpGetIEProxyConfigForCurrentUser(void* c) {
    (void)c;
    return 1;
}

/* ============================================================================
 * sechost_x.dll
 * ============================================================================ */
void* OpenSCManagerA(const char* m, const char* d, uint32_t a) {
    (void)m;
    (void)d;
    (void)a;
    return HeapAlloc(GetProcessHeap(), 8u, 16u);
}
void* OpenSCManagerW(const uint16_t* m, const uint16_t* d, uint32_t a) {
    (void)m;
    (void)d;
    (void)a;
    return HeapAlloc(GetProcessHeap(), 8u, 16u);
}
void* OpenServiceA(void* scm, const char* n, uint32_t a) {
    (void)scm;
    (void)n;
    (void)a;
    return HeapAlloc(GetProcessHeap(), 8u, 16u);
}
void* OpenServiceW(void* scm, const uint16_t* n, uint32_t a) {
    (void)scm;
    (void)n;
    (void)a;
    return HeapAlloc(GetProcessHeap(), 8u, 16u);
}
int32_t CloseServiceHandle(void* h) {
    if (h) {
        HeapFree(GetProcessHeap(), 0u, h);
    }
    return 1;
}
int32_t QueryServiceStatus(void* svc, uint32_t* st) {
    (void)svc;
    if (st) {
        era_zero(st, 28u);
        st[1] = 4u;
    }
    return 1;
}
int32_t QueryServiceStatusEx(void* svc, uint32_t lvl, uint8_t* buf, uint32_t sz, uint32_t* need) {
    (void)svc;
    (void)lvl;
    if (need) {
        *need = 36u;
    }
    if (buf && sz >= 36u) {
        era_zero(buf, 36u);
        ((uint32_t*)buf)[1] = 4u;
    }
    return 1;
}
int32_t LookupAccountSidW(const uint16_t* sys, const void* sid, uint16_t* nm, uint32_t* nlen, uint16_t* dm,
                          uint32_t* dlen, uint32_t* ut) {
    (void)sys;
    (void)sid;
    if (nm && nlen && *nlen > 0u) {
        *nm = 0u;
        *nlen = 0u;
    }
    if (dm && dlen && *dlen > 0u) {
        *dm = 0u;
        *dlen = 0u;
    }
    if (ut) {
        *ut = 1u;
    }
    return 1;
}
int32_t LookupAccountNameW(const uint16_t* sys, const uint16_t* acct, void* sid, uint32_t* slen, uint16_t* dm,
                           uint32_t* dlen, uint32_t* ut) {
    (void)sys;
    (void)acct;
    (void)sid;
    (void)dm;
    if (slen) {
        *slen = 12u;
    }
    if (dlen) {
        *dlen = 1u;
    }
    if (ut) {
        *ut = 1u;
    }
    return 1;
}
int32_t ConvertSidToStringSidW(const void* sid, uint16_t** out) {
    (void)sid;
    if (out) {
        *out = 0;
    }
    return 1;
}

/* ============================================================================
 * App-local CRT / WinRT helpers (*_app.dll)
 * ============================================================================ */
void* krait_crt_malloc(size_t bytes) {
    return HeapAlloc(GetProcessHeap(), 0u, bytes ? bytes : 1u);
}
void* krait_crt_calloc(size_t count, size_t size) {
    return HeapAlloc(GetProcessHeap(), 8u, (count * size) ? (count * size) : 1u);
}
void* krait_crt_realloc(void* p, size_t bytes) {
    if (!p) {
        return HeapAlloc(GetProcessHeap(), 0u, bytes ? bytes : 1u);
    }
    return HeapReAlloc(GetProcessHeap(), 0u, p, bytes ? bytes : 1u);
}
void krait_crt_free(void* p) {
    if (p) {
        HeapFree(GetProcessHeap(), 0u, p);
    }
}
void* krait_crt_memcpy(void* dst, const void* src, size_t n) {
    era_copy(dst, src, n);
    return dst;
}
void* krait_crt_memmove(void* dst, const void* src, size_t n) {
    volatile uint8_t* d = (volatile uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    size_t i;
    if (d < s) {
        for (i = 0u; i < n; ++i) {
            d[i] = s[i];
        }
    } else if (d > s) {
        for (i = n; i > 0u; --i) {
            d[i - 1u] = s[i - 1u];
        }
    }
    return dst;
}
void* krait_crt_memset(void* dst, int val, size_t n) {
    volatile uint8_t* d = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        d[i] = (uint8_t)val;
    }
    return dst;
}
int krait_crt_memcmp(const void* a, const void* b, size_t n) {
    const uint8_t* x = (const uint8_t*)a;
    const uint8_t* y = (const uint8_t*)b;
    size_t i;
    for (i = 0u; i < n; ++i) {
        if (x[i] != y[i]) {
            return (int)x[i] - (int)y[i];
        }
    }
    return 0;
}
size_t krait_crt_strlen(const char* s) {
    size_t n = 0u;
    if (!s) {
        return 0u;
    }
    while (s[n] != '\0') {
        ++n;
    }
    return n;
}
int krait_crt_strcmp(const char* a, const char* b) {
    while (*a && (*a == *b)) {
        ++a;
        ++b;
    }
    return (int)(uint8_t)*a - (int)(uint8_t)*b;
}
int32_t krait_app_init(void* mod) {
    (void)mod;
    return 0;
}
int32_t krait_app_term(uint32_t flags) {
    (void)flags;
    return 0;
}
uint32_t krait_app_abi_version(void) {
    return 140u;
}
