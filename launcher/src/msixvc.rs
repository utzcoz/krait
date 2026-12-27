// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

const XVD_HEADER_OFFSET: usize = 0x200;
const XVD_MAGIC: &[u8; 8] = b"msft-xvd";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XvdHeaderInfo {
    pub magic: String,
    pub volume_flags: u32,
    pub format_version: u32,
    pub content_id_hex: String,
    pub volume_size: u64,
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

pub fn parse_xvd_header_bytes(buf: &[u8]) -> Result<XvdHeaderInfo, String> {
    if buf.len() < XVD_HEADER_OFFSET + 0x100 {
        return Err("package buffer too small for XVD header".into());
    }
    let hdr = &buf[XVD_HEADER_OFFSET..];
    if &hdr[0..8] != XVD_MAGIC {
        return Err("missing msft-xvd magic at offset 0x200".into());
    }
    let volume_flags = read_u32_le(hdr, 0x08);
    let format_version = read_u32_le(hdr, 0x0C);
    let mut content_id = String::with_capacity(32);
    for b in &hdr[0x10..0x20] {
        content_id.push_str(&format!("{b:02x}"));
    }
    let volume_size = read_u64_le(hdr, 0x28);

    Ok(XvdHeaderInfo {
        magic: "msft-xvd".into(),
        volume_flags,
        format_version,
        content_id_hex: content_id,
        volume_size,
    })
}

pub fn inspect_package_file(path: &Path) -> Result<XvdHeaderInfo, String> {
    let mut file =
        File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let mut buf = vec![0u8; XVD_HEADER_OFFSET + 0x100];
    let n = file
        .read(&mut buf)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    buf.truncate(n);
    parse_xvd_header_bytes(&buf)
}

pub fn ensure_default_profile(data_dir: &Path) -> io::Result<PathBuf> {
    let profile_dir = data_dir.join("profiles").join("default");
    fs::create_dir_all(&profile_dir)?;
    let profile_file = profile_dir.join("profile.json");
    if !profile_file.exists() {
        let json = "{\n  \"gamertag\": \"KraitPlayer\",\n  \"xuid\": 2533276054864201,\n  \"locale\": \"en-US\"\n}\n";
        fs::write(&profile_file, json)?;
    }
    Ok(profile_dir)
}

pub fn detect_xodus_binary() -> bool {
    Command::new("xodus")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_synthetic_xvd_header() {
        let mut buf = vec![0u8; 0x400];
        let hdr = &mut buf[XVD_HEADER_OFFSET..];
        hdr[0..8].copy_from_slice(b"msft-xvd");
        hdr[0x08..0x0C].copy_from_slice(&0x00000003u32.to_le_bytes());
        hdr[0x0C..0x10].copy_from_slice(&1u32.to_le_bytes());
        hdr[0x10..0x20].copy_from_slice(&[0xAB; 16]);
        hdr[0x28..0x30].copy_from_slice(&(1024u64 * 1024 * 64).to_le_bytes());

        let info = parse_xvd_header_bytes(&buf).expect("valid XVD header");
        assert_eq!(info.magic, "msft-xvd");
        assert_eq!(info.volume_flags, 3);
        assert_eq!(info.format_version, 1);
        assert_eq!(info.content_id_hex.len(), 32);
        assert_eq!(info.volume_size, 64 * 1024 * 1024);
    }

    #[test]
    fn rejects_invalid_xvd_magic() {
        let buf = vec![0u8; 0x400];
        assert!(parse_xvd_header_bytes(&buf).is_err());
    }

    #[test]
    fn creates_default_profile_json() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data_dir = std::env::temp_dir().join(format!("krait_profile_test_{stamp}"));
        let dir = ensure_default_profile(&data_dir).unwrap();
        let content = fs::read_to_string(dir.join("profile.json")).unwrap();
        assert!(content.contains("KraitPlayer"));
        let _ = fs::remove_dir_all(&data_dir);
    }
}
