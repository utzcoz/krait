// SPDX-License-Identifier: GPL-3.0-only
use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use crate::container::{ShaderCacheKey, ShaderStage};

const CACHE_MAGIC: &[u8; 4] = b"KRSC";
const CACHE_VERSION: u32 = 1;

#[derive(Debug, Clone)]
pub struct ShaderCacheEntry {
    pub stage: ShaderStage,
    pub backend_id: u32,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ShaderCacheStats {
    pub hits: u64,
    pub misses: u64,
    pub stores: u64,
    pub corrupt_entries_skipped: u64,
    pub entry_count: u64,
}

struct DiskCacheInner {
    file_path: String,
    entries: HashMap<ShaderCacheKey, ShaderCacheEntry>,
    stats: ShaderCacheStats,
}

struct ScopedFileLock {
    fd: i32,
    locked: bool,
}

impl ScopedFileLock {
    fn open(path: &str) -> Option<Self> {
        let cpath = CString::new(path).ok()?;
        let fd = unsafe { libc::open(cpath.as_ptr(), libc::O_RDWR | libc::O_CREAT, 0o644) };
        if fd < 0 {
            return None;
        }
        loop {
            let rc = unsafe { libc::flock(fd, libc::LOCK_EX) };
            if rc == 0 {
                return Some(Self { fd, locked: true });
            }
            if unsafe { *libc::__errno_location() } != libc::EINTR {
                unsafe {
                    libc::close(fd);
                }
                return None;
            }
        }
    }
}

impl Drop for ScopedFileLock {
    fn drop(&mut self) {
        if self.fd >= 0 {
            unsafe {
                if self.locked {
                    let _ = libc::flock(self.fd, libc::LOCK_UN);
                }
                libc::close(self.fd);
            }
        }
    }
}

fn write_all_fd(fd: i32, data: &[u8]) -> bool {
    let mut done = 0usize;
    while done < data.len() {
        let n = unsafe { libc::write(fd, data.as_ptr().add(done).cast(), data.len() - done) };
        if n < 0 {
            if unsafe { *libc::__errno_location() } == libc::EINTR {
                continue;
            }
            return false;
        }
        if n == 0 {
            return false;
        }
        done += n as usize;
    }
    true
}

fn read_u32_le(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

pub struct ShaderDiskCache {
    inner: Mutex<DiskCacheInner>,
}

impl Default for ShaderDiskCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ShaderDiskCache {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(DiskCacheInner {
                file_path: String::new(),
                entries: HashMap::new(),
                stats: ShaderCacheStats::default(),
            }),
        }
    }

    pub fn compute_crc32(data: &[u8]) -> u32 {
        const TABLE: [u32; 256] = {
            let mut t = [0u32; 256];
            let mut i = 0usize;
            while i < 256 {
                let mut c = i as u32;
                let mut j = 0;
                while j < 8 {
                    let mask = 0u32.wrapping_sub(c & 1);
                    c = (c >> 1) ^ (0xEDB8_8320 & mask);
                    j += 1;
                }
                t[i] = c;
                i += 1;
            }
            t
        };
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in data {
            let idx = ((crc ^ u32::from(byte)) & 0xFF) as usize;
            crc = (crc >> 8) ^ TABLE[idx];
        }
        !crc
    }

    pub fn open(&self, file_path: &str) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.file_path = file_path.to_owned();
        inner.entries.clear();
        inner.stats = ShaderCacheStats::default();

        if let Some(parent) = Path::new(file_path).parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }

        let Some(flock) = ScopedFileLock::open(file_path) else {
            return false;
        };
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(flock.fd, &mut st) } != 0 {
            return false;
        }
        if st.st_size >= 8 {
            return Self::load_existing_locked(&mut inner, flock.fd, st.st_size as usize);
        }

        if unsafe { libc::ftruncate(flock.fd, 0) } != 0
            || unsafe { libc::lseek(flock.fd, 0, libc::SEEK_SET) } != 0
        {
            return false;
        }
        let mut header = [0u8; 8];
        header[0..4].copy_from_slice(CACHE_MAGIC);
        header[4..8].copy_from_slice(&CACHE_VERSION.to_le_bytes());
        write_all_fd(flock.fd, &header)
    }

    pub fn close(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.file_path.clear();
        inner.entries.clear();
    }

    fn load_existing_locked(inner: &mut DiskCacheInner, fd: i32, fsize: usize) -> bool {
        if fsize < 8 || unsafe { libc::lseek(fd, 0, libc::SEEK_SET) } != 0 {
            return false;
        }
        let mut buf = vec![0u8; fsize];
        let mut read_done = 0usize;
        while read_done < fsize {
            let n = unsafe {
                libc::read(
                    fd,
                    buf.as_mut_ptr().add(read_done).cast(),
                    fsize - read_done,
                )
            };
            if n < 0 {
                if unsafe { *libc::__errno_location() } == libc::EINTR {
                    continue;
                }
                return false;
            }
            if n == 0 {
                return false;
            }
            read_done += n as usize;
        }
        if &buf[0..4] != CACHE_MAGIC || read_u32_le(&buf, 4) != CACHE_VERSION {
            return false;
        }

        let mut pos = 8usize;
        while pos + 48 <= buf.len() {
            let entry_start = pos;
            let mut digest = [0u8; 32];
            digest.copy_from_slice(&buf[entry_start..entry_start + 32]);
            let key = ShaderCacheKey { digest };
            let stage_val = read_u32_le(&buf, entry_start + 32);
            let backend = read_u32_le(&buf, entry_start + 36);
            let payload_sz = read_u32_le(&buf, entry_start + 40) as usize;
            let stored_crc = read_u32_le(&buf, entry_start + 44);
            let payload_start = entry_start + 48;
            if payload_sz > buf.len() - payload_start {
                inner.stats.corrupt_entries_skipped += 1;
                pos = entry_start;
                break;
            }
            let payload = &buf[payload_start..payload_start + payload_sz];
            let actual_crc = Self::compute_crc32(payload);
            let Some(stage) = ShaderStage::from_u32(stage_val) else {
                inner.stats.corrupt_entries_skipped += 1;
                pos = payload_start + payload_sz;
                continue;
            };
            if actual_crc != stored_crc {
                inner.stats.corrupt_entries_skipped += 1;
                pos = payload_start + payload_sz;
                continue;
            }
            inner.entries.insert(
                key,
                ShaderCacheEntry {
                    stage,
                    backend_id: backend,
                    bytes: payload.to_vec(),
                },
            );
            pos = payload_start + payload_sz;
        }
        if pos < buf.len() {
            unsafe {
                let _ = libc::ftruncate(fd, pos as libc::off_t);
            }
        }
        inner.stats.entry_count = inner.entries.len() as u64;
        true
    }

    pub fn lookup(&self, key: &ShaderCacheKey) -> Option<ShaderCacheEntry> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = inner.entries.get(key).cloned() {
            inner.stats.hits += 1;
            Some(entry)
        } else {
            inner.stats.misses += 1;
            None
        }
    }

    pub fn store(
        &self,
        key: ShaderCacheKey,
        stage: ShaderStage,
        backend_id: u32,
        bytes: &[u8],
    ) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.file_path.is_empty() || bytes.len() > u32::MAX as usize {
            return false;
        }
        let crc = Self::compute_crc32(bytes);
        let mut record = Vec::with_capacity(48 + bytes.len());
        record.extend_from_slice(&key.digest);
        record.extend_from_slice(&(stage as u32).to_le_bytes());
        record.extend_from_slice(&backend_id.to_le_bytes());
        record.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        record.extend_from_slice(&crc.to_le_bytes());
        record.extend_from_slice(bytes);

        let Some(flock) = ScopedFileLock::open(&inner.file_path) else {
            return false;
        };
        let orig_end = unsafe { libc::lseek(flock.fd, 0, libc::SEEK_END) };
        if orig_end < 0 {
            return false;
        }
        if !write_all_fd(flock.fd, &record) {
            unsafe {
                let _ = libc::ftruncate(flock.fd, orig_end);
            }
            return false;
        }

        inner.entries.insert(
            key,
            ShaderCacheEntry {
                stage,
                backend_id,
                bytes: bytes.to_vec(),
            },
        );
        inner.stats.stores += 1;
        inner.stats.entry_count = inner.entries.len() as u64;
        true
    }

    pub fn stats(&self) -> ShaderCacheStats {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).stats
    }

    pub fn path(&self) -> String {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .file_path
            .clone()
    }
}
