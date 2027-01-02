// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_WINHTTP_DECOMPRESS_PE_H
#define KRAIT_WINHTTP_DECOMPRESS_PE_H

#include "krait_gdeflate_pe.h"

#include <stddef.h>
#include <stdint.h>

/* ---- Pure host-testable UTF-16 header helpers ---- */

static inline uint16_t k_wh_tolower_w(uint16_t c) {
    return (c >= (uint16_t)'A' && c <= (uint16_t)'Z') ? (uint16_t)(c + 32u) : c;
}

static inline int k_wh_is_space_w(uint16_t c) {
    return c == (uint16_t)' ' || c == (uint16_t)'\t' || c == (uint16_t)'\r' || c == (uint16_t)'\n';
}

static inline int k_wh_starts_with_ascii_ci_w(const uint16_t* s, size_t len, const char* prefix) {
    size_t i = 0u;
    while (prefix[i] != '\0') {
        uint16_t pc = (uint16_t)(uint8_t)prefix[i];
        if (i >= len) {
            return 0;
        }
        if (k_wh_tolower_w(s[i]) != k_wh_tolower_w(pc)) {
            return 0;
        }
        i++;
    }
    return 1;
}

/* Returns 1 for "gzip", 2 for "deflate", 0 otherwise (case-insensitive, trimmed). */
static inline int krait_winhttp_parse_encoding_w(const uint16_t* val) {
    size_t start = 0u;
    size_t end = 0u;
    size_t len;
    if (!val) {
        return 0;
    }
    while (val[start] != 0u && k_wh_is_space_w(val[start])) {
        start++;
    }
    end = start;
    while (val[end] != 0u) {
        end++;
    }
    while (end > start && k_wh_is_space_w(val[end - 1u])) {
        end--;
    }
    len = end - start;
    if (len == 4u && k_wh_starts_with_ascii_ci_w(val + start, len, "gzip")) {
        return 1;
    }
    if (len == 7u && k_wh_starts_with_ascii_ci_w(val + start, len, "deflate")) {
        return 2;
    }
    return 0;
}

/*
 * Removes Content-Encoding and Content-Length lines from a WinHTTP raw header block.
 * - is_crlf == 0: double-NUL terminated list of NUL-terminated lines (WINHTTP_QUERY_RAW_HEADERS)
 * - is_crlf != 0: CRLF-separated lines ending with CRLF CRLF NUL (WINHTTP_QUERY_RAW_HEADERS_CRLF)
 * Returns the number of UTF-16 code units written (excluding the final terminating NUL), or
 * (size_t)-1 if dst_cap is insufficient.
 */
static inline size_t krait_winhttp_strip_headers_w(const uint16_t* src, size_t src_chars, uint16_t* dst, size_t dst_cap,
                                                   int is_crlf) {
    size_t pos = 0u;
    size_t out = 0u;
    if (!src || !dst || dst_cap == 0u) {
        return (size_t)-1;
    }
    if (is_crlf) {
        while (pos < src_chars && src[pos] != 0u) {
            size_t line_start = pos;
            size_t line_end;
            size_t term_end;
            int drop;
            while (pos < src_chars && src[pos] != 0u && src[pos] != (uint16_t)'\r' && src[pos] != (uint16_t)'\n') {
                pos++;
            }
            line_end = pos;
            term_end = pos;
            if (term_end < src_chars && src[term_end] == (uint16_t)'\r') {
                term_end++;
            }
            if (term_end < src_chars && src[term_end] == (uint16_t)'\n') {
                term_end++;
            }
            if (line_end == line_start) {
                pos = term_end;
                break;
            }
            drop = k_wh_starts_with_ascii_ci_w(src + line_start, line_end - line_start, "content-encoding:") ||
                   k_wh_starts_with_ascii_ci_w(src + line_start, line_end - line_start, "content-length:");
            if (!drop) {
                size_t copy_len = term_end - line_start;
                size_t i;
                if (out + copy_len + 3u > dst_cap) {
                    return (size_t)-1;
                }
                for (i = 0u; i < copy_len; ++i) {
                    dst[out++] = src[line_start + i];
                }
            }
            pos = term_end;
        }
        if (out + 3u > dst_cap) {
            return (size_t)-1;
        }
        dst[out++] = (uint16_t)'\r';
        dst[out++] = (uint16_t)'\n';
        dst[out] = 0u;
        return out;
    }
    while (pos < src_chars && src[pos] != 0u) {
        size_t line_start = pos;
        size_t line_len;
        int drop;
        while (pos < src_chars && src[pos] != 0u) {
            pos++;
        }
        line_len = pos - line_start;
        if (pos < src_chars) {
            pos++;
        }
        drop = k_wh_starts_with_ascii_ci_w(src + line_start, line_len, "content-encoding:") ||
               k_wh_starts_with_ascii_ci_w(src + line_start, line_len, "content-length:");
        if (!drop) {
            size_t i;
            if (out + line_len + 2u > dst_cap) {
                return (size_t)-1;
            }
            for (i = 0u; i < line_len; ++i) {
                dst[out++] = src[line_start + i];
            }
            dst[out++] = 0u;
        }
    }
    if (out + 1u > dst_cap) {
        return (size_t)-1;
    }
    dst[out] = 0u;
    return out;
}

#ifdef _WIN32

/* Extra kernel32 imports not already declared in xgameruntime_pe.c. */
extern void* GetModuleHandleA(const char* module_name);
extern void* LoadLibraryA(const char* module_name);
extern void* GetProcAddress(void* module, const char* proc_name);
extern int32_t VirtualProtect(void* addr, size_t size, uint32_t new_protect, uint32_t* old_protect);
extern uint32_t GetLastError(void);
extern void SetLastError(uint32_t err);
extern void* HeapReAlloc(void* heap, uint32_t flags, void* mem, size_t bytes);

/* WinHTTP constants. */
#define K_WH_OPTION_DECOMPRESSION 118u
#define K_WH_DECOMP_GZIP 1u
#define K_WH_DECOMP_DEFLATE 2u

#define K_WH_QUERY_CONTENT_LENGTH 5u
#define K_WH_QUERY_RAW_HEADERS 21u
#define K_WH_QUERY_RAW_HEADERS_CRLF 22u
#define K_WH_QUERY_CONTENT_ENCODING 29u
#define K_WH_QUERY_FLAG_NUMBER 0x20000000u

#define K_WH_CB_HANDLE_CLOSING 0x00000800u
#define K_WH_CB_HEADERS_AVAILABLE 0x00020000u
#define K_WH_CB_DATA_AVAILABLE 0x00040000u
#define K_WH_CB_READ_COMPLETE 0x00080000u

#define K_WH_ERR_INSUFFICIENT_BUFFER 122u
#define K_WH_ERR_INVALID_HANDLE 6u
#define K_WH_ERR_HEADER_NOT_FOUND 12150u
#define K_WH_MAX_INFLATE_BYTES (64u * 1024u * 1024u)
#define K_WH_MAX_SLOTS 512u
#define K_WH_MAX_PATCHED_MODS 16u
#define K_WH_CHUNK_CAP 32768u
#define K_WH_PAGE_READWRITE 0x04u

typedef void (*KWhStatusCb)(void* h_internet, uintptr_t context, uint32_t status, void* info, uint32_t info_len);

typedef void* (*KWhOpenFn)(const uint16_t* agent, uint32_t access_type, const uint16_t* proxy,
                           const uint16_t* proxy_bypass, uint32_t flags);
typedef void* (*KWhConnectFn)(void* session, const uint16_t* server, uint16_t port, uint32_t reserved);
typedef void* (*KWhOpenRequestFn)(void* connect, const uint16_t* verb, const uint16_t* object_name,
                                  const uint16_t* version, const uint16_t* referrer,
                                  const uint16_t* const* accept_types, uint32_t flags);
typedef int32_t (*KWhSetOptionFn)(void* handle, uint32_t option, void* buffer, uint32_t buf_len);
typedef KWhStatusCb (*KWhSetStatusCbFn)(void* handle, KWhStatusCb cb, uint32_t notif_flags, uintptr_t reserved);
typedef int32_t (*KWhSendRequestFn)(void* req, const uint16_t* headers, uint32_t headers_len, void* opt_data,
                                    uint32_t opt_len, uint32_t total_len, uintptr_t context);
typedef int32_t (*KWhReceiveRespFn)(void* req, void* reserved);
typedef int32_t (*KWhQueryHeadersFn)(void* req, uint32_t info_level, const uint16_t* name, void* buf, uint32_t* buf_len,
                                     uint32_t* index);
typedef int32_t (*KWhQueryDataAvailFn)(void* req, uint32_t* bytes_avail);
typedef int32_t (*KWhReadDataFn)(void* req, void* buf, uint32_t to_read, uint32_t* bytes_read);
typedef int32_t (*KWhCloseHandleFn)(void* handle);

static KWhOpenFn g_wh_real_open = 0;
static KWhConnectFn g_wh_real_connect = 0;
static KWhOpenRequestFn g_wh_real_open_req = 0;
static KWhSetOptionFn g_wh_real_set_opt = 0;
static KWhSetStatusCbFn g_wh_real_set_cb = 0;
static KWhSendRequestFn g_wh_real_send_req = 0;
static KWhReceiveRespFn g_wh_real_recv_resp = 0;
static KWhQueryHeadersFn g_wh_real_query_hdrs = 0;
static KWhQueryDataAvailFn g_wh_real_query_avail = 0;
static KWhReadDataFn g_wh_real_read_data = 0;
static KWhCloseHandleFn g_wh_real_close = 0;

typedef struct KWhSlot {
    void* handle;
    uint8_t in_use;
    uint8_t kind; /* 1=session, 2=connect, 3=request */
    uint8_t cb_installed;
    uint8_t draining;
    uint8_t inflated;
    uint8_t encoding; /* 0=none, 1=gzip, 2=deflate */
    uint8_t closing;
    uint8_t in_dispatch;
    uint8_t pending_op; /* 0=none, 1=data_avail, 2=read_complete */
    uint32_t decomp_flags;
    KWhStatusCb user_cb;
    uint32_t cb_flags;
    uintptr_t last_context;
    uint8_t* comp_buf;
    size_t comp_len;
    size_t comp_cap;
    uint8_t* chunk_buf;
    size_t chunk_cap;
    uint8_t* plain_buf;
    size_t plain_len;
    size_t plain_pos;
    void* pending_read_buf;
    uint32_t pending_read_len;
    uintptr_t pending_ctx;
} KWhSlot;

static KraitCriticalSection g_wh_cs;
static int32_t g_wh_cs_ready = 0;
static KWhSlot g_wh_slots[K_WH_MAX_SLOTS];
static void* g_wh_patched_mods[K_WH_MAX_PATCHED_MODS];
static uint32_t g_wh_patched_count = 0u;
static int32_t g_wh_trace_cached = -1;

static void* k_wh_alloc(uint64_t sz) {
    if (sz == 0u) {
        sz = 1u;
    }
    return HeapAlloc(GetProcessHeap(), 0u, (size_t)sz);
}

static void k_wh_free(void* p) {
    if (p) {
        (void)HeapFree(GetProcessHeap(), 0u, p);
    }
}

static void* k_wh_realloc(void* p, size_t sz) {
    if (!p) {
        return HeapAlloc(GetProcessHeap(), 0u, sz ? sz : 1u);
    }
    return HeapReAlloc(GetProcessHeap(), 0u, p, sz ? sz : 1u);
}

static void k_wh_zero(void* dst, size_t len) {
    uint8_t* p = (uint8_t*)dst;
    size_t i;
    for (i = 0u; i < len; ++i) {
        p[i] = 0u;
    }
}

static void k_wh_copy(void* dst, const void* src, size_t len) {
    uint8_t* d = (uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    size_t i;
    for (i = 0u; i < len; ++i) {
        d[i] = s[i];
    }
}

static uint8_t k_wh_tolower_a(uint8_t c) {
    return (c >= (uint8_t)'A' && c <= (uint8_t)'Z') ? (uint8_t)(c + 32u) : c;
}

static int k_wh_streq_a(const char* a, const char* b) {
    size_t i = 0u;
    if (!a || !b) {
        return 0;
    }
    while (a[i] != '\0' && b[i] != '\0') {
        if (a[i] != b[i]) {
            return 0;
        }
        i++;
    }
    return a[i] == b[i];
}

static int k_wh_streq_ci_a(const char* a, const char* b) {
    size_t i = 0u;
    if (!a || !b) {
        return 0;
    }
    while (a[i] != '\0' && b[i] != '\0') {
        if (k_wh_tolower_a((uint8_t)a[i]) != k_wh_tolower_a((uint8_t)b[i])) {
            return 0;
        }
        i++;
    }
    return a[i] == b[i];
}

static void k_wh_append_str(char* dst, size_t cap, size_t* pos, const char* s) {
    size_t i = 0u;
    while (s[i] != '\0' && *pos + 1u < cap) {
        dst[(*pos)++] = s[i++];
    }
    if (*pos < cap) {
        dst[*pos] = '\0';
    }
}

static void k_wh_append_u64(char* dst, size_t cap, size_t* pos, uint64_t v) {
    char tmp[24];
    size_t n = 0u;
    if (v == 0u) {
        k_wh_append_str(dst, cap, pos, "0");
        return;
    }
    while (v > 0u && n < sizeof(tmp)) {
        tmp[n++] = (char)('0' + (v % 10u));
        v /= 10u;
    }
    while (n > 0u && *pos + 1u < cap) {
        dst[(*pos)++] = tmp[--n];
    }
    if (*pos < cap) {
        dst[*pos] = '\0';
    }
}

static int k_wh_trace_enabled(void) {
    int32_t v = __atomic_load_n(&g_wh_trace_cached, __ATOMIC_ACQUIRE);
    if (v < 0) {
        char buf[16];
        uint32_t n = GetEnvironmentVariableA("KRAIT_GDK_TRACE", buf, (uint32_t)sizeof(buf));
        v = (n > 0u && buf[0] == '1') ? 1 : 0;
        __atomic_store_n(&g_wh_trace_cached, v, __ATOMIC_RELEASE);
    }
    return v != 0;
}

static void k_wh_log_decomp(const char* kind, uint64_t src_len, uint64_t dst_len, int fallback) {
    char msg[160];
    size_t pos = 0u;
    if (!k_wh_trace_enabled()) {
        return;
    }
    msg[0] = '\0';
    if (fallback) {
        k_wh_append_str(msg, sizeof(msg), &pos, "[krait:winhttp] decompress fallback raw ");
        k_wh_append_u64(msg, sizeof(msg), &pos, src_len);
        k_wh_append_str(msg, sizeof(msg), &pos, " bytes\n");
    } else {
        k_wh_append_str(msg, sizeof(msg), &pos, "[krait:winhttp] decompressed ");
        k_wh_append_str(msg, sizeof(msg), &pos, kind);
        k_wh_append_str(msg, sizeof(msg), &pos, " ");
        k_wh_append_u64(msg, sizeof(msg), &pos, src_len);
        k_wh_append_str(msg, sizeof(msg), &pos, " -> ");
        k_wh_append_u64(msg, sizeof(msg), &pos, dst_len);
        k_wh_append_str(msg, sizeof(msg), &pos, " bytes\n");
    }
    OutputDebugStringA(msg);
}

static void k_wh_ensure_cs(void) {
    int32_t state = __atomic_load_n(&g_wh_cs_ready, __ATOMIC_ACQUIRE);
    if (state == 2) {
        return;
    }
    while (state != 2) {
        int32_t expected = 0;
        if (__atomic_compare_exchange_n(&g_wh_cs_ready, &expected, 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
            InitializeCriticalSection(&g_wh_cs);
            __atomic_store_n(&g_wh_cs_ready, 2, __ATOMIC_RELEASE);
            return;
        }
        state = __atomic_load_n(&g_wh_cs_ready, __ATOMIC_ACQUIRE);
    }
}

static KWhSlot* k_wh_find_slot_locked(void* handle) {
    uint32_t i;
    if (!handle) {
        return 0;
    }
    for (i = 0u; i < K_WH_MAX_SLOTS; ++i) {
        if (g_wh_slots[i].in_use && g_wh_slots[i].handle == handle) {
            return &g_wh_slots[i];
        }
    }
    return 0;
}

static KWhSlot* k_wh_alloc_slot_locked(void* handle, uint8_t kind) {
    uint32_t i;
    KWhSlot* s = k_wh_find_slot_locked(handle);
    if (s) {
        k_wh_free(s->comp_buf);
        k_wh_free(s->chunk_buf);
        k_wh_free(s->plain_buf);
        k_wh_zero(s, sizeof(*s));
        s->handle = handle;
        s->in_use = 1u;
        s->kind = kind;
        return s;
    }
    for (i = 0u; i < K_WH_MAX_SLOTS; ++i) {
        if (!g_wh_slots[i].in_use) {
            k_wh_zero(&g_wh_slots[i], sizeof(g_wh_slots[i]));
            g_wh_slots[i].handle = handle;
            g_wh_slots[i].in_use = 1u;
            g_wh_slots[i].kind = kind;
            return &g_wh_slots[i];
        }
    }
    return 0;
}

static void k_wh_free_slot_locked(KWhSlot* s) {
    if (!s) {
        return;
    }
    k_wh_free(s->comp_buf);
    k_wh_free(s->chunk_buf);
    k_wh_free(s->plain_buf);
    k_wh_zero(s, sizeof(*s));
}

static int k_wh_append_comp(KWhSlot* s, const uint8_t* data, size_t len) {
    if (len == 0u) {
        return 1;
    }
    if (s->comp_len + len > K_WH_MAX_INFLATE_BYTES) {
        return 0;
    }
    if (s->comp_len + len > s->comp_cap) {
        size_t new_cap = (s->comp_cap == 0u) ? 16384u : s->comp_cap;
        uint8_t* nb;
        while (new_cap < s->comp_len + len) {
            if (new_cap > (K_WH_MAX_INFLATE_BYTES / 2u)) {
                new_cap = K_WH_MAX_INFLATE_BYTES;
                break;
            }
            new_cap *= 2u;
        }
        nb = (uint8_t*)k_wh_realloc(s->comp_buf, new_cap);
        if (!nb) {
            return 0;
        }
        s->comp_buf = nb;
        s->comp_cap = new_cap;
    }
    k_wh_copy(s->comp_buf + s->comp_len, data, len);
    s->comp_len += len;
    return 1;
}

static void k_wh_inflate_slot_locked(KWhSlot* s) {
    uint64_t cap;
    uint64_t out_len = 0u;
    uint8_t* out_buf = 0;
    int rc = 0;
    if (s->inflated) {
        return;
    }
    s->inflated = 1u;
    s->plain_pos = 0u;
    if (!s->comp_buf || s->comp_len == 0u) {
        s->plain_buf = 0;
        s->plain_len = 0u;
        return;
    }
    cap = (uint64_t)s->comp_len * 4u;
    if (cap < 4096u) {
        cap = 4096u;
    }
    if (s->encoding == 1u) {
        uint64_t isize = 0u;
        if (krait_gzip_expected_len(s->comp_buf, (uint64_t)s->comp_len, &isize) && isize > 0u &&
            isize <= K_WH_MAX_INFLATE_BYTES) {
            cap = isize;
        }
    }
    if (cap > K_WH_MAX_INFLATE_BYTES) {
        cap = K_WH_MAX_INFLATE_BYTES;
    }
    for (;;) {
        out_buf = (uint8_t*)k_wh_alloc(cap);
        if (!out_buf) {
            rc = 0;
            break;
        }
        if (s->encoding == 1u) {
            rc = krait_gzip_decompress(s->comp_buf, (uint64_t)s->comp_len, out_buf, cap, &out_len, k_wh_alloc,
                                       k_wh_free);
        } else if (s->encoding == 2u) {
            uint64_t zlen = 0u;
            if (krait_zlib_decompress(s->comp_buf, (uint64_t)s->comp_len, out_buf, cap, &zlen, k_wh_alloc, k_wh_free)) {
                out_len = zlen;
                rc = 1;
            } else {
                rc = krait_inflate_raw(s->comp_buf, (uint64_t)s->comp_len, out_buf, cap, &out_len, (uint64_t*)0,
                                       k_wh_alloc, k_wh_free);
            }
        }
        if (rc == -1 && cap < K_WH_MAX_INFLATE_BYTES) {
            k_wh_free(out_buf);
            out_buf = 0;
            cap = (cap > (K_WH_MAX_INFLATE_BYTES / 2u)) ? K_WH_MAX_INFLATE_BYTES : (cap * 2u);
            continue;
        }
        break;
    }
    if (rc == 1 && out_buf) {
        k_wh_log_decomp((s->encoding == 1u) ? "gzip" : "deflate", (uint64_t)s->comp_len, out_len, 0);
        s->plain_buf = out_buf;
        s->plain_len = (size_t)out_len;
        k_wh_free(s->comp_buf);
        s->comp_buf = 0;
        s->comp_len = 0u;
        s->comp_cap = 0u;
    } else {
        k_wh_free(out_buf);
        k_wh_log_decomp((s->encoding == 1u) ? "gzip" : "deflate", (uint64_t)s->comp_len, (uint64_t)s->comp_len, 1);
        s->plain_buf = s->comp_buf;
        s->plain_len = s->comp_len;
        s->comp_buf = 0;
        s->comp_len = 0u;
        s->comp_cap = 0u;
    }
}

static uint8_t k_wh_detect_encoding(void* req, uint32_t decomp_flags) {
    uint16_t enc_buf[64];
    uint32_t enc_bytes = (uint32_t)sizeof(enc_buf);
    int enc;
    if (decomp_flags == 0u || !g_wh_real_query_hdrs) {
        return 0u;
    }
    k_wh_zero(enc_buf, sizeof(enc_buf));
    if (!g_wh_real_query_hdrs(req, K_WH_QUERY_CONTENT_ENCODING, (const uint16_t*)0, enc_buf, &enc_bytes,
                              (uint32_t*)0)) {
        return 0u;
    }
    enc = krait_winhttp_parse_encoding_w(enc_buf);
    if (enc == 1 && (decomp_flags & K_WH_DECOMP_GZIP) != 0u) {
        return 1u;
    }
    if (enc == 2 && (decomp_flags & K_WH_DECOMP_DEFLATE) != 0u) {
        return 2u;
    }
    return 0u;
}

static void k_wh_drain_pending_ops(void* h_internet) {
    for (;;) {
        KWhStatusCb cb = 0;
        uintptr_t ctx = 0u;
        uint32_t status = 0u;
        uint32_t avail_val = 0u;
        void* read_buf = 0;
        uint32_t read_len = 0u;
        uint32_t cb_flags = 0u;
        int should_free = 0;

        EnterCriticalSection(&g_wh_cs);
        {
            KWhSlot* s = k_wh_find_slot_locked(h_internet);
            if (!s) {
                LeaveCriticalSection(&g_wh_cs);
                return;
            }
            if (s->pending_op == 0u) {
                s->in_dispatch = 0u;
                should_free = s->closing ? 1 : 0;
                if (should_free) {
                    k_wh_free_slot_locked(s);
                }
                LeaveCriticalSection(&g_wh_cs);
                return;
            }
            cb = s->user_cb;
            cb_flags = s->cb_flags;
            ctx = s->pending_ctx ? s->pending_ctx : s->last_context;
            if (s->pending_op == 1u) {
                size_t rem = (s->plain_pos < s->plain_len) ? (s->plain_len - s->plain_pos) : 0u;
                avail_val = (rem > 0xFFFFFFFFu) ? 0xFFFFFFFFu : (uint32_t)rem;
                status = K_WH_CB_DATA_AVAILABLE;
            } else if (s->pending_op == 2u) {
                size_t rem = (s->plain_pos < s->plain_len) ? (s->plain_len - s->plain_pos) : 0u;
                size_t n = ((size_t)s->pending_read_len < rem) ? (size_t)s->pending_read_len : rem;
                read_buf = s->pending_read_buf;
                if (read_buf && n > 0u) {
                    k_wh_copy(read_buf, s->plain_buf + s->plain_pos, n);
                    s->plain_pos += n;
                }
                read_len = (uint32_t)n;
                status = K_WH_CB_READ_COMPLETE;
            }
            s->pending_op = 0u;
        }
        LeaveCriticalSection(&g_wh_cs);

        if (cb && (cb_flags & status) != 0u) {
            if (status == K_WH_CB_DATA_AVAILABLE) {
                cb(h_internet, ctx, status, &avail_val, (uint32_t)sizeof(avail_val));
            } else if (status == K_WH_CB_READ_COMPLETE) {
                cb(h_internet, ctx, status, read_buf, read_len);
            }
        }
    }
}

static void k_wh_schedule_op(void* h_internet, uint8_t op, void* read_buf, uint32_t read_len, uintptr_t ctx) {
    int run_loop = 0;
    EnterCriticalSection(&g_wh_cs);
    {
        KWhSlot* s = k_wh_find_slot_locked(h_internet);
        if (!s) {
            LeaveCriticalSection(&g_wh_cs);
            return;
        }
        s->pending_op = op;
        s->pending_read_buf = read_buf;
        s->pending_read_len = read_len;
        s->pending_ctx = ctx;
        if (!s->in_dispatch) {
            s->in_dispatch = 1u;
            run_loop = 1;
        }
    }
    LeaveCriticalSection(&g_wh_cs);
    if (run_loop) {
        k_wh_drain_pending_ops(h_internet);
    }
}

static void k_wh_status_cb(void* h_internet, uintptr_t context, uint32_t status, void* info, uint32_t info_len) {
    KWhStatusCb user_cb = 0;
    uint32_t user_flags = 0u;
    int forward = 0;
    int is_draining = 0;
    int ready_to_inflate = 0;
    uint8_t* read_dst = 0;
    uint32_t read_want = 0u;
    int kick_next_avail = 0;

    k_wh_ensure_cs();
    EnterCriticalSection(&g_wh_cs);
    {
        KWhSlot* s = k_wh_find_slot_locked(h_internet);
        if (s) {
            user_cb = s->user_cb;
            user_flags = s->cb_flags;
            if (context != 0u) {
                s->last_context = context;
            }
            if (status == K_WH_CB_HEADERS_AVAILABLE && s->kind == 3u && s->decomp_flags != 0u) {
                LeaveCriticalSection(&g_wh_cs);
                {
                    uint8_t enc = k_wh_detect_encoding(h_internet, s->decomp_flags);
                    EnterCriticalSection(&g_wh_cs);
                    s = k_wh_find_slot_locked(h_internet);
                    if (s) {
                        s->encoding = enc;
                    }
                }
            }
            if (s && s->draining && s->encoding != 0u && !s->inflated) {
                is_draining = 1;
                if (status == K_WH_CB_DATA_AVAILABLE && info && info_len >= 4u) {
                    uint32_t avail = *(const uint32_t*)info;
                    if (avail == 0u) {
                        k_wh_inflate_slot_locked(s);
                        s->draining = 0u;
                        ready_to_inflate = 1;
                    } else {
                        size_t want = (avail > K_WH_CHUNK_CAP) ? K_WH_CHUNK_CAP : (size_t)avail;
                        if (!s->chunk_buf || s->chunk_cap < want) {
                            uint8_t* nb = (uint8_t*)k_wh_realloc(s->chunk_buf, want);
                            if (nb) {
                                s->chunk_buf = nb;
                                s->chunk_cap = want;
                            }
                        }
                        if (s->chunk_buf) {
                            read_dst = s->chunk_buf;
                            read_want = (uint32_t)((want < s->chunk_cap) ? want : s->chunk_cap);
                        } else {
                            k_wh_inflate_slot_locked(s);
                            s->draining = 0u;
                            ready_to_inflate = 1;
                        }
                    }
                } else if (status == K_WH_CB_READ_COMPLETE) {
                    if (info && info_len > 0u) {
                        if (!k_wh_append_comp(s, (const uint8_t*)info, (size_t)info_len)) {
                            k_wh_inflate_slot_locked(s);
                            s->draining = 0u;
                            ready_to_inflate = 1;
                        } else {
                            kick_next_avail = 1;
                        }
                    } else {
                        k_wh_inflate_slot_locked(s);
                        s->draining = 0u;
                        ready_to_inflate = 1;
                    }
                }
            }
            if (status == K_WH_CB_HANDLE_CLOSING && s) {
                s->closing = 1u;
                if (!s->in_dispatch) {
                    forward = (user_cb && (user_flags & status) != 0u) ? 1 : 0;
                    k_wh_free_slot_locked(s);
                    LeaveCriticalSection(&g_wh_cs);
                    if (forward) {
                        user_cb(h_internet, context, status, info, info_len);
                    }
                    return;
                }
            }
            if (!is_draining) {
                forward = (user_cb && (user_flags & status) != 0u) ? 1 : 0;
            }
        }
    }
    LeaveCriticalSection(&g_wh_cs);

    if (read_dst && read_want > 0u) {
        if (!g_wh_real_read_data(h_internet, read_dst, read_want, (uint32_t*)0)) {
            EnterCriticalSection(&g_wh_cs);
            {
                KWhSlot* s = k_wh_find_slot_locked(h_internet);
                if (s) {
                    k_wh_inflate_slot_locked(s);
                    s->draining = 0u;
                }
            }
            LeaveCriticalSection(&g_wh_cs);
            k_wh_schedule_op(h_internet, 1u, 0, 0u, context);
        }
        return;
    }
    if (kick_next_avail) {
        if (!g_wh_real_query_avail(h_internet, (uint32_t*)0)) {
            EnterCriticalSection(&g_wh_cs);
            {
                KWhSlot* s = k_wh_find_slot_locked(h_internet);
                if (s) {
                    k_wh_inflate_slot_locked(s);
                    s->draining = 0u;
                }
            }
            LeaveCriticalSection(&g_wh_cs);
            k_wh_schedule_op(h_internet, 1u, 0, 0u, context);
        }
        return;
    }
    if (ready_to_inflate) {
        k_wh_schedule_op(h_internet, 1u, 0, 0u, context);
        return;
    }
    if (forward && user_cb) {
        user_cb(h_internet, context, status, info, info_len);
    }
}

static uint32_t k_wh_effective_cb_flags(uint32_t user_flags) {
    return user_flags | K_WH_CB_HEADERS_AVAILABLE | K_WH_CB_DATA_AVAILABLE | K_WH_CB_READ_COMPLETE |
           K_WH_CB_HANDLE_CLOSING;
}

static void* k_wh_hook_open(const uint16_t* agent, uint32_t access_type, const uint16_t* proxy,
                            const uint16_t* proxy_bypass, uint32_t flags) {
    void* h = g_wh_real_open(agent, access_type, proxy, proxy_bypass, flags);
    if (h) {
        k_wh_ensure_cs();
        EnterCriticalSection(&g_wh_cs);
        (void)k_wh_alloc_slot_locked(h, 1u);
        LeaveCriticalSection(&g_wh_cs);
    }
    return h;
}

static void* k_wh_hook_connect(void* session, const uint16_t* server, uint16_t port, uint32_t reserved) {
    void* h = g_wh_real_connect(session, server, port, reserved);
    if (h) {
        k_wh_ensure_cs();
        EnterCriticalSection(&g_wh_cs);
        {
            KWhSlot* parent = k_wh_find_slot_locked(session);
            uint32_t df = parent ? parent->decomp_flags : 0u;
            KWhStatusCb cb = parent ? parent->user_cb : 0;
            uint32_t cf = parent ? parent->cb_flags : 0u;
            KWhSlot* child = k_wh_alloc_slot_locked(h, 2u);
            if (child) {
                child->decomp_flags = df;
                child->user_cb = cb;
                child->cb_flags = cf;
            }
        }
        LeaveCriticalSection(&g_wh_cs);
    }
    return h;
}

static void* k_wh_hook_open_req(void* connect, const uint16_t* verb, const uint16_t* object_name,
                                const uint16_t* version, const uint16_t* referrer, const uint16_t* const* accept_types,
                                uint32_t flags) {
    void* h = g_wh_real_open_req(connect, verb, object_name, version, referrer, accept_types, flags);
    if (h) {
        k_wh_ensure_cs();
        EnterCriticalSection(&g_wh_cs);
        {
            KWhSlot* parent = k_wh_find_slot_locked(connect);
            uint32_t df = parent ? parent->decomp_flags : 0u;
            KWhStatusCb cb = parent ? parent->user_cb : 0;
            uint32_t cf = parent ? parent->cb_flags : 0u;
            KWhSlot* child = k_wh_alloc_slot_locked(h, 3u);
            if (child) {
                child->decomp_flags = df;
                child->user_cb = cb;
                child->cb_flags = cf;
            }
        }
        LeaveCriticalSection(&g_wh_cs);
    }
    return h;
}

static int32_t k_wh_hook_set_option(void* handle, uint32_t option, void* buffer, uint32_t buf_len) {
    if (option == K_WH_OPTION_DECOMPRESSION) {
        if (!buffer || buf_len < 4u) {
            SetLastError(K_WH_ERR_INSUFFICIENT_BUFFER);
            return 0;
        }
        k_wh_ensure_cs();
        EnterCriticalSection(&g_wh_cs);
        {
            KWhSlot* s = k_wh_find_slot_locked(handle);
            if (!s) {
                s = k_wh_alloc_slot_locked(handle, 1u);
            }
            if (s) {
                s->decomp_flags = *(const uint32_t*)buffer;
            }
        }
        LeaveCriticalSection(&g_wh_cs);
        return 1;
    }
    return g_wh_real_set_opt(handle, option, buffer, buf_len);
}

static KWhStatusCb k_wh_hook_set_cb(void* handle, KWhStatusCb cb, uint32_t notif_flags, uintptr_t reserved) {
    KWhStatusCb prev_user = 0;
    KWhStatusCb real_prev;
    k_wh_ensure_cs();
    EnterCriticalSection(&g_wh_cs);
    {
        KWhSlot* s = k_wh_find_slot_locked(handle);
        if (!s) {
            s = k_wh_alloc_slot_locked(handle, 1u);
        }
        if (s) {
            prev_user = s->user_cb;
            s->user_cb = cb;
            s->cb_flags = notif_flags;
            s->cb_installed = cb ? 1u : 0u;
        }
    }
    LeaveCriticalSection(&g_wh_cs);
    if (!cb) {
        real_prev = g_wh_real_set_cb(handle, 0, notif_flags, reserved);
    } else {
        real_prev = g_wh_real_set_cb(handle, k_wh_status_cb, k_wh_effective_cb_flags(notif_flags), reserved);
    }
    return prev_user ? prev_user : ((real_prev == k_wh_status_cb) ? 0 : real_prev);
}

static int32_t k_wh_hook_send_req(void* req, const uint16_t* headers, uint32_t headers_len, void* opt_data,
                                  uint32_t opt_len, uint32_t total_len, uintptr_t context) {
    int install_cb = 0;
    uint32_t eff_flags = 0u;
    k_wh_ensure_cs();
    EnterCriticalSection(&g_wh_cs);
    {
        KWhSlot* s = k_wh_find_slot_locked(req);
        if (s) {
            s->last_context = context;
            s->encoding = 0u;
            s->inflated = 0u;
            s->draining = 0u;
            s->comp_len = 0u;
            s->plain_len = 0u;
            s->plain_pos = 0u;
            if (s->decomp_flags != 0u && s->user_cb && !s->cb_installed) {
                s->cb_installed = 1u;
                install_cb = 1;
                eff_flags = k_wh_effective_cb_flags(s->cb_flags);
            }
        }
    }
    LeaveCriticalSection(&g_wh_cs);
    if (install_cb) {
        (void)g_wh_real_set_cb(req, k_wh_status_cb, eff_flags, 0u);
    }
    return g_wh_real_send_req(req, headers, headers_len, opt_data, opt_len, total_len, context);
}

static int32_t k_wh_hook_recv_resp(void* req, void* reserved) {
    int32_t ok = g_wh_real_recv_resp(req, reserved);
    if (ok) {
        uint32_t df = 0u;
        k_wh_ensure_cs();
        EnterCriticalSection(&g_wh_cs);
        {
            KWhSlot* s = k_wh_find_slot_locked(req);
            if (s) {
                df = s->decomp_flags;
            }
        }
        LeaveCriticalSection(&g_wh_cs);
        if (df != 0u) {
            uint8_t enc = k_wh_detect_encoding(req, df);
            EnterCriticalSection(&g_wh_cs);
            {
                KWhSlot* s = k_wh_find_slot_locked(req);
                if (s) {
                    s->encoding = enc;
                }
            }
            LeaveCriticalSection(&g_wh_cs);
        }
    }
    return ok;
}

static int32_t k_wh_hook_query_hdrs(void* req, uint32_t info_level, const uint16_t* name, void* buf, uint32_t* buf_len,
                                    uint32_t* index) {
    uint8_t enc = 0u;
    uint32_t query = info_level & 0xFFFFu;
    k_wh_ensure_cs();
    EnterCriticalSection(&g_wh_cs);
    {
        KWhSlot* s = k_wh_find_slot_locked(req);
        if (s) {
            enc = s->encoding;
        }
    }
    LeaveCriticalSection(&g_wh_cs);
    if (enc != 0u) {
        if (query == K_WH_QUERY_CONTENT_ENCODING || query == K_WH_QUERY_CONTENT_LENGTH) {
            SetLastError(K_WH_ERR_HEADER_NOT_FOUND);
            return 0;
        }
        if ((query == K_WH_QUERY_RAW_HEADERS || query == K_WH_QUERY_RAW_HEADERS_CRLF) &&
            (info_level & K_WH_QUERY_FLAG_NUMBER) == 0u) {
            int32_t ok = g_wh_real_query_hdrs(req, info_level, name, buf, buf_len, index);
            if (ok && buf && buf_len && *buf_len >= 2u) {
                size_t src_chars = (size_t)(*buf_len / 2u);
                size_t cap_chars = src_chars + 4u;
                uint16_t* tmp = (uint16_t*)k_wh_alloc((uint64_t)(cap_chars * 2u));
                if (tmp) {
                    size_t stripped = krait_winhttp_strip_headers_w((const uint16_t*)buf, src_chars, tmp, cap_chars,
                                                                    (query == K_WH_QUERY_RAW_HEADERS_CRLF));
                    if (stripped != (size_t)-1) {
                        uint32_t out_bytes = (uint32_t)(stripped * 2u);
                        if (out_bytes + 2u <= *buf_len ||
                            (query == K_WH_QUERY_RAW_HEADERS_CRLF && out_bytes <= *buf_len)) {
                            k_wh_copy(buf, tmp, (size_t)(stripped + 1u) * 2u);
                            *buf_len = out_bytes;
                        } else {
                            *buf_len = (uint32_t)((stripped + 1u) * 2u);
                            k_wh_free(tmp);
                            SetLastError(K_WH_ERR_INSUFFICIENT_BUFFER);
                            return 0;
                        }
                    }
                    k_wh_free(tmp);
                }
            }
            return ok;
        }
    }
    return g_wh_real_query_hdrs(req, info_level, name, buf, buf_len, index);
}

static int k_wh_sync_drain_and_inflate(void* req) {
    uint8_t chunk[8192];
    for (;;) {
        uint32_t avail = 0u;
        uint32_t got = 0u;
        if (!g_wh_real_query_avail(req, &avail)) {
            return 0;
        }
        if (avail == 0u) {
            break;
        }
        {
            uint32_t want = (avail > (uint32_t)sizeof(chunk)) ? (uint32_t)sizeof(chunk) : avail;
            if (!g_wh_real_read_data(req, chunk, want, &got)) {
                return 0;
            }
            if (got == 0u) {
                break;
            }
            EnterCriticalSection(&g_wh_cs);
            {
                KWhSlot* s = k_wh_find_slot_locked(req);
                if (!s || !k_wh_append_comp(s, chunk, (size_t)got)) {
                    LeaveCriticalSection(&g_wh_cs);
                    return 0;
                }
            }
            LeaveCriticalSection(&g_wh_cs);
        }
    }
    EnterCriticalSection(&g_wh_cs);
    {
        KWhSlot* s = k_wh_find_slot_locked(req);
        if (s) {
            k_wh_inflate_slot_locked(s);
        }
    }
    LeaveCriticalSection(&g_wh_cs);
    return 1;
}

static int32_t k_wh_hook_query_avail(void* req, uint32_t* bytes_avail) {
    uint8_t enc = 0u;
    uint8_t inflated = 0u;
    uint8_t has_cb = 0u;
    uintptr_t ctx = 0u;
    k_wh_ensure_cs();
    EnterCriticalSection(&g_wh_cs);
    {
        KWhSlot* s = k_wh_find_slot_locked(req);
        if (s) {
            enc = s->encoding;
            inflated = s->inflated;
            has_cb = s->user_cb ? 1u : 0u;
            ctx = s->last_context;
            if (enc != 0u && !inflated && !bytes_avail && has_cb) {
                s->draining = 1u;
            }
        }
    }
    LeaveCriticalSection(&g_wh_cs);
    if (enc == 0u) {
        return g_wh_real_query_avail(req, bytes_avail);
    }
    if (!bytes_avail && has_cb) {
        if (!inflated) {
            return g_wh_real_query_avail(req, 0);
        }
        k_wh_schedule_op(req, 1u, 0, 0u, ctx);
        return 1;
    }
    if (!inflated) {
        if (!k_wh_sync_drain_and_inflate(req)) {
            return 0;
        }
    }
    if (bytes_avail) {
        EnterCriticalSection(&g_wh_cs);
        {
            KWhSlot* s = k_wh_find_slot_locked(req);
            size_t rem = (s && s->plain_pos < s->plain_len) ? (s->plain_len - s->plain_pos) : 0u;
            *bytes_avail = (rem > 0xFFFFFFFFu) ? 0xFFFFFFFFu : (uint32_t)rem;
        }
        LeaveCriticalSection(&g_wh_cs);
    }
    return 1;
}

static int32_t k_wh_hook_read_data(void* req, void* buf, uint32_t to_read, uint32_t* bytes_read) {
    uint8_t enc = 0u;
    uint8_t inflated = 0u;
    uint8_t has_cb = 0u;
    uintptr_t ctx = 0u;
    k_wh_ensure_cs();
    EnterCriticalSection(&g_wh_cs);
    {
        KWhSlot* s = k_wh_find_slot_locked(req);
        if (s) {
            enc = s->encoding;
            inflated = s->inflated;
            has_cb = s->user_cb ? 1u : 0u;
            ctx = s->last_context;
        }
    }
    LeaveCriticalSection(&g_wh_cs);
    if (enc == 0u) {
        return g_wh_real_read_data(req, buf, to_read, bytes_read);
    }
    if (!bytes_read && has_cb && inflated) {
        k_wh_schedule_op(req, 2u, buf, to_read, ctx);
        return 1;
    }
    if (!inflated) {
        if (!k_wh_sync_drain_and_inflate(req)) {
            return 0;
        }
    }
    EnterCriticalSection(&g_wh_cs);
    {
        KWhSlot* s = k_wh_find_slot_locked(req);
        size_t rem = (s && s->plain_pos < s->plain_len) ? (s->plain_len - s->plain_pos) : 0u;
        size_t n = ((size_t)to_read < rem) ? (size_t)to_read : rem;
        if (buf && n > 0u) {
            k_wh_copy(buf, s->plain_buf + s->plain_pos, n);
            s->plain_pos += n;
        }
        if (bytes_read) {
            *bytes_read = (uint32_t)n;
        }
    }
    LeaveCriticalSection(&g_wh_cs);
    return 1;
}

static int32_t k_wh_hook_close(void* handle) {
    int has_cb = 0;
    k_wh_ensure_cs();
    EnterCriticalSection(&g_wh_cs);
    {
        KWhSlot* s = k_wh_find_slot_locked(handle);
        if (s) {
            has_cb = (s->cb_installed && s->user_cb) ? 1 : 0;
            if (has_cb) {
                s->closing = 1u;
            } else {
                k_wh_free_slot_locked(s);
            }
        }
    }
    LeaveCriticalSection(&g_wh_cs);
    return g_wh_real_close(handle);
}

/* ---- PE32+ IAT / delay-import patching ---- */

typedef struct KWhHookEntry {
    const char* name;
    void* hook_fn;
} KWhHookEntry;

static uint16_t k_wh_rd_u16(const uint8_t* p) {
    return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
}

static uint32_t k_wh_rd_u32(const uint8_t* p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static uint64_t k_wh_rd_u64(const uint8_t* p) {
    return (uint64_t)k_wh_rd_u32(p) | ((uint64_t)k_wh_rd_u32(p + 4u) << 32);
}

static void k_wh_patch_thunk_pair(uint8_t* base, uint32_t int_rva, uint32_t iat_rva, const KWhHookEntry* hooks,
                                  size_t hook_count, uint32_t* patched_out) {
    size_t idx = 0u;
    if (int_rva == 0u || iat_rva == 0u) {
        return;
    }
    for (;;) {
        uint64_t orig = k_wh_rd_u64(base + int_rva + idx * 8u);
        void** slot = (void**)(base + iat_rva + idx * 8u);
        if (orig == 0u) {
            break;
        }
        if ((orig & (1ULL << 63)) == 0u) {
            const char* name = (const char*)(base + (uint32_t)orig + 2u);
            size_t h;
            for (h = 0u; h < hook_count; ++h) {
                if (k_wh_streq_a(name, hooks[h].name)) {
                    uint32_t old_prot = 0u;
                    if (*slot != hooks[h].hook_fn &&
                        VirtualProtect(slot, sizeof(void*), K_WH_PAGE_READWRITE, &old_prot)) {
                        *slot = hooks[h].hook_fn;
                        (void)VirtualProtect(slot, sizeof(void*), old_prot, &old_prot);
                        (*patched_out)++;
                    }
                    break;
                }
            }
        }
        idx++;
    }
}

static uint32_t k_wh_patch_module(void* mod_base, const KWhHookEntry* hooks, size_t hook_count) {
    uint8_t* base = (uint8_t*)mod_base;
    uint32_t pe_off;
    const uint8_t* opt;
    uint32_t imp_rva;
    uint32_t imp_sz;
    uint32_t dly_rva;
    uint32_t dly_sz;
    uint32_t patched = 0u;
    if (!base) {
        return 0u;
    }
    if (k_wh_rd_u16(base) != 0x5A4Du) {
        return 0u;
    }
    pe_off = k_wh_rd_u32(base + 0x3Cu);
    if (k_wh_rd_u32(base + pe_off) != 0x00004550u) {
        return 0u;
    }
    opt = base + pe_off + 0x18u;
    if (k_wh_rd_u16(opt) != 0x020Bu) {
        return 0u;
    }
    imp_rva = k_wh_rd_u32(opt + 112u + 8u);
    imp_sz = k_wh_rd_u32(opt + 112u + 12u);
    if (imp_rva != 0u && imp_sz >= 20u) {
        size_t off = 0u;
        while (off + 20u <= (size_t)imp_sz) {
            const uint8_t* desc = base + imp_rva + off;
            uint32_t name_rva = k_wh_rd_u32(desc + 12u);
            uint32_t orig_thunk = k_wh_rd_u32(desc + 0u);
            uint32_t first_thunk = k_wh_rd_u32(desc + 16u);
            if (name_rva == 0u && first_thunk == 0u) {
                break;
            }
            if (name_rva != 0u && k_wh_streq_ci_a((const char*)(base + name_rva), "winhttp.dll")) {
                k_wh_patch_thunk_pair(base, orig_thunk, first_thunk, hooks, hook_count, &patched);
            }
            off += 20u;
        }
    }
    dly_rva = k_wh_rd_u32(opt + 112u + 13u * 8u);
    dly_sz = k_wh_rd_u32(opt + 112u + 13u * 8u + 4u);
    if (dly_rva != 0u && dly_sz >= 32u) {
        size_t off = 0u;
        while (off + 32u <= (size_t)dly_sz) {
            const uint8_t* desc = base + dly_rva + off;
            uint32_t attrs = k_wh_rd_u32(desc + 0u);
            uint32_t name_rva = k_wh_rd_u32(desc + 4u);
            uint32_t iat_rva = k_wh_rd_u32(desc + 12u);
            uint32_t int_rva = k_wh_rd_u32(desc + 16u);
            if (name_rva == 0u) {
                break;
            }
            if ((attrs & 1u) != 0u && k_wh_streq_ci_a((const char*)(base + name_rva), "winhttp.dll")) {
                k_wh_patch_thunk_pair(base, int_rva, iat_rva, hooks, hook_count, &patched);
            }
            off += 32u;
        }
    }
    return patched;
}

static void krait_winhttp_decompress_install(void) {
    static const char* const kModules[] = {
        0,
        "libHttpClient.GDK.dll",
        "libHttpClient.dll",
        "libHttpClient.141.GDK.C.dll",
        "libHttpClient.142.GDK.C.dll",
        "libHttpClient.143.GDK.C.dll",
        "GameChat2.dll",
    };
    char env_buf[16];
    uint32_t env_len;
    void* winhttp_mod;
    size_t i;
    KWhHookEntry hooks[11];

    env_len = GetEnvironmentVariableA("KRAIT_NO_WINHTTP_DECOMPRESS", env_buf, (uint32_t)sizeof(env_buf));
    if (env_len > 0u && env_buf[0] == '1') {
        return;
    }
    k_wh_ensure_cs();
    if (!g_wh_real_open) {
        winhttp_mod = GetModuleHandleA("winhttp.dll");
        if (!winhttp_mod) {
            winhttp_mod = LoadLibraryA("winhttp.dll");
        }
        if (!winhttp_mod) {
            return;
        }
        g_wh_real_open = (KWhOpenFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpOpen");
        g_wh_real_connect = (KWhConnectFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpConnect");
        g_wh_real_open_req = (KWhOpenRequestFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpOpenRequest");
        g_wh_real_set_opt = (KWhSetOptionFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpSetOption");
        g_wh_real_set_cb = (KWhSetStatusCbFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpSetStatusCallback");
        g_wh_real_send_req = (KWhSendRequestFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpSendRequest");
        g_wh_real_recv_resp = (KWhReceiveRespFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpReceiveResponse");
        g_wh_real_query_hdrs = (KWhQueryHeadersFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpQueryHeaders");
        g_wh_real_query_avail =
            (KWhQueryDataAvailFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpQueryDataAvailable");
        g_wh_real_read_data = (KWhReadDataFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpReadData");
        g_wh_real_close = (KWhCloseHandleFn)(uintptr_t)GetProcAddress(winhttp_mod, "WinHttpCloseHandle");
        if (!g_wh_real_open || !g_wh_real_connect || !g_wh_real_open_req || !g_wh_real_set_opt || !g_wh_real_set_cb ||
            !g_wh_real_send_req || !g_wh_real_recv_resp || !g_wh_real_query_hdrs || !g_wh_real_query_avail ||
            !g_wh_real_read_data || !g_wh_real_close) {
            g_wh_real_open = 0;
            return;
        }
    }
    hooks[0].name = "WinHttpOpen";
    hooks[0].hook_fn = (void*)(uintptr_t)k_wh_hook_open;
    hooks[1].name = "WinHttpConnect";
    hooks[1].hook_fn = (void*)(uintptr_t)k_wh_hook_connect;
    hooks[2].name = "WinHttpOpenRequest";
    hooks[2].hook_fn = (void*)(uintptr_t)k_wh_hook_open_req;
    hooks[3].name = "WinHttpSetOption";
    hooks[3].hook_fn = (void*)(uintptr_t)k_wh_hook_set_option;
    hooks[4].name = "WinHttpSetStatusCallback";
    hooks[4].hook_fn = (void*)(uintptr_t)k_wh_hook_set_cb;
    hooks[5].name = "WinHttpSendRequest";
    hooks[5].hook_fn = (void*)(uintptr_t)k_wh_hook_send_req;
    hooks[6].name = "WinHttpReceiveResponse";
    hooks[6].hook_fn = (void*)(uintptr_t)k_wh_hook_recv_resp;
    hooks[7].name = "WinHttpQueryHeaders";
    hooks[7].hook_fn = (void*)(uintptr_t)k_wh_hook_query_hdrs;
    hooks[8].name = "WinHttpQueryDataAvailable";
    hooks[8].hook_fn = (void*)(uintptr_t)k_wh_hook_query_avail;
    hooks[9].name = "WinHttpReadData";
    hooks[9].hook_fn = (void*)(uintptr_t)k_wh_hook_read_data;
    hooks[10].name = "WinHttpCloseHandle";
    hooks[10].hook_fn = (void*)(uintptr_t)k_wh_hook_close;

    EnterCriticalSection(&g_wh_cs);
    for (i = 0u; i < (sizeof(kModules) / sizeof(kModules[0])); ++i) {
        void* mod = GetModuleHandleA(kModules[i]);
        uint32_t j;
        int seen = 0;
        uint32_t n;
        if (!mod) {
            continue;
        }
        for (j = 0u; j < g_wh_patched_count; ++j) {
            if (g_wh_patched_mods[j] == mod) {
                seen = 1;
                break;
            }
        }
        if (seen) {
            continue;
        }
        if (g_wh_patched_count < K_WH_MAX_PATCHED_MODS) {
            g_wh_patched_mods[g_wh_patched_count++] = mod;
        }
        n = k_wh_patch_module(mod, hooks, sizeof(hooks) / sizeof(hooks[0]));
        if (n > 0u && k_wh_trace_enabled()) {
            char msg[128];
            size_t pos = 0u;
            msg[0] = '\0';
            k_wh_append_str(msg, sizeof(msg), &pos, "[krait:winhttp] patched ");
            k_wh_append_u64(msg, sizeof(msg), &pos, (uint64_t)n);
            k_wh_append_str(msg, sizeof(msg), &pos, " IAT slots in ");
            k_wh_append_str(msg, sizeof(msg), &pos, kModules[i] ? kModules[i] : "<exe>");
            k_wh_append_str(msg, sizeof(msg), &pos, "\n");
            OutputDebugStringA(msg);
        }
    }
    LeaveCriticalSection(&g_wh_cs);
}

#else

static inline void krait_winhttp_decompress_install(void) {}

#endif /* _WIN32 */

#endif /* KRAIT_WINHTTP_DECOMPRESS_PE_H */
