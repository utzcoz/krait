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

void* XMemVirtualAlloc(void* addr, size_t size, uint32_t type, uint32_t protect) {
    return VirtualAlloc(addr, size, type, protect);
}

int32_t XMemVirtualFree(void* addr, size_t size, uint32_t type) {
    return VirtualFree(addr, size, type);
}

int32_t XMemVirtualProtect(void* addr, size_t size, uint32_t new_prot, uint32_t* old_prot) {
    return VirtualProtect(addr, size, new_prot, old_prot);
}

size_t XMemVirtualQuery(const void* addr, void* mbi, size_t len) {
    return VirtualQuery(addr, mbi, len);
}

void* KraitVirtualAlloc(void* addr, size_t size, uint32_t type, uint32_t protect) {
    return VirtualAlloc(addr, size, type, protect);
}

int32_t KraitVirtualFree(void* addr, size_t size, uint32_t type) {
    return VirtualFree(addr, size, type);
}

void* XMemAllocDefault(size_t size, uint64_t attrs) {
    size_t* hdr;
    (void)attrs;
    hdr = (size_t*)HeapAlloc(GetProcessHeap(), 8u, size + sizeof(size_t));
    if (!hdr) {
        return 0;
    }
    hdr[0] = size;
    return (void*)(hdr + 1);
}

void XMemFreeDefault(void* ptr, uint64_t attrs) {
    size_t* hdr;
    (void)attrs;
    if (!ptr) {
        return;
    }
    hdr = ((size_t*)ptr) - 1;
    HeapFree(GetProcessHeap(), 0u, hdr);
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
    const size_t* hdr;
    if (!ptr) {
        return 0u;
    }
    hdr = ((const size_t*)ptr) - 1;
    return hdr[0];
}

uint64_t KraitSetThreadAffinityMask(void* thread, uint64_t mask) {
    (void)thread;
    return mask;
}

uint32_t KraitSetThreadIdealProcessor(void* thread, uint32_t proc) {
    (void)thread;
    return proc;
}

void KraitGetSystemInfo(void* info) {
    (void)info;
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
    return param ? param : (void*)(uintptr_t)(g_next_obj++);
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

int32_t KraitTestReport(const char* name, int32_t code) {
    (void)name;
    return code;
}

int32_t KraitOrdinal42(void) {
    return 42;
}

/* --- d3d12_xs.dll & d3d12_x.dll --- */

int32_t D3D12XboxCreateDevice(void* desc, void** out_dev) {
    (void)desc;
    if (!out_dev) {
        return (int32_t)0x80070057u;
    }
    *out_dev = (void*)(uintptr_t)(g_next_obj++);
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
        *out = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

int32_t D3D12XCreateCommandQueue(void* dev, const void* desc, void** out) {
    (void)dev;
    (void)desc;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

int32_t D3D12XCreateCommandList(void* dev, uint32_t ty, void** out) {
    (void)dev;
    (void)ty;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

int32_t D3D12XCreateFence(void* dev, uint64_t init, void** out) {
    (void)dev;
    g_fence_val = init;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

int32_t D3D12XCreateComputePipelineStateSpirv(void* dev, const void* spv, size_t n, void** out) {
    (void)dev;
    (void)spv;
    (void)n;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

int32_t D3D12XCreateGraphicsPipelineStateSpirv(void* dev, const void* desc, void** out) {
    (void)dev;
    (void)desc;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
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

int32_t D3D12XRegisterFrameEvents(void* queue, void** out_tok) {
    (void)queue;
    if (out_tok) {
        *out_tok = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

int32_t D3D12XWaitFrameEvent(void* tok, uint32_t ms) {
    (void)tok;
    (void)ms;
    return 0;
}

int32_t D3D12XPresentX(void* queue, void* res, uint32_t flags) {
    (void)queue;
    (void)res;
    (void)flags;
    g_present_count += 1u;
    return 0;
}

int32_t D3D12XGetRuntimeStats(void* dev, uint64_t* out_present_count) {
    (void)dev;
    if (out_present_count) {
        *out_present_count = g_present_count;
    }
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
        *out = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

int32_t XGComputeTexture1DLayout(const void* desc, void* out_layout) {
    (void)desc;
    (void)out_layout;
    return 0;
}

int32_t XGCreateTexture2DComputer(const void* desc, void** out) {
    (void)desc;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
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

int32_t XGCreateTexture3DComputer(const void* desc, void** out) {
    (void)desc;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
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

int32_t XAudio2Create(void** out, uint32_t flags, uint32_t proc) {
    (void)flags;
    (void)proc;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

void XAudio2Release(void* eng) {
    (void)eng;
}

int32_t XAudio2CreateMasteringVoice(void* eng, void** out, uint32_t ch, uint32_t sr) {
    (void)eng;
    (void)ch;
    (void)sr;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

int32_t XAudio2CreateSubmixVoice(void* eng, void** out, uint32_t ch, uint32_t sr) {
    (void)eng;
    (void)ch;
    (void)sr;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

int32_t XAudio2CreateSourceVoice(void* eng, void** out, const void* fmt) {
    (void)eng;
    (void)fmt;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
    }
    return 0;
}

void XAudio2DestroyVoice(void* v) {
    (void)v;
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

float XAudio2GetLastVolumeMeterRms(void* v) {
    (void)v;
    return g_last_rms;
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

int32_t XAudio2RenderFrames(void* eng, float* out, uint32_t frames) {
    uint32_t i;
    (void)eng;
    if (out) {
        for (i = 0u; i < frames * 2u; ++i) {
            out[i] = 0.0f;
        }
    }
    return 0;
}

int32_t X3DAudioInitialize(uint32_t mask, float speed, void** out) {
    (void)mask;
    (void)speed;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_obj++);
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
    *out_client = (void*)(uintptr_t)(g_next_obj++);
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

int32_t KraitSpatialAudioIsFormatSupported(void* client, uint32_t sr, uint32_t ch, uint32_t* out_ok) {
    (void)client;
    if (!out_ok) {
        return (int32_t)0x80070057u;
    }
    *out_ok = (sr == 48000u && (ch == 2u || ch == 6u || ch == 8u || ch == 12u)) ? 1u : 0u;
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

int32_t KraitSpatialAudioActivateStream(void* client, uint32_t sr, uint32_t max_objs, void** out_stream) {
    (void)client;
    (void)sr;
    (void)max_objs;
    if (!out_stream) {
        return (int32_t)0x80070057u;
    }
    *out_stream = (void*)(uintptr_t)(g_next_obj++);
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
    *out_obj = (void*)(uintptr_t)(g_next_obj++);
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

int32_t KraitSpatialAudioStreamRenderStereo(void* stream, float* out_stereo, uint32_t frames) {
    uint32_t i;
    (void)stream;
    if (out_stereo) {
        for (i = 0u; i < frames * 2u; ++i) {
            out_stereo[i] = 0.0f;
        }
    }
    return 0;
}
