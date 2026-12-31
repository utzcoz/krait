// SPDX-License-Identifier: GPL-3.0-only

use crate::http::{percent_encode_segment, send, HttpRequest};
use crate::sync::CloudSaveBackend;
use crate::xbox_auth::XboxAuthContext;
use crate::{atomic_write, title_id_to_u32, unix_now_secs};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_XBL_ACHIEVEMENTS_URL: &str = "https://achievements.xboxlive.com";
const ACHIEVEMENTS_FILE: &str = "achievements.json";
const ACHIEVEMENTS_SYNC_REL: &str = ".krait_meta/achievements.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AchievementState {
    #[default]
    NotStarted,
    InProgress,
    Achieved,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AchievementRecord {
    pub id: String,
    #[serde(default)]
    pub title_id: String,
    #[serde(default)]
    pub scid: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub locked_description: String,
    #[serde(default)]
    pub gamerscore: u32,
    #[serde(default)]
    pub is_secret: bool,
    #[serde(default)]
    pub progress_percent: u32,
    #[serde(default)]
    pub state: AchievementState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlocked_at_epoch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub pending_cloud_sync: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_at_epoch: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementRule {
    pub event_name: String,
    pub achievement_id: String,
    #[serde(default = "default_target_count")]
    pub target_count: u32,
    #[serde(default)]
    pub progress_per_event: Option<u32>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub gamerscore: u32,
}

fn default_target_count() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementStoreData {
    pub schema_version: u32,
    pub title_id: String,
    pub scid: String,
    pub title_name: String,
    pub updated_at_epoch: u64,
    #[serde(default)]
    pub achievements: BTreeMap<String, AchievementRecord>,
    #[serde(default)]
    pub event_counters: BTreeMap<String, u32>,
    #[serde(default)]
    pub rules: Vec<AchievementRule>,
}

impl AchievementStoreData {
    pub fn empty(title_id: &str, scid: &str, title_name: &str) -> Self {
        Self {
            schema_version: 1,
            title_id: title_id.to_owned(),
            scid: scid.to_owned(),
            title_name: title_name.to_owned(),
            updated_at_epoch: 0,
            achievements: BTreeMap::new(),
            event_counters: BTreeMap::new(),
            rules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockOutcome {
    pub record: AchievementRecord,
    pub newly_unlocked: bool,
    pub progress_changed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementSummary {
    pub total_count: usize,
    pub unlocked_count: usize,
    pub earned_gamerscore: u32,
    pub total_gamerscore: u32,
    pub pending_sync_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementSyncReport {
    pub pulled_count: usize,
    pub pushed_count: usize,
    pub newly_unlocked: Vec<String>,
    pub errors: Vec<String>,
}

pub struct AchievementStore {
    dir: PathBuf,
    pub data: AchievementStoreData,
}

impl AchievementStore {
    pub fn load_or_create(
        dir: &Path,
        title_id: &str,
        scid: &str,
        title_name: &str,
    ) -> Result<Self, String> {
        fs::create_dir_all(dir)
            .map_err(|e| format!("failed to create achievements dir {}: {e}", dir.display()))?;
        let path = dir.join(ACHIEVEMENTS_FILE);
        let data = if path.is_file() {
            let text = fs::read_to_string(&path)
                .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
            if let Ok(mut parsed) = serde_json::from_str::<AchievementStoreData>(&text) {
                if parsed.title_id.is_empty() {
                    parsed.title_id = title_id.to_owned();
                }
                if parsed.scid.is_empty() {
                    parsed.scid = scid.to_owned();
                }
                if parsed.title_name.is_empty() && !title_name.is_empty() {
                    parsed.title_name = title_name.to_owned();
                }
                parsed
            } else if let Ok(legacy) = serde_json::from_str::<BTreeMap<String, String>>(&text) {
                migrate_legacy_map(legacy, title_id, scid, title_name)
            } else {
                AchievementStoreData::empty(title_id, scid, title_name)
            }
        } else {
            AchievementStoreData::empty(title_id, scid, title_name)
        };
        Ok(Self {
            dir: dir.to_path_buf(),
            data,
        })
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(ACHIEVEMENTS_FILE)
    }

    pub fn save(&mut self) -> Result<(), String> {
        self.data.updated_at_epoch = unix_now_secs();
        let json = serde_json::to_vec_pretty(&self.data)
            .map_err(|e| format!("failed to serialize achievements: {e}"))?;
        atomic_write(&self.path(), &json)
            .map_err(|e| format!("failed to write achievements file: {e}"))
    }

    pub fn upsert_metadata(&mut self, incoming: AchievementRecord) -> bool {
        let now = unix_now_secs();
        let entry = self
            .data
            .achievements
            .entry(incoming.id.clone())
            .or_insert_with(|| AchievementRecord {
                id: incoming.id.clone(),
                title_id: if incoming.title_id.is_empty() {
                    self.data.title_id.clone()
                } else {
                    incoming.title_id.clone()
                },
                scid: if incoming.scid.is_empty() {
                    self.data.scid.clone()
                } else {
                    incoming.scid.clone()
                },
                ..Default::default()
            });

        let was_unlocked = entry.state == AchievementState::Achieved;
        if !incoming.name.is_empty() {
            entry.name = incoming.name;
        }
        if !incoming.description.is_empty() {
            entry.description = incoming.description;
        }
        if !incoming.locked_description.is_empty() {
            entry.locked_description = incoming.locked_description;
        }
        if incoming.gamerscore > entry.gamerscore {
            entry.gamerscore = incoming.gamerscore;
        }
        entry.is_secret |= incoming.is_secret;
        if incoming.icon_url.is_some() {
            entry.icon_url = incoming.icon_url;
        }
        if incoming.progress_percent > entry.progress_percent {
            entry.progress_percent = incoming.progress_percent.min(100);
        }
        if incoming.state == AchievementState::Achieved || entry.progress_percent >= 100 {
            entry.progress_percent = 100;
            entry.state = AchievementState::Achieved;
            if entry.unlocked_at_epoch.is_none() {
                entry.unlocked_at_epoch = incoming.unlocked_at_epoch.or(Some(now));
            }
        } else if entry.progress_percent > 0 {
            entry.state = AchievementState::InProgress;
        }
        if incoming.synced_at_epoch.is_some() && !entry.pending_cloud_sync {
            entry.synced_at_epoch = incoming.synced_at_epoch;
        }
        !was_unlocked && entry.state == AchievementState::Achieved
    }

    pub fn update_progress(&mut self, id: &str, percent: u32) -> UnlockOutcome {
        let clamped = percent.min(100);
        let now = unix_now_secs();
        let entry = self
            .data
            .achievements
            .entry(id.to_owned())
            .or_insert_with(|| AchievementRecord {
                id: id.to_owned(),
                title_id: self.data.title_id.clone(),
                scid: self.data.scid.clone(),
                ..Default::default()
            });

        let was_unlocked = entry.state == AchievementState::Achieved;
        let old_pct = entry.progress_percent;
        let progress_changed = clamped > old_pct;
        if progress_changed {
            entry.progress_percent = clamped;
            entry.pending_cloud_sync = true;
        }
        if entry.progress_percent >= 100 {
            entry.state = AchievementState::Achieved;
            if entry.unlocked_at_epoch.is_none() {
                entry.unlocked_at_epoch = Some(now);
            }
        } else if entry.progress_percent > 0 {
            entry.state = AchievementState::InProgress;
        }
        let newly_unlocked = !was_unlocked && entry.state == AchievementState::Achieved;
        UnlockOutcome {
            record: entry.clone(),
            newly_unlocked,
            progress_changed,
        }
    }

    pub fn add_rule(&mut self, rule: AchievementRule) {
        self.data.rules.retain(|r| {
            !(r.event_name == rule.event_name && r.achievement_id == rule.achievement_id)
        });
        self.data.rules.push(rule);
    }

    pub fn record_game_event(&mut self, event_name: &str, increment: u32) -> Vec<UnlockOutcome> {
        let counter = self
            .data
            .event_counters
            .entry(event_name.to_owned())
            .or_insert(0);
        *counter = counter.saturating_add(increment);
        let current = *counter;

        let matched: Vec<AchievementRule> = self
            .data
            .rules
            .iter()
            .filter(|r| r.event_name.eq_ignore_ascii_case(event_name))
            .cloned()
            .collect();

        let mut outcomes = Vec::new();
        for rule in matched {
            if !rule.name.is_empty() || !rule.description.is_empty() || rule.gamerscore > 0 {
                self.upsert_metadata(AchievementRecord {
                    id: rule.achievement_id.clone(),
                    title_id: self.data.title_id.clone(),
                    scid: self.data.scid.clone(),
                    name: rule.name.clone(),
                    description: rule.description.clone(),
                    gamerscore: rule.gamerscore,
                    ..Default::default()
                });
            }
            let pct = if let Some(step) = rule.progress_per_event {
                current.saturating_mul(step).min(100)
            } else {
                let target = rule.target_count.max(1);
                ((u64::from(current) * 100) / u64::from(target)).min(100) as u32
            };
            let outcome = self.update_progress(&rule.achievement_id, pct);
            if outcome.progress_changed || outcome.newly_unlocked {
                outcomes.push(outcome);
            }
        }
        outcomes
    }

    pub fn summary(&self) -> AchievementSummary {
        let mut s = AchievementSummary {
            total_count: self.data.achievements.len(),
            ..Default::default()
        };
        for ach in self.data.achievements.values() {
            s.total_gamerscore = s.total_gamerscore.saturating_add(ach.gamerscore);
            if ach.state == AchievementState::Achieved {
                s.unlocked_count += 1;
                s.earned_gamerscore = s.earned_gamerscore.saturating_add(ach.gamerscore);
            }
            if ach.pending_cloud_sync {
                s.pending_sync_count += 1;
            }
        }
        s
    }

    pub fn list(&self, unlocked_only: bool) -> Vec<&AchievementRecord> {
        self.data
            .achievements
            .values()
            .filter(|a| !unlocked_only || a.state == AchievementState::Achieved)
            .collect()
    }

    pub fn reset(&mut self) -> Result<(), String> {
        self.data.achievements.clear();
        self.data.event_counters.clear();
        self.save()
    }
}

fn migrate_legacy_map(
    legacy: BTreeMap<String, String>,
    title_id: &str,
    scid: &str,
    title_name: &str,
) -> AchievementStoreData {
    let mut data = AchievementStoreData::empty(title_id, scid, title_name);
    for (id, val) in legacy {
        let (pct, state_str) = val.split_once('|').unwrap_or(("0", "NotStarted"));
        let progress_percent = pct.parse::<u32>().unwrap_or(0).min(100);
        let state = if state_str == "Achieved" || progress_percent >= 100 {
            AchievementState::Achieved
        } else if progress_percent > 0 {
            AchievementState::InProgress
        } else {
            AchievementState::NotStarted
        };
        data.achievements.insert(
            id.clone(),
            AchievementRecord {
                id,
                title_id: title_id.to_owned(),
                scid: scid.to_owned(),
                progress_percent,
                state,
                pending_cloud_sync: progress_percent > 0,
                ..Default::default()
            },
        );
    }
    data
}

pub struct XboxAchievementsClient {
    base_url: String,
    auth: XboxAuthContext,
}

impl XboxAchievementsClient {
    pub fn new(auth: XboxAuthContext, base_url_override: Option<String>) -> Self {
        let base_url = base_url_override
            .or_else(|| std::env::var("KRAIT_XBL_ACHIEVEMENTS_URL").ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_XBL_ACHIEVEMENTS_URL.to_owned())
            .trim_end_matches('/')
            .to_owned();
        Self { base_url, auth }
    }

    fn request(&self, method: &str, path: String) -> HttpRequest {
        HttpRequest::new(method, format!("{}{path}", self.base_url))
            .header("Authorization", self.auth.authorization.clone())
            .header("x-xbl-contract-version", "2")
            .header("Accept", "application/json")
    }

    pub fn fetch_title_achievements(
        &self,
        title_id: &str,
        scid: &str,
    ) -> Result<Vec<AchievementRecord>, String> {
        if !crate::is_safe_path_segment(&self.auth.xuid) {
            return Err(format!(
                "unsafe xuid for Xbox Achievements: {}",
                self.auth.xuid
            ));
        }
        if !crate::is_safe_path_segment(scid) {
            return Err(format!("unsafe scid for Xbox Achievements: {scid}"));
        }
        let tid_dec = title_id_to_u32(title_id).unwrap_or(0);
        let mut results = Vec::new();
        let mut token: Option<String> = None;
        let mut seen_tokens = std::collections::HashSet::<String>::new();

        for _page in 0..50 {
            let mut path = format!(
                "/users/xuid({})/achievements?titleId={tid_dec}&maxItems=100",
                percent_encode_segment(&self.auth.xuid)
            );
            if let Some(ref ct) = token {
                path.push_str(&format!(
                    "&continuationToken={}",
                    percent_encode_segment(ct)
                ));
            }
            let resp = send(&self.request("GET", path))?;
            if !(200..300).contains(&resp.status) {
                return Err(format!(
                    "Xbox Achievements GET returned HTTP {}",
                    resp.status
                ));
            }
            let val: serde_json::Value = serde_json::from_slice(&resp.body)
                .map_err(|e| format!("failed to parse Xbox Achievements response: {e}"))?;
            if let Some(items) = val.get("achievements").and_then(|v| v.as_array()) {
                for item in items {
                    if let Some(rec) = parse_xbl_achievement(item, title_id, scid) {
                        results.push(rec);
                    }
                }
            }
            let next = val
                .get("pagingInfo")
                .and_then(|p| p.get("continuationToken"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            match next {
                Some(nt)
                    if token.as_deref() != Some(nt.as_str()) && seen_tokens.insert(nt.clone()) =>
                {
                    token = Some(nt);
                }
                _ => break,
            }
        }
        Ok(results)
    }

    pub fn push_achievement_progress(
        &self,
        title_id: &str,
        scid: &str,
        achievement_id: &str,
        percent_complete: u32,
    ) -> Result<(), String> {
        if !crate::is_safe_path_segment(&self.auth.xuid) {
            return Err(format!(
                "unsafe xuid for Xbox Achievements: {}",
                self.auth.xuid
            ));
        }
        if !crate::is_safe_path_segment(scid) {
            return Err(format!("unsafe scid for Xbox Achievements: {scid}"));
        }
        let tid_dec = title_id_to_u32(title_id).unwrap_or(0);
        let path = format!(
            "/users/xuid({})/achievements/{}/update/{tid_dec}",
            percent_encode_segment(&self.auth.xuid),
            percent_encode_segment(scid)
        );
        let payload = serde_json::json!({
            "action": "progressUpdate",
            "serviceConfigId": scid,
            "titleId": tid_dec.to_string(),
            "userId": self.auth.xuid,
            "achievements": [{
                "id": achievement_id,
                "percentComplete": percent_complete.min(100)
            }]
        });
        let body = serde_json::to_vec(&payload)
            .map_err(|e| format!("failed to serialize achievement update: {e}"))?;
        let req = self
            .request("POST", path)
            .header("Content-Type", "application/json")
            .body(body);
        let resp = send(&req)?;
        if matches!(resp.status, 200 | 204 | 304) {
            Ok(())
        } else {
            Err(format!(
                "Xbox Achievements update for {achievement_id} returned HTTP {}",
                resp.status
            ))
        }
    }

    pub fn sync_store(
        &self,
        store: &mut AchievementStore,
    ) -> Result<AchievementSyncReport, String> {
        let title_id = store.data.title_id.clone();
        let scid = store.data.scid.clone();
        let mut report = AchievementSyncReport::default();

        let remote_items = self.fetch_title_achievements(&title_id, &scid)?;
        report.pulled_count = remote_items.len();
        for rec in remote_items {
            let id = rec.id.clone();
            if store.upsert_metadata(rec) {
                report.newly_unlocked.push(id);
            }
        }

        let pending: Vec<(String, u32)> = store
            .data
            .achievements
            .values()
            .filter(|a| a.pending_cloud_sync)
            .map(|a| (a.id.clone(), a.progress_percent))
            .collect();
        let now = unix_now_secs();
        for (id, pct) in pending {
            match self.push_achievement_progress(&title_id, &scid, &id, pct) {
                Ok(()) => {
                    if let Some(entry) = store.data.achievements.get_mut(&id) {
                        entry.pending_cloud_sync = false;
                        entry.synced_at_epoch = Some(now);
                    }
                    report.pushed_count += 1;
                }
                Err(e) => report.errors.push(e),
            }
        }

        store.save()?;
        Ok(report)
    }
}

fn parse_xbl_achievement(
    item: &serde_json::Value,
    title_id: &str,
    scid: &str,
) -> Option<AchievementRecord> {
    let id = item.get("id").and_then(|v| v.as_str())?.to_owned();
    let name = item
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let description = item
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let locked_description = item
        .get("lockedDescription")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let is_secret = item
        .get("isSecret")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let gamerscore = item
        .get("rewards")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter().find_map(|r| {
                let rtype = r.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if rtype.eq_ignore_ascii_case("Gamerscore") {
                    r.get("value").and_then(|v| {
                        v.as_u64()
                            .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
                    })
                } else {
                    None
                }
            })
        })
        .unwrap_or(0) as u32;

    let progress_state = item
        .get("progressState")
        .and_then(|v| v.as_str())
        .unwrap_or("NotStarted");
    let progression_pct = item
        .get("progression")
        .and_then(|p| p.get("requirements"))
        .and_then(|v| v.as_array())
        .and_then(|reqs| reqs.first())
        .and_then(|r| {
            let cur = r
                .get("current")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok());
            let tgt = r
                .get("target")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok());
            match (cur, tgt) {
                (Some(c), Some(t)) if t > 0.0 => Some(((c / t) * 100.0).clamp(0.0, 100.0) as u32),
                _ => None,
            }
        });

    let (state, progress_percent) = if progress_state.eq_ignore_ascii_case("Achieved") {
        (AchievementState::Achieved, 100)
    } else if progress_state.eq_ignore_ascii_case("InProgress") {
        (
            AchievementState::InProgress,
            progression_pct.unwrap_or(1).min(99),
        )
    } else {
        (
            AchievementState::NotStarted,
            progression_pct.unwrap_or(0).min(99),
        )
    };

    let icon_url = item
        .get("mediaAssets")
        .and_then(|v| v.as_array())
        .and_then(|assets| {
            assets
                .iter()
                .find(|a| a.get("type").and_then(|v| v.as_str()) == Some("Icon"))
                .or_else(|| assets.first())
        })
        .and_then(|a| a.get("url").and_then(|v| v.as_str()))
        .map(str::to_owned);

    Some(AchievementRecord {
        id,
        title_id: title_id.to_owned(),
        scid: scid.to_owned(),
        name,
        description,
        locked_description,
        gamerscore,
        is_secret,
        progress_percent,
        state,
        unlocked_at_epoch: None,
        icon_url,
        pending_cloud_sync: false,
        synced_at_epoch: Some(unix_now_secs()),
    })
}

fn is_missing_blob_error(err: &str) -> bool {
    err.contains("HTTP 404")
        || err.contains("No such file")
        || err.contains("not found")
        || err.contains("NotFound")
}

pub fn sync_achievements_with_backend(
    store: &mut AchievementStore,
    backend: &dyn CloudSaveBackend,
    title_id: &str,
    scid: &str,
) -> Result<AchievementSyncReport, String> {
    let mut report = AchievementSyncReport::default();
    match backend.download_blob(title_id, scid, ACHIEVEMENTS_SYNC_REL) {
        Ok(remote_bytes) => {
            if let Ok(remote_data) = serde_json::from_slice::<AchievementStoreData>(&remote_bytes) {
                report.pulled_count = remote_data.achievements.len();
                for rec in remote_data.achievements.into_values() {
                    let id = rec.id.clone();
                    if store.upsert_metadata(rec) {
                        report.newly_unlocked.push(id);
                    }
                }
                for (evt, cnt) in remote_data.event_counters {
                    let entry = store.data.event_counters.entry(evt).or_insert(0);
                    if cnt > *entry {
                        *entry = cnt;
                    }
                }
            }
        }
        Err(e) if is_missing_blob_error(&e) => {}
        Err(e) => return Err(e),
    }

    let now = unix_now_secs();
    let mut staged = store.data.clone();
    let mut pushed_count = 0usize;
    for entry in staged.achievements.values_mut() {
        if entry.pending_cloud_sync {
            entry.pending_cloud_sync = false;
            entry.synced_at_epoch = Some(now);
            pushed_count += 1;
        }
    }
    let payload = serde_json::to_vec_pretty(&staged)
        .map_err(|e| format!("failed to serialize synced achievements: {e}"))?;
    let uploaded = backend.upload_blob(title_id, scid, ACHIEVEMENTS_SYNC_REL, &payload)?;
    let mut manifest = backend
        .fetch_manifest(title_id, scid)?
        .unwrap_or_else(|| crate::sync::SaveManifest::empty(title_id, scid));
    manifest
        .blobs
        .insert(ACHIEVEMENTS_SYNC_REL.to_owned(), uploaded);
    manifest.updated_at_epoch = now;
    backend.commit_manifest(title_id, scid, &manifest)?;
    store.data = staged;
    report.pushed_count += pushed_count;
    store.save()?;
    Ok(report)
}
