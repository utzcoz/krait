// SPDX-License-Identifier: GPL-3.0-only

use std::ffi::{c_char, c_int, c_uint, CStr};
use std::ptr;

pub const CURLUE_OK: c_int = 0;
pub const CURLUE_BAD_HANDLE: c_int = 1;
pub const CURLUE_BAD_PARTPOINTER: c_int = 2;
pub const CURLUE_MALFORMED_INPUT: c_int = 3;
pub const CURLUE_BAD_PORT_NUMBER: c_int = 4;
pub const CURLUE_UNSUPPORTED_SCHEME: c_int = 5;
pub const CURLUE_URLDECODE: c_int = 6;
pub const CURLUE_OUT_OF_MEMORY: c_int = 7;
pub const CURLUE_USER_NOT_ALLOWED: c_int = 8;
pub const CURLUE_UNKNOWN_PART: c_int = 9;
pub const CURLUE_NO_SCHEME: c_int = 10;
pub const CURLUE_NO_USER: c_int = 11;
pub const CURLUE_NO_PASSWORD: c_int = 12;
pub const CURLUE_NO_OPTIONS: c_int = 13;
pub const CURLUE_NO_HOST: c_int = 14;
pub const CURLUE_NO_PORT: c_int = 15;
pub const CURLUE_NO_QUERY: c_int = 16;
pub const CURLUE_NO_FRAGMENT: c_int = 17;
pub const CURLUE_NO_ZONEID: c_int = 18;

pub const CURLUPART_URL: c_int = 0;
pub const CURLUPART_SCHEME: c_int = 1;
pub const CURLUPART_USER: c_int = 2;
pub const CURLUPART_PASSWORD: c_int = 3;
pub const CURLUPART_OPTIONS: c_int = 4;
pub const CURLUPART_HOST: c_int = 5;
pub const CURLUPART_PORT: c_int = 6;
pub const CURLUPART_PATH: c_int = 7;
pub const CURLUPART_QUERY: c_int = 8;
pub const CURLUPART_FRAGMENT: c_int = 9;
pub const CURLUPART_ZONEID: c_int = 10;

pub const CURLU_DEFAULT_PORT: c_uint = 1 << 0;
pub const CURLU_NO_DEFAULT_PORT: c_uint = 1 << 1;
pub const CURLU_URLDECODE: c_uint = 1 << 6;
pub const CURLU_URLENCODE: c_uint = 1 << 7;
pub const CURLU_APPENDQUERY: c_uint = 1 << 8;

#[derive(Debug, Clone, Default)]
pub struct CurlUrlObj {
    pub scheme: Option<String>,
    pub user: Option<String>,
    pub password: Option<String>,
    pub options: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub path: Option<String>,
    pub query: Option<String>,
    pub fragment: Option<String>,
    pub zoneid: Option<String>,
}

pub fn default_port_for_scheme(scheme: &str) -> Option<u16> {
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

pub fn percent_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            let hex = b"0123456789ABCDEF";
            out.push(hex[(b >> 4) as usize] as char);
            out.push(hex[(b & 0x0F) as usize] as char);
        }
    }
    out
}

pub fn percent_encode_keep_delims(s: &str, keep: &[u8]) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') || keep.contains(&b)
        {
            out.push(b as char);
        } else {
            out.push('%');
            let hex = b"0123456789ABCDEF";
            out.push(hex[(b >> 4) as usize] as char);
            out.push(hex[(b & 0x0F) as usize] as char);
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn percent_decode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

pub unsafe fn malloc_bytes_with_nul(bytes: &[u8]) -> *mut c_char {
    let len = bytes.len();
    let ptr = libc::malloc(len + 1).cast::<u8>();
    if ptr.is_null() {
        return ptr::null_mut();
    }
    if len > 0 {
        ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, len);
    }
    *ptr.add(len) = 0;
    ptr.cast::<c_char>()
}

pub unsafe fn malloc_cstr(s: &str) -> *mut c_char {
    malloc_bytes_with_nul(s.as_bytes())
}

fn normalize_path(path: &str) -> String {
    let mut segs: Vec<&str> = Vec::new();
    let trailing_slash = path.ends_with('/') || path.ends_with("/.") || path.ends_with("/..");
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            s => segs.push(s),
        }
    }
    if segs.is_empty() {
        "/".to_owned()
    } else {
        let mut out = format!("/{}", segs.join("/"));
        if trailing_slash && !out.ends_with('/') {
            out.push('/');
        }
        out
    }
}

impl CurlUrlObj {
    pub fn parse_full(&mut self, input: &str) -> c_int {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return CURLUE_MALFORMED_INPUT;
        }
        if !trimmed.starts_with("//") {
            if let Some(scheme_pos) = trimmed.find("://") {
                let first_delim = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
                if scheme_pos < first_delim {
                    return self.parse_absolute(trimmed);
                }
            }
        }
        self.resolve_relative(trimmed)
    }

    fn parse_absolute(&mut self, trimmed: &str) -> c_int {
        let Some((raw_scheme, after_scheme)) = trimmed.split_once("://") else {
            return CURLUE_MALFORMED_INPUT;
        };
        if raw_scheme.is_empty()
            || !raw_scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        {
            return CURLUE_MALFORMED_INPUT;
        }
        let scheme = raw_scheme.to_ascii_lowercase();

        let (no_frag, fragment) = match after_scheme.split_once('#') {
            Some((a, f)) => (a, Some(f.to_owned())),
            None => (after_scheme, None),
        };
        let (no_query, query) = match no_frag.split_once('?') {
            Some((a, q)) => (a, Some(q.to_owned())),
            None => (no_frag, None),
        };
        let (authority, raw_path) = match no_query.find('/') {
            Some(idx) => (&no_query[..idx], &no_query[idx..]),
            None => (no_query, "/"),
        };
        if authority.is_empty() {
            return CURLUE_NO_HOST;
        }

        let (userinfo, hostport) = match authority.rsplit_once('@') {
            Some((u, hp)) => (Some(u), hp),
            None => (None, authority),
        };
        let (user, password) = match userinfo {
            Some(ui) => match ui.split_once(':') {
                Some((u, p)) => (Some(u.to_owned()), Some(p.to_owned())),
                None => (Some(ui.to_owned()), None),
            },
            None => (None, None),
        };

        let (host, port, zoneid) = if hostport.starts_with('[') {
            let Some(close) = hostport.find(']') else {
                return CURLUE_MALFORMED_INPUT;
            };
            let inside = &hostport[1..close];
            if inside.is_empty() {
                return CURLUE_NO_HOST;
            }
            let (h, z) = match inside.split_once('%') {
                Some((addr, zone)) => {
                    let zone = zone.strip_prefix("25").unwrap_or(zone);
                    (format!("[{addr}]"), Some(zone.to_owned()))
                }
                None => (format!("[{inside}]"), None),
            };
            let rest = &hostport[close + 1..];
            let port = if rest.is_empty() {
                None
            } else if let Some(ps) = rest.strip_prefix(':') {
                let Ok(p) = ps.parse::<u16>() else {
                    return CURLUE_BAD_PORT_NUMBER;
                };
                if p == 0 {
                    return CURLUE_BAD_PORT_NUMBER;
                }
                Some(p)
            } else {
                return CURLUE_MALFORMED_INPUT;
            };
            (h, port, z)
        } else {
            match hostport.rsplit_once(':') {
                Some((h, ps)) if !ps.is_empty() => {
                    if h.contains(':') {
                        return CURLUE_MALFORMED_INPUT;
                    }
                    let Ok(p) = ps.parse::<u16>() else {
                        return CURLUE_BAD_PORT_NUMBER;
                    };
                    if p == 0 {
                        return CURLUE_BAD_PORT_NUMBER;
                    }
                    (h.to_owned(), Some(p), None)
                }
                Some((h, _)) => {
                    if h.contains(':') {
                        return CURLUE_MALFORMED_INPUT;
                    }
                    (h.to_owned(), None, None)
                }
                None => (hostport.to_owned(), None, None),
            }
        };

        if host.is_empty() {
            return CURLUE_NO_HOST;
        }
        if host.bytes().any(|b| b.is_ascii_whitespace() || b < 0x20) {
            return CURLUE_MALFORMED_INPUT;
        }

        self.scheme = Some(scheme);
        self.user = user;
        self.password = password;
        self.options = None;
        self.host = Some(host);
        self.port = port;
        self.path = Some(if raw_path.is_empty() {
            "/".to_owned()
        } else {
            raw_path.to_owned()
        });
        self.query = query;
        self.fragment = fragment;
        self.zoneid = zoneid;
        CURLUE_OK
    }

    pub fn resolve_relative(&mut self, rel: &str) -> c_int {
        if self.scheme.is_none() || self.host.is_none() {
            return CURLUE_NO_SCHEME;
        }
        if let Some(after_slashes) = rel.strip_prefix("//") {
            let scheme = self.scheme.clone().unwrap_or_else(|| "http".to_owned());
            return self.parse_absolute(&format!("{scheme}://{after_slashes}"));
        }
        let (no_frag, frag) = match rel.split_once('#') {
            Some((a, f)) => (a, Some(f.to_owned())),
            None => (rel, None),
        };
        let (path_part, query) = match no_frag.split_once('?') {
            Some((a, q)) => (a, Some(q.to_owned())),
            None => (no_frag, None),
        };
        if path_part.starts_with('/') {
            self.path = Some(normalize_path(path_part));
        } else if !path_part.is_empty() {
            let base = self.path.as_deref().unwrap_or("/");
            let dir = match base.rfind('/') {
                Some(idx) => &base[..=idx],
                None => "/",
            };
            self.path = Some(normalize_path(&format!("{dir}{path_part}")));
        }
        if query.is_some() || !path_part.is_empty() {
            self.query = query;
        }
        self.fragment = frag;
        CURLUE_OK
    }

    pub fn render_url(&self, flags: c_uint) -> Result<String, c_int> {
        let scheme = self.scheme.as_deref().ok_or(CURLUE_NO_SCHEME)?;
        let host = self.host.as_deref().ok_or(CURLUE_NO_HOST)?;
        let mut out = format!("{scheme}://");
        if let Some(ref u) = self.user {
            out.push_str(u);
            if let Some(ref p) = self.password {
                out.push(':');
                out.push_str(p);
            }
            out.push('@');
        }
        if let (true, Some(ref z)) = (host.starts_with('[') && host.ends_with(']'), &self.zoneid) {
            out.push_str(&host[..host.len() - 1]);
            out.push('%');
            out.push_str("25");
            out.push_str(z);
            out.push(']');
        } else {
            out.push_str(host);
        }
        let def_port = default_port_for_scheme(scheme);
        let eff_port = self.port.or(if (flags & CURLU_DEFAULT_PORT) != 0 {
            def_port
        } else {
            None
        });
        if let Some(p) = eff_port {
            let skip = (flags & CURLU_NO_DEFAULT_PORT) != 0 && def_port == Some(p);
            if !skip {
                out.push(':');
                out.push_str(&p.to_string());
            }
        }
        if let Some(ref path) = self.path {
            if !path.starts_with('/') {
                out.push('/');
            }
            out.push_str(path);
        } else {
            out.push('/');
        }
        if let Some(ref q) = self.query {
            out.push('?');
            out.push_str(q);
        }
        if let Some(ref f) = self.fragment {
            out.push('#');
            out.push_str(f);
        }
        Ok(out)
    }

    pub fn set_part(&mut self, part: c_int, value: Option<&str>, flags: c_uint) -> c_int {
        let encode = (flags & CURLU_URLENCODE) != 0;
        let enc_val = |s: &str, keep: &[u8]| {
            if encode {
                percent_encode_keep_delims(s, keep)
            } else {
                s.to_owned()
            }
        };
        match part {
            CURLUPART_URL => match value {
                Some(s) => self.parse_full(s),
                None => {
                    *self = Self::default();
                    CURLUE_OK
                }
            },
            CURLUPART_SCHEME => {
                self.scheme = value.map(|s| s.to_ascii_lowercase());
                CURLUE_OK
            }
            CURLUPART_USER => {
                self.user = value.map(|s| enc_val(s, &[]));
                CURLUE_OK
            }
            CURLUPART_PASSWORD => {
                self.password = value.map(|s| enc_val(s, &[]));
                CURLUE_OK
            }
            CURLUPART_OPTIONS => {
                self.options = value.map(str::to_owned);
                CURLUE_OK
            }
            CURLUPART_HOST => {
                self.host = value.map(str::to_owned);
                CURLUE_OK
            }
            CURLUPART_PORT => match value {
                None => {
                    self.port = None;
                    CURLUE_OK
                }
                Some(s) => match s.parse::<u16>() {
                    Ok(p) if p > 0 => {
                        self.port = Some(p);
                        CURLUE_OK
                    }
                    _ => CURLUE_BAD_PORT_NUMBER,
                },
            },
            CURLUPART_PATH => {
                self.path = value.map(|s| {
                    let v = enc_val(s, b"/");
                    if v.starts_with('/') {
                        v
                    } else {
                        format!("/{v}")
                    }
                });
                CURLUE_OK
            }
            CURLUPART_QUERY => match value {
                None => {
                    self.query = None;
                    CURLUE_OK
                }
                Some(s) => {
                    let q = s.strip_prefix('?').unwrap_or(s);
                    let encoded = enc_val(q, b"=&+");
                    if (flags & CURLU_APPENDQUERY) != 0 {
                        match self.query {
                            Some(ref mut existing) if !existing.is_empty() => {
                                existing.push('&');
                                existing.push_str(&encoded);
                            }
                            _ => self.query = Some(encoded),
                        }
                    } else {
                        self.query = Some(encoded);
                    }
                    CURLUE_OK
                }
            },
            CURLUPART_FRAGMENT => {
                self.fragment = value.map(|s| {
                    let f = s.strip_prefix('#').unwrap_or(s);
                    enc_val(f, &[])
                });
                CURLUE_OK
            }
            CURLUPART_ZONEID => {
                self.zoneid = value.map(str::to_owned);
                CURLUE_OK
            }
            _ => CURLUE_UNKNOWN_PART,
        }
    }

    pub fn get_part(&self, part: c_int, flags: c_uint) -> Result<String, c_int> {
        let decode = (flags & CURLU_URLDECODE) != 0;
        let maybe_decode = |s: String| {
            if decode {
                String::from_utf8_lossy(&percent_decode(s.as_bytes())).into_owned()
            } else {
                s
            }
        };
        match part {
            CURLUPART_URL => self.render_url(flags),
            CURLUPART_SCHEME => self
                .scheme
                .clone()
                .map(maybe_decode)
                .ok_or(CURLUE_NO_SCHEME),
            CURLUPART_USER => self.user.clone().map(maybe_decode).ok_or(CURLUE_NO_USER),
            CURLUPART_PASSWORD => self
                .password
                .clone()
                .map(maybe_decode)
                .ok_or(CURLUE_NO_PASSWORD),
            CURLUPART_OPTIONS => self
                .options
                .clone()
                .map(maybe_decode)
                .ok_or(CURLUE_NO_OPTIONS),
            CURLUPART_HOST => self.host.clone().map(maybe_decode).ok_or(CURLUE_NO_HOST),
            CURLUPART_PORT => self
                .port
                .or_else(|| {
                    if (flags & CURLU_DEFAULT_PORT) != 0 {
                        self.scheme.as_deref().and_then(default_port_for_scheme)
                    } else {
                        None
                    }
                })
                .map(|p| p.to_string())
                .ok_or(CURLUE_NO_PORT),
            CURLUPART_PATH => Ok(maybe_decode(
                self.path.clone().unwrap_or_else(|| "/".to_owned()),
            )),
            CURLUPART_QUERY => self.query.clone().map(maybe_decode).ok_or(CURLUE_NO_QUERY),
            CURLUPART_FRAGMENT => self
                .fragment
                .clone()
                .map(maybe_decode)
                .ok_or(CURLUE_NO_FRAGMENT),
            CURLUPART_ZONEID => self
                .zoneid
                .clone()
                .map(maybe_decode)
                .ok_or(CURLUE_NO_ZONEID),
            _ => Err(CURLUE_UNKNOWN_PART),
        }
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_url() -> *mut CurlUrlObj {
    Box::into_raw(Box::new(CurlUrlObj::default()))
}

#[no_mangle]
pub unsafe extern "win64" fn curl_url_cleanup(handle: *mut CurlUrlObj) {
    if !handle.is_null() {
        drop(Box::from_raw(handle));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_url_dup(handle: *mut CurlUrlObj) -> *mut CurlUrlObj {
    if handle.is_null() {
        return ptr::null_mut();
    }
    Box::into_raw(Box::new((*handle).clone()))
}

#[no_mangle]
pub unsafe extern "win64" fn curl_url_set(
    handle: *mut CurlUrlObj,
    part: c_int,
    content: *const c_char,
    flags: c_uint,
) -> c_int {
    if handle.is_null() {
        return CURLUE_BAD_HANDLE;
    }
    let val = if content.is_null() {
        None
    } else {
        Some(CStr::from_ptr(content).to_string_lossy().into_owned())
    };
    (*handle).set_part(part, val.as_deref(), flags)
}

#[no_mangle]
pub unsafe extern "win64" fn curl_url_get(
    handle: *mut CurlUrlObj,
    what: c_int,
    part: *mut *mut c_char,
    flags: c_uint,
) -> c_int {
    if handle.is_null() {
        return CURLUE_BAD_HANDLE;
    }
    if part.is_null() {
        return CURLUE_BAD_PARTPOINTER;
    }
    *part = ptr::null_mut();
    match (*handle).get_part(what, flags) {
        Ok(s) => {
            let c = malloc_cstr(&s);
            if c.is_null() {
                CURLUE_OUT_OF_MEMORY
            } else {
                *part = c;
                CURLUE_OK
            }
        }
        Err(code) => code,
    }
}
