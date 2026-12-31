// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

#include "krait_async_pe.h"

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, size_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* ptr);
extern void OutputDebugStringA(const char* msg);

static const uint32_t kHcMagicCall = 0x48434341u;
static const int32_t kHcHrInvalidArg = (int32_t)0x80070057u;
static const int32_t kHcHrOutOfMemory = (int32_t)0x8007000Eu;
static const char kHcEmptyJson[] = "{}";

typedef int32_t (*KraitHcResponseWriteFn)(void* call, const uint8_t* src, size_t bytes_available, void* ctx);

typedef struct KraitHcCall {
    uint32_t magic;
    int32_t ref_count;
    uint64_t id;
    void* context;
    char method[16];
    char url[512];
    uint32_t status_code;
    int32_t network_error_code;
    uint32_t platform_network_error_code;
    KraitHcResponseWriteFn write_fn;
    void* write_ctx;
} KraitHcCall;

static uint64_t g_next_handle = 1u;
static uint64_t g_next_call_id = 1u;
static uint8_t g_hc_initialized = 0u;
static const char* const g_curl_protocols[] = {"http", "https", (const char*)0};

typedef struct KraitCurlVersionInfoData {
    int32_t age;
    const char* version;
    uint32_t version_num;
    const char* host;
    int32_t features;
    const char* ssl_version;
    long ssl_version_num;
    const char* libz_version;
    const char* const* protocols;
    const char* ares;
    int32_t ares_num;
    const char* libidn;
    int32_t iconv_ver_num;
    const char* libssh_version;
    uint32_t brotli_ver_num;
    const char* brotli_version;
    uint32_t nghttp2_version;
    const char* nghttp2_ver_str;
    const char* quic_version;
} KraitCurlVersionInfoData;

static const KraitCurlVersionInfoData g_curl_ver_info = {
    7,                   /* CURLVERSION_EIGHTH */
    "8.0.0-krait",       /* version */
    0x080000u,           /* version_num */
    "x86_64-pc-windows", /* host */
    0,                   /* features */
    "none",              /* ssl_version */
    0,                   /* ssl_version_num */
    "none",              /* libz_version */
    g_curl_protocols,    /* protocols */
    (const char*)0,      /* ares */
    0,                   /* ares_num */
    (const char*)0,      /* libidn */
    0,                   /* iconv_ver_num */
    (const char*)0,      /* libssh_version */
    0u,                  /* brotli_ver_num */
    (const char*)0,      /* brotli_version */
    0u,                  /* nghttp2_version */
    (const char*)0,      /* nghttp2_ver_str */
    (const char*)0       /* quic_version */
};

static void hc_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static void hc_strcpy(char* dst, size_t cap, const char* src) {
    size_t i = 0u;
    if (!dst || cap == 0u) {
        return;
    }
    if (src) {
        while (src[i] != '\0' && i + 1u < cap) {
            dst[i] = src[i];
            ++i;
        }
    }
    dst[i] = '\0';
}

typedef struct KraitHcAsyncBlock {
    void* queue;
    void* context;
    void (*callback)(struct KraitHcAsyncBlock* async);
    uint8_t internal[32];
} KraitHcAsyncBlock;

static void hc_complete_async(KraitHcAsyncBlock* async) {
    krait_pe_async_complete((KraitPeAsyncBlock*)async, 0, 0u);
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
    return (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
}
static size_t hc_strlen(const char* s);

static int hc_is_unreserved_url_char(uint8_t c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '_' ||
           c == '.' || c == '~';
}

char* curl_easy_escape(void* handle, const char* string, int32_t length) {
    static const char kHex[] = "0123456789ABCDEF";
    size_t in_len;
    size_t out_len = 0u;
    size_t i;
    char* out;
    size_t pos = 0u;
    void* heap = GetProcessHeap();
    (void)handle;
    if (!string || !heap) {
        return (char*)0;
    }
    if (length < 0) {
        return (char*)0;
    }
    in_len = (length == 0) ? hc_strlen(string) : (size_t)length;
    if (in_len > ((size_t)-1 - 1u) / 3u) {
        return (char*)0;
    }
    for (i = 0u; i < in_len; ++i) {
        out_len += hc_is_unreserved_url_char((uint8_t)string[i]) ? 1u : 3u;
    }
    out = (char*)HeapAlloc(heap, 8u, out_len + 1u);
    if (!out) {
        return (char*)0;
    }
    for (i = 0u; i < in_len; ++i) {
        uint8_t c = (uint8_t)string[i];
        if (hc_is_unreserved_url_char(c)) {
            out[pos++] = (char)c;
        } else {
            out[pos++] = '%';
            out[pos++] = kHex[(c >> 4) & 0xFu];
            out[pos++] = kHex[c & 0xFu];
        }
    }
    out[pos] = '\0';
    return out;
}
int32_t curl_easy_getinfo(void* handle, int32_t info, void* out) {
    uint32_t type = ((uint32_t)info) & 0x00F00000u;
    (void)handle;
    if (!out) {
        return 43; /* CURLE_BAD_FUNCTION_ARGUMENT */
    }
    switch (type) {
    case 0x00200000u: /* CURLINFO_LONG (4 bytes on Win64 LLP64) */
        hc_zero(out, sizeof(int32_t));
        return 0;
    case 0x00100000u: /* CURLINFO_STRING */
    case 0x00300000u: /* CURLINFO_DOUBLE */
    case 0x00400000u: /* CURLINFO_SLIST */
    case 0x00500000u: /* CURLINFO_SOCKET */
    case 0x00600000u: /* CURLINFO_OFF_T */
        hc_zero(out, sizeof(uint64_t));
        return 0;
    default:
        return 48; /* CURLE_UNKNOWN_OPTION */
    }
}
void* curl_easy_init(void) {
    return (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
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
    void* heap = GetProcessHeap();
    if (a && heap) {
        HeapFree(heap, 0u, a);
    }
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
    return (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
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
    return (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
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
void* curl_multi_info_read(void* multi, int32_t* msgs_in_queue) {
    (void)multi;
    if (msgs_in_queue) {
        *msgs_in_queue = 0;
    }
    return (void*)0;
}
void* curl_multi_init(void) {
    return (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
}
int32_t curl_multi_perform(void* multi, int32_t* running_handles) {
    (void)multi;
    if (running_handles) {
        *running_handles = 0;
    }
    return 0;
}
int32_t curl_multi_poll(void* multi, void* extra_fds, uint32_t extra_nfds, int32_t timeout_ms, int32_t* numfds) {
    (void)multi;
    (void)extra_fds;
    (void)extra_nfds;
    (void)timeout_ms;
    if (numfds) {
        *numfds = 0;
    }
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
int32_t curl_multi_wait(void* multi, void* extra_fds, uint32_t extra_nfds, int32_t timeout_ms, int32_t* numfds) {
    (void)multi;
    (void)extra_fds;
    (void)extra_nfds;
    (void)timeout_ms;
    if (numfds) {
        *numfds = 0;
    }
    return 0;
}
int32_t curl_multi_wakeup(void) {
    return 0;
}
void curl_share_cleanup(void* a) {
    (void)a;
}
typedef struct KraitCurlSlist {
    char* data;
    struct KraitCurlSlist* next;
} KraitCurlSlist;

static size_t hc_strlen(const char* s) {
    size_t n = 0u;
    if (!s) {
        return 0u;
    }
    while (s[n] != '\0') {
        ++n;
    }
    return n;
}

typedef struct KraitHcWsResult {
    void* websocket;
    int32_t error_code;
    uint32_t platform_error_code;
} KraitHcWsResult;
_Static_assert(sizeof(KraitHcWsResult) == 16u, "HCWebSocketCompletionResult ABI size");

void* curl_share_init(void) {
    return (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
}
int32_t curl_share_setopt(void) {
    return 0;
}
const char* curl_share_strerror(int32_t c) {
    (void)c;
    return "ok";
}
void* curl_slist_append(void* list, const char* s) {
    void* heap = GetProcessHeap();
    const char* src = s ? s : "";
    size_t len = hc_strlen(src);
    KraitCurlSlist* node;
    char* copy;
    size_t i;
    if (!heap) {
        return (void*)0;
    }
    node = (KraitCurlSlist*)HeapAlloc(heap, 8u, sizeof(KraitCurlSlist));
    if (!node) {
        return (void*)0;
    }
    copy = (char*)HeapAlloc(heap, 8u, len + 1u);
    if (!copy) {
        HeapFree(heap, 0u, node);
        return (void*)0;
    }
    for (i = 0u; i <= len; ++i) {
        copy[i] = src[i];
    }
    node->data = copy;
    node->next = (KraitCurlSlist*)0;
    if (!list) {
        return node;
    }
    {
        KraitCurlSlist* tail = (KraitCurlSlist*)list;
        while (tail->next) {
            tail = tail->next;
        }
        tail->next = node;
    }
    return list;
}
void curl_slist_free_all(void* a) {
    void* heap = GetProcessHeap();
    KraitCurlSlist* cur = (KraitCurlSlist*)a;
    if (!heap) {
        return;
    }
    while (cur) {
        KraitCurlSlist* next = cur->next;
        if (cur->data) {
            HeapFree(heap, 0u, cur->data);
        }
        HeapFree(heap, 0u, cur);
        cur = next;
    }
}
int32_t curl_unescape(void) {
    return 0;
}
void* curl_url(void) {
    return (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
}
void curl_url_cleanup(void* a) {
    (void)a;
}
void* curl_url_dup(void* h) {
    (void)h;
    return (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
}
int32_t curl_url_get(void* handle, int32_t what, char** part, uint32_t flags) {
    (void)handle;
    (void)what;
    (void)flags;
    if (part) {
        *part = (char*)0;
    }
    return 11; /* CURLUE_NO_PART */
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
    g_hc_initialized = 0u;
    return 0;
}
int32_t HCCleanupAsync(KraitHcAsyncBlock* p0) {
    hc_complete_async(p0);
    return 0;
}
int32_t HCGetHttpCallPerformFunction(void** perform_func, void** context) {
    if (perform_func) {
        *perform_func = (void*)0;
    }
    if (context) {
        *context = (void*)0;
    }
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
    if (p1) {
        hc_zero(p1, sizeof(KraitHcWsResult));
    }
    return 0;
}
int32_t HCGetWebSocketFunctions(void** connect_fn, void** send_fn, void** send_bin_fn, void** disconnect_fn,
                                void** context) {
    if (connect_fn) {
        *connect_fn = (void*)0;
    }
    if (send_fn) {
        *send_fn = (void*)0;
    }
    if (send_bin_fn) {
        *send_bin_fn = (void*)0;
    }
    if (disconnect_fn) {
        *disconnect_fn = (void*)0;
    }
    if (context) {
        *context = (void*)0;
    }
    return 0;
}
int32_t HCGetWebSocketSendMessageResult(KraitHcAsyncBlock* p0, void* p1) {
    (void)p0;
    if (p1) {
        hc_zero(p1, sizeof(KraitHcWsResult));
    }
    return 0;
}
int32_t HCHttpCallCloseHandle(void* h) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    if (__atomic_sub_fetch(&call->ref_count, 1, __ATOMIC_ACQ_REL) <= 0) {
        call->magic = 0u;
        HeapFree(GetProcessHeap(), 0u, call);
    }
    return 0;
}
int32_t HCHttpCallCreate(void** out) {
    KraitHcCall* call;
    if (!out) {
        return kHcHrInvalidArg;
    }
    call = (KraitHcCall*)HeapAlloc(GetProcessHeap(), 8u, sizeof(KraitHcCall));
    if (!call) {
        return kHcHrOutOfMemory;
    }
    call->magic = kHcMagicCall;
    call->ref_count = 1;
    call->id = __atomic_fetch_add(&g_next_call_id, 1u, __ATOMIC_ACQ_REL);
    call->status_code = 200u;
    call->network_error_code = 0;
    call->platform_network_error_code = 0u;
    hc_strcpy(call->method, sizeof(call->method), "GET");
    *out = call;
    return 0;
}
void* HCHttpCallDuplicateHandle(void* h) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return 0;
    }
    __atomic_add_fetch(&call->ref_count, 1, __ATOMIC_ACQ_REL);
    return call;
}
int32_t HCHttpCallGetContext(void* h, void** out_ctx) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !out_ctx) {
        return kHcHrInvalidArg;
    }
    *out_ctx = call->context;
    return 0;
}
uint64_t HCHttpCallGetId(void* h) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return 0u;
    }
    return call->id;
}
int32_t HCHttpCallGetRequestUrl(void* h, const char** out_url) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !out_url) {
        return kHcHrInvalidArg;
    }
    *out_url = call->url;
    return 0;
}
int32_t HCHttpCallPerformAsync(void* p0, KraitHcAsyncBlock* p1) {
    KraitHcCall* call = (KraitHcCall*)p0;
    if (call && call->magic == kHcMagicCall && call->write_fn) {
        (void)call->write_fn(p0, (const uint8_t*)kHcEmptyJson, 2u, call->write_ctx);
    }
    hc_complete_async(p1);
    return 0;
}
int32_t HCHttpCallRequestEnableGzipCompression(void) {
    return 0;
}
int32_t HCHttpCallRequestGetHeader(void* h, const char* name, const char** value) {
    (void)h;
    (void)name;
    if (value) {
        *value = (const char*)0;
    }
    return 0;
}
int32_t HCHttpCallRequestGetHeaderAtIndex(void* h, uint32_t idx, const char** name, const char** value) {
    (void)h;
    (void)idx;
    if (name) {
        *name = (const char*)0;
    }
    if (value) {
        *value = (const char*)0;
    }
    return kHcHrInvalidArg;
}
int32_t HCHttpCallRequestGetNumHeaders(void* h, uint32_t* count) {
    (void)h;
    if (count) {
        *count = 0u;
    }
    return 0;
}
int32_t HCHttpCallRequestGetRequestBodyBytes(void* h, const uint8_t** body, uint32_t* body_size) {
    (void)h;
    if (body) {
        *body = (const uint8_t*)0;
    }
    if (body_size) {
        *body_size = 0u;
    }
    return 0;
}
int32_t HCHttpCallRequestGetRequestBodyReadFunction(void* h, void** read_fn, void** context) {
    (void)h;
    if (read_fn) {
        *read_fn = (void*)0;
    }
    if (context) {
        *context = (void*)0;
    }
    return 0;
}
int32_t HCHttpCallRequestGetRequestBodyString(void* h, const char** body) {
    (void)h;
    if (body) {
        *body = "";
    }
    return 0;
}
int32_t HCHttpCallRequestGetRetryAllowed(void* h, uint8_t* allowed) {
    (void)h;
    if (allowed) {
        *allowed = 0u;
    }
    return 0;
}
int32_t HCHttpCallRequestGetRetryCacheId(void* h, uint32_t* cache_id) {
    (void)h;
    if (cache_id) {
        *cache_id = 0u;
    }
    return 0;
}
int32_t HCHttpCallRequestGetRetryDelay(void* h, uint32_t* delay_secs) {
    (void)h;
    if (delay_secs) {
        *delay_secs = 0u;
    }
    return 0;
}
int32_t HCHttpCallRequestGetTimeout(void* h, uint32_t* timeout_secs) {
    (void)h;
    if (timeout_secs) {
        *timeout_secs = 30u;
    }
    return 0;
}
int32_t HCHttpCallRequestGetTimeoutWindow(void* h, uint32_t* window_secs) {
    (void)h;
    if (window_secs) {
        *window_secs = 20u;
    }
    return 0;
}
int32_t HCHttpCallRequestGetUrl(void* h, const char** out_method, const char** out_url) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    if (out_method) {
        *out_method = call->method;
    }
    if (out_url) {
        *out_url = call->url;
    }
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
int32_t HCHttpCallRequestSetUrl(void* h, const char* method, const char* url) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !method || !url) {
        return kHcHrInvalidArg;
    }
    hc_strcpy(call->method, sizeof(call->method), method);
    hc_strcpy(call->url, sizeof(call->url), url);
    return 0;
}
int32_t HCHttpCallResponseAppendResponseBodyBytes(void) {
    return 0;
}
int32_t HCHttpCallResponseGetHeader(void* h, const char* name, const char** out_val) {
    (void)h;
    (void)name;
    if (out_val) {
        *out_val = 0;
    }
    return 0;
}
int32_t HCHttpCallResponseGetHeaderAtIndex(void* h, uint32_t idx, const char** out_name, const char** out_val) {
    (void)h;
    (void)idx;
    if (out_name) {
        *out_name = 0;
    }
    if (out_val) {
        *out_val = 0;
    }
    return kHcHrInvalidArg;
}
int32_t HCHttpCallResponseGetNetworkErrorCode(void* h, int32_t* out_net_err, uint32_t* out_plat_err) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    if (out_net_err) {
        *out_net_err = call->network_error_code;
    }
    if (out_plat_err) {
        *out_plat_err = call->platform_network_error_code;
    }
    return 0;
}
int32_t HCHttpCallResponseGetNumHeaders(void* h, uint32_t* out_num) {
    (void)h;
    if (out_num) {
        *out_num = 0u;
    }
    return 0;
}
int32_t HCHttpCallResponseGetPlatformNetworkErrorMessage(void* h, const char** out_msg) {
    (void)h;
    if (out_msg) {
        *out_msg = "";
    }
    return 0;
}
int32_t HCHttpCallResponseGetResponseBodyBytes(void* h, size_t buf_size, uint8_t* buf, size_t* out_used) {
    (void)h;
    if (buf && buf_size >= 2u) {
        buf[0] = '{';
        buf[1] = '}';
        if (out_used) {
            *out_used = 2u;
        }
    } else if (out_used) {
        *out_used = 0u;
    }
    return 0;
}
int32_t HCHttpCallResponseGetResponseBodyBytesSize(void* h, size_t* out_size) {
    (void)h;
    if (!out_size) {
        return kHcHrInvalidArg;
    }
    *out_size = 2u;
    return 0;
}
int32_t HCHttpCallResponseGetResponseBodyWriteFunction(void* h, KraitHcResponseWriteFn* out_fn, void** out_ctx) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    if (out_fn) {
        *out_fn = call->write_fn;
    }
    if (out_ctx) {
        *out_ctx = call->write_ctx;
    }
    return 0;
}
int32_t HCHttpCallResponseGetResponseString(void* h, const char** out_str) {
    (void)h;
    if (!out_str) {
        return kHcHrInvalidArg;
    }
    *out_str = kHcEmptyJson;
    return 0;
}
int32_t HCHttpCallResponseGetStatusCode(void* h, uint32_t* out_status) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !out_status) {
        return kHcHrInvalidArg;
    }
    *out_status = call->status_code;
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
int32_t HCHttpCallResponseSetNetworkErrorCode(void* h, int32_t net_err, uint32_t plat_err) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->network_error_code = net_err;
    call->platform_network_error_code = plat_err;
    return 0;
}
int32_t HCHttpCallResponseSetPlatformNetworkErrorMessage(void) {
    return 0;
}
int32_t HCHttpCallResponseSetResponseBodyBytes(void) {
    return 0;
}
int32_t HCHttpCallResponseSetResponseBodyWriteFunction(void* h, KraitHcResponseWriteFn fn, void* ctx) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->write_fn = fn;
    call->write_ctx = ctx;
    return 0;
}
int32_t HCHttpCallResponseSetStatusCode(void* h, uint32_t status) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->status_code = status;
    return 0;
}
int32_t HCHttpCallSetContext(void* h, void* ctx) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->context = ctx;
    return 0;
}
int32_t HCHttpCallSetTracing(void) {
    return 0;
}
int32_t HCHttpDisableAssertsForSSLValidationInDevSandboxes(void) {
    return 0;
}
int32_t HCInitialize(const void* args) {
    (void)args;
    g_hc_initialized = 1u;
    return 0;
}
uint8_t HCIsInitialized(void) {
    return g_hc_initialized;
}
int32_t HCMemGetFunctions(void** alloc_fn, void** free_fn) {
    if (alloc_fn) {
        *alloc_fn = (void*)0;
    }
    if (free_fn) {
        *free_fn = (void*)0;
    }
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
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
void* HCMockCallDuplicateHandle(void* h) {
    return h;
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
int32_t HCSettingsGetTraceLevel(uint32_t* trace_level) {
    if (trace_level) {
        *trace_level = 0u;
    }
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
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t HCWebSocketDisconnect(void) {
    return 0;
}
void* HCWebSocketDuplicateHandle(void* h) {
    return h;
}
int32_t HCWebSocketGetBinaryMessageFragmentEventFunction(void* ws, void** fn, void** context) {
    (void)ws;
    if (fn) {
        *fn = (void*)0;
    }
    if (context) {
        *context = (void*)0;
    }
    return 0;
}
int32_t HCWebSocketGetEventFunctions(void* ws, void** msg_fn, void** bin_fn, void** close_fn, void** context) {
    (void)ws;
    if (msg_fn) {
        *msg_fn = (void*)0;
    }
    if (bin_fn) {
        *bin_fn = (void*)0;
    }
    if (close_fn) {
        *close_fn = (void*)0;
    }
    if (context) {
        *context = (void*)0;
    }
    return 0;
}
int32_t HCWebSocketGetHeader(void* ws, const char* name, const char** value) {
    (void)ws;
    (void)name;
    if (value) {
        *value = (const char*)0;
    }
    return 0;
}
int32_t HCWebSocketGetHeaderAtIndex(void* ws, uint32_t idx, const char** name, const char** value) {
    (void)ws;
    (void)idx;
    if (name) {
        *name = (const char*)0;
    }
    if (value) {
        *value = (const char*)0;
    }
    return kHcHrInvalidArg;
}
int32_t HCWebSocketGetNumHeaders(void* ws, uint32_t* count) {
    (void)ws;
    if (count) {
        *count = 0u;
    }
    return 0;
}
int32_t HCWebSocketGetProxyUri(void* ws, const char** uri) {
    (void)ws;
    if (uri) {
        *uri = "";
    }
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
