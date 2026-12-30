// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

#include "krait_async_pe.h"

int _fltused = 0;

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void OutputDebugStringA(const char* msg);
extern void* CreateFileA(const char* path, uint32_t access, uint32_t share, void* sa, uint32_t disp, uint32_t flags,
                         void* tmpl);
extern int32_t WriteFile(void* h, const void* buf, uint32_t n, uint32_t* written, void* ov);
extern int32_t ReadFile(void* h, void* buf, uint32_t n, uint32_t* read, void* ov);
extern int32_t DeleteFileA(const char* path);
extern int32_t CloseHandle(void* h);

typedef struct GsGuid {
    uint32_t data1;
    uint16_t data2;
    uint16_t data3;
    uint8_t data4[8];
} GsGuid;

typedef struct GsObj {
    const void* const* vtbl;
    int32_t ref_count;
} GsObj;

static uint64_t g_next_id = 1u;

static void gs_copy_cstr(const char* src, char* dst, uint32_t dst_size) {
    volatile char* d = (volatile char*)dst;
    uint32_t i = 0u;
    if (!dst || dst_size == 0u) {
        return;
    }
    if (src) {
        while (i + 1u < dst_size && src[i] != '\0') {
            d[i] = src[i];
            ++i;
        }
    }
    d[i] = '\0';
}

static void gs_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static uint32_t gs_add_ref(GsObj* self) {
    if (!self) {
        return 0u;
    }
    return (uint32_t)__atomic_add_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
}

static uint32_t gs_release(GsObj* self) {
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

static const void* const g_gs_vtbl[];
static const void* const g_gs_cf_vtbl[];

static GsObj* gs_alloc_with_vtbl(const void* const* vtbl) {
    GsObj* obj = (GsObj*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(GsObj));
    if (!obj) {
        return (GsObj*)0;
    }
    obj->vtbl = vtbl;
    obj->ref_count = 1;
    return obj;
}

static GsObj* gs_alloc(void) {
    return gs_alloc_with_vtbl(g_gs_vtbl);
}

static int32_t gs_qi(GsObj* self, const GsGuid* riid, void** out) {
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    gs_add_ref(self);
    *out = self;
    return 0;
}

static int32_t gs_get_iids(GsObj* self, uint32_t* count, void** iids) {
    (void)self;
    if (count) {
        *count = 0u;
    }
    if (iids) {
        *iids = (void*)0;
    }
    return 0;
}

static int32_t gs_get_class_name(GsObj* self, void** name) {
    (void)self;
    if (name) {
        *name = (void*)0;
    }
    return 0;
}

static int32_t gs_get_trust(GsObj* self, uint32_t* level) {
    (void)self;
    if (level) {
        *level = 0u;
    }
    return 0;
}

static int32_t gs_activate(GsObj* self, void** inst) {
    (void)self;
    if (!inst) {
        return (int32_t)0x80004003u;
    }
    *inst = gs_alloc();
    return *inst ? 0 : (int32_t)0x8007000Eu;
}

static int32_t gs_cf_create_instance(GsObj* self, void* outer, const GsGuid* riid, void** out) {
    (void)self;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)0;
    if (outer) {
        return (int32_t)0x80040110u; /* CLASS_E_NOAGGREGATION */
    }
    *out = gs_alloc();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

static int32_t gs_cf_lock_server(GsObj* self, int32_t lock) {
    (void)self;
    (void)lock;
    return 0;
}

static const void* const g_gs_cf_vtbl[] = {
    (const void*)gs_qi,
    (const void*)gs_add_ref,
    (const void*)gs_release,
    (const void*)gs_cf_create_instance,
    (const void*)gs_cf_lock_server,
};

static const void* const g_gs_vtbl[] = {
    (const void*)gs_qi,       (const void*)gs_add_ref,        (const void*)gs_release,
    (const void*)gs_get_iids, (const void*)gs_get_class_name, (const void*)gs_get_trust,
    (const void*)gs_activate,
};

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:gamingservices] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

int32_t DllGetClassObject(const GsGuid* clsid, const GsGuid* riid, void** out) {
    (void)clsid;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = gs_alloc_with_vtbl(g_gs_cf_vtbl);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t DllGetActivationFactory(const void* class_id, void** out) {
    (void)class_id;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = gs_alloc();
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t DllCanUnloadNow(void) {
    return 1;
}

/* GamingServicesProxy / GamingServices / GamingServicesNet */
int32_t GetGamingServicesProxy(void** out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = gs_alloc();
    return *out ? 0 : (int32_t)0x8007000Eu;
}
int32_t GSProxyInitialize(void) {
    return 0;
}
int32_t GSProxyUninitialize(void) {
    return 0;
}
int32_t GSProxyCheckLicense(const char* id, uint8_t* out) {
    (void)id;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 1u;
    return 0;
}
int32_t GSProxyQueryEntitlement(const char* id, uint8_t* out) {
    return GSProxyCheckLicense(id, out);
}
int32_t GSProxyGetInstallationState(const char* id, uint32_t* out) {
    (void)id;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 2u;
    return 0;
}
int32_t GSProxyGetUserToken(char* buf, uint32_t sz) {
    if (!buf || sz == 0u) {
        return (int32_t)0x80070057u;
    }
    gs_copy_cstr("krait-offline-gs-token", buf, sz);
    return 0;
}
int32_t GSProxyRegisterPackageChangeCallback(void* ctx, void* cb, uint64_t* tok) {
    (void)ctx;
    (void)cb;
    if (!tok) {
        return (int32_t)0x80070057u;
    }
    *tok = g_next_id++;
    return 0;
}
int32_t GSProxyUnregisterPackageChangeCallback(uint64_t tok) {
    (void)tok;
    return 0;
}

int32_t GamingServicesInitialize(void) {
    return 0;
}
int32_t GamingServicesUninitialize(void) {
    return 0;
}
int32_t GamingServicesGetVersion(uint32_t* ma, uint32_t* mi, uint32_t* bld) {
    if (!ma || !mi || !bld) {
        return (int32_t)0x80004003u;
    }
    *ma = 25u;
    *mi = 1u;
    *bld = 0u;
    return 0;
}
int32_t GamingServicesGetServiceStatus(uint32_t* st) {
    if (!st) {
        return (int32_t)0x80004003u;
    }
    *st = 4u;
    return 0;
}
uint8_t GamingServicesIsRunning(void) {
    return 1u;
}
int32_t GamingServicesGetSandboxId(char* buf, uint32_t sz) {
    if (!buf || sz == 0u) {
        return (int32_t)0x80070057u;
    }
    gs_copy_cstr("RETAIL", buf, sz);
    return 0;
}
int32_t GamingServicesGetDeviceId(char* buf, uint32_t sz) {
    if (!buf || sz == 0u) {
        return (int32_t)0x80070057u;
    }
    gs_copy_cstr("KRAIT-DEVICE-0001", buf, sz);
    return 0;
}

int32_t GamingServicesNetInitialize(void) {
    return 0;
}
int32_t GamingServicesNetUninitialize(void) {
    return 0;
}
int32_t GamingServicesNetGetConnectionState(uint32_t* st) {
    if (!st) {
        return (int32_t)0x80004003u;
    }
    *st = 1u;
    return 0;
}
int32_t GamingServicesNetCreateSocket(uint64_t* sock) {
    if (!sock) {
        return (int32_t)0x80004003u;
    }
    *sock = g_next_id++;
    return 0;
}
int32_t GamingServicesNetCloseSocket(uint64_t sock) {
    (void)sock;
    return 0;
}

/* GamingTcuiHelpers */
typedef void (*TcuiCb)(int32_t hr, void* ctx);
static int32_t tcui_ok(TcuiCb cb, void* ctx) {
    if (cb) {
        cb(0, ctx);
    }
    return 0;
}
int32_t ShowGameInviteUI(void* a, void* b, void* c, void* d, TcuiCb cb, void* ctx) {
    (void)a;
    (void)b;
    (void)c;
    (void)d;
    return tcui_ok(cb, ctx);
}
int32_t ShowProfileCardUI(void* a, TcuiCb cb, void* ctx) {
    (void)a;
    return tcui_ok(cb, ctx);
}
int32_t ShowChangeFriendRelationshipUI(void* a, TcuiCb cb, void* ctx) {
    (void)a;
    return tcui_ok(cb, ctx);
}
int32_t ShowTitleAchievementsUI(uint32_t a, TcuiCb cb, void* ctx) {
    (void)a;
    return tcui_ok(cb, ctx);
}
int32_t ShowPlayerPickerUI(void* a, void* b, uint32_t c, uint32_t d, uint32_t e, TcuiCb cb, void* ctx) {
    (void)a;
    (void)b;
    (void)c;
    (void)d;
    (void)e;
    return tcui_ok(cb, ctx);
}
int32_t ShowGamerCardUI(uint64_t a, TcuiCb cb, void* ctx) {
    (void)a;
    return tcui_ok(cb, ctx);
}
int32_t ShowMessageDialogUI(void* a, void* b, void* c, void* d, void* e, TcuiCb cb, void* ctx) {
    (void)a;
    (void)b;
    (void)c;
    (void)d;
    (void)e;
    return tcui_ok(cb, ctx);
}
int32_t ShowStoreProductUI(const char* a, TcuiCb cb, void* ctx) {
    (void)a;
    return tcui_ok(cb, ctx);
}
int32_t ShowAccountPickerUI(TcuiCb cb, void* ctx) {
    return tcui_ok(cb, ctx);
}
int32_t CheckGamingPrivilegeWithUI(uint32_t a, void* b, void* c, void* d, uint8_t* out) {
    (void)a;
    (void)b;
    (void)c;
    (void)d;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 1u;
    return 0;
}
int32_t CheckGamingPrivilegeSilently(uint32_t a, void* b, void* c, uint8_t* out) {
    (void)a;
    (void)b;
    (void)c;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 1u;
    return 0;
}
int32_t ShowGameInviteUIForUser(void* u, void* a, void* b, void* c, TcuiCb cb, void* ctx) {
    (void)u;
    (void)a;
    (void)b;
    (void)c;
    return tcui_ok(cb, ctx);
}
int32_t ShowProfileCardUIForUser(void* u, void* a, TcuiCb cb, void* ctx) {
    (void)u;
    (void)a;
    return tcui_ok(cb, ctx);
}
int32_t ShowTitleAchievementsUIForUser(void* u, uint32_t a, TcuiCb cb, void* ctx) {
    (void)u;
    (void)a;
    return tcui_ok(cb, ctx);
}
int32_t ShowPlayerPickerUIForUser(void* u, void* a, uint32_t b, uint32_t c, TcuiCb cb, void* ctx) {
    (void)u;
    (void)a;
    (void)b;
    (void)c;
    return tcui_ok(cb, ctx);
}
int32_t ShowCustomizeUserProfileUI(TcuiCb cb, void* ctx) {
    return tcui_ok(cb, ctx);
}
int32_t ShowFindFriendsUI(TcuiCb cb, void* ctx) {
    return tcui_ok(cb, ctx);
}
int32_t ShowGameInfoUI(TcuiCb cb, void* ctx) {
    return tcui_ok(cb, ctx);
}
int32_t ShowUserSettingsUI(TcuiCb cb, void* ctx) {
    return tcui_ok(cb, ctx);
}
int32_t ShowVirtualKeyboardUI(void* a, void* b, void* c, TcuiCb cb, void* ctx) {
    (void)a;
    (void)b;
    (void)c;
    return tcui_ok(cb, ctx);
}

/* XStore standalone */
int32_t XStoreCreateContext(void* user, void** out) {
    (void)user;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)(uintptr_t)(g_next_id++);
    return 0;
}
void XStoreCloseContext(void* ctx) {
    (void)ctx;
}
void XStoreCloseContextHandle(void* ctx) {
    (void)ctx;
}
int32_t XStoreQueryGameLicenseAsync(void* ctx, void* async) {
    (void)ctx;
    if (!async) {
        return (int32_t)0x80070057u;
    }
    krait_pe_async_complete((KraitPeAsyncBlock*)async, 0, 104u);
    return 0;
}
int32_t XStoreQueryGameLicenseResult(void* async, void* out) {
    (void)async;
    if (!out) {
        return (int32_t)0x80070057u;
    }
    gs_zero(out, 104u);
    return 0;
}
uint8_t XStoreIsLicenseValid(void* lic) {
    (void)lic;
    return 1u;
}
void XStoreCloseLicenseHandle(void* lic) {
    (void)lic;
}
int32_t XStoreQueryAddOnLicensesAsync(void* ctx, void* async) {
    (void)ctx;
    if (!async) {
        return (int32_t)0x80070057u;
    }
    krait_pe_async_complete((KraitPeAsyncBlock*)async, 0, 0u);
    return 0;
}
int32_t XStoreQueryAddOnLicensesResultCount(void* async, uint32_t* count) {
    (void)async;
    if (count) {
        *count = 0u;
    }
    return 0;
}
int32_t XStoreQueryAddOnLicensesResult(void* async, uint32_t count, void* out) {
    (void)async;
    (void)count;
    (void)out;
    return 0;
}

/* XGamePlatform */
int32_t XGamePlatformInitialize(void) {
    return 0;
}
int32_t XGamePlatformUninitialize(void) {
    return 0;
}
int32_t XGamePlatformGetDeviceType(uint32_t* out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 1u;
    return 0;
}
int32_t XGamePlatformGetDeviceId(char* buf, uint32_t sz) {
    return GamingServicesGetDeviceId(buf, sz);
}
int32_t XGamePlatformGetSandboxId(char* buf, uint32_t sz) {
    return GamingServicesGetSandboxId(buf, sz);
}
int32_t XGamePlatformGetTitleId(uint32_t* out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 0u;
    return 0;
}
int32_t XGamePlatformGetSystemVersion(uint16_t* a, uint16_t* b, uint16_t* c, uint16_t* d) {
    if (!a || !b || !c || !d) {
        return (int32_t)0x80004003u;
    }
    *a = 10u;
    *b = 0u;
    *c = 26100u;
    *d = 0u;
    return 0;
}
uint8_t XGamePlatformIsGamingServicesAvailable(void) {
    return 1u;
}
int32_t XGamePlatformGetPowerState(uint32_t* out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 1u;
    return 0;
}
int32_t XGamePlatformRegisterSuspendHandler(void* ctx, void* cb, uint64_t* tok) {
    return GSProxyRegisterPackageChangeCallback(ctx, cb, tok);
}
int32_t XGamePlatformUnregisterSuspendHandler(uint64_t tok) {
    (void)tok;
    return 0;
}
int32_t XGamePlatformRegisterConstrainedHandler(void* ctx, void* cb, uint64_t* tok) {
    return GSProxyRegisterPackageChangeCallback(ctx, cb, tok);
}
int32_t XGamePlatformUnregisterConstrainedHandler(uint64_t tok) {
    (void)tok;
    return 0;
}

/* Windows.Gaming.XboxLive.Storage */
int32_t XblStorageCreateProvider(const char* scid, void** out) {
    (void)scid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)(uintptr_t)(g_next_id++);
    return 0;
}
int32_t XblStorageCloseProvider(void* p) {
    (void)p;
    return 0;
}
int32_t XblStorageGetContainer(void* p, const char* name, void** out) {
    (void)p;
    (void)name;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)(uintptr_t)(g_next_id++);
    return 0;
}
int32_t XblStorageWriteBlob(void* c, const char* name, const uint8_t* data, uint32_t sz) {
    void* h;
    uint32_t wr = 0u;
    int32_t ok = 1;
    (void)c;
    if (!name || (sz > 0u && !data)) {
        return (int32_t)0x80070057u;
    }
    h = CreateFileA(name, 0x40000000u, 0u, (void*)0, 2u, 0x80u, (void*)0);
    if (h == (void*)(intptr_t)-1) {
        return (int32_t)0x80004005u;
    }
    if (sz > 0u) {
        ok = WriteFile(h, data, sz, &wr, (void*)0);
    }
    CloseHandle(h);
    return (ok && wr == sz) ? 0 : (int32_t)0x80004005u;
}
int32_t XblStorageReadBlob(void* c, const char* name, uint8_t* buf, uint32_t sz, uint32_t* out_rd) {
    void* h;
    uint32_t rd = 0u;
    int32_t ok = 1;
    (void)c;
    if (!name || !out_rd || (sz > 0u && !buf)) {
        return (int32_t)0x80070057u;
    }
    *out_rd = 0u;
    h = CreateFileA(name, 0x80000000u, 1u, (void*)0, 3u, 0x80u, (void*)0);
    if (h == (void*)(intptr_t)-1) {
        return (int32_t)0x80070490u;
    }
    if (sz > 0u) {
        ok = ReadFile(h, buf, sz, &rd, (void*)0);
    }
    CloseHandle(h);
    if (!ok) {
        return (int32_t)0x80004005u;
    }
    *out_rd = rd;
    return 0;
}
int32_t XblStorageDeleteBlob(void* c, const char* name) {
    (void)c;
    if (!name) {
        return (int32_t)0x80070057u;
    }
    return DeleteFileA(name) ? 0 : (int32_t)0x80070490u;
}
int32_t XblStorageGetRemainingQuota(void* p, int64_t* out) {
    (void)p;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 268435456LL;
    return 0;
}

/* XboxLiveInProc */
int32_t XblInProcInitialize(void) {
    return 0;
}
int32_t XblInProcCleanup(void) {
    return 0;
}
int32_t XblInProcGetDefaultUser(uint64_t* out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 0x0009000000000001ULL;
    return 0;
}
int32_t XblInProcSignInSilently(uint64_t* out) {
    return XblInProcGetDefaultUser(out);
}
int32_t XblInProcSignInWithUi(uint64_t* out) {
    return XblInProcGetDefaultUser(out);
}
int32_t XblInProcGetGamertag(char* buf, uint32_t sz) {
    if (!buf || sz == 0u) {
        return (int32_t)0x80070057u;
    }
    gs_copy_cstr("KraitPlayer", buf, sz);
    return 0;
}
int32_t XblInProcGetXboxUserId(uint64_t* out) {
    return XblInProcGetDefaultUser(out);
}
int32_t XblInProcGetTokenAndSignature(char* buf, uint32_t sz) {
    if (!buf || sz == 0u) {
        return (int32_t)0x80070057u;
    }
    gs_copy_cstr("krait-offline-xbl-token", buf, sz);
    return 0;
}
int32_t XblInProcUnlockAchievement(uint32_t id, uint32_t pct) {
    (void)id;
    (void)pct;
    return 0;
}
int32_t XblInProcGetAchievementProgress(uint32_t id, uint32_t* out) {
    (void)id;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 0u;
    return 0;
}
int32_t XblInProcWriteStat(const char* name, double val) {
    (void)name;
    (void)val;
    return 0;
}
int32_t XblInProcGetStat(const char* name, double* out) {
    (void)name;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 0.0;
    return 0;
}

/* EraAdapter */
int32_t EraAdapterInitialize(void) {
    return 0;
}
int32_t EraAdapterUninitialize(void) {
    return 0;
}
int32_t EraAdapterGetDeviceType(uint32_t* out) {
    return XGamePlatformGetDeviceType(out);
}
int32_t EraAdapterGetTitleId(uint32_t* out) {
    return XGamePlatformGetTitleId(out);
}
int32_t EraAdapterGetSandboxId(char* buf, uint32_t sz) {
    return GamingServicesGetSandboxId(buf, sz);
}
int32_t EraAdapterGetLocalUser(uint64_t* out) {
    return XblInProcGetDefaultUser(out);
}
int32_t EraAdapterGetUserGamertag(char* buf, uint32_t sz) {
    return XblInProcGetGamertag(buf, sz);
}
int32_t EraAdapterGetUserXuid(uint64_t* out) {
    return XblInProcGetDefaultUser(out);
}
int32_t EraAdapterQueryLicense(uint8_t* out) {
    return GSProxyCheckLicense((const char*)0, out);
}
int32_t EraAdapterMountSaveStorage(char* buf, uint32_t sz) {
    if (!buf || sz == 0u) {
        return (int32_t)0x80070057u;
    }
    gs_copy_cstr("D:\\", buf, sz);
    return 0;
}
int32_t EraAdapterGetSavePath(char* buf, uint32_t sz) {
    return EraAdapterMountSaveStorage(buf, sz);
}
int32_t EraAdapterGetConsoleRegion(char* buf, uint32_t sz) {
    if (!buf || sz == 0u) {
        return (int32_t)0x80070057u;
    }
    gs_copy_cstr("en-US", buf, sz);
    return 0;
}
int32_t EraAdapterGetMemoryBudget(uint64_t* gpu, uint64_t* sys) {
    if (!gpu || !sys) {
        return (int32_t)0x80004003u;
    }
    *gpu = 10737418240ULL;
    *sys = 6442450944ULL;
    return 0;
}

/* Microsoft.Gaming.XboxGameBar */
static uint8_t g_gamebar_visible = 0u;
uint8_t XboxGameBarIsEnabled(void) {
    return 0u;
}
int32_t XboxGameBarGetVersion(uint32_t* ma, uint32_t* mi) {
    if (!ma || !mi) {
        return (int32_t)0x80004003u;
    }
    *ma = 7u;
    *mi = 0u;
    return 0;
}
uint8_t XboxGameBarIsVisible(void) {
    return g_gamebar_visible;
}
int32_t XboxGameBarSetVisible(uint8_t v) {
    g_gamebar_visible = v ? 1u : 0u;
    return 0;
}
int32_t XboxGameBarRequestForeground(void) {
    return 0;
}
int32_t XboxGameBarCenterWindow(void) {
    return 0;
}
int32_t XboxGameBarPinWidget(uint64_t w, uint8_t p) {
    (void)w;
    (void)p;
    return 0;
}
int32_t XboxGameBarUnpinWidget(uint64_t w) {
    (void)w;
    return 0;
}
int32_t XboxGameBarGetDisplayMode(uint32_t* out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = 0u;
    return 0;
}
int32_t XboxGameBarCreateWidget(uint64_t* out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = g_next_id++;
    return 0;
}
int32_t XboxGameBarDestroyWidget(uint64_t w) {
    (void)w;
    return 0;
}
