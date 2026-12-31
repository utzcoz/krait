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

static int32_t g_hstr_allocs = 0;

typedef struct TestHstring {
    uint32_t len;
    uint16_t chars[1];
} TestHstring;

static int32_t test_win_create_string(const uint16_t* src, uint32_t len, void** out) {
    TestHstring* h;
    uint32_t i;
    if (!out) {
        return -2147467261;
    }
    *out = NULL;
    h = (TestHstring*)malloc(sizeof(TestHstring) + (size_t)len * sizeof(uint16_t));
    if (!h) {
        return -2147024882;
    }
    h->len = len;
    for (i = 0u; i < len; ++i) {
        h->chars[i] = src ? src[i] : 0u;
    }
    h->chars[len] = 0u;
    g_hstr_allocs++;
    *out = h;
    return 0;
}

static int32_t test_win_delete_string(void* hstr) {
    if (!hstr) {
        return 0;
    }
    free(hstr);
    g_hstr_allocs--;
    return 0;
}

static const uint16_t* test_win_get_raw(const void* hstr, uint32_t* len) {
    const TestHstring* h = (const TestHstring*)hstr;
    if (!h) {
        if (len) {
            *len = 0u;
        }
        return NULL;
    }
    if (len) {
        *len = h->len;
    }
    return h->chars;
}

void OutputDebugStringA(const char* msg) {
    (void)msg;
}

uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size) {
    const char* val;
    size_t len;
    if (!name || !buf || size == 0u) {
        return 0u;
    }
    val = getenv(name);
    if (!val) {
        return 0u;
    }
    len = strlen(val);
    if (len >= (size_t)size) {
        return (uint32_t)(len + 1u);
    }
    memcpy(buf, val, len + 1u);
    return (uint32_t)len;
}

void* LoadLibraryA(const char* name) {
    if (name && strcmp(name, "combase.dll") == 0) {
        return (void*)(uintptr_t)0xC00B;
    }
    return NULL;
}

void* GetProcAddress(void* mod, const char* proc) {
    if (mod == (void*)(uintptr_t)0xC00B && proc) {
        if (strcmp(proc, "WindowsCreateString") == 0) {
            return (void*)(uintptr_t)test_win_create_string;
        }
        if (strcmp(proc, "WindowsGetStringRawBuffer") == 0) {
            return (void*)(uintptr_t)test_win_get_raw;
        }
    }
    return NULL;
}

#include "../../dlls/pe_shims/appmodel_winrt_pe.c"

typedef uint32_t (*ComReleaseFn)(void*);
typedef int32_t (*GetObjFn)(void*, void**);
typedef int32_t (*GetU8Fn)(void*, uint8_t*);
typedef int32_t (*GetU32Fn)(void*, uint32_t*);
typedef int32_t (*PutU32Fn)(void*, uint32_t);
typedef int32_t (*GetAsyncResFn)(void*, void**);
typedef int32_t (*VvGetAtFn)(void*, uint32_t, void**);
typedef int32_t (*ReqTokenFn)(void*, void*, void**);
typedef int32_t (*VoidHrFn)(void*);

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
    void* hcls_store = NULL;
    void* hcls_cur_app = NULL;
    void* hcls_gamebar = NULL;
    void* hcls_overlay = NULL;
    void* hcls_gamelist = NULL;
    void* htmp = NULL;
    void* htmp2 = NULL;

    assert(test_win_create_string(cls_store_ctx, 35u, &hcls_store) == 0);
    assert(test_win_create_string(cls_cur_app, 41u, &hcls_cur_app) == 0);
    assert(test_win_create_string(cls_gamebar, 25u, &hcls_gamebar) == 0);
    assert(test_win_create_string(cls_overlay, 33u, &hcls_overlay) == 0);
    assert(test_win_create_string(cls_gamelist, 8u, &hcls_gamelist) == 0);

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
    assert(DllGetActivationFactory(hcls_store, &statics) == 0 && statics != NULL);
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
    assert(DllGetActivationFactory(hcls_cur_app, &statics) == 0 && statics != NULL);
    {
        void** sv = *(void***)statics;
        assert(((GetObjFn)(uintptr_t)sv[6])(statics, &res) == 0 && res != NULL);
        void** lv = *(void***)res;
        assert(((GetU8Fn)(uintptr_t)lv[7])(res, &b) == 0 && b == 1u);
        release_com(res);
        release_com(statics);
    }

    /* Windows.Gaming.UI.GameBar & GameChatOverlay */
    assert(DllGetActivationFactory(hcls_gamebar, &statics) == 0 && statics != NULL);
    {
        void** sv = *(void***)statics;
        assert(((GetU8Fn)(uintptr_t)sv[10])(statics, &b) == 0 && b == 0u);
        assert(((GetU8Fn)(uintptr_t)sv[11])(statics, &b) == 0 && b == 0u);
        release_com(statics);
    }
    assert(DllGetActivationFactory(hcls_overlay, &statics) == 0 && statics != NULL);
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
    assert(DllGetActivationFactory(hcls_gamelist, &statics) == 0 && statics != NULL);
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

    /* AppModel Package Identity APIs */
    {
        uint32_t len = 0u;
        uint16_t wbuf[260];
        uint8_t id_buf[512];
        uint32_t id_len = 0u;
        uint8_t info_buf[1024];
        uint32_t info_len = 0u;
        uint32_t count = 0u;
        void* pkg_ref = NULL;
        uint16_t* found_names[2] = {NULL, NULL};
        uint32_t found_props[2] = {0u, 0u};
        uint32_t found_count = 0u;
        uint32_t found_buf_len = 0u;
        int32_t policy = -1;
        char ascii[260];

        assert(GetCurrentPackageFullName(&len, NULL) == AM_ERROR_INSUFFICIENT_BUFFER && len > 0u);
        assert(GetCurrentPackageFullName(&len, wbuf) == AM_ERROR_SUCCESS);
        am_wstr_to_ascii(ascii, (uint32_t)sizeof(ascii), wbuf);
        assert(strcmp(ascii, "SampleTitle_1.0.0.0_x64__8wekyb3d8bbwe") == 0);

        len = 0u;
        assert(GetCurrentPackageFamilyName(&len, NULL) == AM_ERROR_INSUFFICIENT_BUFFER);
        assert(GetCurrentPackageFamilyName(&len, wbuf) == AM_ERROR_SUCCESS);
        am_wstr_to_ascii(ascii, (uint32_t)sizeof(ascii), wbuf);
        assert(strcmp(ascii, "SampleTitle_8wekyb3d8bbwe") == 0);

        assert(GetCurrentPackageId(&id_len, NULL) == AM_ERROR_INSUFFICIENT_BUFFER && id_len >= sizeof(AmPackageId));
        assert(GetCurrentPackageId(&id_len, id_buf) == AM_ERROR_SUCCESS);
        {
            const AmPackageId* pid = (const AmPackageId*)id_buf;
            assert(pid->processor_architecture == AM_PROCESSOR_ARCH_AMD64);
            assert(pid->version.major == 1u && pid->version.minor == 0u);
            len = 0u;
            assert(PackageFullNameFromId(pid, &len, NULL) == AM_ERROR_INSUFFICIENT_BUFFER);
            assert(PackageFullNameFromId(pid, &len, wbuf) == AM_ERROR_SUCCESS);
            am_wstr_to_ascii(ascii, (uint32_t)sizeof(ascii), wbuf);
            assert(strcmp(ascii, "SampleTitle_1.0.0.0_x64__8wekyb3d8bbwe") == 0);
            len = 0u;
            assert(PackageFamilyNameFromId(pid, &len, NULL) == AM_ERROR_INSUFFICIENT_BUFFER);
            assert(PackageFamilyNameFromId(pid, &len, wbuf) == AM_ERROR_SUCCESS);
            am_wstr_to_ascii(ascii, (uint32_t)sizeof(ascii), wbuf);
            assert(strcmp(ascii, "SampleTitle_8wekyb3d8bbwe") == 0);
        }

        assert(GetCurrentPackageInfo(0u, &info_len, NULL, &count) == AM_ERROR_INSUFFICIENT_BUFFER && count == 1u);
        assert(GetCurrentPackageInfo2(0u, 0u, &info_len, info_buf, &count) == AM_ERROR_SUCCESS && count == 1u);
        {
            const AmPackageInfo* pi = (const AmPackageInfo*)info_buf;
            am_wstr_to_ascii(ascii, (uint32_t)sizeof(ascii), pi->package_full_name);
            assert(strcmp(ascii, "SampleTitle_1.0.0.0_x64__8wekyb3d8bbwe") == 0);
            assert(OpenPackageInfoByFullName(pi->package_full_name, 0u, &pkg_ref) == AM_ERROR_SUCCESS);
            assert(GetPackageInfo2(pkg_ref, 0u, 0u, &info_len, info_buf, &count) == AM_ERROR_SUCCESS);
            assert(ClosePackageInfo(pkg_ref) == AM_ERROR_SUCCESS);
            assert(FindPackagesByPackageFamily(pi->package_family_name, 0u, &found_count, NULL, &found_buf_len, NULL,
                                               NULL) == AM_ERROR_INSUFFICIENT_BUFFER);
            found_count = 2u;
            assert(FindPackagesByPackageFamily(pi->package_family_name, 0u, &found_count, found_names, &found_buf_len,
                                               wbuf, found_props) == AM_ERROR_SUCCESS);
            assert(found_count == 1u && found_names[0] != NULL);
            len = 0u;
            assert(GetPackagePathByFullName2(pi->package_full_name, 0u, &len, NULL) == AM_ERROR_INSUFFICIENT_BUFFER);
            assert(GetPackagePathByFullName2(pi->package_full_name, 0u, &len, wbuf) == AM_ERROR_SUCCESS);
            len = 0u;
            assert(PackageFamilyNameFromFullName(pi->package_full_name, &len, NULL) == AM_ERROR_INSUFFICIENT_BUFFER);
            assert(PackageFamilyNameFromFullName(pi->package_full_name, &len, wbuf) == AM_ERROR_SUCCESS);
            id_len = 0u;
            assert(PackageIdFromFullName(pi->package_full_name, 0u, &id_len, NULL) == AM_ERROR_INSUFFICIENT_BUFFER);
            assert(PackageIdFromFullName(pi->package_full_name, 0u, &id_len, id_buf) == AM_ERROR_SUCCESS);
        }

        len = 0u;
        assert(GetCurrentApplicationUserModelId(&len, NULL) == AM_ERROR_INSUFFICIENT_BUFFER);
        assert(GetCurrentApplicationUserModelId(&len, wbuf) == AM_ERROR_SUCCESS);
        assert(GetApplicationUserModelId(NULL, &len, wbuf) == AM_ERROR_SUCCESS);
        assert(AppPolicyGetProcessTerminationMethod(NULL, &policy) == AM_ERROR_SUCCESS && policy == 0);
        assert(AppPolicyGetThreadInitializationType(NULL, &policy) == AM_ERROR_SUCCESS && policy == 0);
        assert(AppPolicyGetWindowingModel(NULL, &policy) == AM_ERROR_SUCCESS && policy == 2);
        assert(AppPolicyGetShowDeveloperDiagnostic(NULL, &policy) == AM_ERROR_SUCCESS && policy == 0);
        assert(AppPolicyGetCreateFileAccess(NULL, &policy) == AM_ERROR_SUCCESS && policy == 0);
    }

    /* Core UWP/WinRT activation factories */
    {
        static const uint16_t c_pkg[] = {'W', 'i', 'n', 'd', 'o', 'w', 's', '.', 'A', 'p', 'p',
                                         'l', 'i', 'c', 'a', 't', 'i', 'o', 'n', 'M', 'o', 'd',
                                         'e', 'l', '.', 'P', 'a', 'c', 'k', 'a', 'g', 'e', 0u};
        static const uint16_t c_appd[] = {'A', 'p', 'p', 'l', 'i', 'c', 'a', 't',
                                          'i', 'o', 'n', 'D', 'a', 't', 'a', 0u};
        static const uint16_t c_glob[] = {'G', 'l', 'o', 'b', 'a', 'l', 'i', 'z', 'a', 't', 'i', 'o', 'n',
                                          'P', 'r', 'e', 'f', 'e', 'r', 'e', 'n', 'c', 'e', 's', 0u};
        static const uint16_t c_web[] = {'W', 'e', 'b', 'A', 'u', 't', 'h', 'e', 'n', 't', 'i', 'c', 'a', 't', 'i',
                                         'o', 'n', 'C', 'o', 'r', 'e', 'M', 'a', 'n', 'a', 'g', 'e', 'r', 0u};
        static const uint16_t c_view[] = {'A', 'p', 'p', 'l', 'i', 'c', 'a', 't',
                                          'i', 'o', 'n', 'V', 'i', 'e', 'w', 0u};
        static const uint16_t c_net[] = {'N', 'e', 't', 'w', 'o', 'r', 'k', 'I', 'n', 'f',
                                         'o', 'r', 'm', 'a', 't', 'i', 'o', 'n', 0u};
        void* hc = NULL;

        /* Package */
        assert(test_win_create_string(c_pkg, 32u, &hc) == 0);
        assert(DllGetActivationFactory(hc, &statics) == 0 && statics != NULL);
        {
            void** sv = *(void***)statics;
            assert(((GetObjFn)(uintptr_t)sv[6])(statics, &obj) == 0 && obj != NULL);
            void** pv = *(void***)obj;
            assert(((GetObjFn)(uintptr_t)pv[6])(obj, &res) == 0 && res != NULL);
            void** iv = *(void***)res;
            assert(((GetU32Fn)(uintptr_t)iv[8])(res, &u) == 0 && u == AM_PROCESSOR_ARCH_AMD64);
            assert(((GetObjFn)(uintptr_t)iv[12])(res, &htmp) == 0 && htmp != NULL);
            test_win_delete_string(htmp);
            htmp = NULL;
            release_com(res);
            release_com(obj);
            release_com(statics);
        }
        test_win_delete_string(hc);

        /* ApplicationData -> LocalFolder */
        assert(test_win_create_string(c_appd, 15u, &hc) == 0);
        assert(DllGetActivationFactory(hc, &statics) == 0 && statics != NULL);
        {
            void** sv = *(void***)statics;
            assert(((GetObjFn)(uintptr_t)sv[6])(statics, &obj) == 0 && obj != NULL);
            void** av = *(void***)obj;
            assert(((GetObjFn)(uintptr_t)av[9])(obj, &res) == 0 && res != NULL);
            void** fv = *(void***)res;
            assert(((GetObjFn)(uintptr_t)fv[12])(res, &htmp) == 0 && htmp != NULL);
            test_win_delete_string(htmp);
            htmp = NULL;
            release_com(res);
            release_com(obj);
            release_com(statics);
        }
        test_win_delete_string(hc);

        /* GlobalizationPreferences */
        assert(test_win_create_string(c_glob, 24u, &hc) == 0);
        assert(DllGetActivationFactory(hc, &statics) == 0 && statics != NULL);
        {
            void** sv = *(void***)statics;
            assert(((GetObjFn)(uintptr_t)sv[8])(statics, &obj) == 0 && obj != NULL);
            void** vv = *(void***)obj;
            assert(((GetU32Fn)(uintptr_t)vv[7])(obj, &u) == 0 && u == 1u);
            assert(((VvGetAtFn)(uintptr_t)vv[6])(obj, 0u, &htmp) == 0 && htmp != NULL);
            assert(((GetObjFn)(uintptr_t)sv[9])(statics, &htmp2) == 0 && htmp2 != NULL);
            test_win_delete_string(htmp);
            test_win_delete_string(htmp2);
            htmp = htmp2 = NULL;
            release_com(obj);
            release_com(statics);
        }
        test_win_delete_string(hc);

        /* WebAuthenticationCoreManager */
        assert(test_win_create_string(c_web, 28u, &hc) == 0);
        assert(DllGetActivationFactory(hc, &statics) == 0 && statics != NULL);
        {
            void** sv = *(void***)statics;
            assert(((ReqTokenFn)(uintptr_t)sv[8])(statics, NULL, &op) == 0 && op != NULL);
            void** ov = *(void***)op;
            assert(((GetAsyncResFn)(uintptr_t)ov[8])(op, &res) == 0 && res != NULL);
            void** rv = *(void***)res;
            assert(((GetU32Fn)(uintptr_t)rv[7])(res, &u) == 0 && u == 0u);
            release_com(res);
            release_com(op);
            release_com(statics);
        }
        test_win_delete_string(hc);

        /* ApplicationView fullscreen toggle */
        assert(test_win_create_string(c_view, 15u, &hc) == 0);
        assert(DllGetActivationFactory(hc, &statics) == 0 && statics != NULL);
        {
            void** sv = *(void***)statics;
            assert(((GetObjFn)(uintptr_t)sv[6])(statics, &obj) == 0 && obj != NULL);
            void** av = *(void***)obj;
            assert(((GetU8Fn)(uintptr_t)av[6])(obj, &b) == 0 && b == 0u);
            assert(((GetU8Fn)(uintptr_t)av[7])(obj, &b) == 0 && b == 1u);
            assert(((GetU8Fn)(uintptr_t)av[6])(obj, &b) == 0 && b == 1u);
            assert(((VoidHrFn)(uintptr_t)av[8])(obj) == 0);
            assert(((GetU8Fn)(uintptr_t)av[6])(obj, &b) == 0 && b == 0u);
            release_com(obj);
            release_com(statics);
        }
        test_win_delete_string(hc);

        /* NetworkInformation -> InternetAccess (3) */
        assert(test_win_create_string(c_net, 18u, &hc) == 0);
        assert(DllGetActivationFactory(hc, &statics) == 0 && statics != NULL);
        {
            void** sv = *(void***)statics;
            assert(((GetObjFn)(uintptr_t)sv[7])(statics, &obj) == 0 && obj != NULL);
            void** cv = *(void***)obj;
            assert(((GetU32Fn)(uintptr_t)cv[7])(obj, &u) == 0 && u == 3u);
            release_com(obj);
            release_com(statics);
        }
        test_win_delete_string(hc);
    }

    test_win_delete_string(hcls_store);
    test_win_delete_string(hcls_cur_app);
    test_win_delete_string(hcls_gamebar);
    test_win_delete_string(hcls_overlay);
    test_win_delete_string(hcls_gamelist);

    assert(DllCanUnloadNow() == 1);
    assert(g_live_allocs == 0);
    assert(g_hstr_allocs == 0);
    printf("appmodel_winrt_unit_test: ALL PASSED\n");
    return 0;
}
