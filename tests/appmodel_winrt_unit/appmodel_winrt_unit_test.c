// SPDX-License-Identifier: GPL-3.0-only
#define _POSIX_C_SOURCE 200809L
#define KRAIT_APPMODEL_HOST_TEST 1

#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int64_t g_live_allocs = 0;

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

void* LoadLibraryA(const char* name) {
    (void)name;
    return NULL;
}

void* GetProcAddress(void* mod, const char* proc) {
    (void)mod;
    (void)proc;
    return NULL;
}

#include "../../dlls/pe_shims/appmodel_winrt_pe.c"

typedef uint32_t (*ComReleaseFn)(void*);
typedef int32_t (*GetObjFn)(void*, void**);
typedef int32_t (*GetU8Fn)(void*, uint8_t*);
typedef int32_t (*GetU32Fn)(void*, uint32_t*);
typedef int32_t (*PutU32Fn)(void*, uint32_t);
typedef int32_t (*GetAsyncResFn)(void*, void**);

static int g_tcui_cb_called = 0;
static void on_tcui_done(int32_t hr, void* ctx) {
    (void)ctx;
    assert(hr == 0);
    g_tcui_cb_called++;
}

static void release_com(void* obj) {
    if (obj) {
        void** vtbl = *(void***)obj;
        ((ComReleaseFn)(uintptr_t)vtbl[2])(obj);
    }
}

int main(void) {
    uint32_t dev_info[2] = {0u, 0u};
    int32_t expanded = 0;
    uint32_t excl_cpus = 99u;
    int32_t gamemode = 0;
    uint8_t has_priv = 0u;
    void* statics = NULL;
    void* obj = NULL;
    void* op = NULL;
    void* res = NULL;
    uint8_t b = 0u;
    uint32_t u = 0u;
    uint8_t x3d_inst[20];
    uint8_t x3d_dsp[64];

    static const uint16_t cls_store_ctx[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'S', 'e', 'r', 'v',
                                             'i', 'c', 'e', 's', '.', 'S', 't', 'o', 'r', 'e', '.', 'S',
                                             't', 'o', 'r', 'e', 'C', 'o', 'n', 't', 'e', 'x', 't', 0u};
    static const uint16_t cls_cur_app[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'A', 'p', 'p', 'l', 'i', 'c',
                                           'a', 't', 'i', 'o', 'n', 'M', 'o', 'd', 'e', 'l', '.', 'S', 't', 'o',
                                           'r', 'e', '.', 'C', 'u', 'r', 'r', 'e', 'n', 't', 'A', 'p', 'p', 0u};
    static const uint16_t cls_gamebar[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm', 'i', 'n',
                                           'g', '.', 'U', 'I', '.', 'G', 'a', 'm', 'e', 'B', 'a', 'r', 0u};
    static const uint16_t cls_overlay[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'G', 'a', 'm', 'i',
                                           'n', 'g', '.', 'U', 'I', '.', 'G', 'a', 'm', 'e', 'C', 'h',
                                           'a', 't', 'O', 'v', 'e', 'r', 'l', 'a', 'y', 0u};
    static const uint16_t cls_gamelist[] = {'G', 'a', 'm', 'e', 'L', 'i', 's', 't', 0u};

    assert(MddBootstrapInitialize(0x00010006u, NULL, 0u) == 0);
    assert(MddBootstrapInitialize2(0x00010006u, NULL, 0u, 0u) == 0);
    MddBootstrapShutdown();

    assert(GetGamingDeviceModelInformation(dev_info) == 0);
    assert(dev_info[0] == 1u && dev_info[1] == 0u);
    assert(HasExpandedResources(&expanded) == 0 && expanded == 1);
    assert(GetExpandedResourceExclusiveCpuCount(&excl_cpus) == 0 && excl_cpus == 0u);
    assert(ReleaseExclusiveCpuSets() == 0);
    assert(GameModeIsActive(&gamemode) == 0 && gamemode == 1);
    assert(GameModeSetActive(0) == 0);

    assert(ProcessPendingGameUI(1) == 0);
    assert(ShowGameInviteUI(NULL, NULL, NULL, NULL, on_tcui_done, NULL) == 0);
    assert(ShowProfileCardUI(NULL, on_tcui_done, NULL) == 0);
    assert(CheckGamingPrivilegeSilently(0u, NULL, NULL, &has_priv) == 0 && has_priv == 1u);
    assert(g_tcui_cb_called == 2);

    /* Windows.Services.Store.StoreContext -> GetDefault -> GetAppLicenseAsync -> IsActive=1, IsTrial=0 */
    assert(DllGetActivationFactory(cls_store_ctx, &statics) == 0 && statics != NULL);
    {
        void** sv = *(void***)statics;
        assert(((GetObjFn)(uintptr_t)sv[6])(statics, &obj) == 0 && obj != NULL);
        void** cv = *(void***)obj;
        assert(((GetObjFn)(uintptr_t)cv[11])(obj, &op) == 0 && op != NULL);
        void** ov = *(void***)op;
        assert(((GetU32Fn)(uintptr_t)ov[10])(op, &u) == 0 && u == 1u);
        assert(((GetAsyncResFn)(uintptr_t)ov[8])(op, &res) == 0 && res != NULL);
        void** lv = *(void***)res;
        assert(((GetU8Fn)(uintptr_t)lv[7])(res, &b) == 0 && b == 1u);
        assert(((GetU8Fn)(uintptr_t)lv[8])(res, &b) == 0 && b == 0u);
        release_com(res);
        release_com(op);
        release_com(obj);
        release_com(statics);
    }

    /* Windows.ApplicationModel.Store.CurrentApp -> get_LicenseInformation */
    assert(DllGetActivationFactory(cls_cur_app, &statics) == 0 && statics != NULL);
    {
        void** sv = *(void***)statics;
        assert(((GetObjFn)(uintptr_t)sv[6])(statics, &res) == 0 && res != NULL);
        void** lv = *(void***)res;
        assert(((GetU8Fn)(uintptr_t)lv[7])(res, &b) == 0 && b == 1u);
        release_com(res);
        release_com(statics);
    }

    /* Windows.Gaming.UI.GameBar & GameChatOverlay */
    assert(DllGetActivationFactory(cls_gamebar, &statics) == 0 && statics != NULL);
    {
        void** sv = *(void***)statics;
        assert(((GetU8Fn)(uintptr_t)sv[10])(statics, &b) == 0 && b == 0u);
        assert(((GetU8Fn)(uintptr_t)sv[11])(statics, &b) == 0 && b == 0u);
        release_com(statics);
    }
    assert(DllGetActivationFactory(cls_overlay, &statics) == 0 && statics != NULL);
    {
        void** sv = *(void***)statics;
        assert(((GetObjFn)(uintptr_t)sv[6])(statics, &obj) == 0 && obj != NULL);
        void** ov = *(void***)obj;
        assert(((PutU32Fn)(uintptr_t)ov[7])(obj, 3u) == 0);
        assert(((GetU32Fn)(uintptr_t)ov[6])(obj, &u) == 0 && u == 3u);
        release_com(obj);
        release_com(statics);
    }

    /* Windows.Gaming.Preview.GamesEnumeration.GameList -> empty IVectorView */
    assert(DllGetActivationFactory(cls_gamelist, &statics) == 0 && statics != NULL);
    {
        void** sv = *(void***)statics;
        assert(((GetObjFn)(uintptr_t)sv[6])(statics, &op) == 0 && op != NULL);
        void** ov = *(void***)op;
        assert(((GetAsyncResFn)(uintptr_t)ov[8])(op, &res) == 0 && res != NULL);
        void** vv = *(void***)res;
        assert(((GetU32Fn)(uintptr_t)vv[7])(res, &u) == 0 && u == 0u);
        release_com(res);
        release_com(op);
        release_com(statics);
    }

    /* XAudio2_9Redist fallback COM creation & X3DAudio */
    assert(XAudio2Create(&obj, 0u, 0u) == 0 && obj != NULL);
    release_com(obj);
    assert(XAudio2CreateWithVersionInfo(&obj, 0u, 0u, 0x0A000000u) == 0 && obj != NULL);
    release_com(obj);
    assert(CreateAudioVolumeMeter(&obj, 0u) == 0 && obj != NULL);
    release_com(obj);
    assert(CreateAudioReverb(&obj, 0u) == 0 && obj != NULL);
    release_com(obj);
    memset(x3d_inst, 0xAA, sizeof(x3d_inst));
    memset(x3d_dsp, 0xBB, sizeof(x3d_dsp));
    assert(X3DAudioInitialize(3u, 343.5f, x3d_inst) == 0 && x3d_inst[0] == 0u);
    X3DAudioCalculate(x3d_inst, NULL, NULL, 0u, x3d_dsp);
    assert(x3d_dsp[0] == 0u);

    assert(DllCanUnloadNow() == 1);
    assert(g_live_allocs == 0);
    printf("appmodel_winrt_unit_test: ALL PASSED\n");
    return 0;
}
