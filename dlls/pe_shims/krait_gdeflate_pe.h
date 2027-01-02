// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_GDEFLATE_PE_H
#define KRAIT_GDEFLATE_PE_H

#include <stdint.h>

/*
 * Freestanding C11 32-stream bit-interleaved GDeflate 1.0 (TileStream) codec
 * and RFC 1950 Zlib / RFC 1951 Inflate decompressor.
 * Zero libc/CRT dependencies; caller supplies memory allocator hooks.
 */

typedef void* (*KraitCodecAllocFn)(uint64_t bytes);
typedef void (*KraitCodecFreeFn)(void* ptr);

#define KRAIT_GD_ID 0x04u
#define KRAIT_GD_MAGIC 0xFBu
#define KRAIT_GD_TILE_SIZE 65536u
#define KRAIT_GD_TILE_SIZE_IDX_64K 1u
#define KRAIT_GD_NUM_STREAMS 32u
#define KRAIT_GD_MAX_CODE_BITS 15u
#define KRAIT_GD_MAX_CL_BITS 7u

static const uint8_t krait_gd_cl_order[19] = {
    16u, 17u, 18u, 0u, 8u, 7u, 9u, 6u, 10u, 5u, 11u, 4u, 12u, 3u, 13u, 2u, 14u, 1u, 15u,
};

static const uint32_t krait_gd_len_base[29] = {
    3u,  4u,  5u,  6u,  7u,  8u,  9u,  10u, 11u,  13u,  15u,  17u,  19u,  23u, 27u,
    31u, 35u, 43u, 51u, 59u, 67u, 83u, 99u, 115u, 131u, 163u, 195u, 227u, 3u,
};

static const uint8_t krait_gd_len_extra[29] = {
    0u, 0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u, 1u, 1u, 1u, 2u, 2u, 2u, 2u, 3u, 3u, 3u, 3u, 4u, 4u, 4u, 4u, 5u, 5u, 5u, 5u, 16u,
};

static const uint32_t krait_gd_dist_base[32] = {
    1u,   2u,   3u,   4u,   5u,    7u,    9u,    13u,   17u,   25u,   33u,   49u,    65u,    97u,    129u,   193u,
    257u, 385u, 513u, 769u, 1025u, 1537u, 2049u, 3073u, 4097u, 6145u, 8193u, 12289u, 16385u, 24577u, 32769u, 49153u,
};

static const uint8_t krait_gd_dist_extra[32] = {
    0u, 0u, 0u, 0u, 1u, 1u, 2u,  2u,  3u,  3u,  4u,  4u,  5u,  5u,  6u,  6u,
    7u, 7u, 8u, 8u, 9u, 9u, 10u, 10u, 11u, 11u, 12u, 12u, 13u, 13u, 14u, 14u,
};

static inline uint16_t krait_read_u16_le(const uint8_t* p) {
    return (uint16_t)p[0] | (uint16_t)((uint16_t)p[1] << 8);
}

static inline uint32_t krait_read_u32_le(const uint8_t* p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static inline void krait_write_u16_le(uint8_t* p, uint16_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
}

static inline void krait_write_u32_le(uint8_t* p, uint32_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
    p[2] = (uint8_t)((v >> 16) & 0xFFu);
    p[3] = (uint8_t)((v >> 24) & 0xFFu);
}

static inline void krait_gd_zero(void* dst, uint64_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    uint64_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static inline uint32_t krait_gd_bit_reverse(uint32_t v, uint32_t len) {
    uint32_t r = 0u;
    uint32_t i;
    for (i = 0u; i < len; ++i) {
        r = (r << 1) | (v & 1u);
        v >>= 1;
    }
    return r;
}

typedef struct KraitHuffTable {
    uint32_t max_bits;
    uint16_t count[16];
    uint32_t first_code[16];
    uint16_t first_sym[16];
    uint16_t syms[288];
} KraitHuffTable;

static inline int krait_huff_build(KraitHuffTable* tbl, const uint8_t* lengths, uint32_t num_syms,
                                   uint32_t max_allowed_bits) {
    uint32_t b;
    uint32_t s;
    uint32_t code = 0u;
    uint32_t sym_off = 0u;
    int32_t left = 1;
    uint16_t fill[16];
    tbl->max_bits = 0u;
    for (b = 0u; b < 16u; ++b) {
        tbl->count[b] = 0u;
        tbl->first_code[b] = 0u;
        tbl->first_sym[b] = 0u;
        fill[b] = 0u;
    }
    for (s = 0u; s < num_syms; ++s) {
        uint32_t l = lengths[s];
        if (l > max_allowed_bits || l > 15u) {
            return 0;
        }
        if (l > 0u) {
            tbl->count[l]++;
            if (l > tbl->max_bits) {
                tbl->max_bits = l;
            }
        }
    }
    for (b = 1u; b <= 15u; ++b) {
        left = (left << 1) - (int32_t)tbl->count[b];
        if (left < 0) {
            return 0;
        }
        code = (code + (uint32_t)tbl->count[b - 1u]) << 1;
        tbl->first_code[b] = code;
        tbl->first_sym[b] = (uint16_t)sym_off;
        fill[b] = (uint16_t)sym_off;
        sym_off += (uint32_t)tbl->count[b];
    }
    if (sym_off > 288u) {
        return 0;
    }
    for (s = 0u; s < num_syms; ++s) {
        uint32_t l = lengths[s];
        if (l > 0u) {
            tbl->syms[fill[l]++] = (uint16_t)s;
        }
    }
    return 1;
}

static inline int krait_huff_decode(const KraitHuffTable* tbl, uint64_t* bits, uint32_t* bit_count, uint16_t* out_sym) {
    uint32_t len;
    uint32_t code = 0u;
    uint64_t cur = *bits;
    if (tbl->max_bits == 0u) {
        return 0;
    }
    for (len = 1u; len <= tbl->max_bits; ++len) {
        uint32_t c;
        uint32_t base;
        if (*bit_count < len) {
            return 0;
        }
        code = (code << 1) | (uint32_t)(cur & 1u);
        cur >>= 1;
        c = tbl->count[len];
        base = tbl->first_code[len];
        if (c > 0u && code >= base && code < base + c) {
            *bits >>= len;
            *bit_count -= len;
            *out_sym = tbl->syms[tbl->first_sym[len] + (code - base)];
            return 1;
        }
    }
    return 0;
}

static inline void krait_fill_static_tables(KraitHuffTable* ll_tbl, KraitHuffTable* d_tbl) {
    uint8_t ll_lens[288];
    uint8_t d_lens[32];
    uint32_t i;
    for (i = 0u; i <= 143u; ++i) {
        ll_lens[i] = 8u;
    }
    for (i = 144u; i <= 255u; ++i) {
        ll_lens[i] = 9u;
    }
    for (i = 256u; i <= 279u; ++i) {
        ll_lens[i] = 7u;
    }
    for (i = 280u; i <= 287u; ++i) {
        ll_lens[i] = 8u;
    }
    for (i = 0u; i < 32u; ++i) {
        d_lens[i] = 5u;
    }
    krait_huff_build(ll_tbl, ll_lens, 288u, 15u);
    krait_huff_build(d_tbl, d_lens, 32u, 15u);
}

static inline int krait_gdeflate_parse_header(const uint8_t* src, uint64_t src_sz, uint32_t* out_num_tiles,
                                              uint64_t* out_uncompressed_len, uint64_t* out_data_offset) {
    uint32_t num_tiles;
    uint32_t flags;
    uint32_t tile_size_idx;
    uint32_t raw_last;
    uint32_t last_tile_size;
    uint64_t data_offset;
    if (!src || src_sz < 8u || src[0] != KRAIT_GD_ID || src[1] != KRAIT_GD_MAGIC) {
        return 0;
    }
    num_tiles = (uint32_t)krait_read_u16_le(src + 2u);
    flags = krait_read_u32_le(src + 4u);
    tile_size_idx = flags & 0x3u;
    raw_last = (flags >> 2) & 0x3FFFFu;
    if (tile_size_idx != KRAIT_GD_TILE_SIZE_IDX_64K || (flags >> 20) != 0u) {
        return 0;
    }
    if (num_tiles == 0u) {
        if (raw_last != 0u || src_sz != 8u) {
            return 0;
        }
        if (out_num_tiles) {
            *out_num_tiles = 0u;
        }
        if (out_uncompressed_len) {
            *out_uncompressed_len = 0u;
        }
        if (out_data_offset) {
            *out_data_offset = 8u;
        }
        return 1;
    }
    if (raw_last >= KRAIT_GD_TILE_SIZE) {
        return 0;
    }
    data_offset = 8u + (uint64_t)num_tiles * 4u;
    if (src_sz < data_offset) {
        return 0;
    }
    last_tile_size = (raw_last == 0u) ? KRAIT_GD_TILE_SIZE : raw_last;
    if (out_num_tiles) {
        *out_num_tiles = num_tiles;
    }
    if (out_uncompressed_len) {
        *out_uncompressed_len = (uint64_t)(num_tiles - 1u) * KRAIT_GD_TILE_SIZE + (uint64_t)last_tile_size;
    }
    if (out_data_offset) {
        *out_data_offset = data_offset;
    }
    return 1;
}

static inline uint64_t krait_gdeflate_expected_len(const uint8_t* src, uint64_t src_sz) {
    uint64_t len = 0u;
    if (!krait_gdeflate_parse_header(src, src_sz, (uint32_t*)0, &len, (uint64_t*)0)) {
        return 0u;
    }
    return len;
}

static inline uint64_t krait_gdeflate_compress_bound(uint64_t uncompressed_size) {
    uint64_t tiles;
    if (uncompressed_size == 0u) {
        return 8u;
    }
    if (uncompressed_size > UINT64_MAX - (KRAIT_GD_TILE_SIZE - 1u)) {
        return 0u;
    }
    tiles = (uncompressed_size + (KRAIT_GD_TILE_SIZE - 1u)) / KRAIT_GD_TILE_SIZE;
    if (tiles > 0xFFFFu) {
        return 0u;
    }
    return uncompressed_size + 8u + tiles * (4u + 256u);
}

typedef struct KraitGdReader {
    const uint8_t* data;
    uint64_t len;
    uint64_t word_pos;
    uint64_t bits[KRAIT_GD_NUM_STREAMS];
    uint32_t bit_count[KRAIT_GD_NUM_STREAMS];
} KraitGdReader;

static inline uint32_t krait_gd_read_word(KraitGdReader* rd) {
    uint64_t byte_off = rd->word_pos * 4u;
    uint8_t b[4] = {0u, 0u, 0u, 0u};
    uint64_t avail;
    uint64_t i;
    rd->word_pos++;
    if (byte_off >= rd->len) {
        return 0u;
    }
    avail = rd->len - byte_off;
    if (avail > 4u) {
        avail = 4u;
    }
    for (i = 0u; i < avail; ++i) {
        b[i] = rd->data[byte_off + i];
    }
    return krait_read_u32_le(b);
}

static inline void krait_gd_refill(KraitGdReader* rd) {
    uint32_t lane;
    for (lane = 0u; lane < KRAIT_GD_NUM_STREAMS; ++lane) {
        if (rd->bit_count[lane] < 32u) {
            uint32_t w = krait_gd_read_word(rd);
            rd->bits[lane] |= ((uint64_t)w) << rd->bit_count[lane];
            rd->bit_count[lane] += 32u;
        }
    }
}

static inline int krait_gd_take(KraitGdReader* rd, uint32_t lane, uint32_t n, uint32_t* out) {
    uint32_t mask;
    if (n == 0u) {
        *out = 0u;
        return 1;
    }
    if (rd->bit_count[lane] < n) {
        return 0;
    }
    mask = (n == 32u) ? 0xFFFFFFFFu : ((1u << n) - 1u);
    *out = ((uint32_t)rd->bits[lane]) & mask;
    rd->bits[lane] >>= n;
    rd->bit_count[lane] -= n;
    return 1;
}

typedef struct KraitGdScratch {
    KraitGdReader rd;
    KraitHuffTable static_ll;
    KraitHuffTable static_d;
    KraitHuffTable dyn_ll;
    KraitHuffTable dyn_d;
    KraitHuffTable cl_tbl;
    uint8_t code_lens[320];
    uint8_t op_kind[KRAIT_GD_NUM_STREAMS];
    uint8_t op_lane[KRAIT_GD_NUM_STREAMS];
    uint32_t op_val[KRAIT_GD_NUM_STREAMS];
    uint8_t next_kind[KRAIT_GD_NUM_STREAMS];
    uint8_t next_lane[KRAIT_GD_NUM_STREAMS];
    uint32_t next_val[KRAIT_GD_NUM_STREAMS];
} KraitGdScratch;

static inline int krait_gdeflate_decompress_tile_with_scratch(const uint8_t* tile, uint64_t tile_len, uint8_t* dst,
                                                              uint64_t dst_len, KraitGdScratch* sc) {
    uint64_t out_pos = 0u;
    uint32_t i;
    if (!tile || !sc || tile_len < 4u * KRAIT_GD_NUM_STREAMS) {
        return 0;
    }
    sc->rd.data = tile;
    sc->rd.len = tile_len;
    sc->rd.word_pos = 0u;
    for (i = 0u; i < KRAIT_GD_NUM_STREAMS; ++i) {
        sc->rd.bits[i] = 0u;
        sc->rd.bit_count[i] = 0u;
    }
    krait_fill_static_tables(&sc->static_ll, &sc->static_d);

    for (;;) {
        uint32_t hdr = 0u;
        uint32_t bfinal;
        uint32_t btype;
        krait_gd_refill(&sc->rd);
        if (!krait_gd_take(&sc->rd, 0u, 3u, &hdr)) {
            return 0;
        }
        bfinal = hdr & 1u;
        btype = (hdr >> 1) & 3u;
        if (btype == 3u) {
            return 0;
        }
        if (btype == 0u) {
            uint32_t blen = 0u;
            uint32_t rem;
            krait_gd_refill(&sc->rd);
            if (!krait_gd_take(&sc->rd, 0u, 16u, &blen)) {
                return 0;
            }
            if (out_pos + (uint64_t)blen > dst_len) {
                return 0;
            }
            rem = blen;
            while (rem > 0u) {
                uint32_t n = rem < KRAIT_GD_NUM_STREAMS ? rem : KRAIT_GD_NUM_STREAMS;
                uint32_t lane;
                krait_gd_refill(&sc->rd);
                for (lane = 0u; lane < n; ++lane) {
                    uint32_t byte_v = 0u;
                    if (!krait_gd_take(&sc->rd, lane, 8u, &byte_v)) {
                        return 0;
                    }
                    dst[out_pos++] = (uint8_t)byte_v;
                }
                rem -= n;
            }
        } else {
            const KraitHuffTable* ll_tbl = &sc->static_ll;
            const KraitHuffTable* d_tbl = &sc->static_d;
            uint8_t pending_dist[KRAIT_GD_NUM_STREAMS];
            uint32_t prev_count = 0u;
            int eob_seen = 0;

            if (btype == 2u) {
                uint32_t dh = 0u;
                uint32_t hlit;
                uint32_t hdist;
                uint32_t hclen;
                uint8_t cl_lens[19];
                uint32_t lane;
                uint32_t total_codes;
                uint32_t decoded = 0u;
                krait_gd_refill(&sc->rd);
                if (!krait_gd_take(&sc->rd, 0u, 14u, &dh)) {
                    return 0;
                }
                hlit = (dh & 31u) + 257u;
                hdist = ((dh >> 5) & 31u) + 1u;
                hclen = ((dh >> 10) & 15u) + 4u;
                if (hlit > 286u || hdist > 32u || hclen > 19u) {
                    return 0;
                }
                for (i = 0u; i < 19u; ++i) {
                    cl_lens[i] = 0u;
                }
                krait_gd_refill(&sc->rd);
                for (lane = 0u; lane < hclen; ++lane) {
                    uint32_t v = 0u;
                    if (!krait_gd_take(&sc->rd, lane, 3u, &v)) {
                        return 0;
                    }
                    cl_lens[krait_gd_cl_order[lane]] = (uint8_t)v;
                }
                if (!krait_huff_build(&sc->cl_tbl, cl_lens, 19u, KRAIT_GD_MAX_CL_BITS)) {
                    return 0;
                }
                total_codes = hlit + hdist;
                while (decoded < total_codes) {
                    uint32_t active = total_codes - decoded;
                    uint16_t syms[KRAIT_GD_NUM_STREAMS];
                    uint32_t extras[KRAIT_GD_NUM_STREAMS];
                    if (active > KRAIT_GD_NUM_STREAMS) {
                        active = KRAIT_GD_NUM_STREAMS;
                    }
                    krait_gd_refill(&sc->rd);
                    for (lane = 0u; lane < active; ++lane) {
                        uint16_t sym = 0u;
                        uint32_t ex = 0u;
                        if (!krait_huff_decode(&sc->cl_tbl, &sc->rd.bits[lane], &sc->rd.bit_count[lane], &sym)) {
                            return 0;
                        }
                        if (sym == 16u && !krait_gd_take(&sc->rd, lane, 2u, &ex)) {
                            return 0;
                        } else if (sym == 17u && !krait_gd_take(&sc->rd, lane, 3u, &ex)) {
                            return 0;
                        } else if (sym == 18u && !krait_gd_take(&sc->rd, lane, 7u, &ex)) {
                            return 0;
                        }
                        syms[lane] = sym;
                        extras[lane] = ex;
                    }
                    for (lane = 0u; lane < active; ++lane) {
                        uint16_t sym;
                        uint32_t ex;
                        if (decoded >= total_codes) {
                            break;
                        }
                        sym = syms[lane];
                        ex = extras[lane];
                        if (sym < 16u) {
                            sc->code_lens[decoded++] = (uint8_t)sym;
                        } else if (sym == 16u) {
                            uint32_t rep = 3u + ex;
                            uint8_t prev;
                            uint32_t r;
                            if (decoded == 0u || decoded + rep > total_codes) {
                                return 0;
                            }
                            prev = sc->code_lens[decoded - 1u];
                            for (r = 0u; r < rep; ++r) {
                                sc->code_lens[decoded++] = prev;
                            }
                        } else if (sym == 17u) {
                            uint32_t rep = 3u + ex;
                            uint32_t r;
                            if (decoded + rep > total_codes) {
                                return 0;
                            }
                            for (r = 0u; r < rep; ++r) {
                                sc->code_lens[decoded++] = 0u;
                            }
                        } else if (sym == 18u) {
                            uint32_t rep = 11u + ex;
                            uint32_t r;
                            if (decoded + rep > total_codes) {
                                return 0;
                            }
                            for (r = 0u; r < rep; ++r) {
                                sc->code_lens[decoded++] = 0u;
                            }
                        } else {
                            return 0;
                        }
                    }
                }
                if (!krait_huff_build(&sc->dyn_ll, sc->code_lens, hlit, KRAIT_GD_MAX_CODE_BITS) ||
                    !krait_huff_build(&sc->dyn_d, sc->code_lens + hlit, hdist, KRAIT_GD_MAX_CODE_BITS)) {
                    return 0;
                }
                ll_tbl = &sc->dyn_ll;
                d_tbl = &sc->dyn_d;
            }

            for (i = 0u; i < KRAIT_GD_NUM_STREAMS; ++i) {
                pending_dist[i] = 0u;
            }

            for (;;) {
                uint8_t next_pending[KRAIT_GD_NUM_STREAMS];
                uint32_t resolved_dist[KRAIT_GD_NUM_STREAMS];
                uint32_t curr_count = 0u;
                uint32_t lane;
                krait_gd_refill(&sc->rd);
                for (lane = 0u; lane < KRAIT_GD_NUM_STREAMS; ++lane) {
                    next_pending[lane] = 0u;
                    resolved_dist[lane] = 0u;
                    if (pending_dist[lane]) {
                        uint16_t dsym = 0u;
                        uint32_t dex = 0u;
                        if (!krait_huff_decode(d_tbl, &sc->rd.bits[lane], &sc->rd.bit_count[lane], &dsym) ||
                            dsym >= 32u || !krait_gd_take(&sc->rd, lane, krait_gd_dist_extra[dsym], &dex)) {
                            return 0;
                        }
                        resolved_dist[lane] = krait_gd_dist_base[dsym] + dex;
                    } else if (!eob_seen) {
                        uint16_t sym = 0u;
                        if (!krait_huff_decode(ll_tbl, &sc->rd.bits[lane], &sc->rd.bit_count[lane], &sym)) {
                            return 0;
                        }
                        if (sym < 256u) {
                            sc->next_kind[curr_count] = 1u;
                            sc->next_lane[curr_count] = (uint8_t)lane;
                            sc->next_val[curr_count] = (uint32_t)sym;
                            curr_count++;
                        } else if (sym == 256u) {
                            eob_seen = 1;
                        } else if (sym <= 285u) {
                            uint32_t li = (uint32_t)(sym - 257u);
                            uint32_t ex = 0u;
                            if (!krait_gd_take(&sc->rd, lane, krait_gd_len_extra[li], &ex)) {
                                return 0;
                            }
                            sc->next_kind[curr_count] = 2u;
                            sc->next_lane[curr_count] = (uint8_t)lane;
                            sc->next_val[curr_count] = krait_gd_len_base[li] + ex;
                            curr_count++;
                            next_pending[lane] = 1u;
                        } else {
                            return 0;
                        }
                    }
                }

                for (i = 0u; i < prev_count; ++i) {
                    if (sc->op_kind[i] == 1u) {
                        if (out_pos >= dst_len) {
                            return 0;
                        }
                        dst[out_pos++] = (uint8_t)sc->op_val[i];
                    } else if (sc->op_kind[i] == 2u) {
                        uint32_t mlen = sc->op_val[i];
                        uint32_t dist = resolved_dist[sc->op_lane[i]];
                        uint32_t r;
                        if (dist == 0u || (uint64_t)dist > out_pos || out_pos + (uint64_t)mlen > dst_len) {
                            return 0;
                        }
                        for (r = 0u; r < mlen; ++r) {
                            dst[out_pos] = dst[out_pos - dist];
                            out_pos++;
                        }
                    }
                }

                for (i = 0u; i < curr_count; ++i) {
                    sc->op_kind[i] = sc->next_kind[i];
                    sc->op_lane[i] = sc->next_lane[i];
                    sc->op_val[i] = sc->next_val[i];
                }
                prev_count = curr_count;
                for (i = 0u; i < KRAIT_GD_NUM_STREAMS; ++i) {
                    pending_dist[i] = next_pending[i];
                }

                if (eob_seen) {
                    int any_p = 0;
                    for (i = 0u; i < KRAIT_GD_NUM_STREAMS; ++i) {
                        if (pending_dist[i]) {
                            any_p = 1;
                            break;
                        }
                    }
                    if (any_p) {
                        krait_gd_refill(&sc->rd);
                        for (lane = 0u; lane < KRAIT_GD_NUM_STREAMS; ++lane) {
                            resolved_dist[lane] = 0u;
                            if (pending_dist[lane]) {
                                uint16_t dsym = 0u;
                                uint32_t dex = 0u;
                                if (!krait_huff_decode(d_tbl, &sc->rd.bits[lane], &sc->rd.bit_count[lane], &dsym) ||
                                    dsym >= 32u || !krait_gd_take(&sc->rd, lane, krait_gd_dist_extra[dsym], &dex)) {
                                    return 0;
                                }
                                resolved_dist[lane] = krait_gd_dist_base[dsym] + dex;
                            }
                        }
                    }
                    for (i = 0u; i < prev_count; ++i) {
                        if (sc->op_kind[i] == 1u) {
                            if (out_pos >= dst_len) {
                                return 0;
                            }
                            dst[out_pos++] = (uint8_t)sc->op_val[i];
                        } else if (sc->op_kind[i] == 2u) {
                            uint32_t mlen = sc->op_val[i];
                            uint32_t dist = resolved_dist[sc->op_lane[i]];
                            uint32_t r;
                            if (dist == 0u || (uint64_t)dist > out_pos || out_pos + (uint64_t)mlen > dst_len) {
                                return 0;
                            }
                            for (r = 0u; r < mlen; ++r) {
                                dst[out_pos] = dst[out_pos - dist];
                                out_pos++;
                            }
                        }
                    }
                    break;
                }
            }
        }
        if (bfinal) {
            break;
        }
    }
    return out_pos == dst_len;
}

static inline int krait_gdeflate_decompress(const uint8_t* src, uint64_t src_sz, uint8_t* dst, uint64_t dst_sz,
                                            uint64_t* out_sz, KraitCodecAllocFn alloc_fn, KraitCodecFreeFn free_fn) {
    uint32_t num_tiles = 0u;
    uint64_t uncomp_len = 0u;
    uint64_t data_off = 0u;
    uint64_t payload_len;
    uint32_t last_comp_sz;
    KraitGdScratch* sc;
    uint32_t t;
    if (!krait_gdeflate_parse_header(src, src_sz, &num_tiles, &uncomp_len, &data_off)) {
        return 0;
    }
    if (uncomp_len > dst_sz) {
        return 0;
    }
    if (num_tiles == 0u) {
        if (out_sz) {
            *out_sz = 0u;
        }
        return 1;
    }
    if (!dst || !alloc_fn || !free_fn) {
        return 0;
    }
    sc = (KraitGdScratch*)alloc_fn((uint64_t)sizeof(KraitGdScratch));
    if (!sc) {
        return 0;
    }
    payload_len = src_sz - data_off;
    last_comp_sz = krait_read_u32_le(src + 8u);
    for (t = 0u; t < num_tiles; ++t) {
        uint64_t start;
        uint64_t end;
        uint64_t out_off = (uint64_t)t * KRAIT_GD_TILE_SIZE;
        uint64_t tile_out_len = uncomp_len - out_off;
        if (tile_out_len > KRAIT_GD_TILE_SIZE) {
            tile_out_len = KRAIT_GD_TILE_SIZE;
        }
        if (num_tiles == 1u) {
            start = 0u;
            end = (uint64_t)last_comp_sz;
        } else {
            start = (t == 0u) ? 0u : (uint64_t)krait_read_u32_le(src + 8u + (uint64_t)t * 4u);
            if (t + 1u < num_tiles) {
                end = (uint64_t)krait_read_u32_le(src + 8u + (uint64_t)(t + 1u) * 4u);
            } else {
                end = start + (uint64_t)last_comp_sz;
            }
        }
        if (start > end || end > payload_len ||
            !krait_gdeflate_decompress_tile_with_scratch(src + data_off + start, end - start, dst + out_off,
                                                         tile_out_len, sc)) {
            free_fn(sc);
            return 0;
        }
    }
    free_fn(sc);
    if (out_sz) {
        *out_sz = uncomp_len;
    }
    return 1;
}

/* Freestanding 32-stream GDeflate stored-block encoder (100% wire-compatible with Rust CPU/GPU decoder). */
static inline int krait_gdeflate_compress(const uint8_t* src, uint64_t src_sz, uint8_t* dst, uint64_t dst_cap,
                                          uint64_t* out_sz, KraitCodecAllocFn alloc_fn, KraitCodecFreeFn free_fn) {
    uint64_t num_tiles;
    uint32_t rem;
    uint32_t flags;
    uint64_t data_off;
    uint64_t cur_off;
    uint32_t t;
    uint32_t* lane_words[KRAIT_GD_NUM_STREAMS];
    uint32_t lane_word_cnt[KRAIT_GD_NUM_STREAMS];
    uint32_t lane_word_cap[KRAIT_GD_NUM_STREAMS];
    uint32_t* round_bits;
    uint32_t round_cap;
    uint32_t num_rounds;
    uint32_t last_tile_comp = 0u;
    if (!dst || !out_sz) {
        return 0;
    }
    if (src_sz == 0u) {
        if (dst_cap < 8u) {
            return 0;
        }
        dst[0] = KRAIT_GD_ID;
        dst[1] = KRAIT_GD_MAGIC;
        krait_write_u16_le(dst + 2u, 0u);
        krait_write_u32_le(dst + 4u, KRAIT_GD_TILE_SIZE_IDX_64K);
        *out_sz = 8u;
        return 1;
    }
    if (!src || !alloc_fn || !free_fn) {
        return 0;
    }
    num_tiles = (src_sz + (KRAIT_GD_TILE_SIZE - 1u)) / KRAIT_GD_TILE_SIZE;
    if (num_tiles > 0xFFFFu) {
        return 0;
    }
    rem = (uint32_t)(src_sz % KRAIT_GD_TILE_SIZE);
    flags = KRAIT_GD_TILE_SIZE_IDX_64K | (rem << 2);
    data_off = 8u + num_tiles * 4u;
    if (dst_cap < data_off) {
        return 0;
    }
    dst[0] = KRAIT_GD_ID;
    dst[1] = KRAIT_GD_MAGIC;
    krait_write_u16_le(dst + 2u, (uint16_t)num_tiles);
    krait_write_u32_le(dst + 4u, flags);

    /* Per-lane worst case for a 64 KiB stored tile is ~520 words; allocate once across tiles. */
    round_cap = 2100u;
    round_bits = (uint32_t*)alloc_fn((uint64_t)round_cap * KRAIT_GD_NUM_STREAMS * sizeof(uint32_t));
    if (!round_bits) {
        return 0;
    }
    for (t = 0u; t < KRAIT_GD_NUM_STREAMS; ++t) {
        lane_word_cap[t] = 560u;
        lane_words[t] = (uint32_t*)alloc_fn((uint64_t)lane_word_cap[t] * sizeof(uint32_t));
        if (!lane_words[t]) {
            uint32_t k;
            for (k = 0u; k < t; ++k) {
                free_fn(lane_words[k]);
            }
            free_fn(round_bits);
            return 0;
        }
    }

    cur_off = 0u;
    for (t = 0u; t < (uint32_t)num_tiles; ++t) {
        uint64_t in_off = (uint64_t)t * KRAIT_GD_TILE_SIZE;
        uint64_t tile_in_len = src_sz - in_off;
        uint64_t lane_acc[KRAIT_GD_NUM_STREAMS];
        uint32_t lane_bits[KRAIT_GD_NUM_STREAMS];
        uint32_t word_cur[KRAIT_GD_NUM_STREAMS];
        uint32_t sim_bits[KRAIT_GD_NUM_STREAMS];
        uint64_t pos = 0u;
        uint64_t tile_start_off = cur_off;
        uint32_t r;
        uint32_t lane;
        if (tile_in_len > KRAIT_GD_TILE_SIZE) {
            tile_in_len = KRAIT_GD_TILE_SIZE;
        }
        if (t > 0u) {
            krait_write_u32_le(dst + 8u + (uint64_t)t * 4u, (uint32_t)cur_off);
        }
        num_rounds = 0u;
        for (lane = 0u; lane < KRAIT_GD_NUM_STREAMS; ++lane) {
            lane_acc[lane] = 0u;
            lane_bits[lane] = 0u;
            lane_word_cnt[lane] = 0u;
            word_cur[lane] = 0u;
            sim_bits[lane] = 0u;
        }

        while (pos < tile_in_len) {
            uint64_t chunk_len = tile_in_len - pos;
            uint32_t is_final;
            uint64_t cpos = 0u;
            uint32_t* rb0;
            uint32_t* rb1;
            if (chunk_len > 65535u) {
                chunk_len = 65535u;
            }
            is_final = ((pos + chunk_len) == tile_in_len) ? 1u : 0u;

            rb0 = round_bits + (uint64_t)num_rounds * KRAIT_GD_NUM_STREAMS;
            krait_gd_zero(rb0, KRAIT_GD_NUM_STREAMS * sizeof(uint32_t));
            lane_acc[0] |= ((uint64_t)is_final) << lane_bits[0];
            lane_bits[0] += 3u;
            rb0[0] = 3u;
            while (lane_bits[0] >= 32u) {
                lane_words[0][lane_word_cnt[0]++] = (uint32_t)lane_acc[0];
                lane_acc[0] >>= 32;
                lane_bits[0] -= 32u;
            }
            num_rounds++;

            rb1 = round_bits + (uint64_t)num_rounds * KRAIT_GD_NUM_STREAMS;
            krait_gd_zero(rb1, KRAIT_GD_NUM_STREAMS * sizeof(uint32_t));
            lane_acc[0] |= ((uint64_t)chunk_len) << lane_bits[0];
            lane_bits[0] += 16u;
            rb1[0] = 16u;
            while (lane_bits[0] >= 32u) {
                lane_words[0][lane_word_cnt[0]++] = (uint32_t)lane_acc[0];
                lane_acc[0] >>= 32;
                lane_bits[0] -= 32u;
            }
            num_rounds++;

            while (cpos < chunk_len) {
                uint32_t n =
                    (uint32_t)((chunk_len - cpos < KRAIT_GD_NUM_STREAMS) ? (chunk_len - cpos) : KRAIT_GD_NUM_STREAMS);
                uint32_t* rb = round_bits + (uint64_t)num_rounds * KRAIT_GD_NUM_STREAMS;
                krait_gd_zero(rb, KRAIT_GD_NUM_STREAMS * sizeof(uint32_t));
                for (lane = 0u; lane < n; ++lane) {
                    uint8_t byte_v = src[in_off + pos + cpos + lane];
                    lane_acc[lane] |= ((uint64_t)byte_v) << lane_bits[lane];
                    lane_bits[lane] += 8u;
                    rb[lane] = 8u;
                    while (lane_bits[lane] >= 32u) {
                        lane_words[lane][lane_word_cnt[lane]++] = (uint32_t)lane_acc[lane];
                        lane_acc[lane] >>= 32;
                        lane_bits[lane] -= 32u;
                    }
                }
                num_rounds++;
                cpos += n;
            }
            pos += chunk_len;
        }
        for (lane = 0u; lane < KRAIT_GD_NUM_STREAMS; ++lane) {
            if (lane_bits[lane] > 0u) {
                lane_words[lane][lane_word_cnt[lane]++] = (uint32_t)lane_acc[lane];
            }
        }
        for (r = 0u; r < num_rounds; ++r) {
            uint32_t* rb = round_bits + (uint64_t)r * KRAIT_GD_NUM_STREAMS;
            for (lane = 0u; lane < KRAIT_GD_NUM_STREAMS; ++lane) {
                if (sim_bits[lane] < 32u) {
                    uint32_t w = (word_cur[lane] < lane_word_cnt[lane]) ? lane_words[lane][word_cur[lane]] : 0u;
                    word_cur[lane]++;
                    if (data_off + cur_off + 4u > dst_cap) {
                        uint32_t k;
                        for (k = 0u; k < KRAIT_GD_NUM_STREAMS; ++k) {
                            free_fn(lane_words[k]);
                        }
                        free_fn(round_bits);
                        return 0;
                    }
                    krait_write_u32_le(dst + data_off + cur_off, w);
                    cur_off += 4u;
                    sim_bits[lane] += 32u;
                }
            }
            for (lane = 0u; lane < KRAIT_GD_NUM_STREAMS; ++lane) {
                sim_bits[lane] = (sim_bits[lane] > rb[lane]) ? (sim_bits[lane] - rb[lane]) : 0u;
            }
        }
        last_tile_comp = (uint32_t)(cur_off - tile_start_off);
    }

    krait_write_u32_le(dst + 8u, last_tile_comp);
    for (t = 0u; t < KRAIT_GD_NUM_STREAMS; ++t) {
        free_fn(lane_words[t]);
    }
    free_fn(round_bits);
    *out_sz = data_off + cur_off;
    return 1;
}

/* Freestanding RFC 1950 Zlib / RFC 1951 single-stream inflate. */
typedef struct KraitZlibReader {
    const uint8_t* data;
    uint64_t len;
    uint64_t pos;
    uint64_t bits;
    uint32_t bit_count;
} KraitZlibReader;

static inline void krait_zr_fill(KraitZlibReader* zr, uint32_t need) {
    while (zr->bit_count < need && zr->pos < zr->len) {
        zr->bits |= ((uint64_t)zr->data[zr->pos++]) << zr->bit_count;
        zr->bit_count += 8u;
    }
}

static inline int krait_zr_take(KraitZlibReader* zr, uint32_t n, uint32_t* out) {
    uint32_t mask;
    if (n == 0u) {
        *out = 0u;
        return 1;
    }
    krait_zr_fill(zr, n);
    if (zr->bit_count < n) {
        return 0;
    }
    mask = (n == 32u) ? 0xFFFFFFFFu : ((1u << n) - 1u);
    *out = ((uint32_t)zr->bits) & mask;
    zr->bits >>= n;
    zr->bit_count -= n;
    return 1;
}

static inline int krait_zr_huff(KraitZlibReader* zr, const KraitHuffTable* tbl, uint16_t* out_sym) {
    uint32_t len;
    uint32_t code = 0u;
    if (tbl->max_bits == 0u) {
        return 0;
    }
    for (len = 1u; len <= tbl->max_bits; ++len) {
        uint32_t c;
        uint32_t base;
        krait_zr_fill(zr, len);
        if (zr->bit_count < len) {
            return 0;
        }
        code = (code << 1) | (uint32_t)((zr->bits >> (len - 1u)) & 1u);
        c = tbl->count[len];
        base = tbl->first_code[len];
        if (c > 0u && code >= base && code < base + c) {
            zr->bits >>= len;
            zr->bit_count -= len;
            *out_sym = tbl->syms[tbl->first_sym[len] + (code - base)];
            return 1;
        }
    }
    return 0;
}

static inline uint32_t krait_adler32(const uint8_t* data, uint64_t len) {
    uint32_t s1 = 1u;
    uint32_t s2 = 0u;
    uint64_t i;
    for (i = 0u; i < len; ++i) {
        s1 += data[i];
        if (s1 >= 65521u) {
            s1 -= 65521u;
        }
        s2 += s1;
        if (s2 >= 65521u) {
            s2 -= 65521u;
        }
    }
    return (s2 << 16) | s1;
}

typedef struct KraitZlibScratch {
    KraitHuffTable static_ll;
    KraitHuffTable static_d;
    KraitHuffTable dyn_ll;
    KraitHuffTable dyn_d;
    KraitHuffTable cl_tbl;
    uint8_t code_lens[320];
} KraitZlibScratch;

/* Returns 1 on success, 0 on corrupt/invalid input, -1 if dst_sz is too small. */
static inline int krait_inflate_raw(const uint8_t* src, uint64_t src_sz, uint8_t* dst, uint64_t dst_sz,
                                    uint64_t* out_sz, uint64_t* in_consumed, KraitCodecAllocFn alloc_fn,
                                    KraitCodecFreeFn free_fn) {
    KraitZlibReader zr;
    KraitZlibScratch* sc;
    uint64_t out_pos = 0u;
    if (!src || !alloc_fn || !free_fn) {
        return 0;
    }
    sc = (KraitZlibScratch*)alloc_fn((uint64_t)sizeof(KraitZlibScratch));
    if (!sc) {
        return 0;
    }
    krait_fill_static_tables(&sc->static_ll, &sc->static_d);
    zr.data = src;
    zr.len = src_sz;
    zr.pos = 0u;
    zr.bits = 0u;
    zr.bit_count = 0u;

    for (;;) {
        uint32_t bfinal = 0u;
        uint32_t btype = 0u;
        if (!krait_zr_take(&zr, 1u, &bfinal) || !krait_zr_take(&zr, 2u, &btype) || btype == 3u) {
            free_fn(sc);
            return 0;
        }
        if (btype == 0u) {
            uint32_t drop = zr.bit_count & 7u;
            uint32_t len = 0u;
            uint32_t nlen = 0u;
            uint32_t i;
            if (drop > 0u) {
                uint32_t ign = 0u;
                krait_zr_take(&zr, drop, &ign);
            }
            if (!krait_zr_take(&zr, 16u, &len) || !krait_zr_take(&zr, 16u, &nlen) || ((len ^ 0xFFFFu) != nlen)) {
                free_fn(sc);
                return 0;
            }
            if (out_pos + len > dst_sz) {
                free_fn(sc);
                return -1;
            }
            for (i = 0u; i < len; ++i) {
                uint32_t b = 0u;
                if (!krait_zr_take(&zr, 8u, &b)) {
                    free_fn(sc);
                    return 0;
                }
                dst[out_pos++] = (uint8_t)b;
            }
        } else {
            const KraitHuffTable* ll_tbl = &sc->static_ll;
            const KraitHuffTable* d_tbl = &sc->static_d;
            if (btype == 2u) {
                uint32_t hlit = 0u;
                uint32_t hdist = 0u;
                uint32_t hclen = 0u;
                uint8_t cl_lens[19];
                uint32_t i;
                uint32_t total;
                uint32_t idx = 0u;
                if (!krait_zr_take(&zr, 5u, &hlit) || !krait_zr_take(&zr, 5u, &hdist) ||
                    !krait_zr_take(&zr, 4u, &hclen)) {
                    free_fn(sc);
                    return 0;
                }
                hlit += 257u;
                hdist += 1u;
                hclen += 4u;
                if (hlit > 286u || hdist > 30u || hclen > 19u) {
                    free_fn(sc);
                    return 0;
                }
                for (i = 0u; i < 19u; ++i) {
                    cl_lens[i] = 0u;
                }
                for (i = 0u; i < hclen; ++i) {
                    uint32_t v = 0u;
                    if (!krait_zr_take(&zr, 3u, &v)) {
                        free_fn(sc);
                        return 0;
                    }
                    cl_lens[krait_gd_cl_order[i]] = (uint8_t)v;
                }
                if (!krait_huff_build(&sc->cl_tbl, cl_lens, 19u, 7u)) {
                    free_fn(sc);
                    return 0;
                }
                total = hlit + hdist;
                while (idx < total) {
                    uint16_t sym = 0u;
                    if (!krait_zr_huff(&zr, &sc->cl_tbl, &sym)) {
                        free_fn(sc);
                        return 0;
                    }
                    if (sym < 16u) {
                        sc->code_lens[idx++] = (uint8_t)sym;
                    } else if (sym == 16u) {
                        uint32_t ex = 0u;
                        uint32_t rep;
                        uint8_t prev;
                        uint32_t r;
                        if (idx == 0u || !krait_zr_take(&zr, 2u, &ex)) {
                            free_fn(sc);
                            return 0;
                        }
                        rep = 3u + ex;
                        if (idx + rep > total) {
                            free_fn(sc);
                            return 0;
                        }
                        prev = sc->code_lens[idx - 1u];
                        for (r = 0u; r < rep; ++r) {
                            sc->code_lens[idx++] = prev;
                        }
                    } else if (sym == 17u) {
                        uint32_t ex = 0u;
                        uint32_t rep;
                        uint32_t r;
                        if (!krait_zr_take(&zr, 3u, &ex)) {
                            free_fn(sc);
                            return 0;
                        }
                        rep = 3u + ex;
                        if (idx + rep > total) {
                            free_fn(sc);
                            return 0;
                        }
                        for (r = 0u; r < rep; ++r) {
                            sc->code_lens[idx++] = 0u;
                        }
                    } else if (sym == 18u) {
                        uint32_t ex = 0u;
                        uint32_t rep;
                        uint32_t r;
                        if (!krait_zr_take(&zr, 7u, &ex)) {
                            free_fn(sc);
                            return 0;
                        }
                        rep = 11u + ex;
                        if (idx + rep > total) {
                            free_fn(sc);
                            return 0;
                        }
                        for (r = 0u; r < rep; ++r) {
                            sc->code_lens[idx++] = 0u;
                        }
                    } else {
                        free_fn(sc);
                        return 0;
                    }
                }
                if (!krait_huff_build(&sc->dyn_ll, sc->code_lens, hlit, 15u) ||
                    !krait_huff_build(&sc->dyn_d, sc->code_lens + hlit, hdist, 15u)) {
                    free_fn(sc);
                    return 0;
                }
                ll_tbl = &sc->dyn_ll;
                d_tbl = &sc->dyn_d;
            }
            for (;;) {
                uint16_t sym = 0u;
                if (!krait_zr_huff(&zr, ll_tbl, &sym)) {
                    free_fn(sc);
                    return 0;
                }
                if (sym < 256u) {
                    if (out_pos >= dst_sz) {
                        free_fn(sc);
                        return -1;
                    }
                    dst[out_pos++] = (uint8_t)sym;
                } else if (sym == 256u) {
                    break;
                } else if (sym <= 285u) {
                    uint32_t mlen;
                    uint16_t dsym = 0u;
                    uint32_t dex = 0u;
                    uint32_t dist;
                    uint32_t r;
                    if (sym == 285u) {
                        mlen = 258u;
                    } else {
                        uint32_t li = (uint32_t)(sym - 257u);
                        uint32_t lex = 0u;
                        if (!krait_zr_take(&zr, krait_gd_len_extra[li], &lex)) {
                            free_fn(sc);
                            return 0;
                        }
                        mlen = krait_gd_len_base[li] + lex;
                    }
                    if (!krait_zr_huff(&zr, d_tbl, &dsym) || dsym >= 30u ||
                        !krait_zr_take(&zr, krait_gd_dist_extra[dsym], &dex)) {
                        free_fn(sc);
                        return 0;
                    }
                    dist = krait_gd_dist_base[dsym] + dex;
                    if (dist == 0u || (uint64_t)dist > out_pos) {
                        free_fn(sc);
                        return 0;
                    }
                    if (out_pos + (uint64_t)mlen > dst_sz) {
                        free_fn(sc);
                        return -1;
                    }
                    for (r = 0u; r < mlen; ++r) {
                        dst[out_pos] = dst[out_pos - dist];
                        out_pos++;
                    }
                } else {
                    free_fn(sc);
                    return 0;
                }
            }
        }
        if (bfinal) {
            break;
        }
    }
    free_fn(sc);
    if (in_consumed) {
        uint64_t unread_bytes = (uint64_t)(zr.bit_count / 8u);
        *in_consumed = (zr.pos >= unread_bytes) ? (zr.pos - unread_bytes) : 0u;
    }
    if (out_sz) {
        *out_sz = out_pos;
    }
    return 1;
}

static inline uint32_t krait_crc32(const uint8_t* data, uint64_t len) {
    uint32_t crc = 0xFFFFFFFFu;
    uint64_t i;
    for (i = 0u; i < len; ++i) {
        uint32_t bit;
        crc ^= (uint32_t)data[i];
        for (bit = 0u; bit < 8u; ++bit) {
            uint32_t mask = (uint32_t)(-(int32_t)(crc & 1u));
            crc = (crc >> 1) ^ (0xEDB88320u & mask);
        }
    }
    return crc ^ 0xFFFFFFFFu;
}

static inline int krait_gzip_expected_len(const uint8_t* src, uint64_t src_sz, uint64_t* out_len) {
    uint64_t pos;
    if (!src || src_sz < 18u || src[0] != 0x1Fu || src[1] != 0x8Bu || src[2] != 0x08u) {
        return 0;
    }
    if (out_len) {
        pos = src_sz - 4u;
        *out_len = (uint64_t)src[pos] | ((uint64_t)src[pos + 1u] << 8) | ((uint64_t)src[pos + 2u] << 16) |
                   ((uint64_t)src[pos + 3u] << 24);
    }
    return 1;
}

/* Returns 1 on success, 0 on corrupt/invalid input, -1 if dst_sz is too small. */
static inline int krait_gzip_decompress(const uint8_t* src, uint64_t src_sz, uint8_t* dst, uint64_t dst_sz,
                                        uint64_t* out_sz, KraitCodecAllocFn alloc_fn, KraitCodecFreeFn free_fn) {
    uint64_t pos = 0u;
    uint64_t out_pos = 0u;
    if (!src || src_sz < 18u || !alloc_fn || !free_fn) {
        return 0;
    }
    while (pos < src_sz) {
        uint8_t flg;
        uint64_t hdr_start = pos;
        uint64_t hdr_end;
        uint64_t member_out = 0u;
        uint64_t consumed = 0u;
        uint32_t expected_crc;
        uint32_t actual_crc;
        uint32_t expected_isize;
        int rc;
        if (src_sz - pos < 18u || src[pos] != 0x1Fu || src[pos + 1u] != 0x8Bu || src[pos + 2u] != 0x08u) {
            return 0;
        }
        flg = src[pos + 3u];
        if ((flg & 0xE0u) != 0u) {
            return 0;
        }
        pos += 10u;
        if ((flg & 0x04u) != 0u) {
            uint32_t xlen;
            if (src_sz - pos < 2u) {
                return 0;
            }
            xlen = (uint32_t)src[pos] | ((uint32_t)src[pos + 1u] << 8);
            pos += 2u;
            if (src_sz - pos < xlen) {
                return 0;
            }
            pos += xlen;
        }
        if ((flg & 0x08u) != 0u) {
            while (pos < src_sz && src[pos] != 0u) {
                pos++;
            }
            if (pos >= src_sz) {
                return 0;
            }
            pos++;
        }
        if ((flg & 0x10u) != 0u) {
            while (pos < src_sz && src[pos] != 0u) {
                pos++;
            }
            if (pos >= src_sz) {
                return 0;
            }
            pos++;
        }
        if ((flg & 0x02u) != 0u) {
            uint32_t want_hcrc;
            uint32_t got_hcrc;
            if (src_sz - pos < 2u) {
                return 0;
            }
            want_hcrc = (uint32_t)src[pos] | ((uint32_t)src[pos + 1u] << 8);
            got_hcrc = krait_crc32(src + hdr_start, pos - hdr_start) & 0xFFFFu;
            if (want_hcrc != got_hcrc) {
                return 0;
            }
            pos += 2u;
        }
        hdr_end = pos;
        if (src_sz - hdr_end < 8u) {
            return 0;
        }
        rc = krait_inflate_raw(src + hdr_end, (src_sz - hdr_end) - 8u, dst + out_pos, dst_sz - out_pos, &member_out,
                               &consumed, alloc_fn, free_fn);
        if (rc != 1) {
            return rc;
        }
        pos = hdr_end + consumed;
        if (src_sz - pos < 8u) {
            return 0;
        }
        expected_crc = (uint32_t)src[pos] | ((uint32_t)src[pos + 1u] << 8) | ((uint32_t)src[pos + 2u] << 16) |
                       ((uint32_t)src[pos + 3u] << 24);
        expected_isize = (uint32_t)src[pos + 4u] | ((uint32_t)src[pos + 5u] << 8) | ((uint32_t)src[pos + 6u] << 16) |
                         ((uint32_t)src[pos + 7u] << 24);
        actual_crc = krait_crc32(dst + out_pos, member_out);
        if (actual_crc != expected_crc || (uint32_t)(member_out & 0xFFFFFFFFu) != expected_isize) {
            return 0;
        }
        out_pos += member_out;
        pos += 8u;
    }
    if (out_sz) {
        *out_sz = out_pos;
    }
    return 1;
}

static inline int krait_zlib_decompress(const uint8_t* src, uint64_t src_sz, uint8_t* dst, uint64_t dst_sz,
                                        uint64_t* out_sz, KraitCodecAllocFn alloc_fn, KraitCodecFreeFn free_fn) {
    uint64_t out_pos = 0u;
    uint32_t cmf;
    uint32_t flg;
    uint32_t expected_adler;
    uint32_t actual_adler;
    uint64_t trail_pos;
    if (!src || src_sz < 6u || !alloc_fn || !free_fn) {
        return 0;
    }
    cmf = src[0];
    flg = src[1];
    if ((cmf & 0x0Fu) != 8u || ((cmf >> 4) & 0x0Fu) > 7u || (((cmf << 8) | flg) % 31u) != 0u || (flg & 0x20u) != 0u) {
        return 0;
    }
    if (krait_inflate_raw(src + 2u, src_sz - 6u, dst, dst_sz, &out_pos, (uint64_t*)0, alloc_fn, free_fn) != 1) {
        return 0;
    }
    trail_pos = src_sz - 4u;
    expected_adler = ((uint32_t)src[trail_pos] << 24) | ((uint32_t)src[trail_pos + 1u] << 16) |
                     ((uint32_t)src[trail_pos + 2u] << 8) | (uint32_t)src[trail_pos + 3u];
    actual_adler = krait_adler32(dst, out_pos);
    if (actual_adler != expected_adler) {
        return 0;
    }
    if (out_sz) {
        *out_sz = out_pos;
    }
    return 1;
}

#endif
