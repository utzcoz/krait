// SPDX-License-Identifier: GPL-3.0-only

use crate::{atomic_write, is_safe_path_segment, is_safe_rel_path};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

pub const WGS_INDEX_VERSION_V13: u32 = 0x0D;
pub const WGS_INDEX_VERSION_V14: u32 = 0x0E;
pub const WGS_CONTAINER_INDEX_VERSION: u32 = 4;
const WGS_BLOB_NAME_U16_LEN: usize = 64;
const WGS_BLOB_RECORD_BYTES: usize = WGS_BLOB_NAME_U16_LEN * 2 + 16 + 16; // 160 bytes

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgsBlob {
    pub name: String,
    pub guid1: [u8; 16],
    pub guid2: [u8; 16],
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgsContainer {
    pub name: String,
    pub display_name: String,
    pub folder_guid: [u8; 16],
    pub container_num: u8,
    pub flags: u32,
    pub modified_filetime: u64,
    pub blobs: Vec<WgsBlob>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgsArchive {
    pub version: u32,
    pub store_id: String,
    pub modified_filetime: u64,
    pub sync_counter: u64,
    pub containers: Vec<WgsContainer>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WgsTransferReport {
    pub containers: usize,
    pub blobs: usize,
    pub bytes: u64,
    pub files_written: Vec<String>,
}

/// Formats a 16-byte Windows mixed-endian GUID into 32 uppercase hex characters without hyphens.
pub fn format_guid_mixed_hex(g: &[u8; 16]) -> String {
    let d1 = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
    let d2 = u16::from_le_bytes([g[4], g[5]]);
    let d3 = u16::from_le_bytes([g[6], g[7]]);
    format!(
        "{d1:08X}{d2:04X}{d3:04X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]
    )
}

fn parse_guid_hex32(s: &str) -> io::Result<[u8; 16]> {
    let clean: String = s.chars().filter(|c| *c != '-').collect();
    if clean.len() != 32 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("invalid WGS GUID hex string: {s}"),
        ));
    }
    let mut raw = [0u8; 16];
    let d1 = u32::from_str_radix(&clean[0..8], 16)
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "bad GUID d1"))?;
    let d2 = u16::from_str_radix(&clean[8..12], 16)
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "bad GUID d2"))?;
    let d3 = u16::from_str_radix(&clean[12..16], 16)
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "bad GUID d3"))?;
    raw[0..4].copy_from_slice(&d1.to_le_bytes());
    raw[4..6].copy_from_slice(&d2.to_le_bytes());
    raw[6..8].copy_from_slice(&d3.to_le_bytes());
    for i in 0..8 {
        let off = 16 + i * 2;
        raw[8 + i] = u8::from_str_radix(&clean[off..off + 2], 16)
            .map_err(|_| io::Error::new(ErrorKind::InvalidData, "bad GUID tail"))?;
    }
    Ok(raw)
}

fn deterministic_guid(tag: &str) -> [u8; 16] {
    let digest = Sha256::digest(tag.as_bytes());
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[0..16]);
    out
}

fn read_u32_le(data: &[u8], pos: &mut usize) -> io::Result<u32> {
    if *pos + 4 > data.len() {
        return Err(io::Error::new(
            ErrorKind::UnexpectedEof,
            "truncated WGS u32",
        ));
    }
    let val = u32::from_le_bytes([data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]]);
    *pos += 4;
    Ok(val)
}

fn read_u64_le(data: &[u8], pos: &mut usize) -> io::Result<u64> {
    if *pos + 8 > data.len() {
        return Err(io::Error::new(
            ErrorKind::UnexpectedEof,
            "truncated WGS u64",
        ));
    }
    let mut arr = [0u8; 8];
    arr.copy_from_slice(&data[*pos..*pos + 8]);
    *pos += 8;
    Ok(u64::from_le_bytes(arr))
}

fn read_u8(data: &[u8], pos: &mut usize) -> io::Result<u8> {
    if *pos >= data.len() {
        return Err(io::Error::new(ErrorKind::UnexpectedEof, "truncated WGS u8"));
    }
    let b = data[*pos];
    *pos += 1;
    Ok(b)
}

fn read_guid(data: &[u8], pos: &mut usize) -> io::Result<[u8; 16]> {
    if *pos + 16 > data.len() {
        return Err(io::Error::new(
            ErrorKind::UnexpectedEof,
            "truncated WGS GUID",
        ));
    }
    let mut g = [0u8; 16];
    g.copy_from_slice(&data[*pos..*pos + 16]);
    *pos += 16;
    Ok(g)
}

fn read_utf16_lp(data: &[u8], pos: &mut usize) -> io::Result<String> {
    let char_count = read_u32_le(data, pos)? as usize;
    if char_count > 4096 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("WGS string length exceeds limit: {char_count}"),
        ));
    }
    let byte_len = char_count
        .checked_mul(2)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "WGS string overflow"))?;
    if *pos + byte_len > data.len() {
        return Err(io::Error::new(
            ErrorKind::UnexpectedEof,
            "truncated WGS UTF-16LE string",
        ));
    }
    let mut units = Vec::with_capacity(char_count);
    for i in 0..char_count {
        let off = *pos + i * 2;
        units.push(u16::from_le_bytes([data[off], data[off + 1]]));
    }
    *pos += byte_len;
    String::from_utf16(&units)
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "invalid UTF-16LE in WGS index"))
}

fn write_utf16_lp(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    out.extend_from_slice(&(units.len() as u32).to_le_bytes());
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

fn validate_wgs_segment(name: &str, kind: &str) -> io::Result<()> {
    if !is_safe_path_segment(name) {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("unsafe WGS {kind} name: {name:?}"),
        ));
    }
    Ok(())
}

/// Encodes a WGS `containers.index` binary blob (version `0x0E`).
pub fn encode_containers_index(archive: &WgsArchive) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(128 + archive.containers.len() * 128);
    out.extend_from_slice(&WGS_INDEX_VERSION_V14.to_le_bytes());
    out.extend_from_slice(&(archive.containers.len() as u32).to_le_bytes());
    out.extend_from_slice(&archive.modified_filetime.to_le_bytes());
    write_utf16_lp(&mut out, &archive.store_id);
    out.extend_from_slice(&archive.sync_counter.to_le_bytes());

    for c in &archive.containers {
        validate_wgs_segment(&c.name, "container")?;
        let folder_hex = format_guid_mixed_hex(&c.folder_guid);
        let total_size: u64 = c.blobs.iter().map(|b| b.data.len() as u64).sum();
        write_utf16_lp(&mut out, &c.name);
        write_utf16_lp(&mut out, &c.display_name);
        write_utf16_lp(&mut out, &folder_hex);
        out.push(c.container_num);
        out.extend_from_slice(&c.flags.to_le_bytes());
        out.extend_from_slice(&c.folder_guid);
        out.extend_from_slice(&c.modified_filetime.to_le_bytes());
        out.extend_from_slice(&total_size.to_le_bytes());
    }
    Ok(out)
}

/// Decodes a WGS `containers.index` binary blob (version `0x0D` or `0x0E`).
pub fn decode_containers_index(data: &[u8]) -> io::Result<WgsArchive> {
    let mut pos = 0usize;
    let version = read_u32_le(data, &mut pos)?;
    if version != WGS_INDEX_VERSION_V13 && version != WGS_INDEX_VERSION_V14 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("unsupported WGS containers.index version: 0x{version:X}"),
        ));
    }
    let count = read_u32_le(data, &mut pos)? as usize;
    if count > 4096 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("WGS container count exceeds limit: {count}"),
        ));
    }
    let modified_filetime = read_u64_le(data, &mut pos)?;
    let store_id = read_utf16_lp(data, &mut pos)?;
    let sync_counter = if version >= WGS_INDEX_VERSION_V14 {
        read_u64_le(data, &mut pos)?
    } else {
        0u64
    };

    let mut containers = Vec::with_capacity(count);
    for _ in 0..count {
        let name = read_utf16_lp(data, &mut pos)?;
        validate_wgs_segment(&name, "container")?;
        let display_name = read_utf16_lp(data, &mut pos)?;
        let folder_hex = read_utf16_lp(data, &mut pos)?;
        let container_num = read_u8(data, &mut pos)?;
        let flags = read_u32_le(data, &mut pos)?;
        let folder_guid = read_guid(data, &mut pos)?;
        let _expected = parse_guid_hex32(&folder_hex)?;
        let c_mtime = read_u64_le(data, &mut pos)?;
        let _c_size = read_u64_le(data, &mut pos)?;
        containers.push(WgsContainer {
            name,
            display_name,
            folder_guid,
            container_num,
            flags,
            modified_filetime: c_mtime,
            blobs: Vec::new(),
        });
    }
    Ok(WgsArchive {
        version,
        store_id,
        modified_filetime,
        sync_counter,
        containers,
    })
}

/// Encodes a per-container `container.<N>` index file (version `4`, 160-byte blob records).
pub fn encode_container_index(blobs: &[WgsBlob]) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(8 + blobs.len() * WGS_BLOB_RECORD_BYTES);
    out.extend_from_slice(&WGS_CONTAINER_INDEX_VERSION.to_le_bytes());
    out.extend_from_slice(&(blobs.len() as u32).to_le_bytes());
    for b in blobs {
        validate_wgs_segment(&b.name, "blob")?;
        let units: Vec<u16> = b.name.encode_utf16().collect();
        if units.len() > WGS_BLOB_NAME_U16_LEN {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("WGS blob name exceeds 64 UTF-16 code units: {}", b.name),
            ));
        }
        for i in 0..WGS_BLOB_NAME_U16_LEN {
            let u = units.get(i).copied().unwrap_or(0);
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&b.guid1);
        out.extend_from_slice(&b.guid2);
    }
    Ok(out)
}

pub type WgsBlobIndexEntry = (String, [u8; 16], [u8; 16]);

/// Decodes a per-container `container.<N>` index file into `(name, guid1, guid2)` tuples.
pub fn decode_container_index(data: &[u8]) -> io::Result<Vec<WgsBlobIndexEntry>> {
    let mut pos = 0usize;
    let version = read_u32_le(data, &mut pos)?;
    if version != WGS_CONTAINER_INDEX_VERSION {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("unsupported WGS container index version: {version}"),
        ));
    }
    let count = read_u32_le(data, &mut pos)? as usize;
    if count > 4096 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("WGS blob count exceeds limit: {count}"),
        ));
    }
    let required = count
        .checked_mul(WGS_BLOB_RECORD_BYTES)
        .and_then(|n| n.checked_add(8))
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "WGS container index overflow"))?;
    if data.len() < required {
        return Err(io::Error::new(
            ErrorKind::UnexpectedEof,
            "truncated WGS container index records",
        ));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let mut units = Vec::with_capacity(WGS_BLOB_NAME_U16_LEN);
        for _ in 0..WGS_BLOB_NAME_U16_LEN {
            let u = u16::from_le_bytes([data[pos], data[pos + 1]]);
            pos += 2;
            if u != 0 {
                units.push(u);
            }
        }
        let name = String::from_utf16(&units)
            .map_err(|_| io::Error::new(ErrorKind::InvalidData, "invalid UTF-16LE blob name"))?;
        validate_wgs_segment(&name, "blob")?;
        let guid1 = read_guid(data, &mut pos)?;
        let guid2 = read_guid(data, &mut pos)?;
        out.push((name, guid1, guid2));
    }
    Ok(out)
}

/// Reads a WGS user directory containing `containers.index` and container subfolders.
pub fn read_wgs_directory(dir: &Path) -> io::Result<WgsArchive> {
    let idx_path = dir.join("containers.index");
    let idx_bytes = fs::read(&idx_path)?;
    let mut archive = decode_containers_index(&idx_bytes)?;

    for c in &mut archive.containers {
        let folder_name = format_guid_mixed_hex(&c.folder_guid);
        let cdir = dir.join(&folder_name);
        let cidx_path = cdir.join(format!("container.{}", c.container_num));
        let cidx_bytes = fs::read(&cidx_path)?;
        let entries = decode_container_index(&cidx_bytes)?;
        let mut blobs = Vec::with_capacity(entries.len());
        for (name, guid1, guid2) in entries {
            let blob_file = format_guid_mixed_hex(&guid2);
            let blob_path = cdir.join(&blob_file);
            let data = fs::read(&blob_path)?;
            blobs.push(WgsBlob {
                name,
                guid1,
                guid2,
                data,
            });
        }
        c.blobs = blobs;
    }
    Ok(archive)
}

/// Writes a WGS archive atomically to `dir` with `containers.index`, `container.<N>`, and GUID blob files.
pub fn write_wgs_directory(dir: &Path, archive: &WgsArchive) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for c in &archive.containers {
        validate_wgs_segment(&c.name, "container")?;
        let folder_name = format_guid_mixed_hex(&c.folder_guid);
        let cdir = dir.join(&folder_name);
        fs::create_dir_all(&cdir)?;
        for b in &c.blobs {
            validate_wgs_segment(&b.name, "blob")?;
            let blob_file = format_guid_mixed_hex(&b.guid2);
            atomic_write(&cdir.join(blob_file), &b.data)?;
        }
        let cidx = encode_container_index(&c.blobs)?;
        atomic_write(&cdir.join(format!("container.{}", c.container_num)), &cidx)?;
    }
    let idx = encode_containers_index(archive)?;
    atomic_write(&dir.join("containers.index"), &idx)?;
    Ok(())
}

/// Imports a WGS directory into Krait's local save layout (`<saves_dir>/<container>/<blob>`).
pub fn import_wgs_to_krait_saves(
    wgs_dir: &Path,
    saves_dir: &Path,
) -> io::Result<WgsTransferReport> {
    let archive = read_wgs_directory(wgs_dir)?;
    fs::create_dir_all(saves_dir)?;
    let mut report = WgsTransferReport {
        containers: archive.containers.len(),
        ..Default::default()
    };
    for c in &archive.containers {
        let rel_dir = c.name.as_str();
        validate_wgs_segment(rel_dir, "container")?;
        let out_cdir = saves_dir.join(rel_dir);
        fs::create_dir_all(&out_cdir)?;
        for b in &c.blobs {
            let rel = format!("{}/{}", c.name, b.name);
            if !is_safe_rel_path(&rel) {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    format!("unsafe save relative path: {rel:?}"),
                ));
            }
            let out_path = out_cdir.join(&b.name);
            atomic_write(&out_path, &b.data)?;
            report.blobs += 1;
            report.bytes += b.data.len() as u64;
            report.files_written.push(rel);
        }
    }
    Ok(report)
}

fn collect_save_containers(
    saves_dir: &Path,
) -> io::Result<BTreeMap<String, Vec<(String, PathBuf)>>> {
    let mut map: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();
    if !saves_dir.is_dir() {
        return Ok(map);
    }
    let mut entries: Vec<_> = fs::read_dir(saves_dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let fname = entry.file_name().to_string_lossy().into_owned();
        if fname.starts_with('.') || fname.contains(".krait_tmp.") {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            if !is_safe_path_segment(&fname) {
                continue;
            }
            let mut blobs: Vec<(String, PathBuf)> = Vec::new();
            let mut sub: Vec<_> = fs::read_dir(&path)?.collect::<Result<Vec<_>, _>>()?;
            sub.sort_by_key(|e| e.file_name());
            for se in sub {
                let sname = se.file_name().to_string_lossy().into_owned();
                if sname.starts_with('.') || sname.contains(".krait_tmp.") {
                    continue;
                }
                let spath = se.path();
                if spath.is_file() && is_safe_path_segment(&sname) {
                    blobs.push((sname, spath));
                }
            }
            if !blobs.is_empty() {
                map.insert(fname, blobs);
            }
        } else if path.is_file() && is_safe_path_segment(&fname) {
            map.entry("default".to_owned())
                .or_default()
                .push((fname, path));
        }
    }
    Ok(map)
}

/// Exports Krait's local save directory into a Windows Connected Storage `wgs` directory.
pub fn export_krait_saves_to_wgs(
    saves_dir: &Path,
    wgs_dir: &Path,
    scid: &str,
) -> io::Result<WgsTransferReport> {
    let grouped = collect_save_containers(saves_dir)?;
    let now_ft = crate::xbl_sign::current_filetime();
    let mut containers = Vec::with_capacity(grouped.len());
    let mut report = WgsTransferReport::default();

    for (cname, blob_list) in grouped {
        let folder_guid = deterministic_guid(&format!("krait-wgs-container:{scid}:{cname}"));
        let mut blobs = Vec::with_capacity(blob_list.len());
        for (bname, bpath) in blob_list {
            let data = fs::read(&bpath)?;
            let guid1 = deterministic_guid(&format!("krait-wgs-blob1:{scid}:{cname}:{bname}"));
            let guid2 = deterministic_guid(&format!("krait-wgs-blob2:{scid}:{cname}:{bname}"));
            report.blobs += 1;
            report.bytes += data.len() as u64;
            report.files_written.push(format!("{cname}/{bname}"));
            blobs.push(WgsBlob {
                name: bname,
                guid1,
                guid2,
                data,
            });
        }
        containers.push(WgsContainer {
            name: cname.clone(),
            display_name: cname,
            folder_guid,
            container_num: 1,
            flags: 0,
            modified_filetime: now_ft,
            blobs,
        });
    }
    report.containers = containers.len();
    let archive = WgsArchive {
        version: WGS_INDEX_VERSION_V14,
        store_id: scid.to_owned(),
        modified_filetime: now_ft,
        sync_counter: 1,
        containers,
    };
    write_wgs_directory(wgs_dir, &archive)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d =
            std::env::temp_dir().join(format!("krait_wgs_{tag}_{}_{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn roundtrips_wgs_binary_and_krait_saves_import_export() {
        let root = tmp_dir("roundtrip");
        let saves = root.join("saves");
        let wgs = root.join("wgs");
        let restored = root.join("restored");
        fs::create_dir_all(saves.join("slot1")).unwrap();
        fs::create_dir_all(saves.join("profile")).unwrap();
        fs::write(saves.join("slot1/data.bin"), b"\x01\x02\x03\x04SAVE").unwrap();
        fs::write(saves.join("profile/settings.json"), b"{\"audio\":80}").unwrap();

        let exp = export_krait_saves_to_wgs(&saves, &wgs, "00000000-0000-0000-0000-000012345678")
            .unwrap();
        assert_eq!(exp.containers, 2);
        assert_eq!(exp.blobs, 2);
        assert!(wgs.join("containers.index").is_file());

        let parsed = read_wgs_directory(&wgs).unwrap();
        assert_eq!(parsed.version, WGS_INDEX_VERSION_V14);
        assert_eq!(parsed.containers.len(), 2);

        let imp = import_wgs_to_krait_saves(&wgs, &restored).unwrap();
        assert_eq!(imp.containers, 2);
        assert_eq!(imp.blobs, 2);
        assert_eq!(
            fs::read(restored.join("slot1/data.bin")).unwrap(),
            b"\x01\x02\x03\x04SAVE"
        );
        assert_eq!(
            fs::read(restored.join("profile/settings.json")).unwrap(),
            b"{\"audio\":80}"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_malformed_and_traversal_wgs_entries() {
        assert!(decode_containers_index(&[0, 1]).is_err());
        let bad_ver = [0x99u8, 0, 0, 0, 0, 0, 0, 0];
        assert!(decode_containers_index(&bad_ver).is_err());

        let mut bad_archive = WgsArchive {
            version: WGS_INDEX_VERSION_V14,
            store_id: "scid".to_owned(),
            modified_filetime: 0,
            sync_counter: 1,
            containers: vec![WgsContainer {
                name: "../escape".to_owned(),
                display_name: "bad".to_owned(),
                folder_guid: [1u8; 16],
                container_num: 1,
                flags: 0,
                modified_filetime: 0,
                blobs: Vec::new(),
            }],
        };
        assert!(encode_containers_index(&bad_archive).is_err());

        bad_archive.containers[0].name = "valid".to_owned();
        let bad_blob = vec![WgsBlob {
            name: "a/b".to_owned(),
            guid1: [0u8; 16],
            guid2: [0u8; 16],
            data: b"x".to_vec(),
        }];
        assert!(encode_container_index(&bad_blob).is_err());
        assert!(decode_container_index(&[4, 0, 0, 0, 1, 0, 0, 0]).is_err());
    }
}
