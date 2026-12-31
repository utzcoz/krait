// SPDX-License-Identifier: GPL-3.0-only

use crate::http::{send, HttpRequest};
use serde::{Deserialize, Serialize};

const DEFAULT_NSAL_URL: &str = "https://title.mgt.xboxlive.com/titles/default/endpoints?type=1";

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NsalEndpoint {
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub host_type: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub relying_party: Option<String>,
    #[serde(default)]
    pub sub_relying_party: Option<String>,
    #[serde(default)]
    pub token_type: Option<String>,
    #[serde(default)]
    pub signature_policy_index: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct NsalDocument {
    #[serde(rename = "EndPoints", default)]
    pub end_points: Vec<NsalEndpoint>,
}

#[derive(Debug, Clone, Default)]
pub struct NsalTable {
    title_endpoints: Vec<NsalEndpoint>,
    default_endpoints: Vec<NsalEndpoint>,
}

struct ParsedNsalUrl {
    scheme: String,
    host: String,
    port: u16,
    path: String,
}

fn parse_nsal_url(url: &str) -> Option<ParsedNsalUrl> {
    let (raw_scheme, rest) = url.split_once("://")?;
    let scheme_lc = raw_scheme.to_ascii_lowercase();
    let (scheme, default_port) = match scheme_lc.as_str() {
        "https" => ("https".to_owned(), 443u16),
        "wss" => ("wss".to_owned(), 443u16),
        "http" => ("http".to_owned(), 80u16),
        "ws" => ("ws".to_owned(), 80u16),
        _ => return None,
    };

    let (authority, tail) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.contains('@') || authority.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return None;
    }
    let (host_raw, port) = if authority.starts_with('[') {
        let bracket_end = authority.find(']')?;
        let host_part = &authority[..=bracket_end];
        let after = &authority[bracket_end + 1..];
        let parsed_port = if after.is_empty() {
            default_port
        } else {
            let pstr = after.strip_prefix(':')?;
            let p = pstr.parse::<u16>().ok()?;
            if p == 0 {
                return None;
            }
            p
        };
        (host_part, parsed_port)
    } else if let Some((h, pstr)) = authority.rsplit_once(':') {
        let p = pstr.parse::<u16>().ok()?;
        if p == 0 {
            return None;
        }
        (h, p)
    } else {
        (authority, default_port)
    };
    let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.contains(':') && !host.starts_with('[') {
        return None;
    }

    let path_only = tail.split(['?', '#']).next().unwrap_or("/");
    let path = if path_only.is_empty() {
        "/".to_owned()
    } else if path_only.starts_with('/') {
        path_only.to_owned()
    } else {
        format!("/{path_only}")
    };

    Some(ParsedNsalUrl {
        scheme,
        host,
        port,
        path,
    })
}

fn is_wildcard_rule(rule: &NsalEndpoint) -> bool {
    rule.host_type
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("wildcard"))
        || rule.host.contains('*')
}

fn wildcard_match(pattern: &[u8], text: &[u8]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;

    while ti < text.len() {
        if pi < pattern.len() && pattern[pi] == text[ti] {
            pi += 1;
            ti += 1;
        } else if pi < pattern.len() && pattern[pi] == b'*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(s) = star_idx {
            pi = s + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == b'*' {
        pi += 1;
    }
    pi == pattern.len()
}

fn protocol_matches(rule_proto: &str, url_scheme: &str) -> bool {
    if rule_proto.eq_ignore_ascii_case(url_scheme) {
        return true;
    }
    (url_scheme == "wss" && rule_proto.eq_ignore_ascii_case("https"))
        || (url_scheme == "ws" && rule_proto.eq_ignore_ascii_case("http"))
}

fn host_matches(rule: &NsalEndpoint, url_host: &str) -> bool {
    let rule_host = rule.host.trim().trim_end_matches('.').to_ascii_lowercase();
    if rule_host.is_empty() {
        return false;
    }
    if is_wildcard_rule(rule) {
        if let Some(suffix) = rule_host.strip_prefix("*.") {
            if !suffix.contains('*') {
                let dot_suffix = format!(".{suffix}");
                return url_host.ends_with(&dot_suffix) && url_host.len() > dot_suffix.len();
            }
        }
        return wildcard_match(rule_host.as_bytes(), url_host.as_bytes());
    }
    rule_host == url_host
}

fn normalize_url_path(path: &str) -> String {
    let trailing_slash = path.ends_with('/') && path.len() > 1;
    let mut stack = Vec::<&str>::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => continue,
            ".." => {
                stack.pop();
            }
            s => stack.push(s),
        }
    }
    if stack.is_empty() {
        "/".to_owned()
    } else if trailing_slash {
        format!("/{}/", stack.join("/"))
    } else {
        format!("/{}", stack.join("/"))
    }
}

fn path_matches(rule_path: Option<&str>, url_path: &str) -> bool {
    let Some(raw) = rule_path.map(str::trim).filter(|p| !p.is_empty()) else {
        return true;
    };
    if raw == "/" {
        return true;
    }
    let rule_lc = normalize_url_path(&raw.to_ascii_lowercase());
    let url_lc = normalize_url_path(&url_path.to_ascii_lowercase());
    if url_lc == rule_lc || rule_lc == "/" {
        return true;
    }
    if rule_lc.ends_with('/') {
        return url_lc.starts_with(&rule_lc);
    }
    if let Some(rest) = url_lc.strip_prefix(&rule_lc) {
        return rest.starts_with('/');
    }
    false
}

fn best_match<'a>(
    endpoints: &'a [NsalEndpoint],
    parsed: &ParsedNsalUrl,
) -> Option<&'a NsalEndpoint> {
    endpoints
        .iter()
        .filter(|rule| {
            if !protocol_matches(&rule.protocol, &parsed.scheme) {
                return false;
            }
            if let Some(port) = rule.port {
                if port != parsed.port {
                    return false;
                }
            }
            host_matches(rule, &parsed.host) && path_matches(rule.path.as_deref(), &parsed.path)
        })
        .max_by_key(|rule| {
            let is_fqdn = u8::from(!is_wildcard_rule(rule));
            let literal_host_chars = rule
                .host
                .trim()
                .trim_end_matches('.')
                .bytes()
                .filter(|&b| b != b'*')
                .count();
            let path_len = rule
                .path
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(normalize_url_path)
                .filter(|p| p != "/")
                .map_or(0, |p| p.len());
            let has_explicit_port = u8::from(rule.port.is_some());
            (is_fqdn, literal_host_chars, path_len, has_explicit_port)
        })
}

impl NsalTable {
    pub fn from_endpoints(
        title_endpoints: Vec<NsalEndpoint>,
        default_endpoints: Vec<NsalEndpoint>,
    ) -> Self {
        Self {
            title_endpoints,
            default_endpoints,
        }
    }

    pub fn parse_json(json: &str) -> Result<NsalDocument, String> {
        serde_json::from_str::<NsalDocument>(json)
            .map_err(|e| format!("failed to parse NSAL document: {e}"))
    }

    pub fn fetch_title_endpoints(
        title_id: u32,
        xbl_authorization: &str,
    ) -> Result<Vec<NsalEndpoint>, String> {
        let url = format!("https://title.mgt.xboxlive.com/titles/{title_id}/endpoints");
        let req = HttpRequest::new("GET", url)
            .header("Authorization", xbl_authorization)
            .header("x-xbl-contract-version", "1")
            .header("Accept", "application/json");
        let resp = send(&req)?;
        if !(200..300).contains(&resp.status) {
            return Err(format!("title NSAL fetch failed with HTTP {}", resp.status));
        }
        let text = std::str::from_utf8(&resp.body)
            .map_err(|e| format!("title NSAL response was not UTF-8: {e}"))?;
        Ok(Self::parse_json(text)?.end_points)
    }

    pub fn fetch_default_endpoints() -> Result<Vec<NsalEndpoint>, String> {
        let req = HttpRequest::new("GET", DEFAULT_NSAL_URL)
            .header("x-xbl-contract-version", "1")
            .header("Accept", "application/json");
        let resp = send(&req)?;
        if !(200..300).contains(&resp.status) {
            return Err(format!(
                "default NSAL fetch failed with HTTP {}",
                resp.status
            ));
        }
        let text = std::str::from_utf8(&resp.body)
            .map_err(|e| format!("default NSAL response was not UTF-8: {e}"))?;
        Ok(Self::parse_json(text)?.end_points)
    }

    pub fn fetch(title_id: Option<u32>, xbl_authorization: Option<&str>) -> Self {
        let title_endpoints = match (title_id, xbl_authorization) {
            (Some(tid), Some(auth)) if tid != 0 && !auth.trim().is_empty() => {
                Self::fetch_title_endpoints(tid, auth).unwrap_or_default()
            }
            _ => Vec::new(),
        };
        let default_endpoints = Self::fetch_default_endpoints().unwrap_or_default();
        Self {
            title_endpoints,
            default_endpoints,
        }
    }

    pub fn resolve_relying_party(&self, url: &str) -> Option<&str> {
        let parsed = parse_nsal_url(url)?;
        let winner = best_match(&self.title_endpoints, &parsed)
            .or_else(|| best_match(&self.default_endpoints, &parsed))?;
        winner
            .relying_party
            .as_deref()
            .map(str::trim)
            .filter(|rp| !rp.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_default_table() -> NsalDocument {
        NsalTable::parse_json(
            r#"{
                "EndPoints": [
                    {"Protocol":"https","Host":"*.xboxlive.com","HostType":"wildcard","RelyingParty":"http://xboxlive.com","TokenType":"JWT"},
                    {"Protocol":"https","Host":"*.sub.xboxlive.com","HostType":"wildcard","RelyingParty":"http://sub.xboxlive.com/","TokenType":"JWT"},
                    {"Protocol":"https","Host":"licensing.xboxlive.com","HostType":"fqdn","RelyingParty":"http://licensing.xboxlive.com","TokenType":"JWT"},
                    {"Protocol":"https","Host":"privileges.xboxlive.com","HostType":"fqdn","RelyingParty":"http://banning.xboxlive.com","TokenType":"JWT"},
                    {"Protocol":"https","Host":"privileges.xboxlive.com","HostType":"fqdn","Path":"/upsell","RelyingParty":"http://xboxlive.com","TokenType":"JWT"},
                    {"Protocol":"https","Host":"playfabapi.com","HostType":"fqdn","RelyingParty":"http://playfab.xboxlive.com/","TokenType":"JWT"},
                    {"Protocol":"https","Host":"api.example.org","HostType":"fqdn","Port":8443,"RelyingParty":"rp://port.example.org/","TokenType":"JWT"},
                    {"Protocol":"https","Host":"no-rp.example.org","HostType":"fqdn"}
                ]
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn matches_fqdn_wildcard_path_port_and_wss() {
        let table = NsalTable::from_endpoints(Vec::new(), sample_default_table().end_points);

        assert_eq!(
            table.resolve_relying_party("wss://rta.xboxlive.com/connect"),
            Some("http://xboxlive.com")
        );
        assert_eq!(
            table.resolve_relying_party("https://deep.sub.xboxlive.com/v1"),
            Some("http://sub.xboxlive.com/")
        );
        assert_eq!(
            table.resolve_relying_party("https://licensing.xboxlive.com/v1/licenses"),
            Some("http://licensing.xboxlive.com")
        );
        assert_eq!(
            table.resolve_relying_party("https://privileges.xboxlive.com/check"),
            Some("http://banning.xboxlive.com")
        );
        assert_eq!(
            table.resolve_relying_party("https://privileges.xboxlive.com/upsell/now?x=1"),
            Some("http://xboxlive.com")
        );
        assert_eq!(
            table.resolve_relying_party("https://privileges.xboxlive.com/upsell2"),
            Some("http://banning.xboxlive.com")
        );
        assert_eq!(
            table.resolve_relying_party("https://playfabapi.com/Client/Login"),
            Some("http://playfab.xboxlive.com/")
        );
        assert_eq!(
            table.resolve_relying_party("https://api.example.org:8443/v1"),
            Some("rp://port.example.org/")
        );
        assert_eq!(
            table.resolve_relying_party("https://api.example.org/v1"),
            None
        );
        assert_eq!(
            table.resolve_relying_party("https://no-rp.example.org/"),
            None
        );
    }

    #[test]
    fn wildcard_enforces_label_boundary_and_title_overrides_default() {
        let title = NsalTable::parse_json(
            r#"{
                "EndPoints": [
                    {"Protocol":"https","Host":"api.example.org","HostType":"fqdn","RelyingParty":"rp://service.example.org/","TokenType":"JWT"}
                ]
            }"#,
        )
        .unwrap();
        let table = NsalTable::from_endpoints(title.end_points, sample_default_table().end_points);

        assert_eq!(table.resolve_relying_party("https://xboxlive.com/"), None);
        assert_eq!(
            table.resolve_relying_party("https://evilxboxlive.com/"),
            None
        );
        assert_eq!(
            table.resolve_relying_party("https://api.example.org/token"),
            Some("rp://service.example.org/")
        );
        assert_eq!(
            table.resolve_relying_party("https://api.example.org:8443/token"),
            Some("rp://service.example.org/")
        );
    }

    #[test]
    fn exclusion_rules_multi_wildcard_trailing_dot_and_wss() {
        let doc = NsalTable::parse_json(
            r#"{
                "EndPoints": [
                    {"Protocol":"https","Host":"*.xboxlive.com","HostType":"wildcard","RelyingParty":"http://xboxlive.com","TokenType":"JWT"},
                    {"Protocol":"https","Host":"images.xboxlive.com","HostType":"fqdn","TokenType":"JWT"},
                    {"Protocol":"https","Host":"*.*.multi.example.org","HostType":"wildcard","RelyingParty":"rp://multi.example.org/","TokenType":"JWT"},
                    {"Protocol":"wss","Host":"rta.xboxlive.com","HostType":"fqdn","RelyingParty":"rp://rta.xboxlive.com/","TokenType":"JWT"}
                ]
            }"#,
        )
        .unwrap();
        let table = NsalTable::from_endpoints(Vec::new(), doc.end_points);
        assert_eq!(
            table.resolve_relying_party("https://images.xboxlive.com/a.png"),
            None
        );
        assert_eq!(
            table.resolve_relying_party("https://a.b.multi.example.org/x"),
            Some("rp://multi.example.org/")
        );
        assert_eq!(
            table.resolve_relying_party("https://rta.xboxlive.com./"),
            Some("http://xboxlive.com")
        );
        assert_eq!(
            table.resolve_relying_party("wss://rta.xboxlive.com/connect"),
            Some("rp://rta.xboxlive.com/")
        );
    }
}
