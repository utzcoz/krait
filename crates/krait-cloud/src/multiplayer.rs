// SPDX-License-Identifier: GPL-3.0-only

use crate::http::{percent_encode_segment, send, HttpRequest};
use crate::xbl_sign::XblRequestSigner;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

pub const DEFAULT_MPSD_URL: &str = "https://sessiondirectory.xboxlive.com";
pub const DEFAULT_SMARTMATCH_URL: &str = "https://smartmatch.xboxlive.com";
pub const DEFAULT_RTA_WS_URL: &str = "wss://rta.xboxlive.com/connect";

pub fn mpsd_base_url() -> String {
    env_base_url("KRAIT_XBL_MPSD_URL", DEFAULT_MPSD_URL)
}

pub fn smartmatch_base_url() -> String {
    env_base_url("KRAIT_XBL_SMARTMATCH_URL", DEFAULT_SMARTMATCH_URL)
}

pub fn rta_ws_url() -> String {
    env_base_url("KRAIT_XBL_RTA_URL", DEFAULT_RTA_WS_URL)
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

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MpsdSessionRef {
    pub scid: String,
    pub template_name: String,
    pub session_name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct XboxMultiplayerHandle {
    pub id: String,
    pub handle_type: String,
    pub session_ref: MpsdSessionRef,
    pub title_id: String,
    pub owner_xuid: u64,
    pub players_count: u32,
    pub max_players: u32,
    pub visibility: String,
    pub join_restriction: String,
    pub invite_protocol: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct XboxMultiplayerInvite {
    pub handle_id: String,
    pub sender_xuid: u64,
    pub sender_gamertag: String,
    pub title_id: String,
    pub title_name: String,
    pub session_ref: MpsdSessionRef,
    pub expires_iso: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct XboxActiveSession {
    pub title_id: String,
    pub title_name: String,
    pub session_ref: MpsdSessionRef,
    pub handle_id: Option<String>,
    pub players_count: u32,
    pub max_players: u32,
    pub visibility: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartMatchTicket {
    pub ticket_id: String,
    pub status: String,
    pub wait_time_secs: u32,
    pub target_session: Option<MpsdSessionRef>,
}

fn parse_session_ref(val: Option<&Value>) -> MpsdSessionRef {
    let Some(obj) = val else {
        return MpsdSessionRef::default();
    };
    MpsdSessionRef {
        scid: parse_string_field(obj.get("scid")),
        template_name: parse_string_field(obj.get("templateName")),
        session_name: parse_string_field(obj.get("name")),
    }
}

pub fn parse_mpsd_handles_json(raw: &str) -> Result<Vec<XboxMultiplayerHandle>, String> {
    let val: Value = serde_json::from_str(raw).map_err(|e| format!("invalid MPSD JSON: {e}"))?;
    let results = val
        .get("results")
        .and_then(Value::as_array)
        .ok_or("MPSD handles response missing 'results' array")?;

    let mut out = Vec::new();
    for item in results {
        let id = parse_string_field(item.get("id"));
        let handle_type = parse_string_field(item.get("type"));
        let session_ref = parse_session_ref(item.get("sessionRef"));
        let related = item.get("relatedInfo");
        let title_id = parse_string_field(
            related
                .and_then(|r| r.get("titleId"))
                .or_else(|| item.get("titleId")),
        );
        let owner_xuid = parse_u64_field(
            related
                .and_then(|r| r.get("ownerXuid").or_else(|| r.get("invitedXuid")))
                .or_else(|| item.get("ownerXuid")),
        )
        .unwrap_or(0);
        let players_count = parse_u32_field(related.and_then(|r| r.get("membersCount")));
        let max_players = parse_u32_field(related.and_then(|r| r.get("maxMembersCount")));
        let visibility = parse_string_field(related.and_then(|r| r.get("visibility")));
        let join_restriction = parse_string_field(related.and_then(|r| r.get("joinRestriction")));
        let invite_protocol = parse_string_field(
            related
                .and_then(|r| r.get("inviteProtocol"))
                .or_else(|| item.get("inviteProtocol")),
        );

        out.push(XboxMultiplayerHandle {
            id,
            handle_type,
            session_ref,
            title_id,
            owner_xuid,
            players_count,
            max_players,
            visibility,
            join_restriction,
            invite_protocol,
        });
    }
    Ok(out)
}

pub fn parse_smartmatch_ticket_json(raw: &str) -> Result<SmartMatchTicket, String> {
    let val: Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid SmartMatch JSON: {e}"))?;
    let ticket_id = parse_string_field(val.get("id").or_else(|| val.get("ticketId")));
    if ticket_id.is_empty() {
        return Err("SmartMatch ticket missing 'id'".to_owned());
    }
    let status = parse_string_field(val.get("ticketStatus").or_else(|| val.get("status")));
    let wait_time_secs = parse_u32_field(
        val.get("estimatedWaitTime")
            .or_else(|| val.get("waitTimeSecs")),
    );
    let target_session = val
        .get("targetSessionRef")
        .map(|v| parse_session_ref(Some(v)));
    Ok(SmartMatchTicket {
        ticket_id,
        status,
        wait_time_secs,
        target_session,
    })
}

fn attach_optional_signature(
    mut req: HttpRequest,
    auth_header: &str,
    signer: Option<&XblRequestSigner>,
) -> HttpRequest {
    if let Some(s) = signer {
        let path_and_query = req
            .url
            .find("://")
            .and_then(|idx| {
                let after_scheme = &req.url[idx + 3..];
                after_scheme.find('/').map(|slash| &after_scheme[slash..])
            })
            .unwrap_or("/");
        if let Ok(sig) = s.sign_request(&req.method, path_and_query, auth_header, &req.body) {
            req = req.header("Signature", sig);
        }
    }
    req
}

pub fn query_mpsd_handles(
    auth_header: &str,
    body_json: &str,
) -> Result<Vec<XboxMultiplayerHandle>, String> {
    query_mpsd_handles_with_base(&mpsd_base_url(), auth_header, body_json, None)
}

pub fn query_mpsd_handles_with_base(
    base_url: &str,
    auth_header: &str,
    body_json: &str,
    signer: Option<&XblRequestSigner>,
) -> Result<Vec<XboxMultiplayerHandle>, String> {
    let url = format!(
        "{}/handles/query?include=relatedInfo",
        base_url.trim_end_matches('/')
    );
    let req = HttpRequest::new("POST", url)
        .header("Authorization", auth_header)
        .header("x-xbl-contract-version", "107")
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(body_json.as_bytes().to_vec());
    let req = attach_optional_signature(req, auth_header, signer);
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("MPSD query returned HTTP {}", resp.status));
    }
    let body = String::from_utf8_lossy(&resp.body);
    parse_mpsd_handles_json(&body)
}

pub fn fetch_joinable_friend_handles(
    xuid: u64,
    auth_header: &str,
) -> Result<Vec<XboxMultiplayerHandle>, String> {
    fetch_joinable_friend_handles_with_base(&mpsd_base_url(), xuid, auth_header, None)
}

pub fn fetch_joinable_friend_handles_with_base(
    base_url: &str,
    xuid: u64,
    auth_header: &str,
    signer: Option<&XblRequestSigner>,
) -> Result<Vec<XboxMultiplayerHandle>, String> {
    let payload = json!({
        "type": "activity",
        "owners": {
            "people": {
                "moniker": "people",
                "monikerXuid": xuid.to_string(),
            }
        }
    });
    let handles =
        query_mpsd_handles_with_base(base_url, auth_header, &payload.to_string(), signer)?;
    Ok(handles
        .into_iter()
        .filter(|h| h.handle_type.eq_ignore_ascii_case("activity"))
        .collect())
}

pub fn fetch_pending_invites(
    xuid: u64,
    auth_header: &str,
) -> Result<Vec<XboxMultiplayerInvite>, String> {
    fetch_pending_invites_with_base(&mpsd_base_url(), xuid, auth_header, None)
}

pub fn fetch_pending_invites_with_base(
    base_url: &str,
    xuid: u64,
    auth_header: &str,
    signer: Option<&XblRequestSigner>,
) -> Result<Vec<XboxMultiplayerInvite>, String> {
    let payload = json!({
        "type": "invite",
        "owners": {
            "people": {
                "moniker": "people",
                "monikerXuid": xuid.to_string(),
            }
        },
        "invitedXuid": xuid.to_string(),
    });
    let handles =
        query_mpsd_handles_with_base(base_url, auth_header, &payload.to_string(), signer)?;
    Ok(handles
        .into_iter()
        .filter(|h| h.handle_type.eq_ignore_ascii_case("invite"))
        .map(|h| {
            let sender_label = if h.owner_xuid != 0 {
                format!("XUID {}", h.owner_xuid)
            } else {
                "Friend".to_owned()
            };
            let title_name = if h.title_id.is_empty() {
                "Multiplayer Session".to_owned()
            } else {
                format!("Title {}", h.title_id)
            };
            XboxMultiplayerInvite {
                handle_id: h.id,
                sender_xuid: h.owner_xuid,
                sender_gamertag: sender_label,
                title_id: h.title_id,
                title_name,
                session_ref: h.session_ref,
                expires_iso: String::new(),
            }
        })
        .collect())
}

pub fn send_mpsd_invite_with_base(
    base_url: &str,
    auth_header: &str,
    session_ref: &MpsdSessionRef,
    target_xuid: u64,
    title_id: &str,
    signer: Option<&XblRequestSigner>,
) -> Result<String, String> {
    let url = format!("{}/handles", base_url.trim_end_matches('/'));
    let payload = json!({
        "type": "invite",
        "sessionRef": {
            "scid": session_ref.scid,
            "templateName": session_ref.template_name,
            "name": session_ref.session_name,
        },
        "version": 1,
        "invitedXuid": target_xuid.to_string(),
        "inviteAttributes": {
            "titleId": title_id,
        }
    });
    let req = HttpRequest::new("POST", url)
        .header("Authorization", auth_header)
        .header("x-xbl-contract-version", "107")
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(payload.to_string().into_bytes());
    let req = attach_optional_signature(req, auth_header, signer);
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("MPSD invite returned HTTP {}", resp.status));
    }
    let body = String::from_utf8_lossy(&resp.body);
    let val: Value =
        serde_json::from_str(&body).map_err(|e| format!("invalid invite response JSON: {e}"))?;
    let id = parse_string_field(val.get("id"));
    if id.is_empty() {
        return Ok("sent".to_owned());
    }
    Ok(id)
}

pub fn leave_mpsd_session_with_base(
    base_url: &str,
    auth_header: &str,
    session_ref: &MpsdSessionRef,
    xuid: u64,
    signer: Option<&XblRequestSigner>,
) -> Result<(), String> {
    if session_ref.scid.is_empty()
        || session_ref.template_name.is_empty()
        || session_ref.session_name.is_empty()
    {
        return Ok(());
    }
    let url = format!(
        "{}/serviceconfigs/{}/sessiontemplates/{}/sessions/{}",
        base_url.trim_end_matches('/'),
        percent_encode_segment(&session_ref.scid),
        percent_encode_segment(&session_ref.template_name),
        percent_encode_segment(&session_ref.session_name),
    );
    let key = format!("me_{xuid}");
    let payload = json!({
        "members": {
            key: Value::Null
        }
    });
    let req = HttpRequest::new("PUT", url)
        .header("Authorization", auth_header)
        .header("x-xbl-contract-version", "107")
        .header("Content-Type", "application/json")
        .body(payload.to_string().into_bytes());
    let req = attach_optional_signature(req, auth_header, signer);
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("MPSD leave returned HTTP {}", resp.status));
    }
    Ok(())
}

pub fn probe_rta_endpoint_reachable(url: &str) -> bool {
    let trimmed = url.trim();
    let (default_port, rest) = if let Some(r) = trimmed.strip_prefix("wss://") {
        (443u16, r)
    } else if let Some(r) = trimmed.strip_prefix("ws://") {
        (80u16, r)
    } else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return false;
    }
    let host_port = if authority.contains(':') {
        authority.to_owned()
    } else {
        format!("{authority}:{default_port}")
    };
    let Ok(addrs) = host_port.to_socket_addrs() else {
        return false;
    };
    let timeout = Duration::from_secs(2);
    for addr in addrs.take(2) {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn parses_mpsd_handles_and_smartmatch_ticket() {
        let handles_raw = r#"{
            "results": [
                {
                    "id": "handle-1",
                    "type": "activity",
                    "sessionRef": {
                        "scid": "00000000-0000-0000-0000-000000000001",
                        "templateName": "coop_session",
                        "name": "room-alpha"
                    },
                    "relatedInfo": {
                        "titleId": "10000001",
                        "ownerXuid": "2535000000000001",
                        "membersCount": 2,
                        "maxMembersCount": 4,
                        "visibility": "Open",
                        "joinRestriction": "Followed",
                        "inviteProtocol": "game"
                    }
                },
                {
                    "id": "handle-2",
                    "type": "invite",
                    "sessionRef": {
                        "scid": "00000000-0000-0000-0000-000000000001",
                        "templateName": "coop_session",
                        "name": "room-beta"
                    },
                    "relatedInfo": {
                        "titleId": "10000002",
                        "ownerXuid": "2535000000000002"
                    }
                }
            ]
        }"#;
        let parsed = parse_mpsd_handles_json(handles_raw).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].handle_type, "activity");
        assert_eq!(parsed[0].players_count, 2);
        assert_eq!(parsed[0].max_players, 4);
        assert_eq!(parsed[0].session_ref.session_name, "room-alpha");
        assert_eq!(parsed[1].handle_type, "invite");
        assert_eq!(parsed[1].owner_xuid, 2535000000000002);

        let ticket_raw = r#"{
            "id": "ticket-42",
            "ticketStatus": "Matched",
            "estimatedWaitTime": 12,
            "targetSessionRef": {
                "scid": "00000000-0000-0000-0000-000000000001",
                "templateName": "ranked",
                "name": "match-7"
            }
        }"#;
        let ticket = parse_smartmatch_ticket_json(ticket_raw).unwrap();
        assert_eq!(ticket.ticket_id, "ticket-42");
        assert_eq!(ticket.status, "Matched");
        assert_eq!(ticket.wait_time_secs, 12);
        assert_eq!(ticket.target_session.unwrap().session_name, "match-7");
    }

    #[test]
    fn roundtrips_mpsd_query_and_invite_over_local_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");

        let srv = thread::spawn(move || {
            for i in 0..2 {
                let (mut sock, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let body = if i == 0 {
                    assert!(req.contains("/handles/query?include=relatedInfo"));
                    r#"{"results":[{"id":"inv-1","type":"invite","sessionRef":{"scid":"s","templateName":"t","name":"n"},"relatedInfo":{"titleId":"10000001","ownerXuid":"99"}}]}"#
                } else {
                    assert!(req.contains("POST /handles HTTP/1.1"));
                    r#"{"id":"created-handle-7"}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                sock.write_all(resp.as_bytes()).unwrap();
            }
        });

        let invites = fetch_pending_invites_with_base(&base, 42, "XBL3.0 x=u;t", None).unwrap();
        assert_eq!(invites.len(), 1);
        assert_eq!(invites[0].handle_id, "inv-1");
        assert_eq!(invites[0].sender_xuid, 99);

        let sref = MpsdSessionRef {
            scid: "s".to_owned(),
            template_name: "t".to_owned(),
            session_name: "n".to_owned(),
        };
        let hid =
            send_mpsd_invite_with_base(&base, "XBL3.0 x=u;t", &sref, 99, "10000001", None).unwrap();
        assert_eq!(hid, "created-handle-7");
        srv.join().unwrap();
    }

    #[test]
    fn probe_rta_endpoint_detects_local_listener_and_rejects_invalid_scheme() {
        assert!(!probe_rta_endpoint_reachable("https://example.org/connect"));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("ws://{addr}/connect");
        assert!(probe_rta_endpoint_reachable(&url));
        drop(listener);
    }
}
