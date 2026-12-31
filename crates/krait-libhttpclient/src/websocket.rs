// SPDX-License-Identifier: GPL-3.0-only

use crate::{complete_async_block, E_FAIL, E_INVALIDARG, S_OK};
use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub type HCWebSocketMessageFunction =
    extern "win64" fn(websocket: *mut c_void, incoming_message: *const c_char, ctx: *mut c_void);
pub type HCWebSocketBinaryMessageFunction = extern "win64" fn(
    websocket: *mut c_void,
    incoming_message: *const u8,
    incoming_message_size: u32,
    ctx: *mut c_void,
);
pub type HCWebSocketBinaryMessageFragmentFunction = extern "win64" fn(
    websocket: *mut c_void,
    incoming_message: *const u8,
    incoming_message_size: u32,
    is_last_fragment: bool,
    ctx: *mut c_void,
);
pub type HCWebSocketCloseEventFunction =
    extern "win64" fn(websocket: *mut c_void, close_status: u32, ctx: *mut c_void);

pub type HCWebSocketRoutedHandler = extern "win64" fn(websocket: *mut c_void, ctx: *mut c_void);

pub type HCWebSocketConnectFunction = extern "win64" fn(
    uri: *const c_char,
    sub_protocol: *const c_char,
    websocket: *mut c_void,
    async_block: *mut KraitAsyncBlock,
    context: *mut c_void,
) -> i32;
pub type HCWebSocketSendMessageFunction = extern "win64" fn(
    websocket: *mut c_void,
    message: *const c_char,
    async_block: *mut KraitAsyncBlock,
    context: *mut c_void,
) -> i32;
pub type HCWebSocketSendBinaryMessageFunction = extern "win64" fn(
    websocket: *mut c_void,
    payload_bytes: *const u8,
    payload_size: u32,
    async_block: *mut KraitAsyncBlock,
    context: *mut c_void,
) -> i32;
pub type HCWebSocketDisconnectFunction =
    extern "win64" fn(websocket: *mut c_void, close_status: u32, context: *mut c_void) -> i32;

#[derive(Clone, Copy)]
struct RoutedWsEntry {
    id: i32,
    handler: HCWebSocketRoutedHandler,
    context: usize,
}

#[derive(Default)]
struct WsGlobals {
    routed: Vec<RoutedWsEntry>,
    connect_fn: Option<HCWebSocketConnectFunction>,
    send_msg_fn: Option<HCWebSocketSendMessageFunction>,
    send_bin_fn: Option<HCWebSocketSendBinaryMessageFunction>,
    disconnect_fn: Option<HCWebSocketDisconnectFunction>,
    custom_ctx: usize,
}

fn ws_globals() -> &'static Mutex<WsGlobals> {
    static G: OnceLock<Mutex<WsGlobals>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(WsGlobals::default()))
}

static NEXT_WS_ROUTED_ID: AtomicI32 = AtomicI32::new(1);
static NEXT_WS_ID: AtomicU64 = AtomicU64::new(1);

// Minimal FIPS 180-4 SHA-1 for RFC 6455 Sec-WebSocket-Accept verification.
pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let (chunks, _) = msg.as_chunks::<64>();
    for chunk in chunks {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, &word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn compute_ws_accept_key(client_key: &str) -> String {
    let mut combined = String::with_capacity(client_key.len() + 36);
    combined.push_str(client_key.trim());
    combined.push_str("258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64_encode(&sha1_digest(combined.as_bytes()))
}

fn encode_client_frame(opcode: u8, payload: &[u8], mask_key: [u8; 4]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(14 + payload.len());
    frame.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len <= 125 {
        frame.push(0x80 | (len as u8));
    } else if len <= 65_535 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask_key);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask_key[i & 3]);
    }
    frame
}

fn next_random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    // SAFETY: out is a valid writable buffer of length N.
    let rc = unsafe { libc::getrandom(out.as_mut_ptr().cast(), N, 0) };
    if rc == N as isize {
        return out;
    }
    static COUNTER: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let mut state = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ (u64::from(std::process::id()) << 32)
        ^ COUNTER.fetch_add(0xBF58_476D_1CE4_E5B9, Ordering::Relaxed);
    for chunk in out.chunks_mut(8) {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let bytes = z.to_le_bytes();
        let take = chunk.len().min(8);
        chunk[..take].copy_from_slice(&bytes[..take]);
    }
    out
}

fn has_crlf_or_nul(s: &str) -> bool {
    s.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0)
}

fn ws_text_cstring(payload: &[u8]) -> CString {
    let text = String::from_utf8_lossy(payload);
    if text.as_bytes().contains(&0) {
        let cleaned = text.replace('\0', "\u{FFFD}");
        CString::new(cleaned).unwrap_or_default()
    } else {
        CString::new(text.as_bytes()).unwrap_or_default()
    }
}

fn generate_ws_key() -> String {
    let raw = next_random_bytes::<16>();
    base64_encode(&raw)
}

fn generate_mask_key() -> [u8; 4] {
    next_random_bytes::<4>()
}

fn handshake_timeout() -> Duration {
    let ms = std::env::var("KRAIT_WS_HANDSHAKE_TIMEOUT_MS")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(5_000);
    Duration::from_millis(ms)
}

fn is_valid_ws_upgrade_response(resp_str: &str, expected_accept: &str) -> bool {
    let mut lines = resp_str.split("\r\n");
    let Some(status_line) = lines.next() else {
        return false;
    };
    let status_ok =
        status_line.starts_with("HTTP/1.1 101") || status_line.starts_with("HTTP/1.0 101");
    if !status_ok {
        return false;
    }
    lines.any(|line| {
        line.split_once(':').is_some_and(|(k, v)| {
            k.trim().eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == expected_accept
        })
    })
}

enum WsStream {
    Plain(TcpStream),
    Tls(Box<krait_cloud::TlsStream>),
}

impl Read for WsStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for WsStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

#[derive(Clone)]
enum WsWriter {
    Plain(Arc<Mutex<TcpStream>>),
    Tls(Arc<Mutex<krait_cloud::TlsStream>>),
}

impl WsWriter {
    fn write_all(&self, data: &[u8]) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => {
                let mut sock = s
                    .lock()
                    .map_err(|_| std::io::Error::other("websocket lock poisoned"))?;
                sock.write_all(data)?;
                sock.flush()
            }
            Self::Tls(s) => {
                let mut sock = s
                    .lock()
                    .map_err(|_| std::io::Error::other("websocket TLS lock poisoned"))?;
                sock.write_all(data)?;
                sock.flush()
            }
        }
    }

    fn shutdown(&self) {
        match self {
            Self::Plain(s) => {
                if let Ok(sock) = s.lock() {
                    let _ = sock.shutdown(std::net::Shutdown::Both);
                }
            }
            Self::Tls(s) => {
                if let Ok(mut sock) = s.lock() {
                    sock.conn.send_close_notify();
                    let _ = sock.flush();
                    let _ = sock.get_ref().shutdown(std::net::Shutdown::Both);
                }
            }
        }
    }
}

enum WsReader {
    Plain(TcpStream),
    Tls(Arc<Mutex<krait_cloud::TlsStream>>),
}

impl WsReader {
    fn read_some(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => {
                let mut guard = s
                    .lock()
                    .map_err(|_| std::io::Error::other("websocket TLS lock poisoned"))?;
                let res = guard.read(buf);
                drop(guard);
                if matches!(
                    res,
                    Err(ref e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            || e.kind() == std::io::ErrorKind::TimedOut
                ) {
                    thread::yield_now();
                }
                res
            }
        }
    }
}

fn read_exact_with_stop(
    reader: &mut WsReader,
    buf: &mut [u8],
    stop: &AtomicBool,
    idle_timeout: Duration,
) -> Option<()> {
    let mut filled = 0;
    let mut deadline = Instant::now() + idle_timeout;
    while filled < buf.len() {
        if stop.load(Ordering::Acquire) || Instant::now() >= deadline {
            return None;
        }
        match reader.read_some(&mut buf[filled..]) {
            Ok(0) => return None,
            Ok(n) => {
                filled += n;
                deadline = Instant::now() + idle_timeout;
            }
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut
                    || e.kind() == std::io::ErrorKind::Interrupted =>
            {
                continue;
            }
            Err(_) => return None,
        }
    }
    Some(())
}

fn read_ws_frame(
    reader: &mut WsReader,
    stop: &AtomicBool,
    max_frame_bytes: usize,
) -> Option<(u8, bool, Vec<u8>)> {
    let mut hdr = [0u8; 2];
    loop {
        if stop.load(Ordering::Acquire) {
            return None;
        }
        match reader.read_some(&mut hdr[..1]) {
            Ok(0) => return None,
            Ok(_) => break,
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut
                    || e.kind() == std::io::ErrorKind::Interrupted =>
            {
                continue;
            }
            Err(_) => return None,
        }
    }
    let idle_timeout = Duration::from_secs(5);
    read_exact_with_stop(reader, &mut hdr[1..2], stop, idle_timeout)?;
    let fin = (hdr[0] & 0x80) != 0;
    let opcode = hdr[0] & 0x0F;
    let masked = (hdr[1] & 0x80) != 0;
    let mut len = u64::from(hdr[1] & 0x7F);
    if len == 126 {
        let mut ext = [0u8; 2];
        read_exact_with_stop(reader, &mut ext, stop, idle_timeout)?;
        len = u64::from(u16::from_be_bytes(ext));
    } else if len == 127 {
        let mut ext = [0u8; 8];
        read_exact_with_stop(reader, &mut ext, stop, idle_timeout)?;
        len = u64::from_be_bytes(ext);
    }
    if (opcode & 0x08) != 0 && (!fin || len > 125) {
        return None;
    }
    if len > max_frame_bytes as u64 {
        return None;
    }
    let mask_key = if masked {
        let mut m = [0u8; 4];
        read_exact_with_stop(reader, &mut m, stop, idle_timeout)?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; len as usize];
    if !payload.is_empty() {
        read_exact_with_stop(reader, &mut payload, stop, idle_timeout)?;
    }
    if let Some(m) = mask_key {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i & 3];
        }
    }
    Some((opcode, fin, payload))
}

fn parse_ws_uri(uri: &str) -> Option<(bool, String, u16, String)> {
    let uri = uri.split_once('#').map_or(uri, |(before, _)| before);
    if has_crlf_or_nul(uri) {
        return None;
    }
    let (is_tls, default_port, rest) = if uri.len() >= 5 && uri[..5].eq_ignore_ascii_case("ws://") {
        (false, 80u16, &uri[5..])
    } else if uri.len() >= 6 && uri[..6].eq_ignore_ascii_case("wss://") {
        (true, 443u16, &uri[6..])
    } else {
        return None;
    };
    let (hostport, path) = match rest.find(['/', '?']) {
        Some(i) => {
            let tail = &rest[i..];
            let p = if tail.starts_with('?') {
                format!("/{tail}")
            } else {
                tail.to_owned()
            };
            (&rest[..i], p)
        }
        None => (rest, "/".to_owned()),
    };
    if hostport.contains('@') || hostport.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    let (host, port) = if hostport.starts_with('[') {
        let close = hostport.find(']')?;
        let inner = hostport[1..close].to_owned();
        let after = &hostport[close + 1..];
        let port = if after.is_empty() {
            default_port
        } else {
            let ps = after.strip_prefix(':')?;
            ps.parse::<u16>().ok().filter(|&p| p > 0)?
        };
        (inner, port)
    } else {
        match hostport.rsplit_once(':') {
            Some((h, ps)) => (h.to_owned(), ps.parse::<u16>().ok().filter(|&p| p > 0)?),
            None => (hostport.to_owned(), default_port),
        }
    };
    if host.is_empty() || path.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    Some((is_tls, host, port, path))
}

pub struct HcWebSocketObj {
    pub id: u64,
    pub headers: Vec<(Box<CString>, Box<CString>)>,
    pub proxy_uri: Box<CString>,
    pub max_recv_buf: usize,
    pub msg_fn: Option<HCWebSocketMessageFunction>,
    pub bin_fn: Option<HCWebSocketBinaryMessageFunction>,
    pub bin_frag_fn: Option<HCWebSocketBinaryMessageFragmentFunction>,
    pub close_fn: Option<HCWebSocketCloseEventFunction>,
    pub ctx: usize,
    writer: Option<WsWriter>,
    pub connected: bool,
    pub close_notified: Arc<AtomicBool>,
    pub stop: Arc<AtomicBool>,
    pub reader_thread: Option<JoinHandle<()>>,
    pub last_connect_hr: i32,
    pub last_send_hr: i32,
    pub last_platform_err: u32,
    retired_cstrings: Vec<CString>,
}

impl Default for HcWebSocketObj {
    fn default() -> Self {
        Self {
            id: NEXT_WS_ID.fetch_add(1, Ordering::Relaxed),
            headers: Vec::new(),
            proxy_uri: Box::new(CString::default()),
            max_recv_buf: 64 * 1024,
            msg_fn: None,
            bin_fn: None,
            bin_frag_fn: None,
            close_fn: None,
            ctx: 0,
            writer: None,
            connected: false,
            close_notified: Arc::new(AtomicBool::new(false)),
            stop: Arc::new(AtomicBool::new(false)),
            reader_thread: None,
            last_connect_hr: S_OK,
            last_send_hr: S_OK,
            last_platform_err: 0,
            retired_cstrings: Vec::new(),
        }
    }
}

unsafe fn ws_ref<'a>(websocket: *mut c_void) -> &'a Mutex<HcWebSocketObj> {
    &*websocket.cast::<Mutex<HcWebSocketObj>>()
}

unsafe fn ws_clone_arc(websocket: *mut c_void) -> Arc<Mutex<HcWebSocketObj>> {
    let p = websocket.cast::<Mutex<HcWebSocketObj>>();
    Arc::increment_strong_count(p);
    Arc::from_raw(p)
}

impl Drop for HcWebSocketObj {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(writer) = self.writer.take() {
            let payload = 1000u16.to_be_bytes();
            let frame = encode_client_frame(0x8, &payload, generate_mask_key());
            let _ = writer.write_all(&frame);
            writer.shutdown();
        }
        if let Some(jh) = self.reader_thread.take() {
            if jh.thread().id() != thread::current().id() {
                let _ = jh.join();
            }
        }
    }
}

fn disconnect_handle(arc: &Arc<Mutex<HcWebSocketObj>>, close_status: u32, emit_close: bool) {
    let (stop, writer, reader_thread, close_fn, ctx, was_connected, close_notified) = {
        let mut ws = arc.lock().unwrap_or_else(|e| e.into_inner());
        ws.stop.store(true, Ordering::Release);
        let was_connected = std::mem::replace(&mut ws.connected, false);
        (
            Arc::clone(&ws.stop),
            ws.writer.take(),
            ws.reader_thread.take(),
            ws.close_fn,
            ws.ctx,
            was_connected,
            Arc::clone(&ws.close_notified),
        )
    };
    stop.store(true, Ordering::Release);
    if let Some(writer) = writer {
        let payload = (close_status as u16).to_be_bytes();
        let frame = encode_client_frame(0x8, &payload, generate_mask_key());
        let _ = writer.write_all(&frame);
        writer.shutdown();
    }
    if let Some(jh) = reader_thread {
        if jh.thread().id() != thread::current().id() {
            let _ = jh.join();
        }
    }
    if emit_close && was_connected && !close_notified.swap(true, Ordering::AcqRel) {
        if let Some(cb) = close_fn {
            cb(
                Arc::as_ptr(arc).cast_mut().cast::<c_void>(),
                close_status,
                ctx as *mut c_void,
            );
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct HCWebSocketConnectResult {
    pub websocket: *mut c_void,
    pub error_code: i32,
    pub platform_error_code: u32,
}

impl Default for HCWebSocketConnectResult {
    fn default() -> Self {
        Self {
            websocket: ptr::null_mut(),
            error_code: 0,
            platform_error_code: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct HCWebSocketSendMessageResult {
    pub websocket: *mut c_void,
    pub error_code: i32,
    pub platform_error_code: u32,
}

impl Default for HCWebSocketSendMessageResult {
    fn default() -> Self {
        Self {
            websocket: ptr::null_mut(),
            error_code: 0,
            platform_error_code: 0,
        }
    }
}

const _: () = assert!(core::mem::size_of::<HCWebSocketConnectResult>() == 16);
const _: () = assert!(core::mem::size_of::<HCWebSocketSendMessageResult>() == 16);

#[no_mangle]
pub unsafe extern "win64" fn HCAddWebSocketRoutedHandler(
    handler: Option<HCWebSocketRoutedHandler>,
    context: *mut c_void,
) -> i32 {
    let Some(h) = handler else {
        return 0;
    };
    let id = NEXT_WS_ROUTED_ID.fetch_add(1, Ordering::Relaxed);
    ws_globals()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .routed
        .push(RoutedWsEntry {
            id,
            handler: h,
            context: context as usize,
        });
    id
}

#[no_mangle]
pub unsafe extern "win64" fn HCRemoveWebSocketRoutedHandler(handler_context: i32) {
    ws_globals()
        .lock()
        .unwrap()
        .routed
        .retain(|e| e.id != handler_context);
}

#[no_mangle]
pub unsafe extern "win64" fn HCGetWebSocketFunctions(
    connect_func: *mut Option<HCWebSocketConnectFunction>,
    send_msg_func: *mut Option<HCWebSocketSendMessageFunction>,
    send_bin_func: *mut Option<HCWebSocketSendBinaryMessageFunction>,
    disconnect_func: *mut Option<HCWebSocketDisconnectFunction>,
    context: *mut *mut c_void,
) -> i32 {
    let g = ws_globals().lock().unwrap_or_else(|e| e.into_inner());
    if !connect_func.is_null() {
        *connect_func = g.connect_fn;
    }
    if !send_msg_func.is_null() {
        *send_msg_func = g.send_msg_fn;
    }
    if !send_bin_func.is_null() {
        *send_bin_func = g.send_bin_fn;
    }
    if !disconnect_func.is_null() {
        *disconnect_func = g.disconnect_fn;
    }
    if !context.is_null() {
        *context = g.custom_ctx as *mut c_void;
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCSetWebSocketFunctions(
    connect_func: Option<HCWebSocketConnectFunction>,
    send_msg_func: Option<HCWebSocketSendMessageFunction>,
    send_bin_func: Option<HCWebSocketSendBinaryMessageFunction>,
    disconnect_func: Option<HCWebSocketDisconnectFunction>,
    context: *mut c_void,
) -> i32 {
    let mut g = ws_globals().lock().unwrap_or_else(|e| e.into_inner());
    g.connect_fn = connect_func;
    g.send_msg_fn = send_msg_func;
    g.send_bin_fn = send_bin_func;
    g.disconnect_fn = disconnect_func;
    g.custom_ctx = context as usize;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketCreate(
    websocket: *mut *mut c_void,
    message_func: Option<HCWebSocketMessageFunction>,
    binary_message_func: Option<HCWebSocketBinaryMessageFunction>,
    close_func: Option<HCWebSocketCloseEventFunction>,
    function_context: *mut c_void,
) -> i32 {
    if websocket.is_null() {
        return E_INVALIDARG;
    }
    let obj = HcWebSocketObj {
        id: NEXT_WS_ID.fetch_add(1, Ordering::Relaxed),
        headers: Vec::new(),
        proxy_uri: Box::new(CString::default()),
        max_recv_buf: 64 * 1024,
        msg_fn: message_func,
        bin_fn: binary_message_func,
        bin_frag_fn: None,
        close_fn: close_func,
        ctx: function_context as usize,
        writer: None,
        connected: false,
        close_notified: Arc::new(AtomicBool::new(false)),
        stop: Arc::new(AtomicBool::new(false)),
        reader_thread: None,
        last_connect_hr: S_OK,
        last_send_hr: S_OK,
        last_platform_err: 0,
        retired_cstrings: Vec::new(),
    };
    *websocket = Arc::into_raw(Arc::new(Mutex::new(obj)))
        .cast_mut()
        .cast::<c_void>();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketDuplicateHandle(websocket: *mut c_void) -> *mut c_void {
    if websocket.is_null() {
        return ptr::null_mut();
    }
    Arc::increment_strong_count(websocket.cast::<Mutex<HcWebSocketObj>>());
    websocket
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketCloseHandle(websocket: *mut c_void) -> i32 {
    if websocket.is_null() {
        return E_INVALIDARG;
    }
    Arc::decrement_strong_count(websocket.cast::<Mutex<HcWebSocketObj>>());
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketSetHeader(
    websocket: *mut c_void,
    header_name: *const c_char,
    header_value: *const c_char,
) -> i32 {
    if websocket.is_null() || header_name.is_null() || header_value.is_null() {
        return E_INVALIDARG;
    }
    let name = Box::new(CString::new(CStr::from_ptr(header_name).to_bytes()).unwrap_or_default());
    let val = Box::new(CString::new(CStr::from_ptr(header_value).to_bytes()).unwrap_or_default());
    let mut ws = ws_ref(websocket).lock().unwrap_or_else(|e| e.into_inner());
    let nstr = name.to_string_lossy().into_owned();
    let ws_ref_mut = &mut *ws;
    if let Some(slot) = ws_ref_mut
        .headers
        .iter_mut()
        .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(&nstr))
    {
        let old = std::mem::replace(&mut slot.1, val);
        ws_ref_mut.retired_cstrings.push(*old);
    } else {
        ws_ref_mut.headers.push((name, val));
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketGetHeader(
    websocket: *mut c_void,
    header_name: *const c_char,
    header_value: *mut *const c_char,
) -> i32 {
    if websocket.is_null() || header_name.is_null() || header_value.is_null() {
        return E_INVALIDARG;
    }
    let name = CStr::from_ptr(header_name).to_string_lossy();
    let ws = ws_ref(websocket).lock().unwrap_or_else(|e| e.into_inner());
    *header_value = ws
        .headers
        .iter()
        .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(&name))
        .map_or(ptr::null(), |(_, v)| v.as_ptr());
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketGetHeaderAtIndex(
    websocket: *mut c_void,
    header_index: u32,
    header_name: *mut *const c_char,
    header_value: *mut *const c_char,
) -> i32 {
    if websocket.is_null() || header_name.is_null() || header_value.is_null() {
        return E_INVALIDARG;
    }
    let ws = ws_ref(websocket).lock().unwrap_or_else(|e| e.into_inner());
    let Some((k, v)) = ws.headers.get(header_index as usize) else {
        *header_name = ptr::null();
        *header_value = ptr::null();
        return E_INVALIDARG;
    };
    *header_name = k.as_ptr();
    *header_value = v.as_ptr();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketGetNumHeaders(
    websocket: *mut c_void,
    num_headers: *mut u32,
) -> i32 {
    if websocket.is_null() || num_headers.is_null() {
        return E_INVALIDARG;
    }
    *num_headers = ws_ref(websocket)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .headers
        .len() as u32;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketSetProxyUri(
    websocket: *mut c_void,
    proxy_uri: *const c_char,
) -> i32 {
    if websocket.is_null() {
        return E_INVALIDARG;
    }
    let next_proxy = Box::new(if proxy_uri.is_null() {
        CString::default()
    } else {
        CString::new(CStr::from_ptr(proxy_uri).to_bytes()).unwrap_or_default()
    });
    let mut ws = ws_ref(websocket).lock().unwrap_or_else(|e| e.into_inner());
    let old = std::mem::replace(&mut ws.proxy_uri, next_proxy);
    ws.retired_cstrings.push(*old);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketGetProxyUri(
    websocket: *mut c_void,
    proxy_uri: *mut *const c_char,
) -> i32 {
    if websocket.is_null() || proxy_uri.is_null() {
        return E_INVALIDARG;
    }
    *proxy_uri = ws_ref(websocket)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .proxy_uri
        .as_ptr();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketSetMaxReceiveBufferSize(
    websocket: *mut c_void,
    buffer_size_in_bytes: usize,
) -> i32 {
    if websocket.is_null() {
        return E_INVALIDARG;
    }
    ws_ref(websocket)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .max_recv_buf = buffer_size_in_bytes;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketGetEventFunctions(
    websocket: *mut c_void,
    message_func: *mut Option<HCWebSocketMessageFunction>,
    binary_message_func: *mut Option<HCWebSocketBinaryMessageFunction>,
    close_func: *mut Option<HCWebSocketCloseEventFunction>,
    function_context: *mut *mut c_void,
) -> i32 {
    if websocket.is_null() {
        return E_INVALIDARG;
    }
    let ws = ws_ref(websocket).lock().unwrap_or_else(|e| e.into_inner());
    if !message_func.is_null() {
        *message_func = ws.msg_fn;
    }
    if !binary_message_func.is_null() {
        *binary_message_func = ws.bin_fn;
    }
    if !close_func.is_null() {
        *close_func = ws.close_fn;
    }
    if !function_context.is_null() {
        *function_context = ws.ctx as *mut c_void;
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketGetBinaryMessageFragmentEventFunction(
    websocket: *mut c_void,
    binary_message_fragment_func: *mut Option<HCWebSocketBinaryMessageFragmentFunction>,
    function_context: *mut *mut c_void,
) -> i32 {
    if websocket.is_null() || binary_message_fragment_func.is_null() {
        return E_INVALIDARG;
    }
    let ws = ws_ref(websocket).lock().unwrap_or_else(|e| e.into_inner());
    *binary_message_fragment_func = ws.bin_frag_fn;
    if !function_context.is_null() {
        *function_context = ws.ctx as *mut c_void;
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketSetBinaryMessageFragmentEventFunction(
    websocket: *mut c_void,
    binary_message_fragment_func: Option<HCWebSocketBinaryMessageFragmentFunction>,
) -> i32 {
    if websocket.is_null() {
        return E_INVALIDARG;
    }
    ws_ref(websocket)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .bin_frag_fn = binary_message_fragment_func;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketConnectAsync(
    uri: *const c_char,
    sub_protocol: *const c_char,
    websocket: *mut c_void,
    async_block: *mut KraitAsyncBlock,
) -> i32 {
    if uri.is_null() || websocket.is_null() {
        return E_INVALIDARG;
    }
    let (custom_cb, custom_ctx, routed) = {
        let g = ws_globals().lock().unwrap_or_else(|e| e.into_inner());
        (g.connect_fn, g.custom_ctx, g.routed.clone())
    };
    if let Some(cb) = custom_cb {
        return cb(
            uri,
            sub_protocol,
            websocket,
            async_block,
            custom_ctx as *mut c_void,
        );
    }

    let uri_str = CStr::from_ptr(uri).to_string_lossy().into_owned();
    let sub_str = if sub_protocol.is_null() {
        String::new()
    } else {
        CStr::from_ptr(sub_protocol).to_string_lossy().into_owned()
    };

    let ws_arc = ws_clone_arc(websocket);
    // Cleanly stop any prior connection before reconnecting.
    disconnect_handle(&ws_arc, 1000, false);

    let timeout = handshake_timeout();
    let deadline = Instant::now() + timeout;
    let connect_res = (|| -> Result<WsStream, i32> {
        if has_crlf_or_nul(&sub_str) {
            return Err(E_INVALIDARG);
        }
        let (is_tls, host, port, path) = parse_ws_uri(&uri_str).ok_or(E_INVALIDARG)?;
        let addrs: Vec<std::net::SocketAddr> = (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|_| E_FAIL)?
            .collect();
        if addrs.is_empty() {
            return Err(E_FAIL);
        }
        let mut connected_tcp = None;
        for addr in addrs {
            if let Ok(tcp) = TcpStream::connect_timeout(&addr, timeout) {
                connected_tcp = Some(tcp);
                break;
            }
        }
        let tcp = connected_tcp.ok_or(E_FAIL)?;
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(timeout.min(Duration::from_secs(5))));
        let mut stream = if is_tls {
            WsStream::Tls(Box::new(
                krait_cloud::connect_tls(&host, tcp).map_err(|_| E_FAIL)?,
            ))
        } else {
            WsStream::Plain(tcp)
        };

        let client_key = generate_ws_key();
        let expected_accept = compute_ws_accept_key(&client_key);
        let default_port = if is_tls { 443 } else { 80 };
        let host_disp = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.clone()
        };
        let host_hdr = if port == default_port {
            host_disp
        } else {
            format!("{host_disp}:{port}")
        };
        let mut req = format!(
            "GET {path} HTTP/1.1\r\n\
Host: {host_hdr}\r\n\
Upgrade: websocket\r\n\
Connection: Upgrade\r\n\
Sec-WebSocket-Key: {client_key}\r\n\
Sec-WebSocket-Version: 13\r\n"
        );
        if !sub_str.is_empty() {
            req.push_str(&format!("Sec-WebSocket-Protocol: {sub_str}\r\n"));
        }
        {
            let ws = ws_arc.lock().unwrap_or_else(|e| e.into_inner());
            for (k, v) in &ws.headers {
                let ks = k.to_string_lossy();
                let vs = v.to_string_lossy();
                if has_crlf_or_nul(&ks) || has_crlf_or_nul(&vs) {
                    return Err(E_INVALIDARG);
                }
                req.push_str(&format!("{ks}: {vs}\r\n"));
            }
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).map_err(|_| E_FAIL)?;
        stream.flush().map_err(|_| E_FAIL)?;

        let mut resp = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            if Instant::now() >= deadline {
                return Err(E_FAIL);
            }
            match stream.read(&mut byte) {
                Ok(0) => return Err(E_FAIL),
                Ok(1) => {
                    resp.push(byte[0]);
                    if resp.len() >= 4 && &resp[resp.len() - 4..] == b"\r\n\r\n" {
                        break;
                    }
                    if resp.len() > 8192 {
                        return Err(E_FAIL);
                    }
                }
                Ok(_) => {}
                Err(ref e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut
                        || e.kind() == std::io::ErrorKind::Interrupted =>
                {
                    continue;
                }
                Err(_) => return Err(E_FAIL),
            }
        }
        let resp_str = String::from_utf8_lossy(&resp);
        if !is_valid_ws_upgrade_response(&resp_str, &expected_accept) {
            return Err(E_FAIL);
        }
        Ok(stream)
    })();

    let mut status = S_OK;
    match connect_res {
        Ok(stream) => {
            let (mut reader, writer) = match stream {
                WsStream::Plain(tcp) => {
                    let _ = tcp.set_read_timeout(Some(Duration::from_millis(20)));
                    match tcp.try_clone() {
                        Ok(tx) => (
                            WsReader::Plain(tcp),
                            WsWriter::Plain(Arc::new(Mutex::new(tx))),
                        ),
                        Err(_) => {
                            status = E_FAIL;
                            let mut ws = ws_arc.lock().unwrap_or_else(|e| e.into_inner());
                            ws.last_connect_hr = E_FAIL;
                            ws.last_platform_err = 1;
                            drop(ws);
                            if !async_block.is_null() {
                                (*async_block).result_ptr = websocket;
                            }
                            complete_async_block(async_block, status);
                            return S_OK;
                        }
                    }
                }
                WsStream::Tls(tls) => {
                    let _ = tls
                        .get_ref()
                        .set_read_timeout(Some(Duration::from_millis(20)));
                    let shared = Arc::new(Mutex::new(*tls));
                    (WsReader::Tls(Arc::clone(&shared)), WsWriter::Tls(shared))
                }
            };
            let stop = Arc::new(AtomicBool::new(false));
            let stop_bg = Arc::clone(&stop);
            let close_notified = Arc::new(AtomicBool::new(false));
            let close_notified_bg = Arc::clone(&close_notified);
            let writer_bg = writer.clone();
            let (msg_fn, bin_fn, bin_frag_fn, close_fn, ctx, max_frame) = {
                let mut ws = ws_arc.lock().unwrap_or_else(|e| e.into_inner());
                ws.stop = Arc::clone(&stop);
                ws.connected = true;
                ws.close_notified = close_notified;
                ws.writer = Some(writer);
                ws.last_connect_hr = S_OK;
                ws.last_platform_err = 0;
                (
                    ws.msg_fn,
                    ws.bin_fn,
                    ws.bin_frag_fn,
                    ws.close_fn,
                    ws.ctx,
                    ws.max_recv_buf.clamp(64 * 1024, 64 * 1024 * 1024),
                )
            };
            let weak_ws: Weak<Mutex<HcWebSocketObj>> = Arc::downgrade(&ws_arc);
            let with_handle = |weak: &Weak<Mutex<HcWebSocketObj>>, f: &dyn Fn(*mut c_void)| {
                if let Some(arc) = weak.upgrade() {
                    f(Arc::as_ptr(&arc).cast_mut().cast::<c_void>());
                }
            };
            let jh = thread::spawn(move || {
                let mut frag_opcode: Option<u8> = None;
                let mut frag_buf: Vec<u8> = Vec::new();
                let mut got_close = false;
                while let Some((opcode, fin, payload)) =
                    read_ws_frame(&mut reader, &stop_bg, max_frame)
                {
                    match opcode {
                        0x0 => {
                            if let Some(orig) = frag_opcode {
                                if orig == 0x2 {
                                    if let Some(cb) = bin_frag_fn {
                                        with_handle(&weak_ws, &|ws_ptr| {
                                            cb(
                                                ws_ptr,
                                                payload.as_ptr(),
                                                payload.len() as u32,
                                                fin,
                                                ctx as *mut c_void,
                                            );
                                        });
                                    }
                                }
                                let should_buffer = orig == 0x1 || bin_fn.is_some();
                                if should_buffer {
                                    if frag_buf.len().saturating_add(payload.len()) > max_frame {
                                        break;
                                    }
                                    frag_buf.extend_from_slice(&payload);
                                }
                                if fin {
                                    let assembled = std::mem::take(&mut frag_buf);
                                    frag_opcode = None;
                                    if orig == 0x1 {
                                        if let Some(cb) = msg_fn {
                                            let cstr = ws_text_cstring(&assembled);
                                            with_handle(&weak_ws, &|ws_ptr| {
                                                cb(ws_ptr, cstr.as_ptr(), ctx as *mut c_void);
                                            });
                                        }
                                    } else if orig == 0x2 {
                                        if let Some(cb) = bin_fn {
                                            with_handle(&weak_ws, &|ws_ptr| {
                                                cb(
                                                    ws_ptr,
                                                    assembled.as_ptr(),
                                                    assembled.len() as u32,
                                                    ctx as *mut c_void,
                                                );
                                            });
                                        }
                                    }
                                }
                            }
                        }
                        0x1 => {
                            if fin {
                                frag_opcode = None;
                                frag_buf.clear();
                                if let Some(cb) = msg_fn {
                                    let cstr = ws_text_cstring(&payload);
                                    with_handle(&weak_ws, &|ws_ptr| {
                                        cb(ws_ptr, cstr.as_ptr(), ctx as *mut c_void);
                                    });
                                }
                            } else {
                                frag_opcode = Some(0x1);
                                frag_buf = payload;
                            }
                        }
                        0x2 => {
                            if fin {
                                frag_opcode = None;
                                frag_buf.clear();
                                if let Some(cb) = bin_frag_fn {
                                    with_handle(&weak_ws, &|ws_ptr| {
                                        cb(
                                            ws_ptr,
                                            payload.as_ptr(),
                                            payload.len() as u32,
                                            true,
                                            ctx as *mut c_void,
                                        );
                                    });
                                }
                                if let Some(cb) = bin_fn {
                                    with_handle(&weak_ws, &|ws_ptr| {
                                        cb(
                                            ws_ptr,
                                            payload.as_ptr(),
                                            payload.len() as u32,
                                            ctx as *mut c_void,
                                        );
                                    });
                                }
                            } else {
                                if let Some(cb) = bin_frag_fn {
                                    with_handle(&weak_ws, &|ws_ptr| {
                                        cb(
                                            ws_ptr,
                                            payload.as_ptr(),
                                            payload.len() as u32,
                                            false,
                                            ctx as *mut c_void,
                                        );
                                    });
                                }
                                frag_opcode = Some(0x2);
                                if bin_fn.is_some() {
                                    frag_buf = payload;
                                } else {
                                    frag_buf.clear();
                                }
                            }
                        }
                        0x9 => {
                            let pong = encode_client_frame(0xA, &payload, generate_mask_key());
                            let _ = writer_bg.write_all(&pong);
                        }
                        0x8 => {
                            got_close = true;
                            let close_code = if payload.len() >= 2 {
                                u32::from(u16::from_be_bytes([payload[0], payload[1]]))
                            } else {
                                1000
                            };
                            let echo = (close_code as u16).to_be_bytes();
                            let frame = encode_client_frame(0x8, &echo, generate_mask_key());
                            let _ = writer_bg.write_all(&frame);
                            if let Some(arc) = weak_ws.upgrade() {
                                arc.lock().unwrap_or_else(|e| e.into_inner()).connected = false;
                            }
                            if !close_notified_bg.swap(true, Ordering::AcqRel) {
                                if let Some(cb) = close_fn {
                                    with_handle(&weak_ws, &|ws_ptr| {
                                        cb(ws_ptr, close_code, ctx as *mut c_void);
                                    });
                                }
                            }
                            break;
                        }
                        _ => {}
                    }
                }
                if !got_close && !stop_bg.load(Ordering::Acquire) {
                    if let Some(arc) = weak_ws.upgrade() {
                        arc.lock().unwrap_or_else(|e| e.into_inner()).connected = false;
                    }
                    if !close_notified_bg.swap(true, Ordering::AcqRel) {
                        if let Some(cb) = close_fn {
                            with_handle(&weak_ws, &|ws_ptr| {
                                cb(ws_ptr, 1006, ctx as *mut c_void);
                            });
                        }
                    }
                }
            });
            ws_arc
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reader_thread = Some(jh);
            for r in routed {
                (r.handler)(websocket, r.context as *mut c_void);
            }
        }
        Err(hr) => {
            status = hr;
            let mut ws = ws_arc.lock().unwrap_or_else(|e| e.into_inner());
            ws.last_connect_hr = hr;
            ws.last_platform_err = 1;
        }
    }

    if !async_block.is_null() {
        (*async_block).result_ptr = websocket;
    }
    complete_async_block(async_block, status);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCGetWebSocketConnectResult(
    async_block: *mut KraitAsyncBlock,
    result: *mut HCWebSocketConnectResult,
) -> i32 {
    if async_block.is_null() || result.is_null() {
        return E_INVALIDARG;
    }
    let hr = (*async_block).status;
    *result = HCWebSocketConnectResult {
        websocket: (*async_block).result_ptr,
        error_code: hr,
        platform_error_code: u32::from(hr != S_OK),
    };
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketSendMessageAsync(
    websocket: *mut c_void,
    message: *const c_char,
    async_block: *mut KraitAsyncBlock,
) -> i32 {
    if websocket.is_null() || message.is_null() {
        return E_INVALIDARG;
    }
    let (custom_cb, custom_ctx) = {
        let g = ws_globals().lock().unwrap_or_else(|e| e.into_inner());
        (g.send_msg_fn, g.custom_ctx)
    };
    if let Some(cb) = custom_cb {
        return cb(websocket, message, async_block, custom_ctx as *mut c_void);
    }
    let payload = CStr::from_ptr(message).to_bytes();
    let writer_opt = ws_ref(websocket)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .writer
        .clone();
    let status = if let Some(writer) = writer_opt {
        let frame = encode_client_frame(0x1, payload, generate_mask_key());
        if writer.write_all(&frame).is_ok() {
            S_OK
        } else {
            E_FAIL
        }
    } else {
        E_FAIL
    };
    let mut ws = ws_ref(websocket).lock().unwrap_or_else(|e| e.into_inner());
    ws.last_send_hr = status;
    ws.last_platform_err = u32::from(status != S_OK);
    drop(ws);
    if !async_block.is_null() {
        (*async_block).result_ptr = websocket;
    }
    complete_async_block(async_block, status);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketSendBinaryMessageAsync(
    websocket: *mut c_void,
    payload_bytes: *const u8,
    payload_size: u32,
    async_block: *mut KraitAsyncBlock,
) -> i32 {
    if websocket.is_null() || (payload_size > 0 && payload_bytes.is_null()) {
        return E_INVALIDARG;
    }
    let (custom_cb, custom_ctx) = {
        let g = ws_globals().lock().unwrap_or_else(|e| e.into_inner());
        (g.send_bin_fn, g.custom_ctx)
    };
    if let Some(cb) = custom_cb {
        return cb(
            websocket,
            payload_bytes,
            payload_size,
            async_block,
            custom_ctx as *mut c_void,
        );
    }
    let payload = if payload_size > 0 {
        core::slice::from_raw_parts(payload_bytes, payload_size as usize)
    } else {
        &[]
    };
    let writer_opt = ws_ref(websocket)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .writer
        .clone();
    let status = if let Some(writer) = writer_opt {
        let frame = encode_client_frame(0x2, payload, generate_mask_key());
        if writer.write_all(&frame).is_ok() {
            S_OK
        } else {
            E_FAIL
        }
    } else {
        E_FAIL
    };
    let mut ws = ws_ref(websocket).lock().unwrap_or_else(|e| e.into_inner());
    ws.last_send_hr = status;
    ws.last_platform_err = u32::from(status != S_OK);
    drop(ws);
    if !async_block.is_null() {
        (*async_block).result_ptr = websocket;
    }
    complete_async_block(async_block, status);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCGetWebSocketSendMessageResult(
    async_block: *mut KraitAsyncBlock,
    result: *mut HCWebSocketSendMessageResult,
) -> i32 {
    if async_block.is_null() || result.is_null() {
        return E_INVALIDARG;
    }
    let hr = (*async_block).status;
    *result = HCWebSocketSendMessageResult {
        websocket: (*async_block).result_ptr,
        error_code: hr,
        platform_error_code: u32::from(hr != S_OK),
    };
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn HCWebSocketDisconnect(websocket: *mut c_void) -> i32 {
    if websocket.is_null() {
        return E_INVALIDARG;
    }
    let (custom_cb, custom_ctx) = {
        let g = ws_globals().lock().unwrap_or_else(|e| e.into_inner());
        (g.disconnect_fn, g.custom_ctx)
    };
    if let Some(cb) = custom_cb {
        return cb(websocket, 1000, custom_ctx as *mut c_void);
    }
    let ws_arc = ws_clone_arc(websocket);
    disconnect_handle(&ws_arc, 1000, true);
    S_OK
}
