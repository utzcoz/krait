// SPDX-License-Identifier: GPL-3.0-only

use crate::models::{
    DownloadJob, GameEntry, GlobalSettings, PerGameConfig, PersistedDownloadJob, PlaytimeMap,
};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct GuiPaths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub covers_dir: PathBuf,
}

impl GuiPaths {
    pub fn from_env() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let config_base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        let cache_base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".cache"));
        let config_dir = config_base.join("krait-gui");
        let cache_dir = cache_base.join("krait-gui");
        let covers_dir = cache_dir.join("covers");
        Self {
            config_dir,
            cache_dir,
            covers_dir,
        }
    }

    pub fn from_root(root: &Path) -> Self {
        Self {
            config_dir: root.join("config"),
            cache_dir: root.join("cache"),
            covers_dir: root.join("cache").join("covers"),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    pub fn favorites_file(&self) -> PathBuf {
        self.config_dir.join("favorites.json")
    }

    pub fn playtime_file(&self) -> PathBuf {
        self.config_dir.join("playtime.json")
    }

    pub fn downloads_file(&self) -> PathBuf {
        self.config_dir.join("downloads.json")
    }

    pub fn library_cache_file(&self) -> PathBuf {
        self.cache_dir.join("library_cache.json")
    }

    pub fn achievement_icons_dir(&self) -> PathBuf {
        self.cache_dir.join("achievements")
    }

    pub fn game_config_file(&self, game_id: &str) -> PathBuf {
        let safe: String = game_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let name = if safe.is_empty() || safe.len() != game_id.len() {
            let hash = &krait_cloud::sha256_hex(game_id.as_bytes())[..8];
            if safe.is_empty() {
                format!("default_{hash}")
            } else {
                format!("{safe}_{hash}")
            }
        } else {
            safe
        };
        self.config_dir.join("games").join(format!("{name}.json"))
    }
}

fn write_json_file<T: serde::Serialize>(path: &Path, val: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    krait_cloud::atomic_write(path, json.as_bytes())
        .map_err(|e| format!("failed to write {}: {e}", path.display()))
}

fn read_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = fs::read_to_string(path).ok()?;
    match serde_json::from_str(&raw) {
        Ok(val) => Some(val),
        Err(e) => {
            eprintln!(
                "krait-gui: warning: ignoring invalid JSON in {}: {e}",
                path.display()
            );
            None
        }
    }
}

pub fn load_settings(paths: &GuiPaths) -> GlobalSettings {
    read_json_file(&paths.settings_file()).unwrap_or_default()
}

pub fn save_settings(paths: &GuiPaths, settings: &GlobalSettings) -> Result<(), String> {
    write_json_file(&paths.settings_file(), settings)
}

pub fn load_game_config(
    paths: &GuiPaths,
    game_id: &str,
    globals: &GlobalSettings,
) -> PerGameConfig {
    load_game_config_for_session(paths, game_id, globals, false)
}

pub fn load_game_config_for_session(
    paths: &GuiPaths,
    game_id: &str,
    globals: &GlobalSettings,
    signed_in: bool,
) -> PerGameConfig {
    read_json_file(&paths.game_config_file(game_id)).unwrap_or_else(|| PerGameConfig {
        runtime: globals.default_runtime.clone(),
        profile: globals.default_profile.clone(),
        proton_dir: globals.proton_dir.clone(),
        offline: !signed_in,
        cloud_sync: signed_in,
        nvapi: globals.default_nvapi,
        live_multiplayer: signed_in && globals.enable_rta_multiplayer,
        auth_sign: signed_in && globals.enable_rta_multiplayer,
        target_override: globals.default_target.clone(),
        ..Default::default()
    })
}

pub fn save_game_config(
    paths: &GuiPaths,
    game_id: &str,
    cfg: &PerGameConfig,
) -> Result<(), String> {
    write_json_file(&paths.game_config_file(game_id), cfg)
}

pub fn load_favorites(paths: &GuiPaths) -> HashSet<String> {
    read_json_file::<Vec<String>>(&paths.favorites_file())
        .unwrap_or_default()
        .into_iter()
        .collect()
}

pub fn save_favorites(paths: &GuiPaths, favs: &HashSet<String>) -> Result<(), String> {
    let mut list: Vec<String> = favs.iter().cloned().collect();
    list.sort();
    write_json_file(&paths.favorites_file(), &list)
}

pub fn load_playtime(paths: &GuiPaths) -> PlaytimeMap {
    read_json_file(&paths.playtime_file()).unwrap_or_default()
}

pub fn save_playtime(paths: &GuiPaths, map: &PlaytimeMap) -> Result<(), String> {
    write_json_file(&paths.playtime_file(), map)
}

pub fn load_library_cache(paths: &GuiPaths) -> Vec<GameEntry> {
    read_json_file(&paths.library_cache_file()).unwrap_or_default()
}

pub fn save_library_cache(paths: &GuiPaths, entries: &[GameEntry]) -> Result<(), String> {
    write_json_file(&paths.library_cache_file(), &entries)
}

pub fn load_downloads(paths: &GuiPaths) -> Vec<DownloadJob> {
    read_json_file::<Vec<PersistedDownloadJob>>(&paths.downloads_file())
        .unwrap_or_default()
        .into_iter()
        .map(PersistedDownloadJob::into_download_job)
        .collect()
}

pub fn save_downloads(paths: &GuiPaths, jobs: &[DownloadJob]) -> Result<(), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let persisted: Vec<PersistedDownloadJob> = jobs
        .iter()
        .map(|j| PersistedDownloadJob::from_job(j, now))
        .collect();
    write_json_file(&paths.downloads_file(), &persisted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{GameSource, GameStatus, PlaytimeRecord};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_paths(tag: &str) -> GuiPaths {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_gui_store_{tag}_{nanos}"));
        GuiPaths::from_root(&root)
    }

    #[test]
    fn roundtrips_settings_favorites_playtime_and_game_cfg() {
        let paths = tmp_paths("rt");
        let globals = GlobalSettings {
            games_dir: PathBuf::from("/tmp/sample-games"),
            data_dir: PathBuf::from("/tmp/sample-data"),
            cik_dir: PathBuf::from("/tmp/sample-keys"),
            default_runtime: "proton".to_owned(),
            default_profile: "series-s".to_owned(),
            default_target: "pc".to_owned(),
            default_nvapi: true,
            enable_rta_multiplayer: true,
            proton_dir: String::new(),
            download_threads: 8,
            default_market: "US".to_owned(),
            language: crate::i18n::Language::ZhTw,
            extra_scan_dirs: vec![],
        };
        save_settings(&paths, &globals).unwrap();
        let loaded = load_settings(&paths);
        assert_eq!(loaded.download_threads, 8);
        assert_eq!(loaded.default_profile, "series-s");
        assert_eq!(loaded.default_target, "pc");
        assert!(loaded.default_nvapi);
        assert_eq!(loaded.language, crate::i18n::Language::ZhTw);

        let unsaved_signed_in = load_game_config_for_session(&paths, "unsaved1", &globals, true);
        assert!(!unsaved_signed_in.offline);
        assert!(unsaved_signed_in.cloud_sync);
        assert!(unsaved_signed_in.nvapi);
        assert!(unsaved_signed_in.auth_sign);
        assert!(unsaved_signed_in.live_multiplayer);
        assert_eq!(unsaved_signed_in.target_override, "pc");

        let unsaved_signed_out = load_game_config_for_session(&paths, "unsaved2", &globals, false);
        assert!(unsaved_signed_out.offline);
        assert!(!unsaved_signed_out.cloud_sync);
        assert!(unsaved_signed_out.nvapi);
        assert!(!unsaved_signed_out.live_multiplayer);

        let mut favs = HashSet::new();
        favs.insert("12345678".to_owned());
        save_favorites(&paths, &favs).unwrap();
        assert!(load_favorites(&paths).contains("12345678"));

        let mut pt = PlaytimeMap::new();
        pt.insert(
            "12345678".to_owned(),
            PlaytimeRecord {
                total_secs: 3665,
                last_played_epoch: 1700000000,
            },
        );
        save_playtime(&paths, &pt).unwrap();
        assert_eq!(load_playtime(&paths)["12345678"].total_secs, 3665);

        let gcfg = PerGameConfig {
            offline: false,
            cloud_sync: true,
            nvapi: true,
            auth_sign: true,
            ..Default::default()
        };
        save_game_config(&paths, "12345678", &gcfg).unwrap();
        let loaded_g = load_game_config(&paths, "12345678", &globals);
        assert!(!loaded_g.offline);
        assert!(loaded_g.cloud_sync);
        assert!(loaded_g.nvapi);
        assert!(loaded_g.auth_sign);
        let loaded_explicit = load_game_config_for_session(&paths, "12345678", &globals, false);
        assert!(!loaded_explicit.offline);

        let sample = vec![GameEntry {
            id: "12345678".to_owned(),
            title: "SampleTitle".to_owned(),
            title_id: "12345678".to_owned(),
            product_id: Some("9SAMPLE00001".to_owned()),
            source: GameSource::XboxAccount,
            status: GameStatus::NotInstalled,
            ..Default::default()
        }];
        save_library_cache(&paths, &sample).unwrap();
        let cached = load_library_cache(&paths);
        assert_eq!(cached.len(), 1);
        assert_eq!(cached[0].title, "SampleTitle");

        let _ = fs::remove_dir_all(paths.config_dir.parent().unwrap());
    }

    #[test]
    fn relative_xdg_env_vars_are_ignored() {
        static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        struct EnvGuard {
            prev_cfg: Option<std::ffi::OsString>,
            prev_cache: Option<std::ffi::OsString>,
        }
        impl Drop for EnvGuard {
            fn drop(&mut self) {
                match self.prev_cfg.take() {
                    Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
                    None => std::env::remove_var("XDG_CONFIG_HOME"),
                }
                match self.prev_cache.take() {
                    Some(v) => std::env::set_var("XDG_CACHE_HOME", v),
                    None => std::env::remove_var("XDG_CACHE_HOME"),
                }
            }
        }
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _guard = EnvGuard {
            prev_cfg: std::env::var_os("XDG_CONFIG_HOME"),
            prev_cache: std::env::var_os("XDG_CACHE_HOME"),
        };
        std::env::set_var("XDG_CONFIG_HOME", "relative/cfg");
        std::env::set_var("XDG_CACHE_HOME", "");
        let paths = GuiPaths::from_env();
        assert!(paths.config_dir.ends_with(".config/krait-gui"));
        assert!(paths.cache_dir.ends_with(".cache/krait-gui"));
    }

    #[test]
    fn game_config_file_avoids_sanitization_collisions() {
        let paths = GuiPaths::from_root(Path::new("/tmp/krait_cfg_test"));
        assert_eq!(
            paths.game_config_file("12345678"),
            PathBuf::from("/tmp/krait_cfg_test/config/games/12345678.json")
        );
        let a = paths.game_config_file("a/b");
        let b = paths.game_config_file("a_b");
        let c = paths.game_config_file("ab");
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(b, c);
        let u1 = paths.game_config_file("游戏一");
        let u2 = paths.game_config_file("游戏二");
        assert_ne!(u1, u2);
    }

    #[test]
    fn roundtrips_downloads_and_pauses_active_jobs_on_restore() {
        let paths = tmp_paths("dl");
        let jobs = vec![
            DownloadJob {
                id: "job-1".to_owned(),
                product_id: "9SAMPLE00001".to_owned(),
                title: "ActiveGame".to_owned(),
                market: "US".to_owned(),
                dest_dir: PathBuf::from("/tmp/dl/9SAMPLE00001"),
                threads: 8,
                state: crate::models::DownloadState::Downloading,
                percent: 42.5,
                speed_text: "20 MB/s".to_owned(),
                eta_text: "ETA 01:00".to_owned(),
                pid: Some(12345),
                active_run_id: 9,
                logs: vec!["in progress".to_owned()],
                error: None,
            },
            DownloadJob {
                id: "job-2".to_owned(),
                product_id: "9SAMPLE00002".to_owned(),
                title: "DoneGame".to_owned(),
                market: "US".to_owned(),
                dest_dir: PathBuf::from("/tmp/dl/9SAMPLE00002"),
                threads: 8,
                state: crate::models::DownloadState::Completed,
                percent: 100.0,
                speed_text: String::new(),
                eta_text: "Done".to_owned(),
                pid: None,
                active_run_id: 0,
                logs: Vec::new(),
                error: None,
            },
        ];
        save_downloads(&paths, &jobs).unwrap();
        let loaded = load_downloads(&paths);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].state, crate::models::DownloadState::Paused);
        assert_eq!(loaded[0].percent, 42.5);
        assert!(loaded[0].pid.is_none());
        assert_eq!(loaded[1].state, crate::models::DownloadState::Completed);
        let _ = fs::remove_dir_all(paths.config_dir.parent().unwrap());
    }
}
