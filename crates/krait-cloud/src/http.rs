// SPDX-License-Identifier: GPL-3.0-only

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_REDIRECTS: usize = 5;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_INTERIM_RESPONSES: usize = 8;
const DEFAULT_MAX_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub timeout_ms: u64,
    pub max_response_bytes: usize,
}

impl HttpRequest {
    pub fn new(method: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout_ms: 15_000,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn body(mut self, bytes: Vec<u8>) -> Self {
        self.body = bytes;
        self
    }

    pub fn max_response_bytes(mut self, limit: usize) -> Self {
        self.max_response_bytes = limit;
        self
    }
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone)]
struct ParsedUrl {
    scheme: String,
    host: String,
    port: u16,
    target: String,
}

fn is_http_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn validate_token(label: &str, value: &str) -> Result<(), String> {
    if value.is_empty() || !value.bytes().all(is_http_tchar) {
        return Err(format!("invalid HTTP {label}"));
    }
    Ok(())
}

fn validate_header_value(value: &str) -> Result<(), String> {
    if value
        .bytes()
        .any(|b| b == b'\r' || b == b'\n' || b == 0 || (b < 0x20 && b != b'\t') || b == 0x7F)
    {
        return Err("invalid control character in HTTP header value".to_owned());
    }
    Ok(())
}

fn parse_url(raw: &str) -> Result<ParsedUrl, String> {
    let (scheme, rest) = raw
        .split_once("://")
        .ok_or_else(|| format!("invalid URL (missing scheme): {raw}"))?;
    let scheme_lower = scheme.to_ascii_lowercase();
    let default_port = match scheme_lower.as_str() {
        "http" => 80u16,
        "https" => 443u16,
        _ => return Err(format!("unsupported URL scheme: {scheme}")),
    };

    let (authority, path_and_query) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.contains('@') || authority.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return Err(format!("invalid authority in URL: {raw}"));
    }
    let path_clean = path_and_query.split('#').next().unwrap_or("/").to_owned();
    let target = if path_clean.is_empty() {
        "/".to_owned()
    } else if path_clean.starts_with('?') {
        format!("/{path_clean}")
    } else {
        path_clean
    };
    if target.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return Err(format!("invalid characters in URL target: {raw}"));
    }

    let (host, port) = if authority.starts_with('[') {
        let close = authority
            .find(']')
            .ok_or_else(|| format!("invalid IPv6 host in URL: {raw}"))?;
        let host_inner = authority[1..close].to_owned();
        let after = &authority[close + 1..];
        let port = if after.is_empty() {
            default_port
        } else if let Some(pstr) = after.strip_prefix(':') {
            pstr.parse::<u16>()
                .map_err(|_| format!("invalid port in URL: {raw}"))?
        } else {
            return Err(format!("invalid IPv6 authority suffix in URL: {raw}"));
        };
        (host_inner, port)
    } else if let Some((h, pstr)) = authority.rsplit_once(':') {
        let port = pstr
            .parse::<u16>()
            .map_err(|_| format!("invalid port in URL: {raw}"))?;
        (h.to_owned(), port)
    } else {
        (authority.to_owned(), default_port)
    };

    if host.is_empty() || port == 0 {
        return Err(format!("invalid host or port in URL: {raw}"));
    }

    Ok(ParsedUrl {
        scheme: scheme_lower,
        host,
        port,
        target,
    })
}

fn format_host_header(parsed: &ParsedUrl) -> String {
    let default_port = if parsed.scheme == "https" { 443 } else { 80 };
    let host_part = if parsed.host.contains(':') {
        format!("[{}]", parsed.host)
    } else {
        parsed.host.clone()
    };
    if parsed.port == default_port {
        host_part
    } else {
        format!("{host_part}:{}", parsed.port)
    }
}

fn resolve_redirect(base: &ParsedUrl, location: &str) -> Result<String, String> {
    let trimmed = location.trim();
    let bytes = trimmed.as_bytes();
    if bytes
        .get(..7)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"http://"))
        || bytes
            .get(..8)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"https://"))
    {
        return Ok(trimmed.to_owned());
    }
    // Reject explicit non-HTTP(S) schemes before relative resolution.
    if let Some(colon) = bytes.iter().position(|&b| b == b':') {
        let before_delim = bytes[..colon]
            .iter()
            .all(|&b| b != b'/' && b != b'?' && b != b'#');
        if before_delim && colon > 0 {
            let scheme = &bytes[..colon];
            let valid_scheme = scheme[0].is_ascii_alphabetic()
                && scheme
                    .iter()
                    .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
            if valid_scheme {
                return Err(format!(
                    "unsupported redirect scheme in Location: {trimmed}"
                ));
            }
        }
    }
    if trimmed.starts_with("//") {
        return Ok(format!("{}:{trimmed}", base.scheme));
    }
    let origin = format!("{}://{}", base.scheme, format_host_header(base));
    if trimmed.starts_with('/') {
        return Ok(format!("{origin}{trimmed}"));
    }
    let base_path = base.target.split('?').next().unwrap_or("/");
    if trimmed.starts_with('?') {
        return Ok(format!("{origin}{base_path}{trimmed}"));
    }
    let base_dir = match base_path.rfind('/') {
        Some(idx) => &base_path[..=idx],
        None => "/",
    };
    Ok(format!("{origin}{base_dir}{trimmed}"))
}

#[allow(deprecated)]
fn tls_config() -> Arc<ClientConfig> {
    static CFG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    Arc::clone(CFG.get_or_init(|| {
        let mut root_store = RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("default TLS protocol versions")
            .with_root_certificates(root_store)
            .with_no_client_auth();
        Arc::new(cfg)
    }))
}

pub type TlsStream = StreamOwned<ClientConnection, TcpStream>;

enum PooledStream {
    Plain(TcpStream),
    Tls(Box<TlsStream>),
}

impl PooledStream {
    fn set_timeouts(&self, timeout: Option<Duration>) {
        let tcp = match self {
            Self::Plain(s) => s,
            Self::Tls(t) => t.get_ref(),
        };
        let _ = tcp.set_read_timeout(timeout);
        let _ = tcp.set_write_timeout(timeout);
    }
}

impl Read for PooledStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(t) => t.read(buf),
        }
    }
}

impl Write for PooledStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(t) => t.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(t) => t.flush(),
        }
    }
}

type ConnPoolKey = (String, String, u16);

struct PooledEntry {
    stream: PooledStream,
    idle_since: Instant,
}

const MAX_POOLED_CONNS: usize = 8;
const POOL_IDLE_TTL: Duration = Duration::from_secs(30);

fn conn_pool() -> &'static Mutex<HashMap<ConnPoolKey, Vec<PooledEntry>>> {
    static POOL: OnceLock<Mutex<HashMap<ConnPoolKey, Vec<PooledEntry>>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

fn take_pooled_conn(key: &ConnPoolKey) -> Option<PooledStream> {
    let mut pool = conn_pool().lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let list = pool.get_mut(key)?;
    while let Some(entry) = list.pop() {
        if now.duration_since(entry.idle_since) < POOL_IDLE_TTL {
            return Some(entry.stream);
        }
    }
    None
}

fn return_pooled_conn(key: ConnPoolKey, stream: PooledStream) {
    let mut pool = conn_pool().lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    for entries in pool.values_mut() {
        entries.retain(|e| now.duration_since(e.idle_since) < POOL_IDLE_TTL);
    }
    pool.retain(|_, entries| !entries.is_empty());
    let total: usize = pool.values().map(Vec::len).sum();
    if total >= MAX_POOLED_CONNS {
        return;
    }
    pool.entry(key).or_default().push(PooledEntry {
        stream,
        idle_since: now,
    });
}

fn header_has_close(headers: &[(String, String)]) -> bool {
    headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("connection") && v.to_ascii_lowercase().contains("close")
    })
}

fn is_permanent_http_error(err: &str) -> bool {
    err.starts_with("DNS resolve failed")
        || err.starts_with("TLS ")
        || err.starts_with("invalid ")
        || err.starts_with("refusing HTTPS")
        || err.starts_with("unsupported ")
        || err.starts_with("HTTP Content-Length")
        || err.starts_with("HTTP response headers exceeded")
        || err.starts_with("HTTP response body exceeded")
}

fn is_stale_conn_error(err: &str) -> bool {
    err.contains("connection closed before HTTP headers completed")
        || err.contains("Broken pipe")
        || err.contains("Connection reset")
        || err.contains("unexpected end of file")
}

pub fn connect_tls(host: &str, tcp: TcpStream) -> Result<TlsStream, String> {
    let server_name = ServerName::try_from(host.to_owned())
        .map_err(|_| format!("invalid TLS server name: {host}"))?;
    let conn = ClientConnection::new(tls_config(), server_name)
        .map_err(|e| format!("TLS initialization failed: {e}"))?;
    Ok(StreamOwned::new(conn, tcp))
}

fn read_more<S: Read>(
    stream: &mut S,
    buf: &mut Vec<u8>,
    deadline: Instant,
    max_buf_bytes: usize,
) -> Result<usize, String> {
    let mut tmp = [0u8; 4096];
    loop {
        if Instant::now() >= deadline {
            return Err("HTTP request deadline exceeded".to_owned());
        }
        match stream.read(&mut tmp) {
            Ok(n) => {
                if buf.len().saturating_add(n) > max_buf_bytes {
                    return Err("HTTP response exceeded maximum allowed buffer size".to_owned());
                }
                buf.extend_from_slice(&tmp[..n]);
                return Ok(n);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("HTTP read error: {e}")),
        }
    }
}

fn read_chunked_body<S: Read>(
    stream: &mut S,
    initial: Vec<u8>,
    deadline: Instant,
    max_body_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut raw = initial;
    let mut pos = 0usize;
    let mut out = Vec::new();
    let max_raw_window = max_body_bytes.saturating_add(MAX_HEADER_BYTES);

    loop {
        let line_end = loop {
            if let Some(rel) = raw[pos..].windows(2).position(|w| w == b"\r\n") {
                break pos + rel;
            }
            if raw.len().saturating_sub(pos) > MAX_HEADER_BYTES {
                return Err("chunked transfer line exceeded maximum size".to_owned());
            }
            if read_more(stream, &mut raw, deadline, max_raw_window)? == 0 {
                return Err("truncated chunked transfer header".to_owned());
            }
        };
        let line = String::from_utf8_lossy(&raw[pos..line_end]);
        let size_token = line.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(size_token, 16)
            .map_err(|_| format!("invalid chunk length: {size_token}"))?;
        pos = line_end + 2;

        if chunk_len == 0 {
            let mut trailer_bytes = 0usize;
            // Read optional trailer headers until the empty CRLF terminator line.
            loop {
                let tr_end = loop {
                    if let Some(rel) = raw[pos..].windows(2).position(|w| w == b"\r\n") {
                        break pos + rel;
                    }
                    if trailer_bytes.saturating_add(raw.len().saturating_sub(pos))
                        > MAX_HEADER_BYTES
                    {
                        return Err("chunked transfer trailers exceeded maximum size".to_owned());
                    }
                    if read_more(stream, &mut raw, deadline, max_raw_window)? == 0 {
                        return Ok(out);
                    }
                };
                if tr_end == pos {
                    return Ok(out);
                }
                trailer_bytes = trailer_bytes.saturating_add(tr_end - pos + 2);
                if trailer_bytes > MAX_HEADER_BYTES {
                    return Err("chunked transfer trailers exceeded maximum size".to_owned());
                }
                pos = tr_end + 2;
            }
        }

        if out.len().saturating_add(chunk_len) > max_body_bytes {
            return Err(format!(
                "chunked HTTP body exceeded limit of {max_body_bytes} bytes"
            ));
        }

        let needed = pos
            .checked_add(chunk_len)
            .and_then(|v| v.checked_add(2))
            .ok_or_else(|| "chunked transfer length overflow".to_owned())?;
        while raw.len() < needed {
            if read_more(stream, &mut raw, deadline, max_raw_window)? == 0 {
                return Err("truncated chunked transfer body".to_owned());
            }
        }
        out.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
        if &raw[pos..pos + 2] != b"\r\n" {
            return Err("missing CRLF terminator after chunk data".to_owned());
        }
        pos += 2;
        if pos > 65_536 && pos * 2 >= raw.len() {
            raw.drain(..pos);
            pos = 0;
        }
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn parse_status_and_headers(raw_head: &[u8]) -> Result<(u16, Vec<(String, String)>), String> {
    let head_str = std::str::from_utf8(raw_head)
        .map_err(|_| "HTTP response headers are not valid UTF-8".to_owned())?;
    let mut lines = head_str.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "empty HTTP response".to_owned())?;
    let mut parts = status_line.split_whitespace();
    let _version = parts.next();
    let code_str = parts
        .next()
        .ok_or_else(|| format!("malformed HTTP status line: {status_line}"))?;
    let status = code_str
        .parse::<u16>()
        .map_err(|_| format!("invalid HTTP status code: {code_str}"))?;

    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    Ok((status, headers))
}

fn read_http_response(
    stream: &mut PooledStream,
    method: &str,
    deadline: Instant,
    max_body_bytes: usize,
) -> Result<(HttpResponse, bool), String> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let mut interim_count = 0usize;
    let (status, headers, body_already) = loop {
        let header_end = loop {
            if let Some(pos) = find_header_end(&buf) {
                break pos;
            }
            if buf.len() >= MAX_HEADER_BYTES {
                return Err("HTTP response headers exceeded maximum size".to_owned());
            }
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                return Err("HTTP request deadline exceeded".to_owned());
            };
            if rem.is_zero() {
                return Err("HTTP request deadline exceeded".to_owned());
            }
            stream.set_timeouts(Some(rem));
            match stream.read(&mut tmp) {
                Ok(0) => return Err("connection closed before HTTP headers completed".to_owned()),
                Ok(n) => {
                    if buf.len().saturating_add(n) > MAX_HEADER_BYTES.saturating_add(4096) {
                        return Err("HTTP response headers exceeded maximum size".to_owned());
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("HTTP read error: {e}")),
            }
        };
        if header_end > MAX_HEADER_BYTES {
            return Err("HTTP response headers exceeded maximum size".to_owned());
        }

        let (status, headers) = parse_status_and_headers(&buf[..header_end])?;
        let rest = buf[header_end + 4..].to_vec();
        // Skip interim 1xx responses (e.g., 100 Continue) except 101 Switching Protocols.
        if (100..200).contains(&status) && status != 101 {
            interim_count += 1;
            if interim_count > MAX_INTERIM_RESPONSES {
                return Err("too many interim 1xx HTTP responses".to_owned());
            }
            buf = rest;
            continue;
        }
        break (status, headers, rest);
    };

    let resp_wants_close = header_has_close(&headers);
    if method.eq_ignore_ascii_case("HEAD")
        || status == 204
        || status == 304
        || (100..200).contains(&status)
    {
        return Ok((
            HttpResponse {
                status,
                headers,
                body: Vec::new(),
            },
            !resp_wants_close && status != 101,
        ));
    }

    let is_chunked = headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked")
    });
    let content_length = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok());

    let (body, clean_framing) = if is_chunked {
        (
            read_chunked_body(stream, body_already, deadline, max_body_bytes)?,
            true,
        )
    } else if let Some(expected) = content_length {
        if expected > max_body_bytes {
            return Err(format!(
                "HTTP Content-Length {expected} exceeded limit of {max_body_bytes} bytes"
            ));
        }
        let mut raw = body_already;
        while raw.len() < expected {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                return Err("HTTP request deadline exceeded".to_owned());
            };
            if rem.is_zero() {
                return Err("HTTP request deadline exceeded".to_owned());
            }
            stream.set_timeouts(Some(rem));
            match stream.read(&mut tmp) {
                Ok(0) => {
                    return Err(format!(
                        "truncated HTTP body: expected {expected} bytes, got {}",
                        raw.len()
                    ));
                }
                Ok(n) => {
                    let take = n.min(expected - raw.len());
                    raw.extend_from_slice(&tmp[..take]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("HTTP body read error: {e}")),
            }
        }
        raw.truncate(expected);
        (raw, true)
    } else {
        let mut raw = body_already;
        if raw.len() > max_body_bytes {
            return Err(format!(
                "HTTP response body exceeded limit of {max_body_bytes} bytes"
            ));
        }
        loop {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                return Err("HTTP request deadline exceeded".to_owned());
            };
            if rem.is_zero() {
                return Err("HTTP request deadline exceeded".to_owned());
            }
            stream.set_timeouts(Some(rem));
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => {
                    if raw.len().saturating_add(n) > max_body_bytes {
                        return Err(format!(
                            "HTTP response body exceeded limit of {max_body_bytes} bytes"
                        ));
                    }
                    raw.extend_from_slice(&tmp[..n]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("HTTP EOF read error: {e}")),
            }
        }
        (raw, false)
    };

    Ok((
        HttpResponse {
            status,
            headers,
            body,
        },
        clean_framing && !resp_wants_close,
    ))
}

fn write_http_request<S: Write>(
    stream: &mut S,
    parsed: &ParsedUrl,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<(), String> {
    validate_token("method", method)?;
    if parsed.target.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return Err("invalid control character in HTTP target".to_owned());
    }
    if parsed.host.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return Err("invalid control character in HTTP host".to_owned());
    }
    for (k, v) in headers {
        validate_token("header name", k)?;
        validate_header_value(v)?;
    }

    let mut head = String::new();
    head.push_str(&format!("{method} {} HTTP/1.1\r\n", parsed.target));

    let has_host = headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host"));
    if !has_host {
        head.push_str(&format!("Host: {}\r\n", format_host_header(parsed)));
    }
    let has_conn = headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("connection"));
    if !has_conn {
        head.push_str("Connection: keep-alive\r\n");
    }
    let has_ua = headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("user-agent"));
    if !has_ua {
        head.push_str("User-Agent: Krait-Cloud/1.0\r\n");
    }
    let has_cl = headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("content-length"));
    if !has_cl && (!body.is_empty() || matches!(method, "PUT" | "POST")) {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");

    stream
        .write_all(head.as_bytes())
        .map_err(|e| format!("HTTP header write error: {e}"))?;
    if !body.is_empty() {
        stream
            .write_all(body)
            .map_err(|e| format!("HTTP body write error: {e}"))?;
    }
    stream
        .flush()
        .map_err(|e| format!("HTTP flush error: {e}"))?;
    Ok(())
}

fn connect_fresh_stream(parsed: &ParsedUrl, deadline: Instant) -> Result<PooledStream, String> {
    let addrs = (parsed.host.as_str(), parsed.port)
        .to_socket_addrs()
        .map_err(|e| {
            format!(
                "DNS resolve failed for {}:{}: {e}",
                parsed.host, parsed.port
            )
        })?;
    let mut last_err = None;
    let mut connected = None;
    for addr in addrs {
        let rem = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| "HTTP request deadline exceeded".to_owned())?;
        match TcpStream::connect_timeout(&addr, rem) {
            Ok(s) => {
                connected = Some(s);
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let tcp = connected.ok_or_else(|| {
        let msg = last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "no addresses resolved".to_owned());
        format!(
            "TCP connect failed for {}:{}: {msg}",
            parsed.host, parsed.port
        )
    })?;
    let rem = deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| "HTTP request deadline exceeded".to_owned())?;
    let _ = tcp.set_read_timeout(Some(rem));
    let _ = tcp.set_write_timeout(Some(rem));

    if parsed.scheme == "https" {
        let tls = connect_tls(&parsed.host, tcp)?;
        Ok(PooledStream::Tls(Box::new(tls)))
    } else {
        Ok(PooledStream::Plain(tcp))
    }
}

fn send_once(
    parsed: &ParsedUrl,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout_ms: u64,
    max_response_bytes: usize,
) -> Result<HttpResponse, String> {
    let timeout = Duration::from_millis(timeout_ms.max(1));
    let deadline = Instant::now() + timeout;
    let req_wants_close = header_has_close(headers);
    let key = (
        parsed.scheme.clone(),
        parsed.host.to_ascii_lowercase(),
        parsed.port,
    );

    for attempt in 0..2 {
        let (mut stream, reused) = if attempt == 0 && !req_wants_close {
            if let Some(s) = take_pooled_conn(&key) {
                if let Some(rem) = deadline
                    .checked_duration_since(Instant::now())
                    .filter(|d| !d.is_zero())
                {
                    s.set_timeouts(Some(rem));
                }
                (s, true)
            } else {
                (connect_fresh_stream(parsed, deadline)?, false)
            }
        } else {
            (connect_fresh_stream(parsed, deadline)?, false)
        };

        let write_res = write_http_request(&mut stream, parsed, method, headers, body);
        if let Err(e) = write_res {
            if reused && attempt == 0 && is_stale_conn_error(&e) {
                continue;
            }
            return Err(e);
        }
        match read_http_response(&mut stream, method, deadline, max_response_bytes) {
            Ok((resp, reusable)) => {
                if reusable && !req_wants_close {
                    return_pooled_conn(key, stream);
                }
                return Ok(resp);
            }
            Err(e) => {
                if reused && attempt == 0 && is_stale_conn_error(&e) {
                    continue;
                }
                return Err(e);
            }
        }
    }
    Err("HTTP request failed".to_owned())
}

fn same_origin(a: &ParsedUrl, b: &ParsedUrl) -> bool {
    a.scheme == b.scheme && a.host.eq_ignore_ascii_case(&b.host) && a.port == b.port
}

fn retry_after_delay(resp: &HttpResponse, attempt: u32) -> Duration {
    if let Some(secs) = resp
        .header("retry-after")
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        return Duration::from_secs(secs.min(3));
    }
    Duration::from_millis(150 * u64::from(attempt + 1))
}

pub fn send(req: &HttpRequest) -> Result<HttpResponse, String> {
    let mut url = req.url.clone();
    let mut method = req.method.clone();
    let mut body = req.body.clone();
    let mut active_headers = req.headers.clone();

    for _ in 0..=MAX_REDIRECTS {
        let parsed = parse_url(&url)?;
        let is_idempotent =
            method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD");
        let max_attempts = if is_idempotent { 3u32 } else { 1u32 };
        let mut last_err = None;
        let mut maybe_resp = None;
        for attempt in 0..max_attempts {
            match send_once(
                &parsed,
                &method,
                &active_headers,
                &body,
                req.timeout_ms,
                req.max_response_bytes,
            ) {
                Ok(resp) => {
                    if is_idempotent
                        && matches!(resp.status, 429 | 503)
                        && attempt + 1 < max_attempts
                    {
                        std::thread::sleep(retry_after_delay(&resp, attempt));
                        continue;
                    }
                    maybe_resp = Some(resp);
                    break;
                }
                Err(e) => {
                    let permanent = is_permanent_http_error(&e);
                    last_err = Some(e);
                    if !permanent && attempt + 1 < max_attempts {
                        std::thread::sleep(Duration::from_millis(150 * u64::from(attempt + 1)));
                    } else {
                        break;
                    }
                }
            }
        }
        let resp = match maybe_resp {
            Some(r) => r,
            None => return Err(last_err.unwrap_or_else(|| "HTTP request failed".to_owned())),
        };
        if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            if let Some(loc) = resp.header("location") {
                let next_url = resolve_redirect(&parsed, loc)?;
                let next_parsed = parse_url(&next_url)?;
                if parsed.scheme == "https" && next_parsed.scheme == "http" {
                    return Err("refusing HTTPS to HTTP redirect downgrade".to_owned());
                }
                let cross_origin = !same_origin(&parsed, &next_parsed);
                let target_changed = next_parsed.target != parsed.target;
                active_headers.retain(|(k, _)| {
                    let lk = k.to_ascii_lowercase();
                    if (cross_origin || target_changed) && lk == "signature" {
                        return false;
                    }
                    !(cross_origin
                        && matches!(
                            lk.as_str(),
                            "authorization" | "cookie" | "proxy-authorization" | "host"
                        ))
                });
                url = next_url;
                let convert_to_get = resp.status == 303
                    || (matches!(resp.status, 301 | 302) && method.eq_ignore_ascii_case("POST"));
                if convert_to_get {
                    method = "GET".to_owned();
                    body.clear();
                    active_headers.retain(|(k, _)| {
                        !matches!(
                            k.to_ascii_lowercase().as_str(),
                            "content-length" | "content-type" | "transfer-encoding"
                        )
                    });
                }
                continue;
            }
        }
        return Ok(resp);
    }
    Err("too many HTTP redirects".to_owned())
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let (chunks, rem) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
    }
    match rem.len() {
        1 => {
            let n = (rem[0] as u32) << 16;
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

pub fn percent_encode_segment(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_base64_and_path_segments() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"user:pass"), "dXNlcjpwYXNz");
        assert_eq!(percent_encode_segment("slot 1/a"), "slot%201%2Fa");
    }

    #[test]
    fn resolves_redirects_safely_with_utf8_and_relative_paths() {
        let base = parse_url("https://example.org/dir/sub/page.json?a=1").unwrap();
        assert_eq!(
            resolve_redirect(&base, "/save_é123").unwrap(),
            "https://example.org/save_é123"
        );
        assert_eq!(
            resolve_redirect(&base, "/日本語/save.dat").unwrap(),
            "https://example.org/日本語/save.dat"
        );
        assert_eq!(
            resolve_redirect(&base, "next.json").unwrap(),
            "https://example.org/dir/sub/next.json"
        );
        assert_eq!(
            resolve_redirect(&base, "?page=2").unwrap(),
            "https://example.org/dir/sub/page.json?page=2"
        );
        assert_eq!(
            resolve_redirect(&base, "//cdn.example.org/item").unwrap(),
            "https://cdn.example.org/item"
        );
        assert!(resolve_redirect(&base, "ftp://example.org/file").is_err());
    }
}
