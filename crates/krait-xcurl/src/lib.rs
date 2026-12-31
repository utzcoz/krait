// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

pub mod date;
pub mod mime;
pub mod multi;
pub mod url;

pub use mime::{CurlHttpPost, CurlMimeObj, CurlMimePartObj};
pub use multi::{CurlMsg, CurlMultiObj};
pub use url::CurlUrlObj;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::WebPkiServerVerifier;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, Error as TlsError,
    RootCertStore, SignatureScheme, StreamOwned,
};
use std::ffi::{c_char, c_int, c_long, c_uint, c_void, CStr, CString};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type KraitCurlHandle = *mut c_void;
pub type KraitCurlSlistHandle = *mut KraitCurlSlist;
pub type KraitCurlWriteFn =
    extern "win64" fn(ptr: *const c_char, size: u64, nmemb: u64, userdata: *mut c_void) -> u64;
pub type KraitCurlReadFn = extern "win64" fn(
    buffer: *mut c_char,
    size: usize,
    nitems: usize,
    userdata: *mut c_void,
) -> usize;

pub const CURLE_OK: c_int = 0;
pub const CURLE_UNSUPPORTED_PROTOCOL: c_int = 1;
pub const CURLE_FAILED_INIT: c_int = 2;
pub const CURLE_URL_MALFORMAT: c_int = 3;
pub const CURLE_COULDNT_RESOLVE_HOST: c_int = 6;
pub const CURLE_COULDNT_CONNECT: c_int = 7;
pub const CURLE_WRITE_ERROR: c_int = 23;
pub const CURLE_READ_ERROR: c_int = 26;
pub const CURLE_OUT_OF_MEMORY: c_int = 27;
pub const CURLE_OPERATION_TIMEDOUT: c_int = 28;
pub const CURLE_SSL_CONNECT_ERROR: c_int = 35;
pub const CURLE_ABORTED_BY_CALLBACK: c_int = 42;
pub const CURLE_BAD_FUNCTION_ARGUMENT: c_int = 43;
pub const CURLE_TOO_MANY_REDIRECTS: c_int = 47;
pub const CURLE_UNKNOWN_OPTION: c_int = 48;
pub const CURLE_GOT_NOTHING: c_int = 52;
pub const CURLE_SEND_ERROR: c_int = 55;
pub const CURLE_RECV_ERROR: c_int = 56;
pub const CURLE_AGAIN: c_int = 81;
pub const CURLE_NOT_BUILT_IN: c_int = 4;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CurlWsFrame {
    pub age: c_int,
    pub flags: c_int,
    pub offset: i64,
    pub bytesleft: i64,
    pub len: usize,
}

pub const CURL_READFUNC_ABORT: usize = 0x1000_0000;

pub const CURLSHE_OK: c_int = 0;
pub const CURLSHE_BAD_OPTION: c_int = 1;
pub const CURLSHE_INVALID: c_int = 3;

pub const CURLSSLSET_OK: c_int = 0;
pub const CURLSSLSET_UNKNOWN_BACKEND: c_int = 1;

// Legacy KraitCurl options (preserved for compatibility).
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

// Standard libcurl CURLOPT_* constants.
pub const CURLOPT_WRITEDATA: c_int = 10001;
pub const CURLOPT_URL: c_int = 10002;
pub const CURLOPT_PORT: c_int = 3;
pub const CURLOPT_READDATA: c_int = 10009;
pub const CURLOPT_ERRORBUFFER: c_int = 10010;
pub const CURLOPT_WRITEFUNCTION: c_int = 20011;
pub const CURLOPT_READFUNCTION: c_int = 20012;
pub const CURLOPT_POSTFIELDS: c_int = 10015;
pub const CURLOPT_USERAGENT: c_int = 10018;
pub const CURLOPT_HTTPHEADER: c_int = 10023;
pub const CURLOPT_HTTPPOST: c_int = 10024;
pub const CURLOPT_HEADERDATA: c_int = 10029;
pub const CURLOPT_CUSTOMREQUEST: c_int = 10036;
pub const CURLOPT_VERBOSE: c_int = 41;
pub const CURLOPT_HEADER: c_int = 42;
pub const CURLOPT_NOBODY: c_int = 44;
pub const CURLOPT_UPLOAD: c_int = 46;
pub const CURLOPT_POST: c_int = 47;
pub const CURLOPT_FOLLOWLOCATION: c_int = 52;
pub const CURLOPT_PUT: c_int = 54;
pub const CURLOPT_POSTFIELDSIZE: c_int = 60;
pub const CURLOPT_SSL_VERIFYPEER: c_int = 64;
pub const CURLOPT_MAXREDIRS: c_int = 68;
pub const CURLOPT_TIMEOUT: c_int = 13;
pub const CURLOPT_CONNECTTIMEOUT: c_int = 78;
pub const CURLOPT_HEADERFUNCTION: c_int = 20079;
pub const CURLOPT_HTTPGET: c_int = 80;
pub const CURLOPT_SSL_VERIFYHOST: c_int = 81;
pub const CURLOPT_NOSIGNAL: c_int = 99;
pub const CURLOPT_SHARE: c_int = 10100;
pub const CURLOPT_ACCEPT_ENCODING: c_int = 10102;
pub const CURLOPT_PRIVATE: c_int = 10103;
pub const CURLOPT_COPYPOSTFIELDS: c_int = 10165;
pub const CURLOPT_TIMEOUT_MS: c_int = 155;
pub const CURLOPT_CONNECTTIMEOUT_MS: c_int = 156;
pub const CURLOPT_POSTFIELDSIZE_LARGE: c_int = 30120;
pub const CURLOPT_MIMEPOST: c_int = 10269;
pub const CURLOPT_CURLU: c_int = 10282;

// Standard libcurl CURLINFO_* constants.
pub const CURLINFO_STRING: c_int = 0x10_0000;
pub const CURLINFO_LONG: c_int = 0x20_0000;
pub const CURLINFO_DOUBLE: c_int = 0x30_0000;
pub const CURLINFO_OFF_T: c_int = 0x60_0000;

pub const CURLINFO_EFFECTIVE_URL: c_int = CURLINFO_STRING + 1;
pub const CURLINFO_RESPONSE_CODE: c_int = CURLINFO_LONG + 2;
pub const CURLINFO_TOTAL_TIME: c_int = CURLINFO_DOUBLE + 3;
pub const CURLINFO_SIZE_DOWNLOAD: c_int = CURLINFO_DOUBLE + 8;
pub const CURLINFO_SIZE_DOWNLOAD_T: c_int = CURLINFO_OFF_T + 8;
pub const CURLINFO_HEADER_SIZE: c_int = CURLINFO_LONG + 11;
pub const CURLINFO_CONTENT_LENGTH_DOWNLOAD: c_int = CURLINFO_DOUBLE + 15;
pub const CURLINFO_CONTENT_LENGTH_DOWNLOAD_T: c_int = CURLINFO_OFF_T + 15;
pub const CURLINFO_CONTENT_TYPE: c_int = CURLINFO_STRING + 18;
pub const CURLINFO_REDIRECT_COUNT: c_int = CURLINFO_LONG + 20;
pub const CURLINFO_PRIVATE: c_int = CURLINFO_STRING + 21;
pub const CURLINFO_SCHEME: c_int = CURLINFO_STRING + 49;

pub const CURLVERSION_NOW: c_int = 10;

static GLOBAL_SUSPENDED: AtomicBool = AtomicBool::new(false);
static GLOBAL_REQUEST_LIMIT: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn global_request_limit() -> usize {
    GLOBAL_REQUEST_LIMIT.load(Ordering::Relaxed)
}

#[repr(C)]
pub struct KraitCurlSlist {
    pub data: *mut c_char,
    pub next: *mut KraitCurlSlist,
}

#[repr(C)]
pub struct CurlVersionInfoData {
    pub age: c_int,
    pub version: *const c_char,
    pub version_num: c_uint,
    pub host: *const c_char,
    pub features: c_int,
    pub ssl_version: *const c_char,
    pub ssl_version_num: i32,
    pub libz_version: *const c_char,
    pub protocols: *const *const c_char,
    pub ares: *const c_char,
    pub ares_num: c_int,
    pub libidn: *const c_char,
    pub iconv_ver_num: c_int,
    pub libssh_version: *const c_char,
    pub brotli_ver_num: c_uint,
    pub brotli_version: *const c_char,
    pub nghttp2_ver_num: c_uint,
    pub nghttp2_version: *const c_char,
    pub quic_version: *const c_char,
    pub cainfo: *const c_char,
    pub capath: *const c_char,
    pub zstd_ver_num: c_uint,
    pub zstd_version: *const c_char,
    pub hyper_version: *const c_char,
    pub gsasl_version: *const c_char,
    pub feature_names: *const *const c_char,
}

pub struct CurlShareObj {
    pub share_mask: usize,
}

const MAX_RESPONSE_BYTES: usize = 256 * 1024 * 1024;

pub struct CurlEasyObj {
    pub(crate) in_flight: AtomicBool,
    url: String,
    port_override: Option<u16>,
    custom_method: String,
    post_fields_ptr: *const u8,
    post_fields_owned: Option<Vec<u8>>,
    post_field_size: Option<usize>,
    headers: Vec<String>,
    user_agent: String,
    accept_encoding: String,
    is_post: bool,
    is_head: bool,
    is_upload: bool,
    follow_location: bool,
    max_redirs: i64,
    include_header: bool,
    verbose: bool,
    no_signal: bool,
    write_fn: Option<KraitCurlWriteFn>,
    write_data: *mut c_void,
    header_fn: Option<KraitCurlWriteFn>,
    header_data: *mut c_void,
    read_fn: Option<KraitCurlReadFn>,
    read_data: *mut c_void,
    error_buffer: *mut c_char,
    private_data: *mut c_void,
    share: *mut CurlShareObj,
    mime_post: *mut CurlMimeObj,
    http_post: *mut CurlHttpPost,
    curlu: *mut CurlUrlObj,
    timeout_ms: u64,
    connect_timeout_ms: u64,
    ssl_verify_peer: bool,
    ssl_verify_host: bool,
    response_code: i64,
    header_size: i64,
    redirect_count: i64,
    size_download: i64,
    content_length_download: i64,
    total_time_secs: f64,
    effective_url: CString,
    content_type: CString,
    scheme: CString,
}

unsafe impl Send for CurlEasyObj {}

impl Default for CurlEasyObj {
    fn default() -> Self {
        Self {
            url: String::new(),
            port_override: None,
            custom_method: String::new(),
            post_fields_ptr: ptr::null(),
            post_fields_owned: None,
            post_field_size: None,
            headers: Vec::new(),
            user_agent: "Krait-XCurl/1.0".to_owned(),
            accept_encoding: String::new(),
            is_post: false,
            is_head: false,
            is_upload: false,
            follow_location: false,
            max_redirs: 30,
            include_header: false,
            verbose: false,
            no_signal: false,
            write_fn: None,
            write_data: ptr::null_mut(),
            header_fn: None,
            header_data: ptr::null_mut(),
            read_fn: None,
            read_data: ptr::null_mut(),
            error_buffer: ptr::null_mut(),
            private_data: ptr::null_mut(),
            share: ptr::null_mut(),
            mime_post: ptr::null_mut(),
            http_post: ptr::null_mut(),
            curlu: ptr::null_mut(),
            timeout_ms: 10_000,
            connect_timeout_ms: 10_000,
            ssl_verify_peer: true,
            ssl_verify_host: true,
            response_code: 0,
            header_size: 0,
            redirect_count: 0,
            size_download: 0,
            content_length_download: -1,
            total_time_secs: 0.0,
            effective_url: CString::default(),
            content_type: CString::default(),
            scheme: CString::default(),
            in_flight: AtomicBool::new(false),
        }
    }
}

impl Clone for CurlEasyObj {
    fn clone(&self) -> Self {
        Self {
            in_flight: AtomicBool::new(false),
            url: self.url.clone(),
            port_override: self.port_override,
            custom_method: self.custom_method.clone(),
            post_fields_ptr: self.post_fields_ptr,
            post_fields_owned: self.post_fields_owned.clone(),
            post_field_size: self.post_field_size,
            headers: self.headers.clone(),
            user_agent: self.user_agent.clone(),
            accept_encoding: self.accept_encoding.clone(),
            is_post: self.is_post,
            is_head: self.is_head,
            is_upload: self.is_upload,
            follow_location: self.follow_location,
            max_redirs: self.max_redirs,
            include_header: self.include_header,
            verbose: self.verbose,
            no_signal: self.no_signal,
            write_fn: self.write_fn,
            write_data: self.write_data,
            header_fn: self.header_fn,
            header_data: self.header_data,
            read_fn: self.read_fn,
            read_data: self.read_data,
            error_buffer: self.error_buffer,
            private_data: self.private_data,
            share: self.share,
            mime_post: self.mime_post,
            http_post: self.http_post,
            curlu: self.curlu,
            timeout_ms: self.timeout_ms,
            connect_timeout_ms: self.connect_timeout_ms,
            ssl_verify_peer: self.ssl_verify_peer,
            ssl_verify_host: self.ssl_verify_host,
            response_code: self.response_code,
            header_size: self.header_size,
            redirect_count: self.redirect_count,
            size_download: self.size_download,
            content_length_download: self.content_length_download,
            total_time_secs: self.total_time_secs,
            effective_url: self.effective_url.clone(),
            content_type: self.content_type.clone(),
            scheme: self.scheme.clone(),
        }
    }
}

impl CurlEasyObj {
    fn write_error(&self, msg: &str) {
        if self.error_buffer.is_null() {
            return;
        }
        let bytes = msg.as_bytes();
        let copy_len = bytes.len().min(255);
        unsafe {
            ptr::copy_nonoverlapping(bytes.as_ptr(), self.error_buffer.cast::<u8>(), copy_len);
            *self.error_buffer.add(copy_len) = 0;
        }
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

struct ParsedUrl {
    is_https: bool,
    host: String,
    host_header: String,
    port: u16,
    path: String,
}

fn parse_http_url(url: &str, port_override: Option<u16>) -> Option<ParsedUrl> {
    if url.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return None;
    }
    let (is_https, rest) = if url.len() >= 8 && url[..8].eq_ignore_ascii_case("https://") {
        (true, &url[8..])
    } else if url.len() >= 7 && url[..7].eq_ignore_ascii_case("http://") {
        (false, &url[7..])
    } else {
        return None;
    };
    let (authority, raw_tail) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return None;
    }
    let no_frag = raw_tail.split('#').next().unwrap_or("");
    let path = if no_frag.is_empty() {
        "/".to_owned()
    } else if no_frag.starts_with('?') {
        format!("/{no_frag}")
    } else {
        no_frag.to_owned()
    };
    let hostport = match authority.rsplit_once('@') {
        Some((_, hp)) => hp,
        None => authority,
    };
    let (host, is_ipv6, parsed_port) = if let Some(after_open) = hostport.strip_prefix('[') {
        let close = after_open.find(']')?;
        let inside = &after_open[..close];
        if inside.is_empty() {
            return None;
        }
        let tail = &after_open[close + 1..];
        let p = if tail.is_empty() {
            None
        } else {
            let ps = tail.strip_prefix(':')?;
            let port = ps.parse::<u16>().ok()?;
            if port == 0 {
                return None;
            }
            Some(port)
        };
        (inside.to_owned(), true, p)
    } else if let Some((h, ps)) = hostport.rsplit_once(':') {
        if h.contains(':') {
            return None;
        }
        let port = ps.parse::<u16>().ok()?;
        if port == 0 {
            return None;
        }
        (h.to_owned(), false, Some(port))
    } else {
        (hostport.to_owned(), false, None)
    };
    if host.is_empty() {
        return None;
    }
    let default_port = if is_https { 443 } else { 80 };
    let port = port_override.or(parsed_port).unwrap_or(default_port);
    let host_header = match (is_ipv6, port != default_port) {
        (true, true) => format!("[{host}]:{port}"),
        (true, false) => format!("[{host}]"),
        (false, true) => format!("{host}:{port}"),
        (false, false) => host.clone(),
    };
    Some(ParsedUrl {
        is_https,
        host,
        host_header,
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

#[derive(Debug)]
struct ChainOnlyCertVerifier {
    inner: Arc<WebPkiServerVerifier>,
}

impl ServerCertVerifier for ChainOnlyCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        match self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        ) {
            Ok(v) => Ok(v),
            Err(TlsError::InvalidCertificate(
                CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
            )) => Ok(ServerCertVerified::assertion()),
            Err(e) => Err(e),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

#[allow(deprecated)]
fn build_tls_config(verify_peer: bool, verify_host: bool) -> Arc<ClientConfig> {
    use std::sync::OnceLock;
    static VERIFY_FULL: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    static VERIFY_CHAIN_ONLY: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    static VERIFY_NONE: OnceLock<Arc<ClientConfig>> = OnceLock::new();

    let make = || {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let builder = ClientConfig::builder_with_provider(Arc::clone(&provider))
            .with_safe_default_protocol_versions()
            .expect("default TLS protocol versions");
        if !verify_peer {
            return Arc::new(
                builder
                    .dangerous()
                    .with_custom_certificate_verifier(Arc::new(NoCertVerifier))
                    .with_no_client_auth(),
            );
        }
        let mut root_store = RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        if verify_host {
            Arc::new(
                builder
                    .with_root_certificates(root_store)
                    .with_no_client_auth(),
            )
        } else {
            let inner = WebPkiServerVerifier::builder_with_provider(Arc::new(root_store), provider)
                .build()
                .expect("WebPkiServerVerifier");
            Arc::new(
                builder
                    .dangerous()
                    .with_custom_certificate_verifier(Arc::new(ChainOnlyCertVerifier { inner }))
                    .with_no_client_auth(),
            )
        }
    };

    if !verify_peer {
        Arc::clone(VERIFY_NONE.get_or_init(make))
    } else if verify_host {
        Arc::clone(VERIFY_FULL.get_or_init(make))
    } else {
        Arc::clone(VERIFY_CHAIN_ONLY.get_or_init(make))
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
        let Some(next_pos) = pos.checked_add(rel_end + 2) else {
            break;
        };
        pos = next_pos;
        if chunk_len == 0 {
            break;
        }
        let Some(chunk_end) = pos.checked_add(chunk_len) else {
            break;
        };
        if chunk_end > raw.len() {
            break;
        }
        out.extend_from_slice(&raw[pos..chunk_end]);
        pos = chunk_end;
        if pos.checked_add(2).is_some_and(|e| e <= raw.len()) && &raw[pos..pos + 2] == b"\r\n" {
            pos += 2;
        }
    }
    out
}

fn connect_tcp(host: &str, port: u16, connect_ms: u64, io_ms: u64) -> Option<TcpStream> {
    let c_to = Duration::from_millis(connect_ms.max(1));
    let io_to = Duration::from_millis(io_ms.max(1));
    let addrs = (host, port).to_socket_addrs().ok()?;
    for addr in addrs {
        if let Ok(stream) = TcpStream::connect_timeout(&addr, c_to) {
            let _ = stream.set_read_timeout(Some(io_to));
            let _ = stream.set_write_timeout(Some(io_to));
            return Some(stream);
        }
    }
    None
}

fn sanitize_header_value(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '\r' && c != '\n' && c != '\0')
        .collect()
}

fn collect_upload_body(easy: &CurlEasyObj) -> Result<(Vec<u8>, Option<String>), c_int> {
    if !easy.mime_post.is_null() {
        let boundary = "----KraitMimeBoundary7d9e";
        let body = unsafe { (*easy.mime_post).encode_multipart(boundary) }?;
        return Ok((
            body,
            Some(format!("multipart/form-data; boundary={boundary}")),
        ));
    }
    if !easy.http_post.is_null() {
        let boundary = "----KraitFormBoundary3a1f";
        let body = unsafe { mime::encode_httppost(easy.http_post, boundary) }?;
        return Ok((
            body,
            Some(format!("multipart/form-data; boundary={boundary}")),
        ));
    }
    if let Some(read_fn) = easy.read_fn {
        let mut body = Vec::new();
        let mut tmp = [0u8; 4096];
        loop {
            let n = read_fn(
                tmp.as_mut_ptr().cast::<c_char>(),
                1,
                tmp.len(),
                easy.read_data,
            );
            if n == 0 {
                break;
            }
            if n == CURL_READFUNC_ABORT {
                return Err(CURLE_ABORTED_BY_CALLBACK);
            }
            if n >= 0x1000_0000 {
                return Err(CURLE_READ_ERROR);
            }
            body.extend_from_slice(&tmp[..n.min(tmp.len())]);
        }
        return Ok((body, None));
    }
    if let Some(ref owned) = easy.post_fields_owned {
        let len = easy.post_field_size.unwrap_or(owned.len()).min(owned.len());
        return Ok((owned[..len].to_vec(), None));
    }
    if !easy.post_fields_ptr.is_null() {
        let bytes = unsafe {
            if let Some(sz) = easy.post_field_size {
                core::slice::from_raw_parts(easy.post_fields_ptr, sz).to_vec()
            } else {
                CStr::from_ptr(easy.post_fields_ptr.cast::<c_char>())
                    .to_bytes()
                    .to_vec()
            }
        };
        return Ok((bytes, None));
    }
    Ok((Vec::new(), None))
}

fn emit_header_lines(easy: &CurlEasyObj, resp_headers: &str) -> bool {
    let cb = easy.header_fn.or(if easy.include_header {
        easy.write_fn
    } else {
        None
    });
    let target_data = if easy.header_fn.is_some() {
        easy.header_data
    } else {
        easy.write_data
    };
    let Some(hfn) = cb else {
        return true;
    };
    for line in resp_headers.split("\r\n") {
        let mut with_crlf = String::with_capacity(line.len() + 2);
        with_crlf.push_str(line);
        with_crlf.push_str("\r\n");
        let n = with_crlf.len() as u64;
        if hfn(with_crlf.as_ptr().cast::<c_char>(), 1, n, target_data) != n {
            return false;
        }
    }
    hfn(b"\r\n".as_ptr().cast::<c_char>(), 1, 2, target_data) == 2
}

fn read_response_cancellable<R: Read>(
    reader: &mut R,
    deadline: Option<Instant>,
    cancel: Option<&AtomicBool>,
    response: &mut Vec<u8>,
) -> std::io::Result<()> {
    let mut tmp = [0u8; 8192];
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "canceled",
            ));
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout"));
        }
        match reader.read(&mut tmp) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                if response.len().saturating_add(n) > MAX_RESPONSE_BYTES {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "response exceeds maximum allowed size",
                    ));
                }
                response.extend_from_slice(&tmp[..n]);
            }
            Err(ref e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::Interrupted,
                        "canceled",
                    ));
                }
                if deadline.is_some_and(|d| Instant::now() >= d) {
                    return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout"));
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

fn decompress_content_encoding(encoding: &str, data: &[u8]) -> Option<Vec<u8>> {
    use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
    let enc = encoding.trim().to_ascii_lowercase();
    let limit = (MAX_RESPONSE_BYTES as u64).saturating_add(1);
    let mut out = Vec::new();
    let read_ok = if enc.contains("gzip") {
        GzDecoder::new(data)
            .take(limit)
            .read_to_end(&mut out)
            .is_ok()
    } else if enc.contains("deflate") {
        if ZlibDecoder::new(data)
            .take(limit)
            .read_to_end(&mut out)
            .is_ok()
        {
            true
        } else {
            out.clear();
            DeflateDecoder::new(data)
                .take(limit)
                .read_to_end(&mut out)
                .is_ok()
        }
    } else {
        return None;
    };
    if read_ok && out.len() <= MAX_RESPONSE_BYTES {
        Some(out)
    } else {
        None
    }
}

fn split_final_response(response: &[u8]) -> Option<(usize, String, &[u8])> {
    let mut offset = 0usize;
    loop {
        let rel = response[offset..]
            .windows(4)
            .position(|w| w == b"\r\n\r\n")?;
        let sep = offset + rel;
        let headers = String::from_utf8_lossy(&response[offset..sep]).into_owned();
        let code = parse_status_code(&headers);
        let next_start = sep + 4;
        if (100..200).contains(&code) && code != 101 {
            if response[next_start..].windows(4).any(|w| w == b"\r\n\r\n") {
                offset = next_start;
                continue;
            }
            return None;
        }
        return Some((next_start, headers, &response[next_start..]));
    }
}

fn is_sensitive_header(h: &str) -> bool {
    let name = h.split_once(':').map_or("", |(k, _)| k.trim());
    name.eq_ignore_ascii_case("authorization") || name.eq_ignore_ascii_case("cookie")
}

pub(crate) fn perform_easy_ptr_cancellable(
    handle: *mut CurlEasyObj,
    cancel: Option<&AtomicBool>,
) -> c_int {
    if handle.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    unsafe { perform_impl(&mut *handle, cancel) }
}

pub(crate) fn perform_easy_ptr(handle: *mut CurlEasyObj) -> c_int {
    perform_easy_ptr_cancellable(handle, None)
}

fn perform_impl(easy: &mut CurlEasyObj, cancel: Option<&AtomicBool>) -> c_int {
    let start = Instant::now();
    let deadline = if easy.timeout_ms == 0 {
        None
    } else {
        Some(start + Duration::from_millis(easy.timeout_ms))
    };
    easy.response_code = 0;
    easy.header_size = 0;
    easy.redirect_count = 0;
    easy.size_download = 0;
    easy.content_length_download = -1;
    easy.content_type = CString::default();
    easy.write_error("");

    if GLOBAL_SUSPENDED.load(Ordering::Acquire) {
        easy.write_error("XCurl is suspended");
        return CURLE_COULDNT_CONNECT;
    }

    let initial_url = if !easy.curlu.is_null() {
        unsafe { (*easy.curlu).render_url(0) }.unwrap_or_else(|_| easy.url.clone())
    } else {
        easy.url.clone()
    };

    let (mut body_to_send, multipart_ct) = match collect_upload_body(easy) {
        Ok(res) => res,
        Err(code) => {
            easy.write_error("Failed preparing request body");
            return code;
        }
    };
    let mut method = if !easy.custom_method.is_empty() {
        sanitize_header_value(&easy.custom_method)
    } else if easy.is_head {
        "HEAD".to_owned()
    } else if easy.is_upload {
        "PUT".to_owned()
    } else if easy.is_post
        || !body_to_send.is_empty()
        || !easy.mime_post.is_null()
        || !easy.http_post.is_null()
    {
        "POST".to_owned()
    } else {
        "GET".to_owned()
    };

    let mut current_url = initial_url;
    let mut strip_sensitive = false;
    let max_hops = if easy.max_redirs < 0 {
        30
    } else {
        easy.max_redirs as usize
    };

    for hop in 0..=max_hops {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return CURLE_ABORTED_BY_CALLBACK;
        }
        let Some(parsed) = parse_http_url(&current_url, easy.port_override) else {
            easy.write_error("Malformed URL");
            return CURLE_URL_MALFORMAT;
        };
        easy.effective_url = CString::new(current_url.as_str()).unwrap_or_default();
        easy.scheme = CString::new(if parsed.is_https { "https" } else { "http" }).unwrap();

        let connect_ms = match (easy.connect_timeout_ms, easy.timeout_ms) {
            (0, 0) => 300_000,
            (0, t) => t,
            (c, 0) => c,
            (c, t) => c.min(t),
        };
        let io_slice_ms = match (cancel.is_some(), easy.timeout_ms) {
            (true, 0) => 200,
            (true, t) => t.min(200),
            (false, 0) => 300_000,
            (false, t) => t,
        };
        let Some(stream) = connect_tcp(&parsed.host, parsed.port, connect_ms, io_slice_ms) else {
            easy.write_error("Failed to connect to host");
            return CURLE_COULDNT_CONNECT;
        };

        let mut req_head = format!(
            "{method} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nUser-Agent: {}\r\n",
            parsed.path,
            parsed.host_header,
            sanitize_header_value(&easy.user_agent)
        );
        if !easy.accept_encoding.is_empty() {
            req_head.push_str(&format!(
                "Accept-Encoding: {}\r\n",
                sanitize_header_value(&easy.accept_encoding)
            ));
        }
        let mut has_content_len = false;
        let mut has_content_type = false;
        for h in &easy.headers {
            if strip_sensitive && is_sensitive_header(h) {
                continue;
            }
            let clean = sanitize_header_value(h);
            req_head.push_str(&clean);
            req_head.push_str("\r\n");
            if clean
                .as_bytes()
                .get(..15)
                .is_some_and(|p| p.eq_ignore_ascii_case(b"content-length:"))
            {
                has_content_len = true;
            }
            if clean
                .as_bytes()
                .get(..13)
                .is_some_and(|p| p.eq_ignore_ascii_case(b"content-type:"))
            {
                has_content_type = true;
            }
        }
        if let Some(ref ct) = multipart_ct {
            if !has_content_type {
                req_head.push_str(&format!("Content-Type: {ct}\r\n"));
            }
        }
        if !body_to_send.is_empty() && !has_content_len {
            req_head.push_str(&format!("Content-Length: {}\r\n", body_to_send.len()));
        }
        req_head.push_str("\r\n");

        let mut req_bytes = req_head.into_bytes();
        if !body_to_send.is_empty() {
            req_bytes.extend_from_slice(&body_to_send);
        }

        let mut response = Vec::new();
        let read_res = if parsed.is_https {
            let Ok(server_name) = ServerName::try_from(parsed.host.clone()) else {
                easy.write_error("Invalid TLS server name");
                return CURLE_URL_MALFORMAT;
            };
            let cfg = build_tls_config(easy.ssl_verify_peer, easy.ssl_verify_host);
            let Ok(conn) = ClientConnection::new(cfg, server_name) else {
                easy.write_error("TLS handshake setup failed");
                return CURLE_SSL_CONNECT_ERROR;
            };
            let mut tls = StreamOwned::new(conn, stream);
            if tls.write_all(&req_bytes).is_err() || tls.flush().is_err() {
                easy.write_error("Failed sending TLS request");
                return CURLE_SEND_ERROR;
            }
            read_response_cancellable(&mut tls, deadline, cancel, &mut response)
        } else {
            let mut sock = stream;
            if sock.write_all(&req_bytes).is_err() || sock.flush().is_err() {
                easy.write_error("Failed sending HTTP request");
                return CURLE_SEND_ERROR;
            }
            read_response_cancellable(&mut sock, deadline, cancel, &mut response)
        };
        if let Err(e) = read_res {
            if e.kind() == std::io::ErrorKind::Interrupted {
                easy.write_error("Transfer canceled");
                return CURLE_ABORTED_BY_CALLBACK;
            }
            let has_headers = split_final_response(&response).is_some();
            if matches!(
                e.kind(),
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
            ) {
                easy.write_error("Operation timed out");
                return CURLE_OPERATION_TIMEDOUT;
            }
            if !(e.kind() == std::io::ErrorKind::UnexpectedEof && has_headers) {
                easy.write_error("Failed receiving HTTP response");
                return CURLE_RECV_ERROR;
            }
        }

        let Some((header_bytes, resp_headers, raw_body)) = split_final_response(&response) else {
            easy.write_error("Empty HTTP response");
            return CURLE_GOT_NOTHING;
        };
        easy.header_size = header_bytes as i64;
        let code = parse_status_code(&resp_headers);
        easy.response_code = code;
        if let Some(ct) = find_header_value(&resp_headers, "content-type") {
            easy.content_type = CString::new(ct).unwrap_or_default();
        }
        if let Some(cl) = find_header_value(&resp_headers, "content-length") {
            if let Ok(n) = cl.parse::<i64>() {
                easy.content_length_download = n;
            }
        }
        if !emit_header_lines(easy, &resp_headers) {
            easy.total_time_secs = start.elapsed().as_secs_f64();
            easy.write_error("Header callback aborted transfer");
            return CURLE_WRITE_ERROR;
        }

        if easy.follow_location && matches!(code, 301 | 302 | 303 | 307 | 308) {
            if hop >= max_hops {
                easy.total_time_secs = start.elapsed().as_secs_f64();
                easy.write_error("Maximum redirects followed");
                return CURLE_TOO_MANY_REDIRECTS;
            }
            if let Some(loc_raw) = find_header_value(&resp_headers, "location") {
                let loc = sanitize_header_value(&loc_raw);
                if !loc.is_empty() {
                    easy.redirect_count += 1;
                    let mut resolver = url::CurlUrlObj::default();
                    let _ = resolver.parse_full(&current_url);
                    if resolver.parse_full(&loc) != url::CURLUE_OK {
                        easy.write_error("Malformed redirect URL");
                        return CURLE_URL_MALFORMAT;
                    }
                    let Ok(next_url) = resolver.render_url(0) else {
                        easy.write_error("Malformed redirect URL");
                        return CURLE_URL_MALFORMAT;
                    };
                    if let Some(next_parsed) = parse_http_url(&next_url, None) {
                        let same_origin = next_parsed.is_https == parsed.is_https
                            && next_parsed.host.eq_ignore_ascii_case(&parsed.host)
                            && next_parsed.port == parsed.port;
                        if !same_origin {
                            strip_sensitive = true;
                        }
                    }
                    current_url = next_url;
                    if matches!(code, 301..=303) {
                        method = "GET".to_owned();
                        body_to_send.clear();
                    }
                    continue;
                }
            }
        }

        let is_chunked = find_header_value(&resp_headers, "transfer-encoding")
            .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
        let mut decoded = if is_chunked {
            decode_chunked_body(raw_body)
        } else {
            raw_body.to_vec()
        };
        if method != "HEAD" && !easy.accept_encoding.is_empty() && !decoded.is_empty() {
            if let Some(ce) = find_header_value(&resp_headers, "content-encoding") {
                if let Some(inflated) = decompress_content_encoding(&ce, &decoded) {
                    decoded = inflated;
                }
            }
        }
        easy.size_download = decoded.len() as i64;
        if method != "HEAD" && !decoded.is_empty() {
            if let Some(wfn) = easy.write_fn {
                let want = decoded.len() as u64;
                let written = wfn(decoded.as_ptr().cast::<c_char>(), 1, want, easy.write_data);
                if written != want {
                    easy.total_time_secs = start.elapsed().as_secs_f64();
                    easy.write_error("Write callback aborted transfer");
                    return CURLE_WRITE_ERROR;
                }
            }
        }
        easy.total_time_secs = start.elapsed().as_secs_f64();
        return CURLE_OK;
    }

    easy.total_time_secs = start.elapsed().as_secs_f64();
    CURLE_TOO_MANY_REDIRECTS
}

unsafe fn set_easy_opt_raw(easy: &mut CurlEasyObj, opt: c_int, value: usize) -> c_int {
    let as_cstr = || -> String {
        if value == 0 {
            String::new()
        } else {
            CStr::from_ptr(value as *const c_char)
                .to_string_lossy()
                .into_owned()
        }
    };
    match opt {
        CURLOPT_URL => {
            easy.url = as_cstr();
            CURLE_OK
        }
        CURLOPT_PORT => {
            let p = value as i32;
            easy.port_override = if (1..=65535).contains(&p) {
                Some(p as u16)
            } else {
                None
            };
            CURLE_OK
        }
        CURLOPT_USERAGENT => {
            easy.user_agent = as_cstr();
            CURLE_OK
        }
        CURLOPT_ACCEPT_ENCODING => {
            if value == 0 {
                easy.accept_encoding.clear();
            } else {
                let s = as_cstr();
                easy.accept_encoding = if s.is_empty() {
                    "gzip, deflate".to_owned()
                } else {
                    s
                };
            }
            CURLE_OK
        }
        CURLOPT_CUSTOMREQUEST => {
            easy.custom_method = as_cstr();
            CURLE_OK
        }
        CURLOPT_POSTFIELDS => {
            easy.post_fields_ptr = value as *const u8;
            easy.post_fields_owned = None;
            CURLE_OK
        }
        CURLOPT_COPYPOSTFIELDS => {
            easy.post_fields_ptr = ptr::null();
            if value == 0 {
                easy.post_fields_owned = None;
            } else if let Some(sz) = easy.post_field_size {
                easy.post_fields_owned =
                    Some(core::slice::from_raw_parts(value as *const u8, sz).to_vec());
            } else {
                easy.post_fields_owned =
                    Some(CStr::from_ptr(value as *const c_char).to_bytes().to_vec());
            }
            CURLE_OK
        }
        CURLOPT_POSTFIELDSIZE => {
            let signed = value as i32;
            easy.post_field_size = if signed < 0 {
                None
            } else {
                Some(signed as usize)
            };
            CURLE_OK
        }
        CURLOPT_POSTFIELDSIZE_LARGE => {
            let signed = value as i64;
            easy.post_field_size = if signed < 0 {
                None
            } else {
                Some(signed as usize)
            };
            CURLE_OK
        }
        CURLOPT_HTTPHEADER => {
            easy.headers.clear();
            let mut cur = value as *const KraitCurlSlist;
            while !cur.is_null() {
                if !(*cur).data.is_null() {
                    easy.headers
                        .push(CStr::from_ptr((*cur).data).to_string_lossy().into_owned());
                }
                cur = (*cur).next;
            }
            CURLE_OK
        }
        CURLOPT_WRITEDATA => {
            easy.write_data = value as *mut c_void;
            CURLE_OK
        }
        CURLOPT_WRITEFUNCTION => {
            easy.write_fn = if value == 0 {
                None
            } else {
                Some(std::mem::transmute::<usize, KraitCurlWriteFn>(value))
            };
            CURLE_OK
        }
        CURLOPT_HEADERDATA => {
            easy.header_data = value as *mut c_void;
            CURLE_OK
        }
        CURLOPT_HEADERFUNCTION => {
            easy.header_fn = if value == 0 {
                None
            } else {
                Some(std::mem::transmute::<usize, KraitCurlWriteFn>(value))
            };
            CURLE_OK
        }
        CURLOPT_READDATA => {
            easy.read_data = value as *mut c_void;
            CURLE_OK
        }
        CURLOPT_READFUNCTION => {
            easy.read_fn = if value == 0 {
                None
            } else {
                Some(std::mem::transmute::<usize, KraitCurlReadFn>(value))
            };
            CURLE_OK
        }
        CURLOPT_ERRORBUFFER => {
            easy.error_buffer = value as *mut c_char;
            CURLE_OK
        }
        CURLOPT_PRIVATE => {
            easy.private_data = value as *mut c_void;
            CURLE_OK
        }
        CURLOPT_SHARE => {
            easy.share = value as *mut CurlShareObj;
            CURLE_OK
        }
        CURLOPT_MIMEPOST => {
            easy.mime_post = value as *mut CurlMimeObj;
            CURLE_OK
        }
        CURLOPT_HTTPPOST => {
            easy.http_post = value as *mut CurlHttpPost;
            CURLE_OK
        }
        CURLOPT_CURLU => {
            easy.curlu = value as *mut CurlUrlObj;
            CURLE_OK
        }
        CURLOPT_POST => {
            easy.is_post = (value as i32) != 0;
            CURLE_OK
        }
        CURLOPT_HTTPGET => {
            if (value as i32) != 0 {
                easy.is_post = false;
                easy.is_head = false;
                easy.is_upload = false;
                easy.custom_method.clear();
            }
            CURLE_OK
        }
        CURLOPT_NOBODY => {
            easy.is_head = (value as i32) != 0;
            CURLE_OK
        }
        CURLOPT_PUT | CURLOPT_UPLOAD => {
            easy.is_upload = (value as i32) != 0;
            CURLE_OK
        }
        CURLOPT_FOLLOWLOCATION => {
            easy.follow_location = (value as i32) != 0;
            CURLE_OK
        }
        CURLOPT_MAXREDIRS => {
            easy.max_redirs = i64::from(value as i32);
            CURLE_OK
        }
        CURLOPT_HEADER => {
            easy.include_header = (value as i32) != 0;
            CURLE_OK
        }
        CURLOPT_VERBOSE => {
            easy.verbose = (value as i32) != 0;
            CURLE_OK
        }
        CURLOPT_NOSIGNAL => {
            easy.no_signal = (value as i32) != 0;
            CURLE_OK
        }
        CURLOPT_TIMEOUT => {
            let secs = i64::from(value as i32);
            easy.timeout_ms = if secs > 0 {
                (secs as u64).saturating_mul(1000)
            } else {
                0
            };
            CURLE_OK
        }
        CURLOPT_TIMEOUT_MS => {
            let ms = i64::from(value as i32);
            easy.timeout_ms = if ms > 0 { ms as u64 } else { 0 };
            CURLE_OK
        }
        CURLOPT_CONNECTTIMEOUT => {
            let secs = i64::from(value as i32);
            easy.connect_timeout_ms = if secs > 0 {
                (secs as u64).saturating_mul(1000)
            } else {
                0
            };
            CURLE_OK
        }
        CURLOPT_CONNECTTIMEOUT_MS => {
            let ms = i64::from(value as i32);
            easy.connect_timeout_ms = if ms > 0 { ms as u64 } else { 0 };
            CURLE_OK
        }
        CURLOPT_SSL_VERIFYPEER => {
            easy.ssl_verify_peer = (value as i32) != 0;
            CURLE_OK
        }
        CURLOPT_SSL_VERIFYHOST => {
            easy.ssl_verify_host = (value as i32) != 0;
            CURLE_OK
        }
        _ => CURLE_UNKNOWN_OPTION,
    }
}

// ---------- Standard XCurl.dll Global & Xbox Lifecycle Exports ----------

#[no_mangle]
pub unsafe extern "win64" fn curl_global_init(_flags: c_long) -> c_int {
    CURLE_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_global_init_mem(
    _flags: c_long,
    _m: *const c_void,
    _f: *const c_void,
    _r: *const c_void,
    _s: *const c_void,
    _c: *const c_void,
) -> c_int {
    CURLE_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_global_cleanup() {}

#[no_mangle]
pub unsafe extern "win64" fn curl_global_sslset(
    id: c_int,
    name: *const c_char,
    avail: *mut *const *const c_void,
) -> c_int {
    if !avail.is_null() {
        *avail = ptr::null();
    }
    if id == 0 && !name.is_null() {
        let s = CStr::from_ptr(name).to_string_lossy();
        if s.eq_ignore_ascii_case("rustls") || s.eq_ignore_ascii_case("schannel") {
            return CURLSSLSET_OK;
        }
        return CURLSSLSET_UNKNOWN_BACKEND;
    }
    CURLSSLSET_OK
}

#[no_mangle]
pub unsafe extern "win64" fn xcurl_global_init_mem(
    _flags: c_long,
    _m: *const c_void,
    _f: *const c_void,
    _r: *const c_void,
    _s: *const c_void,
    _c: *const c_void,
) -> c_int {
    CURLE_OK
}

#[no_mangle]
pub unsafe extern "win64" fn xcurl_global_suspend() -> c_int {
    GLOBAL_SUSPENDED.store(true, Ordering::Release);
    CURLE_OK
}

#[no_mangle]
pub unsafe extern "win64" fn xcurl_global_resume() -> c_int {
    GLOBAL_SUSPENDED.store(false, Ordering::Release);
    CURLE_OK
}

#[no_mangle]
pub unsafe extern "win64" fn xcurl_global_set_request_limit(limit: c_uint) -> c_int {
    GLOBAL_REQUEST_LIMIT.store(limit as usize, Ordering::Relaxed);
    CURLE_OK
}

// ---------- Standard XCurl.dll Slist Exports ----------

#[no_mangle]
pub unsafe extern "win64" fn curl_slist_append(
    list: KraitCurlSlistHandle,
    header: *const c_char,
) -> KraitCurlSlistHandle {
    if header.is_null() {
        return list;
    }
    let bytes = CStr::from_ptr(header).to_bytes();
    let data = url::malloc_bytes_with_nul(bytes);
    if data.is_null() {
        return ptr::null_mut();
    }
    let node = Box::into_raw(Box::new(KraitCurlSlist {
        data,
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
pub unsafe extern "win64" fn curl_slist_free_all(mut list: KraitCurlSlistHandle) {
    while !list.is_null() {
        let next = (*list).next;
        if !(*list).data.is_null() {
            libc::free((*list).data.cast());
        }
        drop(Box::from_raw(list));
        list = next;
    }
}

// ---------- Standard XCurl.dll Easy Exports ----------

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_init() -> KraitCurlHandle {
    Box::into_raw(Box::new(CurlEasyObj::default())).cast()
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_cleanup(handle: KraitCurlHandle) {
    if !handle.is_null() {
        let obj = handle.cast::<CurlEasyObj>();
        if (*obj).in_flight.load(Ordering::Acquire) {
            return;
        }
        drop(Box::from_raw(obj));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_duphandle(handle: KraitCurlHandle) -> KraitCurlHandle {
    if handle.is_null() {
        return ptr::null_mut();
    }
    let cloned = (*handle.cast::<CurlEasyObj>()).clone();
    Box::into_raw(Box::new(cloned)).cast()
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_reset(handle: KraitCurlHandle) {
    if !handle.is_null() {
        let obj = handle.cast::<CurlEasyObj>();
        if (*obj).in_flight.load(Ordering::Acquire) {
            return;
        }
        (*obj).reset();
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_setopt(
    handle: KraitCurlHandle,
    option: c_int,
    value: usize,
) -> c_int {
    if handle.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    let obj = handle.cast::<CurlEasyObj>();
    if (*obj).in_flight.load(Ordering::Acquire) {
        return CURLE_FAILED_INIT;
    }
    set_easy_opt_raw(&mut *obj, option, value)
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_perform(handle: KraitCurlHandle) -> c_int {
    if handle.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    let obj = handle.cast::<CurlEasyObj>();
    if (*obj)
        .in_flight
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return CURLE_FAILED_INIT;
    }
    let rc = perform_easy_ptr(obj);
    (*obj).in_flight.store(false, Ordering::Release);
    rc
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_getinfo(
    handle: KraitCurlHandle,
    info: c_int,
    out_ptr: *mut c_void,
) -> c_int {
    if handle.is_null() || out_ptr.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    let easy = &*handle.cast::<CurlEasyObj>();
    match info {
        CURLINFO_EFFECTIVE_URL => {
            *out_ptr.cast::<*const c_char>() = easy.effective_url.as_ptr();
            CURLE_OK
        }
        CURLINFO_CONTENT_TYPE => {
            *out_ptr.cast::<*const c_char>() = if easy.content_type.as_bytes().is_empty() {
                ptr::null()
            } else {
                easy.content_type.as_ptr()
            };
            CURLE_OK
        }
        CURLINFO_SCHEME => {
            *out_ptr.cast::<*const c_char>() = easy.scheme.as_ptr();
            CURLE_OK
        }
        CURLINFO_PRIVATE => {
            *out_ptr.cast::<*mut c_void>() = easy.private_data;
            CURLE_OK
        }
        CURLINFO_RESPONSE_CODE => {
            *out_ptr.cast::<i32>() = easy.response_code as i32;
            CURLE_OK
        }
        CURLINFO_HEADER_SIZE => {
            *out_ptr.cast::<i32>() = easy.header_size as i32;
            CURLE_OK
        }
        CURLINFO_REDIRECT_COUNT => {
            *out_ptr.cast::<i32>() = easy.redirect_count as i32;
            CURLE_OK
        }
        CURLINFO_TOTAL_TIME => {
            *out_ptr.cast::<f64>() = easy.total_time_secs;
            CURLE_OK
        }
        CURLINFO_SIZE_DOWNLOAD => {
            *out_ptr.cast::<f64>() = easy.size_download as f64;
            CURLE_OK
        }
        CURLINFO_SIZE_DOWNLOAD_T => {
            *out_ptr.cast::<i64>() = easy.size_download;
            CURLE_OK
        }
        CURLINFO_CONTENT_LENGTH_DOWNLOAD => {
            *out_ptr.cast::<f64>() = easy.content_length_download as f64;
            CURLE_OK
        }
        CURLINFO_CONTENT_LENGTH_DOWNLOAD_T => {
            *out_ptr.cast::<i64>() = easy.content_length_download;
            CURLE_OK
        }
        _ => CURLE_UNKNOWN_OPTION,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_escape(
    _handle: KraitCurlHandle,
    string: *const c_char,
    length: c_int,
) -> *mut c_char {
    if string.is_null() {
        return ptr::null_mut();
    }
    let bytes = if length > 0 {
        core::slice::from_raw_parts(string.cast::<u8>(), length as usize)
    } else {
        CStr::from_ptr(string).to_bytes()
    };
    let encoded = url::percent_encode(bytes);
    url::malloc_cstr(&encoded)
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_unescape(
    _handle: KraitCurlHandle,
    string: *const c_char,
    length: c_int,
    outlength: *mut c_int,
) -> *mut c_char {
    if string.is_null() {
        return ptr::null_mut();
    }
    let bytes = if length > 0 {
        core::slice::from_raw_parts(string.cast::<u8>(), length as usize)
    } else {
        CStr::from_ptr(string).to_bytes()
    };
    let decoded = url::percent_decode(bytes);
    if !outlength.is_null() {
        *outlength = decoded.len() as c_int;
    }
    url::malloc_bytes_with_nul(&decoded)
}

#[no_mangle]
pub unsafe extern "win64" fn curl_escape(string: *const c_char, length: c_int) -> *mut c_char {
    curl_easy_escape(ptr::null_mut(), string, length)
}

#[no_mangle]
pub unsafe extern "win64" fn curl_unescape(string: *const c_char, length: c_int) -> *mut c_char {
    curl_easy_unescape(ptr::null_mut(), string, length, ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn curl_free(p: *mut c_void) {
    if !p.is_null() {
        libc::free(p);
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_strerror(code: c_int) -> *const c_char {
    match code {
        CURLE_OK => c"No error".as_ptr(),
        CURLE_UNSUPPORTED_PROTOCOL => c"Unsupported protocol".as_ptr(),
        CURLE_FAILED_INIT => c"Failed initialization".as_ptr(),
        CURLE_URL_MALFORMAT => c"URL using bad/illegal format or missing URL".as_ptr(),
        CURLE_NOT_BUILT_IN => c"Feature not built in".as_ptr(),
        CURLE_COULDNT_RESOLVE_HOST => c"Could not resolve host name".as_ptr(),
        CURLE_COULDNT_CONNECT => c"Could not connect to server".as_ptr(),
        CURLE_WRITE_ERROR => c"Failed writing received data to disk/application".as_ptr(),
        CURLE_READ_ERROR => c"Failed reading local file/application data".as_ptr(),
        CURLE_OUT_OF_MEMORY => c"Out of memory".as_ptr(),
        CURLE_OPERATION_TIMEDOUT => c"Timeout was reached".as_ptr(),
        CURLE_SSL_CONNECT_ERROR => c"SSL connect error".as_ptr(),
        CURLE_ABORTED_BY_CALLBACK => c"Operation was aborted by an application callback".as_ptr(),
        CURLE_BAD_FUNCTION_ARGUMENT => c"Bad function argument".as_ptr(),
        CURLE_TOO_MANY_REDIRECTS => c"Number of redirects hit maximum amount".as_ptr(),
        CURLE_UNKNOWN_OPTION => c"Unknown option".as_ptr(),
        CURLE_GOT_NOTHING => c"Server returned nothing (no headers, no data)".as_ptr(),
        CURLE_SEND_ERROR => c"Failed sending data to the peer".as_ptr(),
        CURLE_RECV_ERROR => c"Failure when receiving data from the peer".as_ptr(),
        _ => c"Unknown error".as_ptr(),
    }
}

// ---------- Standard XCurl.dll Share Exports ----------

#[no_mangle]
pub unsafe extern "win64" fn curl_share_init() -> *mut CurlShareObj {
    Box::into_raw(Box::new(CurlShareObj { share_mask: 0 }))
}

#[no_mangle]
pub unsafe extern "win64" fn curl_share_cleanup(share: *mut CurlShareObj) -> c_int {
    if share.is_null() {
        return CURLSHE_INVALID;
    }
    drop(Box::from_raw(share));
    CURLSHE_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_share_setopt(
    share: *mut CurlShareObj,
    option: c_int,
    value: usize,
) -> c_int {
    if share.is_null() {
        return CURLSHE_INVALID;
    }
    match option {
        1 => {
            (*share).share_mask |= 1usize << (value & 31);
            CURLSHE_OK
        }
        2 => {
            (*share).share_mask &= !(1usize << (value & 31));
            CURLSHE_OK
        }
        3..=5 => CURLSHE_OK,
        _ => CURLSHE_BAD_OPTION,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_share_strerror(code: c_int) -> *const c_char {
    match code {
        CURLSHE_OK => c"No error".as_ptr(),
        CURLSHE_BAD_OPTION => c"Unknown share option".as_ptr(),
        CURLSHE_INVALID => c"Invalid share handle".as_ptr(),
        _ => c"CURLSHcode unknown".as_ptr(),
    }
}

// ---------- Standard XCurl.dll Date & Version Exports ----------

#[no_mangle]
pub unsafe extern "win64" fn curl_getdate(p: *const c_char, _unused: *const i64) -> i64 {
    if p.is_null() {
        return -1;
    }
    let s = CStr::from_ptr(p).to_string_lossy();
    date::parse_curl_date(&s)
}

#[no_mangle]
pub unsafe extern "win64" fn curl_version() -> *const c_char {
    c"Krait-XCurl/8.0.0 rustls".as_ptr()
}

#[no_mangle]
pub unsafe extern "win64" fn curl_version_info(_age: c_int) -> *const CurlVersionInfoData {
    #[allow(dead_code)]
    struct SyncPtr(*const c_char);
    unsafe impl Sync for SyncPtr {}
    struct SyncProto(*const *const c_char);
    unsafe impl Sync for SyncProto {}

    static PROTOCOLS: [SyncPtr; 3] = [
        SyncPtr(c"http".as_ptr()),
        SyncPtr(c"https".as_ptr()),
        SyncPtr(ptr::null()),
    ];
    static PROTO_LIST: SyncProto = SyncProto(PROTOCOLS.as_ptr().cast());

    static FEATURE_NAMES: [SyncPtr; 3] = [
        SyncPtr(c"SSL".as_ptr()),
        SyncPtr(c"AsynchDNS".as_ptr()),
        SyncPtr(ptr::null()),
    ];
    static FEATURE_LIST: SyncProto = SyncProto(FEATURE_NAMES.as_ptr().cast());

    #[repr(transparent)]
    struct SyncInfo(CurlVersionInfoData);
    unsafe impl Sync for SyncInfo {}

    static VERSION_INFO: SyncInfo = SyncInfo(CurlVersionInfoData {
        age: CURLVERSION_NOW,
        version: c"8.0.0".as_ptr(),
        version_num: 0x0008_0000,
        host: c"x86_64-pc-linux-gnu".as_ptr(),
        features: (1 << 2) | (1 << 6), // SSL | ASYNCHDNS
        ssl_version: c"rustls/0.23".as_ptr(),
        ssl_version_num: 0,
        libz_version: ptr::null(),
        protocols: PROTO_LIST.0,
        ares: ptr::null(),
        ares_num: 0,
        libidn: ptr::null(),
        iconv_ver_num: 0,
        libssh_version: ptr::null(),
        brotli_ver_num: 0,
        brotli_version: ptr::null(),
        nghttp2_ver_num: 0,
        nghttp2_version: ptr::null(),
        quic_version: ptr::null(),
        cainfo: ptr::null(),
        capath: ptr::null(),
        zstd_ver_num: 0,
        zstd_version: ptr::null(),
        hyper_version: ptr::null(),
        gsasl_version: ptr::null(),
        feature_names: FEATURE_LIST.0,
    });
    &VERSION_INFO.0
}

// ---------- Legacy KraitCurl* Exports (preserved for ABI compatibility) ----------

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlSlistAppend(
    list: KraitCurlSlistHandle,
    header: *const c_char,
) -> KraitCurlSlistHandle {
    curl_slist_append(list, header)
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlSlistFreeAll(list: KraitCurlSlistHandle) {
    curl_slist_free_all(list)
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlGlobalInit(flags: u64) -> i32 {
    curl_global_init(flags as c_long)
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlGlobalCleanup() {
    curl_global_cleanup()
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasyInit() -> KraitCurlHandle {
    curl_easy_init()
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasyCleanup(handle: KraitCurlHandle) {
    curl_easy_cleanup(handle)
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasySetOptPtr(
    handle: KraitCurlHandle,
    opt: i32,
    value: *mut c_void,
) -> i32 {
    curl_easy_setopt(handle, opt, value as usize)
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasySetOptLong(
    handle: KraitCurlHandle,
    opt: i32,
    value: i64,
) -> i32 {
    curl_easy_setopt(handle, opt, value as usize)
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlEasyPerform(handle: KraitCurlHandle) -> i32 {
    curl_easy_perform(handle)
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
    let mut val: i32 = 0;
    let rc = curl_easy_getinfo(handle, info, (&mut val as *mut i32).cast());
    if rc == CURLE_OK {
        *out_value = i64::from(val);
    }
    rc
}

#[no_mangle]
pub unsafe extern "win64" fn KraitCurlProbeTlsContext() -> i32 {
    let _cfg = build_tls_config(true, true);
    1
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_pause(handle: *mut CurlEasyObj, _bitmask: c_int) -> c_int {
    if handle.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    CURLE_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_recv(
    handle: *mut CurlEasyObj,
    buffer: *mut c_void,
    _buflen: usize,
    n: *mut usize,
) -> c_int {
    if !n.is_null() {
        *n = 0;
    }
    if handle.is_null() || buffer.is_null() || n.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    CURLE_AGAIN
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_send(
    handle: *mut CurlEasyObj,
    buffer: *const c_void,
    _buflen: usize,
    n: *mut usize,
) -> c_int {
    if !n.is_null() {
        *n = 0;
    }
    if handle.is_null() || buffer.is_null() || n.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    CURLE_AGAIN
}

#[no_mangle]
pub unsafe extern "win64" fn curl_easy_upkeep(handle: *mut CurlEasyObj) -> c_int {
    if handle.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    CURLE_OK
}

#[no_mangle]
pub unsafe extern "win64" fn curl_ws_recv(
    handle: *mut CurlEasyObj,
    buffer: *mut c_void,
    _buflen: usize,
    recv: *mut usize,
    metap: *mut *const CurlWsFrame,
) -> c_int {
    if !recv.is_null() {
        *recv = 0;
    }
    if !metap.is_null() {
        *metap = ptr::null();
    }
    if handle.is_null() || buffer.is_null() || recv.is_null() || metap.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    CURLE_AGAIN
}

#[no_mangle]
pub unsafe extern "win64" fn curl_ws_send(
    handle: *mut CurlEasyObj,
    buffer: *const c_void,
    _buflen: usize,
    sent: *mut usize,
    _fragsize: i64,
    _flags: c_uint,
) -> c_int {
    if !sent.is_null() {
        *sent = 0;
    }
    if handle.is_null() || buffer.is_null() || sent.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    CURLE_AGAIN
}

#[no_mangle]
pub unsafe extern "win64" fn curl_ws_meta(_handle: *mut CurlEasyObj) -> *const CurlWsFrame {
    ptr::null()
}
