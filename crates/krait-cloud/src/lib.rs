// SPDX-License-Identifier: GPL-3.0-only

pub mod achievements;
pub mod http;
pub mod multiplayer;
pub mod notify;
pub mod nsal;
pub mod profile;
pub mod social;
pub mod spool;
pub mod sync;
pub mod wgs;
pub mod xbl_sign;
pub mod xbox_auth;

pub use achievements::{
    sync_achievements_with_backend, AchievementRecord, AchievementRule, AchievementState,
    AchievementStore, AchievementStoreData, AchievementSummary, AchievementSyncReport,
    UnlockOutcome, XboxAchievementsClient,
};
pub use http::{
    base64_encode, connect_tls, percent_encode_segment, send, HttpRequest, HttpResponse, TlsStream,
};
pub use multiplayer::{
    fetch_joinable_friend_handles, fetch_joinable_friend_handles_with_base, fetch_pending_invites,
    fetch_pending_invites_with_base, leave_mpsd_session_with_base, mpsd_base_url,
    parse_mpsd_handles_json, parse_smartmatch_ticket_json, probe_rta_endpoint_reachable,
    query_mpsd_handles, query_mpsd_handles_with_base, rta_ws_url, send_mpsd_invite_with_base,
    smartmatch_base_url, MpsdSessionRef, SmartMatchTicket, XboxActiveSession,
    XboxMultiplayerHandle, XboxMultiplayerInvite, DEFAULT_MPSD_URL, DEFAULT_RTA_WS_URL,
    DEFAULT_SMARTMATCH_URL,
};
pub use notify::{notify_achievement_unlocked, notify_achievements_summary, NotificationConfig};
pub use nsal::{NsalDocument, NsalEndpoint, NsalTable};
pub use profile::{
    derive_package_family_name, derive_publisher_id, download_gamerpic, fetch_title_metadata,
    fetch_xbox_profile, load_cached_title_metadata, load_saved_profile,
    parse_profile_settings_json, parse_titlehub_metadata_json, save_cached_title_metadata,
    save_profile, CachedTitleMetadata, XboxTitleMetadata, XboxUserProfile,
    DEFAULT_TITLE_METADATA_TTL_SECS,
};
pub use social::{
    fetch_xbox_friends, fetch_xbox_friends_with_base, fetch_xbox_presence,
    fetch_xbox_presence_batch, fetch_xbox_presence_batch_with_base, fetch_xbox_presence_with_base,
    fetch_xbox_social_summary, fetch_xbox_social_summary_with_base, parse_peoplehub_friends_json,
    parse_presence_batch_json, parse_presence_json, parse_social_summary_json, peoplehub_base_url,
    presence_base_url, social_base_url, XboxFriendEntry, XboxPresenceRecord, XboxPresenceTitle,
    XboxSocialSummary, DEFAULT_PEOPLEHUB_URL, DEFAULT_PRESENCE_URL, DEFAULT_SOCIAL_URL,
};
pub use spool::{append_spool_event, format_spool_line, parse_spool_line, SpoolEvent, SpoolReader};
pub use sync::{
    compute_sync_status, scan_local_saves, sync_saves, BlobMeta, CloudSaveBackend, ConflictPolicy,
    LocalDirBackend, RemoteSpec, SaveManifest, SyncConflict, SyncDirection, SyncReport, SyncState,
    SyncStatus, WebDavBackend, XboxConnectedStorageBackend, XboxTitleStorageClient,
};
pub use wgs::{
    decode_container_index, decode_containers_index, encode_container_index,
    encode_containers_index, export_krait_saves_to_wgs, format_guid_mixed_hex,
    import_wgs_to_krait_saves, read_wgs_directory, write_wgs_directory, WgsArchive, WgsBlob,
    WgsContainer, WgsTransferReport, WGS_CONTAINER_INDEX_VERSION, WGS_INDEX_VERSION_V13,
    WGS_INDEX_VERSION_V14,
};
pub use xbl_sign::{
    canonical_signing_buffer, current_filetime, unix_secs_to_filetime, XblRequestSigner,
    XBL_SIGNATURE_POLICY_VERSION,
};
pub use xbox_auth::XboxAuthContext;

use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn is_safe_path_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg != "."
        && seg != ".."
        && !seg.contains(['/', '\\', '\0'])
        && !seg.bytes().any(|b| b < 0x20 || b == 0x7F)
}

pub fn is_safe_rel_path(rel: &str) -> bool {
    if rel.is_empty()
        || rel.starts_with('/')
        || rel.starts_with('\\')
        || rel.contains('\0')
        || rel.chars().any(|c| c.is_control())
    {
        return false;
    }
    let normalized = rel.replace('\\', "/");
    if normalized.starts_with('/') || normalized.ends_with('/') {
        return false;
    }
    let mut saw_normal = false;
    for seg in normalized.split('/') {
        if seg.is_empty()
            || seg == "."
            || seg == ".."
            || matches!(
                seg,
                ".krait_sync_state.json" | ".krait_backups" | ".krait_conflicts"
            )
            || seg.contains(".krait_tmp.")
        {
            return false;
        }
        saw_normal = true;
    }
    saw_normal
}

pub fn normalize_rel_path(rel: &str) -> Option<String> {
    let norm = rel.replace('\\', "/");
    let trimmed = norm.trim_matches('/');
    if is_safe_rel_path(trimmed) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT_TMP_SEQ: AtomicU64 = AtomicU64::new(1);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let pid = std::process::id();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = NEXT_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!("{fname}.krait_tmp.{pid}.{stamp}.{seq}"));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    if let Err(err) = file
        .write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_data())
    {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    drop(file);
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

pub fn title_id_to_u32(title_id: &str) -> Option<u32> {
    let trimmed = title_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        return u32::from_str_radix(hex, 16).ok();
    }
    u32::from_str_radix(trimmed, 16)
        .ok()
        .or_else(|| trimmed.parse::<u32>().ok())
}

pub fn derive_scid(title_id: &str, explicit: Option<&str>) -> String {
    if let Some(s) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return s.to_owned();
    }
    let tid = title_id_to_u32(title_id).unwrap_or(0);
    format!("00000000-0000-0000-0000-0000{tid:08x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_relative_paths() {
        assert!(is_safe_rel_path("slot1/save.dat"));
        assert!(is_safe_rel_path("profile.json"));
        assert!(!is_safe_rel_path(""));
        assert!(!is_safe_rel_path("/etc/passwd"));
        assert!(!is_safe_rel_path("../escape"));
        assert!(!is_safe_rel_path("slot1/../escape"));
        assert!(!is_safe_rel_path("bad\0name"));
        assert!(!is_safe_rel_path("trailing/"));
        assert!(!is_safe_rel_path(".krait_sync_state.json"));
        assert!(!is_safe_rel_path(".krait_backups/pre_push_1/a"));
        assert!(!is_safe_rel_path(".krait_conflicts/a"));
        assert!(!is_safe_rel_path("a//b"));
        assert!(!is_safe_rel_path("a/./b"));
        assert!(is_safe_path_segment("12345678"));
        assert!(!is_safe_path_segment(".."));
        assert!(!is_safe_path_segment("."));
        assert!(!is_safe_path_segment("a/b"));
        assert!(!is_safe_path_segment(""));
    }

    #[test]
    fn parses_title_id_and_derives_scid() {
        assert_eq!(title_id_to_u32("12345678"), Some(0x1234_5678));
        assert_eq!(title_id_to_u32("0x12345678"), Some(0x1234_5678));
        assert_eq!(
            derive_scid("12345678", None),
            "00000000-0000-0000-0000-000012345678"
        );
        assert_eq!(
            derive_scid("12345678", Some("12345678-1234-1234-1234-1234567890ab")),
            "12345678-1234-1234-1234-1234567890ab"
        );
    }
}
