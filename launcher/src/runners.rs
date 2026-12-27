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
    let launcher = format!(
        "#!/usr/bin/env bash\n# SPDX-License-Identifier: GPL-3.0-only\nset -euo pipefail\n{}exec {}\"{}\" \"$@\"\n",
        env_line,
        preset.gamescope_prefix(),
        krait_run_bin.display()
    );
    let wrapper_path = tool_dir.join("krait-heroic");
    fs::write(&wrapper_path, launcher)?;
    let mut perms = fs::metadata(&wrapper_path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&wrapper_path, perms)?;

    let manifest = format!(
        "{{\n  \"name\": \"Proton-Krait\",\n  \"type\": \"wine\",\n  \"bin\": \"{}\",\n  \"gamescope\": {},\n  \"hdr\": {},\n  \"mangohud\": {}\n}}\n",
        wrapper_path.display(),
        preset.gamescope,
        preset.hdr,
        preset.mangohud
    );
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
    let yml = format!(
        "runner: krait\nname: Proton-Krait (Scarlett / GDK)\nexecutable: \"{}\"\nargs:\n  gamescope: {}\n  hdr: {}\n  mangohud: {}\n",
        krait_run_bin.display(),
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
}
