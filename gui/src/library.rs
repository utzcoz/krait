// SPDX-License-Identifier: GPL-3.0-only

use crate::models::{
    FilterMode, GameEntry, GameSource, GameStatus, ItemKind, PackageKind, PlaytimeMap, SortMode,
    SupportStatus,
};
use krait_inspect::manifest::{find_game_config, parse_microsoft_game_config};
use krait_run::config::select_executable;
use krait_run::xodus_bridge::is_encrypted_xodus_exe;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const COVER_CANDIDATES: &[&str] = &[
    "Square480x480Logo.png",
    "StoreLogo.png",
    "Square150x150Logo.png",
    "SplashScreenImage.png",
];

fn find_cover_image(
    dir: &Path,
    manifest: &krait_inspect::manifest::GameManifest,
    xml: &str,
) -> Option<PathBuf> {
    let square_480 = extract_xml_attr(xml, "ShellVisuals", "Square480x480Logo");
    let store_logo = extract_xml_attr(xml, "ShellVisuals", "StoreLogo");
    for rel in [
        square_480.as_deref(),
        store_logo.as_deref(),
        manifest.square_150_logo.as_deref(),
        manifest.splash_screen_image.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        let normalized = rel.replace('\\', "/");
        let rel_path = Path::new(&normalized);
        if normalized.is_empty()
            || normalized.starts_with('/')
            || rel_path.is_absolute()
            || rel_path.components().any(|c| {
                matches!(
                    c,
                    std::path::Component::ParentDir
                        | std::path::Component::RootDir
                        | std::path::Component::Prefix(_)
                )
            })
        {
            continue;
        }
        let candidate = dir.join(rel_path);
        if candidate.is_file() {
            if let (Ok(canon_dir), Ok(canon_cand)) =
                (fs::canonicalize(dir), fs::canonicalize(&candidate))
            {
                if canon_cand.starts_with(&canon_dir) {
                    return Some(candidate);
                }
            }
        }
    }
    for name in COVER_CANDIDATES {
        let exact = dir.join(name);
        if exact.is_file() {
            return Some(exact);
        }
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
        for cand in COVER_CANDIDATES {
            if fname == cand.to_ascii_lowercase() {
                return Some(p);
            }
        }
    }
    None
}

fn dir_size_bytes(dir: &Path, max_depth: usize) -> u64 {
    if max_depth == 0 {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            total = total.saturating_add(meta.len());
        } else if meta.is_dir() {
            total = total.saturating_add(dir_size_bytes(&path, max_depth - 1));
        }
    }
    total
}

fn looks_like_product_id(name: &str) -> bool {
    name.len() == 12 && name.starts_with('9') && name.chars().all(|c| c.is_ascii_alphanumeric())
}

fn extract_xml_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let needle = format!("<{tag}");
    let mut offset = 0usize;
    while let Some(rel_start) = xml[offset..].find(&needle) {
        let start = offset + rel_start;
        let after = start + needle.len();
        let next_ch = xml[after..].chars().next();
        if !matches!(next_ch, Some(c) if c.is_ascii_whitespace() || c == '>' || c == '/') {
            offset = after;
            continue;
        }
        let rest = &xml[start..];
        let end = rest.find('>')?;
        let header = &rest[..end];
        let attr_needle = format!("{attr}=\"");
        if let Some(aidx) = header.find(&attr_needle) {
            let aval = &header[aidx + attr_needle.len()..];
            let aend = aval.find('"')?;
            let val = aval[..aend].trim();
            if !val.is_empty() {
                return Some(val.to_owned());
            }
        }
        offset = start + end + 1;
    }
    None
}

fn extract_xml_elem_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find(&close)?;
    let val = rest[..end].trim();
    (!val.is_empty()).then(|| val.to_owned())
}

pub fn count_cik_files(path: &Path) -> usize {
    if path.is_file() {
        let is_cik = path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cik"));
        let len_ok = fs::metadata(path)
            .map(|m| matches!(m.len(), 32 | 48))
            .unwrap_or(false);
        return usize::from(is_cik && len_ok);
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            let p = e.path();
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("cik"))
                && fs::metadata(&p)
                    .map(|m| matches!(m.len(), 32 | 48))
                    .unwrap_or(false)
        })
        .count()
}

pub fn has_extracted_game_files(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    if find_game_config(dir).is_some() {
        return true;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.starts_with('.')
            || name == ".xodus-streaming-tmp.msixvc"
            || name == ".xodus-streaming.msixvc"
            || name.ends_with(".msixvc.st")
        {
            continue;
        }
        if entry
            .file_type()
            .is_ok_and(|ft| ft.is_file() || ft.is_dir())
        {
            return true;
        }
    }
    false
}

pub fn scan_local_games(scan_dirs: &[PathBuf]) -> Vec<GameEntry> {
    let mut found = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut used_ids = HashSet::new();

    for root in scan_dirs {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !seen_paths.insert(canon) {
                continue;
            }
            let folder_name = entry.file_name().to_string_lossy().into_owned();
            if let Some(cfg_path) = find_game_config(&path) {
                let xml = fs::read_to_string(&cfg_path).unwrap_or_default();
                let manifest = parse_microsoft_game_config(&xml);
                let title_id = manifest
                    .title_id
                    .clone()
                    .unwrap_or_else(|| "00000000".to_owned());
                let selected = select_executable(&manifest, None);
                let exe_name = selected.map(|s| s.name.clone());
                let is_encrypted = exe_name
                    .as_deref()
                    .is_some_and(|e| is_encrypted_xodus_exe(&path, &path.join(e)));
                let product_id = manifest
                    .store_id
                    .clone()
                    .filter(|s| looks_like_product_id(s))
                    .or_else(|| looks_like_product_id(&folder_name).then_some(folder_name.clone()));
                let title = manifest
                    .display_name
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| manifest.msa_app_id.as_deref().map(|_| folder_name.clone()))
                    .unwrap_or_else(|| folder_name.clone());
                let cover_path = find_cover_image(&path, &manifest, &xml);
                let disk_size_bytes = dir_size_bytes(&path, 5);
                let base_id = product_id.clone().unwrap_or_else(|| {
                    if title_id != "00000000" {
                        title_id.clone()
                    } else {
                        folder_name.clone()
                    }
                });
                let id = if used_ids.insert(base_id.to_ascii_lowercase()) {
                    base_id
                } else {
                    let path_hash =
                        &krait_cloud::sha256_hex(path.to_string_lossy().as_bytes())[..8];
                    let mut cand = format!("{base_id}-{path_hash}");
                    let mut n = 2u32;
                    while !used_ids.insert(cand.to_ascii_lowercase()) {
                        cand = format!("{base_id}-{path_hash}-{n}");
                        n += 1;
                    }
                    cand
                };
                let publisher = manifest
                    .identity
                    .as_ref()
                    .map(|i| i.publisher.clone())
                    .filter(|s| !s.trim().is_empty());
                let console_only_exec = !manifest.executables.is_empty()
                    && manifest.executables.iter().all(|ex| {
                        let f = ex.target_device_family.to_ascii_lowercase();
                        f.contains("scarlett") || f.contains("xbox")
                    });
                let (package_kind, support_status, support_reason, devices) = if console_only_exec {
                    (
                        PackageKind::ConsoleXvc,
                        SupportStatus::ConsoleReady,
                        Some(
                            "Unpacked console package ready for Scarlett/native runtime."
                                .to_owned(),
                        ),
                        vec!["XboxSeries".to_owned()],
                    )
                } else {
                    (
                        PackageKind::PcGdk,
                        SupportStatus::Supported,
                        Some("Installed local PC GDK/desktop package.".to_owned()),
                        vec!["PC".to_owned()],
                    )
                };

                found.push(GameEntry {
                    id,
                    title,
                    title_id,
                    product_id,
                    publisher,
                    description: None,
                    install_dir: Some(path),
                    exe_name,
                    cover_path,
                    cover_url: None,
                    source: GameSource::Local,
                    status: GameStatus::Installed,
                    disk_size_bytes,
                    playtime_secs: 0,
                    last_played_epoch: None,
                    favorite: false,
                    achievements_unlocked: 0,
                    achievements_total: 0,
                    gamerscore: 0,
                    is_encrypted_msixvc: is_encrypted,
                    devices,
                    item_kind: ItemKind::Game,
                    package_kind,
                    support_status,
                    support_reason,
                    multiplayer_capable: false,
                });
            } else if path.join("AppxManifest.xml").is_file() {
                let xml = fs::read_to_string(path.join("AppxManifest.xml")).unwrap_or_default();
                let title = extract_xml_elem_text(&xml, "DisplayName")
                    .or_else(|| extract_xml_attr(&xml, "uap:VisualElements", "DisplayName"))
                    .or_else(|| extract_xml_attr(&xml, "Identity", "Name"))
                    .filter(|s| !s.starts_with("ms-resource:"))
                    .unwrap_or_else(|| folder_name.clone());
                let publisher = extract_xml_elem_text(&xml, "PublisherDisplayName")
                    .or_else(|| extract_xml_attr(&xml, "Identity", "Publisher"));
                let exe_name = extract_xml_attr(&xml, "Application", "Executable");
                let product_id = looks_like_product_id(&folder_name).then_some(folder_name.clone());
                let disk_size_bytes = dir_size_bytes(&path, 5);
                let base_id = product_id.clone().unwrap_or_else(|| folder_name.clone());
                let id = if used_ids.insert(base_id.to_ascii_lowercase()) {
                    base_id
                } else {
                    let path_hash =
                        &krait_cloud::sha256_hex(path.to_string_lossy().as_bytes())[..8];
                    format!("{base_id}-{path_hash}")
                };
                found.push(GameEntry {
                    id,
                    title,
                    title_id: "00000000".to_owned(),
                    product_id,
                    publisher,
                    description: None,
                    install_dir: Some(path),
                    exe_name,
                    cover_path: None,
                    cover_url: None,
                    source: GameSource::Local,
                    status: GameStatus::Installed,
                    disk_size_bytes,
                    playtime_secs: 0,
                    last_played_epoch: None,
                    favorite: false,
                    achievements_unlocked: 0,
                    achievements_total: 0,
                    gamerscore: 0,
                    is_encrypted_msixvc: false,
                    devices: vec!["PC".to_owned()],
                    item_kind: ItemKind::Application,
                    package_kind: PackageKind::PcGdk,
                    support_status: SupportStatus::Supported,
                    support_reason: Some("Installed local AppxManifest.xml package.".to_owned()),
                    multiplayer_capable: false,
                });
            }
        }
    }

    found
}

pub fn discover_partial_archives(games_dir: &Path) -> Vec<(String, u64)> {
    let Ok(entries) = fs::read_dir(games_dir) else {
        return Vec::new();
    };
    let mut grouped = std::collections::BTreeMap::<String, u64>::new();
    for entry in entries.flatten() {
        let fname = entry.file_name().to_string_lossy().into_owned();
        if let Some(stem) = fname.strip_suffix(".msixvc.st") {
            let pkg = games_dir.join(format!("{stem}.msixvc"));
            let size = fs::metadata(&pkg).map(|m| m.len()).unwrap_or(0);
            let normalized = match stem.rsplit_once('_') {
                Some((base, suffix))
                    if !base.is_empty()
                        && !suffix.is_empty()
                        && suffix.bytes().all(|b| b.is_ascii_digit()) =>
                {
                    base
                }
                _ => stem,
            };
            let entry = grouped.entry(normalized.to_owned()).or_insert(0);
            *entry = entry.saturating_add(size);
        }
    }
    grouped.into_iter().collect()
}

fn norm_title(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn parse_hex_u32(s: &str) -> Option<u32> {
    let raw = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    if raw.is_empty() || raw.len() > 8 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(raw, 16).ok().filter(|&v| v != 0)
}

fn parse_dec_u32(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u32>().ok().filter(|&v| v != 0)
}

pub fn title_ids_match(a: &str, b: &str) -> bool {
    let ta = a.trim();
    let tb = b.trim();
    if ta.is_empty() || tb.is_empty() {
        return false;
    }
    let ha = parse_hex_u32(ta);
    let hb = parse_hex_u32(tb);
    let da = parse_dec_u32(ta);
    let db = parse_dec_u32(tb);
    if ha.is_none() && da.is_none() {
        return false;
    }
    if hb.is_none() && db.is_none() {
        return false;
    }
    if ta.eq_ignore_ascii_case(tb) {
        return true;
    }
    (ha.is_some() && ha == hb)
        || (ha.is_some() && ha == db)
        || (da.is_some() && da == hb)
        || (da.is_some() && da == db)
}

pub fn merge_libraries(
    local: Vec<GameEntry>,
    remote: Vec<GameEntry>,
    favorites: &HashSet<String>,
    playtime: &PlaytimeMap,
    running_id: Option<&str>,
) -> Vec<GameEntry> {
    let mut merged = local;

    for rem in remote {
        let rem_norm = norm_title(&rem.title);
        let match_idx = merged.iter().position(|loc| {
            let same_pid = rem.product_id.is_some() && loc.product_id == rem.product_id;
            let same_tid = title_ids_match(&loc.title_id, &rem.title_id);
            let same_title = !rem_norm.is_empty() && norm_title(&loc.title) == rem_norm;
            same_pid || same_tid || same_title
        });

        if let Some(idx) = match_idx {
            let loc = &mut merged[idx];
            if loc.product_id.is_none() {
                loc.product_id = rem.product_id;
            }
            if loc.publisher.is_none() {
                loc.publisher = rem.publisher;
            }
            if loc.description.is_none() {
                loc.description = rem.description;
            }
            if rem.cover_url.is_some() {
                loc.cover_url = rem.cover_url;
            }
            let rem_cover_valid = rem.cover_path.as_ref().is_some_and(|p| p.is_file());
            if rem_cover_valid || (loc.cover_path.is_none() && rem.cover_path.is_some()) {
                loc.cover_path = rem.cover_path;
            }
            if rem.achievements_total > loc.achievements_total {
                loc.achievements_total = rem.achievements_total;
                loc.achievements_unlocked = rem.achievements_unlocked;
                loc.gamerscore = rem.gamerscore;
            }
            if rem.source == GameSource::XboxAccount {
                loc.source = GameSource::XboxAccount;
            }
            if rem.item_kind == ItemKind::Application {
                loc.item_kind = ItemKind::Application;
            }
            loc.multiplayer_capable |= rem.multiplayer_capable;
            for dev in rem.devices {
                if !loc.devices.iter().any(|d| d.eq_ignore_ascii_case(&dev)) {
                    loc.devices.push(dev);
                }
            }
            if loc.is_installed()
                && matches!(
                    loc.package_kind,
                    PackageKind::ConsoleXvc | PackageKind::ConsoleXvd
                )
            {
                loc.support_status = SupportStatus::ConsoleReady;
            } else if loc.is_installed() {
                loc.support_status = SupportStatus::Supported;
            }
        } else {
            merged.push(rem);
        }
    }

    for entry in &mut merged {
        entry.favorite = favorites.contains(&entry.id)
            || favorites.contains(&entry.title_id)
            || entry
                .product_id
                .as_ref()
                .is_some_and(|p| favorites.contains(p));
        if let Some(rec) = playtime
            .get(&entry.id)
            .or_else(|| playtime.get(&entry.title_id))
        {
            entry.playtime_secs = rec.total_secs;
            entry.last_played_epoch = Some(rec.last_played_epoch);
        }
        if running_id.is_some_and(|rid| rid == entry.id) {
            entry.status = GameStatus::Running;
        } else if entry.install_dir.is_some() && entry.status == GameStatus::Running {
            entry.status = GameStatus::Installed;
        }
    }

    merged
}

pub fn filter_and_sort<'a>(
    entries: &'a [GameEntry],
    search: &str,
    filter: FilterMode,
    sort: SortMode,
) -> Vec<&'a GameEntry> {
    let query = search.trim().to_ascii_lowercase();
    let mut out: Vec<&'a GameEntry> = entries
        .iter()
        .filter(|e| match filter {
            FilterMode::All => true,
            FilterMode::Supported => matches!(
                e.support_status,
                SupportStatus::Supported | SupportStatus::ConsoleReady
            ),
            FilterMode::Installed => e.is_installed(),
            FilterMode::Owned => matches!(e.source, GameSource::XboxAccount) || e.is_installed(),
            FilterMode::Games => e.item_kind == ItemKind::Game,
            FilterMode::Apps => e.item_kind == ItemKind::Application,
            FilterMode::Console => e.is_console_package(),
            FilterMode::Favorites => e.favorite,
            FilterMode::Running => e.status == GameStatus::Running,
        })
        .filter(|e| {
            if query.is_empty() {
                return true;
            }
            e.title.to_ascii_lowercase().contains(&query)
                || e.title_id.to_ascii_lowercase().contains(&query)
                || e.product_id
                    .as_deref()
                    .is_some_and(|p| p.to_ascii_lowercase().contains(&query))
                || e.publisher
                    .as_deref()
                    .is_some_and(|p| p.to_ascii_lowercase().contains(&query))
        })
        .collect();

    match sort {
        SortMode::TitleAsc => {
            out.sort_by_key(|a| a.title.to_ascii_lowercase());
        }
        SortMode::RecentlyPlayed => {
            out.sort_by(|a, b| {
                b.last_played_epoch
                    .unwrap_or(0)
                    .cmp(&a.last_played_epoch.unwrap_or(0))
                    .then_with(|| {
                        a.title
                            .to_ascii_lowercase()
                            .cmp(&b.title.to_ascii_lowercase())
                    })
            });
        }
        SortMode::DiskSize => {
            out.sort_by(|a, b| {
                b.disk_size_bytes.cmp(&a.disk_size_bytes).then_with(|| {
                    a.title
                        .to_ascii_lowercase()
                        .cmp(&b.title.to_ascii_lowercase())
                })
            });
        }
    }

    out
}

pub fn build_home_recent_strip<'a>(
    games: &'a [GameEntry],
    running_id: Option<&str>,
    max_tiles: usize,
) -> Vec<&'a GameEntry> {
    if max_tiles == 0 {
        return Vec::new();
    }
    let mut out: Vec<&'a GameEntry> = games.iter().collect();
    out.sort_by(|a, b| {
        let a_run = running_id.is_some_and(|rid| rid == a.id) || a.status == GameStatus::Running;
        let b_run = running_id.is_some_and(|rid| rid == b.id) || b.status == GameStatus::Running;
        b_run
            .cmp(&a_run)
            .then_with(|| {
                b.last_played_epoch
                    .unwrap_or(0)
                    .cmp(&a.last_played_epoch.unwrap_or(0))
            })
            .then_with(|| b.is_installed().cmp(&a.is_installed()))
            .then_with(|| b.favorite.cmp(&a.favorite))
            .then_with(|| {
                a.title
                    .to_ascii_lowercase()
                    .cmp(&b.title.to_ascii_lowercase())
            })
    });
    out.truncate(max_tiles);
    out
}

pub fn total_library_gamerscore(games: &[GameEntry]) -> u32 {
    games
        .iter()
        .fold(0u32, |acc, g| acc.saturating_add(g.gamerscore))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::PlaytimeRecord;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn scans_local_dir_merges_remote_and_filters() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gui_lib_{nanos}"));
        let game_dir = root.join("9SAMPLE00001");
        fs::create_dir_all(&game_dir).unwrap();
        let manifest = r#"<?xml version="1.0" encoding="utf-8"?>
<Game configVersion="1">
  <Identity Name="Sample.Title" Publisher="CN=Sample" Version="1.0.0.0" />
  <TitleId>12345678</TitleId>
  <ShellVisuals DefaultDisplayName="SampleTitle" PublisherDisplayName="SamplePub" StoreLogo="StoreLogo.png" />
  <ExecutableList>
    <Executable Name="SampleGame.exe" TargetDeviceFamily="PC" />
  </ExecutableList>
</Game>"#;
        fs::write(game_dir.join("MicrosoftGame.config"), manifest).unwrap();
        fs::write(game_dir.join("SampleGame.exe"), b"MZ\x90\x00").unwrap();
        fs::write(game_dir.join("StoreLogo.png"), b"\x89PNG").unwrap();

        let local = scan_local_games(std::slice::from_ref(&root));
        assert_eq!(local.len(), 1);
        assert_eq!(local[0].title, "SampleTitle");
        assert_eq!(local[0].title_id, "12345678");
        assert_eq!(local[0].product_id.as_deref(), Some("9SAMPLE00001"));
        assert!(local[0].cover_path.is_some());
        assert!(local[0].is_installed());

        let remote = vec![
            GameEntry {
                id: "12345678".to_owned(),
                title: "SampleTitle".to_owned(),
                title_id: "12345678".to_owned(),
                product_id: Some("9SAMPLE00001".to_owned()),
                cover_url: Some("https://example.org/cover.png".to_owned()),
                source: GameSource::XboxAccount,
                status: GameStatus::NotInstalled,
                achievements_unlocked: 3,
                achievements_total: 10,
                gamerscore: 50,
                ..Default::default()
            },
            GameEntry {
                id: "9SAMPLE00002".to_owned(),
                title: "CloudOnlyTitle".to_owned(),
                title_id: "87654321".to_owned(),
                product_id: Some("9SAMPLE00002".to_owned()),
                source: GameSource::XboxAccount,
                status: GameStatus::NotInstalled,
                ..Default::default()
            },
        ];

        let mut favs = HashSet::new();
        favs.insert("9SAMPLE00001".to_owned());
        let mut pt = PlaytimeMap::new();
        pt.insert(
            "9SAMPLE00001".to_owned(),
            PlaytimeRecord {
                total_secs: 600,
                last_played_epoch: 99,
            },
        );

        let merged = merge_libraries(local, remote, &favs, &pt, Some("9SAMPLE00001"));
        assert_eq!(merged.len(), 2);

        let installed = filter_and_sort(&merged, "", FilterMode::Installed, SortMode::TitleAsc);
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].status, GameStatus::Running);
        assert_eq!(installed[0].achievements_unlocked, 3);
        assert_eq!(installed[0].playtime_secs, 600);
        assert!(installed[0].favorite);

        let searched = filter_and_sort(&merged, "cloudonly", FilterMode::All, SortMode::TitleAsc);
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].title, "CloudOnlyTitle");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn builds_home_recent_strip_and_sums_gamerscore() {
        let games = vec![
            GameEntry {
                id: "owned".to_owned(),
                title: "Alpha Owned".to_owned(),
                status: GameStatus::NotInstalled,
                gamerscore: 100,
                ..Default::default()
            },
            GameEntry {
                id: "fav".to_owned(),
                title: "Beta Fav".to_owned(),
                install_dir: Some(PathBuf::from("/tmp/beta")),
                status: GameStatus::Installed,
                favorite: true,
                gamerscore: 250,
                ..Default::default()
            },
            GameEntry {
                id: "recent".to_owned(),
                title: "Gamma Recent".to_owned(),
                install_dir: Some(PathBuf::from("/tmp/gamma")),
                status: GameStatus::Installed,
                last_played_epoch: Some(500),
                gamerscore: 50,
                ..Default::default()
            },
            GameEntry {
                id: "running".to_owned(),
                title: "Delta Running".to_owned(),
                install_dir: Some(PathBuf::from("/tmp/delta")),
                status: GameStatus::Running,
                last_played_epoch: Some(10),
                gamerscore: 75,
                ..Default::default()
            },
            GameEntry {
                id: "installed".to_owned(),
                title: "Epsilon Installed".to_owned(),
                install_dir: Some(PathBuf::from("/tmp/eps")),
                status: GameStatus::Installed,
                gamerscore: 25,
                ..Default::default()
            },
        ];

        let strip = build_home_recent_strip(&games, Some("running"), 4);
        let ids: Vec<&str> = strip.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["running", "recent", "fav", "installed"]);
        assert_eq!(total_library_gamerscore(&games), 500);
        assert!(build_home_recent_strip(&games, None, 0).is_empty());
    }

    #[test]
    fn hardening_cjk_merge_and_cover_abs_path_rejection() {
        let local = vec![GameEntry {
            id: "a".to_owned(),
            title: "星界冒险".to_owned(),
            title_id: "11111111".to_owned(),
            status: GameStatus::Installed,
            ..Default::default()
        }];
        let remote = vec![GameEntry {
            id: "b".to_owned(),
            title: "深海迷航".to_owned(),
            title_id: "22222222".to_owned(),
            status: GameStatus::NotInstalled,
            ..Default::default()
        }];
        let merged = merge_libraries(local, remote, &HashSet::new(), &PlaytimeMap::new(), None);
        assert_eq!(merged.len(), 2);

        let manifest = krait_inspect::manifest::GameManifest {
            identity: None,
            title_id: None,
            display_name: None,
            square_150_logo: Some("..\\secret.png".to_owned()),
            splash_screen_image: Some("/etc/hosts".to_owned()),
            store_id: None,
            msa_app_id: None,
            scid: None,
            executables: Vec::new(),
        };
        let dir = std::env::temp_dir().join(format!("krait_gui_cov_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        assert!(find_cover_image(&dir, &manifest, "").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn matches_decimal_and_hex_title_ids_and_disambiguates_local_dups() {
        assert!(title_ids_match("7900C3C7", "2030093255"));
        assert!(title_ids_match("2030093255", "0x7900c3c7"));
        assert!(!title_ids_match("00000000", "0"));
        assert!(!title_ids_match("0x0", "00000000"));
        assert!(!title_ids_match("", "12345678"));

        let local = vec![GameEntry {
            id: "local1".to_owned(),
            title: "Alpha Local".to_owned(),
            title_id: "7900C3C7".to_owned(),
            status: GameStatus::Installed,
            ..Default::default()
        }];
        let remote = vec![GameEntry {
            id: "rem1".to_owned(),
            title: "Different Name".to_owned(),
            title_id: "2030093255".to_owned(),
            publisher: Some("Pub".to_owned()),
            status: GameStatus::NotInstalled,
            ..Default::default()
        }];
        let merged = merge_libraries(local, remote, &HashSet::new(), &PlaytimeMap::new(), None);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].publisher.as_deref(), Some("Pub"));

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gui_dup_scan_{nanos}"));
        let d1 = root.join("copy_a");
        let d2 = root.join("copy_b");
        fs::create_dir_all(&d1).unwrap();
        fs::create_dir_all(&d2).unwrap();
        let xml = r#"<Game configVersion="1"><Identity Name="SamplePkg" Publisher="CN=Sample" Version="1.0.0.0"/><TitleId>1234ABCD</TitleId><ShellVisuals DefaultDisplayName="SampleTitle"/></Game>"#;
        fs::write(d1.join("MicrosoftGame.config"), xml).unwrap();
        fs::write(d2.join("MicrosoftGame.config"), xml).unwrap();
        let scanned = scan_local_games(std::slice::from_ref(&root));
        assert_eq!(scanned.len(), 2);
        assert_ne!(scanned[0].id, scanned[1].id);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn discover_partial_archives_groups_multipart_packages() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gui_partial_{nanos}"));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("9SAMPLE00001.msixvc"), vec![0u8; 100]).unwrap();
        fs::write(root.join("9SAMPLE00001.msixvc.st"), b"st").unwrap();
        fs::write(root.join("9SAMPLE00002_1.msixvc"), vec![0u8; 200]).unwrap();
        fs::write(root.join("9SAMPLE00002_1.msixvc.st"), b"st").unwrap();
        fs::write(root.join("9SAMPLE00002_2.msixvc"), vec![0u8; 300]).unwrap();
        fs::write(root.join("9SAMPLE00002_2.msixvc.st"), b"st").unwrap();

        let partials = discover_partial_archives(&root);
        assert_eq!(
            partials,
            vec![
                ("9SAMPLE00001".to_owned(), 100),
                ("9SAMPLE00002".to_owned(), 500),
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scans_appx_manifest_counts_ciks_and_filters_new_modes() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gui_appx_cik_{nanos}"));
        let app_dir = root.join("9SAMPLEAPP01");
        let keys_dir = root.join("keys");
        fs::create_dir_all(&app_dir).unwrap();
        fs::create_dir_all(&keys_dir).unwrap();
        fs::write(
            app_dir.join("AppxManifest.xml"),
            r#"<Package><Identity Name="Sample.App" Publisher="CN=Sample"/><Properties><DisplayName>SampleApp</DisplayName><PublisherDisplayName>SamplePub</PublisherDisplayName></Properties><Applications><Application Id="App" Executable="SampleApp.exe"/></Applications></Package>"#,
        )
        .unwrap();
        fs::write(keys_dir.join("a.cik"), vec![0u8; 48]).unwrap();
        fs::write(keys_dir.join("b.cik"), vec![1u8; 32]).unwrap();
        fs::write(keys_dir.join("bad.cik"), vec![2u8; 10]).unwrap();

        assert_eq!(count_cik_files(&keys_dir), 2);
        let local = scan_local_games(std::slice::from_ref(&root));
        assert_eq!(local.len(), 1);
        assert_eq!(local[0].title, "SampleApp");
        assert_eq!(local[0].item_kind, ItemKind::Application);
        assert_eq!(local[0].support_status, SupportStatus::Supported);
        assert_eq!(local[0].exe_name.as_deref(), Some("SampleApp.exe"));

        let entries = vec![
            local[0].clone(),
            GameEntry {
                id: "xvc1".to_owned(),
                title: "ConsoleReady".to_owned(),
                package_kind: PackageKind::ConsoleXvc,
                support_status: SupportStatus::ConsoleReady,
                status: GameStatus::Installed,
                install_dir: Some(root.join("xvc1")),
                ..Default::default()
            },
            GameEntry {
                id: "mob1".to_owned(),
                title: "MobileOnly".to_owned(),
                item_kind: ItemKind::Application,
                package_kind: PackageKind::Mobile,
                support_status: SupportStatus::NotSupported,
                ..Default::default()
            },
        ];
        assert_eq!(
            filter_and_sort(&entries, "", FilterMode::Supported, SortMode::TitleAsc).len(),
            2
        );
        assert_eq!(
            filter_and_sort(&entries, "", FilterMode::Apps, SortMode::TitleAsc).len(),
            2
        );
        assert_eq!(
            filter_and_sort(&entries, "", FilterMode::Games, SortMode::TitleAsc).len(),
            1
        );
        assert_eq!(
            filter_and_sort(&entries, "", FilterMode::Console, SortMode::TitleAsc).len(),
            1
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prefers_remote_store_cover_and_local_logo_over_splash() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gui_cover_prio_{nanos}"));
        let game_dir = root.join("9SAMPLE00009");
        let res_dir = game_dir.join("Resources");
        fs::create_dir_all(&res_dir).unwrap();
        let splash = res_dir.join("SplashScreen.png");
        let square480 = res_dir.join("Square480x480Logo.png");
        let remote_cover = root.join("remote_store_cover.jpg");
        fs::write(&splash, b"splash").unwrap();
        fs::write(&square480, b"logo480").unwrap();
        fs::write(&remote_cover, b"store").unwrap();

        let xml = r#"<Game configVersion="1"><Identity Name="Sample.Logo" Publisher="CN=Sample"/><TitleId>12345679</TitleId><ShellVisuals DefaultDisplayName="SampleLogoTitle" Square480x480Logo="Resources\Square480x480Logo.png" SplashScreenImage="Resources\SplashScreen.png"/></Game>"#;
        fs::write(game_dir.join("MicrosoftGame.config"), xml).unwrap();

        let local = scan_local_games(std::slice::from_ref(&root));
        assert_eq!(local.len(), 1);
        assert_eq!(local[0].cover_path.as_deref(), Some(square480.as_path()));

        let remote_with_file = vec![GameEntry {
            id: "9SAMPLE00009".to_owned(),
            title: "SampleLogoTitle".to_owned(),
            title_id: "12345679".to_owned(),
            product_id: Some("9SAMPLE00009".to_owned()),
            cover_url: Some("https://store-images.s-microsoft.com/image/sample".to_owned()),
            cover_path: Some(remote_cover.clone()),
            source: GameSource::XboxAccount,
            ..Default::default()
        }];
        let merged = merge_libraries(
            local.clone(),
            remote_with_file,
            &HashSet::new(),
            &PlaytimeMap::new(),
            None,
        );
        assert_eq!(
            merged[0].cover_path.as_deref(),
            Some(remote_cover.as_path())
        );
        assert_eq!(
            merged[0].cover_url.as_deref(),
            Some("https://store-images.s-microsoft.com/image/sample")
        );

        let remote_missing_file = vec![GameEntry {
            id: "9SAMPLE00009".to_owned(),
            title: "SampleLogoTitle".to_owned(),
            title_id: "12345679".to_owned(),
            product_id: Some("9SAMPLE00009".to_owned()),
            cover_path: Some(root.join("does_not_exist.jpg")),
            source: GameSource::XboxAccount,
            ..Default::default()
        }];
        let merged_fallback = merge_libraries(
            local,
            remote_missing_file,
            &HashSet::new(),
            &PlaytimeMap::new(),
            None,
        );
        assert_eq!(
            merged_fallback[0].cover_path.as_deref(),
            Some(square480.as_path())
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn has_extracted_game_files_filters_streaming_temp_artifacts() {
        let root = std::env::temp_dir().join(format!(
            "krait_gui_extracted_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        assert!(!has_extracted_game_files(&root));

        fs::create_dir_all(&root).unwrap();
        assert!(!has_extracted_game_files(&root));

        fs::write(root.join(".xodus-streaming-tmp.msixvc"), b"partial").unwrap();
        fs::write(root.join(".xodus-streaming.msixvc"), b"cache").unwrap();
        fs::write(root.join("pkg.msixvc.st"), b"state").unwrap();
        assert!(!has_extracted_game_files(&root));

        let sub = root.join("Content");
        fs::create_dir_all(&sub).unwrap();
        assert!(has_extracted_game_files(&root));

        let _ = fs::remove_dir_all(&sub);
        assert!(!has_extracted_game_files(&root));

        fs::write(root.join("MicrosoftGame.config"), b"<Game/>").unwrap();
        assert!(has_extracted_game_files(&root));

        let _ = fs::remove_dir_all(&root);
    }
}
