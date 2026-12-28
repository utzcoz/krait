// SPDX-License-Identifier: GPL-3.0-only
// All POSIX-colliding socket functions use the `ws2x_` prefix in Rust so Linux
// ELF symbol resolution never shadows libc. The Windows PE32+ shim exports the
// exact Winsock2 names via ws2_32_x.def.

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

thread_local! {
    static WSA_LAST_ERROR: Cell<i32> = const { Cell::new(0) };
}

fn events() -> &'static Mutex<HashMap<u64, bool>> {
    static EVENTS: OnceLock<Mutex<HashMap<u64, bool>>> = OnceLock::new();
    EVENTS.get_or_init(|| Mutex::new(HashMap::new()))
}

static NEXT_EVENT: AtomicU64 = AtomicU64::new(1);

fn capture_errno() {
    let e = unsafe { *libc::__errno_location() };
    WSA_LAST_ERROR.with(|c| c.set(e));
}

#[no_mangle]
pub unsafe extern "win64" fn WSAStartup(version_requested: u16, wsa_data: *mut u8) -> i32 {
    if !wsa_data.is_null() {
        let mut p = wsa_data;
        let ver_bytes = version_requested.to_le_bytes();
        *p = ver_bytes[0];
        p = p.add(1);
        *p = ver_bytes[1];
        p = p.add(1);
        *p = 2;
        p = p.add(1);
        *p = 2;
    }
    WSA_LAST_ERROR.with(|c| c.set(0));
    0
}

#[no_mangle]
pub unsafe extern "win64" fn WSACleanup() -> i32 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn WSAGetLastError() -> i32 {
    WSA_LAST_ERROR.with(Cell::get)
}

#[no_mangle]
pub unsafe extern "win64" fn WSASetLastError(err: i32) {
    WSA_LAST_ERROR.with(|c| c.set(err));
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_socket(domain: i32, sock_type: i32, protocol: i32) -> i64 {
    let fd = libc::socket(domain, sock_type, protocol);
    if fd < 0 {
        capture_errno();
        return -1;
    }
    i64::from(fd)
}

#[no_mangle]
pub unsafe extern "win64" fn closesocket(sock: i64) -> i32 {
    if libc::close(sock as c_int) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ioctlsocket(sock: i64, cmd: u64, argp: *mut u32) -> i32 {
    if argp.is_null() {
        return -1;
    }
    if libc::ioctl(sock as c_int, cmd, argp) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_bind(sock: i64, addr: *const libc::sockaddr, len: u32) -> i32 {
    if libc::bind(sock as c_int, addr, len) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_listen(sock: i64, backlog: i32) -> i32 {
    if libc::listen(sock as c_int, backlog) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_accept(
    sock: i64,
    addr: *mut libc::sockaddr,
    len: *mut u32,
) -> i64 {
    let fd = libc::accept(sock as c_int, addr, len);
    if fd < 0 {
        capture_errno();
        -1
    } else {
        i64::from(fd)
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_connect(sock: i64, addr: *const libc::sockaddr, len: u32) -> i32 {
    if libc::connect(sock as c_int, addr, len) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_send(
    sock: i64,
    buf: *const c_void,
    len: usize,
    flags: i32,
) -> i32 {
    let n = libc::send(sock as c_int, buf, len, flags);
    if n < 0 {
        capture_errno();
        -1
    } else {
        n as i32
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_recv(sock: i64, buf: *mut c_void, len: usize, flags: i32) -> i32 {
    let n = libc::recv(sock as c_int, buf, len, flags);
    if n < 0 {
        capture_errno();
        -1
    } else {
        n as i32
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_sendto(
    sock: i64,
    buf: *const c_void,
    len: usize,
    flags: i32,
    addr: *const libc::sockaddr,
    addr_len: u32,
) -> i32 {
    let n = libc::sendto(sock as c_int, buf, len, flags, addr, addr_len);
    if n < 0 {
        capture_errno();
        -1
    } else {
        n as i32
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_recvfrom(
    sock: i64,
    buf: *mut c_void,
    len: usize,
    flags: i32,
    addr: *mut libc::sockaddr,
    addr_len: *mut u32,
) -> i32 {
    let n = libc::recvfrom(sock as c_int, buf, len, flags, addr, addr_len);
    if n < 0 {
        capture_errno();
        -1
    } else {
        n as i32
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_shutdown(sock: i64, how: i32) -> i32 {
    if libc::shutdown(sock as c_int, how) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_setsockopt(
    sock: i64,
    level: i32,
    optname: i32,
    optval: *const c_void,
    optlen: u32,
) -> i32 {
    if libc::setsockopt(sock as c_int, level, optname, optval, optlen) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_getsockopt(
    sock: i64,
    level: i32,
    optname: i32,
    optval: *mut c_void,
    optlen: *mut u32,
) -> i32 {
    if libc::getsockopt(sock as c_int, level, optname, optval, optlen) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_getsockname(
    sock: i64,
    addr: *mut libc::sockaddr,
    len: *mut u32,
) -> i32 {
    if libc::getsockname(sock as c_int, addr, len) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_getpeername(
    sock: i64,
    addr: *mut libc::sockaddr,
    len: *mut u32,
) -> i32 {
    if libc::getpeername(sock as c_int, addr, len) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_select(
    nfds: i32,
    readfds: *mut libc::fd_set,
    writefds: *mut libc::fd_set,
    exceptfds: *mut libc::fd_set,
    timeout: *mut libc::timeval,
) -> i32 {
    let rc = libc::select(nfds, readfds, writefds, exceptfds, timeout);
    if rc < 0 {
        capture_errno();
    }
    rc
}

#[no_mangle]
pub unsafe extern "win64" fn WSAPoll(fds: *mut libc::pollfd, nfds: u64, timeout: i32) -> i32 {
    let rc = libc::poll(fds, nfds, timeout);
    if rc < 0 {
        capture_errno();
    }
    rc
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_getaddrinfo(
    node: *const c_char,
    service: *const c_char,
    hints: *const libc::addrinfo,
    res: *mut *mut libc::addrinfo,
) -> i32 {
    libc::getaddrinfo(node, service, hints, res)
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_freeaddrinfo(res: *mut libc::addrinfo) {
    if !res.is_null() {
        libc::freeaddrinfo(res);
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_getnameinfo(
    addr: *const libc::sockaddr,
    addrlen: u32,
    host: *mut c_char,
    hostlen: u32,
    serv: *mut c_char,
    servlen: u32,
    flags: i32,
) -> i32 {
    libc::getnameinfo(addr, addrlen, host, hostlen, serv, servlen, flags)
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_gethostname(name: *mut c_char, namelen: usize) -> i32 {
    libc::gethostname(name, namelen)
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_inet_pton(af: i32, src: *const c_char, dst: *mut c_void) -> i32 {
    if src.is_null() || dst.is_null() {
        return -1;
    }
    let Ok(text) = std::ffi::CStr::from_ptr(src).to_str() else {
        return 0;
    };
    if af == libc::AF_INET {
        let Ok(ip) = text.parse::<std::net::Ipv4Addr>() else {
            return 0;
        };
        let octets = ip.octets();
        std::ptr::copy_nonoverlapping(octets.as_ptr(), dst.cast::<u8>(), 4);
        1
    } else if af == libc::AF_INET6 {
        let Ok(ip) = text.parse::<std::net::Ipv6Addr>() else {
            return 0;
        };
        let octets = ip.octets();
        std::ptr::copy_nonoverlapping(octets.as_ptr(), dst.cast::<u8>(), 16);
        1
    } else {
        -1
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_inet_ntop(
    af: i32,
    src: *const c_void,
    dst: *mut c_char,
    size: u32,
) -> *const c_char {
    if src.is_null() || dst.is_null() || size == 0 {
        return std::ptr::null();
    }
    let formatted = if af == libc::AF_INET {
        let b = std::slice::from_raw_parts(src.cast::<u8>(), 4);
        std::net::Ipv4Addr::new(b[0], b[1], b[2], b[3]).to_string()
    } else if af == libc::AF_INET6 {
        let mut arr = [0u8; 16];
        std::ptr::copy_nonoverlapping(src.cast::<u8>(), arr.as_mut_ptr(), 16);
        std::net::Ipv6Addr::from(arr).to_string()
    } else {
        return std::ptr::null();
    };
    if formatted.len() + 1 > size as usize {
        return std::ptr::null();
    }
    std::ptr::copy_nonoverlapping(formatted.as_ptr(), dst.cast::<u8>(), formatted.len());
    *dst.add(formatted.len()) = 0;
    dst
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_htons(v: u16) -> u16 {
    v.to_be()
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_htonl(v: u32) -> u32 {
    v.to_be()
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_ntohs(v: u16) -> u16 {
    u16::from_be(v)
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_ntohl(v: u32) -> u32 {
    u32::from_be(v)
}

#[no_mangle]
pub unsafe extern "win64" fn WSACreateEvent() -> *mut c_void {
    let id = NEXT_EVENT.fetch_add(1, Ordering::Relaxed);
    events().lock().unwrap().insert(id, false);
    id as usize as *mut c_void
}

#[no_mangle]
pub unsafe extern "win64" fn WSACloseEvent(ev: *mut c_void) -> i32 {
    let id = ev as usize as u64;
    i32::from(events().lock().unwrap().remove(&id).is_some())
}

#[no_mangle]
pub unsafe extern "win64" fn WSASetEvent(ev: *mut c_void) -> i32 {
    let id = ev as usize as u64;
    if let Some(slot) = events().lock().unwrap().get_mut(&id) {
        *slot = true;
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn WSAResetEvent(ev: *mut c_void) -> i32 {
    let id = ev as usize as u64;
    if let Some(slot) = events().lock().unwrap().get_mut(&id) {
        *slot = false;
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn WSAWaitForMultipleEvents(
    count: u32,
    handles: *const *mut c_void,
    _wait_all: i32,
    _timeout_ms: u32,
    _alertable: i32,
) -> u32 {
    if count == 0 || handles.is_null() {
        return 0xFFFF_FFFF;
    }
    let map = events().lock().unwrap();
    for i in 0..count {
        let id = (*handles.add(i as usize)) as usize as u64;
        if map.get(&id).copied().unwrap_or(false) {
            return i;
        }
    }
    0x102 // WSA_WAIT_TIMEOUT
}

#[no_mangle]
pub unsafe extern "win64" fn WSAAddressToStringA(
    addr: *const libc::sockaddr,
    addr_len: u32,
    _proto: *mut c_void,
    out_buf: *mut c_char,
    out_len: *mut u32,
) -> i32 {
    if addr.is_null() || out_buf.is_null() || out_len.is_null() {
        return -1;
    }
    let rc = libc::getnameinfo(
        addr,
        addr_len,
        out_buf,
        *out_len,
        std::ptr::null_mut(),
        0,
        libc::NI_NUMERICHOST,
    );
    if rc == 0 {
        *out_len = (std::ffi::CStr::from_ptr(out_buf).to_bytes().len() + 1) as u32;
        0
    } else {
        -1
    }
}

#[no_mangle]
pub unsafe extern "win64" fn WSAAddressToStringW(
    addr: *const libc::sockaddr,
    addr_len: u32,
    proto: *mut c_void,
    out_buf: *mut u16,
    out_len: *mut u32,
) -> i32 {
    if out_buf.is_null() || out_len.is_null() {
        return -1;
    }
    let mut tmp = [0 as c_char; 128];
    let mut tlen = 128u32;
    if WSAAddressToStringA(addr, addr_len, proto, tmp.as_mut_ptr(), &mut tlen) != 0 {
        return -1;
    }
    let s = std::ffi::CStr::from_ptr(tmp.as_ptr()).to_string_lossy();
    let utf16: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    if (*out_len as usize) < utf16.len() {
        *out_len = utf16.len() as u32;
        return -1;
    }
    std::ptr::copy_nonoverlapping(utf16.as_ptr(), out_buf, utf16.len());
    *out_len = utf16.len() as u32;
    0
}

#[no_mangle]
pub unsafe extern "win64" fn WSAStringToAddressA(
    addr_str: *const c_char,
    af: i32,
    _proto: *mut c_void,
    out_addr: *mut libc::sockaddr,
    out_len: *mut i32,
) -> i32 {
    if addr_str.is_null() || out_addr.is_null() || out_len.is_null() {
        return -1;
    }
    if af == libc::AF_INET && (*out_len as usize) >= core::mem::size_of::<libc::sockaddr_in>() {
        let sin = &mut *(out_addr as *mut libc::sockaddr_in);
        *sin = std::mem::zeroed();
        sin.sin_family = libc::AF_INET as u16;
        if ws2x_inet_pton(af, addr_str, (&raw mut sin.sin_addr).cast()) == 1 {
            *out_len = core::mem::size_of::<libc::sockaddr_in>() as i32;
            return 0;
        }
    }
    -1
}

#[no_mangle]
pub unsafe extern "win64" fn WSAStringToAddressW(
    addr_str: *const u16,
    af: i32,
    proto: *mut c_void,
    out_addr: *mut libc::sockaddr,
    out_len: *mut i32,
) -> i32 {
    if addr_str.is_null() {
        return -1;
    }
    let mut len = 0usize;
    while len < 128 && *addr_str.add(len) != 0 {
        len += 1;
    }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(addr_str, len));
    let Ok(c) = std::ffi::CString::new(s) else {
        return -1;
    };
    WSAStringToAddressA(c.as_ptr(), af, proto, out_addr, out_len)
}
