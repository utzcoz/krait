// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

int _fltused = 0;

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void OutputDebugStringA(const char* msg);

typedef struct CosObj {
    const void* const* vtbl;
    int32_t ref_count;
} CosObj;

static uint64_t g_next_id = 1u;

static uint32_t cos_add_ref(CosObj* self) {
    if (!self) {
        return 0u;
    }
    self->ref_count += 1;
    return (uint32_t)self->ref_count;
}

static uint32_t cos_release(CosObj* self) {
    if (!self) {
        return 0u;
    }
    self->ref_count -= 1;
    if (self->ref_count <= 0) {
        HeapFree(GetProcessHeap(), 0u, self);
        return 0u;
    }
    return (uint32_t)self->ref_count;
}

static int32_t cos_qi(CosObj* self, const void* riid, void** out) {
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    cos_add_ref(self);
    *out = self;
    return 0;
}

static int32_t cos_ok(void) {
    return 0;
}
static uint32_t cos_u32_zero(void) {
    return 0u;
}
static uint64_t cos_u64_zero(void) {
    return 0u;
}

static const void* const g_cos_vtbl[] = {
    (const void*)cos_qi, (const void*)cos_add_ref, (const void*)cos_release, (const void*)cos_ok,
    (const void*)cos_ok, (const void*)cos_ok,      (const void*)cos_ok,
};

static CosObj* cos_alloc(void) {
    CosObj* obj = (CosObj*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(CosObj));
    if (!obj) {
        return (CosObj*)0;
    }
    obj->vtbl = g_cos_vtbl;
    obj->ref_count = 1;
    return obj;
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:console_os] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

/* acp.dll */
int32_t AcpHalCreate(void** out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)(uintptr_t)(g_next_id++);
    return 0;
}
int32_t AcpHalRelease(void* h) {
    (void)h;
    return 0;
}
int32_t AcpHalAllocateShapeContexts(void* h, uint64_t b) {
    (void)h;
    (void)b;
    return 0;
}
int32_t AcpHalReleaseShapeContexts(void* h) {
    (void)h;
    return 0;
}
int32_t AcpHalGetMemoryUsage(uint64_t* u, uint64_t* p) {
    if (u) {
        *u = 0u;
    }
    if (p) {
        *p = 16777216u;
    }
    return 0;
}
int32_t AcpHalCreateXmaContext(uint32_t r, uint32_t c, uint64_t* out) {
    (void)r;
    (void)c;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = g_next_id++;
    return 0;
}
int32_t AcpHalDestroyXmaContext(uint64_t c) {
    (void)c;
    return 0;
}
int32_t AcpHalSubmitXmaPacket(uint64_t c, const uint8_t* d, uint32_t s) {
    (void)c;
    (void)d;
    (void)s;
    return 0;
}
int32_t AcpHalGetXmaPosition(uint64_t c, uint64_t* out) {
    (void)c;
    if (out) {
        *out = 0u;
    }
    return 0;
}
int32_t AcpHalCreateOpusContext(uint32_t r, uint32_t c, uint64_t* out) {
    return AcpHalCreateXmaContext(r, c, out);
}
int32_t AcpHalDestroyOpusContext(uint64_t c) {
    (void)c;
    return 0;
}
int32_t AcpHalDecodeOpusPacket(uint64_t c, const uint8_t* p, uint32_t ps, float* o, uint32_t m, uint32_t* n) {
    (void)c;
    (void)p;
    (void)ps;
    (void)o;
    (void)m;
    if (n) {
        *n = 0u;
    }
    return 0;
}
int32_t AcpHalCreateSrcContext(uint64_t* out) {
    return AcpHalCreateXmaContext(48000u, 1u, out);
}
int32_t AcpHalDestroySrcContext(uint64_t c) {
    (void)c;
    return 0;
}
int32_t AcpHalProcessSrc(uint64_t c, const float* i, uint32_t ni, float* o, uint32_t no) {
    (void)c;
    (void)i;
    (void)ni;
    (void)o;
    (void)no;
    return 0;
}
int32_t AcpHalCreateEqContext(uint64_t* out) {
    return AcpHalCreateXmaContext(48000u, 2u, out);
}
int32_t AcpHalDestroyEqContext(uint64_t c) {
    (void)c;
    return 0;
}
int32_t AcpHalCreateMixerContext(uint64_t* out) {
    return AcpHalCreateXmaContext(48000u, 2u, out);
}
int32_t AcpHalDestroyMixerContext(uint64_t c) {
    (void)c;
    return 0;
}
int32_t AcpHalSetMixerGain(uint64_t c, float g) {
    (void)c;
    (void)g;
    return 0;
}
int32_t AcpHalMixBuffers(uint64_t c, const float* a, const float* b, float* o, uint32_t n) {
    (void)c;
    (void)a;
    (void)b;
    (void)o;
    (void)n;
    return 0;
}
int32_t AcpHalConnectNodes(uint64_t a, uint64_t b) {
    (void)a;
    (void)b;
    return 0;
}
int32_t AcpHalDisconnectNodes(uint64_t a, uint64_t b) {
    (void)a;
    (void)b;
    return 0;
}
int32_t AcpHalSubmitCommands(uint32_t n) {
    (void)n;
    return 0;
}
int32_t AcpHalQueryQueueStatus(uint64_t* s, uint64_t* c) {
    if (s) {
        *s = 0u;
    }
    if (c) {
        *c = 0u;
    }
    return 0;
}
int32_t AcpHalWaitForApuInterrupt(uint32_t ms) {
    (void)ms;
    return 0;
}
int32_t AcpHalGetApuStatus(uint32_t* st) {
    if (st) {
        *st = 1u;
    }
    return 0;
}

/* combase_x.dll */
int32_t CoInitializeEx(void* r, uint32_t f) {
    (void)r;
    (void)f;
    return 0;
}
void CoUninitialize(void) {}
int32_t CoCreateInstance(const void* c, void* o, uint32_t x, const void* i, void** out) {
    (void)c;
    (void)o;
    (void)x;
    (void)i;
    if (out) {
        *out = (void*)0;
    }
    return (int32_t)0x80040111u;
}
int32_t CoCreateInstanceFromApp(const void* c, void* o, uint32_t x, void* r, uint32_t n, void* res) {
    (void)c;
    (void)o;
    (void)x;
    (void)r;
    (void)n;
    (void)res;
    return (int32_t)0x80040111u;
}
int32_t CoGetClassObject(const void* c, uint32_t x, void* s, const void* i, void** out) {
    (void)c;
    (void)x;
    (void)s;
    (void)i;
    if (out) {
        *out = (void*)0;
    }
    return (int32_t)0x80040111u;
}
void* CoTaskMemAlloc(uint64_t n) {
    return HeapAlloc(GetProcessHeap(), 8u, n ? n : 1u);
}
void* CoTaskMemRealloc(void* p, uint64_t n) {
    (void)p;
    return CoTaskMemAlloc(n);
}
void CoTaskMemFree(void* p) {
    if (p) {
        HeapFree(GetProcessHeap(), 0u, p);
    }
}
int32_t CoCreateGuid(uint8_t* out) {
    volatile uint8_t* p = (volatile uint8_t*)out;
    uint32_t i;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    for (i = 0u; i < 16u; ++i) {
        p[i] = 0u;
    }
    *(uint64_t*)out = g_next_id++;
    return 0;
}
int32_t CoCreateFreeThreadedMarshaler(void* o, void** out) {
    (void)o;
    if (out) {
        *out = (void*)0;
    }
    return 0;
}
int32_t CoGetApartmentType(uint32_t* t, uint32_t* q) {
    if (t) {
        *t = 1u;
    }
    if (q) {
        *q = 0u;
    }
    return 0;
}
int32_t CoGetContextToken(uint64_t* t) {
    if (t) {
        *t = 1u;
    }
    return 0;
}
int32_t CoIncrementMTAUsage(void** c) {
    if (c) {
        *c = (void*)(uintptr_t)(g_next_id++);
    }
    return 0;
}
int32_t CoDecrementMTAUsage(void* c) {
    (void)c;
    return 0;
}
int32_t RoInitialize(uint32_t t) {
    (void)t;
    return 0;
}
void RoUninitialize(void) {}
int32_t RoActivateInstance(void* id, void** out) {
    (void)id;
    if (out) {
        *out = (void*)0;
    }
    return (int32_t)0x80040111u;
}
int32_t RoGetActivationFactory(void* id, const void* iid, void** out) {
    (void)id;
    (void)iid;
    if (out) {
        *out = (void*)0;
    }
    return (int32_t)0x80040111u;
}
static uint16_t g_empty_w[1] = {0u};
int32_t WindowsCreateString(const uint16_t* s, uint32_t len, void** out) {
    uint16_t* buf;
    volatile uint16_t* d;
    uint32_t i;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    if (len == 0u || !s) {
        *out = (void*)0;
        return 0;
    }
    buf = (uint16_t*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)(len + 2u) * 2u);
    if (!buf) {
        return (int32_t)0x8007000Eu;
    }
    d = (volatile uint16_t*)buf;
    d[0] = (uint16_t)len;
    for (i = 0u; i < len; ++i) {
        d[i + 1u] = s[i];
    }
    d[len + 1u] = 0u;
    *out = buf;
    return 0;
}
int32_t WindowsCreateStringReference(const uint16_t* s, uint32_t len, void* h, void** out) {
    (void)h;
    return WindowsCreateString(s, len, out);
}
int32_t WindowsDeleteString(void* s) {
    if (s) {
        HeapFree(GetProcessHeap(), 0u, s);
    }
    return 0;
}
int32_t WindowsDuplicateString(void* s, void** out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    if (!s) {
        *out = (void*)0;
        return 0;
    }
    return WindowsCreateString(((const uint16_t*)s) + 1, ((const uint16_t*)s)[0], out);
}
const uint16_t* WindowsGetStringRawBuffer(void* s, uint32_t* len) {
    if (!s) {
        if (len) {
            *len = 0u;
        }
        return g_empty_w;
    }
    if (len) {
        *len = ((const uint16_t*)s)[0];
    }
    return ((const uint16_t*)s) + 1;
}
uint32_t WindowsGetStringLen(void* s) {
    return s ? ((const uint16_t*)s)[0] : 0u;
}
uint8_t WindowsIsStringEmpty(void* s) {
    return WindowsGetStringLen(s) == 0u ? 1u : 0u;
}
int32_t WindowsCompareStringOrdinal(void* a, void* b, int32_t* out) {
    (void)a;
    (void)b;
    if (out) {
        *out = 0;
    }
    return 0;
}
int32_t WindowsConcatString(void* a, void* b, void** out) {
    (void)b;
    return WindowsDuplicateString(a, out);
}
int32_t WindowsSubstring(void* a, uint32_t idx, void** out) {
    (void)idx;
    return WindowsDuplicateString(a, out);
}
int32_t StringFromGUID2(const void* g, uint16_t* buf, int32_t max) {
    (void)g;
    (void)buf;
    (void)max;
    return 0;
}
int32_t CLSIDFromString(const uint16_t* s, void* out) {
    (void)s;
    (void)out;
    return (int32_t)0x80070057u;
}
int32_t IIDFromString(const uint16_t* s, void* out) {
    return CLSIDFromString(s, out);
}

/* toolhelpx.dll */
void* CreateToolhelp32Snapshot(uint32_t f, uint32_t p) {
    (void)f;
    (void)p;
    return (void*)(uintptr_t)(g_next_id++);
}
int32_t Module32First(void* s, void* e) {
    (void)s;
    (void)e;
    return 0;
}
int32_t Module32Next(void* s, void* e) {
    (void)s;
    (void)e;
    return 0;
}
int32_t Module32FirstW(void* s, void* e) {
    (void)s;
    (void)e;
    return 0;
}
int32_t Module32NextW(void* s, void* e) {
    (void)s;
    (void)e;
    return 0;
}
int32_t Thread32First(void* s, void* e) {
    (void)s;
    (void)e;
    return 0;
}
int32_t Thread32Next(void* s, void* e) {
    (void)s;
    (void)e;
    return 0;
}
int32_t Process32First(void* s, void* e) {
    (void)s;
    (void)e;
    return 0;
}
int32_t Process32Next(void* s, void* e) {
    (void)s;
    (void)e;
    return 0;
}
int32_t Heap32ListFirst(void* s, void* e) {
    (void)s;
    (void)e;
    return 0;
}
int32_t Heap32ListNext(void* s, void* e) {
    (void)s;
    (void)e;
    return 0;
}
int32_t Heap32First(void* e, uint32_t p, uint64_t h) {
    (void)e;
    (void)p;
    (void)h;
    return 0;
}
int32_t Heap32Next(void* e) {
    (void)e;
    return 0;
}
int32_t Toolhelp32ReadProcessMemory(uint32_t p, const void* a, void* b, uint64_t s, uint64_t* r) {
    (void)p;
    (void)a;
    (void)b;
    (void)s;
    (void)r;
    return 0;
}

/* dbghelpx.dll */
int32_t SymInitialize(void* p, const char* s, int32_t i) {
    (void)p;
    (void)s;
    (void)i;
    return 1;
}
int32_t SymInitializeW(void* p, const uint16_t* s, int32_t i) {
    (void)p;
    (void)s;
    (void)i;
    return 1;
}
int32_t SymCleanup(void* p) {
    (void)p;
    return 1;
}
uint32_t SymGetOptions(void) {
    return cos_u32_zero();
}
uint32_t SymSetOptions(uint32_t o) {
    return o;
}
int32_t SymFromAddr(void* p, uint64_t a, uint64_t* d, void* s) {
    (void)p;
    (void)a;
    (void)d;
    (void)s;
    return 0;
}
int32_t SymFromAddrW(void* p, uint64_t a, uint64_t* d, void* s) {
    (void)p;
    (void)a;
    (void)d;
    (void)s;
    return 0;
}
int32_t SymFromName(void* p, const char* n, void* s) {
    (void)p;
    (void)n;
    (void)s;
    return 0;
}
int32_t SymGetLineFromAddr64(void* p, uint64_t a, uint32_t* d, void* l) {
    (void)p;
    (void)a;
    (void)d;
    (void)l;
    return 0;
}
int32_t SymGetModuleInfo64(void* p, uint64_t a, void* m) {
    (void)p;
    (void)a;
    (void)m;
    return 0;
}
uint64_t SymGetModuleBase64(void* p, uint64_t a) {
    (void)p;
    (void)a;
    return cos_u64_zero();
}
uint64_t SymLoadModuleEx(void* p, void* f, const char* i, const char* m, uint64_t b, uint32_t s, void* d, uint32_t fl) {
    (void)p;
    (void)f;
    (void)i;
    (void)m;
    (void)s;
    (void)d;
    (void)fl;
    return b;
}
uint64_t SymLoadModuleExW(void* p, void* f, const uint16_t* i, const uint16_t* m, uint64_t b, uint32_t s, void* d,
                          uint32_t fl) {
    (void)p;
    (void)f;
    (void)i;
    (void)m;
    (void)s;
    (void)d;
    (void)fl;
    return b;
}
int32_t SymUnloadModule64(void* p, uint64_t b) {
    (void)p;
    (void)b;
    return 1;
}
int32_t SymRefreshModuleList(void* p) {
    (void)p;
    return 1;
}
int32_t StackWalk64(uint32_t m, void* p, void* t, void* f, void* c, void* r, void* ft, void* mb, void* x) {
    (void)m;
    (void)p;
    (void)t;
    (void)f;
    (void)c;
    (void)r;
    (void)ft;
    (void)mb;
    (void)x;
    return 0;
}
int32_t MiniDumpWriteDump(void* p, uint32_t id, void* f, uint32_t t, void* e, void* u, void* c) {
    (void)p;
    (void)id;
    (void)f;
    (void)t;
    (void)e;
    (void)u;
    (void)c;
    return 1;
}
uint32_t UnDecorateSymbolName(const char* n, char* o, uint32_t m, uint32_t f) {
    (void)n;
    (void)o;
    (void)m;
    (void)f;
    return 0u;
}
void* ImageNtHeader(void* b) {
    (void)b;
    return (void*)0;
}
void* ImageRvaToVa(const void* h, void* b, uint32_t r, void** l) {
    (void)h;
    (void)b;
    (void)r;
    (void)l;
    return (void*)0;
}
void* ImageDirectoryEntryToData(void* b, uint8_t m, uint16_t d, uint32_t* s) {
    (void)b;
    (void)m;
    (void)d;
    (void)s;
    return (void*)0;
}
void* SymFunctionTableAccess64(void* p, uint64_t a) {
    (void)p;
    (void)a;
    return (void*)0;
}
int32_t SymSetSearchPath(void* p, const char* s) {
    (void)p;
    (void)s;
    return 1;
}
int32_t SymGetSearchPath(void* p, char* s, uint32_t m) {
    (void)p;
    (void)s;
    (void)m;
    return 1;
}

/* dxcompiler_xs.dll / dxc_xs.dll */
int32_t DxcCreateInstance(const void* clsid, const void* riid, void** out) {
    (void)clsid;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = cos_alloc();
    return *out ? 0 : (int32_t)0x8007000Eu;
}
int32_t DxcCreateInstance2(void* m, const void* clsid, const void* riid, void** out) {
    (void)m;
    return DxcCreateInstance(clsid, riid, out);
}
int32_t DxcCreateInstanceX(const void* clsid, const void* riid, void** out) {
    return DxcCreateInstance(clsid, riid, out);
}

/* d3d11_x.dll */
int32_t D3D11XCreateDeviceX(void** dev, void** ctx) {
    if (!dev || !ctx) {
        return (int32_t)0x80004003u;
    }
    *dev = cos_alloc();
    *ctx = cos_alloc();
    return (*dev && *ctx) ? 0 : (int32_t)0x8007000Eu;
}
int32_t D3D11XCreateDeviceXAndSwapChain(void** dev, void** ctx, void** sc) {
    int32_t hr = D3D11XCreateDeviceX(dev, ctx);
    if (hr != 0) {
        return hr;
    }
    if (!sc) {
        return (int32_t)0x80004003u;
    }
    *sc = cos_alloc();
    return *sc ? 0 : (int32_t)0x8007000Eu;
}
int32_t D3D11XCreateComputeContextX(void** ctx) {
    if (!ctx) {
        return (int32_t)0x80004003u;
    }
    *ctx = cos_alloc();
    return *ctx ? 0 : (int32_t)0x8007000Eu;
}
int32_t D3D11XCreateFastSemanticsDevice(void** dev, void** ctx) {
    return D3D11XCreateDeviceX(dev, ctx);
}
int32_t D3D11XCreateDmaEngineContext(void** ctx) {
    return D3D11XCreateComputeContextX(ctx);
}
int32_t D3D11XCreateGraphicsContextX(void** ctx) {
    return D3D11XCreateComputeContextX(ctx);
}
int32_t D3D11XCreatePerformanceContextX(void** ctx) {
    return D3D11XCreateComputeContextX(ctx);
}
int32_t D3D11XGetDeviceRemovedReason(void* dev) {
    (void)dev;
    return 0;
}
int32_t D3D11XQueryInterface(CosObj* obj, const void* riid, void** out) {
    return cos_qi(obj, riid, out);
}
uint32_t D3D11XAddRef(CosObj* obj) {
    return cos_add_ref(obj);
}
uint32_t D3D11XRelease(CosObj* obj) {
    return cos_release(obj);
}
