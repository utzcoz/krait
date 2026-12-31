// SPDX-License-Identifier: GPL-3.0-only
use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::{Compression, Decompress, FlushDecompress, Status};

pub use crate::gdeflate::GDEFLATE_TILE_SIZE;
use crate::gdeflate::{
    gdeflate_compress, gdeflate_decompress_cpu, gdeflate_parse_header, GDEFLATE_ID, GDEFLATE_MAGIC,
};

pub const GDEFLATE_MAGIC0: u8 = GDEFLATE_ID;
pub const GDEFLATE_MAGIC1: u8 = GDEFLATE_MAGIC;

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

pub fn dstorage_gdeflate_compress(src: &[u8]) -> Option<Vec<u8>> {
    gdeflate_compress(src)
}

pub fn gdeflate_expected_uncompressed_len(src: &[u8]) -> Option<u64> {
    gdeflate_parse_header(src).map(|info| info.uncompressed_len)
}

pub fn dstorage_gdeflate_decompress(src: &[u8], dst: &mut [u8]) -> bool {
    gdeflate_decompress_cpu(src, dst)
}
