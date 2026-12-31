// SPDX-License-Identifier: GPL-3.0-only

use std::env;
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
    pub not_after_epoch: Option<u64>,
}

impl XodusSession {
    pub fn is_expired(&self, now_epoch: u64) -> bool {
        self.not_after_epoch
            .is_some_and(|exp| now_epoch.saturating_add(60) >= exp)
    }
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

fn read_up_to(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0usize;
    while total < buf.len() {
        match file.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(total)
}

pub fn inspect_package_file(path: &Path) -> Result<XvdHeaderInfo, String> {
    let mut file =
        File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let mut buf = vec![0u8; XVD_HEADER_OFFSET + 0x100];
    let n = read_up_to(&mut file, &mut buf)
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

pub fn unpack_package(
    pkg_path: &Path,
    out_dir: &Path,
    cik_path: Option<&Path>,
) -> Result<usize, String> {
    let mut file =
        File::open(pkg_path).map_err(|e| format!("failed to open {}: {e}", pkg_path.display()))?;
    let mut probe = vec![0u8; XVD_PAYLOAD_OFFSET + 8];
    let n = read_up_to(&mut file, &mut probe)
        .map_err(|e| format!("failed to read {}: {e}", pkg_path.display()))?;
    if n >= XVD_PAYLOAD_OFFSET + 8
        && &probe[XVD_PAYLOAD_OFFSET..XVD_PAYLOAD_OFFSET + 8] == XVD_PAYLOAD_MAGIC
    {
        return unpack_unencrypted_xvd(pkg_path, out_dir);
    }
    crate::xvc::unpack_xvc_file(pkg_path, out_dir, cik_path)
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

fn save_session_file(path: &Path, session: &XodusSession) -> io::Result<PathBuf> {
    let mut obj = serde_json::Map::new();
    obj.insert("gamertag".to_owned(), serde_json::json!(session.gamertag));
    obj.insert("xuid".to_owned(), serde_json::json!(session.xuid));
    obj.insert("token".to_owned(), serde_json::json!(session.token));
    obj.insert("store_id".to_owned(), serde_json::json!(session.store_id));
    if let Some(exp) = session.not_after_epoch {
        obj.insert("not_after_epoch".to_owned(), serde_json::json!(exp));
    }
    let mut json =
        serde_json::to_string_pretty(&serde_json::Value::Object(obj)).map_err(io::Error::other)?;
    json.push('\n');

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_name = format!(
        ".{}.tmp.{}.{stamp}",
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("session"),
        std::process::id()
    );
    let tmp_path = path
        .parent()
        .map_or_else(|| PathBuf::from(&tmp_name), |p| p.join(&tmp_name));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp_path)?;
    use std::io::Write;
    let write_res = f.write_all(json.as_bytes()).and_then(|()| f.flush());
    drop(f);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(path.to_path_buf())
}

fn load_session_file(path: &Path) -> Option<XodusSession> {
    let text = fs::read_to_string(path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&text).ok()?;
    let xuid = val
        .get("xuid")
        .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
        .unwrap_or(0);
    Some(XodusSession {
        gamertag: val.get("gamertag")?.as_str()?.to_owned(),
        xuid,
        token: val.get("token")?.as_str()?.to_owned(),
        store_id: val
            .get("store_id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned(),
        not_after_epoch: val.get("not_after_epoch").and_then(|v| v.as_u64()),
    })
}

pub fn save_xodus_session(data_dir: &Path, session: &XodusSession) -> io::Result<PathBuf> {
    let profile_dir = ensure_default_profile(data_dir)?;
    save_session_file(&profile_dir.join("xodus_session.json"), session)
}

pub fn load_xodus_session(data_dir: &Path) -> Option<XodusSession> {
    load_session_file(
        &data_dir
            .join("profiles")
            .join("default")
            .join("xodus_session.json"),
    )
}

pub fn save_device_bound_session(data_dir: &Path, session: &XodusSession) -> io::Result<PathBuf> {
    let profile_dir = ensure_default_profile(data_dir)?;
    save_session_file(&profile_dir.join("xodus_device_session.json"), session)
}

pub fn load_device_bound_session(data_dir: &Path) -> Option<XodusSession> {
    load_session_file(
        &data_dir
            .join("profiles")
            .join("default")
            .join("xodus_device_session.json"),
    )
}

pub fn resolve_device_bound_session(
    data_dir: &Path,
    relying_party: &str,
) -> Result<XodusSession, String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Some(sess) = load_device_bound_session(data_dir) {
        if sess.store_id == relying_party && !sess.token.is_empty() && !sess.is_expired(now) {
            return Ok(sess);
        }
    }
    let mut sess = fetch_xodus_device_bound_xsts(relying_party)?;
    sess.store_id = relying_party.to_owned();
    let _ = save_device_bound_session(data_dir, &sess);
    Ok(sess)
}

pub fn parse_xodus_xsts_json(raw: &str) -> Result<XodusSession, String> {
    let val: serde_json::Value = serde_json::from_str(raw)
        .map_err(|e| format!("failed to parse xodus-cli xsts JSON output: {e}"))?;
    let authorization = val
        .get("authorization")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or("xodus-cli xsts output missing authorization field")?
        .to_owned();
    let gamertag = val
        .get("gamertag")
        .and_then(|v| v.as_str())
        .unwrap_or("KraitPlayer")
        .to_owned();
    let xuid = val
        .get("xuid")
        .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
        .unwrap_or(0);
    let not_after_epoch = val.get("not_after_epoch").and_then(|v| v.as_u64());
    Ok(XodusSession {
        gamertag,
        xuid,
        token: authorization,
        store_id: String::new(),
        not_after_epoch,
    })
}

pub fn normalize_hex_title_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let val = u32::from_str_radix(hex, 16).ok()?;
    if val == 0 {
        return None;
    }
    Some(format!("0x{hex}"))
}

pub fn fetch_xodus_xsts_session_for_rp(relying_party: &str) -> Result<XodusSession, String> {
    let bin = find_xodus_binary().ok_or(
        "xodus-cli binary not found; set KRAIT_XODUS_BIN, place xodus-cli in ~/.local/bin, or build third_party/xodus",
    )?;
    let mut cmd = build_xodus_command(&bin, "xsts", allow_xodus_log_from_env());
    cmd.args(["--relying-party", relying_party, "--json"]);
    let output = cmd
        .output()
        .map_err(|e| format!("failed to execute {} xsts: {e}", bin.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("xodus-cli xsts failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_xodus_xsts_json(&stdout)
}

pub fn fetch_xodus_device_bound_xsts(relying_party: &str) -> Result<XodusSession, String> {
    let bin = find_xodus_binary().ok_or(
        "xodus-cli binary not found; set KRAIT_XODUS_BIN, place xodus-cli in ~/.local/bin, or build third_party/xodus",
    )?;
    let mut cmd = build_xodus_command(&bin, "xsts", allow_xodus_log_from_env());
    cmd.args(["--relying-party", relying_party, "--device-bound", "--json"]);
    let output = cmd
        .output()
        .map_err(|e| format!("failed to execute {} xsts: {e}", bin.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "xodus-cli xsts --device-bound failed: {}",
            stderr.trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_xodus_xsts_json(&stdout)
}

pub fn fetch_xodus_xsts_session_for_title(
    relying_party: &str,
    msa_app_id: Option<&str>,
    title_id: Option<&str>,
) -> Result<XodusSession, String> {
    let msa_clean = msa_app_id.map(str::trim).filter(|s| !s.is_empty());
    let tid_clean = title_id.and_then(normalize_hex_title_id);
    if let Some(tid_hex) = tid_clean {
        let bin = find_xodus_binary().ok_or(
            "xodus-cli binary not found; set KRAIT_XODUS_BIN, place xodus-cli in ~/.local/bin, or build third_party/xodus",
        )?;
        let mut cmd = build_xodus_command(&bin, "xsts", allow_xodus_log_from_env());
        cmd.args(["--relying-party", relying_party, "--title-id", &tid_hex]);
        if let Some(aid) = msa_clean {
            cmd.args(["--msa-app-id", aid]);
        }
        cmd.arg("--json");
        let output = cmd
            .output()
            .map_err(|e| format!("failed to execute {} xsts: {e}", bin.display()))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("unexpected argument") {
                return fetch_xodus_xsts_session_for_rp(relying_party);
            }
            return Err(format!("xodus-cli xsts failed: {}", stderr.trim()));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        return parse_xodus_xsts_json(&stdout);
    }
    fetch_xodus_xsts_session_for_rp(relying_party)
}

pub fn refresh_xodus_xsts_session(
    data_dir: &Path,
    relying_party: &str,
) -> Result<XodusSession, String> {
    let mut session = fetch_xodus_xsts_session_for_rp(relying_party)?;
    if let Some(prev) = load_xodus_session(data_dir) {
        if session.store_id.is_empty() {
            session.store_id = prev.store_id;
        }
        if session.xuid == 0 {
            session.xuid = prev.xuid;
        }
    }
    save_xodus_session(data_dir, &session)
        .map_err(|e| format!("failed to save xodus session: {e}"))?;
    let profile_dir = ensure_default_profile(data_dir)
        .map_err(|e| format!("failed to update profile directory: {e}"))?;
    let mut prof = krait_cloud::load_saved_profile(&profile_dir).unwrap_or_default();
    if !session.gamertag.is_empty() {
        prof.gamertag = session.gamertag.clone();
    }
    if session.xuid != 0 {
        prof.xuid = session.xuid;
    }
    let _ = krait_cloud::save_profile(&profile_dir, &prof);
    Ok(session)
}

pub fn resolve_online_session(data_dir: &Path) -> Option<XodusSession> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Some(sess) = load_xodus_session(data_dir) {
        if !sess.is_expired(now) && !sess.token.is_empty() {
            return Some(sess);
        }
    }
    refresh_xodus_xsts_session(data_dir, "http://xboxlive.com").ok()
}

pub fn resolve_online_session_for_title(
    data_dir: &Path,
    msa_app_id: Option<&str>,
    title_id: Option<&str>,
) -> Option<XodusSession> {
    let msa_clean = msa_app_id.map(str::trim).filter(|s| !s.is_empty());
    let tid_clean = title_id.and_then(normalize_hex_title_id);
    if let Some(tid_hex) = tid_clean {
        if let Ok(mut session) =
            fetch_xodus_xsts_session_for_title("http://xboxlive.com", msa_clean, Some(&tid_hex))
        {
            if let Some(prev) = load_xodus_session(data_dir) {
                if session.store_id.is_empty() {
                    session.store_id = prev.store_id;
                }
                if session.xuid == 0 {
                    session.xuid = prev.xuid;
                }
            }
            if let Ok(profile_dir) = ensure_default_profile(data_dir) {
                if !session.gamertag.is_empty() && session.xuid != 0 {
                    let mut prof =
                        krait_cloud::load_saved_profile(&profile_dir).unwrap_or_default();
                    prof.gamertag = session.gamertag.clone();
                    prof.xuid = session.xuid;
                    let _ = krait_cloud::save_profile(&profile_dir, &prof);
                }
            }
            return Some(session);
        }
    }
    resolve_online_session(data_dir)
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_xodus_binary_from(
    override_path: Option<&Path>,
    search_candidates: &[PathBuf],
) -> Option<PathBuf> {
    if let Some(path) = override_path {
        if path.is_file() {
            return Some(path.to_path_buf());
        }
        return None;
    }
    for candidate in search_candidates {
        if candidate.is_file() {
            return Some(candidate.clone());
        }
    }
    None
}

pub fn find_xodus_binary() -> Option<PathBuf> {
    if let Some(env_val) = env::var_os("KRAIT_XODUS_BIN") {
        let p = PathBuf::from(env_val);
        if p.is_file() {
            return Some(p);
        }
        return None;
    }
    if let Some(p) = find_in_path("xodus-cli") {
        return Some(p);
    }
    if let Some(p) = find_in_path("xodus") {
        return Some(p);
    }
    let mut candidates = Vec::new();
    if let Some(home) = env::var_os("HOME") {
        candidates.push(PathBuf::from(home).join(".local/bin/xodus-cli"));
    }
    candidates.push(PathBuf::from("third_party/xodus/target/release/xodus-cli"));
    candidates.push(PathBuf::from("third_party/xodus/target/debug/xodus-cli"));
    if let Ok(exe) = env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(4) {
            candidates.push(ancestor.join("third_party/xodus/target/release/xodus-cli"));
            candidates.push(ancestor.join("third_party/xodus/target/debug/xodus-cli"));
        }
    }
    find_xodus_binary_from(None, &candidates)
}

pub fn detect_xodus_binary() -> bool {
    find_xodus_binary().is_some()
}

pub fn xodus_submodule_present() -> bool {
    Path::new("third_party/xodus/Cargo.toml").is_file()
}

fn build_xodus_command(bin: &Path, subcommand: &str, allow_xodus_log: bool) -> Command {
    let mut cmd = Command::new(bin);
    cmd.arg(subcommand)
        .env_remove("KRAIT_CLOUD_PASS")
        .env_remove("KRAIT_CLOUD_TOKEN")
        .env_remove("KRAIT_CLOUD_USER");
    if !allow_xodus_log {
        cmd.env_remove("XODUS_LOG");
    }
    cmd
}

fn allow_xodus_log_from_env() -> bool {
    env::var("KRAIT_ALLOW_XODUS_LOG").ok().as_deref() == Some("1")
}

fn normalize_with_existing_ancestor(path: &Path) -> PathBuf {
    use std::path::Component;
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else if let Ok(cwd) = env::current_dir() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    };
    let mut resolved = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::Prefix(p) => resolved.push(p.as_os_str()),
            Component::RootDir => resolved.push(Component::RootDir),
            Component::CurDir => {}
            Component::ParentDir => {
                if resolved.exists() {
                    if let Ok(canon) = fs::canonicalize(&resolved) {
                        resolved = canon;
                    }
                }
                if !resolved.pop() {
                    resolved.push(Component::RootDir);
                }
            }
            Component::Normal(part) => {
                resolved.push(part);
                if resolved.exists() {
                    if let Ok(canon) = fs::canonicalize(&resolved) {
                        resolved = canon;
                    }
                }
            }
        }
    }
    resolved
}

fn is_path_inside_root(candidate: &Path, root: &Path) -> bool {
    let norm_root = normalize_with_existing_ancestor(root);
    let norm_cand = normalize_with_existing_ancestor(candidate);
    norm_cand.starts_with(&norm_root)
}

fn detect_krait_repo_root() -> Option<PathBuf> {
    let cwd = env::current_dir().ok()?;
    for ancestor in cwd.ancestors() {
        if ancestor.join(".git").exists()
            && ancestor.join("CMakeLists.txt").is_file()
            && ancestor.join("Cargo.toml").is_file()
        {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

pub fn ensure_outside_repo(dest: &Path) -> Result<(), String> {
    if let Some(root) = detect_krait_repo_root() {
        if is_path_inside_root(dest, &root) {
            return Err(format!(
                "refusing to write package data or extracted files inside the repository ({}); use an external directory such as ~/.local/share/krait-games/<game>",
                dest.display()
            ));
        }
    }
    Ok(())
}

pub fn run_xodus_auth(_data_dir: &Path) -> Result<String, String> {
    let bin = find_xodus_binary().ok_or(
        "xodus-cli binary not found; set KRAIT_XODUS_BIN, place xodus-cli in ~/.local/bin, or build third_party/xodus",
    )?;
    let status = build_xodus_command(&bin, "login", allow_xodus_log_from_env())
        .status()
        .map_err(|e| format!("failed to execute {}: {e}", bin.display()))?;
    if !status.success() {
        return Err("xodus-cli login command failed".into());
    }
    Ok("xodus-cli login completed (credentials stored in system keyring)".into())
}

pub fn run_xodus_passthrough(subcommand: &str, extra_args: &[String]) -> Result<i32, String> {
    let bin = find_xodus_binary().ok_or(
        "xodus-cli binary not found; set KRAIT_XODUS_BIN, place xodus-cli in ~/.local/bin, or build third_party/xodus",
    )?;
    let status = build_xodus_command(&bin, subcommand, allow_xodus_log_from_env())
        .args(extra_args)
        .status()
        .map_err(|e| format!("failed to execute {} {subcommand}: {e}", bin.display()))?;
    Ok(status.code().unwrap_or(1))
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
            not_after_epoch: Some(1_900_000_000),
        };
        save_xodus_session(&data_dir, &session).unwrap();
        assert_eq!(load_xodus_session(&data_dir), Some(session));
        let _ = fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn parses_xodus_xsts_json_and_checks_expiry() {
        let raw = r#"{"authorization":"XBL3.0 x=abc;def","uhs":"abc","token":"def","xuid":"2533276054864201","gamertag":"ExampleTag","not_after_epoch":2000}"#;
        let sess = parse_xodus_xsts_json(raw).unwrap();
        assert_eq!(sess.token, "XBL3.0 x=abc;def");
        assert_eq!(sess.xuid, 2533276054864201);
        assert_eq!(sess.gamertag, "ExampleTag");
        assert!(!sess.is_expired(1900));
        assert!(sess.is_expired(1940));
        assert!(parse_xodus_xsts_json(r#"{"uhs":"abc"}"#).is_err());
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

    #[test]
    fn finds_xodus_binary_from_override_and_candidates() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_xodus_find_{stamp}"));
        fs::create_dir_all(&root).unwrap();
        let fake_bin = root.join("xodus-cli");
        fs::write(&fake_bin, "#!/bin/sh\nexit 0\n").unwrap();
        let missing = root.join("does-not-exist");

        assert_eq!(
            find_xodus_binary_from(Some(&fake_bin), &[]),
            Some(fake_bin.clone())
        );
        assert_eq!(
            find_xodus_binary_from(Some(&missing), std::slice::from_ref(&fake_bin)),
            None
        );
        assert_eq!(
            find_xodus_binary_from(None, &[missing, fake_bin.clone()]),
            Some(fake_bin)
        );
        assert_eq!(find_xodus_binary_from(None, &[]), None);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scrubs_xodus_log_unless_explicitly_allowed() {
        let bin = Path::new("xodus-cli");
        let scrubbed = build_xodus_command(bin, "login", false);
        assert!(scrubbed
            .get_envs()
            .any(|(k, v)| k == "XODUS_LOG" && v.is_none()));

        let allowed = build_xodus_command(bin, "login", true);
        assert!(!allowed.get_envs().any(|(k, _)| k == "XODUS_LOG"));
    }

    #[test]
    fn detects_paths_inside_repository_root() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("krait_repo_guard_{stamp}"));
        let repo = base.join("repo");
        let external = base.join("external_games");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&external).unwrap();

        assert!(is_path_inside_root(&repo, &repo));
        assert!(is_path_inside_root(&repo.join("nonexistent/game"), &repo));
        assert!(!is_path_inside_root(&external.join("game"), &repo));
        assert!(!is_path_inside_root(
            &repo.join("nonexistent/../../external_games/game"),
            &repo
        ));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn normalizes_hex_title_ids() {
        assert_eq!(
            normalize_hex_title_id("1a2b3c4d"),
            Some("0x1a2b3c4d".to_owned())
        );
        assert_eq!(
            normalize_hex_title_id("0X1A2B3C4D"),
            Some("0x1A2B3C4D".to_owned())
        );
        assert_eq!(
            normalize_hex_title_id("  12345678  "),
            Some("0x12345678".to_owned())
        );
        assert_eq!(normalize_hex_title_id("00000000"), None);
        assert_eq!(normalize_hex_title_id("0x0"), None);
        assert_eq!(normalize_hex_title_id(""), None);
        assert_eq!(normalize_hex_title_id("not-hex"), None);
    }

    #[test]
    fn caches_device_bound_session_with_rp_and_expiry() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data_dir = std::env::temp_dir().join(format!("krait_dev_sess_{stamp}"));
        let future_exp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3_600;
        let session = XodusSession {
            gamertag: "SampleTag".into(),
            xuid: 99,
            token: "XBL3.0 x=uhs;devtok".into(),
            store_id: "http://xboxlive.com".into(),
            not_after_epoch: Some(future_exp),
        };
        let path = save_device_bound_session(&data_dir, &session).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        assert_eq!(load_device_bound_session(&data_dir), Some(session.clone()));
        let resolved = resolve_device_bound_session(&data_dir, "http://xboxlive.com").unwrap();
        assert_eq!(resolved, session);
        let _ = fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn session_json_handles_special_chars_and_rejects_null_auth() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data_dir = std::env::temp_dir().join(format!("krait_sess_esc_{stamp}"));
        let session = XodusSession {
            gamertag: "Tag\"With\\Slash\nLine".into(),
            xuid: 12345,
            token: "XBL3.0 x=a;b\"c".into(),
            store_id: "9N\"TEST".into(),
            not_after_epoch: None,
        };
        save_xodus_session(&data_dir, &session).unwrap();
        assert_eq!(load_xodus_session(&data_dir), Some(session));
        assert!(parse_xodus_xsts_json(r#"{"authorization":null,"gamertag":"oops"}"#).is_err());
        let _ = fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn path_guard_resolves_symlinks_before_parent_traversal() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("krait_repo_symlink_{stamp}"));
        let repo = base.join("repo");
        let repo_sub = repo.join("sub");
        let external = base.join("external");
        fs::create_dir_all(&repo_sub).unwrap();
        fs::create_dir_all(&external).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&repo_sub, external.join("link_in")).unwrap();
        assert!(is_path_inside_root(
            &external.join("link_in/../inside_target"),
            &repo
        ));
        let _ = fs::remove_dir_all(&base);
    }
}
