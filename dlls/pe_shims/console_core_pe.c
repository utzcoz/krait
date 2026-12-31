// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

int _fltused = 0;

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, size_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* ptr);
extern void* VirtualAlloc(void* addr, size_t size, uint32_t type, uint32_t protect);
extern int32_t VirtualFree(void* addr, size_t size, uint32_t type);
extern int32_t VirtualProtect(void* addr, size_t size, uint32_t new_prot, uint32_t* old_prot);
extern size_t VirtualQuery(const void* addr, void* mbi, size_t len);
extern int32_t QueryPerformanceCounter(uint64_t* count);
extern int32_t QueryPerformanceFrequency(uint64_t* freq);
extern void Sleep(uint32_t ms);
extern uint64_t GetTickCount64(void);
extern void* CreateEventA(void* sa, int32_t manual, int32_t init, const char* name);
extern int32_t SetEvent(void* h);
extern int32_t ResetEvent(void* h);
extern uint32_t WaitForSingleObject(void* h, uint32_t ms);
extern int32_t CloseHandle(void* h);
extern uint32_t GetCurrentThreadId(void);
extern uint32_t GetCurrentProcessId(void);
extern uint32_t TlsAlloc(void);
extern int32_t TlsFree(uint32_t idx);
extern void* TlsGetValue(uint32_t idx);
extern int32_t TlsSetValue(uint32_t idx, void* val);
extern void OutputDebugStringA(const char* msg);

static uint64_t g_next_obj = 1u;
static uint64_t g_fence_val = 0u;
static uint64_t g_present_count = 0u;
static float g_last_rms = 0.0f;
static void* (*g_xmem_alloc_hook)(size_t, uint64_t) = 0;
static void (*g_xmem_free_hook)(void*, uint64_t) = 0;

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:console-core] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

/* --- kernelx.dll & xmem.dll --- */

uint32_t XSystemGetDeviceType(void) {
    return 1u;
}

static const uint32_t kXMemAllocHeaderMagic = 0x584D454Du; /* 'XMEM' */
static const uint32_t kKraitMemGraphics = 0x10000000u;
static const uint32_t kKraitMemLargePages = 0x20000000u;
static const uint32_t kKraitPageGpuMask = 0x0000C000u;

typedef struct KraitPeSystemInfo {
    uint32_t processor_count;
    uint32_t physical_core_count;
    uint32_t page_size;
    uint32_t allocation_granularity;
    uint64_t gpu_optimal_bytes;
    uint64_t standard_bytes;
} KraitPeSystemInfo;
_Static_assert(sizeof(KraitPeSystemInfo) == 32u, "KraitSystemInfo ABI size");

typedef struct KraitPeUmaQueryParams {
    uint32_t abi_version;
    uint32_t out_found;
    uint64_t query_va;
    uint64_t out_base_va;
    uint64_t out_size;
    uint32_t out_flags;
    uint32_t out_page_size_bytes;
    uint32_t out_win_protect;
    int32_t out_status;
} KraitPeUmaQueryParams;
_Static_assert(sizeof(KraitPeUmaQueryParams) == 48u, "krait_uma_query_params ABI size");

typedef struct KraitPeRuntimeStatsSnapshot {
    uint64_t frames_presented;
    double frame_time_p50_ms;
    double frame_time_p99_ms;
    uint64_t shader_cache_hits;
    uint64_t shader_cache_misses;
    double hlsl_compile_ms;
    double spirv_compile_ms;
    uint64_t uma_upload_bytes;
    uint64_t uma_readback_bytes;
    uint64_t uma_fault_count;
    uint64_t dstorage_bytes_read;
    uint64_t validation_error_count;
} KraitPeRuntimeStatsSnapshot;
_Static_assert(sizeof(KraitPeRuntimeStatsSnapshot) == 96u, "KraitRuntimeStatsSnapshot ABI size");

static void cc_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

void* XMemVirtualAlloc(void* addr, size_t size, uint32_t type, uint32_t protect) {
    return VirtualAlloc(addr, size, type & ~(kKraitMemGraphics | kKraitMemLargePages), protect & ~kKraitPageGpuMask);
}

int32_t XMemVirtualFree(void* addr, size_t size, uint32_t type) {
    return VirtualFree(addr, size, type);
}

int32_t XMemVirtualProtect(void* addr, size_t size, uint32_t new_prot, uint32_t* old_prot) {
    return VirtualProtect(addr, size, new_prot & ~kKraitPageGpuMask, old_prot);
}

int32_t XMemVirtualQuery(const void* addr, void* out_params) {
    uint8_t mbi[48];
    KraitPeUmaQueryParams* q = (KraitPeUmaQueryParams*)out_params;
    uint64_t base_va = 0u;
    uint64_t region_sz = 0u;
    uint32_t state = 0u;
    uint32_t protect = 0u;
    size_t got;
    size_t i;
    if (!q) {
        return (int32_t)0x80070057u;
    }
    cc_zero(q, sizeof(*q));
    q->abi_version = 1u;
    q->query_va = (uint64_t)(uintptr_t)addr;
    got = VirtualQuery(addr, mbi, sizeof(mbi));
    if (got == 0u) {
        q->out_found = 0u;
        q->out_status = (int32_t)0x80070057u;
        return (int32_t)0x80070057u;
    }
    for (i = 0u; i < 8u; ++i) {
        base_va |= ((uint64_t)mbi[i]) << (i * 8u);
        region_sz |= ((uint64_t)mbi[24u + i]) << (i * 8u);
    }
    for (i = 0u; i < 4u; ++i) {
        state |= ((uint32_t)mbi[32u + i]) << (i * 8u);
        protect |= ((uint32_t)mbi[36u + i]) << (i * 8u);
    }
    q->out_found = (state != 0x10000u /* MEM_FREE */) ? 1u : 0u;
    q->out_base_va = base_va;
    q->out_size = region_sz;
    q->out_flags = 0u;
    q->out_page_size_bytes = 4096u;
    q->out_win_protect = protect;
    q->out_status = 0;
    return 0;
}

void* KraitVirtualAlloc(void* addr, size_t size, uint32_t type, uint32_t protect) {
    return XMemVirtualAlloc(addr, size, type, protect);
}

int32_t KraitVirtualFree(void* addr, size_t size, uint32_t type) {
    return VirtualFree(addr, size, type);
}

void* XMemAllocDefault(size_t size, uint64_t attrs) {
    uint64_t* hdr;
    (void)attrs;
    if (size > ((size_t)-1) - 16u) {
        return 0;
    }
    hdr = (uint64_t*)HeapAlloc(GetProcessHeap(), 8u, size + 16u);
    if (!hdr) {
        return 0;
    }
    hdr[0] = (uint64_t)size;
    hdr[1] = (uint64_t)kXMemAllocHeaderMagic;
    return (void*)(hdr + 2);
}

void XMemFreeDefault(void* ptr, uint64_t attrs) {
    uint64_t* hdr;
    (void)attrs;
    if (!ptr) {
        return;
    }
    hdr = ((uint64_t*)ptr) - 2;
    if (hdr[1] == (uint64_t)kXMemAllocHeaderMagic) {
        hdr[1] = 0u;
        HeapFree(GetProcessHeap(), 0u, hdr);
    }
}

void* XMemAlloc(size_t size, uint64_t attrs) {
    if (g_xmem_alloc_hook) {
        return g_xmem_alloc_hook(size, attrs);
    }
    return XMemAllocDefault(size, attrs);
}

void XMemFree(void* ptr, uint64_t attrs) {
    if (g_xmem_free_hook) {
        g_xmem_free_hook(ptr, attrs);
        return;
    }
    XMemFreeDefault(ptr, attrs);
}

void XMemSetAllocationHooks(void* (*alloc_fn)(size_t, uint64_t), void (*free_fn)(void*, uint64_t)) {
    g_xmem_alloc_hook = alloc_fn;
    g_xmem_free_hook = free_fn;
}

size_t XMemGetAllocationSize(const void* ptr) {
    const uint64_t* hdr;
    if (!ptr || g_xmem_alloc_hook) {
        return 0u;
    }
    hdr = ((const uint64_t*)ptr) - 2;
    if (hdr[1] != (uint64_t)kXMemAllocHeaderMagic) {
        return 0u;
    }
    return (size_t)hdr[0];
}

uint64_t KraitSetThreadAffinityMask(uint64_t mask) {
    return mask;
}

uint32_t KraitSetThreadIdealProcessor(uint32_t proc) {
    return proc;
}

int32_t KraitGetSystemInfo(void* info) {
    KraitPeSystemInfo* si = (KraitPeSystemInfo*)info;
    if (!si) {
        return (int32_t)0x80070057u;
    }
    cc_zero(si, sizeof(*si));
    si->processor_count = 14u;
    si->physical_core_count = 7u;
    si->page_size = 4096u;
    si->allocation_granularity = 65536u;
    si->gpu_optimal_bytes = 10737418240ULL;
    si->standard_bytes = 6442450944ULL;
    return 0;
}

int32_t KraitGetLogicalProcessorInformationEx(uint32_t rel, void* buf, uint32_t* len) {
    (void)rel;
    (void)buf;
    if (len) {
        *len = 0u;
    }
    return 0;
}

int32_t KraitWaitOnAddress(const volatile void* addr, const void* cmp, size_t size, uint32_t ms) {
    (void)addr;
    (void)cmp;
    (void)size;
    if (ms > 0u) {
        Sleep(1u);
    }
    return 1;
}

void KraitWakeByAddressSingle(void* addr) {
    (void)addr;
}

void KraitWakeByAddressAll(void* addr) {
    (void)addr;
}

void* KraitConvertThreadToFiber(void* param) {
    return param ? param : (void*)(uintptr_t)1u;
}

void* KraitCreateFiber(size_t stack, void* fn, void* param) {
    (void)stack;
    (void)fn;
    return param ? param : (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
}

void KraitSwitchToFiber(void* fiber) {
    (void)fiber;
}

void KraitDeleteFiber(void* fiber) {
    (void)fiber;
}

void* KraitGetFiberData(void) {
    return 0;
}

int32_t KraitResolveGamePath(const char* in_path, char* out_path, size_t out_cap) {
    size_t i = 0u;
    if (!in_path || !out_path || out_cap == 0u) {
        return (int32_t)0x80070057u;
    }
    while (in_path[i] != '\0' && i + 1u < out_cap) {
        out_path[i] = in_path[i];
        ++i;
    }
    out_path[i] = '\0';
    return 0;
}

int32_t KraitQueryPerformanceCounter(uint64_t* count) {
    return QueryPerformanceCounter(count);
}

int32_t KraitQueryPerformanceFrequency(uint64_t* freq) {
    return QueryPerformanceFrequency(freq);
}

void KraitSleep(uint32_t ms) {
    Sleep(ms);
}

void* KraitCreateEvent(void* sa, int32_t manual, int32_t init, const char* name) {
    return CreateEventA(sa, manual, init, name);
}

int32_t KraitSetEvent(void* h) {
    return SetEvent(h);
}

int32_t KraitResetEvent(void* h) {
    return ResetEvent(h);
}

uint32_t KraitWaitForSingleObject(void* h, uint32_t ms) {
    return WaitForSingleObject(h, ms);
}

int32_t KraitCloseHandle(void* h) {
    return CloseHandle(h);
}

uint32_t KraitTlsAlloc(void) {
    return TlsAlloc();
}

int32_t KraitTlsFree(uint32_t idx) {
    return TlsFree(idx);
}

void* KraitTlsGetValue(uint32_t idx) {
    return TlsGetValue(idx);
}

int32_t KraitTlsSetValue(uint32_t idx, void* val) {
    return TlsSetValue(idx, val);
}

uint64_t KraitGetTickCount64(void) {
    return GetTickCount64();
}

uint32_t KraitGetCurrentThreadId(void) {
    return GetCurrentThreadId();
}

uint32_t KraitGetCurrentProcessId(void) {
    return GetCurrentProcessId();
}

int32_t KraitTestReport(uint64_t signature) {
    (void)signature;
    return 0;
}

uint32_t KraitOrdinal42(void) {
    return 0x4B524149u; /* 'KRAI' */
}

/* --- d3d12_xs.dll & d3d12_x.dll --- */

int32_t D3D12XboxCreateDevice(uint32_t gpu_index, uint32_t device_type, void** out_dev) {
    (void)gpu_index;
    (void)device_type;
    if (!out_dev) {
        return (int32_t)0x80070057u;
    }
    *out_dev = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    return 0;
}

int32_t D3D12XQueryInterface(void* obj, const void* riid, void** out) {
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = obj;
    return obj ? 0 : (int32_t)0x80004002u;
}

uint32_t D3D12XAddRef(void* obj) {
    (void)obj;
    return 1u;
}

uint32_t D3D12XRelease(void* obj) {
    (void)obj;
    return 0u;
}

int32_t D3D12XGetCaps(void* dev, void* out_caps) {
    (void)dev;
    (void)out_caps;
    return 0;
}

int32_t D3D12XConfigureVirtualMemory(void* dev, const void* cfg) {
    (void)dev;
    (void)cfg;
    return 0;
}

int32_t D3D12XCreatePlacedResource(void* dev, const void* desc, uint64_t va, void** out) {
    (void)dev;
    (void)desc;
    (void)va;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}

int32_t D3D12XCreateCommandQueue(void* dev, void** out) {
    (void)dev;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}

int32_t D3D12XCreateCommandList(void* dev, void** out) {
    (void)dev;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}

int32_t D3D12XCreateFence(void* dev, uint64_t init, void** out) {
    (void)dev;
    g_fence_val = init;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}

int32_t D3D12XCreateComputePipelineStateSpirv(void* dev, const uint32_t* spv, uint64_t word_count,
                                              const char* entry_point, uint32_t storage_buffer_bindings,
                                              uint32_t push_constant_bytes, void** out) {
    (void)dev;
    (void)spv;
    (void)word_count;
    (void)entry_point;
    (void)storage_buffer_bindings;
    (void)push_constant_bytes;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}

int32_t D3D12XCreateGraphicsPipelineStateSpirv(void* dev, const uint32_t* vs_words, uint64_t vs_word_count,
                                               const uint32_t* fs_words, uint64_t fs_word_count,
                                               const char* entry_point, uint32_t color_xg_format,
                                               uint32_t push_constant_bytes, void** out) {
    (void)dev;
    (void)vs_words;
    (void)vs_word_count;
    (void)fs_words;
    (void)fs_word_count;
    (void)entry_point;
    (void)color_xg_format;
    (void)push_constant_bytes;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}

int32_t D3D12XSetPipelineState(void* cl, void* pso) {
    (void)cl;
    (void)pso;
    return 0;
}

int32_t D3D12XSetComputeRoot32BitConstants(void* cl, uint32_t root, uint32_t cnt, const void* data, uint32_t off) {
    (void)cl;
    (void)root;
    (void)cnt;
    (void)data;
    (void)off;
    return 0;
}

int32_t D3D12XSetGraphicsRoot32BitConstants(void* cl, uint32_t root, uint32_t cnt, const void* data, uint32_t off) {
    (void)cl;
    (void)root;
    (void)cnt;
    (void)data;
    (void)off;
    return 0;
}

int32_t D3D12XSetComputeRootBufferView(void* cl, uint32_t root, uint64_t va) {
    (void)cl;
    (void)root;
    (void)va;
    return 0;
}

int32_t D3D12XSetGraphicsRootBufferView(void* cl, uint32_t root, uint64_t va) {
    (void)cl;
    (void)root;
    (void)va;
    return 0;
}

int32_t D3D12XDispatch(void* cl, uint32_t x, uint32_t y, uint32_t z) {
    (void)cl;
    (void)x;
    (void)y;
    (void)z;
    return 0;
}

int32_t D3D12XDrawInstanced(void* cl, uint32_t vc, uint32_t ic, uint32_t sv, uint32_t si) {
    (void)cl;
    (void)vc;
    (void)ic;
    (void)sv;
    (void)si;
    return 0;
}

int32_t D3D12XResetCommandList(void* cl) {
    (void)cl;
    return 0;
}

int32_t D3D12XCloseCommandList(void* cl) {
    (void)cl;
    return 0;
}

int32_t D3D12XClearRenderTarget(void* cl, void* rtv, const float* rgba) {
    (void)cl;
    (void)rtv;
    (void)rgba;
    return 0;
}

int32_t D3D12XUploadTiledTexture(void* cl, void* dst, const void* src, size_t n) {
    (void)cl;
    (void)dst;
    (void)src;
    (void)n;
    return 0;
}

int32_t D3D12XWriteBufferImmediate(void* cl, uint64_t va, uint32_t val) {
    (void)cl;
    (void)va;
    (void)val;
    return 0;
}

int32_t D3D12XCopyBuffer(void* cl, void* dst, uint64_t doff, void* src, uint64_t soff, uint64_t size) {
    (void)cl;
    (void)dst;
    (void)doff;
    (void)src;
    (void)soff;
    (void)size;
    return 0;
}

int32_t D3D12XFlushCpuCache(const void* addr, size_t size) {
    (void)addr;
    (void)size;
    return 0;
}

int32_t D3D12XInsertWaitUntilIdle(void* cl) {
    (void)cl;
    return 0;
}

int32_t D3D12XKickOff(void* queue) {
    (void)queue;
    return 0;
}

int32_t D3D12XSuspend(void* dev) {
    (void)dev;
    return 0;
}

int32_t D3D12XResume(void* dev) {
    (void)dev;
    return 0;
}

int32_t D3D12XExecuteCommandLists(void* queue, uint32_t cnt, void* const* lists) {
    (void)queue;
    (void)cnt;
    (void)lists;
    return 0;
}

int32_t D3D12XSignalFence(void* queue, void* fence, uint64_t val) {
    (void)queue;
    (void)fence;
    g_fence_val = val;
    return 0;
}

uint64_t D3D12XGetFenceCompletedValue(void* fence) {
    (void)fence;
    return g_fence_val;
}

int32_t D3D12XWaitForFence(void* fence, uint64_t val, uint32_t ms) {
    (void)fence;
    (void)val;
    (void)ms;
    return 0;
}

int32_t D3D12XRegisterFrameEvents(void* queue, uint64_t target_hz) {
    (void)queue;
    (void)target_hz;
    return 0;
}

int32_t D3D12XWaitFrameEvent(void* queue, uint32_t event_type, uint64_t* out_frame_index, uint64_t* out_timestamp_ns) {
    (void)queue;
    (void)event_type;
    if (out_frame_index) {
        *out_frame_index = g_present_count;
    }
    if (out_timestamp_ns) {
        *out_timestamp_ns = GetTickCount64() * 1000000ULL;
    }
    return 0;
}

int32_t D3D12XPresentX(void* queue, void* res, uint32_t flags) {
    (void)queue;
    (void)res;
    (void)flags;
    __atomic_add_fetch(&g_present_count, 1u, __ATOMIC_ACQ_REL);
    return 0;
}

int32_t D3D12XGetRuntimeStats(void* out_stats) {
    KraitPeRuntimeStatsSnapshot* snap = (KraitPeRuntimeStatsSnapshot*)out_stats;
    if (!snap) {
        return (int32_t)0x80070057u;
    }
    cc_zero(snap, sizeof(*snap));
    snap->frames_presented = __atomic_load_n(&g_present_count, __ATOMIC_ACQUIRE);
    return 0;
}

/* --- xg_xs.dll & xg_x.dll --- */

int32_t XGGetFormatInfo(uint32_t fmt, void* out_info) {
    (void)fmt;
    (void)out_info;
    return 0;
}

int32_t XGCreateTexture1DComputer(const void* desc, void** out) {
    (void)desc;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}

int32_t XGComputeTexture1DLayout(const void* desc, void* out_layout) {
    (void)desc;
    (void)out_layout;
    return 0;
}

int32_t XGCreateTexture2DComputer(const void* desc, uint32_t device_type, void** out) {
    (void)desc;
    (void)device_type;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}

void XGReleaseTextureComputer(void* obj) {
    (void)obj;
}

uint32_t XGSuggestSwizzleMode(const void* desc) {
    (void)desc;
    return 0u;
}

int32_t XGComputeTexture2DLayout(const void* desc, void* out_layout) {
    (void)desc;
    (void)out_layout;
    return 0;
}

int32_t XGCopyTexture2DLinearToTiled(void* obj, void* dst, const void* src) {
    (void)obj;
    (void)dst;
    (void)src;
    return 0;
}

int32_t XGCopyTexture2DTiledToLinear(void* obj, void* dst, const void* src) {
    (void)obj;
    (void)dst;
    (void)src;
    return 0;
}

int32_t XGCreateTexture3DComputer(const void* desc, uint32_t device_type, void** out) {
    (void)desc;
    (void)device_type;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}

int32_t XGComputeTexture3DLayout(const void* desc, void* out_layout) {
    (void)desc;
    (void)out_layout;
    return 0;
}

int32_t XGCopyTexture3DLinearToTiled(void* obj, void* dst, const void* src) {
    (void)obj;
    (void)dst;
    (void)src;
    return 0;
}

int32_t XGCopyTexture3DTiledToLinear(void* obj, void* dst, const void* src) {
    (void)obj;
    (void)dst;
    (void)src;
    return 0;
}

uint64_t XGComputeCmaskSize(const void* desc) {
    (void)desc;
    return 0u;
}

uint64_t XGComputeHtileSize(const void* desc) {
    (void)desc;
    return 0u;
}

uint64_t XGComputeFmaskSize(const void* desc) {
    (void)desc;
    return 0u;
}

/* --- xaudio2_x.dll (including Spatial Audio 7.1.4 & 3D objects) --- */

typedef struct KraitXa2Obj {
    const void* const* vtbl;
    int32_t ref_count;
} KraitXa2Obj;

typedef struct KraitXa2VoiceObj {
    const void* const* vtbl;
    uint32_t kind;
    float volume;
} KraitXa2VoiceObj;

static const void* const g_xa2_voice_vtbl[32];

static int32_t xa2_ok(void) {
    return 0;
}

static void xa2_void(void) {}

static void xa2_voice_destroy(KraitXa2VoiceObj* self) {
    if (self && self->vtbl == g_xa2_voice_vtbl) {
        self->vtbl = 0;
        HeapFree(GetProcessHeap(), 0u, self);
    }
}

static void xa2_voice_set_vol(KraitXa2VoiceObj* self, float vol, uint32_t op_set) {
    (void)op_set;
    if (self) {
        self->volume = vol;
        g_last_rms = vol;
    }
}

static void xa2_voice_get_vol(KraitXa2VoiceObj* self, float* vol) {
    if (vol) {
        *vol = self ? self->volume : 0.0f;
    }
}

static const void* const g_xa2_voice_vtbl[32] = {
    (const void*)xa2_void,
    (const void*)xa2_void,
    (const void*)xa2_void,
    (const void*)xa2_void,
    (const void*)xa2_ok,
    (const void*)xa2_void,
    (const void*)xa2_ok,
    (const void*)xa2_void,
    (const void*)xa2_void,
    (const void*)xa2_void,
    (const void*)xa2_void,
    (const void*)xa2_void,
    (const void*)xa2_voice_set_vol,
    (const void*)xa2_voice_get_vol,
    (const void*)xa2_ok,
    (const void*)xa2_void,
    (const void*)xa2_voice_destroy,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
};

static KraitXa2VoiceObj* xa2_alloc_voice(uint32_t kind) {
    KraitXa2VoiceObj* v = (KraitXa2VoiceObj*)HeapAlloc(GetProcessHeap(), 8u, sizeof(KraitXa2VoiceObj));
    if (!v) {
        return 0;
    }
    v->vtbl = g_xa2_voice_vtbl;
    v->kind = kind;
    v->volume = 1.0f;
    return v;
}

static uint32_t xa2_add_ref(KraitXa2Obj* self) {
    if (!self) {
        return 0u;
    }
    return (uint32_t)__atomic_add_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
}

static uint32_t xa2_release(KraitXa2Obj* self) {
    int32_t rem;
    if (!self) {
        return 0u;
    }
    rem = __atomic_sub_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
    if (rem <= 0) {
        self->vtbl = 0;
        HeapFree(GetProcessHeap(), 0u, self);
        return 0u;
    }
    return (uint32_t)rem;
}

static int32_t xa2_qi(KraitXa2Obj* self, const void* riid, void** out) {
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 0;
    if (!self) {
        return (int32_t)0x80004003u;
    }
    xa2_add_ref(self);
    *out = self;
    return 0;
}

static int32_t xa2_create_src_voice(KraitXa2Obj* self, void** out, const void* fmt, uint32_t flags, float max_ratio,
                                    void* cb, const void* sends, const void* fx) {
    (void)self;
    (void)fmt;
    (void)flags;
    (void)max_ratio;
    (void)cb;
    (void)sends;
    (void)fx;
    if (!out) {
        return (int32_t)0x80070057u;
    }
    *out = xa2_alloc_voice(1u);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

static int32_t xa2_create_submix_voice(KraitXa2Obj* self, void** out, uint32_t ch, uint32_t sr, uint32_t flags,
                                       uint32_t stage, const void* sends, const void* fx) {
    (void)self;
    (void)ch;
    (void)sr;
    (void)flags;
    (void)stage;
    (void)sends;
    (void)fx;
    if (!out) {
        return (int32_t)0x80070057u;
    }
    *out = xa2_alloc_voice(2u);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

static int32_t xa2_create_master_voice(KraitXa2Obj* self, void** out, uint32_t ch, uint32_t sr, uint32_t flags,
                                       const void* dev_id, const void* fx, uint32_t cat) {
    (void)self;
    (void)ch;
    (void)sr;
    (void)flags;
    (void)dev_id;
    (void)fx;
    (void)cat;
    if (!out) {
        return (int32_t)0x80070057u;
    }
    *out = xa2_alloc_voice(3u);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

static void xa2_get_perf_data(KraitXa2Obj* self, void* perf) {
    (void)self;
    if (perf) {
        cc_zero(perf, 64u);
    }
}

static const void* const g_xa2_vtbl[16] = {
    (const void*)xa2_qi,
    (const void*)xa2_add_ref,
    (const void*)xa2_release,
    (const void*)xa2_ok,
    (const void*)xa2_void,
    (const void*)xa2_create_src_voice,
    (const void*)xa2_create_submix_voice,
    (const void*)xa2_create_master_voice,
    (const void*)xa2_ok,
    (const void*)xa2_void,
    (const void*)xa2_ok,
    (const void*)xa2_get_perf_data,
    (const void*)xa2_void,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
    (const void*)xa2_ok,
};

int32_t XAudio2Create(void** out, uint32_t flags, uint32_t proc) {
    KraitXa2Obj* obj;
    (void)flags;
    (void)proc;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 0;
    obj = (KraitXa2Obj*)HeapAlloc(GetProcessHeap(), 8u, sizeof(KraitXa2Obj));
    if (!obj) {
        return (int32_t)0x8007000Eu;
    }
    obj->vtbl = g_xa2_vtbl;
    obj->ref_count = 1;
    *out = obj;
    return 0;
}

void XAudio2Release(void* eng) {
    KraitXa2Obj* obj = (KraitXa2Obj*)eng;
    if (obj && obj->vtbl == g_xa2_vtbl) {
        xa2_release(obj);
    }
}

int32_t XAudio2CreateMasteringVoice(void* eng, uint32_t ch, uint32_t sr, void** out) {
    return xa2_create_master_voice((KraitXa2Obj*)eng, out, ch, sr, 0u, 0, 0, 0u);
}

int32_t XAudio2CreateSubmixVoice(void* eng, uint32_t ch, uint32_t sr, void** out) {
    return xa2_create_submix_voice((KraitXa2Obj*)eng, out, ch, sr, 0u, 0u, 0, 0);
}

int32_t XAudio2CreateSourceVoice(void* eng, const void* fmt, const uint8_t* extradata, uint32_t extradata_size,
                                 void** out) {
    (void)extradata;
    (void)extradata_size;
    return xa2_create_src_voice((KraitXa2Obj*)eng, out, fmt, 0u, 2.0f, 0, 0, 0);
}

void XAudio2DestroyVoice(void* v) {
    xa2_voice_destroy((KraitXa2VoiceObj*)v);
}

int32_t XAudio2SubmitSourceBuffer(void* v, const void* buf) {
    (void)v;
    (void)buf;
    return 0;
}

int32_t XAudio2SubmitSourceBufferAsync(void* v, const void* buf, void* cb) {
    (void)v;
    (void)buf;
    (void)cb;
    return 0;
}

int32_t XAudio2FlushAsyncDecode(void* v) {
    (void)v;
    return 0;
}

int32_t XAudio2SetOutputVoice(void* v, void* dst) {
    (void)v;
    (void)dst;
    return 0;
}

int32_t XAudio2SetEffectChain(void* v, uint32_t cnt, const void* fx) {
    (void)v;
    (void)cnt;
    (void)fx;
    return 0;
}

int32_t XAudio2GetLastVolumeMeterRms(void* v, float* out_left_rms, float* out_right_rms) {
    (void)v;
    if (out_left_rms) {
        *out_left_rms = g_last_rms;
    }
    if (out_right_rms) {
        *out_right_rms = g_last_rms;
    }
    return 0;
}

int32_t XAudio2StartVoice(void* v) {
    (void)v;
    return 0;
}

int32_t XAudio2StopVoice(void* v) {
    (void)v;
    return 0;
}

int32_t XAudio2SetVoiceVolume(void* v, float vol) {
    (void)v;
    g_last_rms = vol;
    return 0;
}

uint64_t XAudio2RenderFrames(void* eng, float* out, uint64_t max_frames) {
    uint64_t i;
    uint64_t n = max_frames;
    (void)eng;
    if (!out || n == 0u) {
        return 0u;
    }
    if (n > ((uint64_t)-1) / 2u) {
        n = ((uint64_t)-1) / 2u;
    }
    for (i = 0u; i < n * 2u; ++i) {
        out[i] = 0.0f;
    }
    return n;
}

int32_t X3DAudioInitialize(uint32_t mask, float speed, void** out) {
    (void)mask;
    (void)speed;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}

void X3DAudioRelease(void* h) {
    (void)h;
}

int32_t X3DAudioCalculate(void* h, const void* listener, const void* emitter, uint32_t flags, void* dsp) {
    (void)h;
    (void)listener;
    (void)emitter;
    (void)flags;
    (void)dsp;
    return 0;
}

int32_t KraitSpatialAudioClientCreate(void** out_client) {
    if (!out_client) {
        return (int32_t)0x80070057u;
    }
    *out_client = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    return 0;
}

void KraitSpatialAudioClientRelease(void* client) {
    (void)client;
}

int32_t KraitSpatialAudioGetMaxDynamicObjectCount(void* client, uint32_t* out_max) {
    (void)client;
    if (!out_max) {
        return (int32_t)0x80070057u;
    }
    *out_max = 128u;
    return 0;
}

int32_t KraitSpatialAudioIsFormatSupported(void* client, const void* format) {
    (void)client;
    if (!format) {
        return (int32_t)0x80070057u;
    }
    return 0;
}

int32_t KraitSpatialAudioGetNativeStaticMask(void* client, uint32_t* out_mask) {
    (void)client;
    if (!out_mask) {
        return (int32_t)0x80070057u;
    }
    *out_mask = 0x00001FFEu;
    return 0;
}

int32_t KraitSpatialAudioActivateStream(void* client, uint32_t sr, uint32_t max_objs, uint32_t static_mask,
                                        void** out_stream) {
    (void)client;
    (void)sr;
    (void)max_objs;
    (void)static_mask;
    if (!out_stream) {
        return (int32_t)0x80070057u;
    }
    *out_stream = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    return 0;
}

void KraitSpatialAudioStreamRelease(void* stream) {
    (void)stream;
}

int32_t KraitSpatialAudioStreamStart(void* stream) {
    (void)stream;
    return 0;
}

int32_t KraitSpatialAudioStreamStop(void* stream) {
    (void)stream;
    return 0;
}

int32_t KraitSpatialAudioStreamBeginUpdatingObjects(void* stream, uint32_t* out_avail, uint32_t* out_frames) {
    (void)stream;
    if (out_avail) {
        *out_avail = 128u;
    }
    if (out_frames) {
        *out_frames = 480u;
    }
    return 0;
}

int32_t KraitSpatialAudioStreamEndUpdatingObjects(void* stream) {
    (void)stream;
    return 0;
}

int32_t KraitSpatialAudioActivateObject(void* stream, uint32_t type_mask, void** out_obj) {
    (void)stream;
    (void)type_mask;
    if (!out_obj) {
        return (int32_t)0x80070057u;
    }
    *out_obj = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_obj, 1u, __ATOMIC_ACQ_REL));
    return 0;
}

void KraitSpatialAudioObjectRelease(void* obj) {
    (void)obj;
}

int32_t KraitSpatialAudioObjectSetPosition(void* obj, float x, float y, float z) {
    (void)obj;
    (void)x;
    (void)y;
    (void)z;
    return 0;
}

int32_t KraitSpatialAudioObjectSetVolume(void* obj, float vol) {
    (void)obj;
    (void)vol;
    return 0;
}

int32_t KraitSpatialAudioObjectSetEndOfStream(void* obj, uint32_t frames) {
    (void)obj;
    (void)frames;
    return 0;
}

int32_t KraitSpatialAudioObjectGetBuffer(void* obj, float** out_buf, uint32_t* out_len) {
    (void)obj;
    if (out_buf) {
        *out_buf = 0;
    }
    if (out_len) {
        *out_len = 0u;
    }
    return 0;
}

uint64_t KraitSpatialAudioStreamRenderStereo(void* stream, float* out_stereo, uint64_t max_frames) {
    uint64_t i;
    uint64_t n = max_frames;
    (void)stream;
    if (!out_stereo || n == 0u) {
        return 0u;
    }
    if (n > ((uint64_t)-1) / 2u) {
        n = ((uint64_t)-1) / 2u;
    }
    for (i = 0u; i < n * 2u; ++i) {
        out_stereo[i] = 0.0f;
    }
    return n;
}
