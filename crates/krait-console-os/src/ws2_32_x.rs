// SPDX-License-Identifier: GPL-3.0-only
// All POSIX-colliding socket functions use the `ws2x_` prefix in Rust so Linux
// ELF symbol resolution never shadows libc. The Windows PE32+ shim exports the
// exact Winsock2 names via ws2_32_x.def.

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

pub const WIN_AF_INET6: i32 = 23;
pub const WIN_FIONBIO: u32 = 0x8004_667E;
pub const WIN_FIONREAD: u32 = 0x4004_667F;

pub const WIN_SOL_SOCKET: i32 = 0xFFFF;
pub const WIN_SO_REUSEADDR: i32 = 0x0004;
pub const WIN_SO_KEEPALIVE: i32 = 0x0008;
pub const WIN_SO_DONTROUTE: i32 = 0x0010;
pub const WIN_SO_BROADCAST: i32 = 0x0020;
pub const WIN_SO_LINGER: i32 = 0x0080;
pub const WIN_SO_OOBINLINE: i32 = 0x0100;
pub const WIN_SO_SNDBUF: i32 = 0x1001;
pub const WIN_SO_RCVBUF: i32 = 0x1002;
pub const WIN_SO_SNDTIMEO: i32 = 0x1005;
pub const WIN_SO_RCVTIMEO: i32 = 0x1006;
pub const WIN_SO_ERROR: i32 = 0x1007;
pub const WIN_SO_TYPE: i32 = 0x1008;
pub const WIN_IPV6_V6ONLY: i32 = 27;

pub const WSAEACCES: i32 = 10013;
pub const WSAEFAULT: i32 = 10014;
pub const WSAEINVAL: i32 = 10022;
pub const WSAEMFILE: i32 = 10024;
pub const WSAEWOULDBLOCK: i32 = 10035;
pub const WSAEINPROGRESS: i32 = 10036;
pub const WSAEALREADY: i32 = 10037;
pub const WSAENOTSOCK: i32 = 10038;
pub const WSAEDESTADDRREQ: i32 = 10039;
pub const WSAEMSGSIZE: i32 = 10040;
pub const WSAEPROTOTYPE: i32 = 10041;
pub const WSAENOPROTOOPT: i32 = 10042;
pub const WSAEPROTONOSUPPORT: i32 = 10043;
pub const WSAEOPNOTSUPP: i32 = 10045;
pub const WSAEAFNOSUPPORT: i32 = 10047;
pub const WSAEADDRINUSE: i32 = 10048;
pub const WSAEADDRNOTAVAIL: i32 = 10049;
pub const WSAENETDOWN: i32 = 10050;
pub const WSAENETUNREACH: i32 = 10051;
pub const WSAECONNABORTED: i32 = 10053;
pub const WSAECONNRESET: i32 = 10054;
pub const WSAENOBUFS: i32 = 10055;
pub const WSAEISCONN: i32 = 10056;
pub const WSAENOTCONN: i32 = 10057;
pub const WSAETIMEDOUT: i32 = 10060;
pub const WSAECONNREFUSED: i32 = 10061;
pub const WSAEHOSTUNREACH: i32 = 10065;
pub const WSAHOST_NOT_FOUND: i32 = 11001;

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

pub const WSA_WAIT_FAILED: u32 = 0xFFFF_FFFF;
pub const WSA_WAIT_TIMEOUT: u32 = 0x102;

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

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WinLinger {
    pub l_onoff: u16,
    pub l_linger: u16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct WinAddrInfo {
    pub ai_flags: i32,
    pub ai_family: i32,
    pub ai_socktype: i32,
    pub ai_protocol: i32,
    pub ai_addrlen: usize,
    pub ai_canonname: *mut c_char,
    pub ai_addr: *mut libc::sockaddr,
    pub ai_next: *mut WinAddrInfo,
}

const _: () = assert!(core::mem::size_of::<WsaPollFd>() == 16);
const _: () = assert!(core::mem::size_of::<WsaFdSet>() == 520);
const _: () = assert!(core::mem::size_of::<WsaTimeval>() == 8);
const _: () = assert!(core::mem::size_of::<WinLinger>() == 4);
const _: () = assert!(core::mem::size_of::<WinAddrInfo>() == 48);

pub fn errno_to_wsa(e: i32) -> i32 {
    match e {
        0 => 0,
        libc::EACCES => WSAEACCES,
        libc::EFAULT => WSAEFAULT,
        libc::EINVAL => WSAEINVAL,
        libc::EMFILE | libc::ENFILE => WSAEMFILE,
        libc::EAGAIN => WSAEWOULDBLOCK,
        libc::EINPROGRESS => WSAEINPROGRESS,
        libc::EALREADY => WSAEALREADY,
        libc::ENOTSOCK => WSAENOTSOCK,
        libc::EDESTADDRREQ => WSAEDESTADDRREQ,
        libc::EMSGSIZE => WSAEMSGSIZE,
        libc::EPROTOTYPE => WSAEPROTOTYPE,
        libc::ENOPROTOOPT => WSAENOPROTOOPT,
        libc::EPROTONOSUPPORT => WSAEPROTONOSUPPORT,
        libc::EOPNOTSUPP => WSAEOPNOTSUPP,
        libc::EAFNOSUPPORT => WSAEAFNOSUPPORT,
        libc::EADDRINUSE => WSAEADDRINUSE,
        libc::EADDRNOTAVAIL => WSAEADDRNOTAVAIL,
        libc::ENETDOWN => WSAENETDOWN,
        libc::ENETUNREACH => WSAENETUNREACH,
        libc::ECONNABORTED => WSAECONNABORTED,
        libc::ECONNRESET => WSAECONNRESET,
        libc::ENOBUFS => WSAENOBUFS,
        libc::EISCONN => WSAEISCONN,
        libc::ENOTCONN => WSAENOTCONN,
        libc::ETIMEDOUT => WSAETIMEDOUT,
        libc::ECONNREFUSED => WSAECONNREFUSED,
        libc::EHOSTUNREACH => WSAEHOSTUNREACH,
        other => other,
    }
}

fn normalize_af(af: i32) -> i32 {
    if af == WIN_AF_INET6 {
        libc::AF_INET6
    } else {
        af
    }
}

fn denormalize_af(af: i32) -> i32 {
    if af == libc::AF_INET6 {
        WIN_AF_INET6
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

unsafe fn denormalize_sockaddr_out(addr: *mut libc::sockaddr, len: u32) {
    if !addr.is_null()
        && (len as usize) >= core::mem::size_of::<u16>()
        && (*addr).sa_family == libc::AF_INET6 as u16
    {
        (*addr).sa_family = WIN_AF_INET6 as u16;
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

fn translate_sockopt_level_and_name(level: i32, optname: i32) -> (i32, i32) {
    if level == WIN_SOL_SOCKET {
        let name = match optname {
            WIN_SO_REUSEADDR => libc::SO_REUSEADDR,
            WIN_SO_KEEPALIVE => libc::SO_KEEPALIVE,
            WIN_SO_DONTROUTE => libc::SO_DONTROUTE,
            WIN_SO_BROADCAST => libc::SO_BROADCAST,
            WIN_SO_LINGER => libc::SO_LINGER,
            WIN_SO_OOBINLINE => libc::SO_OOBINLINE,
            WIN_SO_SNDBUF => libc::SO_SNDBUF,
            WIN_SO_RCVBUF => libc::SO_RCVBUF,
            WIN_SO_SNDTIMEO => libc::SO_SNDTIMEO,
            WIN_SO_RCVTIMEO => libc::SO_RCVTIMEO,
            WIN_SO_ERROR => libc::SO_ERROR,
            WIN_SO_TYPE => libc::SO_TYPE,
            other => other,
        };
        (libc::SOL_SOCKET, name)
    } else if level == libc::IPPROTO_IPV6 && optname == WIN_IPV6_V6ONLY {
        (libc::IPPROTO_IPV6, libc::IPV6_V6ONLY)
    } else {
        (level, optname)
    }
}

thread_local! {
    static WSA_LAST_ERROR: Cell<i32> = const { Cell::new(0) };
}

fn events() -> &'static (Mutex<HashMap<u64, bool>>, Condvar) {
    static EVENTS: OnceLock<(Mutex<HashMap<u64, bool>>, Condvar)> = OnceLock::new();
    EVENTS.get_or_init(|| (Mutex::new(HashMap::new()), Condvar::new()))
}

static NEXT_EVENT: AtomicU64 = AtomicU64::new(1);

fn capture_errno() {
    let e = unsafe { *libc::__errno_location() };
    WSA_LAST_ERROR.with(|c| c.set(errno_to_wsa(e)));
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
        WSASetLastError(WSAEFAULT);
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
        if !addr.is_null() && !len.is_null() {
            denormalize_sockaddr_out(addr, *len);
        }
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
        if !addr.is_null() && !addr_len.is_null() {
            denormalize_sockaddr_out(addr, *addr_len);
        }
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
    let (lin_level, lin_opt) = translate_sockopt_level_and_name(level, optname);
    if lin_level == libc::SOL_SOCKET
        && (lin_opt == libc::SO_RCVTIMEO || lin_opt == libc::SO_SNDTIMEO)
    {
        if optval.is_null() || (optlen as usize) < core::mem::size_of::<u32>() {
            WSASetLastError(WSAEFAULT);
            return -1;
        }
        let ms = optval.cast::<u32>().read_unaligned();
        let tv = libc::timeval {
            tv_sec: i64::from(ms / 1000),
            tv_usec: i64::from((ms % 1000) * 1000),
        };
        let rc = libc::setsockopt(
            sock as c_int,
            lin_level,
            lin_opt,
            (&tv as *const libc::timeval).cast(),
            core::mem::size_of::<libc::timeval>() as u32,
        );
        if rc != 0 {
            capture_errno();
            return -1;
        }
        return 0;
    }
    if lin_level == libc::SOL_SOCKET && lin_opt == libc::SO_LINGER {
        if optval.is_null() || (optlen as usize) < core::mem::size_of::<WinLinger>() {
            WSASetLastError(WSAEFAULT);
            return -1;
        }
        let wl = optval.cast::<WinLinger>().read_unaligned();
        let ll = libc::linger {
            l_onoff: i32::from(wl.l_onoff),
            l_linger: i32::from(wl.l_linger),
        };
        let rc = libc::setsockopt(
            sock as c_int,
            lin_level,
            lin_opt,
            (&ll as *const libc::linger).cast(),
            core::mem::size_of::<libc::linger>() as u32,
        );
        if rc != 0 {
            capture_errno();
            return -1;
        }
        return 0;
    }
    if libc::setsockopt(sock as c_int, lin_level, lin_opt, optval, optlen) != 0 {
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
    if optval.is_null() || optlen.is_null() {
        WSASetLastError(WSAEFAULT);
        return -1;
    }
    let (lin_level, lin_opt) = translate_sockopt_level_and_name(level, optname);
    if lin_level == libc::SOL_SOCKET
        && (lin_opt == libc::SO_RCVTIMEO || lin_opt == libc::SO_SNDTIMEO)
    {
        if (*optlen as usize) < core::mem::size_of::<u32>() {
            WSASetLastError(WSAEFAULT);
            return -1;
        }
        let mut tv = libc::timeval {
            tv_sec: 0,
            tv_usec: 0,
        };
        let mut tv_len = core::mem::size_of::<libc::timeval>() as u32;
        if libc::getsockopt(
            sock as c_int,
            lin_level,
            lin_opt,
            (&mut tv as *mut libc::timeval).cast(),
            &mut tv_len,
        ) != 0
        {
            capture_errno();
            return -1;
        }
        let ms = (tv.tv_sec.max(0) as u64)
            .saturating_mul(1000)
            .saturating_add((tv.tv_usec.max(0) as u64) / 1000)
            .min(u64::from(u32::MAX)) as u32;
        optval.cast::<u32>().write_unaligned(ms);
        *optlen = core::mem::size_of::<u32>() as u32;
        return 0;
    }
    if lin_level == libc::SOL_SOCKET && lin_opt == libc::SO_LINGER {
        if (*optlen as usize) < core::mem::size_of::<WinLinger>() {
            WSASetLastError(WSAEFAULT);
            return -1;
        }
        let mut ll = libc::linger {
            l_onoff: 0,
            l_linger: 0,
        };
        let mut ll_len = core::mem::size_of::<libc::linger>() as u32;
        if libc::getsockopt(
            sock as c_int,
            lin_level,
            lin_opt,
            (&mut ll as *mut libc::linger).cast(),
            &mut ll_len,
        ) != 0
        {
            capture_errno();
            return -1;
        }
        let wl = WinLinger {
            l_onoff: ll.l_onoff.clamp(0, i32::from(u16::MAX)) as u16,
            l_linger: ll.l_linger.clamp(0, i32::from(u16::MAX)) as u16,
        };
        optval.cast::<WinLinger>().write_unaligned(wl);
        *optlen = core::mem::size_of::<WinLinger>() as u32;
        return 0;
    }
    if libc::getsockopt(sock as c_int, lin_level, lin_opt, optval, optlen) != 0 {
        capture_errno();
        -1
    } else {
        if lin_level == libc::SOL_SOCKET
            && lin_opt == libc::SO_ERROR
            && (*optlen as usize) >= core::mem::size_of::<i32>()
        {
            let err = optval.cast::<i32>().read_unaligned();
            optval.cast::<i32>().write_unaligned(errno_to_wsa(err));
        }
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
        if !addr.is_null() && !len.is_null() {
            denormalize_sockaddr_out(addr, *len);
        }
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
        if !addr.is_null() && !len.is_null() {
            denormalize_sockaddr_out(addr, *len);
        }
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_select(
    _nfds: i32,
    readfds: *mut WsaFdSet,
    writefds: *mut WsaFdSet,
    exceptfds: *mut WsaFdSet,
    timeout: *mut WsaTimeval,
) -> i32 {
    let mut pollfds = Vec::<libc::pollfd>::new();
    let mut fd_to_idx = HashMap::<c_int, usize>::new();
    let mut add_set = |set: *const WsaFdSet, ev: i16| {
        if set.is_null() {
            return;
        }
        let count = ((*set).fd_count as usize).min(64);
        for i in 0..count {
            let fd = (*set).fd_array[i];
            if fd < 0 {
                continue;
            }
            let cfd = fd as c_int;
            if let Some(&idx) = fd_to_idx.get(&cfd) {
                pollfds[idx].events |= ev;
            } else {
                fd_to_idx.insert(cfd, pollfds.len());
                pollfds.push(libc::pollfd {
                    fd: cfd,
                    events: ev,
                    revents: 0,
                });
            }
        }
    };
    add_set(readfds, libc::POLLIN | libc::POLLRDNORM);
    add_set(writefds, libc::POLLOUT | libc::POLLWRNORM);
    add_set(exceptfds, libc::POLLPRI);

    let timeout_ms: c_int = if timeout.is_null() {
        -1
    } else {
        let secs = i64::from((*timeout).tv_sec.max(0));
        let usecs = i64::from((*timeout).tv_usec.max(0));
        let total = secs
            .saturating_mul(1000)
            .saturating_add(usecs.saturating_add(999) / 1000);
        total.min(i64::from(c_int::MAX)) as c_int
    };

    let rc = libc::poll(
        pollfds.as_mut_ptr(),
        pollfds.len() as libc::nfds_t,
        timeout_ms,
    );
    if rc < 0 {
        capture_errno();
        return -1;
    }

    let mut total_ready = 0i32;
    let mut compact = |set: *mut WsaFdSet, mask: i16| {
        if set.is_null() {
            return;
        }
        let count = ((*set).fd_count as usize).min(64);
        let mut out_count = 0usize;
        for i in 0..count {
            let fd = (*set).fd_array[i];
            if fd >= 0 {
                if let Some(&idx) = fd_to_idx.get(&(fd as c_int)) {
                    if (pollfds[idx].revents & mask) != 0 {
                        (*set).fd_array[out_count] = fd;
                        out_count += 1;
                    }
                }
            }
        }
        (*set).fd_count = out_count as u32;
        total_ready += out_count as i32;
    };
    compact(
        readfds,
        libc::POLLIN | libc::POLLRDNORM | libc::POLLHUP | libc::POLLERR,
    );
    compact(writefds, libc::POLLOUT | libc::POLLWRNORM | libc::POLLERR);
    compact(exceptfds, libc::POLLPRI | libc::POLLERR);
    total_ready
}

#[no_mangle]
pub unsafe extern "win64" fn WSAPoll(fds: *mut WsaPollFd, nfds: u64, timeout: i32) -> i32 {
    if nfds == 0 {
        return 0;
    }
    if fds.is_null() {
        WSASetLastError(WSAEFAULT);
        return -1;
    }
    let Ok(count) = usize::try_from(nfds) else {
        WSASetLastError(WSAEINVAL);
        return -1;
    };
    if !count
        .checked_mul(core::mem::size_of::<WsaPollFd>())
        .is_some_and(|b| b <= isize::MAX as usize)
    {
        WSASetLastError(WSAEINVAL);
        return -1;
    }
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
    hints: *const WinAddrInfo,
    res: *mut *mut WinAddrInfo,
) -> i32 {
    if res.is_null() {
        return WSAEFAULT;
    }
    *res = std::ptr::null_mut();
    let mut native_hints: libc::addrinfo = std::mem::zeroed();
    let hints_ptr = if hints.is_null() {
        std::ptr::null()
    } else {
        let h = &*hints;
        native_hints.ai_flags = h.ai_flags;
        native_hints.ai_family = normalize_af(h.ai_family);
        native_hints.ai_socktype = h.ai_socktype;
        native_hints.ai_protocol = h.ai_protocol;
        &native_hints as *const libc::addrinfo
    };
    let mut native_res: *mut libc::addrinfo = std::ptr::null_mut();
    let rc = libc::getaddrinfo(node, service, hints_ptr, &mut native_res);
    if rc != 0 {
        let wsa_rc = match rc {
            libc::EAI_NONAME => WSAHOST_NOT_FOUND,
            libc::EAI_AGAIN => 11002,
            libc::EAI_FAIL => 11003,
            libc::EAI_MEMORY => 8,
            libc::EAI_FAMILY => WSAEAFNOSUPPORT,
            libc::EAI_SOCKTYPE => WSAEPROTOTYPE,
            _ => WSAHOST_NOT_FOUND,
        };
        WSASetLastError(wsa_rc);
        return wsa_rc;
    }

    let mut head: *mut WinAddrInfo = std::ptr::null_mut();
    let mut tail: *mut WinAddrInfo = std::ptr::null_mut();
    let mut cur = native_res;
    while !cur.is_null() {
        let n = &*cur;
        let ai_addr = if !n.ai_addr.is_null() && n.ai_addrlen > 0 {
            let addr_len = n.ai_addrlen as usize;
            let buf = libc::calloc(1, addr_len).cast::<u8>();
            if !buf.is_null() {
                std::ptr::copy_nonoverlapping(n.ai_addr.cast::<u8>(), buf, addr_len);
                denormalize_sockaddr_out(buf.cast(), addr_len as u32);
            }
            buf.cast::<libc::sockaddr>()
        } else {
            std::ptr::null_mut()
        };
        let ai_canonname = if !n.ai_canonname.is_null() {
            let s = CStr::from_ptr(n.ai_canonname).to_bytes_with_nul();
            let buf = libc::malloc(s.len()).cast::<u8>();
            if !buf.is_null() {
                std::ptr::copy_nonoverlapping(s.as_ptr(), buf, s.len());
            }
            buf.cast::<c_char>()
        } else {
            std::ptr::null_mut()
        };
        let node_ptr = Box::into_raw(Box::new(WinAddrInfo {
            ai_flags: n.ai_flags,
            ai_family: denormalize_af(n.ai_family),
            ai_socktype: n.ai_socktype,
            ai_protocol: n.ai_protocol,
            ai_addrlen: n.ai_addrlen as usize,
            ai_canonname,
            ai_addr,
            ai_next: std::ptr::null_mut(),
        }));
        if head.is_null() {
            head = node_ptr;
            tail = node_ptr;
        } else {
            (*tail).ai_next = node_ptr;
            tail = node_ptr;
        }
        cur = n.ai_next;
    }
    if !native_res.is_null() {
        libc::freeaddrinfo(native_res);
    }
    *res = head;
    0
}

#[no_mangle]
pub unsafe extern "win64" fn ws2x_freeaddrinfo(res: *mut WinAddrInfo) {
    let mut cur = res;
    while !cur.is_null() {
        let node = Box::from_raw(cur);
        if !node.ai_canonname.is_null() {
            libc::free(node.ai_canonname.cast());
        }
        if !node.ai_addr.is_null() {
            libc::free(node.ai_addr.cast());
        }
        cur = node.ai_next;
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
    let Ok(text) = CStr::from_ptr(src).to_str() else {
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
    let (lock, _) = events();
    lock.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id, false);
    id as usize as *mut c_void
}

#[no_mangle]
pub unsafe extern "win64" fn WSACloseEvent(ev: *mut c_void) -> i32 {
    let id = ev as usize as u64;
    let (lock, cv) = events();
    let removed = lock
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&id)
        .is_some();
    if removed {
        cv.notify_all();
    }
    i32::from(removed)
}

#[no_mangle]
pub unsafe extern "win64" fn WSASetEvent(ev: *mut c_void) -> i32 {
    let id = ev as usize as u64;
    let (lock, cv) = events();
    let mut map = lock.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(slot) = map.get_mut(&id) {
        *slot = true;
        cv.notify_all();
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "win64" fn WSAResetEvent(ev: *mut c_void) -> i32 {
    let id = ev as usize as u64;
    let (lock, _) = events();
    let mut map = lock.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(slot) = map.get_mut(&id) {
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
    wait_all: i32,
    timeout_ms: u32,
    _alertable: i32,
) -> u32 {
    if count == 0 || handles.is_null() {
        WSASetLastError(WSAEINVAL);
        return WSA_WAIT_FAILED;
    }
    let ids: Vec<u64> = (0..count as usize)
        .map(|i| (*handles.add(i)) as usize as u64)
        .collect();
    let deadline = if timeout_ms == u32::MAX {
        None
    } else {
        Instant::now().checked_add(Duration::from_millis(u64::from(timeout_ms)))
    };
    let (lock, cv) = events();
    let mut map = lock.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if wait_all != 0 {
            let mut all_valid = true;
            let mut all_signaled = true;
            for &id in &ids {
                match map.get(&id).copied() {
                    Some(true) => {}
                    Some(false) => all_signaled = false,
                    None => {
                        all_valid = false;
                        break;
                    }
                }
            }
            if !all_valid {
                WSASetLastError(WSAEINVAL);
                return WSA_WAIT_FAILED;
            }
            if all_signaled {
                return 0;
            }
        } else {
            for (i, &id) in ids.iter().enumerate() {
                if map.get(&id).copied().unwrap_or(false) {
                    return i as u32;
                }
            }
        }
        if timeout_ms == 0 {
            return WSA_WAIT_TIMEOUT;
        }
        if let Some(dl) = deadline {
            let Some(rem) = dl.checked_duration_since(Instant::now()) else {
                return WSA_WAIT_TIMEOUT;
            };
            if rem.is_zero() {
                return WSA_WAIT_TIMEOUT;
            }
            let (g, res) = cv
                .wait_timeout(map, rem)
                .unwrap_or_else(PoisonError::into_inner);
            map = g;
            if res.timed_out() {
                if wait_all != 0 {
                    if ids.iter().all(|id| map.get(id).copied().unwrap_or(false)) {
                        return 0;
                    }
                } else {
                    for (i, &id) in ids.iter().enumerate() {
                        if map.get(&id).copied().unwrap_or(false) {
                            return i as u32;
                        }
                    }
                }
                return WSA_WAIT_TIMEOUT;
            }
        } else {
            map = cv.wait(map).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

#[no_mangle]
pub unsafe extern "win64" fn WSAAddressToStringA(
    addr: *const libc::sockaddr,
    addr_len: u32,
    _proto: *mut c_void,
    out_buf: *mut c_char,
    out_len: *mut u32,
) -> i32 {
    if addr.is_null() || out_len.is_null() {
        WSASetLastError(WSAEFAULT);
        return -1;
    }
    let family = (*addr).sa_family as i32;
    let formatted = if family == libc::AF_INET
        && (addr_len as usize) >= core::mem::size_of::<libc::sockaddr_in>()
    {
        let sin = &*addr.cast::<libc::sockaddr_in>();
        let ip = std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
        let port = u16::from_be(sin.sin_port);
        if port != 0 {
            format!("{ip}:{port}")
        } else {
            ip.to_string()
        }
    } else if (family == libc::AF_INET6 || family == WIN_AF_INET6)
        && (addr_len as usize) >= core::mem::size_of::<libc::sockaddr_in6>()
    {
        let sin6 = &*addr.cast::<libc::sockaddr_in6>();
        let ip = std::net::Ipv6Addr::from(sin6.sin6_addr.s6_addr);
        let port = u16::from_be(sin6.sin6_port);
        if port != 0 {
            format!("[{ip}]:{port}")
        } else {
            ip.to_string()
        }
    } else {
        WSASetLastError(WSAEAFNOSUPPORT);
        return -1;
    };
    let needed = formatted.len() + 1;
    if out_buf.is_null() || (*out_len as usize) < needed {
        *out_len = needed as u32;
        WSASetLastError(WSAEFAULT);
        return -1;
    }
    std::ptr::copy_nonoverlapping(formatted.as_ptr(), out_buf.cast::<u8>(), formatted.len());
    *out_buf.add(formatted.len()) = 0;
    *out_len = needed as u32;
    0
}

#[no_mangle]
pub unsafe extern "win64" fn WSAAddressToStringW(
    addr: *const libc::sockaddr,
    addr_len: u32,
    proto: *mut c_void,
    out_buf: *mut u16,
    out_len: *mut u32,
) -> i32 {
    if out_len.is_null() {
        WSASetLastError(WSAEFAULT);
        return -1;
    }
    let mut tmp = [0 as c_char; 128];
    let mut tlen = 128u32;
    if WSAAddressToStringA(addr, addr_len, proto, tmp.as_mut_ptr(), &mut tlen) != 0 {
        return -1;
    }
    let s = CStr::from_ptr(tmp.as_ptr()).to_string_lossy();
    let utf16: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    if out_buf.is_null() || (*out_len as usize) < utf16.len() {
        *out_len = utf16.len() as u32;
        WSASetLastError(WSAEFAULT);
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
        WSASetLastError(WSAEFAULT);
        return -1;
    }
    let Ok(text) = CStr::from_ptr(addr_str).to_str() else {
        WSASetLastError(WSAEINVAL);
        return -1;
    };
    let af_norm = normalize_af(af);
    if af_norm == libc::AF_INET {
        let needed = core::mem::size_of::<libc::sockaddr_in>() as i32;
        if *out_len < needed {
            *out_len = needed;
            WSASetLastError(WSAEFAULT);
            return -1;
        }
        let (ip_str, port) = if let Some((h, p)) = text.rsplit_once(':') {
            let Ok(port_val) = p.parse::<u16>() else {
                WSASetLastError(WSAEINVAL);
                return -1;
            };
            (h, port_val)
        } else {
            (text, 0u16)
        };
        let Ok(ip) = ip_str.parse::<std::net::Ipv4Addr>() else {
            WSASetLastError(WSAEINVAL);
            return -1;
        };
        let sin = &mut *out_addr.cast::<libc::sockaddr_in>();
        *sin = std::mem::zeroed();
        sin.sin_family = libc::AF_INET as u16;
        sin.sin_port = port.to_be();
        sin.sin_addr.s_addr = u32::from_ne_bytes(ip.octets());
        *out_len = needed;
        return 0;
    } else if af_norm == libc::AF_INET6 {
        let needed = core::mem::size_of::<libc::sockaddr_in6>() as i32;
        if *out_len < needed {
            *out_len = needed;
            WSASetLastError(WSAEFAULT);
            return -1;
        }
        let (ip_str, port) = if let Some(rest) = text.strip_prefix('[') {
            if let Some((h, p)) = rest.split_once("]:") {
                let Ok(port_val) = p.parse::<u16>() else {
                    WSASetLastError(WSAEINVAL);
                    return -1;
                };
                (h, port_val)
            } else if let Some(h) = rest.strip_suffix(']') {
                (h, 0u16)
            } else {
                WSASetLastError(WSAEINVAL);
                return -1;
            }
        } else {
            (text, 0u16)
        };
        let Ok(ip) = ip_str.parse::<std::net::Ipv6Addr>() else {
            WSASetLastError(WSAEINVAL);
            return -1;
        };
        let sin6 = &mut *out_addr.cast::<libc::sockaddr_in6>();
        *sin6 = std::mem::zeroed();
        sin6.sin6_family = af as u16;
        sin6.sin6_port = port.to_be();
        sin6.sin6_addr.s6_addr = ip.octets();
        *out_len = needed;
        return 0;
    }
    WSASetLastError(WSAEAFNOSUPPORT);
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
        WSASetLastError(WSAEFAULT);
        return -1;
    }
    let mut len = 0usize;
    while len < 128 && *addr_str.add(len) != 0 {
        len += 1;
    }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(addr_str, len));
    let Ok(c) = CString::new(s) else {
        WSASetLastError(WSAEINVAL);
        return -1;
    };
    WSAStringToAddressA(c.as_ptr(), af, proto, out_addr, out_len)
}
