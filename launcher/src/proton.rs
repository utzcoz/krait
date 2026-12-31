// SPDX-License-Identifier: GPL-3.0-only

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn is_proton_dir(dir: &Path) -> bool {
    dir.is_dir() && dir.join("proton").is_file()
}

fn find_proton_dir_from(
    explicit: Option<&Path>,
    steam_common: Option<&Path>,
    compat_tools: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return is_proton_dir(p).then(|| p.to_path_buf());
    }

    if let Some(common) = steam_common {
        let exp = common.join("Proton - Experimental");
        if is_proton_dir(&exp) {
            return Some(exp);
        }
        if let Ok(entries) = fs::read_dir(common) {
            let mut candidates: Vec<PathBuf> = entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let p = e.path();
                    if name.starts_with("Proton") && is_proton_dir(&p) {
                        Some(p)
                    } else {
                        None
                    }
                })
                .collect();
            candidates.sort_by(|a, b| b.cmp(a));
            if let Some(first) = candidates.into_iter().next() {
                return Some(first);
            }
        }
    }

    if let Some(ct) = compat_tools {
        if let Ok(entries) = fs::read_dir(ct) {
            let mut candidates: Vec<PathBuf> = entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let p = e.path();
                    if name.starts_with("GE-Proton") && is_proton_dir(&p) {
                        Some(p)
                    } else {
                        None
                    }
                })
                .collect();
            candidates.sort_by(|a, b| b.cmp(a));
            if let Some(first) = candidates.into_iter().next() {
                return Some(first);
            }
        }
    }

    None
}

pub fn find_proton_dir(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return find_proton_dir_from(Some(p), None, None);
    }
    if let Some(env_val) = env::var_os("KRAIT_PROTON_DIR") {
        let p = PathBuf::from(env_val);
        return find_proton_dir_from(Some(&p), None, None);
    }
    let home = env::var_os("HOME").map(PathBuf::from)?;
    let steam_root = find_steam_client_dir();
    let common = steam_root.join("steamapps/common");
    let compat = steam_root.join("compatibilitytools.d");
    let alt_common = home.join(".local/share/Steam/steamapps/common");
    let alt_compat = home.join(".local/share/Steam/compatibilitytools.d");
    find_proton_dir_from(None, Some(&common), Some(&compat))
        .or_else(|| find_proton_dir_from(None, Some(&alt_common), Some(&alt_compat)))
}

pub fn find_steam_client_dir() -> PathBuf {
    if let Some(v) = env::var_os("STEAM_COMPAT_CLIENT_INSTALL_PATH") {
        let p = PathBuf::from(v);
        if p.is_dir() {
            return p;
        }
    }
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        let xdg = home.join(".local/share/Steam");
        if xdg.is_dir() {
            return xdg;
        }
        let legacy = home.join(".steam/steam");
        if legacy.is_dir() {
            return legacy;
        }
        return xdg;
    }
    PathBuf::from(".steam/steam")
}

fn dir_has_dll(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        e.path().is_file()
            && e.path()
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
    })
}

fn find_pe_shims_dir_from_exe(exe: &Path) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = exe.parent() {
        candidates.push(dir.join("pe_dlls"));
        if let Some(prefix) = dir.parent() {
            candidates.push(prefix.join("lib/krait/pe-shims"));
        }
    }
    for ancestor in exe.ancestors().skip(1).take(4) {
        candidates.push(ancestor.join("build/pe_dlls"));
    }
    candidates.into_iter().find(|p| dir_has_dll(p))
}

pub fn find_pe_shims_dir(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return dir_has_dll(p).then(|| p.to_path_buf());
    }
    if let Some(env_val) = env::var_os("KRAIT_PE_SHIMS_DIR") {
        let p = PathBuf::from(env_val);
        return dir_has_dll(&p).then_some(p);
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(found) = find_pe_shims_dir_from_exe(&exe) {
            return Some(found);
        }
    }
    let fallback = PathBuf::from("build/pe_dlls");
    dir_has_dll(&fallback).then_some(fallback)
}

pub fn stage_pe_shims(shims_dir: &Path, dst_dir: &Path) -> io::Result<Vec<String>> {
    stage_pe_shims_with_options(shims_dir, dst_dir, true, &[])
}

fn collect_dlls_recursive_inner(dir: &Path, out: &mut std::collections::HashSet<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_dlls_recursive_inner(&path, out);
        } else if meta.is_file()
            && path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
        {
            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                out.insert(name.to_ascii_lowercase());
            }
        }
    }
}

pub fn collect_bundled_dll_names_recursive(game_root: &Path) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
    collect_dlls_recursive_inner(game_root, &mut names);
    names
}

pub fn remove_skipped_shims(
    shims_dir: &Path,
    dst_dir: &Path,
    skip_names: &std::collections::HashSet<String>,
    always_overwrite: &[&str],
) {
    if skip_names.is_empty() || !dst_dir.is_dir() || !shims_dir.is_dir() {
        return;
    }
    let mut krait_shims = std::collections::HashSet::new();
    if let Ok(entries) = fs::read_dir(shims_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            {
                krait_shims.insert(entry.file_name().to_string_lossy().to_ascii_lowercase());
            }
        }
    }
    if krait_shims.is_empty() {
        return;
    }
    let forced: std::collections::HashSet<String> = always_overwrite
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let Ok(entries) = fs::read_dir(dst_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let lower = fname.to_string_lossy().to_ascii_lowercase();
        if krait_shims.contains(&lower) && skip_names.contains(&lower) && !forced.contains(&lower) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub fn stage_pe_shims_with_options(
    shims_dir: &Path,
    dst_dir: &Path,
    overwrite_existing: bool,
    always_overwrite: &[&str],
) -> io::Result<Vec<String>> {
    stage_pe_shims_with_skip(
        shims_dir,
        dst_dir,
        overwrite_existing,
        always_overwrite,
        &std::collections::HashSet::new(),
    )
}

fn files_have_same_bytes(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(ma), Ok(mb)) = (fs::symlink_metadata(a), fs::symlink_metadata(b)) else {
        return false;
    };
    if !ma.is_file() || !mb.is_file() || ma.len() != mb.len() {
        return false;
    }
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let mut ba = [0u8; 16384];
    let mut bb = [0u8; 16384];
    loop {
        let Ok(na) = fa.read(&mut ba) else {
            return false;
        };
        if na == 0 {
            return true;
        }
        let mut off = 0;
        while off < na {
            match fb.read(&mut bb[off..na]) {
                Ok(0) | Err(_) => return false,
                Ok(n) => off += n,
            }
        }
        if ba[..na] != bb[..na] {
            return false;
        }
    }
}

pub fn stage_pe_shims_with_skip(
    shims_dir: &Path,
    dst_dir: &Path,
    overwrite_existing: bool,
    always_overwrite: &[&str],
    skip_names: &std::collections::HashSet<String>,
) -> io::Result<Vec<String>> {
    fs::create_dir_all(dst_dir)?;
    let mut existing_by_lower: std::collections::HashMap<String, Vec<PathBuf>> =
        std::collections::HashMap::new();
    if let Ok(entries) = fs::read_dir(dst_dir) {
        for entry in entries.flatten() {
            if let Ok(name) = entry.file_name().into_string() {
                existing_by_lower
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .push(entry.path());
            }
        }
    }
    let forced: std::collections::HashSet<String> = always_overwrite
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let mut stems = Vec::new();
    for entry in fs::read_dir(shims_dir)? {
        let entry = entry?;
        let src = entry.path();
        if !src.is_file() {
            continue;
        }
        let is_dll = src
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"));
        if !is_dll {
            continue;
        }
        let fname = entry.file_name();
        let fname_lower = fname.to_string_lossy().to_ascii_lowercase();
        if skip_names.contains(&fname_lower) && !forced.contains(&fname_lower) {
            continue;
        }
        let existing_paths = existing_by_lower.get(&fname_lower);
        let exists = existing_paths.is_some();
        if exists && !overwrite_existing && !forced.contains(&fname_lower) {
            continue;
        }
        let dst = dst_dir.join(&fname);
        let unchanged = existing_paths.is_some_and(|paths| paths.len() == 1 && paths[0] == dst)
            && files_have_same_bytes(&src, &dst);
        if unchanged {
            if let Some(stem) = src.file_stem().and_then(|s| s.to_str()) {
                stems.push(stem.to_ascii_lowercase());
            }
            continue;
        }
        if let Some(paths) = existing_paths {
            for old in paths {
                if old.symlink_metadata().is_ok() {
                    let _ = fs::remove_file(old);
                }
            }
        }
        if dst.symlink_metadata().is_ok() {
            let _ = fs::remove_file(&dst);
        }
        fs::copy(&src, &dst)?;
        if let Some(stem) = src.file_stem().and_then(|s| s.to_str()) {
            stems.push(stem.to_ascii_lowercase());
        }
    }
    stems.sort();
    stems.dedup();
    Ok(stems)
}

pub fn merge_winedlloverrides(existing: Option<&str>, stems: &[String]) -> String {
    let mut parts: Vec<String> = existing
        .unwrap_or("")
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    for stem in stems {
        let prefix = format!("{stem}=");
        if !parts.iter().any(|p| p.starts_with(&prefix)) {
            parts.push(format!("{stem}=n,b"));
        }
    }
    parts.join(";")
}

const KRAIT_GST_PLUGIN_FILENAME: &str = "libgstkraitavdec.so";
const MF_MP4_HANDLER_CLSID: &str = "{271c3902-6095-4c45-a22f-20091816ee9e}";
const MF_DECODEBIN_HANDLER_CLSID: &str = "{317df618-5e5a-468a-9f15-d827a9a08162}";
const MF_DECODEBIN_HANDLER_LINE: &str =
    "\"{317df618-5e5a-468a-9f15-d827a9a08162}\"=\"Generic Decodebin Byte Stream Handler\"";

const MF_MP4_HANDLER_KEYS: &[&str] = &[
    ".mp4",
    ".m4v",
    ".mov",
    ".mp4v",
    ".m4a",
    ".3gp",
    ".3g2",
    ".3gpp",
    ".3gp2",
    ".uvu",
    "video/mp4",
    "video/x-m4v",
    "video/3gpp",
    "video/3gpp2",
    "video/vnd.dece.mp4",
    "video/quicktime",
    "audio/mp4",
    "audio/3gpp",
    "audio/3gpp2",
];

fn dir_has_gst_plugin(dir: &Path) -> bool {
    dir.join(KRAIT_GST_PLUGIN_FILENAME).is_file()
}

fn find_gst_plugins_dir_from_exe(exe: &Path) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = exe.parent() {
        candidates.push(dir.join("gst_plugins"));
        if let Some(prefix) = dir.parent() {
            candidates.push(prefix.join("lib/krait/gstreamer-1.0"));
        }
    }
    for ancestor in exe.ancestors().skip(1).take(4) {
        candidates.push(ancestor.join("build/gst_plugins"));
    }
    candidates.into_iter().find(|p| dir_has_gst_plugin(p))
}

pub fn find_gst_plugins_dir(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return dir_has_gst_plugin(p).then(|| p.to_path_buf());
    }
    if let Some(env_val) = env::var_os("KRAIT_GST_PLUGINS_DIR") {
        let p = PathBuf::from(env_val);
        return dir_has_gst_plugin(&p).then_some(p);
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(found) = find_gst_plugins_dir_from_exe(&exe) {
            return Some(found);
        }
    }
    let fallback = PathBuf::from("build/gst_plugins");
    dir_has_gst_plugin(&fallback).then_some(fallback)
}

pub fn merge_colon_path(existing: Option<&str>, prepend: &Path) -> String {
    let head = prepend.to_string_lossy().into_owned();
    let mut parts = vec![head.clone()];
    for entry in existing.unwrap_or("").split(':') {
        let trimmed = entry.trim();
        if !trimmed.is_empty() && trimmed != head && !parts.iter().any(|p| p == trimmed) {
            parts.push(trimmed.to_owned());
        }
    }
    parts.join(":")
}

pub fn proton_uses_mediaconv(proton_dir: &Path) -> bool {
    proton_dir.join("files/share/media/blank.mkv").is_file()
}

fn wait_wineserver_timeout(wineserver_bin: &Path, wineprefix: &Path, timeout: std::time::Duration) {
    if !wineserver_bin.is_file() && wineserver_bin != Path::new("wineserver") {
        return;
    }
    let Ok(mut child) = std::process::Command::new(wineserver_bin)
        .arg("-w")
        .env("WINEPREFIX", wineprefix)
        .spawn()
    else {
        return;
    };
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
    }
}

pub fn wait_proton_wineserver_timeout(
    proton_dir: &Path,
    prefix_dir: &Path,
    timeout: std::time::Duration,
) {
    let ws = proton_dir.join("files/bin/wineserver");
    wait_wineserver_timeout(&ws, &prefix_dir.join("pfx"), timeout);
}

pub fn wait_proton_wineserver(proton_dir: &Path, prefix_dir: &Path) {
    wait_proton_wineserver_timeout(proton_dir, prefix_dir, std::time::Duration::from_secs(5));
}

pub fn wait_wine_wineserver(prefix_dir: &Path) {
    wait_wineserver_timeout(
        Path::new("wineserver"),
        prefix_dir,
        std::time::Duration::from_secs(5),
    );
}

const MF_ASF_HANDLER_CLSID: &str = "{41457294-644c-4298-a28a-bd69f2c0cf3b}";

const MF_ASF_HANDLER_KEYS: &[&str] = &[
    ".asf",
    ".wma",
    ".wmv",
    "video/x-ms-asf",
    "video/x-ms-wmv",
    "audio/x-ms-wma",
    "application/vnd.ms-asf",
];

#[derive(Clone, Copy)]
struct MfRule {
    keys: &'static [&'static str],
    clsid: &'static str,
}

fn mf_rules(include_asf: bool) -> Vec<MfRule> {
    let mut rules = vec![MfRule {
        keys: MF_MP4_HANDLER_KEYS,
        clsid: MF_MP4_HANDLER_CLSID,
    }];
    if include_asf {
        rules.push(MfRule {
            keys: MF_ASF_HANDLER_KEYS,
            clsid: MF_ASF_HANDLER_CLSID,
        });
    }
    rules
}

fn mf_rule_for_section<'a>(line: &str, rules: &'a [MfRule]) -> Option<&'a MfRule> {
    let trimmed = line.trim();
    if !trimmed.starts_with('[') {
        return None;
    }
    let end_bracket = trimmed.find(']')?;
    let lower = trimmed[1..end_bracket].to_ascii_lowercase();
    let prefixes = [
        "software\\\\microsoft\\\\windows media foundation\\\\bytestreamhandlers\\\\",
        "software\\\\wow6432node\\\\microsoft\\\\windows media foundation\\\\bytestreamhandlers\\\\",
    ];
    for prefix in prefixes {
        if let Some(key) = lower.strip_prefix(prefix) {
            return rules.iter().find(|r| r.keys.contains(&key));
        }
    }
    None
}

fn mf_content_needs_patch(content: &str, rules: &[MfRule]) -> bool {
    let mut current: Option<&MfRule> = None;
    let decodebin_needle = format!("\"{MF_DECODEBIN_HANDLER_CLSID}\"");
    for raw_line in content.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.trim_start().starts_with('[') {
            current = mf_rule_for_section(line, rules);
            continue;
        }
        if let Some(rule) = current {
            let lower = line.trim_start().to_ascii_lowercase();
            let target_prefix = format!("\"{}\"=", rule.clsid.to_ascii_lowercase());
            if lower.starts_with(&target_prefix) && !lower.contains(&decodebin_needle) {
                return true;
            }
        }
    }
    false
}

pub fn proton_mf_bytestream_needs_patch(system_reg: &Path) -> io::Result<bool> {
    proton_mf_bytestream_needs_patch_with(system_reg, false)
}

pub fn proton_mf_bytestream_needs_patch_with(
    system_reg: &Path,
    include_asf: bool,
) -> io::Result<bool> {
    let content = fs::read_to_string(system_reg)?;
    Ok(mf_content_needs_patch(&content, &mf_rules(include_asf)))
}

pub fn patch_proton_mf_bytestream_handlers(system_reg: &Path) -> io::Result<bool> {
    patch_proton_mf_bytestream_handlers_with(system_reg, false)
}

pub fn patch_proton_mf_bytestream_handlers_with(
    system_reg: &Path,
    include_asf: bool,
) -> io::Result<bool> {
    let rules = mf_rules(include_asf);
    let content = fs::read_to_string(system_reg)?;
    if !mf_content_needs_patch(&content, &rules) {
        return Ok(false);
    }
    let had_trailing_newline = content.ends_with('\n');
    let mut out_lines = Vec::new();
    let mut current: Option<&MfRule> = None;
    let mut changed = false;

    for raw_line in content.split('\n') {
        let (line, cr) = if let Some(stripped) = raw_line.strip_suffix('\r') {
            (stripped, "\r")
        } else {
            (raw_line, "")
        };
        if line.trim_start().starts_with('[') {
            current = mf_rule_for_section(line, &rules);
            out_lines.push(format!("{line}{cr}"));
            continue;
        }
        if let Some(rule) = current {
            let trimmed = line.trim_start();
            let lower = trimmed.to_ascii_lowercase();
            let target_prefix = format!("\"{}\"=", rule.clsid.to_ascii_lowercase());
            if lower.starts_with(&target_prefix)
                && !lower.contains(&format!("\"{MF_DECODEBIN_HANDLER_CLSID}\""))
            {
                let indent_len = line.len() - trimmed.len();
                let indent = &line[..indent_len];
                out_lines.push(format!("{indent}{MF_DECODEBIN_HANDLER_LINE}{cr}"));
                changed = true;
                continue;
            }
        }
        out_lines.push(format!("{line}{cr}"));
    }

    if !changed {
        return Ok(false);
    }
    let mut updated = out_lines.join("\n");
    if had_trailing_newline && !updated.ends_with('\n') {
        updated.push('\n');
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = system_reg.with_file_name(format!(
        ".system.reg.krait.tmp.{}.{stamp}",
        std::process::id()
    ));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)?;
    let write_res = std::io::Write::write_all(&mut f, updated.as_bytes())
        .and_then(|()| std::io::Write::flush(&mut f))
        .and_then(|()| f.sync_all());
    drop(f);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_path, system_reg) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(true)
}

pub fn proton_has_gst_asf_demux(proton_dir: &Path) -> bool {
    [
        "files/lib/x86_64-linux-gnu/gstreamer-1.0/libgstasf.so",
        "files/lib64/gstreamer-1.0/libgstasf.so",
        "files/lib/gstreamer-1.0/libgstasf.so",
    ]
    .iter()
    .any(|rel| proton_dir.join(rel).is_file())
}

pub fn asf_decodebin_routing_enabled(proton_dir: &Path) -> bool {
    let disabled = env::var("KRAIT_NO_ASF_DECODEBIN")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    !disabled && proton_has_gst_asf_demux(proton_dir)
}

const GAMING_REGISTRY_SECTIONS: &[(&str, &str)] = &[
    (
        "[Software\\\\Microsoft\\\\GamingServices]",
        "[Software\\\\Microsoft\\\\GamingServices] 1700000000\n\"Installed\"=dword:00000001\n\"ServiceState\"=dword:00000004\n\"Version\"=\"25.1.0.0\"\n\"SandboxId\"=\"RETAIL\"\n",
    ),
    (
        "[Software\\\\Microsoft\\\\Windows\\\\CurrentVersion\\\\AppModel\\\\StateRepository]",
        "[Software\\\\Microsoft\\\\Windows\\\\CurrentVersion\\\\AppModel\\\\StateRepository] 1700000000\n\"Enabled\"=dword:00000001\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Services.Store.StoreContext]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Services.Store.StoreContext] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.Services.Store.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.ApplicationModel.Store.CurrentApp]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.ApplicationModel.Store.CurrentApp] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.ApplicationModel.Store.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Gaming.XboxLive.Storage.GameSaveProvider]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Gaming.XboxLive.Storage.GameSaveProvider] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.Gaming.XboxLive.Storage.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Gaming.UI.GameBar]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Gaming.UI.GameBar] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.Gaming.UI.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Gaming.Preview.GamesEnumeration.GameList]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Gaming.Preview.GamesEnumeration.GameList] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.Gaming.Preview.GamesEnumeration.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.ApplicationModel.Package]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.ApplicationModel.Package] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.ApplicationModel.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.ApplicationModel.DesignMode]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.ApplicationModel.DesignMode] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.ApplicationModel.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.ApplicationModel.Core.CoreApplication]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.ApplicationModel.Core.CoreApplication] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.ApplicationModel.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Storage.ApplicationData]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Storage.ApplicationData] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.Storage.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Storage.StorageFolder]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Storage.StorageFolder] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.Storage.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Storage.KnownFolders]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Storage.KnownFolders] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.Storage.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Storage.FileIO]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Storage.FileIO] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.Storage.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.System.UserProfile.GlobalizationPreferences]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.System.UserProfile.GlobalizationPreferences] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.System.UserProfile.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Security.Authentication.Web.Core.WebAuthenticationCoreManager]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Security.Authentication.Web.Core.WebAuthenticationCoreManager] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.Security.Authentication.Web.Core.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.UI.ViewManagement.ApplicationView]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.UI.ViewManagement.ApplicationView] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.UI.ViewManagement.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.UI.ViewManagement.UISettings]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.UI.ViewManagement.UISettings] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.UI.ViewManagement.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
    (
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Networking.Connectivity.NetworkInformation]",
        "[Software\\\\Microsoft\\\\WindowsRuntime\\\\ActivatableClassId\\\\Windows.Networking.Connectivity.NetworkInformation] 1700000000\n\"ActivationType\"=dword:00000000\n\"DllPath\"=\"C:\\\\windows\\\\system32\\\\Windows.Networking.Connectivity.dll\"\n\"Threading\"=dword:00000000\n\"TrustLevel\"=dword:00000000\n",
    ),
];

pub fn proton_gaming_registry_needs_seed(system_reg: &Path) -> io::Result<bool> {
    let content = fs::read_to_string(system_reg)?;
    let lower = content.to_ascii_lowercase();
    Ok(GAMING_REGISTRY_SECTIONS
        .iter()
        .any(|(header, _)| !lower.contains(&header.to_ascii_lowercase())))
}

pub fn seed_proton_gaming_registry(system_reg: &Path) -> io::Result<bool> {
    let content = fs::read_to_string(system_reg)?;
    let lower = content.to_ascii_lowercase();
    let mut additions = String::new();
    for (header, block) in GAMING_REGISTRY_SECTIONS {
        if !lower.contains(&header.to_ascii_lowercase()) {
            additions.push('\n');
            additions.push_str(block);
        }
    }
    if additions.is_empty() {
        return Ok(false);
    }
    let mut updated = content;
    if !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&additions);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = system_reg.with_file_name(format!(
        ".system.reg.krait_gs.tmp.{}.{stamp}",
        std::process::id()
    ));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)?;
    let write_res = std::io::Write::write_all(&mut f, updated.as_bytes())
        .and_then(|()| std::io::Write::flush(&mut f))
        .and_then(|()| f.sync_all());
    drop(f);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_path, system_reg) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(true)
}

const HOST_CA_BUNDLE_CANDIDATES: &[&str] = &[
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/ca-bundle.pem",
    "/etc/ssl/cert.pem",
];

pub fn stage_proton_ca_bundle_from(
    candidates: &[&Path],
    prefix_dir: &Path,
) -> io::Result<Option<PathBuf>> {
    let Some(src) = candidates.iter().copied().find(|p| p.is_file()) else {
        return Ok(None);
    };
    let sys32 = prefix_dir.join("drive_c/windows/system32");
    fs::create_dir_all(&sys32)?;
    let dst = sys32.join("ca-bundle.crt");
    if files_have_same_bytes(src, &dst) {
        return Ok(Some(dst));
    }
    fs::copy(src, &dst)?;
    Ok(Some(dst))
}

pub fn stage_proton_ca_bundle(prefix_dir: &Path) -> io::Result<Option<PathBuf>> {
    let paths: Vec<&Path> = HOST_CA_BUNDLE_CANDIDATES.iter().map(Path::new).collect();
    stage_proton_ca_bundle_from(&paths, prefix_dir)
}

pub fn invalidate_stale_gst_registry(prefix_dir: &Path, plugin_so: &Path) {
    let reg_dir = prefix_dir.join("gstreamer-1.0");
    let Ok(entries) = fs::read_dir(&reg_dir) else {
        return;
    };
    let plugin_mtime = fs::metadata(plugin_so).and_then(|m| m.modified()).ok();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !path.is_file() || !name.starts_with("registry") || !name.ends_with(".bin") {
            continue;
        }
        let stale = match (
            fs::metadata(&path).and_then(|m| m.modified()).ok(),
            plugin_mtime,
        ) {
            (Some(reg_t), Some(plug_t)) => reg_t < plug_t,
            _ => true,
        };
        if stale {
            let _ = fs::remove_file(path);
        }
    }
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

pub fn find_xodus_service_binary() -> Option<PathBuf> {
    if let Some(v) = env::var_os("KRAIT_XODUS_SERVICE_BIN") {
        let p = PathBuf::from(v);
        return p.is_file().then_some(p);
    }
    if let Some(p) = find_in_path("xodus-service") {
        return Some(p);
    }
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        let local = home.join(".local/bin/xodus-service");
        if local.is_file() {
            return Some(local);
        }
    }
    None
}

pub const NVAPI_ENV_VARS: &[(&str, &str)] = &[
    ("PROTON_ENABLE_NVAPI", "1"),
    ("DXVK_ENABLE_NVAPI", "1"),
    ("PROTON_HIDE_NVIDIA_GPU", "0"),
];

pub fn apply_nvapi_env(cmd: &mut std::process::Command, enabled: bool) {
    if enabled {
        for &(k, v) in NVAPI_ENV_VARS {
            cmd.env(k, v);
        }
    }
}

pub fn apply_shader_cache_env(
    cmd: &mut std::process::Command,
    shader_dir: &Path,
) -> io::Result<()> {
    let dxvk_dir = shader_dir.join("dxvk");
    let vkd3d_dir = shader_dir.join("vkd3d");
    let mesa_dir = shader_dir.join("mesa");
    fs::create_dir_all(&dxvk_dir)?;
    fs::create_dir_all(&vkd3d_dir)?;
    fs::create_dir_all(&mesa_dir)?;
    cmd.env("KRAIT_SHADER_CACHE_DIR", shader_dir);
    if env::var_os("DXVK_STATE_CACHE_PATH").is_none() {
        cmd.env("DXVK_STATE_CACHE_PATH", &dxvk_dir);
    }
    if env::var_os("VKD3D_SHADER_CACHE_PATH").is_none() {
        cmd.env("VKD3D_SHADER_CACHE_PATH", &vkd3d_dir);
    }
    if env::var_os("MESA_SHADER_CACHE_DIR").is_none() {
        cmd.env("MESA_SHADER_CACHE_DIR", &mesa_dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn finds_proton_from_override_and_candidates() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_proton_find_{stamp}"));
        let common = root.join("common");
        let compat = root.join("compat");
        let exp = common.join("Proton - Experimental");
        let p9 = common.join("Proton 9.0");
        let ge = compat.join("GE-Proton9-20");
        fs::create_dir_all(&exp).unwrap();
        fs::create_dir_all(&p9).unwrap();
        fs::create_dir_all(&ge).unwrap();
        fs::write(exp.join("proton"), "#!/bin/sh\n").unwrap();
        fs::write(p9.join("proton"), "#!/bin/sh\n").unwrap();
        fs::write(ge.join("proton"), "#!/bin/sh\n").unwrap();

        assert_eq!(find_proton_dir_from(Some(&p9), None, None), Some(p9));
        assert_eq!(
            find_proton_dir_from(None, Some(&common), Some(&compat)),
            Some(exp)
        );
        assert_eq!(find_proton_dir_from(None, None, Some(&compat)), Some(ge));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn merges_winedlloverrides_preserving_existing() {
        let stems = vec!["etwplus".to_owned(), "xgameruntime".to_owned()];
        assert_eq!(
            merge_winedlloverrides(Some("d3d12=n,b;xgameruntime=b"), &stems),
            "d3d12=n,b;xgameruntime=b;etwplus=n,b"
        );
        assert_eq!(
            merge_winedlloverrides(None, &stems),
            "etwplus=n,b;xgameruntime=n,b"
        );
    }

    #[test]
    fn stages_pe_shims_and_returns_stems() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_stage_shims_{stamp}"));
        let src = root.join("src");
        let dst = root.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("xgameruntime.dll"), b"MZ").unwrap();
        fs::write(src.join("pixevt.dll"), b"MZ").unwrap();
        fs::write(src.join("ignore.txt"), b"txt").unwrap();

        let stems = stage_pe_shims(&src, &dst).unwrap();
        assert_eq!(stems, vec!["pixevt", "xgameruntime"]);
        assert!(dst.join("xgameruntime.dll").is_file());
        assert!(dst.join("pixevt.dll").is_file());
        assert!(!dst.join("ignore.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stages_pe_shims_without_clobbering_bundled_dlls() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_stage_noclobb_{stamp}"));
        let src = root.join("src");
        let dst = root.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("XCurl.dll"), b"SHIM").unwrap();
        fs::write(src.join("xgameruntime.dll"), b"NEW_XGR").unwrap();
        fs::write(src.join("GameInput.dll"), b"GI_SHIM").unwrap();
        fs::write(dst.join("xcurl.dll"), b"BUNDLED").unwrap();
        fs::write(dst.join("xgameruntime.dll"), b"OLD_XGR").unwrap();

        let stems = stage_pe_shims_with_options(&src, &dst, false, &["xgameruntime.dll"]).unwrap();
        assert_eq!(stems, vec!["gameinput", "xgameruntime"]);
        assert_eq!(fs::read(dst.join("xcurl.dll")).unwrap(), b"BUNDLED");
        assert_eq!(fs::read(dst.join("xgameruntime.dll")).unwrap(), b"NEW_XGR");
        assert_eq!(fs::read(dst.join("GameInput.dll")).unwrap(), b"GI_SHIM");

        let stems_all = stage_pe_shims_with_options(&src, &dst, true, &[]).unwrap();
        assert_eq!(stems_all, vec!["gameinput", "xcurl", "xgameruntime"]);
        assert_eq!(fs::read(dst.join("XCurl.dll")).unwrap(), b"SHIM");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn skips_rewriting_identical_staged_pe_shim() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_stage_skip_same_{stamp}"));
        let src = root.join("src");
        let dst = root.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();

        let shim_src = src.join("xgameruntime.dll");
        let shim_dst = dst.join("xgameruntime.dll");
        fs::write(&shim_src, b"IDENTICAL_SHIM_PAYLOAD").unwrap();
        fs::write(&shim_dst, b"IDENTICAL_SHIM_PAYLOAD").unwrap();

        let before_meta = fs::metadata(&shim_dst).unwrap();
        let stems = stage_pe_shims_with_skip(
            &src,
            &dst,
            true,
            &["xgameruntime.dll"],
            &std::collections::HashSet::new(),
        )
        .unwrap();
        let after_meta = fs::metadata(&shim_dst).unwrap();
        assert_eq!(stems, vec!["xgameruntime"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(before_meta.ino(), after_meta.ino());
        }
        let _ = (before_meta, after_meta);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preserves_nested_bundled_plugins_unless_overridden() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_stage_recursive_{stamp}"));
        let shims = root.join("shims");
        let game = root.join("game");
        let plugins = game.join("Game_Data/Plugins/x86_64");
        let sys32 = root.join("sys32");
        fs::create_dir_all(&shims).unwrap();
        fs::create_dir_all(&plugins).unwrap();
        fs::create_dir_all(&sys32).unwrap();

        fs::write(
            shims.join("Microsoft.Xbox.Services.GDK.C.Thunks.dll"),
            b"SHIM_XS",
        )
        .unwrap();
        fs::write(shims.join("xgameruntime.dll"), b"SHIM_XGR").unwrap();
        fs::write(shims.join("dstorage.dll"), b"SHIM_DS").unwrap();
        fs::write(
            plugins.join("Microsoft.Xbox.Services.GDK.C.Thunks.dll"),
            b"BUNDLED_XS",
        )
        .unwrap();
        fs::write(
            sys32.join("Microsoft.Xbox.Services.GDK.C.Thunks.dll"),
            b"STALE_SHIM",
        )
        .unwrap();
        // Wine builtin DLL bundled by the game must not be deleted by remove_skipped_shims.
        fs::write(plugins.join("d3dcompiler_47.dll"), b"BUNDLED_D3DC").unwrap();
        fs::write(sys32.join("d3dcompiler_47.dll"), b"WINE_BUILTIN_D3DC").unwrap();

        let skip = collect_bundled_dll_names_recursive(&game);
        assert!(skip.contains("microsoft.xbox.services.gdk.c.thunks.dll"));
        assert!(skip.contains("d3dcompiler_47.dll"));

        let root_stems =
            stage_pe_shims_with_skip(&shims, &game, false, &["xgameruntime.dll"], &skip).unwrap();
        assert_eq!(root_stems, vec!["dstorage", "xgameruntime"]);
        assert!(!game
            .join("Microsoft.Xbox.Services.GDK.C.Thunks.dll")
            .exists());
        assert_eq!(
            fs::read(plugins.join("Microsoft.Xbox.Services.GDK.C.Thunks.dll")).unwrap(),
            b"BUNDLED_XS"
        );

        remove_skipped_shims(&shims, &sys32, &skip, &["xgameruntime.dll"]);
        assert!(!sys32
            .join("Microsoft.Xbox.Services.GDK.C.Thunks.dll")
            .exists());
        assert_eq!(
            fs::read(sys32.join("d3dcompiler_47.dll")).unwrap(),
            b"WINE_BUILTIN_D3DC"
        );
        let sys32_stems =
            stage_pe_shims_with_skip(&shims, &sys32, true, &["xgameruntime.dll"], &skip).unwrap();
        assert_eq!(sys32_stems, vec!["dstorage", "xgameruntime"]);

        let override_stems = stage_pe_shims_with_skip(
            &shims,
            &sys32,
            true,
            &["xgameruntime.dll"],
            &std::collections::HashSet::new(),
        )
        .unwrap();
        assert_eq!(
            override_stems,
            vec![
                "dstorage",
                "microsoft.xbox.services.gdk.c.thunks",
                "xgameruntime"
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn offline_always_stage_overrides_libhttpclient_only() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_stage_offline_hc_{stamp}"));
        let shims = root.join("shims");
        let game = root.join("game");
        let plugins = game.join("Game_Data/Plugins/x86_64");
        fs::create_dir_all(&shims).unwrap();
        fs::create_dir_all(&plugins).unwrap();

        for name in [
            "xgameruntime.dll",
            "libHttpClient.GDK.dll",
            "Microsoft.Xbox.Services.GDK.C.Thunks.dll",
            "XCurl.dll",
        ] {
            fs::write(shims.join(name), b"SHIM").unwrap();
            fs::write(plugins.join(name), b"BUNDLED").unwrap();
        }

        let skip = collect_bundled_dll_names_recursive(&game);
        let offline_forced = [
            "xgameruntime.dll",
            "libHttpClient.GDK.dll",
            "libHttpClient.dll",
        ];
        let stems = stage_pe_shims_with_skip(&shims, &game, false, &offline_forced, &skip).unwrap();
        assert_eq!(stems, vec!["libhttpclient.gdk", "xgameruntime"]);
        assert!(game.join("libHttpClient.GDK.dll").is_file());
        assert!(game.join("xgameruntime.dll").is_file());
        assert!(!game
            .join("Microsoft.Xbox.Services.GDK.C.Thunks.dll")
            .exists());
        assert!(!game.join("XCurl.dll").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn finds_gst_plugin_and_merges_colon_path() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gst_find_{stamp}"));
        let plugins = root.join("gst_plugins");
        let other = root.join("other");
        fs::create_dir_all(&plugins).unwrap();
        fs::create_dir_all(&other).unwrap();
        assert_eq!(find_gst_plugins_dir(Some(&plugins)), None);

        fs::write(plugins.join(KRAIT_GST_PLUGIN_FILENAME), b"ELF").unwrap();
        assert_eq!(find_gst_plugins_dir(Some(&plugins)), Some(plugins.clone()));

        let pstr = plugins.to_string_lossy();
        let ostr = other.to_string_lossy();
        assert_eq!(merge_colon_path(None, &plugins), pstr);
        assert_eq!(
            merge_colon_path(Some(&format!("{ostr}:{pstr}:{ostr}")), &plugins),
            format!("{pstr}:{ostr}")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_proton_mediaconv_and_patches_mp4_handlers_idempotently() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_mf_patch_{stamp}"));
        let pdir = root.join("proton");
        let media = pdir.join("files/share/media");
        fs::create_dir_all(&media).unwrap();
        assert!(!proton_uses_mediaconv(&pdir));
        fs::write(media.join("blank.mkv"), b"MKV").unwrap();
        assert!(proton_uses_mediaconv(&pdir));

        let reg = root.join("system.reg");
        let initial = "\
[Software\\\\Microsoft\\\\Windows Media Foundation\\\\ByteStreamHandlers\\\\.m4v] 1796831721\n\
#time=1dd87f5b1eff764\n\
\"{271c3902-6095-4c45-a22f-20091816ee9e}\"=\"MPEG4 Byte Stream Handler\"\n\
\n\
[Software\\\\Wow6432Node\\\\Microsoft\\\\Windows Media Foundation\\\\ByteStreamHandlers\\\\video/mp4] 1796831725\n\
\"{271C3902-6095-4C45-A22F-20091816EE9E}\"=\"MPEG4 Byte Stream Handler\"\n\
\n\
[Software\\\\Microsoft\\\\Windows Media Foundation\\\\ByteStreamHandlers\\\\.wav] 1796831721\n\
\"{42c9b9f5-16fc-47ef-af22-da05f7c842e3}\"=\"WAV Byte Stream Handler\"\n\
";
        fs::write(&reg, initial).unwrap();
        assert!(patch_proton_mf_bytestream_handlers(&reg).unwrap());
        let patched = fs::read_to_string(&reg).unwrap();
        assert_eq!(patched.matches(MF_DECODEBIN_HANDLER_LINE).count(), 2);
        assert!(!patched.contains(MF_MP4_HANDLER_CLSID));
        assert!(patched
            .contains("\"{42c9b9f5-16fc-47ef-af22-da05f7c842e3}\"=\"WAV Byte Stream Handler\""));
        assert!(!patch_proton_mf_bytestream_handlers(&reg).unwrap());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn asf_handlers_rewritten_only_when_enabled_and_idempotent() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_mf_asf_{stamp}"));
        fs::create_dir_all(&root).unwrap();
        let reg = root.join("system.reg");
        let initial = "\
[Software\\\\Microsoft\\\\Windows Media Foundation\\\\ByteStreamHandlers\\\\.wmv] 1\n\
\"{41457294-644C-4298-A28A-BD69F2C0CF3B}\"=\"ASF Byte Stream Handler\"\n\
\n\
[Software\\\\Microsoft\\\\Windows Media Foundation\\\\ByteStreamHandlers\\\\audio/x-ms-wma] 1\n\
\"{41457294-644c-4298-a28a-bd69f2c0cf3b}\"=\"ASF Byte Stream Handler\"\n\
\n\
[Software\\\\Microsoft\\\\Windows Media Foundation\\\\ByteStreamHandlers\\\\.mp4] 1\n\
\"{271c3902-6095-4c45-a22f-20091816ee9e}\"=\"MPEG4 Byte Stream Handler\"\n\
\n\
[Software\\\\Microsoft\\\\Windows Media Foundation\\\\ByteStreamHandlers\\\\.wav] 1\n\
\"{42c9b9f5-16fc-47ef-af22-da05f7c842e3}\"=\"WAV Byte Stream Handler\"\n\
";
        fs::write(&reg, initial).unwrap();
        assert!(patch_proton_mf_bytestream_handlers_with(&reg, false).unwrap());
        let mp4_only = fs::read_to_string(&reg).unwrap();
        assert_eq!(mp4_only.matches(MF_DECODEBIN_HANDLER_LINE).count(), 1);
        assert!(mp4_only.to_ascii_lowercase().contains(MF_ASF_HANDLER_CLSID));
        assert!(!proton_mf_bytestream_needs_patch(&reg).unwrap());
        assert!(proton_mf_bytestream_needs_patch_with(&reg, true).unwrap());

        assert!(patch_proton_mf_bytestream_handlers_with(&reg, true).unwrap());
        let patched = fs::read_to_string(&reg).unwrap();
        assert_eq!(patched.matches(MF_DECODEBIN_HANDLER_LINE).count(), 3);
        assert!(!patched.to_ascii_lowercase().contains(MF_ASF_HANDLER_CLSID));
        assert!(patched
            .contains("\"{42c9b9f5-16fc-47ef-af22-da05f7c842e3}\"=\"WAV Byte Stream Handler\""));
        assert!(!patch_proton_mf_bytestream_handlers_with(&reg, true).unwrap());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_proton_gst_asf_demuxer() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gst_asf_{stamp}"));
        fs::create_dir_all(&root).unwrap();
        assert!(!proton_has_gst_asf_demux(&root));
        let plugin_dir = root.join("files/lib/x86_64-linux-gnu/gstreamer-1.0");
        fs::create_dir_all(&plugin_dir).unwrap();
        fs::write(plugin_dir.join("libgstasf.so"), b"ELF").unwrap();
        assert!(proton_has_gst_asf_demux(&root));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn invalidates_stale_gst_registry_only() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gst_reg_{stamp}"));
        let reg_dir = root.join("gstreamer-1.0");
        fs::create_dir_all(&reg_dir).unwrap();
        let old_reg = reg_dir.join("registry.x86_64.bin");
        let keep_file = reg_dir.join("notes.txt");
        fs::write(&old_reg, b"old").unwrap();
        fs::write(&keep_file, b"keep").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(25));
        let plugin = root.join(KRAIT_GST_PLUGIN_FILENAME);
        fs::write(&plugin, b"new").unwrap();

        invalidate_stale_gst_registry(&root, &plugin);
        assert!(!old_reg.exists());
        assert!(keep_file.exists());

        std::thread::sleep(std::time::Duration::from_millis(25));
        let fresh_reg = reg_dir.join("registry.x86_64.bin");
        fs::write(&fresh_reg, b"fresh").unwrap();
        invalidate_stale_gst_registry(&root, &plugin);
        assert!(fresh_reg.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn nvapi_env_sets_expected_vars_only_when_enabled() {
        let mut cmd_off = std::process::Command::new("true");
        apply_nvapi_env(&mut cmd_off, false);
        assert!(cmd_off.get_envs().next().is_none());

        let mut cmd_on = std::process::Command::new("true");
        apply_nvapi_env(&mut cmd_on, true);
        let envs: Vec<(String, Option<String>)> = cmd_on
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|s| s.to_string_lossy().into_owned()),
                )
            })
            .collect();
        assert!(envs.contains(&("PROTON_ENABLE_NVAPI".to_owned(), Some("1".to_owned()))));
        assert!(envs.contains(&("DXVK_ENABLE_NVAPI".to_owned(), Some("1".to_owned()))));
        assert!(envs.contains(&("PROTON_HIDE_NVIDIA_GPU".to_owned(), Some("0".to_owned()))));
    }

    #[test]
    fn shader_cache_env_creates_subdirs_and_respects_overrides() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_shader_cache_{stamp}"));
        let mut cmd = std::process::Command::new("true");
        apply_shader_cache_env(&mut cmd, &root).unwrap();
        assert!(root.join("dxvk").is_dir());
        assert!(root.join("vkd3d").is_dir());
        assert!(root.join("mesa").is_dir());

        let envs: Vec<(String, Option<String>)> = cmd
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|s| s.to_string_lossy().into_owned()),
                )
            })
            .collect();
        assert!(envs.contains(&(
            "KRAIT_SHADER_CACHE_DIR".to_owned(),
            Some(root.to_string_lossy().into_owned())
        )));
        if env::var_os("DXVK_STATE_CACHE_PATH").is_none() {
            assert!(envs.contains(&(
                "DXVK_STATE_CACHE_PATH".to_owned(),
                Some(root.join("dxvk").to_string_lossy().into_owned())
            )));
        } else {
            assert!(!envs.iter().any(|(k, _)| k == "DXVK_STATE_CACHE_PATH"));
        }
        if env::var_os("VKD3D_SHADER_CACHE_PATH").is_none() {
            assert!(envs.contains(&(
                "VKD3D_SHADER_CACHE_PATH".to_owned(),
                Some(root.join("vkd3d").to_string_lossy().into_owned())
            )));
        }
        if env::var_os("MESA_SHADER_CACHE_DIR").is_none() {
            assert!(envs.contains(&(
                "MESA_SHADER_CACHE_DIR".to_owned(),
                Some(root.join("mesa").to_string_lossy().into_owned())
            )));
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn discovers_installed_prefix_pe_shims_and_gst_plugin() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let prefix = std::env::temp_dir().join(format!("krait_prefix_disc_{stamp}"));
        let bin_dir = prefix.join("bin");
        let shims_dir = prefix.join("lib/krait/pe-shims");
        let gst_dir = prefix.join("lib/krait/gstreamer-1.0");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::create_dir_all(&shims_dir).unwrap();
        fs::create_dir_all(&gst_dir).unwrap();
        let exe = bin_dir.join("krait-run");
        fs::write(&exe, b"bin").unwrap();
        fs::write(shims_dir.join("xgameruntime.dll"), b"MZ").unwrap();
        fs::write(gst_dir.join("libgstkraitavdec.so"), b"ELF").unwrap();

        assert_eq!(find_pe_shims_dir_from_exe(&exe), Some(shims_dir));
        assert_eq!(find_gst_plugins_dir_from_exe(&exe), Some(gst_dir));

        let _ = fs::remove_dir_all(&prefix);
    }

    #[test]
    fn seeds_gaming_registry_keys_idempotently() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_reg_seed_{stamp}"));
        fs::create_dir_all(&root).unwrap();
        let reg = root.join("system.reg");
        fs::write(
            &reg,
            "WINE REGISTRY Version 2\n[Existing]\n\"Key\"=\"Val\"\n",
        )
        .unwrap();

        assert!(proton_gaming_registry_needs_seed(&reg).unwrap());
        assert!(seed_proton_gaming_registry(&reg).unwrap());
        assert!(!proton_gaming_registry_needs_seed(&reg).unwrap());
        assert!(!seed_proton_gaming_registry(&reg).unwrap());

        let text = fs::read_to_string(&reg).unwrap();
        assert!(text.contains("[Existing]\n\"Key\"=\"Val\""));
        assert!(text.contains("[Software\\\\Microsoft\\\\GamingServices]"));
        assert!(text.contains("Windows.Services.Store.StoreContext"));
        assert!(text.contains("Windows.Gaming.XboxLive.Storage.GameSaveProvider"));
        assert!(text.contains("Windows.Gaming.UI.GameBar"));
        assert!(text.contains("Windows.ApplicationModel.Package"));
        assert!(text.contains("Windows.Storage.ApplicationData"));
        assert!(text.contains("Windows.System.UserProfile.GlobalizationPreferences"));
        assert!(
            text.contains("Windows.Security.Authentication.Web.Core.WebAuthenticationCoreManager")
        );
        assert!(text.contains("Windows.UI.ViewManagement.ApplicationView"));
        assert!(text.contains("Windows.Networking.Connectivity.NetworkInformation"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stages_ca_bundle_idempotently_and_handles_missing_candidates() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_ca_stage_{stamp}"));
        let pfx = root.join("pfx");
        let missing = root.join("missing.crt");
        let bundle = root.join("ca.crt");
        fs::create_dir_all(&root).unwrap();
        fs::write(&bundle, b"-----BEGIN CERTIFICATE-----\nTEST\n").unwrap();

        assert_eq!(
            stage_proton_ca_bundle_from(&[&missing], &pfx).unwrap(),
            None
        );
        let staged = stage_proton_ca_bundle_from(&[&missing, &bundle], &pfx)
            .unwrap()
            .expect("staged bundle");
        assert!(staged.is_file());
        let before = fs::metadata(&staged).unwrap();
        let staged2 = stage_proton_ca_bundle_from(&[&bundle], &pfx)
            .unwrap()
            .expect("reused bundle");
        let after = fs::metadata(&staged2).unwrap();
        assert_eq!(staged, staged2);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(before.ino(), after.ino());
        }
        let _ = fs::remove_dir_all(&root);
    }
}
