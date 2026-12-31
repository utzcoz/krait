// SPDX-License-Identifier: GPL-3.0-only
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

use ash::vk;
use krait_d3d12::DeviceState;

const GDEFLATE_DECODE_SPV_BYTES: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/gdeflate_decode.spv"));

pub const GDEFLATE_ID: u8 = 0x04;
pub const GDEFLATE_MAGIC: u8 = 0xFB;
pub const GDEFLATE_TILE_SIZE: usize = 64 * 1024;
pub const GDEFLATE_TILE_SIZE_IDX_64K: u32 = 1;
pub const GDEFLATE_NUM_STREAMS: usize = 32;

const MAX_LITLEN_SYMS: usize = 286;
const MAX_DIST_SYMS: usize = 32;
const MAX_CL_SYMS: usize = 19;
const MAX_CODE_BITS: usize = 15;
const MAX_CL_BITS: usize = 7;

const CL_ORDER: [usize; MAX_CL_SYMS] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

const LEN_BASE: [u32; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 3,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 16,
];

const DIST_BASE: [u32; 32] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577, 32769, 49153,
];
const DIST_EXTRA: [u8; 32] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13, 14, 14,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GdeflateTileStreamInfo {
    pub num_tiles: usize,
    pub tile_size_idx: u32,
    pub last_tile_size: usize,
    pub uncompressed_len: u64,
    pub data_offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GdeflateBlockType {
    Stored,
    Static,
    Dynamic,
}

#[derive(Debug, Clone)]
struct CanonicalTable {
    max_bits: usize,
    count: [u16; MAX_CODE_BITS + 1],
    first_code: [u32; MAX_CODE_BITS + 1],
    first_sym: [u16; MAX_CODE_BITS + 1],
    syms: Vec<u16>,
    enc_code: Vec<u16>,
    enc_len: Vec<u8>,
}

impl CanonicalTable {
    fn from_lengths(lengths: &[u8], max_allowed_bits: usize) -> Option<Self> {
        let mut count = [0u16; MAX_CODE_BITS + 1];
        let mut max_bits = 0usize;
        for &l in lengths {
            let len = l as usize;
            if len > max_allowed_bits || len > MAX_CODE_BITS {
                return None;
            }
            if len > 0 {
                count[len] += 1;
                if len > max_bits {
                    max_bits = len;
                }
            }
        }

        let mut first_code = [0u32; MAX_CODE_BITS + 1];
        let mut first_sym = [0u16; MAX_CODE_BITS + 1];
        let mut next_code = [0u32; MAX_CODE_BITS + 1];
        let mut code = 0u32;
        let mut sym_off = 0u16;
        let mut left = 1i64;
        for bits in 1..=MAX_CODE_BITS {
            left <<= 1;
            left -= count[bits] as i64;
            if left < 0 {
                return None;
            }
            code = (code + count[bits - 1] as u32) << 1;
            first_code[bits] = code;
            next_code[bits] = code;
            first_sym[bits] = sym_off;
            sym_off = sym_off.checked_add(count[bits])?;
        }

        let mut syms = vec![0u16; sym_off as usize];
        let mut fill_off = first_sym;
        let mut enc_code = vec![0u16; lengths.len()];
        let mut enc_len = vec![0u8; lengths.len()];

        for (sym, &l) in lengths.iter().enumerate() {
            let len = l as usize;
            if len == 0 {
                continue;
            }
            let c = next_code[len];
            next_code[len] += 1;
            enc_code[sym] = bit_reverse(c, len) as u16;
            enc_len[sym] = l;
            syms[fill_off[len] as usize] = sym as u16;
            fill_off[len] += 1;
        }

        Some(Self {
            max_bits,
            count,
            first_code,
            first_sym,
            syms,
            enc_code,
            enc_len,
        })
    }

    fn decode(&self, bits: &mut u64, bit_count: &mut u32) -> Option<u16> {
        if self.max_bits == 0 {
            return None;
        }
        let mut code = 0u32;
        let mut cur = *bits;
        for len in 1..=self.max_bits {
            if (*bit_count as usize) < len {
                return None;
            }
            code = (code << 1) | ((cur & 1) as u32);
            cur >>= 1;
            let c = self.count[len] as u32;
            let base = self.first_code[len];
            if c > 0 && code >= base && code < base + c {
                let idx = (self.first_sym[len] as u32) + (code - base);
                *bits >>= len;
                *bit_count -= len as u32;
                return Some(self.syms[idx as usize]);
            }
        }
        None
    }
}

fn bit_reverse(mut v: u32, len: usize) -> u32 {
    let mut r = 0u32;
    for _ in 0..len {
        r = (r << 1) | (v & 1);
        v >>= 1;
    }
    r
}

fn static_litlen_lengths() -> [u8; 288] {
    let mut lens = [0u8; 288];
    for l in &mut lens[0..=143] {
        *l = 8;
    }
    for l in &mut lens[144..=255] {
        *l = 9;
    }
    for l in &mut lens[256..=279] {
        *l = 7;
    }
    for l in &mut lens[280..=287] {
        *l = 8;
    }
    lens
}

fn static_dist_lengths() -> [u8; MAX_DIST_SYMS] {
    [5u8; MAX_DIST_SYMS]
}

pub fn gdeflate_parse_header(src: &[u8]) -> Option<GdeflateTileStreamInfo> {
    if src.len() < 8 || src[0] != GDEFLATE_ID || src[1] != GDEFLATE_MAGIC {
        return None;
    }
    let num_tiles = u16::from_le_bytes([src[2], src[3]]) as usize;
    let flags = u32::from_le_bytes([src[4], src[5], src[6], src[7]]);
    let tile_size_idx = flags & 0x3;
    let raw_last = ((flags >> 2) & 0x3_FFFF) as usize;
    let reserved = flags >> 20;
    if tile_size_idx != GDEFLATE_TILE_SIZE_IDX_64K || reserved != 0 {
        return None;
    }
    if num_tiles == 0 {
        if raw_last != 0 || src.len() != 8 {
            return None;
        }
        return Some(GdeflateTileStreamInfo {
            num_tiles: 0,
            tile_size_idx,
            last_tile_size: 0,
            uncompressed_len: 0,
            data_offset: 8,
        });
    }
    if raw_last >= GDEFLATE_TILE_SIZE {
        return None;
    }
    let data_offset = 8usize.checked_add(num_tiles.checked_mul(4)?)?;
    if src.len() < data_offset {
        return None;
    }
    let last_tile_size = if raw_last == 0 {
        GDEFLATE_TILE_SIZE
    } else {
        raw_last
    };
    let uncompressed_len = ((num_tiles - 1) as u64)
        .checked_mul(GDEFLATE_TILE_SIZE as u64)?
        .checked_add(last_tile_size as u64)?;
    Some(GdeflateTileStreamInfo {
        num_tiles,
        tile_size_idx,
        last_tile_size,
        uncompressed_len,
        data_offset,
    })
}

pub fn gdeflate_tile_span(
    src: &[u8],
    info: &GdeflateTileStreamInfo,
    tile_idx: usize,
) -> Option<(usize, usize)> {
    if tile_idx >= info.num_tiles || info.num_tiles == 0 {
        return None;
    }
    let payload_len = src.len().checked_sub(info.data_offset)?;
    let read_off = |i: usize| -> u32 {
        let p = 8 + i * 4;
        u32::from_le_bytes([src[p], src[p + 1], src[p + 2], src[p + 3]])
    };
    let last_sz = read_off(0) as usize;
    if info.num_tiles == 1 {
        if last_sz > payload_len {
            return None;
        }
        return Some((info.data_offset, info.data_offset + last_sz));
    }
    let start = if tile_idx == 0 {
        0usize
    } else {
        read_off(tile_idx) as usize
    };
    let end = if tile_idx + 1 < info.num_tiles {
        read_off(tile_idx + 1) as usize
    } else {
        start.checked_add(last_sz)?
    };
    if start > end || end > payload_len {
        return None;
    }
    Some((info.data_offset + start, info.data_offset + end))
}

struct SimdReader<'a> {
    data: &'a [u8],
    word_pos: usize,
    bits: [u64; GDEFLATE_NUM_STREAMS],
    bit_count: [u32; GDEFLATE_NUM_STREAMS],
}

impl<'a> SimdReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            word_pos: 0,
            bits: [0u64; GDEFLATE_NUM_STREAMS],
            bit_count: [0u32; GDEFLATE_NUM_STREAMS],
        }
    }

    fn read_word(&mut self) -> u32 {
        let byte_off = self.word_pos * 4;
        self.word_pos += 1;
        if byte_off >= self.data.len() {
            return 0;
        }
        let mut b = [0u8; 4];
        let avail = (self.data.len() - byte_off).min(4);
        b[..avail].copy_from_slice(&self.data[byte_off..byte_off + avail]);
        u32::from_le_bytes(b)
    }

    fn refill(&mut self) {
        for lane in 0..GDEFLATE_NUM_STREAMS {
            if self.bit_count[lane] < 32 {
                let w = self.read_word();
                self.bits[lane] |= (w as u64) << self.bit_count[lane];
                self.bit_count[lane] += 32;
            }
        }
    }

    fn take_bits(&mut self, lane: usize, n: u32) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        if self.bit_count[lane] < n {
            return None;
        }
        let mask = if n == 32 { u32::MAX } else { (1u32 << n) - 1 };
        let v = (self.bits[lane] as u32) & mask;
        self.bits[lane] >>= n;
        self.bit_count[lane] -= n;
        Some(v)
    }
}

#[derive(Clone, Copy)]
enum PendingOp {
    Literal(u8),
    Match { len: usize, lane: usize },
}

pub fn gdeflate_decompress_tile(tile_data: &[u8], dst: &mut [u8]) -> bool {
    if tile_data.len() < 4 * GDEFLATE_NUM_STREAMS {
        return false;
    }
    let static_ll = CanonicalTable::from_lengths(&static_litlen_lengths(), MAX_CODE_BITS);
    let static_d = CanonicalTable::from_lengths(&static_dist_lengths(), MAX_CODE_BITS);
    let (Some(static_ll), Some(static_d)) = (static_ll, static_d) else {
        return false;
    };

    let mut rd = SimdReader::new(tile_data);
    let mut out_pos = 0usize;

    loop {
        rd.refill();
        let Some(hdr) = rd.take_bits(0, 3) else {
            return false;
        };
        let bfinal = (hdr & 1) != 0;
        let btype = (hdr >> 1) & 3;

        if btype == 3 {
            return false;
        } else if btype == 0 {
            rd.refill();
            let Some(block_len) = rd.take_bits(0, 16) else {
                return false;
            };
            let mut rem = block_len as usize;
            if out_pos + rem > dst.len() {
                return false;
            }
            while rem > 0 {
                rd.refill();
                let n = rem.min(GDEFLATE_NUM_STREAMS);
                for lane in 0..n {
                    let Some(byte) = rd.take_bits(lane, 8) else {
                        return false;
                    };
                    dst[out_pos] = byte as u8;
                    out_pos += 1;
                }
                rem -= n;
            }
        } else {
            let (dyn_ll, dyn_d) = if btype == 2 {
                rd.refill();
                let Some(dh) = rd.take_bits(0, 14) else {
                    return false;
                };
                let hlit = (dh & 31) as usize + 257;
                let hdist = ((dh >> 5) & 31) as usize + 1;
                let hclen = ((dh >> 10) & 15) as usize + 4;
                if hlit > MAX_LITLEN_SYMS || hdist > MAX_DIST_SYMS || hclen > MAX_CL_SYMS {
                    return false;
                }
                let mut cl_lens = [0u8; MAX_CL_SYMS];
                rd.refill();
                for lane in 0..hclen {
                    let Some(v) = rd.take_bits(lane, 3) else {
                        return false;
                    };
                    cl_lens[CL_ORDER[lane]] = v as u8;
                }
                let Some(cl_tbl) = CanonicalTable::from_lengths(&cl_lens, MAX_CL_BITS) else {
                    return false;
                };
                let total_codes = hlit + hdist;
                let mut code_lens = vec![0u8; total_codes];
                let mut decoded = 0usize;
                while decoded < total_codes {
                    rd.refill();
                    let active = (total_codes - decoded).min(GDEFLATE_NUM_STREAMS);
                    let mut syms = [(0u16, 0u32); GDEFLATE_NUM_STREAMS];
                    for (lane, slot) in syms.iter_mut().enumerate().take(active) {
                        let Some(sym) = cl_tbl.decode(&mut rd.bits[lane], &mut rd.bit_count[lane])
                        else {
                            return false;
                        };
                        let extra = match sym {
                            16 => {
                                let Some(v) = rd.take_bits(lane, 2) else {
                                    return false;
                                };
                                v
                            }
                            17 => {
                                let Some(v) = rd.take_bits(lane, 3) else {
                                    return false;
                                };
                                v
                            }
                            18 => {
                                let Some(v) = rd.take_bits(lane, 7) else {
                                    return false;
                                };
                                v
                            }
                            _ => 0,
                        };
                        *slot = (sym, extra);
                    }
                    for &(sym, extra) in &syms[..active] {
                        if decoded >= total_codes {
                            break;
                        }
                        if sym < 16 {
                            code_lens[decoded] = sym as u8;
                            decoded += 1;
                        } else if sym == 16 {
                            if decoded == 0 {
                                return false;
                            }
                            let rep = 3 + extra as usize;
                            if decoded + rep > total_codes {
                                return false;
                            }
                            let prev = code_lens[decoded - 1];
                            for c in &mut code_lens[decoded..decoded + rep] {
                                *c = prev;
                            }
                            decoded += rep;
                        } else if sym == 17 {
                            let rep = 3 + extra as usize;
                            if decoded + rep > total_codes {
                                return false;
                            }
                            for c in &mut code_lens[decoded..decoded + rep] {
                                *c = 0;
                            }
                            decoded += rep;
                        } else if sym == 18 {
                            let rep = 11 + extra as usize;
                            if decoded + rep > total_codes {
                                return false;
                            }
                            for c in &mut code_lens[decoded..decoded + rep] {
                                *c = 0;
                            }
                            decoded += rep;
                        } else {
                            return false;
                        }
                    }
                }
                let Some(ll_tbl) = CanonicalTable::from_lengths(&code_lens[..hlit], MAX_CODE_BITS)
                else {
                    return false;
                };
                let Some(d_tbl) = CanonicalTable::from_lengths(&code_lens[hlit..], MAX_CODE_BITS)
                else {
                    return false;
                };
                (Some(ll_tbl), Some(d_tbl))
            } else {
                (None, None)
            };

            let ll_tbl = dyn_ll.as_ref().unwrap_or(&static_ll);
            let d_tbl = dyn_d.as_ref().unwrap_or(&static_d);

            let mut pending_dist = [false; GDEFLATE_NUM_STREAMS];
            let mut prev_ops: Vec<PendingOp> = Vec::with_capacity(GDEFLATE_NUM_STREAMS);
            let mut eob_seen = false;

            loop {
                rd.refill();
                let mut next_pending = [false; GDEFLATE_NUM_STREAMS];
                let mut curr_ops: Vec<PendingOp> = Vec::with_capacity(GDEFLATE_NUM_STREAMS);
                let mut resolved_dists = [0usize; GDEFLATE_NUM_STREAMS];

                for lane in 0..GDEFLATE_NUM_STREAMS {
                    if pending_dist[lane] {
                        let Some(dsym) = d_tbl.decode(&mut rd.bits[lane], &mut rd.bit_count[lane])
                        else {
                            return false;
                        };
                        let di = dsym as usize;
                        if di >= DIST_BASE.len() {
                            return false;
                        }
                        let Some(extra) = rd.take_bits(lane, DIST_EXTRA[di] as u32) else {
                            return false;
                        };
                        resolved_dists[lane] = (DIST_BASE[di] + extra) as usize;
                    } else if !eob_seen {
                        let Some(sym) = ll_tbl.decode(&mut rd.bits[lane], &mut rd.bit_count[lane])
                        else {
                            return false;
                        };
                        if sym < 256 {
                            curr_ops.push(PendingOp::Literal(sym as u8));
                        } else if sym == 256 {
                            eob_seen = true;
                        } else if sym <= 285 {
                            let li = (sym - 257) as usize;
                            let Some(extra) = rd.take_bits(lane, LEN_EXTRA[li] as u32) else {
                                return false;
                            };
                            let mlen = (LEN_BASE[li] + extra) as usize;
                            curr_ops.push(PendingOp::Match { len: mlen, lane });
                            next_pending[lane] = true;
                        } else {
                            return false;
                        }
                    }
                }

                for op in prev_ops.drain(..) {
                    match op {
                        PendingOp::Literal(b) => {
                            if out_pos >= dst.len() {
                                return false;
                            }
                            dst[out_pos] = b;
                            out_pos += 1;
                        }
                        PendingOp::Match { len, lane, .. } => {
                            let dist = resolved_dists[lane];
                            if dist == 0 || dist > out_pos || out_pos + len > dst.len() {
                                return false;
                            }
                            for _ in 0..len {
                                dst[out_pos] = dst[out_pos - dist];
                                out_pos += 1;
                            }
                        }
                    }
                }

                prev_ops = curr_ops;
                pending_dist = next_pending;

                if eob_seen {
                    let any_pending = pending_dist.iter().any(|&p| p);
                    if any_pending {
                        rd.refill();
                        let mut final_dists = [0usize; GDEFLATE_NUM_STREAMS];
                        for lane in 0..GDEFLATE_NUM_STREAMS {
                            if pending_dist[lane] {
                                let Some(dsym) =
                                    d_tbl.decode(&mut rd.bits[lane], &mut rd.bit_count[lane])
                                else {
                                    return false;
                                };
                                let di = dsym as usize;
                                if di >= DIST_BASE.len() {
                                    return false;
                                }
                                let Some(extra) = rd.take_bits(lane, DIST_EXTRA[di] as u32) else {
                                    return false;
                                };
                                final_dists[lane] = (DIST_BASE[di] + extra) as usize;
                            }
                        }
                        for op in prev_ops.drain(..) {
                            match op {
                                PendingOp::Literal(b) => {
                                    if out_pos >= dst.len() {
                                        return false;
                                    }
                                    dst[out_pos] = b;
                                    out_pos += 1;
                                }
                                PendingOp::Match { len, lane, .. } => {
                                    let dist = final_dists[lane];
                                    if dist == 0 || dist > out_pos || out_pos + len > dst.len() {
                                        return false;
                                    }
                                    for _ in 0..len {
                                        dst[out_pos] = dst[out_pos - dist];
                                        out_pos += 1;
                                    }
                                }
                            }
                        }
                    } else {
                        for op in prev_ops.drain(..) {
                            if let PendingOp::Literal(b) = op {
                                if out_pos >= dst.len() {
                                    return false;
                                }
                                dst[out_pos] = b;
                                out_pos += 1;
                            } else {
                                return false;
                            }
                        }
                    }
                    break;
                }
            }
        }

        if bfinal {
            break;
        }
    }

    out_pos == dst.len()
}

pub fn gdeflate_decompress_cpu(src: &[u8], dst: &mut [u8]) -> bool {
    let Some(info) = gdeflate_parse_header(src) else {
        return false;
    };
    if info.num_tiles == 0 {
        return true;
    }
    if info.uncompressed_len > dst.len() as u64 {
        return false;
    }
    let expected = info.uncompressed_len as usize;
    let mut spans = Vec::with_capacity(info.num_tiles);
    for i in 0..info.num_tiles {
        let Some(span) = gdeflate_tile_span(src, &info, i) else {
            return false;
        };
        spans.push(span);
    }

    let out_slice = &mut dst[..expected];
    if info.num_tiles == 1 {
        return gdeflate_decompress_tile(&src[spans[0].0..spans[0].1], out_slice);
    }

    let all_ok = AtomicBool::new(true);
    let worker_count = info.num_tiles.min(4);
    let chunks: Vec<&mut [u8]> = out_slice.chunks_mut(GDEFLATE_TILE_SIZE).collect();
    let mut buckets: Vec<Vec<(usize, &mut [u8])>> = (0..worker_count).map(|_| Vec::new()).collect();
    for (idx, chunk) in chunks.into_iter().enumerate() {
        buckets[idx % worker_count].push((idx, chunk));
    }

    std::thread::scope(|scope| {
        for bucket in buckets {
            let spans_ref = &spans;
            let ok_ref = &all_ok;
            scope.spawn(move || {
                for (idx, chunk) in bucket {
                    let (s, e) = spans_ref[idx];
                    if !gdeflate_decompress_tile(&src[s..e], chunk) {
                        ok_ref.store(false, Ordering::Release);
                    }
                }
            });
        }
    });

    all_ok.load(Ordering::Acquire)
}

#[derive(Clone, Copy)]
struct LaneWrite {
    val: u32,
    nbits: u8,
}

struct SimdWriter {
    lane_bits: Vec<Vec<LaneWrite>>,
    rounds: Vec<[u32; GDEFLATE_NUM_STREAMS]>,
}

impl SimdWriter {
    fn new() -> Self {
        Self {
            lane_bits: (0..GDEFLATE_NUM_STREAMS).map(|_| Vec::new()).collect(),
            rounds: Vec::new(),
        }
    }

    fn begin_round(&mut self) -> usize {
        let idx = self.rounds.len();
        self.rounds.push([0u32; GDEFLATE_NUM_STREAMS]);
        idx
    }

    fn push(&mut self, round: usize, lane: usize, val: u32, nbits: u8) {
        if nbits == 0 {
            return;
        }
        let mask = if nbits == 32 {
            u32::MAX
        } else {
            (1u32 << nbits) - 1
        };
        self.lane_bits[lane].push(LaneWrite {
            val: val & mask,
            nbits,
        });
        self.rounds[round][lane] += nbits as u32;
    }

    fn finish(self) -> Vec<u8> {
        let mut lane_stream: Vec<Vec<u32>> = Vec::with_capacity(GDEFLATE_NUM_STREAMS);
        for writes in &self.lane_bits {
            let mut acc = 0u64;
            let mut acc_bits = 0u32;
            let mut words = Vec::new();
            for w in writes {
                acc |= (w.val as u64) << acc_bits;
                acc_bits += w.nbits as u32;
                while acc_bits >= 32 {
                    words.push(acc as u32);
                    acc >>= 32;
                    acc_bits -= 32;
                }
            }
            if acc_bits > 0 {
                words.push(acc as u32);
            }
            lane_stream.push(words);
        }

        let mut word_cursor = [0usize; GDEFLATE_NUM_STREAMS];
        let mut bit_count = [0u32; GDEFLATE_NUM_STREAMS];
        let mut out_words: Vec<u32> = Vec::with_capacity(self.rounds.len() * 8 + 32);

        for round_consumed in &self.rounds {
            for lane in 0..GDEFLATE_NUM_STREAMS {
                if bit_count[lane] < 32 {
                    let cur = word_cursor[lane];
                    let w = lane_stream[lane].get(cur).copied().unwrap_or(0);
                    word_cursor[lane] += 1;
                    out_words.push(w);
                    bit_count[lane] += 32;
                }
            }
            for lane in 0..GDEFLATE_NUM_STREAMS {
                bit_count[lane] = bit_count[lane].saturating_sub(round_consumed[lane]);
            }
        }

        let mut out = Vec::with_capacity(out_words.len() * 4);
        for w in out_words {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out
    }
}

#[derive(Clone, Copy)]
enum Token {
    Lit(u8),
    Match { len: u32, dist: u32 },
}

fn lz77_tokenize(src: &[u8]) -> Vec<Token> {
    if src.is_empty() {
        return Vec::new();
    }
    const HASH_BITS: usize = 15;
    const HASH_SIZE: usize = 1 << HASH_BITS;
    let mut head = vec![u32::MAX; HASH_SIZE];
    let mut prev = vec![u32::MAX; src.len()];
    let mut tokens = Vec::with_capacity(src.len() / 2 + 16);

    let hash3 = |pos: usize| -> usize {
        let a = src[pos] as usize;
        let b = src[pos + 1] as usize;
        let c = src[pos + 2] as usize;
        ((a << 10) ^ (b << 5) ^ c) & (HASH_SIZE - 1)
    };

    let mut pos = 0usize;
    while pos < src.len() {
        if pos + 3 > src.len() {
            tokens.push(Token::Lit(src[pos]));
            pos += 1;
            continue;
        }
        let h = hash3(pos);
        let mut cand = head[h];
        prev[pos] = cand;
        head[h] = pos as u32;

        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        let mut steps = 0usize;
        while cand != u32::MAX && steps < 32 {
            let c = cand as usize;
            let dist = pos - c;
            if dist > 65536 {
                break;
            }
            let max_len = (src.len() - pos).min(65538);
            let mut m = 0usize;
            while m < max_len && src[c + m] == src[pos + m] {
                m += 1;
            }
            if m >= 3 && m > best_len {
                best_len = m;
                best_dist = dist;
                if best_len == max_len {
                    break;
                }
            }
            cand = prev[c];
            steps += 1;
        }

        if best_len >= 3 {
            tokens.push(Token::Match {
                len: best_len as u32,
                dist: best_dist as u32,
            });
            let end = (pos + best_len).min(src.len());
            for (k, slot) in prev.iter_mut().enumerate().take(end).skip(pos + 1) {
                if k + 3 <= src.len() {
                    let hk = hash3(k);
                    *slot = head[hk];
                    head[hk] = k as u32;
                }
            }
            pos += best_len;
        } else {
            tokens.push(Token::Lit(src[pos]));
            pos += 1;
        }
    }
    tokens
}

fn len_code(len: u32) -> (u16, u32, u8) {
    if len <= 257 {
        for i in 0..28 {
            let base = LEN_BASE[i];
            let extra = LEN_EXTRA[i];
            let max = base + ((1u32 << extra) - 1);
            if len >= base && len <= max {
                return (257 + i as u16, len - base, extra);
            }
        }
    }
    (285, len - 3, 16)
}

fn dist_code(dist: u32) -> (u16, u32, u8) {
    for i in 0..32 {
        let base = DIST_BASE[i];
        let extra = DIST_EXTRA[i];
        let max = base + ((1u32 << extra) - 1);
        if dist >= base && dist <= max {
            return (i as u16, dist - base, extra);
        }
    }
    unreachable!("distance out of DEFLATE64 range");
}

fn build_code_lengths(freqs: &[u64], max_bits: usize) -> Vec<u8> {
    let n = freqs.len();
    let mut lens = vec![0u8; n];
    let mut active: Vec<(usize, u64)> = freqs
        .iter()
        .enumerate()
        .filter_map(|(i, &f)| if f > 0 { Some((i, f)) } else { None })
        .collect();
    if active.is_empty() {
        return lens;
    }
    if active.len() == 1 {
        lens[active[0].0] = 1;
        return lens;
    }

    // Build standard Huffman tree first, then enforce max_bits via Kraft balancing.
    #[derive(Clone)]
    struct Node {
        freq: u64,
        sym: Option<usize>,
        left: Option<usize>,
        right: Option<usize>,
    }
    let mut nodes: Vec<Node> = active
        .iter()
        .map(|&(s, f)| Node {
            freq: f,
            sym: Some(s),
            left: None,
            right: None,
        })
        .collect();
    let mut heap: Vec<usize> = (0..nodes.len()).collect();
    while heap.len() > 1 {
        heap.sort_by_key(|&idx| nodes[idx].freq);
        let a = heap.remove(0);
        let b = heap.remove(0);
        let parent = nodes.len();
        nodes.push(Node {
            freq: nodes[a].freq.saturating_add(nodes[b].freq),
            sym: None,
            left: Some(a),
            right: Some(b),
        });
        heap.push(parent);
    }
    let mut stack = vec![(heap[0], 0usize)];
    let mut overflow = false;
    while let Some((idx, depth)) = stack.pop() {
        if let Some(s) = nodes[idx].sym {
            let d = depth.max(1);
            if d > max_bits {
                overflow = true;
            }
            lens[s] = d.min(max_bits) as u8;
        } else {
            if let Some(l) = nodes[idx].left {
                stack.push((l, depth + 1));
            }
            if let Some(r) = nodes[idx].right {
                stack.push((r, depth + 1));
            }
        }
    }

    if overflow {
        active.sort_by_key(|a| std::cmp::Reverse(a.1));
        let mut bl_count = vec![0i64; max_bits + 1];
        for &(s, _) in &active {
            bl_count[lens[s] as usize] += 1;
        }
        let max_kraft = 1i64 << max_bits;
        let kraft_sum = |bl: &[i64]| -> i64 {
            let mut sum = 0i64;
            for (bits, &c) in bl.iter().enumerate().skip(1) {
                sum += c * (1i64 << (max_bits - bits));
            }
            sum
        };
        while kraft_sum(&bl_count) > max_kraft {
            let mut moved = false;
            for bits in (1..max_bits).rev() {
                if bl_count[bits] > 0 {
                    bl_count[bits] -= 1;
                    bl_count[bits + 1] += 1;
                    moved = true;
                    break;
                }
            }
            if !moved {
                break;
            }
        }
        // Assign shorter lengths to highest-frequency symbols.
        let mut pos = 0usize;
        for (bits, &cnt) in bl_count.iter().enumerate().skip(1) {
            for _ in 0..cnt {
                lens[active[pos].0] = bits as u8;
                pos += 1;
            }
        }
    }
    lens
}

fn rle_code_lengths(src: &[u8]) -> Vec<(u16, u32, u8, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < src.len() {
        let v = src[i];
        let mut run = 1usize;
        while i + run < src.len() && src[i + run] == v {
            run += 1;
        }
        if v == 0 {
            let mut rem = run;
            while rem >= 11 {
                let take = rem.min(138);
                out.push((18, (take - 11) as u32, 7, take));
                rem -= take;
            }
            while rem >= 3 {
                let take = rem.min(10);
                out.push((17, (take - 3) as u32, 3, take));
                rem -= take;
            }
            for _ in 0..rem {
                out.push((0, 0, 0, 1));
            }
        } else {
            out.push((v as u16, 0, 0, 1));
            let mut rem = run - 1;
            while rem >= 3 {
                let take = rem.min(6);
                out.push((16, (take - 3) as u32, 2, take));
                rem -= take;
            }
            for _ in 0..rem {
                out.push((v as u16, 0, 0, 1));
            }
        }
        i += run;
    }
    out
}

fn emit_stored_tile(w: &mut SimdWriter, src: &[u8]) {
    if src.is_empty() {
        let r = w.begin_round();
        w.push(r, 0, 1, 3);
        let r2 = w.begin_round();
        w.push(r2, 0, 0, 16);
        return;
    }
    let mut off = 0usize;
    while off < src.len() {
        let chunk_len = (src.len() - off).min(65535);
        let is_final = (off + chunk_len) == src.len();
        let r = w.begin_round();
        w.push(r, 0, u32::from(is_final), 3);
        let r2 = w.begin_round();
        w.push(r2, 0, chunk_len as u32, 16);
        let chunk = &src[off..off + chunk_len];
        let mut pos = 0usize;
        while pos < chunk.len() {
            let n = (chunk.len() - pos).min(GDEFLATE_NUM_STREAMS);
            let rb = w.begin_round();
            for lane in 0..n {
                w.push(rb, lane, chunk[pos + lane] as u32, 8);
            }
            pos += n;
        }
        off += chunk_len;
    }
}

fn emit_compressed_body(
    w: &mut SimdWriter,
    tokens: &[Token],
    ll_tbl: &CanonicalTable,
    d_tbl: &CanonicalTable,
) {
    let mut tok_idx = 0usize;
    let mut eob_emitted = false;
    let mut pending_dist: [Option<(u16, u32, u8)>; GDEFLATE_NUM_STREAMS] =
        [None; GDEFLATE_NUM_STREAMS];

    loop {
        let r = w.begin_round();
        let mut next_pending: [Option<(u16, u32, u8)>; GDEFLATE_NUM_STREAMS] =
            [None; GDEFLATE_NUM_STREAMS];
        for lane in 0..GDEFLATE_NUM_STREAMS {
            if let Some((dsym, dextra, dextra_bits)) = pending_dist[lane] {
                let dc = d_tbl.enc_code[dsym as usize] as u32;
                let dl = d_tbl.enc_len[dsym as usize];
                w.push(r, lane, dc, dl);
                if dextra_bits > 0 {
                    w.push(r, lane, dextra, dextra_bits);
                }
            } else if !eob_emitted {
                if tok_idx < tokens.len() {
                    match tokens[tok_idx] {
                        Token::Lit(b) => {
                            let s = b as usize;
                            w.push(r, lane, ll_tbl.enc_code[s] as u32, ll_tbl.enc_len[s]);
                        }
                        Token::Match { len, dist } => {
                            let (lsym, lextra, lextra_bits) = len_code(len);
                            let (dsym, dextra, dextra_bits) = dist_code(dist);
                            w.push(
                                r,
                                lane,
                                ll_tbl.enc_code[lsym as usize] as u32,
                                ll_tbl.enc_len[lsym as usize],
                            );
                            if lextra_bits > 0 {
                                w.push(r, lane, lextra, lextra_bits);
                            }
                            next_pending[lane] = Some((dsym, dextra, dextra_bits));
                        }
                    }
                    tok_idx += 1;
                } else {
                    w.push(r, lane, ll_tbl.enc_code[256] as u32, ll_tbl.enc_len[256]);
                    eob_emitted = true;
                }
            }
        }
        pending_dist = next_pending;
        if eob_emitted {
            if pending_dist.iter().any(|p| p.is_some()) {
                let rf = w.begin_round();
                for (lane, pd) in pending_dist.iter().enumerate() {
                    if let Some((dsym, dextra, dextra_bits)) = *pd {
                        w.push(
                            rf,
                            lane,
                            d_tbl.enc_code[dsym as usize] as u32,
                            d_tbl.enc_len[dsym as usize],
                        );
                        if dextra_bits > 0 {
                            w.push(rf, lane, dextra, dextra_bits);
                        }
                    }
                }
            }
            break;
        }
    }
}

pub fn gdeflate_encode_tile_with_btype(src: &[u8], btype: GdeflateBlockType) -> Option<Vec<u8>> {
    let mut w = SimdWriter::new();
    match btype {
        GdeflateBlockType::Stored => {
            emit_stored_tile(&mut w, src);
        }
        GdeflateBlockType::Static => {
            let ll_tbl = CanonicalTable::from_lengths(&static_litlen_lengths(), MAX_CODE_BITS)?;
            let d_tbl = CanonicalTable::from_lengths(&static_dist_lengths(), MAX_CODE_BITS)?;
            let tokens = lz77_tokenize(src);
            let r = w.begin_round();
            w.push(r, 0, 1 | (1 << 1), 3);
            emit_compressed_body(&mut w, &tokens, &ll_tbl, &d_tbl);
        }
        GdeflateBlockType::Dynamic => {
            let tokens = lz77_tokenize(src);
            let mut ll_freqs = [0u64; MAX_LITLEN_SYMS];
            let mut d_freqs = [0u64; MAX_DIST_SYMS];
            ll_freqs[256] = 1;
            for &t in &tokens {
                match t {
                    Token::Lit(b) => ll_freqs[b as usize] += 1,
                    Token::Match { len, dist } => {
                        let (lsym, _, _) = len_code(len);
                        let (dsym, _, _) = dist_code(dist);
                        ll_freqs[lsym as usize] += 1;
                        d_freqs[dsym as usize] += 1;
                    }
                }
            }
            let ll_lens = build_code_lengths(&ll_freqs, MAX_CODE_BITS);
            let mut d_lens = build_code_lengths(&d_freqs, MAX_CODE_BITS);
            let mut hlit = MAX_LITLEN_SYMS;
            while hlit > 257 && ll_lens[hlit - 1] == 0 {
                hlit -= 1;
            }
            let mut hdist = MAX_DIST_SYMS;
            while hdist > 1 && d_lens[hdist - 1] == 0 {
                hdist -= 1;
            }
            if d_lens.iter().all(|&l| l == 0) {
                d_lens[0] = 1;
                hdist = 1;
            }
            let mut combined = Vec::with_capacity(hlit + hdist);
            combined.extend_from_slice(&ll_lens[..hlit]);
            combined.extend_from_slice(&d_lens[..hdist]);

            let rle = rle_code_lengths(&combined);
            let mut cl_freqs = [0u64; MAX_CL_SYMS];
            for &(sym, _, _, _) in &rle {
                cl_freqs[sym as usize] += 1;
            }
            let cl_lens = build_code_lengths(&cl_freqs, MAX_CL_BITS);
            let mut hclen = MAX_CL_SYMS;
            while hclen > 4 && cl_lens[CL_ORDER[hclen - 1]] == 0 {
                hclen -= 1;
            }
            let cl_tbl = CanonicalTable::from_lengths(&cl_lens, MAX_CL_BITS)?;
            let ll_tbl = CanonicalTable::from_lengths(&ll_lens[..hlit], MAX_CODE_BITS)?;
            let d_tbl = CanonicalTable::from_lengths(&d_lens[..hdist], MAX_CODE_BITS)?;

            let pad_sym = (0..16)
                .find(|&s| cl_lens[s] > 0)
                .unwrap_or_else(|| (0..16).find(|&s| cl_lens[s] == 0).unwrap_or(0));
            // If no 0..15 code exists in cl_tbl, fall back to static Huffman safely.
            if cl_lens[pad_sym] == 0 {
                return gdeflate_encode_tile_with_btype(src, GdeflateBlockType::Static);
            }

            let r0 = w.begin_round();
            w.push(r0, 0, 1 | (2 << 1), 3);
            let r1 = w.begin_round();
            let hdr14 =
                ((hlit - 257) as u32) | (((hdist - 1) as u32) << 5) | (((hclen - 4) as u32) << 10);
            w.push(r1, 0, hdr14, 14);
            let r2 = w.begin_round();
            for (lane, &ord_idx) in CL_ORDER.iter().enumerate().take(hclen) {
                w.push(r2, lane, cl_lens[ord_idx] as u32, 3);
            }

            let total_codes = hlit + hdist;
            let mut decoded = 0usize;
            let mut rle_idx = 0usize;
            while decoded < total_codes {
                let active = (total_codes - decoded).min(GDEFLATE_NUM_STREAMS);
                let rc = w.begin_round();
                for lane in 0..active {
                    if rle_idx < rle.len() {
                        let (sym, extra, extra_bits, expand) = rle[rle_idx];
                        w.push(
                            rc,
                            lane,
                            cl_tbl.enc_code[sym as usize] as u32,
                            cl_tbl.enc_len[sym as usize],
                        );
                        if extra_bits > 0 {
                            w.push(rc, lane, extra, extra_bits);
                        }
                        decoded += expand;
                        rle_idx += 1;
                    } else {
                        w.push(
                            rc,
                            lane,
                            cl_tbl.enc_code[pad_sym] as u32,
                            cl_tbl.enc_len[pad_sym],
                        );
                    }
                }
            }

            emit_compressed_body(&mut w, &tokens, &ll_tbl, &d_tbl);
        }
    }
    Some(w.finish())
}

pub fn gdeflate_encode_tile(src: &[u8]) -> Option<Vec<u8>> {
    let mut best = gdeflate_encode_tile_with_btype(src, GdeflateBlockType::Stored)?;
    if let Some(st) = gdeflate_encode_tile_with_btype(src, GdeflateBlockType::Static) {
        if st.len() < best.len() {
            best = st;
        }
    }
    if src.len() >= 64 {
        if let Some(dy) = gdeflate_encode_tile_with_btype(src, GdeflateBlockType::Dynamic) {
            if dy.len() < best.len() {
                best = dy;
            }
        }
    }
    Some(best)
}

pub fn gdeflate_compress_bound(uncompressed_size: u64) -> u64 {
    if uncompressed_size == 0 {
        return 8;
    }
    let Some(padded) = uncompressed_size.checked_add((GDEFLATE_TILE_SIZE - 1) as u64) else {
        return 0;
    };
    let tiles = padded / (GDEFLATE_TILE_SIZE as u64);
    if tiles > 0xFFFF {
        return 0;
    }
    // Worst-case stored tile adds block headers + SIMD tail rounding (<= 256 bytes/tile).
    let overhead = 8u64.saturating_add(tiles.saturating_mul(4 + 256));
    uncompressed_size.checked_add(overhead).unwrap_or(0)
}

pub fn gdeflate_compress_with_btype(src: &[u8], btype: GdeflateBlockType) -> Option<Vec<u8>> {
    if src.is_empty() {
        let mut out = Vec::with_capacity(8);
        out.push(GDEFLATE_ID);
        out.push(GDEFLATE_MAGIC);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&GDEFLATE_TILE_SIZE_IDX_64K.to_le_bytes());
        return Some(out);
    }
    let num_tiles = src.len().div_ceil(GDEFLATE_TILE_SIZE);
    if num_tiles > 0xFFFF {
        return None;
    }
    let rem = src.len() % GDEFLATE_TILE_SIZE;
    let flags = GDEFLATE_TILE_SIZE_IDX_64K | ((rem as u32) << 2);

    let mut tiles = Vec::with_capacity(num_tiles);
    for i in 0..num_tiles {
        let off = i * GDEFLATE_TILE_SIZE;
        let end = (off + GDEFLATE_TILE_SIZE).min(src.len());
        tiles.push(gdeflate_encode_tile_with_btype(&src[off..end], btype)?);
    }
    pack_tile_stream(num_tiles, flags, &tiles)
}

pub fn gdeflate_compress(src: &[u8]) -> Option<Vec<u8>> {
    if src.is_empty() {
        let mut out = Vec::with_capacity(8);
        out.push(GDEFLATE_ID);
        out.push(GDEFLATE_MAGIC);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&GDEFLATE_TILE_SIZE_IDX_64K.to_le_bytes());
        return Some(out);
    }
    let num_tiles = src.len().div_ceil(GDEFLATE_TILE_SIZE);
    if num_tiles > 0xFFFF {
        return None;
    }
    let rem = src.len() % GDEFLATE_TILE_SIZE;
    let flags = GDEFLATE_TILE_SIZE_IDX_64K | ((rem as u32) << 2);

    let mut tiles = Vec::with_capacity(num_tiles);
    for i in 0..num_tiles {
        let off = i * GDEFLATE_TILE_SIZE;
        let end = (off + GDEFLATE_TILE_SIZE).min(src.len());
        tiles.push(gdeflate_encode_tile(&src[off..end])?);
    }
    pack_tile_stream(num_tiles, flags, &tiles)
}

fn pack_tile_stream(num_tiles: usize, flags: u32, tiles: &[Vec<u8>]) -> Option<Vec<u8>> {
    let last_len = u32::try_from(tiles.last()?.len()).ok()?;
    let header_bytes = 8 + num_tiles * 4;
    let total_payload: usize = tiles.iter().map(|t| t.len()).sum();
    let mut out = Vec::with_capacity(header_bytes + total_payload);
    out.push(GDEFLATE_ID);
    out.push(GDEFLATE_MAGIC);
    out.extend_from_slice(&(num_tiles as u16).to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    // tile_offsets[0] stores compressed size of the last tile; tile_offsets[1..] are byte offsets.
    out.extend_from_slice(&last_len.to_le_bytes());
    let mut rel = u32::try_from(tiles[0].len()).ok()?;
    for t in &tiles[1..] {
        out.extend_from_slice(&rel.to_le_bytes());
        rel = rel.checked_add(u32::try_from(t.len()).ok()?)?;
    }
    for t in tiles {
        out.extend_from_slice(t);
    }
    Some(out)
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct GdeflatePushConstants {
    num_tiles: u32,
    out_byte_size: u32,
    src_byte_size: u32,
    data_offset: u32,
}

const _: () = assert!(core::mem::size_of::<GdeflatePushConstants>() == 16);

fn spv_words(bytes: &[u8]) -> Vec<u32> {
    let (chunks, _) = bytes.as_chunks::<4>();
    chunks.iter().map(|&c| u32::from_le_bytes(c)).collect()
}

struct GpuGdeflateState {
    dev_state: Option<Arc<DeviceState>>,
    dsl: vk::DescriptorSetLayout,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pools: Vec<vk::DescriptorPool>,
    active_pool_idx: usize,
}

pub struct GdeflateGpuDecoder {
    inner: Mutex<GpuGdeflateState>,
}

impl Default for GdeflateGpuDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl GdeflateGpuDecoder {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(GpuGdeflateState {
                dev_state: None,
                dsl: vk::DescriptorSetLayout::null(),
                pipeline_layout: vk::PipelineLayout::null(),
                pipeline: vk::Pipeline::null(),
                pools: Vec::new(),
                active_pool_idx: 0,
            }),
        }
    }

    pub fn is_ready(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pipeline
            != vk::Pipeline::null()
    }

    pub fn is_for_device(&self, state: &Arc<DeviceState>) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.pipeline != vk::Pipeline::null()
            && g.dev_state
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, state))
    }

    fn shutdown_locked(st: &mut GpuGdeflateState) {
        if let Some(dev_state) = st.dev_state.take() {
            let dev = &dev_state.device;
            unsafe {
                for p in st.pools.drain(..) {
                    if p != vk::DescriptorPool::null() {
                        dev.destroy_descriptor_pool(p, None);
                    }
                }
                if st.pipeline != vk::Pipeline::null() {
                    dev.destroy_pipeline(st.pipeline, None);
                }
                if st.pipeline_layout != vk::PipelineLayout::null() {
                    dev.destroy_pipeline_layout(st.pipeline_layout, None);
                }
                if st.dsl != vk::DescriptorSetLayout::null() {
                    dev.destroy_descriptor_set_layout(st.dsl, None);
                }
            }
        } else {
            st.pools.clear();
        }
        st.pipeline = vk::Pipeline::null();
        st.pipeline_layout = vk::PipelineLayout::null();
        st.dsl = vk::DescriptorSetLayout::null();
    }

    pub fn shutdown(&self) {
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::shutdown_locked(&mut st);
    }

    pub fn initialize(&self, state: Arc<DeviceState>) -> bool {
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::shutdown_locked(&mut st);

        let dev = &state.device;
        let bindings = [
            vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE),
            vk::DescriptorSetLayoutBinding::default()
                .binding(1)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE),
            vk::DescriptorSetLayoutBinding::default()
                .binding(2)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE),
        ];
        let dsl_ci = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        let Ok(dsl) = (unsafe { dev.create_descriptor_set_layout(&dsl_ci, None) }) else {
            return false;
        };
        st.dev_state = Some(Arc::clone(&state));
        st.dsl = dsl;

        let pcr = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
            .offset(0)
            .size(core::mem::size_of::<GdeflatePushConstants>() as u32)];
        let dsls = [dsl];
        let pl_ci = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&dsls)
            .push_constant_ranges(&pcr);
        let Ok(pipeline_layout) = (unsafe { dev.create_pipeline_layout(&pl_ci, None) }) else {
            Self::shutdown_locked(&mut st);
            return false;
        };
        st.pipeline_layout = pipeline_layout;

        let words = spv_words(GDEFLATE_DECODE_SPV_BYTES);
        let sm_ci = vk::ShaderModuleCreateInfo::default().code(&words);
        let Ok(module) = (unsafe { dev.create_shader_module(&sm_ci, None) }) else {
            Self::shutdown_locked(&mut st);
            return false;
        };

        let entry = b"main\0";
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module)
            .name(std::ffi::CStr::from_bytes_with_nul(entry).expect("valid cstr"));
        let cp_ci = [vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(pipeline_layout)];
        let pipe_res =
            unsafe { dev.create_compute_pipelines(vk::PipelineCache::null(), &cp_ci, None) };
        unsafe {
            dev.destroy_shader_module(module, None);
        }
        let Ok(mut pipes) = pipe_res else {
            Self::shutdown_locked(&mut st);
            return false;
        };
        st.pipeline = pipes.pop().unwrap_or(vk::Pipeline::null());
        if st.pipeline == vk::Pipeline::null() {
            Self::shutdown_locked(&mut st);
            return false;
        }

        const SETS_PER_POOL: u32 = 64;
        let ps = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(SETS_PER_POOL * 3)];
        let dp_ci = vk::DescriptorPoolCreateInfo::default()
            .max_sets(SETS_PER_POOL)
            .pool_sizes(&ps);
        let Ok(pool) = (unsafe { dev.create_descriptor_pool(&dp_ci, None) }) else {
            Self::shutdown_locked(&mut st);
            return false;
        };
        st.pools.push(pool);
        st.active_pool_idx = 0;
        true
    }

    pub fn reset_pools(&self) {
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(dev_state) = st.dev_state.as_ref() else {
            return;
        };
        let dev = &dev_state.device;
        for &pool in &st.pools {
            if pool != vk::DescriptorPool::null() {
                let _ = unsafe {
                    dev.reset_descriptor_pool(pool, vk::DescriptorPoolResetFlags::empty())
                };
            }
        }
        st.active_pool_idx = 0;
    }

    fn allocate_set_locked(st: &mut GpuGdeflateState) -> Option<vk::DescriptorSet> {
        let dev_state = st.dev_state.as_ref()?;
        let dev = &dev_state.device;
        if st.dsl == vk::DescriptorSetLayout::null() {
            return None;
        }
        let dsls = [st.dsl];
        while st.active_pool_idx < st.pools.len() {
            let pool = st.pools[st.active_pool_idx];
            let ai = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&dsls);
            match unsafe { dev.allocate_descriptor_sets(&ai) } {
                Ok(mut sets) => return sets.pop(),
                Err(vk::Result::ERROR_OUT_OF_POOL_MEMORY | vk::Result::ERROR_FRAGMENTED_POOL) => {
                    st.active_pool_idx += 1;
                }
                Err(_) => return None,
            }
        }
        const SETS_PER_POOL: u32 = 64;
        let ps = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(SETS_PER_POOL * 3)];
        let dp_ci = vk::DescriptorPoolCreateInfo::default()
            .max_sets(SETS_PER_POOL)
            .pool_sizes(&ps);
        let pool = unsafe { dev.create_descriptor_pool(&dp_ci, None) }.ok()?;
        st.active_pool_idx = st.pools.len();
        st.pools.push(pool);
        let ai = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&dsls);
        unsafe { dev.allocate_descriptor_sets(&ai) }
            .ok()
            .and_then(|mut s| s.pop())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_decode(
        &self,
        cmd: vk::CommandBuffer,
        src_buf: vk::Buffer,
        src_offset: u64,
        src_size: u64,
        dst_buf: vk::Buffer,
        dst_offset: u64,
        dst_size: u64,
        status_buf: vk::Buffer,
        status_offset: u64,
        status_size: u64,
        info: &GdeflateTileStreamInfo,
    ) -> bool {
        if cmd == vk::CommandBuffer::null()
            || src_buf == vk::Buffer::null()
            || dst_buf == vk::Buffer::null()
            || status_buf == vk::Buffer::null()
            || info.num_tiles == 0
            || info.num_tiles > u32::MAX as usize
            || info.uncompressed_len > dst_size
        {
            return false;
        }
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if st.pipeline == vk::Pipeline::null() {
            return false;
        }
        let Some(set) = Self::allocate_set_locked(&mut st) else {
            return false;
        };
        let Some(dev_state) = st.dev_state.as_ref() else {
            return false;
        };
        let dev = &dev_state.device;

        let s_info = [vk::DescriptorBufferInfo::default()
            .buffer(src_buf)
            .offset(src_offset)
            .range(src_size)];
        let d_info = [vk::DescriptorBufferInfo::default()
            .buffer(dst_buf)
            .offset(dst_offset)
            .range(dst_size)];
        let st_info = [vk::DescriptorBufferInfo::default()
            .buffer(status_buf)
            .offset(status_offset)
            .range(status_size)];
        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&s_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&d_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(2)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&st_info),
        ];

        let pc = GdeflatePushConstants {
            num_tiles: info.num_tiles as u32,
            out_byte_size: info.uncompressed_len as u32,
            src_byte_size: src_size as u32,
            data_offset: info.data_offset as u32,
        };
        let pc_bytes = unsafe {
            core::slice::from_raw_parts(
                (&pc as *const GdeflatePushConstants).cast::<u8>(),
                core::mem::size_of::<GdeflatePushConstants>(),
            )
        };

        unsafe {
            dev.update_descriptor_sets(&writes, &[]);
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, st.pipeline);
            dev.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::COMPUTE,
                st.pipeline_layout,
                0,
                &[set],
                &[],
            );
            dev.cmd_push_constants(
                cmd,
                st.pipeline_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                pc_bytes,
            );
            dev.cmd_dispatch(cmd, info.num_tiles as u32, 1, 1);
        }
        true
    }
}

impl Drop for GdeflateGpuDecoder {
    fn drop(&mut self) {
        self.shutdown();
    }
}
