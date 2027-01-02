// SPDX-License-Identifier: GPL-3.0-only

use crate::controller::{
    spawn_controller_monitor, ControllerAction, ControllerEvent, ControllerHandle,
};
use crate::i18n::{Language, ResolvedLanguage};
use crate::library::{
    build_home_recent_strip, count_cik_files, discover_partial_archives, filter_and_sort,
    has_extracted_game_files, merge_libraries, scan_local_games, total_library_gamerscore,
};
use crate::lifecycle::{
    build_xodus_cli, clear_game_prefix, download_achievement_icon, fetch_account_multiplayer,
    fetch_account_social, fetch_xodus_collection, inspect_console_package, leave_active_session,
    list_checkpoints, list_save_backups, load_local_achievements, open_path_in_file_manager,
    parse_axel_progress, probe_account, probe_or_refresh_account, read_cr_lf_lines,
    refresh_account_session, restore_save_backup, run_krait_subcommand, run_xodus_login,
    run_xodus_logout, sanitize_title_id, send_friend_invite, spawn_download, spawn_game, stop_game,
    summarize_local_achievements, summarize_local_saves, uninstall_game, unix_now,
    unpack_console_package, verify_game_files, AccountMultiplayerSnapshot, AccountSocialSnapshot,
};
use crate::models::{
    format_bytes, AccountState, AchievementView, CheckpointInfo, DetailTab, DownloadJob,
    DownloadState, FilterMode, GameEntry, GameSource, GameStatus, GlobalSettings, GuideTab,
    ItemKind, LocalSaveSummary, NavTab, PerGameConfig, PlaytimeMap, PlaytimeRecord,
    RtaConnectionState, SaveBackupEntry, SortMode, SupportStatus, ViewMode,
};
use crate::storage::{
    load_downloads, load_favorites, load_game_config_for_session, load_library_cache,
    load_playtime, load_settings, save_downloads, save_favorites, save_game_config,
    save_library_cache, save_playtime, save_settings, GuiPaths,
};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{self, ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_INDIGO, ACCENT_RED};
use crate::xbox_api::{
    download_cover_art, enrich_account_library, fetch_collections_product_ids,
    fetch_display_catalog_with_languages, fetch_gamepass_pc_product_ids, fetch_store_entitlements,
    fetch_titlehub_library_with_lang,
};
use gpui::{
    div, img, prelude::*, px, rgb, rgba, Context, Entity, FocusHandle, Focusable, KeyDownEvent,
    MouseButton, ObjectFit, SharedString, Window,
};
use krait_run::proton::find_proton_dir;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const THREAD_STEPS: [u32; 10] = [1, 2, 4, 8, 12, 16, 20, 24, 28, 32];

fn format_queue_button_label(job: &DownloadJob, t: &crate::i18n::Strings) -> String {
    match job.state {
        DownloadState::Queued => t.dl_queued.to_owned(),
        DownloadState::Resolving => t.dl_resolving.to_owned(),
        DownloadState::Downloading => {
            if job.percent > 0.0 && !job.speed_text.is_empty() {
                format!(
                    "{} {:.0}% · {}",
                    t.dl_downloading, job.percent, job.speed_text
                )
            } else if job.percent > 0.0 {
                format!("{} {:.0}%", t.dl_downloading, job.percent)
            } else {
                format!("{}...", t.dl_downloading)
            }
        }
        DownloadState::Extracting => {
            if job.percent > 0.0 && job.percent < 100.0 {
                format!("{} {:.0}%", t.dl_extracting, job.percent)
            } else {
                format!("{}...", t.dl_extracting)
            }
        }
        DownloadState::Paused => {
            if job.percent > 0.0 {
                format!("{} ({:.0}%)", t.resume, job.percent)
            } else {
                t.resume.to_owned()
            }
        }
        DownloadState::Failed => t.retry.to_owned(),
        DownloadState::Completed => t.dl_completed.to_owned(),
    }
}

fn reconcile_incomplete_completed_jobs(downloads: &mut [DownloadJob]) -> bool {
    let mut changed = false;
    for job in downloads {
        if job.state == DownloadState::Completed && !has_extracted_game_files(&job.dest_dir) {
            job.state = DownloadState::Failed;
            job.percent = 0.0;
            job.speed_text.clear();
            job.eta_text.clear();
            job.error = Some("Incomplete download: no extracted game files found".to_owned());
            changed = true;
        }
    }
    changed
}

fn step_download_threads(current: u32, forward: bool) -> u32 {
    if forward {
        THREAD_STEPS
            .iter()
            .copied()
            .find(|&v| v > current)
            .unwrap_or(32)
    } else {
        THREAD_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&v| v < current)
            .unwrap_or(1)
    }
}

enum BgEvent {
    Toast(String),
    Controller(ControllerEvent),
    AccountUpdated(AccountState),
    AccountProbed(AccountState),
    LoginFinished(AccountState),
    LogoutFinished(AccountState),
    MultiplayerLoaded(Result<AccountMultiplayerSnapshot, String>),
    XvcInspected(Result<String, String>),
    XvcUnpacked(Result<PathBuf, String>),
    GamePassIdsLoaded(Result<Vec<String>, String>),
    GamePassPageLoaded(Result<Vec<GameEntry>, String>),
    GamePassCoverDownloaded {
        product_id: String,
        path: PathBuf,
    },
    LocalLibraryScanned {
        scan_seq: u64,
        local_games: Vec<GameEntry>,
        partial_archives: Vec<(String, u64)>,
        scan_dir_display: String,
    },
    GameDetailLoaded {
        game_id: String,
        checkpoints: Vec<CheckpointInfo>,
        save_summary: LocalSaveSummary,
        backups: Vec<SaveBackupEntry>,
        achievements: Vec<AchievementView>,
    },
    SocialLoaded(Result<AccountSocialSnapshot, String>),
    RemoteLibraryLoaded(Result<Vec<GameEntry>, String>),
    CoverDownloaded {
        game_id: String,
        path: PathBuf,
    },
    AchievementIconDownloaded {
        game_id: String,
        ach_id: String,
        path: PathBuf,
    },
    XodusBuildFinished {
        result: Result<String, String>,
        account: AccountState,
    },
    CatalogLookup(Result<Vec<GameEntry>, String>),
    DownloadSpawned {
        job_id: String,
        run_id: u64,
        pid: u32,
    },
    DownloadLine {
        job_id: String,
        run_id: u64,
        line: String,
    },
    DownloadFinished {
        job_id: String,
        run_id: u64,
        ok: bool,
        error: Option<String>,
    },
    GameLine {
        game_id: String,
        line: String,
    },
    GameExited {
        game_id: String,
        elapsed_secs: u64,
        exit_desc: String,
    },
    ToolOutput {
        game_id: String,
        kind: ToolKind,
        output: Result<String, String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ToolKind {
    Audit,
    Verify,
    CloudPull,
    CloudPush,
    CloudStatus,
    Checkpoint,
    CheckpointRestore,
    BackupRestore,
    AchievementSync,
    Bake,
    ClearPrefix,
    Uninstall,
    Runner,
}

struct RunningGame {
    game_id: String,
    title: String,
    stopping: bool,
    stop_flag: Arc<AtomicBool>,
    waiter: Option<thread::JoinHandle<()>>,
}

struct DownloadWorkerHandle {
    run_id: u64,
    cancel: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

pub struct KraitGuiApp {
    paths: GuiPaths,
    settings: GlobalSettings,
    favorites: HashSet<String>,
    playtime: PlaytimeMap,
    local_games: Vec<GameEntry>,
    remote_games: Vec<GameEntry>,
    games: Vec<GameEntry>,
    account: AccountState,
    downloads: Vec<DownloadJob>,
    logs: Vec<String>,
    game_logs: HashMap<String, Vec<String>>,
    audit_outputs: HashMap<String, String>,
    cloud_status_outputs: HashMap<String, String>,
    save_summaries: HashMap<String, LocalSaveSummary>,
    backups_cache: HashMap<String, Vec<SaveBackupEntry>>,
    checkpoints_cache: HashMap<String, Vec<CheckpointInfo>>,
    achievements_cache: HashMap<String, Vec<AchievementView>>,
    game_configs: HashMap<String, PerGameConfig>,
    catalog_results: Vec<GameEntry>,
    store_gamepass_tab: bool,
    gamepass_all_ids: Vec<String>,
    gamepass_entries: Vec<GameEntry>,
    gamepass_loading: bool,
    nav_tab: NavTab,
    detail_tab: DetailTab,
    selected_game_id: Option<String>,
    filter_mode: FilterMode,
    sort_mode: SortMode,
    view_mode: ViewMode,
    search_query: String,
    search_input: Entity<TextInput>,
    product_id_input: Entity<TextInput>,
    local_path_input: Entity<TextInput>,
    games_dir_input: Entity<TextInput>,
    cik_dir_input: Entity<TextInput>,
    xvc_pkg_input: Entity<TextInput>,
    xvc_cik_input: Entity<TextInput>,
    game_cik_input: Entity<TextInput>,
    extra_args_input: Entity<TextInput>,
    cloud_remote_input: Entity<TextInput>,
    show_add_modal: bool,
    add_modal_xvc_tab: bool,
    xvc_inspect_output: Option<String>,
    cik_count: usize,
    auto_synced_once: bool,
    confirm_uninstall_id: Option<String>,
    confirm_push_id: Option<String>,
    toast: Option<String>,
    proton_detected: Option<PathBuf>,
    running_game: Option<RunningGame>,
    download_cancels: HashMap<String, DownloadWorkerHandle>,
    next_job_seq: u64,
    next_run_seq: u64,
    in_flight_tools: HashSet<(String, ToolKind)>,
    root_focus: FocusHandle,
    show_guide: bool,
    guide_tab: GuideTab,
    home_focus_idx: usize,
    home_row: usize,
    home_hub_idx: usize,
    library_focus_idx: usize,
    guide_focus_idx: usize,
    settings_focus_idx: usize,
    controller_name: Option<String>,
    controller_count: usize,
    pending_title_sync: bool,
    last_clock_sec: u64,
    clock_text: String,
    last_presence_refresh: Instant,
    downloads_dirty: bool,
    last_downloads_flush: Instant,
    app_icon: Arc<gpui::Image>,
    scan_seq: u64,
    library_cache_dirty: bool,
    last_cache_flush: Instant,
    tx: Sender<BgEvent>,
    rx: Receiver<BgEvent>,
    _poller: Option<gpui::Task<()>>,
    _controller: Option<ControllerHandle>,
}

impl Drop for KraitGuiApp {
    fn drop(&mut self) {
        if self.library_cache_dirty {
            let _ = save_library_cache(&self.paths, &self.remote_games);
            self.library_cache_dirty = false;
        }
        let _ = save_downloads(&self.paths, &self.downloads);
        for h in self.download_cancels.values() {
            h.cancel.store(true, Ordering::Release);
        }
        for (_, mut h) in self.download_cancels.drain() {
            if let Some(worker) = h.worker.take() {
                let _ = worker.join();
            }
        }
        if let Some(mut rg) = self.running_game.take() {
            rg.stop_flag.store(true, Ordering::Release);
            if let Some(waiter) = rg.waiter.take() {
                let _ = waiter.join();
            }
        }
    }
}

fn current_clock_hhmmss() -> String {
    let mut now: libc::time_t = 0;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::time(&mut now);
        if libc::localtime_r(&now, &mut tm).is_null() {
            return "--:--:--".to_owned();
        }
    }
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

fn parse_start_view() -> (NavTab, bool) {
    let raw = std::env::var("KRAIT_GUI_START_VIEW")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match raw.as_str() {
        "guide" => (NavTab::Home, true),
        "library" | "games" => (NavTab::Library, false),
        "store" => (NavTab::Store, false),
        "downloads" | "queue" => (NavTab::Downloads, false),
        "accounts" | "profile" => (NavTab::Accounts, false),
        "settings" => (NavTab::Settings, false),
        "logs" => (NavTab::Logs, false),
        _ => (NavTab::Home, false),
    }
}

impl KraitGuiApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let paths = GuiPaths::from_env();
        let settings = load_settings(&paths);
        let t = ResolvedLanguage::resolve(settings.language).strings();
        let favorites = load_favorites(&paths);
        let playtime = load_playtime(&paths);
        let mut remote_games = load_library_cache(&paths);
        let remote_before = remote_games.len();
        remote_games.retain(|g| g.item_kind == ItemKind::Game);
        let library_cache_dirty = remote_games.len() != remote_before;
        let account = AccountState::default();
        let proton_detected = find_proton_dir(
            (!settings.proton_dir.trim().is_empty())
                .then(|| PathBuf::from(settings.proton_dir.trim()))
                .as_deref(),
        );
        let app_icon = Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            crate::lifecycle::KRAIT_ICON_PNG.to_vec(),
        ));
        let (tx, rx) = mpsc::channel();

        let search_input = cx.new(|cx| TextInput::new("search-input", t.ph_search, "", cx));
        cx.subscribe(&search_input, |this, _, ev: &TextInputEvent, cx| {
            let (TextInputEvent::Changed(v) | TextInputEvent::Submit(v)) = ev;
            this.search_query = v.clone();
            this.clamp_focus_indices();
            cx.notify();
        })
        .detach();

        let product_id_input =
            cx.new(|cx| TextInput::new("product-id-input", t.ph_product_id, "", cx));
        cx.subscribe(&product_id_input, |this, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Submit(v) = ev {
                this.lookup_catalog_product(v.clone(), cx);
            }
        })
        .detach();

        let local_path_input =
            cx.new(|cx| TextInput::new("local-path-input", t.ph_local_path, "", cx));

        let games_dir_default = settings.games_dir.to_string_lossy().into_owned();
        let games_dir_input =
            cx.new(|cx| TextInput::new("games-dir-input", t.ph_games_dir, games_dir_default, cx));

        let cik_dir_default = settings.cik_dir.to_string_lossy().into_owned();
        let cik_dir_input =
            cx.new(|cx| TextInput::new("cik-dir-input", t.cik_key_dir, cik_dir_default, cx));
        let cik_count = count_cik_files(&settings.cik_dir);

        let xvc_pkg_input = cx.new(|cx| TextInput::new("xvc-pkg-input", t.ph_pkg_path, "", cx));
        let xvc_cik_input = cx.new(|cx| TextInput::new("xvc-cik-input", t.ph_cik_path, "", cx));
        let game_cik_input = cx.new(|cx| TextInput::new("game-cik-input", t.ph_cik_path, "", cx));

        let extra_args_input =
            cx.new(|cx| TextInput::new("extra-args-input", t.ph_extra_args, "", cx));

        let cloud_remote_input =
            cx.new(|cx| TextInput::new("cloud-remote-input", t.ph_cloud_remote, "", cx));

        let loaded_downloads = load_downloads(&paths);
        let max_job_id = loaded_downloads
            .iter()
            .filter_map(|j| j.id.strip_prefix("job-")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);

        let (start_tab, start_guide) = parse_start_view();
        let root_focus = cx.focus_handle();
        let clock_text = current_clock_hhmmss();

        let mut app = Self {
            paths,
            settings,
            favorites,
            playtime,
            local_games: Vec::new(),
            remote_games,
            games: Vec::new(),
            account,
            downloads: loaded_downloads,
            logs: vec!["Krait Console Dashboard initialized.".to_owned()],
            game_logs: HashMap::new(),
            audit_outputs: HashMap::new(),
            cloud_status_outputs: HashMap::new(),
            save_summaries: HashMap::new(),
            backups_cache: HashMap::new(),
            checkpoints_cache: HashMap::new(),
            achievements_cache: HashMap::new(),
            game_configs: HashMap::new(),
            catalog_results: Vec::new(),
            store_gamepass_tab: false,
            gamepass_all_ids: Vec::new(),
            gamepass_entries: Vec::new(),
            gamepass_loading: false,
            nav_tab: start_tab,
            detail_tab: DetailTab::Overview,
            selected_game_id: None,
            filter_mode: FilterMode::All,
            sort_mode: SortMode::TitleAsc,
            view_mode: ViewMode::Grid,
            search_query: String::new(),
            search_input,
            product_id_input,
            local_path_input,
            games_dir_input,
            cik_dir_input,
            xvc_pkg_input,
            xvc_cik_input,
            game_cik_input,
            extra_args_input,
            cloud_remote_input,
            show_add_modal: false,
            add_modal_xvc_tab: false,
            xvc_inspect_output: None,
            cik_count,
            auto_synced_once: false,
            confirm_uninstall_id: None,
            confirm_push_id: None,
            toast: None,
            proton_detected,
            running_game: None,
            download_cancels: HashMap::new(),
            next_job_seq: max_job_id + 1,
            next_run_seq: 1,
            in_flight_tools: HashSet::new(),
            root_focus,
            show_guide: start_guide,
            guide_tab: GuideTab::Home,
            home_focus_idx: 0,
            home_row: 0,
            home_hub_idx: 0,
            library_focus_idx: 0,
            guide_focus_idx: 0,
            settings_focus_idx: 0,
            controller_name: None,
            controller_count: 0,
            pending_title_sync: false,
            last_clock_sec: unix_now(),
            clock_text,
            last_presence_refresh: Instant::now(),
            downloads_dirty: false,
            last_downloads_flush: Instant::now(),
            app_icon,
            scan_seq: 0,
            library_cache_dirty,
            last_cache_flush: Instant::now(),
            tx,
            rx,
            _poller: None,
            _controller: None,
        };

        let tx_pad = app.tx.clone();
        app._controller = Some(spawn_controller_monitor(move |ev| {
            let _ = tx_pad.send(BgEvent::Controller(ev));
        }));

        let tx_probe = app.tx.clone();
        let data_dir_probe = app.settings.data_dir.clone();
        thread::spawn(move || {
            let _ = tx_probe.send(BgEvent::AccountProbed(probe_or_refresh_account(
                &data_dir_probe,
            )));
        });

        app.rebuild_merged();
        app.refresh_local_library();
        app.spawn_missing_cover_fetches();

        let poller = cx.spawn(async move |this, cx| loop {
            let delay_ms = this
                .read_with(cx, |app, _| {
                    if app.running_game.is_some()
                        || app.downloads.iter().any(|d| d.state.is_active())
                        || !app.in_flight_tools.is_empty()
                        || app.controller_count > 0
                    {
                        33
                    } else {
                        150
                    }
                })
                .unwrap_or(150);
            cx.background_executor()
                .timer(Duration::from_millis(delay_ms))
                .await;
            let alive = this
                .update(cx, |app, cx| {
                    if app.drain_events(cx) {
                        cx.notify();
                    }
                })
                .is_ok();
            if !alive {
                break;
            }
        });
        app._poller = Some(poller);
        app
    }

    fn push_log(&mut self, line: impl Into<String>) {
        self.logs.push(line.into());
        if self.logs.len() > 400 {
            let drop = self.logs.len() - 400;
            self.logs.drain(0..drop);
        }
    }

    fn scan_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.settings.games_dir.clone()];
        dirs.extend(self.settings.extra_scan_dirs.iter().cloned());
        dirs
    }

    fn rebuild_merged(&mut self) {
        let running_id = self.running_game.as_ref().map(|r| r.game_id.as_str());
        self.games = merge_libraries(
            self.local_games.clone(),
            self.remote_games.clone(),
            &self.favorites,
            &self.playtime,
            running_id,
        );
        // Populate local achievement summaries and active download badges.
        for g in &mut self.games {
            let (unlocked, total, gs) =
                summarize_local_achievements(&g.title_id, &self.settings.data_dir);
            if total > 0 {
                g.achievements_unlocked = unlocked;
                g.achievements_total = total;
                g.gamerscore = gs;
            }
        }
        // Apply active download state badges.
        for job in &self.downloads {
            if let Some(g) = self.games.iter_mut().find(|g| {
                g.product_id
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(&job.product_id))
                    || g.id.eq_ignore_ascii_case(&job.product_id)
            }) {
                match job.state {
                    DownloadState::Queued | DownloadState::Resolving => {
                        g.status = GameStatus::Queued;
                    }
                    DownloadState::Downloading => g.status = GameStatus::Downloading,
                    DownloadState::Extracting => g.status = GameStatus::Extracting,
                    _ => {}
                }
            }
        }
        self.clamp_focus_indices();
    }

    fn clamp_focus_indices(&mut self) {
        let recent_len = build_home_recent_strip(&self.games, self.running_id(), 8).len();
        self.home_focus_idx = self.home_focus_idx.min(recent_len);
        let lib_len = filter_and_sort(
            &self.games,
            &self.search_query,
            self.filter_mode,
            self.sort_mode,
        )
        .len();
        if lib_len == 0 {
            self.library_focus_idx = 0;
        } else {
            self.library_focus_idx = self.library_focus_idx.min(lib_len - 1);
        }
    }

    fn is_game_running(&self, game_id: &str) -> bool {
        self.running_game
            .as_ref()
            .is_some_and(|r| r.game_id == game_id)
    }

    fn persist_or_toast(&mut self, res: Result<(), String>) -> bool {
        match res {
            Ok(()) => true,
            Err(e) => {
                let prefix = self.lang().strings().toast_save_failed;
                let msg = format!("{prefix}: {e}");
                self.push_log(msg.clone());
                self.toast = Some(msg);
                false
            }
        }
    }

    fn tool_label(&self, kind: ToolKind) -> &'static str {
        let t = self.lang().strings();
        match kind {
            ToolKind::Audit => t.tool_audit,
            ToolKind::Verify => t.tool_verify,
            ToolKind::CloudPull => t.tool_cloud_pull,
            ToolKind::CloudPush => t.tool_cloud_push,
            ToolKind::CloudStatus => t.tool_cloud_status,
            ToolKind::Checkpoint => t.tool_checkpoint,
            ToolKind::CheckpointRestore => t.tool_checkpoint_restore,
            ToolKind::BackupRestore => t.tool_backup_restore,
            ToolKind::AchievementSync => t.tool_achievement_sync,
            ToolKind::Bake => t.tool_bake,
            ToolKind::ClearPrefix => t.tool_clear_prefix,
            ToolKind::Uninstall => t.tool_uninstall,
            ToolKind::Runner => t.tool_runner,
        }
    }

    fn refresh_local_library(&mut self) {
        self.scan_seq = self.scan_seq.wrapping_add(1);
        let scan_seq = self.scan_seq;
        let dirs = self.scan_dirs();
        let games_dir = self.settings.games_dir.clone();
        let scan_dir_display = games_dir.display().to_string();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let local_games = scan_local_games(&dirs);
            let partial_archives = discover_partial_archives(&games_dir);
            let _ = tx.send(BgEvent::LocalLibraryScanned {
                scan_seq,
                local_games,
                partial_archives,
                scan_dir_display,
            });
        });
    }

    fn apply_partial_downloads(&mut self, partials: Vec<(String, u64)>) {
        let partial_prefix = self.lang().strings().partial_archive;
        let mut changed = false;
        for (pid, size) in partials {
            if self
                .local_games
                .iter()
                .any(|g| g.product_id.as_deref() == Some(pid.as_str()))
            {
                continue;
            }
            if let Some(existing) = self
                .downloads
                .iter_mut()
                .find(|d| d.product_id.eq_ignore_ascii_case(&pid))
            {
                if existing.state == DownloadState::Paused
                    && existing.eta_text.is_empty()
                    && size > 0
                {
                    existing.eta_text = format_bytes(size);
                    changed = true;
                }
                continue;
            }
            let job_id = format!("job-{}", self.next_job_seq);
            self.next_job_seq += 1;
            self.downloads.push(DownloadJob {
                id: job_id,
                product_id: pid.clone(),
                title: format!("{partial_prefix} ({pid})"),
                market: self.settings.default_market.clone(),
                dest_dir: self.settings.games_dir.join(&pid),
                threads: self.settings.download_threads,
                state: DownloadState::Paused,
                percent: 0.0,
                speed_text: String::new(),
                eta_text: format_bytes(size),
                pid: None,
                active_run_id: 0,
                logs: vec!["Resumable .msixvc.st state file detected.".to_owned()],
                error: None,
            });
            changed = true;
        }
        let done_word = self.lang().strings().done_word.to_owned();
        // Reconcile persisted jobs whose title is already installed locally.
        for job in &mut self.downloads {
            if job.state != DownloadState::Completed
                && !job.state.is_active()
                && self.local_games.iter().any(|g| {
                    g.product_id
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(&job.product_id))
                })
            {
                job.state = DownloadState::Completed;
                job.percent = 100.0;
                job.speed_text.clear();
                job.eta_text = done_word.clone();
                changed = true;
            }
        }
        if reconcile_incomplete_completed_jobs(&mut self.downloads) {
            changed = true;
        }
        if changed {
            self.persist_downloads();
        }
    }

    fn persist_downloads(&mut self) {
        let res = save_downloads(&self.paths, &self.downloads);
        self.persist_or_toast(res);
    }

    fn spawn_game_detail_load(&self, game_id: String, title_id: String) {
        let data_dir = self.settings.data_dir.clone();
        let icons_dir = self.paths.achievement_icons_dir();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let checkpoints = list_checkpoints(&title_id, &data_dir);
            let save_summary = summarize_local_saves(&title_id, &data_dir);
            let backups = list_save_backups(&title_id, &data_dir);
            let achievements = load_local_achievements(&title_id, &data_dir, Some(&icons_dir));
            let _ = tx.send(BgEvent::GameDetailLoaded {
                game_id,
                checkpoints,
                save_summary,
                backups,
                achievements,
            });
        });
    }

    fn drain_events(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        let now_sec = unix_now();
        if now_sec != self.last_clock_sec {
            self.last_clock_sec = now_sec;
            let now_clock = current_clock_hhmmss();
            if now_clock != self.clock_text {
                self.clock_text = now_clock;
                changed = true;
            }
        }
        if self.account.signed_in && self.last_presence_refresh.elapsed() >= Duration::from_secs(60)
        {
            self.last_presence_refresh = Instant::now();
            if self
                .account
                .token_expires_epoch
                .is_some_and(|exp| now_sec >= exp)
            {
                let tx_ref = self.tx.clone();
                let data_dir = self.settings.data_dir.clone();
                thread::spawn(move || {
                    let _ =
                        tx_ref.send(BgEvent::AccountUpdated(probe_or_refresh_account(&data_dir)));
                });
            } else {
                self.spawn_account_social_fetch();
                self.spawn_account_multiplayer_fetch();
            }
        }
        while let Ok(ev) = self.rx.try_recv() {
            let mut ev_changed = true;
            match ev {
                BgEvent::Toast(msg) => {
                    self.push_log(msg.clone());
                    self.toast = Some(msg);
                }
                BgEvent::Controller(cev) => match cev {
                    ControllerEvent::Connected { name, count } => {
                        self.controller_name = Some(name.clone());
                        self.controller_count = count;
                        self.push_log(format!("Controller connected: {name} ({count})"));
                    }
                    ControllerEvent::Disconnected { count } => {
                        self.controller_count = count;
                        if count == 0 {
                            self.controller_name = None;
                        }
                        self.push_log(format!("Controller disconnected ({count} remaining)"));
                    }
                    ControllerEvent::Action(act) => {
                        if self.running_game.is_none() {
                            self.handle_controller_action(act, cx);
                        }
                    }
                },
                BgEvent::AccountUpdated(mut acc) => {
                    let was_signed_in = self.account.signed_in;
                    if acc.signed_in && was_signed_in && acc.xuid == self.account.xuid {
                        acc.social_summary = self.account.social_summary.clone();
                        acc.presence = self.account.presence.clone();
                        acc.friends = self.account.friends.clone();
                        acc.loading_social = self.account.loading_social;
                    }
                    self.account = acc;
                    if self.account.signed_in && !was_signed_in {
                        for (id, cfg) in &mut self.game_configs {
                            if !self.paths.game_config_file(id).is_file() {
                                cfg.offline = false;
                                cfg.cloud_sync = true;
                            }
                        }
                    }
                    if self.account.signed_in
                        && (!was_signed_in
                            || (self.account.social_summary.is_none()
                                && !self.account.loading_social))
                    {
                        self.spawn_account_social_fetch();
                        self.spawn_account_multiplayer_fetch();
                    }
                }
                BgEvent::LoginFinished(acc) => {
                    self.account = acc;
                    if self.account.signed_in {
                        for (id, cfg) in &mut self.game_configs {
                            if !self.paths.game_config_file(id).is_file() {
                                cfg.offline = false;
                                cfg.cloud_sync = true;
                                cfg.live_multiplayer = self.settings.enable_rta_multiplayer;
                                cfg.auth_sign = self.settings.enable_rta_multiplayer;
                            }
                        }
                        self.spawn_account_social_fetch();
                        self.spawn_account_multiplayer_fetch();
                        self.auto_synced_once = true;
                        self.sync_account_library(cx);
                    }
                }
                BgEvent::AccountProbed(acc) => {
                    let was_signed_in = self.account.signed_in;
                    self.account = acc;
                    if self.account.signed_in && !was_signed_in {
                        for (id, cfg) in &mut self.game_configs {
                            if !self.paths.game_config_file(id).is_file() {
                                cfg.offline = false;
                                cfg.cloud_sync = true;
                                cfg.live_multiplayer = self.settings.enable_rta_multiplayer;
                                cfg.auth_sign = self.settings.enable_rta_multiplayer;
                            }
                        }
                        self.spawn_account_social_fetch();
                        self.spawn_account_multiplayer_fetch();
                        if !self.auto_synced_once {
                            self.auto_synced_once = true;
                            self.sync_account_library(cx);
                        }
                    }
                }
                BgEvent::MultiplayerLoaded(res) => match res {
                    Ok(snap) => {
                        self.account.rta_state = snap.rta_state;
                        self.account.pending_invites = snap.pending_invites;
                        self.account.joinable_handles = snap.joinable_handles;
                    }
                    Err(e) => {
                        self.account.rta_state = RtaConnectionState::Offline;
                        self.push_log(format!("Multiplayer refresh failed: {e}"));
                    }
                },
                BgEvent::XvcInspected(res) => match res {
                    Ok(report) => {
                        self.xvc_inspect_output = Some(report);
                        self.push_log("Inspected retail console package.");
                    }
                    Err(e) => {
                        self.xvc_inspect_output = Some(format!("ERROR: {e}"));
                        self.toast = Some(e);
                    }
                },
                BgEvent::XvcUnpacked(res) => match res {
                    Ok(dest) => {
                        self.show_add_modal = false;
                        self.xvc_inspect_output = None;
                        self.toast =
                            Some(format!("Unpacked console package to {}", dest.display()));
                        self.push_log(format!("Unpacked console package to {}.", dest.display()));
                        self.reload_cik_count();
                        self.refresh_local_library();
                    }
                    Err(e) => {
                        self.xvc_inspect_output = Some(format!("ERROR: {e}"));
                        self.toast = Some(format!("Unpack failed: {e}"));
                        self.push_log(format!("Console package unpack failed: {e}"));
                    }
                },
                BgEvent::GamePassIdsLoaded(res) => match res {
                    Ok(ids) => {
                        let total = ids.len();
                        self.gamepass_all_ids = ids;
                        self.push_log(format!("Loaded {total} PC Game Pass catalog ID(s)."));
                        self.spawn_gamepass_page(0);
                    }
                    Err(e) => {
                        self.gamepass_loading = false;
                        self.toast = Some(format!("Game Pass load failed: {e}"));
                        self.push_log(format!("Game Pass catalog failed: {e}"));
                    }
                },
                BgEvent::GamePassPageLoaded(res) => {
                    self.gamepass_loading = false;
                    match res {
                        Ok(entries) => {
                            let covers: Vec<(String, String)> = entries
                                .iter()
                                .filter_map(|e| {
                                    Some((
                                        e.product_id.clone().unwrap_or_else(|| e.id.clone()),
                                        e.cover_url.clone()?,
                                    ))
                                })
                                .collect();
                            for e in entries {
                                if e.item_kind != ItemKind::Game {
                                    continue;
                                }
                                if !self
                                    .gamepass_entries
                                    .iter()
                                    .any(|x| x.product_id == e.product_id)
                                {
                                    self.gamepass_entries.push(e);
                                }
                            }
                            self.spawn_gamepass_covers(covers);
                        }
                        Err(e) => {
                            self.toast = Some(format!("Game Pass metadata failed: {e}"));
                            self.push_log(format!("Game Pass metadata failed: {e}"));
                        }
                    }
                }
                BgEvent::GamePassCoverDownloaded { product_id, path } => {
                    for e in &mut self.gamepass_entries {
                        if e.product_id.as_deref() == Some(product_id.as_str())
                            || e.id == product_id
                        {
                            e.cover_path = Some(path.clone());
                        }
                    }
                }
                BgEvent::LogoutFinished(acc) => {
                    self.account = acc;
                    self.remote_games.clear();
                    self.auto_synced_once = false;
                    self.library_cache_dirty = false;
                    let res = save_library_cache(&self.paths, &self.remote_games);
                    self.persist_or_toast(res);
                    self.rebuild_merged();
                    self.toast = Some(self.lang().strings().toast_signed_out.to_owned());
                }
                BgEvent::LocalLibraryScanned {
                    scan_seq,
                    local_games,
                    partial_archives,
                    scan_dir_display,
                } => {
                    if scan_seq == self.scan_seq {
                        let count = local_games.len();
                        self.local_games = local_games;
                        self.apply_partial_downloads(partial_archives);
                        self.rebuild_merged();
                        self.push_log(format!(
                            "Scanned {count} local title(s) in {scan_dir_display}."
                        ));
                    }
                }
                BgEvent::GameDetailLoaded {
                    game_id,
                    checkpoints,
                    save_summary,
                    backups,
                    achievements,
                } => {
                    if let Some(g) = self.games.iter().find(|g| g.id == game_id) {
                        self.spawn_achievement_icon_fetches(
                            game_id.clone(),
                            g.title_id.clone(),
                            &achievements,
                        );
                    }
                    self.checkpoints_cache.insert(game_id.clone(), checkpoints);
                    self.save_summaries.insert(game_id.clone(), save_summary);
                    self.backups_cache.insert(game_id.clone(), backups);
                    self.achievements_cache.insert(game_id, achievements);
                }
                BgEvent::SocialLoaded(res) => {
                    self.account.loading_social = false;
                    match res {
                        Ok((summary, presence, friends)) => {
                            self.account.social_summary = Some(summary);
                            self.account.presence = Some(presence);
                            self.account.friends = friends;
                        }
                        Err(e) => {
                            self.push_log(format!("Social refresh failed: {e}"));
                        }
                    }
                }
                BgEvent::RemoteLibraryLoaded(res) => {
                    self.account.syncing = false;
                    match res {
                        Ok(entries) => {
                            let count = entries.len();
                            self.remote_games = entries;
                            self.library_cache_dirty = false;
                            let save_res = save_library_cache(&self.paths, &self.remote_games);
                            self.persist_or_toast(save_res);
                            self.rebuild_merged();
                            let prefix = self.lang().strings().toast_synced_titles;
                            self.toast = Some(format!("{prefix}: {count}"));
                            self.push_log(format!("Synced {count} Xbox account title(s)."));
                            self.spawn_missing_cover_fetches();
                        }
                        Err(e) => {
                            self.account.last_error = Some(e.clone());
                            let prefix = self.lang().strings().toast_sync_failed;
                            self.toast = Some(format!("{prefix}: {e}"));
                            self.push_log(format!("Library sync failed: {e}"));
                        }
                    }
                }
                BgEvent::CoverDownloaded { game_id, path } => {
                    for g in &mut self.remote_games {
                        if g.id == game_id || g.product_id.as_deref() == Some(game_id.as_str()) {
                            g.cover_path = Some(path.clone());
                        }
                    }
                    self.rebuild_merged();
                    self.library_cache_dirty = true;
                }
                BgEvent::AchievementIconDownloaded {
                    game_id,
                    ach_id,
                    path,
                } => {
                    if let Some(list) = self.achievements_cache.get_mut(&game_id) {
                        for a in list.iter_mut() {
                            if a.id == ach_id {
                                a.icon_path = Some(path.clone());
                            }
                        }
                    }
                }
                BgEvent::XodusBuildFinished {
                    result,
                    mut account,
                } => {
                    self.account.building_xodus = false;
                    if account.signed_in
                        && self.account.signed_in
                        && account.xuid == self.account.xuid
                    {
                        account.social_summary = self.account.social_summary.clone();
                        account.presence = self.account.presence.clone();
                        account.friends = self.account.friends.clone();
                        account.loading_social = self.account.loading_social;
                    }
                    self.account = account;
                    match result {
                        Ok(out) => {
                            self.push_log(out);
                            self.toast = Some(self.lang().strings().toast_xodus_built.to_owned());
                        }
                        Err(e) => {
                            self.push_log(format!("xodus-cli build error: {e}"));
                            let prefix = self.lang().strings().toast_xodus_build_failed;
                            self.toast = Some(format!("{prefix}: {e}"));
                        }
                    }
                }
                BgEvent::CatalogLookup(res) => match res {
                    Ok(entries) => {
                        let prefix = self.lang().strings().toast_catalog_found;
                        self.toast = Some(format!("{prefix}: {}", entries.len()));
                        self.catalog_results = entries;
                    }
                    Err(e) => {
                        let prefix = self.lang().strings().toast_catalog_failed;
                        self.toast = Some(format!("{prefix}: {e}"));
                        self.push_log(format!("Catalog lookup failed: {e}"));
                    }
                },
                BgEvent::DownloadSpawned {
                    job_id,
                    run_id,
                    pid,
                } => {
                    if let Some(job) = self.downloads.iter_mut().find(|j| j.id == job_id) {
                        if job.active_run_id == run_id && job.state != DownloadState::Paused {
                            job.pid = Some(pid);
                            if job.state == DownloadState::Queued {
                                job.state = DownloadState::Resolving;
                            }
                        }
                    }
                    self.rebuild_merged();
                }
                BgEvent::DownloadLine {
                    job_id,
                    run_id,
                    line,
                } => {
                    let mut state_transition: Option<(String, GameStatus)> = None;
                    if let Some(job) = self.downloads.iter_mut().find(|j| j.id == job_id) {
                        if job.active_run_id == run_id {
                            let prev_state = job.state;
                            let prev_pct = job.percent;
                            let prev_speed = job.speed_text.clone();
                            let prev_eta = job.eta_text.clone();
                            let p = parse_axel_progress(&line);
                            if let Some(pct) = p.percent {
                                job.percent = pct;
                                if job.state != DownloadState::Paused {
                                    job.state = DownloadState::Downloading;
                                }
                            }
                            if let Some(sp) = p.speed_text {
                                if job.state != DownloadState::Paused {
                                    job.speed_text = sp;
                                }
                            }
                            if let Some(eta) = p.eta_text {
                                job.eta_text = eta;
                            }
                            if p.extracting && job.state != DownloadState::Paused {
                                job.state = DownloadState::Extracting;
                            }
                            if job.state != prev_state
                                || (job.percent - prev_pct).abs() >= 0.1
                                || job.speed_text != prev_speed
                                || job.eta_text != prev_eta
                            {
                                self.downloads_dirty = true;
                            }
                            if !line.trim().is_empty() && !line.trim().starts_with('[') {
                                job.logs.push(line);
                                if job.logs.len() > 200 {
                                    let d = job.logs.len() - 200;
                                    job.logs.drain(0..d);
                                }
                            }
                            if job.state != prev_state {
                                let mapped = match job.state {
                                    DownloadState::Queued | DownloadState::Resolving => {
                                        Some(GameStatus::Queued)
                                    }
                                    DownloadState::Downloading => Some(GameStatus::Downloading),
                                    DownloadState::Extracting => Some(GameStatus::Extracting),
                                    _ => None,
                                };
                                if let Some(gs) = mapped {
                                    state_transition = Some((job.product_id.clone(), gs));
                                }
                            }
                        }
                    }
                    if let Some((pid, gs)) = state_transition {
                        if let Some(g) = self.games.iter_mut().find(|g| {
                            g.product_id
                                .as_deref()
                                .is_some_and(|p| p.eq_ignore_ascii_case(&pid))
                                || g.id.eq_ignore_ascii_case(&pid)
                        }) {
                            g.status = gs;
                        }
                    }
                }
                BgEvent::DownloadFinished {
                    job_id,
                    run_id,
                    ok,
                    error,
                } => {
                    if self
                        .download_cancels
                        .get(&job_id)
                        .is_some_and(|h| h.run_id == run_id)
                    {
                        self.download_cancels.remove(&job_id);
                    }
                    let t = self.lang().strings();
                    let done_word = t.done_word;
                    let installed_prefix = t.toast_installed_prefix;
                    let fail_prefix = t.toast_download_failed;
                    if let Some(job) = self.downloads.iter_mut().find(|j| j.id == job_id) {
                        if job.active_run_id == run_id {
                            job.pid = None;
                            if job.state == DownloadState::Paused {
                                // Kept paused by user.
                            } else if ok {
                                job.state = DownloadState::Completed;
                                job.percent = 100.0;
                                job.speed_text.clear();
                                job.eta_text = done_word.to_owned();
                                self.toast = Some(format!("{installed_prefix} {}", job.title));
                            } else {
                                job.state = DownloadState::Failed;
                                job.error = error.clone();
                                self.toast = Some(format!(
                                    "{fail_prefix} ({}): {}",
                                    job.product_id,
                                    error.unwrap_or_default()
                                ));
                            }
                        }
                    }
                    self.persist_downloads();
                    self.refresh_local_library();
                }
                BgEvent::GameLine { game_id, line } => {
                    let viewing_logs = self.nav_tab == NavTab::Logs
                        || (self.selected_game_id.as_deref() == Some(game_id.as_str())
                            && self.detail_tab == DetailTab::Logs);
                    self.push_log(format!("[{game_id}] {line}"));
                    let list = self.game_logs.entry(game_id).or_default();
                    list.push(line);
                    if list.len() > 300 {
                        let d = list.len() - 300;
                        list.drain(0..d);
                    }
                    if !viewing_logs {
                        ev_changed = false;
                    }
                }
                BgEvent::GameExited {
                    game_id,
                    elapsed_secs,
                    exit_desc,
                } => {
                    if self
                        .running_game
                        .as_ref()
                        .is_some_and(|r| r.game_id == game_id)
                    {
                        self.running_game = None;
                        self.account.active_session = None;
                    }
                    let rec = self
                        .playtime
                        .entry(game_id.clone())
                        .or_insert(PlaytimeRecord {
                            total_secs: 0,
                            last_played_epoch: 0,
                        });
                    rec.total_secs = rec.total_secs.saturating_add(elapsed_secs);
                    rec.last_played_epoch = unix_now();
                    let pt_res = save_playtime(&self.paths, &self.playtime);
                    self.push_log(format!(
                        "Game {game_id} exited ({exit_desc}, played {elapsed_secs}s)."
                    ));
                    if self.persist_or_toast(pt_res) {
                        let prefix = self.lang().strings().toast_game_exited;
                        self.toast = Some(format!("{prefix} ({exit_desc})."));
                    }
                    self.rebuild_merged();
                }
                BgEvent::ToolOutput {
                    game_id,
                    kind,
                    output,
                } => {
                    self.in_flight_tools.remove(&(game_id.clone(), kind));
                    match output {
                        Ok(text) => {
                            self.push_log(text.clone());
                            match kind {
                                ToolKind::Audit | ToolKind::Verify | ToolKind::Bake => {
                                    self.audit_outputs.insert(game_id, text);
                                    self.detail_tab = DetailTab::Audit;
                                }
                                ToolKind::CloudPull
                                | ToolKind::CloudPush
                                | ToolKind::CloudStatus
                                | ToolKind::Checkpoint
                                | ToolKind::CheckpointRestore
                                | ToolKind::BackupRestore => {
                                    if matches!(
                                        kind,
                                        ToolKind::CloudPull
                                            | ToolKind::CloudPush
                                            | ToolKind::CloudStatus
                                            | ToolKind::CheckpointRestore
                                            | ToolKind::BackupRestore
                                    ) {
                                        self.cloud_status_outputs.insert(game_id.clone(), text);
                                        self.detail_tab = DetailTab::Saves;
                                    }
                                    if matches!(kind, ToolKind::CloudPush) {
                                        self.confirm_push_id = None;
                                    }
                                    let t = self.lang().strings();
                                    let label = match kind {
                                        ToolKind::CloudPull => t.toast_cloud_pull_ok,
                                        ToolKind::CloudPush => t.toast_cloud_push_ok,
                                        ToolKind::CloudStatus => t.toast_cloud_status_ok,
                                        ToolKind::CheckpointRestore => t.toast_checkpoint_restored,
                                        ToolKind::BackupRestore => t.toast_backup_restored,
                                        _ => t.toast_checkpoint_saved,
                                    };
                                    self.toast = Some(label.to_owned());
                                    if let Some(g) = self.games.iter().find(|g| g.id == game_id) {
                                        self.spawn_game_detail_load(game_id, g.title_id.clone());
                                    }
                                }
                                ToolKind::AchievementSync => {
                                    if let Some(g) = self.games.iter().find(|g| g.id == game_id) {
                                        self.spawn_game_detail_load(game_id, g.title_id.clone());
                                    }
                                    self.rebuild_merged();
                                    self.detail_tab = DetailTab::Achievements;
                                    self.toast = Some(
                                        self.lang().strings().toast_achievements_synced.to_owned(),
                                    );
                                }
                                ToolKind::ClearPrefix => {
                                    self.toast = Some(text);
                                }
                                ToolKind::Uninstall => {
                                    self.toast = Some(text);
                                    self.selected_game_id = None;
                                    self.confirm_uninstall_id = None;
                                    self.refresh_local_library();
                                }
                                ToolKind::Runner => {
                                    self.toast = Some(
                                        self.lang().strings().toast_runner_installed.to_owned(),
                                    );
                                }
                            }
                        }
                        Err(e) => {
                            let label = self.tool_label(kind);
                            let fail_word = self.lang().strings().toast_tool_failed;
                            self.push_log(format!("{label} error: {e}"));
                            self.toast = Some(format!("{label} {fail_word}: {e}"));
                            if matches!(kind, ToolKind::Audit | ToolKind::Verify | ToolKind::Bake) {
                                self.audit_outputs.insert(game_id, format!("ERROR:\n{e}"));
                            } else if matches!(
                                kind,
                                ToolKind::CloudPull | ToolKind::CloudPush | ToolKind::CloudStatus
                            ) {
                                if matches!(kind, ToolKind::CloudPush) {
                                    self.confirm_push_id = None;
                                }
                                self.cloud_status_outputs
                                    .insert(game_id, format!("ERROR:\n{e}"));
                                self.detail_tab = DetailTab::Saves;
                            }
                        }
                    }
                }
            }
            changed |= ev_changed;
        }
        if self.downloads_dirty && self.last_downloads_flush.elapsed() >= Duration::from_secs(10) {
            self.downloads_dirty = false;
            self.last_downloads_flush = Instant::now();
            self.persist_downloads();
        }
        if self.library_cache_dirty && self.last_cache_flush.elapsed() >= Duration::from_secs(1) {
            self.library_cache_dirty = false;
            self.last_cache_flush = Instant::now();
            let save_res = save_library_cache(&self.paths, &self.remote_games);
            self.persist_or_toast(save_res);
        }
        changed
    }

    fn spawn_achievement_icon_fetches(
        &self,
        game_id: String,
        title_id: String,
        achs: &[AchievementView],
    ) {
        let missing: Vec<(String, String)> = achs
            .iter()
            .filter(|a| a.icon_path.is_none())
            .filter_map(|a| a.icon_url.as_ref().map(|u| (a.id.clone(), u.clone())))
            .collect();
        if missing.is_empty() {
            return;
        }
        let icons_dir = self.paths.achievement_icons_dir();
        let tx = self.tx.clone();
        thread::spawn(move || {
            for (ach_id, url) in missing {
                if let Ok(path) = download_achievement_icon(&url, &icons_dir, &title_id, &ach_id) {
                    let _ = tx.send(BgEvent::AchievementIconDownloaded {
                        game_id: game_id.clone(),
                        ach_id,
                        path,
                    });
                }
            }
        });
    }

    fn spawn_account_social_fetch(&mut self) {
        if !self.account.signed_in || self.account.loading_social {
            return;
        }
        self.account.loading_social = true;
        let data_dir = self.settings.data_dir.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = fetch_account_social(&data_dir);
            let _ = tx.send(BgEvent::SocialLoaded(res));
        });
    }

    fn spawn_account_multiplayer_fetch(&mut self) {
        if !self.account.signed_in {
            return;
        }
        let data_dir = self.settings.data_dir.clone();
        let rta_enabled = self.settings.enable_rta_multiplayer;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = fetch_account_multiplayer(&data_dir, rta_enabled);
            let _ = tx.send(BgEvent::MultiplayerLoaded(res));
        });
    }

    fn reload_cik_count(&mut self) {
        self.cik_count = count_cik_files(&self.settings.cik_dir);
        for g in &mut self.remote_games {
            crate::xbox_api::classify_entry_support(g, self.cik_count);
        }
        self.rebuild_merged();
    }

    fn trigger_inspect_xvc(&mut self, cx: &mut Context<Self>) {
        let pkg = self.xvc_pkg_input.read(cx).value().trim().to_owned();
        if pkg.is_empty() {
            return;
        }
        let cik_raw = self.xvc_cik_input.read(cx).value().trim().to_owned();
        let fallback = self.settings.cik_dir.clone();
        let tx = self.tx.clone();
        self.xvc_inspect_output = Some("Inspecting package...".to_owned());
        thread::spawn(move || {
            let cik_opt = (!cik_raw.is_empty()).then(|| PathBuf::from(cik_raw));
            let res = inspect_console_package(
                PathBuf::from(pkg).as_path(),
                cik_opt.as_deref(),
                &fallback,
            );
            let _ = tx.send(BgEvent::XvcInspected(res));
        });
        cx.notify();
    }

    fn spawn_gamepass_covers(&self, items: Vec<(String, String)>) {
        if items.is_empty() {
            return;
        }
        let worker_count = items.len().min(6);
        let queue = Arc::new(Mutex::new(VecDeque::from(items)));
        let covers_dir = self.paths.covers_dir.clone();
        for _ in 0..worker_count {
            let q = Arc::clone(&queue);
            let dir_c = covers_dir.clone();
            let tx = self.tx.clone();
            thread::spawn(move || loop {
                let next = match q.lock() {
                    Ok(mut g) => g.pop_front(),
                    Err(_) => None,
                };
                let Some((pid, url)) = next else {
                    break;
                };
                if let Ok(path) = download_cover_art(&url, &dir_c, &pid) {
                    let _ = tx.send(BgEvent::GamePassCoverDownloaded {
                        product_id: pid,
                        path,
                    });
                }
            });
        }
    }

    fn spawn_gamepass_page(&mut self, offset: usize) {
        let slice: Vec<String> = self
            .gamepass_all_ids
            .iter()
            .skip(offset)
            .take(40)
            .cloned()
            .collect();
        if slice.is_empty() {
            self.gamepass_loading = false;
            return;
        }
        self.gamepass_loading = true;
        let market = self.settings.default_market.clone();
        let catalog_langs = self.lang().display_catalog_languages();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = fetch_display_catalog_with_languages(&slice, &market, catalog_langs);
            let _ = tx.send(BgEvent::GamePassPageLoaded(res));
        });
    }

    fn load_gamepass_catalog(&mut self, cx: &mut Context<Self>) {
        if self.gamepass_loading {
            return;
        }
        if !self.gamepass_all_ids.is_empty() {
            if self.gamepass_entries.is_empty() {
                self.spawn_gamepass_page(0);
                cx.notify();
            }
            return;
        }
        self.gamepass_loading = true;
        let market = self.settings.default_market.clone();
        let bcp47 = self.lang().bcp47().to_ascii_lowercase();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = fetch_gamepass_pc_product_ids(&market, &bcp47);
            let _ = tx.send(BgEvent::GamePassIdsLoaded(res));
        });
        cx.notify();
    }

    fn load_more_gamepass(&mut self, cx: &mut Context<Self>) {
        if self.gamepass_loading || self.gamepass_entries.len() >= self.gamepass_all_ids.len() {
            return;
        }
        let offset = self.gamepass_entries.len();
        self.spawn_gamepass_page(offset);
        cx.notify();
    }

    fn trigger_unpack_xvc(&mut self, cx: &mut Context<Self>) {
        let pkg = self.xvc_pkg_input.read(cx).value().trim().to_owned();
        if pkg.is_empty() {
            return;
        }
        let cik_raw = self.xvc_cik_input.read(cx).value().trim().to_owned();
        let fallback = self.settings.cik_dir.clone();
        let games_dir = self.settings.games_dir.clone();
        let tx = self.tx.clone();
        self.xvc_inspect_output = Some("Extracting console package...".to_owned());
        thread::spawn(move || {
            let cik_opt = (!cik_raw.is_empty()).then(|| PathBuf::from(cik_raw));
            let res = unpack_console_package(
                PathBuf::from(pkg).as_path(),
                &games_dir,
                cik_opt.as_deref(),
                &fallback,
            );
            let _ = tx.send(BgEvent::XvcUnpacked(res));
        });
        cx.notify();
    }

    fn spawn_missing_cover_fetches(&self) {
        let pending: VecDeque<(String, String)> = self
            .remote_games
            .iter()
            .filter(|g| g.cover_path.as_ref().is_none_or(|p| !p.is_file()))
            .filter_map(|g| g.cover_url.as_ref().map(|u| (g.id.clone(), u.clone())))
            .collect();
        if pending.is_empty() {
            return;
        }
        let worker_count = pending.len().min(6);
        let queue = Arc::new(Mutex::new(pending));
        let covers_dir = self.paths.covers_dir.clone();
        for _ in 0..worker_count {
            let q = Arc::clone(&queue);
            let dir_c = covers_dir.clone();
            let tx = self.tx.clone();
            thread::spawn(move || loop {
                let item = match q.lock() {
                    Ok(mut guard) => guard.pop_front(),
                    Err(_) => None,
                };
                let Some((gid, url_c)) = item else {
                    break;
                };
                if let Ok(path) = download_cover_art(&url_c, &dir_c, &gid) {
                    let _ = tx.send(BgEvent::CoverDownloaded { game_id: gid, path });
                }
            });
        }
    }

    fn selected_game(&self) -> Option<&GameEntry> {
        let id = self.selected_game_id.as_deref()?;
        self.games.iter().find(|g| g.id == id)
    }

    fn ensure_game_config(&mut self, game_id: &str) -> PerGameConfig {
        if let Some(cfg) = self.game_configs.get(game_id) {
            return cfg.clone();
        }
        let cfg = load_game_config_for_session(
            &self.paths,
            game_id,
            &self.settings,
            self.account.signed_in,
        );
        self.game_configs.insert(game_id.to_owned(), cfg.clone());
        cfg
    }

    fn open_game_detail(&mut self, game_id: String, cx: &mut Context<Self>) {
        let cfg = self.ensure_game_config(&game_id);
        self.extra_args_input
            .update(cx, |i, cx| i.set_value(cfg.extra_args.clone(), cx));
        self.cloud_remote_input
            .update(cx, |i, cx| i.set_value(cfg.cloud_remote.clone(), cx));
        self.game_cik_input
            .update(cx, |i, cx| i.set_value(cfg.cik_path.clone(), cx));
        if let Some(g) = self.games.iter().find(|g| g.id == game_id) {
            self.spawn_game_detail_load(game_id.clone(), g.title_id.clone());
        }
        self.selected_game_id = Some(game_id);
        self.detail_tab = DetailTab::Overview;
        self.confirm_uninstall_id = None;
        self.confirm_push_id = None;
        cx.notify();
    }

    fn toggle_favorite(&mut self, game_id: &str, cx: &mut Context<Self>) {
        let mut keys = vec![game_id.to_owned()];
        if let Some(entry) = self.games.iter().find(|g| g.id == game_id) {
            if !entry.id.is_empty() && !keys.contains(&entry.id) {
                keys.push(entry.id.clone());
            }
            if !entry.title_id.is_empty()
                && entry.title_id != "00000000"
                && !keys.contains(&entry.title_id)
            {
                keys.push(entry.title_id.clone());
            }
            if let Some(ref pid) = entry.product_id {
                if !pid.is_empty() && !keys.contains(pid) {
                    keys.push(pid.clone());
                }
            }
        }
        if keys.iter().any(|k| self.favorites.contains(k)) {
            for k in &keys {
                self.favorites.remove(k);
            }
        } else {
            self.favorites.insert(game_id.to_owned());
        }
        let fav_res = save_favorites(&self.paths, &self.favorites);
        self.persist_or_toast(fav_res);
        self.rebuild_merged();
        cx.notify();
    }

    fn start_login(&mut self, cx: &mut Context<Self>) {
        let data_dir = self.settings.data_dir.clone();
        let tx = self.tx.clone();
        let t = self.lang().strings();
        let opening_msg = t.toast_opening_login.to_owned();
        let signed_in_prefix = t.toast_signed_in;
        let sign_in_failed_prefix = t.toast_sign_in_failed;
        self.toast = Some(opening_msg);
        self.push_log("Launching xodus-cli login...");
        thread::spawn(move || match run_xodus_login(&data_dir) {
            Ok(sess) => {
                let _ = tx.send(BgEvent::Toast(format!(
                    "{signed_in_prefix} {}",
                    sess.gamertag
                )));
                let _ = tx.send(BgEvent::LoginFinished(probe_account(&data_dir)));
            }
            Err(e) => {
                let _ = tx.send(BgEvent::Toast(format!("{sign_in_failed_prefix}: {e}")));
                let mut st = probe_account(&data_dir);
                st.last_error = Some(e);
                let _ = tx.send(BgEvent::AccountUpdated(st));
            }
        });
        cx.notify();
    }

    fn refresh_token(&mut self, cx: &mut Context<Self>) {
        let data_dir = self.settings.data_dir.clone();
        let tx = self.tx.clone();
        let t = self.lang().strings();
        let ok_prefix = t.toast_token_refreshed;
        let err_prefix = t.toast_token_refresh_failed;
        thread::spawn(move || match refresh_account_session(&data_dir) {
            Ok(sess) => {
                let _ = tx.send(BgEvent::Toast(format!("{ok_prefix} {}", sess.gamertag)));
                let _ = tx.send(BgEvent::AccountUpdated(probe_account(&data_dir)));
            }
            Err(e) => {
                let _ = tx.send(BgEvent::Toast(format!("{err_prefix}: {e}")));
            }
        });
        cx.notify();
    }

    fn logout_account(&mut self, cx: &mut Context<Self>) {
        let data_dir = self.settings.data_dir.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = run_xodus_logout(&data_dir);
            let _ = tx.send(BgEvent::LogoutFinished(probe_account(&data_dir)));
        });
        cx.notify();
    }

    fn trigger_build_xodus(&mut self, cx: &mut Context<Self>) {
        if self.account.building_xodus {
            return;
        }
        self.account.building_xodus = true;
        self.toast = Some(self.lang().strings().toast_building_xodus.to_owned());
        let data_dir = self.settings.data_dir.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = build_xodus_cli();
            let account = probe_account(&data_dir);
            let _ = tx.send(BgEvent::XodusBuildFinished { result, account });
        });
        cx.notify();
    }

    fn restore_checkpoint(&mut self, game_id: String, name: String, cx: &mut Context<Self>) {
        if self.is_game_running(&game_id) {
            self.toast = Some(self.lang().strings().toast_stop_before_action.to_owned());
            cx.notify();
            return;
        }
        if !self
            .in_flight_tools
            .insert((game_id.clone(), ToolKind::CheckpointRestore))
        {
            self.toast = Some(self.lang().strings().toast_action_running.to_owned());
            cx.notify();
            return;
        }
        let Some(entry) = self.games.iter().find(|g| g.id == game_id).cloned() else {
            self.in_flight_tools
                .remove(&(game_id, ToolKind::CheckpointRestore));
            return;
        };
        let data_dir = self.settings.data_dir.clone();
        let tx = self.tx.clone();
        let prefix = self.lang().strings().toast_restoring_checkpoint;
        self.toast = Some(format!("{prefix} {name}..."));
        thread::spawn(move || {
            let output = run_krait_subcommand(&[
                "checkpoint".to_owned(),
                entry.title_id,
                "--restore".to_owned(),
                "--name".to_owned(),
                name,
                "--data-dir".to_owned(),
                data_dir.to_string_lossy().into_owned(),
            ]);
            let _ = tx.send(BgEvent::ToolOutput {
                game_id,
                kind: ToolKind::CheckpointRestore,
                output,
            });
        });
        cx.notify();
    }

    fn restore_backup(&mut self, game_id: String, backup_path: PathBuf, cx: &mut Context<Self>) {
        if self.is_game_running(&game_id) {
            self.toast = Some(self.lang().strings().toast_stop_before_action.to_owned());
            cx.notify();
            return;
        }
        if !self
            .in_flight_tools
            .insert((game_id.clone(), ToolKind::BackupRestore))
        {
            self.toast = Some(self.lang().strings().toast_action_running.to_owned());
            cx.notify();
            return;
        }
        let Some(entry) = self.games.iter().find(|g| g.id == game_id).cloned() else {
            self.in_flight_tools
                .remove(&(game_id, ToolKind::BackupRestore));
            return;
        };
        let data_dir = self.settings.data_dir.clone();
        let tx = self.tx.clone();
        self.toast = Some(self.lang().strings().toast_restoring_backup.to_owned());
        thread::spawn(move || {
            let output = restore_save_backup(&backup_path, &entry.title_id, &data_dir);
            let _ = tx.send(BgEvent::ToolOutput {
                game_id,
                kind: ToolKind::BackupRestore,
                output,
            });
        });
        cx.notify();
    }

    fn lang(&self) -> ResolvedLanguage {
        ResolvedLanguage::resolve(self.settings.language)
    }

    fn apply_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.settings.language = language;
        let _ = save_settings(&self.paths, &self.settings);
        let t = ResolvedLanguage::resolve(language).strings();
        self.search_input
            .update(cx, |i, cx| i.set_placeholder(t.ph_search, cx));
        self.product_id_input
            .update(cx, |i, cx| i.set_placeholder(t.ph_product_id, cx));
        self.local_path_input
            .update(cx, |i, cx| i.set_placeholder(t.ph_local_path, cx));
        self.games_dir_input
            .update(cx, |i, cx| i.set_placeholder(t.ph_games_dir, cx));
        self.extra_args_input
            .update(cx, |i, cx| i.set_placeholder(t.ph_extra_args, cx));
        self.cloud_remote_input
            .update(cx, |i, cx| i.set_placeholder(t.ph_cloud_remote, cx));
        self.cik_dir_input
            .update(cx, |i, cx| i.set_placeholder(t.cik_key_dir, cx));
        self.xvc_pkg_input
            .update(cx, |i, cx| i.set_placeholder(t.ph_pkg_path, cx));
        self.xvc_cik_input
            .update(cx, |i, cx| i.set_placeholder(t.ph_cik_path, cx));
        self.game_cik_input
            .update(cx, |i, cx| i.set_placeholder(t.ph_cik_path, cx));
        self.pending_title_sync = true;
        cx.notify();
    }

    fn set_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_language(language, cx);
        let t = ResolvedLanguage::resolve(language).strings();
        window.set_window_title(t.window_title);
        self.pending_title_sync = false;
    }

    fn sync_account_library(&mut self, cx: &mut Context<Self>) {
        if self.account.syncing {
            return;
        }
        let data_dir = self.settings.data_dir.clone();
        let market = self.settings.default_market.clone();
        let lang = self.lang();
        let catalog_langs = lang.display_catalog_languages();
        let titlehub_lang = lang.bcp47();
        let cik_count = self.cik_count;
        let tx = self.tx.clone();
        self.account.syncing = true;
        self.push_log("Syncing Xbox account games...");
        thread::spawn(move || {
            let xbl = match krait_run::msixvc::load_xodus_session(&data_dir)
                .filter(|s| !s.is_expired(unix_now()) && s.xuid != 0 && !s.token.is_empty())
            {
                Some(cached) => cached,
                None => match refresh_account_session(&data_dir) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = tx.send(BgEvent::RemoteLibraryLoaded(Err(e)));
                        return;
                    }
                },
            };
            let _ = tx.send(BgEvent::AccountUpdated(probe_account(&data_dir)));
            let mut combined =
                match fetch_titlehub_library_with_lang(xbl.xuid, &xbl.token, titlehub_lang) {
                    Ok(list) => list,
                    Err(e) => {
                        let _ = tx.send(BgEvent::RemoteLibraryLoaded(Err(e)));
                        return;
                    }
                };
            // Best-effort MSA Store collection (xodus-cli collection) for all owned games.
            let mut extra_pids: Vec<String> = Vec::new();
            if let Ok(col_items) = fetch_xodus_collection(&market) {
                for item in col_items {
                    let kind = item.product_kind.to_ascii_lowercase();
                    if (kind.is_empty() || kind == "game")
                        && !extra_pids
                            .iter()
                            .any(|x| x.eq_ignore_ascii_case(&item.product_id))
                    {
                        extra_pids.push(item.product_id);
                    }
                }
            }
            // Best-effort licensing inventory + Collections v7 lookup for unplayed owned games & apps.
            if let Ok(lic) = crate::lifecycle::fetch_xsts_for_party("http://licensing.xboxlive.com")
            {
                if let Ok(inv_pids) = fetch_store_entitlements(&lic.token) {
                    for p in inv_pids {
                        if !extra_pids.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                            extra_pids.push(p);
                        }
                    }
                }
                if let Ok(col_pids) = fetch_collections_product_ids(xbl.xuid, &lic.token, &market) {
                    for p in col_pids {
                        if !extra_pids.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                            extra_pids.push(p);
                        }
                    }
                }
            }
            if !extra_pids.is_empty() {
                let missing: Vec<String> = extra_pids
                    .into_iter()
                    .filter(|p| {
                        !combined.iter().any(|g| {
                            g.product_id
                                .as_deref()
                                .is_some_and(|gp| gp.eq_ignore_ascii_case(p))
                        })
                    })
                    .collect();
                if let Ok(extra) =
                    fetch_display_catalog_with_languages(&missing, &market, catalog_langs)
                {
                    for mut e in extra {
                        e.source = GameSource::XboxAccount;
                        combined.push(e);
                    }
                }
            }
            let mut enriched = enrich_account_library(combined, &market, catalog_langs, cik_count);
            enriched.retain(|e| e.item_kind == ItemKind::Game);
            let _ = tx.send(BgEvent::RemoteLibraryLoaded(Ok(enriched)));
        });
        cx.notify();
    }

    fn lookup_catalog_product(&mut self, raw_id: String, cx: &mut Context<Self>) {
        let pid = raw_id.trim().to_ascii_uppercase();
        if pid.is_empty() {
            return;
        }
        let market = self.settings.default_market.clone();
        let catalog_langs = self.lang().display_catalog_languages();
        let tx = self.tx.clone();
        let prefix = self.lang().strings().toast_looking_up;
        self.toast = Some(format!("{prefix} {pid} ({market})..."));
        thread::spawn(move || {
            let res = fetch_display_catalog_with_languages(&[pid], &market, catalog_langs);
            let _ = tx.send(BgEvent::CatalogLookup(res));
        });
        cx.notify();
    }

    fn start_download(&mut self, product_id: String, title: String, cx: &mut Context<Self>) {
        let pid = product_id.trim().to_ascii_uppercase();
        if pid.is_empty() {
            return;
        }
        if self
            .downloads
            .iter()
            .any(|d| d.product_id.eq_ignore_ascii_case(&pid) && d.state.is_active())
        {
            let prefix = self.lang().strings().toast_download_active;
            self.toast = Some(format!("{prefix}: {pid}"));
            self.nav_tab = NavTab::Downloads;
            cx.notify();
            return;
        }
        if self.downloads.iter().any(|d| {
            d.product_id.eq_ignore_ascii_case(&pid) && self.download_cancels.contains_key(&d.id)
        }) {
            self.toast = Some(self.lang().strings().toast_download_stopping.to_owned());
            self.nav_tab = NavTab::Downloads;
            cx.notify();
            return;
        }
        let market = self.settings.default_market.clone();
        let games_dir = self.settings.games_dir.clone();
        let threads = self.settings.download_threads;
        let run_id = self.next_run_seq;
        self.next_run_seq += 1;

        let job_id = if let Some(existing) = self
            .downloads
            .iter_mut()
            .find(|d| d.product_id.eq_ignore_ascii_case(&pid) && !d.state.is_active())
        {
            existing.state = DownloadState::Resolving;
            existing.error = None;
            existing.pid = None;
            existing.threads = threads;
            existing.market = market.clone();
            existing.dest_dir = games_dir.join(&pid);
            existing.active_run_id = run_id;
            existing.id.clone()
        } else {
            let id = format!("job-{}", self.next_job_seq);
            self.next_job_seq += 1;
            self.downloads.push(DownloadJob {
                id: id.clone(),
                product_id: pid.clone(),
                title: title.clone(),
                market: market.clone(),
                dest_dir: games_dir.join(&pid),
                threads,
                state: DownloadState::Resolving,
                percent: 0.0,
                speed_text: String::new(),
                eta_text: String::new(),
                pid: None,
                active_run_id: run_id,
                logs: vec![format!("Starting download for {pid} ({market})...")],
                error: None,
            });
            id
        };

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel_flag);
        if self.nav_tab != NavTab::Store {
            self.nav_tab = NavTab::Downloads;
        }
        self.persist_downloads();
        self.rebuild_merged();

        let tx = self.tx.clone();
        let worker_job_id = job_id.clone();
        let worker = thread::spawn(move || {
            let job_id = worker_job_id;
            if worker_cancel.load(Ordering::Acquire) {
                let _ = tx.send(BgEvent::DownloadFinished {
                    job_id,
                    run_id,
                    ok: false,
                    error: Some("cancelled".to_owned()),
                });
                return;
            }
            let mut child = match spawn_download(&pid, &market, &games_dir, threads) {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(BgEvent::DownloadFinished {
                        job_id,
                        run_id,
                        ok: false,
                        error: Some(e),
                    });
                    return;
                }
            };
            let child_pid = child.id();
            let _ = tx.send(BgEvent::DownloadSpawned {
                job_id: job_id.clone(),
                run_id,
                pid: child_pid,
            });
            let out_handle = child.stdout.take().map(|stdout| {
                let tx_o = tx.clone();
                let jid = job_id.clone();
                thread::spawn(move || {
                    let mut last_progress = Instant::now()
                        .checked_sub(Duration::from_millis(100))
                        .unwrap_or_else(Instant::now);
                    let mut pending_progress: Option<String> = None;
                    read_cr_lf_lines(stdout, 4096, |line| {
                        if line.starts_with('[') {
                            if last_progress.elapsed() >= Duration::from_millis(100) {
                                last_progress = Instant::now();
                                pending_progress = None;
                                let _ = tx_o.send(BgEvent::DownloadLine {
                                    job_id: jid.clone(),
                                    run_id,
                                    line,
                                });
                            } else {
                                pending_progress = Some(line);
                            }
                        } else {
                            if let Some(last) = pending_progress.take() {
                                let _ = tx_o.send(BgEvent::DownloadLine {
                                    job_id: jid.clone(),
                                    run_id,
                                    line: last,
                                });
                            }
                            let _ = tx_o.send(BgEvent::DownloadLine {
                                job_id: jid.clone(),
                                run_id,
                                line,
                            });
                        }
                    });
                    if let Some(last) = pending_progress.take() {
                        let _ = tx_o.send(BgEvent::DownloadLine {
                            job_id: jid,
                            run_id,
                            line: last,
                        });
                    }
                })
            });
            let dest_dir = games_dir.join(&pid);
            let last_stderr: Arc<std::sync::Mutex<Option<String>>> =
                Arc::new(std::sync::Mutex::new(None));
            let err_handle = child.stderr.take().map(|stderr| {
                let tx_e = tx.clone();
                let jid = job_id.clone();
                let last_stderr_c = Arc::clone(&last_stderr);
                thread::spawn(move || {
                    read_cr_lf_lines(stderr, 4096, |line| {
                        let trimmed = line.trim();
                        if !trimmed.is_empty() {
                            if let Ok(mut g) = last_stderr_c.lock() {
                                *g = Some(trimmed.to_owned());
                            }
                        }
                        let _ = tx_e.send(BgEvent::DownloadLine {
                            job_id: jid.clone(),
                            run_id,
                            line,
                        });
                    });
                })
            });
            let mut killed = false;
            let wait_res = loop {
                match child.try_wait() {
                    Ok(Some(st)) => break Ok(st),
                    Err(e) => break Err(e),
                    Ok(None) => {
                        if worker_cancel.load(Ordering::Acquire) && !killed {
                            crate::lifecycle::kill_process_group(child_pid);
                            killed = true;
                        }
                        thread::sleep(Duration::from_millis(50));
                    }
                }
            };
            if let Some(h) = out_handle {
                let _ = h.join();
            }
            if let Some(h) = err_handle {
                let _ = h.join();
            }
            let last_err_msg = last_stderr.lock().ok().and_then(|mut g| g.take());
            match wait_res {
                Ok(st) if st.success() => {
                    if has_extracted_game_files(&dest_dir) {
                        let _ = tx.send(BgEvent::DownloadFinished {
                            job_id,
                            run_id,
                            ok: true,
                            error: None,
                        });
                    } else {
                        let msg = last_err_msg.unwrap_or_else(|| {
                            "No game files were extracted (check account entitlement or logs)"
                                .to_owned()
                        });
                        let _ = tx.send(BgEvent::DownloadFinished {
                            job_id,
                            run_id,
                            ok: false,
                            error: Some(msg),
                        });
                    }
                }
                Ok(st) => {
                    let msg = match last_err_msg {
                        Some(m) => format!("{m} ({st})"),
                        None => format!("exited with {st}"),
                    };
                    let _ = tx.send(BgEvent::DownloadFinished {
                        job_id,
                        run_id,
                        ok: false,
                        error: Some(msg),
                    });
                }
                Err(e) => {
                    let _ = tx.send(BgEvent::DownloadFinished {
                        job_id,
                        run_id,
                        ok: false,
                        error: Some(e.to_string()),
                    });
                }
            }
        });
        self.download_cancels.insert(
            job_id,
            DownloadWorkerHandle {
                run_id,
                cancel: cancel_flag,
                worker: Some(worker),
            },
        );
        cx.notify();
    }

    fn pause_download(&mut self, job_id: &str, cx: &mut Context<Self>) {
        if let Some(handle) = self.download_cancels.get(job_id) {
            handle.cancel.store(true, Ordering::Release);
        }
        if let Some(job) = self.downloads.iter_mut().find(|j| j.id == job_id) {
            job.pid = None;
            job.state = DownloadState::Paused;
            job.speed_text.clear();
            job.logs
                .push("Paused (partial .msixvc.st preserved for resume).".to_owned());
        }
        self.persist_downloads();
        self.rebuild_merged();
        cx.notify();
    }

    fn remove_download(&mut self, job_id: &str, cx: &mut Context<Self>) {
        if let Some(handle) = self.download_cancels.get(job_id) {
            handle.cancel.store(true, Ordering::Release);
        }
        if let Some(idx) = self.downloads.iter().position(|j| j.id == job_id) {
            self.downloads.remove(idx);
        }
        self.persist_downloads();
        self.rebuild_merged();
        cx.notify();
    }

    fn launch_selected(&mut self, game_id: String, cx: &mut Context<Self>) {
        if self.running_game.is_some() {
            self.toast = Some(self.lang().strings().toast_game_already_running.to_owned());
            cx.notify();
            return;
        }
        let Some(entry) = self.games.iter().find(|g| g.id == game_id).cloned() else {
            return;
        };
        let cfg = self.ensure_game_config(&game_id);
        let globals = self.settings.clone();
        let tx = self.tx.clone();
        self.game_logs.insert(game_id.clone(), Vec::new());

        match spawn_game(&entry, &cfg, &globals) {
            Ok(mut child) => {
                let pid = child.id();
                let started = unix_now();
                let pdir = if !cfg.proton_dir.trim().is_empty() {
                    cfg.proton_dir.clone()
                } else {
                    globals.proton_dir.clone()
                };
                let stop_flag = Arc::new(AtomicBool::new(false));
                let waiter_stop = Arc::clone(&stop_flag);
                let title_id = entry.title_id.clone();
                let game_title = entry.title.clone();
                let data_dir = globals.data_dir.clone();
                let runtime = cfg.runtime.clone();

                let out_handle = child.stdout.take().map(|stdout| {
                    let t = tx.clone();
                    let gid = game_id.clone();
                    thread::spawn(move || {
                        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                            let _ = t.send(BgEvent::GameLine {
                                game_id: gid.clone(),
                                line,
                            });
                        }
                    })
                });
                let err_handle = child.stderr.take().map(|stderr| {
                    let t = tx.clone();
                    let gid = game_id.clone();
                    thread::spawn(move || {
                        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                            let _ = t.send(BgEvent::GameLine {
                                game_id: gid.clone(),
                                line,
                            });
                        }
                    })
                });
                let waiter_gid = game_id.clone();
                let waiter_tid = title_id.clone();
                let waiter = thread::spawn(move || {
                    let mut stopped = false;
                    let desc = loop {
                        match child.try_wait() {
                            Ok(Some(st)) => break st.to_string(),
                            Err(e) => break e.to_string(),
                            Ok(None) => {
                                if waiter_stop.load(Ordering::Acquire) && !stopped {
                                    stop_game(pid, &waiter_tid, &data_dir, &runtime, &pdir);
                                    stopped = true;
                                }
                                thread::sleep(Duration::from_millis(50));
                            }
                        }
                    };
                    if let Some(h) = out_handle {
                        let _ = h.join();
                    }
                    if let Some(h) = err_handle {
                        let _ = h.join();
                    }
                    if !stopped {
                        crate::lifecycle::cleanup_stale_mem_overlays();
                    }
                    let elapsed = unix_now().saturating_sub(started);
                    let _ = tx.send(BgEvent::GameExited {
                        game_id: waiter_gid,
                        elapsed_secs: elapsed,
                        exit_desc: desc,
                    });
                });
                self.running_game = Some(RunningGame {
                    game_id,
                    title: game_title.clone(),
                    stopping: false,
                    stop_flag,
                    waiter: Some(waiter),
                });
                if entry.multiplayer_capable && cfg.live_multiplayer && self.account.signed_in {
                    self.account.active_session = Some(krait_cloud::XboxActiveSession {
                        title_id: entry.title_id.clone(),
                        title_name: game_title,
                        session_ref: krait_cloud::MpsdSessionRef::default(),
                        handle_id: None,
                        players_count: 1,
                        max_players: 4,
                        visibility: "Open".to_owned(),
                    });
                }
                let prefix = self.lang().strings().toast_launched;
                self.toast = Some(format!("{prefix} {}", entry.title));
                self.rebuild_merged();
            }
            Err(e) => {
                let prefix = self.lang().strings().toast_launch_failed;
                self.toast = Some(format!("{prefix}: {e}"));
                self.push_log(format!("Launch failed for {}: {e}", entry.title));
            }
        }
        cx.notify();
    }

    fn stop_running(&mut self, cx: &mut Context<Self>) {
        let stop_title = if let Some(ref mut rg) = self.running_game {
            if rg.stopping {
                return;
            }
            rg.stopping = true;
            rg.stop_flag.store(true, Ordering::Release);
            Some(rg.title.clone())
        } else {
            None
        };
        if let Some(title) = stop_title {
            let prefix = self.lang().strings().toast_stopping;
            self.toast = Some(format!("{prefix} {title}..."));
            self.account.active_session = None;
            self.rebuild_merged();
        }
        cx.notify();
    }

    fn run_game_tool(&mut self, game_id: String, kind: ToolKind, cx: &mut Context<Self>) {
        if matches!(
            kind,
            ToolKind::Uninstall | ToolKind::ClearPrefix | ToolKind::CloudPull | ToolKind::CloudPush
        ) && self.is_game_running(&game_id)
        {
            self.toast = Some(self.lang().strings().toast_stop_before_action.to_owned());
            cx.notify();
            return;
        }
        if !self.in_flight_tools.insert((game_id.clone(), kind)) {
            self.toast = Some(self.lang().strings().toast_action_running.to_owned());
            cx.notify();
            return;
        }
        if kind == ToolKind::Uninstall {
            self.confirm_uninstall_id = None;
        }
        let Some(entry) = self.games.iter().find(|g| g.id == game_id).cloned() else {
            self.in_flight_tools.remove(&(game_id, kind));
            return;
        };
        let cfg = self.ensure_game_config(&game_id);
        let data_dir = self.settings.data_dir.clone();
        let tx = self.tx.clone();
        let running_prefix = self.lang().strings().toast_tool_running;
        let label = self.tool_label(kind);
        self.toast = Some(format!("{running_prefix} {label}..."));

        thread::spawn(move || {
            let output = match kind {
                ToolKind::Audit => match entry.install_dir {
                    Some(ref d) => run_krait_subcommand(&[
                        "audit".to_owned(),
                        d.to_string_lossy().into_owned(),
                    ]),
                    None => Err("game not installed".to_owned()),
                },
                ToolKind::Verify => match entry.install_dir {
                    Some(ref d) => verify_game_files(d),
                    None => Err("game not installed".to_owned()),
                },
                ToolKind::Bake => match entry.install_dir {
                    Some(ref d) => run_krait_subcommand(&[
                        "bake".to_owned(),
                        d.to_string_lossy().into_owned(),
                        "--data-dir".to_owned(),
                        data_dir.to_string_lossy().into_owned(),
                    ]),
                    None => Err("game not installed".to_owned()),
                },
                ToolKind::CloudPull => {
                    let target = entry
                        .install_dir
                        .as_ref()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_else(|| entry.title_id.clone());
                    let policy = if cfg.sync_conflict.trim().eq_ignore_ascii_case("newer") {
                        "newest"
                    } else {
                        cfg.sync_conflict.trim()
                    };
                    let mut args = vec![
                        "sync".to_owned(),
                        target,
                        "--pull".to_owned(),
                        "--data-dir".to_owned(),
                        data_dir.to_string_lossy().into_owned(),
                        format!("--conflict={policy}"),
                    ];
                    if !cfg.cloud_remote.trim().is_empty() {
                        args.push("--remote".to_owned());
                        args.push(cfg.cloud_remote.trim().to_owned());
                    }
                    run_krait_subcommand(&args)
                }
                ToolKind::CloudPush => {
                    let target = entry
                        .install_dir
                        .as_ref()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_else(|| entry.title_id.clone());
                    let policy = if cfg.sync_conflict.trim().eq_ignore_ascii_case("newer") {
                        "newest"
                    } else {
                        cfg.sync_conflict.trim()
                    };
                    let mut args = vec![
                        "sync".to_owned(),
                        target,
                        "--push".to_owned(),
                        "--allow-cloud-write".to_owned(),
                        "--data-dir".to_owned(),
                        data_dir.to_string_lossy().into_owned(),
                        format!("--conflict={policy}"),
                    ];
                    if !cfg.cloud_remote.trim().is_empty() {
                        args.push("--remote".to_owned());
                        args.push(cfg.cloud_remote.trim().to_owned());
                    }
                    run_krait_subcommand(&args)
                }
                ToolKind::CloudStatus => {
                    let target = entry
                        .install_dir
                        .as_ref()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_else(|| entry.title_id.clone());
                    let mut args = vec![
                        "sync".to_owned(),
                        target,
                        "--status".to_owned(),
                        "--data-dir".to_owned(),
                        data_dir.to_string_lossy().into_owned(),
                    ];
                    if !cfg.cloud_remote.trim().is_empty() {
                        args.push("--remote".to_owned());
                        args.push(cfg.cloud_remote.trim().to_owned());
                    }
                    run_krait_subcommand(&args)
                }
                ToolKind::Checkpoint => {
                    let snap = format!("snap_{}", unix_now());
                    run_krait_subcommand(&[
                        "checkpoint".to_owned(),
                        entry.title_id.clone(),
                        "--save".to_owned(),
                        "--name".to_owned(),
                        snap,
                        "--data-dir".to_owned(),
                        data_dir.to_string_lossy().into_owned(),
                    ])
                }
                ToolKind::AchievementSync => {
                    let target = entry
                        .install_dir
                        .as_ref()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_else(|| entry.title_id.clone());
                    run_krait_subcommand(&[
                        "achievements".to_owned(),
                        target,
                        "--sync".to_owned(),
                        "--no-notifications".to_owned(),
                        "--data-dir".to_owned(),
                        data_dir.to_string_lossy().into_owned(),
                    ])
                }
                ToolKind::CheckpointRestore | ToolKind::BackupRestore => {
                    Err("use the Restore button in the Saves tab".to_owned())
                }
                ToolKind::ClearPrefix => clear_game_prefix(&entry.title_id, &data_dir),
                ToolKind::Uninstall => match entry.install_dir {
                    Some(ref d) => uninstall_game(d, &entry.title_id, &data_dir, true),
                    None => Err("game not installed".to_owned()),
                },
                ToolKind::Runner => Err("use Settings -> Runner Integrations".to_owned()),
            };
            let _ = tx.send(BgEvent::ToolOutput {
                game_id,
                kind,
                output,
            });
        });
        cx.notify();
    }

    fn install_runner(&mut self, which: &'static str, cx: &mut Context<Self>) {
        let key = ("__runner__".to_owned(), ToolKind::Runner);
        if !self.in_flight_tools.insert(key.clone()) {
            self.toast = Some(self.lang().strings().toast_action_running.to_owned());
            cx.notify();
            return;
        }
        let tx = self.tx.clone();
        let prefix = self.lang().strings().toast_installing_runner;
        self.toast = Some(format!("{prefix}: {which}"));
        thread::spawn(move || {
            let output = run_krait_subcommand(&[which.to_owned()]);
            let _ = tx.send(BgEvent::ToolOutput {
                game_id: key.0,
                kind: ToolKind::Runner,
                output,
            });
        });
        cx.notify();
    }

    fn save_current_game_cfg(&mut self, game_id: &str, cx: &mut Context<Self>) {
        let extra = self.extra_args_input.read(cx).value().to_owned();
        let cloud = self.cloud_remote_input.read(cx).value().to_owned();
        let cik_path = self.game_cik_input.read(cx).value().to_owned();
        let res = {
            let cfg = self.game_configs.entry(game_id.to_owned()).or_default();
            cfg.extra_args = extra;
            cfg.cloud_remote = cloud;
            cfg.cik_path = cik_path;
            save_game_config(&self.paths, game_id, cfg)
        };
        if self.persist_or_toast(res) {
            self.toast = Some(self.lang().strings().toast_saved_game_settings.to_owned());
        }
        cx.notify();
    }

    fn add_local_dir(&mut self, raw: String, cx: &mut Context<Self>) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let p = PathBuf::from(trimmed);
        if !p.is_dir() {
            let prefix = self.lang().strings().toast_dir_not_found;
            self.toast = Some(format!("{prefix}: {trimmed}"));
            cx.notify();
            return;
        }
        let parent = if p.join("MicrosoftGame.config").is_file()
            || p.join("MicrosoftGame.Config").is_file()
        {
            p.parent().map(PathBuf::from).unwrap_or(p)
        } else {
            p
        };
        if !self.settings.extra_scan_dirs.contains(&parent) && parent != self.settings.games_dir {
            self.settings.extra_scan_dirs.push(parent);
            let res = save_settings(&self.paths, &self.settings);
            self.persist_or_toast(res);
        }
        self.show_add_modal = false;
        self.refresh_local_library();
        cx.notify();
    }

    fn running_id(&self) -> Option<&str> {
        self.running_game.as_ref().map(|r| r.game_id.as_str())
    }

    fn focus_search_in_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_guide = false;
        self.selected_game_id = None;
        self.nav_tab = NavTab::Library;
        let fh = self.search_input.read(cx).focus_handle(cx);
        window.focus(&fh, cx);
        cx.notify();
    }

    fn handle_back_action(&mut self, cx: &mut Context<Self>) {
        if self.show_guide {
            self.show_guide = false;
        } else if self.show_add_modal {
            self.show_add_modal = false;
        } else if self.selected_game_id.is_some() {
            self.selected_game_id = None;
            self.confirm_uninstall_id = None;
            self.confirm_push_id = None;
        } else if self.nav_tab != NavTab::Home {
            self.nav_tab = NavTab::Home;
        }
        cx.notify();
    }

    fn cycle_profile_dir(&mut self, forward: bool) {
        let profiles = ["series-x", "series-s", "pc-gdk"];
        let idx = profiles
            .iter()
            .position(|&p| p == self.settings.default_profile)
            .unwrap_or(0);
        let next = if forward {
            (idx + 1) % profiles.len()
        } else {
            (idx + profiles.len() - 1) % profiles.len()
        };
        self.settings.default_profile = profiles[next].to_owned();
        let _ = save_settings(&self.paths, &self.settings);
    }

    fn cycle_language_dir(&mut self, forward: bool, cx: &mut Context<Self>) {
        let langs = Language::all();
        let idx = langs
            .iter()
            .position(|&l| l == self.settings.language)
            .unwrap_or(0);
        let next = if forward {
            (idx + 1) % langs.len()
        } else {
            (idx + langs.len() - 1) % langs.len()
        };
        self.apply_language(langs[next], cx);
    }

    fn handle_controller_action(&mut self, action: ControllerAction, cx: &mut Context<Self>) {
        if self.show_add_modal {
            if action == ControllerAction::Back {
                self.handle_back_action(cx);
            }
            return;
        }
        match action {
            ControllerAction::Guide => {
                self.show_guide = !self.show_guide;
                self.guide_focus_idx = 0;
                cx.notify();
                return;
            }
            ControllerAction::Back => {
                self.handle_back_action(cx);
                return;
            }
            _ => {}
        }

        if self.show_guide {
            match action {
                ControllerAction::PrevTab => {
                    self.guide_tab = self.guide_tab.prev();
                    self.guide_focus_idx = 0;
                }
                ControllerAction::NextTab => {
                    self.guide_tab = self.guide_tab.next();
                    self.guide_focus_idx = 0;
                }
                ControllerAction::Up => {
                    self.guide_focus_idx = self.guide_focus_idx.saturating_sub(1);
                }
                ControllerAction::Down => {
                    let max_idx = match self.guide_tab {
                        GuideTab::Home => {
                            build_home_recent_strip(&self.games, self.running_id(), 5)
                                .len()
                                .saturating_sub(1)
                        }
                        GuideTab::Achievements => self
                            .games
                            .iter()
                            .filter(|g| g.achievements_total > 0 || g.gamerscore > 0)
                            .take(10)
                            .count()
                            .saturating_sub(1),
                        GuideTab::System => 4,
                        _ => 0,
                    };
                    self.guide_focus_idx = (self.guide_focus_idx + 1).min(max_idx);
                }
                ControllerAction::Left | ControllerAction::Right => {
                    if self.guide_tab == GuideTab::System {
                        let fwd = action == ControllerAction::Right;
                        match self.guide_focus_idx {
                            0 => self.cycle_profile_dir(fwd),
                            1 => self.cycle_language_dir(fwd, cx),
                            _ => {}
                        }
                    }
                }
                ControllerAction::Search => {
                    if self.guide_tab == GuideTab::People && self.account.signed_in {
                        self.spawn_account_social_fetch();
                    }
                }
                ControllerAction::Secondary => {
                    if self.guide_tab == GuideTab::Home {
                        let gid = build_home_recent_strip(&self.games, self.running_id(), 5)
                            .get(self.guide_focus_idx)
                            .map(|g| g.id.clone());
                        if let Some(id) = gid {
                            self.show_guide = false;
                            self.open_game_detail(id, cx);
                        }
                    }
                }
                ControllerAction::Confirm => match self.guide_tab {
                    GuideTab::Home => {
                        let entry = build_home_recent_strip(&self.games, self.running_id(), 5)
                            .get(self.guide_focus_idx)
                            .map(|g| (*g).clone());
                        if let Some(e) = entry {
                            self.show_guide = false;
                            if e.is_installed() && e.status != GameStatus::Running {
                                self.launch_selected(e.id, cx);
                            } else {
                                self.open_game_detail(e.id, cx);
                            }
                        }
                    }
                    GuideTab::Achievements => {
                        let gid = self
                            .games
                            .iter()
                            .filter(|g| g.achievements_total > 0 || g.gamerscore > 0)
                            .nth(self.guide_focus_idx)
                            .map(|g| g.id.clone());
                        if let Some(id) = gid {
                            self.show_guide = false;
                            self.open_game_detail(id, cx);
                            self.detail_tab = DetailTab::Achievements;
                        }
                    }
                    GuideTab::Queue => {
                        self.show_guide = false;
                        self.selected_game_id = None;
                        self.nav_tab = NavTab::Downloads;
                    }
                    GuideTab::System => match self.guide_focus_idx {
                        0 => self.cycle_profile_dir(true),
                        1 => self.cycle_language_dir(true, cx),
                        2 => {
                            self.show_guide = false;
                            self.selected_game_id = None;
                            self.nav_tab = NavTab::Accounts;
                        }
                        3 => {
                            self.show_guide = false;
                            self.selected_game_id = None;
                            self.nav_tab = NavTab::Settings;
                        }
                        4 => {
                            self.show_guide = false;
                            self.selected_game_id = None;
                            self.nav_tab = NavTab::Logs;
                        }
                        _ => {}
                    },
                    GuideTab::People => {}
                },
                _ => {}
            }
            cx.notify();
            return;
        }

        if let Some(entry) = self.selected_game().cloned() {
            match action {
                ControllerAction::PrevTab => self.detail_tab = self.detail_tab.prev(),
                ControllerAction::NextTab => self.detail_tab = self.detail_tab.next(),
                ControllerAction::Confirm => {
                    if entry.status == GameStatus::Running {
                        self.stop_running(cx);
                    } else if entry.is_installed() {
                        self.launch_selected(entry.id, cx);
                    } else {
                        let pid = entry.product_id.unwrap_or_else(|| entry.id.clone());
                        self.start_download(pid, entry.title, cx);
                    }
                }
                ControllerAction::Secondary => {
                    if entry.is_installed() {
                        self.run_game_tool(entry.id, ToolKind::CloudPull, cx);
                    }
                }
                ControllerAction::Search => {
                    if self.detail_tab == DetailTab::Achievements {
                        self.run_game_tool(entry.id, ToolKind::AchievementSync, cx);
                    } else if entry.is_installed() {
                        self.run_game_tool(entry.id, ToolKind::Verify, cx);
                    }
                }
                ControllerAction::Menu => {
                    self.toggle_favorite(&entry.id, cx);
                    return;
                }
                _ => {}
            }
            cx.notify();
            return;
        }

        match self.nav_tab {
            NavTab::Home => {
                let recent_len = build_home_recent_strip(&self.games, self.running_id(), 8).len();
                match action {
                    ControllerAction::PrevTab => self.nav_tab = self.nav_tab.prev(),
                    ControllerAction::NextTab => self.nav_tab = self.nav_tab.next(),
                    ControllerAction::Up => self.home_row = 0,
                    ControllerAction::Down => self.home_row = 1,
                    ControllerAction::Left => {
                        if self.home_row == 0 {
                            self.home_focus_idx = self.home_focus_idx.saturating_sub(1);
                        } else {
                            self.home_hub_idx = self.home_hub_idx.saturating_sub(1);
                        }
                    }
                    ControllerAction::Right => {
                        if self.home_row == 0 {
                            self.home_focus_idx = (self.home_focus_idx + 1).min(recent_len);
                        } else {
                            self.home_hub_idx = (self.home_hub_idx + 1).min(4);
                        }
                    }
                    ControllerAction::Confirm => {
                        if self.home_row == 0 {
                            if self.home_focus_idx >= recent_len {
                                self.nav_tab = NavTab::Library;
                            } else {
                                let focused =
                                    build_home_recent_strip(&self.games, self.running_id(), 8)
                                        .get(self.home_focus_idx)
                                        .map(|g| (*g).clone());
                                if let Some(entry) = focused {
                                    if entry.is_installed() && entry.status != GameStatus::Running {
                                        self.launch_selected(entry.id, cx);
                                    } else {
                                        self.open_game_detail(entry.id, cx);
                                    }
                                }
                            }
                        } else {
                            match self.home_hub_idx {
                                0 => self.nav_tab = NavTab::Library,
                                1 => self.nav_tab = NavTab::Store,
                                2 => {
                                    self.guide_tab = GuideTab::People;
                                    self.show_guide = true;
                                }
                                3 => self.nav_tab = NavTab::Downloads,
                                4 => self.nav_tab = NavTab::Settings,
                                _ => {}
                            }
                        }
                    }
                    ControllerAction::Secondary => {
                        if self.home_row == 0 && self.home_focus_idx < recent_len {
                            let gid = build_home_recent_strip(&self.games, self.running_id(), 8)
                                .get(self.home_focus_idx)
                                .map(|g| g.id.clone());
                            if let Some(id) = gid {
                                self.open_game_detail(id, cx);
                            }
                        }
                    }
                    ControllerAction::Search => {
                        self.nav_tab = NavTab::Library;
                    }
                    ControllerAction::Menu
                        if self.home_row == 0 && self.home_focus_idx < recent_len =>
                    {
                        let gid = build_home_recent_strip(&self.games, self.running_id(), 8)
                            .get(self.home_focus_idx)
                            .map(|g| g.id.clone());
                        if let Some(id) = gid {
                            self.toggle_favorite(&id, cx);
                            return;
                        }
                    }
                    _ => {}
                }
            }
            NavTab::Library => {
                let filtered: Vec<GameEntry> = filter_and_sort(
                    &self.games,
                    &self.search_query,
                    self.filter_mode,
                    self.sort_mode,
                )
                .into_iter()
                .cloned()
                .collect();
                let len = filtered.len();
                let stride = if self.view_mode == ViewMode::Grid {
                    4
                } else {
                    1
                };
                match action {
                    ControllerAction::PrevTab => self.nav_tab = self.nav_tab.prev(),
                    ControllerAction::NextTab => self.nav_tab = self.nav_tab.next(),
                    ControllerAction::Left => {
                        self.library_focus_idx = self.library_focus_idx.saturating_sub(1);
                    }
                    ControllerAction::Right if len > 0 => {
                        self.library_focus_idx = (self.library_focus_idx + 1).min(len - 1);
                    }
                    ControllerAction::Up => {
                        self.library_focus_idx = self.library_focus_idx.saturating_sub(stride);
                    }
                    ControllerAction::Down if len > 0 => {
                        self.library_focus_idx = (self.library_focus_idx + stride).min(len - 1);
                    }
                    ControllerAction::View => {
                        self.filter_mode = self.filter_mode.next();
                        self.library_focus_idx = 0;
                        self.clamp_focus_indices();
                    }
                    ControllerAction::Menu => {
                        self.sort_mode = self.sort_mode.next();
                        self.clamp_focus_indices();
                    }
                    ControllerAction::Confirm => {
                        if let Some(entry) = filtered.get(self.library_focus_idx).cloned() {
                            if entry.is_installed() && entry.status != GameStatus::Running {
                                self.launch_selected(entry.id, cx);
                            } else {
                                self.open_game_detail(entry.id, cx);
                            }
                        }
                    }
                    ControllerAction::Secondary => {
                        if let Some(entry) = filtered.get(self.library_focus_idx).cloned() {
                            self.open_game_detail(entry.id, cx);
                        }
                    }
                    _ => {}
                }
            }
            NavTab::Settings => match action {
                ControllerAction::PrevTab => self.nav_tab = self.nav_tab.prev(),
                ControllerAction::NextTab => self.nav_tab = self.nav_tab.next(),
                ControllerAction::Up => {
                    self.settings_focus_idx = self.settings_focus_idx.saturating_sub(1);
                }
                ControllerAction::Down => {
                    self.settings_focus_idx = (self.settings_focus_idx + 1).min(5);
                }
                ControllerAction::Left | ControllerAction::Right | ControllerAction::Confirm => {
                    let fwd = action != ControllerAction::Left;
                    match self.settings_focus_idx {
                        0 => self.cycle_language_dir(fwd, cx),
                        1 => {
                            let rts = ["proton", "wine", "native"];
                            let idx = rts
                                .iter()
                                .position(|&r| r == self.settings.default_runtime)
                                .unwrap_or(0);
                            let next = if fwd {
                                (idx + 1) % rts.len()
                            } else {
                                (idx + rts.len() - 1) % rts.len()
                            };
                            self.settings.default_runtime = rts[next].to_owned();
                            let _ = save_settings(&self.paths, &self.settings);
                        }
                        2 => self.cycle_profile_dir(fwd),
                        3 => {
                            self.settings.default_nvapi = !self.settings.default_nvapi;
                            let _ = save_settings(&self.paths, &self.settings);
                        }
                        4 => {
                            self.settings.download_threads =
                                step_download_threads(self.settings.download_threads, fwd);
                            let res = save_settings(&self.paths, &self.settings);
                            self.persist_or_toast(res);
                        }
                        5 => {
                            let mkts = ["US", "GB", "JP", "DE", "CN", "TW", "HK"];
                            let idx = mkts
                                .iter()
                                .position(|&m| m == self.settings.default_market)
                                .unwrap_or(0);
                            let next = if fwd {
                                (idx + 1) % mkts.len()
                            } else {
                                (idx + mkts.len() - 1) % mkts.len()
                            };
                            self.settings.default_market = mkts[next].to_owned();
                            let _ = save_settings(&self.paths, &self.settings);
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
            NavTab::Store => match action {
                ControllerAction::PrevTab => self.nav_tab = self.nav_tab.prev(),
                ControllerAction::NextTab => self.nav_tab = self.nav_tab.next(),
                ControllerAction::Search if !self.account.syncing => {
                    self.sync_account_library(cx);
                }
                _ => {}
            },
            NavTab::Accounts => match action {
                ControllerAction::PrevTab => self.nav_tab = self.nav_tab.prev(),
                ControllerAction::NextTab => self.nav_tab = self.nav_tab.next(),
                ControllerAction::Search if self.account.signed_in => {
                    self.spawn_account_social_fetch();
                }
                ControllerAction::Secondary => {
                    self.refresh_token(cx);
                }
                _ => {}
            },
            NavTab::Downloads | NavTab::Logs => match action {
                ControllerAction::PrevTab => self.nav_tab = self.nav_tab.prev(),
                ControllerAction::NextTab => self.nav_tab = self.nav_tab.next(),
                _ => {}
            },
        }
        cx.notify();
    }

    fn handle_root_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform;
        if ctrl {
            return;
        }
        if self.show_add_modal {
            if key == "escape" {
                self.handle_back_action(cx);
            }
            return;
        }
        match key {
            "g" | "f1" => self.handle_controller_action(ControllerAction::Guide, cx),
            "escape" => self.handle_back_action(cx),
            "[" => self.handle_controller_action(ControllerAction::PrevTab, cx),
            "]" => self.handle_controller_action(ControllerAction::NextTab, cx),
            "left" => self.handle_controller_action(ControllerAction::Left, cx),
            "right" => self.handle_controller_action(ControllerAction::Right, cx),
            "up" => self.handle_controller_action(ControllerAction::Up, cx),
            "down" => self.handle_controller_action(ControllerAction::Down, cx),
            "enter" => self.handle_controller_action(ControllerAction::Confirm, cx),
            "x" => self.handle_controller_action(ControllerAction::Secondary, cx),
            "y" => self.focus_search_in_library(window, cx),
            _ => {}
        }
    }

    fn render_xbox_apps_glyph() -> impl IntoElement {
        let cell = || {
            div()
                .w(px(12.0))
                .h(px(12.0))
                .rounded_sm()
                .bg(rgb(theme::XBOX_GREEN_GLOW))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(div().flex().gap(px(4.0)).child(cell()).child(cell()))
            .child(div().flex().gap(px(4.0)).child(cell()).child(cell()))
    }

    fn render_top_console_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.lang().strings();
        let active_dl = self
            .downloads
            .iter()
            .filter(|d| d.state.is_active())
            .count();
        let total_gs = total_library_gamerscore(&self.games);
        let profile_label = t.profile_label(&self.settings.default_profile);

        let nav_tabs = [
            (NavTab::Home, "top-home", t.nav_tab_top(NavTab::Home), None),
            (
                NavTab::Library,
                "top-library",
                t.nav_tab_top(NavTab::Library),
                None,
            ),
            (
                NavTab::Store,
                "top-store",
                t.nav_tab_top(NavTab::Store),
                None,
            ),
            (
                NavTab::Downloads,
                "top-downloads",
                t.nav_tab_top(NavTab::Downloads),
                (active_dl > 0).then(|| active_dl.to_string()),
            ),
            (
                NavTab::Accounts,
                "top-accounts",
                t.nav_tab_top(NavTab::Accounts),
                None,
            ),
            (
                NavTab::Settings,
                "top-settings",
                t.nav_tab_top(NavTab::Settings),
                None,
            ),
            (NavTab::Logs, "top-logs", t.nav_tab_top(NavTab::Logs), None),
        ];

        let icon_img = Arc::clone(&self.app_icon);
        let brand_img = Arc::clone(&self.app_icon);

        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .w_full()
            .h(px(64.0))
            .px_4()
            .bg(rgba(0x090b0ff0))
            .border_b_1()
            .border_color(rgba(0xffffff16))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("top-brand-logo")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(34.0))
                            .h(px(34.0))
                            .rounded_lg()
                            .overflow_hidden()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_guide = false;
                                this.selected_game_id = None;
                                this.nav_tab = NavTab::Home;
                                cx.notify();
                            }))
                            .child(
                                img(brand_img)
                                    .w(px(32.0))
                                    .h(px(32.0))
                                    .rounded_md()
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
                    .child(
                        div()
                            .id("top-profile-guide")
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded_full()
                            .bg(rgba(0xffffff0d))
                            .hover(|s| s.bg(rgba(0xffffff1a)))
                            .border_1()
                            .border_color(if self.show_guide {
                                rgb(theme::XBOX_GREEN_GLOW)
                            } else {
                                rgba(0xffffff1a)
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_guide = !this.show_guide;
                                cx.notify();
                            }))
                            .child(self.render_avatar(32.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::text_primary())
                                                    .child(self.account_display_tag()),
                                            )
                                            .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(
                                                if self.account.signed_in {
                                                    rgb(theme::XBOX_GREEN_GLOW)
                                                } else {
                                                    rgb(ACCENT_AMBER)
                                                },
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .text_xs()
                                            .text_color(theme::text_muted())
                                            .child(format!("G {total_gs}"))
                                            .child(format!("· {profile_label}")),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .rounded_full()
                    .bg(rgba(0x161920e6))
                    .border_1()
                    .border_color(rgba(0xffffff14))
                    .child(
                        div()
                            .id("top-guide-btn")
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py(px(6.0))
                            .rounded_full()
                            .bg(rgb(theme::XBOX_GREEN))
                            .hover(|s| s.bg(rgb(theme::XBOX_GREEN_BRIGHT)))
                            .text_xs()
                            .text_color(rgb(0xffffff))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_guide = !this.show_guide;
                                cx.notify();
                            }))
                            .child(
                                img(icon_img)
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .rounded_sm()
                                    .object_fit(ObjectFit::Contain),
                            )
                            .child(t.guide),
                    )
                    .children(nav_tabs.into_iter().map(|(tab, id, label, badge)| {
                        let active = self.nav_tab == tab
                            && self.selected_game_id.is_none()
                            && !self.show_guide;
                        let el = div()
                            .id(id)
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_3()
                            .py(px(6.0))
                            .rounded_full()
                            .text_xs()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_guide = false;
                                this.selected_game_id = None;
                                this.nav_tab = tab;
                                cx.notify();
                            }));
                        let styled = if active {
                            el.bg(rgba(0xffffff1f))
                                .border_1()
                                .border_color(rgba(0xffffff44))
                                .text_color(rgb(0xffffff))
                        } else {
                            el.hover(|s| s.bg(rgba(0xffffff10)))
                                .text_color(theme::text_secondary())
                        };
                        styled
                            .child(label)
                            .when_some(badge, |d, b| d.child(theme::badge_pill(b, ACCENT_CYAN)))
                    }))
                    .child(
                        div()
                            .id("top-search-btn")
                            .px_3()
                            .py(px(6.0))
                            .rounded_full()
                            .hover(|s| s.bg(rgba(0xffffff12)))
                            .text_xs()
                            .text_color(theme::text_secondary())
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.focus_search_in_library(window, cx);
                            }))
                            .child(t.search),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when_some(self.running_game.as_ref(), |el, rg| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1()
                                .rounded_full()
                                .bg(rgba((theme::XBOX_GREEN_GLOW << 8) | 0x26))
                                .border_1()
                                .border_color(rgba((theme::XBOX_GREEN_GLOW << 8) | 0x80))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(theme::XBOX_GREEN_GLOW))
                                        .child(format!("{} {}", t.playing, rg.title)),
                                )
                                .child(
                                    div()
                                        .id("topbar-stop")
                                        .px_2()
                                        .py(px(2.0))
                                        .rounded_full()
                                        .bg(rgb(ACCENT_RED))
                                        .text_xs()
                                        .text_color(rgb(0xffffff))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.stop_running(cx);
                                        }))
                                        .child(t.stop),
                                ),
                        )
                    })
                    .when(self.controller_count > 0, |el| {
                        let label = if self.running_game.is_some() {
                            t.controller_in_game.to_owned()
                        } else {
                            match self.controller_name.as_deref() {
                                Some(name) => {
                                    let short: String = name.chars().take(18).collect();
                                    format!("{}: {short}", t.controller_connected)
                                }
                                None => t.controller_connected.to_owned(),
                            }
                        };
                        let col = if self.running_game.is_some() {
                            ACCENT_AMBER
                        } else {
                            theme::XBOX_GREEN_GLOW
                        };
                        el.child(theme::badge_pill(label, col))
                    })
                    .child(
                        div()
                            .id("topbar-presence-pill")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.guide_tab = GuideTab::People;
                                this.show_guide = true;
                                cx.notify();
                            }))
                            .child(theme::badge_pill(
                                if self.account.signed_in {
                                    let inv = self.account.pending_invites.len();
                                    if inv > 0 {
                                        format!("{} · {inv} {}", t.online, t.invites_word)
                                    } else {
                                        t.online.to_owned()
                                    }
                                } else {
                                    t.offline.to_owned()
                                },
                                if self.account.signed_in {
                                    theme::XBOX_GREEN_GLOW
                                } else {
                                    ACCENT_AMBER
                                },
                            )),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::text_primary())
                            .child(self.clock_text.clone()),
                    ),
            )
    }

    fn render_home_tile_art(entry: &GameEntry) -> impl IntoElement {
        if let Some(ref p) = entry.cover_path {
            if p.is_file() {
                return div()
                    .absolute()
                    .inset_0()
                    .size_full()
                    .child(img(p.clone()).size_full().object_fit(ObjectFit::Cover));
            }
        }
        let initials: String = entry
            .title
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_ascii_uppercase();
        div()
            .absolute()
            .inset_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x161b26))
            .child(
                div()
                    .text_3xl()
                    .text_color(rgba((theme::XBOX_GREEN_GLOW << 8) | 0xcc))
                    .child(if initials.is_empty() {
                        "K".to_owned()
                    } else {
                        initials
                    }),
            )
    }

    fn render_home_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang();
        let t = lang.strings();
        let recent: Vec<GameEntry> = build_home_recent_strip(&self.games, self.running_id(), 8)
            .into_iter()
            .cloned()
            .collect();
        let recent_count_for_apps = recent.len();
        let focused_idx = if recent.is_empty() {
            0
        } else {
            self.home_focus_idx.min(recent.len() - 1)
        };
        let focused_game = recent.get(focused_idx).cloned();
        let installed_count = self.games.iter().filter(|g| g.is_installed()).count();
        let total_count = self.games.len();
        let favorites: Vec<GameEntry> = self
            .games
            .iter()
            .filter(|g| g.favorite)
            .take(8)
            .cloned()
            .collect();
        let active_dl_job = self.downloads.iter().find(|d| d.state.is_active()).cloned();
        let active_dl_count = self
            .downloads
            .iter()
            .filter(|d| d.state.is_active())
            .count();
        let profile_label = t.profile_label(&self.settings.default_profile);

        let hero_card = if let Some(entry) = focused_game {
            let gid_play = entry.id.clone();
            let gid_detail = entry.id.clone();
            let gid_saves = entry.id.clone();
            let gid_fav = entry.id.clone();
            let pid_dl = entry.product_id.clone().unwrap_or_else(|| entry.id.clone());
            let title_dl = entry.title.clone();
            let status_color = Self::status_color(entry.status);
            let status_text = if entry.status == GameStatus::Running {
                t.status_running
            } else if entry.is_installed() {
                t.status_ready_to_play
            } else if entry.source == GameSource::XboxAccount {
                t.status_owned_cloud
            } else {
                t.game_status(entry.status)
            };
            let mut meta_parts = Vec::new();
            if let Some(ref pub_name) = entry.publisher {
                if !pub_name.is_empty() {
                    meta_parts.push(pub_name.clone());
                }
            }
            if !entry.title_id.is_empty() && entry.title_id != "00000000" {
                meta_parts.push(format!("Title {}", entry.title_id));
            }
            if entry.disk_size_bytes > 0 {
                meta_parts.push(entry.format_size());
            }
            meta_parts.push(lang.format_playtime(entry.playtime_secs));
            if entry.gamerscore > 0 || entry.achievements_total > 0 {
                meta_parts.push(format!(
                    "G {} ({}/{})",
                    entry.gamerscore, entry.achievements_unlocked, entry.achievements_total
                ));
            }
            let has_cover = entry.cover_path.as_ref().is_some_and(|p| p.is_file());

            div()
                .relative()
                .w_full()
                .h(px(330.0))
                .rounded_xl()
                .overflow_hidden()
                .border_1()
                .border_color(rgba(0xffffff22))
                .bg(rgb(0x0f1218))
                .when(has_cover, |d| {
                    if let Some(ref p) = entry.cover_path {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .size_full()
                                .child(img(p.clone()).size_full().object_fit(ObjectFit::Cover)),
                        )
                    } else {
                        d
                    }
                })
                .when(!has_cover, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(-90.0))
                            .right(px(-60.0))
                            .w(px(420.0))
                            .h(px(420.0))
                            .rounded_full()
                            .bg(rgba((theme::XBOX_GREEN << 8) | 0x44)),
                    )
                })
                .child(div().absolute().inset_0().bg(rgba(0x07090db8)))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .p_6()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap_2()
                                        .child(theme::badge_pill(
                                            t.item_kind(entry.item_kind),
                                            ACCENT_INDIGO,
                                        ))
                                        .child(theme::badge_pill(
                                            t.support_status(entry.support_status),
                                            Self::support_color(entry.support_status),
                                        ))
                                        .child(theme::badge_pill(status_text, status_color))
                                        .when(entry.multiplayer_capable, |row| {
                                            row.child(theme::badge_pill(
                                                t.live_multiplayer,
                                                theme::XBOX_GREEN_GLOW,
                                            ))
                                        })
                                        .when(entry.favorite, |row| {
                                            row.child(theme::badge_pill(t.pinned, ACCENT_AMBER))
                                        }),
                                )
                                .child(theme::badge_pill(
                                    format!("Xbox {profile_label}"),
                                    theme::XBOX_GREEN_GLOW,
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(
                                    div()
                                        .text_3xl()
                                        .text_color(rgb(0xffffff))
                                        .child(entry.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(theme::text_secondary())
                                        .child(meta_parts.join("  ·  ")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap_3()
                                        .pt_1()
                                        .child(if entry.status == GameStatus::Running {
                                            theme::danger_button("hero-stop", t.stop_game).on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.stop_running(cx);
                                                }),
                                            )
                                        } else if entry.is_installed() {
                                            theme::primary_button("hero-play", t.play_icon)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.launch_selected(gid_play.clone(), cx);
                                                }))
                                        } else if matches!(
                                            entry.status,
                                            GameStatus::Downloading
                                                | GameStatus::Queued
                                                | GameStatus::Extracting
                                        ) {
                                            theme::secondary_button("hero-queue", t.view_queue)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.nav_tab = NavTab::Downloads;
                                                    cx.notify();
                                                }))
                                        } else if entry.support_status
                                            == SupportStatus::ConsoleNeedsKey
                                        {
                                            theme::secondary_button("hero-cik", t.add_cik).on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.nav_tab = NavTab::Library;
                                                    this.show_add_modal = true;
                                                    this.add_modal_xvc_tab = true;
                                                    this.xvc_inspect_output = None;
                                                    cx.notify();
                                                }),
                                            )
                                        } else if entry.support_status
                                            == SupportStatus::NotSupported
                                        {
                                            theme::secondary_button(
                                                "hero-unsup",
                                                t.support_not_supported,
                                            )
                                        } else {
                                            theme::primary_button("hero-install", t.install_game)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.start_download(
                                                        pid_dl.clone(),
                                                        title_dl.clone(),
                                                        cx,
                                                    );
                                                }))
                                        })
                                        .child(
                                            theme::secondary_button("hero-detail", t.game_card)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.open_game_detail(gid_detail.clone(), cx);
                                                })),
                                        )
                                        .child(
                                            theme::secondary_button(
                                                "hero-saves",
                                                t.saves_and_cloud,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.open_game_detail(gid_saves.clone(), cx);
                                                    this.detail_tab = DetailTab::Saves;
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .child(
                                            theme::secondary_button(
                                                "hero-pin",
                                                if entry.favorite { t.pinned } else { t.pin },
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.toggle_favorite(&gid_fav, cx);
                                                }),
                                            ),
                                        ),
                                ),
                        ),
                )
        } else {
            div()
                .relative()
                .w_full()
                .h(px(300.0))
                .rounded_xl()
                .overflow_hidden()
                .border_1()
                .border_color(rgba(0xffffff22))
                .bg(rgb(0x0f1218))
                .child(
                    div()
                        .absolute()
                        .top(px(-90.0))
                        .right(px(-60.0))
                        .w(px(400.0))
                        .h(px(400.0))
                        .rounded_full()
                        .bg(rgba((theme::XBOX_GREEN << 8) | 0x44)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap_3()
                        .p_8()
                        .child(theme::badge_pill(
                            format!("Xbox {profile_label}"),
                            theme::XBOX_GREEN_GLOW,
                        ))
                        .child(
                            div()
                                .text_3xl()
                                .text_color(rgb(0xffffff))
                                .child(t.welcome_title),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme::text_secondary())
                                .child(t.welcome_subtitle),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_3()
                                .pt_2()
                                .child(
                                    theme::primary_button("hero-empty-add", t.add_game).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.nav_tab = NavTab::Library;
                                            this.show_add_modal = true;
                                            cx.notify();
                                        }),
                                    ),
                                )
                                .child(
                                    theme::secondary_button("hero-empty-signin", t.open_profile)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.nav_tab = NavTab::Accounts;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
        };

        let presence_label = self
            .account
            .presence
            .as_ref()
            .map(|p| t.presence_label(&p.state))
            .unwrap_or(if self.account.signed_in {
                t.online
            } else {
                t.offline
            });

        div()
            .id("home-scroll")
            .flex()
            .flex_col()
            .gap_5()
            .size_full()
            .p_5()
            .overflow_y_scroll()
            .child(hero_card)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme::text_secondary())
                                    .child(t.recently_played),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(format!(
                                        "{installed_count} {}  ·  {total_count} {}",
                                        t.installed_word, t.total_word
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id("home-recent-strip")
                            .flex()
                            .items_end()
                            .gap_3()
                            .pb_1()
                            .overflow_x_scroll()
                            .children(recent.into_iter().enumerate().map(|(idx, entry)| {
                                let focused = self.home_row == 0
                                    && self.home_focus_idx < recent_count_for_apps
                                    && idx == self.home_focus_idx;
                                let tile_w = if idx == 0 { 202.0 } else { 156.0 };
                                let tile_h = if idx == 0 { 196.0 } else { 150.0 };
                                let tid: SharedString = format!("home-tile-{}", entry.id).into();
                                let gid = entry.id.clone();
                                let dot_col = Self::status_color(entry.status);
                                let title = entry.title.clone();
                                theme::tile_surface(focused)
                                    .id(tid)
                                    .relative()
                                    .flex_shrink_0()
                                    .w(px(tile_w))
                                    .h(px(tile_h))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.home_focus_idx == idx {
                                            this.open_game_detail(gid.clone(), cx);
                                        } else {
                                            this.home_focus_idx = idx;
                                            cx.notify();
                                        }
                                    }))
                                    .child(Self::render_home_tile_art(&entry))
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(8.0))
                                            .right(px(8.0))
                                            .w(px(10.0))
                                            .h(px(10.0))
                                            .rounded_full()
                                            .bg(rgb(dot_col))
                                            .border_1()
                                            .border_color(rgba(0x000000aa)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .right_0()
                                            .bottom_0()
                                            .px_3()
                                            .py_2()
                                            .bg(rgba(0x090b0fd0))
                                            .child(
                                                div()
                                                    .overflow_hidden()
                                                    .text_xs()
                                                    .text_color(rgb(0xffffff))
                                                    .child(title),
                                            ),
                                    )
                            }))
                            .child(
                                theme::tile_surface(
                                    self.home_row == 0
                                        && self.home_focus_idx >= recent_count_for_apps,
                                )
                                .id("home-tile-my-games")
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap_2()
                                .w(px(156.0))
                                .h(px(150.0))
                                .hover(|s| s.bg(theme::bg_card_hover()))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.nav_tab = NavTab::Library;
                                    cx.notify();
                                }))
                                .child(Self::render_xbox_apps_glyph())
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(0xffffff))
                                        .child(t.my_games_and_apps),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(format!("{installed_count} {}", t.ready_word)),
                                ),
                            ),
                    ),
            )
            .when_some(active_dl_job, |el, job| {
                let pct = job.percent;
                let title = job.title;
                let speed = job.speed_text;
                let eta = job.eta_text;
                el.child(
                    theme::section_card().child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .flex_1()
                                    .child(
                                        div().text_sm().text_color(theme::text_primary()).child(
                                            format!("{}: {title} ({pct:.1}%)", t.installing),
                                        ),
                                    )
                                    .child(theme::progress_bar(pct, theme::XBOX_GREEN_GLOW))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::text_muted())
                                            .child(format!("{speed}  {eta}")),
                                    ),
                            )
                            .child(
                                theme::secondary_button("home-open-queue", t.open_queue).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.nav_tab = NavTab::Downloads;
                                        cx.notify();
                                    }),
                                ),
                            ),
                    ),
                )
            })
            .when(!favorites.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme::text_secondary())
                                .child(t.pinned_favorites),
                        )
                        .child(
                            div()
                                .id("home-pinned-strip")
                                .flex()
                                .gap_3()
                                .overflow_x_scroll()
                                .children(favorites.into_iter().map(|entry| {
                                    let pid: SharedString = format!("home-pin-{}", entry.id).into();
                                    let gid = entry.id.clone();
                                    let title = entry.title.clone();
                                    theme::tile_surface(false)
                                        .id(pid)
                                        .relative()
                                        .flex_shrink_0()
                                        .w(px(164.0))
                                        .h(px(108.0))
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_game_detail(gid.clone(), cx);
                                        }))
                                        .child(Self::render_home_tile_art(&entry))
                                        .child(
                                            div()
                                                .absolute()
                                                .left_0()
                                                .right_0()
                                                .bottom_0()
                                                .px_2()
                                                .py_1()
                                                .bg(rgba(0x090b0fd8))
                                                .text_xs()
                                                .text_color(rgb(0xffffff))
                                                .child(title),
                                        )
                                })),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .child(
                        theme::tile_surface(self.home_row == 1 && self.home_hub_idx == 0)
                            .id("hub-games")
                            .flex_1()
                            .min_w(px(180.0))
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .hover(|s| s.bg(theme::bg_card_hover()))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.nav_tab = NavTab::Library;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0xffffff))
                                    .child(t.my_games_and_apps),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(format!(
                                        "{installed_count} {} · {total_count} {}",
                                        t.installed_word, t.total_word
                                    )),
                            ),
                    )
                    .child(
                        theme::tile_surface(self.home_row == 1 && self.home_hub_idx == 1)
                            .id("hub-store")
                            .flex_1()
                            .min_w(px(180.0))
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .hover(|s| s.bg(theme::bg_card_hover()))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.nav_tab = NavTab::Store;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0xffffff))
                                    .child(t.hub_store_title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(t.hub_store_sub),
                            ),
                    )
                    .child(
                        theme::tile_surface(self.home_row == 1 && self.home_hub_idx == 2)
                            .id("hub-people")
                            .flex_1()
                            .min_w(px(180.0))
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .hover(|s| s.bg(theme::bg_card_hover()))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.guide_tab = GuideTab::People;
                                this.show_guide = true;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0xffffff))
                                    .child(t.hub_people_title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(format!(
                                        "{presence_label} · {} {}",
                                        self.account.friends.len(),
                                        t.friends_word
                                    )),
                            ),
                    )
                    .child(
                        theme::tile_surface(self.home_row == 1 && self.home_hub_idx == 3)
                            .id("hub-queue")
                            .flex_1()
                            .min_w(px(180.0))
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .hover(|s| s.bg(theme::bg_card_hover()))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.nav_tab = NavTab::Downloads;
                                cx.notify();
                            }))
                            .child(div().text_sm().text_color(rgb(0xffffff)).child(t.nav_queue))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(format!(
                                        "{active_dl_count} {} · {} {}",
                                        t.active_word,
                                        self.downloads.len(),
                                        t.queued_word
                                    )),
                            ),
                    )
                    .child(
                        theme::tile_surface(self.home_row == 1 && self.home_hub_idx == 4)
                            .id("hub-settings")
                            .flex_1()
                            .min_w(px(180.0))
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .hover(|s| s.bg(theme::bg_card_hover()))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.nav_tab = NavTab::Settings;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0xffffff))
                                    .child(t.hub_settings_title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(format!(
                                        "{profile_label} · {}",
                                        self.settings.default_runtime
                                    )),
                            ),
                    ),
            )
    }

    fn render_guide_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.lang().strings();
        let total_gs = total_library_gamerscore(&self.games);
        let presence_raw = self
            .account
            .presence
            .as_ref()
            .map(|p| p.state.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(if self.account.signed_in {
                "Online"
            } else {
                "Offline"
            });
        let presence_state = t.presence_label(presence_raw);
        let presence_col = match presence_raw.to_ascii_lowercase().as_str() {
            "online" => theme::XBOX_GREEN_GLOW,
            "away" => ACCENT_AMBER,
            _ => theme::TEXT_MUTED,
        };
        let recent_list: Vec<GameEntry> =
            build_home_recent_strip(&self.games, self.running_id(), 5)
                .into_iter()
                .cloned()
                .collect();
        let ach_games: Vec<GameEntry> = self
            .games
            .iter()
            .filter(|g| g.achievements_total > 0 || g.gamerscore > 0)
            .take(10)
            .cloned()
            .collect();

        let body = match self.guide_tab {
            GuideTab::Home => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(theme::primary_button("guide-go-home", t.nav_home).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.show_guide = false;
                                this.selected_game_id = None;
                                this.nav_tab = NavTab::Home;
                                cx.notify();
                            }),
                        ))
                        .child(
                            theme::secondary_button("guide-go-games", t.my_games_and_apps)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_guide = false;
                                    this.selected_game_id = None;
                                    this.nav_tab = NavTab::Library;
                                    cx.notify();
                                })),
                        )
                        .child(
                            theme::secondary_button("guide-go-store", t.nav_store).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.show_guide = false;
                                    this.selected_game_id = None;
                                    this.nav_tab = NavTab::Store;
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            theme::secondary_button("guide-add-game", t.add_game).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.show_guide = false;
                                    this.selected_game_id = None;
                                    this.nav_tab = NavTab::Library;
                                    this.show_add_modal = true;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .when_some(self.running_game.as_ref(), |el, rg| {
                    el.child(
                        theme::section_card().child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(theme::XBOX_GREEN_GLOW))
                                        .child(format!("{}: {}", t.active_session, rg.title)),
                                )
                                .child(theme::danger_button("guide-stop-game", t.stop).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.stop_running(cx);
                                    }),
                                )),
                        ),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(t.quick_launch),
                )
                .children(recent_list.into_iter().enumerate().map(|(g_idx, entry)| {
                    let row_focused = self.controller_count > 0 && g_idx == self.guide_focus_idx;
                    let gid_open = entry.id.clone();
                    let gid_play = entry.id.clone();
                    let btn_id: SharedString = format!("guide-launch-{}", entry.id).into();
                    let row_id: SharedString = format!("guide-row-{}", entry.id).into();
                    div()
                        .id(row_id)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .p_2()
                        .rounded_lg()
                        .bg(theme::bg_card())
                        .hover(|s| s.bg(theme::bg_card_hover()))
                        .border_2()
                        .border_color(if row_focused {
                            rgb(theme::FOCUS_RING)
                        } else {
                            rgba(0xffffff14)
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_guide = false;
                            this.open_game_detail(gid_open.clone(), cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(theme::text_primary())
                                        .child(entry.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(t.game_status(entry.status)),
                                ),
                        )
                        .when(
                            entry.is_installed() && entry.status != GameStatus::Running,
                            |d| {
                                d.child(theme::primary_button(btn_id, t.play).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.show_guide = false;
                                        this.launch_selected(gid_play.clone(), cx);
                                    }),
                                ))
                            },
                        )
                }))
                .into_any_element(),
            GuideTab::People => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(theme::badge_pill(presence_state.to_owned(), presence_col))
                                .when(self.account.signed_in, |r| {
                                    let rta_ok =
                                        self.account.rta_state == RtaConnectionState::Connected;
                                    r.child(theme::badge_pill(
                                        if rta_ok {
                                            t.rta_connected
                                        } else {
                                            t.rta_offline
                                        },
                                        if rta_ok {
                                            theme::XBOX_GREEN_GLOW
                                        } else {
                                            theme::TEXT_MUTED
                                        },
                                    ))
                                }),
                        )
                        .child(
                            theme::secondary_button(
                                "guide-refresh-social",
                                if self.account.loading_social {
                                    t.refreshing
                                } else {
                                    t.refresh
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.account.signed_in {
                                    this.spawn_account_social_fetch();
                                    this.spawn_account_multiplayer_fetch();
                                } else {
                                    this.show_guide = false;
                                    this.nav_tab = NavTab::Accounts;
                                }
                                cx.notify();
                            })),
                        ),
                )
                .when(
                    self.account.signed_in && !self.account.pending_invites.is_empty(),
                    |d| {
                        let invites = self.account.pending_invites.clone();
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(format!(
                                            "{} ({})",
                                            t.incoming_invites,
                                            invites.len()
                                        )),
                                )
                                .children(invites.into_iter().map(|inv| {
                                    let inv_id_a = inv.handle_id.clone();
                                    let inv_id_d = inv.handle_id.clone();
                                    let inv_tid = inv.title_id.clone();
                                    let acc_id: SharedString =
                                        format!("inv-acc-{}", inv.handle_id).into();
                                    let dec_id: SharedString =
                                        format!("inv-dec-{}", inv.handle_id).into();
                                    theme::section_card()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::text_primary())
                                                .child(format!(
                                                    "{} → {}",
                                                    inv.sender_gamertag, inv.title_name
                                                )),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .gap_2()
                                                .child(
                                                    theme::primary_button(
                                                        acc_id,
                                                        t.accept_and_launch,
                                                    )
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.account
                                                            .pending_invites
                                                            .retain(|i| i.handle_id != inv_id_a);
                                                        if let Some(g) = this
                                                            .games
                                                            .iter()
                                                            .find(|g| {
                                                                g.title_id
                                                                    .eq_ignore_ascii_case(&inv_tid)
                                                                    && g.is_installed()
                                                            })
                                                            .map(|g| g.id.clone())
                                                        {
                                                            this.show_guide = false;
                                                            this.launch_selected(g, cx);
                                                        }
                                                        cx.notify();
                                                    })),
                                                )
                                                .child(
                                                    theme::secondary_button(dec_id, t.decline)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.account
                                                                    .pending_invites
                                                                    .retain(|i| {
                                                                        i.handle_id != inv_id_d
                                                                    });
                                                                cx.notify();
                                                            },
                                                        )),
                                                ),
                                        )
                                })),
                        )
                    },
                )
                .when_some(self.account.active_session.clone(), |d, sess| {
                    d.child(
                        theme::section_card()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_xs().text_color(theme::text_primary()).child(
                                        format!("{}: {}", t.active_session_mp, sess.title_name),
                                    ))
                                    .child(theme::badge_pill(
                                        format!(
                                            "{}/{} · {}",
                                            sess.players_count, sess.max_players, sess.visibility
                                        ),
                                        ACCENT_CYAN,
                                    )),
                            )
                            .child(
                                theme::danger_button("mp-leave-session", t.leave_session).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        let data_dir = this.settings.data_dir.clone();
                                        let s = sess.clone();
                                        thread::spawn(move || {
                                            let _ = leave_active_session(&data_dir, &s);
                                        });
                                        this.account.active_session = None;
                                        cx.notify();
                                    }),
                                ),
                            ),
                    )
                })
                .when_some(self.account.social_summary.as_ref(), |d, sum| {
                    d.child(
                        div()
                            .flex()
                            .gap_4()
                            .text_xs()
                            .text_color(theme::text_secondary())
                            .child(format!("{}: {}", t.following, sum.following_count))
                            .child(format!("{}: {}", t.followers, sum.follower_count)),
                    )
                })
                .when(!self.account.signed_in, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(t.signin_social_hint),
                    )
                })
                .children(self.account.friends.iter().take(20).cloned().map(|f| {
                    let inv_name_src = f.gamertag.clone();
                    let name = if !f.unique_modern_gamertag.is_empty() {
                        f.unique_modern_gamertag
                    } else {
                        f.gamertag
                    };
                    let st_raw = if f.presence_state.is_empty() {
                        "Offline"
                    } else {
                        f.presence_state.as_str()
                    };
                    let st = t.presence_label(st_raw);
                    let col = match st_raw.to_ascii_lowercase().as_str() {
                        "online" => theme::XBOX_GREEN_GLOW,
                        "away" => ACCENT_AMBER,
                        _ => theme::TEXT_MUTED,
                    };
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .p_2()
                        .rounded_md()
                        .bg(theme::bg_card())
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_primary())
                                        .child(name),
                                )
                                .when(!f.presence_text.is_empty(), |c| {
                                    c.child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::text_muted())
                                            .child(f.presence_text),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(theme::badge_pill(st, col))
                                .when(
                                    self.account.signed_in
                                        && st_raw.eq_ignore_ascii_case("online")
                                        && self.account.active_session.is_some(),
                                    |row| {
                                        let inv_xuid = f.xuid;
                                        let inv_name = inv_name_src.clone();
                                        let btn_id: SharedString =
                                            format!("guide-inv-{inv_xuid}").into();
                                        row.child(
                                            theme::secondary_button(btn_id, t.invite_word)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(sess) =
                                                        this.account.active_session.clone()
                                                    {
                                                        let data_dir =
                                                            this.settings.data_dir.clone();
                                                        let tx = this.tx.clone();
                                                        let nm = inv_name.clone();
                                                        let prefix =
                                                            this.lang().strings().invite_sent;
                                                        thread::spawn(move || {
                                                            let msg = match send_friend_invite(
                                                                &data_dir, &sess, inv_xuid,
                                                            ) {
                                                                Ok(_) => format!("{prefix} {nm}"),
                                                                Err(e) => {
                                                                    format!("Invite failed: {e}")
                                                                }
                                                            };
                                                            let _ = tx.send(BgEvent::Toast(msg));
                                                        });
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                    },
                                ),
                        )
                }))
                .into_any_element(),
            GuideTab::Achievements => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    theme::section_card()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(t.total_gamerscore),
                        )
                        .child(
                            div()
                                .text_2xl()
                                .text_color(rgb(theme::XBOX_GREEN_GLOW))
                                .child(format!("G {total_gs}")),
                        ),
                )
                .when(ach_games.is_empty(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(t.no_achievements_cached),
                    )
                })
                .children(ach_games.into_iter().enumerate().map(|(a_idx, entry)| {
                    let row_focused = self.controller_count > 0 && a_idx == self.guide_focus_idx;
                    let gid = entry.id.clone();
                    let rid: SharedString = format!("guide-ach-{}", entry.id).into();
                    let pct = if entry.achievements_total > 0 {
                        (entry.achievements_unlocked as f32 / entry.achievements_total as f32)
                            * 100.0
                    } else {
                        0.0
                    };
                    div()
                        .id(rid)
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .rounded_md()
                        .bg(theme::bg_card())
                        .hover(|s| s.bg(theme::bg_card_hover()))
                        .border_2()
                        .border_color(if row_focused {
                            rgb(theme::FOCUS_RING)
                        } else {
                            rgba(0xffffff00)
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_guide = false;
                            this.open_game_detail(gid.clone(), cx);
                            this.detail_tab = DetailTab::Achievements;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .text_xs()
                                .child(div().text_color(theme::text_primary()).child(entry.title))
                                .child(div().text_color(rgb(theme::XBOX_GREEN_GLOW)).child(
                                    format!(
                                        "{}/{} · G {}",
                                        entry.achievements_unlocked,
                                        entry.achievements_total,
                                        entry.gamerscore
                                    ),
                                )),
                        )
                        .child(theme::progress_bar(pct, theme::XBOX_GREEN_GLOW))
                }))
                .into_any_element(),
            GuideTab::Queue => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    theme::secondary_button("guide-open-queue", t.open_full_queue).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.show_guide = false;
                            this.selected_game_id = None;
                            this.nav_tab = NavTab::Downloads;
                            cx.notify();
                        }),
                    ),
                )
                .when(self.downloads.is_empty(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(t.no_downloads),
                    )
                })
                .children(self.downloads.iter().take(6).cloned().map(|job| {
                    let col = match job.state {
                        DownloadState::Completed => theme::XBOX_GREEN_GLOW,
                        DownloadState::Failed => ACCENT_RED,
                        DownloadState::Paused => ACCENT_AMBER,
                        _ => ACCENT_CYAN,
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .rounded_md()
                        .bg(theme::bg_card())
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .text_xs()
                                .child(div().text_color(theme::text_primary()).child(job.title))
                                .child(theme::badge_pill(t.download_state(job.state), col)),
                        )
                        .child(theme::progress_bar(job.percent, col))
                }))
                .into_any_element(),
            GuideTab::System => {
                let focus_border = |idx: usize| {
                    if self.controller_count > 0 && self.guide_focus_idx == idx {
                        rgb(theme::FOCUS_RING)
                    } else {
                        rgba(0xffffff00)
                    }
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(if self.account.signed_in {
                                theme::secondary_button("guide-refresh-tok", t.refresh_token)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_token(cx);
                                    }))
                            } else {
                                theme::primary_button("guide-signin", t.sign_in_xbox).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.start_login(cx);
                                    }),
                                )
                            })
                            .child(
                                div()
                                    .rounded_md()
                                    .border_2()
                                    .border_color(focus_border(2))
                                    .child(
                                        theme::secondary_button("guide-profile", t.nav_profile)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_guide = false;
                                                this.selected_game_id = None;
                                                this.nav_tab = NavTab::Accounts;
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .when(self.account.signed_in, |d| {
                                d.child(theme::danger_button("guide-signout", t.sign_out).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.logout_account(cx);
                                    }),
                                ))
                            }),
                    )
                    .child(
                        theme::section_card()
                            .border_2()
                            .border_color(focus_border(0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(t.console_hw_profile),
                            )
                            .child(div().flex().flex_wrap().gap_2().children(
                                ["series-x", "series-s", "pc-gdk"].into_iter().map(|pf| {
                                    let id: SharedString = format!("guide-pf-{pf}").into();
                                    theme::toggle_pill(
                                        id,
                                        t.profile_label(pf),
                                        self.settings.default_profile == pf,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.settings.default_profile = pf.to_owned();
                                            let res = save_settings(&this.paths, &this.settings);
                                            this.persist_or_toast(res);
                                            cx.notify();
                                        },
                                    ))
                                }),
                            )),
                    )
                    .child(
                        theme::section_card()
                            .border_2()
                            .border_color(focus_border(1))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(t.lang_label),
                            )
                            .child(div().flex().flex_wrap().gap_2().children(
                                Language::all().into_iter().map(|opt| {
                                    let id: SharedString = format!("guide-lang-{:?}", opt).into();
                                    theme::toggle_pill(
                                        id,
                                        opt.label(t),
                                        self.settings.language == opt,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.set_language(opt, window, cx);
                                        },
                                    ))
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .rounded_md()
                                    .border_2()
                                    .border_color(focus_border(3))
                                    .child(
                                        theme::secondary_button("guide-settings", t.nav_settings)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_guide = false;
                                                this.selected_game_id = None;
                                                this.nav_tab = NavTab::Settings;
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .rounded_md()
                                    .border_2()
                                    .border_color(focus_border(4))
                                    .child(
                                        theme::secondary_button("guide-logs", t.runtime_logs)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_guide = false;
                                                this.selected_game_id = None;
                                                this.nav_tab = NavTab::Logs;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            }
        };

        div()
            .id("guide-backdrop")
            .absolute()
            .inset_0()
            .p_3()
            .flex()
            .bg(rgba(0x0000009e))
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_guide = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("guide-panel")
                    .w(px(444.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .rounded_xl()
                    .overflow_hidden()
                    .bg(rgba(0x12141af5))
                    .border_1()
                    .border_color(rgba(0xffffff28))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .p_4()
                            .border_b_1()
                            .border_color(rgba(0xffffff18))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        img(Arc::clone(&self.app_icon))
                                            .w(px(28.0))
                                            .h(px(28.0))
                                            .rounded_md()
                                            .object_fit(ObjectFit::Contain),
                                    )
                                    .child(self.render_avatar(40.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(rgb(0xffffff))
                                                    .child(self.account_display_tag()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::text_muted())
                                                    .child(format!(
                                                        "G {total_gs}  ·  {presence_state}"
                                                    )),
                                            ),
                                    ),
                            )
                            .child(theme::secondary_button("guide-close", t.close).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.show_guide = false;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(rgba(0xffffff14))
                            .children(GuideTab::all().into_iter().map(|tab| {
                                let id: SharedString = format!("guide-tab-{:?}", tab).into();
                                theme::toggle_pill(id, t.guide_tab(tab), self.guide_tab == tab)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.guide_tab = tab;
                                        cx.notify();
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .id("guide-body-scroll")
                            .flex_1()
                            .p_4()
                            .overflow_y_scroll()
                            .child(body),
                    ),
            )
    }

    fn render_bottom_hint_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.lang().strings();
        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(36.0))
            .px_5()
            .bg(rgb(0x080a0d))
            .border_t_1()
            .border_color(rgba(0xffffff14))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_5()
                    .child(
                        div()
                            .id("hint-a")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.nav_tab == NavTab::Home && this.selected_game_id.is_none() {
                                    let focused =
                                        build_home_recent_strip(&this.games, this.running_id(), 8)
                                            .get(this.home_focus_idx)
                                            .map(|g| (*g).clone());
                                    if let Some(entry) = focused {
                                        if entry.is_installed()
                                            && entry.status != GameStatus::Running
                                        {
                                            this.launch_selected(entry.id, cx);
                                        } else {
                                            this.open_game_detail(entry.id, cx);
                                        }
                                    }
                                }
                            }))
                            .child(theme::console_button_hint(
                                "A",
                                theme::XBOX_GREEN_GLOW,
                                if self.nav_tab == NavTab::Home && self.selected_game_id.is_none() {
                                    t.hint_play_select
                                } else {
                                    t.hint_select
                                },
                            )),
                    )
                    .child(
                        div()
                            .id("hint-x")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.nav_tab == NavTab::Home && this.selected_game_id.is_none() {
                                    let focused_id =
                                        build_home_recent_strip(&this.games, this.running_id(), 8)
                                            .get(this.home_focus_idx)
                                            .map(|g| g.id.clone());
                                    if let Some(gid) = focused_id {
                                        this.open_game_detail(gid, cx);
                                    }
                                }
                            }))
                            .child(theme::console_button_hint("X", ACCENT_CYAN, t.game_card)),
                    )
                    .child(
                        div()
                            .id("hint-y")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.focus_search_in_library(window, cx);
                            }))
                            .child(theme::console_button_hint("Y", ACCENT_AMBER, t.search)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_5()
                    .child(theme::console_button_hint(
                        "[/]",
                        theme::TEXT_SECONDARY,
                        t.hint_tabs,
                    ))
                    .child(
                        div()
                            .id("hint-g")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_guide = !this.show_guide;
                                cx.notify();
                            }))
                            .child(theme::console_button_hint(
                                "G",
                                theme::XBOX_GREEN_GLOW,
                                t.guide,
                            )),
                    )
                    .child(
                        div()
                            .id("hint-b")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.handle_back_action(cx);
                            }))
                            .child(theme::console_button_hint("B", ACCENT_RED, t.hint_back)),
                    ),
            )
    }

    fn account_display_tag(&self) -> String {
        if !self.account.unique_modern_gamertag.is_empty() {
            self.account.unique_modern_gamertag.clone()
        } else {
            self.account.gamertag.clone()
        }
    }

    fn render_avatar(&self, size: f32) -> impl IntoElement {
        if let Some(ref p) = self.account.gamerpic_path {
            if p.is_file() {
                return div()
                    .w(px(size))
                    .h(px(size))
                    .flex_shrink_0()
                    .rounded_full()
                    .overflow_hidden()
                    .border_1()
                    .border_color(theme::border_color())
                    .bg(rgb(0x101520))
                    .child(img(p.clone()).size_full().object_fit(ObjectFit::Cover));
            }
        }
        let initial = self
            .account
            .gamertag
            .chars()
            .next()
            .unwrap_or('K')
            .to_ascii_uppercase()
            .to_string();
        div()
            .flex()
            .items_center()
            .justify_center()
            .w(px(size))
            .h(px(size))
            .flex_shrink_0()
            .rounded_full()
            .bg(rgba((ACCENT_EMERALD << 8) | 0x33))
            .border_1()
            .border_color(rgba((ACCENT_EMERALD << 8) | 0x88))
            .text_sm()
            .text_color(rgb(ACCENT_EMERALD))
            .child(initial)
    }

    fn render_cover(entry: &GameEntry, height: f32) -> impl IntoElement {
        if let Some(ref p) = entry.cover_path {
            if p.is_file() {
                return div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(px(height))
                    .rounded_t_lg()
                    .overflow_hidden()
                    .bg(rgb(0x0b0f18))
                    .border_b_1()
                    .border_color(theme::border_color())
                    .child(img(p.clone()).size_full().object_fit(ObjectFit::Contain));
            }
        }
        let initials: String = entry
            .title
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_ascii_uppercase();
        div()
            .flex()
            .items_center()
            .justify_center()
            .w_full()
            .h(px(height))
            .rounded_t_lg()
            .bg(rgb(0x1b2436))
            .border_b_1()
            .border_color(theme::border_color())
            .text_2xl()
            .text_color(rgb(ACCENT_CYAN))
            .child(if initials.is_empty() {
                "K".to_owned()
            } else {
                initials
            })
    }

    fn support_color(status: SupportStatus) -> u32 {
        match status {
            SupportStatus::Supported => ACCENT_EMERALD,
            SupportStatus::ConsoleReady => ACCENT_CYAN,
            SupportStatus::ConsoleNeedsKey => ACCENT_AMBER,
            SupportStatus::NotSupported => ACCENT_RED,
        }
    }

    fn status_color(status: GameStatus) -> u32 {
        match status {
            GameStatus::Running => ACCENT_EMERALD,
            GameStatus::Installed => ACCENT_CYAN,
            GameStatus::Downloading | GameStatus::Extracting | GameStatus::Queued => ACCENT_AMBER,
            GameStatus::NotInstalled => ACCENT_INDIGO,
        }
    }

    fn render_library_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang();
        let t = lang.strings();
        let filtered: Vec<GameEntry> = filter_and_sort(
            &self.games,
            &self.search_query,
            self.filter_mode,
            self.sort_mode,
        )
        .into_iter()
        .cloned()
        .collect();

        let filters = FilterMode::all();

        div()
            .flex()
            .flex_col()
            .gap_4()
            .size_full()
            .p_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .text_xl()
                                    .text_color(theme::text_primary())
                                    .child(format!("{} ({})", t.my_games_and_apps, filtered.len())),
                            )
                            .child(div().w(px(280.0)).child(self.search_input.clone())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                theme::secondary_button(
                                    "btn-sort",
                                    format!("{}: {}", t.sort_prefix, t.sort_mode(self.sort_mode)),
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.sort_mode = this.sort_mode.next();
                                        this.clamp_focus_indices();
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                theme::secondary_button(
                                    "btn-view-mode",
                                    match self.view_mode {
                                        ViewMode::Grid => t.view_list,
                                        ViewMode::List => t.view_grid,
                                    },
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.view_mode = match this.view_mode {
                                            ViewMode::Grid => ViewMode::List,
                                            ViewMode::List => ViewMode::Grid,
                                        };
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(theme::secondary_button("btn-refresh", t.refresh).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.refresh_local_library();
                                    cx.notify();
                                }),
                            ))
                            .child(theme::primary_button("btn-add-game", t.add_game).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.show_add_modal = !this.show_add_modal;
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(filters.into_iter().map(|fm| {
                        let id: SharedString = format!("filter-{:?}", fm).into();
                        theme::toggle_pill(id, t.filter_mode(fm), self.filter_mode == fm).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.filter_mode = fm;
                                this.clamp_focus_indices();
                                cx.notify();
                            }),
                        )
                    })),
            )
            .when(self.show_add_modal, |el| {
                let xvc_tab = self.add_modal_xvc_tab;
                let inspect_out = self.xvc_inspect_output.clone();
                el.child(
                    theme::section_card()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    theme::toggle_pill(
                                        "modal-tab-store",
                                        t.tab_store_folder,
                                        !xvc_tab,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.add_modal_xvc_tab = false;
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    theme::toggle_pill("modal-tab-xvc", t.tab_console_xvc, xvc_tab)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.add_modal_xvc_tab = true;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .when(!xvc_tab, |body| {
                            body.child(
                                div()
                                    .text_sm()
                                    .text_color(theme::text_primary())
                                    .child(t.add_game_modal_title),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(self.product_id_input.clone())
                                    .child(
                                        theme::primary_button("modal-dl-pid", t.download_id)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let pid = this
                                                    .product_id_input
                                                    .read(cx)
                                                    .value()
                                                    .to_owned();
                                                this.show_add_modal = false;
                                                this.start_download(pid.clone(), pid, cx);
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(self.local_path_input.clone())
                                    .child(
                                        theme::secondary_button("modal-add-dir", t.add_folder)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let p = this
                                                    .local_path_input
                                                    .read(cx)
                                                    .value()
                                                    .to_owned();
                                                this.add_local_dir(p, cx);
                                            })),
                                    ),
                            )
                        })
                        .when(xvc_tab, |body| {
                            body.child(
                                div()
                                    .text_sm()
                                    .text_color(theme::text_primary())
                                    .child(t.import_console_pkg),
                            )
                            .child(self.xvc_pkg_input.clone())
                            .child(self.xvc_cik_input.clone())
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(t.console_clean_room_note),
                            )
                            .when_some(inspect_out, |d, txt| {
                                d.child(
                                    div()
                                        .p_2()
                                        .rounded_md()
                                        .bg(rgb(theme::BG_INPUT))
                                        .border_1()
                                        .border_color(theme::border_color())
                                        .text_xs()
                                        .text_color(theme::text_secondary())
                                        .child(txt),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        theme::secondary_button("modal-xvc-inspect", t.inspect_pkg)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.trigger_inspect_xvc(cx);
                                            })),
                                    )
                                    .child(
                                        theme::primary_button("modal-xvc-unpack", t.extract_add)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.trigger_unpack_xvc(cx);
                                            })),
                                    ),
                            )
                        }),
                )
            })
            .child(
                div()
                    .id("library-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(if filtered.is_empty() {
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .h(px(260.0))
                            .gap_2()
                            .child(
                                div()
                                    .text_base()
                                    .text_color(theme::text_secondary())
                                    .child(t.no_matching_games),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(t.no_matching_games_hint),
                            )
                    } else if self.view_mode == ViewMode::Grid {
                        div().flex().flex_wrap().gap_4().children(
                            filtered.into_iter().enumerate().map(|(card_idx, entry)| {
                                let card_focused =
                                    self.controller_count > 0 && card_idx == self.library_focus_idx;
                                let gid = entry.id.clone();
                                let gid_fav = entry.id.clone();
                                let gid_act = entry.id.clone();
                                let pid_dl =
                                    entry.product_id.clone().unwrap_or_else(|| entry.id.clone());
                                let title_dl = entry.title.clone();
                                let card_id: SharedString = format!("card-{}", entry.id).into();
                                let fav_id: SharedString = format!("fav-{}", entry.id).into();
                                let act_id: SharedString = format!("act-{}", entry.id).into();
                                let is_running = entry.status == GameStatus::Running;
                                let is_inst = entry.is_installed();
                                let status_hex = Self::status_color(entry.status);

                                div()
                                    .id(card_id)
                                    .flex()
                                    .flex_col()
                                    .w(px(240.0))
                                    .rounded_lg()
                                    .bg(theme::bg_card())
                                    .hover(|s| s.bg(theme::bg_card_hover()))
                                    .border_2()
                                    .border_color(if card_focused {
                                        rgb(theme::FOCUS_RING)
                                    } else {
                                        rgba(0xffffff1a)
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_game_detail(gid.clone(), cx);
                                    }))
                                    .child(Self::render_cover(&entry, 160.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .p_3()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_1()
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .overflow_hidden()
                                                            .text_sm()
                                                            .text_color(theme::text_primary())
                                                            .child(entry.title.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(fav_id)
                                                            .text_sm()
                                                            .text_color(if entry.favorite {
                                                                rgb(ACCENT_AMBER)
                                                            } else {
                                                                theme::text_muted()
                                                            })
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.toggle_favorite(
                                                                        &gid_fav, cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child(if entry.favorite {
                                                                "★"
                                                            } else {
                                                                "☆"
                                                            }),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .gap_1()
                                                    .child(theme::badge_pill(
                                                        t.item_kind(entry.item_kind),
                                                        ACCENT_INDIGO,
                                                    ))
                                                    .child(theme::badge_pill(
                                                        t.support_status(entry.support_status),
                                                        Self::support_color(entry.support_status),
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(theme::badge_pill(
                                                        t.game_status(entry.status),
                                                        status_hex,
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(theme::text_muted())
                                                            .child(entry.format_size()),
                                                    ),
                                            )
                                            .child(if is_running {
                                                theme::danger_button(act_id, t.stop).on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.stop_running(cx);
                                                    }),
                                                )
                                            } else if is_inst {
                                                theme::primary_button(act_id, t.play).on_click(
                                                    cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.launch_selected(gid_act.clone(), cx);
                                                    }),
                                                )
                                            } else if matches!(
                                                entry.status,
                                                GameStatus::Downloading
                                                    | GameStatus::Queued
                                                    | GameStatus::Extracting
                                            ) {
                                                let dl_job =
                                                    self.find_download_for_product(&pid_dl);
                                                let label = dl_job
                                                    .map(|j| format_queue_button_label(j, t))
                                                    .unwrap_or_else(|| t.view_queue.to_owned());
                                                let fill_pct = dl_job
                                                    .map(|j| {
                                                        if j.state == DownloadState::Extracting
                                                            && j.percent <= 0.0
                                                        {
                                                            100.0
                                                        } else {
                                                            j.percent
                                                        }
                                                    })
                                                    .unwrap_or(0.0);
                                                theme::progress_button(
                                                    act_id,
                                                    label,
                                                    fill_pct,
                                                    ACCENT_CYAN,
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.nav_tab = NavTab::Downloads;
                                                    cx.notify();
                                                }))
                                            } else if entry.support_status
                                                == SupportStatus::ConsoleNeedsKey
                                            {
                                                theme::secondary_button(act_id, t.add_cik).on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.show_add_modal = true;
                                                        this.add_modal_xvc_tab = true;
                                                        this.xvc_inspect_output = None;
                                                        cx.notify();
                                                    }),
                                                )
                                            } else if entry.support_status
                                                == SupportStatus::NotSupported
                                            {
                                                theme::secondary_button(
                                                    act_id,
                                                    t.support_not_supported,
                                                )
                                            } else {
                                                theme::secondary_button(act_id, t.download)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.start_download(
                                                            pid_dl.clone(),
                                                            title_dl.clone(),
                                                            cx,
                                                        );
                                                    }))
                                            }),
                                    )
                            }),
                        )
                    } else {
                        div().flex().flex_col().gap_2().children(
                            filtered.into_iter().enumerate().map(|(row_idx, entry)| {
                                let row_focused =
                                    self.controller_count > 0 && row_idx == self.library_focus_idx;
                                let gid = entry.id.clone();
                                let gid_act = entry.id.clone();
                                let pid_dl =
                                    entry.product_id.clone().unwrap_or_else(|| entry.id.clone());
                                let title_dl = entry.title.clone();
                                let row_id: SharedString = format!("row-{}", entry.id).into();
                                let act_id: SharedString = format!("ract-{}", entry.id).into();
                                let status_hex = Self::status_color(entry.status);
                                div()
                                    .id(row_id)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .p_3()
                                    .rounded_lg()
                                    .bg(theme::bg_card())
                                    .hover(|s| s.bg(theme::bg_card_hover()))
                                    .border_2()
                                    .border_color(if row_focused {
                                        rgb(theme::FOCUS_RING)
                                    } else {
                                        rgba(0xffffff1a)
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_game_detail(gid.clone(), cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(theme::text_primary())
                                                    .child(entry.title.clone()),
                                            )
                                            .child(theme::badge_pill(
                                                t.item_kind(entry.item_kind),
                                                ACCENT_INDIGO,
                                            ))
                                            .child(theme::badge_pill(
                                                t.support_status(entry.support_status),
                                                Self::support_color(entry.support_status),
                                            ))
                                            .child(theme::badge_pill(
                                                t.game_status(entry.status),
                                                status_hex,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::text_muted())
                                                    .child(entry.format_size()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::text_muted())
                                                    .child(
                                                        lang.format_playtime(entry.playtime_secs),
                                                    ),
                                            )
                                            .child(if entry.status == GameStatus::Running {
                                                theme::danger_button(act_id, t.stop).on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.stop_running(cx);
                                                    }),
                                                )
                                            } else if entry.is_installed() {
                                                theme::primary_button(act_id, t.play).on_click(
                                                    cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.launch_selected(gid_act.clone(), cx);
                                                    }),
                                                )
                                            } else if entry.support_status
                                                == SupportStatus::ConsoleNeedsKey
                                            {
                                                theme::secondary_button(act_id, t.add_cik).on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.show_add_modal = true;
                                                        this.add_modal_xvc_tab = true;
                                                        this.xvc_inspect_output = None;
                                                        cx.notify();
                                                    }),
                                                )
                                            } else if entry.support_status
                                                == SupportStatus::NotSupported
                                            {
                                                theme::secondary_button(
                                                    act_id,
                                                    t.support_not_supported,
                                                )
                                            } else {
                                                theme::secondary_button(act_id, t.download)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.start_download(
                                                            pid_dl.clone(),
                                                            title_dl.clone(),
                                                            cx,
                                                        );
                                                    }))
                                            }),
                                    )
                            }),
                        )
                    }),
            )
    }

    fn render_detail_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang();
        let t = lang.strings();
        let Some(entry) = self.selected_game().cloned() else {
            return div()
                .id("detail-scroll-empty")
                .p_5()
                .child(t.game_not_found);
        };
        let cfg = self.ensure_game_config(&entry.id);
        let gid = entry.id.clone();
        let pid_dl = entry.product_id.clone().unwrap_or_else(|| entry.id.clone());
        let title_dl = entry.title.clone();
        let install_dir_opt = entry.install_dir.clone();
        let checkpoints = self
            .checkpoints_cache
            .get(&entry.id)
            .cloned()
            .unwrap_or_default();
        let achievements = self
            .achievements_cache
            .get(&entry.id)
            .cloned()
            .unwrap_or_default();
        let audit_text = self
            .audit_outputs
            .get(&entry.id)
            .cloned()
            .unwrap_or_else(|| t.no_audit_output.to_owned());
        let game_log_lines = self.game_logs.get(&entry.id).cloned().unwrap_or_default();

        let tabs = [
            (DetailTab::Overview, t.detail_tab(DetailTab::Overview)),
            (DetailTab::Settings, t.detail_tab(DetailTab::Settings)),
            (DetailTab::Saves, t.detail_tab(DetailTab::Saves)),
            (
                DetailTab::Achievements,
                t.detail_tab(DetailTab::Achievements),
            ),
            (DetailTab::Audit, t.detail_tab(DetailTab::Audit)),
            (DetailTab::Logs, t.detail_tab(DetailTab::Logs)),
        ];

        div()
            .id("detail-scroll")
            .flex()
            .flex_col()
            .gap_4()
            .size_full()
            .p_5()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        theme::secondary_button("detail-back", t.back).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.selected_game_id = None;
                                this.confirm_uninstall_id = None;
                                this.confirm_push_id = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(theme::badge_pill(
                                t.support_status(entry.support_status),
                                Self::support_color(entry.support_status),
                            ))
                            .when(entry.multiplayer_capable, |r| {
                                r.child(theme::badge_pill(
                                    t.live_multiplayer,
                                    theme::XBOX_GREEN_GLOW,
                                ))
                            })
                            .child(theme::badge_pill(
                                t.game_status(entry.status),
                                Self::status_color(entry.status),
                            )),
                    ),
            )
            .child(
                theme::section_card().child(
                    div()
                        .flex()
                        .gap_5()
                        .items_center()
                        .child(div().w(px(260.0)).child(Self::render_cover(&entry, 150.0)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .flex_1()
                                .child(
                                    div()
                                        .text_2xl()
                                        .text_color(theme::text_primary())
                                        .child(entry.title.clone()),
                                )
                                .child(
                                    div().text_sm().text_color(theme::text_secondary()).child(
                                        entry
                                            .publisher
                                            .clone()
                                            .unwrap_or_else(|| t.unknown_publisher.to_owned()),
                                    ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .child(theme::badge_pill(
                                            t.item_kind(entry.item_kind),
                                            ACCENT_INDIGO,
                                        ))
                                        .child(theme::badge_pill(
                                            format!("{}: {}", t.title_id_label, entry.title_id),
                                            ACCENT_CYAN,
                                        ))
                                        .when_some(entry.product_id.clone(), |d, pid| {
                                            d.child(theme::badge_pill(
                                                format!("{}: {pid}", t.product_label),
                                                ACCENT_INDIGO,
                                            ))
                                        })
                                        .when(!entry.devices.is_empty(), |d| {
                                            d.child(theme::badge_pill(
                                                entry.devices.join(", "),
                                                theme::TEXT_SECONDARY,
                                            ))
                                        })
                                        .child(theme::badge_pill(
                                            entry.format_size(),
                                            ACCENT_EMERALD,
                                        ))
                                        .child(theme::badge_pill(
                                            lang.format_playtime(entry.playtime_secs),
                                            ACCENT_AMBER,
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .pt_2()
                                        .child(if entry.status == GameStatus::Running {
                                            theme::danger_button("dt-stop", t.stop_game).on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.stop_running(cx);
                                                }),
                                            )
                                        } else if entry.is_installed() {
                                            let g1 = gid.clone();
                                            theme::primary_button("dt-play", t.play_game).on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.launch_selected(g1.clone(), cx);
                                                }),
                                            )
                                        } else if matches!(
                                            entry.status,
                                            GameStatus::Downloading
                                                | GameStatus::Queued
                                                | GameStatus::Extracting
                                        ) {
                                            theme::secondary_button("dt-queue", t.view_queue)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.selected_game_id = None;
                                                    this.nav_tab = NavTab::Downloads;
                                                    cx.notify();
                                                }))
                                        } else if entry.support_status
                                            == SupportStatus::ConsoleNeedsKey
                                        {
                                            theme::secondary_button("dt-cik", t.import_console_pkg)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.selected_game_id = None;
                                                    this.nav_tab = NavTab::Library;
                                                    this.show_add_modal = true;
                                                    this.add_modal_xvc_tab = true;
                                                    this.xvc_inspect_output = None;
                                                    cx.notify();
                                                }))
                                        } else if entry.support_status
                                            == SupportStatus::NotSupported
                                        {
                                            theme::secondary_button(
                                                "dt-unsup",
                                                t.support_not_supported,
                                            )
                                        } else {
                                            let p = pid_dl.clone();
                                            let title_c = title_dl.clone();
                                            theme::primary_button("dt-dl", t.download).on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.start_download(
                                                        p.clone(),
                                                        title_c.clone(),
                                                        cx,
                                                    );
                                                }),
                                            )
                                        })
                                        .when(entry.is_installed(), |d| {
                                            let g_aud = gid.clone();
                                            let g_ver = gid.clone();
                                            let g_syn = gid.clone();
                                            let g_ck = gid.clone();
                                            let g_bk = gid.clone();
                                            let g_clr = gid.clone();
                                            let g_uni = gid.clone();
                                            let open_dir = install_dir_opt.clone();
                                            d.child(
                                                theme::secondary_button(
                                                    "dt-sync",
                                                    t.pull_cloud_saves,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.run_game_tool(
                                                        g_syn.clone(),
                                                        ToolKind::CloudPull,
                                                        cx,
                                                    );
                                                })),
                                            )
                                            .child(
                                                theme::secondary_button("dt-ckpt", t.checkpoint)
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.run_game_tool(
                                                                g_ck.clone(),
                                                                ToolKind::Checkpoint,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                            .child(
                                                theme::secondary_button("dt-audit", t.audit)
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.run_game_tool(
                                                                g_aud.clone(),
                                                                ToolKind::Audit,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                            .child(
                                                theme::secondary_button("dt-verify", t.verify)
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.run_game_tool(
                                                                g_ver.clone(),
                                                                ToolKind::Verify,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                            .child(
                                                theme::secondary_button("dt-bake", t.bake_shaders)
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.run_game_tool(
                                                                g_bk.clone(),
                                                                ToolKind::Bake,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                            .when_some(open_dir, |el, dir| {
                                                el.child(
                                                    theme::secondary_button(
                                                        "dt-open",
                                                        t.open_folder,
                                                    )
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if let Err(e) =
                                                            open_path_in_file_manager(&dir)
                                                        {
                                                            this.toast = Some(e);
                                                            cx.notify();
                                                        }
                                                    })),
                                                )
                                            })
                                            .child(
                                                theme::secondary_button(
                                                    "dt-clr-pfx",
                                                    t.clear_prefix,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.run_game_tool(
                                                        g_clr.clone(),
                                                        ToolKind::ClearPrefix,
                                                        cx,
                                                    );
                                                })),
                                            )
                                            .child(
                                                if self.confirm_uninstall_id.as_deref()
                                                    == Some(gid.as_str())
                                                {
                                                    theme::danger_button(
                                                        "dt-uninst-confirm",
                                                        t.confirm_uninstall,
                                                    )
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.confirm_uninstall_id = None;
                                                        this.run_game_tool(
                                                            g_uni.clone(),
                                                            ToolKind::Uninstall,
                                                            cx,
                                                        );
                                                    }))
                                                } else {
                                                    let g_arm = gid.clone();
                                                    theme::secondary_button(
                                                        "dt-uninst",
                                                        t.uninstall,
                                                    )
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.confirm_uninstall_id =
                                                            Some(g_arm.clone());
                                                        cx.notify();
                                                    }))
                                                },
                                            )
                                        }),
                                ),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(tabs.into_iter().map(|(tab, label)| {
                        let id: SharedString = format!("dtab-{:?}", tab).into();
                        theme::toggle_pill(id, label, self.detail_tab == tab).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.detail_tab = tab;
                                cx.notify();
                            },
                        ))
                    })),
            )
            .child(match self.detail_tab {
                DetailTab::Overview => theme::section_card()
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::text_primary())
                            .child(t.title_summary),
                    )
                    .child(
                        div().text_sm().text_color(theme::text_secondary()).child(
                            entry
                                .description
                                .clone()
                                .unwrap_or_else(|| t.no_description_hint.to_owned()),
                        ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(format!(
                                "Package: {}  ·  {}",
                                entry.package_kind.label(),
                                entry.support_reason.clone().unwrap_or_default()
                            )),
                    )
                    .when_some(entry.install_dir.clone(), |d, p| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(format!("{}: {}", t.install_path, p.display())),
                        )
                    })
                    .when_some(entry.exe_name.clone(), |d, exe| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(format!("{}: {exe}", t.executable)),
                        )
                    }),
                DetailTab::Settings => {
                    let g_save = gid.clone();
                    let g_rt = gid.clone();
                    let g_pr = gid.clone();
                    let g_tg = gid.clone();
                    let g_ov = gid.clone();
                    let g_off = gid.clone();
                    let g_mp = gid.clone();
                    let g_cs = gid.clone();
                    let g_ob = gid.clone();
                    let g_nm = gid.clone();
                    let g_nv = gid.clone();
                    let g_as = gid.clone();

                    theme::section_card()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .w(px(140.0))
                                        .text_sm()
                                        .text_color(theme::text_secondary())
                                        .child(t.runtime_backend),
                                )
                                .children(["proton", "wine", "native"].into_iter().map(|rt| {
                                    let active = cfg.runtime == rt;
                                    let g = g_rt.clone();
                                    let id: SharedString = format!("cfg-rt-{rt}").into();
                                    theme::toggle_pill(id, rt, active).on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.game_configs
                                                .entry(g.clone())
                                                .or_default()
                                                .runtime = rt.to_owned();
                                            cx.notify();
                                        },
                                    ))
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .w(px(140.0))
                                        .text_sm()
                                        .text_color(theme::text_secondary())
                                        .child(t.hardware_profile),
                                )
                                .children(["series-x", "series-s", "pc-gdk"].into_iter().map(
                                    |pf| {
                                        let active = cfg.profile == pf;
                                        let g = g_pr.clone();
                                        let id: SharedString = format!("cfg-pf-{pf}").into();
                                        theme::toggle_pill(id, t.profile_label(pf), active)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.game_configs
                                                    .entry(g.clone())
                                                    .or_default()
                                                    .profile = pf.to_owned();
                                                cx.notify();
                                            }))
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .w(px(140.0))
                                        .text_sm()
                                        .text_color(theme::text_secondary())
                                        .child(t.smart_delivery_target),
                                )
                                .children(["auto", "pc", "scarlett", "xboxone"].into_iter().map(
                                    |tg| {
                                        let active = cfg.target_override == tg;
                                        let g = g_tg.clone();
                                        let id: SharedString = format!("cfg-tg-{tg}").into();
                                        theme::toggle_pill(id, tg, active).on_click(cx.listener(
                                            move |this, _, _, cx| {
                                                this.game_configs
                                                    .entry(g.clone())
                                                    .or_default()
                                                    .target_override = tg.to_owned();
                                                cx.notify();
                                            },
                                        ))
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .w(px(140.0))
                                        .text_sm()
                                        .text_color(theme::text_secondary())
                                        .child(t.cik_key_path),
                                )
                                .child(self.game_cik_input.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .w(px(140.0))
                                        .text_sm()
                                        .text_color(theme::text_secondary())
                                        .child(t.overlay_mode),
                                )
                                .children(["auto", "fuse", "symlink", "none"].into_iter().map(
                                    |ov| {
                                        let active = cfg.overlay == ov;
                                        let g = g_ov.clone();
                                        let id: SharedString = format!("cfg-ov-{ov}").into();
                                        theme::toggle_pill(id, t.overlay_label(ov), active)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.game_configs
                                                    .entry(g.clone())
                                                    .or_default()
                                                    .overlay = ov.to_owned();
                                                cx.notify();
                                            }))
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    theme::toggle_pill(
                                        "cfg-mp",
                                        t.live_multiplayer,
                                        cfg.live_multiplayer,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let c =
                                                this.game_configs.entry(g_mp.clone()).or_default();
                                            c.live_multiplayer = !c.live_multiplayer;
                                            if c.live_multiplayer {
                                                c.offline = false;
                                                c.auth_sign = true;
                                            }
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    theme::toggle_pill("cfg-offline", t.offline_mode, cfg.offline)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let c =
                                                this.game_configs.entry(g_off.clone()).or_default();
                                            c.offline = !c.offline;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    theme::toggle_pill("cfg-cs", t.cloud_sync, cfg.cloud_sync)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let c =
                                                this.game_configs.entry(g_cs.clone()).or_default();
                                            c.cloud_sync = !c.cloud_sync;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    theme::toggle_pill(
                                        "cfg-ob",
                                        t.override_bundled,
                                        cfg.override_bundled,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let c =
                                                this.game_configs.entry(g_ob.clone()).or_default();
                                            c.override_bundled = !c.override_bundled;
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    theme::toggle_pill(
                                        "cfg-nm",
                                        t.disable_host_codec,
                                        cfg.no_media_codec,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let c =
                                                this.game_configs.entry(g_nm.clone()).or_default();
                                            c.no_media_codec = !c.no_media_codec;
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    theme::toggle_pill("cfg-nvapi", t.nvidia_nvapi, cfg.nvapi)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let c =
                                                this.game_configs.entry(g_nv.clone()).or_default();
                                            c.nvapi = !c.nvapi;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    theme::toggle_pill(
                                        "cfg-auth-sign",
                                        t.sign_xbl_requests,
                                        cfg.auth_sign,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let c =
                                                this.game_configs.entry(g_as.clone()).or_default();
                                            c.auth_sign = !c.auth_sign;
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .w(px(140.0))
                                        .text_sm()
                                        .text_color(theme::text_secondary())
                                        .child(t.cloud_remote),
                                )
                                .child(self.cloud_remote_input.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .w(px(140.0))
                                        .text_sm()
                                        .text_color(theme::text_secondary())
                                        .child(t.extra_args),
                                )
                                .child(self.extra_args_input.clone()),
                        )
                        .child(div().flex().justify_end().child(
                            theme::primary_button("cfg-save", t.save_settings).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.save_current_game_cfg(&g_save, cx);
                                }),
                            ),
                        ))
                }
                DetailTab::Saves => {
                    let save_sum = self
                        .save_summaries
                        .get(&entry.id)
                        .cloned()
                        .unwrap_or_default();
                    let cloud_out = self.cloud_status_outputs.get(&entry.id).cloned();
                    let saves_dir = self.settings.data_dir.join("saves").join(
                        sanitize_title_id(&entry.title_id).unwrap_or_else(|| "invalid".to_owned()),
                    );
                    let g_pull = gid.clone();
                    let g_push = gid.clone();
                    let g_stat = gid.clone();
                    let push_armed = self.confirm_push_id.as_deref() == Some(gid.as_str());
                    let sync_badge = if save_sum.synced_count > 0 {
                        format!("{} ({})", t.synced_word, save_sum.synced_count)
                    } else {
                        t.not_synced_yet.to_owned()
                    };
                    let sync_color = if save_sum.synced_count > 0 {
                        ACCENT_EMERALD
                    } else {
                        ACCENT_AMBER
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(
                            theme::section_card()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(theme::text_primary())
                                        .child(t.cloud_saves),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .child(theme::badge_pill(
                                            format!(
                                                "{} {}",
                                                save_sum.file_count, t.local_save_files
                                            ),
                                            ACCENT_CYAN,
                                        ))
                                        .child(theme::badge_pill(
                                            format_bytes(save_sum.total_bytes),
                                            ACCENT_INDIGO,
                                        ))
                                        .child(theme::badge_pill(sync_badge, sync_color)),
                                )
                                .when_some(save_sum.remote_id.clone(), |d, rid| {
                                    d.child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::text_muted())
                                            .child(format!("{}: {rid}", t.remote_label)),
                                    )
                                })
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .child(
                                            theme::primary_button("sv-pull", t.pull_cloud_saves)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.run_game_tool(
                                                        g_pull.clone(),
                                                        ToolKind::CloudPull,
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .child(
                                            theme::secondary_button(
                                                "sv-status",
                                                t.check_cloud_status,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.run_game_tool(
                                                        g_stat.clone(),
                                                        ToolKind::CloudStatus,
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        )
                                        .child(if push_armed {
                                            theme::danger_button(
                                                "sv-push-confirm",
                                                t.confirm_push_cloud,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.confirm_push_id = None;
                                                    this.run_game_tool(
                                                        g_push.clone(),
                                                        ToolKind::CloudPush,
                                                        cx,
                                                    );
                                                }),
                                            )
                                        } else {
                                            theme::secondary_button("sv-push", t.push_local_saves)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.confirm_push_id = Some(g_push.clone());
                                                    cx.notify();
                                                }))
                                        })
                                        .child(
                                            theme::secondary_button("sv-open", t.open_saves_folder)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let _ = std::fs::create_dir_all(&saves_dir);
                                                    if let Err(e) =
                                                        open_path_in_file_manager(&saves_dir)
                                                    {
                                                        this.toast = Some(e);
                                                        cx.notify();
                                                    }
                                                })),
                                        ),
                                )
                                .when_some(cloud_out, |d, out| {
                                    d.child(
                                        div()
                                            .p_3()
                                            .rounded_md()
                                            .bg(rgb(theme::BG_INPUT))
                                            .border_1()
                                            .border_color(theme::border_color())
                                            .text_xs()
                                            .text_color(theme::text_secondary())
                                            .child(out),
                                    )
                                }),
                        )
                        .child(
                            theme::section_card()
                                .child(div().text_sm().text_color(theme::text_primary()).child(
                                    format!("{} ({})", t.checkpoints_label, checkpoints.len()),
                                ))
                                .child(if checkpoints.is_empty() {
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(t.no_checkpoints_hint)
                                } else {
                                    div().flex().flex_col().gap_2().children(
                                        checkpoints.into_iter().map(|cp| {
                                            let g_cp = gid.clone();
                                            let cp_name = cp.name.clone();
                                            let btn_id: SharedString =
                                                format!("cp-res-{}", cp.name).into();
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .p_2()
                                                .rounded_md()
                                                .bg(theme::bg_card())
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .text_color(theme::text_primary())
                                                        .child(cp.name),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme::text_muted())
                                                                .child(format_bytes(cp.size_bytes)),
                                                        )
                                                        .child(
                                                            theme::secondary_button(
                                                                btn_id, t.restore,
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.restore_checkpoint(
                                                                        g_cp.clone(),
                                                                        cp_name.clone(),
                                                                        cx,
                                                                    );
                                                                },
                                                            )),
                                                        ),
                                                )
                                        }),
                                    )
                                }),
                        )
                        .child({
                            let backups = self
                                .backups_cache
                                .get(&entry.id)
                                .cloned()
                                .unwrap_or_default();
                            theme::section_card()
                                .child(div().text_sm().text_color(theme::text_primary()).child(
                                    format!("{} ({})", t.backups_and_conflicts, backups.len()),
                                ))
                                .child(if backups.is_empty() {
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(t.no_backups_hint)
                                } else {
                                    div().flex().flex_col().gap_2().children(
                                        backups.into_iter().map(|bk| {
                                            let g_bk = gid.clone();
                                            let bk_path = bk.path.clone();
                                            let btn_id: SharedString =
                                                format!("bk-res-{}", bk.name).into();
                                            let badge_color = if bk.kind == "conflict" {
                                                ACCENT_AMBER
                                            } else {
                                                ACCENT_CYAN
                                            };
                                            let bk_label = t.backup_kind_label(&bk.kind);
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .p_2()
                                                .rounded_md()
                                                .bg(theme::bg_card())
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .text_sm()
                                                                .text_color(theme::text_primary())
                                                                .child(bk.name),
                                                        )
                                                        .child(theme::badge_pill(
                                                            bk_label,
                                                            badge_color,
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme::text_muted())
                                                                .child(format!(
                                                                    "{} {}, {}",
                                                                    bk.file_count,
                                                                    t.files_word,
                                                                    format_bytes(bk.total_bytes)
                                                                )),
                                                        )
                                                        .child(
                                                            theme::secondary_button(
                                                                btn_id, t.restore,
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.restore_backup(
                                                                        g_bk.clone(),
                                                                        bk_path.clone(),
                                                                        cx,
                                                                    );
                                                                },
                                                            )),
                                                        ),
                                                )
                                        }),
                                    )
                                })
                        })
                }
                DetailTab::Achievements => {
                    let g_ach = gid.clone();
                    let total_count = achievements.len();
                    let unlocked_count = achievements.iter().filter(|a| a.unlocked).count();
                    let earned_gs: u32 = achievements
                        .iter()
                        .filter(|a| a.unlocked)
                        .map(|a| a.gamerscore)
                        .sum();
                    let total_gs: u32 = achievements.iter().map(|a| a.gamerscore).sum();
                    let header_text = if total_count > 0 {
                        format!(
                            "{} ({unlocked_count} / {total_count}, {earned_gs} / {total_gs} G)",
                            t.tab_achievements
                        )
                    } else {
                        format!(
                            "{} ({} / {}, {} G)",
                            t.tab_achievements,
                            entry.achievements_unlocked,
                            entry.achievements_total,
                            entry.gamerscore
                        )
                    };
                    theme::section_card()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(theme::text_primary())
                                        .child(header_text),
                                )
                                .child(
                                    theme::primary_button("ach-sync", t.sync_achievements)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.run_game_tool(
                                                g_ach.clone(),
                                                ToolKind::AchievementSync,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                        .child(if achievements.is_empty() {
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(t.no_achievements_detail_hint)
                        } else {
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .children(achievements.into_iter().map(|a| {
                                    let icon_el = if let Some(ref ip) = a.icon_path {
                                        if ip.is_file() {
                                            div()
                                                .w(px(40.0))
                                                .h(px(40.0))
                                                .flex_shrink_0()
                                                .rounded_md()
                                                .overflow_hidden()
                                                .bg(rgb(0x101520))
                                                .child(
                                                    img(ip.clone())
                                                        .size_full()
                                                        .object_fit(ObjectFit::Cover),
                                                )
                                        } else {
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .w(px(40.0))
                                                .h(px(40.0))
                                                .flex_shrink_0()
                                                .rounded_md()
                                                .bg(rgba((ACCENT_INDIGO << 8) | 0x2a))
                                                .text_xs()
                                                .text_color(rgb(ACCENT_INDIGO))
                                                .child(format!("{}G", a.gamerscore))
                                        }
                                    } else {
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w(px(40.0))
                                            .h(px(40.0))
                                            .flex_shrink_0()
                                            .rounded_md()
                                            .bg(rgba(
                                                (if a.unlocked {
                                                    ACCENT_EMERALD
                                                } else {
                                                    ACCENT_INDIGO
                                                } << 8)
                                                    | 0x2a,
                                            ))
                                            .text_xs()
                                            .text_color(rgb(if a.unlocked {
                                                ACCENT_EMERALD
                                            } else {
                                                ACCENT_INDIGO
                                            }))
                                            .child(format!("{}G", a.gamerscore))
                                    };
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .p_2()
                                        .rounded_md()
                                        .bg(theme::bg_card())
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_3()
                                                .flex_1()
                                                .child(icon_el)
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .child(
                                                            div()
                                                                .text_sm()
                                                                .text_color(theme::text_primary())
                                                                .child(a.name),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme::text_muted())
                                                                .child(a.description),
                                                        ),
                                                ),
                                        )
                                        .child(theme::badge_pill(
                                            if a.unlocked {
                                                format!("{} {}G", t.unlocked_word, a.gamerscore)
                                            } else {
                                                format!("{}%", a.progress_pct)
                                            },
                                            if a.unlocked {
                                                ACCENT_EMERALD
                                            } else {
                                                ACCENT_INDIGO
                                            },
                                        ))
                                }))
                        })
                }
                DetailTab::Audit => theme::section_card()
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::text_primary())
                            .child(t.audit_output_title),
                    )
                    .child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(rgb(theme::BG_INPUT))
                            .border_1()
                            .border_color(theme::border_color())
                            .text_xs()
                            .text_color(theme::text_secondary())
                            .child(audit_text),
                    ),
                DetailTab::Logs => theme::section_card()
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::text_primary())
                            .child(t.runtime_log_title),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_3()
                            .rounded_md()
                            .bg(rgb(theme::BG_INPUT))
                            .border_1()
                            .border_color(theme::border_color())
                            .children(if game_log_lines.is_empty() {
                                vec![div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(t.no_runtime_output)]
                            } else {
                                game_log_lines
                                    .into_iter()
                                    .rev()
                                    .take(40)
                                    .rev()
                                    .map(|l| {
                                        div().text_xs().text_color(theme::text_secondary()).child(l)
                                    })
                                    .collect()
                            }),
                    ),
            })
    }

    fn find_download_for_product(&self, product_id: &str) -> Option<&DownloadJob> {
        self.downloads
            .iter()
            .find(|j| j.state.is_active() && j.product_id.eq_ignore_ascii_case(product_id))
            .or_else(|| {
                self.downloads
                    .iter()
                    .rev()
                    .find(|j| j.product_id.eq_ignore_ascii_case(product_id))
            })
    }

    fn render_store_action_button(
        &self,
        btn_id: SharedString,
        support_status: SupportStatus,
        installed_gid: Option<String>,
        pid: String,
        title: String,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let t = self.lang().strings();
        if let Some(gid) = installed_gid {
            if self.is_game_running(&gid) {
                return theme::danger_button(btn_id, t.stop)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stop_running(cx);
                    }))
                    .into_any_element();
            }
            return theme::primary_button(btn_id, t.play)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.launch_selected(gid.clone(), cx);
                }))
                .into_any_element();
        }
        if let Some(job) = self.find_download_for_product(&pid) {
            if job.state.is_active() {
                let fill_pct = if job.state == DownloadState::Extracting && job.percent <= 0.0 {
                    100.0
                } else {
                    job.percent
                };
                return theme::progress_button(
                    btn_id,
                    format_queue_button_label(job, t),
                    fill_pct,
                    ACCENT_CYAN,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.nav_tab = NavTab::Downloads;
                    cx.notify();
                }))
                .into_any_element();
            }
            if job.state == DownloadState::Paused {
                return theme::progress_button(
                    btn_id,
                    format_queue_button_label(job, t),
                    job.percent,
                    ACCENT_AMBER,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_download(pid.clone(), title.clone(), cx);
                }))
                .into_any_element();
            }
            if job.state == DownloadState::Failed {
                return theme::secondary_button(btn_id, t.retry)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.start_download(pid.clone(), title.clone(), cx);
                    }))
                    .into_any_element();
            }
        }
        if support_status == SupportStatus::ConsoleNeedsKey {
            theme::secondary_button(btn_id, t.add_cik)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.nav_tab = NavTab::Library;
                    this.show_add_modal = true;
                    this.add_modal_xvc_tab = true;
                    this.xvc_inspect_output = None;
                    cx.notify();
                }))
                .into_any_element()
        } else if support_status == SupportStatus::NotSupported {
            theme::secondary_button(btn_id, t.support_not_supported).into_any_element()
        } else {
            theme::secondary_button(btn_id, t.download)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_download(pid.clone(), title.clone(), cx);
                }))
                .into_any_element()
        }
    }

    fn render_store_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.lang().strings();
        let owned: Vec<GameEntry> = self
            .games
            .iter()
            .filter(|g| g.source == GameSource::XboxAccount && g.item_kind == ItemKind::Game)
            .cloned()
            .collect();

        div()
            .id("store-scroll")
            .flex()
            .flex_col()
            .gap_4()
            .size_full()
            .p_5()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xl()
                            .text_color(theme::text_primary())
                            .child(t.store_title),
                    )
                    .child(
                        theme::primary_button(
                            "store-sync",
                            if self.account.syncing {
                                t.syncing
                            } else {
                                t.sync_account_library
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.account.syncing {
                                this.sync_account_library(cx);
                            }
                        })),
                    ),
            )
            .child(
                theme::section_card()
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::text_primary())
                            .child(t.store_lookup_title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.product_id_input.clone())
                            .child(theme::secondary_button("store-lookup", t.lookup).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let v = this.product_id_input.read(cx).value().to_owned();
                                    this.lookup_catalog_product(v, cx);
                                }),
                            ))
                            .child(theme::primary_button("store-dl-now", t.download).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let v = this.product_id_input.read(cx).value().to_owned();
                                    this.start_download(v.clone(), v, cx);
                                }),
                            )),
                    ),
            )
            .when(!self.catalog_results.is_empty(), |el| {
                el.child(div().flex().flex_col().gap_2().children(
                    self.catalog_results.iter().cloned().map(|c| {
                        let pid = c.product_id.clone().unwrap_or_else(|| c.id.clone());
                        let title = c.title.clone();
                        let installed_match = self
                            .games
                            .iter()
                            .find(|loc| {
                                loc.is_installed()
                                    && loc
                                        .product_id
                                        .as_deref()
                                        .is_some_and(|p| p.eq_ignore_ascii_case(&pid))
                            })
                            .map(|loc| loc.id.clone());
                        let btn_id: SharedString = format!("cat-dl-{pid}").into();
                        theme::section_card().child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_base()
                                                .text_color(theme::text_primary())
                                                .child(c.title.clone()),
                                        )
                                        .child(
                                            div().text_xs().text_color(theme::text_muted()).child(
                                                format!(
                                                    "{} | {}",
                                                    pid,
                                                    c.publisher.unwrap_or_default()
                                                ),
                                            ),
                                        ),
                                )
                                .child(div().w(px(200.0)).child(self.render_store_action_button(
                                    btn_id,
                                    c.support_status,
                                    installed_match,
                                    pid,
                                    title,
                                    cx,
                                ))),
                        )
                    }),
                ))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        theme::toggle_pill(
                            "store-tab-owned",
                            format!("{} ({})", t.store_tab_owned, owned.len()),
                            !self.store_gamepass_tab,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.store_gamepass_tab = false;
                            cx.notify();
                        })),
                    )
                    .child(
                        theme::toggle_pill(
                            "store-tab-gamepass",
                            if self.gamepass_all_ids.is_empty() {
                                t.store_tab_gamepass.to_owned()
                            } else {
                                format!(
                                    "{} ({}/{})",
                                    t.store_tab_gamepass,
                                    self.gamepass_entries.len(),
                                    self.gamepass_all_ids.len()
                                )
                            },
                            self.store_gamepass_tab,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.store_gamepass_tab = true;
                            if this.gamepass_entries.is_empty() && !this.gamepass_loading {
                                this.load_gamepass_catalog(cx);
                            }
                            cx.notify();
                        })),
                    ),
            )
            .when(!self.store_gamepass_tab, |el| {
                el.child(if owned.is_empty() {
                    theme::section_card().child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(t.store_empty_hint),
                    )
                } else {
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_3()
                        .children(owned.into_iter().map(|g| {
                            let pid = g.product_id.clone().unwrap_or_else(|| g.id.clone());
                            let title = g.title.clone();
                            let btn_id: SharedString = format!("own-dl-{}", g.id).into();
                            div()
                                .flex()
                                .flex_col()
                                .justify_between()
                                .gap_2()
                                .w(px(250.0))
                                .rounded_lg()
                                .overflow_hidden()
                                .bg(theme::bg_card())
                                .border_1()
                                .border_color(theme::border_color())
                                .child(Self::render_cover(&g, 180.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .p_3()
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(theme::text_primary())
                                                .child(g.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap_1()
                                                .child(theme::badge_pill(
                                                    t.item_kind(g.item_kind),
                                                    ACCENT_INDIGO,
                                                ))
                                                .child(theme::badge_pill(
                                                    t.support_status(g.support_status),
                                                    Self::support_color(g.support_status),
                                                ))
                                                .child(theme::badge_pill(
                                                    t.game_status(g.status),
                                                    Self::status_color(g.status),
                                                )),
                                        )
                                        .child(self.render_store_action_button(
                                            btn_id,
                                            g.support_status,
                                            g.is_installed().then(|| g.id.clone()),
                                            pid,
                                            title,
                                            cx,
                                        )),
                                )
                        }))
                })
            })
            .when(self.store_gamepass_tab, |el| {
                let has_more = self.gamepass_entries.len() < self.gamepass_all_ids.len();
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(t.gamepass_hint),
                        )
                        .child(
                            theme::secondary_button(
                                "gp-refresh",
                                if self.gamepass_loading {
                                    t.loading_gamepass
                                } else {
                                    t.load_gamepass
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.gamepass_loading {
                                    this.load_gamepass_catalog(cx);
                                }
                            })),
                        ),
                )
                .child(if self.gamepass_entries.is_empty() {
                    theme::section_card().child(
                        div().text_xs().text_color(theme::text_muted()).child(
                            if self.gamepass_loading {
                                t.loading_gamepass
                            } else {
                                t.gamepass_hint
                            },
                        ),
                    )
                } else {
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_3()
                        .children(self.gamepass_entries.iter().map(|g| {
                            let pid = g.product_id.clone().unwrap_or_else(|| g.id.clone());
                            let title = g.title.clone();
                            let installed_match = self
                                .games
                                .iter()
                                .find(|loc| {
                                    loc.is_installed()
                                        && loc
                                            .product_id
                                            .as_deref()
                                            .is_some_and(|p| p.eq_ignore_ascii_case(&pid))
                                })
                                .map(|loc| loc.id.clone());
                            let gp_status = if installed_match
                                .as_deref()
                                .is_some_and(|gid| self.is_game_running(gid))
                            {
                                Some(GameStatus::Running)
                            } else if installed_match.is_some() {
                                Some(GameStatus::Installed)
                            } else if let Some(job) = self.find_download_for_product(&pid) {
                                match job.state {
                                    DownloadState::Queued | DownloadState::Resolving => {
                                        Some(GameStatus::Queued)
                                    }
                                    DownloadState::Downloading => Some(GameStatus::Downloading),
                                    DownloadState::Extracting => Some(GameStatus::Extracting),
                                    _ => None,
                                }
                            } else {
                                None
                            };
                            let btn_id: SharedString = format!("gp-dl-{pid}").into();
                            div()
                                .flex()
                                .flex_col()
                                .justify_between()
                                .w(px(250.0))
                                .rounded_lg()
                                .overflow_hidden()
                                .bg(theme::bg_card())
                                .border_1()
                                .border_color(theme::border_color())
                                .child(Self::render_cover(g, 180.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .p_3()
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(theme::text_primary())
                                                .child(g.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap_1()
                                                .child(theme::badge_pill(
                                                    t.gamepass_badge,
                                                    theme::XBOX_GREEN_GLOW,
                                                ))
                                                .child(theme::badge_pill(
                                                    t.support_status(g.support_status),
                                                    Self::support_color(g.support_status),
                                                ))
                                                .when_some(gp_status, |row, st| {
                                                    row.child(theme::badge_pill(
                                                        t.game_status(st),
                                                        Self::status_color(st),
                                                    ))
                                                }),
                                        )
                                        .child(self.render_store_action_button(
                                            btn_id,
                                            g.support_status,
                                            installed_match,
                                            pid,
                                            title,
                                            cx,
                                        )),
                                )
                        }))
                })
                .when(has_more, |d| {
                    d.child(
                        div().flex().justify_center().pt_2().child(
                            theme::secondary_button(
                                "gp-load-more",
                                if self.gamepass_loading {
                                    t.loading_gamepass
                                } else {
                                    t.load_more
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load_more_gamepass(cx);
                            })),
                        ),
                    )
                })
            })
    }

    fn render_downloads_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.lang().strings();
        div()
            .id("downloads-scroll")
            .flex()
            .flex_col()
            .gap_4()
            .size_full()
            .p_5()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xl()
                            .text_color(theme::text_primary())
                            .child(format!("{} ({})", t.nav_queue, self.downloads.len())),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(t.persisted_downloads_note),
                    ),
            )
            .child(if self.downloads.is_empty() {
                theme::section_card().child(
                    div()
                        .text_sm()
                        .text_color(theme::text_muted())
                        .child(t.no_downloads),
                )
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(self.downloads.iter().map(|job| {
                        let jid_pause = job.id.clone();
                        let jid_rm = job.id.clone();
                        let pid_retry = job.product_id.clone();
                        let title_retry = job.title.clone();
                        let color = match job.state {
                            DownloadState::Completed => ACCENT_EMERALD,
                            DownloadState::Failed => ACCENT_RED,
                            DownloadState::Paused => ACCENT_AMBER,
                            _ => ACCENT_CYAN,
                        };
                        let id_p: SharedString = format!("dl-pause-{}", job.id).into();
                        let id_r: SharedString = format!("dl-resume-{}", job.id).into();
                        let id_x: SharedString = format!("dl-rm-{}", job.id).into();

                        theme::section_card()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_base()
                                                    .text_color(theme::text_primary())
                                                    .child(job.title.clone()),
                                            )
                                            .child(theme::badge_pill(
                                                t.download_state(job.state),
                                                color,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .when(job.state.is_active(), |d| {
                                                d.child(
                                                    theme::secondary_button(id_p, t.pause)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.pause_download(&jid_pause, cx);
                                                            },
                                                        )),
                                                )
                                            })
                                            .when(
                                                matches!(
                                                    job.state,
                                                    DownloadState::Paused | DownloadState::Failed
                                                ),
                                                |d| {
                                                    d.child(
                                                        theme::primary_button(
                                                            id_r,
                                                            if job.state == DownloadState::Paused {
                                                                t.resume
                                                            } else {
                                                                t.retry
                                                            },
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.start_download(
                                                                    pid_retry.clone(),
                                                                    title_retry.clone(),
                                                                    cx,
                                                                );
                                                            },
                                                        )),
                                                    )
                                                },
                                            )
                                            .when(job.state == DownloadState::Completed, |d| {
                                                let match_id = self
                                                    .games
                                                    .iter()
                                                    .find(|g| {
                                                        g.is_installed()
                                                            && g.product_id.as_deref().is_some_and(
                                                                |p| {
                                                                    p.eq_ignore_ascii_case(
                                                                        &job.product_id,
                                                                    )
                                                                },
                                                            )
                                                    })
                                                    .map(|g| g.id.clone());
                                                d.when_some(match_id, |el, gid| {
                                                    let play_id: SharedString =
                                                        format!("dl-play-{}", job.id).into();
                                                    el.child(
                                                        theme::primary_button(play_id, t.play)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.launch_selected(
                                                                        gid.clone(),
                                                                        cx,
                                                                    );
                                                                },
                                                            )),
                                                    )
                                                })
                                            })
                                            .child(
                                                theme::secondary_button(id_x, t.remove).on_click(
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.remove_download(&jid_rm, cx);
                                                    }),
                                                ),
                                            ),
                                    ),
                            )
                            .child(theme::progress_bar(job.percent, color))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(format!(
                                        "{:.1}%  {}  {}",
                                        job.percent, job.speed_text, job.eta_text
                                    ))
                                    .child(format!(
                                        "{} | {} {}",
                                        job.market, job.threads, t.threads_word
                                    )),
                            )
                            .when_some(
                                (job.state == DownloadState::Failed)
                                    .then(|| job.error.clone())
                                    .flatten(),
                                |d, err| {
                                    d.child(div().text_xs().text_color(rgb(ACCENT_RED)).child(err))
                                },
                            )
                            .when_some(job.logs.last().cloned(), |d, last| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_secondary())
                                        .child(last),
                                )
                            })
                    }))
            })
    }

    fn render_accounts_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.lang().strings();
        let presence_raw = self
            .account
            .presence
            .as_ref()
            .map(|p| p.state.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Unknown");
        let presence_state = t.presence_label(presence_raw);
        let presence_color = match presence_raw.to_ascii_lowercase().as_str() {
            "online" => ACCENT_EMERALD,
            "away" => ACCENT_AMBER,
            _ => theme::TEXT_MUTED,
        };
        let active_title_line = self.account.presence.as_ref().and_then(|p| {
            if let Some(title) = p.active_titles.first() {
                let name = if title.title_name.is_empty() {
                    format!("Title {}", title.title_id)
                } else {
                    title.title_name.clone()
                };
                Some(format!("{}: {name}", t.active_prefix))
            } else {
                p.last_seen_title_name
                    .as_ref()
                    .filter(|s| !s.is_empty())
                    .map(|n| format!("{}: {n}", t.last_seen_prefix))
            }
        });
        let friends_preview: Vec<_> = self.account.friends.iter().take(20).cloned().collect();

        div()
            .id("accounts-scroll")
            .flex()
            .flex_col()
            .gap_4()
            .size_full()
            .p_5()
            .overflow_y_scroll()
            .child(
                div()
                    .text_xl()
                    .text_color(theme::text_primary())
                    .child(t.accounts_title),
            )
            .child(
                theme::section_card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(self.render_avatar(56.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_lg()
                                                    .text_color(theme::text_primary())
                                                    .child(self.account.gamertag.clone()),
                                            )
                                            .when(
                                                !self.account.unique_modern_gamertag.is_empty()
                                                    && self.account.unique_modern_gamertag
                                                        != self.account.gamertag,
                                                |d| {
                                                    d.child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(theme::text_secondary())
                                                            .child(
                                                                self.account
                                                                    .unique_modern_gamertag
                                                                    .clone(),
                                                            ),
                                                    )
                                                },
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::text_muted())
                                                    .child(if self.account.xuid != 0 {
                                                        format!("XUID: {}", self.account.xuid)
                                                    } else {
                                                        t.local_offline_profile.to_owned()
                                                    }),
                                            ),
                                    ),
                            )
                            .child(theme::badge_pill(
                                if self.account.signed_in {
                                    t.signed_in
                                } else {
                                    t.not_signed_in
                                },
                                if self.account.signed_in {
                                    ACCENT_EMERALD
                                } else {
                                    ACCENT_AMBER
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(theme::badge_pill(
                                if self.account.xodus_available {
                                    t.xodus_ready
                                } else {
                                    t.xodus_missing
                                },
                                if self.account.xodus_available {
                                    ACCENT_EMERALD
                                } else {
                                    ACCENT_RED
                                },
                            ))
                            .child(theme::badge_pill(
                                if self.account.xodus_has_xsts {
                                    t.xsts_ready
                                } else {
                                    t.xsts_rebuild
                                },
                                if self.account.xodus_has_xsts {
                                    ACCENT_CYAN
                                } else {
                                    ACCENT_AMBER
                                },
                            )),
                    )
                    .when_some(self.account.xodus_path.as_ref(), |d, xp| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(format!("{}: {}", t.binary_label, xp.display())),
                        )
                    })
                    .when(self.account.token_expired, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(rgb(ACCENT_RED))
                                .child(t.token_expired_msg),
                        )
                    })
                    .when_some(self.account.last_error.clone(), |d, err| {
                        d.child(div().text_xs().text_color(rgb(ACCENT_RED)).child(err))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .pt_2()
                            .child(theme::primary_button("acc-login", t.sign_in_xbox).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.start_login(cx);
                                }),
                            ))
                            .child(
                                theme::secondary_button("acc-refresh", t.refresh_token).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.refresh_token(cx);
                                    }),
                                ),
                            )
                            .child(
                                theme::secondary_button("acc-sync", t.sync_library).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.sync_account_library(cx);
                                    }),
                                ),
                            )
                            .child(
                                theme::secondary_button(
                                    "acc-build-xodus",
                                    if self.account.building_xodus {
                                        t.building_xodus
                                    } else {
                                        t.build_xodus
                                    },
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.trigger_build_xodus(cx);
                                    },
                                )),
                            )
                            .child(theme::danger_button("acc-logout", t.sign_out).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.logout_account(cx);
                                }),
                            )),
                    ),
            )
            .child(
                theme::section_card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_base()
                                            .text_color(theme::text_primary())
                                            .child(t.social_presence),
                                    )
                                    .when(self.account.presence.is_some(), |d| {
                                        d.child(theme::badge_pill(
                                            presence_state.to_owned(),
                                            presence_color,
                                        ))
                                    }),
                            )
                            .child(
                                theme::secondary_button(
                                    "acc-refresh-social",
                                    if self.account.loading_social {
                                        t.refreshing
                                    } else {
                                        t.refresh_social
                                    },
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if this.account.signed_in {
                                            this.spawn_account_social_fetch();
                                            cx.notify();
                                        } else {
                                            this.toast = Some(
                                                this.lang().strings().signin_social_hint.to_owned(),
                                            );
                                            cx.notify();
                                        }
                                    },
                                )),
                            ),
                    )
                    .when(!self.account.signed_in, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(t.signin_social_hint),
                        )
                    })
                    .when_some(self.account.social_summary.as_ref(), |d, sum| {
                        d.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_4()
                                .text_sm()
                                .text_color(theme::text_secondary())
                                .child(format!("{}: {}", t.following, sum.following_count))
                                .child(format!("{}: {}", t.followers, sum.follower_count))
                                .child(format!(
                                    "{}: {}",
                                    t.friends_word,
                                    self.account.friends.len()
                                )),
                        )
                    })
                    .when_some(active_title_line, |d, line| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme::text_secondary())
                                .child(line),
                        )
                    })
                    .when(self.account.signed_in && !friends_preview.is_empty(), |d| {
                        d.child(div().flex().flex_col().gap_2().pt_1().children(
                            friends_preview.into_iter().map(|f| {
                                let inv_name_src = f.gamertag.clone();
                                let name = if !f.unique_modern_gamertag.is_empty() {
                                    f.unique_modern_gamertag
                                } else {
                                    f.gamertag
                                };
                                let st_raw = if f.presence_state.is_empty() {
                                    "Offline"
                                } else {
                                    f.presence_state.as_str()
                                };
                                let st = t.presence_label(st_raw);
                                let col = match st_raw.to_ascii_lowercase().as_str() {
                                    "online" => ACCENT_EMERALD,
                                    "away" => ACCENT_AMBER,
                                    _ => theme::TEXT_MUTED,
                                };
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .text_xs()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div().text_color(theme::text_primary()).child(name),
                                            )
                                            .when(!f.presence_text.is_empty(), |row| {
                                                row.child(
                                                    div()
                                                        .text_color(theme::text_muted())
                                                        .child(f.presence_text),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(theme::badge_pill(st, col))
                                            .when(
                                                self.account.signed_in
                                                    && st_raw.eq_ignore_ascii_case("online")
                                                    && self.account.active_session.is_some(),
                                                |row| {
                                                    let inv_xuid = f.xuid;
                                                    let inv_name = inv_name_src.clone();
                                                    let btn_id: SharedString =
                                                        format!("acc-inv-{inv_xuid}").into();
                                                    row.child(
                                            theme::secondary_button(btn_id, t.invite_word)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(sess) =
                                                        this.account.active_session.clone()
                                                    {
                                                        let data_dir =
                                                            this.settings.data_dir.clone();
                                                        let tx = this.tx.clone();
                                                        let nm = inv_name.clone();
                                                        let prefix =
                                                            this.lang().strings().invite_sent;
                                                        thread::spawn(move || {
                                                            let msg = match send_friend_invite(
                                                                &data_dir, &sess, inv_xuid,
                                                            ) {
                                                                Ok(_) => format!("{prefix} {nm}"),
                                                                Err(e) => {
                                                                    format!("Invite failed: {e}")
                                                                }
                                                            };
                                                            let _ = tx.send(BgEvent::Toast(msg));
                                                        });
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                                },
                                            ),
                                    )
                            }),
                        ))
                    })
                    .when(
                        self.account.signed_in
                            && self.account.social_summary.is_some()
                            && self.account.friends.is_empty(),
                        |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(t.no_friends_returned),
                            )
                        },
                    ),
            )
    }

    fn render_settings_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.lang().strings();
        div()
            .id("settings-scroll")
            .flex()
            .flex_col()
            .gap_4()
            .size_full()
            .p_5()
            .overflow_y_scroll()
            .child(
                div()
                    .text_xl()
                    .text_color(theme::text_primary())
                    .child(t.settings_title),
            )
            .child(
                theme::section_card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .p_1()
                            .rounded_md()
                            .border_2()
                            .border_color(
                                if self.controller_count > 0 && self.settings_focus_idx == 0 {
                                    rgb(theme::FOCUS_RING)
                                } else {
                                    rgba(0xffffff00)
                                },
                            )
                            .child(
                                div()
                                    .w(px(170.0))
                                    .text_sm()
                                    .text_color(theme::text_secondary())
                                    .child(t.lang_label),
                            )
                            .children(Language::all().into_iter().map(|opt| {
                                let id: SharedString = format!("gs-lang-{:?}", opt).into();
                                theme::toggle_pill(id, opt.label(t), self.settings.language == opt)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.set_language(opt, window, cx);
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(170.0))
                                    .text_sm()
                                    .text_color(theme::text_secondary())
                                    .child(t.default_games_dir),
                            )
                            .child(self.games_dir_input.clone())
                            .child(theme::primary_button("set-save-dir", t.save).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let v = this.games_dir_input.read(cx).value().to_owned();
                                    let trimmed = v.trim();
                                    if trimmed.is_empty() {
                                        this.toast = Some(
                                            this.lang().strings().toast_games_dir_empty.to_owned(),
                                        );
                                        cx.notify();
                                        return;
                                    }
                                    this.settings.games_dir = PathBuf::from(trimmed);
                                    let res = save_settings(&this.paths, &this.settings);
                                    this.refresh_local_library();
                                    if this.persist_or_toast(res) {
                                        this.toast = Some(
                                            this.lang().strings().toast_saved_games_dir.to_owned(),
                                        );
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .p_1()
                            .rounded_md()
                            .border_2()
                            .border_color(
                                if self.controller_count > 0 && self.settings_focus_idx == 1 {
                                    rgb(theme::FOCUS_RING)
                                } else {
                                    rgba(0xffffff00)
                                },
                            )
                            .child(
                                div()
                                    .w(px(170.0))
                                    .text_sm()
                                    .text_color(theme::text_secondary())
                                    .child(t.default_runtime),
                            )
                            .children(["proton", "wine", "native"].into_iter().map(|rt| {
                                let id: SharedString = format!("gs-rt-{rt}").into();
                                theme::toggle_pill(id, rt, self.settings.default_runtime == rt)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.settings.default_runtime = rt.to_owned();
                                        let _ = save_settings(&this.paths, &this.settings);
                                        cx.notify();
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .p_1()
                            .rounded_md()
                            .border_2()
                            .border_color(
                                if self.controller_count > 0 && self.settings_focus_idx == 2 {
                                    rgb(theme::FOCUS_RING)
                                } else {
                                    rgba(0xffffff00)
                                },
                            )
                            .child(
                                div()
                                    .w(px(170.0))
                                    .text_sm()
                                    .text_color(theme::text_secondary())
                                    .child(t.hardware_profile),
                            )
                            .children(["series-x", "series-s", "pc-gdk"].into_iter().map(|pf| {
                                let id: SharedString = format!("gs-pf-{pf}").into();
                                theme::toggle_pill(
                                    id,
                                    t.profile_label(pf),
                                    self.settings.default_profile == pf,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.settings.default_profile = pf.to_owned();
                                        let _ = save_settings(&this.paths, &this.settings);
                                        cx.notify();
                                    },
                                ))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .p_1()
                            .rounded_md()
                            .border_2()
                            .border_color(
                                if self.controller_count > 0 && self.settings_focus_idx == 3 {
                                    rgb(theme::FOCUS_RING)
                                } else {
                                    rgba(0xffffff00)
                                },
                            )
                            .child(
                                div()
                                    .w(px(170.0))
                                    .text_sm()
                                    .text_color(theme::text_secondary())
                                    .child(t.default_nvapi),
                            )
                            .child(
                                theme::toggle_pill(
                                    "gs-default-nvapi",
                                    if self.settings.default_nvapi {
                                        t.enabled
                                    } else {
                                        t.disabled
                                    },
                                    self.settings.default_nvapi,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.settings.default_nvapi = !this.settings.default_nvapi;
                                        let _ = save_settings(&this.paths, &this.settings);
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .p_1()
                            .rounded_md()
                            .border_2()
                            .border_color(
                                if self.controller_count > 0 && self.settings_focus_idx == 4 {
                                    rgb(theme::FOCUS_RING)
                                } else {
                                    rgba(0xffffff00)
                                },
                            )
                            .child(
                                div()
                                    .w(px(170.0))
                                    .text_sm()
                                    .text_color(theme::text_secondary())
                                    .child(t.download_threads),
                            )
                            .child(
                                theme::secondary_button("thr-dec", "-").on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.settings.download_threads = step_download_threads(
                                            this.settings.download_threads,
                                            false,
                                        );
                                        let res = save_settings(&this.paths, &this.settings);
                                        this.persist_or_toast(res);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                div()
                                    .w(px(40.0))
                                    .flex()
                                    .justify_center()
                                    .text_sm()
                                    .text_color(theme::text_primary())
                                    .child(self.settings.download_threads.to_string()),
                            )
                            .child(
                                theme::secondary_button("thr-inc", "+").on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.settings.download_threads = step_download_threads(
                                            this.settings.download_threads,
                                            true,
                                        );
                                        let res = save_settings(&this.paths, &this.settings);
                                        this.persist_or_toast(res);
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .p_1()
                            .rounded_md()
                            .border_2()
                            .border_color(
                                if self.controller_count > 0 && self.settings_focus_idx == 5 {
                                    rgb(theme::FOCUS_RING)
                                } else {
                                    rgba(0xffffff00)
                                },
                            )
                            .child(
                                div()
                                    .w(px(170.0))
                                    .text_sm()
                                    .text_color(theme::text_secondary())
                                    .child(t.store_market),
                            )
                            .children(["US", "GB", "JP", "DE", "CN", "TW", "HK"].into_iter().map(
                                |mkt| {
                                    let id: SharedString = format!("gs-mkt-{mkt}").into();
                                    theme::toggle_pill(id, mkt, self.settings.default_market == mkt)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.settings.default_market = mkt.to_owned();
                                            let _ = save_settings(&this.paths, &this.settings);
                                            cx.notify();
                                        }))
                                },
                            )),
                    )
                    .child(div().text_xs().text_color(theme::text_muted()).child(
                        match &self.proton_detected {
                            Some(p) => format!("{}: {}", t.detected_proton, p.display()),
                            None => format!("{}: {}", t.detected_proton, t.none_found),
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(format!("{}:", t.controller_label)),
                            )
                            .child(theme::badge_pill(
                                if self.controller_count > 0 {
                                    let cname = self
                                        .controller_name
                                        .as_deref()
                                        .unwrap_or(t.controller_connected);
                                    if self.running_game.is_some() {
                                        format!("{cname} · {}", t.controller_in_game)
                                    } else {
                                        cname.to_owned()
                                    }
                                } else {
                                    t.controller_none.to_owned()
                                },
                                if self.controller_count > 0 {
                                    if self.running_game.is_some() {
                                        ACCENT_AMBER
                                    } else {
                                        theme::XBOX_GREEN_GLOW
                                    }
                                } else {
                                    theme::TEXT_MUTED
                                },
                            )),
                    ),
            )
            .child(
                theme::section_card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme::text_primary())
                                    .child(t.retail_console_packages),
                            )
                            .child(theme::badge_pill(
                                format!("{} {}", self.cik_count, t.cik_keys_loaded),
                                if self.cik_count > 0 {
                                    ACCENT_CYAN
                                } else {
                                    theme::TEXT_MUTED
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(170.0))
                                    .text_sm()
                                    .text_color(theme::text_secondary())
                                    .child(t.cik_key_dir),
                            )
                            .child(self.cik_dir_input.clone())
                            .child(theme::primary_button("set-save-cik", t.save).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let v = this.cik_dir_input.read(cx).value().trim().to_owned();
                                    if !v.is_empty() {
                                        this.settings.cik_dir = PathBuf::from(v);
                                        let res = save_settings(&this.paths, &this.settings);
                                        this.persist_or_toast(res);
                                        this.reload_cik_count();
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(
                                theme::secondary_button("set-reload-cik", t.reload_keys).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.reload_cik_count();
                                        cx.notify();
                                    }),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(170.0))
                                    .text_sm()
                                    .text_color(theme::text_secondary())
                                    .child(t.smart_delivery_target),
                            )
                            .children(["auto", "pc", "scarlett", "xboxone"].into_iter().map(
                                |tg| {
                                    let id: SharedString = format!("gs-tg-{tg}").into();
                                    theme::toggle_pill(id, tg, self.settings.default_target == tg)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.settings.default_target = tg.to_owned();
                                            let _ = save_settings(&this.paths, &this.settings);
                                            cx.notify();
                                        }))
                                },
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(t.console_clean_room_note),
                    ),
            )
            .child(
                theme::section_card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme::text_primary())
                                    .child(t.live_multiplayer),
                            )
                            .child(
                                theme::toggle_pill(
                                    "gs-rta-mp",
                                    if self.settings.enable_rta_multiplayer {
                                        t.enabled
                                    } else {
                                        t.disabled
                                    },
                                    self.settings.enable_rta_multiplayer,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.settings.enable_rta_multiplayer =
                                            !this.settings.enable_rta_multiplayer;
                                        let _ = save_settings(&this.paths, &this.settings);
                                        if this.account.signed_in {
                                            this.spawn_account_multiplayer_fetch();
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(t.live_multiplayer_desc),
                    ),
            )
            .child(
                theme::section_card()
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::text_primary())
                            .child(t.external_runners),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                theme::secondary_button("inst-steam", t.install_steam).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.install_runner("install-steam", cx);
                                    }),
                                ),
                            )
                            .child(
                                theme::secondary_button("inst-heroic", t.install_heroic).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.install_runner("install-heroic", cx);
                                    }),
                                ),
                            )
                            .child(
                                theme::secondary_button("inst-lutris", t.install_lutris).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.install_runner("install-lutris", cx);
                                    }),
                                ),
                            ),
                    ),
            )
    }

    fn render_logs_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.lang().strings();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .size_full()
            .p_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xl()
                            .text_color(theme::text_primary())
                            .child(t.activity_logs_title),
                    )
                    .child(
                        theme::secondary_button("logs-clear", t.clear).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.logs.clear();
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .id("logs-scroll")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_1()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(theme::BG_INPUT))
                    .border_1()
                    .border_color(theme::border_color())
                    .overflow_y_scroll()
                    .children(
                        self.logs
                            .iter()
                            .cloned()
                            .map(|l| div().text_xs().text_color(theme::text_secondary()).child(l)),
                    ),
            )
    }
}

impl Render for KraitGuiApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_title_sync {
            let title = self.lang().strings().window_title;
            window.set_window_title(title);
            self.pending_title_sync = false;
        }
        let content = if self.selected_game_id.is_some() {
            self.render_detail_view(cx).into_any_element()
        } else {
            match self.nav_tab {
                NavTab::Home => self.render_home_view(cx).into_any_element(),
                NavTab::Library => self.render_library_view(cx).into_any_element(),
                NavTab::Store => self.render_store_view(cx).into_any_element(),
                NavTab::Downloads => self.render_downloads_view(cx).into_any_element(),
                NavTab::Accounts => self.render_accounts_view(cx).into_any_element(),
                NavTab::Settings => self.render_settings_view(cx).into_any_element(),
                NavTab::Logs => self.render_logs_view(cx).into_any_element(),
            }
        };

        let t = self.lang().strings();
        let toast_opt = self.toast.clone();
        let fh = self.root_focus.clone();

        div()
            .id("krait-dashboard-root")
            .relative()
            .track_focus(&self.root_focus)
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::bg_base())
            .text_color(theme::text_primary())
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&fh, cx);
            })
            .on_key_down(cx.listener(Self::handle_root_key_down))
            .child(self.render_top_console_bar(cx))
            .when_some(toast_opt, |el, msg| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_5()
                        .py_2()
                        .bg(rgba((theme::XBOX_GREEN_GLOW << 8) | 0x1e))
                        .border_b_1()
                        .border_color(rgba((theme::XBOX_GREEN_GLOW << 8) | 0x55))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(theme::XBOX_GREEN_GLOW))
                                .child(msg),
                        )
                        .child(
                            div()
                                .id("toast-dismiss")
                                .text_xs()
                                .text_color(theme::text_muted())
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toast = None;
                                    cx.notify();
                                }))
                                .child(t.dismiss),
                        ),
                )
            })
            .child(div().flex_1().overflow_hidden().child(content))
            .child(self.render_bottom_hint_bar(cx))
            .when(self.show_guide, |el| {
                el.child(self.render_guide_overlay(cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        format_queue_button_label, reconcile_incomplete_completed_jobs, step_download_threads,
    };
    use crate::i18n::EN;
    use crate::models::{DownloadJob, DownloadState};
    use std::path::PathBuf;

    fn sample_job(state: DownloadState, percent: f32, speed_text: &str) -> DownloadJob {
        DownloadJob {
            id: "job-1".to_owned(),
            product_id: "9SAMPLE00001".to_owned(),
            title: "SampleTitle".to_owned(),
            market: "US".to_owned(),
            dest_dir: PathBuf::from("/tmp/sample"),
            threads: 4,
            state,
            percent,
            speed_text: speed_text.to_owned(),
            eta_text: String::new(),
            pid: None,
            active_run_id: 1,
            logs: Vec::new(),
            error: None,
        }
    }

    #[test]
    fn queue_button_labels_reflect_all_download_states() {
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Queued, 0.0, ""), &EN),
            EN.dl_queued
        );
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Resolving, 0.0, ""), &EN),
            EN.dl_resolving
        );
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Downloading, 0.0, ""), &EN),
            format!("{}...", EN.dl_downloading)
        );
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Downloading, 42.4, ""), &EN),
            format!("{} 42%", EN.dl_downloading)
        );
        assert_eq!(
            format_queue_button_label(
                &sample_job(DownloadState::Downloading, 67.8, "12.5 MiB/s"),
                &EN
            ),
            format!("{} 68% · 12.5 MiB/s", EN.dl_downloading)
        );
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Extracting, 0.0, ""), &EN),
            format!("{}...", EN.dl_extracting)
        );
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Extracting, 80.0, ""), &EN),
            format!("{} 80%", EN.dl_extracting)
        );
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Extracting, 100.0, ""), &EN),
            format!("{}...", EN.dl_extracting)
        );
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Paused, 0.0, ""), &EN),
            EN.resume
        );
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Paused, 35.0, ""), &EN),
            format!("{} (35%)", EN.resume)
        );
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Failed, 20.0, ""), &EN),
            EN.retry
        );
        assert_eq!(
            format_queue_button_label(&sample_job(DownloadState::Completed, 100.0, ""), &EN),
            EN.dl_completed
        );
    }

    #[test]
    fn download_thread_steps_traverse_clean_powers_and_bounds() {
        let mut v = 1;
        let mut up = vec![v];
        while v < 32 {
            v = step_download_threads(v, true);
            up.push(v);
        }
        assert_eq!(up, vec![1, 2, 4, 8, 12, 16, 20, 24, 28, 32]);
        assert_eq!(step_download_threads(32, true), 32);

        let mut down = vec![v];
        while v > 1 {
            v = step_download_threads(v, false);
            down.push(v);
        }
        down.reverse();
        assert_eq!(down, up);
        assert_eq!(step_download_threads(1, false), 1);
    }

    #[test]
    fn reconcile_incomplete_completed_jobs_marks_empty_dest_failed() {
        let base = std::env::temp_dir().join(format!(
            "krait_gui_reconcile_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let incomplete_dir = base.join("incomplete");
        let complete_dir = base.join("complete");
        std::fs::create_dir_all(&incomplete_dir).unwrap();
        std::fs::create_dir_all(&complete_dir).unwrap();
        std::fs::write(incomplete_dir.join(".xodus-streaming-tmp.msixvc"), b"tmp").unwrap();
        std::fs::write(complete_dir.join("MicrosoftGame.config"), b"<Game/>").unwrap();

        let make_job = |id: &str, dir: std::path::PathBuf, state: DownloadState| DownloadJob {
            id: id.to_owned(),
            product_id: "9SAMPLE00001".to_owned(),
            title: "SampleTitle".to_owned(),
            market: "US".to_owned(),
            dest_dir: dir,
            threads: 4,
            state,
            percent: 100.0,
            speed_text: "10 MiB/s".to_owned(),
            eta_text: "Done".to_owned(),
            pid: None,
            active_run_id: 0,
            logs: Vec::new(),
            error: None,
        };

        let mut jobs = vec![
            make_job("j1", incomplete_dir, DownloadState::Completed),
            make_job("j2", complete_dir, DownloadState::Completed),
            make_job("j3", base.join("missing"), DownloadState::Paused),
        ];

        assert!(reconcile_incomplete_completed_jobs(&mut jobs));
        assert_eq!(jobs[0].state, DownloadState::Failed);
        assert_eq!(jobs[0].percent, 0.0);
        assert!(jobs[0].speed_text.is_empty());
        assert!(jobs[0].eta_text.is_empty());
        assert_eq!(
            jobs[0].error.as_deref(),
            Some("Incomplete download: no extracted game files found")
        );
        assert_eq!(jobs[1].state, DownloadState::Completed);
        assert_eq!(jobs[2].state, DownloadState::Paused);
        assert!(!reconcile_incomplete_completed_jobs(&mut jobs));

        let _ = std::fs::remove_dir_all(&base);
    }
}
