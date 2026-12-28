// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

extern void OutputDebugStringA(const char* msg);
static uint64_t g_next_handle = 1u;
static uint64_t g_curl_ver_info[16];

typedef struct KraitHcAsyncBlock {
    void* queue;
    void* context;
    void (*callback)(struct KraitHcAsyncBlock* async);
    uint8_t internal[32];
} KraitHcAsyncBlock;

static void hc_complete_async(KraitHcAsyncBlock* async) {
    if (async && async->callback) {
        async->callback(async);
    }
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:http] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

void curl_easy_cleanup(void* a) {
    (void)a;
}
void* curl_easy_duphandle(void* h) {
    (void)h;
    return (void*)(uintptr_t)(g_next_handle++);
}
int32_t curl_easy_escape(void) {
    return 0;
}
int32_t curl_easy_getinfo(void) {
    return 0;
}
void* curl_easy_init(void) {
    return (void*)(uintptr_t)(g_next_handle++);
}
int32_t curl_easy_perform(void) {
    return 0;
}
void curl_easy_reset(void* a) {
    (void)a;
}
int32_t curl_easy_setopt(void) {
    return 0;
}
const char* curl_easy_strerror(int32_t c) {
    (void)c;
    return "ok";
}
int32_t curl_easy_unescape(void) {
    return 0;
}
int32_t curl_escape(void) {
    return 0;
}
int32_t curl_formadd(void) {
    return 0;
}
int32_t curl_formfree(void) {
    return 0;
}
int32_t curl_formget(void) {
    return 0;
}
void curl_free(void* a) {
    (void)a;
}
int32_t curl_getdate(void) {
    return 0;
}
void curl_global_cleanup(void* a) {
    (void)a;
}
int32_t curl_global_init(void) {
    return 0;
}
int32_t curl_global_init_mem(void) {
    return 0;
}
int32_t curl_global_sslset(void) {
    return 0;
}
void* curl_mime_addpart(void* m) {
    (void)m;
    return (void*)(uintptr_t)(g_next_handle++);
}
int32_t curl_mime_data(void) {
    return 0;
}
int32_t curl_mime_data_cb(void) {
    return 0;
}
int32_t curl_mime_encoder(void) {
    return 0;
}
int32_t curl_mime_filedata(void) {
    return 0;
}
int32_t curl_mime_filename(void) {
    return 0;
}
void curl_mime_free(void* a) {
    (void)a;
}
int32_t curl_mime_headers(void) {
    return 0;
}
void* curl_mime_init(void* h) {
    (void)h;
    return (void*)(uintptr_t)(g_next_handle++);
}
int32_t curl_mime_name(void) {
    return 0;
}
int32_t curl_mime_subparts(void) {
    return 0;
}
int32_t curl_mime_type(void) {
    return 0;
}
int32_t curl_multi_add_handle(void) {
    return 0;
}
void curl_multi_cleanup(void* a) {
    (void)a;
}
int32_t curl_multi_info_read(void) {
    return 0;
}
void* curl_multi_init(void) {
    return (void*)(uintptr_t)(g_next_handle++);
}
int32_t curl_multi_perform(void) {
    return 0;
}
int32_t curl_multi_poll(void) {
    return 0;
}
int32_t curl_multi_remove_handle(void) {
    return 0;
}
int32_t curl_multi_setopt(void) {
    return 0;
}
const char* curl_multi_strerror(int32_t c) {
    (void)c;
    return "ok";
}
int32_t curl_multi_wait(void) {
    return 0;
}
int32_t curl_multi_wakeup(void) {
    return 0;
}
void curl_share_cleanup(void* a) {
    (void)a;
}
void* curl_share_init(void) {
    return (void*)(uintptr_t)(g_next_handle++);
}
int32_t curl_share_setopt(void) {
    return 0;
}
const char* curl_share_strerror(int32_t c) {
    (void)c;
    return "ok";
}
void* curl_slist_append(void* list, const char* s) {
    (void)s;
    return list ? list : (void*)(uintptr_t)(g_next_handle++);
}
void curl_slist_free_all(void* a) {
    (void)a;
}
int32_t curl_unescape(void) {
    return 0;
}
void* curl_url(void) {
    return (void*)(uintptr_t)(g_next_handle++);
}
void curl_url_cleanup(void* a) {
    (void)a;
}
void* curl_url_dup(void* h) {
    (void)h;
    return (void*)(uintptr_t)(g_next_handle++);
}
int32_t curl_url_get(void) {
    return 0;
}
int32_t curl_url_set(void) {
    return 0;
}
const char* curl_version(void) {
    return "libcurl/8.0.0-krait";
}
const void* curl_version_info(int32_t age) {
    (void)age;
    return &g_curl_ver_info;
}
int32_t xcurl_global_init_mem(void) {
    return 0;
}
int32_t xcurl_global_resume(void) {
    return 0;
}
int32_t xcurl_global_set_request_limit(void) {
    return 0;
}
int32_t xcurl_global_suspend(void) {
    return 0;
}

int32_t HCAddCallRoutedHandler(void) {
    return 0;
}
int32_t HCAddWebSocketRoutedHandler(void) {
    return 0;
}
int32_t HCCleanup(void) {
    return 0;
}
int32_t HCCleanupAsync(KraitHcAsyncBlock* p0) {
    hc_complete_async(p0);
    return 0;
}
int32_t HCGetHttpCallPerformFunction(void) {
    return 0;
}
int32_t HCGetLibVersion(const char** out) {
    if (out) {
        *out = "2.0.0-krait";
    }
    return 0;
}
int32_t HCGetWebSocketConnectResult(KraitHcAsyncBlock* p0, void* p1) {
    (void)p0;
    (void)p1;
    return 0;
}
int32_t HCGetWebSocketFunctions(void) {
    return 0;
}
int32_t HCGetWebSocketSendMessageResult(KraitHcAsyncBlock* p0, void* p1) {
    (void)p0;
    (void)p1;
    return 0;
}
int32_t HCHttpCallCloseHandle(void* h) {
    (void)h;
    return 0;
}
int32_t HCHttpCallCreate(void** out) {
    if (out) {
        *out = (void*)(uintptr_t)(g_next_handle++);
    }
    return 0;
}
int32_t HCHttpCallDuplicateHandle(void) {
    return 0;
}
int32_t HCHttpCallGetContext(void) {
    return 0;
}
int32_t HCHttpCallGetId(void) {
    return 0;
}
int32_t HCHttpCallGetRequestUrl(void) {
    return 0;
}
int32_t HCHttpCallPerformAsync(void* p0, KraitHcAsyncBlock* p1) {
    (void)p0;
    hc_complete_async(p1);
    return 0;
}
int32_t HCHttpCallRequestEnableGzipCompression(void) {
    return 0;
}
int32_t HCHttpCallRequestGetHeader(void) {
    return 0;
}
int32_t HCHttpCallRequestGetHeaderAtIndex(void) {
    return 0;
}
int32_t HCHttpCallRequestGetNumHeaders(void) {
    return 0;
}
int32_t HCHttpCallRequestGetRequestBodyBytes(void) {
    return 0;
}
int32_t HCHttpCallRequestGetRequestBodyReadFunction(void) {
    return 0;
}
int32_t HCHttpCallRequestGetRequestBodyString(void) {
    return 0;
}
int32_t HCHttpCallRequestGetRetryAllowed(void) {
    return 0;
}
int32_t HCHttpCallRequestGetRetryCacheId(void) {
    return 0;
}
int32_t HCHttpCallRequestGetRetryDelay(void) {
    return 0;
}
int32_t HCHttpCallRequestGetTimeout(void) {
    return 0;
}
int32_t HCHttpCallRequestGetTimeoutWindow(void) {
    return 0;
}
int32_t HCHttpCallRequestGetUrl(void) {
    return 0;
}
int32_t HCHttpCallRequestSetHeader(void) {
    return 0;
}
int32_t HCHttpCallRequestSetRequestBodyBytes(void) {
    return 0;
}
int32_t HCHttpCallRequestSetRequestBodyReadFunction(void) {
    return 0;
}
int32_t HCHttpCallRequestSetRequestBodyString(void) {
    return 0;
}
int32_t HCHttpCallRequestSetRetryAllowed(void) {
    return 0;
}
int32_t HCHttpCallRequestSetRetryCacheId(void) {
    return 0;
}
int32_t HCHttpCallRequestSetRetryDelay(void) {
    return 0;
}
int32_t HCHttpCallRequestSetSSLValidation(void) {
    return 0;
}
int32_t HCHttpCallRequestSetTimeout(void) {
    return 0;
}
int32_t HCHttpCallRequestSetTimeoutWindow(void) {
    return 0;
}
int32_t HCHttpCallRequestSetUrl(void) {
    return 0;
}
int32_t HCHttpCallResponseAppendResponseBodyBytes(void) {
    return 0;
}
int32_t HCHttpCallResponseGetHeader(void) {
    return 0;
}
int32_t HCHttpCallResponseGetHeaderAtIndex(void) {
    return 0;
}
int32_t HCHttpCallResponseGetNetworkErrorCode(void) {
    return 0;
}
int32_t HCHttpCallResponseGetNumHeaders(void) {
    return 0;
}
int32_t HCHttpCallResponseGetPlatformNetworkErrorMessage(void) {
    return 0;
}
int32_t HCHttpCallResponseGetResponseBodyBytes(void) {
    return 0;
}
int32_t HCHttpCallResponseGetResponseBodyBytesSize(void) {
    return 0;
}
int32_t HCHttpCallResponseGetResponseBodyWriteFunction(void) {
    return 0;
}
int32_t HCHttpCallResponseGetResponseString(void) {
    return 0;
}
int32_t HCHttpCallResponseGetStatusCode(void) {
    return 0;
}
int32_t HCHttpCallResponseSetGzipCompressed(void) {
    return 0;
}
int32_t HCHttpCallResponseSetHeader(void) {
    return 0;
}
int32_t HCHttpCallResponseSetHeaderWithLength(void) {
    return 0;
}
int32_t HCHttpCallResponseSetNetworkErrorCode(void) {
    return 0;
}
int32_t HCHttpCallResponseSetPlatformNetworkErrorMessage(void) {
    return 0;
}
int32_t HCHttpCallResponseSetResponseBodyBytes(void) {
    return 0;
}
int32_t HCHttpCallResponseSetResponseBodyWriteFunction(void) {
    return 0;
}
int32_t HCHttpCallResponseSetStatusCode(void) {
    return 0;
}
int32_t HCHttpCallSetContext(void) {
    return 0;
}
int32_t HCHttpCallSetTracing(void) {
    return 0;
}
int32_t HCHttpDisableAssertsForSSLValidationInDevSandboxes(void) {
    return 0;
}
int32_t HCInitialize(void) {
    return 0;
}
int32_t HCIsInitialized(void) {
    return 0;
}
int32_t HCMemGetFunctions(void) {
    return 0;
}
int32_t HCMemSetFunctions(void) {
    return 0;
}
int32_t HCMockAddMock(void) {
    return 0;
}
int32_t HCMockCallCloseHandle(void* h) {
    (void)h;
    return 0;
}
int32_t HCMockCallCreate(void** out) {
    if (out) {
        *out = (void*)(uintptr_t)(g_next_handle++);
    }
    return 0;
}
int32_t HCMockCallDuplicateHandle(void) {
    return 0;
}
int32_t HCMockClearMocks(void) {
    return 0;
}
int32_t HCMockRemoveMock(void) {
    return 0;
}
int32_t HCMockResponseSetHeader(void) {
    return 0;
}
int32_t HCMockResponseSetNetworkErrorCode(void) {
    return 0;
}
int32_t HCMockResponseSetResponseBodyBytes(void) {
    return 0;
}
int32_t HCMockResponseSetStatusCode(void) {
    return 0;
}
int32_t HCMockSetMockMatchedCallback(void) {
    return 0;
}
int32_t HCRemoveCallRoutedHandler(void) {
    return 0;
}
int32_t HCRemoveWebSocketRoutedHandler(void) {
    return 0;
}
int32_t HCSetGlobalProxy(void) {
    return 0;
}
int32_t HCSetHttpCallPerformFunction(void) {
    return 0;
}
int32_t HCSetWebSocketFunctions(void) {
    return 0;
}
int32_t HCSettingsGetTraceLevel(void) {
    return 0;
}
int32_t HCSettingsSetTraceLevel(void) {
    return 0;
}
int32_t HCTraceCleanup(void* h) {
    (void)h;
    return 0;
}
int32_t HCTraceImplMessage(void) {
    return 0;
}
int32_t HCTraceImplMessage_v(void) {
    return 0;
}
int32_t HCTraceImplScopeId(void) {
    return 0;
}
int32_t HCTraceInit(void) {
    return 0;
}
int32_t HCTraceSetClientCallback(void) {
    return 0;
}
int32_t HCTraceSetEtwEnabled(void) {
    return 0;
}
int32_t HCTraceSetPlatformCallbacks(void) {
    return 0;
}
int32_t HCTraceSetTraceToDebugger(void) {
    return 0;
}
int32_t HCWebSocketCloseHandle(void* h) {
    (void)h;
    return 0;
}
int32_t HCWebSocketConnectAsync(const char* p0, const char* p1, void* p2, KraitHcAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    hc_complete_async(p3);
    return 0;
}
int32_t HCWebSocketCreate(void** out) {
    if (out) {
        *out = (void*)(uintptr_t)(g_next_handle++);
    }
    return 0;
}
int32_t HCWebSocketDisconnect(void) {
    return 0;
}
int32_t HCWebSocketDuplicateHandle(void) {
    return 0;
}
int32_t HCWebSocketGetBinaryMessageFragmentEventFunction(void) {
    return 0;
}
int32_t HCWebSocketGetEventFunctions(void) {
    return 0;
}
int32_t HCWebSocketGetHeader(void) {
    return 0;
}
int32_t HCWebSocketGetHeaderAtIndex(void) {
    return 0;
}
int32_t HCWebSocketGetNumHeaders(void) {
    return 0;
}
int32_t HCWebSocketGetProxyUri(void) {
    return 0;
}
int32_t HCWebSocketSendBinaryMessageAsync(void* p0, const uint8_t* p1, uint32_t p2, KraitHcAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    hc_complete_async(p3);
    return 0;
}
int32_t HCWebSocketSendMessageAsync(void* p0, const char* p1, KraitHcAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    hc_complete_async(p2);
    return 0;
}
int32_t HCWebSocketSetBinaryMessageFragmentEventFunction(void) {
    return 0;
}
int32_t HCWebSocketSetHeader(void) {
    return 0;
}
int32_t HCWebSocketSetMaxReceiveBufferSize(void) {
    return 0;
}
int32_t HCWebSocketSetProxyUri(void) {
    return 0;
}
int32_t HCWinHttpResume(void) {
    return 0;
}
int32_t HCWinHttpSuspend(void) {
    return 0;
}
