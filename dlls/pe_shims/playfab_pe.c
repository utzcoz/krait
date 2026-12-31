// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

#include "krait_async_pe.h"

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, size_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* ptr);
extern void OutputDebugStringA(const char* msg);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern int32_t CreateDirectoryA(const char* path, void* security_attrs);
extern void* LoadLibraryA(const char* name);
extern void* GetProcAddress(void* mod, const char* proc);
typedef struct KraitPfCriticalSection {
    uint64_t opaque[5];
} KraitPfCriticalSection;
extern void InitializeCriticalSection(KraitPfCriticalSection* cs);
extern void EnterCriticalSection(KraitPfCriticalSection* cs);
extern void LeaveCriticalSection(KraitPfCriticalSection* cs);
extern void DeleteCriticalSection(KraitPfCriticalSection* cs);
static KraitPfCriticalSection g_gc_cs;
static int32_t g_gc_cs_init = 0;
static void gc_lock(void) {
    if (g_gc_cs_init) {
        EnterCriticalSection(&g_gc_cs);
    }
}
static void gc_unlock(void) {
    if (g_gc_cs_init) {
        LeaveCriticalSection(&g_gc_cs);
    }
}
int _fltused = 0;
static uint64_t g_next_handle = 1u;

typedef struct KraitPfAsyncBlock {
    void* queue;
    void* context;
    void (*callback)(struct KraitPfAsyncBlock* async);
    uint8_t internal[32];
} KraitPfAsyncBlock;

static void pf_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static void pf_copy(void* dst, const void* src, size_t n) {
    volatile uint8_t* d = (volatile uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    size_t i;
    for (i = 0u; i < n; ++i) {
        d[i] = s[i];
    }
}

static size_t pf_strlen(const char* s) {
    size_t n = 0u;
    if (!s) {
        return 0u;
    }
    while (s[n] != '\0') {
        ++n;
    }
    return n;
}

static void pf_strcpy(char* dst, size_t cap, const char* src) {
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

static int32_t pf_copy_out_str(const char* src, size_t buf_size, char* buf, size_t* used) {
    size_t len = pf_strlen(src) + 1u;
    if (used) {
        *used = len;
    }
    if (!buf || buf_size < len) {
        return (int32_t)0x8007007Au;
    }
    pf_copy(buf, src ? src : "", len);
    return 0;
}

static const uint32_t kPfMagicServiceConfig = 0x50465343u;

typedef struct KraitPfServiceConfig {
    uint32_t magic;
    int32_t ref_count;
    char endpoint[256];
    char title_id[64];
} KraitPfServiceConfig;

static void pf_complete_async(KraitPfAsyncBlock* async) {
    krait_pe_async_complete((KraitPeAsyncBlock*)async, 0, 0u);
}

/* ---- Optional dynamic WinHTTP REST transport (gated on KRAIT_PLAYFAB_ONLINE=1) ---- */
typedef void* (*PfWhOpenFn)(const uint16_t*, uint32_t, const uint16_t*, const uint16_t*, uint32_t);
typedef void* (*PfWhConnectFn)(void*, const uint16_t*, uint16_t, uint32_t);
typedef void* (*PfWhOpenReqFn)(void*, const uint16_t*, const uint16_t*, const uint16_t*, const uint16_t*,
                               const uint16_t* const*, uint32_t);
typedef int32_t (*PfWhSendReqFn)(void*, const uint16_t*, uint32_t, void*, uint32_t, uint32_t, uintptr_t);
typedef int32_t (*PfWhRecvRespFn)(void*, void*);
typedef int32_t (*PfWhCloseFn)(void*);

static int32_t g_pf_wh_init = 0;
static PfWhOpenFn g_pf_wh_open = (PfWhOpenFn)0;
static PfWhConnectFn g_pf_wh_connect = (PfWhConnectFn)0;
static PfWhOpenReqFn g_pf_wh_open_req = (PfWhOpenReqFn)0;
static PfWhSendReqFn g_pf_wh_send_req = (PfWhSendReqFn)0;
static PfWhRecvRespFn g_pf_wh_recv_resp = (PfWhRecvRespFn)0;
static PfWhCloseFn g_pf_wh_close = (PfWhCloseFn)0;

static void pf_ascii_to_w(uint16_t* dst, size_t cap, const char* src) {
    size_t i = 0u;
    if (!dst || cap == 0u) {
        return;
    }
    if (src) {
        while (src[i] != '\0' && i + 1u < cap) {
            dst[i] = (uint16_t)(unsigned char)src[i];
            ++i;
        }
    }
    dst[i] = 0u;
}

static int pf_try_live_http_post(const char* path, const char* body_json) {
    char flag[16];
    char endpoint[256];
    char host[192];
    uint16_t whost[192];
    uint16_t wpath[192];
    uint16_t wpost[8] = {'P', 'O', 'S', 'T', 0u};
    uint16_t wagent[16] = {'K', 'r', 'a', 'i', 't', '/', '1', '.', '0', 0u};
    uint16_t whdrs[40] = {'C', 'o', 'n', 't', 'e', 'n', 't', '-', 'T', 'y', 'p', 'e', ':', ' ',  'a',  'p', 'p',
                          'l', 'i', 'c', 'a', 't', 'i', 'o', 'n', '/', 'j', 's', 'o', 'n', '\r', '\n', 0u};
    uint32_t fn, en, i = 0u, hlen = 0u, req_flags = 0u;
    uint16_t port = 443u;
    const char* p;
    void* ses;
    void* con;
    void* req;
    int32_t ok = 0;

    fn = GetEnvironmentVariableA("KRAIT_PLAYFAB_ONLINE", flag, (uint32_t)sizeof(flag));
    if (fn == 0u || flag[0] != '1') {
        return 0;
    }
    en = GetEnvironmentVariableA("KRAIT_PLAYFAB_ENDPOINT", endpoint, (uint32_t)sizeof(endpoint));
    if (en == 0u || en >= (uint32_t)sizeof(endpoint)) {
        return 0;
    }
    endpoint[en] = '\0';
    p = endpoint;
    if (p[0] == 'h' && p[1] == 't' && p[2] == 't' && p[3] == 'p') {
        if (p[4] == 's' && p[5] == ':' && p[6] == '/' && p[7] == '/') {
            p += 8;
            port = 443u;
            req_flags = 0x00800000u; /* WINHTTP_FLAG_SECURE */
        } else if (p[4] == ':' && p[5] == '/' && p[6] == '/') {
            p += 7;
            port = 80u;
            req_flags = 0u;
        }
    }
    while (p[i] != '\0' && p[i] != '/' && p[i] != ':' && hlen + 1u < sizeof(host)) {
        host[hlen++] = p[i++];
    }
    host[hlen] = '\0';
    if (hlen == 0u) {
        return 0;
    }
    if (p[i] == ':') {
        uint32_t parsed = 0u;
        ++i;
        while (p[i] >= '0' && p[i] <= '9') {
            parsed = parsed * 10u + (uint32_t)(p[i] - '0');
            ++i;
        }
        if (parsed > 0u && parsed <= 65535u) {
            port = (uint16_t)parsed;
        }
    }
    if (!__atomic_load_n(&g_pf_wh_init, __ATOMIC_ACQUIRE)) {
        void* wh = LoadLibraryA("winhttp.dll");
        if (wh) {
            g_pf_wh_open = (PfWhOpenFn)(uintptr_t)GetProcAddress(wh, "WinHttpOpen");
            g_pf_wh_connect = (PfWhConnectFn)(uintptr_t)GetProcAddress(wh, "WinHttpConnect");
            g_pf_wh_open_req = (PfWhOpenReqFn)(uintptr_t)GetProcAddress(wh, "WinHttpOpenRequest");
            g_pf_wh_send_req = (PfWhSendReqFn)(uintptr_t)GetProcAddress(wh, "WinHttpSendRequest");
            g_pf_wh_recv_resp = (PfWhRecvRespFn)(uintptr_t)GetProcAddress(wh, "WinHttpReceiveResponse");
            g_pf_wh_close = (PfWhCloseFn)(uintptr_t)GetProcAddress(wh, "WinHttpCloseHandle");
        }
        __atomic_store_n(&g_pf_wh_init, 1, __ATOMIC_RELEASE);
    }
    if (!g_pf_wh_open || !g_pf_wh_connect || !g_pf_wh_open_req || !g_pf_wh_send_req || !g_pf_wh_recv_resp ||
        !g_pf_wh_close) {
        return 0;
    }
    pf_ascii_to_w(whost, 192u, host);
    pf_ascii_to_w(wpath, 192u, path ? path : "/");
    ses = g_pf_wh_open(wagent, 0u, (const uint16_t*)0, (const uint16_t*)0, 0u);
    if (!ses) {
        return 0;
    }
    con = g_pf_wh_connect(ses, whost, port, 0u);
    if (con) {
        req = g_pf_wh_open_req(con, wpost, wpath, (const uint16_t*)0, (const uint16_t*)0, (const uint16_t* const*)0,
                               req_flags);
        if (req) {
            uint32_t blen = (uint32_t)pf_strlen(body_json ? body_json : "{}");
            if (g_pf_wh_send_req(req, whdrs, (uint32_t)-1, (void*)(body_json ? body_json : "{}"), blen, blen, 0u)) {
                ok = g_pf_wh_recv_resp(req, (void*)0);
            }
            g_pf_wh_close(req);
        }
        g_pf_wh_close(con);
    }
    g_pf_wh_close(ses);
    return ok ? 1 : 0;
}

/* ---- Optional dynamic ws2_32.dll KPF1 UDP framing (gated on KRAIT_PARTY_LAN_PORT) ---- */
typedef struct PfSockAddrIn {
    int16_t sin_family;
    uint16_t sin_port;
    uint32_t sin_addr;
    uint8_t sin_zero[8];
} PfSockAddrIn;

typedef int32_t (*PfWsaStartupFn)(uint16_t, void*);
typedef uintptr_t (*PfSocketFn)(int32_t, int32_t, int32_t);
typedef int32_t (*PfBindFn)(uintptr_t, const PfSockAddrIn*, int32_t);
typedef int32_t (*PfIoctlFn)(uintptr_t, long, uint32_t*);
typedef int32_t (*PfSendToFn)(uintptr_t, const void*, int32_t, int32_t, const PfSockAddrIn*, int32_t);
typedef int32_t (*PfRecvFromFn)(uintptr_t, void*, int32_t, int32_t, PfSockAddrIn*, int32_t*);

static int32_t g_pf_udp_init = 0;
static uintptr_t g_pf_udp_sock = ~(uintptr_t)0;
static uint16_t g_pf_udp_port = 0u;
static PfSendToFn g_pf_sendto = (PfSendToFn)0;
static PfRecvFromFn g_pf_recvfrom = (PfRecvFromFn)0;
static uint8_t g_pf_loop_ring[16][272];
static uint32_t g_pf_loop_len[16];
static uint32_t g_pf_loop_head = 0u;
static uint32_t g_pf_loop_tail = 0u;

static uint16_t pf_htons(uint16_t v) {
    return (uint16_t)((v >> 8) | (v << 8));
}

static void pf_udp_ensure_init(void) {
    char pbuf[16];
    uint32_t pn, i = 0u, port = 0u;
    void* ws;
    PfWsaStartupFn wsa_start;
    PfSocketFn sock_fn;
    PfBindFn bind_fn;
    PfIoctlFn ioctl_fn;
    uint8_t wsa_data[512];
    PfSockAddrIn addr;
    uint32_t nonblock = 1u;

    if (__atomic_load_n(&g_pf_udp_init, __ATOMIC_ACQUIRE)) {
        return;
    }
    pn = GetEnvironmentVariableA("KRAIT_PARTY_LAN_PORT", pbuf, (uint32_t)sizeof(pbuf));
    if (pn > 0u && pn < (uint32_t)sizeof(pbuf)) {
        pbuf[pn] = '\0';
        while (pbuf[i] >= '0' && pbuf[i] <= '9') {
            port = port * 10u + (uint32_t)(pbuf[i] - '0');
            ++i;
        }
        if (port > 0u && port <= 65535u) {
            ws = LoadLibraryA("ws2_32.dll");
            if (ws) {
                wsa_start = (PfWsaStartupFn)(uintptr_t)GetProcAddress(ws, "WSAStartup");
                sock_fn = (PfSocketFn)(uintptr_t)GetProcAddress(ws, "socket");
                bind_fn = (PfBindFn)(uintptr_t)GetProcAddress(ws, "bind");
                ioctl_fn = (PfIoctlFn)(uintptr_t)GetProcAddress(ws, "ioctlsocket");
                g_pf_sendto = (PfSendToFn)(uintptr_t)GetProcAddress(ws, "sendto");
                g_pf_recvfrom = (PfRecvFromFn)(uintptr_t)GetProcAddress(ws, "recvfrom");
                if (wsa_start && sock_fn && bind_fn && ioctl_fn && g_pf_sendto && g_pf_recvfrom) {
                    pf_zero(wsa_data, sizeof(wsa_data));
                    if (wsa_start(0x0202u, wsa_data) == 0) {
                        uintptr_t s = sock_fn(2, 2, 17); /* AF_INET, SOCK_DGRAM, IPPROTO_UDP */
                        if (s != ~(uintptr_t)0) {
                            pf_zero(&addr, sizeof(addr));
                            addr.sin_family = 2;
                            addr.sin_port = pf_htons((uint16_t)port);
                            addr.sin_addr = 0x0100007Fu; /* 127.0.0.1 in network byte order */
                            if (bind_fn(s, &addr, (int32_t)sizeof(addr)) == 0) {
                                ioctl_fn(s, (long)0x8004667Eu, &nonblock);
                                g_pf_udp_sock = s;
                                g_pf_udp_port = (uint16_t)port;
                            }
                        }
                    }
                }
            }
        }
    }
    __atomic_store_n(&g_pf_udp_init, 1, __ATOMIC_RELEASE);
}

static void pf_udp_send_framed(uint16_t channel, uint32_t sender_id, const uint8_t* data, uint32_t len) {
    uint8_t frame[272];
    uint32_t pay_len = len > 256u ? 256u : len;
    frame[0] = 'K';
    frame[1] = 'P';
    frame[2] = 'F';
    frame[3] = '1';
    frame[4] = 1u;
    frame[5] = 0u;
    frame[6] = (uint8_t)(channel & 0xFFu);
    frame[7] = (uint8_t)((channel >> 8) & 0xFFu);
    frame[8] = (uint8_t)(sender_id & 0xFFu);
    frame[9] = (uint8_t)((sender_id >> 8) & 0xFFu);
    frame[10] = (uint8_t)((sender_id >> 16) & 0xFFu);
    frame[11] = (uint8_t)((sender_id >> 24) & 0xFFu);
    frame[12] = (uint8_t)(pay_len & 0xFFu);
    frame[13] = (uint8_t)((pay_len >> 8) & 0xFFu);
    frame[14] = (uint8_t)((pay_len >> 16) & 0xFFu);
    frame[15] = (uint8_t)((pay_len >> 24) & 0xFFu);
    if (data && pay_len > 0u) {
        pf_copy(frame + 16, data, pay_len);
    }
    pf_udp_ensure_init();
    if (g_pf_udp_sock != ~(uintptr_t)0 && g_pf_sendto && g_pf_udp_port != 0u) {
        PfSockAddrIn dst;
        pf_zero(&dst, sizeof(dst));
        dst.sin_family = 2;
        dst.sin_port = pf_htons(g_pf_udp_port);
        dst.sin_addr = 0x0100007Fu;
        (void)g_pf_sendto(g_pf_udp_sock, frame, (int32_t)(16u + pay_len), 0, &dst, (int32_t)sizeof(dst));
        return;
    }
    {
        uint32_t next = (g_pf_loop_head + 1u) & 15u;
        if (next != g_pf_loop_tail) {
            pf_copy(g_pf_loop_ring[g_pf_loop_head], frame, 16u + pay_len);
            g_pf_loop_len[g_pf_loop_head] = 16u + pay_len;
            g_pf_loop_head = next;
        }
    }
}

static uint32_t pf_udp_poll_framed(uint8_t* out_buf, uint32_t cap) {
    pf_udp_ensure_init();
    if (g_pf_udp_sock != ~(uintptr_t)0 && g_pf_recvfrom) {
        PfSockAddrIn src;
        int32_t slen = (int32_t)sizeof(src);
        int32_t n = g_pf_recvfrom(g_pf_udp_sock, out_buf, (int32_t)cap, 0, &src, &slen);
        if (n >= 16 && out_buf[0] == 'K' && out_buf[1] == 'P' && out_buf[2] == 'F' && out_buf[3] == '1') {
            return (uint32_t)n;
        }
        return 0u;
    }
    if (g_pf_loop_tail != g_pf_loop_head) {
        uint32_t n = g_pf_loop_len[g_pf_loop_tail];
        if (n <= cap && out_buf) {
            pf_copy(out_buf, g_pf_loop_ring[g_pf_loop_tail], n);
        } else {
            n = 0u;
        }
        g_pf_loop_tail = (g_pf_loop_tail + 1u) & 15u;
        return n;
    }
    return 0u;
}

static int32_t pf_zero_struct_result(size_t buf_size, void* buf, void** out_result, size_t* out_used,
                                     size_t struct_size) {
    if (out_result) {
        *out_result = (void*)0;
    }
    if (out_used) {
        *out_used = 0u;
    }
    if (!buf || buf_size < struct_size) {
        return (int32_t)0x8007007Au; /* HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER) */
    }
    pf_zero(buf, struct_size);
    if (out_result) {
        *out_result = buf;
    }
    if (out_used) {
        *out_used = struct_size;
    }
    return 0;
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    if (reason == 1u) {
        InitializeCriticalSection(&g_gc_cs);
        g_gc_cs_init = 1;
        OutputDebugStringA("[krait:playfab] loaded freestanding PE32+ shim\n");
    } else if (reason == 0u && g_gc_cs_init && !reserved) {
        DeleteCriticalSection(&g_gc_cs);
        g_gc_cs_init = 0;
    }
    return 1;
}

int32_t GameChat2AddLocalUser(void) {
    return 0;
}
int32_t GameChat2AddRemoteUser(void) {
    return 0;
}
int32_t GameChat2Cleanup(void) {
    return 0;
}
int32_t GameChat2FinishProcessingDataFrames(void) {
    return 0;
}
int32_t GameChat2FinishProcessingStateChanges(void) {
    return 0;
}
int32_t GameChat2GetCommunicationRelationship(void) {
    return 0;
}
int32_t GameChat2GetMicrophoneMuted(void) {
    return 0;
}
int32_t GameChat2GetRemoteUserMuted(void) {
    return 0;
}
int32_t GameChat2GetUsers(void) {
    return 0;
}
int32_t GameChat2Initialize(const char* id, void** out) {
    (void)id;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t GameChat2ProcessIncomingData(void) {
    return 0;
}
int32_t GameChat2RemoveUser(void) {
    return 0;
}
int32_t GameChat2SendChatText(void) {
    return 0;
}
int32_t GameChat2SetAudioEncodingBitrate(void) {
    return 0;
}
int32_t GameChat2SetCommunicationRelationship(void) {
    return 0;
}
int32_t GameChat2SetMemoryCallbacks(void) {
    return 0;
}
int32_t GameChat2SetMicrophoneMuted(void) {
    return 0;
}
int32_t GameChat2SetRemoteUserMuted(void) {
    return 0;
}
int32_t GameChat2SetSpeechToTextConversionPreference(void) {
    return 0;
}
int32_t GameChat2SetThreadProcessor(void) {
    return 0;
}
int32_t GameChat2StartProcessingDataFrames(uint32_t* count, void** frames) {
    if (count) {
        *count = 0u;
    }
    if (frames) {
        *frames = (void*)0;
    }
    return 0;
}
int32_t GameChat2StartProcessingStateChanges(uint32_t* count, const void* const** changes) {
    if (count) {
        *count = 0u;
    }
    if (changes) {
        *changes = (const void* const*)0;
    }
    return 0;
}

/* Standard WinGDK GameChat2 C API (72 exports). */
#define KGC_MAX_USERS 32u
#define KGC_MAX_STREAMS 64u
#define KGC_MAX_QUEUE 16u
#define KGC_MAX_XUID 64u

typedef struct KgcAudioFormat {
    uint32_t sample_rate;
    uint32_t channel_mask;
    uint16_t channel_count;
    uint16_t bits_per_sample;
    uint32_t sample_type;
    uint8_t is_interleaved;
    uint8_t pad[3];
} KgcAudioFormat;

typedef struct KgcStateChange {
    uint32_t type;
    void* sender;
    const uint16_t* message;
} KgcStateChange;

typedef struct KgcDataFrame {
    uint32_t target_count;
    void** targets;
    uint32_t transport_req;
    uint32_t byte_count;
    const uint8_t* data;
} KgcDataFrame;

typedef struct KgcStreamStateChange {
    uint32_t type;
    void* stream;
} KgcStreamStateChange;

typedef struct KgcBufferNode {
    uint8_t* data;
    uint32_t len;
    struct KgcBufferNode* next;
} KgcBufferNode;

typedef struct KgcUser {
    uint8_t active;
    uint8_t is_local;
    uint8_t mic_muted;
    uint8_t remote_muted;
    uint8_t stt_enabled;
    uint8_t tts_enabled;
    uint16_t xuid[KGC_MAX_XUID];
    void* endpoint;
    void* custom_ctx;
    float volume;
    uint32_t rel_targets[KGC_MAX_USERS];
    uint32_t rel_values[KGC_MAX_USERS];
} KgcUser;

typedef struct KgcStream {
    uint8_t active;
    uint8_t kind; /* 1=PreEncode, 2=PostDecodeSource, 3=PostDecodeSink */
    uint8_t is_open;
    uint8_t pad;
    uint32_t user_idx;
    void* custom_ctx;
    uint16_t device_id[32];
    KgcAudioFormat pre_fmt;
    KgcAudioFormat proc_fmt;
    KgcBufferNode* q_head;
    KgcBufferNode* q_tail;
    uint32_t q_count;
    KgcBufferNode* out_head;
} KgcStream;

static const int32_t kGcOk = 0;
static const int32_t kGcInvalidArg = (int32_t)0x80070057u;
static const int32_t kGcOutOfMem = (int32_t)0x8007000Eu;

static uint8_t g_gc_init = 0u;
static uint32_t g_gc_bitrate = 24000u;
static uint32_t g_gc_audio_mode = 0u;
static uint32_t g_gc_debug_mem = 0u;
static uint8_t g_gc_legacy_compat = 0u;
static void* g_gc_alloc_fn = 0;
static void* g_gc_free_fn = 0;
static uint32_t g_gc_thread_proc[8];
static uint64_t g_gc_thread_aff[8];
static KgcUser g_gc_users[KGC_MAX_USERS];
static KgcStream g_gc_streams[KGC_MAX_STREAMS];
static KgcStateChange g_gc_pending_sc[KGC_MAX_QUEUE];
static uint16_t* g_gc_pending_sc_txt[KGC_MAX_QUEUE];
static uint32_t g_gc_pending_sc_cnt = 0u;
static KgcStateChange g_gc_proc_sc[KGC_MAX_QUEUE];
static uint16_t* g_gc_proc_sc_txt[KGC_MAX_QUEUE];
static uint32_t g_gc_proc_sc_cnt = 0u;

static KgcDataFrame g_gc_pending_df[KGC_MAX_QUEUE];
static uint8_t* g_gc_pending_df_buf[KGC_MAX_QUEUE];
static void* g_gc_pending_df_ep[KGC_MAX_QUEUE];
static uint32_t g_gc_pending_df_cnt = 0u;
static KgcDataFrame g_gc_proc_df[KGC_MAX_QUEUE];
static uint8_t* g_gc_proc_df_buf[KGC_MAX_QUEUE];
static void* g_gc_proc_df_ep[KGC_MAX_QUEUE];
static uint32_t g_gc_proc_df_cnt = 0u;

static KgcStreamStateChange g_gc_pending_ss[KGC_MAX_QUEUE];
static uint32_t g_gc_pending_ss_cnt = 0u;
static KgcStreamStateChange g_gc_proc_ss[KGC_MAX_QUEUE];
static uint32_t g_gc_proc_ss_cnt = 0u;

static const void* g_gc_sc_ptrs[KGC_MAX_QUEUE];
static const void* g_gc_df_ptrs[KGC_MAX_QUEUE];
static const void* g_gc_ss_ptrs[KGC_MAX_QUEUE];

static void* gc_alloc(size_t n) {
    return HeapAlloc(GetProcessHeap(), 8u, n);
}
static void gc_free(void* p) {
    if (p) {
        HeapFree(GetProcessHeap(), 0u, p);
    }
}
static void gc_copy_wstr(uint16_t* dst, size_t cap, const uint16_t* src) {
    size_t i = 0u;
    if (!cap) {
        return;
    }
    if (src) {
        while (src[i] != 0u && i + 1u < cap) {
            dst[i] = src[i];
            ++i;
        }
    }
    dst[i] = 0u;
}
static uint16_t* gc_dup_wstr(const uint16_t* src) {
    size_t len = 0u;
    uint16_t* out;
    size_t i;
    if (src) {
        while (src[len] != 0u && len < 256u) {
            ++len;
        }
    }
    out = (uint16_t*)gc_alloc((len + 1u) * sizeof(uint16_t));
    if (!out) {
        return 0;
    }
    for (i = 0u; i < len; ++i) {
        out[i] = src[i];
    }
    out[len] = 0u;
    return out;
}
static void gc_init_default_fmt(KgcAudioFormat* f) {
    f->sample_rate = 48000u;
    f->channel_mask = 4u;
    f->channel_count = 1u;
    f->bits_per_sample = 16u;
    f->sample_type = 0u;
    f->is_interleaved = 1u;
    f->pad[0] = f->pad[1] = f->pad[2] = 0u;
}
static KgcUser* gc_user_ptr(void* h) {
    KgcUser* u = (KgcUser*)h;
    if (u >= g_gc_users && u < g_gc_users + KGC_MAX_USERS && u->active) {
        return u;
    }
    return 0;
}
static KgcStream* gc_stream_ptr(void* h, uint8_t kind) {
    KgcStream* s = (KgcStream*)h;
    if (s >= g_gc_streams && s < g_gc_streams + KGC_MAX_STREAMS && s->active && s->kind == kind) {
        return s;
    }
    return 0;
}
static void gc_free_stream_bufs(KgcStream* s) {
    KgcBufferNode* cur = s->q_head;
    while (cur) {
        KgcBufferNode* nx = cur->next;
        gc_free(cur->data);
        gc_free(cur);
        cur = nx;
    }
    cur = s->out_head;
    while (cur) {
        KgcBufferNode* nx = cur->next;
        gc_free(cur->data);
        gc_free(cur);
        cur = nx;
    }
    s->q_head = 0;
    s->q_tail = 0;
    s->q_count = 0u;
    s->out_head = 0;
}
static void gc_push_ss(uint32_t ty, void* stream) {
    if (g_gc_pending_ss_cnt < KGC_MAX_QUEUE) {
        g_gc_pending_ss[g_gc_pending_ss_cnt].type = ty;
        g_gc_pending_ss[g_gc_pending_ss_cnt].stream = stream;
        ++g_gc_pending_ss_cnt;
    }
}
static KgcStream* gc_alloc_stream(uint8_t kind, uint32_t user_idx) {
    uint32_t i;
    for (i = 0u; i < KGC_MAX_STREAMS; ++i) {
        if (!g_gc_streams[i].active) {
            static const uint16_t kDefaultDev[] = {'d', 'e', 'f', 'a', 'u', 'l', 't', 0};
            pf_zero(&g_gc_streams[i], sizeof(g_gc_streams[i]));
            g_gc_streams[i].active = 1u;
            g_gc_streams[i].kind = kind;
            g_gc_streams[i].is_open = 1u;
            g_gc_streams[i].user_idx = user_idx;
            gc_init_default_fmt(&g_gc_streams[i].pre_fmt);
            gc_init_default_fmt(&g_gc_streams[i].proc_fmt);
            if (kind == 3u) {
                gc_copy_wstr(g_gc_streams[i].device_id, 32u, kDefaultDev);
            }
            return &g_gc_streams[i];
        }
    }
    return 0;
}
static int32_t gc_add_user(const uint16_t* xuid, uint8_t is_local, void* endpoint, void** out_user) {
    uint32_t i;
    if (!xuid || !out_user) {
        return kGcInvalidArg;
    }
    for (i = 0u; i < KGC_MAX_USERS; ++i) {
        if (!g_gc_users[i].active) {
            KgcUser* u = &g_gc_users[i];
            pf_zero(u, sizeof(*u));
            u->active = 1u;
            u->is_local = is_local;
            u->endpoint = endpoint;
            u->volume = 1.0f;
            gc_copy_wstr(u->xuid, KGC_MAX_XUID, xuid);
            if (is_local) {
                KgcStream* pre = gc_alloc_stream(1u, i);
                KgcStream* sink = gc_alloc_stream(3u, i);
                if (pre) {
                    gc_push_ss(0u, pre);
                }
                if (sink) {
                    gc_push_ss(6u, sink);
                }
            } else {
                KgcStream* src = gc_alloc_stream(2u, i);
                if (src) {
                    gc_push_ss(3u, src);
                }
            }
            *out_user = u;
            return kGcOk;
        }
    }
    return kGcOutOfMem;
}
static int32_t gc_list_streams(uint8_t kind, uint32_t* count, void** streams) {
    uint32_t i;
    uint32_t cap;
    uint32_t total = 0u;
    if (!count) {
        return kGcInvalidArg;
    }
    cap = *count;
    for (i = 0u; i < KGC_MAX_STREAMS; ++i) {
        if (g_gc_streams[i].active && g_gc_streams[i].kind == kind && g_gc_streams[i].is_open) {
            if (streams && total < cap) {
                streams[total] = &g_gc_streams[i];
            }
            ++total;
        }
    }
    *count = total;
    return kGcOk;
}
static int32_t gc_stream_get_users(void* handle, uint8_t kind, uint32_t* count, void** users) {
    KgcStream* s = gc_stream_ptr(handle, kind);
    if (!s || !count) {
        return kGcInvalidArg;
    }
    if (users && *count > 0u && s->user_idx < KGC_MAX_USERS && g_gc_users[s->user_idx].active) {
        users[0] = &g_gc_users[s->user_idx];
    }
    *count = (s->user_idx < KGC_MAX_USERS && g_gc_users[s->user_idx].active) ? 1u : 0u;
    return kGcOk;
}
static int32_t gc_stream_push_buf(void* handle, uint8_t kind, uint32_t len, const uint8_t* data) {
    KgcStream* s = gc_stream_ptr(handle, kind);
    KgcBufferNode* node;
    if (!s || (len > 0u && !data)) {
        return kGcInvalidArg;
    }
    if (len == 0u) {
        return kGcOk;
    }
    node = (KgcBufferNode*)gc_alloc(sizeof(KgcBufferNode));
    if (!node) {
        return kGcOutOfMem;
    }
    node->data = (uint8_t*)gc_alloc(len);
    if (!node->data) {
        gc_free(node);
        return kGcOutOfMem;
    }
    pf_copy(node->data, data, len);
    node->len = len;
    node->next = 0;
    if (s->q_tail) {
        s->q_tail->next = node;
    } else {
        s->q_head = node;
    }
    s->q_tail = node;
    ++s->q_count;
    return kGcOk;
}
static int32_t gc_stream_next_buf(void* handle, uint8_t kind, uint32_t* out_len, const uint8_t** out_buf) {
    KgcStream* s = gc_stream_ptr(handle, kind);
    KgcBufferNode* node;
    if (!s || !out_len || !out_buf) {
        return kGcInvalidArg;
    }
    node = s->q_head;
    if (!node) {
        *out_len = 0u;
        *out_buf = 0;
        return kGcOk;
    }
    s->q_head = node->next;
    if (!s->q_head) {
        s->q_tail = 0;
    }
    if (s->q_count > 0u) {
        --s->q_count;
    }
    node->next = s->out_head;
    s->out_head = node;
    *out_len = node->len;
    *out_buf = node->data;
    return kGcOk;
}
static int32_t gc_stream_ret_buf(void* handle, uint8_t kind, const uint8_t* buf) {
    KgcStream* s = gc_stream_ptr(handle, kind);
    KgcBufferNode** pp;
    if (!s || !buf) {
        return kGcInvalidArg;
    }
    pp = &s->out_head;
    while (*pp) {
        KgcBufferNode* cur = *pp;
        if (cur->data == buf) {
            *pp = cur->next;
            gc_free(cur->data);
            gc_free(cur);
            return kGcOk;
        }
        pp = &cur->next;
    }
    return kGcOk;
}

int32_t ChatManagerInitialize(uint32_t max_users, float default_vol, uint8_t disable_stt_priv, uint8_t combine_capture,
                              uint8_t use_bt_hf, uint32_t audio_manip_mode) {
    (void)max_users;
    (void)default_vol;
    (void)disable_stt_priv;
    (void)combine_capture;
    (void)use_bt_hf;
    gc_lock();
    g_gc_init = 1u;
    g_gc_audio_mode = audio_manip_mode;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerCleanup(void) {
    uint32_t i;
    gc_lock();
    for (i = 0u; i < KGC_MAX_STREAMS; ++i) {
        if (g_gc_streams[i].active) {
            gc_free_stream_bufs(&g_gc_streams[i]);
        }
    }
    for (i = 0u; i < g_gc_pending_sc_cnt; ++i) {
        gc_free(g_gc_pending_sc_txt[i]);
        g_gc_pending_sc_txt[i] = 0;
    }
    for (i = 0u; i < g_gc_proc_sc_cnt; ++i) {
        gc_free(g_gc_proc_sc_txt[i]);
        g_gc_proc_sc_txt[i] = 0;
    }
    for (i = 0u; i < g_gc_pending_df_cnt; ++i) {
        gc_free(g_gc_pending_df_buf[i]);
        g_gc_pending_df_buf[i] = 0;
    }
    for (i = 0u; i < g_gc_proc_df_cnt; ++i) {
        gc_free(g_gc_proc_df_buf[i]);
        g_gc_proc_df_buf[i] = 0;
    }
    pf_zero(g_gc_users, sizeof(g_gc_users));
    pf_zero(g_gc_streams, sizeof(g_gc_streams));
    g_gc_pending_sc_cnt = 0u;
    g_gc_proc_sc_cnt = 0u;
    g_gc_pending_df_cnt = 0u;
    g_gc_proc_df_cnt = 0u;
    g_gc_pending_ss_cnt = 0u;
    g_gc_proc_ss_cnt = 0u;
    g_gc_init = 0u;
    g_gc_bitrate = 24000u;
    g_gc_audio_mode = 0u;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerAddLocalUser(const uint16_t* xuid, void** out_user) {
    int32_t hr;
    gc_lock();
    hr = gc_add_user(xuid, 1u, 0, out_user);
    gc_unlock();
    return hr;
}
int32_t ChatManagerAddRemoteUser(const uint16_t* xuid, void* endpoint, void** out_user) {
    int32_t hr;
    gc_lock();
    hr = gc_add_user(xuid, 0u, endpoint, out_user);
    gc_unlock();
    return hr;
}
int32_t ChatManagerRemoveUser(void* user) {
    KgcUser* u;
    uint32_t idx;
    uint32_t i;
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    idx = (uint32_t)(u - g_gc_users);
    u->active = 0u;
    for (i = 0u; i < KGC_MAX_STREAMS; ++i) {
        if (g_gc_streams[i].active && g_gc_streams[i].user_idx == idx) {
            uint32_t ty = (g_gc_streams[i].kind == 1u) ? 2u : ((g_gc_streams[i].kind == 2u) ? 5u : 8u);
            g_gc_streams[i].active = 2u; /* pending destruction until FinishProcessingStreamStateChanges */
            gc_push_ss(ty, &g_gc_streams[i]);
        }
    }
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerGetChatUsers(uint32_t* count, void** users) {
    uint32_t i;
    uint32_t cap;
    uint32_t total = 0u;
    if (!count) {
        return kGcInvalidArg;
    }
    gc_lock();
    cap = *count;
    for (i = 0u; i < KGC_MAX_USERS; ++i) {
        if (g_gc_users[i].active) {
            if (users && total < cap) {
                users[total] = &g_gc_users[i];
            }
            ++total;
        }
    }
    *count = total;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerGetAudioEncodingBitrate(uint32_t* bitrate) {
    if (!bitrate) {
        return kGcInvalidArg;
    }
    gc_lock();
    *bitrate = g_gc_bitrate;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerSetAudioEncodingBitrate(uint32_t bitrate) {
    gc_lock();
    g_gc_bitrate = bitrate;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerGetAudioManipulationMode(uint32_t* mode) {
    if (!mode) {
        return kGcInvalidArg;
    }
    gc_lock();
    *mode = g_gc_audio_mode;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerGetDebugMemoryMode(uint32_t* mode) {
    if (!mode) {
        return kGcInvalidArg;
    }
    gc_lock();
    *mode = g_gc_debug_mem;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerSetDebugMemoryMode(uint32_t mode) {
    gc_lock();
    g_gc_debug_mem = mode;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerSetLegacyUwpEraCompatModeEnabled(uint8_t enabled) {
    gc_lock();
    g_gc_legacy_compat = enabled ? 1u : 0u;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerSetMemFunctions(void* alloc_fn, void* free_fn) {
    gc_lock();
    g_gc_alloc_fn = alloc_fn;
    g_gc_free_fn = free_fn;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerGetMemFunctions(void** alloc_fn, void** free_fn) {
    if (!alloc_fn || !free_fn) {
        return kGcInvalidArg;
    }
    gc_lock();
    *alloc_fn = g_gc_alloc_fn;
    *free_fn = g_gc_free_fn;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerSetThreadProcessor(uint32_t thread_type, uint32_t processor) {
    gc_lock();
    g_gc_thread_proc[thread_type & 7u] = processor;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerGetThreadProcessor(uint32_t thread_type, uint32_t* processor) {
    if (!processor) {
        return kGcInvalidArg;
    }
    gc_lock();
    *processor = g_gc_thread_proc[thread_type & 7u];
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerSetThreadAffinityMask(uint32_t thread_type, uint64_t mask) {
    gc_lock();
    g_gc_thread_aff[thread_type & 7u] = mask;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerGetThreadAffinityMask(uint32_t thread_type, uint64_t* mask) {
    if (!mask) {
        return kGcInvalidArg;
    }
    gc_lock();
    *mask = g_gc_thread_aff[thread_type & 7u];
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerGetPreEncodeAudioStreams(uint32_t* count, void** streams) {
    int32_t hr;
    gc_lock();
    hr = gc_list_streams(1u, count, streams);
    gc_unlock();
    return hr;
}
int32_t ChatManagerGetPostDecodeAudioSourceStreams(uint32_t* count, void** streams) {
    int32_t hr;
    gc_lock();
    hr = gc_list_streams(2u, count, streams);
    gc_unlock();
    return hr;
}
int32_t ChatManagerGetPostDecodeAudioSinkStreams(uint32_t* count, void** streams) {
    int32_t hr;
    gc_lock();
    hr = gc_list_streams(3u, count, streams);
    gc_unlock();
    return hr;
}
int32_t ChatManagerProcessIncomingPacket(void* endpoint, uint32_t byte_count, const uint8_t* buffer) {
    if (byte_count > 0u && !buffer) {
        return kGcInvalidArg;
    }
    if (byte_count > 0u) {
        pf_udp_send_framed(2u, (uint32_t)(uintptr_t)endpoint, buffer, byte_count);
    }
    gc_lock();
    if (byte_count > 0u && g_gc_pending_df_cnt < KGC_MAX_QUEUE) {
        uint8_t* copy = (uint8_t*)gc_alloc(byte_count);
        if (!copy) {
            gc_unlock();
            return kGcOutOfMem;
        }
        pf_copy(copy, buffer, byte_count);
        g_gc_pending_df_buf[g_gc_pending_df_cnt] = copy;
        g_gc_pending_df_ep[g_gc_pending_df_cnt] = endpoint;
        g_gc_pending_df[g_gc_pending_df_cnt].target_count = 1u;
        g_gc_pending_df[g_gc_pending_df_cnt].targets = &g_gc_pending_df_ep[g_gc_pending_df_cnt];
        g_gc_pending_df[g_gc_pending_df_cnt].transport_req = 0u;
        g_gc_pending_df[g_gc_pending_df_cnt].byte_count = byte_count;
        g_gc_pending_df[g_gc_pending_df_cnt].data = copy;
        ++g_gc_pending_df_cnt;
    }
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerStartProcessingStateChanges(uint32_t* count, const void*** changes) {
    uint32_t i;
    uint8_t udp_buf[272];
    (void)pf_udp_poll_framed(udp_buf, (uint32_t)sizeof(udp_buf));
    gc_lock();
    if (g_gc_proc_sc_cnt == 0u && g_gc_pending_sc_cnt > 0u) {
        g_gc_proc_sc_cnt = g_gc_pending_sc_cnt;
        for (i = 0u; i < g_gc_proc_sc_cnt; ++i) {
            g_gc_proc_sc_txt[i] = g_gc_pending_sc_txt[i];
            g_gc_pending_sc_txt[i] = 0;
            g_gc_proc_sc[i].type = g_gc_pending_sc[i].type;
            g_gc_proc_sc[i].sender = g_gc_pending_sc[i].sender;
            g_gc_proc_sc[i].message = g_gc_pending_sc[i].message;
        }
        g_gc_pending_sc_cnt = 0u;
    }
    if (count) {
        *count = g_gc_proc_sc_cnt;
    }
    if (changes) {
        for (i = 0u; i < g_gc_proc_sc_cnt; ++i) {
            g_gc_sc_ptrs[i] = &g_gc_proc_sc[i];
        }
        *changes = g_gc_proc_sc_cnt ? g_gc_sc_ptrs : 0;
    }
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerFinishProcessingStateChanges(uint32_t count, const void** changes) {
    uint32_t i;
    (void)count;
    (void)changes;
    gc_lock();
    for (i = 0u; i < g_gc_proc_sc_cnt; ++i) {
        gc_free(g_gc_proc_sc_txt[i]);
        g_gc_proc_sc_txt[i] = 0;
    }
    g_gc_proc_sc_cnt = 0u;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerStartProcessingDataFrames(uint32_t* count, const void*** frames) {
    uint32_t i;
    gc_lock();
    if (g_gc_proc_df_cnt == 0u && g_gc_pending_df_cnt > 0u) {
        g_gc_proc_df_cnt = g_gc_pending_df_cnt;
        for (i = 0u; i < g_gc_proc_df_cnt; ++i) {
            g_gc_proc_df_buf[i] = g_gc_pending_df_buf[i];
            g_gc_pending_df_buf[i] = 0;
            g_gc_proc_df_ep[i] = g_gc_pending_df_ep[i];
            g_gc_proc_df[i].target_count = g_gc_pending_df[i].target_count;
            g_gc_proc_df[i].targets = &g_gc_proc_df_ep[i];
            g_gc_proc_df[i].transport_req = g_gc_pending_df[i].transport_req;
            g_gc_proc_df[i].byte_count = g_gc_pending_df[i].byte_count;
            g_gc_proc_df[i].data = g_gc_pending_df[i].data;
        }
        g_gc_pending_df_cnt = 0u;
    }
    if (count) {
        *count = g_gc_proc_df_cnt;
    }
    if (frames) {
        for (i = 0u; i < g_gc_proc_df_cnt; ++i) {
            g_gc_df_ptrs[i] = &g_gc_proc_df[i];
        }
        *frames = g_gc_proc_df_cnt ? g_gc_df_ptrs : 0;
    }
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerFinishProcessingDataFrames(uint32_t count, const void** frames) {
    uint32_t i;
    (void)count;
    (void)frames;
    gc_lock();
    for (i = 0u; i < g_gc_proc_df_cnt; ++i) {
        gc_free(g_gc_proc_df_buf[i]);
        g_gc_proc_df_buf[i] = 0;
    }
    g_gc_proc_df_cnt = 0u;
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerStartProcessingStreamStateChanges(uint32_t* count, const void*** changes) {
    uint32_t i;
    gc_lock();
    if (g_gc_proc_ss_cnt == 0u && g_gc_pending_ss_cnt > 0u) {
        g_gc_proc_ss_cnt = g_gc_pending_ss_cnt;
        for (i = 0u; i < g_gc_proc_ss_cnt; ++i) {
            g_gc_proc_ss[i].type = g_gc_pending_ss[i].type;
            g_gc_proc_ss[i].stream = g_gc_pending_ss[i].stream;
        }
        g_gc_pending_ss_cnt = 0u;
    }
    if (count) {
        *count = g_gc_proc_ss_cnt;
    }
    if (changes) {
        for (i = 0u; i < g_gc_proc_ss_cnt; ++i) {
            g_gc_ss_ptrs[i] = &g_gc_proc_ss[i];
        }
        *changes = g_gc_proc_ss_cnt ? g_gc_ss_ptrs : 0;
    }
    gc_unlock();
    return kGcOk;
}
int32_t ChatManagerFinishProcessingStreamStateChanges(uint32_t count, const void** changes) {
    uint32_t i;
    (void)count;
    (void)changes;
    gc_lock();
    for (i = 0u; i < g_gc_proc_ss_cnt; ++i) {
        uint32_t ty = g_gc_proc_ss[i].type;
        if (ty == 2u || ty == 5u || ty == 8u) {
            KgcStream* s = (KgcStream*)g_gc_proc_ss[i].stream;
            if (s >= g_gc_streams && s < g_gc_streams + KGC_MAX_STREAMS && s->active == 2u) {
                gc_free_stream_bufs(s);
                s->active = 0u;
            }
        }
    }
    g_gc_proc_ss_cnt = 0u;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserGetXboxUserId(void* user, const uint16_t** out_xuid) {
    KgcUser* u;
    if (!out_xuid) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *out_xuid = u->xuid;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserGetIsLocal(void* user, uint8_t* is_local) {
    KgcUser* u;
    if (!is_local) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *is_local = u->is_local;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserGetCustomUserContext(void* user, void** ctx) {
    KgcUser* u;
    if (!ctx) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *ctx = u->custom_ctx;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserSetCustomUserContext(void* user, void* ctx) {
    KgcUser* u;
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    u->custom_ctx = ctx;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserGetChatIndicator(void* user, uint32_t* indicator) {
    KgcUser* u;
    if (!indicator) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *indicator = (u->is_local && u->mic_muted) ? 2u : 0u;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserGetAudioRenderVolume(void* user, void* target, float* volume) {
    KgcUser* u;
    (void)target;
    if (!volume) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *volume = u->volume;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserSetAudioRenderVolume(void* user, void* target, float volume) {
    KgcUser* u;
    (void)target;
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    if (volume < 0.0f) {
        volume = 0.0f;
    } else if (volume > 1.0f) {
        volume = 1.0f;
    }
    u->volume = volume;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserGetMicrophoneMuted(void* user, uint8_t* muted) {
    KgcUser* u;
    if (!muted) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *muted = u->mic_muted;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserSetMicrophoneMuted(void* user, uint8_t muted) {
    KgcUser* u;
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    u->mic_muted = muted ? 1u : 0u;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserGetRemoteUserMuted(void* user, void* target, uint8_t* muted) {
    KgcUser* t;
    (void)user;
    if (!muted) {
        return kGcInvalidArg;
    }
    gc_lock();
    t = gc_user_ptr(target);
    if (!t) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *muted = t->remote_muted;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserSetRemoteUserMuted(void* user, void* target, uint8_t muted) {
    KgcUser* t;
    (void)user;
    gc_lock();
    t = gc_user_ptr(target);
    if (!t) {
        gc_unlock();
        return kGcInvalidArg;
    }
    t->remote_muted = muted ? 1u : 0u;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserSetCommunicationRelationship(void* user, void* target, uint32_t rel) {
    KgcUser* u;
    KgcUser* t;
    uint32_t tidx;
    gc_lock();
    u = gc_user_ptr(user);
    t = gc_user_ptr(target);
    if (!u || !t) {
        gc_unlock();
        return kGcInvalidArg;
    }
    tidx = (uint32_t)(t - g_gc_users);
    u->rel_targets[tidx] = 1u;
    u->rel_values[tidx] = rel;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserGetEffectiveCommunicationRelationship(void* user, void* target, uint32_t* rel, uint32_t* adjuster) {
    KgcUser* u;
    KgcUser* t;
    uint32_t tidx;
    if (!rel) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    t = gc_user_ptr(target);
    if (!u || !t) {
        gc_unlock();
        return kGcInvalidArg;
    }
    tidx = (uint32_t)(t - g_gc_users);
    *rel = u->rel_targets[tidx] ? u->rel_values[tidx] : 0u;
    if (adjuster) {
        *adjuster = 0u;
    }
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserGetSpeechToTextConversionPreferenceEnabled(void* user, uint8_t* enabled) {
    KgcUser* u;
    if (!enabled) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *enabled = u->stt_enabled;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserGetTextToSpeechConversionPreferenceEnabled(void* user, uint8_t* enabled) {
    KgcUser* u;
    if (!enabled) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *enabled = u->tts_enabled;
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserSendChatText(void* user, const uint16_t* message) {
    KgcUser* u;
    if (!message) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    if (g_gc_pending_sc_cnt < KGC_MAX_QUEUE) {
        uint16_t* dup = gc_dup_wstr(message);
        if (!dup) {
            gc_unlock();
            return kGcOutOfMem;
        }
        g_gc_pending_sc_txt[g_gc_pending_sc_cnt] = dup;
        g_gc_pending_sc[g_gc_pending_sc_cnt].type = 0u;
        g_gc_pending_sc[g_gc_pending_sc_cnt].sender = u;
        g_gc_pending_sc[g_gc_pending_sc_cnt].message = dup;
        ++g_gc_pending_sc_cnt;
    }
    gc_unlock();
    return kGcOk;
}
int32_t ChatUserSynthesizeTextToSpeech(void* user, const uint16_t* message) {
    KgcUser* u;
    if (!message) {
        return kGcInvalidArg;
    }
    gc_lock();
    u = gc_user_ptr(user);
    if (!u) {
        gc_unlock();
        return kGcInvalidArg;
    }
    if (g_gc_pending_sc_cnt < KGC_MAX_QUEUE) {
        uint16_t* dup = gc_dup_wstr(message);
        if (!dup) {
            gc_unlock();
            return kGcOutOfMem;
        }
        g_gc_pending_sc_txt[g_gc_pending_sc_cnt] = dup;
        g_gc_pending_sc[g_gc_pending_sc_cnt].type = 1u;
        g_gc_pending_sc[g_gc_pending_sc_cnt].sender = u;
        g_gc_pending_sc[g_gc_pending_sc_cnt].message = dup;
        ++g_gc_pending_sc_cnt;
    }
    gc_unlock();
    return kGcOk;
}
void GameChatFailFastWithInform(const char* message, int32_t code) {
    (void)code;
    OutputDebugStringA("[krait:gamechat2] GameChatFailFastWithInform\n");
    if (message) {
        OutputDebugStringA(message);
    }
}
int32_t PreEncodeAudioStreamGetAvailableBufferCount(void* stream, uint32_t* count) {
    KgcStream* s;
    if (!count) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 1u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *count = s->q_count;
    gc_unlock();
    return kGcOk;
}
int32_t PreEncodeAudioStreamGetCustomStreamContext(void* stream, void** ctx) {
    KgcStream* s;
    if (!ctx) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 1u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *ctx = s->custom_ctx;
    gc_unlock();
    return kGcOk;
}
int32_t PreEncodeAudioStreamSetCustomStreamContext(void* stream, void* ctx) {
    KgcStream* s;
    gc_lock();
    s = gc_stream_ptr(stream, 1u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    s->custom_ctx = ctx;
    gc_unlock();
    return kGcOk;
}
int32_t PreEncodeAudioStreamGetNextBuffer(void* stream, uint32_t* byte_count, const uint8_t** buffer) {
    int32_t hr;
    gc_lock();
    hr = gc_stream_next_buf(stream, 1u, byte_count, buffer);
    gc_unlock();
    return hr;
}
int32_t PreEncodeAudioStreamReturnBuffer(void* stream, const uint8_t* buffer) {
    int32_t hr;
    gc_lock();
    hr = gc_stream_ret_buf(stream, 1u, buffer);
    gc_unlock();
    return hr;
}
int32_t PreEncodeAudioStreamGetPreprocessedFormat(void* stream, KgcAudioFormat* fmt) {
    KgcStream* s;
    if (!fmt) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 1u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *fmt = s->pre_fmt;
    gc_unlock();
    return kGcOk;
}
int32_t PreEncodeAudioStreamSetProcessedFormat(void* stream, const KgcAudioFormat* fmt) {
    KgcStream* s;
    if (!fmt) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 1u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    s->proc_fmt = *fmt;
    gc_unlock();
    return kGcOk;
}
int32_t PreEncodeAudioStreamGetUsers(void* stream, uint32_t* count, void** users) {
    int32_t hr;
    gc_lock();
    hr = gc_stream_get_users(stream, 1u, count, users);
    gc_unlock();
    return hr;
}
int32_t PreEncodeAudioStreamIsOpen(void* stream, uint8_t* is_open) {
    KgcStream* s;
    if (!is_open) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 1u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *is_open = s->is_open;
    gc_unlock();
    return kGcOk;
}
int32_t PreEncodeAudioStreamSubmitBuffer(void* stream, uint32_t byte_count, const uint8_t* buffer) {
    int32_t hr;
    gc_lock();
    hr = gc_stream_push_buf(stream, 1u, byte_count, buffer);
    gc_unlock();
    return hr;
}
int32_t PostDecodeAudioSourceStreamGetAvailableBufferCount(void* stream, uint32_t* count) {
    KgcStream* s;
    if (!count) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 2u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *count = s->q_count;
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSourceStreamGetCustomStreamContext(void* stream, void** ctx) {
    KgcStream* s;
    if (!ctx) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 2u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *ctx = s->custom_ctx;
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSourceStreamSetCustomStreamContext(void* stream, void* ctx) {
    KgcStream* s;
    gc_lock();
    s = gc_stream_ptr(stream, 2u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    s->custom_ctx = ctx;
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSourceStreamGetNextBuffer(void* stream, uint32_t* byte_count, const uint8_t** buffer) {
    int32_t hr;
    gc_lock();
    hr = gc_stream_next_buf(stream, 2u, byte_count, buffer);
    gc_unlock();
    return hr;
}
int32_t PostDecodeAudioSourceStreamReturnBuffer(void* stream, const uint8_t* buffer) {
    int32_t hr;
    gc_lock();
    hr = gc_stream_ret_buf(stream, 2u, buffer);
    gc_unlock();
    return hr;
}
int32_t PostDecodeAudioSourceStreamGetPreprocessedFormat(void* stream, KgcAudioFormat* fmt) {
    KgcStream* s;
    if (!fmt) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 2u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *fmt = s->pre_fmt;
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSourceStreamGetUsers(void* stream, uint32_t* count, void** users) {
    int32_t hr;
    gc_lock();
    hr = gc_stream_get_users(stream, 2u, count, users);
    gc_unlock();
    return hr;
}
int32_t PostDecodeAudioSourceStreamIsOpen(void* stream, uint8_t* is_open) {
    KgcStream* s;
    if (!is_open) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 2u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *is_open = s->is_open;
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamCanReceiveAudioFromSourceStream(void* sink, void* src, uint8_t* can_recv,
                                                                 float* volume) {
    KgcStream* sk;
    KgcStream* sr;
    if (!can_recv) {
        return kGcInvalidArg;
    }
    gc_lock();
    sk = gc_stream_ptr(sink, 3u);
    sr = gc_stream_ptr(src, 2u);
    if (!sk || !sr) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *can_recv = 1u;
    if (volume) {
        *volume = 1.0f;
    }
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamGetCustomStreamContext(void* stream, void** ctx) {
    KgcStream* s;
    if (!ctx) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 3u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *ctx = s->custom_ctx;
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamSetCustomStreamContext(void* stream, void* ctx) {
    KgcStream* s;
    gc_lock();
    s = gc_stream_ptr(stream, 3u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    s->custom_ctx = ctx;
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamGetDeviceId(void* stream, const uint16_t** dev_id) {
    KgcStream* s;
    if (!dev_id) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 3u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *dev_id = s->device_id;
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamGetUsers(void* stream, uint32_t* count, void** users) {
    int32_t hr;
    gc_lock();
    hr = gc_stream_get_users(stream, 3u, count, users);
    gc_unlock();
    return hr;
}
int32_t PostDecodeAudioSinkStreamIsOpen(void* stream, uint8_t* is_open) {
    KgcStream* s;
    if (!is_open) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 3u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    *is_open = s->is_open;
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamSetProcessedFormat(void* stream, const KgcAudioFormat* fmt) {
    KgcStream* s;
    if (!fmt) {
        return kGcInvalidArg;
    }
    gc_lock();
    s = gc_stream_ptr(stream, 3u);
    if (!s) {
        gc_unlock();
        return kGcInvalidArg;
    }
    s->proc_fmt = *fmt;
    gc_unlock();
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamSubmitMixedBuffer(void* stream, uint32_t byte_count, const uint8_t* buffer) {
    int32_t hr;
    gc_lock();
    hr = gc_stream_push_buf(stream, 3u, byte_count, buffer);
    gc_unlock();
    return hr;
}
int32_t PFAuthenticationLoginWithCustomIDAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFAuthenticationLoginWithCustomIDResult(KraitPfAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t PFAuthenticationLoginWithXUserAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFAuthenticationLoginWithXUserResult(KraitPfAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t PFAuthenticationReLoginWithXUserAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFAuthenticationReLoginWithXUserResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFAuthenticationValidateEntityTokenAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFAuthenticationValidateEntityTokenResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFCatalogSearchItemsAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFCatalogSearchItemsResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t PFCatalogSearchItemsResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t PFCloudScriptExecuteEntityCloudScriptAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    (void)pf_try_live_http_post("/CloudScript/ExecuteEntityCloudScript", "{}");
    pf_complete_async(p2);
    return 0;
}
int32_t PFCloudScriptExecuteEntityCloudScriptResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t PFCloudScriptExecuteEntityCloudScriptResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t PFDataGetObjectsAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    (void)pf_try_live_http_post("/Object/GetObjects", "{}");
    pf_complete_async(p2);
    return 0;
}
int32_t PFDataGetObjectsResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t PFDataGetObjectsResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t PFDataSetObjectsAsync(void* p0, const char* p1, const char* p2, KraitPfAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)pf_try_live_http_post("/Object/SetObjects", p2 ? p2 : "{}");
    pf_complete_async(p3);
    return 0;
}
int32_t PFDataSetObjectsResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
void PFEntityCloseHandle(void* h) {
    (void)h;
}
int32_t PFEntityDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t PFEntityGetAPIEndpoint(void* h, size_t buf_size, char* buf, size_t* used) {
    (void)h;
    if (buf && buf_size > 0u) {
        buf[0] = '\0';
    }
    if (used) {
        *used = 1u;
    }
    return 0;
}
int32_t PFEntityGetAPIEndpointSize(void* h, size_t* size) {
    (void)h;
    if (size) {
        *size = 1u;
    }
    return 0;
}
int32_t PFEntityGetEntityKey(void* h, size_t buf_size, void* buf, void** out_key, size_t* used) {
    (void)h;
    return pf_zero_struct_result(buf_size, buf, out_key, used, 16u);
}
int32_t PFEntityGetEntityKeySize(void* h, size_t* size) {
    (void)h;
    if (size) {
        *size = 16u;
    }
    return 0;
}
int32_t PFEntityGetEntityTokenAsync(void* p0, KraitPfAsyncBlock* p1) {
    (void)p0;
    pf_complete_async(p1);
    return 0;
}
int32_t PFEntityGetEntityTokenResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 32u);
}
int32_t PFEntityGetEntityTokenResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 32u;
    }
    return 0;
}
int32_t PFEntityRegisterTokenExpiredEventHandler(void) {
    return 0;
}
int32_t PFEntityRegisterTokenRefreshedEventHandler(void) {
    return 0;
}
int32_t PFEntityUnregisterTokenExpiredEventHandler(void) {
    return 0;
}
int32_t PFEntityUnregisterTokenRefreshedEventHandler(void) {
    return 0;
}
void PFEventPipelineCloseHandle(void* h) {
    (void)h;
}
int32_t PFEventPipelineCreateTelemetryPipelineHandleWithEntity(void* entity, void* queue, void* uploaded_cb,
                                                               void* failed_cb, void* ctx, void** out_handle) {
    (void)entity;
    (void)queue;
    (void)uploaded_cb;
    (void)failed_cb;
    (void)ctx;
    if (!out_handle) {
        return kGcInvalidArg;
    }
    *out_handle = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    return 0;
}
int32_t PFEventPipelineEmitEvent(void) {
    return 0;
}
int32_t PFFriendsClientGetFriendsListAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFFriendsClientGetFriendsListResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t PFFriendsClientGetFriendsListResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t PFGameSaveFilesAddUserWithUiAsync(void* p0, uint32_t p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFGameSaveFilesAddUserWithUiResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
static void pf_mkdir_recursive(const char* path) {
    char tmp[520];
    size_t i;
    size_t start = 0u;
    if (!path || path[0] == '\0') {
        return;
    }
    pf_strcpy(tmp, sizeof(tmp), path);
    if (tmp[0] != '\0' && tmp[1] == ':') {
        start = (tmp[2] == '\\' || tmp[2] == '/') ? 3u : 2u;
    }
    for (i = start; tmp[i] != '\0'; ++i) {
        if (tmp[i] == '\\' || tmp[i] == '/') {
            char saved = tmp[i];
            tmp[i] = '\0';
            if (i > start) {
                CreateDirectoryA(tmp, 0);
            }
            tmp[i] = saved;
        }
    }
    CreateDirectoryA(tmp, 0);
}

static size_t pf_resolve_save_dir(char* out, size_t out_sz) {
    char raw[384];
    uint32_t n = GetEnvironmentVariableA("KRAIT_SAVE_DIR", raw, (uint32_t)sizeof(raw));
    if (n == 0u || n >= (uint32_t)sizeof(raw)) {
        pf_strcpy(out, out_sz, "D:\\saves");
    } else if (raw[0] == '/') {
        size_t i = 0u;
        size_t pos = 0u;
        if (out_sz > 2u) {
            out[pos++] = 'Z';
            out[pos++] = ':';
        }
        while (raw[i] != '\0' && pos + 1u < out_sz) {
            out[pos++] = (raw[i] == '/') ? '\\' : raw[i];
            ++i;
        }
        if (out_sz > 0u) {
            out[pos] = '\0';
        }
    } else {
        pf_strcpy(out, out_sz, raw);
    }
    pf_mkdir_recursive(out);
    return pf_strlen(out) + 1u;
}

int32_t PFGameSaveFilesGetFolder(void* user, size_t buf_size, char* buf, size_t* used) {
    char dir[520];
    size_t needed;
    (void)user;
    needed = pf_resolve_save_dir(dir, sizeof(dir));
    if (used) {
        *used = needed;
    }
    if (!buf || buf_size < needed) {
        return (int32_t)0x8007007Au;
    }
    pf_copy(buf, dir, needed);
    return 0;
}
int32_t PFGameSaveFilesGetFolderSize(void* user, size_t* size) {
    char dir[520];
    (void)user;
    if (!size) {
        return (int32_t)0x80070057u;
    }
    *size = pf_resolve_save_dir(dir, sizeof(dir));
    return 0;
}
int32_t PFGameSaveFilesGetRemainingQuota(void* user, int64_t* remaining) {
    (void)user;
    if (remaining) {
        *remaining = 256LL * 1024LL * 1024LL;
    }
    return 0;
}
int32_t PFGameSaveFilesInitialize(const void* args) {
    (void)args;
    return 0;
}
int32_t PFGameSaveFilesIsConnectedToCloud(void* user, uint8_t* connected) {
    (void)user;
    if (connected) {
        *connected = 0u;
    }
    return 0;
}
int32_t PFGameSaveFilesResetCloudAsync(void* p0, KraitPfAsyncBlock* p1) {
    (void)p0;
    pf_complete_async(p1);
    return 0;
}
int32_t PFGameSaveFilesResetCloudResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFGameSaveFilesSetActiveDeviceChangedCallback(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiActiveDeviceContentionResponse(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiCallbacks(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiConflictResponse(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiOutOfStorageResponse(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiProgressResponse(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiSyncFailedResponse(void) {
    return 0;
}
int32_t PFGameSaveFilesUninitializeAsync(KraitPfAsyncBlock* p0) {
    pf_complete_async(p0);
    return 0;
}
int32_t PFGameSaveFilesUninitializeResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFGameSaveFilesUploadWithUiAsync(void* p0, uint32_t p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFGameSaveFilesUploadWithUiResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFInitialize(void) {
    return 0;
}
int32_t PFInventoryGetInventoryItemsAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFInventoryGetInventoryItemsResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t PFInventoryGetInventoryItemsResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t PFLeaderboardsGetLeaderboardAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFLeaderboardsGetLeaderboardResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t PFLeaderboardsGetLeaderboardResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t PFLobbyAddMember(void) {
    return 0;
}
int32_t PFLobbyArrangeJoinById(void) {
    return 0;
}
int32_t PFLobbyForceRemoveMember(void) {
    return 0;
}
int32_t PFLobbyGetAccessPolicy(void* lobby, uint32_t* out_policy) {
    (void)lobby;
    if (out_policy) {
        *out_policy = 0u;
    }
    return 0;
}
int32_t PFLobbyGetConnectionString(void* lobby, const char** out_str) {
    (void)lobby;
    if (out_str) {
        *out_str = "";
    }
    return 0;
}
int32_t PFLobbyGetLobbyId(void* lobby, const char** out_id) {
    (void)lobby;
    if (out_id) {
        *out_id = "";
    }
    return 0;
}
int32_t PFLobbyGetLobbyProperty(void* lobby, const char* key, const char** out_val) {
    (void)lobby;
    (void)key;
    if (out_val) {
        *out_val = (const char*)0;
    }
    return 0;
}
int32_t PFLobbyGetLobbyPropertyKeys(void* lobby, uint32_t* out_count, const char* const** out_keys) {
    (void)lobby;
    if (out_count) {
        *out_count = 0u;
    }
    if (out_keys) {
        *out_keys = (const char* const*)0;
    }
    return 0;
}
int32_t PFLobbyGetMaxMemberCount(void* lobby, uint32_t* out_count) {
    (void)lobby;
    if (out_count) {
        *out_count = 0u;
    }
    return 0;
}
int32_t PFLobbyGetMemberConnectionStatus(void* lobby, const void* member, uint32_t* out_status) {
    (void)lobby;
    (void)member;
    if (out_status) {
        *out_status = 0u;
    }
    return 0;
}
int32_t PFLobbyGetMemberProperty(void* lobby, const void* member, const char* key, const char** out_val) {
    (void)lobby;
    (void)member;
    (void)key;
    if (out_val) {
        *out_val = (const char*)0;
    }
    return 0;
}
int32_t PFLobbyGetMemberPropertyKeys(void* lobby, const void* member, uint32_t* out_count,
                                     const char* const** out_keys) {
    (void)lobby;
    (void)member;
    if (out_count) {
        *out_count = 0u;
    }
    if (out_keys) {
        *out_keys = (const char* const*)0;
    }
    return 0;
}
int32_t PFLobbyGetMembers(void* lobby, uint32_t* out_count, const void** out_members) {
    (void)lobby;
    if (out_count) {
        *out_count = 0u;
    }
    if (out_members) {
        *out_members = (const void*)0;
    }
    return 0;
}
int32_t PFLobbyGetMembershipLock(void* lobby, uint32_t* out_lock) {
    (void)lobby;
    if (out_lock) {
        *out_lock = 0u;
    }
    return 0;
}
int32_t PFLobbyGetOwner(void* lobby, const char** out_owner) {
    (void)lobby;
    if (out_owner) {
        *out_owner = "";
    }
    return 0;
}
int32_t PFLobbyGetSearchProperty(void* lobby, const char* key, const char** out_val) {
    (void)lobby;
    (void)key;
    if (out_val) {
        *out_val = (const char*)0;
    }
    return 0;
}
int32_t PFLobbyGetSearchPropertyKeys(void* lobby, uint32_t* out_count, const char* const** out_keys) {
    (void)lobby;
    if (out_count) {
        *out_count = 0u;
    }
    if (out_keys) {
        *out_keys = (const char* const*)0;
    }
    return 0;
}
int32_t PFLobbyGetServer(void* lobby, const void** out_server) {
    (void)lobby;
    if (out_server) {
        *out_server = (const void*)0;
    }
    return 0;
}
int32_t PFLobbyLeave(void) {
    return 0;
}
int32_t PFLobbyLeaveAsServer(void) {
    return 0;
}
int32_t PFLobbyPostUpdate(void) {
    return 0;
}
int32_t PFLobbyPostUpdateAsServer(void) {
    return 0;
}
int32_t PFLobbySendInvite(void) {
    return 0;
}
int32_t PFLobbyServerDeleteLobby(void) {
    return 0;
}
void PFLocalUserCloseHandle(void* h) {
    (void)h;
}
int32_t PFLocalUserCreateHandleWithXboxUser(void* cfg, void* user, void* queue, void** out) {
    (void)cfg;
    (void)user;
    (void)queue;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t PFLocalUserDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t PFLocalUserGetEntityHandle(void* local_user, void** out) {
    (void)local_user;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t PFLocalUserTryLoginAsync(void* p0, uint8_t p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFLocalUserTryLoginResult(KraitPfAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    (void)p0;
    return 0;
}
int32_t PFMatchmakingTicketCancel(void) {
    return 0;
}
void PFMatchmakingTicketCloseHandle(void* h) {
    (void)h;
}
int32_t PFMatchmakingTicketGetCustomContext(void* ticket, void** out_ctx) {
    (void)ticket;
    if (out_ctx) {
        *out_ctx = (void*)0;
    }
    return 0;
}
int32_t PFMatchmakingTicketGetMatch(void* ticket, const void** out_match) {
    (void)ticket;
    if (out_match) {
        *out_match = (const void*)0;
    }
    return 0;
}
int32_t PFMatchmakingTicketGetStatus(void* ticket, uint32_t* out_status) {
    (void)ticket;
    if (out_status) {
        *out_status = 0u;
    }
    return 0;
}
int32_t PFMatchmakingTicketGetTicketId(void* ticket, const char** out_id) {
    (void)ticket;
    if (out_id) {
        *out_id = "";
    }
    return 0;
}
int32_t PFMatchmakingTicketSetCustomContext(void) {
    return 0;
}
int32_t PFMemGetFunctions(void** out_alloc, void** out_free) {
    if (out_alloc) {
        *out_alloc = (void*)0;
    }
    if (out_free) {
        *out_free = (void*)0;
    }
    return 0;
}
uint8_t PFMemIsUsingCustomMemoryFunctions(void) {
    return 0u;
}
int32_t PFMemSetFunctions(void) {
    return 0;
}
int32_t PFMultiplayerCreateAndClaimServerLobby(void) {
    return 0;
}
int32_t PFMultiplayerCreateAndJoinLobby(void) {
    return 0;
}
int32_t PFMultiplayerCreateMatchmakingTicket(void) {
    return 0;
}
int32_t PFMultiplayerCreateServerBackfillTicket(void) {
    return 0;
}
int32_t PFMultiplayerFindLobbies(void) {
    return 0;
}
int32_t PFMultiplayerFinishProcessingLobbyStateChanges(void) {
    return 0;
}
int32_t PFMultiplayerFinishProcessingMatchmakingStateChanges(void) {
    return 0;
}
const char* PFMultiplayerGetErrorMessage(uint32_t err) {
    (void)err;
    return "ok";
}
int32_t PFMultiplayerInitialize(const char* id, void** out) {
    (void)id;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t PFMultiplayerJoinLobby(void) {
    return 0;
}
int32_t PFMultiplayerJoinLobbyAsServer(void) {
    return 0;
}
int32_t PFMultiplayerJoinMatchmakingTicketFromId(void) {
    return 0;
}
int32_t PFMultiplayerSetEntityToken(void) {
    return 0;
}
int32_t PFMultiplayerSetMemoryCallbacks(void) {
    return 0;
}
int32_t PFMultiplayerSetThreadAffinityMask(void) {
    return 0;
}
int32_t PFMultiplayerStartProcessingLobbyStateChanges(void* h, uint32_t* count, const void* const** changes) {
    (void)h;
    if (count) {
        *count = 0u;
    }
    if (changes) {
        *changes = (const void* const*)0;
    }
    return 0;
}
int32_t PFMultiplayerStartProcessingMatchmakingStateChanges(void* h, uint32_t* count, const void* const** changes) {
    (void)h;
    if (count) {
        *count = 0u;
    }
    if (changes) {
        *changes = (const void* const*)0;
    }
    return 0;
}
int32_t PFMultiplayerUninitialize(void) {
    return 0;
}
int32_t PFPlayerDataManagementClientGetUserDataAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFPlayerDataManagementClientGetUserDataResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3,
                                                      size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t PFPlayerDataManagementClientGetUserDataResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t PFPlayerDataManagementClientUpdateUserDataAsync(void* p0, const char* p1, const char* p2,
                                                        KraitPfAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    pf_complete_async(p3);
    return 0;
}
int32_t PFPlayerDataManagementClientUpdateUserDataResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFProfilesGetProfileAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    (void)pf_try_live_http_post("/Profile/GetProfile", "{}");
    pf_complete_async(p2);
    return 0;
}
int32_t PFProfilesGetProfileResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t PFProfilesGetProfileResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
void PFServiceConfigCloseHandle(void* h) {
    KraitPfServiceConfig* cfg = (KraitPfServiceConfig*)h;
    if (cfg && cfg->magic == kPfMagicServiceConfig) {
        if (__atomic_sub_fetch(&cfg->ref_count, 1, __ATOMIC_ACQ_REL) <= 0) {
            cfg->magic = 0u;
            HeapFree(GetProcessHeap(), 0u, cfg);
        }
    }
}
int32_t PFServiceConfigCreateHandle(const char* endpoint, const char* title_id, void** out) {
    KraitPfServiceConfig* cfg;
    if (!out) {
        return kGcInvalidArg;
    }
    *out = (void*)0;
    cfg = (KraitPfServiceConfig*)HeapAlloc(GetProcessHeap(), 8u, sizeof(KraitPfServiceConfig));
    if (!cfg) {
        return kGcOutOfMem;
    }
    cfg->magic = kPfMagicServiceConfig;
    cfg->ref_count = 1;
    pf_strcpy(cfg->endpoint, sizeof(cfg->endpoint), endpoint);
    pf_strcpy(cfg->title_id, sizeof(cfg->title_id), title_id);
    *out = cfg;
    return 0;
}
int32_t PFServiceConfigDuplicateHandle(void* h, void** out) {
    KraitPfServiceConfig* cfg = (KraitPfServiceConfig*)h;
    if (!out) {
        return kGcInvalidArg;
    }
    *out = (void*)0;
    if (!cfg || cfg->magic != kPfMagicServiceConfig) {
        return kGcInvalidArg;
    }
    __atomic_add_fetch(&cfg->ref_count, 1, __ATOMIC_ACQ_REL);
    *out = cfg;
    return 0;
}
int32_t PFServiceConfigGetAPIEndpoint(void* h, size_t buf_size, char* buf, size_t* used) {
    KraitPfServiceConfig* cfg = (KraitPfServiceConfig*)h;
    if (!cfg || cfg->magic != kPfMagicServiceConfig) {
        return kGcInvalidArg;
    }
    return pf_copy_out_str(cfg->endpoint, buf_size, buf, used);
}
int32_t PFServiceConfigGetAPIEndpointSize(void* h, size_t* out_size) {
    KraitPfServiceConfig* cfg = (KraitPfServiceConfig*)h;
    if (!cfg || cfg->magic != kPfMagicServiceConfig || !out_size) {
        return kGcInvalidArg;
    }
    *out_size = pf_strlen(cfg->endpoint) + 1u;
    return 0;
}
int32_t PFServiceConfigGetTitleId(void* h, size_t buf_size, char* buf, size_t* used) {
    KraitPfServiceConfig* cfg = (KraitPfServiceConfig*)h;
    if (!cfg || cfg->magic != kPfMagicServiceConfig) {
        return kGcInvalidArg;
    }
    return pf_copy_out_str(cfg->title_id, buf_size, buf, used);
}
int32_t PFServiceConfigGetTitleIdSize(void* h, size_t* out_size) {
    KraitPfServiceConfig* cfg = (KraitPfServiceConfig*)h;
    if (!cfg || cfg->magic != kPfMagicServiceConfig || !out_size) {
        return kGcInvalidArg;
    }
    *out_size = pf_strlen(cfg->title_id) + 1u;
    return 0;
}
int32_t PFServicesInitialize(void) {
    return 0;
}
int32_t PFServicesUninitializeAsync(KraitPfAsyncBlock* p0) {
    pf_complete_async(p0);
    return 0;
}
int32_t PFServicesUninitializeResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFStatisticsGetStatisticsAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFStatisticsGetStatisticsResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t PFStatisticsGetStatisticsResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t PFTitleDataManagementClientGetTitleDataAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFTitleDataManagementClientGetTitleDataResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3,
                                                      size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
int32_t PFTitleDataManagementClientGetTitleDataResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t PFTraceEnableTraceToFile(void) {
    return 0;
}
int32_t PFTraceGetTraceLevel(void) {
    return 0;
}
int32_t PFTraceSetTraceLevel(void) {
    return 0;
}
int32_t PFUninitializeAsync(KraitPfAsyncBlock* p0) {
    pf_complete_async(p0);
    return 0;
}
int32_t PFUninitializeResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PartyCleanup(void) {
    return 0;
}
int32_t PartyConnectToNetwork(void) {
    return 0;
}
int32_t PartyCreateLocalUser(void* party, const char* entity_id, const char* entity_token, void** out_user) {
    (void)party;
    (void)entity_id;
    (void)entity_token;
    if (out_user) {
        *out_user = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t PartyCreateLocalUserWithEntityType(void* party, const char* entity_id, const char* entity_type,
                                           const char* entity_token, void** out_user) {
    (void)party;
    (void)entity_id;
    (void)entity_type;
    (void)entity_token;
    if (out_user) {
        *out_user = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t PartyCreateNewNetwork(void) {
    return 0;
}
int32_t PartyDeserializeNetworkDescriptor(void) {
    return 0;
}
int32_t PartyDestroyLocalUser(void) {
    return 0;
}
int32_t PartyDeviceCreateChatControl(void) {
    return 0;
}
int32_t PartyDeviceDestroyChatControl(void) {
    return 0;
}
int32_t PartyEndpointCancelMessages(void) {
    return 0;
}
int32_t PartyEndpointFlushLocalData(void) {
    return 0;
}
int32_t PartyEndpointGetEntityId(void) {
    return 0;
}
int32_t PartyEndpointGetLocalUser(void) {
    return 0;
}
int32_t PartyEndpointGetUniqueIdentifier(void) {
    return 0;
}
int32_t PartyEndpointSendMessage(void) {
    const uint8_t ping[1] = {0x01u};
    pf_udp_send_framed(1u, 1u, ping, 1u);
    return 0;
}
int32_t PartyFinishProcessingStateChanges(void) {
    return 0;
}
int32_t PartyGetChatControls(void) {
    return 0;
}
int32_t PartyGetErrorMessage(uint32_t error, const char** message) {
    (void)error;
    if (message) {
        *message = "";
    }
    return 0;
}
int32_t PartyGetLocalDevice(void* party, void** device) {
    (void)party;
    if (device) {
        *device = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t PartyGetLocalUsers(void* party, uint32_t* count, void*** users) {
    (void)party;
    if (count) {
        *count = 0u;
    }
    if (users) {
        *users = (void**)0;
    }
    return 0;
}
int32_t PartyGetNetworks(void* party, uint32_t* count, void*** networks) {
    (void)party;
    if (count) {
        *count = 0u;
    }
    if (networks) {
        *networks = (void**)0;
    }
    return 0;
}
int32_t PartyGetOption(void) {
    return 0;
}
int32_t PartyInitialize(const char* id, void** out) {
    (void)id;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t PartyLocalChatControlGetChatIndicator(void) {
    return 0;
}
int32_t PartyLocalChatControlSendText(void) {
    return 0;
}
int32_t PartyLocalChatControlSetAudioInputMuted(void) {
    return 0;
}
int32_t PartyLocalChatControlSetAudioRenderVolume(void) {
    return 0;
}
int32_t PartyLocalChatControlSetPermissions(void) {
    return 0;
}
int32_t PartyLocalChatControlSetTextChatOptions(void) {
    return 0;
}
int32_t PartyLocalChatControlSynthesizeTextToSpeech(void) {
    return 0;
}
int32_t PartyNetworkAuthenticateLocalUser(void) {
    return 0;
}
int32_t PartyNetworkConnectChatControl(void) {
    return 0;
}
int32_t PartyNetworkCreateEndpoint(void) {
    return 0;
}
int32_t PartyNetworkDestroyEndpoint(void) {
    return 0;
}
int32_t PartyNetworkDisconnectChatControl(void) {
    return 0;
}
int32_t PartyNetworkGetNetworkDescriptor(void) {
    return 0;
}
int32_t PartyNetworkLeaveNetwork(void) {
    return 0;
}
int32_t PartyNetworkRemoveLocalUser(void) {
    return 0;
}
int32_t PartySerializeNetworkDescriptor(void) {
    return 0;
}
int32_t PartySetMemoryCallbacks(void) {
    return 0;
}
int32_t PartySetOption(void) {
    return 0;
}
int32_t PartySetThreadAffinityMask(void) {
    return 0;
}
int32_t PartyStartProcessingStateChanges(void* party, uint32_t* count, const void* const** changes) {
    uint8_t udp_buf[272];
    (void)party;
    (void)pf_udp_poll_framed(udp_buf, (uint32_t)sizeof(udp_buf));
    if (count) {
        *count = 0u;
    }
    if (changes) {
        *changes = (const void* const*)0;
    }
    return 0;
}
int32_t PartyXblCleanup(void) {
    return 0;
}
int32_t PartyXblCompleteGetTokenAndSignatureRequest(void) {
    return 0;
}
int32_t PartyXblCreateLocalChatUser(void) {
    return 0;
}
int32_t PartyXblCreateRemoteChatUser(void) {
    return 0;
}
int32_t PartyXblDestroyChatUser(void) {
    return 0;
}
int32_t PartyXblFinishProcessingStateChanges(void) {
    return 0;
}
int32_t PartyXblGetChatUsers(void) {
    return 0;
}
int32_t PartyXblGetEntityIdsFromXboxLiveUserIds(void) {
    return 0;
}
int32_t PartyXblGetErrorMessage(uint32_t error, const char** message) {
    (void)error;
    if (message) {
        *message = "";
    }
    return 0;
}
int32_t PartyXblInitialize(void* party_handle, const char* title_id, void** out) {
    (void)party_handle;
    (void)title_id;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t PartyXblLoginToPlayFab(void) {
    return 0;
}
int32_t PartyXblSetMemoryCallbacks(void) {
    return 0;
}
int32_t PartyXblSetThreadAffinityMask(void) {
    return 0;
}
int32_t PartyXblStartProcessingStateChanges(void* handle, uint32_t* count, const void* const** changes) {
    (void)handle;
    if (count) {
        *count = 0u;
    }
    if (changes) {
        *changes = (const void* const*)0;
    }
    return 0;
}

#define KRAIT_PF_JSON_API(async_fn, size_fn, res_fn)                                                                   \
    int32_t async_fn(void* p0, const void* p1, KraitPfAsyncBlock* p2) {                                                \
        (void)p0;                                                                                                      \
        (void)p1;                                                                                                      \
        pf_complete_async(p2);                                                                                         \
        return 0;                                                                                                      \
    }                                                                                                                  \
    int32_t size_fn(KraitPfAsyncBlock* p0, size_t* p1) {                                                               \
        (void)p0;                                                                                                      \
        if (p1) {                                                                                                      \
            *p1 = 64u;                                                                                                 \
        }                                                                                                              \
        return 0;                                                                                                      \
    }                                                                                                                  \
    int32_t res_fn(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {                                \
        (void)p0;                                                                                                      \
        return pf_zero_struct_result(p1, p2, p3, p4, 64u);                                                             \
    }

#define KRAIT_PF_VOID_API(async_fn, res_fn)                                                                            \
    int32_t async_fn(void* p0, const void* p1, KraitPfAsyncBlock* p2) {                                                \
        (void)p0;                                                                                                      \
        (void)p1;                                                                                                      \
        pf_complete_async(p2);                                                                                         \
        return 0;                                                                                                      \
    }                                                                                                                  \
    int32_t res_fn(KraitPfAsyncBlock* p0) {                                                                            \
        (void)p0;                                                                                                      \
        return 0;                                                                                                      \
    }

int32_t PFAuthenticationLoginWithXboxAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    (void)pf_try_live_http_post("/Client/LoginWithXbox", "{}");
    pf_complete_async(p2);
    return 0;
}
int32_t PFAuthenticationLoginWithXboxGetResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 64u;
    }
    return 0;
}
int32_t PFAuthenticationLoginWithXboxGetResult(KraitPfAsyncBlock* p0, size_t p1, void* p2, void** p3, size_t* p4) {
    (void)p0;
    return pf_zero_struct_result(p1, p2, p3, p4, 64u);
}
KRAIT_PF_JSON_API(PFAuthenticationLoginWithSteamAsync, PFAuthenticationLoginWithSteamGetResultSize,
                  PFAuthenticationLoginWithSteamGetResult)
KRAIT_PF_JSON_API(PFAuthenticationLoginWithOpenIdConnectAsync, PFAuthenticationLoginWithOpenIdConnectGetResultSize,
                  PFAuthenticationLoginWithOpenIdConnectGetResult)

int32_t PFEntityGetSecretKeySize(void* entity, size_t* out_size) {
    if (!entity || !out_size) {
        return (int32_t)0x80070057u;
    }
    *out_size = 1u;
    return 0;
}
int32_t PFEntityGetSecretKey(void* entity, size_t buf_size, char* buf, size_t* used) {
    if (!entity) {
        return (int32_t)0x80070057u;
    }
    return pf_copy_out_str("", buf_size, buf, used);
}
int32_t PFEntityIsTitlePlayer(void* entity, uint8_t* out_val) {
    if (!entity || !out_val) {
        return (int32_t)0x80070057u;
    }
    *out_val = 1u;
    return 0;
}
int32_t PFServiceConfigGetCustomData(void* h, void** out_data) {
    if (!h || !out_data) {
        return (int32_t)0x80070057u;
    }
    *out_data = (void*)0;
    return 0;
}

KRAIT_PF_JSON_API(PFAccountManagementClientGetAccountInfoAsync, PFAccountManagementClientGetAccountInfoGetResultSize,
                  PFAccountManagementClientGetAccountInfoGetResult)
KRAIT_PF_JSON_API(PFAccountManagementClientUpdateUserTitleDisplayNameAsync,
                  PFAccountManagementClientUpdateUserTitleDisplayNameGetResultSize,
                  PFAccountManagementClientUpdateUserTitleDisplayNameGetResult)
KRAIT_PF_VOID_API(PFAccountManagementClientAddOrUpdateContactEmailAsync,
                  PFAccountManagementClientAddOrUpdateContactEmailGetResult)
KRAIT_PF_VOID_API(PFAccountManagementClientLinkXboxAccountAsync, PFAccountManagementClientLinkXboxAccountGetResult)
KRAIT_PF_VOID_API(PFAccountManagementClientUnlinkXboxAccountAsync, PFAccountManagementClientUnlinkXboxAccountGetResult)

KRAIT_PF_JSON_API(PFDataInitiateFileUploadsAsync, PFDataInitiateFileUploadsGetResultSize,
                  PFDataInitiateFileUploadsGetResult)
KRAIT_PF_JSON_API(PFDataFinalizeFileUploadsAsync, PFDataFinalizeFileUploadsGetResultSize,
                  PFDataFinalizeFileUploadsGetResult)
KRAIT_PF_JSON_API(PFDataGetFilesAsync, PFDataGetFilesGetResultSize, PFDataGetFilesGetResult)
KRAIT_PF_JSON_API(PFDataDeleteFilesAsync, PFDataDeleteFilesGetResultSize, PFDataDeleteFilesGetResult)

KRAIT_PF_JSON_API(PFInventoryAddInventoryItemsAsync, PFInventoryAddInventoryItemsGetResultSize,
                  PFInventoryAddInventoryItemsGetResult)
KRAIT_PF_JSON_API(PFInventorySubtractInventoryItemsAsync, PFInventorySubtractInventoryItemsGetResultSize,
                  PFInventorySubtractInventoryItemsGetResult)
KRAIT_PF_JSON_API(PFInventoryDeleteInventoryItemsAsync, PFInventoryDeleteInventoryItemsGetResultSize,
                  PFInventoryDeleteInventoryItemsGetResult)
KRAIT_PF_JSON_API(PFInventoryPurchaseInventoryItemsAsync, PFInventoryPurchaseInventoryItemsGetResultSize,
                  PFInventoryPurchaseInventoryItemsGetResult)
KRAIT_PF_JSON_API(PFCatalogGetItemsAsync, PFCatalogGetItemsGetResultSize, PFCatalogGetItemsGetResult)
KRAIT_PF_JSON_API(PFCatalogGetItemAsync, PFCatalogGetItemGetResultSize, PFCatalogGetItemGetResult)

KRAIT_PF_JSON_API(PFFriendsClientAddFriendAsync, PFFriendsClientAddFriendGetResultSize,
                  PFFriendsClientAddFriendGetResult)
KRAIT_PF_VOID_API(PFFriendsClientRemoveFriendAsync, PFFriendsClientRemoveFriendGetResult)

KRAIT_PF_JSON_API(PFGroupsCreateGroupAsync, PFGroupsCreateGroupGetResultSize, PFGroupsCreateGroupGetResult)
KRAIT_PF_VOID_API(PFGroupsDeleteGroupAsync, PFGroupsDeleteGroupGetResult)
KRAIT_PF_JSON_API(PFGroupsGetGroupAsync, PFGroupsGetGroupGetResultSize, PFGroupsGetGroupGetResult)
KRAIT_PF_JSON_API(PFGroupsListMembershipAsync, PFGroupsListMembershipGetResultSize, PFGroupsListMembershipGetResult)
KRAIT_PF_JSON_API(PFGroupsListGroupMembersAsync, PFGroupsListGroupMembersGetResultSize,
                  PFGroupsListGroupMembersGetResult)
KRAIT_PF_VOID_API(PFGroupsAddMembersAsync, PFGroupsAddMembersGetResult)
KRAIT_PF_VOID_API(PFGroupsRemoveMembersAsync, PFGroupsRemoveMembersGetResult)

KRAIT_PF_JSON_API(PFStatisticsUpdateStatisticsAsync, PFStatisticsUpdateStatisticsGetResultSize,
                  PFStatisticsUpdateStatisticsGetResult)
KRAIT_PF_JSON_API(PFStatisticsDeleteStatisticsAsync, PFStatisticsDeleteStatisticsGetResultSize,
                  PFStatisticsDeleteStatisticsGetResult)
KRAIT_PF_JSON_API(PFLeaderboardsGetLeaderboardAroundEntityAsync, PFLeaderboardsGetLeaderboardAroundEntityGetResultSize,
                  PFLeaderboardsGetLeaderboardAroundEntityGetResult)
KRAIT_PF_JSON_API(PFLeaderboardsGetFriendLeaderboardForEntityAsync,
                  PFLeaderboardsGetFriendLeaderboardForEntityGetResultSize,
                  PFLeaderboardsGetFriendLeaderboardForEntityGetResult)

KRAIT_PF_JSON_API(PFTitleDataManagementClientGetTimeAsync, PFTitleDataManagementClientGetTimeGetResultSize,
                  PFTitleDataManagementClientGetTimeGetResult)
KRAIT_PF_JSON_API(PFPlayerDataManagementClientGetUserReadOnlyDataAsync,
                  PFPlayerDataManagementClientGetUserReadOnlyDataGetResultSize,
                  PFPlayerDataManagementClientGetUserReadOnlyDataGetResult)
KRAIT_PF_JSON_API(PFPlayerDataManagementClientGetUserPublisherDataAsync,
                  PFPlayerDataManagementClientGetUserPublisherDataGetResultSize,
                  PFPlayerDataManagementClientGetUserPublisherDataGetResult)
KRAIT_PF_JSON_API(PFProfilesGetProfilesAsync, PFProfilesGetProfilesGetResultSize, PFProfilesGetProfilesGetResult)
KRAIT_PF_JSON_API(PFProfilesSetProfileLanguageAsync, PFProfilesSetProfileLanguageGetResultSize,
                  PFProfilesSetProfileLanguageGetResult)

KRAIT_PF_JSON_API(PFMultiplayerServerListQosServersForTitleAsync,
                  PFMultiplayerServerListQosServersForTitleGetResultSize,
                  PFMultiplayerServerListQosServersForTitleGetResult)
KRAIT_PF_JSON_API(PFMultiplayerServerRequestMultiplayerServerAsync,
                  PFMultiplayerServerRequestMultiplayerServerGetResultSize,
                  PFMultiplayerServerRequestMultiplayerServerGetResult)
KRAIT_PF_JSON_API(PFSegmentsClientGetPlayerSegmentsAsync, PFSegmentsClientGetPlayerSegmentsGetResultSize,
                  PFSegmentsClientGetPlayerSegmentsGetResult)
KRAIT_PF_JSON_API(PFLocalizationGetLanguageListAsync, PFLocalizationGetLanguageListGetResultSize,
                  PFLocalizationGetLanguageListGetResult)
KRAIT_PF_VOID_API(PFPushNotificationsClientSendPushNotificationAsync,
                  PFPushNotificationsClientSendPushNotificationGetResult)
KRAIT_PF_JSON_API(PFPlatformSpecificClientConsumeMicrosoftStoreEntitlementsAsync,
                  PFPlatformSpecificClientConsumeMicrosoftStoreEntitlementsGetResultSize,
                  PFPlatformSpecificClientConsumeMicrosoftStoreEntitlementsGetResult)
KRAIT_PF_JSON_API(PFExperimentsClientGetTreatmentAssignmentAsync,
                  PFExperimentsClientGetTreatmentAssignmentGetResultSize,
                  PFExperimentsClientGetTreatmentAssignmentGetResult)
