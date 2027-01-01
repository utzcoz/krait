// SPDX-License-Identifier: GPL-3.0-only

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GameSource {
    #[default]
    Local,
    XboxAccount,
    StoreCatalog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GameStatus {
    #[default]
    NotInstalled,
    Queued,
    Downloading,
    Extracting,
    Installed,
    Running,
}

impl GameStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotInstalled => "Not Installed",
            Self::Queued => "Queued",
            Self::Downloading => "Downloading",
            Self::Extracting => "Extracting",
            Self::Installed => "Installed",
            Self::Running => "Running",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ItemKind {
    #[default]
    Game,
    Application,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PackageKind {
    #[default]
    Unknown,
    PcGdk,
    ConsoleXvc,
    ConsoleXvd,
    Msixvc2,
    Mobile,
}

impl PackageKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::PcGdk => "PC GDK",
            Self::ConsoleXvc => "Retail Console .xvc",
            Self::ConsoleXvd => "Console .xvd",
            Self::Msixvc2 => "MSIXVC2",
            Self::Mobile => "Mobile",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SupportStatus {
    #[default]
    Supported,
    ConsoleReady,
    ConsoleNeedsKey,
    NotSupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RtaConnectionState {
    #[default]
    Offline,
    Connecting,
    Connected,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameEntry {
    pub id: String,
    pub title: String,
    pub title_id: String,
    pub product_id: Option<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub install_dir: Option<PathBuf>,
    pub exe_name: Option<String>,
    pub cover_path: Option<PathBuf>,
    pub cover_url: Option<String>,
    pub source: GameSource,
    pub status: GameStatus,
    pub disk_size_bytes: u64,
    pub playtime_secs: u64,
    pub last_played_epoch: Option<u64>,
    pub favorite: bool,
    pub achievements_unlocked: u32,
    pub achievements_total: u32,
    pub gamerscore: u32,
    pub is_encrypted_msixvc: bool,
    pub devices: Vec<String>,
    pub item_kind: ItemKind,
    pub package_kind: PackageKind,
    pub support_status: SupportStatus,
    pub support_reason: Option<String>,
    pub multiplayer_capable: bool,
}

impl GameEntry {
    pub fn is_installed(&self) -> bool {
        matches!(self.status, GameStatus::Installed | GameStatus::Running)
            && self.install_dir.is_some()
    }

    pub fn is_downloadable(&self) -> bool {
        self.support_status == SupportStatus::Supported
            && self
                .product_id
                .as_deref()
                .is_some_and(|p| !p.trim().is_empty())
    }

    pub fn is_console_package(&self) -> bool {
        matches!(
            self.package_kind,
            PackageKind::ConsoleXvc | PackageKind::ConsoleXvd | PackageKind::Msixvc2
        ) || matches!(
            self.support_status,
            SupportStatus::ConsoleReady | SupportStatus::ConsoleNeedsKey
        )
    }

    pub fn format_size(&self) -> String {
        format_bytes(self.disk_size_bytes)
    }

    pub fn format_playtime(&self) -> String {
        format_duration_secs(self.playtime_secs)
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if bytes == 0 {
        "—".to_owned()
    } else if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_duration_secs(secs: u64) -> String {
    if secs == 0 {
        return "Never played".to_owned();
    }
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    if hours > 0 {
        format!("{hours}h {mins}m")
    } else if mins > 0 {
        format!("{mins}m")
    } else {
        format!("{secs}s")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PerGameConfig {
    pub runtime: String,
    pub profile: String,
    pub overlay: String,
    pub offline: bool,
    pub cloud_sync: bool,
    pub cloud_remote: String,
    pub sync_conflict: String,
    pub override_bundled: bool,
    pub no_media_codec: bool,
    pub no_notifications: bool,
    pub nvapi: bool,
    pub auth_sign: bool,
    pub live_multiplayer: bool,
    pub target_override: String,
    pub cik_path: String,
    pub proton_dir: String,
    pub extra_args: String,
    pub env_vars: String,
}

impl Default for PerGameConfig {
    fn default() -> Self {
        Self {
            runtime: "proton".to_owned(),
            profile: "series-x".to_owned(),
            overlay: "auto".to_owned(),
            offline: true,
            cloud_sync: false,
            cloud_remote: String::new(),
            sync_conflict: "newest".to_owned(),
            override_bundled: false,
            no_media_codec: false,
            no_notifications: false,
            nvapi: false,
            auth_sign: false,
            live_multiplayer: false,
            target_override: "auto".to_owned(),
            cik_path: String::new(),
            proton_dir: String::new(),
            extra_args: String::new(),
            env_vars: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalSettings {
    pub games_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cik_dir: PathBuf,
    pub default_runtime: String,
    pub default_profile: String,
    pub default_target: String,
    pub default_nvapi: bool,
    pub enable_rta_multiplayer: bool,
    pub proton_dir: String,
    pub download_threads: u32,
    pub default_market: String,
    pub language: crate::i18n::Language,
    pub extra_scan_dirs: Vec<PathBuf>,
}

impl Default for GlobalSettings {
    fn default() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let xdg_data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        let xdg_config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 32) as u32)
            .unwrap_or(4);
        Self {
            games_dir: xdg_data.join("krait-games"),
            data_dir: xdg_data.join("krait"),
            cik_dir: xdg_config.join("krait-gui/keys"),
            default_runtime: "proton".to_owned(),
            default_profile: "series-x".to_owned(),
            default_target: "auto".to_owned(),
            default_nvapi: false,
            enable_rta_multiplayer: true,
            proton_dir: String::new(),
            download_threads: threads,
            default_market: "US".to_owned(),
            language: crate::i18n::Language::Auto,
            extra_scan_dirs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AccountState {
    pub signed_in: bool,
    pub gamertag: String,
    pub modern_gamertag: String,
    pub unique_modern_gamertag: String,
    pub gamerpic_path: Option<PathBuf>,
    pub xuid: u64,
    pub token_expires_epoch: Option<u64>,
    pub xodus_available: bool,
    pub xodus_has_xsts: bool,
    pub xodus_path: Option<PathBuf>,
    pub building_xodus: bool,
    pub last_error: Option<String>,
    pub token_expired: bool,
    pub syncing: bool,
    #[serde(skip)]
    pub social_summary: Option<krait_cloud::XboxSocialSummary>,
    #[serde(skip)]
    pub presence: Option<krait_cloud::XboxPresenceRecord>,
    #[serde(skip)]
    pub friends: Vec<krait_cloud::XboxFriendEntry>,
    #[serde(skip)]
    pub loading_social: bool,
    #[serde(skip)]
    pub rta_state: RtaConnectionState,
    #[serde(skip)]
    pub pending_invites: Vec<krait_cloud::XboxMultiplayerInvite>,
    #[serde(skip)]
    pub active_session: Option<krait_cloud::XboxActiveSession>,
    #[serde(skip)]
    pub joinable_handles: Vec<krait_cloud::XboxMultiplayerHandle>,
}

#[derive(Debug, Clone, Default)]
pub struct LocalSaveSummary {
    pub file_count: usize,
    pub total_bytes: u64,
    pub last_sync_epoch: Option<u64>,
    pub remote_id: Option<String>,
    pub synced_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadState {
    Queued,
    Resolving,
    Downloading,
    Extracting,
    Paused,
    Completed,
    Failed,
}

impl DownloadState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Resolving => "Resolving URL",
            Self::Downloading => "Downloading",
            Self::Extracting => "Extracting",
            Self::Paused => "Paused",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Resolving | Self::Downloading | Self::Extracting
        )
    }
}

#[derive(Debug, Clone)]
pub struct DownloadJob {
    pub id: String,
    pub product_id: String,
    pub title: String,
    pub market: String,
    pub dest_dir: PathBuf,
    pub threads: u32,
    pub state: DownloadState,
    pub percent: f32,
    pub speed_text: String,
    pub eta_text: String,
    pub pid: Option<u32>,
    pub active_run_id: u64,
    pub logs: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedDownloadJob {
    pub id: String,
    pub product_id: String,
    pub title: String,
    pub market: String,
    pub dest_dir: PathBuf,
    pub threads: u32,
    pub state: DownloadState,
    pub percent: f32,
    pub eta_text: String,
    pub error: Option<String>,
    pub updated_epoch: u64,
}

impl Default for PersistedDownloadJob {
    fn default() -> Self {
        Self {
            id: String::new(),
            product_id: String::new(),
            title: String::new(),
            market: "US".to_owned(),
            dest_dir: PathBuf::new(),
            threads: 4,
            state: DownloadState::Paused,
            percent: 0.0,
            eta_text: String::new(),
            error: None,
            updated_epoch: 0,
        }
    }
}

impl PersistedDownloadJob {
    pub fn from_job(job: &DownloadJob, updated_epoch: u64) -> Self {
        Self {
            id: job.id.clone(),
            product_id: job.product_id.clone(),
            title: job.title.clone(),
            market: job.market.clone(),
            dest_dir: job.dest_dir.clone(),
            threads: job.threads,
            state: job.state,
            percent: job.percent,
            eta_text: job.eta_text.clone(),
            error: job.error.clone(),
            updated_epoch,
        }
    }

    pub fn into_download_job(self) -> DownloadJob {
        let state = if self.state.is_active() {
            DownloadState::Paused
        } else {
            self.state
        };
        let note = match state {
            DownloadState::Paused if self.state.is_active() => {
                "Restored after restart; resume to continue from .msixvc.st.".to_owned()
            }
            DownloadState::Paused => "Paused (preserved in downloads.json).".to_owned(),
            DownloadState::Completed => format!("Installed at {}", self.dest_dir.display()),
            DownloadState::Failed => "Previous download failed; retry when ready.".to_owned(),
            _ => String::new(),
        };
        DownloadJob {
            id: self.id,
            product_id: self.product_id,
            title: self.title,
            market: self.market,
            dest_dir: self.dest_dir,
            threads: self.threads.clamp(1, 32),
            state,
            percent: self.percent.clamp(0.0, 100.0),
            speed_text: String::new(),
            eta_text: self.eta_text,
            pid: None,
            active_run_id: 0,
            logs: if note.is_empty() {
                Vec::new()
            } else {
                vec![note]
            },
            error: self.error,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Home,
    Library,
    Store,
    Downloads,
    Accounts,
    Settings,
    Logs,
}

impl NavTab {
    pub const fn all() -> [Self; 7] {
        [
            Self::Home,
            Self::Library,
            Self::Store,
            Self::Downloads,
            Self::Accounts,
            Self::Settings,
            Self::Logs,
        ]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Library => "My Games & Apps",
            Self::Store => "Store",
            Self::Downloads => "Queue",
            Self::Accounts => "Profile",
            Self::Settings => "Settings",
            Self::Logs => "Logs",
        }
    }

    pub fn next(self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|&t| t == self).unwrap_or(0);
        all[(idx + 1) % all.len()]
    }

    pub fn prev(self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|&t| t == self).unwrap_or(0);
        all[(idx + all.len() - 1) % all.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideTab {
    Home,
    People,
    Achievements,
    Queue,
    System,
}

impl GuideTab {
    pub const fn all() -> [Self; 5] {
        [
            Self::Home,
            Self::People,
            Self::Achievements,
            Self::Queue,
            Self::System,
        ]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::People => "People",
            Self::Achievements => "Achievements",
            Self::Queue => "Queue",
            Self::System => "System",
        }
    }

    pub fn next(self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|&t| t == self).unwrap_or(0);
        all[(idx + 1) % all.len()]
    }

    pub fn prev(self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|&t| t == self).unwrap_or(0);
        all[(idx + all.len() - 1) % all.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailTab {
    Overview,
    Settings,
    Saves,
    Achievements,
    Audit,
    Logs,
}

impl DetailTab {
    pub const fn all() -> [Self; 6] {
        [
            Self::Overview,
            Self::Settings,
            Self::Saves,
            Self::Achievements,
            Self::Audit,
            Self::Logs,
        ]
    }

    pub fn next(self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|&t| t == self).unwrap_or(0);
        all[(idx + 1) % all.len()]
    }

    pub fn prev(self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|&t| t == self).unwrap_or(0);
        all[(idx + all.len() - 1) % all.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    All,
    Supported,
    Installed,
    Owned,
    Games,
    Apps,
    Console,
    Favorites,
    Running,
}

impl FilterMode {
    pub const fn all() -> [Self; 9] {
        [
            Self::All,
            Self::Supported,
            Self::Installed,
            Self::Owned,
            Self::Games,
            Self::Apps,
            Self::Console,
            Self::Favorites,
            Self::Running,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Supported => "Supported",
            Self::Installed => "Installed",
            Self::Owned => "Owned",
            Self::Games => "Games",
            Self::Apps => "Apps",
            Self::Console => "Console",
            Self::Favorites => "Favorites",
            Self::Running => "Running",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Supported,
            Self::Supported => Self::Installed,
            Self::Installed => Self::Owned,
            Self::Owned => Self::Games,
            Self::Games => Self::Apps,
            Self::Apps => Self::Console,
            Self::Console => Self::Favorites,
            Self::Favorites => Self::Running,
            Self::Running => Self::All,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    TitleAsc,
    RecentlyPlayed,
    DiskSize,
}

impl SortMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::TitleAsc => "Title A–Z",
            Self::RecentlyPlayed => "Recent",
            Self::DiskSize => "Size",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::TitleAsc => Self::RecentlyPlayed,
            Self::RecentlyPlayed => Self::DiskSize,
            Self::DiskSize => Self::TitleAsc,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Grid,
    List,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PlaytimeRecord {
    pub total_secs: u64,
    pub last_played_epoch: u64,
}

pub type PlaytimeMap = HashMap<String, PlaytimeRecord>;

#[derive(Debug, Clone)]
pub struct CheckpointInfo {
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct SaveBackupEntry {
    pub kind: String,
    pub name: String,
    pub path: PathBuf,
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct AchievementView {
    pub id: String,
    pub name: String,
    pub description: String,
    pub unlocked: bool,
    pub gamerscore: u32,
    pub progress_pct: u32,
    pub icon_url: Option<String>,
    pub icon_path: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_tab_cycles_forward_and_backward() {
        assert_eq!(NavTab::Home.prev(), NavTab::Logs);
        assert_eq!(NavTab::Logs.next(), NavTab::Home);
        let mut cur = NavTab::Home;
        for expected in [
            NavTab::Library,
            NavTab::Store,
            NavTab::Downloads,
            NavTab::Accounts,
            NavTab::Settings,
            NavTab::Logs,
            NavTab::Home,
        ] {
            cur = cur.next();
            assert_eq!(cur, expected);
        }
    }

    #[test]
    fn guide_tab_cycles_forward_and_backward() {
        assert_eq!(GuideTab::Home.prev(), GuideTab::System);
        assert_eq!(GuideTab::System.next(), GuideTab::Home);
        let mut cur = GuideTab::Home;
        for expected in [
            GuideTab::People,
            GuideTab::Achievements,
            GuideTab::Queue,
            GuideTab::System,
            GuideTab::Home,
        ] {
            cur = cur.next();
            assert_eq!(cur, expected);
        }
    }

    #[test]
    fn detail_tab_and_filter_mode_cycle() {
        assert_eq!(DetailTab::Overview.prev(), DetailTab::Logs);
        assert_eq!(DetailTab::Logs.next(), DetailTab::Overview);
        assert_eq!(FilterMode::All.next(), FilterMode::Supported);
        assert_eq!(FilterMode::Supported.next(), FilterMode::Installed);
        assert_eq!(FilterMode::Games.next(), FilterMode::Apps);
        assert_eq!(FilterMode::Apps.next(), FilterMode::Console);
        assert_eq!(FilterMode::Running.next(), FilterMode::All);
    }
}
