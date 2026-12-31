// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub fn install_steam_compat_tool(dest_root: &Path, krait_run_bin: &Path) -> io::Result<PathBuf> {
    install_steam_compat_tool_with_preset(dest_root, krait_run_bin, false, false, false)
}

pub fn install_steam_compat_tool_with_preset(
    dest_root: &Path,
    krait_run_bin: &Path,
    gamescope: bool,
    hdr: bool,
    mangohud: bool,
) -> io::Result<PathBuf> {
    let tool_dir = dest_root.join("Proton-Krait");
    fs::create_dir_all(&tool_dir)?;

    let compat_vdf = r#""compatibilitytools"
{
  "compat_tools"
  {
    "Proton-Krait"
    {
      "install_path" "."
      "display_name" "Proton-Krait (Scarlett / GDK)"
      "from_oslist"  "windows"
      "to_oslist"    "linux"
    }
  }
}
"#;
    let manifest_vdf = r#""manifest"
{
  "version" "2"
  "commandline" "/proton-krait %verb%"
}
"#;
    let mut env_exports = String::new();
    if mangohud {
        env_exports.push_str("export MANGOHUD=1\n");
    }
    if hdr {
        env_exports.push_str("export ENABLE_HDR_WSI=1\n");
    }
    let gs_prefix = if gamescope && hdr {
        "gamescope --hdr-enabled -- "
    } else if gamescope {
        "gamescope -- "
    } else {
        ""
    };
    let bin_str = krait_run_bin.to_string_lossy();
    let wrapper = format!(
        "#!/usr/bin/env bash\n# SPDX-License-Identifier: GPL-3.0-only\nset -euo pipefail\n{}exec {}{} --steam-compat \"$@\"\n",
        env_exports,
        gs_prefix,
        crate::runners::shell_single_quote(&bin_str)
    );

    fs::write(tool_dir.join("compatibilitytool.vdf"), compat_vdf)?;
    fs::write(tool_dir.join("toolmanifest.vdf"), manifest_vdf)?;
    let wrapper_path = tool_dir.join("proton-krait");
    fs::write(&wrapper_path, wrapper)?;

    let mut perms = fs::metadata(&wrapper_path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&wrapper_path, perms)?;

    Ok(tool_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn generates_valid_steam_compat_bundle() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dest = std::env::temp_dir().join(format!("krait_steam_test_{stamp}"));
        let dir = install_steam_compat_tool(&dest, Path::new("/usr/local/bin/krait-run")).unwrap();
        let vdf = fs::read_to_string(dir.join("compatibilitytool.vdf")).unwrap();
        assert!(vdf.contains("Proton-Krait"));
        assert!(dir.join("toolmanifest.vdf").is_file());
        let mode = fs::metadata(dir.join("proton-krait"))
            .unwrap()
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0);
        let _ = fs::remove_dir_all(&dest);
    }

    #[test]
    fn steam_wrapper_single_quotes_special_paths() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dest = std::env::temp_dir().join(format!("krait_steam_quote_{stamp}"));
        let tricky = Path::new("/opt/krait's $(id) `x`/krait-run");
        let dir = install_steam_compat_tool(&dest, tricky).unwrap();
        let wrapper = fs::read_to_string(dir.join("proton-krait")).unwrap();
        assert!(
            wrapper.contains("exec '/opt/krait'\\''s $(id) `x`/krait-run' --steam-compat \"$@\"")
        );
        let _ = fs::remove_dir_all(&dest);
    }
}
