// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMode {
    Auto,
    Fuse,
    Kernel,
    Symlink,
    None,
}

impl OverlayMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "auto" => Some(OverlayMode::Auto),
            "fuse" => Some(OverlayMode::Fuse),
            "kernel" => Some(OverlayMode::Kernel),
            "symlink" | "reflink" => Some(OverlayMode::Symlink),
            "none" => Some(OverlayMode::None),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PrefixLayout {
    pub prefix_dir: PathBuf,
    pub game_drive_dir: PathBuf,
    pub temp_dir: PathBuf,
    pub save_dir: PathBuf,
    pub shader_dir: PathBuf,
    pub log_dir: PathBuf,
    pub session_log_file: PathBuf,
    pub upper_dir: PathBuf,
    pub work_dir: PathBuf,
    pub merged_dir: PathBuf,
    pub used_fuse: bool,
}

pub fn has_fuse_overlayfs() -> bool {
    Command::new("fuse-overlayfs")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

pub fn has_kernel_userns_overlay() -> bool {
    Command::new("unshare")
        .args(["-r", "-m", "true"])
        .output()
        .is_ok_and(|out| out.status.success())
}

fn escape_fuse_opt(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch == '\\' || ch == ',' || ch == ':' {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn build_lowerdir_opt(source_game_dir: &Path, extra_lower_dir: Option<&Path>) -> String {
    match extra_lower_dir {
        Some(extra) => format!(
            "{}:{}",
            escape_fuse_opt(extra),
            escape_fuse_opt(source_game_dir)
        ),
        None => escape_fuse_opt(source_game_dir),
    }
}

fn unmount_fuse_dir(merged_dir: &Path) {
    let try_tool = |tool: &str| -> Option<bool> {
        let first = Command::new(tool)
            .args(["-u"])
            .arg(merged_dir)
            .status()
            .ok()?;
        if first.success() {
            return Some(true);
        }
        let lazy = Command::new(tool)
            .args(["-uz"])
            .arg(merged_dir)
            .status()
            .ok()?;
        Some(lazy.success())
    };
    if try_tool("fusermount3").is_none() {
        let _ = try_tool("fusermount");
    }
}

fn mirror_readonly_symlinks(src: &Path, dst: &Path, skip_root: &Path) -> io::Result<()> {
    let canonical_skip = fs::canonicalize(skip_root).ok();
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        if let (Some(skip), Ok(cur)) = (&canonical_skip, fs::canonicalize(&src_path)) {
            if cur == *skip || cur.starts_with(skip) {
                continue;
            }
        }
        let dst_path = dst.join(entry.file_name());
        let ftype = entry.file_type()?;
        if let Ok(meta) = fs::symlink_metadata(&dst_path) {
            if meta.file_type().is_symlink() {
                if ftype.is_dir() {
                    let _ = fs::remove_file(&dst_path);
                    mirror_readonly_symlinks(&src_path, &dst_path, skip_root)?;
                } else {
                    let abs = match fs::canonicalize(&src_path) {
                        Ok(p) => p,
                        Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                        Err(e) => return Err(e),
                    };
                    if fs::read_link(&dst_path).ok().as_deref() != Some(abs.as_path()) {
                        let _ = fs::remove_file(&dst_path);
                        symlink(abs, dst_path)?;
                    }
                }
                continue;
            }
            if meta.is_dir() && ftype.is_dir() {
                mirror_readonly_symlinks(&src_path, &dst_path, skip_root)?;
            }
            continue;
        }
        if ftype.is_dir() {
            mirror_readonly_symlinks(&src_path, &dst_path, skip_root)?;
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

fn replace_symlink(target: &Path, link_path: &Path) -> io::Result<()> {
    if link_path.symlink_metadata().is_ok() {
        let _ = fs::remove_file(link_path);
    }
    symlink(target, link_path)
}

pub fn prepare_prefix(
    data_dir: &Path,
    title_id: &str,
    source_game_dir: &Path,
    mode: OverlayMode,
) -> io::Result<PrefixLayout> {
    prepare_prefix_with_options(data_dir, title_id, source_game_dir, mode, false)
}

pub fn prepare_prefix_with_options(
    data_dir: &Path,
    title_id: &str,
    source_game_dir: &Path,
    mode: OverlayMode,
    unsafe_rw_game_dir: bool,
) -> io::Result<PrefixLayout> {
    prepare_prefix_with_layers(
        data_dir,
        title_id,
        source_game_dir,
        None,
        mode,
        unsafe_rw_game_dir,
    )
}

pub fn prepare_prefix_with_layers(
    data_dir: &Path,
    title_id: &str,
    source_game_dir: &Path,
    extra_lower_dir: Option<&Path>,
    mode: OverlayMode,
    unsafe_rw_game_dir: bool,
) -> io::Result<PrefixLayout> {
    if mode == OverlayMode::None && !unsafe_rw_game_dir {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "overlay=none requires --unsafe-rw-game-dir to protect source game files",
        ));
    }

    let prefix_dir = data_dir.join("prefixes").join(title_id);
    let dosdevices = prefix_dir.join("dosdevices");
    let overlay_root = data_dir.join("overlays").join(title_id);
    let upper_dir = overlay_root.join("upper");
    let work_dir = overlay_root.join("work");
    let merged_dir = overlay_root.join("merged");
    let temp_dir = data_dir.join("temp").join(title_id);
    let save_dir = data_dir.join("saves").join(title_id);
    let shader_dir = data_dir.join("shaders").join(title_id);
    let log_dir = data_dir.join("logs").join(title_id);

    for d in [
        &dosdevices,
        &upper_dir,
        &work_dir,
        &merged_dir,
        &temp_dir,
        &save_dir,
        &shader_dir,
        &log_dir,
    ] {
        fs::create_dir_all(d)?;
    }

    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let session_log_file = log_dir.join(format!("session_{epoch}.log"));
    let lowerdir_opt = build_lowerdir_opt(source_game_dir, extra_lower_dir);

    let mut used_fuse = false;
    let game_drive_dir = match mode {
        OverlayMode::None => extra_lower_dir.unwrap_or(source_game_dir).to_path_buf(),
        OverlayMode::Fuse => {
            if !has_fuse_overlayfs() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "fuse-overlayfs is not installed",
                ));
            }
            let opts = format!(
                "lowerdir={},upperdir={},workdir={}",
                lowerdir_opt,
                escape_fuse_opt(&upper_dir),
                escape_fuse_opt(&work_dir)
            );
            let status = Command::new("fuse-overlayfs")
                .args(["-o", &opts])
                .arg(&merged_dir)
                .status()?;
            if !status.success() {
                return Err(io::Error::other("fuse-overlayfs mount failed"));
            }
            used_fuse = true;
            merged_dir.clone()
        }
        OverlayMode::Kernel => {
            if !has_kernel_userns_overlay() {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "unprivileged user/mount namespace overlay is not available on this host",
                ));
            }
            mirror_readonly_symlinks(source_game_dir, &merged_dir, data_dir)?;
            if let Some(extra) = extra_lower_dir {
                mirror_readonly_symlinks(extra, &merged_dir, data_dir)?;
            }
            merged_dir.clone()
        }
        OverlayMode::Auto => {
            if has_fuse_overlayfs() {
                let opts = format!(
                    "lowerdir={},upperdir={},workdir={}",
                    lowerdir_opt,
                    escape_fuse_opt(&upper_dir),
                    escape_fuse_opt(&work_dir)
                );
                let ok = Command::new("fuse-overlayfs")
                    .args(["-o", &opts])
                    .arg(&merged_dir)
                    .status()
                    .is_ok_and(|s| s.success());
                if ok {
                    used_fuse = true;
                } else {
                    mirror_readonly_symlinks(source_game_dir, &merged_dir, data_dir)?;
                    if let Some(extra) = extra_lower_dir {
                        mirror_readonly_symlinks(extra, &merged_dir, data_dir)?;
                    }
                }
            } else {
                mirror_readonly_symlinks(source_game_dir, &merged_dir, data_dir)?;
                if let Some(extra) = extra_lower_dir {
                    mirror_readonly_symlinks(extra, &merged_dir, data_dir)?;
                }
            }
            merged_dir.clone()
        }
        OverlayMode::Symlink => {
            mirror_readonly_symlinks(source_game_dir, &merged_dir, data_dir)?;
            if let Some(extra) = extra_lower_dir {
                mirror_readonly_symlinks(extra, &merged_dir, data_dir)?;
            }
            merged_dir.clone()
        }
    };

    let link_res = replace_symlink(&game_drive_dir, &dosdevices.join("g:"))
        .and_then(|()| replace_symlink(&temp_dir, &dosdevices.join("t:")))
        .and_then(|()| replace_symlink(&save_dir, &dosdevices.join("d:")));
    if let Err(e) = link_res {
        if used_fuse {
            unmount_fuse_dir(&merged_dir);
        }
        return Err(e);
    }

    Ok(PrefixLayout {
        prefix_dir,
        game_drive_dir,
        temp_dir,
        save_dir,
        shader_dir,
        log_dir,
        session_log_file,
        upper_dir,
        work_dir,
        merged_dir,
        used_fuse,
    })
}

pub fn cleanup_fuse_mount(layout: &PrefixLayout) {
    if layout.used_fuse {
        unmount_fuse_dir(&layout.merged_dir);
    }
}

pub fn cleanup_temp_dir(layout: &PrefixLayout) {
    let _ = fs::remove_dir_all(&layout.temp_dir);
    let _ = fs::create_dir_all(&layout.temp_dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symlink_overlay_preserves_source_and_maps_drives() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("krait_overlay_test_{stamp}"));
        let src = base.join("src");
        let data = base.join("data");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("game.exe"), b"payload").unwrap();

        let layout = prepare_prefix(&data, "12345678", &src, OverlayMode::Symlink).unwrap();
        assert!(layout.merged_dir.join("game.exe").exists());
        assert!(layout.session_log_file.parent().unwrap().is_dir());
        assert!(layout
            .prefix_dir
            .join("dosdevices/g:")
            .symlink_metadata()
            .is_ok());
        assert!(layout
            .prefix_dir
            .join("dosdevices/t:")
            .symlink_metadata()
            .is_ok());
        assert!(layout
            .prefix_dir
            .join("dosdevices/d:")
            .symlink_metadata()
            .is_ok());
        fs::write(layout.merged_dir.join("runtime_note.txt"), b"ok").unwrap();
        assert!(!src.join("runtime_note.txt").exists());
        fs::write(layout.temp_dir.join("scratch.tmp"), b"x").unwrap();
        cleanup_temp_dir(&layout);
        assert!(!layout.temp_dir.join("scratch.tmp").exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn overlay_none_refused_without_unsafe_flag() {
        let base = std::env::temp_dir().join("krait_overlay_none_test");
        let err = prepare_prefix_with_options(&base, "00000001", &base, OverlayMode::None, false)
            .expect_err("expected refusal without unsafe_rw_game_dir");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn symlink_overlay_refreshes_stale_symlinks_and_preserves_regular_files() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("krait_overlay_refresh_{stamp}"));
        let src = base.join("src");
        let data = base.join("data");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("game.exe"), b"payload-v2").unwrap();
        fs::write(src.join("sub/a.dat"), b"a").unwrap();

        let layout = prepare_prefix(&data, "12345678", &src, OverlayMode::Symlink).unwrap();
        // Inject a stale/broken symlink, a regular game-written file, and a new source file inside sub/.
        let _ = fs::remove_file(layout.merged_dir.join("game.exe"));
        symlink(
            base.join("deleted/old.exe"),
            layout.merged_dir.join("game.exe"),
        )
        .unwrap();
        fs::write(layout.merged_dir.join("user_cfg.ini"), b"local-write").unwrap();
        fs::write(src.join("user_cfg.ini"), b"source-default").unwrap();
        fs::write(src.join("sub/b.dat"), b"b").unwrap();

        let _ = prepare_prefix(&data, "12345678", &src, OverlayMode::Symlink).unwrap();
        assert_eq!(
            fs::read(layout.merged_dir.join("game.exe")).unwrap(),
            b"payload-v2"
        );
        assert_eq!(
            fs::read(layout.merged_dir.join("user_cfg.ini")).unwrap(),
            b"local-write"
        );
        assert_eq!(fs::read(layout.merged_dir.join("sub/b.dat")).unwrap(), b"b");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn escapes_fuse_overlayfs_commas_colons_and_backslashes() {
        assert_eq!(
            escape_fuse_opt(Path::new("/tmp/Game:1,Edition\\v1")),
            r"/tmp/Game\:1\,Edition\\v1"
        );
    }

    #[test]
    fn symlink_overlay_layers_extra_dir_and_skips_broken_symlinks() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("krait_overlay_layer_{stamp}"));
        let src = base.join("src");
        let extra = base.join("extra");
        let data = base.join("data");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&extra).unwrap();
        fs::write(src.join("game.exe"), b"encrypted").unwrap();
        fs::write(src.join("data.pak"), b"pak").unwrap();
        symlink(base.join("nonexistent.bin"), src.join("broken.bin")).unwrap();
        fs::write(extra.join("game.exe"), b"decrypted").unwrap();

        let layout = prepare_prefix_with_layers(
            &data,
            "12345678",
            &src,
            Some(&extra),
            OverlayMode::Symlink,
            false,
        )
        .unwrap();
        assert_eq!(
            fs::read(layout.merged_dir.join("game.exe")).unwrap(),
            b"decrypted"
        );
        assert_eq!(
            fs::read(layout.merged_dir.join("data.pak")).unwrap(),
            b"pak"
        );
        assert!(layout
            .merged_dir
            .join("broken.bin")
            .symlink_metadata()
            .is_err());
        assert_eq!(fs::read(src.join("game.exe")).unwrap(), b"encrypted");
        let _ = fs::remove_dir_all(&base);
    }
}
