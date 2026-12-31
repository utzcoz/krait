// SPDX-License-Identifier: GPL-3.0-only
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

use flate2::write::ZlibEncoder;
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};

pub const GDEFLATE_MAGIC0: u8 = 0x04;
pub const GDEFLATE_MAGIC1: u8 = 0xFB;
pub const GDEFLATE_TILE_SIZE: usize = 64 * 1024;

pub fn zlib_compress_bound(uncompressed_size: u64) -> u64 {
    if uncompressed_size > u32::MAX as u64 {
        return 0;
    }
    uncompressed_size
        .saturating_add(uncompressed_size >> 12)
        .saturating_add(uncompressed_size >> 14)
        .saturating_add(uncompressed_size >> 25)
        .saturating_add(13)
}

pub fn dstorage_zlib_compress(src: &[u8]) -> Option<Vec<u8>> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(src).ok()?;
    enc.finish().ok()
}

pub fn dstorage_zlib_decompress(src: &[u8], dst: &mut [u8]) -> bool {
    let mut dec = Decompress::new(true);
    let status = dec.decompress(src, dst, FlushDecompress::Finish);
    matches!(status, Ok(Status::StreamEnd))
        && dec.total_out() == dst.len() as u64
        && dec.total_in() == src.len() as u64
}

fn raw_deflate_tile(src: &[u8]) -> Option<Vec<u8>> {
    let mut comp = Compress::new(Compression::default(), false);
    let bound = src
        .len()
        .saturating_add(src.len() >> 12)
        .saturating_add(src.len() >> 14)
        .saturating_add(src.len() >> 25)
        .saturating_add(64);
    let mut out = vec![0u8; bound.max(64)];
    let status = comp.compress(src, &mut out, FlushCompress::Finish).ok()?;
    if !matches!(status, Status::StreamEnd) {
        return None;
    }
    out.truncate(comp.total_out() as usize);
    Some(out)
}

fn raw_inflate_tile(src: &[u8], dst: &mut [u8]) -> bool {
    if src.len() > u32::MAX as usize || dst.len() > u32::MAX as usize {
        return false;
    }
    let mut dec = Decompress::new(false);
    let status = dec.decompress(src, dst, FlushDecompress::Finish);
    matches!(status, Ok(Status::StreamEnd)) && dec.total_out() == dst.len() as u64
}

pub fn dstorage_gdeflate_compress(src: &[u8]) -> Option<Vec<u8>> {
    let num_tiles = if src.is_empty() {
        1usize
    } else {
        src.len().div_ceil(GDEFLATE_TILE_SIZE)
    };
    if num_tiles > 0xFFFF {
        return None;
    }
    let rem = src.len() % GDEFLATE_TILE_SIZE;
    let last_tile_size = if src.is_empty() {
        0u32
    } else if rem == 0 {
        GDEFLATE_TILE_SIZE as u32
    } else {
        rem as u32
    };

    let mut tiles = Vec::with_capacity(num_tiles);
    for i in 0..num_tiles {
        let off = i * GDEFLATE_TILE_SIZE;
        let len = if src.is_empty() {
            0
        } else {
            GDEFLATE_TILE_SIZE.min(src.len() - off)
        };
        tiles.push(raw_deflate_tile(&src[off..off + len])?);
    }

    let header_bytes = 8 + num_tiles * 4;
    let mut out = Vec::with_capacity(header_bytes + src.len());
    out.push(GDEFLATE_MAGIC0);
    out.push(GDEFLATE_MAGIC1);
    out.extend_from_slice(&(num_tiles as u16).to_le_bytes());
    out.extend_from_slice(&(last_tile_size & 0x3_FFFF).to_le_bytes());

    let mut rel_off = 0u32;
    for t in &tiles {
        out.extend_from_slice(&rel_off.to_le_bytes());
        let len = u32::try_from(t.len()).ok()?;
        rel_off = rel_off.checked_add(len)?;
    }
    for t in &tiles {
        out.extend_from_slice(t);
    }
    Some(out)
}

pub fn gdeflate_expected_uncompressed_len(src: &[u8]) -> Option<u64> {
    if src.len() < 12 || src[0] != GDEFLATE_MAGIC0 || src[1] != GDEFLATE_MAGIC1 {
        return None;
    }
    let num_tiles = u16::from_le_bytes([src[2], src[3]]) as u64;
    if num_tiles == 0 {
        return None;
    }
    let last_tile_size = u32::from_le_bytes([src[4], src[5], src[6], src[7]]) & 0x3_FFFF;
    if last_tile_size as usize > GDEFLATE_TILE_SIZE {
        return None;
    }
    Some((num_tiles - 1) * (GDEFLATE_TILE_SIZE as u64) + (last_tile_size as u64))
}

pub fn dstorage_gdeflate_decompress(src: &[u8], dst: &mut [u8]) -> bool {
    if src.len() < 12 || src[0] != GDEFLATE_MAGIC0 || src[1] != GDEFLATE_MAGIC1 {
        return false;
    }
    let num_tiles = u16::from_le_bytes([src[2], src[3]]) as usize;
    if num_tiles == 0 {
        return false;
    }
    let last_tile_size = (u32::from_le_bytes([src[4], src[5], src[6], src[7]]) & 0x3_FFFF) as usize;
    if last_tile_size > GDEFLATE_TILE_SIZE {
        return false;
    }
    let header_bytes = 8 + num_tiles * 4;
    if src.len() < header_bytes {
        return false;
    }
    let Some(expected_len) = (num_tiles - 1)
        .checked_mul(GDEFLATE_TILE_SIZE)
        .and_then(|base| base.checked_add(last_tile_size))
    else {
        return false;
    };
    if expected_len > dst.len() {
        return false;
    }

    let payload_size = src.len() - header_bytes;
    if payload_size > u32::MAX as usize {
        return false;
    }
    let payload = &src[header_bytes..];

    let mut offsets = Vec::with_capacity(num_tiles + 1);
    for i in 0..num_tiles {
        let base = 8 + i * 4;
        let off =
            u32::from_le_bytes([src[base], src[base + 1], src[base + 2], src[base + 3]]) as usize;
        if off > payload_size || (i > 0 && off < offsets[i - 1]) {
            return false;
        }
        offsets.push(off);
    }
    if payload_size < offsets[num_tiles - 1] {
        return false;
    }
    offsets.push(payload_size);

    let out_slice = &mut dst[..expected_len];
    if num_tiles == 1 {
        return raw_inflate_tile(&payload[offsets[0]..offsets[1]], out_slice);
    }
    if expected_len < 64 * 1024 {
        for (idx, chunk) in out_slice.chunks_mut(GDEFLATE_TILE_SIZE).enumerate() {
            if !raw_inflate_tile(&payload[offsets[idx]..offsets[idx + 1]], chunk) {
                return false;
            }
        }
        return true;
    }

    let all_ok = AtomicBool::new(true);
    let worker_count = num_tiles.min(4);
    let tile_chunks: Vec<&mut [u8]> = out_slice.chunks_mut(GDEFLATE_TILE_SIZE).collect();
    // Wrap disjoint slices for round-robin parallel tile decoding inside thread::scope.
    let mut buckets: Vec<Vec<(usize, &mut [u8])>> = (0..worker_count).map(|_| Vec::new()).collect();
    for (idx, chunk) in tile_chunks.into_iter().enumerate() {
        buckets[idx % worker_count].push((idx, chunk));
    }

    std::thread::scope(|scope| {
        for bucket in buckets {
            let offsets_ref = &offsets;
            let ok_ref = &all_ok;
            scope.spawn(move || {
                for (idx, chunk) in bucket {
                    let c_off = offsets_ref[idx];
                    let c_end = offsets_ref[idx + 1];
                    if !raw_inflate_tile(&payload[c_off..c_end], chunk) {
                        ok_ref.store(false, Ordering::Release);
                    }
                }
            });
        }
    });

    all_ok.load(Ordering::Acquire)
}
