// SPDX-License-Identifier: GPL-3.0-only

use crate::config::default_data_dir;
use crate::msixvc::{resolve_device_bound_session, resolve_online_session, XodusSession};
use krait_cloud::achievements::{
    sync_achievements_with_backend, AchievementRecord, AchievementState, AchievementStore,
    XboxAchievementsClient,
};
use krait_cloud::notify::{
    notify_achievement_unlocked, notify_achievements_summary, NotificationConfig,
};
use krait_cloud::spool::{SpoolEvent, SpoolReader};
use krait_cloud::sync::{
    compute_sync_status, sync_saves, CloudSaveBackend, ConflictPolicy, LocalDirBackend, RemoteSpec,
    SyncDirection, WebDavBackend, XboxConnectedStorageBackend,
};
use krait_cloud::{derive_scid, XboxAuthContext};
use krait_inspect::manifest::{find_game_manifest, parse_game_manifest};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct TitleSyncContext {
    pub title_id: String,
    pub scid: String,
    pub pfn: Option<String>,
    pub display_name: String,
    pub save_dir: PathBuf,
    pub achievements_dir: PathBuf,
    pub event_spool: PathBuf,
}

pub fn sanitize_title_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "00000000".to_owned()
    } else {
        cleaned
    }
}

pub fn validate_explicit_title_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(format!(
            "invalid TitleId '{trimmed}': must contain only ASCII letters, digits, '_', or '-'"
        ));
    }
    Ok(trimmed.to_owned())
}

impl TitleSyncContext {
    pub fn from_target(
        target: &str,
        data_dir: &Path,
        scid_override: Option<&str>,
    ) -> Result<Self, String> {
        let p = Path::new(target);
        let (title_id, manifest_scid, manifest_pfn, display_name) = if p.is_dir() {
            if let Some((cfg_path, kind)) = find_game_manifest(p) {
                let xml = fs::read_to_string(&cfg_path)
                    .map_err(|e| format!("failed to read {}: {e}", cfg_path.display()))?;
                let manifest = parse_game_manifest(kind, &xml);
                let tid = manifest
                    .title_id
                    .as_deref()
                    .map(sanitize_title_id)
                    .unwrap_or_else(|| "00000000".to_owned());
                let name = manifest.display_name.unwrap_or_else(|| tid.clone());
                let pfn = manifest.identity.as_ref().and_then(|id| {
                    krait_cloud::derive_package_family_name(&id.name, &id.publisher)
                });
                (tid, manifest.scid, pfn, name)
            } else {
                let fallback = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(sanitize_title_id)
                    .unwrap_or_else(|| "00000000".to_owned());
                (fallback.clone(), None, None, fallback)
            }
        } else if p.is_file() {
            let parent = p
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            if let Some((cfg_path, kind)) = find_game_manifest(parent) {
                let xml = fs::read_to_string(&cfg_path).unwrap_or_default();
                let manifest = parse_game_manifest(kind, &xml);
                let tid = manifest
                    .title_id
                    .as_deref()
                    .map(sanitize_title_id)
                    .unwrap_or_else(|| "00000000".to_owned());
                let name = manifest.display_name.unwrap_or_else(|| tid.clone());
                let pfn = manifest.identity.as_ref().and_then(|id| {
                    krait_cloud::derive_package_family_name(&id.name, &id.publisher)
                });
                (tid, manifest.scid, pfn, name)
            } else {
                ("00000000".to_owned(), None, None, "00000000".to_owned())
            }
        } else {
            let tid = validate_explicit_title_id(target)?;
            (tid.clone(), None, None, tid)
        };

        let explicit_scid = scid_override
            .map(str::to_owned)
            .or_else(|| env::var("KRAIT_SCID").ok())
            .filter(|s| !s.trim().is_empty())
            .or(manifest_scid);
        let scid = derive_scid(&title_id, explicit_scid.as_deref());
        let save_dir = data_dir.join("saves").join(&title_id);
        let achievements_dir = data_dir.join("achievements").join(&title_id);
        let event_spool = achievements_dir.join("events.spool");

        Ok(Self {
            title_id,
            scid,
            pfn: manifest_pfn,
            display_name,
            save_dir,
            achievements_dir,
            event_spool,
        })
    }
}

pub fn auth_from_session(session: &XodusSession, title_id: &str, scid: &str) -> XboxAuthContext {
    auth_from_session_with_pfn(session, title_id, scid, None)
}

pub fn auth_from_session_with_pfn(
    session: &XodusSession,
    title_id: &str,
    scid: &str,
    pfn: Option<String>,
) -> XboxAuthContext {
    XboxAuthContext {
        xuid: session.xuid.to_string(),
        gamertag: session.gamertag.clone(),
        authorization: session.token.clone(),
        scid: scid.to_owned(),
        title_id: title_id.to_owned(),
        not_after_epoch: session.not_after_epoch,
        pfn: pfn.filter(|s| !s.trim().is_empty()),
    }
}

pub fn resolve_connected_storage_auth(
    data_dir: &Path,
    ctx: &mut TitleSyncContext,
    fallback_session: Option<&XodusSession>,
) -> Option<XboxAuthContext> {
    let sess = resolve_device_bound_session(data_dir, "http://xboxlive.com")
        .ok()
        .or_else(|| fallback_session.cloned())?;
    let cache_dir = data_dir.join("cache");
    let now = krait_cloud::unix_now_secs();
    if let Some(meta) = krait_cloud::load_cached_title_metadata(
        &cache_dir,
        &ctx.title_id,
        now,
        krait_cloud::DEFAULT_TITLE_METADATA_TTL_SECS,
    ) {
        if !meta.scid.is_empty() {
            ctx.scid = meta.scid;
        }
        if !meta.pfn.is_empty() {
            ctx.pfn = Some(meta.pfn);
        }
    } else if let Some(tid_u32) = krait_cloud::title_id_to_u32(&ctx.title_id) {
        if let Ok(Some(meta)) = krait_cloud::fetch_title_metadata(sess.xuid, tid_u32, &sess.token) {
            if !meta.scid.is_empty() {
                ctx.scid = meta.scid.clone();
            }
            if !meta.pfn.is_empty() {
                ctx.pfn = Some(meta.pfn.clone());
            }
            let _ = krait_cloud::save_cached_title_metadata(&cache_dir, &ctx.title_id, &meta, now);
        }
    }
    Some(auth_from_session_with_pfn(
        &sess,
        &ctx.title_id,
        &ctx.scid,
        ctx.pfn.clone(),
    ))
}

pub fn build_backend(
    remote_spec: &str,
    auth: Option<&XboxAuthContext>,
) -> Result<Box<dyn CloudSaveBackend>, String> {
    build_backend_with_options(remote_spec, auth, false)
}

pub fn build_backend_with_options(
    remote_spec: &str,
    auth: Option<&XboxAuthContext>,
    allow_retail_write: bool,
) -> Result<Box<dyn CloudSaveBackend>, String> {
    let spec = RemoteSpec::parse(remote_spec)?;
    match spec {
        RemoteSpec::XboxLive => {
            let ctx = auth.cloned().ok_or(
                "Xbox Live cloud sync requires an active session (run `krait-run xodus-auth` and `krait-run xodus-token`)",
            )?;
            Ok(Box::new(
                XboxConnectedStorageBackend::new(ctx, None).with_retail_write(allow_retail_write),
            ))
        }
        RemoteSpec::LocalDir(path) => Ok(Box::new(LocalDirBackend::new(path))),
        RemoteSpec::WebDav {
            url,
            username,
            password,
            bearer_token,
        } => {
            let user = username.or_else(|| env::var("KRAIT_CLOUD_USER").ok());
            let pass = password.or_else(|| env::var("KRAIT_CLOUD_PASS").ok());
            let tok = bearer_token.or_else(|| env::var("KRAIT_CLOUD_TOKEN").ok());
            Ok(Box::new(WebDavBackend::new(url, user, pass, tok)))
        }
    }
}

fn resolve_remote_spec(
    explicit: Option<&str>,
    online_auth: Option<&XboxAuthContext>,
) -> Result<String, String> {
    if let Some(raw) = explicit.filter(|s| !s.trim().is_empty()) {
        return Ok(raw.to_owned());
    }
    if let Ok(env_val) = env::var("KRAIT_CLOUD_REMOTE") {
        if !env_val.trim().is_empty() {
            return Ok(env_val);
        }
    }
    if online_auth.is_some() {
        return Ok("xbox".to_owned());
    }
    Err(
        "no cloud remote configured; pass --remote <dir-or-url> (or set KRAIT_CLOUD_REMOTE), or run `krait-run xodus-auth` and `krait-run xodus-token` for Xbox Live sync"
            .to_owned(),
    )
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SessionMonitorStats {
    pub achievement_updates: usize,
    pub unlocked_count: usize,
    pub game_events: usize,
    pub dirty_save_events: usize,
    pub ui_requests: usize,
}

pub struct SessionMonitor {
    stop_flag: Arc<AtomicBool>,
    handle: Option<JoinHandle<SessionMonitorStats>>,
}

fn process_spool_events(
    events: Vec<SpoolEvent>,
    ctx: &TitleSyncContext,
    notify_cfg: &NotificationConfig,
    auth: Option<&XboxAuthContext>,
    stats: &mut SessionMonitorStats,
) {
    if events.is_empty() {
        return;
    }
    let Ok(mut store) = AchievementStore::load_or_create(
        &ctx.achievements_dir,
        &ctx.title_id,
        &ctx.scid,
        &ctx.display_name,
    ) else {
        return;
    };
    let mut store_dirty = false;

    for event in events {
        match event {
            SpoolEvent::AchievementUpdate { id, percent } => {
                stats.achievement_updates += 1;
                let outcome = store.update_progress(&id, percent);
                if outcome.progress_changed {
                    store_dirty = true;
                    if let Some(a) = auth {
                        let client = XboxAchievementsClient::new(a.clone(), None);
                        if client
                            .push_achievement_progress(
                                &ctx.title_id,
                                &ctx.scid,
                                &id,
                                outcome.record.progress_percent,
                            )
                            .is_ok()
                        {
                            if let Some(entry) = store.data.achievements.get_mut(&id) {
                                entry.pending_cloud_sync = false;
                                entry.synced_at_epoch = Some(krait_cloud::unix_now_secs());
                            }
                        }
                    }
                }
                if outcome.newly_unlocked {
                    stats.unlocked_count += 1;
                    let _ =
                        notify_achievement_unlocked(notify_cfg, &ctx.display_name, &outcome.record);
                }
            }
            SpoolEvent::AchievementShowUi => {
                stats.ui_requests += 1;
                let summary = store.summary();
                let _ = notify_achievements_summary(notify_cfg, &ctx.display_name, &summary);
            }
            SpoolEvent::GameEvent { name, increment } => {
                stats.game_events += 1;
                let outcomes = store.record_game_event(&name, increment);
                store_dirty = true;
                for outcome in outcomes {
                    if outcome.newly_unlocked {
                        stats.unlocked_count += 1;
                        let _ = notify_achievement_unlocked(
                            notify_cfg,
                            &ctx.display_name,
                            &outcome.record,
                        );
                    }
                }
            }
            SpoolEvent::SaveDirty { .. } => {
                stats.dirty_save_events += 1;
            }
        }
    }

    if store_dirty {
        let _ = store.save();
    }
}

impl SessionMonitor {
    pub fn start(
        ctx: TitleSyncContext,
        notify_cfg: NotificationConfig,
        auth: Option<XboxAuthContext>,
    ) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop_flag);
        let handle = thread::spawn(move || {
            let mut reader = SpoolReader::new(ctx.event_spool.clone());
            let mut stats = SessionMonitorStats::default();
            while !stop_worker.load(Ordering::Acquire) {
                let events = reader.poll();
                process_spool_events(events, &ctx, &notify_cfg, auth.as_ref(), &mut stats);
                thread::sleep(Duration::from_millis(250));
            }
            let tail = reader.poll();
            process_spool_events(tail, &ctx, &notify_cfg, auth.as_ref(), &mut stats);
            stats
        });
        Self {
            stop_flag,
            handle: Some(handle),
        }
    }

    fn stop_inner(&mut self) -> SessionMonitorStats {
        self.stop_flag.store(true, Ordering::Release);
        self.handle
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or_default()
    }

    pub fn stop_and_join(mut self) -> SessionMonitorStats {
        self.stop_inner()
    }
}

impl Drop for SessionMonitor {
    fn drop(&mut self) {
        let _ = self.stop_inner();
    }
}

fn remote_needs_xbox_session(explicit: Option<&str>) -> bool {
    let raw = explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            std::env::var("KRAIT_CLOUD_REMOTE")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        });
    match raw {
        Some(spec) => matches!(RemoteSpec::parse(&spec), Ok(RemoteSpec::XboxLive)),
        None => true,
    }
}

pub fn handle_sync_command(args: &[String]) -> Result<i32, String> {
    let mut target: Option<String> = None;
    let mut direction = SyncDirection::Bidirectional;
    let mut status_only = false;
    let mut remote: Option<String> = None;
    let mut scid: Option<String> = None;
    let mut policy = ConflictPolicy::Newest;
    let mut data_dir = default_data_dir();
    let mut json_out = false;
    let mut allow_cloud_write = env::var("KRAIT_CLOUD_ALLOW_WRITE")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--pull" {
            direction = SyncDirection::PullOnly;
        } else if a == "--push" {
            direction = SyncDirection::PushOnly;
        } else if a == "--status" {
            status_only = true;
        } else if a == "--allow-cloud-write" {
            allow_cloud_write = true;
        } else if a == "--json" {
            json_out = true;
        } else if a == "--remote" {
            i += 1;
            remote = Some(args.get(i).ok_or("--remote requires a value")?.clone());
        } else if let Some(v) = a.strip_prefix("--remote=") {
            remote = Some(v.to_owned());
        } else if a == "--scid" {
            i += 1;
            scid = Some(args.get(i).ok_or("--scid requires a value")?.clone());
        } else if let Some(v) = a.strip_prefix("--scid=") {
            scid = Some(v.to_owned());
        } else if let Some(v) = a.strip_prefix("--conflict=") {
            policy = ConflictPolicy::parse(v).ok_or_else(|| {
                format!("invalid conflict policy '{v}' (expected newest, local, remote, or both)")
            })?;
        } else if a == "--conflict" {
            i += 1;
            let v = args.get(i).ok_or("--conflict requires a value")?;
            policy = ConflictPolicy::parse(v).ok_or_else(|| {
                format!("invalid conflict policy '{v}' (expected newest, local, remote, or both)")
            })?;
        } else if a == "--data-dir" {
            i += 1;
            data_dir = PathBuf::from(args.get(i).ok_or("--data-dir requires a path")?);
        } else if let Some(v) = a.strip_prefix("--data-dir=") {
            data_dir = PathBuf::from(v);
        } else if a.starts_with('-') {
            return Err(format!("unknown flag for sync: {a}"));
        } else if target.is_none() {
            target = Some(a.to_owned());
        } else {
            return Err(format!("unexpected extra argument for sync: {a}"));
        }
        i += 1;
    }

    let tgt = target.ok_or("sync requires a game directory or TitleId")?;
    let mut ctx = TitleSyncContext::from_target(&tgt, &data_dir, scid.as_deref())?;
    let session = if remote_needs_xbox_session(remote.as_deref()) {
        resolve_online_session(&data_dir)
    } else {
        None
    };
    let initial_auth = session
        .as_ref()
        .map(|s| auth_from_session_with_pfn(s, &ctx.title_id, &ctx.scid, ctx.pfn.clone()));
    let remote_spec = resolve_remote_spec(remote.as_deref(), initial_auth.as_ref())?;
    let is_xbox_remote = matches!(RemoteSpec::parse(&remote_spec), Ok(RemoteSpec::XboxLive));
    let auth = if is_xbox_remote {
        resolve_connected_storage_auth(&data_dir, &mut ctx, session.as_ref()).or(initial_auth)
    } else {
        initial_auth
    };
    let backend = build_backend_with_options(&remote_spec, auth.as_ref(), allow_cloud_write)?;

    if status_only {
        let status =
            compute_sync_status(&ctx.save_dir, &ctx.title_id, &ctx.scid, backend.as_ref())?;
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&status).map_err(|e| e.to_string())?
            );
        } else {
            println!("Title:        {} ({})", ctx.display_name, ctx.title_id);
            println!("Remote:       {}", status.remote_id);
            println!("To upload:    {}", status.to_upload.len());
            println!("To download:  {}", status.to_download.len());
            println!("Delete local: {}", status.to_delete_local.len());
            println!("Delete remote:{}", status.to_delete_remote.len());
            println!("Conflicts:    {}", status.conflicts.len());
            println!("Unchanged:    {}", status.unchanged);
        }
        return Ok(0);
    }

    let report = sync_saves(
        &ctx.save_dir,
        &ctx.title_id,
        &ctx.scid,
        backend.as_ref(),
        direction,
        policy,
    )?;
    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
    } else {
        println!("Title:        {} ({})", ctx.display_name, ctx.title_id);
        println!("Remote:       {}", report.remote_id);
        println!("Uploaded:     {}", report.uploaded.len());
        println!("Downloaded:   {}", report.downloaded.len());
        println!("Deleted loc:  {}", report.deleted_local.len());
        println!("Deleted rem:  {}", report.deleted_remote.len());
        println!("Conflicts:    {}", report.conflicts.len());
        println!("Unchanged:    {}", report.unchanged);
    }
    Ok(0)
}

#[allow(clippy::cognitive_complexity)]
pub fn handle_achievements_command(args: &[String]) -> Result<i32, String> {
    let mut target: Option<String> = None;
    let mut list_mode = false;
    let mut unlocked_only = false;
    let mut do_sync = false;
    let mut remote: Option<String> = None;
    let mut unlock_id: Option<String> = None;
    let mut progress_op: Option<(String, u32)> = None;
    let mut meta_name: Option<String> = None;
    let mut meta_desc: Option<String> = None;
    let mut meta_gs: Option<u32> = None;
    let mut do_reset = false;
    let mut scid: Option<String> = None;
    let mut data_dir = default_data_dir();
    let mut json_out = false;
    let mut no_notifications = env::var("KRAIT_NOTIFICATIONS")
        .ok()
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no"));

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--list" {
            list_mode = true;
        } else if a == "--unlocked" {
            list_mode = true;
            unlocked_only = true;
        } else if a == "--sync" {
            do_sync = true;
        } else if a == "--reset" {
            do_reset = true;
        } else if a == "--json" {
            json_out = true;
        } else if a == "--no-notifications" {
            no_notifications = true;
        } else if a == "--remote" {
            i += 1;
            remote = Some(args.get(i).ok_or("--remote requires a value")?.clone());
        } else if let Some(v) = a.strip_prefix("--remote=") {
            remote = Some(v.to_owned());
        } else if a == "--unlock" {
            i += 1;
            unlock_id = Some(args.get(i).ok_or("--unlock requires an id")?.clone());
        } else if a == "--progress" {
            i += 1;
            let id = args
                .get(i)
                .ok_or("--progress requires <id> <percent>")?
                .clone();
            i += 1;
            let pct_raw = args.get(i).ok_or("--progress requires <id> <percent>")?;
            let pct = pct_raw
                .parse::<u32>()
                .map_err(|_| format!("invalid progress percentage: {pct_raw}"))?;
            progress_op = Some((id, pct));
        } else if a == "--name" {
            i += 1;
            meta_name = Some(args.get(i).ok_or("--name requires a value")?.clone());
        } else if a == "--description" {
            i += 1;
            meta_desc = Some(args.get(i).ok_or("--description requires a value")?.clone());
        } else if a == "--gamerscore" {
            i += 1;
            let raw = args.get(i).ok_or("--gamerscore requires a number")?;
            meta_gs = Some(
                raw.parse::<u32>()
                    .map_err(|_| format!("invalid gamerscore: {raw}"))?,
            );
        } else if a == "--scid" {
            i += 1;
            scid = Some(args.get(i).ok_or("--scid requires a value")?.clone());
        } else if let Some(v) = a.strip_prefix("--scid=") {
            scid = Some(v.to_owned());
        } else if a == "--data-dir" {
            i += 1;
            data_dir = PathBuf::from(args.get(i).ok_or("--data-dir requires a path")?);
        } else if let Some(v) = a.strip_prefix("--data-dir=") {
            data_dir = PathBuf::from(v);
        } else if a.starts_with('-') {
            return Err(format!("unknown flag for achievements: {a}"));
        } else if target.is_none() {
            target = Some(a.to_owned());
        } else {
            return Err(format!("unexpected extra argument for achievements: {a}"));
        }
        i += 1;
    }

    let tgt = target.ok_or("achievements requires a game directory or TitleId")?;
    let ctx = TitleSyncContext::from_target(&tgt, &data_dir, scid.as_deref())?;
    let notify_cfg = if no_notifications {
        NotificationConfig::disabled()
    } else {
        NotificationConfig::from_env()
    };
    let mut store = AchievementStore::load_or_create(
        &ctx.achievements_dir,
        &ctx.title_id,
        &ctx.scid,
        &ctx.display_name,
    )?;

    if do_reset {
        store.reset()?;
        if json_out {
            println!("{{\"reset\":true}}");
        } else {
            println!(
                "Reset achievements for {} ({})",
                ctx.display_name, ctx.title_id
            );
        }
        return Ok(0);
    }

    let update_target = unlock_id.map(|id| (id, 100u32)).or(progress_op);
    if let Some((id, pct)) = update_target {
        if meta_name.is_some() || meta_desc.is_some() || meta_gs.is_some() {
            store.upsert_metadata(AchievementRecord {
                id: id.clone(),
                title_id: ctx.title_id.clone(),
                scid: ctx.scid.clone(),
                name: meta_name.unwrap_or_default(),
                description: meta_desc.unwrap_or_default(),
                gamerscore: meta_gs.unwrap_or(0),
                ..Default::default()
            });
        }
        let outcome = store.update_progress(&id, pct);
        store.save()?;
        if outcome.newly_unlocked {
            let _ = notify_achievement_unlocked(&notify_cfg, &ctx.display_name, &outcome.record);
        }
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&outcome.record).map_err(|e| e.to_string())?
            );
        } else {
            println!(
                "Achievement {} -> {}% ({:?})",
                outcome.record.id, outcome.record.progress_percent, outcome.record.state
            );
        }
    }

    if do_sync {
        let session = if remote_needs_xbox_session(remote.as_deref()) {
            resolve_online_session(&data_dir)
        } else {
            None
        };
        let auth = session
            .as_ref()
            .map(|s| auth_from_session(s, &ctx.title_id, &ctx.scid));
        let remote_spec = resolve_remote_spec(remote.as_deref(), auth.as_ref())?;
        let report = if matches!(RemoteSpec::parse(&remote_spec)?, RemoteSpec::XboxLive) {
            let a = auth.ok_or(
                "Xbox Live achievement sync requires an active session (run `krait-run xodus-auth` and `krait-run xodus-token`)",
            )?;
            let client = XboxAchievementsClient::new(a, None);
            client.sync_store(&mut store)?
        } else {
            let backend = build_backend(&remote_spec, auth.as_ref())?;
            sync_achievements_with_backend(&mut store, backend.as_ref(), &ctx.title_id, &ctx.scid)?
        };
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
            );
        } else {
            println!(
                "Synced achievements: pulled={} pushed={} unlocked={} errors={}",
                report.pulled_count,
                report.pushed_count,
                report.newly_unlocked.len(),
                report.errors.len()
            );
        }
        return Ok(0);
    }

    if list_mode || !store.data.achievements.is_empty() {
        let items: Vec<&AchievementRecord> = store.list(unlocked_only);
        let summary = store.summary();
        if json_out {
            let payload = serde_json::json!({
                "title_id": ctx.title_id,
                "scid": ctx.scid,
                "summary": summary,
                "achievements": items,
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
            );
        } else {
            println!(
                "{} ({}) — {}/{} unlocked, {}/{} G ({} pending sync)",
                ctx.display_name,
                ctx.title_id,
                summary.unlocked_count,
                summary.total_count,
                summary.earned_gamerscore,
                summary.total_gamerscore,
                summary.pending_sync_count
            );
            for rec in items {
                let mark = match rec.state {
                    AchievementState::Achieved => "[x]",
                    AchievementState::InProgress => "[~]",
                    AchievementState::NotStarted => "[ ]",
                };
                let label = if rec.name.is_empty() {
                    rec.id.as_str()
                } else {
                    rec.name.as_str()
                };
                println!(
                    "  {mark} {} ({}% / {} G) - {label}",
                    rec.id, rec.progress_percent, rec.gamerscore
                );
            }
        }
    } else if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "title_id": ctx.title_id,
                "scid": ctx.scid,
                "summary": store.summary(),
                "achievements": [],
            }))
            .map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "No achievements recorded yet for {} ({})",
            ctx.display_name, ctx.title_id
        );
    }

    Ok(0)
}

pub fn handle_social_command(args: &[String]) -> Result<i32, String> {
    let mut show_friends = false;
    let mut show_presence = false;
    let mut xuid_override: Option<u64> = None;
    let mut data_dir = default_data_dir();
    let mut json_out = false;

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--friends" {
            show_friends = true;
        } else if a == "--presence" {
            show_presence = true;
        } else if a == "--json" {
            json_out = true;
        } else if a == "--xuid" {
            i += 1;
            let raw = args.get(i).ok_or("--xuid requires a decimal XUID")?;
            xuid_override = Some(
                raw.parse::<u64>()
                    .map_err(|_| format!("invalid --xuid value: {raw}"))?,
            );
        } else if let Some(v) = a.strip_prefix("--xuid=") {
            xuid_override = Some(
                v.parse::<u64>()
                    .map_err(|_| format!("invalid --xuid value: {v}"))?,
            );
        } else if a == "--data-dir" {
            i += 1;
            data_dir = PathBuf::from(args.get(i).ok_or("--data-dir requires a path")?);
        } else if let Some(v) = a.strip_prefix("--data-dir=") {
            data_dir = PathBuf::from(v);
        } else {
            return Err(format!("unknown flag for social: {a}"));
        }
        i += 1;
    }

    let session = resolve_online_session(&data_dir).ok_or(
        "Xbox Live social lookup requires an active session (run `krait-run xodus-auth` and `krait-run xodus-token`)",
    )?;
    let target_xuid = xuid_override.unwrap_or(session.xuid);
    if target_xuid == 0 {
        return Err("missing target XUID; pass --xuid <decimal-xuid>".to_owned());
    }
    let fetch_presence = show_presence || (!show_friends && !show_presence);

    let summary = krait_cloud::fetch_xbox_social_summary(target_xuid, &session.token)?;
    let presence = if fetch_presence {
        Some(krait_cloud::fetch_xbox_presence(
            target_xuid,
            &session.token,
        )?)
    } else {
        None
    };
    let friends = if show_friends {
        Some(krait_cloud::fetch_xbox_friends(
            target_xuid,
            &session.token,
        )?)
    } else {
        None
    };

    if json_out {
        let payload = serde_json::json!({
            "xuid": target_xuid,
            "gamertag": session.gamertag,
            "summary": summary,
            "presence": presence,
            "friends": friends,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
    } else {
        let label = if xuid_override.is_none() && !session.gamertag.is_empty() {
            format!("{} ({target_xuid})", session.gamertag)
        } else {
            format!("XUID {target_xuid}")
        };
        println!("Profile:   {label}");
        println!(
            "Social:    {} following, {} followers",
            summary.following_count, summary.follower_count
        );
        if let Some(ref p) = presence {
            let state_label = if p.state.is_empty() {
                "Unknown"
            } else {
                p.state.as_str()
            };
            println!(
                "Presence:  {state_label}{}",
                if p.cloaked { " (cloaked)" } else { "" }
            );
            for t in &p.active_titles {
                println!(
                    "  Active:  {} [{}] ({})",
                    t.title_name, t.device_type, t.placement
                );
            }
            if p.active_titles.is_empty() {
                if let Some(ref name) = p.last_seen_title_name {
                    println!(
                        "  Last:    {name}{}",
                        p.last_seen_device
                            .as_deref()
                            .map(|d| format!(" [{d}]"))
                            .unwrap_or_default()
                    );
                }
            }
        }
        if let Some(ref list) = friends {
            println!("Friends:   {}", list.len());
            for f in list {
                let tag = if !f.unique_modern_gamertag.is_empty() {
                    f.unique_modern_gamertag.as_str()
                } else {
                    f.gamertag.as_str()
                };
                let fav = if f.is_favorite { " *" } else { "" };
                let pstate = if f.presence_state.is_empty() {
                    "Unknown"
                } else {
                    f.presence_state.as_str()
                };
                println!("  - {tag}{fav} ({pstate})");
            }
        }
    }
    Ok(0)
}

fn validate_checkpoint_label(label: &str) -> Result<(), String> {
    if label.is_empty()
        || label == "."
        || label == ".."
        || !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    {
        return Err(format!(
            "invalid checkpoint name '{label}' (use ASCII alphanumeric, '-', '_', or '.')"
        ));
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<usize, String> {
    if !src.is_dir() {
        return Ok(0);
    }
    fs::create_dir_all(dst).map_err(|e| format!("failed to create {}: {e}", dst.display()))?;
    let mut count = 0usize;
    for entry in fs::read_dir(src).map_err(|e| format!("failed to read {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| format!("failed to read dir entry: {e}"))?;
        let ft = entry
            .file_type()
            .map_err(|e| format!("failed to stat dir entry: {e}"))?;
        if ft.is_symlink() {
            continue;
        }
        let sp = entry.path();
        let dp = dst.join(entry.file_name());
        if ft.is_dir() {
            count += copy_dir_recursive(&sp, &dp)?;
        } else if ft.is_file() {
            fs::copy(&sp, &dp)
                .map_err(|e| format!("failed to copy {} -> {}: {e}", sp.display(), dp.display()))?;
            count += 1;
        }
    }
    Ok(count)
}

const CHECKPOINT_PROFILE_FILES: &[&str] = &["profile.json", "gamerpic.png", "user.json"];

fn copy_profile_files(src: &Path, dst: &Path) -> Result<usize, String> {
    if !src.is_dir() {
        return Ok(0);
    }
    let mut count = 0usize;
    for fname in CHECKPOINT_PROFILE_FILES {
        let sp = src.join(fname);
        let Ok(meta) = fs::symlink_metadata(&sp) else {
            continue;
        };
        if !meta.file_type().is_symlink() && meta.is_file() {
            fs::create_dir_all(dst)
                .map_err(|e| format!("failed to create {}: {e}", dst.display()))?;
            let dp = dst.join(fname);
            fs::copy(&sp, &dp)
                .map_err(|e| format!("failed to copy {} -> {}: {e}", sp.display(), dp.display()))?;
            count += 1;
        }
    }
    Ok(count)
}

fn staging_sibling_path(dest: &Path, tag: &str) -> PathBuf {
    let base = dest.file_name().and_then(|s| s.to_str()).unwrap_or("dir");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    dest.with_file_name(format!(".{base}.{tag}.{}.{nanos}", std::process::id()))
}

fn swap_dir_atomic(staging: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() {
        let backup = staging_sibling_path(dest, "bak");
        fs::rename(dest, &backup).map_err(|e| {
            format!(
                "failed to move existing {} to backup {}: {e}",
                dest.display(),
                backup.display()
            )
        })?;
        if let Err(e) = fs::rename(staging, dest) {
            let _ = fs::rename(&backup, dest);
            return Err(format!(
                "failed to install staged {} at {}: {e}",
                staging.display(),
                dest.display()
            ));
        }
        let _ = fs::remove_dir_all(&backup);
    } else {
        fs::rename(staging, dest).map_err(|e| {
            format!(
                "failed to move staged {} to {}: {e}",
                staging.display(),
                dest.display()
            )
        })?;
    }
    Ok(())
}

pub fn handle_checkpoint_command(args: &[String]) -> Result<i32, String> {
    let mut target: Option<String> = None;
    let mut mode = "list";
    let mut name = "quick".to_owned();
    let mut data_dir = default_data_dir();
    let mut json_out = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--save" => mode = "save",
            "--restore" => mode = "restore",
            "--list" => mode = "list",
            "--json" => json_out = true,
            "--name" => {
                i += 1;
                name = args.get(i).ok_or("--name requires a label")?.clone();
            }
            "--data-dir" => {
                i += 1;
                data_dir = PathBuf::from(args.get(i).ok_or("--data-dir requires a path")?);
            }
            other if other.starts_with("--name=") => {
                name = other["--name=".len()..].to_owned();
            }
            other if other.starts_with("--data-dir=") => {
                data_dir = PathBuf::from(&other["--data-dir=".len()..]);
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown flag for checkpoint: {other}"));
            }
            other if target.is_none() => {
                target = Some(other.to_owned());
            }
            other => {
                return Err(format!("unexpected argument for checkpoint: {other}"));
            }
        }
        i += 1;
    }

    let tgt = target.ok_or("checkpoint requires a game directory or TitleId")?;
    let ctx = TitleSyncContext::from_target(&tgt, &data_dir, None)?;
    let cp_root = data_dir.join("checkpoints").join(&ctx.title_id);
    let profile_dir = data_dir.join("profiles").join("default");

    match mode {
        "save" => {
            validate_checkpoint_label(&name)?;
            fs::create_dir_all(&cp_root)
                .map_err(|e| format!("failed to create checkpoint root: {e}"))?;
            let cp_dir = cp_root.join(&name);
            let staging = staging_sibling_path(&cp_dir, "staging");
            fs::create_dir_all(&staging)
                .map_err(|e| format!("failed to create checkpoint staging dir: {e}"))?;
            let build_res: Result<(usize, serde_json::Value), String> = (|| {
                let mut file_count = 0usize;
                file_count += copy_dir_recursive(&ctx.save_dir, &staging.join("saves"))?;
                file_count +=
                    copy_dir_recursive(&ctx.achievements_dir, &staging.join("achievements"))?;
                file_count += copy_profile_files(&profile_dir, &staging.join("profile"))?;
                let created_at = krait_cloud::unix_now_secs();
                let meta = serde_json::json!({
                    "title_id": ctx.title_id,
                    "label": name,
                    "created_at_epoch": created_at,
                    "file_count": file_count,
                });
                fs::write(
                    staging.join("checkpoint.json"),
                    serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?,
                )
                .map_err(|e| format!("failed to write checkpoint metadata: {e}"))?;
                Ok((file_count, meta))
            })();
            let (file_count, meta) = match build_res {
                Ok(val) => val,
                Err(e) => {
                    let _ = fs::remove_dir_all(&staging);
                    return Err(e);
                }
            };
            if let Err(e) = swap_dir_atomic(&staging, &cp_dir) {
                let _ = fs::remove_dir_all(&staging);
                return Err(e);
            }
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string(&meta).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "Saved checkpoint '{}' for {} ({} files)",
                    name, ctx.title_id, file_count
                );
            }
            Ok(0)
        }
        "restore" => {
            validate_checkpoint_label(&name)?;
            let cp_dir = cp_root.join(&name);
            if !cp_dir.is_dir() {
                return Err(format!(
                    "checkpoint '{}' not found for {}",
                    name, ctx.title_id
                ));
            }
            let mut restored = 0usize;
            for (sub, dest) in [
                ("saves", &ctx.save_dir),
                ("achievements", &ctx.achievements_dir),
            ] {
                let src = cp_dir.join(sub);
                if src.is_dir() {
                    if let Some(parent) = dest.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
                    }
                    let staging = staging_sibling_path(dest, "restore");
                    let copied = match copy_dir_recursive(&src, &staging) {
                        Ok(n) => n,
                        Err(e) => {
                            let _ = fs::remove_dir_all(&staging);
                            return Err(e);
                        }
                    };
                    if let Err(e) = swap_dir_atomic(&staging, dest) {
                        let _ = fs::remove_dir_all(&staging);
                        return Err(e);
                    }
                    restored += copied;
                }
            }
            // Restore only non-secret profile metadata so active Xodus sessions remain intact.
            restored += copy_profile_files(&cp_dir.join("profile"), &profile_dir)?;
            if json_out {
                let meta = serde_json::json!({
                    "title_id": ctx.title_id,
                    "label": name,
                    "restored_files": restored,
                });
                println!(
                    "{}",
                    serde_json::to_string(&meta).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "Restored checkpoint '{}' for {} ({} files)",
                    name, ctx.title_id, restored
                );
            }
            Ok(0)
        }
        _ => {
            let mut labels: Vec<serde_json::Value> = Vec::new();
            if cp_root.is_dir() {
                let mut entries: Vec<_> = fs::read_dir(&cp_root)
                    .map_err(|e| format!("failed to read {}: {e}", cp_root.display()))?
                    .flatten()
                    .filter(|e| e.path().is_dir())
                    .collect();
                entries.sort_by_key(|e| e.file_name());
                for entry in entries {
                    let meta_path = entry.path().join("checkpoint.json");
                    if let Ok(raw) = fs::read_to_string(&meta_path) {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                            labels.push(v);
                            continue;
                        }
                    }
                    labels.push(serde_json::json!({
                        "title_id": ctx.title_id,
                        "label": entry.file_name().to_string_lossy(),
                    }));
                }
            }
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&labels).map_err(|e| e.to_string())?
                );
            } else if labels.is_empty() {
                println!("No checkpoints saved for {}", ctx.title_id);
            } else {
                for item in &labels {
                    println!(
                        "{} (files={}, created={})",
                        item["label"].as_str().unwrap_or("?"),
                        item["file_count"].as_u64().unwrap_or(0),
                        item["created_at_epoch"].as_u64().unwrap_or(0)
                    );
                }
            }
            Ok(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use krait_cloud::spool::append_spool_event;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(tag: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("krait_launcher_cloud_{tag}_{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn resolves_context_from_manifest_and_raw_title_id() {
        let root = temp_root("ctx");
        let game = root.join("game");
        let data = root.join("data");
        fs::create_dir_all(&game).unwrap();
        fs::write(
            game.join("MicrosoftGame.config"),
            r#"<Game><TitleId>12345678</TitleId><ShellVisuals DefaultDisplayName="SampleTitle"/><ServiceConfigId>scid-from-cfg</ServiceConfigId></Game>"#,
        )
        .unwrap();

        let ctx = TitleSyncContext::from_target(&game.to_string_lossy(), &data, None).unwrap();
        assert_eq!(ctx.title_id, "12345678");
        assert_eq!(ctx.scid, "scid-from-cfg");
        assert_eq!(ctx.display_name, "SampleTitle");

        let raw = TitleSyncContext::from_target("11223344", &data, Some("override-scid")).unwrap();
        assert_eq!(raw.title_id, "11223344");
        assert_eq!(raw.scid, "override-scid");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sync_and_achievements_cli_local_roundtrip() {
        let root = temp_root("cli");
        let data_a = root.join("data_a");
        let data_b = root.join("data_b");
        let remote = root.join("remote");
        let save_a = data_a.join("saves/12345678");
        fs::create_dir_all(&save_a).unwrap();
        fs::write(save_a.join("slot.bin"), b"hello-cloud").unwrap();

        let push_args: Vec<String> = [
            "12345678",
            "--push",
            "--remote",
            &remote.to_string_lossy(),
            "--data-dir",
            &data_a.to_string_lossy(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(handle_sync_command(&push_args).unwrap(), 0);

        let pull_args: Vec<String> = [
            "12345678",
            "--pull",
            "--remote",
            &remote.to_string_lossy(),
            "--data-dir",
            &data_b.to_string_lossy(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(handle_sync_command(&pull_args).unwrap(), 0);
        assert_eq!(
            fs::read(data_b.join("saves/12345678/slot.bin")).unwrap(),
            b"hello-cloud"
        );

        let ach_args: Vec<String> = [
            "12345678",
            "--unlock",
            "ach_1",
            "--name",
            "First",
            "--gamerscore",
            "50",
            "--sync",
            "--remote",
            &remote.to_string_lossy(),
            "--data-dir",
            &data_a.to_string_lossy(),
            "--no-notifications",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(handle_achievements_command(&ach_args).unwrap(), 0);

        let ach_sync_b: Vec<String> = [
            "12345678",
            "--sync",
            "--remote",
            &remote.to_string_lossy(),
            "--data-dir",
            &data_b.to_string_lossy(),
            "--no-notifications",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(handle_achievements_command(&ach_sync_b).unwrap(), 0);
        let store_b = AchievementStore::load_or_create(
            &data_b.join("achievements/12345678"),
            "12345678",
            "",
            "",
        )
        .unwrap();
        assert_eq!(store_b.summary().earned_gamerscore, 50);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn session_monitor_consumes_spool_events() {
        let root = temp_root("mon");
        let data = root.join("data");
        let ctx = TitleSyncContext::from_target("12345678", &data, None).unwrap();
        let mon = SessionMonitor::start(ctx.clone(), NotificationConfig::disabled(), None);
        append_spool_event(
            &ctx.event_spool,
            &SpoolEvent::AchievementUpdate {
                id: "ach_spool".to_owned(),
                percent: 100,
            },
        )
        .unwrap();
        append_spool_event(
            &ctx.event_spool,
            &SpoolEvent::SaveDirty {
                container: "slot1".to_owned(),
            },
        )
        .unwrap();
        append_spool_event(&ctx.event_spool, &SpoolEvent::AchievementShowUi).unwrap();
        thread::sleep(Duration::from_millis(80));
        let stats = mon.stop_and_join();
        assert_eq!(stats.achievement_updates, 1);
        assert_eq!(stats.unlocked_count, 1);
        assert_eq!(stats.dirty_save_events, 1);
        assert_eq!(stats.ui_requests, 1);

        let store =
            AchievementStore::load_or_create(&ctx.achievements_dir, "12345678", &ctx.scid, "")
                .unwrap();
        assert_eq!(store.summary().unlocked_count, 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn checkpoint_save_list_and_restore() {
        let root = temp_root("ckpt");
        let data = root.join("data");
        let saves = data.join("saves/12345678");
        let ach = data.join("achievements/12345678");
        let prof = data.join("profiles/default");
        fs::create_dir_all(&saves).unwrap();
        fs::create_dir_all(&ach).unwrap();
        fs::create_dir_all(&prof).unwrap();
        fs::write(saves.join("slot.dat"), b"v1-save").unwrap();
        fs::write(ach.join("state.json"), b"{\"a\":1}").unwrap();
        fs::write(prof.join("profile.json"), b"{\"gamertag\":\"Krait\"}").unwrap();
        fs::write(prof.join("gamerpic.png"), b"\x89PNG-pic").unwrap();
        fs::write(prof.join("xodus_session.json"), b"{\"token\":\"secret\"}").unwrap();

        let save_args: Vec<String> = [
            "12345678",
            "--save",
            "--name",
            "boss_gate",
            "--data-dir",
            &data.to_string_lossy(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(handle_checkpoint_command(&save_args).unwrap(), 0);
        // Secret session token files must never be copied into checkpoints.
        assert!(!data
            .join("checkpoints/12345678/boss_gate/profile/xodus_session.json")
            .exists());

        let list_args: Vec<String> = [
            "12345678",
            "--list",
            "--data-dir",
            &data.to_string_lossy(),
            "--json",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(handle_checkpoint_command(&list_args).unwrap(), 0);

        // Mutate live state then restore checkpoint; session token file must survive intact.
        fs::write(saves.join("slot.dat"), b"corrupted").unwrap();
        fs::write(ach.join("state.json"), b"{}").unwrap();
        fs::write(prof.join("profile.json"), b"{}").unwrap();
        fs::write(prof.join("gamerpic.png"), b"stale").unwrap();
        fs::write(prof.join("xodus_session.json"), b"{\"token\":\"live\"}").unwrap();

        let restore_args: Vec<String> = [
            "12345678",
            "--restore",
            "--name",
            "boss_gate",
            "--data-dir",
            &data.to_string_lossy(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(handle_checkpoint_command(&restore_args).unwrap(), 0);
        assert_eq!(fs::read(saves.join("slot.dat")).unwrap(), b"v1-save");
        assert_eq!(fs::read(ach.join("state.json")).unwrap(), b"{\"a\":1}");
        assert_eq!(
            fs::read(prof.join("profile.json")).unwrap(),
            b"{\"gamertag\":\"Krait\"}"
        );
        assert_eq!(fs::read(prof.join("gamerpic.png")).unwrap(), b"\x89PNG-pic");
        assert_eq!(
            fs::read(prof.join("xodus_session.json")).unwrap(),
            b"{\"token\":\"live\"}"
        );

        let bad_args: Vec<String> = [
            "12345678",
            "--save",
            "--name",
            "../escape",
            "--data-dir",
            &data.to_string_lossy(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert!(handle_checkpoint_command(&bad_args).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sync_command_accepts_allow_cloud_write_flag() {
        let root = temp_root("allow_write");
        let data = root.join("data");
        let remote = root.join("remote");
        let saves = data.join("saves/12345678");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("slot.bin"), b"opt-in").unwrap();

        let args: Vec<String> = [
            "12345678",
            "--push",
            "--allow-cloud-write",
            "--remote",
            &remote.to_string_lossy(),
            "--data-dir",
            &data.to_string_lossy(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(handle_sync_command(&args).unwrap(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn social_command_queries_mock_endpoints_in_text_and_json_modes() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let root = temp_root("social_cli");
        let data = root.join("data");
        let sess = XodusSession {
            gamertag: "SamplePlayer".to_owned(),
            xuid: 10001,
            token: "XBL3.0 x=test;token".to_owned(),
            store_id: String::new(),
            not_after_epoch: Some(krait_cloud::unix_now_secs() + 3600),
        };
        crate::msixvc::save_xodus_session(&data, &sess).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut sock) = stream else {
                    break;
                };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 2048];
                let header_end = loop {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos;
                    }
                    match sock.read(&mut tmp) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                };
                let head = String::from_utf8_lossy(&buf[..header_end]);
                let req_line = head.lines().next().unwrap_or("");
                if req_line.starts_with("STOP ") {
                    let _ = sock.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    break;
                }
                let body = if req_line.contains("/summary") {
                    r#"{"targetFollowingCount":3,"targetFollowerCount":4,"legacyFriendStatus":"None"}"#
                } else if req_line.contains("/presenceDetail") {
                    r#"{"people":[{"xuid":"10002","gamertag":"FriendOne","isFavorite":true,"presenceState":"Online"}]}"#
                } else if req_line.contains("?level=all") {
                    r#"{"xuid":"10001","state":"Online","cloaked":false}"#
                } else {
                    r#"{}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes());
                let _ = sock.flush();
            }
        });

        let base = format!("http://{addr}");
        env::set_var("KRAIT_XBL_SOCIAL_URL", &base);
        env::set_var("KRAIT_XBL_PEOPLEHUB_URL", &base);
        env::set_var("KRAIT_XBL_PRESENCE_URL", &base);

        let text_args = vec![
            "--friends".to_owned(),
            "--presence".to_owned(),
            "--data-dir".to_owned(),
            data.to_string_lossy().into_owned(),
        ];
        assert_eq!(handle_social_command(&text_args).unwrap(), 0);

        let json_args = vec![
            "--friends".to_owned(),
            "--presence".to_owned(),
            "--json".to_owned(),
            "--data-dir".to_owned(),
            data.to_string_lossy().into_owned(),
        ];
        assert_eq!(handle_social_command(&json_args).unwrap(), 0);

        env::remove_var("KRAIT_XBL_SOCIAL_URL");
        env::remove_var("KRAIT_XBL_PEOPLEHUB_URL");
        env::remove_var("KRAIT_XBL_PRESENCE_URL");

        let _ = krait_cloud::send(&krait_cloud::HttpRequest::new("STOP", base));
        let _ = server.join();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_traversal_title_id_and_sanitizes_manifest_title_id() {
        let root = temp_root("tid_sanitize");
        let data = root.join("data");
        assert!(TitleSyncContext::from_target("../../nonexistent_title", &data, None).is_err());
        assert!(validate_explicit_title_id("..").is_err());
        assert!(TitleSyncContext::from_target("a/b", &data, None).is_err());
        // Existing parent directory ".." takes the directory branch and stays sandboxed under data_dir.
        let dotdot = TitleSyncContext::from_target("..", &data, None).unwrap();
        assert!(dotdot.save_dir.starts_with(data.join("saves")));

        let game = root.join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(
            game.join("MicrosoftGame.config"),
            r#"<Game><TitleId>../evil</TitleId></Game>"#,
        )
        .unwrap();
        let ctx = TitleSyncContext::from_target(&game.to_string_lossy(), &data, None).unwrap();
        assert_eq!(ctx.title_id, "evil");
        assert!(ctx.save_dir.starts_with(data.join("saves")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_dir_recursive_skips_symlinks() {
        let root = temp_root("symlink_skip");
        let src = root.join("src");
        let dst = root.join("dst");
        let secret = root.join("secret.txt");
        fs::create_dir_all(&src).unwrap();
        fs::write(&secret, b"do-not-copy").unwrap();
        fs::write(src.join("real.txt"), b"ok").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret, src.join("link.txt")).unwrap();

        let copied = copy_dir_recursive(&src, &dst).unwrap();
        assert_eq!(copied, 1);
        assert!(dst.join("real.txt").is_file());
        assert!(!dst.join("link.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn game_event_without_unlock_persists_stat_counter() {
        let root = temp_root("game_event_stat");
        let data = root.join("data");
        let ctx = TitleSyncContext::from_target("12345678", &data, None).unwrap();
        let mut stats = SessionMonitorStats::default();
        process_spool_events(
            vec![SpoolEvent::GameEvent {
                name: "EnemiesDefeated".to_owned(),
                increment: 7,
            }],
            &ctx,
            &NotificationConfig::disabled(),
            None,
            &mut stats,
        );
        assert_eq!(stats.game_events, 1);
        assert_eq!(stats.unlocked_count, 0);
        let store =
            AchievementStore::load_or_create(&ctx.achievements_dir, "12345678", &ctx.scid, "")
                .unwrap();
        assert_eq!(
            store.data.event_counters.get("EnemiesDefeated").copied(),
            Some(7)
        );
        let _ = fs::remove_dir_all(&root);
    }
}
