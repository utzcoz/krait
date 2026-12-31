// SPDX-License-Identifier: GPL-3.0-only
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u32)]
pub enum ShaderStage {
    Vertex = 0,
    Hull = 1,
    Domain = 2,
    Geometry = 3,
    Pixel = 4,
    Compute = 5,
    Amplification = 6,
    Mesh = 7,
    RayTracing = 8,
}

impl ShaderStage {
    pub fn from_u32(val: u32) -> Option<Self> {
        match val {
            0 => Some(Self::Vertex),
            1 => Some(Self::Hull),
            2 => Some(Self::Domain),
            3 => Some(Self::Geometry),
            4 => Some(Self::Pixel),
            5 => Some(Self::Compute),
            6 => Some(Self::Amplification),
            7 => Some(Self::Mesh),
            8 => Some(Self::RayTracing),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ContainerLane {
    Unknown = 0,
    DxilStrip = 1,
    Rdna2Isa = 2,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct ShaderCacheKey {
    pub digest: [u8; 32],
}

impl ShaderCacheKey {
    pub fn to_hex(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for &b in &self.digest {
            out.push(HEX[((b >> 4) & 0xF) as usize] as char);
            out.push(HEX[(b & 0xF) as usize] as char);
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct ParsedShaderContainer {
    pub lane: ContainerLane,
    pub stage: ShaderStage,
    pub wave_size: u32,
    pub user_sgpr_count: u32,
    pub workgroup_size: [u32; 3],
    pub root_sig_bytes: Vec<u8>,
    pub payload_bytes: Vec<u8>,
    pub stripped_chunks: Vec<String>,
}

impl Default for ParsedShaderContainer {
    fn default() -> Self {
        Self {
            lane: ContainerLane::Unknown,
            stage: ShaderStage::Compute,
            wave_size: 32,
            user_sgpr_count: 0,
            workgroup_size: [64, 1, 1],
            root_sig_bytes: Vec::new(),
            payload_bytes: Vec::new(),
            stripped_chunks: Vec::new(),
        }
    }
}

const MAX_SODB_DEPTH: usize = 8;

fn read_u32_le(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

pub fn shader_stage_name(stage: ShaderStage) -> &'static str {
    match stage {
        ShaderStage::Vertex => "vs",
        ShaderStage::Hull => "hs",
        ShaderStage::Domain => "ds",
        ShaderStage::Geometry => "gs",
        ShaderStage::Pixel => "ps",
        ShaderStage::Compute => "cs",
        ShaderStage::Amplification => "as",
        ShaderStage::Mesh => "ms",
        ShaderStage::RayTracing => "rt",
    }
}

pub fn is_xbox_metadata_chunk(fourcc: &[u8; 4]) -> bool {
    matches!(fourcc, b"XBOX" | b"XSGD" | b"RDNA" | b"SODB")
}

pub fn serialize_dxbc_container(chunks: &[(&str, Vec<u8>)]) -> Vec<u8> {
    if chunks.len() > ((u32::MAX - 32) / 4) as usize {
        return Vec::new();
    }
    let header_size = 32u32 + (chunks.len() as u32) * 4;
    let mut offsets = Vec::with_capacity(chunks.len());
    let mut cursor = header_size;

    for (_, bytes) in chunks {
        if bytes.len() > (u32::MAX - 8) as usize {
            return Vec::new();
        }
        let chunk_total = 8u32 + bytes.len() as u32;
        if chunk_total > u32::MAX - cursor {
            return Vec::new();
        }
        offsets.push(cursor);
        cursor += chunk_total;
    }

    let mut out = Vec::with_capacity(cursor as usize);
    out.extend_from_slice(b"DXBC");
    for _ in 0..4 {
        out.extend_from_slice(&0u32.to_le_bytes());
    }
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&cursor.to_le_bytes());
    out.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    for off in offsets {
        out.extend_from_slice(&off.to_le_bytes());
    }
    for (tag, bytes) in chunks {
        let tb = tag.as_bytes();
        for i in 0..4 {
            out.push(tb.get(i).copied().unwrap_or(b' '));
        }
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

pub fn strip_xbox_dxbc_chunks(data: &[u8]) -> Result<ParsedShaderContainer, String> {
    if data.len() < 32 || &data[0..4] != b"DXBC" {
        return Err("invalid DXBC header".to_owned());
    }
    let chunk_count = read_u32_le(data, 28) as usize;
    if chunk_count > (data.len() - 32) / 4 {
        return Err("truncated DXBC chunk offset table".to_owned());
    }

    let min_chunk_off = 32 + chunk_count * 4;
    let mut ranges = Vec::with_capacity(chunk_count);
    let mut out = ParsedShaderContainer {
        lane: ContainerLane::DxilStrip,
        ..Default::default()
    };
    let mut kept: Vec<(String, Vec<u8>)> = Vec::new();
    let mut has_dxil = false;
    let mut kept_total = 32u64;

    for i in 0..chunk_count {
        let off = read_u32_le(data, 32 + i * 4) as usize;
        if off < min_chunk_off || off > data.len() || data.len() - off < 8 {
            return Err("DXBC chunk offset out of bounds".to_owned());
        }
        let cc: [u8; 4] = [data[off], data[off + 1], data[off + 2], data[off + 3]];
        let csize = read_u32_le(data, off + 4) as usize;
        if csize > data.len() - off - 8 {
            return Err("DXBC chunk exceeds container bounds".to_owned());
        }
        let start = off;
        let end = start + 8 + csize;
        ranges.push((start, end));

        let tag = String::from_utf8_lossy(&cc).into_owned();
        if is_xbox_metadata_chunk(&cc) {
            out.stripped_chunks.push(tag);
            continue;
        }
        let add = 4u64 + 8u64 + csize as u64;
        if add > (u32::MAX as u64) - kept_total || kept_total + add > data.len() as u64 {
            return Err("DXBC kept chunks exceed container bounds".to_owned());
        }
        kept_total += add;
        if matches!(tag.as_str(), "DXIL" | "SHDR" | "SHEX") {
            has_dxil = true;
        }
        kept.push((tag, data[off + 8..off + 8 + csize].to_vec()));
    }

    ranges.sort_unstable();
    for i in 1..ranges.len() {
        if ranges[i].0 < ranges[i - 1].1 {
            return Err("overlapping or duplicate DXBC chunks".to_owned());
        }
    }
    if !has_dxil {
        return Err("DXBC container lacks DXIL/DXBC shader bytecode chunk".to_owned());
    }

    let kept_refs: Vec<(&str, Vec<u8>)> =
        kept.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    out.payload_bytes = serialize_dxbc_container(&kept_refs);
    if out.payload_bytes.is_empty() {
        return Err("DXBC serialization overflow".to_owned());
    }
    Ok(out)
}

pub fn serialize_krsh_container(
    stage: ShaderStage,
    wave_size: u32,
    user_sgpr_count: u32,
    workgroup_size: [u32; 3],
    root_sig: &[u8],
    isa_bytes: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(40 + root_sig.len() + isa_bytes.len());
    out.extend_from_slice(b"KRSH");
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&(stage as u32).to_le_bytes());
    out.extend_from_slice(&(if wave_size == 64 { 64u32 } else { 32u32 }).to_le_bytes());
    out.extend_from_slice(&user_sgpr_count.to_le_bytes());
    out.extend_from_slice(&workgroup_size[0].to_le_bytes());
    out.extend_from_slice(&workgroup_size[1].to_le_bytes());
    out.extend_from_slice(&workgroup_size[2].to_le_bytes());
    out.extend_from_slice(&(root_sig.len() as u32).to_le_bytes());
    out.extend_from_slice(&(isa_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(root_sig);
    out.extend_from_slice(isa_bytes);
    out
}

pub fn serialize_sodb_bundle(krsh_entries: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"SODB");
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&(krsh_entries.len() as u32).to_le_bytes());
    for entry in krsh_entries {
        out.extend_from_slice(&(entry.len() as u32).to_le_bytes());
        out.extend_from_slice(entry);
    }
    out
}

fn parse_sodb_bundle_depth(
    data: &[u8],
    depth: usize,
) -> Result<Vec<ParsedShaderContainer>, String> {
    if depth > MAX_SODB_DEPTH {
        return Err("SODB nesting depth exceeded".to_owned());
    }
    if data.len() < 12 || &data[0..4] != b"SODB" {
        return Err("invalid SODB magic".to_owned());
    }
    if read_u32_le(data, 4) != 1 {
        return Err("unsupported SODB version".to_owned());
    }
    let count = read_u32_le(data, 8) as usize;
    if count > (data.len() - 12) / 4 {
        return Err("SODB entry count exceeds buffer bounds".to_owned());
    }
    let mut pos = 12usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if pos + 4 > data.len() {
            return Err("truncated SODB entry length".to_owned());
        }
        let len = read_u32_le(data, pos) as usize;
        pos += 4;
        if (pos as u64) + (len as u64) > data.len() as u64 {
            return Err("truncated SODB entry payload".to_owned());
        }
        let parsed = parse_shader_container_depth(&data[pos..pos + len], depth + 1)?;
        out.push(parsed);
        pos += len;
    }
    Ok(out)
}

pub fn parse_sodb_bundle(data: &[u8]) -> Result<Vec<ParsedShaderContainer>, String> {
    parse_sodb_bundle_depth(data, 0)
}

fn parse_shader_container_depth(
    data: &[u8],
    depth: usize,
) -> Result<ParsedShaderContainer, String> {
    if depth > MAX_SODB_DEPTH {
        return Err("shader container nesting depth exceeded".to_owned());
    }
    if data.len() < 4 {
        return Err("shader container too small".to_owned());
    }
    if &data[0..4] == b"DXBC" {
        return strip_xbox_dxbc_chunks(data);
    }
    if &data[0..4] == b"KRSH" {
        if data.len() < 40 {
            return Err("truncated KRSH header".to_owned());
        }
        if read_u32_le(data, 4) != 1 {
            return Err("unsupported KRSH version".to_owned());
        }
        let Some(stage) = ShaderStage::from_u32(read_u32_le(data, 8)) else {
            return Err("invalid KRSH shader stage".to_owned());
        };
        let wave = read_u32_le(data, 12);
        let sgprs = read_u32_le(data, 16);
        let wx = read_u32_le(data, 20);
        let wy = read_u32_le(data, 24);
        let wz = read_u32_le(data, 28);
        let rs_len = read_u32_le(data, 32) as usize;
        let isa_len = read_u32_le(data, 36) as usize;
        if 40u64 + (rs_len as u64) + (isa_len as u64) > data.len() as u64 {
            return Err("KRSH payload exceeds buffer bounds".to_owned());
        }
        return Ok(ParsedShaderContainer {
            lane: ContainerLane::Rdna2Isa,
            stage,
            wave_size: if wave == 64 { 64 } else { 32 },
            user_sgpr_count: sgprs,
            workgroup_size: [wx.max(1), wy.max(1), wz.max(1)],
            root_sig_bytes: data[40..40 + rs_len].to_vec(),
            payload_bytes: data[40 + rs_len..40 + rs_len + isa_len].to_vec(),
            stripped_chunks: Vec::new(),
        });
    }
    if &data[0..4] == b"SODB" {
        let mut entries = parse_sodb_bundle_depth(data, depth + 1)?;
        if entries.is_empty() {
            return Err("empty SODB bundle".to_owned());
        }
        return Ok(entries.remove(0));
    }
    Err("unrecognized shader container magic".to_owned())
}

pub fn parse_shader_container(data: &[u8]) -> Result<ParsedShaderContainer, String> {
    parse_shader_container_depth(data, 0)
}

pub fn compute_shader_cache_key(
    isa_bytes: &[u8],
    root_sig_bytes: &[u8],
    stage: ShaderStage,
    recompiler_version: u32,
    backend_flags: u32,
    workgroup_size: Option<[u32; 3]>,
    wave_size: u32,
) -> ShaderCacheKey {
    let mut hasher = Sha256::new();
    let wg = workgroup_size.unwrap_or([1, 1, 1]);
    hasher.update((isa_bytes.len() as u64).to_le_bytes());
    hasher.update(isa_bytes);
    hasher.update((root_sig_bytes.len() as u64).to_le_bytes());
    hasher.update(root_sig_bytes);
    hasher.update((stage as u32).to_le_bytes());
    hasher.update(recompiler_version.to_le_bytes());
    hasher.update(backend_flags.to_le_bytes());
    for w in wg {
        hasher.update(w.to_le_bytes());
    }
    hasher.update(wave_size.to_le_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    ShaderCacheKey { digest }
}
