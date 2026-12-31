// SPDX-License-Identifier: GPL-3.0-only
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>

#include "krait_async_pe.h"

int _fltused = 0;

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, size_t bytes);
extern void* HeapReAlloc(void* heap, uint32_t flags, void* ptr, size_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* ptr);
extern void OutputDebugStringA(const char* msg);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern uint32_t GetLastError(void);
extern void* LoadLibraryA(const char* name);
extern int32_t FreeLibrary(void* mod);
extern void* GetProcAddress(void* mod, const char* name);
extern int32_t MultiByteToWideChar(uint32_t codepage, uint32_t flags, const char* src, int32_t src_len, uint16_t* dst,
                                   int32_t dst_len);
extern int32_t WideCharToMultiByte(uint32_t codepage, uint32_t flags, const uint16_t* src, int32_t src_len, char* dst,
                                   int32_t dst_len, const char* def_char, int32_t* used_def);

typedef struct HcCriticalSection {
    uint64_t opaque[5];
} HcCriticalSection;

extern void InitializeCriticalSection(HcCriticalSection* cs);
extern void EnterCriticalSection(HcCriticalSection* cs);
extern void LeaveCriticalSection(HcCriticalSection* cs);
extern void DeleteCriticalSection(HcCriticalSection* cs);

static const uint32_t kHcMagicCall = 0x48434341u;
static const uint32_t kHcMagicWs = 0x48435753u;
static const uint32_t kCurlMagicEasy = 0x43524C45u;
static const uint32_t kCurlMagicMulti = 0x43524C4Du;
static const uint32_t kCurlMagicUrl = 0x43524C55u;

static const int32_t kHcHrInvalidArg = (int32_t)0x80070057u;
static const int32_t kHcHrOutOfMemory = (int32_t)0x8007000Eu;
static const int32_t kHcHrFail = (int32_t)0x80004005u;
static const char kHcEmptyJson[] = "{}";

#define HC_MAX_HEADERS 64u
#define CURL_MAX_MULTI 64u
#define HC_MAX_BODY_BYTES (256u * 1024u * 1024u)
#define HC_CP_UTF8 65001u

/* CURLE_* constants */
#define K_CURLE_OK 0
#define K_CURLE_UNSUPPORTED_PROTOCOL 1
#define K_CURLE_URL_MALFORMAT 3
#define K_CURLE_COULDNT_RESOLVE_HOST 6
#define K_CURLE_COULDNT_CONNECT 7
#define K_CURLE_WRITE_ERROR 23
#define K_CURLE_OUT_OF_MEMORY 27
#define K_CURLE_OPERATION_TIMEDOUT 28
#define K_CURLE_SSL_CONNECT_ERROR 35
#define K_CURLE_BAD_FUNCTION_ARGUMENT 43
#define K_CURLE_UNKNOWN_OPTION 48
#define K_CURLE_SEND_ERROR 55
#define K_CURLE_RECV_ERROR 56
#define K_CURLE_AGAIN 81

/* CURLM_* constants */
#define K_CURLM_OK 0
#define K_CURLM_BAD_HANDLE 1
#define K_CURLM_BAD_EASY_HANDLE 2
#define K_CURLM_INTERNAL_ERROR 4
#define K_CURLM_ADDED_ALREADY 7

/* CURLOPT_* constants */
#define K_CURLOPT_WRITEDATA 10001
#define K_CURLOPT_URL 10002
#define K_CURLOPT_PORT 3
#define K_CURLOPT_READDATA 10009
#define K_CURLOPT_ERRORBUFFER 10010
#define K_CURLOPT_TIMEOUT 13
#define K_CURLOPT_POSTFIELDS 10015
#define K_CURLOPT_USERAGENT 10018
#define K_CURLOPT_HTTPHEADER 10023
#define K_CURLOPT_HEADERDATA 10029
#define K_CURLOPT_CUSTOMREQUEST 10036
#define K_CURLOPT_NOBODY 44
#define K_CURLOPT_UPLOAD 46
#define K_CURLOPT_POST 47
#define K_CURLOPT_FOLLOWLOCATION 52
#define K_CURLOPT_PUT 54
#define K_CURLOPT_POSTFIELDSIZE 60
#define K_CURLOPT_SSL_VERIFYPEER 64
#define K_CURLOPT_MAXREDIRS 68
#define K_CURLOPT_CONNECTTIMEOUT 78
#define K_CURLOPT_HTTPGET 80
#define K_CURLOPT_SSL_VERIFYHOST 81
#define K_CURLOPT_PRIVATE 10103
#define K_CURLOPT_COPYPOSTFIELDS 10165
#define K_CURLOPT_TIMEOUT_MS 155
#define K_CURLOPT_CONNECTTIMEOUT_MS 156
#define K_CURLOPT_WRITEFUNCTION 20011
#define K_CURLOPT_READFUNCTION 20012
#define K_CURLOPT_HEADERFUNCTION 20079
#define K_CURLOPT_POSTFIELDSIZE_LARGE 30120
#define K_CURLOPT_CURLU 10282

/* CURLINFO_* constants */
#define K_CURLINFO_STRING 0x00100000u
#define K_CURLINFO_LONG 0x00200000u
#define K_CURLINFO_DOUBLE 0x00300000u
#define K_CURLINFO_OFF_T 0x00600000u
#define K_CURLINFO_EFFECTIVE_URL (K_CURLINFO_STRING + 1u)
#define K_CURLINFO_RESPONSE_CODE (K_CURLINFO_LONG + 2u)
#define K_CURLINFO_TOTAL_TIME (K_CURLINFO_DOUBLE + 3u)
#define K_CURLINFO_SIZE_DOWNLOAD (K_CURLINFO_DOUBLE + 8u)
#define K_CURLINFO_SIZE_DOWNLOAD_T (K_CURLINFO_OFF_T + 8u)
#define K_CURLINFO_HEADER_SIZE (K_CURLINFO_LONG + 11u)
#define K_CURLINFO_CONTENT_LENGTH_DOWNLOAD (K_CURLINFO_DOUBLE + 15u)
#define K_CURLINFO_CONTENT_LENGTH_DOWNLOAD_T (K_CURLINFO_OFF_T + 15u)
#define K_CURLINFO_CONTENT_TYPE (K_CURLINFO_STRING + 18u)
#define K_CURLINFO_REDIRECT_COUNT (K_CURLINFO_LONG + 20u)
#define K_CURLINFO_PRIVATE (K_CURLINFO_STRING + 21u)
#define K_CURLINFO_SCHEME (K_CURLINFO_STRING + 49u)

/* CURLUPart */
#define K_CURLUPART_URL 0
#define K_CURLUPART_SCHEME 1
#define K_CURLUPART_HOST 4
#define K_CURLUPART_PORT 5
#define K_CURLUPART_PATH 6
#define K_CURLUPART_QUERY 7

/* WinHTTP constants */
#define K_WINHTTP_ACCESS_TYPE_DEFAULT_PROXY 0u
#define K_WINHTTP_FLAG_SECURE 0x00800000u
#define K_WINHTTP_ADDREQ_FLAG_ADD 0x20000000u
#define K_WINHTTP_QUERY_RAW_HEADERS_CRLF 22u
#define K_WINHTTP_QUERY_STATUS_CODE 19u
#define K_WINHTTP_QUERY_FLAG_NUMBER 0x20000000u
#define K_WINHTTP_OPTION_SECURITY_FLAGS 31u
#define K_WINHTTP_OPTION_REDIRECT_POLICY 88u
#define K_WINHTTP_OPTION_REDIRECT_POLICY_NEVER 0u
#define K_WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS 2u
#define K_WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET 114u
#define K_SECURITY_FLAG_IGNORE_ALL 0x00003300u
#define K_WINHTTP_WS_UTF8_MESSAGE_BUFFER_TYPE 0u
#define K_WINHTTP_WS_BINARY_MESSAGE_BUFFER_TYPE 2u
#define K_WINHTTP_WS_NORMAL_CLOSE_STATUS 1000u

typedef int32_t (*KraitHcResponseWriteFn)(void* call, const uint8_t* src, size_t bytes_available, void* ctx);
typedef uint64_t (*KraitCurlWriteFn)(const char* ptr, uint64_t size, uint64_t nmemb, void* userdata);
typedef size_t (*KraitCurlReadFn)(char* buffer, size_t size, size_t nitems, void* userdata);
typedef void (*KraitHcWsMsgFn)(void* ws, const char* msg, void* ctx);
typedef void (*KraitHcWsBinFn)(void* ws, const uint8_t* msg, uint32_t len, void* ctx);
typedef void (*KraitHcWsCloseFn)(void* ws, int32_t close_status, void* ctx);
typedef void (*KraitHcWsBinFragFn)(void* ws, const uint8_t* msg, uint32_t len, uint8_t is_last, void* ctx);

typedef struct KraitCurlSlist {
    char* data;
    struct KraitCurlSlist* next;
} KraitCurlSlist;

typedef struct KraitCurlMsg {
    int32_t msg;
    void* easy_handle;
    int32_t result;
} KraitCurlMsg;

typedef struct KraitCurlWsFrame {
    int32_t age;
    int32_t flags;
    int64_t offset;
    int64_t bytesleft;
    size_t len;
} KraitCurlWsFrame;

typedef struct KraitHcHeaderPair {
    char* name;
    char* value;
} KraitHcHeaderPair;

typedef struct KraitHcCall {
    uint32_t magic;
    int32_t ref_count;
    uint64_t id;
    void* context;
    char method[16];
    char url[1024];
    uint32_t status_code;
    int32_t network_error_code;
    uint32_t platform_network_error_code;
    char platform_error_msg[128];
    KraitHcHeaderPair req_headers[HC_MAX_HEADERS];
    uint32_t req_header_count;
    uint8_t* req_body;
    uint32_t req_body_len;
    void* req_body_read_fn;
    void* req_body_read_ctx;
    KraitHcHeaderPair resp_headers[HC_MAX_HEADERS];
    uint32_t resp_header_count;
    uint8_t* resp_body;
    size_t resp_body_len;
    size_t resp_body_cap;
    uint32_t timeout_secs;
    uint32_t timeout_window_secs;
    uint32_t retry_cache_id;
    uint32_t retry_delay_secs;
    uint8_t retry_allowed;
    uint8_t ssl_validation;
    uint8_t gzip_enabled;
    uint8_t resp_gzipped;
    KraitHcResponseWriteFn write_fn;
    void* write_ctx;
} KraitHcCall;

typedef struct KraitHcWebSocket {
    uint32_t magic;
    int32_t ref_count;
    char proxy_uri[512];
    KraitHcHeaderPair headers[HC_MAX_HEADERS];
    uint32_t header_count;
    KraitHcWsMsgFn msg_fn;
    KraitHcWsBinFn bin_fn;
    KraitHcWsCloseFn close_fn;
    KraitHcWsBinFragFn bin_frag_fn;
    void* event_ctx;
    void* bin_frag_ctx;
    size_t max_recv_size;
    void* winhttp_session;
    void* winhttp_conn;
    void* winhttp_ws;
} KraitHcWebSocket;

typedef struct KraitCurlUrl {
    uint32_t magic;
    char url[1024];
    char scheme[16];
    char host[256];
    char port[16];
    char path[512];
    char query[512];
} KraitCurlUrl;

typedef struct KraitCurlEasy {
    uint32_t magic;
    char url[1024];
    char effective_url[1024];
    char scheme[16];
    char method[16];
    char user_agent[256];
    char content_type[256];
    uint16_t port_override;
    KraitCurlSlist* req_headers;
    const uint8_t* post_fields_ptr;
    uint8_t* post_fields_owned;
    size_t post_field_size;
    uint8_t has_post_size;
    uint8_t is_post;
    uint8_t is_head;
    uint8_t is_upload;
    uint8_t follow_location;
    uint8_t ssl_verify_peer;
    uint8_t ssl_verify_host;
    int32_t max_redirs;
    uint32_t timeout_ms;
    uint32_t connect_timeout_ms;
    KraitCurlWriteFn write_fn;
    void* write_data;
    KraitCurlWriteFn header_fn;
    void* header_data;
    KraitCurlReadFn read_fn;
    void* read_data;
    char* error_buffer;
    void* private_data;
    KraitCurlUrl* curlu;
    int32_t response_code;
    int32_t header_size;
    int32_t redirect_count;
    int64_t size_download;
    int64_t content_length_download;
    double total_time;
} KraitCurlEasy;

typedef struct KraitCurlMulti {
    uint32_t magic;
    KraitCurlEasy* handles[CURL_MAX_MULTI];
    uint32_t handle_count;
    KraitCurlMsg done_queue[CURL_MAX_MULTI];
    uint32_t done_head;
    uint32_t done_count;
    KraitCurlMsg last_msg;
    int32_t max_connections;
} KraitCurlMulti;

/* Dynamically resolved WinHTTP function pointers */
typedef void* (*FnWinHttpOpen)(const uint16_t*, uint32_t, const uint16_t*, const uint16_t*, uint32_t);
typedef void* (*FnWinHttpConnect)(void*, const uint16_t*, uint16_t, uint32_t);
typedef void* (*FnWinHttpOpenRequest)(void*, const uint16_t*, const uint16_t*, const uint16_t*, const uint16_t*,
                                      const uint16_t**, uint32_t);
typedef int32_t (*FnWinHttpAddRequestHeaders)(void*, const uint16_t*, uint32_t, uint32_t);
typedef int32_t (*FnWinHttpSetOption)(void*, uint32_t, void*, uint32_t);
typedef int32_t (*FnWinHttpSetTimeouts)(void*, int32_t, int32_t, int32_t, int32_t);
typedef int32_t (*FnWinHttpSendRequest)(void*, const uint16_t*, uint32_t, void*, uint32_t, uint32_t, uintptr_t);
typedef int32_t (*FnWinHttpReceiveResponse)(void*, void*);
typedef int32_t (*FnWinHttpQueryHeaders)(void*, uint32_t, const uint16_t*, void*, uint32_t*, uint32_t*);
typedef int32_t (*FnWinHttpQueryDataAvailable)(void*, uint32_t*);
typedef int32_t (*FnWinHttpReadData)(void*, void*, uint32_t, uint32_t*);
typedef int32_t (*FnWinHttpCloseHandle)(void*);
typedef void* (*FnWinHttpWsCompleteUpgrade)(void*, uintptr_t);
typedef uint32_t (*FnWinHttpWsSend)(void*, uint32_t, void*, uint32_t);
typedef uint32_t (*FnWinHttpWsClose)(void*, uint16_t, void*, uint32_t);

typedef struct WinHttpApi {
    void* mod;
    int32_t load_attempted;
    int32_t loaded;
    FnWinHttpOpen open;
    FnWinHttpConnect connect;
    FnWinHttpOpenRequest open_request;
    FnWinHttpAddRequestHeaders add_headers;
    FnWinHttpSetOption set_option;
    FnWinHttpSetTimeouts set_timeouts;
    FnWinHttpSendRequest send_request;
    FnWinHttpReceiveResponse receive_response;
    FnWinHttpQueryHeaders query_headers;
    FnWinHttpQueryDataAvailable query_data_available;
    FnWinHttpReadData read_data;
    FnWinHttpCloseHandle close_handle;
    FnWinHttpWsCompleteUpgrade ws_complete_upgrade;
    FnWinHttpWsSend ws_send;
    FnWinHttpWsClose ws_close;
} WinHttpApi;

static HcCriticalSection g_winhttp_cs;
static int32_t g_winhttp_cs_init = 0;
static WinHttpApi g_winhttp;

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
    (1 << 2),            /* CURL_VERSION_SSL */
    "WinHTTP",           /* ssl_version */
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

typedef struct KraitHcWsResult {
    void* websocket;
    int32_t error_code;
    uint32_t platform_error_code;
} KraitHcWsResult;
_Static_assert(sizeof(KraitHcWsResult) == 16u, "HCWebSocketCompletionResult ABI size");

typedef struct KraitHcAsyncBlock {
    void* queue;
    void* context;
    void (*callback)(struct KraitHcAsyncBlock* async);
    uint8_t internal[32];
} KraitHcAsyncBlock;

typedef struct HcParsedUrl {
    char scheme[16];
    char host[256];
    char path[1024];
    uint16_t port;
    uint8_t is_secure;
    uint8_t is_ws;
} HcParsedUrl;

static void hc_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static void hc_memcpy(void* dst, const void* src, size_t n) {
    uint8_t* d = (uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    size_t i;
    for (i = 0u; i < n; ++i) {
        d[i] = s[i];
    }
}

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

static char hc_lower(char c) {
    if (c >= 'A' && c <= 'Z') {
        return (char)(c - 'A' + 'a');
    }
    return c;
}

static int hc_strieq(const char* a, const char* b) {
    size_t i = 0u;
    if (!a || !b) {
        return 0;
    }
    while (a[i] != '\0' && b[i] != '\0') {
        if (hc_lower(a[i]) != hc_lower(b[i])) {
            return 0;
        }
        ++i;
    }
    return a[i] == b[i];
}

static char* hc_strdup(const char* s) {
    size_t len;
    char* out;
    void* heap = GetProcessHeap();
    if (!s || !heap) {
        return (char*)0;
    }
    len = hc_strlen(s);
    out = (char*)HeapAlloc(heap, 8u, len + 1u);
    if (!out) {
        return (char*)0;
    }
    if (len > 0u) {
        hc_memcpy(out, s, len);
    }
    out[len] = '\0';
    return out;
}

static void hc_free_headers(KraitHcHeaderPair* pairs, uint32_t* count) {
    void* heap = GetProcessHeap();
    uint32_t i;
    for (i = 0u; i < *count; ++i) {
        if (pairs[i].name) {
            HeapFree(heap, 0u, pairs[i].name);
            pairs[i].name = (char*)0;
        }
        if (pairs[i].value) {
            HeapFree(heap, 0u, pairs[i].value);
            pairs[i].value = (char*)0;
        }
    }
    *count = 0u;
}

static int32_t hc_set_header_pair(KraitHcHeaderPair* pairs, uint32_t* count, const char* name, const char* value) {
    uint32_t i;
    char* dup_val;
    char* dup_name;
    if (!name || name[0] == '\0') {
        return kHcHrInvalidArg;
    }
    for (i = 0u; i < *count; ++i) {
        if (hc_strieq(pairs[i].name, name)) {
            dup_val = hc_strdup(value ? value : "");
            if (!dup_val) {
                return kHcHrOutOfMemory;
            }
            if (pairs[i].value) {
                HeapFree(GetProcessHeap(), 0u, pairs[i].value);
            }
            pairs[i].value = dup_val;
            return 0;
        }
    }
    if (*count >= HC_MAX_HEADERS) {
        return kHcHrOutOfMemory;
    }
    dup_name = hc_strdup(name);
    dup_val = hc_strdup(value ? value : "");
    if (!dup_name || !dup_val) {
        if (dup_name) {
            HeapFree(GetProcessHeap(), 0u, dup_name);
        }
        if (dup_val) {
            HeapFree(GetProcessHeap(), 0u, dup_val);
        }
        return kHcHrOutOfMemory;
    }
    pairs[*count].name = dup_name;
    pairs[*count].value = dup_val;
    *count += 1u;
    return 0;
}

static int hc_is_online(void) {
    char buf[32];
    uint32_t n = GetEnvironmentVariableA("KRAIT_OFFLINE", buf, (uint32_t)sizeof(buf));
    if (n == 0u || n >= (uint32_t)sizeof(buf)) {
        return 0;
    }
    return hc_strieq(buf, "0") || hc_strieq(buf, "false");
}

static int hc_winhttp_ensure(void) {
    int ok;
    if (g_winhttp_cs_init) {
        EnterCriticalSection(&g_winhttp_cs);
    }
    if (!g_winhttp.load_attempted) {
        void* mod;
        g_winhttp.load_attempted = 1;
        mod = LoadLibraryA("winhttp.dll");
        if (mod) {
            g_winhttp.mod = mod;
            g_winhttp.open = (FnWinHttpOpen)(uintptr_t)GetProcAddress(mod, "WinHttpOpen");
            g_winhttp.connect = (FnWinHttpConnect)(uintptr_t)GetProcAddress(mod, "WinHttpConnect");
            g_winhttp.open_request = (FnWinHttpOpenRequest)(uintptr_t)GetProcAddress(mod, "WinHttpOpenRequest");
            g_winhttp.add_headers =
                (FnWinHttpAddRequestHeaders)(uintptr_t)GetProcAddress(mod, "WinHttpAddRequestHeaders");
            g_winhttp.set_option = (FnWinHttpSetOption)(uintptr_t)GetProcAddress(mod, "WinHttpSetOption");
            g_winhttp.set_timeouts = (FnWinHttpSetTimeouts)(uintptr_t)GetProcAddress(mod, "WinHttpSetTimeouts");
            g_winhttp.send_request = (FnWinHttpSendRequest)(uintptr_t)GetProcAddress(mod, "WinHttpSendRequest");
            g_winhttp.receive_response =
                (FnWinHttpReceiveResponse)(uintptr_t)GetProcAddress(mod, "WinHttpReceiveResponse");
            g_winhttp.query_headers = (FnWinHttpQueryHeaders)(uintptr_t)GetProcAddress(mod, "WinHttpQueryHeaders");
            g_winhttp.query_data_available =
                (FnWinHttpQueryDataAvailable)(uintptr_t)GetProcAddress(mod, "WinHttpQueryDataAvailable");
            g_winhttp.read_data = (FnWinHttpReadData)(uintptr_t)GetProcAddress(mod, "WinHttpReadData");
            g_winhttp.close_handle = (FnWinHttpCloseHandle)(uintptr_t)GetProcAddress(mod, "WinHttpCloseHandle");
            g_winhttp.ws_complete_upgrade =
                (FnWinHttpWsCompleteUpgrade)(uintptr_t)GetProcAddress(mod, "WinHttpWebSocketCompleteUpgrade");
            g_winhttp.ws_send = (FnWinHttpWsSend)(uintptr_t)GetProcAddress(mod, "WinHttpWebSocketSend");
            g_winhttp.ws_close = (FnWinHttpWsClose)(uintptr_t)GetProcAddress(mod, "WinHttpWebSocketClose");
            if (g_winhttp.open && g_winhttp.connect && g_winhttp.open_request && g_winhttp.send_request &&
                g_winhttp.receive_response && g_winhttp.query_headers && g_winhttp.query_data_available &&
                g_winhttp.read_data && g_winhttp.close_handle) {
                g_winhttp.loaded = 1;
            } else {
                FreeLibrary(mod);
                g_winhttp.mod = (void*)0;
            }
        }
    }
    ok = g_winhttp.loaded;
    if (g_winhttp_cs_init) {
        LeaveCriticalSection(&g_winhttp_cs);
    }
    return ok;
}

static int hc_parse_url(const char* url, uint16_t port_override, HcParsedUrl* out) {
    const char* p;
    size_t i = 0u;
    size_t host_len = 0u;
    uint32_t port = 0u;
    if (!url || !out || url[0] == '\0') {
        return 0;
    }
    hc_zero(out, sizeof(*out));
    p = url;
    while (p[i] != '\0' && p[i] != ':' && i + 1u < sizeof(out->scheme)) {
        out->scheme[i] = hc_lower(p[i]);
        ++i;
    }
    if (p[i] == ':' && p[i + 1u] == '/' && p[i + 2u] == '/') {
        out->scheme[i] = '\0';
        p += i + 3u;
    } else {
        hc_strcpy(out->scheme, sizeof(out->scheme), "http");
        p = url;
    }
    if (hc_strieq(out->scheme, "https")) {
        out->is_secure = 1u;
        out->port = 443u;
    } else if (hc_strieq(out->scheme, "http")) {
        out->port = 80u;
    } else if (hc_strieq(out->scheme, "wss")) {
        out->is_secure = 1u;
        out->is_ws = 1u;
        out->port = 443u;
    } else if (hc_strieq(out->scheme, "ws")) {
        out->is_ws = 1u;
        out->port = 80u;
    } else {
        return 0;
    }
    if (*p == '[') {
        ++p;
        while (*p != '\0' && *p != ']' && host_len + 1u < sizeof(out->host)) {
            out->host[host_len++] = *p++;
        }
        if (*p == ']') {
            ++p;
        }
    } else {
        while (*p != '\0' && *p != ':' && *p != '/' && *p != '?' && *p != '#' && host_len + 1u < sizeof(out->host)) {
            out->host[host_len++] = *p++;
        }
    }
    out->host[host_len] = '\0';
    if (host_len == 0u) {
        return 0;
    }
    if (*p == ':') {
        ++p;
        while (*p >= '0' && *p <= '9') {
            port = port * 10u + (uint32_t)(*p - '0');
            if (port > 65535u) {
                return 0;
            }
            ++p;
        }
        if (port > 0u) {
            out->port = (uint16_t)port;
        }
    }
    if (port_override > 0u) {
        out->port = port_override;
    }
    if (*p == '/') {
        hc_strcpy(out->path, sizeof(out->path), p);
    } else if (*p == '?') {
        out->path[0] = '/';
        hc_strcpy(out->path + 1, sizeof(out->path) - 1u, p);
    } else {
        hc_strcpy(out->path, sizeof(out->path), "/");
    }
    return 1;
}

static int32_t hc_utf8_to_wide(const char* src, uint16_t* dst, int32_t dst_cap) {
    if (!src || !dst || dst_cap <= 0) {
        return 0;
    }
    return MultiByteToWideChar(HC_CP_UTF8, 0u, src, -1, dst, dst_cap);
}

static int32_t hc_wide_to_utf8(const uint16_t* src, char* dst, int32_t dst_cap) {
    if (!src || !dst || dst_cap <= 0) {
        return 0;
    }
    return WideCharToMultiByte(HC_CP_UTF8, 0u, src, -1, dst, dst_cap, (const char*)0, (int32_t*)0);
}

typedef int32_t (*HcDataSinkFn)(const uint8_t* data, size_t len, void* ctx);
typedef int32_t (*HcHeaderSinkFn)(const char* line, size_t len, void* ctx);

typedef struct HcHttpRequestDesc {
    const char* method;
    const char* url;
    const char* user_agent;
    uint16_t port_override;
    const uint8_t* body;
    uint32_t body_len;
    const KraitHcHeaderPair* hc_headers;
    uint32_t hc_header_count;
    const KraitCurlSlist* curl_headers;
    uint32_t timeout_ms;
    uint32_t connect_timeout_ms;
    uint8_t follow_redirects;
    uint8_t ssl_verify;
    HcHeaderSinkFn header_sink;
    void* header_ctx;
    HcDataSinkFn body_sink;
    void* body_ctx;
    uint32_t* out_status;
    uint32_t* out_header_size;
    int64_t* out_body_size;
    char* out_content_type;
    size_t out_content_type_cap;
    uint32_t* out_win32_err;
} HcHttpRequestDesc;

static void hc_parse_raw_headers_crlf(const char* raw, size_t raw_len, HcHeaderSinkFn sink, void* ctx, char* out_ct,
                                      size_t out_ct_cap) {
    size_t start = 0u;
    size_t i;
    for (i = 0u; i <= raw_len; ++i) {
        if (i == raw_len || raw[i] == '\n') {
            size_t end = i;
            if (end > start && raw[end - 1u] == '\r') {
                --end;
            }
            if (end > start) {
                const char* line = raw + start;
                size_t len = end - start;
                if (out_ct && out_ct_cap > 0u && len > 13u) {
                    const char prefix[] = "content-type:";
                    size_t k;
                    int match = 1;
                    for (k = 0u; k < 13u; ++k) {
                        if (hc_lower(line[k]) != prefix[k]) {
                            match = 0;
                            break;
                        }
                    }
                    if (match) {
                        size_t v = 13u;
                        while (v < len && (line[v] == ' ' || line[v] == '\t')) {
                            ++v;
                        }
                        {
                            size_t copy = len - v;
                            if (copy + 1u > out_ct_cap) {
                                copy = out_ct_cap - 1u;
                            }
                            hc_memcpy(out_ct, line + v, copy);
                            out_ct[copy] = '\0';
                        }
                    }
                }
                if (sink) {
                    sink(line, len, ctx);
                }
            }
            start = i + 1u;
        }
    }
}

static int hc_winhttp_execute(const HcHttpRequestDesc* desc) {
    HcParsedUrl parsed;
    uint16_t w_ua[256];
    uint16_t w_host[256];
    uint16_t w_method[32];
    uint16_t w_path[1024];
    void* h_sess = (void*)0;
    void* h_conn = (void*)0;
    void* h_req = (void*)0;
    int32_t timeout;
    uint32_t status = 0u;
    uint32_t status_sz = (uint32_t)sizeof(status);
    uint32_t hdr_bytes = 0u;
    int64_t total_body = 0;
    int ok = 0;
    uint32_t win32_err = 0u;
    void* heap = GetProcessHeap();

    if (!desc || !hc_parse_url(desc->url, desc->port_override, &parsed)) {
        if (desc && desc->out_win32_err) {
            *desc->out_win32_err = 87u;
        }
        return K_CURLE_URL_MALFORMAT;
    }
    if (!hc_winhttp_ensure()) {
        if (desc->out_win32_err) {
            *desc->out_win32_err = 126u;
        }
        return K_CURLE_COULDNT_CONNECT;
    }

    if (hc_utf8_to_wide(desc->user_agent ? desc->user_agent : "Krait-HTTP/1.0", w_ua, 256) <= 0 ||
        hc_utf8_to_wide(parsed.host, w_host, 256) <= 0 ||
        hc_utf8_to_wide(desc->method ? desc->method : "GET", w_method, 32) <= 0 ||
        hc_utf8_to_wide(parsed.path, w_path, 1024) <= 0) {
        return K_CURLE_URL_MALFORMAT;
    }

    h_sess = g_winhttp.open(w_ua, K_WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, (const uint16_t*)0, (const uint16_t*)0, 0u);
    if (!h_sess) {
        win32_err = GetLastError();
        goto done;
    }
    timeout = (desc->timeout_ms > 0u) ? (int32_t)desc->timeout_ms : 30000;
    if (g_winhttp.set_timeouts) {
        int32_t conn_to = (desc->connect_timeout_ms > 0u) ? (int32_t)desc->connect_timeout_ms : timeout;
        g_winhttp.set_timeouts(h_sess, conn_to, conn_to, timeout, timeout);
    }

    h_conn = g_winhttp.connect(h_sess, w_host, parsed.port, 0u);
    if (!h_conn) {
        win32_err = GetLastError();
        goto done;
    }

    h_req = g_winhttp.open_request(h_conn, w_method, w_path, (const uint16_t*)0, (const uint16_t*)0,
                                   (const uint16_t**)0, parsed.is_secure ? K_WINHTTP_FLAG_SECURE : 0u);
    if (!h_req) {
        win32_err = GetLastError();
        goto done;
    }

    if (g_winhttp.set_option) {
        uint32_t policy =
            desc->follow_redirects ? K_WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS : K_WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        g_winhttp.set_option(h_req, K_WINHTTP_OPTION_REDIRECT_POLICY, &policy, (uint32_t)sizeof(policy));
        if (parsed.is_secure && !desc->ssl_verify) {
            uint32_t sec = K_SECURITY_FLAG_IGNORE_ALL;
            g_winhttp.set_option(h_req, K_WINHTTP_OPTION_SECURITY_FLAGS, &sec, (uint32_t)sizeof(sec));
        }
    }

    if (g_winhttp.add_headers) {
        uint32_t i;
        for (i = 0u; i < desc->hc_header_count; ++i) {
            char line[1024];
            uint16_t wline[1024];
            size_t nlen = hc_strlen(desc->hc_headers[i].name);
            size_t vlen = hc_strlen(desc->hc_headers[i].value);
            if (nlen + vlen + 4u < sizeof(line)) {
                hc_memcpy(line, desc->hc_headers[i].name, nlen);
                line[nlen] = ':';
                line[nlen + 1u] = ' ';
                hc_memcpy(line + nlen + 2u, desc->hc_headers[i].value, vlen);
                line[nlen + 2u + vlen] = '\0';
                if (hc_utf8_to_wide(line, wline, 1024) > 0) {
                    g_winhttp.add_headers(h_req, wline, (uint32_t)-1, K_WINHTTP_ADDREQ_FLAG_ADD);
                }
            }
        }
        {
            const KraitCurlSlist* node = desc->curl_headers;
            while (node) {
                if (node->data && node->data[0] != '\0') {
                    uint16_t wline[1024];
                    if (hc_utf8_to_wide(node->data, wline, 1024) > 0) {
                        g_winhttp.add_headers(h_req, wline, (uint32_t)-1, K_WINHTTP_ADDREQ_FLAG_ADD);
                    }
                }
                node = node->next;
            }
        }
    }

    if (!g_winhttp.send_request(h_req, (const uint16_t*)0, 0u, (void*)(uintptr_t)desc->body, desc->body_len,
                                desc->body_len, 0u)) {
        win32_err = GetLastError();
        goto done;
    }
    if (!g_winhttp.receive_response(h_req, (void*)0)) {
        win32_err = GetLastError();
        goto done;
    }

    if (!g_winhttp.query_headers(h_req, K_WINHTTP_QUERY_STATUS_CODE | K_WINHTTP_QUERY_FLAG_NUMBER, (const uint16_t*)0,
                                 &status, &status_sz, (uint32_t*)0)) {
        status = 0u;
    }
    if (desc->out_status) {
        *desc->out_status = status;
    }

    g_winhttp.query_headers(h_req, K_WINHTTP_QUERY_RAW_HEADERS_CRLF, (const uint16_t*)0, (void*)0, &hdr_bytes,
                            (uint32_t*)0);
    if (hdr_bytes > 0u && hdr_bytes < 262144u) {
        uint16_t* whdr = (uint16_t*)HeapAlloc(heap, 8u, (size_t)hdr_bytes + 4u);
        if (whdr && g_winhttp.query_headers(h_req, K_WINHTTP_QUERY_RAW_HEADERS_CRLF, (const uint16_t*)0, whdr,
                                            &hdr_bytes, (uint32_t*)0)) {
            char* utf8_hdr = (char*)HeapAlloc(heap, 8u, (size_t)hdr_bytes * 2u + 4u);
            if (utf8_hdr) {
                int32_t ulen = hc_wide_to_utf8(whdr, utf8_hdr, (int32_t)((size_t)hdr_bytes * 2u + 3u));
                if (ulen > 0) {
                    size_t slen = hc_strlen(utf8_hdr);
                    if (desc->out_header_size) {
                        *desc->out_header_size = (uint32_t)slen;
                    }
                    hc_parse_raw_headers_crlf(utf8_hdr, slen, desc->header_sink, desc->header_ctx,
                                              desc->out_content_type, desc->out_content_type_cap);
                }
                HeapFree(heap, 0u, utf8_hdr);
            }
        }
        if (whdr) {
            HeapFree(heap, 0u, whdr);
        }
    }

    for (;;) {
        uint32_t avail = 0u;
        uint8_t chunk[16384];
        uint32_t got = 0u;
        if (!g_winhttp.query_data_available(h_req, &avail)) {
            win32_err = GetLastError();
            goto done;
        }
        if (avail == 0u) {
            break;
        }
        if (avail > (uint32_t)sizeof(chunk)) {
            avail = (uint32_t)sizeof(chunk);
        }
        if ((uint64_t)total_body + (uint64_t)avail > (uint64_t)HC_MAX_BODY_BYTES) {
            win32_err = 14u;
            goto done;
        }
        if (!g_winhttp.read_data(h_req, chunk, avail, &got)) {
            win32_err = GetLastError();
            goto done;
        }
        if (got == 0u) {
            break;
        }
        if (desc->body_sink && desc->body_sink(chunk, (size_t)got, desc->body_ctx) != 0) {
            if (h_req) {
                g_winhttp.close_handle(h_req);
            }
            if (h_conn) {
                g_winhttp.close_handle(h_conn);
            }
            if (h_sess) {
                g_winhttp.close_handle(h_sess);
            }
            return K_CURLE_WRITE_ERROR;
        }
        total_body += (int64_t)got;
    }

    if (desc->out_body_size) {
        *desc->out_body_size = total_body;
    }
    ok = 1;

done:
    if (h_req) {
        g_winhttp.close_handle(h_req);
    }
    if (h_conn) {
        g_winhttp.close_handle(h_conn);
    }
    if (h_sess) {
        g_winhttp.close_handle(h_sess);
    }
    if (desc->out_win32_err) {
        *desc->out_win32_err = win32_err;
    }
    if (ok) {
        return K_CURLE_OK;
    }
    if (win32_err == 12002u) {
        return K_CURLE_OPERATION_TIMEDOUT;
    }
    if (win32_err == 12007u) {
        return K_CURLE_COULDNT_RESOLVE_HOST;
    }
    if (win32_err == 12175u || win32_err == 12037u || win32_err == 12038u || win32_err == 12045u) {
        return K_CURLE_SSL_CONNECT_ERROR;
    }
    return K_CURLE_COULDNT_CONNECT;
}

static void hc_complete_async(KraitHcAsyncBlock* async) {
    krait_pe_async_complete((KraitPeAsyncBlock*)async, 0, 0u);
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    if (reason == 1u) {
        InitializeCriticalSection(&g_winhttp_cs);
        g_winhttp_cs_init = 1;
        OutputDebugStringA("[krait:http] loaded freestanding PE32+ shim\n");
    } else if (reason == 0u && g_winhttp_cs_init && !reserved) {
        EnterCriticalSection(&g_winhttp_cs);
        if (g_winhttp.mod) {
            FreeLibrary(g_winhttp.mod);
            g_winhttp.mod = (void*)0;
            g_winhttp.loaded = 0;
        }
        LeaveCriticalSection(&g_winhttp_cs);
        DeleteCriticalSection(&g_winhttp_cs);
        g_winhttp_cs_init = 0;
    }
    return 1;
}

/* ---------- XCurl / libcurl ---------- */

static int hc_is_unreserved_url_char(uint8_t c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '_' ||
           c == '.' || c == '~';
}

static int hc_hex_val(char c) {
    if (c >= '0' && c <= '9') {
        return (int)(c - '0');
    }
    if (c >= 'a' && c <= 'f') {
        return 10 + (int)(c - 'a');
    }
    if (c >= 'A' && c <= 'F') {
        return 10 + (int)(c - 'A');
    }
    return -1;
}

static void curl_reset_fields(KraitCurlEasy* e) {
    void* heap = GetProcessHeap();
    if (e->post_fields_owned) {
        HeapFree(heap, 0u, e->post_fields_owned);
    }
    hc_zero(e, sizeof(*e));
    e->magic = kCurlMagicEasy;
    hc_strcpy(e->method, sizeof(e->method), "GET");
    hc_strcpy(e->user_agent, sizeof(e->user_agent), "Krait-XCurl/1.0");
    e->follow_location = 0u;
    e->ssl_verify_peer = 1u;
    e->ssl_verify_host = 1u;
    e->max_redirs = 30;
    e->timeout_ms = 30000u;
    e->connect_timeout_ms = 10000u;
    e->content_length_download = -1;
}

void* curl_easy_init(void) {
    void* heap = GetProcessHeap();
    KraitCurlEasy* e;
    if (!heap) {
        return (void*)0;
    }
    e = (KraitCurlEasy*)HeapAlloc(heap, 8u, sizeof(KraitCurlEasy));
    if (!e) {
        return (void*)0;
    }
    curl_reset_fields(e);
    return e;
}

void curl_easy_cleanup(void* a) {
    KraitCurlEasy* e = (KraitCurlEasy*)a;
    void* heap = GetProcessHeap();
    if (!e || e->magic != kCurlMagicEasy || !heap) {
        return;
    }
    if (e->post_fields_owned) {
        HeapFree(heap, 0u, e->post_fields_owned);
    }
    e->magic = 0u;
    HeapFree(heap, 0u, e);
}

void curl_easy_reset(void* a) {
    KraitCurlEasy* e = (KraitCurlEasy*)a;
    if (!e || e->magic != kCurlMagicEasy) {
        return;
    }
    curl_reset_fields(e);
}

void* curl_easy_duphandle(void* h) {
    KraitCurlEasy* src = (KraitCurlEasy*)h;
    KraitCurlEasy* dst;
    if (!src || src->magic != kCurlMagicEasy) {
        return (void*)0;
    }
    dst = (KraitCurlEasy*)curl_easy_init();
    if (!dst) {
        return (void*)0;
    }
    hc_memcpy(dst, src, sizeof(*dst));
    dst->post_fields_owned = (uint8_t*)0;
    if (src->post_fields_owned && src->post_field_size > 0u) {
        dst->post_fields_owned = (uint8_t*)HeapAlloc(GetProcessHeap(), 8u, src->post_field_size + 1u);
        if (dst->post_fields_owned) {
            hc_memcpy(dst->post_fields_owned, src->post_fields_owned, src->post_field_size);
            dst->post_fields_owned[src->post_field_size] = 0u;
            dst->post_fields_ptr = dst->post_fields_owned;
        }
    }
    return dst;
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
    if (!string || !heap || length < 0) {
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

char* curl_escape(const char* string, int32_t length) {
    return curl_easy_escape((void*)0, string, length);
}

char* curl_easy_unescape(void* handle, const char* string, int32_t length, int32_t* outlength) {
    size_t in_len;
    size_t i = 0u;
    size_t pos = 0u;
    char* out;
    void* heap = GetProcessHeap();
    (void)handle;
    if (!string || !heap || length < 0) {
        return (char*)0;
    }
    in_len = (length == 0) ? hc_strlen(string) : (size_t)length;
    out = (char*)HeapAlloc(heap, 8u, in_len + 1u);
    if (!out) {
        return (char*)0;
    }
    while (i < in_len) {
        if (string[i] == '%' && i + 2u < in_len) {
            int hi = hc_hex_val(string[i + 1u]);
            int lo = hc_hex_val(string[i + 2u]);
            if (hi >= 0 && lo >= 0) {
                out[pos++] = (char)((hi << 4) | lo);
                i += 3u;
                continue;
            }
        }
        out[pos++] = string[i++];
    }
    out[pos] = '\0';
    if (outlength) {
        *outlength = (int32_t)pos;
    }
    return out;
}

char* curl_unescape(const char* string, int32_t length) {
    return curl_easy_unescape((void*)0, string, length, (int32_t*)0);
}

void curl_free(void* a) {
    void* heap = GetProcessHeap();
    if (a && heap) {
        HeapFree(heap, 0u, a);
    }
}

int32_t curl_easy_setopt(void* handle, int32_t option, ...) {
    KraitCurlEasy* e = (KraitCurlEasy*)handle;
    va_list ap;
    if (!e || e->magic != kCurlMagicEasy) {
        return K_CURLE_BAD_FUNCTION_ARGUMENT;
    }
    va_start(ap, option);
    switch (option) {
    case K_CURLOPT_URL: {
        const char* s = va_arg(ap, const char*);
        hc_strcpy(e->url, sizeof(e->url), s ? s : "");
        break;
    }
    case K_CURLOPT_CUSTOMREQUEST: {
        const char* s = va_arg(ap, const char*);
        hc_strcpy(e->method, sizeof(e->method), s ? s : "GET");
        break;
    }
    case K_CURLOPT_USERAGENT: {
        const char* s = va_arg(ap, const char*);
        hc_strcpy(e->user_agent, sizeof(e->user_agent), s ? s : "");
        break;
    }
    case K_CURLOPT_HTTPHEADER:
        e->req_headers = va_arg(ap, KraitCurlSlist*);
        break;
    case K_CURLOPT_POSTFIELDS:
        e->post_fields_ptr = (const uint8_t*)va_arg(ap, const void*);
        if (!e->is_post && !e->is_upload) {
            e->is_post = 1u;
            hc_strcpy(e->method, sizeof(e->method), "POST");
        }
        break;
    case K_CURLOPT_COPYPOSTFIELDS: {
        const uint8_t* src = (const uint8_t*)va_arg(ap, const void*);
        if (e->post_fields_owned) {
            HeapFree(GetProcessHeap(), 0u, e->post_fields_owned);
            e->post_fields_owned = (uint8_t*)0;
        }
        if (src) {
            size_t len = e->has_post_size ? e->post_field_size : hc_strlen((const char*)src);
            e->post_fields_owned = (uint8_t*)HeapAlloc(GetProcessHeap(), 8u, len + 1u);
            if (!e->post_fields_owned) {
                va_end(ap);
                return K_CURLE_OUT_OF_MEMORY;
            }
            if (len > 0u) {
                hc_memcpy(e->post_fields_owned, src, len);
            }
            e->post_fields_owned[len] = 0u;
            e->post_fields_ptr = e->post_fields_owned;
            e->post_field_size = len;
            e->has_post_size = 1u;
        } else {
            e->post_fields_ptr = (const uint8_t*)0;
        }
        break;
    }
    case K_CURLOPT_POSTFIELDSIZE: {
        long sz = va_arg(ap, long);
        e->post_field_size = (sz > 0) ? (size_t)sz : 0u;
        e->has_post_size = 1u;
        break;
    }
    case K_CURLOPT_POSTFIELDSIZE_LARGE: {
        int64_t sz = va_arg(ap, int64_t);
        e->post_field_size = (sz > 0) ? (size_t)sz : 0u;
        e->has_post_size = 1u;
        break;
    }
    case K_CURLOPT_PORT: {
        long p = va_arg(ap, long);
        e->port_override = (p > 0 && p <= 65535) ? (uint16_t)p : 0u;
        break;
    }
    case K_CURLOPT_POST: {
        long v = va_arg(ap, long);
        e->is_post = v ? 1u : 0u;
        if (v) {
            hc_strcpy(e->method, sizeof(e->method), "POST");
        }
        break;
    }
    case K_CURLOPT_NOBODY: {
        long v = va_arg(ap, long);
        e->is_head = v ? 1u : 0u;
        if (v) {
            hc_strcpy(e->method, sizeof(e->method), "HEAD");
        }
        break;
    }
    case K_CURLOPT_UPLOAD:
    case K_CURLOPT_PUT: {
        long v = va_arg(ap, long);
        e->is_upload = v ? 1u : 0u;
        if (v) {
            hc_strcpy(e->method, sizeof(e->method), "PUT");
        }
        break;
    }
    case K_CURLOPT_HTTPGET: {
        long v = va_arg(ap, long);
        if (v) {
            e->is_post = 0u;
            e->is_head = 0u;
            e->is_upload = 0u;
            hc_strcpy(e->method, sizeof(e->method), "GET");
        }
        break;
    }
    case K_CURLOPT_FOLLOWLOCATION:
        e->follow_location = va_arg(ap, long) ? 1u : 0u;
        break;
    case K_CURLOPT_MAXREDIRS:
        e->max_redirs = (int32_t)va_arg(ap, long);
        break;
    case K_CURLOPT_SSL_VERIFYPEER:
        e->ssl_verify_peer = va_arg(ap, long) ? 1u : 0u;
        break;
    case K_CURLOPT_SSL_VERIFYHOST:
        e->ssl_verify_host = va_arg(ap, long) ? 1u : 0u;
        break;
    case K_CURLOPT_TIMEOUT: {
        long s = va_arg(ap, long);
        e->timeout_ms = (s > 0) ? (uint32_t)s * 1000u : 0u;
        break;
    }
    case K_CURLOPT_TIMEOUT_MS: {
        long ms = va_arg(ap, long);
        e->timeout_ms = (ms > 0) ? (uint32_t)ms : 0u;
        break;
    }
    case K_CURLOPT_CONNECTTIMEOUT: {
        long s = va_arg(ap, long);
        e->connect_timeout_ms = (s > 0) ? (uint32_t)s * 1000u : 0u;
        break;
    }
    case K_CURLOPT_CONNECTTIMEOUT_MS: {
        long ms = va_arg(ap, long);
        e->connect_timeout_ms = (ms > 0) ? (uint32_t)ms : 0u;
        break;
    }
    case K_CURLOPT_WRITEFUNCTION:
        e->write_fn = (KraitCurlWriteFn)(uintptr_t)va_arg(ap, void*);
        break;
    case K_CURLOPT_WRITEDATA:
        e->write_data = va_arg(ap, void*);
        break;
    case K_CURLOPT_HEADERFUNCTION:
        e->header_fn = (KraitCurlWriteFn)(uintptr_t)va_arg(ap, void*);
        break;
    case K_CURLOPT_HEADERDATA:
        e->header_data = va_arg(ap, void*);
        break;
    case K_CURLOPT_READFUNCTION:
        e->read_fn = (KraitCurlReadFn)(uintptr_t)va_arg(ap, void*);
        break;
    case K_CURLOPT_READDATA:
        e->read_data = va_arg(ap, void*);
        break;
    case K_CURLOPT_ERRORBUFFER:
        e->error_buffer = va_arg(ap, char*);
        break;
    case K_CURLOPT_PRIVATE:
        e->private_data = va_arg(ap, void*);
        break;
    case K_CURLOPT_CURLU:
        e->curlu = va_arg(ap, KraitCurlUrl*);
        break;
    default:
        (void)va_arg(ap, uintptr_t);
        break;
    }
    va_end(ap);
    return K_CURLE_OK;
}

static int32_t curl_header_sink(const char* line, size_t len, void* ctx) {
    KraitCurlEasy* e = (KraitCurlEasy*)ctx;
    if (e && e->header_fn) {
        uint64_t written = e->header_fn(line, 1u, (uint64_t)len, e->header_data);
        if (written != (uint64_t)len) {
            return -1;
        }
    }
    return 0;
}

static int32_t curl_body_sink(const uint8_t* data, size_t len, void* ctx) {
    KraitCurlEasy* e = (KraitCurlEasy*)ctx;
    if (e && e->write_fn) {
        uint64_t written = e->write_fn((const char*)data, 1u, (uint64_t)len, e->write_data);
        if (written != (uint64_t)len) {
            return -1;
        }
    }
    return 0;
}

int32_t curl_easy_perform(void* handle) {
    KraitCurlEasy* e = (KraitCurlEasy*)handle;
    const char* target_url;
    HcParsedUrl parsed;
    if (!e || e->magic != kCurlMagicEasy) {
        return K_CURLE_BAD_FUNCTION_ARGUMENT;
    }
    target_url = (e->url[0] != '\0') ? e->url : ((e->curlu && e->curlu->magic == kCurlMagicUrl) ? e->curlu->url : "");
    if (target_url[0] == '\0') {
        return K_CURLE_URL_MALFORMAT;
    }
    hc_strcpy(e->effective_url, sizeof(e->effective_url), target_url);
    if (hc_parse_url(target_url, e->port_override, &parsed)) {
        hc_strcpy(e->scheme, sizeof(e->scheme), parsed.scheme);
    }
    e->header_size = 0;
    e->size_download = 0;
    e->content_length_download = -1;
    e->content_type[0] = '\0';

    if (!hc_is_online()) {
        e->response_code = 200;
        return K_CURLE_OK;
    }

    {
        HcHttpRequestDesc desc;
        uint32_t status = 0u;
        uint32_t hdr_sz = 0u;
        int64_t body_sz = 0;
        uint32_t body_len = 0u;
        hc_zero(&desc, sizeof(desc));
        if (e->post_fields_ptr) {
            body_len =
                e->has_post_size ? (uint32_t)e->post_field_size : (uint32_t)hc_strlen((const char*)e->post_fields_ptr);
        }
        desc.method = e->method;
        desc.url = target_url;
        desc.user_agent = e->user_agent;
        desc.port_override = e->port_override;
        desc.body = e->post_fields_ptr;
        desc.body_len = body_len;
        desc.curl_headers = e->req_headers;
        desc.timeout_ms = e->timeout_ms;
        desc.connect_timeout_ms = e->connect_timeout_ms;
        desc.follow_redirects = e->follow_location;
        desc.ssl_verify = (e->ssl_verify_peer && e->ssl_verify_host) ? 1u : 0u;
        desc.header_sink = curl_header_sink;
        desc.header_ctx = e;
        desc.body_sink = curl_body_sink;
        desc.body_ctx = e;
        desc.out_status = &status;
        desc.out_header_size = &hdr_sz;
        desc.out_body_size = &body_sz;
        desc.out_content_type = e->content_type;
        desc.out_content_type_cap = sizeof(e->content_type);
        {
            int32_t rc = hc_winhttp_execute(&desc);
            e->response_code = (int32_t)status;
            e->header_size = (int32_t)hdr_sz;
            e->size_download = body_sz;
            e->content_length_download = body_sz;
            if (rc != K_CURLE_OK && e->error_buffer) {
                hc_strcpy(e->error_buffer, 256u, "WinHTTP request failed");
            }
            return rc;
        }
    }
}

int32_t curl_easy_getinfo(void* handle, int32_t info, void* out) {
    KraitCurlEasy* e = (KraitCurlEasy*)handle;
    uint32_t uinfo = (uint32_t)info;
    if (!e || e->magic != kCurlMagicEasy || !out) {
        return K_CURLE_BAD_FUNCTION_ARGUMENT;
    }
    switch (uinfo) {
    case K_CURLINFO_RESPONSE_CODE:
        *(int32_t*)out = e->response_code;
        return K_CURLE_OK;
    case K_CURLINFO_HEADER_SIZE:
        *(int32_t*)out = e->header_size;
        return K_CURLE_OK;
    case K_CURLINFO_REDIRECT_COUNT:
        *(int32_t*)out = e->redirect_count;
        return K_CURLE_OK;
    case K_CURLINFO_EFFECTIVE_URL:
        *(const char**)out = e->effective_url;
        return K_CURLE_OK;
    case K_CURLINFO_CONTENT_TYPE:
        *(const char**)out = (e->content_type[0] != '\0') ? e->content_type : (const char*)0;
        return K_CURLE_OK;
    case K_CURLINFO_SCHEME:
        *(const char**)out = e->scheme;
        return K_CURLE_OK;
    case K_CURLINFO_PRIVATE:
        *(void**)out = e->private_data;
        return K_CURLE_OK;
    case K_CURLINFO_TOTAL_TIME:
        *(double*)out = e->total_time;
        return K_CURLE_OK;
    case K_CURLINFO_SIZE_DOWNLOAD:
        *(double*)out = (double)e->size_download;
        return K_CURLE_OK;
    case K_CURLINFO_CONTENT_LENGTH_DOWNLOAD:
        *(double*)out = (double)e->content_length_download;
        return K_CURLE_OK;
    case K_CURLINFO_SIZE_DOWNLOAD_T:
        *(int64_t*)out = e->size_download;
        return K_CURLE_OK;
    case K_CURLINFO_CONTENT_LENGTH_DOWNLOAD_T:
        *(int64_t*)out = e->content_length_download;
        return K_CURLE_OK;
    default: {
        uint32_t type = uinfo & 0x00F00000u;
        if (type == K_CURLINFO_LONG) {
            *(int32_t*)out = 0;
            return K_CURLE_OK;
        }
        if (type == K_CURLINFO_STRING || type == K_CURLINFO_DOUBLE || type == K_CURLINFO_OFF_T || type == 0x00400000u ||
            type == 0x00500000u) {
            hc_zero(out, sizeof(uint64_t));
            return K_CURLE_OK;
        }
        return K_CURLE_UNKNOWN_OPTION;
    }
    }
}

int32_t curl_easy_pause(void* handle, int32_t bitmask) {
    KraitCurlEasy* e = (KraitCurlEasy*)handle;
    (void)bitmask;
    return (e && e->magic == kCurlMagicEasy) ? K_CURLE_OK : K_CURLE_BAD_FUNCTION_ARGUMENT;
}

int32_t curl_easy_recv(void* handle, void* buffer, size_t buflen, size_t* n) {
    KraitCurlEasy* e = (KraitCurlEasy*)handle;
    (void)buflen;
    if (n) {
        *n = 0u;
    }
    if (!e || e->magic != kCurlMagicEasy || !buffer || !n) {
        return K_CURLE_BAD_FUNCTION_ARGUMENT;
    }
    return K_CURLE_AGAIN;
}

int32_t curl_easy_send(void* handle, const void* buffer, size_t buflen, size_t* n) {
    KraitCurlEasy* e = (KraitCurlEasy*)handle;
    (void)buflen;
    if (n) {
        *n = 0u;
    }
    if (!e || e->magic != kCurlMagicEasy || !buffer || !n) {
        return K_CURLE_BAD_FUNCTION_ARGUMENT;
    }
    return K_CURLE_AGAIN;
}

int32_t curl_easy_upkeep(void* handle) {
    KraitCurlEasy* e = (KraitCurlEasy*)handle;
    return (e && e->magic == kCurlMagicEasy) ? K_CURLE_OK : K_CURLE_BAD_FUNCTION_ARGUMENT;
}

int32_t curl_ws_recv(void* handle, void* buffer, size_t buflen, size_t* recv, const KraitCurlWsFrame** metap) {
    KraitCurlEasy* e = (KraitCurlEasy*)handle;
    (void)buflen;
    if (recv) {
        *recv = 0u;
    }
    if (metap) {
        *metap = (const KraitCurlWsFrame*)0;
    }
    if (!e || e->magic != kCurlMagicEasy || !buffer || !recv || !metap) {
        return K_CURLE_BAD_FUNCTION_ARGUMENT;
    }
    return K_CURLE_AGAIN;
}

int32_t curl_ws_send(void* handle, const void* buffer, size_t buflen, size_t* sent, int64_t fragsize, uint32_t flags) {
    KraitCurlEasy* e = (KraitCurlEasy*)handle;
    (void)buflen;
    (void)fragsize;
    (void)flags;
    if (sent) {
        *sent = 0u;
    }
    if (!e || e->magic != kCurlMagicEasy || !buffer || !sent) {
        return K_CURLE_BAD_FUNCTION_ARGUMENT;
    }
    return K_CURLE_AGAIN;
}

const KraitCurlWsFrame* curl_ws_meta(void* handle) {
    (void)handle;
    return (const KraitCurlWsFrame*)0;
}

const char* curl_easy_strerror(int32_t c) {
    switch (c) {
    case K_CURLE_OK:
        return "No error";
    case K_CURLE_UNSUPPORTED_PROTOCOL:
        return "Unsupported protocol";
    case K_CURLE_URL_MALFORMAT:
        return "URL using bad/illegal format or missing URL";
    case K_CURLE_COULDNT_RESOLVE_HOST:
        return "Could not resolve host name";
    case K_CURLE_COULDNT_CONNECT:
        return "Could not connect to server";
    case K_CURLE_OPERATION_TIMEDOUT:
        return "Timeout was reached";
    case K_CURLE_SSL_CONNECT_ERROR:
        return "SSL connect error";
    case K_CURLE_BAD_FUNCTION_ARGUMENT:
        return "Bad function argument";
    case K_CURLE_AGAIN:
        return "Socket not ready for send/recv";
    default:
        return "Error";
    }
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
int32_t curl_getdate(void) {
    return 0;
}
void curl_global_cleanup(void) {}
int32_t curl_global_init(long flags) {
    (void)flags;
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

void* curl_multi_init(void) {
    KraitCurlMulti* m = (KraitCurlMulti*)HeapAlloc(GetProcessHeap(), 8u, sizeof(KraitCurlMulti));
    if (!m) {
        return (void*)0;
    }
    m->magic = kCurlMagicMulti;
    return m;
}

int32_t curl_multi_cleanup(void* a) {
    KraitCurlMulti* m = (KraitCurlMulti*)a;
    if (!m || m->magic != kCurlMagicMulti) {
        return K_CURLM_BAD_HANDLE;
    }
    m->magic = 0u;
    HeapFree(GetProcessHeap(), 0u, m);
    return K_CURLM_OK;
}

int32_t curl_multi_add_handle(void* multi, void* easy) {
    KraitCurlMulti* m = (KraitCurlMulti*)multi;
    uint32_t i;
    if (!m || m->magic != kCurlMagicMulti) {
        return K_CURLM_BAD_HANDLE;
    }
    if (!easy) {
        return K_CURLM_BAD_EASY_HANDLE;
    }
    for (i = 0u; i < m->handle_count; ++i) {
        if (m->handles[i] == easy) {
            return K_CURLM_ADDED_ALREADY;
        }
    }
    if (m->handle_count >= CURL_MAX_MULTI) {
        return K_CURLM_INTERNAL_ERROR;
    }
    m->handles[m->handle_count++] = (KraitCurlEasy*)easy;
    return K_CURLM_OK;
}

int32_t curl_multi_remove_handle(void* multi, void* easy) {
    KraitCurlMulti* m = (KraitCurlMulti*)multi;
    uint32_t i;
    if (!m || m->magic != kCurlMagicMulti) {
        return K_CURLM_BAD_HANDLE;
    }
    if (!easy) {
        return K_CURLM_BAD_EASY_HANDLE;
    }
    for (i = 0u; i < m->handle_count; ++i) {
        if (m->handles[i] == easy) {
            uint32_t j;
            for (j = i + 1u; j < m->handle_count; ++j) {
                m->handles[j - 1u] = m->handles[j];
            }
            m->handle_count--;
            m->handles[m->handle_count] = (KraitCurlEasy*)0;
            break;
        }
    }
    return K_CURLM_OK;
}

int32_t curl_multi_perform(void* multi, int32_t* running_handles) {
    KraitCurlMulti* m = (KraitCurlMulti*)multi;
    if (!m || m->magic != kCurlMagicMulti) {
        return K_CURLM_BAD_HANDLE;
    }
    while (m->handle_count > 0u) {
        KraitCurlEasy* e = m->handles[0];
        int32_t rc = curl_easy_perform(e);
        curl_multi_remove_handle(m, e);
        if (m->done_count < CURL_MAX_MULTI) {
            uint32_t slot = (m->done_head + m->done_count) % CURL_MAX_MULTI;
            m->done_queue[slot].msg = 1; /* CURLMSG_DONE */
            m->done_queue[slot].easy_handle = e;
            m->done_queue[slot].result = rc;
            m->done_count++;
        }
    }
    if (running_handles) {
        *running_handles = 0;
    }
    return K_CURLM_OK;
}

void* curl_multi_info_read(void* multi, int32_t* msgs_in_queue) {
    KraitCurlMulti* m = (KraitCurlMulti*)multi;
    if (!m || m->magic != kCurlMagicMulti || m->done_count == 0u) {
        if (msgs_in_queue) {
            *msgs_in_queue = 0;
        }
        return (void*)0;
    }
    m->last_msg.msg = m->done_queue[m->done_head].msg;
    m->last_msg.easy_handle = m->done_queue[m->done_head].easy_handle;
    m->last_msg.result = m->done_queue[m->done_head].result;
    m->done_head = (m->done_head + 1u) % CURL_MAX_MULTI;
    m->done_count--;
    if (msgs_in_queue) {
        *msgs_in_queue = (int32_t)m->done_count;
    }
    return &m->last_msg;
}

int32_t curl_multi_poll(void* multi, void* extra_fds, uint32_t extra_nfds, int32_t timeout_ms, int32_t* numfds) {
    KraitCurlMulti* m = (KraitCurlMulti*)multi;
    (void)extra_fds;
    (void)extra_nfds;
    (void)timeout_ms;
    if (!m || m->magic != kCurlMagicMulti) {
        return K_CURLM_BAD_HANDLE;
    }
    if (numfds) {
        *numfds = (m->done_count > 0u) ? 1 : 0;
    }
    return K_CURLM_OK;
}

int32_t curl_multi_wait(void* multi, void* extra_fds, uint32_t extra_nfds, int32_t timeout_ms, int32_t* numfds) {
    return curl_multi_poll(multi, extra_fds, extra_nfds, timeout_ms, numfds);
}

int32_t curl_multi_setopt(void* multi, int32_t opt, ...) {
    KraitCurlMulti* m = (KraitCurlMulti*)multi;
    (void)opt;
    if (!m || m->magic != kCurlMagicMulti) {
        return K_CURLM_BAD_HANDLE;
    }
    return K_CURLM_OK;
}

int32_t curl_multi_fdset(void* multi, void* r, void* w, void* e, int32_t* max_fd) {
    KraitCurlMulti* m = (KraitCurlMulti*)multi;
    (void)r;
    (void)w;
    (void)e;
    if (!m || m->magic != kCurlMagicMulti) {
        return K_CURLM_BAD_HANDLE;
    }
    if (max_fd) {
        *max_fd = -1;
    }
    return K_CURLM_OK;
}

int32_t curl_multi_timeout(void* multi, long* milliseconds) {
    KraitCurlMulti* m = (KraitCurlMulti*)multi;
    if (!m || m->magic != kCurlMagicMulti) {
        return K_CURLM_BAD_HANDLE;
    }
    if (!milliseconds) {
        return K_CURLM_INTERNAL_ERROR;
    }
    *milliseconds = (m->handle_count > 0u) ? 0L : -1L;
    return K_CURLM_OK;
}

int32_t curl_multi_assign(void* multi, intptr_t sockfd, void* sockp) {
    KraitCurlMulti* m = (KraitCurlMulti*)multi;
    (void)sockfd;
    (void)sockp;
    return (m && m->magic == kCurlMagicMulti) ? K_CURLM_OK : K_CURLM_BAD_HANDLE;
}

int32_t curl_multi_socket_action(void* multi, intptr_t s, int32_t ev_bitmask, int32_t* running_handles) {
    (void)s;
    (void)ev_bitmask;
    return curl_multi_perform(multi, running_handles);
}

const char* curl_multi_strerror(int32_t c) {
    return (c == K_CURLM_OK) ? "No error" : "CURLM error";
}

int32_t curl_multi_wakeup(void* multi) {
    KraitCurlMulti* m = (KraitCurlMulti*)multi;
    return (m && m->magic == kCurlMagicMulti) ? K_CURLM_OK : K_CURLM_BAD_HANDLE;
}

void curl_share_cleanup(void* a) {
    (void)a;
}
void* curl_share_init(void) {
    return (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
}
int32_t curl_share_setopt(void) {
    return 0;
}
const char* curl_share_strerror(int32_t c) {
    (void)c;
    return "No error";
}

void* curl_slist_append(void* list, const char* s) {
    void* heap = GetProcessHeap();
    const char* src = s ? s : "";
    size_t len = hc_strlen(src);
    KraitCurlSlist* node;
    char* copy;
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
    if (len > 0u) {
        hc_memcpy(copy, src, len);
    }
    copy[len] = '\0';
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

void* curl_url(void) {
    KraitCurlUrl* u = (KraitCurlUrl*)HeapAlloc(GetProcessHeap(), 8u, sizeof(KraitCurlUrl));
    if (!u) {
        return (void*)0;
    }
    u->magic = kCurlMagicUrl;
    return u;
}

void curl_url_cleanup(void* a) {
    KraitCurlUrl* u = (KraitCurlUrl*)a;
    if (!u || u->magic != kCurlMagicUrl) {
        return;
    }
    u->magic = 0u;
    HeapFree(GetProcessHeap(), 0u, u);
}

void* curl_url_dup(void* h) {
    KraitCurlUrl* src = (KraitCurlUrl*)h;
    KraitCurlUrl* dst;
    if (!src || src->magic != kCurlMagicUrl) {
        return (void*)0;
    }
    dst = (KraitCurlUrl*)curl_url();
    if (!dst) {
        return (void*)0;
    }
    hc_memcpy(dst, src, sizeof(*dst));
    return dst;
}

int32_t curl_url_set(void* handle, int32_t what, const char* part, uint32_t flags) {
    KraitCurlUrl* u = (KraitCurlUrl*)handle;
    HcParsedUrl parsed;
    (void)flags;
    if (!u || u->magic != kCurlMagicUrl) {
        return 1; /* CURLUE_BAD_HANDLE */
    }
    switch (what) {
    case K_CURLUPART_URL:
        hc_strcpy(u->url, sizeof(u->url), part ? part : "");
        if (part && hc_parse_url(part, 0u, &parsed)) {
            hc_strcpy(u->scheme, sizeof(u->scheme), parsed.scheme);
            hc_strcpy(u->host, sizeof(u->host), parsed.host);
            hc_strcpy(u->path, sizeof(u->path), parsed.path);
        }
        return 0;
    case K_CURLUPART_SCHEME:
        hc_strcpy(u->scheme, sizeof(u->scheme), part ? part : "");
        return 0;
    case K_CURLUPART_HOST:
        hc_strcpy(u->host, sizeof(u->host), part ? part : "");
        return 0;
    case K_CURLUPART_PORT:
        hc_strcpy(u->port, sizeof(u->port), part ? part : "");
        return 0;
    case K_CURLUPART_PATH:
        hc_strcpy(u->path, sizeof(u->path), part ? part : "");
        return 0;
    case K_CURLUPART_QUERY:
        hc_strcpy(u->query, sizeof(u->query), part ? part : "");
        return 0;
    default:
        return 0;
    }
}

int32_t curl_url_get(void* handle, int32_t what, char** part, uint32_t flags) {
    KraitCurlUrl* u = (KraitCurlUrl*)handle;
    const char* src = (const char*)0;
    (void)flags;
    if (!u || u->magic != kCurlMagicUrl || !part) {
        return 1;
    }
    *part = (char*)0;
    switch (what) {
    case K_CURLUPART_URL:
        src = u->url;
        break;
    case K_CURLUPART_SCHEME:
        src = u->scheme;
        break;
    case K_CURLUPART_HOST:
        src = u->host;
        break;
    case K_CURLUPART_PORT:
        src = u->port;
        break;
    case K_CURLUPART_PATH:
        src = u->path;
        break;
    case K_CURLUPART_QUERY:
        src = u->query;
        break;
    default:
        return 11; /* CURLUE_NO_PART */
    }
    if (!src || src[0] == '\0') {
        return 11;
    }
    *part = hc_strdup(src);
    return *part ? 0 : 2;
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

/* ---------- libHttpClient ---------- */

static int32_t hc_call_append_resp_bytes(KraitHcCall* call, const uint8_t* src, size_t n) {
    void* heap = GetProcessHeap();
    if (!call || !src || n == 0u) {
        return 0;
    }
    if (call->resp_body_len + n > HC_MAX_BODY_BYTES) {
        return kHcHrOutOfMemory;
    }
    if (call->resp_body_len + n + 1u > call->resp_body_cap) {
        size_t new_cap = call->resp_body_cap ? call->resp_body_cap * 2u : 4096u;
        uint8_t* nb;
        while (new_cap < call->resp_body_len + n + 1u) {
            new_cap *= 2u;
        }
        if (call->resp_body) {
            nb = (uint8_t*)HeapReAlloc(heap, 8u, call->resp_body, new_cap);
        } else {
            nb = (uint8_t*)HeapAlloc(heap, 8u, new_cap);
        }
        if (!nb) {
            return kHcHrOutOfMemory;
        }
        call->resp_body = nb;
        call->resp_body_cap = new_cap;
    }
    hc_memcpy(call->resp_body + call->resp_body_len, src, n);
    call->resp_body_len += n;
    call->resp_body[call->resp_body_len] = 0u;
    return 0;
}

static int32_t hc_call_header_sink(const char* line, size_t len, void* ctx) {
    KraitHcCall* call = (KraitHcCall*)ctx;
    size_t colon = 0u;
    char name[256];
    char val[768];
    if (!call || !line || len == 0u) {
        return 0;
    }
    while (colon < len && line[colon] != ':') {
        ++colon;
    }
    if (colon == 0u || colon >= len) {
        return 0;
    }
    {
        size_t ncopy = (colon < sizeof(name) - 1u) ? colon : sizeof(name) - 1u;
        size_t vstart = colon + 1u;
        size_t vcopy;
        hc_memcpy(name, line, ncopy);
        name[ncopy] = '\0';
        while (vstart < len && (line[vstart] == ' ' || line[vstart] == '\t')) {
            ++vstart;
        }
        vcopy = (len - vstart < sizeof(val) - 1u) ? (len - vstart) : sizeof(val) - 1u;
        if (vcopy > 0u) {
            hc_memcpy(val, line + vstart, vcopy);
        }
        val[vcopy] = '\0';
        (void)hc_set_header_pair(call->resp_headers, &call->resp_header_count, name, val);
    }
    return 0;
}

static int32_t hc_call_body_sink(const uint8_t* data, size_t len, void* ctx) {
    KraitHcCall* call = (KraitHcCall*)ctx;
    if (!call) {
        return -1;
    }
    if (call->write_fn) {
        return call->write_fn(call, data, len, call->write_ctx);
    }
    return hc_call_append_resp_bytes(call, data, len);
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
    void* heap = GetProcessHeap();
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    if (__atomic_sub_fetch(&call->ref_count, 1, __ATOMIC_ACQ_REL) <= 0) {
        hc_free_headers(call->req_headers, &call->req_header_count);
        hc_free_headers(call->resp_headers, &call->resp_header_count);
        if (call->req_body) {
            HeapFree(heap, 0u, call->req_body);
        }
        if (call->resp_body) {
            HeapFree(heap, 0u, call->resp_body);
        }
        call->magic = 0u;
        HeapFree(heap, 0u, call);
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
    call->timeout_secs = 30u;
    call->timeout_window_secs = 20u;
    call->ssl_validation = 1u;
    hc_strcpy(call->method, sizeof(call->method), "GET");
    *out = call;
    return 0;
}

void* HCHttpCallDuplicateHandle(void* h) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return (void*)0;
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
    int32_t async_hr = 0;
    if (call && call->magic == kHcMagicCall) {
        call->resp_body_len = 0u;
        hc_free_headers(call->resp_headers, &call->resp_header_count);
        call->network_error_code = 0;
        call->platform_network_error_code = 0u;
        call->platform_error_msg[0] = '\0';

        if (hc_is_online() && call->url[0] != '\0' && hc_winhttp_ensure()) {
            HcHttpRequestDesc desc;
            uint32_t status = 0u;
            uint32_t win32_err = 0u;
            int32_t rc;
            hc_zero(&desc, sizeof(desc));
            desc.method = call->method;
            desc.url = call->url;
            desc.user_agent = "Krait-libHttpClient/2.0";
            desc.body = call->req_body;
            desc.body_len = call->req_body_len;
            desc.hc_headers = call->req_headers;
            desc.hc_header_count = call->req_header_count;
            desc.timeout_ms = call->timeout_secs * 1000u;
            desc.follow_redirects = 1u;
            desc.ssl_verify = call->ssl_validation;
            desc.header_sink = hc_call_header_sink;
            desc.header_ctx = call;
            desc.body_sink = hc_call_body_sink;
            desc.body_ctx = call;
            desc.out_status = &status;
            desc.out_win32_err = &win32_err;
            rc = hc_winhttp_execute(&desc);
            call->status_code = status;
            if (rc != K_CURLE_OK) {
                call->network_error_code = kHcHrFail;
                call->platform_network_error_code = win32_err;
                hc_strcpy(call->platform_error_msg, sizeof(call->platform_error_msg), "WinHTTP transport error");
            }
        } else {
            call->status_code = 200u;
            if (call->write_fn) {
                (void)call->write_fn(p0, (const uint8_t*)kHcEmptyJson, 2u, call->write_ctx);
            } else {
                (void)hc_call_append_resp_bytes(call, (const uint8_t*)kHcEmptyJson, 2u);
            }
        }
    }
    krait_pe_async_complete((KraitPeAsyncBlock*)p1, async_hr, 0u);
    return 0;
}

int32_t HCHttpCallRequestEnableGzipCompression(void* h, uint8_t enabled) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->gzip_enabled = enabled ? 1u : 0u;
    return 0;
}

int32_t HCHttpCallRequestGetHeader(void* h, const char* name, const char** value) {
    KraitHcCall* call = (KraitHcCall*)h;
    uint32_t i;
    if (!call || call->magic != kHcMagicCall || !name || !value) {
        return kHcHrInvalidArg;
    }
    *value = (const char*)0;
    for (i = 0u; i < call->req_header_count; ++i) {
        if (hc_strieq(call->req_headers[i].name, name)) {
            *value = call->req_headers[i].value;
            break;
        }
    }
    return 0;
}

int32_t HCHttpCallRequestGetHeaderAtIndex(void* h, uint32_t idx, const char** name, const char** value) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || idx >= call->req_header_count) {
        if (name) {
            *name = (const char*)0;
        }
        if (value) {
            *value = (const char*)0;
        }
        return kHcHrInvalidArg;
    }
    if (name) {
        *name = call->req_headers[idx].name;
    }
    if (value) {
        *value = call->req_headers[idx].value;
    }
    return 0;
}

int32_t HCHttpCallRequestGetNumHeaders(void* h, uint32_t* count) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !count) {
        return kHcHrInvalidArg;
    }
    *count = call->req_header_count;
    return 0;
}

int32_t HCHttpCallRequestGetRequestBodyBytes(void* h, const uint8_t** body, uint32_t* body_size) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    if (body) {
        *body = call->req_body;
    }
    if (body_size) {
        *body_size = call->req_body_len;
    }
    return 0;
}

int32_t HCHttpCallRequestGetRequestBodyReadFunction(void* h, void** read_fn, void** context) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    if (read_fn) {
        *read_fn = call->req_body_read_fn;
    }
    if (context) {
        *context = call->req_body_read_ctx;
    }
    return 0;
}

int32_t HCHttpCallRequestGetRequestBodyString(void* h, const char** body) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !body) {
        return kHcHrInvalidArg;
    }
    *body = call->req_body ? (const char*)call->req_body : "";
    return 0;
}

int32_t HCHttpCallRequestGetRetryAllowed(void* h, uint8_t* allowed) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !allowed) {
        return kHcHrInvalidArg;
    }
    *allowed = call->retry_allowed;
    return 0;
}

int32_t HCHttpCallRequestGetRetryCacheId(void* h, uint32_t* cache_id) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !cache_id) {
        return kHcHrInvalidArg;
    }
    *cache_id = call->retry_cache_id;
    return 0;
}

int32_t HCHttpCallRequestGetRetryDelay(void* h, uint32_t* delay_secs) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !delay_secs) {
        return kHcHrInvalidArg;
    }
    *delay_secs = call->retry_delay_secs;
    return 0;
}

int32_t HCHttpCallRequestGetTimeout(void* h, uint32_t* timeout_secs) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !timeout_secs) {
        return kHcHrInvalidArg;
    }
    *timeout_secs = call->timeout_secs;
    return 0;
}

int32_t HCHttpCallRequestGetTimeoutWindow(void* h, uint32_t* window_secs) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !window_secs) {
        return kHcHrInvalidArg;
    }
    *window_secs = call->timeout_window_secs;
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

int32_t HCHttpCallRequestSetHeader(void* h, const char* name, const char* value, uint8_t allow_tracing) {
    KraitHcCall* call = (KraitHcCall*)h;
    (void)allow_tracing;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    return hc_set_header_pair(call->req_headers, &call->req_header_count, name, value);
}

int32_t HCHttpCallRequestSetRequestBodyBytes(void* h, const uint8_t* body, uint32_t body_size) {
    KraitHcCall* call = (KraitHcCall*)h;
    void* heap = GetProcessHeap();
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    if (call->req_body) {
        HeapFree(heap, 0u, call->req_body);
        call->req_body = (uint8_t*)0;
        call->req_body_len = 0u;
    }
    if (body && body_size > 0u) {
        uint8_t* copy = (uint8_t*)HeapAlloc(heap, 8u, (size_t)body_size + 1u);
        if (!copy) {
            return kHcHrOutOfMemory;
        }
        hc_memcpy(copy, body, body_size);
        copy[body_size] = 0u;
        call->req_body = copy;
        call->req_body_len = body_size;
    }
    return 0;
}

int32_t HCHttpCallRequestSetRequestBodyReadFunction(void* h, void* read_fn, void* context) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->req_body_read_fn = read_fn;
    call->req_body_read_ctx = context;
    return 0;
}

int32_t HCHttpCallRequestSetRequestBodyString(void* h, const char* body) {
    uint32_t len = body ? (uint32_t)hc_strlen(body) : 0u;
    return HCHttpCallRequestSetRequestBodyBytes(h, (const uint8_t*)body, len);
}

int32_t HCHttpCallRequestSetRetryAllowed(void* h, uint8_t allowed) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->retry_allowed = allowed ? 1u : 0u;
    return 0;
}

int32_t HCHttpCallRequestSetRetryCacheId(void* h, uint32_t cache_id) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->retry_cache_id = cache_id;
    return 0;
}

int32_t HCHttpCallRequestSetRetryDelay(void* h, uint32_t delay_secs) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->retry_delay_secs = delay_secs;
    return 0;
}

int32_t HCHttpCallRequestSetSSLValidation(void* h, uint8_t enforce) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->ssl_validation = enforce ? 1u : 0u;
    return 0;
}

int32_t HCHttpCallRequestSetTimeout(void* h, uint32_t timeout_secs) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->timeout_secs = timeout_secs;
    return 0;
}

int32_t HCHttpCallRequestSetTimeoutWindow(void* h, uint32_t window_secs) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->timeout_window_secs = window_secs;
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

int32_t HCHttpCallResponseAppendResponseBodyBytes(void* h, const uint8_t* body, size_t body_size) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    return hc_call_append_resp_bytes(call, body, body_size);
}

int32_t HCHttpCallResponseGetHeader(void* h, const char* name, const char** out_val) {
    KraitHcCall* call = (KraitHcCall*)h;
    uint32_t i;
    if (!call || call->magic != kHcMagicCall || !name || !out_val) {
        return kHcHrInvalidArg;
    }
    *out_val = (const char*)0;
    for (i = 0u; i < call->resp_header_count; ++i) {
        if (hc_strieq(call->resp_headers[i].name, name)) {
            *out_val = call->resp_headers[i].value;
            break;
        }
    }
    return 0;
}

int32_t HCHttpCallResponseGetHeaderAtIndex(void* h, uint32_t idx, const char** out_name, const char** out_val) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || idx >= call->resp_header_count) {
        if (out_name) {
            *out_name = (const char*)0;
        }
        if (out_val) {
            *out_val = (const char*)0;
        }
        return kHcHrInvalidArg;
    }
    if (out_name) {
        *out_name = call->resp_headers[idx].name;
    }
    if (out_val) {
        *out_val = call->resp_headers[idx].value;
    }
    return 0;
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
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !out_num) {
        return kHcHrInvalidArg;
    }
    *out_num = call->resp_header_count;
    return 0;
}

int32_t HCHttpCallResponseGetPlatformNetworkErrorMessage(void* h, const char** out_msg) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !out_msg) {
        return kHcHrInvalidArg;
    }
    *out_msg = call->platform_error_msg;
    return 0;
}

int32_t HCHttpCallResponseGetResponseBodyBytes(void* h, size_t buf_size, uint8_t* buf, size_t* out_used) {
    KraitHcCall* call = (KraitHcCall*)h;
    const uint8_t* src;
    size_t slen;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    src = call->resp_body ? call->resp_body : (const uint8_t*)kHcEmptyJson;
    slen = call->resp_body ? call->resp_body_len : 2u;
    if (buf && buf_size >= slen) {
        hc_memcpy(buf, src, slen);
        if (out_used) {
            *out_used = slen;
        }
    } else if (out_used) {
        *out_used = 0u;
    }
    return 0;
}

int32_t HCHttpCallResponseGetResponseBodyBytesSize(void* h, size_t* out_size) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !out_size) {
        return kHcHrInvalidArg;
    }
    *out_size = call->resp_body ? call->resp_body_len : 2u;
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
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall || !out_str) {
        return kHcHrInvalidArg;
    }
    *out_str = call->resp_body ? (const char*)call->resp_body : kHcEmptyJson;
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

int32_t HCHttpCallResponseSetGzipCompressed(void* h, uint8_t compressed) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->resp_gzipped = compressed ? 1u : 0u;
    return 0;
}

int32_t HCHttpCallResponseSetHeader(void* h, const char* name, const char* value) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    return hc_set_header_pair(call->resp_headers, &call->resp_header_count, name, value);
}

int32_t HCHttpCallResponseSetHeaderWithLength(void* h, const char* name, uint32_t name_len, const char* value,
                                              uint32_t value_len) {
    char nbuf[256];
    char vbuf[768];
    size_t nc = (name_len < sizeof(nbuf) - 1u) ? name_len : sizeof(nbuf) - 1u;
    size_t vc = (value_len < sizeof(vbuf) - 1u) ? value_len : sizeof(vbuf) - 1u;
    if (!name || !value) {
        return kHcHrInvalidArg;
    }
    hc_memcpy(nbuf, name, nc);
    nbuf[nc] = '\0';
    hc_memcpy(vbuf, value, vc);
    vbuf[vc] = '\0';
    return HCHttpCallResponseSetHeader(h, nbuf, vbuf);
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

int32_t HCHttpCallResponseSetPlatformNetworkErrorMessage(void* h, const char* msg) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    hc_strcpy(call->platform_error_msg, sizeof(call->platform_error_msg), msg ? msg : "");
    return 0;
}

int32_t HCHttpCallResponseSetResponseBodyBytes(void* h, const uint8_t* body, size_t body_size) {
    KraitHcCall* call = (KraitHcCall*)h;
    if (!call || call->magic != kHcMagicCall) {
        return kHcHrInvalidArg;
    }
    call->resp_body_len = 0u;
    return hc_call_append_resp_bytes(call, body, body_size);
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

static void hc_ws_close_winhttp(KraitHcWebSocket* ws) {
    if (!ws || !g_winhttp.loaded) {
        return;
    }
    if (ws->winhttp_ws) {
        if (g_winhttp.ws_close) {
            g_winhttp.ws_close(ws->winhttp_ws, (uint16_t)K_WINHTTP_WS_NORMAL_CLOSE_STATUS, (void*)0, 0u);
        }
        g_winhttp.close_handle(ws->winhttp_ws);
        ws->winhttp_ws = (void*)0;
    }
    if (ws->winhttp_conn) {
        g_winhttp.close_handle(ws->winhttp_conn);
        ws->winhttp_conn = (void*)0;
    }
    if (ws->winhttp_session) {
        g_winhttp.close_handle(ws->winhttp_session);
        ws->winhttp_session = (void*)0;
    }
}

int32_t HCWebSocketCreate(void** out, KraitHcWsMsgFn msg_fn, KraitHcWsBinFn bin_fn, KraitHcWsCloseFn close_fn,
                          void* ctx) {
    KraitHcWebSocket* ws;
    if (!out) {
        return kHcHrInvalidArg;
    }
    ws = (KraitHcWebSocket*)HeapAlloc(GetProcessHeap(), 8u, sizeof(KraitHcWebSocket));
    if (!ws) {
        return kHcHrOutOfMemory;
    }
    ws->magic = kHcMagicWs;
    ws->ref_count = 1;
    ws->msg_fn = msg_fn;
    ws->bin_fn = bin_fn;
    ws->close_fn = close_fn;
    ws->event_ctx = ctx;
    ws->max_recv_size = 65536u;
    *out = ws;
    return 0;
}

void* HCWebSocketDuplicateHandle(void* h) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs) {
        return (void*)0;
    }
    __atomic_add_fetch(&ws->ref_count, 1, __ATOMIC_ACQ_REL);
    return ws;
}

int32_t HCWebSocketCloseHandle(void* h) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs) {
        return kHcHrInvalidArg;
    }
    if (__atomic_sub_fetch(&ws->ref_count, 1, __ATOMIC_ACQ_REL) <= 0) {
        hc_ws_close_winhttp(ws);
        hc_free_headers(ws->headers, &ws->header_count);
        ws->magic = 0u;
        HeapFree(GetProcessHeap(), 0u, ws);
    }
    return 0;
}

int32_t HCWebSocketConnectAsync(const char* uri, const char* subprotocol, void* h, KraitHcAsyncBlock* async) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    (void)subprotocol;
    if (ws && ws->magic == kHcMagicWs && uri && hc_is_online() && hc_winhttp_ensure() &&
        g_winhttp.ws_complete_upgrade) {
        HcParsedUrl parsed;
        if (hc_parse_url(uri, 0u, &parsed) && parsed.is_ws) {
            uint16_t w_host[256];
            uint16_t w_path[1024];
            uint16_t w_ua[] = {'K', 'r', 'a', 'i', 't', '-', 'W', 'S', 0};
            uint16_t w_get[] = {'G', 'E', 'T', 0};
            if (hc_utf8_to_wide(parsed.host, w_host, 256) > 0 && hc_utf8_to_wide(parsed.path, w_path, 1024) > 0) {
                void* sess = g_winhttp.open(w_ua, K_WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, (const uint16_t*)0,
                                            (const uint16_t*)0, 0u);
                if (sess) {
                    void* conn = g_winhttp.connect(sess, w_host, parsed.port, 0u);
                    void* req = conn ? g_winhttp.open_request(conn, w_get, w_path, (const uint16_t*)0,
                                                              (const uint16_t*)0, (const uint16_t**)0,
                                                              parsed.is_secure ? K_WINHTTP_FLAG_SECURE : 0u)
                                     : (void*)0;
                    if (req && g_winhttp.set_option &&
                        g_winhttp.set_option(req, K_WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, (void*)0, 0u) &&
                        g_winhttp.send_request(req, (const uint16_t*)0, 0u, (void*)0, 0u, 0u, 0u) &&
                        g_winhttp.receive_response(req, (void*)0)) {
                        void* upgraded = g_winhttp.ws_complete_upgrade(req, 0u);
                        g_winhttp.close_handle(req);
                        if (upgraded) {
                            hc_ws_close_winhttp(ws);
                            ws->winhttp_session = sess;
                            ws->winhttp_conn = conn;
                            ws->winhttp_ws = upgraded;
                        } else {
                            g_winhttp.close_handle(conn);
                            g_winhttp.close_handle(sess);
                        }
                    } else {
                        if (req) {
                            g_winhttp.close_handle(req);
                        }
                        if (conn) {
                            g_winhttp.close_handle(conn);
                        }
                        g_winhttp.close_handle(sess);
                    }
                }
            }
        }
    }
    hc_complete_async(async);
    return 0;
}

int32_t HCWebSocketDisconnect(void* h) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (ws && ws->magic == kHcMagicWs) {
        hc_ws_close_winhttp(ws);
    }
    return 0;
}

int32_t HCWebSocketGetBinaryMessageFragmentEventFunction(void* h, void** fn, void** context) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs) {
        return kHcHrInvalidArg;
    }
    if (fn) {
        *fn = (void*)(uintptr_t)ws->bin_frag_fn;
    }
    if (context) {
        *context = ws->bin_frag_ctx;
    }
    return 0;
}

int32_t HCWebSocketGetEventFunctions(void* h, void** msg_fn, void** bin_fn, void** close_fn, void** context) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs) {
        return kHcHrInvalidArg;
    }
    if (msg_fn) {
        *msg_fn = (void*)(uintptr_t)ws->msg_fn;
    }
    if (bin_fn) {
        *bin_fn = (void*)(uintptr_t)ws->bin_fn;
    }
    if (close_fn) {
        *close_fn = (void*)(uintptr_t)ws->close_fn;
    }
    if (context) {
        *context = ws->event_ctx;
    }
    return 0;
}

int32_t HCWebSocketGetHeader(void* h, const char* name, const char** value) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    uint32_t i;
    if (!ws || ws->magic != kHcMagicWs || !name || !value) {
        return kHcHrInvalidArg;
    }
    *value = (const char*)0;
    for (i = 0u; i < ws->header_count; ++i) {
        if (hc_strieq(ws->headers[i].name, name)) {
            *value = ws->headers[i].value;
            break;
        }
    }
    return 0;
}

int32_t HCWebSocketGetHeaderAtIndex(void* h, uint32_t idx, const char** name, const char** value) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs || idx >= ws->header_count) {
        if (name) {
            *name = (const char*)0;
        }
        if (value) {
            *value = (const char*)0;
        }
        return kHcHrInvalidArg;
    }
    if (name) {
        *name = ws->headers[idx].name;
    }
    if (value) {
        *value = ws->headers[idx].value;
    }
    return 0;
}

int32_t HCWebSocketGetNumHeaders(void* h, uint32_t* count) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs || !count) {
        return kHcHrInvalidArg;
    }
    *count = ws->header_count;
    return 0;
}

int32_t HCWebSocketGetProxyUri(void* h, const char** uri) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs || !uri) {
        return kHcHrInvalidArg;
    }
    *uri = ws->proxy_uri;
    return 0;
}

int32_t HCWebSocketSendBinaryMessageAsync(void* h, const uint8_t* msg, uint32_t len, KraitHcAsyncBlock* async) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (ws && ws->magic == kHcMagicWs && ws->winhttp_ws && g_winhttp.ws_send && msg) {
        (void)g_winhttp.ws_send(ws->winhttp_ws, K_WINHTTP_WS_BINARY_MESSAGE_BUFFER_TYPE, (void*)(uintptr_t)msg, len);
    }
    hc_complete_async(async);
    return 0;
}

int32_t HCWebSocketSendMessageAsync(void* h, const char* msg, KraitHcAsyncBlock* async) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (ws && ws->magic == kHcMagicWs && ws->winhttp_ws && g_winhttp.ws_send && msg) {
        (void)g_winhttp.ws_send(ws->winhttp_ws, K_WINHTTP_WS_UTF8_MESSAGE_BUFFER_TYPE, (void*)(uintptr_t)msg,
                                (uint32_t)hc_strlen(msg));
    }
    hc_complete_async(async);
    return 0;
}

int32_t HCWebSocketSetBinaryMessageFragmentEventFunction(void* h, KraitHcWsBinFragFn fn, void* ctx) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs) {
        return kHcHrInvalidArg;
    }
    ws->bin_frag_fn = fn;
    ws->bin_frag_ctx = ctx;
    return 0;
}

int32_t HCWebSocketSetHeader(void* h, const char* name, const char* value) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs) {
        return kHcHrInvalidArg;
    }
    return hc_set_header_pair(ws->headers, &ws->header_count, name, value);
}

int32_t HCWebSocketSetMaxReceiveBufferSize(void* h, size_t max_bytes) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs) {
        return kHcHrInvalidArg;
    }
    ws->max_recv_size = max_bytes;
    return 0;
}

int32_t HCWebSocketSetProxyUri(void* h, const char* uri) {
    KraitHcWebSocket* ws = (KraitHcWebSocket*)h;
    if (!ws || ws->magic != kHcMagicWs) {
        return kHcHrInvalidArg;
    }
    hc_strcpy(ws->proxy_uri, sizeof(ws->proxy_uri), uri ? uri : "");
    return 0;
}

int32_t HCWinHttpResume(void) {
    return 0;
}
int32_t HCWinHttpSuspend(void) {
    return 0;
}
