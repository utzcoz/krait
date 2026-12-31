// SPDX-License-Identifier: GPL-3.0-only
#![allow(clippy::missing_safety_doc)]

pub mod abi;
pub mod bcpack;
pub mod codecs;
pub mod gdeflate;
pub mod io_uring_backend;
pub mod queue;

pub use abi::*;
pub use bcpack::{
    bcpack_decode_cpu, bcpack_encode, bcpack_parse_header, bcpack_validate_packet,
    BcpackGpuDecoder, BcpackHeader, BcpackStreamEntry,
};
pub use codecs::{
    dstorage_gdeflate_compress, dstorage_gdeflate_decompress, dstorage_zlib_compress,
    dstorage_zlib_decompress, gdeflate_expected_uncompressed_len, zlib_compress_bound,
    GDEFLATE_TILE_SIZE,
};
pub use gdeflate::{
    gdeflate_compress, gdeflate_compress_bound, gdeflate_compress_with_btype,
    gdeflate_decompress_cpu, gdeflate_decompress_tile, gdeflate_encode_tile,
    gdeflate_encode_tile_with_btype, gdeflate_parse_header, gdeflate_tile_span, GdeflateBlockType,
    GdeflateGpuDecoder, GdeflateTileStreamInfo, GDEFLATE_ID, GDEFLATE_MAGIC, GDEFLATE_NUM_STREAMS,
    GDEFLATE_TILE_SIZE_IDX_64K,
};
pub use io_uring_backend::{
    dstorage_last_read_used_fixed_buffers, dstorage_last_read_used_io_uring, IoUringBackend,
};
pub use queue::{
    dstorage_get_execution_order, dstorage_last_parallel_batch_size,
    dstorage_reset_execution_order, DStorageCancelRequestsWithTag, DStorageCloseFile,
    DStorageCodecCompressBuffer, DStorageCodecCompressBufferBound, DStorageCodecDecompressBuffer,
    DStorageCreateCompressionCodec, DStorageCreateQueue, DStorageCreateStatusArray,
    DStorageEnqueueRequest, DStorageEnqueueSignal, DStorageEnqueueStatus, DStorageGetFactory,
    DStorageGetHResult, DStorageIsComplete, DStorageOpenFile, DStorageReleaseCodec,
    DStorageReleaseFactory, DStorageReleaseQueue, DStorageReleaseStatusArray,
    DStorageRetrieveErrorRecord, DStorageSetConfiguration, DStorageSetConfiguration1,
    DStorageSetStagingBufferSize, DStorageSubmit,
};
