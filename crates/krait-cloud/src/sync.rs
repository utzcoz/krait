// SPDX-License-Identifier: GPL-3.0-only

use crate::http::{base64_encode, percent_encode_segment, send, HttpRequest, HttpResponse};
use crate::xbox_auth::XboxAuthContext;
use crate::{
    atomic_write, is_safe_path_segment, is_safe_rel_path, normalize_rel_path, sha256_hex,
    unix_now_secs,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

fn lock_unpoisoned<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn sha256_file_hex(path: &Path) -> Result<(String, u64), String> {
    let mut file =
        File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok((hex, total))
}

pub const DEFAULT_XBL_TITLESTORAGE_URL: &str = "https://titlestorage.xboxlive.com";
const SYNC_STATE_FILE: &str = ".krait_sync_state.json";
const CONFLICT_DIR: &str = ".krait_conflicts";
const BACKUP_DIR: &str = ".krait_backups";
const MANIFEST_FILE: &str = "manifest.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobMeta {
    pub rel_path: String,
    pub sha256: String,
    pub size: u64,
    pub mtime_secs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveManifest {
    pub schema_version: u32,
    pub title_id: String,
    pub scid: String,
    pub updated_at_epoch: u64,
    pub blobs: BTreeMap<String, BlobMeta>,
}

impl SaveManifest {
    pub fn empty(title_id: &str, scid: &str) -> Self {
        Self {
            schema_version: 1,
            title_id: title_id.to_owned(),
            scid: scid.to_owned(),
            updated_at_epoch: 0,
            blobs: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncState {
    pub schema_version: u32,
    pub title_id: String,
    pub scid: String,
    pub remote_id: String,
    pub last_sync_epoch: u64,
    pub baseline: BTreeMap<String, BlobMeta>,
}

impl SyncState {
    pub fn load(save_dir: &Path) -> Option<Self> {
        let text = fs::read_to_string(save_dir.join(SYNC_STATE_FILE)).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn save(&self, save_dir: &Path) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(self)
            .map_err(|e| format!("failed to serialize sync state: {e}"))?;
        atomic_write(&save_dir.join(SYNC_STATE_FILE), &json)
            .map_err(|e| format!("failed to write sync state: {e}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    #[default]
    Newest,
    KeepLocal,
    KeepRemote,
    KeepBoth,
}

impl ConflictPolicy {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "newest" | "newer" | "latest" => Some(Self::Newest),
            "local" | "keep-local" | "keep_local" => Some(Self::KeepLocal),
            "remote" | "keep-remote" | "keep_remote" => Some(Self::KeepRemote),
            "both" | "keep-both" | "keep_both" => Some(Self::KeepBoth),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncDirection {
    Bidirectional,
    PullOnly,
    PushOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncConflict {
    pub rel_path: String,
    pub resolution: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReport {
    pub remote_id: String,
    pub uploaded: Vec<String>,
    pub downloaded: Vec<String>,
    pub deleted_local: Vec<String>,
    pub deleted_remote: Vec<String>,
    pub conflicts: Vec<SyncConflict>,
    pub unchanged: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncStatus {
    pub remote_id: String,
    pub to_upload: Vec<String>,
    pub to_download: Vec<String>,
    pub to_delete_local: Vec<String>,
    pub to_delete_remote: Vec<String>,
    pub conflicts: Vec<String>,
    pub unchanged: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteSpec {
    XboxLive,
    LocalDir(PathBuf),
    WebDav {
        url: String,
        username: Option<String>,
        password: Option<String>,
        bearer_token: Option<String>,
    },
}

impl RemoteSpec {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("cloud remote specification must not be empty".to_owned());
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower == "xbox" || lower == "xbl" || lower == "xboxlive" {
            return Ok(Self::XboxLive);
        }
        if let Some(rest) = trimmed.strip_prefix("file://") {
            if rest.is_empty() {
                return Err("file:// remote requires a directory path".to_owned());
            }
            return Ok(Self::LocalDir(PathBuf::from(rest)));
        }
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return Ok(Self::WebDav {
                url: trimmed.trim_end_matches('/').to_owned(),
                username: None,
                password: None,
                bearer_token: None,
            });
        }
        if let Some(rest) = trimmed.strip_prefix("dav://") {
            return Ok(Self::WebDav {
                url: format!("http://{}", rest.trim_end_matches('/')),
                username: None,
                password: None,
                bearer_token: None,
            });
        }
        if let Some(rest) = trimmed.strip_prefix("davs://") {
            return Ok(Self::WebDav {
                url: format!("https://{}", rest.trim_end_matches('/')),
                username: None,
                password: None,
                bearer_token: None,
            });
        }
        Ok(Self::LocalDir(PathBuf::from(trimmed)))
    }
}

fn should_skip_name(name: &str) -> bool {
    name.starts_with(".krait_") || name.ends_with(".tmp") || name.contains(".krait_tmp.")
}

fn scan_dir_recursive(
    root: &Path,
    dir: &Path,
    baseline: Option<(&BTreeMap<String, BlobMeta>, u64)>,
    out: &mut BTreeMap<String, BlobMeta>,
) -> Result<(), String> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("failed to read {}: {e}", dir.display())),
    };
    for entry in entries {
        let entry = entry.map_err(|e| format!("directory entry error: {e}"))?;
        let fname = entry.file_name();
        let name = fname.to_string_lossy();
        if should_skip_name(&name) {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("metadata error for {}: {e}", path.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            scan_dir_recursive(root, &path, baseline, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| "failed to compute relative save path".to_owned())?;
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if !is_safe_rel_path(&rel_str) {
                continue;
            }
            let mtime_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let file_size = meta.len();
            let (sha256, size) = if let Some(prev) = baseline.and_then(|(map, last_sync_epoch)| {
                map.get(&rel_str).filter(|p| {
                    p.size == file_size
                        && p.mtime_secs == mtime_secs
                        && mtime_secs > 0
                        && last_sync_epoch > 0
                        && mtime_secs < last_sync_epoch
                })
            }) {
                (prev.sha256.clone(), prev.size)
            } else {
                sha256_file_hex(&path)?
            };
            out.insert(
                rel_str.clone(),
                BlobMeta {
                    rel_path: rel_str,
                    sha256,
                    size,
                    mtime_secs,
                    etag: None,
                },
            );
        }
    }
    Ok(())
}

fn scan_local_saves_checked(
    save_dir: &Path,
    baseline: &BTreeMap<String, BlobMeta>,
    last_sync_epoch: u64,
) -> Result<BTreeMap<String, BlobMeta>, String> {
    let mut out = BTreeMap::new();
    if save_dir.is_dir() {
        scan_dir_recursive(
            save_dir,
            save_dir,
            Some((baseline, last_sync_epoch)),
            &mut out,
        )?;
    }
    Ok(out)
}

pub fn scan_local_saves_with_baseline(
    save_dir: &Path,
    baseline: &BTreeMap<String, BlobMeta>,
) -> Result<BTreeMap<String, BlobMeta>, String> {
    scan_local_saves_checked(save_dir, baseline, 0)
}

pub fn scan_local_saves(save_dir: &Path) -> Result<BTreeMap<String, BlobMeta>, String> {
    let mut out = BTreeMap::new();
    if save_dir.is_dir() {
        scan_dir_recursive(save_dir, save_dir, None, &mut out)?;
    }
    Ok(out)
}

pub trait CloudSaveBackend {
    fn remote_id(&self) -> String;

    fn acquire_lock(&self, _title_id: &str, _scid: &str) -> Result<(), String> {
        Ok(())
    }

    fn release_lock(&self, _title_id: &str, _scid: &str) -> Result<(), String> {
        Ok(())
    }

    fn fetch_manifest(&self, title_id: &str, scid: &str) -> Result<Option<SaveManifest>, String>;
    fn fetch_manifest_with_baseline(
        &self,
        title_id: &str,
        scid: &str,
        _baseline: &BTreeMap<String, BlobMeta>,
    ) -> Result<Option<SaveManifest>, String> {
        self.fetch_manifest(title_id, scid)
    }
    fn download_blob(&self, title_id: &str, scid: &str, rel_path: &str) -> Result<Vec<u8>, String>;
    fn download_blobs_batch(
        &self,
        title_id: &str,
        scid: &str,
        rel_paths: &[String],
    ) -> Vec<(String, Result<Vec<u8>, String>)> {
        rel_paths
            .iter()
            .map(|rel| (rel.clone(), self.download_blob(title_id, scid, rel)))
            .collect()
    }
    fn upload_blob(
        &self,
        title_id: &str,
        scid: &str,
        rel_path: &str,
        data: &[u8],
    ) -> Result<BlobMeta, String>;
    fn delete_blob(&self, title_id: &str, scid: &str, rel_path: &str) -> Result<(), String>;
    fn commit_manifest(
        &self,
        title_id: &str,
        scid: &str,
        manifest: &SaveManifest,
    ) -> Result<(), String>;
    fn finalize_baseline(
        &self,
        _title_id: &str,
        _scid: &str,
        _baseline: &mut BTreeMap<String, BlobMeta>,
    ) {
    }
    fn reconcile_partial_baseline(
        &self,
        _title_id: &str,
        _scid: &str,
        _prev_baseline: &BTreeMap<String, BlobMeta>,
        _candidate_baseline: &BTreeMap<String, BlobMeta>,
    ) -> Option<BTreeMap<String, BlobMeta>> {
        None
    }
}

enum SyncAction {
    Unchanged,
    Upload,
    Download,
    DeleteLocal,
    DeleteRemote,
    Conflict,
}

fn parse_atom_etag_parts(etag: &str) -> (Option<(&str, Option<usize>)>, &str) {
    if let Some((prefix, spec)) = etag.split_once('|') {
        if let Some((ce, cnt_str)) = prefix.rsplit_once('#') {
            if let Ok(cnt) = cnt_str.parse::<usize>() {
                return (Some((ce, Some(cnt))), spec);
            }
        }
        (Some((prefix, None)), spec)
    } else {
        (None, etag)
    }
}

fn remote_matches_baseline(base: &BlobMeta, remote: &BlobMeta) -> bool {
    match (
        base.etag.as_deref().filter(|s| !s.is_empty()),
        remote.etag.as_deref().filter(|s| !s.is_empty()),
    ) {
        (Some(be), Some(re)) => {
            if be == re {
                return true;
            }
            if be.contains('|') || re.contains('|') {
                let (_, b_spec) = parse_atom_etag_parts(be);
                let (_, r_spec) = parse_atom_etag_parts(re);
                return !b_spec.is_empty() && b_spec == r_spec;
            }
            false
        }
        _ => base.sha256 == remote.sha256,
    }
}

fn classify_entry(
    base: Option<&BlobMeta>,
    local: Option<&BlobMeta>,
    remote: Option<&BlobMeta>,
) -> SyncAction {
    match (base, local, remote) {
        (None, None, None) => SyncAction::Unchanged,
        (None, Some(_), None) => SyncAction::Upload,
        (None, None, Some(_)) => SyncAction::Download,
        (None, Some(l), Some(r)) => {
            if l.sha256 == r.sha256 {
                SyncAction::Unchanged
            } else {
                SyncAction::Conflict
            }
        }
        (Some(_), None, None) => SyncAction::Unchanged,
        (Some(b), Some(l), None) => {
            if l.sha256 == b.sha256 {
                SyncAction::DeleteLocal
            } else {
                SyncAction::Conflict
            }
        }
        (Some(b), None, Some(r)) => {
            if remote_matches_baseline(b, r) {
                SyncAction::DeleteRemote
            } else {
                SyncAction::Conflict
            }
        }
        (Some(b), Some(l), Some(r)) => {
            if l.sha256 == r.sha256 || (l.sha256 == b.sha256 && remote_matches_baseline(b, r)) {
                SyncAction::Unchanged
            } else if l.sha256 == b.sha256 {
                SyncAction::Download
            } else if remote_matches_baseline(b, r) {
                SyncAction::Upload
            } else {
                SyncAction::Conflict
            }
        }
    }
}

pub fn compute_sync_status(
    save_dir: &Path,
    title_id: &str,
    scid: &str,
    backend: &dyn CloudSaveBackend,
) -> Result<SyncStatus, String> {
    let remote_id = backend.remote_id();
    let (baseline, last_sync_epoch) = SyncState::load(save_dir)
        .filter(|s| s.remote_id == remote_id)
        .map(|s| (s.baseline, s.last_sync_epoch))
        .unwrap_or_default();
    let local = scan_local_saves_checked(save_dir, &baseline, last_sync_epoch)?;
    let remote = backend
        .fetch_manifest_with_baseline(title_id, scid, &baseline)?
        .unwrap_or_else(|| SaveManifest::empty(title_id, scid));

    let mut all_paths: BTreeSet<String> = BTreeSet::new();
    all_paths.extend(baseline.keys().cloned());
    all_paths.extend(local.keys().cloned());
    all_paths.extend(remote.blobs.keys().cloned());

    let mut status = SyncStatus {
        remote_id,
        ..Default::default()
    };
    for rel in all_paths {
        match classify_entry(baseline.get(&rel), local.get(&rel), remote.blobs.get(&rel)) {
            SyncAction::Unchanged => status.unchanged += 1,
            SyncAction::Upload => status.to_upload.push(rel),
            SyncAction::Download => status.to_download.push(rel),
            SyncAction::DeleteLocal => status.to_delete_local.push(rel),
            SyncAction::DeleteRemote => status.to_delete_remote.push(rel),
            SyncAction::Conflict => status.conflicts.push(rel),
        }
    }
    Ok(status)
}

fn backup_local_file(
    save_dir: &Path,
    rel_path: &str,
    epoch: u64,
) -> Result<Option<String>, String> {
    let src = save_dir.join(rel_path);
    if !src.is_file() {
        return Ok(None);
    }
    let backup = save_dir
        .join(CONFLICT_DIR)
        .join(epoch.to_string())
        .join(rel_path);
    if let Some(parent) = backup.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create conflict backup dir: {e}"))?;
    }
    fs::copy(&src, &backup).map_err(|e| format!("failed to back up conflicting file: {e}"))?;
    Ok(Some(backup.to_string_lossy().into_owned()))
}

fn conflict_copy_rel_path(rel_path: &str, epoch: u64) -> String {
    if let Some((stem, ext)) = rel_path.rsplit_once('.') {
        if !stem.contains('/')
            || rel_path
                .rfind('/')
                .is_some_and(|slash| rel_path.len() - ext.len() - 1 > slash)
        {
            return format!("{stem}.conflict-{epoch}.{ext}");
        }
    }
    format!("{rel_path}.conflict-{epoch}")
}

fn ensure_no_symlink_components(root: &Path, rel_path: &str) -> Result<(), String> {
    let mut cur = root.to_path_buf();
    for seg in rel_path.split('/') {
        cur.push(seg);
        match fs::symlink_metadata(&cur) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!(
                    "refusing to follow symlink in save path: {rel_path}"
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => return Err(format!("metadata error for {}: {e}", cur.display())),
        }
    }
    Ok(())
}

fn write_local_blob(save_dir: &Path, rel_path: &str, data: &[u8]) -> Result<BlobMeta, String> {
    if !is_safe_rel_path(rel_path) {
        return Err(format!("unsafe relative save path: {rel_path}"));
    }
    ensure_no_symlink_components(save_dir, rel_path)?;
    let dst = save_dir.join(rel_path);
    atomic_write(&dst, data).map_err(|e| format!("failed to write local save {rel_path}: {e}"))?;
    Ok(BlobMeta {
        rel_path: rel_path.to_owned(),
        sha256: sha256_hex(data),
        size: data.len() as u64,
        mtime_secs: unix_now_secs(),
        etag: None,
    })
}

fn remove_local_blob(save_dir: &Path, rel_path: &str) -> Result<(), String> {
    if !is_safe_rel_path(rel_path) {
        return Err(format!("unsafe relative save path: {rel_path}"));
    }
    ensure_no_symlink_components(save_dir, rel_path)?;
    let target = save_dir.join(rel_path);
    if fs::symlink_metadata(&target)
        .map(|m| m.is_file())
        .unwrap_or(false)
    {
        fs::remove_file(&target)
            .map_err(|e| format!("failed to remove local save {rel_path}: {e}"))?;
    }
    Ok(())
}

fn download_blobs_parallel<F>(
    rel_paths: &[String],
    fetch: F,
) -> Vec<(String, Result<Vec<u8>, String>)>
where
    F: Fn(&str) -> Result<Vec<u8>, String> + Sync,
{
    if rel_paths.len() <= 1 {
        return rel_paths
            .iter()
            .map(|rel| (rel.clone(), fetch(rel)))
            .collect();
    }
    use std::sync::atomic::AtomicUsize;
    type DownloadSlot = Option<Result<Vec<u8>, String>>;
    let cursor = AtomicUsize::new(0);
    let slots: Mutex<Vec<DownloadSlot>> = Mutex::new((0..rel_paths.len()).map(|_| None).collect());
    let workers = rel_paths.len().min(8);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let idx = cursor.fetch_add(1, Ordering::Relaxed);
                if idx >= rel_paths.len() {
                    break;
                }
                let res = fetch(&rel_paths[idx]);
                lock_unpoisoned(&slots)[idx] = Some(res);
            });
        }
    });
    rel_paths
        .iter()
        .cloned()
        .zip(slots.into_inner().unwrap_or_else(|e| e.into_inner()))
        .map(|(rel, opt)| {
            (
                rel,
                opt.unwrap_or_else(|| Err("missing parallel download response".to_owned())),
            )
        })
        .collect()
}

fn create_pre_push_backup(
    save_dir: &Path,
    rel_paths: &[String],
    epoch: u64,
) -> Result<Option<PathBuf>, String> {
    let mut backup_root: Option<PathBuf> = None;
    for rel in rel_paths {
        if !is_safe_rel_path(rel) {
            continue;
        }
        let src = save_dir.join(rel);
        if !src.is_file() {
            continue;
        }
        let root = backup_root
            .get_or_insert_with(|| save_dir.join(BACKUP_DIR).join(format!("pre_push_{epoch}")));
        let dst = root.join(rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create pre-push backup dir: {e}"))?;
        }
        fs::copy(&src, &dst).map_err(|e| format!("failed to back up {rel} before push: {e}"))?;
    }
    Ok(backup_root)
}

pub fn sync_saves(
    save_dir: &Path,
    title_id: &str,
    scid: &str,
    backend: &dyn CloudSaveBackend,
    direction: SyncDirection,
    policy: ConflictPolicy,
) -> Result<SyncReport, String> {
    fs::create_dir_all(save_dir).map_err(|e| {
        format!(
            "failed to create save directory {}: {e}",
            save_dir.display()
        )
    })?;
    if direction != SyncDirection::PullOnly {
        backend.acquire_lock(title_id, scid)?;
    }
    let result = sync_saves_locked(save_dir, title_id, scid, backend, direction, policy);
    if direction != SyncDirection::PullOnly {
        let _ = backend.release_lock(title_id, scid);
    }
    result
}

fn sync_saves_locked(
    save_dir: &Path,
    title_id: &str,
    scid: &str,
    backend: &dyn CloudSaveBackend,
    direction: SyncDirection,
    policy: ConflictPolicy,
) -> Result<SyncReport, String> {
    let now = unix_now_secs();
    let remote_id = backend.remote_id();
    let (baseline, last_sync_epoch) = SyncState::load(save_dir)
        .filter(|s| s.remote_id == remote_id)
        .map(|s| (s.baseline, s.last_sync_epoch))
        .unwrap_or_default();
    let local = scan_local_saves_checked(save_dir, &baseline, last_sync_epoch)?;
    let mut remote_manifest = backend
        .fetch_manifest_with_baseline(title_id, scid, &baseline)?
        .unwrap_or_else(|| SaveManifest::empty(title_id, scid));

    let mut all_paths: BTreeSet<String> = BTreeSet::new();
    all_paths.extend(baseline.keys().cloned());
    all_paths.extend(local.keys().cloned());
    all_paths.extend(remote_manifest.blobs.keys().cloned());

    let mut report = SyncReport {
        remote_id: remote_id.clone(),
        ..Default::default()
    };
    let mut new_baseline: BTreeMap<String, BlobMeta> = BTreeMap::new();
    let mut remote_dirty = false;

    if direction != SyncDirection::PullOnly {
        let mut to_backup = Vec::new();
        for rel in &all_paths {
            let b = baseline.get(rel);
            let l = local.get(rel);
            let r = remote_manifest.blobs.get(rel);
            match classify_entry(b, l, r) {
                SyncAction::Upload => {
                    if l.is_some() {
                        to_backup.push(rel.clone());
                    }
                }
                SyncAction::Conflict => {
                    let effective_policy = match (direction, policy) {
                        (SyncDirection::PushOnly, ConflictPolicy::Newest) => {
                            ConflictPolicy::KeepLocal
                        }
                        (_, p) => p,
                    };
                    if let (Some(lm), Some(rm)) = (l, r) {
                        let will_upload = matches!(
                            effective_policy,
                            ConflictPolicy::KeepLocal | ConflictPolicy::KeepBoth
                        ) || (effective_policy == ConflictPolicy::Newest
                            && lm.mtime_secs >= rm.mtime_secs);
                        if will_upload {
                            to_backup.push(rel.clone());
                        }
                    } else if l.is_some() && !matches!(effective_policy, ConflictPolicy::KeepRemote)
                    {
                        to_backup.push(rel.clone());
                    }
                }
                _ => {}
            }
        }
        let _ = create_pre_push_backup(save_dir, &to_backup, now)?;
    }

    let mut prefetched: HashMap<String, Vec<u8>> = HashMap::new();
    if direction != SyncDirection::PushOnly {
        let mut to_download = Vec::new();
        for rel in &all_paths {
            let b = baseline.get(rel);
            let l = local.get(rel);
            let r = remote_manifest.blobs.get(rel);
            match classify_entry(b, l, r) {
                SyncAction::Download => to_download.push(rel.clone()),
                SyncAction::Conflict => {
                    let effective_policy = match (direction, policy) {
                        (SyncDirection::PullOnly, ConflictPolicy::Newest) => {
                            ConflictPolicy::KeepRemote
                        }
                        (_, p) => p,
                    };
                    match (l, r) {
                        (Some(lm), Some(rm)) => {
                            let will_download = matches!(
                                effective_policy,
                                ConflictPolicy::KeepBoth | ConflictPolicy::KeepRemote
                            ) || (effective_policy == ConflictPolicy::Newest
                                && lm.mtime_secs < rm.mtime_secs);
                            if will_download {
                                to_download.push(rel.clone());
                            }
                        }
                        (None, Some(_))
                            if !matches!(effective_policy, ConflictPolicy::KeepLocal) =>
                        {
                            to_download.push(rel.clone());
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if to_download.len() > 1 {
            for (rel, res) in backend.download_blobs_batch(title_id, scid, &to_download) {
                prefetched.insert(rel, res?);
            }
        }
    }

    for rel in all_paths {
        let b = baseline.get(&rel);
        let l = local.get(&rel);
        let r = remote_manifest.blobs.get(&rel);
        let action = classify_entry(b, l, r);

        match action {
            SyncAction::Unchanged => {
                if let Some(meta) = l.or(r) {
                    let mut saved = meta.clone();
                    if saved.etag.is_none() {
                        saved.etag = r
                            .and_then(|rm| rm.etag.clone())
                            .or_else(|| b.and_then(|bm| bm.etag.clone()));
                    }
                    new_baseline.insert(rel, saved);
                }
                report.unchanged += 1;
            }
            SyncAction::Upload => {
                if direction == SyncDirection::PullOnly {
                    if let Some(meta) = b {
                        new_baseline.insert(rel, meta.clone());
                    }
                    continue;
                }
                let data = fs::read(save_dir.join(&rel))
                    .map_err(|e| format!("failed to read {rel} for upload: {e}"))?;
                let uploaded = backend.upload_blob(title_id, scid, &rel, &data)?;
                remote_manifest.blobs.insert(rel.clone(), uploaded.clone());
                new_baseline.insert(rel.clone(), uploaded);
                report.uploaded.push(rel);
                remote_dirty = true;
            }
            SyncAction::Download => {
                if direction == SyncDirection::PushOnly {
                    if let Some(meta) = b {
                        new_baseline.insert(rel, meta.clone());
                    }
                    continue;
                }
                let data = match prefetched.remove(&rel) {
                    Some(bytes) => bytes,
                    None => backend.download_blob(title_id, scid, &rel)?,
                };
                let mut written = write_local_blob(save_dir, &rel, &data)?;
                written.etag = r.and_then(|meta| meta.etag.clone());
                new_baseline.insert(rel.clone(), written);
                report.downloaded.push(rel);
            }
            SyncAction::DeleteLocal => {
                if direction == SyncDirection::PushOnly {
                    if let Some(meta) = b {
                        new_baseline.insert(rel, meta.clone());
                    }
                    continue;
                }
                let _ = backup_local_file(save_dir, &rel, now)?;
                remove_local_blob(save_dir, &rel)?;
                report.deleted_local.push(rel);
            }
            SyncAction::DeleteRemote => {
                if direction == SyncDirection::PullOnly {
                    if let Some(meta) = b {
                        new_baseline.insert(rel, meta.clone());
                    }
                    continue;
                }
                backend.delete_blob(title_id, scid, &rel)?;
                remote_manifest.blobs.remove(&rel);
                report.deleted_remote.push(rel);
                remote_dirty = true;
            }
            SyncAction::Conflict => {
                let effective_policy = match (direction, policy) {
                    (SyncDirection::PullOnly, ConflictPolicy::Newest) => ConflictPolicy::KeepRemote,
                    (SyncDirection::PushOnly, ConflictPolicy::Newest) => ConflictPolicy::KeepLocal,
                    (_, p) => p,
                };
                match (l, r) {
                    (Some(lm), Some(rm)) => {
                        let pick_local = match effective_policy {
                            ConflictPolicy::KeepLocal => true,
                            ConflictPolicy::KeepRemote => false,
                            ConflictPolicy::Newest => lm.mtime_secs >= rm.mtime_secs,
                            ConflictPolicy::KeepBoth => false,
                        };
                        if effective_policy == ConflictPolicy::KeepBoth {
                            let rm_etag = rm.etag.clone();
                            let copy_rel = conflict_copy_rel_path(&rel, now);
                            let local_bytes = fs::read(save_dir.join(&rel))
                                .map_err(|e| format!("failed to read conflict copy {rel}: {e}"))?;
                            if direction == SyncDirection::PushOnly {
                                let up =
                                    backend.upload_blob(title_id, scid, &copy_rel, &local_bytes)?;
                                remote_manifest.blobs.insert(copy_rel.clone(), up.clone());
                                new_baseline.insert(copy_rel.clone(), up);
                                report.uploaded.push(copy_rel);
                                if let Some(base) = b {
                                    new_baseline.insert(rel.clone(), base.clone());
                                }
                                remote_dirty = true;
                                report.conflicts.push(SyncConflict {
                                    rel_path: rel,
                                    resolution: "keep_both_push_only".to_owned(),
                                    backup_path: None,
                                });
                            } else {
                                let backup = backup_local_file(save_dir, &rel, now)?;
                                let _copy_meta =
                                    write_local_blob(save_dir, &copy_rel, &local_bytes)?;
                                if direction != SyncDirection::PullOnly {
                                    let up = backend.upload_blob(
                                        title_id,
                                        scid,
                                        &copy_rel,
                                        &local_bytes,
                                    )?;
                                    remote_manifest.blobs.insert(copy_rel.clone(), up.clone());
                                    new_baseline.insert(copy_rel.clone(), up);
                                    report.uploaded.push(copy_rel);
                                    remote_dirty = true;
                                }
                                let remote_bytes = match prefetched.remove(&rel) {
                                    Some(bytes) => bytes,
                                    None => backend.download_blob(title_id, scid, &rel)?,
                                };
                                let mut written = write_local_blob(save_dir, &rel, &remote_bytes)?;
                                written.etag = rm_etag;
                                new_baseline.insert(rel.clone(), written);
                                report.downloaded.push(rel.clone());
                                report.conflicts.push(SyncConflict {
                                    rel_path: rel,
                                    resolution: "keep_both".to_owned(),
                                    backup_path: backup,
                                });
                            }
                        } else if pick_local {
                            if direction == SyncDirection::PullOnly {
                                if let Some(base) = b {
                                    new_baseline.insert(rel.clone(), base.clone());
                                }
                                report.conflicts.push(SyncConflict {
                                    rel_path: rel,
                                    resolution: "skipped_local_wins".to_owned(),
                                    backup_path: None,
                                });
                            } else {
                                let data = fs::read(save_dir.join(&rel)).map_err(|e| {
                                    format!("failed to read local conflict {rel}: {e}")
                                })?;
                                let up = backend.upload_blob(title_id, scid, &rel, &data)?;
                                remote_manifest.blobs.insert(rel.clone(), up.clone());
                                new_baseline.insert(rel.clone(), up);
                                report.uploaded.push(rel.clone());
                                report.conflicts.push(SyncConflict {
                                    rel_path: rel,
                                    resolution: "keep_local".to_owned(),
                                    backup_path: None,
                                });
                                remote_dirty = true;
                            }
                        } else if direction == SyncDirection::PushOnly {
                            if let Some(base) = b {
                                new_baseline.insert(rel.clone(), base.clone());
                            }
                            report.conflicts.push(SyncConflict {
                                rel_path: rel,
                                resolution: "skipped_remote_wins".to_owned(),
                                backup_path: None,
                            });
                        } else {
                            let backup = backup_local_file(save_dir, &rel, now)?;
                            let remote_bytes = match prefetched.remove(&rel) {
                                Some(bytes) => bytes,
                                None => backend.download_blob(title_id, scid, &rel)?,
                            };
                            let mut written = write_local_blob(save_dir, &rel, &remote_bytes)?;
                            written.etag = rm.etag.clone();
                            new_baseline.insert(rel.clone(), written);
                            report.downloaded.push(rel.clone());
                            report.conflicts.push(SyncConflict {
                                rel_path: rel,
                                resolution: "keep_remote".to_owned(),
                                backup_path: backup,
                            });
                        }
                    }
                    (Some(lm), None) => {
                        let keep_local = !matches!(effective_policy, ConflictPolicy::KeepRemote);
                        if keep_local {
                            if direction == SyncDirection::PullOnly {
                                if let Some(base) = b {
                                    new_baseline.insert(rel.clone(), base.clone());
                                }
                                report.conflicts.push(SyncConflict {
                                    rel_path: rel,
                                    resolution: "kept_local_pull_only".to_owned(),
                                    backup_path: None,
                                });
                            } else {
                                let data = fs::read(save_dir.join(&rel)).map_err(|e| {
                                    format!("failed to read local conflict {rel}: {e}")
                                })?;
                                let up = backend.upload_blob(title_id, scid, &rel, &data)?;
                                remote_manifest.blobs.insert(rel.clone(), up.clone());
                                new_baseline.insert(rel.clone(), up);
                                report.uploaded.push(rel.clone());
                                report.conflicts.push(SyncConflict {
                                    rel_path: rel,
                                    resolution: "keep_local".to_owned(),
                                    backup_path: None,
                                });
                                remote_dirty = true;
                            }
                        } else if direction == SyncDirection::PushOnly {
                            new_baseline.insert(rel.clone(), b.unwrap_or(lm).clone());
                            report.conflicts.push(SyncConflict {
                                rel_path: rel,
                                resolution: "skipped_remote_delete".to_owned(),
                                backup_path: None,
                            });
                        } else {
                            let backup = backup_local_file(save_dir, &rel, now)?;
                            remove_local_blob(save_dir, &rel)?;
                            report.deleted_local.push(rel.clone());
                            report.conflicts.push(SyncConflict {
                                rel_path: rel,
                                resolution: "keep_remote_delete".to_owned(),
                                backup_path: backup,
                            });
                        }
                    }
                    (None, Some(rm)) => {
                        let keep_remote = !matches!(effective_policy, ConflictPolicy::KeepLocal);
                        if keep_remote {
                            if direction == SyncDirection::PushOnly {
                                if let Some(base) = b {
                                    new_baseline.insert(rel.clone(), base.clone());
                                }
                                report.conflicts.push(SyncConflict {
                                    rel_path: rel,
                                    resolution: "kept_remote_push_only".to_owned(),
                                    backup_path: None,
                                });
                            } else {
                                let remote_bytes = match prefetched.remove(&rel) {
                                    Some(bytes) => bytes,
                                    None => backend.download_blob(title_id, scid, &rel)?,
                                };
                                let mut written = write_local_blob(save_dir, &rel, &remote_bytes)?;
                                written.etag = rm.etag.clone();
                                new_baseline.insert(rel.clone(), written);
                                report.downloaded.push(rel.clone());
                                report.conflicts.push(SyncConflict {
                                    rel_path: rel,
                                    resolution: "keep_remote".to_owned(),
                                    backup_path: None,
                                });
                            }
                        } else if direction == SyncDirection::PullOnly {
                            if let Some(base) = b {
                                new_baseline.insert(rel.clone(), base.clone());
                            }
                            report.conflicts.push(SyncConflict {
                                rel_path: rel,
                                resolution: "skipped_local_delete".to_owned(),
                                backup_path: None,
                            });
                        } else {
                            backend.delete_blob(title_id, scid, &rel)?;
                            remote_manifest.blobs.remove(&rel);
                            report.deleted_remote.push(rel.clone());
                            report.conflicts.push(SyncConflict {
                                rel_path: rel,
                                resolution: "keep_local_delete".to_owned(),
                                backup_path: None,
                            });
                            remote_dirty = true;
                        }
                    }
                    (None, None) => {}
                }
            }
        }
    }

    if remote_dirty {
        remote_manifest.title_id = title_id.to_owned();
        remote_manifest.scid = scid.to_owned();
        remote_manifest.updated_at_epoch = now;
        if let Err(err) = backend.commit_manifest(title_id, scid, &remote_manifest) {
            if let Some(partial_baseline) =
                backend.reconcile_partial_baseline(title_id, scid, &baseline, &new_baseline)
            {
                let partial_state = SyncState {
                    schema_version: 1,
                    title_id: title_id.to_owned(),
                    scid: scid.to_owned(),
                    remote_id,
                    last_sync_epoch: now,
                    baseline: partial_baseline,
                };
                let _ = partial_state.save(save_dir);
            }
            return Err(err);
        }
        backend.finalize_baseline(title_id, scid, &mut new_baseline);
    }

    let state = SyncState {
        schema_version: 1,
        title_id: title_id.to_owned(),
        scid: scid.to_owned(),
        remote_id,
        last_sync_epoch: now,
        baseline: new_baseline,
    };
    state.save(save_dir)?;
    Ok(report)
}

pub struct LocalDirBackend {
    root: PathBuf,
}

impl LocalDirBackend {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn validate_title_id(title_id: &str) -> Result<&str, String> {
        let trimmed = title_id.trim();
        if trimmed.is_empty()
            || trimmed == "."
            || trimmed == ".."
            || trimmed.contains(['/', '\\', '\0'])
            || trimmed.bytes().any(|b| b < 0x20 || b == 0x7F)
        {
            return Err(format!("unsafe title_id for local cloud store: {title_id}"));
        }
        Ok(trimmed)
    }

    fn title_dir(&self, title_id: &str) -> Result<PathBuf, String> {
        Ok(self.root.join(Self::validate_title_id(title_id)?))
    }

    fn manifest_path(&self, title_id: &str) -> Result<PathBuf, String> {
        Ok(self.title_dir(title_id)?.join(MANIFEST_FILE))
    }

    fn blob_path(&self, title_id: &str, rel_path: &str) -> Result<PathBuf, String> {
        let norm = normalize_rel_path(rel_path)
            .ok_or_else(|| format!("unsafe relative save path: {rel_path}"))?;
        Ok(self.title_dir(title_id)?.join("blobs").join(norm))
    }
}

impl CloudSaveBackend for LocalDirBackend {
    fn remote_id(&self) -> String {
        format!("local:{}", self.root.display())
    }

    fn fetch_manifest(&self, title_id: &str, _scid: &str) -> Result<Option<SaveManifest>, String> {
        let path = self.manifest_path(title_id)?;
        if !path.is_file() {
            return Ok(None);
        }
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("failed to read remote manifest {}: {e}", path.display()))?;
        let manifest: SaveManifest = serde_json::from_str(&text)
            .map_err(|e| format!("failed to parse remote manifest: {e}"))?;
        Ok(Some(manifest))
    }

    fn download_blob(
        &self,
        title_id: &str,
        _scid: &str,
        rel_path: &str,
    ) -> Result<Vec<u8>, String> {
        let path = self.blob_path(title_id, rel_path)?;
        fs::read(&path).map_err(|e| format!("failed to download local remote blob {rel_path}: {e}"))
    }

    fn upload_blob(
        &self,
        title_id: &str,
        _scid: &str,
        rel_path: &str,
        data: &[u8],
    ) -> Result<BlobMeta, String> {
        let path = self.blob_path(title_id, rel_path)?;
        atomic_write(&path, data)
            .map_err(|e| format!("failed to upload local remote blob {rel_path}: {e}"))?;
        Ok(BlobMeta {
            rel_path: rel_path.to_owned(),
            sha256: sha256_hex(data),
            size: data.len() as u64,
            mtime_secs: unix_now_secs(),
            etag: None,
        })
    }

    fn delete_blob(&self, title_id: &str, _scid: &str, rel_path: &str) -> Result<(), String> {
        let path = self.blob_path(title_id, rel_path)?;
        if path.is_file() {
            fs::remove_file(&path)
                .map_err(|e| format!("failed to delete local remote blob {rel_path}: {e}"))?;
        }
        Ok(())
    }

    fn commit_manifest(
        &self,
        title_id: &str,
        _scid: &str,
        manifest: &SaveManifest,
    ) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(manifest)
            .map_err(|e| format!("failed to serialize remote manifest: {e}"))?;
        atomic_write(&self.manifest_path(title_id)?, &json)
            .map_err(|e| format!("failed to write remote manifest: {e}"))
    }
}

pub struct WebDavBackend {
    base_url: String,
    auth_header: Option<String>,
}

impl WebDavBackend {
    pub fn new(
        base_url: String,
        username: Option<String>,
        password: Option<String>,
        bearer_token: Option<String>,
    ) -> Self {
        let auth_header = if let Some(tok) = bearer_token.filter(|s| !s.is_empty()) {
            Some(format!("Bearer {tok}"))
        } else {
            username.filter(|s| !s.is_empty()).map(|u| {
                let p = password.unwrap_or_default();
                format!("Basic {}", base64_encode(format!("{u}:{p}").as_bytes()))
            })
        };
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            auth_header,
        }
    }

    fn request(&self, method: &str, url: String) -> HttpRequest {
        let mut req = HttpRequest::new(method, url);
        if let Some(ref auth) = self.auth_header {
            req = req.header("Authorization", auth.clone());
        }
        req
    }

    fn encode_path(rel_path: &str) -> Result<String, String> {
        let norm = normalize_rel_path(rel_path)
            .ok_or_else(|| format!("unsafe relative save path: {rel_path}"))?;
        Ok(norm
            .split('/')
            .map(percent_encode_segment)
            .collect::<Vec<_>>()
            .join("/"))
    }

    fn ensure_collection(&self, url: &str) -> Result<(), String> {
        let resp = send(&self.request("MKCOL", url.to_owned()))?;
        if matches!(resp.status, 200 | 201 | 204 | 301 | 405) {
            Ok(())
        } else {
            Err(format!("WebDAV MKCOL {url} returned HTTP {}", resp.status))
        }
    }

    fn ensure_parent_collections(&self, title_id: &str, rel_path: &str) -> Result<(), String> {
        if !is_safe_path_segment(title_id) {
            return Err(format!("unsafe title_id for WebDAV: {title_id}"));
        }
        let title_url = format!("{}/{}", self.base_url, percent_encode_segment(title_id));
        self.ensure_collection(&title_url)?;
        let blobs_url = format!("{title_url}/blobs");
        self.ensure_collection(&blobs_url)?;
        let mut cur = blobs_url;
        let parts: Vec<&str> = rel_path.split('/').collect();
        if parts.len() > 1 {
            for seg in &parts[..parts.len() - 1] {
                cur = format!("{cur}/{}", percent_encode_segment(seg));
                self.ensure_collection(&cur)?;
            }
        }
        Ok(())
    }

    fn manifest_url(&self, title_id: &str) -> Result<String, String> {
        if !is_safe_path_segment(title_id) {
            return Err(format!("unsafe title_id for WebDAV: {title_id}"));
        }
        Ok(format!(
            "{}/{}/{}",
            self.base_url,
            percent_encode_segment(title_id),
            MANIFEST_FILE
        ))
    }

    fn blob_url(&self, title_id: &str, rel_path: &str) -> Result<String, String> {
        if !is_safe_path_segment(title_id) {
            return Err(format!("unsafe title_id for WebDAV: {title_id}"));
        }
        Ok(format!(
            "{}/{}/blobs/{}",
            self.base_url,
            percent_encode_segment(title_id),
            Self::encode_path(rel_path)?
        ))
    }
}

impl CloudSaveBackend for WebDavBackend {
    fn remote_id(&self) -> String {
        format!("webdav:{}", self.base_url)
    }

    fn fetch_manifest(&self, title_id: &str, _scid: &str) -> Result<Option<SaveManifest>, String> {
        let url = self.manifest_url(title_id)?;
        let resp = send(&self.request("GET", url.clone()))?;
        if resp.status == 404 {
            return Ok(None);
        }
        if !(200..300).contains(&resp.status) {
            return Err(format!("WebDAV GET {url} returned HTTP {}", resp.status));
        }
        let manifest: SaveManifest = serde_json::from_slice(&resp.body)
            .map_err(|e| format!("failed to parse WebDAV manifest: {e}"))?;
        Ok(Some(manifest))
    }

    fn download_blob(
        &self,
        title_id: &str,
        _scid: &str,
        rel_path: &str,
    ) -> Result<Vec<u8>, String> {
        let url = self.blob_url(title_id, rel_path)?;
        let resp = send(&self.request("GET", url.clone()))?;
        if !(200..300).contains(&resp.status) {
            return Err(format!("WebDAV GET {url} returned HTTP {}", resp.status));
        }
        Ok(resp.body)
    }

    fn download_blobs_batch(
        &self,
        title_id: &str,
        scid: &str,
        rel_paths: &[String],
    ) -> Vec<(String, Result<Vec<u8>, String>)> {
        download_blobs_parallel(rel_paths, |rel| self.download_blob(title_id, scid, rel))
    }

    fn upload_blob(
        &self,
        title_id: &str,
        _scid: &str,
        rel_path: &str,
        data: &[u8],
    ) -> Result<BlobMeta, String> {
        let norm = normalize_rel_path(rel_path)
            .ok_or_else(|| format!("unsafe relative save path: {rel_path}"))?;
        self.ensure_parent_collections(title_id, &norm)?;
        let url = self.blob_url(title_id, &norm)?;
        let req = self
            .request("PUT", url.clone())
            .header("Content-Type", "application/octet-stream")
            .body(data.to_vec());
        let resp = send(&req)?;
        if !(200..300).contains(&resp.status) {
            return Err(format!("WebDAV PUT {url} returned HTTP {}", resp.status));
        }
        Ok(BlobMeta {
            rel_path: rel_path.to_owned(),
            sha256: sha256_hex(data),
            size: data.len() as u64,
            mtime_secs: unix_now_secs(),
            etag: resp.header("etag").map(str::to_owned),
        })
    }

    fn delete_blob(&self, title_id: &str, _scid: &str, rel_path: &str) -> Result<(), String> {
        let url = self.blob_url(title_id, rel_path)?;
        let resp = send(&self.request("DELETE", url.clone()))?;
        if matches!(resp.status, 200 | 204 | 404) {
            Ok(())
        } else {
            Err(format!("WebDAV DELETE {url} returned HTTP {}", resp.status))
        }
    }

    fn commit_manifest(
        &self,
        title_id: &str,
        _scid: &str,
        manifest: &SaveManifest,
    ) -> Result<(), String> {
        if !is_safe_path_segment(title_id) {
            return Err(format!("unsafe title_id for WebDAV: {title_id}"));
        }
        let title_url = format!("{}/{}", self.base_url, percent_encode_segment(title_id));
        self.ensure_collection(&title_url)?;
        let json = serde_json::to_vec_pretty(manifest)
            .map_err(|e| format!("failed to serialize WebDAV manifest: {e}"))?;
        let url = self.manifest_url(title_id)?;
        let req = self
            .request("PUT", url.clone())
            .header("Content-Type", "application/json")
            .body(json);
        let resp = send(&req)?;
        if !(200..300).contains(&resp.status) {
            return Err(format!("WebDAV PUT {url} returned HTTP {}", resp.status));
        }
        Ok(())
    }
}

fn parse_iso8601_epoch(ts: &str) -> Option<u64> {
    let trimmed = ts.trim();
    if trimmed.len() < 19 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b' ') {
        return None;
    }
    let year: i64 = trimmed.get(0..4)?.parse().ok()?;
    let month: u32 = trimmed.get(5..7)?.parse().ok()?;
    let day: u32 = trimmed.get(8..10)?.parse().ok()?;
    let hour: u64 = trimmed.get(11..13)?.parse().ok()?;
    let min: u64 = trimmed.get(14..16)?.parse().ok()?;
    let sec: u64 = trimmed.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || year < 1970 {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86_400 + hour * 3600 + min * 60 + sec)
}

pub(crate) fn format_iso8601_epoch(epoch: u64) -> String {
    let days = (epoch / 86_400) as i64;
    let sod = epoch % 86_400;
    let hour = sod / 3600;
    let min = (sod % 3600) / 60;
    let sec = sod % 60;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

fn generate_atom_uuid() -> String {
    use std::io::Read;
    use std::sync::atomic::AtomicU64;
    static SEQ: AtomicU64 = AtomicU64::new(0);

    let mut bytes = [0u8; 16];
    let filled = fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok();
    if !filled {
        let nanos = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let seed = format!("{nanos}:{}:{seq}", std::process::id());
        let digest = sha256_hex(seed.as_bytes());
        for (i, slot) in bytes.iter_mut().enumerate() {
            *slot = u8::from_str_radix(&digest[i * 2..i * 2 + 2], 16).unwrap_or(0);
        }
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

pub struct XboxConnectedStorageBackend {
    base_url: String,
    auth: XboxAuthContext,
    atom_specs: Mutex<HashMap<String, String>>,
    uses_atom_protocol: AtomicBool,
    allow_retail_write: bool,
    container_etags: Mutex<HashMap<String, String>>,
    container_files: Mutex<HashMap<String, String>>,
    container_display_names: Mutex<HashMap<String, String>>,
    container_atoms: Mutex<HashMap<String, BTreeMap<String, String>>>,
    pending_writes: Mutex<HashMap<String, BTreeMap<String, Option<String>>>>,
}

impl XboxConnectedStorageBackend {
    pub fn new(auth: XboxAuthContext, base_url_override: Option<String>) -> Self {
        let base_url = base_url_override
            .or_else(|| std::env::var("KRAIT_XBL_TITLESTORAGE_URL").ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_XBL_TITLESTORAGE_URL.to_owned())
            .trim_end_matches('/')
            .to_owned();
        Self {
            base_url,
            auth,
            atom_specs: Mutex::new(HashMap::new()),
            uses_atom_protocol: AtomicBool::new(false),
            allow_retail_write: false,
            container_etags: Mutex::new(HashMap::new()),
            container_files: Mutex::new(HashMap::new()),
            container_display_names: Mutex::new(HashMap::new()),
            container_atoms: Mutex::new(HashMap::new()),
            pending_writes: Mutex::new(HashMap::new()),
        }
    }

    fn is_safe_atom_spec(spec: &str) -> bool {
        !spec.is_empty()
            && !spec.contains("..")
            && spec
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b','))
    }

    pub fn with_retail_write(mut self, allow: bool) -> Self {
        self.allow_retail_write = allow;
        self
    }

    fn request_with_accept(&self, method: &str, path: String, accept: &str) -> HttpRequest {
        let mut req = HttpRequest::new(method, format!("{}{path}", self.base_url))
            .header("Authorization", self.auth.authorization.clone())
            .header("x-xbl-contract-version", "107")
            .header("Accept", accept);
        if let Some(ref pfn) = self.auth.pfn {
            let trimmed = pfn.trim();
            if !trimmed.is_empty() {
                req = req.header("x-xbl-pfn", trimmed.to_owned());
            }
        }
        req
    }

    fn request(&self, method: &str, path: String) -> HttpRequest {
        self.request_with_accept(method, path, "application/json")
    }

    fn request_binary(&self, method: &str, path: String) -> HttpRequest {
        self.request_with_accept(method, path, "*/*")
    }

    fn root_path(&self, scid: &str) -> Result<String, String> {
        if !is_safe_path_segment(&self.auth.xuid) {
            return Err(format!("unsafe xuid for Xbox storage: {}", self.auth.xuid));
        }
        if !is_safe_path_segment(scid) {
            return Err(format!("unsafe scid for Xbox storage: {scid}"));
        }
        Ok(format!(
            "/connectedstorage/users/xuid({})/scids/{}",
            percent_encode_segment(&self.auth.xuid),
            percent_encode_segment(scid)
        ))
    }

    fn split_container_blob(rel_path: &str) -> Result<(String, String), String> {
        let norm = normalize_rel_path(rel_path)
            .ok_or_else(|| format!("unsafe relative save path: {rel_path}"))?;
        if let Some((container, blob)) = norm.split_once('/') {
            Ok((container.to_owned(), blob.to_owned()))
        } else {
            Ok(("__root__".to_owned(), norm))
        }
    }

    fn is_retail_atom_backend(&self) -> bool {
        self.uses_atom_protocol.load(Ordering::Acquire) || self.auth.pfn.is_some()
    }

    fn is_read_only_retail(&self) -> bool {
        self.is_retail_atom_backend() && !self.allow_retail_write
    }

    fn check_status(resp: &HttpResponse, context: &str) -> Result<(), String> {
        if (200..300).contains(&resp.status) {
            Ok(())
        } else {
            Err(format!(
                "Xbox Connected Storage {context} returned HTTP {}",
                resp.status
            ))
        }
    }

    fn fetch_manifest_inner(
        &self,
        title_id: &str,
        scid: &str,
        baseline: Option<&BTreeMap<String, BlobMeta>>,
    ) -> Result<Option<SaveManifest>, String> {
        let mut manifest = SaveManifest::empty(title_id, scid);
        let mut continuation: Option<String> = None;

        let root = self.root_path(scid)?;
        for _page in 0..50 {
            let list_path = if let Some(ref token) = continuation {
                format!(
                    "{root}?maxItems=100&continuationToken={}",
                    percent_encode_segment(token)
                )
            } else {
                format!("{root}?maxItems=100")
            };
            let resp = send(&self.request("GET", list_path))?;
            if resp.status == 404 {
                return if continuation.is_some() {
                    Ok(Some(manifest))
                } else {
                    Ok(None)
                };
            }
            Self::check_status(&resp, "list containers")?;
            let val: serde_json::Value = serde_json::from_slice(&resp.body).map_err(|e| {
                format!("failed to parse Xbox Connected Storage container list: {e}")
            })?;

            let containers = val
                .get("blobs")
                .or_else(|| val.get("containers"))
                .and_then(|v| v.as_array());
            if let Some(items) = containers {
                struct ContainerQuery {
                    container_name: String,
                    container_etag: Option<String>,
                    container_size: u64,
                    container_mtime: u64,
                    cpath: String,
                }
                let mut pending_queries: Vec<ContainerQuery> = Vec::new();
                for item in items {
                    let Some(container_file) = item
                        .get("fileName")
                        .or_else(|| item.get("name"))
                        .and_then(|v| v.as_str())
                    else {
                        continue;
                    };
                    if container_file.is_empty() || container_file.contains("..") {
                        continue;
                    }
                    let file_stem = container_file
                        .split(',')
                        .next()
                        .unwrap_or(container_file)
                        .trim();
                    let display_name_raw = item
                        .get("displayName")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    // Xbox Connected Storage keys containers by fileName stem (matching
                    // XGameSaveCreateContainer); displayName is only a display label.
                    let container_name = if !file_stem.is_empty() {
                        file_stem
                    } else if let Some(disp) = display_name_raw {
                        disp
                    } else {
                        continue;
                    };
                    if container_name.contains(['/', '\\']) {
                        continue;
                    }
                    lock_unpoisoned(&self.container_files)
                        .insert(container_name.to_owned(), container_file.to_owned());
                    if let Some(disp) = display_name_raw {
                        lock_unpoisoned(&self.container_display_names)
                            .insert(container_name.to_owned(), disp.to_owned());
                    }
                    let container_etag = item
                        .get("etag")
                        .or_else(|| item.get("eTag"))
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty());
                    if let Some(ce) = container_etag {
                        lock_unpoisoned(&self.container_etags)
                            .insert(container_name.to_owned(), ce.to_owned());
                    }
                    let container_size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                    let container_mtime = item
                        .get("clientFileTime")
                        .and_then(|v| v.as_str())
                        .and_then(parse_iso8601_epoch)
                        .unwrap_or_else(unix_now_secs);

                    if let (Some(base), Some(ce)) = (baseline, container_etag) {
                        let key_prefix = if container_name == "__root__" {
                            String::new()
                        } else {
                            format!("{container_name}/")
                        };
                        let matched: Vec<(&String, &BlobMeta)> = base
                            .iter()
                            .filter(|(k, _)| {
                                if container_name == "__root__" {
                                    !k.contains('/')
                                } else {
                                    k.starts_with(&key_prefix)
                                }
                            })
                            .collect();
                        let mut expected_count: Option<usize> = None;
                        let all_match_complete = !matched.is_empty()
                            && matched.iter().all(|(_, meta)| {
                                let Some(etag) = meta.etag.as_deref() else {
                                    return false;
                                };
                                let (prefix, spec) = parse_atom_etag_parts(etag);
                                if spec.is_empty() {
                                    return false;
                                }
                                let Some((cached_ce, Some(cnt))) = prefix else {
                                    return false;
                                };
                                if cached_ce != ce {
                                    return false;
                                }
                                match expected_count {
                                    None => {
                                        expected_count = Some(cnt);
                                        true
                                    }
                                    Some(prev) => prev == cnt,
                                }
                            })
                            && expected_count == Some(matched.len());
                        if all_match_complete {
                            self.uses_atom_protocol.store(true, Ordering::Release);
                            let mut spec_map = lock_unpoisoned(&self.atom_specs);
                            let mut c_atoms = BTreeMap::new();
                            for (rel, meta) in matched {
                                if let Some(etag) = meta.etag.as_deref() {
                                    let (_, atom_spec) = parse_atom_etag_parts(etag);
                                    spec_map.insert(rel.clone(), atom_spec.to_owned());
                                    let atom_name = if container_name == "__root__" {
                                        rel.as_str()
                                    } else {
                                        rel.strip_prefix(&key_prefix).unwrap_or(rel.as_str())
                                    };
                                    c_atoms.insert(atom_name.to_owned(), atom_spec.to_owned());
                                }
                                let mut cached = meta.clone();
                                cached.mtime_secs = container_mtime;
                                manifest.blobs.insert(rel.clone(), cached);
                            }
                            lock_unpoisoned(&self.container_atoms)
                                .insert(container_name.to_owned(), c_atoms);
                            continue;
                        }
                    }

                    let cpath = if container_file.contains(',') {
                        format!(
                            "{root}/{}?maxItems=100",
                            percent_encode_segment(container_file)
                        )
                    } else {
                        format!("{root}/{}", percent_encode_segment(container_file))
                    };
                    pending_queries.push(ContainerQuery {
                        container_name: container_name.to_owned(),
                        container_etag: container_etag.map(str::to_owned),
                        container_size,
                        container_mtime,
                        cpath,
                    });
                }

                let responses: Vec<Result<HttpResponse, String>> = if pending_queries.len() <= 1 {
                    pending_queries
                        .iter()
                        .map(|q| send(&self.request("GET", q.cpath.clone())))
                        .collect()
                } else {
                    use std::sync::atomic::AtomicUsize;
                    let cursor = AtomicUsize::new(0);
                    let slots: Mutex<Vec<Option<Result<HttpResponse, String>>>> =
                        Mutex::new((0..pending_queries.len()).map(|_| None).collect());
                    let workers = pending_queries.len().min(8);
                    std::thread::scope(|s| {
                        for _ in 0..workers {
                            s.spawn(|| loop {
                                let idx = cursor.fetch_add(1, Ordering::Relaxed);
                                if idx >= pending_queries.len() {
                                    break;
                                }
                                let res =
                                    send(&self.request("GET", pending_queries[idx].cpath.clone()));
                                lock_unpoisoned(&slots)[idx] = Some(res);
                            });
                        }
                    });
                    slots
                        .into_inner()
                        .unwrap_or_else(|e| e.into_inner())
                        .into_iter()
                        .map(|entry| {
                            entry.unwrap_or_else(|| Err("missing container response".to_owned()))
                        })
                        .collect()
                };

                for (q, res) in pending_queries.into_iter().zip(responses) {
                    let container_name = q.container_name.as_str();
                    let container_etag = q.container_etag.as_deref();
                    let container_size = q.container_size;
                    let container_mtime = q.container_mtime;
                    let cresp = res?;
                    if cresp.status == 404 {
                        continue;
                    }
                    if !(200..300).contains(&cresp.status) {
                        return Err(format!(
                            "Xbox Connected Storage list blobs for {container_name} returned HTTP {}",
                            cresp.status
                        ));
                    }
                    let cval: serde_json::Value =
                        serde_json::from_slice(&cresp.body).map_err(|e| {
                            format!(
                                "failed to parse Connected Storage blobs for {container_name}: {e}"
                            )
                        })?;

                    if let Some(atoms) = cval.get("atoms").and_then(|v| v.as_object()) {
                        self.uses_atom_protocol.store(true, Ordering::Release);
                        let mut spec_map = lock_unpoisoned(&self.atom_specs);
                        let mut c_atoms = BTreeMap::new();
                        let atom_count = atoms.len();
                        for (atom_name, atom_val) in atoms {
                            let Some(atom_spec) =
                                atom_val.as_str().filter(|s| Self::is_safe_atom_spec(s))
                            else {
                                continue;
                            };
                            let rel = if container_name == "__root__" {
                                atom_name.clone()
                            } else {
                                format!("{container_name}/{atom_name}")
                            };
                            if !is_safe_rel_path(&rel) {
                                continue;
                            }
                            spec_map.insert(rel.clone(), atom_spec.to_owned());
                            c_atoms.insert(atom_name.clone(), atom_spec.to_owned());
                            let etag = Some(match container_etag {
                                Some(ce) => format!("{ce}#{atom_count}|{atom_spec}"),
                                None => atom_spec.to_owned(),
                            });
                            manifest.blobs.insert(
                                rel.clone(),
                                BlobMeta {
                                    rel_path: rel,
                                    sha256: atom_spec.to_owned(),
                                    size: container_size,
                                    mtime_secs: container_mtime,
                                    etag,
                                },
                            );
                        }
                        lock_unpoisoned(&self.container_atoms)
                            .insert(container_name.to_owned(), c_atoms);
                    } else if let Some(blobs) = cval.get("blobs").and_then(|v| v.as_array()) {
                        for blob in blobs {
                            let Some(bname) = blob.get("name").and_then(|v| v.as_str()) else {
                                continue;
                            };
                            let rel = format!("{container_name}/{bname}");
                            if !is_safe_rel_path(&rel) {
                                continue;
                            }
                            let size = blob.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                            let etag = blob
                                .get("etag")
                                .or_else(|| blob.get("eTag"))
                                .and_then(|v| v.as_str())
                                .map(str::to_owned);
                            let sha = blob
                                .get("sha256")
                                .or_else(|| blob.get("hash"))
                                .and_then(|v| v.as_str())
                                .map(str::to_owned)
                                .unwrap_or_else(|| etag.as_deref().unwrap_or(bname).to_owned());
                            manifest.blobs.insert(
                                rel.clone(),
                                BlobMeta {
                                    rel_path: rel,
                                    sha256: sha,
                                    size,
                                    mtime_secs: container_mtime,
                                    etag,
                                },
                            );
                        }
                    }
                }
            }

            let next = val
                .get("pagingInfo")
                .and_then(|p| p.get("continuationToken"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            if next.is_none() || next == continuation {
                break;
            }
            continuation = next;
        }
        Ok(Some(manifest))
    }
}

impl CloudSaveBackend for XboxConnectedStorageBackend {
    fn remote_id(&self) -> String {
        format!("xbox:{}:{}", self.auth.xuid, self.auth.scid)
    }

    fn acquire_lock(&self, _title_id: &str, scid: &str) -> Result<(), String> {
        if self.is_read_only_retail() {
            return Ok(());
        }
        let resp = send(&self.request("POST", format!("{}/lock", self.root_path(scid)?)))?;
        if matches!(resp.status, 200 | 201 | 204 | 404 | 405) {
            Ok(())
        } else {
            Self::check_status(&resp, "lock")
        }
    }

    fn release_lock(&self, _title_id: &str, scid: &str) -> Result<(), String> {
        if self.is_read_only_retail() {
            return Ok(());
        }
        let resp = send(&self.request("DELETE", format!("{}/lock", self.root_path(scid)?)))?;
        if matches!(resp.status, 200 | 204 | 404 | 405) {
            Ok(())
        } else {
            Self::check_status(&resp, "unlock")
        }
    }

    fn fetch_manifest(&self, title_id: &str, scid: &str) -> Result<Option<SaveManifest>, String> {
        self.fetch_manifest_inner(title_id, scid, None)
    }

    fn fetch_manifest_with_baseline(
        &self,
        title_id: &str,
        scid: &str,
        baseline: &BTreeMap<String, BlobMeta>,
    ) -> Result<Option<SaveManifest>, String> {
        self.fetch_manifest_inner(title_id, scid, Some(baseline))
    }

    fn download_blob(
        &self,
        _title_id: &str,
        scid: &str,
        rel_path: &str,
    ) -> Result<Vec<u8>, String> {
        let atom_spec = lock_unpoisoned(&self.atom_specs).get(rel_path).cloned();
        let root = self.root_path(scid)?;
        let path = if let Some(spec) = atom_spec {
            if !Self::is_safe_atom_spec(&spec) {
                return Err(format!("unsafe Connected Storage atom spec: {spec}"));
            }
            format!("{root}/{spec}")
        } else {
            let (container, blob) = Self::split_container_blob(rel_path)?;
            format!(
                "{root}/{}/{}",
                percent_encode_segment(&container),
                blob.split('/')
                    .map(percent_encode_segment)
                    .collect::<Vec<_>>()
                    .join("/")
            )
        };
        let resp = send(&self.request_binary("GET", path))?;
        Self::check_status(&resp, "download blob")?;
        Ok(resp.body)
    }

    fn download_blobs_batch(
        &self,
        title_id: &str,
        scid: &str,
        rel_paths: &[String],
    ) -> Vec<(String, Result<Vec<u8>, String>)> {
        download_blobs_parallel(rel_paths, |rel| self.download_blob(title_id, scid, rel))
    }

    fn upload_blob(
        &self,
        _title_id: &str,
        scid: &str,
        rel_path: &str,
        data: &[u8],
    ) -> Result<BlobMeta, String> {
        if self.is_read_only_retail() {
            return Err(
                "Xbox Connected Storage upload is disabled by default; pass --allow-cloud-write or set KRAIT_CLOUD_ALLOW_WRITE=1 to opt in (local saves are preserved)"
                    .to_owned(),
            );
        }
        let root = self.root_path(scid)?;
        let (container, blob) = Self::split_container_blob(rel_path)?;
        if self.is_retail_atom_backend() {
            let atom_spec = format!("{},binary", generate_atom_uuid());
            let path = format!("{root}/{atom_spec}");
            let req = self
                .request_binary("PUT", path)
                .header("Content-Type", "application/octet-stream")
                .body(data.to_vec());
            let resp = send(&req)?;
            Self::check_status(&resp, "upload atom")?;
            lock_unpoisoned(&self.atom_specs).insert(rel_path.to_owned(), atom_spec.clone());
            lock_unpoisoned(&self.pending_writes)
                .entry(container)
                .or_default()
                .insert(blob, Some(atom_spec.clone()));
            return Ok(BlobMeta {
                rel_path: rel_path.to_owned(),
                sha256: sha256_hex(data),
                size: data.len() as u64,
                mtime_secs: unix_now_secs(),
                etag: Some(atom_spec),
            });
        }
        let path = format!(
            "{root}/{}/{}",
            percent_encode_segment(&container),
            blob.split('/')
                .map(percent_encode_segment)
                .collect::<Vec<_>>()
                .join("/")
        );
        let req = self
            .request("PUT", path)
            .header("Content-Type", "application/octet-stream")
            .body(data.to_vec());
        let resp = send(&req)?;
        Self::check_status(&resp, "upload blob")?;
        Ok(BlobMeta {
            rel_path: rel_path.to_owned(),
            sha256: sha256_hex(data),
            size: data.len() as u64,
            mtime_secs: unix_now_secs(),
            etag: resp.header("etag").map(str::to_owned),
        })
    }

    fn delete_blob(&self, _title_id: &str, scid: &str, rel_path: &str) -> Result<(), String> {
        if self.is_read_only_retail() {
            return Err(
                "Xbox Connected Storage delete is disabled by default; pass --allow-cloud-write or set KRAIT_CLOUD_ALLOW_WRITE=1 to opt in (local saves are preserved)"
                    .to_owned(),
            );
        }
        let root = self.root_path(scid)?;
        let (container, blob) = Self::split_container_blob(rel_path)?;
        if self.is_retail_atom_backend() {
            lock_unpoisoned(&self.atom_specs).remove(rel_path);
            lock_unpoisoned(&self.pending_writes)
                .entry(container)
                .or_default()
                .insert(blob, None);
            return Ok(());
        }
        let path = format!(
            "{root}/{}/{}",
            percent_encode_segment(&container),
            blob.split('/')
                .map(percent_encode_segment)
                .collect::<Vec<_>>()
                .join("/")
        );
        let resp = send(&self.request("DELETE", path))?;
        if matches!(resp.status, 200 | 204 | 404) {
            Ok(())
        } else {
            Self::check_status(&resp, "delete blob")
        }
    }

    fn commit_manifest(
        &self,
        _title_id: &str,
        scid: &str,
        manifest: &SaveManifest,
    ) -> Result<(), String> {
        let sorted: BTreeMap<String, BTreeMap<String, Option<String>>> =
            lock_unpoisoned(&self.pending_writes)
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
        if sorted.is_empty() {
            return Ok(());
        }
        let client_time = format_iso8601_epoch(manifest.updated_at_epoch.max(1));

        let root = self.root_path(scid)?;
        for (container, changes) in sorted {
            let mut atoms = lock_unpoisoned(&self.container_atoms)
                .get(&container)
                .cloned()
                .unwrap_or_default();
            for (atom_name, opt_spec) in changes {
                match opt_spec {
                    Some(spec) => {
                        atoms.insert(atom_name, spec);
                    }
                    None => {
                        atoms.remove(&atom_name);
                    }
                }
            }
            let prev_etag = lock_unpoisoned(&self.container_etags)
                .get(&container)
                .cloned();
            let container_file = lock_unpoisoned(&self.container_files)
                .get(&container)
                .cloned()
                .unwrap_or_else(|| format!("{container},savedgame"));
            if atoms.is_empty() {
                let path = format!("{root}/{}", percent_encode_segment(&container_file));
                let mut req = self.request("DELETE", path);
                if let Some(ref et) = prev_etag {
                    req = req.header("If-Match", et.clone());
                }
                let resp = send(&req)?;
                if resp.status == 412 {
                    return Err(format!(
                        "Xbox Connected Storage conflict on container {container} (HTTP 412 Precondition Failed): remote save changed on another device; run sync --pull first"
                    ));
                }
                if !matches!(resp.status, 200 | 204 | 404) {
                    Self::check_status(&resp, "delete container")?;
                }
                lock_unpoisoned(&self.container_atoms).remove(&container);
                lock_unpoisoned(&self.container_etags).remove(&container);
                lock_unpoisoned(&self.pending_writes).remove(&container);
            } else {
                let body = serde_json::to_vec(&serde_json::json!({ "atoms": atoms }))
                    .map_err(|e| format!("failed to serialize container {container}: {e}"))?;
                let display_name = lock_unpoisoned(&self.container_display_names)
                    .get(&container)
                    .cloned()
                    .unwrap_or_else(|| container.clone());
                let path = format!(
                    "{root}/{}?clientFileTime={}&displayName={}",
                    percent_encode_segment(&container_file),
                    percent_encode_segment(&client_time),
                    percent_encode_segment(&display_name)
                );
                let mut req = self
                    .request("PUT", path)
                    .header("Content-Type", "application/json")
                    .body(body);
                if let Some(ref et) = prev_etag {
                    req = req.header("If-Match", et.clone());
                }
                let resp = send(&req)?;
                if resp.status == 412 {
                    return Err(format!(
                        "Xbox Connected Storage conflict on container {container} (HTTP 412 Precondition Failed): remote save changed on another device; run sync --pull first"
                    ));
                }
                Self::check_status(&resp, "commit container")?;
                lock_unpoisoned(&self.container_atoms).insert(container.clone(), atoms);
                if let Some(new_etag) = resp.header("etag").map(str::trim).filter(|s| !s.is_empty())
                {
                    lock_unpoisoned(&self.container_etags)
                        .insert(container.clone(), new_etag.to_owned());
                } else {
                    lock_unpoisoned(&self.container_etags).remove(&container);
                }
                lock_unpoisoned(&self.pending_writes).remove(&container);
            }
        }
        Ok(())
    }

    fn reconcile_partial_baseline(
        &self,
        title_id: &str,
        scid: &str,
        prev_baseline: &BTreeMap<String, BlobMeta>,
        candidate_baseline: &BTreeMap<String, BlobMeta>,
    ) -> Option<BTreeMap<String, BlobMeta>> {
        let uncommitted: HashSet<String> = lock_unpoisoned(&self.pending_writes)
            .keys()
            .cloned()
            .collect();
        let mut out = prev_baseline.clone();
        for (rel, meta) in candidate_baseline {
            if let Ok((container, _)) = Self::split_container_blob(rel) {
                if !uncommitted.contains(&container) {
                    out.insert(rel.clone(), meta.clone());
                }
            }
        }
        for rel in prev_baseline.keys() {
            if !candidate_baseline.contains_key(rel) {
                if let Ok((container, _)) = Self::split_container_blob(rel) {
                    if !uncommitted.contains(&container) {
                        out.remove(rel);
                    }
                }
            }
        }
        self.finalize_baseline(title_id, scid, &mut out);
        (out != *prev_baseline).then_some(out)
    }

    fn finalize_baseline(
        &self,
        _title_id: &str,
        _scid: &str,
        baseline: &mut BTreeMap<String, BlobMeta>,
    ) {
        let c_atoms = lock_unpoisoned(&self.container_atoms);
        let c_etags = lock_unpoisoned(&self.container_etags);
        for (rel, meta) in baseline.iter_mut() {
            if let Ok((container, atom_name)) = Self::split_container_blob(rel) {
                let Some(atoms) = c_atoms.get(&container) else {
                    continue;
                };
                if let Some(atom_spec) = atoms.get(&atom_name) {
                    let cur_spec = meta
                        .etag
                        .as_deref()
                        .map(|e| parse_atom_etag_parts(e).1)
                        .unwrap_or("");
                    if cur_spec == atom_spec || meta.sha256 == *atom_spec {
                        let count = atoms.len();
                        meta.etag = Some(match c_etags.get(&container) {
                            Some(ce) => format!("{ce}#{count}|{atom_spec}"),
                            None => atom_spec.clone(),
                        });
                    }
                }
            }
        }
    }
}

pub struct XboxTitleStorageClient {
    base_url: String,
    auth: XboxAuthContext,
}

impl XboxTitleStorageClient {
    pub fn new(auth: XboxAuthContext, base_url_override: Option<String>) -> Self {
        let base_url = base_url_override
            .or_else(|| std::env::var("KRAIT_XBL_TITLESTORAGE_URL").ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_XBL_TITLESTORAGE_URL.to_owned())
            .trim_end_matches('/')
            .to_owned();
        Self { base_url, auth }
    }

    fn json_blob_url(&self, scid: &str, blob_path: &str) -> Result<String, String> {
        if !is_safe_path_segment(&self.auth.xuid) {
            return Err(format!("unsafe xuid for Title Storage: {}", self.auth.xuid));
        }
        if !is_safe_path_segment(scid) {
            return Err(format!("unsafe scid for Title Storage: {scid}"));
        }
        let norm = normalize_rel_path(blob_path)
            .ok_or_else(|| format!("unsafe title storage path: {blob_path}"))?;
        let encoded = norm
            .split('/')
            .map(percent_encode_segment)
            .collect::<Vec<_>>()
            .join("/");
        Ok(format!(
            "{}/json/users/xuid({})/scids/{}/data/{encoded},json",
            self.base_url,
            percent_encode_segment(&self.auth.xuid),
            percent_encode_segment(scid)
        ))
    }

    pub fn get_json(&self, scid: &str, blob_path: &str) -> Result<Option<Vec<u8>>, String> {
        let req = HttpRequest::new("GET", self.json_blob_url(scid, blob_path)?)
            .header("Authorization", self.auth.authorization.clone())
            .header("x-xbl-contract-version", "107");
        let resp = send(&req)?;
        if resp.status == 404 {
            return Ok(None);
        }
        if !(200..300).contains(&resp.status) {
            return Err(format!(
                "Xbox Title Storage GET returned HTTP {}",
                resp.status
            ));
        }
        Ok(Some(resp.body))
    }

    pub fn put_json(&self, scid: &str, blob_path: &str, data: &[u8]) -> Result<(), String> {
        let req = HttpRequest::new("PUT", self.json_blob_url(scid, blob_path)?)
            .header("Authorization", self.auth.authorization.clone())
            .header("x-xbl-contract-version", "107")
            .header("Content-Type", "application/json")
            .body(data.to_vec());
        let resp = send(&req)?;
        if !(200..300).contains(&resp.status) {
            return Err(format!(
                "Xbox Title Storage PUT returned HTTP {}",
                resp.status
            ));
        }
        Ok(())
    }

    pub fn delete_json(&self, scid: &str, blob_path: &str) -> Result<(), String> {
        let req = HttpRequest::new("DELETE", self.json_blob_url(scid, blob_path)?)
            .header("Authorization", self.auth.authorization.clone())
            .header("x-xbl-contract-version", "107");
        let resp = send(&req)?;
        if matches!(resp.status, 200 | 204 | 404) {
            Ok(())
        } else {
            Err(format!(
                "Xbox Title Storage DELETE returned HTTP {}",
                resp.status
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso8601_epoch_roundtrip_and_atom_uuid_v4() {
        for ts in [0u64, 951_782_400, 1_798_588_800, 1_798_651_234] {
            let formatted = format_iso8601_epoch(ts);
            assert_eq!(parse_iso8601_epoch(&formatted), Some(ts), "{formatted}");
        }
        let u1 = generate_atom_uuid();
        let u2 = generate_atom_uuid();
        assert_ne!(u1, u2);
        assert_eq!(u1.len(), 36);
        let b = u1.as_bytes();
        assert_eq!(b[8], b'-');
        assert_eq!(b[13], b'-');
        assert_eq!(b[18], b'-');
        assert_eq!(b[23], b'-');
        assert_eq!(b[14], b'4');
        assert!(matches!(b[19], b'8' | b'9' | b'a' | b'b'));
    }
}
