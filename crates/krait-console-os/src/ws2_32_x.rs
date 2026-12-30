// SPDX-License-Identifier: GPL-3.0-only
// All POSIX-colliding socket functions use the `ws2x_` prefix in Rust so Linux
// ELF symbol resolution never shadows libc. The Windows PE32+ shim exports the
// exact Winsock2 names via ws2_32_x.def.

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const WIN_AF_INET6: i32 = 23;
pub const WIN_FIONBIO: u32 = 0x8004_667E;
pub const WIN_FIONREAD: u32 = 0x4004_667F;

pub const WSA_POLLRDNORM: i16 = 0x0100;
pub const WSA_POLLRDBAND: i16 = 0x0200;
pub const WSA_POLLIN: i16 = 0x0300;
pub const WSA_POLLPRI: i16 = 0x0400;
pub const WSA_POLLWRNORM: i16 = 0x0010;
pub const WSA_POLLOUT: i16 = 0x0010;
pub const WSA_POLLWRBAND: i16 = 0x0020;
pub const WSA_POLLERR: i16 = 0x0001;
pub const WSA_POLLHUP: i16 = 0x0002;
pub const WSA_POLLNVAL: i16 = 0x0004;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct WsaPollFd {
    pub fd: i64,
    pub events: i16,
    pub revents: i16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct WsaFdSet {
    pub fd_count: u32,
    pub fd_array: [i64; 64],
}

impl Default for WsaFdSet {
    fn default() -> Self {
        Self {
            fd_count: 0,
            fd_array: [0; 64],
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct WsaTimeval {
    pub tv_sec: i32,
    pub tv_usec: i32,
}

const _: () = assert!(core::mem::size_of::<WsaPollFd>() == 16);
const _: () = assert!(core::mem::size_of::<WsaFdSet>() == 520);
const _: () = assert!(core::mem::size_of::<WsaTimeval>() == 8);

fn normalize_af(af: i32) -> i32 {
    if af == WIN_AF_INET6 {
        libc::AF_INET6
    } else {
        af
    }
}

unsafe fn normalize_sockaddr_in6(
    addr: *const libc::sockaddr,
    len: u32,
    scratch: &mut libc::sockaddr_in6,
) -> *const libc::sockaddr {
    if !addr.is_null()
        && (len as usize) >= core::mem::size_of::<libc::sockaddr_in6>()
        && (*addr).sa_family == WIN_AF_INET6 as u16
    {
        core::ptr::copy_nonoverlapping(
            addr.cast::<u8>(),
            (scratch as *mut libc::sockaddr_in6).cast::<u8>(),
            core::mem::size_of::<libc::sockaddr_in6>(),
        );
        scratch.sin6_family = libc::AF_INET6 as u16;
        (scratch as *const libc::sockaddr_in6).cast()
    } else {
        addr
    }
}

fn wsa_poll_to_libc(ev: i16) -> i16 {
    let mut out = 0i16;
    if (ev & WSA_POLLRDNORM) != 0 {
        out |= libc::POLLRDNORM;
    }
    if (ev & WSA_POLLRDBAND) != 0 {
        out |= libc::POLLRDBAND;
    }
    if (ev & WSA_POLLIN) == WSA_POLLIN {
        out |= libc::POLLIN;
    }
    if (ev & WSA_POLLPRI) != 0 {
        out |= libc::POLLPRI;
    }
    if (ev & (WSA_POLLWRNORM | WSA_POLLOUT)) != 0 {
        out |= libc::POLLOUT | libc::POLLWRNORM;
    }
    if (ev & WSA_POLLWRBAND) != 0 {
        out |= libc::POLLWRBAND;
    }
    out
}

fn libc_poll_to_wsa(rev: i16) -> i16 {
    let mut out = 0i16;
    if (rev & (libc::POLLIN | libc::POLLRDNORM)) != 0 {
        out |= WSA_POLLRDNORM;
    }
    if (rev & libc::POLLRDBAND) != 0 {
        out |= WSA_POLLRDBAND;
    }
    if (rev & libc::POLLPRI) != 0 {
        out |= WSA_POLLPRI;
    }
    if (rev & (libc::POLLOUT | libc::POLLWRNORM)) != 0 {
        out |= WSA_POLLWRNORM;
    }
    if (rev & libc::POLLWRBAND) != 0 {
        out |= WSA_POLLWRBAND;
    }
    if (rev & libc::POLLERR) != 0 {
        out |= WSA_POLLERR;
    }
    if (rev & libc::POLLHUP) != 0 {
        out |= WSA_POLLHUP;
    }
    if (rev & libc::POLLNVAL) != 0 {
        out |= WSA_POLLNVAL;
    }
    out
}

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
    let fd = libc::socket(normalize_af(domain), sock_type, protocol);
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
    let linux_cmd = match cmd as u32 {
        WIN_FIONBIO => libc::FIONBIO,
        WIN_FIONREAD => libc::FIONREAD,
        _ => cmd as libc::c_ulong,
    };
    if libc::ioctl(sock as c_int, linux_cmd, argp) != 0 {
        capture_errno();
        -1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_bind(sock: i64, addr: *const libc::sockaddr, len: u32) -> i32 {
    let mut scratch: libc::sockaddr_in6 = std::mem::zeroed();
    let eff = normalize_sockaddr_in6(addr, len, &mut scratch);
    if libc::bind(sock as c_int, eff, len) != 0 {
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
    let mut scratch: libc::sockaddr_in6 = std::mem::zeroed();
    let eff = normalize_sockaddr_in6(addr, len, &mut scratch);
    if libc::connect(sock as c_int, eff, len) != 0 {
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
    let mut scratch: libc::sockaddr_in6 = std::mem::zeroed();
    let eff = normalize_sockaddr_in6(addr, addr_len, &mut scratch);
    let n = libc::sendto(sock as c_int, buf, len, flags, eff, addr_len);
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

unsafe fn populate_fd_set(
    src: *const WsaFdSet,
    dst: &mut libc::fd_set,
    max_fd: &mut c_int,
) -> bool {
    if src.is_null() {
        return false;
    }
    libc::FD_ZERO(dst);
    let count = ((*src).fd_count as usize).min(64);
    for i in 0..count {
        let fd = (*src).fd_array[i];
        if fd >= 0 && (fd as usize) < libc::FD_SETSIZE {
            let cfd = fd as c_int;
            libc::FD_SET(cfd, dst);
            if cfd > *max_fd {
                *max_fd = cfd;
            }
        }
    }
    true
}

unsafe fn compact_fd_set(dst: *mut WsaFdSet, src: &libc::fd_set) {
    if dst.is_null() {
        return;
    }
    let count = ((*dst).fd_count as usize).min(64);
    let mut out_count = 0usize;
    for i in 0..count {
        let fd = (*dst).fd_array[i];
        if fd >= 0 && (fd as usize) < libc::FD_SETSIZE && libc::FD_ISSET(fd as c_int, src) {
            (*dst).fd_array[out_count] = fd;
            out_count += 1;
        }
    }
    (*dst).fd_count = out_count as u32;
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_select(
    _nfds: i32,
    readfds: *mut WsaFdSet,
    writefds: *mut WsaFdSet,
    exceptfds: *mut WsaFdSet,
    timeout: *mut WsaTimeval,
) -> i32 {
    let mut max_fd: c_int = -1;
    let mut rset: libc::fd_set = std::mem::zeroed();
    let mut wset: libc::fd_set = std::mem::zeroed();
    let mut eset: libc::fd_set = std::mem::zeroed();
    let has_r = populate_fd_set(readfds, &mut rset, &mut max_fd);
    let has_w = populate_fd_set(writefds, &mut wset, &mut max_fd);
    let has_e = populate_fd_set(exceptfds, &mut eset, &mut max_fd);
    let mut tv = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    let tv_ptr = if timeout.is_null() {
        std::ptr::null_mut()
    } else {
        tv.tv_sec = i64::from((*timeout).tv_sec);
        tv.tv_usec = i64::from((*timeout).tv_usec);
        &mut tv as *mut libc::timeval
    };
    let rc = libc::select(
        max_fd + 1,
        if has_r {
            &mut rset
        } else {
            std::ptr::null_mut()
        },
        if has_w {
            &mut wset
        } else {
            std::ptr::null_mut()
        },
        if has_e {
            &mut eset
        } else {
            std::ptr::null_mut()
        },
        tv_ptr,
    );
    if rc < 0 {
        capture_errno();
        return -1;
    }
    if has_r {
        compact_fd_set(readfds, &rset);
    }
    if has_w {
        compact_fd_set(writefds, &wset);
    }
    if has_e {
        compact_fd_set(exceptfds, &eset);
    }
    rc
}

#[no_mangle]
pub unsafe extern "win64" fn WSAPoll(fds: *mut WsaPollFd, nfds: u64, timeout: i32) -> i32 {
    if nfds == 0 {
        return 0;
    }
    if fds.is_null() {
        WSASetLastError(libc::EFAULT);
        return -1;
    }
    let Ok(count) = usize::try_from(nfds) else {
        WSASetLastError(libc::EINVAL);
        return -1;
    };
    let wsa_slice = std::slice::from_raw_parts_mut(fds, count);
    let mut native: Vec<libc::pollfd> = wsa_slice
        .iter()
        .map(|w| libc::pollfd {
            fd: w.fd as c_int,
            events: wsa_poll_to_libc(w.events),
            revents: 0,
        })
        .collect();
    let rc = libc::poll(native.as_mut_ptr(), native.len() as libc::nfds_t, timeout);
    if rc < 0 {
        capture_errno();
        return -1;
    }
    for (w, n) in wsa_slice.iter_mut().zip(native.iter()) {
        w.revents = libc_poll_to_wsa(n.revents);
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
    let mut scratch: libc::sockaddr_in6 = std::mem::zeroed();
    let eff = normalize_sockaddr_in6(addr, addrlen, &mut scratch);
    libc::getnameinfo(eff, addrlen, host, hostlen, serv, servlen, flags)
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
    let af_norm = normalize_af(af);
    if af_norm == libc::AF_INET {
        let Ok(ip) = text.parse::<std::net::Ipv4Addr>() else {
            return 0;
        };
        let octets = ip.octets();
        std::ptr::copy_nonoverlapping(octets.as_ptr(), dst.cast::<u8>(), 4);
        1
    } else if af_norm == libc::AF_INET6 {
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
    let af_norm = normalize_af(af);
    let formatted = if af_norm == libc::AF_INET {
        let b = std::slice::from_raw_parts(src.cast::<u8>(), 4);
        std::net::Ipv4Addr::new(b[0], b[1], b[2], b[3]).to_string()
    } else if af_norm == libc::AF_INET6 {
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
    let mut scratch: libc::sockaddr_in6 = std::mem::zeroed();
    let eff = normalize_sockaddr_in6(addr, addr_len, &mut scratch);
    let rc = libc::getnameinfo(
        eff,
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
    let af_norm = normalize_af(af);
    if af_norm == libc::AF_INET {
        let needed = core::mem::size_of::<libc::sockaddr_in>() as i32;
        if *out_len < needed {
            *out_len = needed;
            return -1;
        }
        let sin = &mut *(out_addr as *mut libc::sockaddr_in);
        *sin = std::mem::zeroed();
        sin.sin_family = libc::AF_INET as u16;
        if ws2x_inet_pton(af_norm, addr_str, (&raw mut sin.sin_addr).cast()) == 1 {
            *out_len = needed;
            return 0;
        }
    } else if af_norm == libc::AF_INET6 {
        let needed = core::mem::size_of::<libc::sockaddr_in6>() as i32;
        if *out_len < needed {
            *out_len = needed;
            return -1;
        }
        let sin6 = &mut *(out_addr as *mut libc::sockaddr_in6);
        *sin6 = std::mem::zeroed();
        sin6.sin6_family = af as u16;
        if ws2x_inet_pton(af_norm, addr_str, (&raw mut sin6.sin6_addr).cast()) == 1 {
            *out_len = needed;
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
