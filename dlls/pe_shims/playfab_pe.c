// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

#include "krait_async_pe.h"

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, size_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* ptr);
extern void OutputDebugStringA(const char* msg);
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

static void pf_complete_async(KraitPfAsyncBlock* async) {
    krait_pe_async_complete((KraitPeAsyncBlock*)async, 0, 0u);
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
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:playfab] loaded freestanding PE32+ shim\n");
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
        *out = (void*)(uintptr_t)(g_next_handle++);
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
static KgcDataFrame g_gc_pending_df[KGC_MAX_QUEUE];
static uint8_t* g_gc_pending_df_buf[KGC_MAX_QUEUE];
static void* g_gc_pending_df_ep[KGC_MAX_QUEUE];
static uint32_t g_gc_pending_df_cnt = 0u;
static KgcStreamStateChange g_gc_pending_ss[KGC_MAX_QUEUE];
static uint32_t g_gc_pending_ss_cnt = 0u;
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
    g_gc_init = 1u;
    g_gc_audio_mode = audio_manip_mode;
    return kGcOk;
}
int32_t ChatManagerCleanup(void) {
    uint32_t i;
    for (i = 0u; i < KGC_MAX_STREAMS; ++i) {
        if (g_gc_streams[i].active) {
            gc_free_stream_bufs(&g_gc_streams[i]);
        }
    }
    for (i = 0u; i < g_gc_pending_sc_cnt; ++i) {
        gc_free(g_gc_pending_sc_txt[i]);
        g_gc_pending_sc_txt[i] = 0;
    }
    for (i = 0u; i < g_gc_pending_df_cnt; ++i) {
        gc_free(g_gc_pending_df_buf[i]);
        g_gc_pending_df_buf[i] = 0;
    }
    pf_zero(g_gc_users, sizeof(g_gc_users));
    pf_zero(g_gc_streams, sizeof(g_gc_streams));
    g_gc_pending_sc_cnt = 0u;
    g_gc_pending_df_cnt = 0u;
    g_gc_pending_ss_cnt = 0u;
    g_gc_init = 0u;
    g_gc_bitrate = 24000u;
    g_gc_audio_mode = 0u;
    return kGcOk;
}
int32_t ChatManagerAddLocalUser(const uint16_t* xuid, void** out_user) {
    return gc_add_user(xuid, 1u, 0, out_user);
}
int32_t ChatManagerAddRemoteUser(const uint16_t* xuid, void* endpoint, void** out_user) {
    return gc_add_user(xuid, 0u, endpoint, out_user);
}
int32_t ChatManagerRemoveUser(void* user) {
    KgcUser* u = gc_user_ptr(user);
    uint32_t idx;
    uint32_t i;
    if (!u) {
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
    return kGcOk;
}
int32_t ChatManagerGetChatUsers(uint32_t* count, void** users) {
    uint32_t i;
    uint32_t cap;
    uint32_t total = 0u;
    if (!count) {
        return kGcInvalidArg;
    }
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
    return kGcOk;
}
int32_t ChatManagerGetAudioEncodingBitrate(uint32_t* bitrate) {
    if (!bitrate) {
        return kGcInvalidArg;
    }
    *bitrate = g_gc_bitrate;
    return kGcOk;
}
int32_t ChatManagerSetAudioEncodingBitrate(uint32_t bitrate) {
    g_gc_bitrate = bitrate;
    return kGcOk;
}
int32_t ChatManagerGetAudioManipulationMode(uint32_t* mode) {
    if (!mode) {
        return kGcInvalidArg;
    }
    *mode = g_gc_audio_mode;
    return kGcOk;
}
int32_t ChatManagerGetDebugMemoryMode(uint32_t* mode) {
    if (!mode) {
        return kGcInvalidArg;
    }
    *mode = g_gc_debug_mem;
    return kGcOk;
}
int32_t ChatManagerSetDebugMemoryMode(uint32_t mode) {
    g_gc_debug_mem = mode;
    return kGcOk;
}
int32_t ChatManagerSetLegacyUwpEraCompatModeEnabled(uint8_t enabled) {
    g_gc_legacy_compat = enabled ? 1u : 0u;
    return kGcOk;
}
int32_t ChatManagerSetMemFunctions(void* alloc_fn, void* free_fn) {
    g_gc_alloc_fn = alloc_fn;
    g_gc_free_fn = free_fn;
    return kGcOk;
}
int32_t ChatManagerGetMemFunctions(void** alloc_fn, void** free_fn) {
    if (!alloc_fn || !free_fn) {
        return kGcInvalidArg;
    }
    *alloc_fn = g_gc_alloc_fn;
    *free_fn = g_gc_free_fn;
    return kGcOk;
}
int32_t ChatManagerSetThreadProcessor(uint32_t thread_type, uint32_t processor) {
    g_gc_thread_proc[thread_type & 7u] = processor;
    return kGcOk;
}
int32_t ChatManagerGetThreadProcessor(uint32_t thread_type, uint32_t* processor) {
    if (!processor) {
        return kGcInvalidArg;
    }
    *processor = g_gc_thread_proc[thread_type & 7u];
    return kGcOk;
}
int32_t ChatManagerSetThreadAffinityMask(uint32_t thread_type, uint64_t mask) {
    g_gc_thread_aff[thread_type & 7u] = mask;
    return kGcOk;
}
int32_t ChatManagerGetThreadAffinityMask(uint32_t thread_type, uint64_t* mask) {
    if (!mask) {
        return kGcInvalidArg;
    }
    *mask = g_gc_thread_aff[thread_type & 7u];
    return kGcOk;
}
int32_t ChatManagerGetPreEncodeAudioStreams(uint32_t* count, void** streams) {
    return gc_list_streams(1u, count, streams);
}
int32_t ChatManagerGetPostDecodeAudioSourceStreams(uint32_t* count, void** streams) {
    return gc_list_streams(2u, count, streams);
}
int32_t ChatManagerGetPostDecodeAudioSinkStreams(uint32_t* count, void** streams) {
    return gc_list_streams(3u, count, streams);
}
int32_t ChatManagerProcessIncomingPacket(void* endpoint, uint32_t byte_count, const uint8_t* buffer) {
    if (byte_count > 0u && !buffer) {
        return kGcInvalidArg;
    }
    if (byte_count > 0u && g_gc_pending_df_cnt < KGC_MAX_QUEUE) {
        uint8_t* copy = (uint8_t*)gc_alloc(byte_count);
        if (!copy) {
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
    return kGcOk;
}
int32_t ChatManagerStartProcessingStateChanges(uint32_t* count, const void*** changes) {
    uint32_t i;
    if (count) {
        *count = g_gc_pending_sc_cnt;
    }
    if (changes) {
        for (i = 0u; i < g_gc_pending_sc_cnt; ++i) {
            g_gc_sc_ptrs[i] = &g_gc_pending_sc[i];
        }
        *changes = g_gc_pending_sc_cnt ? g_gc_sc_ptrs : 0;
    }
    return kGcOk;
}
int32_t ChatManagerFinishProcessingStateChanges(uint32_t count, const void** changes) {
    uint32_t i;
    (void)count;
    (void)changes;
    for (i = 0u; i < g_gc_pending_sc_cnt; ++i) {
        gc_free(g_gc_pending_sc_txt[i]);
        g_gc_pending_sc_txt[i] = 0;
    }
    g_gc_pending_sc_cnt = 0u;
    return kGcOk;
}
int32_t ChatManagerStartProcessingDataFrames(uint32_t* count, const void*** frames) {
    uint32_t i;
    if (count) {
        *count = g_gc_pending_df_cnt;
    }
    if (frames) {
        for (i = 0u; i < g_gc_pending_df_cnt; ++i) {
            g_gc_df_ptrs[i] = &g_gc_pending_df[i];
        }
        *frames = g_gc_pending_df_cnt ? g_gc_df_ptrs : 0;
    }
    return kGcOk;
}
int32_t ChatManagerFinishProcessingDataFrames(uint32_t count, const void** frames) {
    uint32_t i;
    (void)count;
    (void)frames;
    for (i = 0u; i < g_gc_pending_df_cnt; ++i) {
        gc_free(g_gc_pending_df_buf[i]);
        g_gc_pending_df_buf[i] = 0;
    }
    g_gc_pending_df_cnt = 0u;
    return kGcOk;
}
int32_t ChatManagerStartProcessingStreamStateChanges(uint32_t* count, const void*** changes) {
    uint32_t i;
    if (count) {
        *count = g_gc_pending_ss_cnt;
    }
    if (changes) {
        for (i = 0u; i < g_gc_pending_ss_cnt; ++i) {
            g_gc_ss_ptrs[i] = &g_gc_pending_ss[i];
        }
        *changes = g_gc_pending_ss_cnt ? g_gc_ss_ptrs : 0;
    }
    return kGcOk;
}
int32_t ChatManagerFinishProcessingStreamStateChanges(uint32_t count, const void** changes) {
    uint32_t i;
    (void)count;
    (void)changes;
    for (i = 0u; i < KGC_MAX_STREAMS; ++i) {
        if (g_gc_streams[i].active == 2u) {
            gc_free_stream_bufs(&g_gc_streams[i]);
            g_gc_streams[i].active = 0u;
        }
    }
    g_gc_pending_ss_cnt = 0u;
    return kGcOk;
}
int32_t ChatUserGetXboxUserId(void* user, const uint16_t** out_xuid) {
    KgcUser* u = gc_user_ptr(user);
    if (!u || !out_xuid) {
        return kGcInvalidArg;
    }
    *out_xuid = u->xuid;
    return kGcOk;
}
int32_t ChatUserGetIsLocal(void* user, uint8_t* is_local) {
    KgcUser* u = gc_user_ptr(user);
    if (!u || !is_local) {
        return kGcInvalidArg;
    }
    *is_local = u->is_local;
    return kGcOk;
}
int32_t ChatUserGetCustomUserContext(void* user, void** ctx) {
    KgcUser* u = gc_user_ptr(user);
    if (!u || !ctx) {
        return kGcInvalidArg;
    }
    *ctx = u->custom_ctx;
    return kGcOk;
}
int32_t ChatUserSetCustomUserContext(void* user, void* ctx) {
    KgcUser* u = gc_user_ptr(user);
    if (!u) {
        return kGcInvalidArg;
    }
    u->custom_ctx = ctx;
    return kGcOk;
}
int32_t ChatUserGetChatIndicator(void* user, uint32_t* indicator) {
    KgcUser* u = gc_user_ptr(user);
    if (!u || !indicator) {
        return kGcInvalidArg;
    }
    *indicator = (u->is_local && u->mic_muted) ? 2u : 0u;
    return kGcOk;
}
int32_t ChatUserGetAudioRenderVolume(void* user, void* target, float* volume) {
    KgcUser* u = gc_user_ptr(user);
    (void)target;
    if (!u || !volume) {
        return kGcInvalidArg;
    }
    *volume = u->volume;
    return kGcOk;
}
int32_t ChatUserSetAudioRenderVolume(void* user, void* target, float volume) {
    KgcUser* u = gc_user_ptr(user);
    (void)target;
    if (!u) {
        return kGcInvalidArg;
    }
    if (volume < 0.0f) {
        volume = 0.0f;
    } else if (volume > 1.0f) {
        volume = 1.0f;
    }
    u->volume = volume;
    return kGcOk;
}
int32_t ChatUserGetMicrophoneMuted(void* user, uint8_t* muted) {
    KgcUser* u = gc_user_ptr(user);
    if (!u || !muted) {
        return kGcInvalidArg;
    }
    *muted = u->mic_muted;
    return kGcOk;
}
int32_t ChatUserSetMicrophoneMuted(void* user, uint8_t muted) {
    KgcUser* u = gc_user_ptr(user);
    if (!u) {
        return kGcInvalidArg;
    }
    u->mic_muted = muted ? 1u : 0u;
    return kGcOk;
}
int32_t ChatUserGetRemoteUserMuted(void* user, void* target, uint8_t* muted) {
    KgcUser* t = gc_user_ptr(target);
    (void)user;
    if (!t || !muted) {
        return kGcInvalidArg;
    }
    *muted = t->remote_muted;
    return kGcOk;
}
int32_t ChatUserSetRemoteUserMuted(void* user, void* target, uint8_t muted) {
    KgcUser* t = gc_user_ptr(target);
    (void)user;
    if (!t) {
        return kGcInvalidArg;
    }
    t->remote_muted = muted ? 1u : 0u;
    return kGcOk;
}
int32_t ChatUserSetCommunicationRelationship(void* user, void* target, uint32_t rel) {
    KgcUser* u = gc_user_ptr(user);
    KgcUser* t = gc_user_ptr(target);
    uint32_t tidx;
    if (!u || !t) {
        return kGcInvalidArg;
    }
    tidx = (uint32_t)(t - g_gc_users);
    u->rel_targets[tidx] = 1u;
    u->rel_values[tidx] = rel;
    return kGcOk;
}
int32_t ChatUserGetEffectiveCommunicationRelationship(void* user, void* target, uint32_t* rel, uint32_t* adjuster) {
    KgcUser* u = gc_user_ptr(user);
    KgcUser* t = gc_user_ptr(target);
    uint32_t tidx;
    if (!u || !t || !rel) {
        return kGcInvalidArg;
    }
    tidx = (uint32_t)(t - g_gc_users);
    *rel = u->rel_targets[tidx] ? u->rel_values[tidx] : 0u;
    if (adjuster) {
        *adjuster = 0u;
    }
    return kGcOk;
}
int32_t ChatUserGetSpeechToTextConversionPreferenceEnabled(void* user, uint8_t* enabled) {
    KgcUser* u = gc_user_ptr(user);
    if (!u || !enabled) {
        return kGcInvalidArg;
    }
    *enabled = u->stt_enabled;
    return kGcOk;
}
int32_t ChatUserGetTextToSpeechConversionPreferenceEnabled(void* user, uint8_t* enabled) {
    KgcUser* u = gc_user_ptr(user);
    if (!u || !enabled) {
        return kGcInvalidArg;
    }
    *enabled = u->tts_enabled;
    return kGcOk;
}
int32_t ChatUserSendChatText(void* user, const uint16_t* message) {
    KgcUser* u = gc_user_ptr(user);
    if (!u || !message) {
        return kGcInvalidArg;
    }
    if (g_gc_pending_sc_cnt < KGC_MAX_QUEUE) {
        uint16_t* dup = gc_dup_wstr(message);
        g_gc_pending_sc_txt[g_gc_pending_sc_cnt] = dup;
        g_gc_pending_sc[g_gc_pending_sc_cnt].type = 0u;
        g_gc_pending_sc[g_gc_pending_sc_cnt].sender = u;
        g_gc_pending_sc[g_gc_pending_sc_cnt].message = dup;
        ++g_gc_pending_sc_cnt;
    }
    return kGcOk;
}
int32_t ChatUserSynthesizeTextToSpeech(void* user, const uint16_t* message) {
    KgcUser* u = gc_user_ptr(user);
    if (!u || !message) {
        return kGcInvalidArg;
    }
    if (g_gc_pending_sc_cnt < KGC_MAX_QUEUE) {
        uint16_t* dup = gc_dup_wstr(message);
        g_gc_pending_sc_txt[g_gc_pending_sc_cnt] = dup;
        g_gc_pending_sc[g_gc_pending_sc_cnt].type = 1u;
        g_gc_pending_sc[g_gc_pending_sc_cnt].sender = u;
        g_gc_pending_sc[g_gc_pending_sc_cnt].message = dup;
        ++g_gc_pending_sc_cnt;
    }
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
    KgcStream* s = gc_stream_ptr(stream, 1u);
    if (!s || !count) {
        return kGcInvalidArg;
    }
    *count = s->q_count;
    return kGcOk;
}
int32_t PreEncodeAudioStreamGetCustomStreamContext(void* stream, void** ctx) {
    KgcStream* s = gc_stream_ptr(stream, 1u);
    if (!s || !ctx) {
        return kGcInvalidArg;
    }
    *ctx = s->custom_ctx;
    return kGcOk;
}
int32_t PreEncodeAudioStreamSetCustomStreamContext(void* stream, void* ctx) {
    KgcStream* s = gc_stream_ptr(stream, 1u);
    if (!s) {
        return kGcInvalidArg;
    }
    s->custom_ctx = ctx;
    return kGcOk;
}
int32_t PreEncodeAudioStreamGetNextBuffer(void* stream, uint32_t* byte_count, const uint8_t** buffer) {
    return gc_stream_next_buf(stream, 1u, byte_count, buffer);
}
int32_t PreEncodeAudioStreamReturnBuffer(void* stream, const uint8_t* buffer) {
    return gc_stream_ret_buf(stream, 1u, buffer);
}
int32_t PreEncodeAudioStreamGetPreprocessedFormat(void* stream, KgcAudioFormat* fmt) {
    KgcStream* s = gc_stream_ptr(stream, 1u);
    if (!s || !fmt) {
        return kGcInvalidArg;
    }
    *fmt = s->pre_fmt;
    return kGcOk;
}
int32_t PreEncodeAudioStreamSetProcessedFormat(void* stream, const KgcAudioFormat* fmt) {
    KgcStream* s = gc_stream_ptr(stream, 1u);
    if (!s || !fmt) {
        return kGcInvalidArg;
    }
    s->proc_fmt = *fmt;
    return kGcOk;
}
int32_t PreEncodeAudioStreamGetUsers(void* stream, uint32_t* count, void** users) {
    return gc_stream_get_users(stream, 1u, count, users);
}
int32_t PreEncodeAudioStreamIsOpen(void* stream, uint8_t* is_open) {
    KgcStream* s = gc_stream_ptr(stream, 1u);
    if (!s || !is_open) {
        return kGcInvalidArg;
    }
    *is_open = s->is_open;
    return kGcOk;
}
int32_t PreEncodeAudioStreamSubmitBuffer(void* stream, uint32_t byte_count, const uint8_t* buffer) {
    return gc_stream_push_buf(stream, 1u, byte_count, buffer);
}
int32_t PostDecodeAudioSourceStreamGetAvailableBufferCount(void* stream, uint32_t* count) {
    KgcStream* s = gc_stream_ptr(stream, 2u);
    if (!s || !count) {
        return kGcInvalidArg;
    }
    *count = s->q_count;
    return kGcOk;
}
int32_t PostDecodeAudioSourceStreamGetCustomStreamContext(void* stream, void** ctx) {
    KgcStream* s = gc_stream_ptr(stream, 2u);
    if (!s || !ctx) {
        return kGcInvalidArg;
    }
    *ctx = s->custom_ctx;
    return kGcOk;
}
int32_t PostDecodeAudioSourceStreamSetCustomStreamContext(void* stream, void* ctx) {
    KgcStream* s = gc_stream_ptr(stream, 2u);
    if (!s) {
        return kGcInvalidArg;
    }
    s->custom_ctx = ctx;
    return kGcOk;
}
int32_t PostDecodeAudioSourceStreamGetNextBuffer(void* stream, uint32_t* byte_count, const uint8_t** buffer) {
    return gc_stream_next_buf(stream, 2u, byte_count, buffer);
}
int32_t PostDecodeAudioSourceStreamReturnBuffer(void* stream, const uint8_t* buffer) {
    return gc_stream_ret_buf(stream, 2u, buffer);
}
int32_t PostDecodeAudioSourceStreamGetPreprocessedFormat(void* stream, KgcAudioFormat* fmt) {
    KgcStream* s = gc_stream_ptr(stream, 2u);
    if (!s || !fmt) {
        return kGcInvalidArg;
    }
    *fmt = s->pre_fmt;
    return kGcOk;
}
int32_t PostDecodeAudioSourceStreamGetUsers(void* stream, uint32_t* count, void** users) {
    return gc_stream_get_users(stream, 2u, count, users);
}
int32_t PostDecodeAudioSourceStreamIsOpen(void* stream, uint8_t* is_open) {
    KgcStream* s = gc_stream_ptr(stream, 2u);
    if (!s || !is_open) {
        return kGcInvalidArg;
    }
    *is_open = s->is_open;
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamCanReceiveAudioFromSourceStream(void* sink, void* src, uint8_t* can_recv,
                                                                 float* volume) {
    KgcStream* sk = gc_stream_ptr(sink, 3u);
    KgcStream* sr = gc_stream_ptr(src, 2u);
    if (!sk || !sr || !can_recv) {
        return kGcInvalidArg;
    }
    *can_recv = 1u;
    if (volume) {
        *volume = 1.0f;
    }
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamGetCustomStreamContext(void* stream, void** ctx) {
    KgcStream* s = gc_stream_ptr(stream, 3u);
    if (!s || !ctx) {
        return kGcInvalidArg;
    }
    *ctx = s->custom_ctx;
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamSetCustomStreamContext(void* stream, void* ctx) {
    KgcStream* s = gc_stream_ptr(stream, 3u);
    if (!s) {
        return kGcInvalidArg;
    }
    s->custom_ctx = ctx;
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamGetDeviceId(void* stream, const uint16_t** dev_id) {
    KgcStream* s = gc_stream_ptr(stream, 3u);
    if (!s || !dev_id) {
        return kGcInvalidArg;
    }
    *dev_id = s->device_id;
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamGetUsers(void* stream, uint32_t* count, void** users) {
    return gc_stream_get_users(stream, 3u, count, users);
}
int32_t PostDecodeAudioSinkStreamIsOpen(void* stream, uint8_t* is_open) {
    KgcStream* s = gc_stream_ptr(stream, 3u);
    if (!s || !is_open) {
        return kGcInvalidArg;
    }
    *is_open = s->is_open;
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamSetProcessedFormat(void* stream, const KgcAudioFormat* fmt) {
    KgcStream* s = gc_stream_ptr(stream, 3u);
    if (!s || !fmt) {
        return kGcInvalidArg;
    }
    s->proc_fmt = *fmt;
    return kGcOk;
}
int32_t PostDecodeAudioSinkStreamSubmitMixedBuffer(void* stream, uint32_t byte_count, const uint8_t* buffer) {
    return gc_stream_push_buf(stream, 3u, byte_count, buffer);
}
int32_t PFAuthenticationLoginWithCustomIDAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFAuthenticationLoginWithCustomIDResult(KraitPfAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(g_next_handle++);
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
        *p1 = (void*)(uintptr_t)(g_next_handle++);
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
    (void)p2;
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
int32_t PFEventPipelineCreateTelemetryPipelineHandleWithEntity(void) {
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
int32_t PFGameSaveFilesGetFolder(void* user, size_t buf_size, char* buf, size_t* used) {
    (void)user;
    if (buf && buf_size > 0u) {
        buf[0] = '\0';
    }
    if (used) {
        *used = 1u;
    }
    return 0;
}
int32_t PFGameSaveFilesGetFolderSize(void* user, size_t* size) {
    (void)user;
    if (size) {
        *size = 1u;
    }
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
int32_t PFLobbyGetAccessPolicy(void) {
    return 0;
}
int32_t PFLobbyGetConnectionString(void) {
    return 0;
}
int32_t PFLobbyGetLobbyId(void) {
    return 0;
}
int32_t PFLobbyGetLobbyProperty(void) {
    return 0;
}
int32_t PFLobbyGetLobbyPropertyKeys(void) {
    return 0;
}
int32_t PFLobbyGetMaxMemberCount(void) {
    return 0;
}
int32_t PFLobbyGetMemberConnectionStatus(void) {
    return 0;
}
int32_t PFLobbyGetMemberProperty(void) {
    return 0;
}
int32_t PFLobbyGetMemberPropertyKeys(void) {
    return 0;
}
int32_t PFLobbyGetMembers(void) {
    return 0;
}
int32_t PFLobbyGetMembershipLock(void) {
    return 0;
}
int32_t PFLobbyGetOwner(void) {
    return 0;
}
int32_t PFLobbyGetSearchProperty(void) {
    return 0;
}
int32_t PFLobbyGetSearchPropertyKeys(void) {
    return 0;
}
int32_t PFLobbyGetServer(void) {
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
        *p1 = (void*)(uintptr_t)(g_next_handle++);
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
int32_t PFMatchmakingTicketGetCustomContext(void) {
    return 0;
}
int32_t PFMatchmakingTicketGetMatch(void) {
    return 0;
}
int32_t PFMatchmakingTicketGetStatus(void) {
    return 0;
}
int32_t PFMatchmakingTicketGetTicketId(void) {
    return 0;
}
int32_t PFMatchmakingTicketSetCustomContext(void) {
    return 0;
}
int32_t PFMemGetFunctions(void) {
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
        *out = (void*)(uintptr_t)(g_next_handle++);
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
    (void)h;
}
int32_t PFServiceConfigCreateHandle(const char* endpoint, const char* title_id, void** out) {
    (void)endpoint;
    (void)title_id;
    if (out) {
        *out = (void*)(uintptr_t)(__atomic_fetch_add(&g_next_handle, 1u, __ATOMIC_ACQ_REL));
    }
    return 0;
}
int32_t PFServiceConfigDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t PFServiceConfigGetAPIEndpoint(void) {
    return 0;
}
int32_t PFServiceConfigGetAPIEndpointSize(void) {
    return 0;
}
int32_t PFServiceConfigGetTitleId(void) {
    return 0;
}
int32_t PFServiceConfigGetTitleIdSize(void) {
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
        *out = (void*)(uintptr_t)(g_next_handle++);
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
    (void)party;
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
