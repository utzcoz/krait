// SPDX-License-Identifier: GPL-3.0-only

use crate::atomic_write;
use crate::http::{send, HttpRequest};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const MAX_GAMERPIC_BYTES: usize = 2 * 1024 * 1024;
const PROFILE_FILENAME: &str = "profile.json";
const TITLE_METADATA_CACHE_FILE: &str = "title_metadata.json";
pub const DEFAULT_TITLE_METADATA_TTL_SECS: u64 = 7 * 86_400;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct XboxUserProfile {
    pub xuid: u64,
    pub gamertag: String,
    pub modern_gamertag: String,
    pub modern_gamertag_suffix: String,
    pub unique_modern_gamertag: String,
    pub display_name: String,
    pub gamerpic_url: String,
    pub locale: String,
}

impl XboxUserProfile {
    pub fn normalize(&mut self) {
        if self.modern_gamertag.is_empty() {
            self.modern_gamertag = self.gamertag.clone();
        }
        if self.unique_modern_gamertag.is_empty() {
            if !self.modern_gamertag.is_empty() && !self.modern_gamertag_suffix.is_empty() {
                self.unique_modern_gamertag =
                    format!("{}#{}", self.modern_gamertag, self.modern_gamertag_suffix);
            } else {
                self.unique_modern_gamertag = self.gamertag.clone();
            }
        }
        if self.locale.trim().is_empty() {
            self.locale = "en-US".to_owned();
        }
    }
}

pub fn parse_profile_settings_json(xuid: u64, json: &str) -> Result<XboxUserProfile, String> {
    let val: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| format!("failed to parse Xbox profile settings JSON: {e}"))?;
    let user = val
        .get("profileUsers")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .ok_or_else(|| "Xbox profile response missing profileUsers[0]".to_owned())?;
    let resolved_xuid = user
        .get("id")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&id| id != 0)
        .unwrap_or(xuid);

    let mut profile = XboxUserProfile {
        xuid: resolved_xuid,
        locale: "en-US".to_owned(),
        ..Default::default()
    };

    if let Some(settings) = user.get("settings").and_then(|v| v.as_array()) {
        for item in settings {
            let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let value = item
                .get("value")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_owned();
            match id {
                "Gamertag" => profile.gamertag = value,
                "ModernGamertag" => profile.modern_gamertag = value,
                "ModernGamertagSuffix" => profile.modern_gamertag_suffix = value,
                "UniqueModernGamertag" => profile.unique_modern_gamertag = value,
                "GameDisplayName" => profile.display_name = value,
                "GameDisplayPicRaw" => profile.gamerpic_url = value,
                _ => {}
            }
        }
    }
    profile.normalize();
    Ok(profile)
}

pub fn fetch_xbox_profile(xuid: u64, authorization: &str) -> Result<XboxUserProfile, String> {
    if xuid == 0 || authorization.trim().is_empty() {
        return Err("missing xuid or authorization for Xbox profile lookup".to_owned());
    }
    let url = format!(
        "https://profile.xboxlive.com/users/xuid({xuid})/profile/settings?settings=GameDisplayPicRaw,Gamertag,ModernGamertag,ModernGamertagSuffix,UniqueModernGamertag,GameDisplayName"
    );
    let req = HttpRequest::new("GET", url)
        .header("Authorization", authorization)
        .header("x-xbl-contract-version", "3")
        .header("Accept", "application/json");
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("Xbox profile lookup returned HTTP {}", resp.status));
    }
    let text = std::str::from_utf8(&resp.body)
        .map_err(|e| format!("Xbox profile response was not UTF-8: {e}"))?;
    parse_profile_settings_json(xuid, text)
}

fn is_valid_image_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
        || bytes.starts_with(b"GIF8")
}

pub fn download_gamerpic(url: &str, dest_path: &Path) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err("gamerpic URL must use https://".to_owned());
    }
    let req = HttpRequest::new("GET", trimmed)
        .header("Accept", "image/png, image/*")
        .max_response_bytes(MAX_GAMERPIC_BYTES);
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("gamerpic download returned HTTP {}", resp.status));
    }
    if resp.body.is_empty() || resp.body.len() > MAX_GAMERPIC_BYTES {
        return Err(format!(
            "gamerpic size {} bytes is outside valid bounds",
            resp.body.len()
        ));
    }
    if !is_valid_image_magic(&resp.body) {
        return Err("gamerpic response is not a supported image format".to_owned());
    }
    atomic_write(dest_path, &resp.body).map_err(|e| format!("failed to save gamerpic: {e}"))
}

pub fn load_saved_profile(profile_dir: &Path) -> Option<XboxUserProfile> {
    let raw = fs::read_to_string(profile_dir.join(PROFILE_FILENAME)).ok()?;
    let mut profile: XboxUserProfile = serde_json::from_str(&raw).ok()?;
    profile.normalize();
    Some(profile)
}

pub fn save_profile(profile_dir: &Path, profile: &XboxUserProfile) -> Result<(), String> {
    let mut normalized = profile.clone();
    normalized.normalize();
    let json = serde_json::to_vec_pretty(&normalized)
        .map_err(|e| format!("failed to serialize Xbox profile: {e}"))?;
    atomic_write(&profile_dir.join(PROFILE_FILENAME), &json)
        .map_err(|e| format!("failed to write profile.json: {e}"))
}

pub fn derive_publisher_id(publisher: &str) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let mut utf16le = Vec::with_capacity(publisher.len() * 2);
    for unit in publisher.encode_utf16() {
        utf16le.extend_from_slice(&unit.to_le_bytes());
    }
    let digest = Sha256::digest(&utf16le);
    let mut head = [0u8; 8];
    head.copy_from_slice(&digest[..8]);
    let val = u128::from(u64::from_be_bytes(head)) << 1;
    let mut out = String::with_capacity(13);
    for i in (0..13).rev() {
        let idx = ((val >> (i * 5)) & 31) as usize;
        out.push(ALPHABET[idx] as char);
    }
    out
}

pub fn derive_package_family_name(identity_name: &str, publisher: &str) -> Option<String> {
    let name = identity_name.trim();
    let pub_str = publisher.trim();
    if name.is_empty() || pub_str.is_empty() {
        return None;
    }
    Some(format!("{name}_{}", derive_publisher_id(pub_str)))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XboxTitleMetadata {
    pub title_id: u32,
    pub scid: String,
    pub pfn: String,
}

pub fn parse_titlehub_metadata_json(title_id: u32, json: &str) -> Option<XboxTitleMetadata> {
    if title_id == 0 {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(json).ok()?;
    let titles = val.get("titles")?.as_array()?;
    for item in titles {
        let Some(raw_tid) = item.get("titleId").and_then(|v| {
            v.as_str()
                .map(str::to_owned)
                .or_else(|| v.as_u64().map(|n| n.to_string()))
        }) else {
            continue;
        };
        let parsed_tid = raw_tid
            .trim()
            .parse::<u32>()
            .ok()
            .or_else(|| crate::title_id_to_u32(&raw_tid));
        if parsed_tid == Some(title_id) {
            let scid = item
                .get("serviceConfigId")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_owned();
            let pfn = item
                .get("pfn")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_owned();
            return Some(XboxTitleMetadata {
                title_id,
                scid,
                pfn,
            });
        }
    }
    None
}

pub fn fetch_title_metadata(
    xuid: u64,
    title_id: u32,
    authorization: &str,
) -> Result<Option<XboxTitleMetadata>, String> {
    if xuid == 0 || title_id == 0 || authorization.trim().is_empty() {
        return Ok(None);
    }
    let url = format!(
        "https://titlehub.xboxlive.com/users/xuid({xuid})/titles/titlehistory/decoration/scid,detail"
    );
    let req = HttpRequest::new("GET", url)
        .header("Authorization", authorization)
        .header("x-xbl-contract-version", "2")
        .header("Accept-Language", "en-US")
        .header("Accept", "application/json");
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("TitleHub lookup returned HTTP {}", resp.status));
    }
    let text = std::str::from_utf8(&resp.body)
        .map_err(|e| format!("TitleHub response was not UTF-8: {e}"))?;
    Ok(parse_titlehub_metadata_json(title_id, text))
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CachedTitleMetadata {
    pub scid: String,
    pub pfn: String,
    pub cached_at_epoch: u64,
}

pub fn load_cached_title_metadata(
    cache_dir: &Path,
    title_id: &str,
    now_epoch: u64,
    ttl_secs: u64,
) -> Option<XboxTitleMetadata> {
    let key = title_id.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    let raw = fs::read_to_string(cache_dir.join(TITLE_METADATA_CACHE_FILE)).ok()?;
    let map: BTreeMap<String, CachedTitleMetadata> = serde_json::from_str(&raw).ok()?;
    let entry = map.get(&key)?;
    if now_epoch.saturating_sub(entry.cached_at_epoch) > ttl_secs {
        return None;
    }
    if entry.scid.is_empty() && entry.pfn.is_empty() {
        return None;
    }
    Some(XboxTitleMetadata {
        title_id: crate::title_id_to_u32(title_id).unwrap_or(0),
        scid: entry.scid.clone(),
        pfn: entry.pfn.clone(),
    })
}

pub fn save_cached_title_metadata(
    cache_dir: &Path,
    title_id: &str,
    meta: &XboxTitleMetadata,
    now_epoch: u64,
) -> Result<(), String> {
    let key = title_id.trim().to_ascii_lowercase();
    if key.is_empty() {
        return Ok(());
    }
    let cache_path = cache_dir.join(TITLE_METADATA_CACHE_FILE);
    let mut map: BTreeMap<String, CachedTitleMetadata> = fs::read_to_string(&cache_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    map.insert(
        key,
        CachedTitleMetadata {
            scid: meta.scid.clone(),
            pfn: meta.pfn.clone(),
            cached_at_epoch: now_epoch,
        },
    );
    let json = serde_json::to_vec_pretty(&map)
        .map_err(|e| format!("failed to serialize title metadata cache: {e}"))?;
    atomic_write(&cache_path, &json)
        .map_err(|e| format!("failed to write title metadata cache: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_profile_settings_and_composes_fallbacks() {
        let raw = r#"{
            "profileUsers": [{
                "id": "2533276054864201",
                "settings": [
                    {"id": "Gamertag", "value": "SamplePlayer"},
                    {"id": "ModernGamertag", "value": "Sample"},
                    {"id": "ModernGamertagSuffix", "value": "1234"},
                    {"id": "UniqueModernGamertag", "value": ""},
                    {"id": "GameDisplayName", "value": "Sample Player"},
                    {"id": "GameDisplayPicRaw", "value": "https://images.example.org/pic.png"}
                ]
            }]
        }"#;
        let prof = parse_profile_settings_json(0, raw).unwrap();
        assert_eq!(prof.xuid, 2533276054864201);
        assert_eq!(prof.gamertag, "SamplePlayer");
        assert_eq!(prof.modern_gamertag, "Sample");
        assert_eq!(prof.modern_gamertag_suffix, "1234");
        assert_eq!(prof.unique_modern_gamertag, "Sample#1234");
        assert_eq!(prof.display_name, "Sample Player");
        assert_eq!(prof.gamerpic_url, "https://images.example.org/pic.png");
        assert_eq!(prof.locale, "en-US");
    }

    #[test]
    fn loads_legacy_profile_json_and_roundtrips() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("krait_profile_test_{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("profile.json"),
            r#"{"gamertag":"LegacyTag","xuid":42,"locale":"ja-JP"}"#,
        )
        .unwrap();

        let legacy = load_saved_profile(&dir).unwrap();
        assert_eq!(legacy.gamertag, "LegacyTag");
        assert_eq!(legacy.modern_gamertag, "LegacyTag");
        assert_eq!(legacy.unique_modern_gamertag, "LegacyTag");
        assert_eq!(legacy.xuid, 42);
        assert_eq!(legacy.locale, "ja-JP");
        assert!(legacy.gamerpic_url.is_empty());

        let updated = XboxUserProfile {
            gamerpic_url: "https://images.example.org/avatar.png".to_owned(),
            modern_gamertag: "LegacyModern".to_owned(),
            ..legacy
        };
        save_profile(&dir, &updated).unwrap();
        let reloaded = load_saved_profile(&dir).unwrap();
        assert_eq!(reloaded.modern_gamertag, "LegacyModern");
        assert_eq!(
            reloaded.gamerpic_url,
            "https://images.example.org/avatar.png"
        );
        assert_eq!(reloaded.locale, "ja-JP");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_non_https_gamerpic_url() {
        let err = download_gamerpic("http://images.example.org/pic.png", Path::new("/tmp/x"))
            .unwrap_err();
        assert!(err.contains("https://"));
    }

    #[test]
    fn derives_pfn_and_parses_titlehub_metadata() {
        let pub_id = derive_publisher_id("CN=00000000-0000-0000-0000-000000000001");
        assert_eq!(pub_id.len(), 13);
        assert!(pub_id
            .bytes()
            .all(|b| b"0123456789abcdefghjkmnpqrstvwxyz".contains(&b)));
        assert_eq!(
            pub_id,
            derive_publisher_id("CN=00000000-0000-0000-0000-000000000001")
        );

        let pfn = derive_package_family_name(
            "SamplePublisher.SampleTitle",
            "CN=00000000-0000-0000-0000-000000000001",
        )
        .unwrap();
        assert_eq!(pfn, format!("SamplePublisher.SampleTitle_{pub_id}"));
        assert_eq!(derive_package_family_name("", "CN=1234"), None);

        let json = r#"{
            "titles": [
                {"titleId": "305419896", "serviceConfigId": "00000000-0000-0000-0000-000012345678", "pfn": "SamplePublisher.SampleTitle_abc123def4567"},
                {"titleId": "999999999", "serviceConfigId": "00000000-0000-0000-0000-000099999999", "pfn": "Other.Title_xyz"}
            ]
        }"#;
        let meta = parse_titlehub_metadata_json(0x1234_5678, json).unwrap();
        assert_eq!(meta.title_id, 0x1234_5678);
        assert_eq!(meta.scid, "00000000-0000-0000-0000-000012345678");
        assert_eq!(meta.pfn, "SamplePublisher.SampleTitle_abc123def4567");
        assert!(parse_titlehub_metadata_json(0xDEAD_BEEF, json).is_none());
    }

    #[test]
    fn caches_and_expires_titlehub_metadata() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("krait_title_meta_cache_{stamp}"));
        let meta = XboxTitleMetadata {
            title_id: 0x1234_5678,
            scid: "00000000-0000-0000-0000-000012345678".to_owned(),
            pfn: "SamplePublisher.SampleTitle_abc123def4567".to_owned(),
        };
        save_cached_title_metadata(&dir, "12345678", &meta, 1_000).unwrap();

        let hit = load_cached_title_metadata(&dir, "12345678", 1_500, 600).unwrap();
        assert_eq!(hit, meta);
        let hit_upper = load_cached_title_metadata(&dir, "1234ABCD", 1_500, 600);
        assert!(hit_upper.is_none());

        save_cached_title_metadata(&dir, "00AA11BB", &meta, 1_000).unwrap();
        let hit_case = load_cached_title_metadata(&dir, "00aa11bb", 1_200, 600).unwrap();
        assert_eq!(hit_case.scid, meta.scid);
        assert_eq!(hit_case.pfn, meta.pfn);

        let expired = load_cached_title_metadata(&dir, "12345678", 1_601, 600);
        assert!(expired.is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
