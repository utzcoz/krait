// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

const XVD_HEADER_OFFSET: usize = 0x200;
const XVD_MAGIC: &[u8; 8] = b"msft-xvd";
const XVD_FLAG_ENCRYPTED: u32 = 0x00000001;
const XVD_PAYLOAD_OFFSET: usize = 0x1000;
const XVD_PAYLOAD_MAGIC: &[u8; 8] = b"KRXVDPAK";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XvdHeaderInfo {
    pub magic: String,
    pub volume_flags: u32,
    pub format_version: u32,
    pub content_id_hex: String,
    pub volume_size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XodusSession {
    pub gamertag: String,
    pub xuid: u64,
    pub token: String,
    pub store_id: String,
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

fn is_safe_rel_path(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.starts_with('\\')
        && !rel.contains("..")
        && !rel.contains('\0')
}

pub fn unpack_unencrypted_xvd(pkg_path: &Path, out_dir: &Path) -> Result<usize, String> {
    let bytes =
        fs::read(pkg_path).map_err(|e| format!("failed to read {}: {e}", pkg_path.display()))?;
    let info = parse_xvd_header_bytes(&bytes)?;
    if (info.volume_flags & XVD_FLAG_ENCRYPTED) != 0 {
        return Err(
            "package volume is encrypted; use xodus for authorized retail MSIXVC decryption".into(),
        );
    }
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("failed to create {}: {e}", out_dir.display()))?;
    if bytes.len() >= XVD_PAYLOAD_OFFSET + 12
        && &bytes[XVD_PAYLOAD_OFFSET..XVD_PAYLOAD_OFFSET + 8] == XVD_PAYLOAD_MAGIC
    {
        let count = read_u32_le(&bytes, XVD_PAYLOAD_OFFSET + 8) as usize;
        let mut pos = XVD_PAYLOAD_OFFSET + 12;
        let mut extracted = 0usize;
        for _ in 0..count {
            if pos + 8 > bytes.len() {
                return Err("truncated XVD payload entry header".into());
            }
            let name_len = read_u32_le(&bytes, pos) as usize;
            let data_len = read_u32_le(&bytes, pos + 4) as usize;
            pos += 8;
            if pos + name_len + data_len > bytes.len() {
                return Err("truncated XVD payload entry body".into());
            }
            let rel_name = std::str::from_utf8(&bytes[pos..pos + name_len])
                .map_err(|_| "invalid UTF-8 filename in XVD payload")?;
            pos += name_len;
            if !is_safe_rel_path(rel_name) {
                return Err(format!("unsafe path in XVD payload: {rel_name}"));
            }
            let dst = out_dir.join(rel_name);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
            }
            fs::write(&dst, &bytes[pos..pos + data_len])
                .map_err(|e| format!("failed to write {}: {e}", dst.display()))?;
            pos += data_len;
            extracted += 1;
        }
        return Ok(extracted);
    }

    let raw_out = out_dir.join("volume.bin");
    let start = XVD_PAYLOAD_OFFSET.min(bytes.len());
    fs::write(&raw_out, &bytes[start..])
        .map_err(|e| format!("failed to write {}: {e}", raw_out.display()))?;
    Ok(1)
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

fn json_field_str(text: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let idx = text.find(&pat)?;
    let colon = text[idx + pat.len()..].find(':')? + idx + pat.len();
    let q1 = text[colon + 1..].find('"')? + colon + 1;
    let q2 = text[q1 + 1..].find('"')? + q1 + 1;
    Some(text[q1 + 1..q2].to_owned())
}

fn json_field_u64(text: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{key}\"");
    let idx = text.find(&pat)?;
    let colon = text[idx + pat.len()..].find(':')? + idx + pat.len();
    let num_str: String = text[colon + 1..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    num_str.parse().ok()
}

pub fn save_xodus_session(data_dir: &Path, session: &XodusSession) -> io::Result<PathBuf> {
    let profile_dir = ensure_default_profile(data_dir)?;
    let path = profile_dir.join("xodus_session.json");
    let json = format!(
        "{{\n  \"gamertag\": \"{}\",\n  \"xuid\": {},\n  \"token\": \"{}\",\n  \"store_id\": \"{}\"\n}}\n",
        session.gamertag, session.xuid, session.token, session.store_id
    );
    fs::write(&path, json)?;
    Ok(path)
}

pub fn load_xodus_session(data_dir: &Path) -> Option<XodusSession> {
    let path = data_dir
        .join("profiles")
        .join("default")
        .join("xodus_session.json");
    let text = fs::read_to_string(path).ok()?;
    Some(XodusSession {
        gamertag: json_field_str(&text, "gamertag")?,
        xuid: json_field_u64(&text, "xuid").unwrap_or(0),
        token: json_field_str(&text, "token")?,
        store_id: json_field_str(&text, "store_id").unwrap_or_default(),
    })
}

pub fn detect_xodus_binary() -> bool {
    Command::new("xodus")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

pub fn run_xodus_auth(data_dir: &Path) -> Result<String, String> {
    if !detect_xodus_binary() {
        return Err("xodus binary not found on PATH; install xodus for SISU authentication".into());
    }
    let profile_dir = ensure_default_profile(data_dir)
        .map_err(|e| format!("failed to prepare profile dir: {e}"))?;
    let status = Command::new("xodus")
        .args(["auth", "--output"])
        .arg(profile_dir.join("xodus_session.json"))
        .status()
        .map_err(|e| format!("failed to execute xodus: {e}"))?;
    if !status.success() {
        return Err("xodus authentication command failed".into());
    }
    Ok(profile_dir.join("xodus_session.json").display().to_string())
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
        let session = XodusSession {
            gamertag: "TestUser".into(),
            xuid: 42,
            token: "tok123".into(),
            store_id: "9NTEST".into(),
        };
        save_xodus_session(&data_dir, &session).unwrap();
        assert_eq!(load_xodus_session(&data_dir), Some(session));
        let _ = fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn unpacks_unencrypted_xvd_and_rejects_encrypted() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_xvd_unpack_{stamp}"));
        fs::create_dir_all(&root).unwrap();

        let mut pkg = vec![0u8; XVD_PAYLOAD_OFFSET];
        pkg[XVD_HEADER_OFFSET..XVD_HEADER_OFFSET + 8].copy_from_slice(XVD_MAGIC);
        pkg[XVD_HEADER_OFFSET + 8..XVD_HEADER_OFFSET + 12].copy_from_slice(&0u32.to_le_bytes());
        pkg.extend_from_slice(XVD_PAYLOAD_MAGIC);
        pkg.extend_from_slice(&1u32.to_le_bytes());
        let name = b"sub/hello.txt";
        let data = b"krait-xvd-ok";
        pkg.extend_from_slice(&(name.len() as u32).to_le_bytes());
        pkg.extend_from_slice(&(data.len() as u32).to_le_bytes());
        pkg.extend_from_slice(name);
        pkg.extend_from_slice(data);

        let pkg_path = root.join("clean.xvd");
        fs::write(&pkg_path, &pkg).unwrap();
        let out_dir = root.join("out");
        assert_eq!(unpack_unencrypted_xvd(&pkg_path, &out_dir).unwrap(), 1);
        assert_eq!(
            fs::read_to_string(out_dir.join("sub/hello.txt")).unwrap(),
            "krait-xvd-ok"
        );

        pkg[XVD_HEADER_OFFSET + 8..XVD_HEADER_OFFSET + 12].copy_from_slice(&1u32.to_le_bytes());
        let enc_path = root.join("enc.xvd");
        fs::write(&enc_path, &pkg).unwrap();
        assert!(unpack_unencrypted_xvd(&enc_path, &out_dir).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
