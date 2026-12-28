// SPDX-License-Identifier: GPL-3.0-only

use crate::http::{base64_encode, percent_encode_segment, send, HttpRequest, HttpResponse};
use crate::xbox_auth::XboxAuthContext;
use crate::{atomic_write, is_safe_rel_path, normalize_rel_path, sha256_hex, unix_now_secs};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const DEFAULT_XBL_TITLESTORAGE_URL: &str = "https://titlestorage.xboxlive.com";
const SYNC_STATE_FILE: &str = ".krait_sync_state.json";
const CONFLICT_DIR: &str = ".krait_conflicts";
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
            "newest" | "latest" => Some(Self::Newest),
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
        let meta = entry
            .metadata()
            .map_err(|e| format!("metadata error for {}: {e}", path.display()))?;
        if meta.is_dir() {
            scan_dir_recursive(root, &path, out)?;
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
            let bytes =
                fs::read(&path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
            let mtime_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            out.insert(
                rel_str.clone(),
                BlobMeta {
                    rel_path: rel_str,
                    sha256: sha256_hex(&bytes),
                    size: bytes.len() as u64,
                    mtime_secs,
                    etag: None,
                },
            );
        }
    }
    Ok(())
}

pub fn scan_local_saves(save_dir: &Path) -> Result<BTreeMap<String, BlobMeta>, String> {
    let mut out = BTreeMap::new();
    if save_dir.is_dir() {
        scan_dir_recursive(save_dir, save_dir, &mut out)?;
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
    fn download_blob(&self, title_id: &str, scid: &str, rel_path: &str) -> Result<Vec<u8>, String>;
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
}

enum SyncAction {
    Unchanged,
    Upload,
    Download,
    DeleteLocal,
    DeleteRemote,
    Conflict,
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
            if r.sha256 == b.sha256 {
                SyncAction::DeleteRemote
            } else {
                SyncAction::Conflict
            }
        }
        (Some(b), Some(l), Some(r)) => {
            if l.sha256 == r.sha256 {
                SyncAction::Unchanged
            } else if l.sha256 == b.sha256 {
                SyncAction::Download
            } else if r.sha256 == b.sha256 {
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
    let local = scan_local_saves(save_dir)?;
    let remote = backend
        .fetch_manifest(title_id, scid)?
        .unwrap_or_else(|| SaveManifest::empty(title_id, scid));
    let baseline = SyncState::load(save_dir)
        .filter(|s| s.remote_id == remote_id)
        .map(|s| s.baseline)
        .unwrap_or_default();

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

fn write_local_blob(save_dir: &Path, rel_path: &str, data: &[u8]) -> Result<BlobMeta, String> {
    if !is_safe_rel_path(rel_path) {
        return Err(format!("unsafe relative save path: {rel_path}"));
    }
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
    let target = save_dir.join(rel_path);
    if target.is_file() {
        fs::remove_file(&target)
            .map_err(|e| format!("failed to remove local save {rel_path}: {e}"))?;
    }
    Ok(())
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
    backend.acquire_lock(title_id, scid)?;
    let result = sync_saves_locked(save_dir, title_id, scid, backend, direction, policy);
    let _ = backend.release_lock(title_id, scid);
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
    let local = scan_local_saves(save_dir)?;
    let mut remote_manifest = backend
        .fetch_manifest(title_id, scid)?
        .unwrap_or_else(|| SaveManifest::empty(title_id, scid));
    let baseline = SyncState::load(save_dir)
        .filter(|s| s.remote_id == remote_id)
        .map(|s| s.baseline)
        .unwrap_or_default();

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

    for rel in all_paths {
        let b = baseline.get(&rel);
        let l = local.get(&rel);
        let r = remote_manifest.blobs.get(&rel);
        let action = classify_entry(b, l, r);

        match action {
            SyncAction::Unchanged => {
                if let Some(meta) = l.or(r) {
                    new_baseline.insert(rel, meta.clone());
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
                let data = backend.download_blob(title_id, scid, &rel)?;
                let written = write_local_blob(save_dir, &rel, &data)?;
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
                    if let Some(meta) = r {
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
                            let backup = backup_local_file(save_dir, &rel, now)?;
                            let copy_rel = conflict_copy_rel_path(&rel, now);
                            let local_bytes = fs::read(save_dir.join(&rel))
                                .map_err(|e| format!("failed to read conflict copy {rel}: {e}"))?;
                            let copy_meta = write_local_blob(save_dir, &copy_rel, &local_bytes)?;
                            if direction != SyncDirection::PullOnly {
                                let up =
                                    backend.upload_blob(title_id, scid, &copy_rel, &local_bytes)?;
                                remote_manifest.blobs.insert(copy_rel.clone(), up.clone());
                                new_baseline.insert(copy_rel.clone(), up);
                                report.uploaded.push(copy_rel);
                                remote_dirty = true;
                            } else {
                                new_baseline.insert(copy_rel, copy_meta);
                            }
                            let remote_bytes = backend.download_blob(title_id, scid, &rel)?;
                            let written = write_local_blob(save_dir, &rel, &remote_bytes)?;
                            new_baseline.insert(rel.clone(), written);
                            report.downloaded.push(rel.clone());
                            report.conflicts.push(SyncConflict {
                                rel_path: rel,
                                resolution: "keep_both".to_owned(),
                                backup_path: backup,
                            });
                        } else if pick_local {
                            let data = fs::read(save_dir.join(&rel))
                                .map_err(|e| format!("failed to read local conflict {rel}: {e}"))?;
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
                        } else {
                            let backup = backup_local_file(save_dir, &rel, now)?;
                            let remote_bytes = backend.download_blob(title_id, scid, &rel)?;
                            let written = write_local_blob(save_dir, &rel, &remote_bytes)?;
                            new_baseline.insert(rel.clone(), written);
                            report.downloaded.push(rel.clone());
                            report.conflicts.push(SyncConflict {
                                rel_path: rel,
                                resolution: "keep_remote".to_owned(),
                                backup_path: backup,
                            });
                        }
                    }
                    (Some(_), None) => {
                        let keep_local = !matches!(effective_policy, ConflictPolicy::KeepRemote);
                        if keep_local && direction != SyncDirection::PullOnly {
                            let data = fs::read(save_dir.join(&rel))
                                .map_err(|e| format!("failed to read local conflict {rel}: {e}"))?;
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
                    (None, Some(_)) => {
                        let keep_remote = !matches!(effective_policy, ConflictPolicy::KeepLocal);
                        if keep_remote && direction != SyncDirection::PushOnly {
                            let remote_bytes = backend.download_blob(title_id, scid, &rel)?;
                            let written = write_local_blob(save_dir, &rel, &remote_bytes)?;
                            new_baseline.insert(rel.clone(), written);
                            report.downloaded.push(rel.clone());
                            report.conflicts.push(SyncConflict {
                                rel_path: rel,
                                resolution: "keep_remote".to_owned(),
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
        backend.commit_manifest(title_id, scid, &remote_manifest)?;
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

    fn title_dir(&self, title_id: &str) -> PathBuf {
        self.root.join(title_id)
    }

    fn manifest_path(&self, title_id: &str) -> PathBuf {
        self.title_dir(title_id).join(MANIFEST_FILE)
    }

    fn blob_path(&self, title_id: &str, rel_path: &str) -> Result<PathBuf, String> {
        let norm = normalize_rel_path(rel_path)
            .ok_or_else(|| format!("unsafe relative save path: {rel_path}"))?;
        Ok(self.title_dir(title_id).join("blobs").join(norm))
    }
}

impl CloudSaveBackend for LocalDirBackend {
    fn remote_id(&self) -> String {
        format!("local:{}", self.root.display())
    }

    fn fetch_manifest(&self, title_id: &str, _scid: &str) -> Result<Option<SaveManifest>, String> {
        let path = self.manifest_path(title_id);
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
        atomic_write(&self.manifest_path(title_id), &json)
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

    fn manifest_url(&self, title_id: &str) -> String {
        format!(
            "{}/{}/{}",
            self.base_url,
            percent_encode_segment(title_id),
            MANIFEST_FILE
        )
    }

    fn blob_url(&self, title_id: &str, rel_path: &str) -> Result<String, String> {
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
        let url = self.manifest_url(title_id);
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

    fn upload_blob(
        &self,
        title_id: &str,
        _scid: &str,
        rel_path: &str,
        data: &[u8],
    ) -> Result<BlobMeta, String> {
        self.ensure_parent_collections(title_id, rel_path)?;
        let url = self.blob_url(title_id, rel_path)?;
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
        let title_url = format!("{}/{}", self.base_url, percent_encode_segment(title_id));
        self.ensure_collection(&title_url)?;
        let json = serde_json::to_vec_pretty(manifest)
            .map_err(|e| format!("failed to serialize WebDAV manifest: {e}"))?;
        let url = self.manifest_url(title_id);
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

pub struct XboxConnectedStorageBackend {
    base_url: String,
    auth: XboxAuthContext,
}

impl XboxConnectedStorageBackend {
    pub fn new(auth: XboxAuthContext, base_url_override: Option<String>) -> Self {
        let base_url = base_url_override
            .or_else(|| std::env::var("KRAIT_XBL_TITLESTORAGE_URL").ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_XBL_TITLESTORAGE_URL.to_owned())
            .trim_end_matches('/')
            .to_owned();
        Self { base_url, auth }
    }

    fn request(&self, method: &str, path: String) -> HttpRequest {
        HttpRequest::new(method, format!("{}{path}", self.base_url))
            .header("Authorization", self.auth.authorization.clone())
            .header("x-xbl-contract-version", "107")
            .header("Accept", "application/json")
    }

    fn root_path(&self, scid: &str) -> String {
        format!(
            "/connectedstorage/users/xuid({})/scids/{}",
            percent_encode_segment(&self.auth.xuid),
            percent_encode_segment(scid)
        )
    }

    fn split_container_blob(rel_path: &str) -> Result<(String, String), String> {
        let norm = normalize_rel_path(rel_path)
            .ok_or_else(|| format!("unsafe relative save path: {rel_path}"))?;
        if let Some((container, blob)) = norm.split_once('/') {
            Ok((container.to_owned(), blob.to_owned()))
        } else {
            Ok(("default".to_owned(), norm))
        }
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
}

impl CloudSaveBackend for XboxConnectedStorageBackend {
    fn remote_id(&self) -> String {
        format!("xbox:{}:{}", self.auth.xuid, self.auth.scid)
    }

    fn acquire_lock(&self, _title_id: &str, scid: &str) -> Result<(), String> {
        let resp = send(&self.request("POST", format!("{}/lock", self.root_path(scid))))?;
        if matches!(resp.status, 200 | 201 | 204 | 404 | 405) {
            Ok(())
        } else {
            Self::check_status(&resp, "lock")
        }
    }

    fn release_lock(&self, _title_id: &str, scid: &str) -> Result<(), String> {
        let resp = send(&self.request("DELETE", format!("{}/lock", self.root_path(scid))))?;
        if matches!(resp.status, 200 | 204 | 404 | 405) {
            Ok(())
        } else {
            Self::check_status(&resp, "unlock")
        }
    }

    fn fetch_manifest(&self, title_id: &str, scid: &str) -> Result<Option<SaveManifest>, String> {
        let list_path = format!("{}?maxItems=100", self.root_path(scid));
        let resp = send(&self.request("GET", list_path))?;
        if resp.status == 404 {
            return Ok(None);
        }
        Self::check_status(&resp, "list containers")?;
        let val: serde_json::Value = serde_json::from_slice(&resp.body)
            .map_err(|e| format!("failed to parse Xbox Connected Storage container list: {e}"))?;

        let mut manifest = SaveManifest::empty(title_id, scid);
        let containers = val
            .get("blobs")
            .or_else(|| val.get("containers"))
            .and_then(|v| v.as_array());
        if let Some(items) = containers {
            for item in items {
                let Some(cname) = item.get("name").and_then(|v| v.as_str()) else {
                    continue;
                };
                if cname.is_empty() || cname.contains("..") {
                    continue;
                }
                let cpath = format!("{}/{}", self.root_path(scid), percent_encode_segment(cname));
                let cresp = send(&self.request("GET", cpath))?;
                if cresp.status == 404 {
                    continue;
                }
                if !(200..300).contains(&cresp.status) {
                    return Err(format!(
                        "Xbox Connected Storage list blobs for {cname} returned HTTP {}",
                        cresp.status
                    ));
                }
                let cval: serde_json::Value = serde_json::from_slice(&cresp.body).map_err(|e| {
                    format!("failed to parse Connected Storage blobs for {cname}: {e}")
                })?;
                if let Some(blobs) = cval.get("blobs").and_then(|v| v.as_array()) {
                    for blob in blobs {
                        let Some(bname) = blob.get("name").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        let rel = format!("{cname}/{bname}");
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
                                mtime_secs: unix_now_secs(),
                                etag,
                            },
                        );
                    }
                }
            }
        }
        Ok(Some(manifest))
    }

    fn download_blob(
        &self,
        _title_id: &str,
        scid: &str,
        rel_path: &str,
    ) -> Result<Vec<u8>, String> {
        let (container, blob) = Self::split_container_blob(rel_path)?;
        let path = format!(
            "{}/{}/{}",
            self.root_path(scid),
            percent_encode_segment(&container),
            blob.split('/')
                .map(percent_encode_segment)
                .collect::<Vec<_>>()
                .join("/")
        );
        let resp = send(&self.request("GET", path))?;
        Self::check_status(&resp, "download blob")?;
        Ok(resp.body)
    }

    fn upload_blob(
        &self,
        _title_id: &str,
        scid: &str,
        rel_path: &str,
        data: &[u8],
    ) -> Result<BlobMeta, String> {
        let (container, blob) = Self::split_container_blob(rel_path)?;
        let path = format!(
            "{}/{}/{}",
            self.root_path(scid),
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
        let (container, blob) = Self::split_container_blob(rel_path)?;
        let path = format!(
            "{}/{}/{}",
            self.root_path(scid),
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
        _scid: &str,
        _manifest: &SaveManifest,
    ) -> Result<(), String> {
        Ok(())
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
