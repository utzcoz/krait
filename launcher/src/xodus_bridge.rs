// SPDX-License-Identifier: GPL-3.0-only

use crate::msixvc::find_xodus_binary;
use std::env;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::{symlink, DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::io::FromRawFd;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const BRIDGE_ACTIVE_ENV: &str = "KRAIT_XODUS_BRIDGE_ACTIVE";
pub const BRIDGE_ARGV_ENV: &str = "KRAIT_XODUS_BRIDGE_ARGV";

const STREAMING_CACHE_FILE: &str = ".xodus-streaming.msixvc";
const STREAMING_TMP_FILE: &str = ".xodus-streaming-tmp.msixvc";

pub fn encode_bridge_argv(args: &[String]) -> String {
    let mut out = Vec::with_capacity(args.len());
    for arg in args {
        let mut hex = String::with_capacity(arg.len() * 2);
        for b in arg.as_bytes() {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            hex.push(HEX[(b >> 4) as usize] as char);
            hex.push(HEX[(b & 0x0f) as usize] as char);
        }
        out.push(hex);
    }
    out.join(",")
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn decode_bridge_argv(raw: &str) -> Result<Vec<String>, String> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in raw.split(',') {
        if part.is_empty() {
            out.push(String::new());
            continue;
        }
        let bytes = part.as_bytes();
        if !bytes.len().is_multiple_of(2) {
            return Err("invalid bridge argv hex length".to_owned());
        }
        let mut decoded = Vec::with_capacity(bytes.len() / 2);
        for pair in bytes.chunks(2) {
            let hi = hex_nibble(pair[0]).ok_or("invalid bridge argv hex digit")?;
            let lo = hex_nibble(pair[1]).ok_or("invalid bridge argv hex digit")?;
            decoded.push((hi << 4) | lo);
        }
        let s =
            String::from_utf8(decoded).map_err(|_| "bridge argv is not valid UTF-8".to_owned())?;
        out.push(s);
    }
    Ok(out)
}

pub fn is_encrypted_xodus_exe(source_dir: &Path, exe_path: &Path) -> bool {
    if !source_dir.join(STREAMING_CACHE_FILE).is_file() {
        return false;
    }
    let Ok(mut f) = File::open(exe_path) else {
        return false;
    };
    let mut magic = [0u8; 2];
    match f.read(&mut magic) {
        Ok(2) => &magic != b"MZ",
        Ok(_) => true,
        Err(_) => false,
    }
}

fn nt_to_unix_path(nt_path: &str) -> Option<PathBuf> {
    let bytes = nt_path.as_bytes();
    let rest = if bytes.len() >= 6
        && &bytes[..4] == b"\\??\\"
        && bytes[4].is_ascii_alphabetic()
        && bytes[5] == b':'
    {
        &nt_path[6..]
    } else if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        &nt_path[2..]
    } else {
        nt_path
    };
    let unix = rest.replace('\\', "/");
    if unix.is_empty() {
        return None;
    }
    Some(PathBuf::from(unix))
}

fn is_safe_relative(rel: &Path) -> bool {
    !rel.as_os_str().is_empty()
        && rel.components().all(|c| {
            !matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
}

pub fn parse_wine_dll_file_map(raw: &str, source_dir: &Path) -> Vec<(i32, PathBuf)> {
    let canon_source = fs::canonicalize(source_dir).unwrap_or_else(|_| source_dir.to_path_buf());
    let mut seen_fds = std::collections::HashSet::new();
    let mut out = Vec::new();
    for entry in raw.split('|') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((fd_str, nt_path)) = entry.split_once(':') else {
            continue;
        };
        let Ok(fd) = fd_str.trim().parse::<i32>() else {
            continue;
        };
        if fd <= 2 || !seen_fds.insert(fd) {
            continue;
        }
        let Some(unix_path) = nt_to_unix_path(nt_path.trim()) else {
            continue;
        };
        let rel = unix_path
            .strip_prefix(&canon_source)
            .or_else(|_| unix_path.strip_prefix(source_dir))
            .ok();
        let Some(rel_path) = rel else {
            continue;
        };
        if is_safe_relative(rel_path) {
            out.push((fd, rel_path.to_path_buf()));
        }
    }
    out
}

fn unescape_mount_path(raw: &str) -> String {
    raw.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

fn path_is_on_tmpfs(dir: &Path) -> bool {
    let Ok(canon) = fs::canonicalize(dir) else {
        return false;
    };
    let Ok(mounts) = fs::read_to_string("/proc/mounts") else {
        return false;
    };
    let mut best_len = 0usize;
    let mut best_fstype = "";
    for line in mounts.lines() {
        let mut fields = line.split_whitespace();
        let _src = fields.next();
        let Some(mount_raw) = fields.next() else {
            continue;
        };
        let Some(fstype) = fields.next() else {
            continue;
        };
        let mount_path = PathBuf::from(unescape_mount_path(mount_raw));
        if canon.starts_with(&mount_path) {
            let mlen = mount_path.as_os_str().len();
            if mlen >= best_len {
                best_len = mlen;
                best_fstype = fstype;
            }
        }
    }
    best_len > 0 && best_fstype == "tmpfs"
}

fn find_tmpfs_base() -> io::Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(xdg) = env::var_os("XDG_RUNTIME_DIR") {
        candidates.push(PathBuf::from(xdg));
    }
    candidates.push(PathBuf::from("/dev/shm"));
    for cand in candidates {
        if cand.is_dir() && path_is_on_tmpfs(&cand) {
            return Ok(cand);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "no RAM-backed tmpfs directory found ($XDG_RUNTIME_DIR or /dev/shm)",
    ))
}

fn mirror_game_symlinks(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let fname = entry.file_name();
        if let Some(name) = fname.to_str() {
            if name == STREAMING_CACHE_FILE || name == STREAMING_TMP_FILE {
                continue;
            }
        }
        let src_path = entry.path();
        let dst_path = dst.join(&fname);
        let ftype = entry.file_type()?;
        if ftype.is_dir() {
            mirror_game_symlinks(&src_path, &dst_path)?;
        } else {
            let abs = match fs::canonicalize(&src_path) {
                Ok(p) => p,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            symlink(abs, dst_path)?;
        }
    }
    Ok(())
}

pub fn close_unmatched_wine_dll_fds(raw: &str, kept: &[(i32, PathBuf)]) {
    let kept_fds: std::collections::HashSet<i32> = kept.iter().map(|(fd, _)| *fd).collect();
    let mut closed = std::collections::HashSet::new();
    for entry in raw.split('|') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((fd_str, _)) = entry.split_once(':') else {
            continue;
        };
        let Ok(fd) = fd_str.trim().parse::<i32>() else {
            continue;
        };
        if fd > 2 && !kept_fds.contains(&fd) && closed.insert(fd) {
            unsafe {
                libc::close(fd);
            }
        }
    }
}

fn cleanup_stale_ram_overlays(base: &Path) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    let my_uid = unsafe { libc::geteuid() };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(name) = fname.to_str() else {
            continue;
        };
        let Some(rest) = name.strip_prefix("krait-mem-") else {
            continue;
        };
        let parts: Vec<&str> = rest.split('-').collect();
        if parts.len() < 3 {
            continue;
        }
        let pid_str = parts[parts.len() - 2];
        let Ok(pid) = pid_str.parse::<i32>() else {
            continue;
        };
        if pid <= 1 {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.is_dir() || meta.uid() != my_uid {
            continue;
        }
        let rc = unsafe { libc::kill(pid, 0) };
        if rc == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

pub struct EphemeralRamOverlay {
    root_dir: PathBuf,
}

impl EphemeralRamOverlay {
    pub fn create(
        source_dir: &Path,
        title_id: &str,
        mapped_fds: Vec<(i32, PathBuf)>,
    ) -> io::Result<Self> {
        Self::create_with_options(source_dir, title_id, mapped_fds, true)
    }

    pub fn create_with_options(
        source_dir: &Path,
        title_id: &str,
        mapped_fds: Vec<(i32, PathBuf)>,
        mirror_source: bool,
    ) -> io::Result<Self> {
        let base = find_tmpfs_base()?;
        cleanup_stale_ram_overlays(&base);
        let safe_tid: String = title_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let tid = if safe_tid.is_empty() {
            "unknown"
        } else {
            safe_tid.as_str()
        };
        static OVERLAY_SEQ: AtomicU64 = AtomicU64::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = OVERLAY_SEQ.fetch_add(1, Ordering::Relaxed);
        let root_dir = base.join(format!(
            "krait-mem-{tid}-{}-{stamp}-{seq}",
            std::process::id()
        ));
        DirBuilder::new().mode(0o700).create(&root_dir)?;

        let overlay = Self { root_dir };
        // Deduplicate FDs before wrapping in File and mark FD_CLOEXEC so none double-close or leak.
        let mut seen_fds = std::collections::HashSet::new();
        let mut owned_fds: Vec<(File, PathBuf)> = mapped_fds
            .into_iter()
            .filter(|(fd, _)| *fd > 2 && seen_fds.insert(*fd))
            .map(|(fd, rel)| {
                unsafe {
                    libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                    // SAFETY: xodus-cli inherits open, non-CLOEXEC memfd descriptors listed in
                    // WINE_DLL_FILE_MAP exclusively for this process; seen_fds prevents double-close.
                    (File::from_raw_fd(fd), rel)
                }
            })
            .collect();
        if mirror_source {
            mirror_game_symlinks(source_dir, &overlay.root_dir)?;
        }

        for (mut src_file, rel_path) in owned_fds.drain(..) {
            if !is_safe_relative(&rel_path) {
                continue;
            }
            // Reject any intermediate directory symlink inside the overlay root.
            let mut cursor = overlay.root_dir.clone();
            let mut escaped = false;
            if let Some(parent_rel) = rel_path.parent() {
                for comp in parent_rel.components() {
                    cursor.push(comp);
                    if let Ok(meta) = cursor.symlink_metadata() {
                        if meta.file_type().is_symlink() {
                            escaped = true;
                            break;
                        }
                    }
                }
            }
            if escaped {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "refusing to write overlay file through symlink directory",
                ));
            }
            let target = overlay.root_dir.join(&rel_path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            if target.symlink_metadata().is_ok() {
                let _ = fs::remove_file(&target);
            }
            src_file.seek(SeekFrom::Start(0))?;
            let mut dst_file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&target)?;
            io::copy(&mut src_file, &mut dst_file)?;
        }

        Ok(overlay)
    }

    pub fn path(&self) -> &Path {
        &self.root_dir
    }
}

impl Drop for EphemeralRamOverlay {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root_dir);
    }
}

pub fn exec_via_xodus_bridge(
    source_dir: &Path,
    market: Option<&str>,
    original_args: &[String],
) -> Result<i32, String> {
    let xodus = find_xodus_binary().ok_or(
        "xodus-cli not found (install xodus-cli or set KRAIT_XODUS_BIN to run encrypted MSIXVC titles)",
    )?;
    let self_exe = env::current_exe()
        .map_err(|e| format!("failed to locate current krait-run binary: {e}"))?;

    let mut cmd = Command::new(&xodus);
    cmd.arg("run").arg(source_dir).arg(&self_exe);
    if let Some(m) = market {
        cmd.arg("--market").arg(m);
    }
    cmd.env(BRIDGE_ACTIVE_ENV, "1")
        .env(BRIDGE_ARGV_ENV, encode_bridge_argv(original_args))
        .env_remove("KRAIT_CLOUD_PASS")
        .env_remove("KRAIT_CLOUD_TOKEN")
        .env_remove("KRAIT_CLOUD_USER");
    if env::var("KRAIT_ALLOW_XODUS_LOG").ok().as_deref() != Some("1") {
        cmd.env_remove("XODUS_LOG");
    }

    let status = cmd
        .status()
        .map_err(|e| format!("failed to invoke {}: {e}", xodus.display()))?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::io::IntoRawFd;

    #[test]
    fn bridge_argv_roundtrip_handles_spaces_and_symbols() {
        let args = vec![
            "/tmp/My Game Dir/SampleGame.exe".to_owned(),
            "--runtime=proton".to_owned(),
            "--market=en-US".to_owned(),
            "a,b:c|d\\e".to_owned(),
            String::new(),
        ];
        let encoded = encode_bridge_argv(&args);
        assert!(!encoded.contains(' '));
        let decoded = decode_bridge_argv(&encoded).unwrap();
        assert_eq!(decoded, args);
    }

    #[test]
    fn parses_wine_dll_file_map_relative_paths() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("krait_bridge_map_{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let canon = fs::canonicalize(&dir).unwrap();
        let win_prefix = canon.to_string_lossy().replace('/', "\\");
        let raw = format!(
            "7:\\??\\Z:{win_prefix}\\SampleGame.exe|9:\\??\\z:{win_prefix}\\sub\\Helper.exe|bad|12:\\??\\Z:{win_prefix}\\..\\escape.exe|-1:\\??\\Z:{win_prefix}\\neg.exe"
        );
        let parsed = parse_wine_dll_file_map(&raw, &dir);
        assert_eq!(
            parsed,
            vec![
                (7, PathBuf::from("SampleGame.exe")),
                (9, PathBuf::from("sub/Helper.exe")),
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_encrypted_xodus_exe_vs_plain_pe() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("krait_bridge_enc_{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("Game.exe");
        fs::write(&exe, b"\x18\xc7\xf2\xde").unwrap();
        assert!(!is_encrypted_xodus_exe(&dir, &exe));

        fs::write(dir.join(STREAMING_CACHE_FILE), b"xvd").unwrap();
        assert!(is_encrypted_xodus_exe(&dir, &exe));

        fs::write(&exe, b"MZ\x90\x00").unwrap();
        assert!(!is_encrypted_xodus_exe(&dir, &exe));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ephemeral_ram_overlay_materializes_and_cleans_up_on_drop() {
        let Ok(tmpfs) = find_tmpfs_base() else {
            return;
        };
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let src = env::temp_dir().join(format!("krait_bridge_src_{stamp}"));
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("Game.exe"), b"ENCRYPTED").unwrap();
        fs::write(src.join("data.hvp"), b"DATA").unwrap();
        fs::write(src.join(STREAMING_CACHE_FILE), b"CACHE").unwrap();

        let fd_file_path = tmpfs.join(format!("krait_bridge_fd_{stamp}.bin"));
        let mut fd_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&fd_file_path)
            .unwrap();
        fd_file.write_all(b"MZDECRYPTED").unwrap();
        let _ = fs::remove_file(&fd_file_path);
        let raw_fd = fd_file.into_raw_fd();

        let overlay_path = {
            let ov = EphemeralRamOverlay::create(
                &src,
                "12345678",
                vec![(raw_fd, PathBuf::from("Game.exe"))],
            )
            .unwrap();
            let p = ov.path().to_path_buf();
            assert_eq!(fs::read(p.join("Game.exe")).unwrap(), b"MZDECRYPTED");
            assert!(p.join("data.hvp").is_symlink());
            assert!(!p.join(STREAMING_CACHE_FILE).exists());
            let mode = fs::metadata(p.join("Game.exe")).unwrap().mode() & 0o777;
            assert_eq!(mode, 0o600);
            p
        };
        assert!(!overlay_path.exists());
        let _ = fs::remove_dir_all(&src);
    }

    #[test]
    fn parse_wine_dll_file_map_rejects_stdio_and_duplicate_fds() {
        let src = Path::new("/games/sample");
        let raw = "0:Z:\\games\\sample\\a.exe|1:Z:\\games\\sample\\b.exe|2:Z:\\games\\sample\\c.exe|7:Z:\\games\\sample\\ok.exe|7:Z:\\games\\sample\\dup.exe";
        let parsed = parse_wine_dll_file_map(raw, src);
        assert_eq!(parsed, vec![(7, PathBuf::from("ok.exe"))]);
    }

    #[test]
    fn cleanup_stale_ram_overlays_removes_dead_pids_only() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = env::temp_dir().join(format!("krait_stale_base_{stamp}"));
        let live_dir = base.join(format!("krait-mem-12345678-{}-{stamp}", std::process::id()));
        let dead_dir = base.join(format!("krait-mem-12345678-999999999-{stamp}"));
        fs::create_dir_all(&live_dir).unwrap();
        fs::create_dir_all(&dead_dir).unwrap();

        cleanup_stale_ram_overlays(&base);
        assert!(live_dir.exists());
        assert!(!dead_dir.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn ephemeral_ram_overlay_layered_mode_and_duplicate_fds() {
        let Ok(tmpfs) = find_tmpfs_base() else {
            return;
        };
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let src = env::temp_dir().join(format!("krait_bridge_layer_{stamp}"));
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("other.dat"), b"OTHER").unwrap();

        let fd_file_path = tmpfs.join(format!("krait_bridge_dup_{stamp}.bin"));
        let mut fd_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&fd_file_path)
            .unwrap();
        fd_file.write_all(b"MZOK").unwrap();
        let _ = fs::remove_file(&fd_file_path);
        let raw_fd = fd_file.into_raw_fd();

        let ov = EphemeralRamOverlay::create_with_options(
            &src,
            "12345678",
            vec![
                (raw_fd, PathBuf::from("Game.exe")),
                (raw_fd, PathBuf::from("Dup.exe")),
            ],
            false,
        )
        .unwrap();
        assert_eq!(fs::metadata(ov.path()).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::read(ov.path().join("Game.exe")).unwrap(), b"MZOK");
        assert!(!ov.path().join("Dup.exe").exists());
        assert!(!ov.path().join("other.dat").exists());
        drop(ov);
        let _ = fs::remove_dir_all(&src);
    }
}
