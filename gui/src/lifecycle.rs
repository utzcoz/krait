// SPDX-License-Identifier: GPL-3.0-only

use crate::models::{
    AccountState, AchievementView, CheckpointInfo, GameEntry, GlobalSettings, LocalSaveSummary,
    PerGameConfig, RtaConnectionState, SaveBackupEntry,
};
use krait_run::msixvc::{
    find_xodus_binary, load_xodus_session, parse_xodus_xsts_json, save_xodus_session, XodusSession,
};
use krait_run::proton::find_proton_dir;
use std::env;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const APP_ID: &str = "io.github.krait.Krait";
pub const KRAIT_ICON_PNG: &[u8] = include_bytes!("../../assets/krait-icon.png");
pub const KRAIT_ICON_SVG: &[u8] = include_bytes!("../../assets/krait-icon.svg");

pub fn load_window_icon_rgba() -> Option<Arc<image::RgbaImage>> {
    let img = image::load_from_memory(KRAIT_ICON_PNG).ok()?;
    let rgba = img.to_rgba8();
    let resized = image::imageops::resize(&rgba, 128, 128, image::imageops::FilterType::Lanczos3);
    Some(Arc::new(resized))
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool, String> {
    if let Ok(existing) = fs::read(path) {
        if existing == bytes {
            return Ok(false);
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    krait_cloud::atomic_write(path, bytes)
        .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
    Ok(true)
}

fn escape_desktop_exec_arg(s: &str) -> String {
    let sanitized: String = s.chars().filter(|&c| c != '\r' && c != '\n').collect();
    let needs_quote = sanitized.bytes().any(|b| {
        matches!(
            b,
            b' ' | b'\t'
                | b'"'
                | b'\''
                | b'\\'
                | b'>'
                | b'<'
                | b'~'
                | b'|'
                | b'&'
                | b';'
                | b'$'
                | b'*'
                | b'?'
                | b'#'
                | b'('
                | b')'
                | b'`'
        )
    });
    let pct_escaped = sanitized.replace('%', "%%");
    if !needs_quote {
        return pct_escaped;
    }
    let mut out = String::with_capacity(pct_escaped.len() + 8);
    out.push('"');
    for ch in pct_escaped.chars() {
        if ch == '\\' {
            out.push_str("\\\\\\\\");
        } else if matches!(ch, '"' | '`' | '$') {
            out.push_str("\\\\");
            out.push(ch);
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

pub fn ensure_xdg_desktop_icon(
    xdg_data_dir: &Path,
    exe_path: Option<&Path>,
) -> Result<bool, String> {
    let mut changed = false;
    let png_path = xdg_data_dir.join("icons/hicolor/512x512/apps/krait-icon.png");
    let svg_path = xdg_data_dir.join("icons/hicolor/scalable/apps/krait-icon.svg");
    changed |= write_if_changed(&png_path, KRAIT_ICON_PNG)?;
    changed |= write_if_changed(&svg_path, KRAIT_ICON_SVG)?;

    let exec_str = exe_path
        .map(|p| escape_desktop_exec_arg(&p.to_string_lossy()))
        .unwrap_or_else(|| "krait-gui".to_owned());
    let desktop_path = xdg_data_dir.join(format!("applications/{APP_ID}.desktop"));
    let desktop = format!(
        "# SPDX-License-Identifier: GPL-3.0-only\n\
[Desktop Entry]\n\
Type=Application\n\
Name=Krait\n\
GenericName=Xbox / GDK Compatibility Launcher\n\
GenericName[zh_CN]=Xbox / GDK 兼容启动器\n\
GenericName[zh_TW]=Xbox / GDK 相容啟動器\n\
Comment=Run Xbox Series X|S and GDK software on Linux with Wine/Proton and Vulkan\n\
Comment[zh_CN]=在 Linux 上通过 Wine/Proton 和 Vulkan 运行 Xbox Series X|S 与 GDK 软件\n\
Comment[zh_TW]=在 Linux 上透過 Wine/Proton 與 Vulkan 執行 Xbox Series X|S 與 GDK 軟體\n\
Exec={exec_str}\n\
Icon=krait-icon\n\
Terminal=false\n\
Categories=Game;Emulator;Utility;\n\
Keywords=Xbox;GDK;GameCore;Proton;Wine;Vulkan;Launcher;\n\
StartupWMClass={APP_ID}\n"
    );
    changed |= write_if_changed(&desktop_path, desktop.as_bytes())?;
    Ok(changed)
}

fn should_skip_desktop_install(skip_env: Option<&str>, appimage_env: Option<&str>) -> bool {
    skip_env == Some("1") || appimage_env.is_some_and(|v| !v.is_empty())
}

pub fn install_user_desktop_icon_best_effort() {
    let skip_env = env::var("KRAIT_GUI_SKIP_DESKTOP_INSTALL").ok();
    let appimage_env = env::var("APPIMAGE").ok();
    if should_skip_desktop_install(skip_env.as_deref(), appimage_env.as_deref()) {
        return;
    }
    let Some(xdg_data) = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty() && p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    else {
        return;
    };
    let exe_path = env::current_exe().ok();
    let Ok(true) = ensure_xdg_desktop_icon(&xdg_data, exe_path.as_deref()) else {
        return;
    };
    let icon_root = xdg_data.join("icons/hicolor");
    let apps_root = xdg_data.join("applications");
    let _ = Command::new("gtk-update-icon-cache")
        .args(["-q", "-t", "-f"])
        .arg(&icon_root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = Command::new("update-desktop-database")
        .arg("-q")
        .arg(&apps_root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let sycoca = Command::new("kbuildsycoca6")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if sycoca.is_err() {
        let _ = Command::new("kbuildsycoca5")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

pub fn find_krait_run_bin() -> Option<PathBuf> {
    if let Some(v) = env::var_os("KRAIT_RUN_BIN") {
        let p = PathBuf::from(v);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sib = dir.join("krait-run");
            if sib.is_file() {
                return Some(sib);
            }
        }
    }
    let dev = PathBuf::from("target/debug/krait-run");
    if dev.is_file() {
        return Some(dev);
    }
    let rel = PathBuf::from("target/release/krait-run");
    if rel.is_file() {
        return Some(rel);
    }
    None
}

pub fn find_download_script() -> Option<PathBuf> {
    let local = PathBuf::from("scripts/download_game.sh");
    if local.is_file() {
        return Some(local);
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(prefix) = exe.parent().and_then(Path::parent) {
            let installed = prefix.join("share/krait/scripts/download_game.sh");
            if installed.is_file() {
                return Some(installed);
            }
        }
        for anc in exe.ancestors().skip(1).take(4) {
            let cand = anc.join("scripts/download_game.sh");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn configure_xodus_command(cmd: &mut Command, allow_log: bool) {
    if !allow_log {
        cmd.env_remove("XODUS_LOG");
    }
}

pub fn xodus_command(bin: &Path) -> Command {
    let mut cmd = Command::new(bin);
    let allow_log = env::var("KRAIT_ALLOW_XODUS_LOG").ok().as_deref() == Some("1");
    configure_xodus_command(&mut cmd, allow_log);
    cmd
}

pub fn xodus_supports_xsts(bin: &Path) -> bool {
    xodus_command(bin)
        .args(["xsts", "--help"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XodusCollectionItem {
    pub product_id: String,
    pub product_kind: String,
}

pub fn xodus_supports_collection(bin: &Path) -> bool {
    xodus_command(bin)
        .args(["collection", "--help"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn parse_xodus_collection_json(raw: &str) -> Result<Vec<XodusCollectionItem>, String> {
    let val: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid collection JSON: {e}"))?;
    let items = val
        .get("items")
        .and_then(serde_json::Value::as_array)
        .ok_or("collection JSON missing 'items' array")?;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in items {
        let Some(pid) = item
            .get("product_id")
            .or_else(|| item.get("productId"))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| s.len() == 12 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        else {
            continue;
        };
        if !seen.insert(pid.to_ascii_uppercase()) {
            continue;
        }
        let kind = item
            .get("product_kind")
            .or_else(|| item.get("productKind"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let status = item
            .get("status")
            .or_else(|| item.get("Status"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim();
        if !status.is_empty() && !status.eq_ignore_ascii_case("active") {
            continue;
        }
        out.push(XodusCollectionItem {
            product_id: pid.to_owned(),
            product_kind: kind,
        });
    }
    Ok(out)
}

pub fn fetch_xodus_collection(market: &str) -> Result<Vec<XodusCollectionItem>, String> {
    let mkt = market.trim().to_ascii_uppercase();
    if mkt.len() != 2 || !mkt.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(format!("invalid market code: {market}"));
    }
    let xodus =
        find_xodus_binary().ok_or("xodus-cli not found (run scripts/build_xodus.sh --cli-only)")?;
    if !xodus_supports_collection(&xodus) {
        return Err(
            "installed xodus-cli lacks 'collection' subcommand; rebuild with scripts/build_xodus.sh --cli-only"
                .to_owned(),
        );
    }
    let out = xodus_command(&xodus)
        .args(["collection", "--market", &mkt, "--json"])
        .output()
        .map_err(|e| format!("failed to run xodus-cli collection: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if err.is_empty() {
            "xodus-cli collection failed".to_owned()
        } else {
            err
        });
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_xodus_collection_json(&text)
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn probe_account(data_dir: &Path) -> AccountState {
    let xodus = find_xodus_binary();
    let xodus_available = xodus.is_some();
    let xodus_has_xsts = xodus.as_deref().is_some_and(xodus_supports_xsts);
    let profile_dir = data_dir.join("profiles").join("default");
    let saved = krait_cloud::load_saved_profile(&profile_dir);
    let gamerpic_path = {
        let p = profile_dir.join("gamerpic.png");
        p.is_file().then_some(p)
    };
    let saved_gt = saved
        .as_ref()
        .map(|p| p.gamertag.clone())
        .filter(|s| !s.is_empty());
    let modern_gt = saved
        .as_ref()
        .map(|p| p.modern_gamertag.clone())
        .unwrap_or_default();
    let unique_modern_gt = saved
        .as_ref()
        .map(|p| p.unique_modern_gamertag.clone())
        .unwrap_or_default();
    let saved_xuid = saved.as_ref().map(|p| p.xuid).unwrap_or(0);

    if let Some(sess) = load_xodus_session(data_dir) {
        let expired = sess.is_expired(unix_now());
        let gamertag = if !sess.gamertag.is_empty() {
            sess.gamertag
        } else {
            saved_gt.unwrap_or_else(|| "KraitPlayer".to_owned())
        };
        let xuid = if sess.xuid != 0 {
            sess.xuid
        } else {
            saved_xuid
        };
        AccountState {
            signed_in: !expired,
            gamertag,
            modern_gamertag: modern_gt,
            unique_modern_gamertag: unique_modern_gt,
            gamerpic_path,
            xuid,
            token_expires_epoch: sess.not_after_epoch,
            xodus_available,
            xodus_has_xsts,
            xodus_path: xodus.clone(),
            building_xodus: false,
            last_error: None,
            token_expired: expired,
            syncing: false,
            ..Default::default()
        }
    } else {
        AccountState {
            signed_in: false,
            gamertag: saved_gt.unwrap_or_else(|| "KraitPlayer".to_owned()),
            modern_gamertag: modern_gt,
            unique_modern_gamertag: unique_modern_gt,
            gamerpic_path,
            xuid: saved_xuid,
            token_expires_epoch: None,
            xodus_available,
            xodus_has_xsts,
            xodus_path: xodus,
            building_xodus: false,
            last_error: None,
            syncing: false,
            ..Default::default()
        }
    }
}

fn sync_profile_and_gamerpic(data_dir: &Path, sess: &XodusSession) {
    if sess.xuid == 0 || sess.token.is_empty() {
        return;
    }
    let profile_dir = data_dir.join("profiles").join("default");
    let prev = krait_cloud::load_saved_profile(&profile_dir);
    let gamerpic_path = profile_dir.join("gamerpic.png");
    if let Ok(mut prof) = krait_cloud::fetch_xbox_profile(sess.xuid, &sess.token) {
        let prev_url = prev
            .as_ref()
            .map(|p| p.gamerpic_url.clone())
            .unwrap_or_default();
        if let Some(prev_locale) = prev
            .as_ref()
            .map(|p| p.locale.trim())
            .filter(|l| !l.is_empty())
        {
            prof.locale = prev_locale.to_owned();
        }
        if !prof.gamerpic_url.is_empty()
            && (!gamerpic_path.is_file() || prof.gamerpic_url != prev_url)
        {
            let _ = krait_cloud::download_gamerpic(&prof.gamerpic_url, &gamerpic_path);
        }
        let _ = krait_cloud::save_profile(&profile_dir, &prof);
    }
}

pub fn fetch_xsts_for_party(relying_party: &str) -> Result<XodusSession, String> {
    let xodus =
        find_xodus_binary().ok_or("xodus-cli not found (run scripts/build_xodus.sh --cli-only)")?;
    if !xodus_supports_xsts(&xodus) {
        return Err("installed xodus-cli lacks 'xsts' subcommand; rebuild with scripts/build_xodus.sh --cli-only".to_owned());
    }
    let out = xodus_command(&xodus)
        .args(["xsts", "--relying-party", relying_party, "--json"])
        .output()
        .map_err(|e| format!("failed to run xodus-cli xsts: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if err.is_empty() {
            "xodus-cli xsts failed (sign in first)".to_owned()
        } else {
            err
        });
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_xodus_xsts_json(&text)
}

pub fn run_xodus_login(data_dir: &Path) -> Result<XodusSession, String> {
    let xodus =
        find_xodus_binary().ok_or("xodus-cli not found (run scripts/build_xodus.sh --cli-only)")?;
    let status = xodus_command(&xodus)
        .arg("login")
        .status()
        .map_err(|e| format!("failed to launch xodus-cli login: {e}"))?;
    if !status.success() {
        return Err("Xbox sign-in was cancelled or failed".to_owned());
    }
    let sess = fetch_xsts_for_party("http://xboxlive.com")?;
    let _ = save_xodus_session(data_dir, &sess);
    sync_profile_and_gamerpic(data_dir, &sess);
    Ok(sess)
}

pub fn refresh_account_session(data_dir: &Path) -> Result<XodusSession, String> {
    let sess = fetch_xsts_for_party("http://xboxlive.com")?;
    save_xodus_session(data_dir, &sess)
        .map_err(|e| format!("failed to save refreshed session: {e}"))?;
    sync_profile_and_gamerpic(data_dir, &sess);
    Ok(sess)
}

pub fn probe_or_refresh_account(data_dir: &Path) -> AccountState {
    let acc = probe_account(data_dir);
    if !acc.signed_in
        && acc.xodus_available
        && acc.xodus_has_xsts
        && refresh_account_session(data_dir).is_ok()
    {
        return probe_account(data_dir);
    }
    acc
}

pub struct AccountMultiplayerSnapshot {
    pub rta_state: RtaConnectionState,
    pub pending_invites: Vec<krait_cloud::XboxMultiplayerInvite>,
    pub joinable_handles: Vec<krait_cloud::XboxMultiplayerHandle>,
}

pub fn fetch_account_multiplayer(
    data_dir: &Path,
    rta_enabled: bool,
) -> Result<AccountMultiplayerSnapshot, String> {
    let sess = load_xodus_session(data_dir)
        .ok_or_else(|| "No saved Xbox session found; sign in first.".to_owned())?;
    if sess.is_expired(unix_now()) {
        return Err("Saved Xbox XSTS token expired; refresh to reconnect.".to_owned());
    }
    if sess.xuid == 0 || sess.token.is_empty() {
        return Err("Saved Xbox session is missing XUID or token.".to_owned());
    }
    let auth_header = sess.token.clone();
    let rta_state = if rta_enabled {
        if krait_cloud::probe_rta_endpoint_reachable(&krait_cloud::rta_ws_url()) {
            RtaConnectionState::Connected
        } else {
            RtaConnectionState::Offline
        }
    } else {
        RtaConnectionState::Offline
    };
    let pending_invites =
        krait_cloud::fetch_pending_invites(sess.xuid, &auth_header).unwrap_or_default();
    let joinable_handles =
        krait_cloud::fetch_joinable_friend_handles(sess.xuid, &auth_header).unwrap_or_default();
    Ok(AccountMultiplayerSnapshot {
        rta_state,
        pending_invites,
        joinable_handles,
    })
}

pub fn send_friend_invite(
    data_dir: &Path,
    session: &krait_cloud::XboxActiveSession,
    target_xuid: u64,
) -> Result<String, String> {
    let sess = load_xodus_session(data_dir)
        .ok_or_else(|| "No saved Xbox session found; sign in first.".to_owned())?;
    if sess.is_expired(unix_now()) {
        return Err("Saved Xbox XSTS token expired; refresh to reconnect.".to_owned());
    }
    krait_cloud::send_mpsd_invite_with_base(
        &krait_cloud::mpsd_base_url(),
        &sess.token,
        &session.session_ref,
        target_xuid,
        &session.title_id,
        None,
    )
}

pub fn leave_active_session(
    data_dir: &Path,
    session: &krait_cloud::XboxActiveSession,
) -> Result<(), String> {
    let sess = load_xodus_session(data_dir)
        .ok_or_else(|| "No saved Xbox session found; sign in first.".to_owned())?;
    if sess.is_expired(unix_now()) {
        return Ok(());
    }
    krait_cloud::leave_mpsd_session_with_base(
        &krait_cloud::mpsd_base_url(),
        &sess.token,
        &session.session_ref,
        sess.xuid,
        None,
    )
}

pub type AccountSocialSnapshot = (
    krait_cloud::XboxSocialSummary,
    krait_cloud::XboxPresenceRecord,
    Vec<krait_cloud::XboxFriendEntry>,
);

pub fn fetch_account_social(data_dir: &Path) -> Result<AccountSocialSnapshot, String> {
    let sess = load_xodus_session(data_dir)
        .ok_or_else(|| "No saved Xbox session found; sign in first.".to_owned())?;
    if sess.is_expired(unix_now()) {
        return Err("Saved Xbox XSTS token expired; refresh to reconnect.".to_owned());
    }
    if sess.xuid == 0 || sess.token.is_empty() {
        return Err("Saved Xbox session is missing XUID or token.".to_owned());
    }
    let summary = krait_cloud::fetch_xbox_social_summary(sess.xuid, &sess.token)?;
    let presence = krait_cloud::fetch_xbox_presence(sess.xuid, &sess.token).unwrap_or_else(|_| {
        krait_cloud::XboxPresenceRecord {
            xuid: sess.xuid,
            state: "Unknown".to_owned(),
            ..Default::default()
        }
    });
    let friends = krait_cloud::fetch_xbox_friends(sess.xuid, &sess.token).unwrap_or_default();
    Ok((summary, presence, friends))
}

pub fn run_xodus_logout(data_dir: &Path) -> Result<(), String> {
    if let Some(xodus) = find_xodus_binary() {
        let _ = xodus_command(&xodus).arg("logout").status();
    }
    let profile_dir = data_dir.join("profiles").join("default");
    let _ = fs::remove_file(profile_dir.join("xodus_session.json"));
    let _ = fs::remove_file(profile_dir.join("xodus_device_session.json"));
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct DownloadProgress {
    pub percent: Option<f32>,
    pub speed_text: Option<String>,
    pub eta_text: Option<String>,
    pub extracting: bool,
}

pub fn strip_ansi_escapes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

pub fn read_cr_lf_lines<R: std::io::Read, F: FnMut(String)>(
    mut reader: R,
    max_line_bytes: usize,
    mut on_line: F,
) {
    let cap = max_line_bytes.max(1);
    let mut buf = [0u8; 4096];
    let mut current: Vec<u8> = Vec::with_capacity(cap.min(1024));
    let emit = |raw: &mut Vec<u8>, cb: &mut F| {
        if raw.is_empty() {
            return;
        }
        let lossy = String::from_utf8_lossy(raw);
        let cleaned = strip_ansi_escapes(&lossy);
        let trimmed = cleaned.trim();
        if !trimmed.is_empty() {
            cb(trimmed.to_owned());
        }
        raw.clear();
    };
    while let Ok(n) = reader.read(&mut buf) {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\r' || b == b'\n' {
                emit(&mut current, &mut on_line);
            } else if current.len() < cap {
                current.push(b);
            }
        }
    }
    emit(&mut current, &mut on_line);
}

fn is_axel_eta_token(token: &str) -> bool {
    let b = token.trim();
    if b.is_empty() || b.len() > 12 {
        return false;
    }
    if b.contains(':') {
        return b.bytes().all(|c| c.is_ascii_digit() || c == b':')
            && b.bytes().any(|c| c.is_ascii_digit());
    }
    // Support axel >=1h formats such as "1h05", "12h30", "1h05m", "2d04", "2d04h".
    let bytes = b.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 || i >= bytes.len() {
        return false;
    }
    let sep = bytes[i];
    if sep != b'h' && sep != b'd' {
        return false;
    }
    i += 1;
    let digits_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start {
        return false;
    }
    let rest = &bytes[i..];
    rest.is_empty() || (sep == b'h' && rest == b"m") || (sep == b'd' && rest == b"h")
}

pub fn parse_axel_progress(line: &str) -> DownloadProgress {
    let latest = line
        .split('\r')
        .map(str::trim)
        .rfind(|s| !s.is_empty())
        .unwrap_or("");
    let cleaned = strip_ansi_escapes(latest);
    let trimmed = cleaned.trim();
    let mut p = DownloadProgress {
        percent: None,
        speed_text: None,
        eta_text: None,
        extracting: trimmed.contains("Extracting package") || trimmed.contains("extracting"),
    };
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some((pct_raw, _)) = rest.split_once('%') {
            if let Ok(v) = pct_raw.trim().parse::<f32>() {
                p.percent = Some(v.clamp(0.0, 100.0));
            }
        }
    }
    let mut brackets = Vec::new();
    let mut rest = trimmed;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        if let Some(close) = after.find(']') {
            brackets.push(after[..close].trim());
            rest = &after[close + 1..];
        } else {
            break;
        }
    }
    for b in brackets {
        if b.ends_with("/s") {
            p.speed_text = Some(b.to_owned());
        } else if is_axel_eta_token(b) {
            p.eta_text = Some(b.to_owned());
        }
    }
    p
}

pub fn sanitize_title_id(id: &str) -> Option<String> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains("..")
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    Some(trimmed.to_owned())
}

pub fn spawn_download(
    product_id: &str,
    market: &str,
    games_dir: &Path,
    threads: u32,
) -> Result<Child, String> {
    let pid = product_id.trim();
    if pid.is_empty() || pid.starts_with('-') || !pid.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(format!("invalid product ID: {product_id}"));
    }
    let mkt = market.trim();
    if mkt.len() != 2 || !mkt.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(format!("invalid market code: {market}"));
    }
    let script = find_download_script().ok_or("scripts/download_game.sh not found")?;
    let mut cmd = Command::new("bash");
    if let Some(krait_run) = find_krait_run_bin() {
        cmd.env("KRAIT_RUN_BIN", krait_run);
    }
    cmd.arg(&script)
        .arg(pid)
        .arg(mkt)
        .arg("--threads")
        .arg(threads.clamp(1, 32).to_string())
        .arg("--out")
        .arg(games_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    cmd.spawn()
        .map_err(|e| format!("failed to start download for {pid}: {e}"))
}

pub fn kill_process_group(pid: u32) {
    if pid <= 1 || pid > i32::MAX as u32 {
        return;
    }
    unsafe {
        let _ = libc::kill(-(pid as i32), libc::SIGTERM);
        let _ = libc::kill(pid as i32, libc::SIGTERM);
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    unsafe {
        let _ = libc::kill(-(pid as i32), libc::SIGKILL);
        let _ = libc::kill(pid as i32, libc::SIGKILL);
    }
}

pub fn build_launch_args(
    entry: &GameEntry,
    per_cfg: &PerGameConfig,
    global_cfg: &GlobalSettings,
) -> Result<Vec<String>, String> {
    let install_dir = entry
        .install_dir
        .as_ref()
        .ok_or("game is not installed locally")?;
    let mut args = vec![
        install_dir.to_string_lossy().into_owned(),
        format!("--runtime={}", per_cfg.runtime),
        format!("--profile={}", per_cfg.profile),
        format!("--overlay={}", per_cfg.overlay),
        "--data-dir".to_owned(),
        global_cfg.data_dir.to_string_lossy().into_owned(),
    ];
    let target_eff = match per_cfg.target_override.trim().to_ascii_lowercase().as_str() {
        "pc" => Some("pc"),
        "scarlett" => Some("scarlett"),
        "xboxone" => Some("xboxone"),
        _ if entry.is_console_package() => Some("scarlett"),
        _ => None,
    };
    if let Some(target) = target_eff {
        args.push(format!("--target={target}"));
    }
    if per_cfg.offline {
        args.push("--offline".to_owned());
    } else {
        args.push("--online".to_owned());
    }
    if per_cfg.cloud_sync {
        args.push("--cloud-sync".to_owned());
        if !per_cfg.cloud_remote.trim().is_empty() {
            args.push("--cloud-remote".to_owned());
            args.push(per_cfg.cloud_remote.trim().to_owned());
        }
        args.push(format!("--sync-conflict={}", per_cfg.sync_conflict));
    }
    if per_cfg.override_bundled {
        args.push("--override-bundled".to_owned());
    }
    if per_cfg.no_media_codec {
        args.push("--no-media-codec".to_owned());
    }
    if per_cfg.no_notifications {
        args.push("--no-notifications".to_owned());
    }
    if per_cfg.nvapi {
        args.push("--nvapi".to_owned());
    }
    let pdir = if !per_cfg.proton_dir.trim().is_empty() {
        per_cfg.proton_dir.trim()
    } else {
        global_cfg.proton_dir.trim()
    };
    if !pdir.is_empty() {
        args.push("--proton-dir".to_owned());
        args.push(pdir.to_owned());
    }
    for tok in per_cfg.extra_args.split_whitespace() {
        args.push(tok.to_owned());
    }
    Ok(args)
}

pub fn spawn_game(
    entry: &GameEntry,
    per_cfg: &PerGameConfig,
    global_cfg: &GlobalSettings,
) -> Result<Child, String> {
    let bin = find_krait_run_bin().ok_or("krait-run binary not found")?;
    let args = build_launch_args(entry, per_cfg, global_cfg)?;
    let mut cmd = Command::new(&bin);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    if (per_cfg.auth_sign || per_cfg.live_multiplayer) && !per_cfg.offline {
        cmd.env("KRAIT_AUTH_SIGN", "1");
    }
    if per_cfg.live_multiplayer && !per_cfg.offline {
        cmd.env("KRAIT_LIVE_MULTIPLAYER", "1");
    }
    if !per_cfg.cik_path.trim().is_empty() {
        cmd.env("KRAIT_CIK_PATH", per_cfg.cik_path.trim());
    }
    for pair in per_cfg.env_vars.split_whitespace() {
        if let Some((k, v)) = pair.split_once('=') {
            if !k.is_empty() {
                cmd.env(k, v);
            }
        }
    }
    cmd.spawn()
        .map_err(|e| format!("failed to spawn krait-run: {e}"))
}

pub fn stop_game(pid: u32, title_id: &str, data_dir: &Path, runtime: &str, proton_dir: &str) {
    kill_process_group(pid);
    let prefix_dir = sanitize_title_id(title_id).map(|safe| data_dir.join("prefixes").join(safe));
    if runtime == "proton" {
        if let Some(pdir_val) = prefix_dir.as_ref().filter(|p| p.is_dir()) {
            let explicit = (!proton_dir.trim().is_empty()).then(|| Path::new(proton_dir.trim()));
            if let Some(pdir) = find_proton_dir(explicit) {
                let ws = pdir.join("files/bin/wineserver");
                if ws.is_file() {
                    for flag in ["-k", "-k9"] {
                        let _ = Command::new(&ws)
                            .arg(flag)
                            .env("WINEPREFIX", pdir_val.join("pfx"))
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .status();
                    }
                }
            }
        }
    } else if runtime == "wine" {
        if let Some(pdir_val) = prefix_dir.as_ref().filter(|p| p.is_dir()) {
            for flag in ["-k", "-k9"] {
                let _ = Command::new("wineserver")
                    .arg(flag)
                    .env("WINEPREFIX", pdir_val)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }
    cleanup_stale_mem_overlays();
}

pub fn cleanup_stale_mem_overlays() {
    let mut bases = Vec::new();
    if let Some(xdg) = env::var_os("XDG_RUNTIME_DIR") {
        bases.push(PathBuf::from(xdg));
    }
    bases.push(PathBuf::from("/dev/shm"));
    for base in bases {
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("krait-mem-") {
                continue;
            }
            let parts: Vec<&str> = name.split('-').collect();
            if parts.len() >= 4 {
                if let Ok(pid) = parts[parts.len() - 2].parse::<i32>() {
                    if pid > 0
                        && unsafe { libc::kill(pid, 0) } == -1
                        && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
                    {
                        let _ = fs::remove_dir_all(entry.path());
                    }
                }
            }
        }
    }
}

pub fn inspect_console_package(
    pkg_path: &Path,
    cik_path: Option<&Path>,
    fallback_cik_dir: &Path,
) -> Result<String, String> {
    if !pkg_path.is_file() {
        return Err(format!("package file not found: {}", pkg_path.display()));
    }
    let mut out = run_krait_subcommand(&[
        "inspect-pkg".to_owned(),
        pkg_path.to_string_lossy().into_owned(),
    ])?;
    let cik_count = cik_path
        .filter(|p| !p.as_os_str().is_empty())
        .map(crate::library::count_cik_files)
        .filter(|&c| c > 0)
        .unwrap_or_else(|| crate::library::count_cik_files(fallback_cik_dir));
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!("User CIK keys detected: {cik_count}\n"));
    Ok(out)
}

pub fn unpack_console_package(
    pkg_path: &Path,
    games_dir: &Path,
    cik_path: Option<&Path>,
    fallback_cik_dir: &Path,
) -> Result<PathBuf, String> {
    if !pkg_path.is_file() {
        return Err(format!("package file not found: {}", pkg_path.display()));
    }
    let stem = pkg_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("console_pkg");
    let safe_stem = sanitize_title_id(stem).unwrap_or_else(|| "console_pkg".to_owned());
    let dest = games_dir.join(safe_stem);
    fs::create_dir_all(&dest)
        .map_err(|e| format!("failed to create output directory {}: {e}", dest.display()))?;
    let mut args = vec![
        "unpack-pkg".to_owned(),
        pkg_path.to_string_lossy().into_owned(),
        "--out".to_owned(),
        dest.to_string_lossy().into_owned(),
    ];
    let explicit_cik =
        cik_path.filter(|p| !p.as_os_str().is_empty() && crate::library::count_cik_files(p) > 0);
    if let Some(p) = explicit_cik {
        args.push("--cik".to_owned());
        args.push(p.to_string_lossy().into_owned());
    } else if crate::library::count_cik_files(fallback_cik_dir) > 0 {
        args.push("--cik".to_owned());
        args.push(fallback_cik_dir.to_string_lossy().into_owned());
    }
    let _ = run_krait_subcommand(&args)?;
    Ok(dest)
}

pub fn run_krait_subcommand(args: &[String]) -> Result<String, String> {
    let bin = find_krait_run_bin().ok_or("krait-run binary not found")?;
    let out = Command::new(&bin)
        .args(args)
        .output()
        .map_err(|e| format!("failed to run krait-run: {e}"))?;
    let mut text = String::new();
    text.push_str(&String::from_utf8_lossy(&out.stdout));
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    if out.status.success() {
        Ok(text)
    } else {
        Err(format!("command exited with {}: {text}", out.status))
    }
}

pub fn verify_game_files(install_dir: &Path) -> Result<String, String> {
    let mut file_count = 0usize;
    let mut total_bytes = 0u64;
    let mut has_manifest = false;
    let mut exe_count = 0usize;

    fn walk(
        dir: &Path,
        depth: usize,
        files: &mut usize,
        bytes: &mut u64,
        manifest: &mut bool,
        exes: &mut usize,
    ) {
        if depth == 0 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.is_dir() {
                walk(&p, depth - 1, files, bytes, manifest, exes);
            } else if meta.is_file() {
                *files += 1;
                *bytes = bytes.saturating_add(meta.len());
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if name == "microsoftgame.config" || name == "appxmanifest.xml" {
                    *manifest = true;
                }
                if name.ends_with(".exe") {
                    *exes += 1;
                }
            }
        }
    }

    walk(
        install_dir,
        5,
        &mut file_count,
        &mut total_bytes,
        &mut has_manifest,
        &mut exe_count,
    );
    Ok(format!(
        "Verified {}\nFiles: {file_count}\nExecutables: {exe_count}\nSize: {}\nMicrosoftGame.config: {}",
        install_dir.display(),
        crate::models::format_bytes(total_bytes),
        if has_manifest { "OK" } else { "MISSING" }
    ))
}

pub fn clear_game_prefix(title_id: &str, data_dir: &Path) -> Result<String, String> {
    let safe_tid =
        sanitize_title_id(title_id).ok_or_else(|| format!("invalid title ID: {title_id}"))?;
    let pdir = data_dir.join("prefixes").join(&safe_tid);
    if !pdir.exists() {
        return Ok(format!("No prefix directory for {safe_tid}."));
    }
    fs::remove_dir_all(&pdir)
        .map_err(|e| format!("failed to clear prefix {}: {e}", pdir.display()))?;
    Ok(format!("Cleared prefix for {safe_tid}."))
}

pub fn uninstall_game(
    install_dir: &Path,
    title_id: &str,
    data_dir: &Path,
    keep_saves: bool,
) -> Result<String, String> {
    let safe_tid =
        sanitize_title_id(title_id).ok_or_else(|| format!("invalid title ID: {title_id}"))?;
    let meta = fs::symlink_metadata(install_dir)
        .map_err(|e| format!("install directory not found {}: {e}", install_dir.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!(
            "refusing to uninstall symlink path: {}",
            install_dir.display()
        ));
    }
    if !meta.is_dir() {
        return Err(format!(
            "install path is not a directory: {}",
            install_dir.display()
        ));
    }
    let canon = fs::canonicalize(install_dir)
        .map_err(|e| format!("failed to resolve install directory: {e}"))?;
    if canon.parent().is_none() {
        return Err("refusing to uninstall filesystem root".to_owned());
    }
    if krait_inspect::manifest::find_game_config(&canon).is_none()
        && !canon.join("AppxManifest.xml").is_file()
    {
        return Err(format!(
            "refusing to remove directory without MicrosoftGame.config or AppxManifest.xml: {}",
            canon.display()
        ));
    }
    fs::remove_dir_all(&canon).map_err(|e| format!("failed to remove {}: {e}", canon.display()))?;
    let pdir = data_dir.join("prefixes").join(&safe_tid);
    if pdir.exists() {
        let _ = fs::remove_dir_all(&pdir);
    }
    if !keep_saves {
        let sdir = data_dir.join("saves").join(&safe_tid);
        if sdir.exists() {
            let _ = fs::remove_dir_all(&sdir);
        }
    }
    Ok(if keep_saves {
        format!("Uninstalled {safe_tid} (saves preserved).")
    } else {
        format!("Uninstalled {safe_tid} and removed local saves.")
    })
}

fn dir_save_stats(dir: &Path) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    fn walk(d: &Path, files: &mut usize, bytes: &mut u64) {
        let Ok(entries) = fs::read_dir(d) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with(".krait_") {
                continue;
            }
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                walk(&p, files, bytes);
            } else if meta.is_file() {
                *files += 1;
                *bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    walk(dir, &mut files, &mut bytes);
    (files, bytes)
}

pub fn summarize_local_saves(title_id: &str, data_dir: &Path) -> LocalSaveSummary {
    let Some(safe_tid) = sanitize_title_id(title_id) else {
        return LocalSaveSummary::default();
    };
    let save_dir = data_dir.join("saves").join(safe_tid);
    let (file_count, total_bytes) = dir_save_stats(&save_dir);
    let sync_state = krait_cloud::SyncState::load(&save_dir);
    LocalSaveSummary {
        file_count,
        total_bytes,
        last_sync_epoch: sync_state.as_ref().map(|s| s.last_sync_epoch),
        remote_id: sync_state.as_ref().map(|s| s.remote_id.clone()),
        synced_count: sync_state.as_ref().map(|s| s.baseline.len()).unwrap_or(0),
    }
}

pub fn list_checkpoints(title_id: &str, data_dir: &Path) -> Vec<CheckpointInfo> {
    let Some(safe_tid) = sanitize_title_id(title_id) else {
        return Vec::new();
    };
    let dir = data_dir.join("checkpoints").join(safe_tid);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() || path.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let size_bytes = if path.is_dir() {
                dir_file_stats(&path).1
            } else {
                fs::metadata(&path).map(|m| m.len()).unwrap_or(0)
            };
            out.push(CheckpointInfo { name, size_bytes });
        }
    }
    out.sort_by(|a, b| b.name.cmp(&a.name));
    out
}

fn sanitize_path_token(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean.is_empty() || clean.len() != raw.len() {
        let hash = &krait_cloud::sha256_hex(raw.as_bytes())[..8];
        if clean.is_empty() {
            format!("item_{hash}")
        } else {
            format!("{clean}_{hash}")
        }
    } else {
        clean
    }
}

fn dir_file_stats(dir: &Path) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    fn walk(d: &Path, files: &mut usize, bytes: &mut u64) {
        let Ok(entries) = fs::read_dir(d) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.is_dir() {
                walk(&p, files, bytes);
            } else if meta.is_file() {
                *files += 1;
                *bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    walk(dir, &mut files, &mut bytes);
    (files, bytes)
}

fn copy_dir_recursive_filtered(
    src: &Path,
    dst: &Path,
    skip_krait_meta: bool,
) -> std::io::Result<usize> {
    let mut copied = 0usize;
    let Ok(entries) = fs::read_dir(src) else {
        return Ok(0);
    };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let name = fname.to_string_lossy();
        if skip_krait_meta && name.starts_with(".krait_") {
            continue;
        }
        let sp = entry.path();
        let dp = dst.join(&fname);
        let meta = fs::symlink_metadata(&sp)?;
        if meta.is_dir() {
            fs::create_dir_all(&dp)?;
            copied += copy_dir_recursive_filtered(&sp, &dp, skip_krait_meta)?;
        } else if meta.is_file() {
            if let Some(parent) = dp.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&sp, &dp)?;
            copied += 1;
        }
    }
    Ok(copied)
}

pub fn list_save_backups(title_id: &str, data_dir: &Path) -> Vec<SaveBackupEntry> {
    let Some(safe_tid) = sanitize_title_id(title_id) else {
        return Vec::new();
    };
    let save_dir = data_dir.join("saves").join(safe_tid);
    let mut out = Vec::new();
    for (folder, kind) in [
        (".krait_backups", "pre_push"),
        (".krait_conflicts", "conflict"),
    ] {
        let base = save_dir.join(folder);
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let (file_count, total_bytes) = dir_file_stats(&path);
            if file_count == 0 {
                continue;
            }
            let label = if name.starts_with("pre_restore_") {
                "pre_restore"
            } else {
                kind
            };
            out.push(SaveBackupEntry {
                kind: label.to_owned(),
                name,
                path,
                file_count,
                total_bytes,
            });
        }
    }
    out.sort_by(|a, b| b.name.cmp(&a.name));
    out
}

pub fn restore_save_backup(
    backup_dir: &Path,
    title_id: &str,
    data_dir: &Path,
) -> Result<String, String> {
    let safe_tid =
        sanitize_title_id(title_id).ok_or_else(|| format!("invalid title ID: {title_id}"))?;
    let save_dir = data_dir.join("saves").join(safe_tid);
    if !save_dir.is_dir() {
        return Err(format!("save directory not found: {}", save_dir.display()));
    }
    let canon_save = fs::canonicalize(&save_dir)
        .map_err(|e| format!("failed to resolve save directory: {e}"))?;
    let canon_backup = fs::canonicalize(backup_dir)
        .map_err(|e| format!("failed to resolve backup directory: {e}"))?;
    if !canon_backup.is_dir() {
        return Err("backup path is not a directory".to_owned());
    }
    let allowed_backups = canon_save.join(".krait_backups");
    let allowed_conflicts = canon_save.join(".krait_conflicts");
    let in_allowed = (canon_backup.starts_with(&allowed_backups)
        && canon_backup != allowed_backups)
        || (canon_backup.starts_with(&allowed_conflicts) && canon_backup != allowed_conflicts);
    if !in_allowed {
        return Err(
            "refusing to restore from outside .krait_backups or .krait_conflicts".to_owned(),
        );
    }

    let epoch = unix_now();
    let mut snapshot_dir = allowed_backups.join(format!("pre_restore_{epoch}"));
    let mut suffix = 1u32;
    while snapshot_dir.exists() {
        snapshot_dir = allowed_backups.join(format!("pre_restore_{epoch}_{suffix}"));
        suffix += 1;
    }
    fs::create_dir_all(&snapshot_dir)
        .map_err(|e| format!("failed to create pre-restore snapshot dir: {e}"))?;
    copy_dir_recursive_filtered(&canon_save, &snapshot_dir, true)
        .map_err(|e| format!("failed to snapshot current saves before restore: {e}"))?;

    let backup_name = canon_backup
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let is_partial =
        canon_backup.starts_with(&allowed_conflicts) || backup_name.starts_with("pre_push_");

    // Remove existing non-metadata files only for full snapshots so partial backups overlay safely.
    if !is_partial {
        if let Ok(entries) = fs::read_dir(&canon_save) {
            for entry in entries.flatten() {
                let fname = entry.file_name();
                if fname.to_string_lossy().starts_with(".krait_") {
                    continue;
                }
                let p = entry.path();
                let meta = fs::symlink_metadata(&p).map_err(|e| {
                    format!("failed to inspect old save entry {}: {e}", p.display())
                })?;
                if meta.is_dir() {
                    fs::remove_dir_all(&p).map_err(|e| {
                        format!("failed to clear old save dir {}: {e}", p.display())
                    })?;
                } else {
                    fs::remove_file(&p).map_err(|e| {
                        format!("failed to clear old save file {}: {e}", p.display())
                    })?;
                }
            }
        }
    }

    let restored = copy_dir_recursive_filtered(&canon_backup, &canon_save, true)
        .map_err(|e| format!("failed to restore backup files: {e}"))?;
    let name = canon_backup
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("backup");
    Ok(format!(
        "Restored {restored} save file(s) from {name} (previous saves backed up)."
    ))
}

pub fn find_build_xodus_script() -> Option<PathBuf> {
    let local = PathBuf::from("scripts/build_xodus.sh");
    if local.is_file() {
        return Some(local);
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(prefix) = exe.parent().and_then(Path::parent) {
            let installed = prefix.join("share/krait/scripts/build_xodus.sh");
            if installed.is_file() {
                return Some(installed);
            }
        }
        for anc in exe.ancestors().skip(1).take(4) {
            let cand = anc.join("scripts/build_xodus.sh");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

pub fn build_xodus_cli() -> Result<String, String> {
    let script = find_build_xodus_script().ok_or("scripts/build_xodus.sh not found")?;
    let out = Command::new("bash")
        .arg(&script)
        .arg("--cli-only")
        .output()
        .map_err(|e| format!("failed to run build_xodus.sh: {e}"))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    if out.status.success() {
        Ok(if text.trim().is_empty() {
            "Built and installed xodus-cli.".to_owned()
        } else {
            text
        })
    } else {
        Err(format!("build_xodus.sh exited with {}: {text}", out.status))
    }
}

pub fn download_achievement_icon(
    url: &str,
    icons_dir: &Path,
    title_id: &str,
    ach_id: &str,
) -> Result<PathBuf, String> {
    let path = icons_dir
        .join(sanitize_path_token(title_id))
        .join(format!("{}.png", sanitize_path_token(ach_id)));
    if path.is_file() {
        return Ok(path);
    }
    krait_cloud::download_gamerpic(url, &path)?;
    Ok(path)
}

pub fn summarize_local_achievements(title_id: &str, data_dir: &Path) -> (u32, u32, u32) {
    let Some(safe_tid) = sanitize_title_id(title_id) else {
        return (0, 0, 0);
    };
    let path = data_dir
        .join("achievements")
        .join(safe_tid)
        .join("achievements.json");
    let Ok(raw) = fs::read_to_string(&path) else {
        return (0, 0, 0);
    };
    if let Ok(store_data) = serde_json::from_str::<krait_cloud::AchievementStoreData>(&raw) {
        if !store_data.achievements.is_empty() {
            let mut unlocked = 0u32;
            let mut gs = 0u32;
            for rec in store_data.achievements.values() {
                if rec.state == krait_cloud::AchievementState::Achieved
                    || rec.progress_percent >= 100
                {
                    unlocked += 1;
                    gs = gs.saturating_add(rec.gamerscore);
                }
            }
            return (unlocked, store_data.achievements.len() as u32, gs);
        }
    }
    (0, 0, 0)
}

pub fn load_local_achievements(
    title_id: &str,
    data_dir: &Path,
    icons_dir: Option<&Path>,
) -> Vec<AchievementView> {
    let Some(safe_tid) = sanitize_title_id(title_id) else {
        return Vec::new();
    };
    let path = data_dir
        .join("achievements")
        .join(&safe_tid)
        .join("achievements.json");
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let icon_for = |ach_id: &str| -> Option<PathBuf> {
        icons_dir
            .map(|d| {
                d.join(sanitize_path_token(title_id))
                    .join(format!("{}.png", sanitize_path_token(ach_id)))
            })
            .filter(|p| p.is_file())
    };

    if let Ok(store_data) = serde_json::from_str::<krait_cloud::AchievementStoreData>(&raw) {
        if !store_data.achievements.is_empty() {
            let mut list: Vec<AchievementView> = store_data
                .achievements
                .into_values()
                .map(|rec| {
                    let unlocked = rec.state == krait_cloud::AchievementState::Achieved
                        || rec.progress_percent >= 100;
                    let description = if !unlocked && !rec.locked_description.is_empty() {
                        rec.locked_description
                    } else {
                        rec.description
                    };
                    let icon_path = icon_for(&rec.id);
                    let name = if rec.name.trim().is_empty() {
                        format!("Achievement {}", rec.id)
                    } else {
                        rec.name
                    };
                    AchievementView {
                        id: rec.id,
                        name,
                        description,
                        unlocked,
                        gamerscore: rec.gamerscore,
                        progress_pct: rec.progress_percent.min(100),
                        icon_url: rec.icon_url.filter(|s| !s.trim().is_empty()),
                        icon_path,
                    }
                })
                .collect();
            list.sort_by(|a, b| {
                b.unlocked
                    .cmp(&a.unlocked)
                    .then_with(|| b.progress_pct.cmp(&a.progress_pct))
                    .then_with(|| match (a.id.parse::<u64>(), b.id.parse::<u64>()) {
                        (Ok(an), Ok(bn)) => an.cmp(&bn),
                        _ => a.id.cmp(&b.id),
                    })
            });
            return list;
        }
    }

    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Vec::new();
    };
    let Some(arr) = val
        .get("records")
        .or_else(|| val.get("achievements"))
        .and_then(serde_json::Value::as_array)
    else {
        return Vec::new();
    };
    arr.iter()
        .map(|a| {
            let id = a
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let icon_path = icon_for(&id);
            AchievementView {
                id,
                name: a
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Achievement")
                    .to_owned(),
                description: a
                    .get("description")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                unlocked: a
                    .get("unlocked")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or_else(|| {
                        matches!(
                            a.get("state").and_then(serde_json::Value::as_str),
                            Some("Unlocked" | "Achieved")
                        )
                    }),
                gamerscore: a
                    .get("gamerscore")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0) as u32,
                progress_pct: a
                    .get("progress_percent")
                    .or_else(|| a.get("progress"))
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0)
                    .min(100) as u32,
                icon_url: a
                    .get("icon_url")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                icon_path,
            }
        })
        .collect()
}

pub fn open_path_in_file_manager(path: &Path) -> Result<(), String> {
    let mut child = Command::new("xdg-open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_axel_progress_lines() {
        let p = parse_axel_progress(
            "[ 84%] [......345V67I.9A..BC.G.EF.0H..J.K.LR.NO.PQ1.S8T.U.] [   4.6MB/s] [19:05]",
        );
        assert_eq!(p.percent, Some(84.0));
        assert_eq!(p.speed_text.as_deref(), Some("4.6MB/s"));
        assert_eq!(p.eta_text.as_deref(), Some("19:05"));
        assert!(!p.extracting);

        let long_eta = parse_axel_progress("[ 12%] [....] [ 850.0KB/s] [1h05]");
        assert_eq!(long_eta.percent, Some(12.0));
        assert_eq!(long_eta.speed_text.as_deref(), Some("850.0KB/s"));
        assert_eq!(long_eta.eta_text.as_deref(), Some("1h05"));

        assert_eq!(
            parse_axel_progress("[ 10%] [..] [ 1.2MB/s] [12h30]")
                .eta_text
                .as_deref(),
            Some("12h30")
        );
        assert_eq!(
            parse_axel_progress("[  5%] [..] [ 500KB/s] [2d04]")
                .eta_text
                .as_deref(),
            Some("2d04")
        );
        assert_eq!(
            parse_axel_progress("[ 50%] [..] [ 3.0MB/s] [01:02:03]")
                .eta_text
                .as_deref(),
            Some("01:02:03")
        );
        assert_eq!(
            parse_axel_progress("[  1%] [..] [   0.0B/s] [--:--]").eta_text,
            None
        );

        let multi = "\x1b[2K[ 10%] [..] [ 1.0MB/s] [59:59]\r\x1b[2K[ 25%] [..] [ 2.5MB/s] [1h05m]";
        let latest = parse_axel_progress(multi);
        assert_eq!(latest.percent, Some(25.0));
        assert_eq!(latest.speed_text.as_deref(), Some("2.5MB/s"));
        assert_eq!(latest.eta_text.as_deref(), Some("1h05m"));

        let ex = parse_axel_progress("Extracting package 1/1 -> /path/to/game");
        assert!(ex.extracting);
    }

    #[test]
    fn read_cr_lf_lines_splits_cr_lf_strips_ansi_and_caps_bytes() {
        let input = b"line1\r\n\x1b[32m[ 10%]\x1b[0m [..] [1.0MB/s] [05:00]\r[ 20%] [..] [2.0MB/s] [04:00]\n\r\n";
        let mut got = Vec::new();
        read_cr_lf_lines(&input[..], 64, |l| got.push(l));
        assert_eq!(
            got,
            vec![
                "line1",
                "[ 10%] [..] [1.0MB/s] [05:00]",
                "[ 20%] [..] [2.0MB/s] [04:00]",
            ]
        );

        let huge = format!("[ 42%] {}\rnext", " ".repeat(500));
        let mut capped = Vec::new();
        read_cr_lf_lines(huge.as_bytes(), 32, |l| capped.push(l));
        assert_eq!(capped, vec!["[ 42%]", "next"]);
    }

    #[test]
    fn builds_launch_args_and_verifies_uninstall() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gui_lc_{nanos}"));
        let install = root.join("SampleTitle");
        let data = root.join("data");
        fs::create_dir_all(&install).unwrap();
        fs::create_dir_all(data.join("prefixes/12345678")).unwrap();
        fs::create_dir_all(data.join("saves/12345678")).unwrap();
        fs::write(install.join("MicrosoftGame.config"), b"<Game/>").unwrap();
        fs::write(install.join("SampleGame.exe"), b"MZ").unwrap();

        let entry = GameEntry {
            id: "12345678".to_owned(),
            title: "SampleTitle".to_owned(),
            title_id: "12345678".to_owned(),
            install_dir: Some(install.clone()),
            ..Default::default()
        };
        let cfg = PerGameConfig {
            offline: false,
            cloud_sync: true,
            cloud_remote: "xbox".to_owned(),
            nvapi: true,
            auth_sign: true,
            extra_args: "--proton-log".to_owned(),
            ..Default::default()
        };
        let globals = GlobalSettings {
            data_dir: data.clone(),
            ..Default::default()
        };
        let args = build_launch_args(&entry, &cfg, &globals).unwrap();
        assert!(args.contains(&"--online".to_owned()));
        assert!(args.contains(&"--cloud-sync".to_owned()));
        assert!(args.contains(&"--nvapi".to_owned()));
        assert!(args.contains(&"--proton-log".to_owned()));

        let default_args = build_launch_args(&entry, &PerGameConfig::default(), &globals).unwrap();
        assert!(!default_args.contains(&"--nvapi".to_owned()));

        let v = verify_game_files(&install).unwrap();
        assert!(v.contains("Files: 2"));
        assert!(v.contains("MicrosoftGame.config: OK"));

        uninstall_game(&install, "12345678", &data, true).unwrap();
        assert!(!install.exists());
        assert!(!data.join("prefixes/12345678").exists());
        assert!(data.join("saves/12345678").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn probes_saved_profile_gamerpic_and_local_save_summary() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data = std::env::temp_dir().join(format!("krait_gui_prof_save_{nanos}"));
        let profile_dir = data.join("profiles/default");
        let save_dir = data.join("saves/12345678/World1");
        fs::create_dir_all(&profile_dir).unwrap();
        fs::create_dir_all(&save_dir).unwrap();

        let prof = krait_cloud::XboxUserProfile {
            xuid: 12345,
            gamertag: "SampleLegacy".to_owned(),
            modern_gamertag: "SampleModern".to_owned(),
            modern_gamertag_suffix: "42".to_owned(),
            unique_modern_gamertag: "SampleModern#42".to_owned(),
            display_name: "Sample Player".to_owned(),
            gamerpic_url: "https://images.example.org/pic.png".to_owned(),
            locale: "en-US".to_owned(),
        };
        krait_cloud::save_profile(&profile_dir, &prof).unwrap();
        let pic_path = profile_dir.join("gamerpic.png");
        fs::write(&pic_path, b"PNG").unwrap();

        let acc = probe_account(&data);
        assert!(!acc.signed_in);
        assert_eq!(acc.gamertag, "SampleLegacy");
        assert_eq!(acc.modern_gamertag, "SampleModern");
        assert_eq!(acc.unique_modern_gamertag, "SampleModern#42");
        assert_eq!(acc.xuid, 12345);
        assert_eq!(acc.gamerpic_path, Some(pic_path));

        fs::write(save_dir.join("Data"), b"world-save").unwrap();
        let mut baseline = std::collections::BTreeMap::new();
        baseline.insert(
            "World1/Data".to_owned(),
            krait_cloud::BlobMeta {
                rel_path: "World1/Data".to_owned(),
                sha256: "abc".to_owned(),
                size: 10,
                mtime_secs: 100,
                etag: Some("\"e1\"|spec".to_owned()),
            },
        );
        let state = krait_cloud::SyncState {
            schema_version: 1,
            title_id: "12345678".to_owned(),
            scid: "00000000-0000-0000-0000-000012345678".to_owned(),
            remote_id: "xbox:12345:00000000-0000-0000-0000-000012345678".to_owned(),
            last_sync_epoch: 1_700_000_000,
            baseline,
        };
        state.save(&data.join("saves/12345678")).unwrap();

        let summary = summarize_local_saves("12345678", &data);
        assert_eq!(summary.file_count, 1);
        assert_eq!(summary.total_bytes, 10);
        assert_eq!(summary.synced_count, 1);
        assert_eq!(summary.last_sync_epoch, Some(1_700_000_000));
        assert_eq!(
            summary.remote_id.as_deref(),
            Some("xbox:12345:00000000-0000-0000-0000-000012345678")
        );

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn loads_real_achievement_store_map_and_sorts() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data = std::env::temp_dir().join(format!("krait_gui_ach_map_{nanos}"));
        let ach_dir = data.join("achievements/12345678");
        fs::create_dir_all(&ach_dir).unwrap();
        let json = serde_json::json!({
            "schema_version": 1,
            "title_id": "12345678",
            "scid": "00000000-0000-0000-0000-000012345678",
            "title_name": "SampleTitle",
            "updated_at_epoch": 1700000000,
            "achievements": {
                "10": {
                    "id": "10",
                    "name": "Locked One",
                    "description": "Done desc",
                    "locked_description": "Locked hint",
                    "gamerscore": 30,
                    "progress_percent": 0,
                    "state": "NotStarted",
                    "icon_url": "https://images.example.org/10.png"
                },
                "2": {
                    "id": "2",
                    "name": "Halfway",
                    "description": "Done desc",
                    "locked_description": "Keep going",
                    "gamerscore": 20,
                    "progress_percent": 50,
                    "state": "InProgress"
                },
                "1": {
                    "id": "1",
                    "name": "First Win",
                    "description": "Won a match",
                    "locked_description": "Win a match",
                    "gamerscore": 50,
                    "progress_percent": 100,
                    "state": "Achieved",
                    "icon_url": "https://images.example.org/1.png"
                }
            }
        });
        fs::write(ach_dir.join("achievements.json"), json.to_string()).unwrap();

        let icons = data.join("icons");
        let cached_icon = icons.join("12345678/1.png");
        fs::create_dir_all(cached_icon.parent().unwrap()).unwrap();
        fs::write(&cached_icon, b"PNG").unwrap();

        let list = load_local_achievements("12345678", &data, Some(&icons));
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].id, "1");
        assert!(list[0].unlocked);
        assert_eq!(list[0].description, "Won a match");
        assert_eq!(list[0].icon_path, Some(cached_icon));
        assert_eq!(list[1].id, "2");
        assert_eq!(list[1].description, "Keep going");
        assert_eq!(list[2].id, "10");
        assert_eq!(list[2].description, "Locked hint");
        assert_eq!(summarize_local_achievements("12345678", &data), (1, 3, 50));

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn lists_and_restores_save_backups_with_safety_snapshot() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data = std::env::temp_dir().join(format!("krait_gui_bkp_{nanos}"));
        let save_dir = data.join("saves/12345678");
        let push_bkp = save_dir.join(".krait_backups/pre_push_100");
        let conflict_bkp = save_dir.join(".krait_conflicts/200");
        let outside = data.join("outside");
        fs::create_dir_all(save_dir.join("World1")).unwrap();
        fs::create_dir_all(push_bkp.join("World1")).unwrap();
        fs::create_dir_all(conflict_bkp.join("World1")).unwrap();
        fs::create_dir_all(&outside).unwrap();

        fs::write(save_dir.join("World1/Data"), b"current").unwrap();
        fs::write(push_bkp.join("World1/Data"), b"from-push").unwrap();
        fs::write(conflict_bkp.join("World1/Data"), b"from-conflict").unwrap();

        let entries = list_save_backups("12345678", &data);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "pre_push_100");
        assert_eq!(entries[0].file_count, 1);

        // Reject restoration from outside .krait_backups / .krait_conflicts.
        assert!(restore_save_backup(&outside, "12345678", &data).is_err());

        let msg = restore_save_backup(&push_bkp, "12345678", &data).unwrap();
        assert!(msg.contains("Restored 1 save file(s)"));
        assert_eq!(
            fs::read(save_dir.join("World1/Data")).unwrap(),
            b"from-push"
        );

        let after = list_save_backups("12345678", &data);
        let pre_restore = after
            .iter()
            .find(|e| e.name.starts_with("pre_restore_"))
            .expect("pre_restore snapshot missing");
        assert_eq!(pre_restore.kind, "pre_restore");
        assert_eq!(
            fs::read(pre_restore.path.join("World1/Data")).unwrap(),
            b"current"
        );

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn lists_checkpoints_with_recursive_directory_size() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data = std::env::temp_dir().join(format!("krait_gui_cp_size_{nanos}"));
        let cp_dir = data.join("checkpoints/12345678/cp_one");
        fs::create_dir_all(cp_dir.join("nested")).unwrap();
        fs::write(cp_dir.join("nested/save.bin"), vec![1u8; 123]).unwrap();
        fs::write(cp_dir.join("profile.json"), vec![2u8; 45]).unwrap();

        let cps = list_checkpoints("12345678", &data);
        assert_eq!(cps.len(), 1);
        assert_eq!(cps[0].name, "cp_one");
        assert_eq!(cps[0].size_bytes, 168);

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn restore_save_backup_avoids_same_second_collision() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data = std::env::temp_dir().join(format!("krait_gui_bkp_col_{nanos}"));
        let save_dir = data.join("saves/12345678");
        let bkp1 = save_dir.join(".krait_backups/pre_push_1");
        let bkp2 = save_dir.join(".krait_backups/pre_push_2");
        fs::create_dir_all(&bkp1).unwrap();
        fs::create_dir_all(&bkp2).unwrap();
        fs::write(save_dir.join("slot.sav"), b"v0").unwrap();
        fs::write(bkp1.join("slot.sav"), b"v1").unwrap();
        fs::write(bkp2.join("slot.sav"), b"v2").unwrap();

        restore_save_backup(&bkp1, "12345678", &data).unwrap();
        restore_save_backup(&bkp2, "12345678", &data).unwrap();

        let pre_restores: Vec<_> = list_save_backups("12345678", &data)
            .into_iter()
            .filter(|e| e.name.starts_with("pre_restore_"))
            .collect();
        assert_eq!(pre_restores.len(), 2);
        assert_ne!(pre_restores[0].name, pre_restores[1].name);
        assert_eq!(fs::read(save_dir.join("slot.sav")).unwrap(), b"v2");

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn configure_xodus_command_scrubs_xodus_log_by_default() {
        let mut scrubbed = Command::new("xodus-cli");
        configure_xodus_command(&mut scrubbed, false);
        assert!(scrubbed
            .get_envs()
            .any(|(k, v)| k == "XODUS_LOG" && v.is_none()));

        let mut allowed = Command::new("xodus-cli");
        configure_xodus_command(&mut allowed, true);
        assert!(!allowed.get_envs().any(|(k, _)| k == "XODUS_LOG"));
    }

    #[test]
    fn loads_embedded_window_icon_rgba_128() {
        let icon = load_window_icon_rgba().expect("embedded PNG icon must decode");
        assert_eq!(icon.width(), 128);
        assert_eq!(icon.height(), 128);
    }

    #[test]
    fn ensures_xdg_desktop_icon_idempotently() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let xdg = std::env::temp_dir().join(format!("krait_gui_xdg_icon_{nanos}"));
        let exe = Path::new("/usr/local/bin/krait-gui");

        let first = ensure_xdg_desktop_icon(&xdg, Some(exe)).unwrap();
        assert!(first);
        assert!(xdg
            .join("icons/hicolor/512x512/apps/krait-icon.png")
            .is_file());
        assert!(xdg
            .join("icons/hicolor/scalable/apps/krait-icon.svg")
            .is_file());
        let desktop = fs::read_to_string(xdg.join(format!("applications/{APP_ID}.desktop")))
            .expect("desktop entry written");
        assert!(desktop.contains(&format!("StartupWMClass={APP_ID}")));
        assert!(desktop.contains("Icon=krait-icon"));
        assert!(desktop.contains("GenericName[zh_CN]="));
        assert!(desktop.contains("GenericName[zh_TW]="));

        let second = ensure_xdg_desktop_icon(&xdg, Some(exe)).unwrap();
        assert!(!second);

        let moved = Path::new("/opt/my apps/krait-gui$1");
        let third = ensure_xdg_desktop_icon(&xdg, Some(moved)).unwrap();
        assert!(third);
        let updated = fs::read_to_string(xdg.join(format!("applications/{APP_ID}.desktop")))
            .expect("updated desktop entry");
        assert!(updated.contains("Exec=\"/opt/my apps/krait-gui\\\\$1\""));

        let escaped_nl = escape_desktop_exec_arg("/opt/a\\b\nExec=bad\r$X");
        assert!(!escaped_nl.contains('\n'));
        assert!(!escaped_nl.contains('\r'));
        assert!(escaped_nl.contains("\\\\\\\\"));
        assert!(escaped_nl.contains("\\\\$X"));

        let _ = fs::remove_dir_all(&xdg);
    }

    #[test]
    fn hardening_path_safety_kill_guard_and_restore_cleanup() {
        assert_eq!(sanitize_title_id("1234ABCD"), Some("1234ABCD".to_owned()));
        assert!(sanitize_title_id("").is_none());
        assert!(sanitize_title_id(".").is_none());
        assert!(sanitize_title_id("..").is_none());
        assert!(sanitize_title_id("/etc").is_none());
        assert!(sanitize_title_id("a/b").is_none());
        assert!(sanitize_title_id("a\\b").is_none());

        // Safe no-op for reserved PIDs (0, 1, > i32::MAX).
        kill_process_group(0);
        kill_process_group(1);
        kill_process_group(u32::MAX);

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gui_restore_{nanos}"));
        let data_dir = root.join("data");
        let save_dir = data_dir.join("saves").join("12345678");
        let backup_dir = save_dir.join(".krait_backups").join("bak1");
        fs::create_dir_all(&backup_dir).unwrap();
        fs::write(backup_dir.join("slot1.bin"), b"old").unwrap();
        fs::write(save_dir.join("slot1.bin"), b"new").unwrap();
        fs::write(save_dir.join("stale.bin"), b"extra").unwrap();

        assert!(clear_game_prefix("../escape", &data_dir).is_err());
        assert!(spawn_download("-bad", "US", &root, 2).is_err());
        assert!(spawn_download("9ABC12345678", "USA", &root, 2).is_err());

        restore_save_backup(&backup_dir, "12345678", &data_dir).unwrap();
        assert_eq!(fs::read(save_dir.join("slot1.bin")).unwrap(), b"old");
        assert!(!save_dir.join("stale.bin").exists());

        // Partial backups (pre_push_* and .krait_conflicts/*) overlay without deleting unrelated saves.
        let pre_push = save_dir.join(".krait_backups").join("pre_push_100");
        let conflict = save_dir.join(".krait_conflicts").join("c1");
        fs::create_dir_all(&pre_push).unwrap();
        fs::create_dir_all(&conflict).unwrap();
        fs::write(pre_push.join("slot1.bin"), b"pp").unwrap();
        fs::write(conflict.join("slot2.bin"), b"cf").unwrap();
        fs::write(save_dir.join("keep.bin"), b"keep").unwrap();
        restore_save_backup(&pre_push, "12345678", &data_dir).unwrap();
        assert_eq!(fs::read(save_dir.join("slot1.bin")).unwrap(), b"pp");
        assert_eq!(fs::read(save_dir.join("keep.bin")).unwrap(), b"keep");
        restore_save_backup(&conflict, "12345678", &data_dir).unwrap();
        assert_eq!(fs::read(save_dir.join("slot2.bin")).unwrap(), b"cf");
        assert_eq!(fs::read(save_dir.join("keep.bin")).unwrap(), b"keep");

        // Uninstall rejects directories without MicrosoftGame.config and symlinks.
        let non_game = root.join("not_a_game");
        fs::create_dir_all(&non_game).unwrap();
        assert!(uninstall_game(&non_game, "12345678", &data_dir, true).is_err());
        assert!(non_game.is_dir());
        let link_path = root.join("game_link");
        let _ = std::os::unix::fs::symlink(&non_game, &link_path);
        assert!(uninstall_game(&link_path, "12345678", &data_dir, true).is_err());
        assert!(non_game.is_dir());

        // Sanitized path tokens avoid collisions across stripped characters.
        assert_ne!(sanitize_path_token("a/b"), sanitize_path_token("a_b"));
        assert_ne!(sanitize_path_token("a/b"), sanitize_path_token("ab"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn build_launch_args_routes_console_target_and_live_multiplayer() {
        let entry = GameEntry {
            id: "xvc1".to_owned(),
            title: "SampleArena".to_owned(),
            title_id: "10000004".to_owned(),
            install_dir: Some(PathBuf::from("/tmp/sample-xvc")),
            package_kind: crate::models::PackageKind::ConsoleXvc,
            support_status: crate::models::SupportStatus::ConsoleReady,
            status: crate::models::GameStatus::Installed,
            ..Default::default()
        };
        let globals = GlobalSettings::default();
        let cfg = PerGameConfig {
            offline: false,
            live_multiplayer: true,
            target_override: "auto".to_owned(),
            ..Default::default()
        };
        let args = build_launch_args(&entry, &cfg, &globals).unwrap();
        assert!(args.iter().any(|a| a == "--target=scarlett"));
        assert!(args.iter().any(|a| a == "--online"));

        let pc_override = PerGameConfig {
            target_override: "pc".to_owned(),
            ..cfg
        };
        let args_pc = build_launch_args(&entry, &pc_override, &globals).unwrap();
        assert!(args_pc.iter().any(|a| a == "--target=pc"));
    }

    #[test]
    fn parses_xodus_collection_json_and_deduplicates() {
        let raw = r#"{
            "market": "US",
            "items": [
                { "product_id": "9SAMPLE00001", "product_kind": "Game" },
                { "product_id": "9sample00001", "product_kind": "Game" },
                { "product_id": "9SAMPLEAPP01", "product_kind": "Application" },
                { "product_id": "bad", "product_kind": "Game" }
            ]
        }"#;
        let parsed = parse_xodus_collection_json(raw).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].product_id, "9SAMPLE00001");
        assert_eq!(parsed[0].product_kind, "Game");
        assert_eq!(parsed[1].product_id, "9SAMPLEAPP01");
        assert_eq!(parsed[1].product_kind, "Application");
    }

    #[test]
    fn skips_desktop_install_when_explicit_or_running_in_appimage() {
        assert!(!should_skip_desktop_install(None, None));
        assert!(should_skip_desktop_install(Some("1"), None));
        assert!(!should_skip_desktop_install(None, Some("")));
        assert!(should_skip_desktop_install(
            None,
            Some("/opt/Krait.AppImage")
        ));
    }
}
