// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, Error as TlsError, RootCertStore,
    SignatureScheme, StreamOwned,
};
use std::ffi::{c_char, c_void, CStr};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::ptr;
use std::sync::Arc;
use std::time::Duration;

pub type KraitCurlHandle = *mut c_void;
pub type KraitCurlSlistHandle = *mut KraitCurlSlist;
pub type KraitCurlWriteFn =
    extern "win64" fn(ptr: *const c_char, size: u64, nmemb: u64, userdata: *mut c_void) -> u64;

pub const KRAIT_CURLOPT_WRITEDATA: i32 = 10001;
pub const KRAIT_CURLOPT_URL: i32 = 10002;
pub const KRAIT_CURLOPT_POSTFIELDS: i32 = 10015;
pub const KRAIT_CURLOPT_HTTPHEADER: i32 = 10023;
pub const KRAIT_CURLOPT_CUSTOMREQUEST: i32 = 10036;
pub const KRAIT_CURLOPT_WRITEFUNCTION: i32 = 20011;
pub const KRAIT_CURLOPT_NOBODY: i32 = 44;
pub const KRAIT_CURLOPT_POST: i32 = 47;
pub const KRAIT_CURLOPT_FOLLOWLOCATION: i32 = 52;
pub const KRAIT_CURLOPT_SSL_VERIFYPEER: i32 = 64;
pub const KRAIT_CURLOPT_TIMEOUT_MS: i32 = 155;

pub const KRAIT_CURLINFO_RESPONSE_CODE: i32 = 0x20_0002;

pub struct KraitCurlSlist {
    data: String,
    next: *mut KraitCurlSlist,
}

struct CurlEasyObj {
    url: String,
    custom_method: String,
    post_fields: String,
    headers: Vec<String>,
    is_post: bool,
    is_head: bool,
    follow_location: bool,
    write_fn: Option<KraitCurlWriteFn>,
    write_data: *mut c_void,
    timeout_ms: u64,
    ssl_verify_peer: bool,
    response_code: i64,
}

impl Default for CurlEasyObj {
    fn default() -> Self {
        Self {
            url: String::new(),
            custom_method: String::new(),
            post_fields: String::new(),
            headers: Vec::new(),
            is_post: false,
            is_head: false,
            follow_location: false,
            write_fn: None,
            write_data: ptr::null_mut(),
            timeout_ms: 10_000,
            ssl_verify_peer: true,
            response_code: 0,
        }
    }
}

struct ParsedUrl {
    is_https: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_http_url(url: &str) -> Option<ParsedUrl> {
    let (is_https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else {
        (false, url.strip_prefix("http://")?)
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_owned()),
        None => (rest, "/".to_owned()),
    };
    if authority.is_empty() {
        return None;
    }
    let (host, port) = match authority.rfind(':') {
        Some(idx) => {
            let p = authority[idx + 1..].parse::<u16>().ok()?;
            (authority[..idx].to_owned(), p)
        }
        None => (authority.to_owned(), if is_https { 443 } else { 80 }),
    };
    if host.is_empty() {
        return None;
    }
    Some(ParsedUrl {
        is_https,
        host,
        port,
        path,
    })
}

#[derive(Debug)]
struct NoCertVerifier;

impl ServerCertVerifier for NoCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    #[allow(deprecated)]
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[allow(deprecated)]
fn build_tls_config(verify_peer: bool) -> Arc<ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("default TLS protocol versions");
    if verify_peer {
        let mut root_store = RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        Arc::new(
            builder
                .with_root_certificates(root_store)
                .with_no_client_auth(),
        )
    } else {
        Arc::new(
            builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(NoCertVerifier))
                .with_no_client_auth(),
        )
    }
}

fn parse_status_code(headers: &str) -> i64 {
    let first_line = headers.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let _http = parts.next();
    parts
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
}

fn find_header_value(headers: &str, key_lower: &str) -> Option<String> {
    for line in headers.split("\r\n").skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case(key_lower) {
                return Some(v.trim().to_owned());
            }
        }
    }
    None
}

fn decode_chunked_body(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(rel_end) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let line_bytes = &raw[pos..pos + rel_end];
        let line_str = String::from_utf8_lossy(line_bytes);
        let size_token = line_str.split(';').next().unwrap_or("").trim();
        let Ok(chunk_len) = usize::from_str_radix(size_token, 16) else {
            break;
        };
        pos += rel_end + 2;
        if chunk_len == 0 || pos + chunk_len > raw.len() {
            break;
        }
        out.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
        if pos + 2 <= raw.len() && &raw[pos..pos + 2] == b"\r\n" {
            pos += 2;
        }
    }
    out
}

fn connect_tcp(host: &str, port: u16, timeout_ms: u64) -> Option<TcpStream> {
    let timeout = Duration::from_millis(timeout_ms.max(1));
    let addrs = (host, port).to_socket_addrs().ok()?;
    for addr in addrs {
        if let Ok(stream) = TcpStream::connect_timeout(&addr, timeout) {
            let _ = stream.set_read_timeout(Some(timeout));
            let _ = stream.set_write_timeout(Some(timeout));
            return Some(stream);
        }
    }
    None
}

fn perform_impl(easy: &mut CurlEasyObj) -> i32 {
    easy.response_code = 0;
    let mut current_url = easy.url.clone();
    let mut method = if !easy.custom_method.is_empty() {
        easy.custom_method.clone()
    } else if easy.is_head {
        "HEAD".to_owned()
    } else if easy.is_post || !easy.post_fields.is_empty() {
        "POST".to_owned()
    } else {
        "GET".to_owned()
    };
    let mut body_to_send = easy.post_fields.clone();

    for hop in 0..=5 {
        let Some(parsed) = parse_http_url(&current_url) else {
            return 3;
        };
        let Some(stream) = connect_tcp(&parsed.host, parsed.port, easy.timeout_ms) else {
            return 7;
        };

        let mut req = format!(
            "{method} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nUser-Agent: Krait-XCurl/1.0\r\n",
            parsed.path, parsed.host
        );
        let mut has_content_len = false;
        for h in &easy.headers {
            req.push_str(h);
            req.push_str("\r\n");
            if h.len() >= 15 && h[..15].eq_ignore_ascii_case("content-length:") {
                has_content_len = true;
            }
        }
        if !body_to_send.is_empty() && !has_content_len {
            req.push_str(&format!("Content-Length: {}\r\n", body_to_send.len()));
        }
        req.push_str("\r\n");
        if !body_to_send.is_empty() {
            req.push_str(&body_to_send);
        }

        let mut response = Vec::new();
        if parsed.is_https {
            let Ok(server_name) = ServerName::try_from(parsed.host.clone()) else {
                return 3;
            };
            let cfg = build_tls_config(easy.ssl_verify_peer);
            let Ok(conn) = ClientConnection::new(cfg, server_name) else {
                return 35;
            };
            let mut tls = StreamOwned::new(conn, stream);
            if tls.write_all(req.as_bytes()).is_err() || tls.flush().is_err() {
                return 55;
            }
            let _ = tls.read_to_end(&mut response);
        } else {
            let mut sock = stream;
            if sock.write_all(req.as_bytes()).is_err() || sock.flush().is_err() {
                return 55;
            }
            let _ = sock.read_to_end(&mut response);
        }

        let Some(sep) = response.windows(4).position(|w| w == b"\r\n\r\n") else {
            return 52;
        };
        let resp_headers = String::from_utf8_lossy(&response[..sep]);
        let code = parse_status_code(&resp_headers);
        easy.response_code = code;

        if easy.follow_location && matches!(code, 301 | 302 | 303 | 307 | 308) && hop < 5 {
            if let Some(loc) = find_header_value(&resp_headers, "location") {
                if !loc.is_empty() {
                    if loc.starts_with("http://") || loc.starts_with("https://") {
                        current_url = loc;
                    } else {
                        let scheme = if parsed.is_https {
                            "https://"
                        } else {
                            "http://"
                        };
                        let slash = if loc.starts_with('/') { "" } else { "/" };
                        current_url =
                            format!("{scheme}{}:{}{slash}{loc}", parsed.host, parsed.port);
                    }
                    if matches!(code, 301..=303) {
                        method = "GET".to_owned();
                        body_to_send.clear();
                    }
                    continue;
                }
            }
        }

        let raw_body = &response[sep + 4..];
        let is_chunked = find_header_value(&resp_headers, "transfer-encoding")
            .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
        let decoded = if is_chunked {
            decode_chunked_body(raw_body)
        } else {
            raw_body.to_vec()
        };
        if method != "HEAD" && !decoded.is_empty() {
            if let Some(wfn) = easy.write_fn {
                wfn(
                    decoded.as_ptr().cast::<c_char>(),
                    1,
                    decoded.len() as u64,
                    easy.write_data,
                );
            }
        }
        return 0;
    }
    47
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlSlistAppend(
    list: KraitCurlSlistHandle,
    header: *const c_char,
) -> KraitCurlSlistHandle {
    if header.is_null() {
        return list;
    }
    let text = CStr::from_ptr(header).to_string_lossy().into_owned();
    let node = Box::into_raw(Box::new(KraitCurlSlist {
        data: text,
        next: ptr::null_mut(),
    }));
    if list.is_null() {
        return node;
    }
    let mut cur = list;
    while !(*cur).next.is_null() {
        cur = (*cur).next;
    }
    (*cur).next = node;
    list
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlSlistFreeAll(mut list: KraitCurlSlistHandle) {
    while !list.is_null() {
        let next = (*list).next;
        drop(Box::from_raw(list));
        list = next;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlGlobalInit(_flags: u64) -> i32 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlGlobalCleanup() {}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasyInit() -> KraitCurlHandle {
    Box::into_raw(Box::new(CurlEasyObj::default())).cast()
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasyCleanup(handle: KraitCurlHandle) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<CurlEasyObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasySetOptPtr(
    handle: KraitCurlHandle,
    opt: i32,
    value: *mut c_void,
) -> i32 {
    if handle.is_null() {
        return 1;
    }
    let easy = &mut *handle.cast::<CurlEasyObj>();
    match opt {
        KRAIT_CURLOPT_URL => {
            easy.url = if value.is_null() {
                String::new()
            } else {
                CStr::from_ptr(value.cast::<c_char>())
                    .to_string_lossy()
                    .into_owned()
            };
            0
        }
        KRAIT_CURLOPT_POSTFIELDS => {
            easy.post_fields = if value.is_null() {
                String::new()
            } else {
                CStr::from_ptr(value.cast::<c_char>())
                    .to_string_lossy()
                    .into_owned()
            };
            0
        }
        KRAIT_CURLOPT_CUSTOMREQUEST => {
            easy.custom_method = if value.is_null() {
                String::new()
            } else {
                CStr::from_ptr(value.cast::<c_char>())
                    .to_string_lossy()
                    .into_owned()
            };
            0
        }
        KRAIT_CURLOPT_HTTPHEADER => {
            easy.headers.clear();
            let mut cur = value.cast::<KraitCurlSlist>();
            while !cur.is_null() {
                easy.headers.push((*cur).data.clone());
                cur = (*cur).next;
            }
            0
        }
        KRAIT_CURLOPT_WRITEDATA => {
            easy.write_data = value;
            0
        }
        KRAIT_CURLOPT_WRITEFUNCTION => {
            easy.write_fn = if value.is_null() {
                None
            } else {
                Some(std::mem::transmute::<*mut c_void, KraitCurlWriteFn>(value))
            };
            0
        }
        _ => 1,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasySetOptLong(
    handle: KraitCurlHandle,
    opt: i32,
    value: i64,
) -> i32 {
    if handle.is_null() {
        return 1;
    }
    let easy = &mut *handle.cast::<CurlEasyObj>();
    match opt {
        KRAIT_CURLOPT_POST => {
            easy.is_post = value != 0;
            0
        }
        KRAIT_CURLOPT_NOBODY => {
            easy.is_head = value != 0;
            0
        }
        KRAIT_CURLOPT_FOLLOWLOCATION => {
            easy.follow_location = value != 0;
            0
        }
        KRAIT_CURLOPT_TIMEOUT_MS => {
            easy.timeout_ms = if value > 0 { value as u64 } else { 10_000 };
            0
        }
        KRAIT_CURLOPT_SSL_VERIFYPEER => {
            easy.ssl_verify_peer = value != 0;
            0
        }
        _ => 1,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasyPerform(handle: KraitCurlHandle) -> i32 {
    if handle.is_null() {
        return 1;
    }
    perform_impl(&mut *handle.cast::<CurlEasyObj>())
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasyGetInfoLong(
    handle: KraitCurlHandle,
    info: i32,
    out_value: *mut i64,
) -> i32 {
    if handle.is_null() || out_value.is_null() {
        return 1;
    }
    let easy = &*handle.cast::<CurlEasyObj>();
    if info == KRAIT_CURLINFO_RESPONSE_CODE {
        *out_value = easy.response_code;
        0
    } else {
        1
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlProbeTlsContext() -> i32 {
    let _cfg = build_tls_config(true);
    1
}
