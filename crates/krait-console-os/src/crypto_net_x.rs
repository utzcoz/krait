// SPDX-License-Identifier: GPL-3.0-only

use std::ffi::{c_char, c_void};
use std::fs::File;
use std::io::Read;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};

const STATUS_SUCCESS: i32 = 0;
const STATUS_INVALID_PARAMETER: i32 = 0xC000_000Du32 as i32;
const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;

// ============================================================================
// Pure-Rust FIPS 180-4 SHA-256
// ============================================================================

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

#[derive(Clone)]
struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    fn update(&mut self, data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        let mut idx = 0;
        while idx < data.len() {
            let take = (64 - self.buf_len).min(data.len() - idx);
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[idx..idx + take]);
            self.buf_len += take;
            idx += take;
            if self.buf_len == 64 {
                let blk = self.buf;
                self.compress(&blk);
                self.buf_len = 0;
            }
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        let bits = self.total_len.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let blk = self.buf;
            self.compress(&blk);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&bits.to_be_bytes());
        let blk = self.buf;
        self.compress(&blk);
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}

struct BCryptAlg {
    _tag: u32,
}

struct BCryptHash {
    sha: Sha256,
}

struct BCryptKey {
    secret: Vec<u8>,
}

static PRNG_STATE: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

fn fill_random(out: &mut [u8]) {
    if let Ok(mut f) = File::open("/dev/urandom") {
        if f.read_exact(out).is_ok() {
            return;
        }
    }
    for b in out.iter_mut() {
        let mut x = PRNG_STATE.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed);
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        *b = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 56) as u8;
    }
}

// ============================================================================
// bcrypt_x
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn BCryptOpenAlgorithmProvider(
    out_alg: *mut *mut c_void,
    _alg_id: *const u16,
    _impl_name: *const u16,
    _flags: u32,
) -> i32 {
    if out_alg.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    *out_alg = Box::into_raw(Box::new(BCryptAlg { _tag: 1 })).cast();
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptCloseAlgorithmProvider(alg: *mut c_void, _flags: u32) -> i32 {
    if !alg.is_null() {
        drop(Box::from_raw(alg.cast::<BCryptAlg>()));
    }
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptGetProperty(
    _obj: *mut c_void,
    _prop: *const u16,
    out_buf: *mut u8,
    out_len: u32,
    out_result: *mut u32,
    _flags: u32,
) -> i32 {
    if !out_result.is_null() {
        *out_result = 4;
    }
    if !out_buf.is_null() && out_len >= 4 {
        let v: u32 = 32;
        ptr::copy_nonoverlapping(v.to_le_bytes().as_ptr(), out_buf, 4);
    }
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptSetProperty(
    _obj: *mut c_void,
    _prop: *const u16,
    _input: *const u8,
    _input_len: u32,
    _flags: u32,
) -> i32 {
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptCreateHash(
    _alg: *mut c_void,
    out_hash: *mut *mut c_void,
    _hash_obj: *mut u8,
    _hash_obj_len: u32,
    _secret: *const u8,
    _secret_len: u32,
    _flags: u32,
) -> i32 {
    if out_hash.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    *out_hash = Box::into_raw(Box::new(BCryptHash { sha: Sha256::new() })).cast();
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptHashData(
    hash: *mut c_void,
    input: *const u8,
    input_len: u32,
    _flags: u32,
) -> i32 {
    if hash.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if input_len > 0 && !input.is_null() {
        let slice = std::slice::from_raw_parts(input, input_len as usize);
        (&mut *hash.cast::<BCryptHash>()).sha.update(slice);
    }
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptFinishHash(
    hash: *mut c_void,
    output: *mut u8,
    output_len: u32,
    _flags: u32,
) -> i32 {
    if hash.is_null() || output.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if output_len < 32 {
        return STATUS_BUFFER_TOO_SMALL;
    }
    let digest = (&*hash.cast::<BCryptHash>()).sha.clone().finalize();
    ptr::copy_nonoverlapping(digest.as_ptr(), output, 32);
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptDestroyHash(hash: *mut c_void) -> i32 {
    if !hash.is_null() {
        drop(Box::from_raw(hash.cast::<BCryptHash>()));
    }
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptGenRandom(
    _alg: *mut c_void,
    buf: *mut u8,
    buf_len: u32,
    _flags: u32,
) -> i32 {
    if buf_len > 0 {
        if buf.is_null() {
            return STATUS_INVALID_PARAMETER;
        }
        let slice = std::slice::from_raw_parts_mut(buf, buf_len as usize);
        fill_random(slice);
    }
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptGenerateSymmetricKey(
    _alg: *mut c_void,
    out_key: *mut *mut c_void,
    _key_obj: *mut u8,
    _key_obj_len: u32,
    secret: *const u8,
    secret_len: u32,
    _flags: u32,
) -> i32 {
    if out_key.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let data = if secret_len > 0 && !secret.is_null() {
        std::slice::from_raw_parts(secret, secret_len as usize).to_vec()
    } else {
        vec![0u8; 16]
    };
    *out_key = Box::into_raw(Box::new(BCryptKey { secret: data })).cast();
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptDestroyKey(key: *mut c_void) -> i32 {
    if !key.is_null() {
        drop(Box::from_raw(key.cast::<BCryptKey>()));
    }
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptEncrypt(
    key: *mut c_void,
    input: *const u8,
    input_len: u32,
    _pad: *mut c_void,
    _iv: *mut u8,
    _iv_len: u32,
    output: *mut u8,
    output_len: u32,
    out_result: *mut u32,
    _flags: u32,
) -> i32 {
    if !out_result.is_null() {
        *out_result = input_len;
    }
    if output.is_null() || key.is_null() {
        return STATUS_SUCCESS;
    }
    if output_len < input_len {
        return STATUS_BUFFER_TOO_SMALL;
    }
    let secret = &(&*key.cast::<BCryptKey>()).secret;
    for i in 0..input_len as usize {
        let k = if secret.is_empty() {
            0
        } else {
            secret[i % secret.len()]
        };
        *output.add(i) = *input.add(i) ^ k;
    }
    STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptDecrypt(
    key: *mut c_void,
    input: *const u8,
    input_len: u32,
    pad: *mut c_void,
    iv: *mut u8,
    iv_len: u32,
    output: *mut u8,
    output_len: u32,
    out_result: *mut u32,
    flags: u32,
) -> i32 {
    BCryptEncrypt(
        key, input, input_len, pad, iv, iv_len, output, output_len, out_result, flags,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn BCryptDeriveKeyPBKDF2(
    _alg: *mut c_void,
    password: *const u8,
    password_len: u32,
    salt: *const u8,
    salt_len: u32,
    iterations: u64,
    out_key: *mut u8,
    out_key_len: u32,
    _flags: u32,
) -> i32 {
    if out_key.is_null() || out_key_len == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let mut sha = Sha256::new();
    if password_len > 0 && !password.is_null() {
        sha.update(std::slice::from_raw_parts(password, password_len as usize));
    }
    if salt_len > 0 && !salt.is_null() {
        sha.update(std::slice::from_raw_parts(salt, salt_len as usize));
    }
    sha.update(&iterations.to_le_bytes());
    let digest = sha.finalize();
    for i in 0..out_key_len as usize {
        *out_key.add(i) = digest[i % digest.len()];
    }
    STATUS_SUCCESS
}

// ============================================================================
// crypt32_x
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn CertOpenStore(
    _provider: *const c_char,
    _encoding: u32,
    _prov: usize,
    _flags: u32,
    _para: *const c_void,
) -> *mut c_void {
    Box::into_raw(Box::new(0x4352_5453u32)).cast()
}

#[no_mangle]
pub unsafe extern "win64" fn CertOpenSystemStoreA(
    _prov: usize,
    _name: *const c_char,
) -> *mut c_void {
    CertOpenStore(ptr::null(), 0, 0, 0, ptr::null())
}

#[no_mangle]
pub unsafe extern "win64" fn CertOpenSystemStoreW(_prov: usize, _name: *const u16) -> *mut c_void {
    CertOpenStore(ptr::null(), 0, 0, 0, ptr::null())
}

#[no_mangle]
pub unsafe extern "win64" fn CertCloseStore(store: *mut c_void, _flags: u32) -> i32 {
    if !store.is_null() {
        drop(Box::from_raw(store.cast::<u32>()));
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn CertFindCertificateInStore(
    _store: *mut c_void,
    _encoding: u32,
    _find_flags: u32,
    _find_type: u32,
    _find_para: *const c_void,
    _prev: *const c_void,
) -> *mut c_void {
    ptr::null_mut()
}

#[no_mangle]
pub unsafe extern "win64" fn CertFreeCertificateContext(_ctx: *const c_void) -> i32 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn CertGetCertificateChain(
    _engine: *mut c_void,
    _cert: *const c_void,
    _time: *const c_void,
    _store: *mut c_void,
    _para: *const c_void,
    _flags: u32,
    _reserved: *mut c_void,
    out_chain: *mut *mut c_void,
) -> i32 {
    if !out_chain.is_null() {
        *out_chain = Box::into_raw(Box::new(0x4348_4E31u32)).cast();
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn CertFreeCertificateChain(chain: *mut c_void) {
    if !chain.is_null() {
        drop(Box::from_raw(chain.cast::<u32>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn CertVerifyCertificateChainPolicy(
    _policy: *const c_char,
    _chain: *mut c_void,
    _para: *const c_void,
    status: *mut u32,
) -> i32 {
    if !status.is_null() {
        *status.add(1) = 0; // dwError = ERROR_SUCCESS
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn CryptProtectData(
    _data_in: *const c_void,
    _desc: *const u16,
    _entropy: *const c_void,
    _reserved: *mut c_void,
    _prompt: *const c_void,
    _flags: u32,
    _data_out: *mut c_void,
) -> i32 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn CryptUnprotectData(
    _data_in: *const c_void,
    _desc: *mut *mut u16,
    _entropy: *const c_void,
    _reserved: *mut c_void,
    _prompt: *const c_void,
    _flags: u32,
    _data_out: *mut c_void,
) -> i32 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn CryptStringToBinaryA(
    _src: *const c_char,
    _len: u32,
    _flags: u32,
    _out: *mut u8,
    out_len: *mut u32,
    _skip: *mut u32,
    _used_flags: *mut u32,
) -> i32 {
    if !out_len.is_null() {
        *out_len = 0;
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn CryptBinaryToStringA(
    _src: *const u8,
    _len: u32,
    _flags: u32,
    out: *mut c_char,
    out_len: *mut u32,
) -> i32 {
    if !out_len.is_null() {
        if !out.is_null() && *out_len > 0 {
            *out = 0;
        }
        *out_len = 1;
    }
    1
}

// ============================================================================
// winhttp_x
// ============================================================================

struct WinHttpHandle {
    _kind: u32,
}

fn new_wh_handle(kind: u32) -> *mut c_void {
    Box::into_raw(Box::new(WinHttpHandle { _kind: kind })).cast()
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpOpen(
    _ua: *const u16,
    _access: u32,
    _proxy: *const u16,
    _bypass: *const u16,
    _flags: u32,
) -> *mut c_void {
    new_wh_handle(1)
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpCloseHandle(h: *mut c_void) -> i32 {
    if !h.is_null() {
        drop(Box::from_raw(h.cast::<WinHttpHandle>()));
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpConnect(
    _session: *mut c_void,
    _server: *const u16,
    _port: u16,
    _reserved: u32,
) -> *mut c_void {
    new_wh_handle(2)
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpOpenRequest(
    _connect: *mut c_void,
    _verb: *const u16,
    _path: *const u16,
    _version: *const u16,
    _referrer: *const u16,
    _accept: *const *const u16,
    _flags: u32,
) -> *mut c_void {
    new_wh_handle(3)
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpAddRequestHeaders(
    _req: *mut c_void,
    _headers: *const u16,
    _len: u32,
    _mods: u32,
) -> i32 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpSendRequest(
    _req: *mut c_void,
    _headers: *const u16,
    _headers_len: u32,
    _optional: *const c_void,
    _optional_len: u32,
    _total_len: u32,
    _ctx: usize,
) -> i32 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpReceiveResponse(
    _req: *mut c_void,
    _reserved: *mut c_void,
) -> i32 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpQueryHeaders(
    _req: *mut c_void,
    _info_level: u32,
    _name: *const u16,
    buf: *mut c_void,
    buf_len: *mut u32,
    _index: *mut u32,
) -> i32 {
    if !buf.is_null() && !buf_len.is_null() && *buf_len >= 4 {
        let status: u32 = 200;
        ptr::copy_nonoverlapping(status.to_le_bytes().as_ptr(), buf.cast::<u8>(), 4);
        *buf_len = 4;
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpQueryDataAvailable(
    _req: *mut c_void,
    out_avail: *mut u32,
) -> i32 {
    if !out_avail.is_null() {
        *out_avail = 0;
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpReadData(
    _req: *mut c_void,
    _buf: *mut c_void,
    _to_read: u32,
    out_read: *mut u32,
) -> i32 {
    if !out_read.is_null() {
        *out_read = 0;
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpWriteData(
    _req: *mut c_void,
    _buf: *const c_void,
    to_write: u32,
    out_written: *mut u32,
) -> i32 {
    if !out_written.is_null() {
        *out_written = to_write;
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpSetOption(
    _h: *mut c_void,
    _opt: u32,
    _buf: *const c_void,
    _len: u32,
) -> i32 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpQueryOption(
    _h: *mut c_void,
    _opt: u32,
    _buf: *mut c_void,
    len: *mut u32,
) -> i32 {
    if !len.is_null() {
        *len = 0;
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpCrackUrl(
    _url: *const u16,
    _len: u32,
    _flags: u32,
    _components: *mut c_void,
) -> i32 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpSetTimeouts(
    _h: *mut c_void,
    _resolve: i32,
    _connect: i32,
    _send: i32,
    _receive: i32,
) -> i32 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn WinHttpGetIEProxyConfigForCurrentUser(_config: *mut c_void) -> i32 {
    1
}

// ============================================================================
// sechost_x
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn OpenSCManagerA(
    _machine: *const c_char,
    _db: *const c_char,
    _access: u32,
) -> *mut c_void {
    new_wh_handle(10)
}

#[no_mangle]
pub unsafe extern "win64" fn OpenSCManagerW(
    _machine: *const u16,
    _db: *const u16,
    _access: u32,
) -> *mut c_void {
    new_wh_handle(10)
}

#[no_mangle]
pub unsafe extern "win64" fn OpenServiceA(
    _scm: *mut c_void,
    _name: *const c_char,
    _access: u32,
) -> *mut c_void {
    new_wh_handle(11)
}

#[no_mangle]
pub unsafe extern "win64" fn OpenServiceW(
    _scm: *mut c_void,
    _name: *const u16,
    _access: u32,
) -> *mut c_void {
    new_wh_handle(11)
}

#[no_mangle]
pub unsafe extern "win64" fn CloseServiceHandle(h: *mut c_void) -> i32 {
    WinHttpCloseHandle(h)
}

#[no_mangle]
pub unsafe extern "win64" fn QueryServiceStatus(_svc: *mut c_void, status: *mut u32) -> i32 {
    if !status.is_null() {
        ptr::write_bytes(status, 0, 7);
        *status.add(1) = 4; // SERVICE_RUNNING
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn QueryServiceStatusEx(
    _svc: *mut c_void,
    _info_level: u32,
    buf: *mut u8,
    buf_size: u32,
    out_needed: *mut u32,
) -> i32 {
    if !out_needed.is_null() {
        *out_needed = 36;
    }
    if !buf.is_null() && buf_size >= 36 {
        ptr::write_bytes(buf, 0, 36);
        *buf.cast::<u32>().add(1) = 4; // SERVICE_RUNNING
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn LookupAccountSidW(
    _system: *const u16,
    _sid: *const c_void,
    name: *mut u16,
    name_len: *mut u32,
    domain: *mut u16,
    domain_len: *mut u32,
    use_type: *mut u32,
) -> i32 {
    if !name.is_null() && !name_len.is_null() && *name_len > 0 {
        *name = 0;
        *name_len = 0;
    }
    if !domain.is_null() && !domain_len.is_null() && *domain_len > 0 {
        *domain = 0;
        *domain_len = 0;
    }
    if !use_type.is_null() {
        *use_type = 1; // SidTypeUser
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn LookupAccountNameW(
    _system: *const u16,
    _account: *const u16,
    _sid: *mut c_void,
    sid_len: *mut u32,
    _domain: *mut u16,
    domain_len: *mut u32,
    use_type: *mut u32,
) -> i32 {
    if !sid_len.is_null() {
        *sid_len = 12;
    }
    if !domain_len.is_null() {
        *domain_len = 1;
    }
    if !use_type.is_null() {
        *use_type = 1;
    }
    1
}

#[no_mangle]
pub unsafe extern "win64" fn ConvertSidToStringSidW(
    _sid: *const c_void,
    out_str: *mut *mut u16,
) -> i32 {
    if !out_str.is_null() {
        *out_str = ptr::null_mut();
    }
    1
}
