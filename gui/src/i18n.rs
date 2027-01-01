// SPDX-License-Identifier: GPL-3.0-only

use crate::models::{
    DetailTab, DownloadState, FilterMode, GameStatus, GuideTab, ItemKind, NavTab, SortMode,
    SupportStatus,
};
use serde::{Deserialize, Serialize};
use std::env;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "zh-TW")]
    ZhTw,
}

impl Language {
    pub const fn all() -> [Self; 4] {
        [Self::Auto, Self::En, Self::ZhCn, Self::ZhTw]
    }

    pub const fn label(self, t: &Strings) -> &'static str {
        match self {
            Self::Auto => t.lang_auto,
            Self::En => "English",
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedLanguage {
    En,
    ZhCn,
    ZhTw,
}

impl ResolvedLanguage {
    pub fn from_locale_str(raw: &str) -> Self {
        let norm = raw.trim().to_ascii_lowercase().replace('-', "_");
        if norm.is_empty() || norm == "auto" {
            return Self::En;
        }
        if norm.starts_with("zh") {
            let traditional = norm.contains("_tw")
                || norm.contains("_hk")
                || norm.contains("_mo")
                || norm.contains("_hant")
                || norm.contains("hant");
            if traditional {
                Self::ZhTw
            } else {
                Self::ZhCn
            }
        } else {
            Self::En
        }
    }

    fn from_env_override() -> Option<Self> {
        let raw = env::var("KRAIT_GUI_LANG").ok()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
            None
        } else {
            Some(Self::from_locale_str(trimmed))
        }
    }

    fn from_system_locale() -> Self {
        for var in ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"] {
            let Ok(val) = env::var(var) else {
                continue;
            };
            let first = val.split(':').next().unwrap_or("").trim();
            if !first.is_empty() && first != "C" && !first.eq_ignore_ascii_case("POSIX") {
                return Self::from_locale_str(first);
            }
        }
        Self::En
    }

    pub fn resolve(pref: Language) -> Self {
        if let Some(forced) = Self::from_env_override() {
            return forced;
        }
        match pref {
            Language::Auto => Self::from_system_locale(),
            Language::En => Self::En,
            Language::ZhCn => Self::ZhCn,
            Language::ZhTw => Self::ZhTw,
        }
    }

    pub const fn bcp47(self) -> &'static str {
        match self {
            Self::En => "en-US",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
        }
    }

    pub const fn display_catalog_languages(self) -> &'static str {
        match self {
            Self::En => "en-US",
            Self::ZhCn => "zh-CN,en-US",
            Self::ZhTw => "zh-TW,en-US",
        }
    }

    pub const fn strings(self) -> &'static Strings {
        match self {
            Self::En => &EN,
            Self::ZhCn => &ZH_CN,
            Self::ZhTw => &ZH_TW,
        }
    }

    pub fn format_playtime(self, secs: u64) -> String {
        let t = self.strings();
        if secs == 0 {
            return t.never_played.to_owned();
        }
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        match self {
            Self::En => {
                if hours > 0 {
                    format!("{hours}h {mins}m")
                } else if mins > 0 {
                    format!("{mins}m")
                } else {
                    format!("{secs}s")
                }
            }
            Self::ZhCn => {
                if hours > 0 {
                    format!("{hours}小时 {mins}分钟")
                } else if mins > 0 {
                    format!("{mins}分钟")
                } else {
                    format!("{secs}秒")
                }
            }
            Self::ZhTw => {
                if hours > 0 {
                    format!("{hours}小時 {mins}分鐘")
                } else if mins > 0 {
                    format!("{mins}分鐘")
                } else {
                    format!("{secs}秒")
                }
            }
        }
    }
}

pub struct Strings {
    pub window_title: &'static str,
    pub lang_auto: &'static str,
    pub lang_label: &'static str,

    // Navigation & top console bar
    pub guide: &'static str,
    pub nav_home: &'static str,
    pub nav_games: &'static str,
    pub nav_store: &'static str,
    pub nav_queue: &'static str,
    pub nav_profile: &'static str,
    pub nav_settings: &'static str,
    pub nav_logs: &'static str,
    pub search: &'static str,
    pub online: &'static str,
    pub offline: &'static str,
    pub stop: &'static str,
    pub playing: &'static str,
    pub dismiss: &'static str,
    pub close: &'static str,
    pub back: &'static str,

    // Hardware profiles
    pub profile_series_x: &'static str,
    pub profile_series_s: &'static str,
    pub profile_pc_gdk: &'static str,
    pub profile_console: &'static str,

    // Status labels
    pub status_not_installed: &'static str,
    pub status_queued: &'static str,
    pub status_downloading: &'static str,
    pub status_extracting: &'static str,
    pub status_installed: &'static str,
    pub status_running: &'static str,
    pub status_ready_to_play: &'static str,
    pub status_owned_cloud: &'static str,

    // Download states
    pub dl_queued: &'static str,
    pub dl_resolving: &'static str,
    pub dl_downloading: &'static str,
    pub dl_extracting: &'static str,
    pub dl_paused: &'static str,
    pub dl_completed: &'static str,
    pub dl_failed: &'static str,

    // Filters & sort
    pub filter_all: &'static str,
    pub filter_supported: &'static str,
    pub filter_installed: &'static str,
    pub filter_owned: &'static str,
    pub filter_games: &'static str,
    pub filter_apps: &'static str,
    pub filter_console: &'static str,
    pub filter_favorites: &'static str,
    pub filter_running: &'static str,

    // Support classification & item kinds
    pub support_supported: &'static str,
    pub support_console_ready: &'static str,
    pub support_console_needs_cik: &'static str,
    pub support_not_supported: &'static str,
    pub kind_game: &'static str,
    pub kind_app: &'static str,

    // Retail console packages & live multiplayer
    pub view_queue: &'static str,
    pub add_cik: &'static str,
    pub import_console_pkg: &'static str,
    pub inspect_pkg: &'static str,
    pub extract_add: &'static str,
    pub cik_key_dir: &'static str,
    pub cik_keys_loaded: &'static str,
    pub reload_keys: &'static str,
    pub smart_delivery_target: &'static str,
    pub cik_key_path: &'static str,
    pub console_clean_room_note: &'static str,
    pub retail_console_packages: &'static str,
    pub live_multiplayer: &'static str,
    pub live_multiplayer_desc: &'static str,
    pub rta_connected: &'static str,
    pub rta_offline: &'static str,
    pub incoming_invites: &'static str,
    pub active_session_mp: &'static str,
    pub accept_and_launch: &'static str,
    pub decline: &'static str,
    pub join_word: &'static str,
    pub invite_word: &'static str,
    pub leave_session: &'static str,
    pub invite_sent: &'static str,
    pub invites_word: &'static str,
    pub persisted_downloads_note: &'static str,
    pub tab_store_folder: &'static str,
    pub tab_console_xvc: &'static str,
    pub ph_pkg_path: &'static str,
    pub ph_cik_path: &'static str,
    pub sort_prefix: &'static str,
    pub sort_title_asc: &'static str,
    pub sort_recent: &'static str,
    pub sort_size: &'static str,
    pub view_grid: &'static str,
    pub view_list: &'static str,

    // Home dashboard
    pub play_icon: &'static str,
    pub play: &'static str,
    pub play_game: &'static str,
    pub stop_game: &'static str,
    pub install_game: &'static str,
    pub download: &'static str,
    pub game_card: &'static str,
    pub saves_and_cloud: &'static str,
    pub pin: &'static str,
    pub pinned: &'static str,
    pub welcome_title: &'static str,
    pub welcome_subtitle: &'static str,
    pub add_game: &'static str,
    pub open_profile: &'static str,
    pub recently_played: &'static str,
    pub installed_word: &'static str,
    pub total_word: &'static str,
    pub ready_word: &'static str,
    pub my_games_and_apps: &'static str,
    pub installing: &'static str,
    pub open_queue: &'static str,
    pub pinned_favorites: &'static str,
    pub hub_store_title: &'static str,
    pub hub_store_sub: &'static str,
    pub hub_people_title: &'static str,
    pub hub_settings_title: &'static str,
    pub friends_word: &'static str,
    pub active_word: &'static str,
    pub queued_word: &'static str,
    pub never_played: &'static str,

    // Guide overlay
    pub guide_tab_home: &'static str,
    pub guide_tab_people: &'static str,
    pub guide_tab_achievements: &'static str,
    pub guide_tab_queue: &'static str,
    pub guide_tab_system: &'static str,
    pub quick_launch: &'static str,
    pub active_session: &'static str,
    pub refresh: &'static str,
    pub refreshing: &'static str,
    pub total_gamerscore: &'static str,
    pub no_achievements_cached: &'static str,
    pub open_full_queue: &'static str,
    pub no_downloads: &'static str,
    pub console_hw_profile: &'static str,
    pub runtime_logs: &'static str,

    // Bottom hint bar
    pub hint_play_select: &'static str,
    pub hint_select: &'static str,
    pub hint_tabs: &'static str,
    pub hint_back: &'static str,

    // Library view
    pub add_game_modal_title: &'static str,
    pub download_id: &'static str,
    pub add_folder: &'static str,
    pub no_matching_games: &'static str,
    pub no_matching_games_hint: &'static str,

    // Detail view
    pub game_not_found: &'static str,
    pub unknown_publisher: &'static str,
    pub no_audit_output: &'static str,
    pub tab_overview: &'static str,
    pub tab_settings: &'static str,
    pub tab_saves: &'static str,
    pub tab_achievements: &'static str,
    pub tab_audit: &'static str,
    pub tab_logs: &'static str,
    pub pull_cloud_saves: &'static str,
    pub checkpoint: &'static str,
    pub audit: &'static str,
    pub verify: &'static str,
    pub bake_shaders: &'static str,
    pub open_folder: &'static str,
    pub clear_prefix: &'static str,
    pub uninstall: &'static str,
    pub confirm_uninstall: &'static str,
    pub title_summary: &'static str,
    pub no_description_hint: &'static str,
    pub install_path: &'static str,
    pub executable: &'static str,
    pub runtime_backend: &'static str,
    pub hardware_profile: &'static str,
    pub overlay_mode: &'static str,
    pub offline_mode: &'static str,
    pub cloud_sync: &'static str,
    pub override_bundled: &'static str,
    pub disable_host_codec: &'static str,
    pub nvidia_nvapi: &'static str,
    pub sign_xbl_requests: &'static str,
    pub cloud_remote: &'static str,
    pub extra_args: &'static str,
    pub save_settings: &'static str,
    pub cloud_saves: &'static str,
    pub local_save_files: &'static str,
    pub synced_word: &'static str,
    pub not_synced_yet: &'static str,
    pub remote_label: &'static str,
    pub check_cloud_status: &'static str,
    pub push_local_saves: &'static str,
    pub confirm_push_cloud: &'static str,
    pub open_saves_folder: &'static str,
    pub checkpoints_label: &'static str,
    pub no_checkpoints_hint: &'static str,
    pub restore: &'static str,
    pub backups_and_conflicts: &'static str,
    pub no_backups_hint: &'static str,
    pub files_word: &'static str,
    pub sync_achievements: &'static str,
    pub no_achievements_detail_hint: &'static str,
    pub unlocked_word: &'static str,
    pub audit_output_title: &'static str,
    pub runtime_log_title: &'static str,
    pub no_runtime_output: &'static str,

    // Store view
    pub store_title: &'static str,
    pub sync_account_library: &'static str,
    pub syncing: &'static str,
    pub store_lookup_title: &'static str,
    pub lookup: &'static str,
    pub account_titles: &'static str,
    pub store_empty_hint: &'static str,
    pub store_tab_owned: &'static str,
    pub store_tab_gamepass: &'static str,
    pub load_gamepass: &'static str,
    pub loading_gamepass: &'static str,
    pub load_more: &'static str,
    pub gamepass_hint: &'static str,
    pub gamepass_badge: &'static str,

    // Queue / downloads view
    pub pause: &'static str,
    pub resume: &'static str,
    pub retry: &'static str,
    pub remove: &'static str,
    pub threads_word: &'static str,

    // Accounts / profile view
    pub accounts_title: &'static str,
    pub signed_in: &'static str,
    pub not_signed_in: &'static str,
    pub local_offline_profile: &'static str,
    pub xodus_ready: &'static str,
    pub xodus_missing: &'static str,
    pub xsts_ready: &'static str,
    pub xsts_rebuild: &'static str,
    pub binary_label: &'static str,
    pub sign_in_xbox: &'static str,
    pub refresh_token: &'static str,
    pub sync_library: &'static str,
    pub build_xodus: &'static str,
    pub building_xodus: &'static str,
    pub sign_out: &'static str,
    pub social_presence: &'static str,
    pub refresh_social: &'static str,
    pub signin_social_hint: &'static str,
    pub following: &'static str,
    pub followers: &'static str,
    pub active_prefix: &'static str,
    pub last_seen_prefix: &'static str,
    pub no_friends_returned: &'static str,
    pub presence_online: &'static str,
    pub presence_away: &'static str,
    pub presence_offline: &'static str,
    pub presence_unknown: &'static str,

    // Settings view
    pub settings_title: &'static str,
    pub default_games_dir: &'static str,
    pub save: &'static str,
    pub default_runtime: &'static str,
    pub default_nvapi: &'static str,
    pub enabled: &'static str,
    pub disabled: &'static str,
    pub download_threads: &'static str,
    pub store_market: &'static str,
    pub detected_proton: &'static str,
    pub none_found: &'static str,
    pub external_runners: &'static str,
    pub install_steam: &'static str,
    pub install_heroic: &'static str,
    pub install_lutris: &'static str,

    // Logs view
    pub activity_logs_title: &'static str,
    pub clear: &'static str,

    // Game controller
    pub controller_label: &'static str,
    pub controller_connected: &'static str,
    pub controller_none: &'static str,
    pub controller_in_game: &'static str,
    pub controller_hint_nav: &'static str,

    // Input placeholders
    pub ph_search: &'static str,
    pub ph_product_id: &'static str,
    pub ph_local_path: &'static str,
    pub ph_games_dir: &'static str,
    pub ph_extra_args: &'static str,
    pub ph_cloud_remote: &'static str,

    // Localized UI labels & status strings
    pub partial_archive: &'static str,
    pub done_word: &'static str,
    pub title_id_label: &'static str,
    pub product_label: &'static str,
    pub overlay_auto: &'static str,
    pub overlay_none: &'static str,
    pub backup_pre_push: &'static str,
    pub backup_conflict: &'static str,
    pub backup_pre_restore: &'static str,
    pub token_expired_msg: &'static str,

    // Tool names
    pub tool_audit: &'static str,
    pub tool_verify: &'static str,
    pub tool_cloud_pull: &'static str,
    pub tool_cloud_push: &'static str,
    pub tool_cloud_status: &'static str,
    pub tool_checkpoint: &'static str,
    pub tool_checkpoint_restore: &'static str,
    pub tool_backup_restore: &'static str,
    pub tool_achievement_sync: &'static str,
    pub tool_bake: &'static str,
    pub tool_clear_prefix: &'static str,
    pub tool_uninstall: &'static str,
    pub tool_runner: &'static str,

    // Toast messages
    pub toast_synced_titles: &'static str,
    pub toast_sync_failed: &'static str,
    pub toast_xodus_built: &'static str,
    pub toast_xodus_build_failed: &'static str,
    pub toast_catalog_found: &'static str,
    pub toast_catalog_failed: &'static str,
    pub toast_installed_prefix: &'static str,
    pub toast_download_failed: &'static str,
    pub toast_download_active: &'static str,
    pub toast_download_stopping: &'static str,
    pub toast_game_exited: &'static str,
    pub toast_cloud_pull_ok: &'static str,
    pub toast_cloud_push_ok: &'static str,
    pub toast_cloud_status_ok: &'static str,
    pub toast_checkpoint_saved: &'static str,
    pub toast_checkpoint_restored: &'static str,
    pub toast_backup_restored: &'static str,
    pub toast_achievements_synced: &'static str,
    pub toast_runner_installed: &'static str,
    pub toast_tool_running: &'static str,
    pub toast_tool_failed: &'static str,
    pub toast_opening_login: &'static str,
    pub toast_signed_in: &'static str,
    pub toast_sign_in_failed: &'static str,
    pub toast_token_refreshed: &'static str,
    pub toast_token_refresh_failed: &'static str,
    pub toast_signed_out: &'static str,
    pub toast_building_xodus: &'static str,
    pub toast_stop_before_action: &'static str,
    pub toast_action_running: &'static str,
    pub toast_restoring_checkpoint: &'static str,
    pub toast_restoring_backup: &'static str,
    pub toast_looking_up: &'static str,
    pub toast_game_already_running: &'static str,
    pub toast_launched: &'static str,
    pub toast_launch_failed: &'static str,
    pub toast_stopping: &'static str,
    pub toast_installing_runner: &'static str,
    pub toast_saved_game_settings: &'static str,
    pub toast_saved_games_dir: &'static str,
    pub toast_save_failed: &'static str,
    pub toast_dir_not_found: &'static str,
    pub toast_games_dir_empty: &'static str,
}

impl Strings {
    pub const fn backup_kind_label(&self, kind: &str) -> &'static str {
        match kind.as_bytes() {
            b"conflict" => self.backup_conflict,
            b"pre_restore" => self.backup_pre_restore,
            _ => self.backup_pre_push,
        }
    }

    pub const fn overlay_label<'a>(&self, mode: &'a str) -> &'a str {
        // Keep literal fuse/symlink identifiers; localize auto/none.
        match mode.as_bytes() {
            b"auto" => self.overlay_auto,
            b"none" => self.overlay_none,
            _ => mode,
        }
    }
    pub const fn nav_tab_top(&self, tab: NavTab) -> &'static str {
        match tab {
            NavTab::Home => self.nav_home,
            NavTab::Library => self.nav_games,
            NavTab::Store => self.nav_store,
            NavTab::Downloads => self.nav_queue,
            NavTab::Accounts => self.nav_profile,
            NavTab::Settings => self.nav_settings,
            NavTab::Logs => self.nav_logs,
        }
    }

    pub const fn guide_tab(&self, tab: GuideTab) -> &'static str {
        match tab {
            GuideTab::Home => self.guide_tab_home,
            GuideTab::People => self.guide_tab_people,
            GuideTab::Achievements => self.guide_tab_achievements,
            GuideTab::Queue => self.guide_tab_queue,
            GuideTab::System => self.guide_tab_system,
        }
    }

    pub const fn detail_tab(&self, tab: DetailTab) -> &'static str {
        match tab {
            DetailTab::Overview => self.tab_overview,
            DetailTab::Settings => self.tab_settings,
            DetailTab::Saves => self.tab_saves,
            DetailTab::Achievements => self.tab_achievements,
            DetailTab::Audit => self.tab_audit,
            DetailTab::Logs => self.tab_logs,
        }
    }

    pub const fn game_status(&self, status: GameStatus) -> &'static str {
        match status {
            GameStatus::NotInstalled => self.status_not_installed,
            GameStatus::Queued => self.status_queued,
            GameStatus::Downloading => self.status_downloading,
            GameStatus::Extracting => self.status_extracting,
            GameStatus::Installed => self.status_installed,
            GameStatus::Running => self.status_running,
        }
    }

    pub const fn download_state(&self, state: DownloadState) -> &'static str {
        match state {
            DownloadState::Queued => self.dl_queued,
            DownloadState::Resolving => self.dl_resolving,
            DownloadState::Downloading => self.dl_downloading,
            DownloadState::Extracting => self.dl_extracting,
            DownloadState::Paused => self.dl_paused,
            DownloadState::Completed => self.dl_completed,
            DownloadState::Failed => self.dl_failed,
        }
    }

    pub const fn filter_mode(&self, mode: FilterMode) -> &'static str {
        match mode {
            FilterMode::All => self.filter_all,
            FilterMode::Supported => self.filter_supported,
            FilterMode::Installed => self.filter_installed,
            FilterMode::Owned => self.filter_owned,
            FilterMode::Games => self.filter_games,
            FilterMode::Apps => self.filter_apps,
            FilterMode::Console => self.filter_console,
            FilterMode::Favorites => self.filter_favorites,
            FilterMode::Running => self.filter_running,
        }
    }

    pub const fn support_status(&self, status: SupportStatus) -> &'static str {
        match status {
            SupportStatus::Supported => self.support_supported,
            SupportStatus::ConsoleReady => self.support_console_ready,
            SupportStatus::ConsoleNeedsKey => self.support_console_needs_cik,
            SupportStatus::NotSupported => self.support_not_supported,
        }
    }

    pub const fn item_kind(&self, kind: ItemKind) -> &'static str {
        match kind {
            ItemKind::Game => self.kind_game,
            ItemKind::Application => self.kind_app,
        }
    }

    pub const fn sort_mode(&self, mode: SortMode) -> &'static str {
        match mode {
            SortMode::TitleAsc => self.sort_title_asc,
            SortMode::RecentlyPlayed => self.sort_recent,
            SortMode::DiskSize => self.sort_size,
        }
    }

    pub fn profile_label(&self, profile: &str) -> &'static str {
        match profile {
            "series-x" => self.profile_series_x,
            "series-s" => self.profile_series_s,
            "pc-gdk" => self.profile_pc_gdk,
            _ => self.profile_console,
        }
    }

    pub fn presence_label(&self, raw: &str) -> &'static str {
        match raw.trim().to_ascii_lowercase().as_str() {
            "online" => self.presence_online,
            "away" => self.presence_away,
            "offline" => self.presence_offline,
            _ => self.presence_unknown,
        }
    }
}

pub const EN: Strings = Strings {
    window_title: "Krait — Xbox Series X|S Dashboard",
    lang_auto: "Auto",
    lang_label: "Language",

    guide: "Guide",
    nav_home: "Home",
    nav_games: "Games",
    nav_store: "Store",
    nav_queue: "Queue",
    nav_profile: "Profile",
    nav_settings: "Settings",
    nav_logs: "Logs",
    search: "Search",
    online: "Online",
    offline: "Offline",
    stop: "Stop",
    playing: "Playing",
    dismiss: "Dismiss",
    close: "Close",
    back: "← Back",

    profile_series_x: "Series X",
    profile_series_s: "Series S",
    profile_pc_gdk: "PC GDK",
    profile_console: "Console",

    status_not_installed: "Not Installed",
    status_queued: "Queued",
    status_downloading: "Downloading",
    status_extracting: "Extracting",
    status_installed: "Installed",
    status_running: "Running",
    status_ready_to_play: "Ready to Play",
    status_owned_cloud: "Owned — Cloud",

    dl_queued: "Queued",
    dl_resolving: "Resolving URL",
    dl_downloading: "Downloading",
    dl_extracting: "Extracting",
    dl_paused: "Paused",
    dl_completed: "Completed",
    dl_failed: "Failed",

    filter_all: "All",
    filter_supported: "Supported",
    filter_installed: "Installed",
    filter_owned: "Owned",
    filter_games: "Games",
    filter_apps: "Apps",
    filter_console: "Console",
    filter_favorites: "Favorites",
    filter_running: "Running",
    support_supported: "Supported",
    support_console_ready: "Console · Ready",
    support_console_needs_cik: "Console · Needs CIK",
    support_not_supported: "Not Supported",
    kind_game: "Game",
    kind_app: "App",
    view_queue: "View Queue",
    add_cik: "Add CIK",
    import_console_pkg: "Import Console Package",
    inspect_pkg: "Inspect Package",
    extract_add: "Extract & Add to Library",
    cik_key_dir: "CIK Key Directory",
    cik_keys_loaded: ".cik key(s) loaded",
    reload_keys: "Reload Keys",
    smart_delivery_target: "Smart Delivery Target",
    cik_key_path: "Console CIK Key Path",
    console_clean_room_note: "Clean-room rule: Krait never ships, fetches, or logs retail keys. Store user-supplied .cik files outside the repository.",
    retail_console_packages: "Retail Console Packages (.xvc / .xvd / .cik)",
    live_multiplayer: "Live Multiplayer",
    live_multiplayer_desc: "Uses signed-in XSTS tokens and ES256 request signing for MPSD sessions, invites, SmartMatch, and RTA presence.",
    rta_connected: "RTA: Connected",
    rta_offline: "RTA: Offline",
    incoming_invites: "Incoming Invites",
    active_session_mp: "Active Session",
    accept_and_launch: "Accept & Launch",
    decline: "Decline",
    join_word: "Join",
    invite_word: "Invite",
    leave_session: "Leave Session",
    invite_sent: "Sent invite to",
    invites_word: "Invite(s)",
    persisted_downloads_note: "Persisted in ~/.config/krait-gui/downloads.json",
    tab_store_folder: "Store ID / Local Folder",
    tab_console_xvc: "Retail Console (.xvc / .xvd + CIK)",
    ph_pkg_path: "/path/to/package.xvc",
    ph_cik_path: "Optional .cik file (auto-matches CikStore)",
    sort_prefix: "Sort",
    sort_title_asc: "Title A–Z",
    sort_recent: "Recent",
    sort_size: "Size",
    view_grid: "Grid",
    view_list: "List",

    play_icon: "▶  Play",
    play: "Play",
    play_game: "Play Game",
    stop_game: "Stop Game",
    install_game: "Install Game",
    download: "Download",
    game_card: "Game Card",
    saves_and_cloud: "Saves & Cloud",
    pin: "☆ Pin",
    pinned: "★ Pinned",
    welcome_title: "Welcome to Krait",
    welcome_subtitle: "Sign in with Xbox to sync your library, or add a local unpacked title to start playing.",
    add_game: "+ Add Game",
    open_profile: "Open Profile",
    recently_played: "Recently played & ready",
    installed_word: "installed",
    total_word: "total",
    ready_word: "ready",
    my_games_and_apps: "My games & apps",
    installing: "Installing",
    open_queue: "Open Queue",
    pinned_favorites: "Pinned favorites",
    hub_store_title: "Store & Owned",
    hub_store_sub: "Sync & product lookup",
    hub_people_title: "Friends & Presence",
    hub_settings_title: "Console Settings",
    friends_word: "friends",
    active_word: "active",
    queued_word: "queued",
    never_played: "Never played",

    guide_tab_home: "Home",
    guide_tab_people: "People",
    guide_tab_achievements: "Achievements",
    guide_tab_queue: "Queue",
    guide_tab_system: "System",
    quick_launch: "Quick launch",
    active_session: "Active session",
    refresh: "Refresh",
    refreshing: "Refreshing...",
    total_gamerscore: "Total Gamerscore",
    no_achievements_cached: "No local achievement records cached yet. Open a game card and sync achievements.",
    open_full_queue: "Open Full Queue",
    no_downloads: "No active or queued downloads.",
    console_hw_profile: "Console Hardware Profile",
    runtime_logs: "Runtime Logs",

    hint_play_select: "Play / Select",
    hint_select: "Select",
    hint_tabs: "Tabs",
    hint_back: "Back",

    add_game_modal_title: "Add Game by Store Product ID or Local Directory",
    download_id: "Download ID",
    add_folder: "Add Folder",
    no_matching_games: "No matching games found",
    no_matching_games_hint: "Click '+ Add Game' or sign in under Accounts to sync owned titles.",

    game_not_found: "Game not found.",
    unknown_publisher: "Unknown Publisher",
    no_audit_output: "No audit or verify output yet.",
    tab_overview: "Overview",
    tab_settings: "Game Settings",
    tab_saves: "Saves & Checkpoints",
    tab_achievements: "Achievements",
    tab_audit: "Audit & Verify",
    tab_logs: "Live Log",
    pull_cloud_saves: "Pull Cloud Saves",
    checkpoint: "Checkpoint",
    audit: "Audit",
    verify: "Verify",
    bake_shaders: "Bake Shaders",
    open_folder: "Open Folder",
    clear_prefix: "Clear Prefix",
    uninstall: "Uninstall",
    confirm_uninstall: "Confirm Uninstall",
    title_summary: "Title Summary",
    no_description_hint: "No store description cached yet. Sync your Xbox account library or look up this Product ID under Store & Owned.",
    install_path: "Install Path",
    executable: "Executable",
    runtime_backend: "Runtime Backend",
    hardware_profile: "Hardware Profile",
    overlay_mode: "Overlay Mode",
    offline_mode: "Offline Mode",
    cloud_sync: "Cloud Sync",
    override_bundled: "Override Bundled DLLs",
    disable_host_codec: "Disable Host Video Codec",
    nvidia_nvapi: "NVIDIA NVAPI",
    sign_xbl_requests: "Sign Xbox Live Requests",
    cloud_remote: "Cloud Remote",
    extra_args: "Extra Args",
    save_settings: "Save Settings",
    cloud_saves: "Cloud Saves",
    local_save_files: "local save file(s)",
    synced_word: "Synced",
    not_synced_yet: "Not synced yet",
    remote_label: "Remote",
    check_cloud_status: "Check Cloud Status",
    push_local_saves: "Push Local Saves",
    confirm_push_cloud: "Confirm Push to Cloud",
    open_saves_folder: "Open Saves Folder",
    checkpoints_label: "Checkpoints",
    no_checkpoints_hint: "No checkpoints created yet. Click 'Checkpoint' above to snapshot saves, achievements, and profile.",
    restore: "Restore",
    backups_and_conflicts: "Backups & Conflicts",
    no_backups_hint: "No pre-push, pre-restore, or conflict backups recorded yet.",
    files_word: "file(s)",
    sync_achievements: "Sync Xbox Achievements",
    no_achievements_detail_hint: "No local achievement records stored yet. Click 'Sync Xbox Achievements' to pull from Xbox Live.",
    unlocked_word: "Unlocked",
    audit_output_title: "Audit / Verify / Shader Bake Output",
    runtime_log_title: "Runtime Log",
    no_runtime_output: "No runtime output captured yet.",

    store_title: "Xbox Store & Owned Library",
    sync_account_library: "Sync Account Library",
    syncing: "Syncing...",
    store_lookup_title: "Lookup & Download by Microsoft Store Product ID",
    lookup: "Lookup",
    account_titles: "Account Titles",
    store_empty_hint: "Sign in on the Accounts tab and click 'Sync Account Library' to display your Xbox games here.",
    store_tab_owned: "Owned Titles",
    store_tab_gamepass: "PC Game Pass",
    load_gamepass: "Load PC Game Pass",
    loading_gamepass: "Loading Game Pass...",
    load_more: "Load More",
    gamepass_hint: "Browse PC Game Pass catalog titles and download supported Windows PC packages.",
    gamepass_badge: "Game Pass",

    pause: "Pause",
    resume: "Resume",
    retry: "Retry",
    remove: "Remove",
    threads_word: "threads",

    accounts_title: "Accounts",
    signed_in: "Signed In",
    not_signed_in: "Not Signed In",
    local_offline_profile: "Local offline profile",
    xodus_ready: "xodus-cli: ready",
    xodus_missing: "xodus-cli: missing",
    xsts_ready: "xsts token: ready",
    xsts_rebuild: "xsts token: rebuild xodus-cli",
    binary_label: "Binary",
    sign_in_xbox: "Sign In with Xbox",
    refresh_token: "Refresh Token",
    sync_library: "Sync Library",
    build_xodus: "Build / Update xodus-cli",
    building_xodus: "Building xodus-cli...",
    sign_out: "Sign Out",
    social_presence: "Social & Presence",
    refresh_social: "Refresh Social",
    signin_social_hint: "Sign in with Xbox to view presence, followers, and friends.",
    following: "Following",
    followers: "Followers",
    active_prefix: "Active",
    last_seen_prefix: "Last seen",
    no_friends_returned: "No friends returned by PeopleHub.",
    presence_online: "Online",
    presence_away: "Away",
    presence_offline: "Offline",
    presence_unknown: "Unknown",

    settings_title: "Settings",
    default_games_dir: "Default Games Dir",
    save: "Save",
    default_runtime: "Default Runtime",
    default_nvapi: "Default NVIDIA NVAPI",
    enabled: "Enabled",
    disabled: "Disabled",
    download_threads: "Download Threads",
    store_market: "Store Market",
    detected_proton: "Detected Proton",
    none_found: "none found",
    external_runners: "External Runner Integrations",
    install_steam: "Install Steam Compat Tool",
    install_heroic: "Install Heroic Tool",
    install_lutris: "Install Lutris Runner",

    activity_logs_title: "Activity & Runtime Logs",
    clear: "Clear",

    controller_label: "Game Controller",
    controller_connected: "Controller",
    controller_none: "No controller detected",
    controller_in_game: "In Game (GUI paused)",
    controller_hint_nav: "Navigate",

    ph_search: "Search library...",
    ph_product_id: "Store Product ID (e.g. 9SAMPLE00001)",
    ph_local_path: "/path/to/unpacked-game-dir",
    ph_games_dir: "Default games directory",
    ph_extra_args: "Extra krait-run flags (e.g. --proton-log)",
    ph_cloud_remote: "Cloud remote (xbox, file:///..., https://...)",

    partial_archive: "Partial Archive",
    done_word: "Done",
    title_id_label: "TitleId",
    product_label: "Product",
    overlay_auto: "auto",
    overlay_none: "none",
    backup_pre_push: "Pre-Push Backup",
    backup_conflict: "Conflict Backup",
    backup_pre_restore: "Pre-Restore Backup",
    token_expired_msg: "Saved XSTS token expired; refresh to reconnect",

    tool_audit: "Audit",
    tool_verify: "Verify",
    tool_cloud_pull: "Cloud Pull",
    tool_cloud_push: "Cloud Push",
    tool_cloud_status: "Cloud Status",
    tool_checkpoint: "Checkpoint",
    tool_checkpoint_restore: "Checkpoint Restore",
    tool_backup_restore: "Backup Restore",
    tool_achievement_sync: "Achievement Sync",
    tool_bake: "Shader Bake",
    tool_clear_prefix: "Clear Prefix",
    tool_uninstall: "Uninstall",
    tool_runner: "Runner Integration",

    toast_synced_titles: "Synced Xbox account title(s)",
    toast_sync_failed: "Library sync failed",
    toast_xodus_built: "Built and installed xodus-cli.",
    toast_xodus_build_failed: "xodus-cli build failed",
    toast_catalog_found: "Found store product(s)",
    toast_catalog_failed: "Catalog lookup failed",
    toast_installed_prefix: "Installed",
    toast_download_failed: "Download failed",
    toast_download_active: "Download already active",
    toast_download_stopping: "Previous download worker is still stopping; retry shortly.",
    toast_game_exited: "Game exited",
    toast_cloud_pull_ok: "Cloud save pull completed.",
    toast_cloud_push_ok: "Cloud save push completed.",
    toast_cloud_status_ok: "Cloud save status updated.",
    toast_checkpoint_saved: "Checkpoint saved.",
    toast_checkpoint_restored: "Checkpoint restored.",
    toast_backup_restored: "Backup restored.",
    toast_achievements_synced: "Xbox achievements synced.",
    toast_runner_installed: "Runner integration installed.",
    toast_tool_running: "Running",
    toast_tool_failed: "failed",
    toast_opening_login: "Opening Xbox sign-in via xodus-cli...",
    toast_signed_in: "Signed in as",
    toast_sign_in_failed: "Sign-in failed",
    toast_token_refreshed: "Refreshed Xbox token for",
    toast_token_refresh_failed: "Token refresh failed",
    toast_signed_out: "Signed out of Xbox account.",
    toast_building_xodus: "Building xodus-cli from submodule...",
    toast_stop_before_action: "Stop the running game before running this action.",
    toast_action_running: "Action is already running for this title.",
    toast_restoring_checkpoint: "Restoring checkpoint",
    toast_restoring_backup: "Restoring save backup...",
    toast_looking_up: "Looking up",
    toast_game_already_running: "Another game session is already running.",
    toast_launched: "Launched",
    toast_launch_failed: "Launch failed",
    toast_stopping: "Stopping",
    toast_installing_runner: "Installing integration",
    toast_saved_game_settings: "Saved game settings.",
    toast_saved_games_dir: "Saved games directory.",
    toast_save_failed: "Failed to save settings",
    toast_dir_not_found: "Directory does not exist",
    toast_games_dir_empty: "Games directory cannot be empty.",
};

pub const ZH_CN: Strings = Strings {
    window_title: "Krait — Xbox Series X|S 控制台主页",
    lang_auto: "跟随系统",
    lang_label: "界面语言",

    guide: "导航",
    nav_home: "主页",
    nav_games: "游戏",
    nav_store: "商店",
    nav_queue: "队列",
    nav_profile: "账户",
    nav_settings: "设置",
    nav_logs: "日志",
    search: "搜索",
    online: "在线",
    offline: "离线",
    stop: "停止",
    playing: "正在游玩",
    dismiss: "关闭",
    close: "关闭",
    back: "← 返回",

    profile_series_x: "Series X",
    profile_series_s: "Series S",
    profile_pc_gdk: "PC GDK",
    profile_console: "主机",

    status_not_installed: "未安装",
    status_queued: "队列中",
    status_downloading: "下载中",
    status_extracting: "解压中",
    status_installed: "已安装",
    status_running: "运行中",
    status_ready_to_play: "可立即游玩",
    status_owned_cloud: "已拥有 — 云端",

    dl_queued: "队列中",
    dl_resolving: "解析链接中",
    dl_downloading: "下载中",
    dl_extracting: "解压中",
    dl_paused: "已暂停",
    dl_completed: "已完成",
    dl_failed: "失败",

    filter_all: "全部",
    filter_supported: "已支持",
    filter_installed: "已安装",
    filter_owned: "已拥有",
    filter_games: "游戏",
    filter_apps: "应用",
    filter_console: "主机包",
    filter_favorites: "收藏",
    filter_running: "运行中",
    support_supported: "已支持",
    support_console_ready: "主机 · 就绪",
    support_console_needs_cik: "主机 · 需 CIK",
    support_not_supported: "暂不支持",
    kind_game: "游戏",
    kind_app: "应用",
    view_queue: "查看队列",
    add_cik: "添加 CIK",
    import_console_pkg: "导入主机包",
    inspect_pkg: "检查包信息",
    extract_add: "解包并加入库",
    cik_key_dir: "CIK 密钥目录",
    cik_keys_loaded: "个 .cik 密钥已加载",
    reload_keys: "重载密钥",
    smart_delivery_target: "智能分发目标",
    cik_key_path: "主机 CIK 密钥路径",
    console_clean_room_note:
        "洁净室规则：Krait 不会内置、下载或记录零售密钥。请将自备 .cik 文件放在仓库外。",
    retail_console_packages: "零售主机包 (.xvc / .xvd / .cik)",
    live_multiplayer: "在线多人",
    live_multiplayer_desc:
        "使用已登录的 XSTS 令牌与 ES256 请求签名支持 MPSD 会话、邀请、SmartMatch 与 RTA 在线状态。",
    rta_connected: "RTA：已连接",
    rta_offline: "RTA：离线",
    incoming_invites: "收到的邀请",
    active_session_mp: "当前会话",
    accept_and_launch: "接受并启动",
    decline: "拒绝",
    join_word: "加入",
    invite_word: "邀请",
    leave_session: "离开会话",
    invite_sent: "已发送邀请给",
    invites_word: "条邀请",
    persisted_downloads_note: "持久化保存于 ~/.config/krait-gui/downloads.json",
    tab_store_folder: "商店 ID / 本地目录",
    tab_console_xvc: "零售主机包 (.xvc / .xvd + CIK)",
    ph_pkg_path: "/path/to/package.xvc",
    ph_cik_path: "可选 .cik 文件（留空则自动匹配密钥目录）",
    sort_prefix: "排序",
    sort_title_asc: "名称 A–Z",
    sort_recent: "最近游玩",
    sort_size: "占用空间",
    view_grid: "网格",
    view_list: "列表",

    play_icon: "▶  开始游戏",
    play: "启动",
    play_game: "启动游戏",
    stop_game: "停止游戏",
    install_game: "安装游戏",
    download: "下载",
    game_card: "游戏卡片",
    saves_and_cloud: "存档与云同步",
    pin: "☆ 置顶",
    pinned: "★ 已置顶",
    welcome_title: "欢迎使用 Krait",
    welcome_subtitle: "登录 Xbox 账户同步已购游戏库，或添加本地已解包游戏即可开始游玩。",
    add_game: "+ 添加游戏",
    open_profile: "打开账户",
    recently_played: "最近游玩与就绪",
    installed_word: "已安装",
    total_word: "总计",
    ready_word: "就绪",
    my_games_and_apps: "我的游戏与应用",
    installing: "正在安装",
    open_queue: "打开队列",
    pinned_favorites: "已置顶收藏",
    hub_store_title: "商店与已拥有",
    hub_store_sub: "同步与商品查询",
    hub_people_title: "好友与在线状态",
    hub_settings_title: "主机设置",
    friends_word: "位好友",
    active_word: "进行中",
    queued_word: "队列中",
    never_played: "从未游玩",

    guide_tab_home: "主页",
    guide_tab_people: "好友",
    guide_tab_achievements: "成就",
    guide_tab_queue: "队列",
    guide_tab_system: "系统",
    quick_launch: "快速启动",
    active_session: "当前会话",
    refresh: "刷新",
    refreshing: "刷新中...",
    total_gamerscore: "总成就点数",
    no_achievements_cached: "暂无本地成就缓存。请打开游戏卡片并同步成就。",
    open_full_queue: "打开完整队列",
    no_downloads: "当前没有进行中或排队的下载。",
    console_hw_profile: "主机硬件配置",
    runtime_logs: "运行日志",

    hint_play_select: "启动 / 选择",
    hint_select: "选择",
    hint_tabs: "切换标签",
    hint_back: "返回",

    add_game_modal_title: "通过商店商品 ID 或本地目录添加游戏",
    download_id: "按 ID 下载",
    add_folder: "添加目录",
    no_matching_games: "未找到匹配的游戏",
    no_matching_games_hint: "点击“+ 添加游戏”或在“账户”中登录以同步已拥有游戏。",

    game_not_found: "未找到该游戏。",
    unknown_publisher: "未知发行商",
    no_audit_output: "暂无审计或校验输出。",
    tab_overview: "概览",
    tab_settings: "游戏设置",
    tab_saves: "存档与快照",
    tab_achievements: "成就",
    tab_audit: "审计与校验",
    tab_logs: "实时日志",
    pull_cloud_saves: "拉取云端存档",
    checkpoint: "创建快照",
    audit: "审计",
    verify: "校验",
    bake_shaders: "预编译着色器",
    open_folder: "打开目录",
    clear_prefix: "清理前缀",
    uninstall: "卸载",
    confirm_uninstall: "确认卸载",
    title_summary: "游戏简介",
    no_description_hint: "暂无商店简介缓存。请同步 Xbox 账户库或在商店中查询此商品 ID。",
    install_path: "安装路径",
    executable: "可执行文件",
    runtime_backend: "运行后端",
    hardware_profile: "硬件配置",
    overlay_mode: "覆盖层模式",
    offline_mode: "离线模式",
    cloud_sync: "云存档同步",
    override_bundled: "覆盖内置 DLL",
    disable_host_codec: "禁用宿主视频解码",
    nvidia_nvapi: "NVIDIA NVAPI",
    sign_xbl_requests: "Xbox Live 请求签名",
    cloud_remote: "云端地址",
    extra_args: "附加参数",
    save_settings: "保存设置",
    cloud_saves: "云端存档",
    local_save_files: "个本地存档文件",
    synced_word: "已同步",
    not_synced_yet: "尚未同步",
    remote_label: "远端",
    check_cloud_status: "检查云端状态",
    push_local_saves: "上传本地存档",
    confirm_push_cloud: "确认上传至云端",
    open_saves_folder: "打开存档目录",
    checkpoints_label: "快照",
    no_checkpoints_hint: "暂无快照。点击上方“创建快照”以备份存档、成就与档案。",
    restore: "恢复",
    backups_and_conflicts: "备份与冲突",
    no_backups_hint: "暂无上传前、恢复前或冲突备份记录。",
    files_word: "个文件",
    sync_achievements: "同步 Xbox 成就",
    no_achievements_detail_hint: "暂无本地成就记录。点击“同步 Xbox 成就”从 Xbox Live 拉取。",
    unlocked_word: "已解锁",
    audit_output_title: "审计 / 校验 / 着色器输出",
    runtime_log_title: "运行日志",
    no_runtime_output: "暂无运行输出。",

    store_title: "Xbox 商店与已拥有库",
    sync_account_library: "同步账户游戏库",
    syncing: "同步中...",
    store_lookup_title: "通过 Microsoft Store 商品 ID 查询并下载",
    lookup: "查询",
    account_titles: "账户游戏",
    store_empty_hint: "请在“账户”页登录并点击“同步账户游戏库”以在此显示你的 Xbox 游戏。",
    store_tab_owned: "已拥有内容",
    store_tab_gamepass: "PC Game Pass",
    load_gamepass: "加载 PC Game Pass",
    loading_gamepass: "正在加载 Game Pass...",
    load_more: "加载更多",
    gamepass_hint: "浏览 PC Game Pass 目录并直接下载受支持的 Windows PC 游戏包。",
    gamepass_badge: "Game Pass",

    pause: "暂停",
    resume: "继续",
    retry: "重试",
    remove: "移除",
    threads_word: "线程",

    accounts_title: "账户",
    signed_in: "已登录",
    not_signed_in: "未登录",
    local_offline_profile: "本地离线档案",
    xodus_ready: "xodus-cli: 就绪",
    xodus_missing: "xodus-cli: 缺失",
    xsts_ready: "xsts 令牌: 就绪",
    xsts_rebuild: "xsts 令牌: 需重建 xodus-cli",
    binary_label: "程序路径",
    sign_in_xbox: "登录 Xbox",
    refresh_token: "刷新令牌",
    sync_library: "同步游戏库",
    build_xodus: "构建 / 更新 xodus-cli",
    building_xodus: "正在构建 xodus-cli...",
    sign_out: "退出登录",
    social_presence: "社交与在线状态",
    refresh_social: "刷新社交",
    signin_social_hint: "登录 Xbox 以查看在线状态、关注者与好友。",
    following: "正在关注",
    followers: "关注者",
    active_prefix: "当前游玩",
    last_seen_prefix: "上次游玩",
    no_friends_returned: "PeopleHub 未返回好友列表。",
    presence_online: "在线",
    presence_away: "离开",
    presence_offline: "离线",
    presence_unknown: "未知",

    settings_title: "设置",
    default_games_dir: "默认游戏目录",
    save: "保存",
    default_runtime: "默认运行后端",
    default_nvapi: "默认 NVIDIA NVAPI",
    enabled: "已启用",
    disabled: "已禁用",
    download_threads: "下载线程数",
    store_market: "商店区域",
    detected_proton: "已检测到的 Proton",
    none_found: "未找到",
    external_runners: "外部启动器集成",
    install_steam: "安装 Steam 兼容工具",
    install_heroic: "安装 Heroic 工具",
    install_lutris: "安装 Lutris 运行器",

    activity_logs_title: "活动与运行日志",
    clear: "清空",

    controller_label: "游戏手柄",
    controller_connected: "手柄",
    controller_none: "未检测到手柄",
    controller_in_game: "游戏中（界面导航已暂停）",
    controller_hint_nav: "导航选择",

    ph_search: "搜索游戏库...",
    ph_product_id: "商店商品 ID（如 9SAMPLE00001）",
    ph_local_path: "/path/to/unpacked-game-dir",
    ph_games_dir: "默认游戏目录",
    ph_extra_args: "附加 krait-run 参数（如 --proton-log）",
    ph_cloud_remote: "云端地址（xbox、file:///...、https://...）",

    partial_archive: "未完成安装包",
    done_word: "已完成",
    title_id_label: "TitleId",
    product_label: "商品",
    overlay_auto: "自动",
    overlay_none: "无",
    backup_pre_push: "推送前备份",
    backup_conflict: "冲突备份",
    backup_pre_restore: "恢复前备份",
    token_expired_msg: "已保存的 XSTS 令牌已过期，请刷新以重新连接",

    tool_audit: "导入审计",
    tool_verify: "文件校验",
    tool_cloud_pull: "云存档拉取",
    tool_cloud_push: "云存档推送",
    tool_cloud_status: "云存档状态",
    tool_checkpoint: "检查点",
    tool_checkpoint_restore: "恢复检查点",
    tool_backup_restore: "恢复备份",
    tool_achievement_sync: "成就同步",
    tool_bake: "着色器预编译",
    tool_clear_prefix: "清理前缀",
    tool_uninstall: "卸载",
    tool_runner: "启动器集成",

    toast_synced_titles: "已同步 Xbox 账户游戏",
    toast_sync_failed: "游戏库同步失败",
    toast_xodus_built: "已构建并安装 xodus-cli。",
    toast_xodus_build_failed: "xodus-cli 构建失败",
    toast_catalog_found: "已找到商店商品",
    toast_catalog_failed: "商店目录查询失败",
    toast_installed_prefix: "已安装",
    toast_download_failed: "下载失败",
    toast_download_active: "该商品已在下载中",
    toast_download_stopping: "上一个下载任务正在停止，请稍后重试。",
    toast_game_exited: "游戏已退出",
    toast_cloud_pull_ok: "云存档拉取完成。",
    toast_cloud_push_ok: "云存档推送完成。",
    toast_cloud_status_ok: "云存档状态已更新。",
    toast_checkpoint_saved: "检查点已保存。",
    toast_checkpoint_restored: "检查点已恢复。",
    toast_backup_restored: "备份已恢复。",
    toast_achievements_synced: "Xbox 成就已同步。",
    toast_runner_installed: "启动器集成已安装。",
    toast_tool_running: "正在执行",
    toast_tool_failed: "失败",
    toast_opening_login: "正在通过 xodus-cli 打开 Xbox 登录...",
    toast_signed_in: "已登录：",
    toast_sign_in_failed: "登录失败",
    toast_token_refreshed: "已刷新 Xbox 令牌：",
    toast_token_refresh_failed: "令牌刷新失败",
    toast_signed_out: "已退出 Xbox 账户。",
    toast_building_xodus: "正在从子模块构建 xodus-cli...",
    toast_stop_before_action: "请先停止正在运行的游戏。",
    toast_action_running: "该游戏已有操作正在进行中。",
    toast_restoring_checkpoint: "正在恢复检查点",
    toast_restoring_backup: "正在恢复存档备份...",
    toast_looking_up: "正在查询",
    toast_game_already_running: "已有另一个游戏正在运行。",
    toast_launched: "已启动",
    toast_launch_failed: "启动失败",
    toast_stopping: "正在停止",
    toast_installing_runner: "正在安装集成",
    toast_saved_game_settings: "已保存游戏设置。",
    toast_saved_games_dir: "已保存游戏目录。",
    toast_save_failed: "保存失败",
    toast_dir_not_found: "目录不存在",
    toast_games_dir_empty: "游戏目录不能为空。",
};

pub const ZH_TW: Strings = Strings {
    window_title: "Krait — Xbox Series X|S 主機主頁",
    lang_auto: "跟隨系統",
    lang_label: "介面語言",

    guide: "導覽",
    nav_home: "主頁",
    nav_games: "遊戲",
    nav_store: "商店",
    nav_queue: "佇列",
    nav_profile: "帳戶",
    nav_settings: "設定",
    nav_logs: "日誌",
    search: "搜尋",
    online: "線上",
    offline: "離線",
    stop: "停止",
    playing: "正在遊玩",
    dismiss: "關閉",
    close: "關閉",
    back: "← 返回",

    profile_series_x: "Series X",
    profile_series_s: "Series S",
    profile_pc_gdk: "PC GDK",
    profile_console: "主機",

    status_not_installed: "未安裝",
    status_queued: "佇列中",
    status_downloading: "下載中",
    status_extracting: "解壓中",
    status_installed: "已安裝",
    status_running: "執行中",
    status_ready_to_play: "可立即遊玩",
    status_owned_cloud: "已擁有 — 雲端",

    dl_queued: "佇列中",
    dl_resolving: "解析連結中",
    dl_downloading: "下載中",
    dl_extracting: "解壓中",
    dl_paused: "已暫停",
    dl_completed: "已完成",
    dl_failed: "失敗",

    filter_all: "全部",
    filter_supported: "已支援",
    filter_installed: "已安裝",
    filter_owned: "已擁有",
    filter_games: "遊戲",
    filter_apps: "應用",
    filter_console: "主機套件",
    filter_favorites: "最愛",
    filter_running: "執行中",
    support_supported: "已支援",
    support_console_ready: "主機 · 就緒",
    support_console_needs_cik: "主機 · 需 CIK",
    support_not_supported: "暫不支援",
    kind_game: "遊戲",
    kind_app: "應用",
    view_queue: "查看佇列",
    add_cik: "新增 CIK",
    import_console_pkg: "匯入主機套件",
    inspect_pkg: "檢查套件資訊",
    extract_add: "解包並加入庫",
    cik_key_dir: "CIK 金鑰目錄",
    cik_keys_loaded: "個 .cik 金鑰已載入",
    reload_keys: "重載金鑰",
    smart_delivery_target: "智慧分發目標",
    cik_key_path: "主機 CIK 金鑰路徑",
    console_clean_room_note:
        "潔淨室規則：Krait 不會內建、下載或記錄零售金鑰。請將自備 .cik 檔案放在倉庫外。",
    retail_console_packages: "零售主機套件 (.xvc / .xvd / .cik)",
    live_multiplayer: "線上多人",
    live_multiplayer_desc:
        "使用已登入的 XSTS 權杖與 ES256 請求簽章支援 MPSD 工作階段、邀請、SmartMatch 與 RTA 狀態。",
    rta_connected: "RTA：已連線",
    rta_offline: "RTA：離線",
    incoming_invites: "收到的邀請",
    active_session_mp: "目前工作階段",
    accept_and_launch: "接受並啟動",
    decline: "拒絕",
    join_word: "加入",
    invite_word: "邀請",
    leave_session: "離開工作階段",
    invite_sent: "已發送邀請給",
    invites_word: "則邀請",
    persisted_downloads_note: "持久化儲存於 ~/.config/krait-gui/downloads.json",
    tab_store_folder: "商店 ID / 本地目錄",
    tab_console_xvc: "零售主機套件 (.xvc / .xvd + CIK)",
    ph_pkg_path: "/path/to/package.xvc",
    ph_cik_path: "可選 .cik 檔案（留空則自動匹配金鑰目錄）",
    sort_prefix: "排序",
    sort_title_asc: "名稱 A–Z",
    sort_recent: "最近遊玩",
    sort_size: "佔用空間",
    view_grid: "網格",
    view_list: "清單",

    play_icon: "▶  開始遊戲",
    play: "啟動",
    play_game: "啟動遊戲",
    stop_game: "停止遊戲",
    install_game: "安裝遊戲",
    download: "下載",
    game_card: "遊戲卡片",
    saves_and_cloud: "存檔與雲同步",
    pin: "☆ 釘選",
    pinned: "★ 已釘選",
    welcome_title: "歡迎使用 Krait",
    welcome_subtitle: "登入 Xbox 帳戶同步已購遊戲庫，或新增本地已解包遊戲即可開始遊玩。",
    add_game: "+ 新增遊戲",
    open_profile: "開啟帳戶",
    recently_played: "最近遊玩與就緒",
    installed_word: "已安裝",
    total_word: "總計",
    ready_word: "就緒",
    my_games_and_apps: "我的遊戲與應用程式",
    installing: "正在安裝",
    open_queue: "開啟佇列",
    pinned_favorites: "已釘選最愛",
    hub_store_title: "商店與已擁有",
    hub_store_sub: "同步與商品查詢",
    hub_people_title: "好友與線上狀態",
    hub_settings_title: "主機設定",
    friends_word: "位好友",
    active_word: "進行中",
    queued_word: "佇列中",
    never_played: "從未遊玩",

    guide_tab_home: "主頁",
    guide_tab_people: "好友",
    guide_tab_achievements: "成就",
    guide_tab_queue: "佇列",
    guide_tab_system: "系統",
    quick_launch: "快速啟動",
    active_session: "目前工作階段",
    refresh: "重新整理",
    refreshing: "重新整理中...",
    total_gamerscore: "總成就點數",
    no_achievements_cached: "尚無本地成就快取。請開啟遊戲卡片並同步成就。",
    open_full_queue: "開啟完整佇列",
    no_downloads: "目前沒有進行中或排隊的下載。",
    console_hw_profile: "主機硬體設定檔",
    runtime_logs: "執行日誌",

    hint_play_select: "啟動 / 選取",
    hint_select: "選取",
    hint_tabs: "切換分頁",
    hint_back: "返回",

    add_game_modal_title: "透過商店商品 ID 或本地目錄新增遊戲",
    download_id: "依 ID 下載",
    add_folder: "新增目錄",
    no_matching_games: "找不到符合的遊戲",
    no_matching_games_hint: "點擊「+ 新增遊戲」或在「帳戶」中登入以同步已擁有遊戲。",

    game_not_found: "找不到該遊戲。",
    unknown_publisher: "未知發行商",
    no_audit_output: "尚無稽核或驗證輸出。",
    tab_overview: "總覽",
    tab_settings: "遊戲設定",
    tab_saves: "存檔與快照",
    tab_achievements: "成就",
    tab_audit: "稽核與驗證",
    tab_logs: "即時日誌",
    pull_cloud_saves: "拉取雲端存檔",
    checkpoint: "建立快照",
    audit: "稽核",
    verify: "驗證",
    bake_shaders: "預編譯著色器",
    open_folder: "開啟目錄",
    clear_prefix: "清除前綴",
    uninstall: "解除安裝",
    confirm_uninstall: "確認解除安裝",
    title_summary: "遊戲簡介",
    no_description_hint: "尚無商店簡介快取。請同步 Xbox 帳戶庫或在商店中查詢此商品 ID。",
    install_path: "安裝路徑",
    executable: "可執行檔",
    runtime_backend: "執行後端",
    hardware_profile: "硬體設定檔",
    overlay_mode: "覆蓋層模式",
    offline_mode: "離線模式",
    cloud_sync: "雲端存檔同步",
    override_bundled: "覆蓋內建 DLL",
    disable_host_codec: "停用主機視訊解碼",
    nvidia_nvapi: "NVIDIA NVAPI",
    sign_xbl_requests: "Xbox Live 請求簽章",
    cloud_remote: "雲端位址",
    extra_args: "附加參數",
    save_settings: "儲存設定",
    cloud_saves: "雲端存檔",
    local_save_files: "個本地存檔檔案",
    synced_word: "已同步",
    not_synced_yet: "尚未同步",
    remote_label: "遠端",
    check_cloud_status: "檢查雲端狀態",
    push_local_saves: "上傳本地存檔",
    confirm_push_cloud: "確認上傳至雲端",
    open_saves_folder: "開啟存檔目錄",
    checkpoints_label: "快照",
    no_checkpoints_hint: "尚無快照。點擊上方「建立快照」以備份存檔、成就與設定檔。",
    restore: "還原",
    backups_and_conflicts: "備份與衝突",
    no_backups_hint: "尚無上傳前、還原前或衝突備份記錄。",
    files_word: "個檔案",
    sync_achievements: "同步 Xbox 成就",
    no_achievements_detail_hint: "尚無本地成就記錄。點擊「同步 Xbox 成就」從 Xbox Live 拉取。",
    unlocked_word: "已解鎖",
    audit_output_title: "稽核 / 驗證 / 著色器輸出",
    runtime_log_title: "執行日誌",
    no_runtime_output: "尚無執行輸出。",

    store_title: "Xbox 商店與已擁有庫",
    sync_account_library: "同步帳戶遊戲庫",
    syncing: "同步中...",
    store_lookup_title: "透過 Microsoft Store 商品 ID 查詢並下載",
    lookup: "查詢",
    account_titles: "帳戶遊戲",
    store_empty_hint: "請在「帳戶」頁登入並點擊「同步帳戶遊戲庫」以在此顯示你的 Xbox 遊戲。",
    store_tab_owned: "已擁有內容",
    store_tab_gamepass: "PC Game Pass",
    load_gamepass: "載入 PC Game Pass",
    loading_gamepass: "正在載入 Game Pass...",
    load_more: "載入更多",
    gamepass_hint: "瀏覽 PC Game Pass 目錄並直接下載受支援的 Windows PC 遊戲套件。",
    gamepass_badge: "Game Pass",

    pause: "暫停",
    resume: "繼續",
    retry: "重試",
    remove: "移除",
    threads_word: "執行緒",

    accounts_title: "帳戶",
    signed_in: "已登入",
    not_signed_in: "未登入",
    local_offline_profile: "本地離線設定檔",
    xodus_ready: "xodus-cli: 就緒",
    xodus_missing: "xodus-cli: 缺失",
    xsts_ready: "xsts 權杖: 就緒",
    xsts_rebuild: "xsts 權杖: 需重建 xodus-cli",
    binary_label: "程式路徑",
    sign_in_xbox: "登入 Xbox",
    refresh_token: "重新整理權杖",
    sync_library: "同步遊戲庫",
    build_xodus: "建置 / 更新 xodus-cli",
    building_xodus: "正在建置 xodus-cli...",
    sign_out: "登出",
    social_presence: "社交與線上狀態",
    refresh_social: "重新整理社交",
    signin_social_hint: "登入 Xbox 以檢視線上狀態、追蹤者與好友。",
    following: "正在追蹤",
    followers: "追蹤者",
    active_prefix: "目前遊玩",
    last_seen_prefix: "上次遊玩",
    no_friends_returned: "PeopleHub 未傳回好友清單。",
    presence_online: "線上",
    presence_away: "離開",
    presence_offline: "離線",
    presence_unknown: "未知",

    settings_title: "設定",
    default_games_dir: "預設遊戲目錄",
    save: "儲存",
    default_runtime: "預設執行後端",
    default_nvapi: "預設 NVIDIA NVAPI",
    enabled: "已啟用",
    disabled: "已停用",
    download_threads: "下載執行緒數",
    store_market: "商店區域",
    detected_proton: "已偵測到的 Proton",
    none_found: "未找到",
    external_runners: "外部啟動器整合",
    install_steam: "安裝 Steam 相容工具",
    install_heroic: "安裝 Heroic 工具",
    install_lutris: "安裝 Lutris 執行器",

    activity_logs_title: "活動與執行日誌",
    clear: "清空",

    controller_label: "遊戲控制器",
    controller_connected: "控制器",
    controller_none: "未偵測到控制器",
    controller_in_game: "遊戲中（介面導覽已暫停）",
    controller_hint_nav: "導覽選取",

    ph_search: "搜尋遊戲庫...",
    ph_product_id: "商店商品 ID（如 9SAMPLE00001）",
    ph_local_path: "/path/to/unpacked-game-dir",
    ph_games_dir: "預設遊戲目錄",
    ph_extra_args: "附加 krait-run 參數（如 --proton-log）",
    ph_cloud_remote: "雲端位址（xbox、file:///...、https://...）",

    partial_archive: "未完成安裝包",
    done_word: "已完成",
    title_id_label: "TitleId",
    product_label: "商品",
    overlay_auto: "自動",
    overlay_none: "無",
    backup_pre_push: "推送前備份",
    backup_conflict: "衝突備份",
    backup_pre_restore: "還原前備份",
    token_expired_msg: "已儲存的 XSTS 權杖已過期，請重新整理以重新連線",

    tool_audit: "匯入稽核",
    tool_verify: "檔案驗證",
    tool_cloud_pull: "雲存檔拉取",
    tool_cloud_push: "雲存檔推送",
    tool_cloud_status: "雲存檔狀態",
    tool_checkpoint: "檢查點",
    tool_checkpoint_restore: "還原檢查點",
    tool_backup_restore: "還原備份",
    tool_achievement_sync: "成就同步",
    tool_bake: "著色器預編譯",
    tool_clear_prefix: "清理前綴",
    tool_uninstall: "解除安裝",
    tool_runner: "啟動器整合",

    toast_synced_titles: "已同步 Xbox 帳戶遊戲",
    toast_sync_failed: "遊戲庫同步失敗",
    toast_xodus_built: "已建置並安裝 xodus-cli。",
    toast_xodus_build_failed: "xodus-cli 建置失敗",
    toast_catalog_found: "已找到商店商品",
    toast_catalog_failed: "商店目錄查詢失敗",
    toast_installed_prefix: "已安裝",
    toast_download_failed: "下載失敗",
    toast_download_active: "該商品已在下載中",
    toast_download_stopping: "上一個下載任務正在停止，請稍後重試。",
    toast_game_exited: "遊戲已結束",
    toast_cloud_pull_ok: "雲存檔拉取完成。",
    toast_cloud_push_ok: "雲存檔推送完成。",
    toast_cloud_status_ok: "雲存檔狀態已更新。",
    toast_checkpoint_saved: "檢查點已儲存。",
    toast_checkpoint_restored: "檢查點已還原。",
    toast_backup_restored: "備份已還原。",
    toast_achievements_synced: "Xbox 成就已同步。",
    toast_runner_installed: "啟動器整合已安裝。",
    toast_tool_running: "正在執行",
    toast_tool_failed: "失敗",
    toast_opening_login: "正在透過 xodus-cli 開啟 Xbox 登入...",
    toast_signed_in: "已登入：",
    toast_sign_in_failed: "登入失敗",
    toast_token_refreshed: "已重新整理 Xbox 權杖：",
    toast_token_refresh_failed: "權杖重新整理失敗",
    toast_signed_out: "已登出 Xbox 帳戶。",
    toast_building_xodus: "正在從子模組建置 xodus-cli...",
    toast_stop_before_action: "請先停止正在執行的遊戲。",
    toast_action_running: "該遊戲已有操作正在進行中。",
    toast_restoring_checkpoint: "正在還原檢查點",
    toast_restoring_backup: "正在還原存檔備份...",
    toast_looking_up: "正在查詢",
    toast_game_already_running: "已有另一個遊戲正在執行。",
    toast_launched: "已啟動",
    toast_launch_failed: "啟動失敗",
    toast_stopping: "正在停止",
    toast_installing_runner: "正在安裝整合",
    toast_saved_game_settings: "已儲存遊戲設定。",
    toast_saved_games_dir: "已儲存遊戲目錄。",
    toast_save_failed: "儲存失敗",
    toast_dir_not_found: "目錄不存在",
    toast_games_dir_empty: "遊戲目錄不能為空。",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locale_strings_to_expected_languages() {
        assert_eq!(
            ResolvedLanguage::from_locale_str("zh_CN.UTF-8"),
            ResolvedLanguage::ZhCn
        );
        assert_eq!(
            ResolvedLanguage::from_locale_str("zh-Hans"),
            ResolvedLanguage::ZhCn
        );
        assert_eq!(
            ResolvedLanguage::from_locale_str("zh_SG"),
            ResolvedLanguage::ZhCn
        );
        assert_eq!(
            ResolvedLanguage::from_locale_str("zh_TW.UTF-8"),
            ResolvedLanguage::ZhTw
        );
        assert_eq!(
            ResolvedLanguage::from_locale_str("zh_HK.UTF-8"),
            ResolvedLanguage::ZhTw
        );
        assert_eq!(
            ResolvedLanguage::from_locale_str("zh-Hant"),
            ResolvedLanguage::ZhTw
        );
        assert_eq!(
            ResolvedLanguage::from_locale_str("en_US.UTF-8"),
            ResolvedLanguage::En
        );
        assert_eq!(ResolvedLanguage::from_locale_str("C"), ResolvedLanguage::En);
        assert_eq!(ResolvedLanguage::from_locale_str(""), ResolvedLanguage::En);
    }

    #[test]
    fn string_tables_are_distinct_and_non_empty() {
        for lang in [
            ResolvedLanguage::En,
            ResolvedLanguage::ZhCn,
            ResolvedLanguage::ZhTw,
        ] {
            let t = lang.strings();
            assert!(!t.window_title.is_empty());
            assert!(!t.nav_games.is_empty());
            assert!(!t.nav_settings.is_empty());
            assert!(!t.nav_queue.is_empty());
            assert!(!t.nav_profile.is_empty());
            assert!(!t.ph_search.is_empty());
            assert!(!t.game_status(GameStatus::Installed).is_empty());
            assert!(!t.download_state(DownloadState::Downloading).is_empty());
            assert!(!t.filter_mode(FilterMode::Favorites).is_empty());
            assert!(!t.filter_mode(FilterMode::Supported).is_empty());
            assert!(!t.filter_mode(FilterMode::Games).is_empty());
            assert!(!t.filter_mode(FilterMode::Apps).is_empty());
            assert!(!t.filter_mode(FilterMode::Console).is_empty());
            assert!(!t.support_status(SupportStatus::Supported).is_empty());
            assert!(!t.support_status(SupportStatus::ConsoleReady).is_empty());
            assert!(!t.support_status(SupportStatus::ConsoleNeedsKey).is_empty());
            assert!(!t.support_status(SupportStatus::NotSupported).is_empty());
            assert!(!t.item_kind(ItemKind::Game).is_empty());
            assert!(!t.item_kind(ItemKind::Application).is_empty());
            assert!(!t.store_tab_owned.is_empty());
            assert!(!t.store_tab_gamepass.is_empty());
            assert!(!t.load_gamepass.is_empty());
            assert!(!t.load_more.is_empty());
            assert!(!t.sort_mode(SortMode::RecentlyPlayed).is_empty());
            assert!(!t.detail_tab(DetailTab::Achievements).is_empty());
            assert!(!t.guide_tab(GuideTab::People).is_empty());
            assert!(!t.nav_tab_top(NavTab::Home).is_empty());
            assert!(!t.toast_saved_game_settings.is_empty());
            assert!(!t.toast_save_failed.is_empty());
            assert!(!t.backup_kind_label("conflict").is_empty());
            assert!(!t.overlay_label("auto").is_empty());
            assert!(!lang.format_playtime(0).is_empty());
            assert!(!lang.format_playtime(3720).is_empty());
        }

        assert_ne!(ZH_CN.nav_games, ZH_TW.nav_games);
        assert_ne!(ZH_CN.nav_settings, ZH_TW.nav_settings);
        assert_ne!(ZH_CN.nav_queue, ZH_TW.nav_queue);
        assert_ne!(ZH_CN.nav_profile, ZH_TW.nav_profile);
        assert_eq!(ZH_CN.nav_games, "游戏");
        assert_eq!(ZH_TW.nav_games, "遊戲");
        assert_eq!(ZH_CN.nav_settings, "设置");
        assert_eq!(ZH_TW.nav_settings, "設定");
        assert_eq!(ZH_CN.nav_queue, "队列");
        assert_eq!(ZH_TW.nav_queue, "佇列");
        assert_eq!(ZH_CN.nav_profile, "账户");
        assert_eq!(ZH_TW.nav_profile, "帳戶");
        assert_eq!(ResolvedLanguage::ZhCn.bcp47(), "zh-CN");
        assert_eq!(ResolvedLanguage::ZhTw.bcp47(), "zh-TW");
        assert_eq!(
            ResolvedLanguage::ZhTw.display_catalog_languages(),
            "zh-TW,en-US"
        );
    }
}
