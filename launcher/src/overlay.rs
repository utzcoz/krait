// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMode {
    Auto,
    Fuse,
    Symlink,
    None,
}

impl OverlayMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "auto" => Some(OverlayMode::Auto),
            "fuse" => Some(OverlayMode::Fuse),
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
        if dst_path.exists() || dst_path.symlink_metadata().is_ok() {
            continue;
        }
        let ftype = entry.file_type()?;
        if ftype.is_dir() {
            mirror_readonly_symlinks(&src_path, &dst_path, skip_root)?;
        } else {
            let abs = fs::canonicalize(&src_path)?;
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

    let mut used_fuse = false;
    let game_drive_dir = match mode {
        OverlayMode::None => source_game_dir.to_path_buf(),
        OverlayMode::Fuse => {
            if !has_fuse_overlayfs() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "fuse-overlayfs is not installed",
                ));
            }
            let opts = format!(
                "lowerdir={},upperdir={},workdir={}",
                source_game_dir.display(),
                upper_dir.display(),
                work_dir.display()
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
        OverlayMode::Auto => {
            if has_fuse_overlayfs() {
                let opts = format!(
                    "lowerdir={},upperdir={},workdir={}",
                    source_game_dir.display(),
                    upper_dir.display(),
                    work_dir.display()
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
                }
            } else {
                mirror_readonly_symlinks(source_game_dir, &merged_dir, data_dir)?;
            }
            merged_dir.clone()
        }
        OverlayMode::Symlink => {
            mirror_readonly_symlinks(source_game_dir, &merged_dir, data_dir)?;
            merged_dir.clone()
        }
    };

    replace_symlink(&game_drive_dir, &dosdevices.join("g:"))?;
    replace_symlink(&temp_dir, &dosdevices.join("t:"))?;
    replace_symlink(&save_dir, &dosdevices.join("d:"))?;

    Ok(PrefixLayout {
        prefix_dir,
        game_drive_dir,
        temp_dir,
        save_dir,
        shader_dir,
        log_dir,
        upper_dir,
        work_dir,
        merged_dir,
        used_fuse,
    })
}

pub fn cleanup_fuse_mount(layout: &PrefixLayout) {
    if layout.used_fuse {
        let _ = Command::new("fusermount3")
            .args(["-u"])
            .arg(&layout.merged_dir)
            .status()
            .or_else(|_| {
                Command::new("fusermount")
                    .args(["-u"])
                    .arg(&layout.merged_dir)
                    .status()
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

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

        let _ = fs::remove_dir_all(&base);
    }
}
