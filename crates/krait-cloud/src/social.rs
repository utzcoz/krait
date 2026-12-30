// SPDX-License-Identifier: GPL-3.0-only

use crate::http::{send, HttpRequest};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_SOCIAL_URL: &str = "https://social.xboxlive.com";
pub const DEFAULT_PEOPLEHUB_URL: &str = "https://peoplehub.xboxlive.com";
pub const DEFAULT_PRESENCE_URL: &str = "https://userpresence.xboxlive.com";

pub fn social_base_url() -> String {
    env_base_url("KRAIT_XBL_SOCIAL_URL", DEFAULT_SOCIAL_URL)
}

pub fn peoplehub_base_url() -> String {
    env_base_url("KRAIT_XBL_PEOPLEHUB_URL", DEFAULT_PEOPLEHUB_URL)
}

pub fn presence_base_url() -> String {
    env_base_url("KRAIT_XBL_PRESENCE_URL", DEFAULT_PRESENCE_URL)
}

fn env_base_url(var: &str, default_url: &str) -> String {
    std::env::var(var)
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_url.to_owned())
}

fn parse_u64_field(v: Option<&Value>) -> Option<u64> {
    let val = v?;
    val.as_u64()
        .or_else(|| val.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}

fn parse_u32_field(v: Option<&Value>) -> u32 {
    parse_u64_field(v)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
}

fn parse_string_field(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn parse_opt_string_field(v: Option<&Value>) -> Option<String> {
    let s = parse_string_field(v);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct XboxSocialSummary {
    pub xuid: u64,
    pub following_count: u32,
    pub follower_count: u32,
    pub is_caller_following: bool,
    pub is_target_following: bool,
    pub is_favorite: bool,
    pub legacy_friend_status: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct XboxFriendEntry {
    pub xuid: u64,
    pub gamertag: String,
    pub modern_gamertag: String,
    pub modern_gamertag_suffix: String,
    pub unique_modern_gamertag: String,
    pub display_name: String,
    pub gamerpic_url: String,
    pub is_favorite: bool,
    pub is_following_caller: bool,
    pub is_followed_by_caller: bool,
    pub presence_state: String,
    pub presence_text: String,
}

impl XboxFriendEntry {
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
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct XboxPresenceTitle {
    pub title_id: String,
    pub title_name: String,
    pub state: String,
    pub placement: String,
    pub device_type: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct XboxPresenceRecord {
    pub xuid: u64,
    pub state: String,
    pub cloaked: bool,
    pub last_seen_title_id: Option<String>,
    pub last_seen_title_name: Option<String>,
    pub last_seen_device: Option<String>,
    pub last_seen_timestamp: Option<String>,
    pub active_titles: Vec<XboxPresenceTitle>,
}

impl XboxPresenceRecord {
    pub fn user_state_code(&self) -> u32 {
        match self.state.trim().to_ascii_lowercase().as_str() {
            "online" => 1,
            "away" => 2,
            "offline" => 3,
            _ => 0,
        }
    }
}

pub fn parse_social_summary_json(xuid: u64, json: &str) -> Result<XboxSocialSummary, String> {
    let val: Value = serde_json::from_str(json)
        .map_err(|e| format!("failed to parse Xbox social summary JSON: {e}"))?;
    Ok(XboxSocialSummary {
        xuid,
        following_count: parse_u32_field(val.get("targetFollowingCount")),
        follower_count: parse_u32_field(val.get("targetFollowerCount")),
        is_caller_following: val
            .get("isCallerFollowingTarget")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        is_target_following: val
            .get("isTargetFollowingCaller")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        is_favorite: val
            .get("hasCallerMarkedTargetAsFavorite")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        legacy_friend_status: parse_string_field(val.get("legacyFriendStatus")),
    })
}

pub fn parse_peoplehub_friends_json(json: &str) -> Result<Vec<XboxFriendEntry>, String> {
    let val: Value = serde_json::from_str(json)
        .map_err(|e| format!("failed to parse Xbox PeopleHub JSON: {e}"))?;
    let Some(people) = val.get("people").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(people.len());
    for item in people {
        let mut entry = XboxFriendEntry {
            xuid: parse_u64_field(item.get("xuid")).unwrap_or(0),
            gamertag: parse_string_field(item.get("gamertag")),
            modern_gamertag: parse_string_field(item.get("modernGamertag")),
            modern_gamertag_suffix: parse_string_field(item.get("modernGamertagSuffix")),
            unique_modern_gamertag: parse_string_field(item.get("uniqueModernGamertag")),
            display_name: parse_string_field(item.get("displayName")),
            gamerpic_url: parse_string_field(item.get("displayPicRaw")),
            is_favorite: item
                .get("isFavorite")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            is_following_caller: item
                .get("isFollowingCaller")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            is_followed_by_caller: item
                .get("isFollowedByCaller")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            presence_state: parse_string_field(item.get("presenceState")),
            presence_text: parse_string_field(item.get("presenceText")),
        };
        entry.normalize();
        out.push(entry);
    }
    Ok(out)
}

fn parse_presence_value(fallback_xuid: u64, val: &Value) -> XboxPresenceRecord {
    let xuid = parse_u64_field(val.get("xuid"))
        .filter(|&id| id != 0)
        .unwrap_or(fallback_xuid);
    let state = parse_string_field(val.get("state"));
    let cloaked = val.get("cloaked").and_then(Value::as_bool).unwrap_or(false);

    let last_seen = val.get("lastSeen");
    let last_seen_device = last_seen.and_then(|ls| parse_opt_string_field(ls.get("deviceType")));
    let last_seen_title_id = last_seen.and_then(|ls| parse_opt_string_field(ls.get("titleId")));
    let last_seen_title_name = last_seen.and_then(|ls| parse_opt_string_field(ls.get("titleName")));
    let last_seen_timestamp = last_seen.and_then(|ls| parse_opt_string_field(ls.get("timestamp")));

    let mut active_titles = Vec::new();
    if let Some(devices) = val.get("devices").and_then(Value::as_array) {
        for dev in devices {
            let device_type = parse_string_field(dev.get("type"));
            if let Some(titles) = dev.get("titles").and_then(Value::as_array) {
                for t in titles {
                    active_titles.push(XboxPresenceTitle {
                        title_id: parse_string_field(t.get("id")),
                        title_name: parse_string_field(t.get("name")),
                        state: parse_string_field(t.get("state")),
                        placement: parse_string_field(t.get("placement")),
                        device_type: device_type.clone(),
                    });
                }
            }
        }
    }

    XboxPresenceRecord {
        xuid,
        state,
        cloaked,
        last_seen_title_id,
        last_seen_title_name,
        last_seen_device,
        last_seen_timestamp,
        active_titles,
    }
}

pub fn parse_presence_json(fallback_xuid: u64, json: &str) -> Result<XboxPresenceRecord, String> {
    let val: Value = serde_json::from_str(json)
        .map_err(|e| format!("failed to parse Xbox presence JSON: {e}"))?;
    Ok(parse_presence_value(fallback_xuid, &val))
}

pub fn parse_presence_batch_json(json: &str) -> Result<Vec<XboxPresenceRecord>, String> {
    let val: Value = serde_json::from_str(json)
        .map_err(|e| format!("failed to parse Xbox presence batch JSON: {e}"))?;
    let arr = val
        .as_array()
        .ok_or_else(|| "Xbox presence batch response must be a JSON array".to_owned())?;
    Ok(arr.iter().map(|v| parse_presence_value(0, v)).collect())
}

pub fn fetch_xbox_social_summary(
    xuid: u64,
    authorization: &str,
) -> Result<XboxSocialSummary, String> {
    fetch_xbox_social_summary_with_base(xuid, authorization, &social_base_url())
}

pub fn fetch_xbox_social_summary_with_base(
    xuid: u64,
    authorization: &str,
    base_url: &str,
) -> Result<XboxSocialSummary, String> {
    if xuid == 0 || authorization.trim().is_empty() {
        return Err("missing xuid or authorization for Xbox social summary lookup".to_owned());
    }
    let base = base_url.trim().trim_end_matches('/');
    let url = format!("{base}/users/xuid({xuid})/summary");
    let req = HttpRequest::new("GET", url)
        .header("Authorization", authorization)
        .header("x-xbl-contract-version", "2")
        .header("Accept", "application/json");
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!(
            "Xbox social summary lookup returned HTTP {}",
            resp.status
        ));
    }
    let text = std::str::from_utf8(&resp.body)
        .map_err(|e| format!("Xbox social summary response was not UTF-8: {e}"))?;
    parse_social_summary_json(xuid, text)
}

pub fn fetch_xbox_friends(xuid: u64, authorization: &str) -> Result<Vec<XboxFriendEntry>, String> {
    fetch_xbox_friends_with_base(xuid, authorization, &peoplehub_base_url())
}

pub fn fetch_xbox_friends_with_base(
    xuid: u64,
    authorization: &str,
    base_url: &str,
) -> Result<Vec<XboxFriendEntry>, String> {
    if xuid == 0 || authorization.trim().is_empty() {
        return Err("missing xuid or authorization for Xbox friends lookup".to_owned());
    }
    let base = base_url.trim().trim_end_matches('/');
    let url = format!("{base}/users/xuid({xuid})/people/social/decoration/presenceDetail");
    let req = HttpRequest::new("GET", url)
        .header("Authorization", authorization)
        .header("x-xbl-contract-version", "5")
        .header("Accept-Language", "en-US")
        .header("Accept", "application/json");
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("Xbox friends lookup returned HTTP {}", resp.status));
    }
    let text = std::str::from_utf8(&resp.body)
        .map_err(|e| format!("Xbox friends response was not UTF-8: {e}"))?;
    parse_peoplehub_friends_json(text)
}

pub fn fetch_xbox_presence(xuid: u64, authorization: &str) -> Result<XboxPresenceRecord, String> {
    fetch_xbox_presence_with_base(xuid, authorization, &presence_base_url())
}

pub fn fetch_xbox_presence_with_base(
    xuid: u64,
    authorization: &str,
    base_url: &str,
) -> Result<XboxPresenceRecord, String> {
    if xuid == 0 || authorization.trim().is_empty() {
        return Err("missing xuid or authorization for Xbox presence lookup".to_owned());
    }
    let base = base_url.trim().trim_end_matches('/');
    let url = format!("{base}/users/xuid({xuid})?level=all");
    let req = HttpRequest::new("GET", url)
        .header("Authorization", authorization)
        .header("x-xbl-contract-version", "3")
        .header("Accept", "application/json");
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!(
            "Xbox presence lookup returned HTTP {}",
            resp.status
        ));
    }
    let text = std::str::from_utf8(&resp.body)
        .map_err(|e| format!("Xbox presence response was not UTF-8: {e}"))?;
    parse_presence_json(xuid, text)
}

pub fn fetch_xbox_presence_batch(
    xuids: &[u64],
    authorization: &str,
) -> Result<Vec<XboxPresenceRecord>, String> {
    fetch_xbox_presence_batch_with_base(xuids, authorization, &presence_base_url())
}

pub fn fetch_xbox_presence_batch_with_base(
    xuids: &[u64],
    authorization: &str,
    base_url: &str,
) -> Result<Vec<XboxPresenceRecord>, String> {
    if xuids.is_empty() {
        return Ok(Vec::new());
    }
    if authorization.trim().is_empty() {
        return Err("missing authorization for Xbox presence batch lookup".to_owned());
    }
    let base = base_url.trim().trim_end_matches('/');
    let url = format!("{base}/users/batch");
    let users: Vec<String> = xuids.iter().map(u64::to_string).collect();
    let payload = serde_json::json!({
        "users": users,
        "level": "all",
    });
    let body = serde_json::to_vec(&payload)
        .map_err(|e| format!("failed to encode Xbox presence batch request: {e}"))?;
    let req = HttpRequest::new("POST", url)
        .header("Authorization", authorization)
        .header("x-xbl-contract-version", "3")
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(body);
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!(
            "Xbox presence batch lookup returned HTTP {}",
            resp.status
        ));
    }
    let text = std::str::from_utf8(&resp.body)
        .map_err(|e| format!("Xbox presence batch response was not UTF-8: {e}"))?;
    parse_presence_batch_json(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_social_summary_json_with_numeric_and_string_counts() {
        let json = r#"{
            "targetFollowingCount": 14,
            "targetFollowerCount": "7",
            "isCallerFollowingTarget": true,
            "isTargetFollowingCaller": false,
            "hasCallerMarkedTargetAsFavorite": true,
            "legacyFriendStatus": "None"
        }"#;
        let summary = parse_social_summary_json(10001, json).unwrap();
        assert_eq!(summary.xuid, 10001);
        assert_eq!(summary.following_count, 14);
        assert_eq!(summary.follower_count, 7);
        assert!(summary.is_caller_following);
        assert!(!summary.is_target_following);
        assert!(summary.is_favorite);
        assert_eq!(summary.legacy_friend_status, "None");
    }

    #[test]
    fn parses_peoplehub_friends_and_empty_list() {
        let empty = parse_peoplehub_friends_json(r#"{"people":[]}"#).unwrap();
        assert!(empty.is_empty());
        let missing = parse_peoplehub_friends_json(r#"{}"#).unwrap();
        assert!(missing.is_empty());

        let json = r#"{
            "people": [
                {
                    "xuid": "10002",
                    "gamertag": "FriendOne",
                    "modernGamertag": "FriendOne",
                    "modernGamertagSuffix": "4321",
                    "uniqueModernGamertag": "",
                    "displayName": "Friend One",
                    "displayPicRaw": "https://images.example.org/f1.png",
                    "isFavorite": true,
                    "isFollowingCaller": true,
                    "isFollowedByCaller": true,
                    "presenceState": "Online",
                    "presenceText": "SampleTitle"
                },
                {
                    "xuid": 10003,
                    "gamertag": "LegacyFriend",
                    "isFavorite": false,
                    "isFollowingCaller": false,
                    "isFollowedByCaller": true,
                    "presenceState": "Offline",
                    "presenceText": "Offline"
                }
            ]
        }"#;
        let friends = parse_peoplehub_friends_json(json).unwrap();
        assert_eq!(friends.len(), 2);
        assert_eq!(friends[0].xuid, 10002);
        assert_eq!(friends[0].unique_modern_gamertag, "FriendOne#4321");
        assert!(friends[0].is_favorite);
        assert!(friends[0].is_following_caller);
        assert_eq!(friends[0].presence_state, "Online");
        assert_eq!(friends[1].xuid, 10003);
        assert_eq!(friends[1].unique_modern_gamertag, "LegacyFriend");
        assert!(!friends[1].is_favorite);
    }

    #[test]
    fn parses_single_and_batch_presence_and_maps_state_codes() {
        let online_json = r#"{
            "xuid": "10001",
            "state": "Online",
            "cloaked": false,
            "devices": [{
                "type": "WindowsOneCore",
                "titles": [{
                    "id": 305419896,
                    "name": "SampleTitle",
                    "state": "Active",
                    "placement": "Full"
                }]
            }]
        }"#;
        let online = parse_presence_json(0, online_json).unwrap();
        assert_eq!(online.xuid, 10001);
        assert_eq!(online.user_state_code(), 1);
        assert_eq!(online.active_titles.len(), 1);
        assert_eq!(online.active_titles[0].title_id, "305419896");
        assert_eq!(online.active_titles[0].device_type, "WindowsOneCore");

        let offline_json = r#"{
            "state": "Offline",
            "cloaked": true,
            "lastSeen": {
                "deviceType": "Scarlett",
                "titleId": "12345678",
                "titleName": "SampleTitle",
                "timestamp": "2026-01-01T00:00:00Z"
            }
        }"#;
        let offline = parse_presence_json(10004, offline_json).unwrap();
        assert_eq!(offline.xuid, 10004);
        assert!(offline.cloaked);
        assert_eq!(offline.user_state_code(), 3);
        assert_eq!(offline.last_seen_device.as_deref(), Some("Scarlett"));
        assert_eq!(offline.last_seen_title_id.as_deref(), Some("12345678"));

        let batch = parse_presence_batch_json(
            r#"[
                {"xuid": "10005", "state": "Away"},
                {"xuid": 10006, "state": "UnknownState"}
            ]"#,
        )
        .unwrap();
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0].user_state_code(), 2);
        assert_eq!(batch[1].user_state_code(), 0);
    }
}
