// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct RunnerPreset {
    pub gamescope: bool,
    pub hdr: bool,
    pub mangohud: bool,
}

impl RunnerPreset {
    pub fn env_prefix(&self) -> String {
        let mut parts = Vec::new();
        if self.mangohud {
            parts.push("MANGOHUD=1");
        }
        if self.hdr {
            parts.push("ENABLE_HDR_WSI=1");
        }
        parts.join(" ")
    }

    pub fn gamescope_prefix(&self) -> &'static str {
        if self.gamescope && self.hdr {
            "gamescope --hdr-enabled -- "
        } else if self.gamescope {
            "gamescope -- "
        } else {
            ""
        }
    }
}

pub(crate) fn shell_single_quote(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('\'');
    for ch in raw.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

pub fn install_heroic_tool(
    dest_root: &Path,
    krait_run_bin: &Path,
    preset: &RunnerPreset,
) -> io::Result<PathBuf> {
    let tool_dir = dest_root.join("Proton-Krait");
    fs::create_dir_all(&tool_dir)?;

    let env_line = if preset.env_prefix().is_empty() {
        String::new()
    } else {
        format!("export {}\n", preset.env_prefix())
    };
    let bin_str = krait_run_bin.to_string_lossy();
    let is_appimage = krait_run_bin
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("appimage"));
    let subcmd = if is_appimage { " krait-run" } else { "" };
    let launcher = format!(
        "#!/usr/bin/env bash\n# SPDX-License-Identifier: GPL-3.0-only\nset -euo pipefail\n{}exec {}{}{} \"$@\"\n",
        env_line,
        preset.gamescope_prefix(),
        shell_single_quote(&bin_str),
        subcmd
    );
    let wrapper_path = tool_dir.join("krait-heroic");
    fs::write(&wrapper_path, launcher)?;
    let mut perms = fs::metadata(&wrapper_path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&wrapper_path, perms)?;

    let manifest_val = serde_json::json!({
        "name": "Proton-Krait",
        "type": "wine",
        "bin": wrapper_path.to_string_lossy(),
        "gamescope": preset.gamescope,
        "hdr": preset.hdr,
        "mangohud": preset.mangohud,
    });
    let mut manifest = serde_json::to_string_pretty(&manifest_val).map_err(io::Error::other)?;
    manifest.push('\n');
    fs::write(tool_dir.join("heroic_tool.json"), manifest)?;
    Ok(tool_dir)
}

pub fn install_lutris_runner(
    dest_root: &Path,
    krait_run_bin: &Path,
    preset: &RunnerPreset,
) -> io::Result<PathBuf> {
    let runner_dir = dest_root.join("krait");
    fs::create_dir_all(&runner_dir)?;
    let exe_yaml =
        serde_json::to_string(&krait_run_bin.to_string_lossy()).map_err(io::Error::other)?;
    let yml = format!(
        "runner: krait\nname: Proton-Krait (Scarlett / GDK)\nexecutable: {exe_yaml}\nargs:\n  gamescope: {}\n  hdr: {}\n  mangohud: {}\n",
        preset.gamescope,
        preset.hdr,
        preset.mangohud
    );
    fs::write(runner_dir.join("krait.yml"), yml)?;
    Ok(runner_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn generates_heroic_and_lutris_runner_manifests() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_runners_test_{stamp}"));
        let preset = RunnerPreset {
            gamescope: true,
            hdr: true,
            mangohud: true,
        };
        let heroic = install_heroic_tool(
            &root.join("heroic"),
            Path::new("/usr/local/bin/krait-run"),
            &preset,
        )
        .unwrap();
        let json = fs::read_to_string(heroic.join("heroic_tool.json")).unwrap();
        assert!(json.contains("Proton-Krait") && json.contains("\"hdr\": true"));
        let script = fs::read_to_string(heroic.join("krait-heroic")).unwrap();
        assert!(script.contains("MANGOHUD=1") && script.contains("gamescope --hdr-enabled"));

        let lutris = install_lutris_runner(
            &root.join("lutris"),
            Path::new("/usr/local/bin/krait-run"),
            &preset,
        )
        .unwrap();
        let yml = fs::read_to_string(lutris.join("krait.yml")).unwrap();
        assert!(yml.contains("runner: krait") && yml.contains("mangohud: true"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn escapes_shell_json_and_yaml_metacharacters() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_runners_esc_{stamp}"));
        let tricky_bin = Path::new("/opt/krait's $(id) `x` \"bin\"\nline/krait-run");
        let preset = RunnerPreset::default();

        let heroic = install_heroic_tool(&root.join("heroic"), tricky_bin, &preset).unwrap();
        let script = fs::read_to_string(heroic.join("krait-heroic")).unwrap();
        assert!(script.contains("exec '/opt/krait'\\''s $(id) `x` \"bin\"\nline/krait-run' \"$@\""));
        let manifest_raw = fs::read_to_string(heroic.join("heroic_tool.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap();
        assert_eq!(manifest["name"], "Proton-Krait");

        let lutris = install_lutris_runner(&root.join("lutris"), tricky_bin, &preset).unwrap();
        let yml = fs::read_to_string(lutris.join("krait.yml")).unwrap();
        assert!(yml.contains("executable: \"/opt/krait's $(id) `x` \\\"bin\\\"\\nline/krait-run\""));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn heroic_wrapper_dispatches_krait_run_for_appimage() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_runners_appimage_{stamp}"));
        let appimage = Path::new("/opt/Krait-0.1.0-x86_64.AppImage");
        let preset = RunnerPreset::default();

        let heroic = install_heroic_tool(&root.join("heroic"), appimage, &preset).unwrap();
        let script = fs::read_to_string(heroic.join("krait-heroic")).unwrap();
        assert!(script.contains("exec '/opt/Krait-0.1.0-x86_64.AppImage' krait-run \"$@\""));
        let _ = fs::remove_dir_all(&root);
    }
}
