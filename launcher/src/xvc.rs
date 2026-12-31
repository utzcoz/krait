// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

pub const PAGE_SIZE: usize = 0x1000;
const HEADER_PAGES: u64 = 3;
const XVD_MAGIC: &[u8; 8] = b"msft-xvd";
const HASH_ENTRY_LEN: usize = 24;
const HASH_ENTRIES_PER_PAGE: u64 = (PAGE_SIZE / HASH_ENTRY_LEN) as u64; // 170
const XVC_INFO_SIZE: u64 = 0xDA8; // 3496 bytes
const XVC_REGION_HEADER_SIZE: usize = 128;
const XVC_MAX_KEYS: usize = 0xC0;

pub const XVD_FLAG_READ_ONLY: u32 = 1 << 0;
pub const XVD_FLAG_ENCRYPTION_DISABLED: u32 = 1 << 1;
pub const XVD_FLAG_DATA_INTEGRITY_DISABLED: u32 = 1 << 2;
pub const XVD_FLAG_LEGACY_SECTOR_SIZE: u32 = 1 << 3;
pub const XVD_FLAG_RESILIENCY_ENABLED: u32 = 1 << 4;
pub const XVD_FLAG_SRA_READ_ONLY: u32 = 1 << 5;
pub const XVD_FLAG_REGION_ID_IN_XTS: u32 = 1 << 6;
pub const XVD_FLAG_ERA_SPECIFIC: u32 = 1 << 7;

// =============================================================================
// FIPS 197 AES-128 & IEEE 1619-2007 AES-128-XTS
// =============================================================================

const AES_SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const AES_INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7, 0xfb,
    0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e, 0x43, 0x44, 0xc4, 0xde, 0xe9, 0xcb,
    0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42, 0xfa, 0xc3, 0x4e,
    0x08, 0x2e, 0xa1, 0x66, 0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49, 0x6d, 0x8b, 0xd1, 0x25,
    0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c, 0xcc, 0x5d, 0x65, 0xb6, 0x92,
    0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15, 0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84,
    0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a, 0xf7, 0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06,
    0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02, 0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b,
    0x3a, 0x91, 0x11, 0x41, 0x4f, 0x67, 0xdc, 0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73,
    0x96, 0xac, 0x74, 0x22, 0xe7, 0xad, 0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8, 0x1c, 0x75, 0xdf, 0x6e,
    0x47, 0xf1, 0x1a, 0x71, 0x1d, 0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b,
    0xfc, 0x56, 0x3e, 0x4b, 0xc6, 0xd2, 0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4,
    0x1f, 0xdd, 0xa8, 0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f,
    0x60, 0x51, 0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef,
    0xa0, 0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb, 0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61,
    0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c, 0x7d,
];

const AES_RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

#[inline]
fn xtime(x: u8) -> u8 {
    (x << 1) ^ if (x & 0x80) != 0 { 0x1b } else { 0 }
}

#[inline]
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    p
}

#[derive(Clone)]
pub struct Aes128 {
    round_keys: [[u8; 16]; 11],
}

impl Aes128 {
    pub fn new(key: &[u8; 16]) -> Self {
        let mut round_keys = [[0u8; 16]; 11];
        round_keys[0] = *key;
        for (i, &rcon) in AES_RCON.iter().enumerate() {
            let prev = round_keys[i];
            let mut next = [0u8; 16];
            let t = [
                AES_SBOX[prev[13] as usize] ^ rcon,
                AES_SBOX[prev[14] as usize],
                AES_SBOX[prev[15] as usize],
                AES_SBOX[prev[12] as usize],
            ];
            for j in 0..4 {
                next[j] = prev[j] ^ t[j];
            }
            for j in 4..16 {
                next[j] = prev[j] ^ next[j - 4];
            }
            round_keys[i + 1] = next;
        }
        Self { round_keys }
    }

    pub fn encrypt_block(&self, block: &mut [u8; 16]) {
        add_round_key(block, &self.round_keys[0]);
        for rk in &self.round_keys[1..10] {
            sub_bytes(block);
            shift_rows(block);
            mix_columns(block);
            add_round_key(block, rk);
        }
        sub_bytes(block);
        shift_rows(block);
        add_round_key(block, &self.round_keys[10]);
    }

    pub fn decrypt_block(&self, block: &mut [u8; 16]) {
        add_round_key(block, &self.round_keys[10]);
        for rk in self.round_keys[1..10].iter().rev() {
            inv_shift_rows(block);
            inv_sub_bytes(block);
            add_round_key(block, rk);
            inv_mix_columns(block);
        }
        inv_shift_rows(block);
        inv_sub_bytes(block);
        add_round_key(block, &self.round_keys[0]);
    }
}

fn add_round_key(s: &mut [u8; 16], rk: &[u8; 16]) {
    for (b, k) in s.iter_mut().zip(rk.iter()) {
        *b ^= *k;
    }
}

fn sub_bytes(s: &mut [u8; 16]) {
    for b in s.iter_mut() {
        *b = AES_SBOX[*b as usize];
    }
}

fn inv_sub_bytes(s: &mut [u8; 16]) {
    for b in s.iter_mut() {
        *b = AES_INV_SBOX[*b as usize];
    }
}

fn shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    s[1] = t[5];
    s[5] = t[9];
    s[9] = t[13];
    s[13] = t[1];

    s[2] = t[10];
    s[6] = t[14];
    s[10] = t[2];
    s[14] = t[6];

    s[3] = t[15];
    s[7] = t[3];
    s[11] = t[7];
    s[15] = t[11];
}

fn inv_shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    s[5] = t[1];
    s[9] = t[5];
    s[13] = t[9];
    s[1] = t[13];

    s[10] = t[2];
    s[14] = t[6];
    s[2] = t[10];
    s[6] = t[14];

    s[15] = t[3];
    s[3] = t[7];
    s[7] = t[11];
    s[11] = t[15];
}

fn mix_columns(s: &mut [u8; 16]) {
    for col in s.as_chunks_mut::<4>().0 {
        let (a0, a1, a2, a3) = (col[0], col[1], col[2], col[3]);
        col[0] = xtime(a0) ^ xtime(a1) ^ a1 ^ a2 ^ a3;
        col[1] = a0 ^ xtime(a1) ^ xtime(a2) ^ a2 ^ a3;
        col[2] = a0 ^ a1 ^ xtime(a2) ^ xtime(a3) ^ a3;
        col[3] = xtime(a0) ^ a0 ^ a1 ^ a2 ^ xtime(a3);
    }
}

fn inv_mix_columns(s: &mut [u8; 16]) {
    for col in s.as_chunks_mut::<4>().0 {
        let (a0, a1, a2, a3) = (col[0], col[1], col[2], col[3]);
        col[0] = gf_mul(a0, 14) ^ gf_mul(a1, 11) ^ gf_mul(a2, 13) ^ gf_mul(a3, 9);
        col[1] = gf_mul(a0, 9) ^ gf_mul(a1, 14) ^ gf_mul(a2, 11) ^ gf_mul(a3, 13);
        col[2] = gf_mul(a0, 13) ^ gf_mul(a1, 9) ^ gf_mul(a2, 14) ^ gf_mul(a3, 11);
        col[3] = gf_mul(a0, 11) ^ gf_mul(a1, 13) ^ gf_mul(a2, 9) ^ gf_mul(a3, 14);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct XtsTweak([u8; 16]);

impl XtsTweak {
    pub fn new(data_unit: u32, region_id_for_xts: u32, vduid_raw: &[u8; 16]) -> Self {
        let mut buf = [0u8; 16];
        buf[0..4].copy_from_slice(&data_unit.to_le_bytes());
        buf[4..8].copy_from_slice(&region_id_for_xts.to_le_bytes());
        buf[8..16].copy_from_slice(&vduid_raw[0..8]);
        Self(buf)
    }

    fn encrypt(&self, tweak_cipher: &Aes128) -> u128 {
        let mut block = self.0;
        tweak_cipher.encrypt_block(&mut block);
        u128::from_le_bytes(block)
    }
}

#[inline]
const fn gf_mul_x(n: u128) -> u128 {
    let mask = (n >> 127).wrapping_neg() & 0x87;
    (n << 1) ^ mask
}

/// Decrypt a 4 KiB page using IEEE 1619-2007 AES-128-XTS.
/// CIK layout matches Xodus / XvdTool: bytes `0..16` = tweak key, `16..32` = data key.
pub fn decrypt_page_xts(
    page: &mut [u8; PAGE_SIZE],
    tweak: XtsTweak,
    tweak_cipher: &Aes128,
    data_cipher: &Aes128,
) {
    let mut t = tweak.encrypt(tweak_cipher);
    for chunk in page.as_chunks_mut::<16>().0 {
        let mut v = u128::from_le_bytes(*chunk) ^ t;
        let mut tmp = v.to_le_bytes();
        data_cipher.decrypt_block(&mut tmp);
        v = u128::from_le_bytes(tmp) ^ t;
        *chunk = v.to_le_bytes();
        t = gf_mul_x(t);
    }
}

/// Encrypt a 4 KiB page using IEEE 1619-2007 AES-128-XTS.
#[cfg(test)]
fn encrypt_page_xts(
    page: &mut [u8; PAGE_SIZE],
    tweak: XtsTweak,
    tweak_cipher: &Aes128,
    data_cipher: &Aes128,
) {
    let mut t = tweak.encrypt(tweak_cipher);
    for chunk in page.as_chunks_mut::<16>().0 {
        let mut v = u128::from_le_bytes(*chunk) ^ t;
        let mut tmp = v.to_le_bytes();
        data_cipher.encrypt_block(&mut tmp);
        v = u128::from_le_bytes(tmp) ^ t;
        *chunk = v.to_le_bytes();
        t = gf_mul_x(t);
    }
}

// =============================================================================
// Binary Helpers & GUID Formatting
// =============================================================================

fn read_u16_le(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn read_u64_le(bytes: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        bytes[off],
        bytes[off + 1],
        bytes[off + 2],
        bytes[off + 3],
        bytes[off + 4],
        bytes[off + 5],
        bytes[off + 6],
        bytes[off + 7],
    ])
}

pub fn format_guid_le(raw: &[u8; 16]) -> String {
    let d1 = read_u32_le(raw, 0);
    let d2 = read_u16_le(raw, 4);
    let d3 = read_u16_le(raw, 6);
    format!(
        "{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15]
    )
}

fn decode_utf16le_trimmed(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let u = u16::from_le_bytes(*pair);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

fn format_ascii_trimmed(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

pub fn format_volume_flags(flags: u32) -> String {
    let mut names = Vec::new();
    if (flags & XVD_FLAG_READ_ONLY) != 0 {
        names.push("READ_ONLY");
    }
    if (flags & XVD_FLAG_ENCRYPTION_DISABLED) != 0 {
        names.push("ENCRYPTION_DISABLED");
    }
    if (flags & XVD_FLAG_DATA_INTEGRITY_DISABLED) != 0 {
        names.push("DATA_INTEGRITY_DISABLED");
    }
    if (flags & XVD_FLAG_LEGACY_SECTOR_SIZE) != 0 {
        names.push("LEGACY_SECTOR_SIZE");
    }
    if (flags & XVD_FLAG_RESILIENCY_ENABLED) != 0 {
        names.push("RESILIENCY_ENABLED");
    }
    if (flags & XVD_FLAG_SRA_READ_ONLY) != 0 {
        names.push("SRA_READ_ONLY");
    }
    if (flags & XVD_FLAG_REGION_ID_IN_XTS) != 0 {
        names.push("REGION_ID_IN_XTS");
    }
    if (flags & XVD_FLAG_ERA_SPECIFIC) != 0 {
        names.push("ERA_SPECIFIC");
    }
    if names.is_empty() {
        "NONE".to_owned()
    } else {
        names.join(" | ")
    }
}

// =============================================================================
// XVD / XVC Structures, Layout, & Hash Tree Math
// =============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XvdFullHeader {
    pub volume_flags: u32,
    pub format_version: u32,
    pub drive_size: u64,
    pub vduid_raw: [u8; 16],
    pub uduid_raw: [u8; 16],
    pub xvd_type: u32,
    pub xvd_content_type: u32,
    pub embedded_xvd_length: u64,
    pub user_data_length: u64,
    pub xvc_data_length: u64,
    pub dynamic_header_length: u64,
    pub block_size: u32,
    pub sandbox_id: String,
    pub product_id_raw: [u8; 16],
    pub mutable_page_count: u64,
    pub odk_keyslot_id: u32,
}

impl XvdFullHeader {
    pub fn is_encrypted(&self) -> bool {
        (self.volume_flags & XVD_FLAG_ENCRYPTION_DISABLED) == 0
    }

    pub fn is_data_integrity_enabled(&self) -> bool {
        (self.volume_flags & XVD_FLAG_DATA_INTEGRITY_DISABLED) == 0
    }

    pub fn is_resilient(&self) -> bool {
        (self.volume_flags & XVD_FLAG_RESILIENCY_ENABLED) != 0
    }

    pub fn is_region_id_in_xts(&self) -> bool {
        (self.volume_flags & XVD_FLAG_REGION_ID_IN_XTS) != 0
    }

    pub fn logical_sector_size(&self) -> u64 {
        if (self.volume_flags & XVD_FLAG_LEGACY_SECTOR_SIZE) != 0 {
            512
        } else {
            4096
        }
    }

    pub fn vduid(&self) -> String {
        format_guid_le(&self.vduid_raw)
    }

    pub fn product_id(&self) -> String {
        format_guid_le(&self.product_id_raw)
    }

    pub fn xvd_type_name(&self) -> &'static str {
        match self.xvd_type {
            0 => "Fixed",
            1 => "Dynamic",
            _ => "Unknown",
        }
    }

    pub fn hashed_page_count(&self) -> u64 {
        self.user_data_length
            .div_ceil(PAGE_SIZE as u64)
            .saturating_add(self.xvc_data_length.div_ceil(PAGE_SIZE as u64))
            .saturating_add(self.dynamic_header_length.div_ceil(PAGE_SIZE as u64))
            .saturating_add(self.drive_size.div_ceil(PAGE_SIZE as u64))
    }

    pub fn layout(&self) -> XvdLayout {
        let mut cur_page = HEADER_PAGES;
        let mut take = |bytes: u64| -> (u64, u64) {
            let start = cur_page.saturating_mul(PAGE_SIZE as u64);
            cur_page = cur_page.saturating_add(bytes.div_ceil(PAGE_SIZE as u64));
            (start, bytes)
        };

        let embedded_xvd = take(self.embedded_xvd_length);
        let mutable_data = take(self.mutable_page_count.saturating_mul(PAGE_SIZE as u64));
        let (hash_levels, hash_pages) = if self.is_data_integrity_enabled() {
            calculate_hash_tree_pages(self.hashed_page_count(), self.is_resilient())
        } else {
            (0, 0)
        };
        let hash_tree = take(hash_pages.saturating_mul(PAGE_SIZE as u64));
        let user_data = take(self.user_data_length);
        let xvc_info = take(self.xvc_data_length);
        let dynamic_header = take(self.dynamic_header_length);
        let drive_data = take(self.drive_size);

        XvdLayout {
            embedded_xvd_offset: embedded_xvd.0,
            mutable_data_offset: mutable_data.0,
            hash_tree_offset: hash_tree.0,
            hash_tree_levels: hash_levels,
            hash_tree_pages: hash_pages,
            user_data_offset: user_data.0,
            xvc_info_offset: xvc_info.0,
            xvc_info_length: xvc_info.1,
            dynamic_header_offset: dynamic_header.0,
            drive_data_offset: drive_data.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XvdLayout {
    pub embedded_xvd_offset: u64,
    pub mutable_data_offset: u64,
    pub hash_tree_offset: u64,
    pub hash_tree_levels: u32,
    pub hash_tree_pages: u64,
    pub user_data_offset: u64,
    pub xvc_info_offset: u64,
    pub xvc_info_length: u64,
    pub dynamic_header_offset: u64,
    pub drive_data_offset: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XvcRegionInfo {
    pub region_id: u32,
    pub key_id: Option<u8>,
    pub flags: u32,
    pub first_segment_index: u32,
    pub description: String,
    pub offset: u64,
    pub length: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XvcMetadata {
    pub content_id: String,
    pub version: u32,
    pub region_count: u32,
    pub key_count: u16,
    pub keys: BTreeMap<u8, [u8; 16]>,
    pub regions: Vec<XvcRegionInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XvcInspectionReport {
    pub header: XvdFullHeader,
    pub layout: XvdLayout,
    pub xvc: Option<XvcMetadata>,
}

/// Compute `(level_count, total_pages)` for an XVD hash tree covering `hashed_pages`.
pub fn calculate_hash_tree_pages(hashed_pages: u64, resilient: bool) -> (u32, u64) {
    if hashed_pages == 0 {
        return (0, 0);
    }
    let mut levels = 1u32;
    let mut total_pages = hashed_pages.div_ceil(HASH_ENTRIES_PER_PAGE);
    if total_pages > 1 {
        let mut level_pages = 2u64;
        while level_pages > 1 && levels < 4 {
            let divisor = HASH_ENTRIES_PER_PAGE.saturating_pow(levels + 1);
            level_pages = hashed_pages.div_ceil(divisor);
            levels += 1;
            total_pages = total_pages.saturating_add(level_pages);
        }
    }
    if resilient {
        total_pages = total_pages.saturating_mul(2);
    }
    (levels, total_pages)
}

/// Return `(hash_page_index, entry_index)` in Level 0 for `rel_page` relative to `user_data`.
pub fn hash_block_and_entry_for_page(
    hashed_pages: u64,
    hash_tree_levels: u32,
    resilient: bool,
    rel_page: u64,
) -> (u64, usize) {
    let entry_idx = (rel_page % HASH_ENTRIES_PER_PAGE) as usize;
    let mut hash_page = rel_page / HASH_ENTRIES_PER_PAGE;
    let mut remaining = hash_tree_levels.saturating_sub(1);

    if remaining > 0 {
        hash_page = hash_page.saturating_add(hashed_pages.div_ceil(HASH_ENTRIES_PER_PAGE.pow(2)));
        remaining -= 1;
    }
    if remaining > 0 {
        hash_page = hash_page.saturating_add(hashed_pages.div_ceil(HASH_ENTRIES_PER_PAGE.pow(3)));
        remaining -= 1;
    }
    if remaining > 0 {
        hash_page = hash_page.saturating_add(hashed_pages.div_ceil(HASH_ENTRIES_PER_PAGE.pow(4)));
    }
    if resilient {
        hash_page = hash_page.saturating_mul(2);
    }
    (hash_page, entry_idx)
}

pub fn parse_xvd_full_header(buf: &[u8]) -> Result<XvdFullHeader, String> {
    if buf.len() < PAGE_SIZE {
        return Err("buffer smaller than 4 KiB XVD header page".into());
    }
    if &buf[0x200..0x208] != XVD_MAGIC {
        return Err("missing msft-xvd magic at offset 0x200".into());
    }
    let mut vduid_raw = [0u8; 16];
    vduid_raw.copy_from_slice(&buf[0x220..0x230]);
    let mut uduid_raw = [0u8; 16];
    uduid_raw.copy_from_slice(&buf[0x230..0x240]);
    let mut product_id_raw = [0u8; 16];
    product_id_raw.copy_from_slice(&buf[0x39C..0x3AC]);

    Ok(XvdFullHeader {
        volume_flags: read_u32_le(buf, 0x208),
        format_version: read_u32_le(buf, 0x20C),
        drive_size: read_u64_le(buf, 0x218),
        vduid_raw,
        uduid_raw,
        xvd_type: read_u32_le(buf, 0x280),
        xvd_content_type: read_u32_le(buf, 0x284),
        embedded_xvd_length: u64::from(read_u32_le(buf, 0x288)),
        user_data_length: u64::from(read_u32_le(buf, 0x28C)),
        xvc_data_length: u64::from(read_u32_le(buf, 0x290)),
        dynamic_header_length: u64::from(read_u32_le(buf, 0x294)),
        block_size: read_u32_le(buf, 0x298),
        sandbox_id: format_ascii_trimmed(&buf[0x38C..0x39C]),
        product_id_raw,
        mutable_page_count: u64::from(buf[0x470]),
        odk_keyslot_id: read_u32_le(buf, 0x49C),
    })
}

fn parse_xvc_metadata<R: Read + Seek>(
    reader: &mut R,
    layout: &XvdLayout,
) -> Result<Option<XvcMetadata>, String> {
    if layout.xvc_info_length < XVC_INFO_SIZE {
        return Ok(None);
    }
    reader
        .seek(SeekFrom::Start(layout.xvc_info_offset))
        .map_err(|e| format!("failed to seek to XvcInfo: {e}"))?;
    let mut info = vec![0u8; XVC_INFO_SIZE as usize];
    reader
        .read_exact(&mut info)
        .map_err(|e| format!("failed to read XvcInfo: {e}"))?;

    let mut content_id_raw = [0u8; 16];
    content_id_raw.copy_from_slice(&info[0..16]);

    let mut keys = BTreeMap::new();
    for idx in 0..XVC_MAX_KEYS {
        let base = 0x10 + idx * 16;
        let mut guid = [0u8; 16];
        guid.copy_from_slice(&info[base..base + 16]);
        if guid.iter().any(|&b| b != 0) {
            keys.insert(idx as u8, guid);
        }
    }

    let version = read_u32_le(&info, 0xD10);
    let region_count = read_u32_le(&info, 0xD14);
    let key_count = read_u16_le(&info, 0xD1E);

    let mut regions = Vec::new();
    if version >= 1 {
        let max_regions =
            ((layout.xvc_info_length - XVC_INFO_SIZE) / XVC_REGION_HEADER_SIZE as u64) as usize;
        let count = (region_count as usize).min(max_regions);
        let mut rbuf = [0u8; XVC_REGION_HEADER_SIZE];
        for _ in 0..count {
            reader
                .read_exact(&mut rbuf)
                .map_err(|e| format!("failed to read XVC region header: {e}"))?;
            let raw_key_id = read_u16_le(&rbuf, 4);
            let key_id = if (raw_key_id as usize) < XVC_MAX_KEYS {
                Some(raw_key_id as u8)
            } else {
                None
            };
            regions.push(XvcRegionInfo {
                region_id: read_u32_le(&rbuf, 0),
                key_id,
                flags: read_u32_le(&rbuf, 8),
                first_segment_index: read_u32_le(&rbuf, 12),
                description: decode_utf16le_trimmed(&rbuf[16..80]),
                offset: read_u64_le(&rbuf, 80),
                length: read_u64_le(&rbuf, 88),
            });
        }
    }

    Ok(Some(XvcMetadata {
        content_id: format_guid_le(&content_id_raw),
        version,
        region_count,
        key_count,
        keys,
        regions,
    }))
}

pub fn inspect_xvc_file(path: &Path) -> Result<XvcInspectionReport, String> {
    let mut file =
        File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let mut hdr_buf = [0u8; PAGE_SIZE];
    file.read_exact(&mut hdr_buf)
        .map_err(|e| format!("failed to read header from {}: {e}", path.display()))?;
    let header = parse_xvd_full_header(&hdr_buf)?;
    let layout = header.layout();
    let xvc = parse_xvc_metadata(&mut file, &layout)?;
    Ok(XvcInspectionReport {
        header,
        layout,
        xvc,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFormat {
    XvdV1,
    Msixvc2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Msixvc2Info {
    pub magic: String,
    pub version: u32,
    pub flags: u32,
    pub segment_count: u32,
    pub file_size: u64,
    pub encrypted: bool,
    pub header_offset: usize,
}

#[derive(Debug, Clone)]
pub enum PackageInspection {
    XvdV1(Box<XvcInspectionReport>),
    Msixvc2(Msixvc2Info),
}

fn detect_msixvc2_magic(buf: &[u8]) -> Option<(usize, &'static str)> {
    for &off in &[0usize, 0x200usize] {
        if buf.len() >= off + 8 {
            if &buf[off..off + 7] == b"MSIXVC2" || &buf[off..off + 7] == b"msixvc2" {
                return Some((off, "MSIXVC2"));
            }
            if &buf[off..off + 4] == b"XVC2" || &buf[off..off + 4] == b"xvc2" {
                return Some((off, "XVC2"));
            }
        }
    }
    None
}

pub fn parse_msixvc2_header(
    buf: &[u8],
    file_size: u64,
    is_msixvc2_ext: bool,
) -> Option<Msixvc2Info> {
    if let Some((off, magic)) = detect_msixvc2_magic(buf) {
        let base = off + 8;
        let version = if buf.len() >= base + 4 {
            read_u32_le(buf, base)
        } else {
            2
        };
        let flags = if buf.len() >= base + 8 {
            read_u32_le(buf, base + 4)
        } else {
            0
        };
        let segment_count = if buf.len() >= base + 12 {
            read_u32_le(buf, base + 8)
        } else {
            0
        };
        let encrypted = (flags & 1) != 0;
        return Some(Msixvc2Info {
            magic: magic.to_owned(),
            version,
            flags,
            segment_count,
            file_size,
            encrypted,
            header_offset: off,
        });
    }
    if buf.len() >= 0x210 && &buf[0x200..0x208] == XVD_MAGIC {
        let format_version = read_u32_le(buf, 0x20C);
        if format_version >= 4 {
            let flags = read_u32_le(buf, 0x208);
            let segment_count = if buf.len() >= 0x29C {
                read_u32_le(buf, 0x298)
            } else {
                0
            };
            let encrypted = (flags & XVD_FLAG_ENCRYPTION_DISABLED) == 0;
            return Some(Msixvc2Info {
                magic: "msft-xvd".to_owned(),
                version: format_version,
                flags,
                segment_count,
                file_size,
                encrypted,
                header_offset: 0x200,
            });
        }
    }
    if is_msixvc2_ext && buf.len() >= 16 {
        return Some(Msixvc2Info {
            magic: "ext:.msixvc2".to_owned(),
            version: read_u32_le(buf, 8),
            flags: read_u32_le(buf, 12),
            segment_count: 0,
            file_size,
            encrypted: false,
            header_offset: 0,
        });
    }
    None
}

pub fn inspect_package_auto(path: &Path) -> Result<PackageInspection, String> {
    let mut file =
        File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut hdr_buf = [0u8; PAGE_SIZE];
    let mut total = 0usize;
    while total < hdr_buf.len() {
        match file.read(&mut hdr_buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("failed to read {}: {e}", path.display())),
        }
    }
    let slice = &hdr_buf[..total];
    let is_msixvc2_ext = path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("msixvc2"));
    if let Some(info) = parse_msixvc2_header(slice, file_size, is_msixvc2_ext) {
        return Ok(PackageInspection::Msixvc2(info));
    }
    let header = parse_xvd_full_header(slice)?;
    let layout = header.layout();
    let xvc = parse_xvc_metadata(&mut file, &layout)?;
    Ok(PackageInspection::XvdV1(Box::new(XvcInspectionReport {
        header,
        layout,
        xvc,
    })))
}

pub fn format_msixvc2_report(info: &Msixvc2Info) -> String {
    format!(
        "Format:         MSIXVC2 (content-based segmented package)\n\
         Magic:          {} (offset 0x{:x})\n\
         Format Version: {}\n\
         Flags:          0x{:08x}\n\
         Segments:       {}\n\
         Encrypted:      {}\n\
         File Size:      {} bytes\n\
         Note:           MSIXVC2 per-segment extraction requires Gaming Services / makepkg /msixvc2 tooling.\n",
        info.magic,
        info.header_offset,
        info.version,
        info.flags,
        info.segment_count,
        if info.encrypted { "yes" } else { "no" },
        info.file_size
    )
}

// =============================================================================
// User-Supplied CIK Store & Transparent XVD Drive Reader
// =============================================================================

#[derive(Default, Debug, Clone)]
pub struct CikStore {
    by_guid: HashMap<[u8; 16], [u8; 32]>,
    fallback: Option<[u8; 32]>,
}

impl CikStore {
    pub fn load_path(path: &Path) -> Result<Self, String> {
        let mut store = Self::default();
        if path.is_dir() {
            let entries = fs::read_dir(path)
                .map_err(|e| format!("failed to read CIK directory {}: {e}", path.display()))?;
            let mut loaded = 0usize;
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("cik"))
                {
                    store.load_single_file(&p)?;
                    loaded += 1;
                }
            }
            if loaded == 0 {
                return Err(format!("no .cik files found in {}", path.display()));
            }
        } else if path.is_file() {
            store.load_single_file(path)?;
        } else {
            return Err(format!("CIK path does not exist: {}", path.display()));
        }
        Ok(store)
    }

    fn load_single_file(&mut self, path: &Path) -> Result<(), String> {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read CIK file {}: {e}", path.display()))?;
        match bytes.len() {
            48 => {
                let mut guid = [0u8; 16];
                let mut key = [0u8; 32];
                guid.copy_from_slice(&bytes[0..16]);
                key.copy_from_slice(&bytes[16..48]);
                self.by_guid.insert(guid, key);
                if self.fallback.is_none() && self.by_guid.len() == 1 {
                    self.fallback = Some(key);
                } else if self.by_guid.len() > 1 {
                    self.fallback = None;
                }
                Ok(())
            }
            32 => {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes[0..32]);
                self.fallback = Some(key);
                Ok(())
            }
            other => Err(format!(
                "invalid CIK file {} ({other} bytes; expected 48-byte UUID+key or 32-byte raw key)",
                path.display()
            )),
        }
    }

    fn lookup(&self, key_guid: Option<&[u8; 16]>) -> Option<[u8; 32]> {
        if let Some(g) = key_guid {
            if let Some(k) = self.by_guid.get(g) {
                return Some(*k);
            }
        }
        self.fallback
    }
}

struct XvdDriveReader<R: Read + Seek> {
    inner: R,
    header: XvdFullHeader,
    layout: XvdLayout,
    xvc: Option<XvcMetadata>,
    ciks: CikStore,
    pos: u64,
    cached_page_idx: Option<u64>,
    cached_page: [u8; PAGE_SIZE],
    ciphers: HashMap<[u8; 32], (Aes128, Aes128)>,
}

impl<R: Read + Seek> XvdDriveReader<R> {
    fn new(
        mut inner: R,
        header: XvdFullHeader,
        layout: XvdLayout,
        xvc: Option<XvcMetadata>,
        ciks: CikStore,
    ) -> Result<Self, String> {
        if header.xvd_type != 0 {
            return Err(format!(
                "unsupported dynamic XVD type ({}); only fixed XVD/XVC volumes are supported",
                header.xvd_type
            ));
        }
        let file_len = inner
            .seek(SeekFrom::End(0))
            .map_err(|e| format!("failed to determine XVD file length: {e}"))?;
        inner
            .seek(SeekFrom::Start(0))
            .map_err(|e| format!("failed to rewind XVD reader: {e}"))?;
        let drive_end = layout
            .drive_data_offset
            .checked_add(header.drive_size)
            .ok_or("XVD drive data offset/size overflow")?;
        if drive_end > file_len {
            return Err("XVD drive data extends past end of file".into());
        }
        Ok(Self {
            inner,
            header,
            layout,
            xvc,
            ciks,
            pos: 0,
            cached_page_idx: None,
            cached_page: [0u8; PAGE_SIZE],
            ciphers: HashMap::new(),
        })
    }

    fn load_page(&mut self, drive_page_idx: u64) -> io::Result<()> {
        if self.cached_page_idx == Some(drive_page_idx) {
            return Ok(());
        }
        let abs_off = drive_page_idx
            .checked_mul(PAGE_SIZE as u64)
            .and_then(|o| self.layout.drive_data_offset.checked_add(o))
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "XVD page offset overflow")
            })?;
        self.inner.seek(SeekFrom::Start(abs_off))?;
        self.inner.read_exact(&mut self.cached_page)?;

        if self.header.is_encrypted() {
            let enc_region = self.xvc.as_ref().and_then(|x| {
                x.regions.iter().find(|r| {
                    r.key_id.is_some()
                        && abs_off >= r.offset
                        && abs_off < r.offset.saturating_add(r.length)
                })
            });

            if let Some(region) = enc_region {
                let key_id = region.key_id.ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "encrypted XVC region missing key slot",
                    )
                })?;
                let key_guid = self.xvc.as_ref().and_then(|x| x.keys.get(&key_id));
                let cik = self.ciks.lookup(key_guid).ok_or_else(|| {
                    let guid_str = key_guid
                        .map(format_guid_le)
                        .unwrap_or_else(|| "<unknown>".to_owned());
                    io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        format!(
                            "missing CIK for key slot {key_id} (GUID {guid_str}); supply --cik <file-or-dir>"
                        ),
                    )
                })?;

                let data_unit = if self.header.is_data_integrity_enabled() {
                    let rel_page = abs_off
                        .checked_sub(self.layout.user_data_offset)
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                "XVD page precedes user data offset",
                            )
                        })?
                        / PAGE_SIZE as u64;
                    let (hash_page, entry_idx) = hash_block_and_entry_for_page(
                        self.header.hashed_page_count(),
                        self.layout.hash_tree_levels,
                        self.header.is_resilient(),
                        rel_page,
                    );
                    let entry_off = hash_page
                        .checked_mul(PAGE_SIZE as u64)
                        .and_then(|o| self.layout.hash_tree_offset.checked_add(o))
                        .and_then(|o| {
                            o.checked_add((entry_idx as u64).checked_mul(HASH_ENTRY_LEN as u64)?)
                        })
                        .and_then(|o| o.checked_add(20))
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                "XVD hash tree entry offset overflow",
                            )
                        })?;
                    self.inner.seek(SeekFrom::Start(entry_off))?;
                    let mut du = [0u8; 4];
                    self.inner.read_exact(&mut du)?;
                    u32::from_le_bytes(du)
                } else {
                    let rel_off = abs_off.checked_sub(region.offset).ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            "XVD page precedes encrypted region offset",
                        )
                    })?;
                    (rel_off / PAGE_SIZE as u64) as u32
                };

                let (tweak_cipher, data_cipher) = self.ciphers.entry(cik).or_insert_with(|| {
                    let mut tk = [0u8; 16];
                    let mut dk = [0u8; 16];
                    tk.copy_from_slice(&cik[0..16]);
                    dk.copy_from_slice(&cik[16..32]);
                    (Aes128::new(&tk), Aes128::new(&dk))
                });

                let region_id_xts = if self.header.is_region_id_in_xts() {
                    region.region_id
                } else {
                    0
                };
                let tweak = XtsTweak::new(data_unit, region_id_xts, &self.header.vduid_raw);
                decrypt_page_xts(&mut self.cached_page, tweak, tweak_cipher, data_cipher);
            }
        }

        self.cached_page_idx = Some(drive_page_idx);
        Ok(())
    }
}

impl<R: Read + Seek> Read for XvdDriveReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.header.drive_size || buf.is_empty() {
            return Ok(0);
        }
        let max_len = (self.header.drive_size - self.pos).min(buf.len() as u64) as usize;
        let mut copied = 0usize;
        while copied < max_len {
            let page_idx = self.pos / PAGE_SIZE as u64;
            let page_off = (self.pos % PAGE_SIZE as u64) as usize;
            self.load_page(page_idx)?;
            let take = (PAGE_SIZE - page_off).min(max_len - copied);
            buf[copied..copied + take]
                .copy_from_slice(&self.cached_page[page_off..page_off + take]);
            self.pos += take as u64;
            copied += take;
        }
        Ok(copied)
    }
}

impl<R: Read + Seek> Seek for XvdDriveReader<R> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(n) => n,
            SeekFrom::Current(d) => if d >= 0 {
                self.pos.checked_add(d as u64)
            } else {
                self.pos.checked_sub(d.unsigned_abs())
            }
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid seek"))?,
            SeekFrom::End(d) => if d >= 0 {
                self.header.drive_size.checked_add(d as u64)
            } else {
                self.header.drive_size.checked_sub(d.unsigned_abs())
            }
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid seek"))?,
        };
        if next > self.header.drive_size {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek past XVD drive end",
            ));
        }
        self.pos = next;
        Ok(self.pos)
    }
}

// =============================================================================
// GPT & Pure-Rust Read-Only NTFS Extractor
// =============================================================================

fn find_partition_bounds<R: Read + Seek>(
    drive: &mut R,
    drive_size: u64,
    preferred_sector: u64,
) -> Result<(u64, u64), String> {
    let other_sector = if preferred_sector == 4096 { 512 } else { 4096 };
    for sector in [preferred_sector, other_sector] {
        if drive_size < sector * 3 {
            continue;
        }
        drive
            .seek(SeekFrom::Start(sector))
            .map_err(|e| format!("failed to seek GPT header: {e}"))?;
        let mut hdr = [0u8; 92];
        if drive.read_exact(&mut hdr).is_err() {
            continue;
        }
        if &hdr[0..8] != b"EFI PART" {
            continue;
        }
        let entries_lba = read_u64_le(&hdr, 72);
        let num_entries = read_u32_le(&hdr, 80) as usize;
        let entry_size = read_u32_le(&hdr, 84) as usize;
        if !(128..=4096).contains(&entry_size) || num_entries == 0 {
            continue;
        }
        let Some(entries_off) = entries_lba.checked_mul(sector) else {
            continue;
        };
        drive
            .seek(SeekFrom::Start(entries_off))
            .map_err(|e| format!("failed to seek GPT entries: {e}"))?;
        let mut entry = vec![0u8; entry_size];
        for _ in 0..num_entries.min(128) {
            if drive.read_exact(&mut entry).is_err() {
                break;
            }
            if entry[0..16].iter().any(|&b| b != 0) {
                let first_lba = read_u64_le(&entry, 32);
                let last_lba = read_u64_le(&entry, 40);
                if last_lba >= first_lba {
                    let Some(start) = first_lba.checked_mul(sector) else {
                        continue;
                    };
                    let Some(len) = (last_lba - first_lba)
                        .checked_add(1)
                        .and_then(|n| n.checked_mul(sector))
                    else {
                        continue;
                    };
                    if start.checked_add(len).is_some_and(|end| end <= drive_size) {
                        return Ok((start, len));
                    }
                }
            }
        }
    }

    // Direct NTFS fallback (no GPT wrapper)
    drive
        .seek(SeekFrom::Start(0))
        .map_err(|e| format!("failed to seek drive start: {e}"))?;
    let mut bpb = [0u8; 16];
    if drive.read_exact(&mut bpb).is_ok() && &bpb[3..11] == b"NTFS    " {
        return Ok((0, drive_size));
    }

    Err("no usable GPT partition or NTFS volume found inside XVD drive data".into())
}

#[derive(Clone, Debug)]
struct DataRun {
    lcn: Option<u64>,
    clusters: u64,
}

#[derive(Clone, Debug)]
enum NtfsDataAttr {
    Resident(Vec<u8>),
    NonResident { real_size: u64, runs: Vec<DataRun> },
}

#[derive(Clone, Debug)]
struct MftEntry {
    parent_record: u64,
    name: String,
    name_priority: u8,
    is_dir: bool,
    data_attrs: Vec<(u64, NtfsDataAttr)>, // (lowest_vcn, attr)
    ext_runs: Vec<(u64, u64)>,            // (start_vcn, record_num) from $ATTRIBUTE_LIST
}

fn parse_data_runs(bytes: &[u8]) -> Result<Vec<DataRun>, String> {
    let mut runs = Vec::new();
    let mut pos = 0usize;
    let mut cur_lcn: i64 = 0;

    while pos < bytes.len() {
        let header = bytes[pos];
        pos += 1;
        if header == 0 {
            break;
        }
        let len_size = (header & 0x0F) as usize;
        let off_size = ((header >> 4) & 0x0F) as usize;
        let run_end = pos
            .checked_add(len_size)
            .and_then(|p| p.checked_add(off_size));
        if len_size == 0 || len_size > 8 || off_size > 8 || run_end.is_none_or(|e| e > bytes.len())
        {
            return Err("invalid or truncated NTFS data run".into());
        }
        let mut cluster_count = 0u64;
        for i in 0..len_size {
            cluster_count |= u64::from(bytes[pos + i]) << (i * 8);
        }
        pos += len_size;

        if off_size == 0 {
            runs.push(DataRun {
                lcn: None,
                clusters: cluster_count,
            });
        } else {
            let mut raw = 0i64;
            for i in 0..off_size {
                raw |= i64::from(bytes[pos + i]) << (i * 8);
            }
            if (bytes[pos + off_size - 1] & 0x80) != 0 && off_size < 8 {
                raw |= !0i64 << (off_size * 8);
            }
            pos += off_size;
            cur_lcn = cur_lcn
                .checked_add(raw)
                .ok_or("NTFS data run LCN overflow")?;
            if cur_lcn < 0 {
                return Err("negative NTFS data run LCN".into());
            }
            runs.push(DataRun {
                lcn: Some(cur_lcn as u64),
                clusters: cluster_count,
            });
        }
    }
    Ok(runs)
}

const NTFS_USA_SECTOR_SIZE: usize = 512;

fn apply_usa_fixup(record: &mut [u8]) -> Result<(), String> {
    if record.len() < 48 {
        return Err("MFT record too small".into());
    }
    let usa_off = read_u16_le(record, 0x04) as usize;
    let usa_count = read_u16_le(record, 0x06) as usize;
    let usa_end = usa_count
        .checked_mul(2)
        .and_then(|len| usa_off.checked_add(len));
    if usa_count < 1 || usa_end.is_none_or(|e| e > record.len()) {
        return Err("invalid MFT update sequence array".into());
    }
    let usn = read_u16_le(record, usa_off);
    for i in 1..usa_count {
        let Some(sector_end) = i.checked_mul(NTFS_USA_SECTOR_SIZE) else {
            break;
        };
        if sector_end > record.len() || sector_end < 2 {
            break;
        }
        let stored = read_u16_le(record, sector_end - 2);
        if stored != usn {
            return Err("MFT USA fixup sequence mismatch".into());
        }
        let orig = read_u16_le(record, usa_off + i * 2).to_le_bytes();
        record[sector_end - 2] = orig[0];
        record[sector_end - 1] = orig[1];
    }
    Ok(())
}

fn read_partition_clusters<R: Read + Seek>(
    drive: &mut R,
    part_start: u64,
    cluster_size: u64,
    runs: &[DataRun],
    byte_offset: u64,
    out: &mut [u8],
) -> Result<(), String> {
    let mut run_byte_start = 0u64;
    let mut written = 0usize;
    let target_end = byte_offset
        .checked_add(out.len() as u64)
        .ok_or("NTFS read offset overflow")?;

    for run in runs {
        let run_len = run
            .clusters
            .checked_mul(cluster_size)
            .ok_or("NTFS run length overflow")?;
        let run_byte_end = run_byte_start
            .checked_add(run_len)
            .ok_or("NTFS run end overflow")?;
        if run_byte_end <= byte_offset {
            run_byte_start = run_byte_end;
            continue;
        }
        if run_byte_start >= target_end {
            break;
        }
        let start_in_run = byte_offset.max(run_byte_start) - run_byte_start;
        let end_in_run = target_end.min(run_byte_end) - run_byte_start;
        let chunk_len = (end_in_run - start_in_run) as usize;
        match run.lcn {
            Some(lcn) => {
                let abs_off = lcn
                    .checked_mul(cluster_size)
                    .and_then(|o| part_start.checked_add(o))
                    .and_then(|o| o.checked_add(start_in_run))
                    .ok_or("NTFS cluster seek offset overflow")?;
                drive
                    .seek(SeekFrom::Start(abs_off))
                    .map_err(|e| format!("failed to seek NTFS cluster: {e}"))?;
                drive
                    .read_exact(&mut out[written..written + chunk_len])
                    .map_err(|e| format!("failed to read NTFS cluster: {e}"))?;
            }
            None => {
                out[written..written + chunk_len].fill(0);
            }
        }
        written += chunk_len;
        run_byte_start = run_byte_end;
    }
    if written < out.len() {
        return Err("truncated NTFS extent read".into());
    }
    Ok(())
}

fn parse_mft_record_attrs(record: &[u8]) -> Result<(bool, MftEntry), String> {
    if &record[0..4] != b"FILE" {
        return Ok((
            false,
            MftEntry {
                parent_record: 0,
                name: String::new(),
                name_priority: 0,
                is_dir: false,
                data_attrs: Vec::new(),
                ext_runs: Vec::new(),
            },
        ));
    }
    let flags = read_u16_le(record, 0x16);
    if (flags & 0x01) == 0 {
        return Ok((
            false,
            MftEntry {
                parent_record: 0,
                name: String::new(),
                name_priority: 0,
                is_dir: false,
                data_attrs: Vec::new(),
                ext_runs: Vec::new(),
            },
        ));
    }
    let is_dir = (flags & 0x02) != 0;
    let mut off = read_u16_le(record, 0x14) as usize;
    let mut entry = MftEntry {
        parent_record: 0,
        name: String::new(),
        name_priority: 0,
        is_dir,
        data_attrs: Vec::new(),
        ext_runs: Vec::new(),
    };

    while off + 16 <= record.len() {
        let attr_type = read_u32_le(record, off);
        if attr_type == 0xFFFF_FFFF {
            break;
        }
        let attr_len = read_u32_le(record, off + 4) as usize;
        if attr_len < 16 || off + attr_len > record.len() {
            break;
        }
        let non_resident = record[off + 8];
        let name_len = record[off + 9] as usize;
        let attr = &record[off..off + attr_len];

        match attr_type {
            // $FILE_NAME
            0x30 if non_resident == 0 && attr.len() >= 24 => {
                let val_len = read_u32_le(attr, 16) as usize;
                let val_off = read_u16_le(attr, 20) as usize;
                if val_off + val_len <= attr.len() && val_len >= 66 {
                    let val = &attr[val_off..val_off + val_len];
                    let parent_ref = read_u64_le(val, 0) & 0x0000_FFFF_FFFF_FFFF;
                    let fname_len = val[64] as usize;
                    let namespace = val[65];
                    // Prefer Win32 (1) and Win32+DOS (3) over POSIX (0) and DOS-only (2)
                    let prio = match namespace {
                        1 | 3 => 3,
                        0 => 2,
                        _ => 1,
                    };
                    if 66 + fname_len * 2 <= val.len() && prio > entry.name_priority {
                        entry.parent_record = parent_ref;
                        entry.name = decode_utf16le_trimmed(&val[66..66 + fname_len * 2]);
                        entry.name_priority = prio;
                    }
                }
            }
            // Unnamed $DATA
            0x80 if name_len == 0 => {
                if non_resident == 0 && attr.len() >= 24 {
                    let val_len = read_u32_le(attr, 16) as usize;
                    let val_off = read_u16_le(attr, 20) as usize;
                    if val_off + val_len <= attr.len() {
                        entry.data_attrs.push((
                            0,
                            NtfsDataAttr::Resident(attr[val_off..val_off + val_len].to_vec()),
                        ));
                    }
                } else if non_resident != 0 && attr.len() >= 64 {
                    let lowest_vcn = read_u64_le(attr, 16);
                    let runs_off = read_u16_le(attr, 32) as usize;
                    let real_size = read_u64_le(attr, 48);
                    if runs_off <= attr.len() {
                        let runs = parse_data_runs(&attr[runs_off..])?;
                        entry
                            .data_attrs
                            .push((lowest_vcn, NtfsDataAttr::NonResident { real_size, runs }));
                    }
                }
            }
            // $ATTRIBUTE_LIST (resident)
            0x20 if non_resident == 0 && attr.len() >= 24 => {
                let val_len = read_u32_le(attr, 16) as usize;
                let val_off = read_u16_le(attr, 20) as usize;
                if val_off + val_len <= attr.len() {
                    let mut p = val_off;
                    let end = val_off + val_len;
                    while p + 26 <= end {
                        let e_type = read_u32_le(attr, p);
                        let e_len = read_u16_le(attr, p + 4) as usize;
                        let e_name_len = attr[p + 6];
                        if e_len < 26 || p + e_len > end {
                            break;
                        }
                        if e_type == 0x80 && e_name_len == 0 {
                            let start_vcn = read_u64_le(attr, p + 8);
                            let rec_num = read_u64_le(attr, p + 16) & 0x0000_FFFF_FFFF_FFFF;
                            entry.ext_runs.push((start_vcn, rec_num));
                        }
                        p += e_len;
                    }
                }
            }
            _ => {}
        }

        off += attr_len;
    }

    Ok((true, entry))
}

fn is_safe_component(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && !s.contains('/')
        && !s.contains('\\')
        && !s.contains('\0')
}

const MAX_SPARSE_EXTRACT_CAP: u64 = 128 * 1024 * 1024 * 1024;

fn merge_nonresident_extents(
    mut extents: Vec<(u64, NtfsDataAttr)>,
) -> (Option<Vec<u8>>, u64, Vec<DataRun>) {
    extents.sort_by_key(|(vcn, _)| *vcn);
    let mut all_runs = Vec::new();
    let mut real_size = 0u64;
    for (_, attr) in extents {
        match attr {
            NtfsDataAttr::Resident(bytes) => {
                if all_runs.is_empty() {
                    let len = bytes.len() as u64;
                    return (Some(bytes), len, Vec::new());
                }
            }
            NtfsDataAttr::NonResident {
                real_size: rs,
                runs,
            } => {
                if rs > real_size {
                    real_size = rs;
                }
                all_runs.extend(runs);
            }
        }
    }
    (None, real_size, all_runs)
}

fn extract_ntfs_volume<R: Read + Seek>(
    drive: &mut R,
    part_start: u64,
    drive_size: u64,
    out_dir: &Path,
) -> Result<usize, String> {
    let max_file_bytes = drive_size
        .saturating_mul(2)
        .clamp(64 * 1024 * 1024, MAX_SPARSE_EXTRACT_CAP);
    drive
        .seek(SeekFrom::Start(part_start))
        .map_err(|e| format!("failed to seek NTFS boot sector: {e}"))?;
    let mut boot = [0u8; 512];
    drive
        .read_exact(&mut boot)
        .map_err(|e| format!("failed to read NTFS boot sector: {e}"))?;
    if &boot[3..11] != b"NTFS    " {
        return Err("partition does not contain a valid NTFS boot sector".into());
    }
    let bytes_per_sector = usize::from(read_u16_le(&boot, 0x0B));
    let sectors_per_cluster = u64::from(boot[0x0D]);
    if bytes_per_sector == 0 || sectors_per_cluster == 0 {
        return Err("invalid NTFS geometry in boot sector".into());
    }
    let cluster_size = (bytes_per_sector as u64)
        .checked_mul(sectors_per_cluster)
        .ok_or("NTFS cluster size overflow")?;
    let mft_cluster = read_u64_le(&boot, 0x30);
    let raw_rec_sz = boot[0x40] as i8;
    let mft_record_size = if raw_rec_sz > 0 {
        (raw_rec_sz as usize)
            .checked_mul(cluster_size as usize)
            .ok_or("NTFS MFT record size overflow")?
    } else {
        let shift = u32::from(raw_rec_sz.unsigned_abs());
        if !(9..=16).contains(&shift) {
            return Err(format!("unsupported NTFS MFT record size shift: {shift}"));
        }
        1usize << shift
    };
    if !(512..=65536).contains(&mft_record_size) {
        return Err(format!(
            "unsupported NTFS MFT record size: {mft_record_size}"
        ));
    }

    // Read MFT record 0 ($MFT) to get $MFT extents
    let mft_abs = mft_cluster
        .checked_mul(cluster_size)
        .and_then(|o| part_start.checked_add(o))
        .ok_or("NTFS $MFT offset overflow")?;
    drive
        .seek(SeekFrom::Start(mft_abs))
        .map_err(|e| format!("failed to seek $MFT: {e}"))?;
    let mut rec0 = vec![0u8; mft_record_size];
    drive
        .read_exact(&mut rec0)
        .map_err(|e| format!("failed to read $MFT record 0: {e}"))?;
    apply_usa_fixup(&mut rec0)?;
    let (_, mft0) = parse_mft_record_attrs(&rec0)?;
    let mut mft_extents = mft0.data_attrs.clone();
    if mft_extents.is_empty() {
        return Err("$MFT record 0 missing non-resident $DATA attribute".into());
    }
    let (res0, mut mft_real_size, mut mft_runs) = merge_nonresident_extents(mft_extents.clone());
    if res0.is_some() || mft_runs.is_empty() {
        return Err("$MFT record 0 missing non-resident $DATA attribute".into());
    }
    if !mft0.ext_runs.is_empty() {
        let mut seen_mft_ext = HashSet::new();
        seen_mft_ext.insert(0u64);
        let mut ext_buf = vec![0u8; mft_record_size];
        for (_, rec_num) in &mft0.ext_runs {
            if !seen_mft_ext.insert(*rec_num) {
                continue;
            }
            let Some(ext_off) = rec_num.checked_mul(mft_record_size as u64) else {
                continue;
            };
            if read_partition_clusters(
                drive,
                part_start,
                cluster_size,
                &mft_runs,
                ext_off,
                &mut ext_buf,
            )
            .is_err()
            {
                continue;
            }
            if &ext_buf[0..4] != b"FILE" || apply_usa_fixup(&mut ext_buf).is_err() {
                continue;
            }
            if let Ok((true, ext_entry)) = parse_mft_record_attrs(&ext_buf) {
                mft_extents.extend(ext_entry.data_attrs);
                let (_, rs, runs) = merge_nonresident_extents(mft_extents.clone());
                if !runs.is_empty() {
                    mft_real_size = mft_real_size.max(rs);
                    mft_runs = runs;
                }
            }
        }
    }

    let record_count = (mft_real_size / mft_record_size as u64) as usize;
    let mut entries: HashMap<u64, MftEntry> = HashMap::new();
    let mut raw_records_data: HashMap<u64, Vec<(u64, NtfsDataAttr)>> = HashMap::new();
    let mut rec_buf = vec![0u8; mft_record_size];

    for idx in 0..record_count {
        let byte_off = idx as u64 * mft_record_size as u64;
        if read_partition_clusters(
            drive,
            part_start,
            cluster_size,
            &mft_runs,
            byte_off,
            &mut rec_buf,
        )
        .is_err()
        {
            break;
        }
        if &rec_buf[0..4] != b"FILE" {
            continue;
        }
        if apply_usa_fixup(&mut rec_buf).is_err() {
            continue;
        }
        let Ok((in_use, entry)) = parse_mft_record_attrs(&rec_buf) else {
            continue;
        };
        if !in_use {
            continue;
        }
        if !entry.data_attrs.is_empty() {
            raw_records_data.insert(idx as u64, entry.data_attrs.clone());
        }
        if !entry.name.is_empty() {
            entries.insert(idx as u64, entry);
        }
    }

    fs::create_dir_all(out_dir)
        .map_err(|e| format!("failed to create {}: {e}", out_dir.display()))?;

    let mut extracted = 0usize;
    let mut rec_ids: Vec<u64> = entries.keys().copied().collect();
    rec_ids.sort_unstable();

    for id in rec_ids {
        // Skip NTFS metadata records ($MFT..$Quota, etc.)
        if id < 16 {
            continue;
        }
        let entry = match entries.get(&id) {
            Some(e) => e,
            None => continue,
        };
        if entry.name.starts_with('$') && entry.parent_record == 5 {
            continue;
        }

        // Reconstruct path from parent chain up to root record 5
        let mut parts = Vec::new();
        let mut cur_id = id;
        let mut seen = HashSet::new();
        let mut valid = true;
        while cur_id != 5 {
            if !seen.insert(cur_id) {
                valid = false;
                break;
            }
            let Some(node) = entries.get(&cur_id) else {
                valid = false;
                break;
            };
            if !is_safe_component(&node.name) {
                return Err(format!("unsafe NTFS path component: {}", node.name));
            }
            parts.push(node.name.clone());
            cur_id = node.parent_record;
        }
        if !valid || parts.is_empty() {
            continue;
        }
        parts.reverse();
        let mut dst = out_dir.to_path_buf();
        for p in &parts {
            dst.push(p);
        }

        if entry.is_dir {
            fs::create_dir_all(&dst)
                .map_err(|e| format!("failed to create dir {}: {e}", dst.display()))?;
            continue;
        }

        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create parent {}: {e}", parent.display()))?;
        }

        let mut combined_extents = Vec::new();
        if !entry.ext_runs.is_empty() {
            let mut seen_recs = HashSet::new();
            if seen_recs.insert(id) && !entry.data_attrs.is_empty() {
                combined_extents.extend(entry.data_attrs.clone());
            }
            for (_, rec_num) in &entry.ext_runs {
                if seen_recs.insert(*rec_num) {
                    if let Some(ext_attrs) = raw_records_data.get(rec_num) {
                        combined_extents.extend(ext_attrs.clone());
                    }
                }
            }
        } else {
            combined_extents.extend(entry.data_attrs.clone());
        }
        if combined_extents.is_empty() {
            continue;
        }

        let (resident, real_size, all_runs) = merge_nonresident_extents(combined_extents);
        let mut out_file =
            File::create(&dst).map_err(|e| format!("failed to create {}: {e}", dst.display()))?;
        if let Some(bytes) = resident {
            out_file
                .write_all(&bytes)
                .map_err(|e| format!("failed to write {}: {e}", dst.display()))?;
        } else {
            stream_runs_to_file(
                drive,
                part_start,
                cluster_size,
                &all_runs,
                real_size,
                max_file_bytes,
                &mut out_file,
            )?;
        }
        extracted += 1;
    }

    Ok(extracted)
}

fn stream_runs_to_file<R: Read + Seek>(
    drive: &mut R,
    part_start: u64,
    cluster_size: u64,
    runs: &[DataRun],
    real_size: u64,
    max_file_bytes: u64,
    out_file: &mut File,
) -> Result<(), String> {
    if real_size > max_file_bytes {
        return Err("NTFS file real_size exceeds safety limit".into());
    }
    let mut remaining = real_size;
    let mut buf = vec![0u8; 64 * 1024];
    for run in runs {
        if remaining == 0 {
            break;
        }
        let run_bytes = run
            .clusters
            .checked_mul(cluster_size)
            .ok_or("NTFS file run size overflow")?;
        let mut run_rem = run_bytes.min(remaining);
        if let Some(lcn) = run.lcn {
            let seek_off = lcn
                .checked_mul(cluster_size)
                .and_then(|o| part_start.checked_add(o))
                .ok_or("NTFS file cluster offset overflow")?;
            drive
                .seek(SeekFrom::Start(seek_off))
                .map_err(|e| format!("failed to seek file cluster: {e}"))?;
            while run_rem > 0 {
                let to_read = run_rem.min(buf.len() as u64) as usize;
                drive
                    .read_exact(&mut buf[..to_read])
                    .map_err(|e| format!("failed to read file cluster: {e}"))?;
                out_file
                    .write_all(&buf[..to_read])
                    .map_err(|e| format!("failed to write extracted file: {e}"))?;
                run_rem -= to_read as u64;
                remaining -= to_read as u64;
            }
        } else {
            buf.fill(0);
            while run_rem > 0 {
                let to_write = run_rem.min(buf.len() as u64) as usize;
                out_file
                    .write_all(&buf[..to_write])
                    .map_err(|e| format!("failed to write sparse zeros: {e}"))?;
                run_rem -= to_write as u64;
                remaining -= to_write as u64;
            }
        }
    }
    if remaining > 0 {
        return Err(format!(
            "truncated NTFS file stream ({remaining} bytes missing)"
        ));
    }
    Ok(())
}

pub fn unpack_xvc_file(
    pkg_path: &Path,
    out_dir: &Path,
    cik_path: Option<&Path>,
) -> Result<usize, String> {
    let mut file =
        File::open(pkg_path).map_err(|e| format!("failed to open {}: {e}", pkg_path.display()))?;
    let mut hdr_buf = [0u8; PAGE_SIZE];
    file.read_exact(&mut hdr_buf)
        .map_err(|e| format!("failed to read header from {}: {e}", pkg_path.display()))?;
    let header = parse_xvd_full_header(&hdr_buf)?;
    let layout = header.layout();
    let xvc = parse_xvc_metadata(&mut file, &layout)?;

    let ciks = match cik_path {
        Some(p) => CikStore::load_path(p)?,
        None => CikStore::default(),
    };

    if header.is_encrypted() && cik_path.is_none() {
        let missing_info = xvc
            .as_ref()
            .and_then(|x| {
                x.keys
                    .iter()
                    .next()
                    .map(|(slot, g)| format!(" (key slot {slot}, GUID {})", format_guid_le(g)))
            })
            .unwrap_or_default();
        return Err(format!(
            "package volume is encrypted{missing_info}; pass --cik <key.cik-or-dir> to decrypt with an authorized key"
        ));
    }

    let drive_size = header.drive_size;
    let sector_size = header.logical_sector_size();
    let mut drive = XvdDriveReader::new(file, header, layout, xvc, ciks)?;
    let (part_start, _part_len) = find_partition_bounds(&mut drive, drive_size, sector_size)?;
    extract_ntfs_volume(&mut drive, part_start, drive_size, out_dir)
}

pub fn format_xvc_report(report: &XvcInspectionReport) -> String {
    let h = &report.header;
    let mut out = String::new();
    out.push_str("Magic:          msft-xvd\n");
    out.push_str(&format!("Format Version: {}\n", h.format_version));
    out.push_str(&format!(
        "XVD Type:       {} ({})\n",
        h.xvd_type_name(),
        h.xvd_type
    ));
    out.push_str(&format!(
        "Volume Flags:   0x{:08x} ({})\n",
        h.volume_flags,
        format_volume_flags(h.volume_flags)
    ));
    out.push_str(&format!(
        "Encrypted:      {}\n",
        if h.is_encrypted() { "yes" } else { "no" }
    ));
    out.push_str(&format!(
        "Data Integrity: {}\n",
        if h.is_data_integrity_enabled() {
            "enabled"
        } else {
            "disabled"
        }
    ));
    out.push_str(&format!(
        "Sector Size:    {} bytes\n",
        h.logical_sector_size()
    ));
    out.push_str(&format!("Drive Size:     {} bytes\n", h.drive_size));
    out.push_str(&format!("VDUID:          {}\n", h.vduid()));
    out.push_str(&format!("Product ID:     {}\n", h.product_id()));
    if !h.sandbox_id.is_empty() {
        out.push_str(&format!("Sandbox ID:     {}\n", h.sandbox_id));
    }
    if let Some(ref xvc) = report.xvc {
        out.push_str(&format!("Content ID:     {}\n", xvc.content_id));
        out.push_str(&format!("XVC Version:    {}\n", xvc.version));
        out.push_str(&format!("Key Count:      {}\n", xvc.key_count));
        for (slot, guid) in &xvc.keys {
            out.push_str(&format!("  Key[{slot}]:       {}\n", format_guid_le(guid)));
        }
        out.push_str(&format!("Region Count:   {}\n", xvc.regions.len()));
        for r in &xvc.regions {
            let key_str = match r.key_id {
                Some(k) => format!("key[{k}]"),
                None => "plain".to_owned(),
            };
            out.push_str(&format!(
                "  Region[{}]:   {} flags=0x{:08x} offset=0x{:x} len=0x{:x} \"{}\"\n",
                r.region_id, key_str, r.flags, r.offset, r.length, r.description
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn write_u16(buf: &mut [u8], off: usize, v: u16) {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn write_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn write_u64(buf: &mut [u8], off: usize, v: u64) {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn write_utf16(buf: &mut [u8], off: usize, s: &str) {
        for (i, u) in s.encode_utf16().enumerate() {
            write_u16(buf, off + i * 2, u);
        }
    }

    fn init_mft_record(rec: &mut [u8], flags: u16, bytes_per_sector: usize) {
        rec.fill(0);
        rec[0..4].copy_from_slice(b"FILE");
        write_u16(rec, 0x04, 0x30); // USA offset
        let usa_count = (rec.len() / bytes_per_sector) + 1;
        write_u16(rec, 0x06, usa_count as u16);
        write_u16(rec, 0x14, 0x38); // First attribute offset
        write_u16(rec, 0x16, flags);
        write_u16(rec, 0x30, 0x1234); // USN
    }

    fn finalize_mft_usa(rec: &mut [u8], bytes_per_sector: usize) {
        let usa_off = read_u16_le(rec, 0x04) as usize;
        let usa_count = read_u16_le(rec, 0x06) as usize;
        let usn = read_u16_le(rec, usa_off).to_le_bytes();
        for i in 1..usa_count {
            let end = i * bytes_per_sector;
            let orig = [rec[end - 2], rec[end - 1]];
            rec[usa_off + i * 2..usa_off + i * 2 + 2].copy_from_slice(&orig);
            rec[end - 2..end].copy_from_slice(&usn);
        }
    }

    fn append_file_name_attr(rec: &mut [u8], off: &mut usize, parent: u64, name: &str) {
        let units: Vec<u16> = name.encode_utf16().collect();
        let val_len = 66 + units.len() * 2;
        let attr_len = (24 + val_len + 7) & !7;
        write_u32(rec, *off, 0x30);
        write_u32(rec, *off + 4, attr_len as u32);
        rec[*off + 8] = 0; // resident
        write_u32(rec, *off + 16, val_len as u32);
        write_u16(rec, *off + 20, 24);
        write_u64(rec, *off + 24, parent | (1u64 << 48));
        rec[*off + 24 + 64] = units.len() as u8;
        rec[*off + 24 + 65] = 1; // Win32 namespace
        write_utf16(rec, *off + 24 + 66, name);
        *off += attr_len;
    }

    fn append_resident_data_attr(rec: &mut [u8], off: &mut usize, data: &[u8]) {
        let attr_len = (24 + data.len() + 7) & !7;
        write_u32(rec, *off, 0x80);
        write_u32(rec, *off + 4, attr_len as u32);
        rec[*off + 8] = 0;
        write_u32(rec, *off + 16, data.len() as u32);
        write_u16(rec, *off + 20, 24);
        rec[*off + 24..*off + 24 + data.len()].copy_from_slice(data);
        *off += attr_len;
    }

    fn append_nonresident_data_attr(
        rec: &mut [u8],
        off: &mut usize,
        real_size: u64,
        lcn: u64,
        clusters: u64,
    ) {
        let mut run = vec![0u8];
        let l_bytes = lcn.to_le_bytes();
        let c_bytes = clusters.to_le_bytes();
        run[0] = 0x22; // 2-byte len, 2-byte lcn delta
        run.extend_from_slice(&c_bytes[0..2]);
        run.extend_from_slice(&l_bytes[0..2]);
        run.push(0);

        let attr_len = (64 + run.len() + 7) & !7;
        write_u32(rec, *off, 0x80);
        write_u32(rec, *off + 4, attr_len as u32);
        rec[*off + 8] = 1; // non-resident
        write_u16(rec, *off + 32, 64);
        write_u64(rec, *off + 40, clusters * 4096);
        write_u64(rec, *off + 48, real_size);
        write_u64(rec, *off + 56, real_size);
        rec[*off + 64..*off + 64 + run.len()].copy_from_slice(&run);
        *off += attr_len;
    }

    fn build_synthetic_xvc(
        encrypted: bool,
        cik: [u8; 32],
        key_guid: [u8; 16],
        vduid_raw: [u8; 16],
        manifest_bytes: &[u8],
        exe_bytes: &[u8],
    ) -> Vec<u8> {
        let sector = 4096usize;
        let drive_sectors = 20u64;
        let drive_size = drive_sectors * sector as u64;

        let mut drive = vec![0u8; drive_size as usize];
        // GPT header at LBA 1, entries at LBA 2, partition at LBA 4..20
        let p_start_lba = 4u64;
        let p_end_lba = 19u64;
        drive[sector..sector + 8].copy_from_slice(b"EFI PART");
        write_u32(&mut drive, sector + 8, 0x0001_0000);
        write_u32(&mut drive, sector + 12, 92);
        write_u64(&mut drive, sector + 72, 2);
        write_u32(&mut drive, sector + 80, 4);
        write_u32(&mut drive, sector + 84, 128);
        let ent = 2 * sector;
        drive[ent..ent + 16].copy_from_slice(&[0xAA; 16]); // non-zero type GUID
        write_u64(&mut drive, ent + 32, p_start_lba);
        write_u64(&mut drive, ent + 40, p_end_lba);

        let p_off = p_start_lba as usize * sector;
        // NTFS boot sector (cluster = 1 sector = 4096 bytes, MFT at cluster 1)
        drive[p_off + 3..p_off + 11].copy_from_slice(b"NTFS    ");
        write_u16(&mut drive, p_off + 0x0B, 4096);
        drive[p_off + 0x0D] = 1;
        write_u64(&mut drive, p_off + 0x30, 1);
        drive[p_off + 0x40] = (-10i8) as u8; // 2^10 = 1024-byte MFT records

        // MFT occupies clusters 1..6 (20 records max); write records 0, 5, 16, 17, 18
        let mft_off = p_off + 4096;
        let rec_sz = 1024usize;
        // Record 0: $MFT
        {
            let rec = &mut drive[mft_off..mft_off + rec_sz];
            init_mft_record(rec, 1, 512);
            let mut off = 0x38;
            append_nonresident_data_attr(rec, &mut off, (20 * rec_sz) as u64, 1, 5);
            write_u32(rec, off, 0xFFFF_FFFF);
            finalize_mft_usa(rec, 512);
        }
        // Record 5: root dir
        {
            let rec = &mut drive[mft_off + 5 * rec_sz..mft_off + 6 * rec_sz];
            init_mft_record(rec, 3, 512);
            let mut off = 0x38;
            append_file_name_attr(rec, &mut off, 5, ".");
            write_u32(rec, off, 0xFFFF_FFFF);
            finalize_mft_usa(rec, 512);
        }
        // Record 16: MicrosoftGame.config (resident)
        {
            let rec = &mut drive[mft_off + 16 * rec_sz..mft_off + 17 * rec_sz];
            init_mft_record(rec, 1, 512);
            let mut off = 0x38;
            append_file_name_attr(rec, &mut off, 5, "MicrosoftGame.config");
            append_resident_data_attr(rec, &mut off, manifest_bytes);
            write_u32(rec, off, 0xFFFF_FFFF);
            finalize_mft_usa(rec, 512);
        }
        // Record 17: Content directory
        {
            let rec = &mut drive[mft_off + 17 * rec_sz..mft_off + 18 * rec_sz];
            init_mft_record(rec, 3, 512);
            let mut off = 0x38;
            append_file_name_attr(rec, &mut off, 5, "Content");
            write_u32(rec, off, 0xFFFF_FFFF);
            finalize_mft_usa(rec, 512);
        }
        // Record 18: Content/Game.exe (non-resident at LCN 7..9)
        let exe_clusters = (exe_bytes.len() as u64).div_ceil(4096);
        {
            let rec = &mut drive[mft_off + 18 * rec_sz..mft_off + 19 * rec_sz];
            init_mft_record(rec, 1, 512);
            let mut off = 0x38;
            append_file_name_attr(rec, &mut off, 17, "Game.exe");
            append_nonresident_data_attr(rec, &mut off, exe_bytes.len() as u64, 7, exe_clusters);
            write_u32(rec, off, 0xFFFF_FFFF);
            finalize_mft_usa(rec, 512);
        }
        let exe_dst = p_off + 7 * 4096;
        drive[exe_dst..exe_dst + exe_bytes.len()].copy_from_slice(exe_bytes);

        // XVC metadata: XvcInfo (0xDA8) + 1 region header (128) = 3624 -> 1 page (4096)
        let xvc_data_len = PAGE_SIZE as u64;
        let flags = if encrypted {
            XVD_FLAG_READ_ONLY | XVD_FLAG_REGION_ID_IN_XTS
        } else {
            XVD_FLAG_READ_ONLY | XVD_FLAG_ENCRYPTION_DISABLED | XVD_FLAG_DATA_INTEGRITY_DISABLED
        };

        let mut hdr = vec![0u8; PAGE_SIZE * HEADER_PAGES as usize];
        hdr[0x200..0x208].copy_from_slice(XVD_MAGIC);
        write_u32(&mut hdr, 0x208, flags);
        write_u32(&mut hdr, 0x20C, 1);
        write_u64(&mut hdr, 0x218, drive_size);
        hdr[0x220..0x230].copy_from_slice(&vduid_raw);
        write_u32(&mut hdr, 0x280, 0); // Fixed
        write_u32(&mut hdr, 0x28C, 0); // user_data_length
        write_u32(&mut hdr, 0x290, xvc_data_len as u32);
        hdr[0x38C..0x393].copy_from_slice(b"KRAIT.0");

        let parsed_hdr = parse_xvd_full_header(&hdr).unwrap();
        let layout = parsed_hdr.layout();
        let total_size = layout.drive_data_offset + drive_size;
        let mut img = vec![0u8; total_size as usize];
        img[0..hdr.len()].copy_from_slice(&hdr);

        // XvcInfo + Region 1 covering the entire drive_data
        let xi = layout.xvc_info_offset as usize;
        img[xi..xi + 16].copy_from_slice(&key_guid);
        img[xi + 0x10..xi + 0x20].copy_from_slice(&key_guid);
        write_u32(&mut img, xi + 0xD10, 1); // version
        write_u32(&mut img, xi + 0xD14, 1); // region_count
        write_u16(&mut img, xi + 0xD1E, 1); // key_count
        let rh = xi + XVC_INFO_SIZE as usize;
        write_u32(&mut img, rh, 1); // region_id = 1
        write_u16(&mut img, rh + 4, if encrypted { 0 } else { 0xFFFF }); // key_id
        write_u32(&mut img, rh + 8, 1); // flags
        write_utf16(&mut img, rh + 16, "MainContent");
        write_u64(&mut img, rh + 80, layout.drive_data_offset);
        write_u64(&mut img, rh + 88, drive_size);

        // Populate hash tree data units and encrypt drive_data pages when encrypted
        let hashed_pages = parsed_hdr.hashed_page_count();
        let mut tk = [0u8; 16];
        let mut dk = [0u8; 16];
        tk.copy_from_slice(&cik[0..16]);
        dk.copy_from_slice(&cik[16..32]);
        let tc = Aes128::new(&tk);
        let dc = Aes128::new(&dk);

        for p in 0..drive_sectors {
            let mut page = [0u8; PAGE_SIZE];
            let src = p as usize * PAGE_SIZE;
            page.copy_from_slice(&drive[src..src + PAGE_SIZE]);
            if encrypted {
                let abs_off = layout.drive_data_offset + p * PAGE_SIZE as u64;
                let rel_page = (abs_off - layout.user_data_offset) / PAGE_SIZE as u64;
                let (hp, ei) = hash_block_and_entry_for_page(
                    hashed_pages,
                    layout.hash_tree_levels,
                    parsed_hdr.is_resilient(),
                    rel_page,
                );
                let data_unit = 0x5000u32 + p as u32;
                let entry_off = (layout.hash_tree_offset + hp * PAGE_SIZE as u64) as usize
                    + ei * HASH_ENTRY_LEN;
                write_u32(&mut img, entry_off + 20, data_unit);
                let tweak = XtsTweak::new(data_unit, 1, &vduid_raw);
                encrypt_page_xts(&mut page, tweak, &tc, &dc);
            }
            let dst = layout.drive_data_offset as usize + src;
            img[dst..dst + PAGE_SIZE].copy_from_slice(&page);
        }

        img
    }

    #[test]
    fn aes128_fips197_test_vector() {
        let key: [u8; 16] = [
            0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf,
            0x4f, 0x3c,
        ];
        let pt: [u8; 16] = [
            0x32, 0x43, 0xf6, 0xa8, 0x88, 0x5a, 0x30, 0x8d, 0x31, 0x31, 0x98, 0xa2, 0xe0, 0x37,
            0x07, 0x34,
        ];
        let expected_ct: [u8; 16] = [
            0x39, 0x25, 0x84, 0x1d, 0x02, 0xdc, 0x09, 0xfb, 0xdc, 0x11, 0x85, 0x97, 0x19, 0x6a,
            0x0b, 0x32,
        ];
        let aes = Aes128::new(&key);
        let mut block = pt;
        aes.encrypt_block(&mut block);
        assert_eq!(block, expected_ct);
        aes.decrypt_block(&mut block);
        assert_eq!(block, pt);
    }

    #[test]
    fn aes128_xts_page_roundtrip() {
        let tk = [0x11u8; 16];
        let dk = [0x22u8; 16];
        let tc = Aes128::new(&tk);
        let dc = Aes128::new(&dk);
        let vduid = [0x33u8; 16];

        let mut original = [0u8; PAGE_SIZE];
        for (i, b) in original.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37).wrapping_add(5);
        }

        let t1 = XtsTweak::new(10, 1, &vduid);
        let t2 = XtsTweak::new(11, 1, &vduid);
        let t3 = XtsTweak::new(10, 2, &vduid);

        let mut buf = original;
        encrypt_page_xts(&mut buf, t1, &tc, &dc);
        assert_ne!(buf, original);

        let mut wrong_du = buf;
        decrypt_page_xts(&mut wrong_du, t2, &tc, &dc);
        assert_ne!(wrong_du, original);

        let mut wrong_reg = buf;
        decrypt_page_xts(&mut wrong_reg, t3, &tc, &dc);
        assert_ne!(wrong_reg, original);

        decrypt_page_xts(&mut buf, t1, &tc, &dc);
        assert_eq!(buf, original);
    }

    #[test]
    fn inspect_and_unpack_real_xvc_unencrypted_and_encrypted_with_cik() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_xvc_test_{stamp}"));
        fs::create_dir_all(&root).unwrap();

        let manifest = b"<Game><Identity Name=\"KraitTest\"/></Game>";
        let mut exe = vec![0u8; 5000]; // spans 2 clusters
        exe[0..2].copy_from_slice(b"MZ");
        for (i, b) in exe.iter_mut().enumerate().skip(2) {
            *b = (i as u8).wrapping_mul(13);
        }
        let cik = [0x42u8; 32];
        let key_guid = [
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E,
            0x0F, 0x10,
        ];
        let vduid = [0x77u8; 16];

        // 1. Unencrypted XVC
        let plain_xvc = build_synthetic_xvc(false, cik, key_guid, vduid, manifest, &exe);
        let plain_path = root.join("plain.xvc");
        fs::write(&plain_path, &plain_xvc).unwrap();
        let rep = inspect_xvc_file(&plain_path).unwrap();
        assert!(!rep.header.is_encrypted());
        assert_eq!(rep.header.sandbox_id, "KRAIT.0");
        assert_eq!(rep.xvc.as_ref().unwrap().regions.len(), 1);

        let plain_out = root.join("plain_out");
        assert_eq!(unpack_xvc_file(&plain_path, &plain_out, None).unwrap(), 2);
        assert_eq!(
            fs::read(plain_out.join("MicrosoftGame.config")).unwrap(),
            manifest
        );
        assert_eq!(fs::read(plain_out.join("Content/Game.exe")).unwrap(), exe);

        // 2. Encrypted XVC (with hash-tree data_unit values and REGION_ID_IN_XTS)
        let enc_xvc = build_synthetic_xvc(true, cik, key_guid, vduid, manifest, &exe);
        let enc_path = root.join("enc.xvc");
        fs::write(&enc_path, &enc_xvc).unwrap();
        let enc_rep = inspect_xvc_file(&enc_path).unwrap();
        assert!(enc_rep.header.is_encrypted());
        assert!(enc_rep.header.is_data_integrity_enabled());
        assert!(enc_rep.header.is_region_id_in_xts());

        // Must fail clearly when no CIK is provided
        let err = unpack_xvc_file(&enc_path, &root.join("fail_out"), None).unwrap_err();
        assert!(err.contains("encrypted") && err.contains(&format_guid_le(&key_guid)));

        // Must decrypt with a 48-byte UUID+key .cik file
        let cik_dir = root.join("ciks");
        fs::create_dir_all(&cik_dir).unwrap();
        let cik_file = cik_dir.join("title.cik");
        let mut cik_bytes = Vec::with_capacity(48);
        cik_bytes.extend_from_slice(&key_guid);
        cik_bytes.extend_from_slice(&cik);
        fs::write(&cik_file, &cik_bytes).unwrap();

        let enc_out = root.join("enc_out");
        assert_eq!(
            unpack_xvc_file(&enc_path, &enc_out, Some(&cik_file)).unwrap(),
            2
        );
        assert_eq!(
            fs::read(enc_out.join("MicrosoftGame.config")).unwrap(),
            manifest
        );
        assert_eq!(fs::read(enc_out.join("Content/Game.exe")).unwrap(), exe);

        // Must also decrypt when pointing at the directory of .cik files
        let dir_out = root.join("dir_out");
        assert_eq!(
            unpack_xvc_file(&enc_path, &dir_out, Some(&cik_dir)).unwrap(),
            2
        );
        assert_eq!(fs::read(dir_out.join("Content/Game.exe")).unwrap(), exe);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_invalid_data_runs_and_fixes_4k_usa_with_512_stride() {
        // len_size > 8 must be rejected instead of shifting >= 64 bits.
        assert!(parse_data_runs(&[0x09, 1, 2, 3, 4, 5, 6, 7, 8, 9]).is_err());
        assert!(parse_data_runs(&[0x91, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_err());

        // NTFS USA fixup always uses 512-byte sectors even on 4K volumes.
        let mut rec = vec![0u8; 1024];
        rec[0..4].copy_from_slice(b"FILE");
        rec[0x04..0x06].copy_from_slice(&48u16.to_le_bytes()); // usa_off
        rec[0x06..0x08].copy_from_slice(&3u16.to_le_bytes()); // usn + 2 sectors
        rec[48..50].copy_from_slice(&0xABCDu16.to_le_bytes()); // usn
        rec[50..52].copy_from_slice(&0x1122u16.to_le_bytes()); // orig sector 0
        rec[52..54].copy_from_slice(&0x3344u16.to_le_bytes()); // orig sector 1
        rec[510..512].copy_from_slice(&0xABCDu16.to_le_bytes());
        rec[1022..1024].copy_from_slice(&0xABCDu16.to_le_bytes());
        apply_usa_fixup(&mut rec).unwrap();
        assert_eq!(read_u16_le(&rec, 510), 0x1122);
        assert_eq!(read_u16_le(&rec, 1022), 0x3344);
    }

    #[test]
    fn xvd_reader_rejects_overflowing_drive_size_and_truncated_xvc_metadata() {
        let mut hdr = vec![0u8; PAGE_SIZE * HEADER_PAGES as usize];
        hdr[0x200..0x208].copy_from_slice(XVD_MAGIC);
        write_u32(&mut hdr, 0x208, XVD_FLAG_READ_ONLY);
        write_u32(&mut hdr, 0x20C, 1);
        write_u64(&mut hdr, 0x218, u64::MAX);
        write_u32(&mut hdr, 0x280, 0);
        write_u32(&mut hdr, 0x290, PAGE_SIZE as u32);

        let parsed = parse_xvd_full_header(&hdr).unwrap();
        let layout = parsed.layout();
        let cursor = io::Cursor::new(hdr.clone());
        assert!(XvdDriveReader::new(cursor, parsed, layout, None, CikStore::default()).is_err());

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("krait_trunc_xvc_{stamp}.xvc"));
        fs::write(&path, &hdr).unwrap();
        assert!(unpack_xvc_file(&path, &std::env::temp_dir(), None).is_err());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn ntfs_merges_multi_extent_data_and_caps_sparse_real_size() {
        let extents = vec![
            (
                2,
                NtfsDataAttr::NonResident {
                    real_size: 8192,
                    runs: vec![DataRun {
                        lcn: Some(20),
                        clusters: 2,
                    }],
                },
            ),
            (
                0,
                NtfsDataAttr::NonResident {
                    real_size: 8192,
                    runs: vec![DataRun {
                        lcn: Some(10),
                        clusters: 2,
                    }],
                },
            ),
        ];
        let (res, rs, runs) = merge_nonresident_extents(extents);
        assert!(res.is_none());
        assert_eq!(rs, 8192);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].lcn, Some(10));
        assert_eq!(runs[1].lcn, Some(20));

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let out_path = std::env::temp_dir().join(format!("krait_sparse_cap_{stamp}.bin"));
        let mut out = File::create(&out_path).unwrap();
        let mut empty = io::Cursor::new(Vec::<u8>::new());
        let err = stream_runs_to_file(
            &mut empty,
            0,
            4096,
            &[DataRun {
                lcn: None,
                clusters: 1_000_000,
            }],
            4_096_000_000,
            1024 * 1024,
            &mut out,
        )
        .unwrap_err();
        assert!(err.contains("safety limit"));
        let _ = fs::remove_file(&out_path);
    }

    #[test]
    fn detects_msixvc2_formats_and_formats_report() {
        let mut m2 = vec![0u8; 64];
        m2[0..7].copy_from_slice(b"MSIXVC2");
        m2[8..12].copy_from_slice(&2u32.to_le_bytes());
        m2[12..16].copy_from_slice(&1u32.to_le_bytes());
        m2[16..20].copy_from_slice(&18u32.to_le_bytes());
        let info = parse_msixvc2_header(&m2, 4096, false).expect("msixvc2 header");
        assert_eq!(info.magic, "MSIXVC2");
        assert_eq!(info.version, 2);
        assert_eq!(info.segment_count, 18);
        assert!(info.encrypted);
        let rep = format_msixvc2_report(&info);
        assert!(rep.contains("MSIXVC2"));
        assert!(rep.contains("Segments:       18"));

        let mut xvd4 = vec![0u8; 0x300];
        xvd4[0x200..0x208].copy_from_slice(XVD_MAGIC);
        xvd4[0x208..0x20C].copy_from_slice(&XVD_FLAG_ENCRYPTION_DISABLED.to_le_bytes());
        xvd4[0x20C..0x210].copy_from_slice(&4u32.to_le_bytes());
        xvd4[0x298..0x29C].copy_from_slice(&7u32.to_le_bytes());
        let info4 = parse_msixvc2_header(&xvd4, 8192, false).expect("xvd v4 msixvc2");
        assert_eq!(info4.magic, "msft-xvd");
        assert_eq!(info4.version, 4);
        assert_eq!(info4.segment_count, 7);
        assert!(!info4.encrypted);

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = std::env::temp_dir().join(format!("krait_msixvc2_{stamp}.msixvc2"));
        fs::write(&p, &m2).unwrap();
        match inspect_package_auto(&p).unwrap() {
            PackageInspection::Msixvc2(i) => assert_eq!(i.segment_count, 18),
            PackageInspection::XvdV1(_) => panic!("expected MSIXVC2"),
        }
        let _ = fs::remove_file(&p);
    }
}
