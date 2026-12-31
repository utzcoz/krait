// SPDX-License-Identifier: GPL-3.0-only

use crate::msixvc::{fetch_xodus_xsts_session_for_title, XodusSession};
use krait_cloud::{title_id_to_u32, NsalTable, XblRequestSigner};
use std::collections::HashMap;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TTL_SKEW_SECS: u64 = 60;
const DEFAULT_FALLBACK_TTL_SECS: u64 = 3600;
const AUTH_REQ_HEADER: &str = "KRAIT_AUTH_REQ_V1";
const MAX_AUTH_REQ_BYTES: u64 = 2 * 1024 * 1024;
static AUTH_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct BrokerToken {
    pub token: String,
    pub not_after_epoch: u64,
}

impl BrokerToken {
    pub fn is_valid_at(&self, now_epoch: u64) -> bool {
        !self.token.is_empty() && now_epoch.saturating_add(TTL_SKEW_SECS) < self.not_after_epoch
    }
}

pub fn relying_party_for_url(url: &str) -> String {
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .trim();
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split_once(']')
            .map(|(h, _)| format!("[{h}]"))
            .unwrap_or_else(|| host_port.to_owned())
            .to_ascii_lowercase()
    } else {
        host_port
            .split(':')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    if host.is_empty() {
        return "http://xboxlive.com".to_owned();
    }
    if host == "licensing.xboxlive.com" {
        return "http://licensing.xboxlive.com".to_owned();
    }
    if host == "xboxlive.com" || host.ends_with(".xboxlive.com") {
        return "http://xboxlive.com".to_owned();
    }
    if host == "playfabapi.com" || host.ends_with(".playfabapi.com") {
        return "http://playfab.xboxlive.com/".to_owned();
    }
    format!("https://{host}/")
}

pub fn extract_path_and_query(url: &str) -> String {
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let no_frag = after_scheme.split('#').next().unwrap_or(after_scheme);
    match no_frag.find(['/', '?']) {
        Some(idx) => {
            let tail = &no_frag[idx..];
            if tail.starts_with('?') {
                format!("/{tail}")
            } else {
                tail.to_owned()
            }
        }
        None => "/".to_owned(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedAuthRequest {
    pub method: String,
    pub url: String,
    pub body: Vec<u8>,
}

pub fn parse_auth_request(raw: &[u8]) -> Option<ParsedAuthRequest> {
    let sep = raw.windows(2).position(|w| w == b"\n\n")?;
    let header_text = std::str::from_utf8(&raw[..sep]).ok()?;
    let mut lines = header_text.lines();
    if lines.next()?.trim() != AUTH_REQ_HEADER {
        return None;
    }
    let mut method = String::new();
    let mut url = String::new();
    let mut body_len = 0usize;
    for line in lines {
        if let Some(v) = line.strip_prefix("method=") {
            method = v.trim().to_owned();
        } else if let Some(v) = line.strip_prefix("url=") {
            url = v.trim().to_owned();
        } else if let Some(v) = line.strip_prefix("body_len=") {
            body_len = v.trim().parse().ok()?;
        }
    }
    if method.is_empty() || url.is_empty() {
        return None;
    }
    let body_start = sep + 2;
    let body_end = body_start.saturating_add(body_len).min(raw.len());
    Some(ParsedAuthRequest {
        method,
        url,
        body: raw[body_start..body_end].to_vec(),
    })
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub type TokenFetcher = Box<dyn Fn(&str) -> Result<BrokerToken, String> + Send + Sync>;

struct BrokerInner {
    cache: HashMap<String, BrokerToken>,
    fallback_token: Option<String>,
    fetcher: TokenFetcher,
    signer: Option<XblRequestSigner>,
    nsal: NsalTable,
}

impl BrokerInner {
    fn relying_party_for(&self, url: &str) -> String {
        self.nsal
            .resolve_relying_party(url)
            .map(str::to_owned)
            .unwrap_or_else(|| relying_party_for_url(url))
    }

    fn resolve_token(&mut self, relying_party: &str, now: u64) -> (i32, String) {
        if let Some(entry) = self.cache.get(relying_party) {
            if entry.is_valid_at(now) {
                return (0, entry.token.clone());
            }
        }
        match (self.fetcher)(relying_party) {
            Ok(tok) if !tok.token.is_empty() => {
                let value = tok.token.clone();
                self.cache.insert(relying_party.to_owned(), tok);
                (0, value)
            }
            _ => {
                if relying_party == "http://xboxlive.com" {
                    if let Some(ref fb) = self.fallback_token {
                        if !fb.is_empty() {
                            return (0, fb.clone());
                        }
                    }
                }
                (0x8923_5107_u32 as i32, String::new())
            }
        }
    }

    fn handle_request(&mut self, req: &ParsedAuthRequest, now: u64) -> (i32, String, String) {
        let rp = self.relying_party_for(&req.url);
        let (status, token) = self.resolve_token(&rp, now);
        if status < 0 {
            return (status, String::new(), String::new());
        }
        let signature = if let Some(ref signer) = self.signer {
            let path_q = extract_path_and_query(&req.url);
            signer
                .sign_request(&req.method, &path_q, &token, &req.body)
                .unwrap_or_default()
        } else {
            String::new()
        };
        (0, token, signature)
    }
}

fn write_response_atomic(
    auth_dir: &Path,
    id: &str,
    status: i32,
    token: &str,
    signature: &str,
) -> io::Result<()> {
    let tmp = auth_dir.join(format!("resp_{id}.tmp"));
    let dst = auth_dir.join(format!("resp_{id}.resp"));
    let payload = format!(
        "status={:08x}\ntoken={}\nsignature={}\n",
        status as u32, token, signature
    );
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(payload.as_bytes())?;
    f.flush()?;
    drop(f);
    fs::rename(&tmp, &dst)?;
    Ok(())
}

fn cleanup_stale_auth_dirs(temp_dir: &Path) {
    let Ok(entries) = fs::read_dir(temp_dir) else {
        return;
    };
    let my_uid = unsafe { libc::geteuid() };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(name) = fname.to_str() else {
            continue;
        };
        let Some(rest) = name.strip_prefix("krait-auth-") else {
            continue;
        };
        let Some((pid_str, _)) = rest.split_once('-') else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<i32>() else {
            continue;
        };
        if pid <= 1 {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.is_dir() || meta.uid() != my_uid {
            continue;
        }
        let rc = unsafe { libc::kill(pid, 0) };
        if rc == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn create_unique_auth_dir(temp_dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(temp_dir)?;
    cleanup_stale_auth_dirs(temp_dir);
    let pid = std::process::id();
    for _ in 0..32 {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = AUTH_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = temp_dir.join(format!("krait-auth-{pid}-{stamp}-{seq}"));
        match DirBuilder::new().mode(0o700).create(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "failed to create unique auth broker directory",
    ))
}

fn read_request_capped(path: &Path) -> Result<Option<Vec<u8>>, io::Error> {
    let f = File::open(path)?;
    let mut raw = Vec::new();
    f.take(MAX_AUTH_REQ_BYTES + 1).read_to_end(&mut raw)?;
    if raw.len() as u64 > MAX_AUTH_REQ_BYTES {
        return Ok(None);
    }
    Ok(Some(raw))
}

fn process_mailbox_once(auth_dir: &Path, inner: &Arc<Mutex<BrokerInner>>) -> bool {
    let Ok(entries) = fs::read_dir(auth_dir) else {
        return false;
    };
    let mut handled_any = false;
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() || !ft.is_file() {
            continue;
        }
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(rest) = fname.strip_prefix("req_") else {
            continue;
        };
        let Some(id) = rest.strip_suffix(".req") else {
            continue;
        };
        if id.is_empty() || id.contains('/') || id.contains('\\') {
            continue;
        }
        handled_any = true;
        let raw_opt = match read_request_capped(&path) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let _ = fs::remove_file(&path);
        let Some(raw) = raw_opt else {
            let _ = write_response_atomic(auth_dir, id, 0x8007_0057_u32 as i32, "", "");
            continue;
        };
        let Some(req) = parse_auth_request(&raw) else {
            let _ = write_response_atomic(auth_dir, id, 0x8007_0057_u32 as i32, "", "");
            continue;
        };
        let (status, token, signature) = {
            let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.handle_request(&req, now_epoch_secs())
        };
        let _ = write_response_atomic(auth_dir, id, status, &token, &signature);
    }
    handled_any
}

pub struct AuthBrokerHandle {
    auth_dir: PathBuf,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl AuthBrokerHandle {
    pub fn start(
        temp_dir: &Path,
        initial_session: Option<&XodusSession>,
        enable_signing: bool,
    ) -> io::Result<Self> {
        Self::start_for_title(temp_dir, initial_session, None, None, enable_signing)
    }

    pub fn start_for_title(
        temp_dir: &Path,
        initial_session: Option<&XodusSession>,
        msa_app_id: Option<String>,
        title_id: Option<String>,
        enable_signing: bool,
    ) -> io::Result<Self> {
        let fallback_token = initial_session
            .map(|s| s.token.clone())
            .filter(|t| !t.is_empty());
        let mut initial_cache = HashMap::new();
        if let Some(sess) = initial_session {
            if !sess.token.is_empty() {
                let exp = sess
                    .not_after_epoch
                    .unwrap_or_else(|| now_epoch_secs() + DEFAULT_FALLBACK_TTL_SECS);
                initial_cache.insert(
                    "http://xboxlive.com".to_owned(),
                    BrokerToken {
                        token: sess.token.clone(),
                        not_after_epoch: exp,
                    },
                );
            }
        }
        let tid_u32 = title_id
            .as_deref()
            .and_then(title_id_to_u32)
            .filter(|&t| t != 0);
        let initial_xbl_tok = fallback_token.clone();
        let fetcher: TokenFetcher = Box::new(move |rp: &str| {
            let sess =
                fetch_xodus_xsts_session_for_title(rp, msa_app_id.as_deref(), title_id.as_deref())?;
            let exp = sess
                .not_after_epoch
                .unwrap_or_else(|| now_epoch_secs() + DEFAULT_FALLBACK_TTL_SECS);
            Ok(BrokerToken {
                token: sess.token,
                not_after_epoch: exp,
            })
        });
        let signer = if enable_signing {
            XblRequestSigner::generate().ok()
        } else {
            None
        };
        Self::start_internal(
            temp_dir,
            initial_cache,
            fallback_token,
            fetcher,
            signer,
            Some((tid_u32, initial_xbl_tok)),
        )
    }

    pub fn start_with_parts(
        temp_dir: &Path,
        initial_cache: HashMap<String, BrokerToken>,
        fallback_token: Option<String>,
        fetcher: TokenFetcher,
        signer: Option<XblRequestSigner>,
    ) -> io::Result<Self> {
        Self::start_internal(
            temp_dir,
            initial_cache,
            fallback_token,
            fetcher,
            signer,
            None,
        )
    }

    fn start_internal(
        temp_dir: &Path,
        initial_cache: HashMap<String, BrokerToken>,
        fallback_token: Option<String>,
        fetcher: TokenFetcher,
        signer: Option<XblRequestSigner>,
        nsal_fetch: Option<(Option<u32>, Option<String>)>,
    ) -> io::Result<Self> {
        let auth_dir = create_unique_auth_dir(temp_dir)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let dir_bg = auth_dir.clone();
        let inner = Arc::new(Mutex::new(BrokerInner {
            cache: initial_cache,
            fallback_token,
            fetcher,
            signer,
            nsal: NsalTable::default(),
        }));
        let nsal_ready = if let Some((tid_u32, xbl_tok)) = nsal_fetch {
            let ready_pair = Arc::new((Mutex::new(false), Condvar::new()));
            let ready_bg = Arc::clone(&ready_pair);
            let inner_nsal = Arc::clone(&inner);
            thread::spawn(move || {
                let table = NsalTable::fetch(tid_u32, xbl_tok.as_deref());
                inner_nsal.lock().unwrap_or_else(|e| e.into_inner()).nsal = table;
                let (lock, cvar) = &*ready_bg;
                *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
                cvar.notify_all();
            });
            Some(ready_pair)
        } else {
            None
        };
        let worker = thread::spawn(move || {
            if let Some(ref ready_pair) = nsal_ready {
                let deadline = Instant::now() + Duration::from_millis(1500);
                let (lock, cvar) = &**ready_pair;
                let mut ready = lock.lock().unwrap_or_else(|e| e.into_inner());
                while !*ready && !stop_bg.load(Ordering::Acquire) {
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    let wait = Duration::from_millis(50).min(deadline - now);
                    let (guard, _) = cvar
                        .wait_timeout(ready, wait)
                        .unwrap_or_else(|e| e.into_inner());
                    ready = guard;
                }
            }
            let mut idle_sleep = Duration::from_millis(2);
            while !stop_bg.load(Ordering::Acquire) {
                if process_mailbox_once(&dir_bg, &inner) {
                    idle_sleep = Duration::from_millis(2);
                } else {
                    thread::sleep(idle_sleep);
                    idle_sleep = (idle_sleep * 2).min(Duration::from_millis(50));
                }
            }
        });
        Ok(Self {
            auth_dir,
            stop,
            worker: Some(worker),
        })
    }

    pub fn auth_dir(&self) -> &Path {
        &self.auth_dir
    }

    pub fn stop_and_join(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        let _ = fs::remove_dir_all(&self.auth_dir);
    }
}

impl Drop for AuthBrokerHandle {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn maps_urls_to_relying_parties_and_paths() {
        assert_eq!(
            relying_party_for_url("wss://rta.xboxlive.com/connect"),
            "http://xboxlive.com"
        );
        assert_eq!(
            relying_party_for_url(
                "https://achievements.xboxlive.com/users/xuid(1)/achievements?titleId=2"
            ),
            "http://xboxlive.com"
        );
        assert_eq!(
            relying_party_for_url("https://licensing.xboxlive.com/v1/licenses"),
            "http://licensing.xboxlive.com"
        );
        assert_eq!(
            relying_party_for_url("https://title.playfabapi.com/Client/Login"),
            "http://playfab.xboxlive.com/"
        );
        assert_eq!(
            relying_party_for_url("https://api.example.org:8443/v2/auth?x=1"),
            "https://api.example.org/"
        );
        assert_eq!(
            extract_path_and_query("https://api.example.org/v2/auth?x=1"),
            "/v2/auth?x=1"
        );
        assert_eq!(extract_path_and_query("https://api.example.org"), "/");
    }

    #[test]
    fn nsal_overrides_default_relying_party_mapping() {
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_ref = Arc::clone(&seen);
        let fetcher: TokenFetcher = Box::new(move |rp: &str| {
            seen_ref.lock().unwrap().push(rp.to_owned());
            Ok(BrokerToken {
                token: "XBL3.0 x=u;tok".to_owned(),
                not_after_epoch: 9999,
            })
        });
        let doc = NsalTable::parse_json(
            r#"{"EndPoints":[{"Protocol":"https","Host":"partner.example.org","HostType":"fqdn","RelyingParty":"rp://partner.example.org/","TokenType":"JWT"}]}"#,
        )
        .unwrap();
        let mut inner = BrokerInner {
            cache: HashMap::new(),
            fallback_token: None,
            fetcher,
            signer: None,
            nsal: NsalTable::from_endpoints(doc.end_points, Vec::new()),
        };
        let req = ParsedAuthRequest {
            method: "GET".to_owned(),
            url: "https://partner.example.org".to_owned(),
            body: Vec::new(),
        };
        let (hr, tok, _) = inner.handle_request(&req, 100);
        assert_eq!(hr, 0);
        assert_eq!(tok, "XBL3.0 x=u;tok");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["rp://partner.example.org/".to_owned()]
        );
    }

    #[test]
    fn third_party_relying_party_does_not_fall_back_to_xboxlive_token() {
        let fetcher: TokenFetcher = Box::new(|rp: &str| Err(format!("boom for {rp}")));
        let mut inner = BrokerInner {
            cache: HashMap::new(),
            fallback_token: Some("XBL3.0 x=u;xbl_tok".to_owned()),
            fetcher,
            signer: None,
            nsal: NsalTable::default(),
        };
        let (xbl_hr, xbl_tok) = inner.resolve_token("http://xboxlive.com", 100);
        assert_eq!(xbl_hr, 0);
        assert_eq!(xbl_tok, "XBL3.0 x=u;xbl_tok");

        let (other_hr, other_tok) = inner.resolve_token("rp://partner.example.org/", 100);
        assert_eq!(other_hr, 0x8923_5107_u32 as i32);
        assert!(other_tok.is_empty());
    }

    #[test]
    fn mailbox_roundtrip_caches_tokens_signs_and_cleans_up() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("krait_auth_broker_test_{stamp}"));
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);
        let fetcher: TokenFetcher = Box::new(move |rp: &str| {
            calls_ref.fetch_add(1, Ordering::SeqCst);
            Ok(BrokerToken {
                token: format!("XBL3.0 x=u;tok_for_{rp}"),
                not_after_epoch: now_epoch_secs() + 3600,
            })
        });
        let signer = XblRequestSigner::generate().unwrap();
        let pub_bytes = signer.public_key_bytes().to_vec();
        let mut broker = AuthBrokerHandle::start_with_parts(
            &temp_dir,
            HashMap::new(),
            None,
            fetcher,
            Some(signer),
        )
        .unwrap();
        let auth_dir = broker.auth_dir().to_path_buf();

        // Send two requests targeting the same relying party to verify caching.
        let body = b"{\"ok\":true}";
        for seq in [1u32, 2u32] {
            let req = format!(
                "{AUTH_REQ_HEADER}\nmethod=POST\nurl=https://userstats.xboxlive.com/batch?op=read\nbody_len={}\n\n",
                body.len()
            );
            let mut full = req.into_bytes();
            full.extend_from_slice(body);
            fs::write(auth_dir.join(format!("req_{seq}.req")), full).unwrap();

            let resp_path = auth_dir.join(format!("resp_{seq}.resp"));
            let mut resp = String::new();
            for _ in 0..200 {
                if let Ok(text) = fs::read_to_string(&resp_path) {
                    resp = text;
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            assert!(resp.contains("status=00000000\n"), "resp={resp}");
            let tok = resp
                .lines()
                .find_map(|l| l.strip_prefix("token="))
                .unwrap_or("");
            let sig = resp
                .lines()
                .find_map(|l| l.strip_prefix("signature="))
                .unwrap_or("");
            assert_eq!(tok, "XBL3.0 x=u;tok_for_http://xboxlive.com");
            assert_eq!(sig.len(), 104);
            XblRequestSigner::verify_signature(
                &pub_bytes,
                sig,
                "POST",
                "/batch?op=read",
                tok,
                body,
            )
            .unwrap();
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        broker.stop_and_join();
        assert!(!auth_dir.exists());
        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn relying_party_and_path_handle_userinfo_ipv6_and_fragments() {
        let userinfo_url = format!("https://acct:{}@userstats.xboxlive.com:443/a#frag", "tok");
        assert_eq!(relying_party_for_url(&userinfo_url), "http://xboxlive.com");
        assert_eq!(
            relying_party_for_url("https://[2001:db8::1]:8443/api"),
            "https://[2001:db8::1]/"
        );
        assert_eq!(
            extract_path_and_query("https://example.org/v1/items?k=v#section"),
            "/v1/items?k=v"
        );
    }

    #[test]
    fn unique_auth_dirs_do_not_collide_and_oversized_requests_fail() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("krait_auth_unique_{stamp}"));
        let make_broker = || {
            let fetcher: TokenFetcher = Box::new(|_| Err("unused".to_owned()));
            AuthBrokerHandle::start_with_parts(&temp_dir, HashMap::new(), None, fetcher, None)
                .unwrap()
        };
        let mut b1 = make_broker();
        let mut b2 = make_broker();
        assert_ne!(b1.auth_dir(), b2.auth_dir());
        assert_eq!(fs::metadata(b1.auth_dir()).unwrap().mode() & 0o777, 0o700);

        let oversized = vec![b'A'; (MAX_AUTH_REQ_BYTES as usize) + 16];
        fs::write(b1.auth_dir().join("req_big.req"), oversized).unwrap();
        let resp_path = b1.auth_dir().join("resp_big.resp");
        let mut resp = String::new();
        for _ in 0..200 {
            if let Ok(text) = fs::read_to_string(&resp_path) {
                resp = text;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(resp.contains("status=80070057"), "resp={resp}");
        b1.stop_and_join();
        b2.stop_and_join();
        let _ = fs::remove_dir_all(&temp_dir);
    }
}
