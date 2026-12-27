// SPDX-License-Identifier: GPL-3.0-only

use krait_inspect::manifest::parse_microsoft_game_config;
use krait_run::config::{
    default_data_dir, select_executable, HardwareProfile, RuntimeBackend, TargetFamily,
};
use krait_run::msixvc::{detect_xodus_binary, ensure_default_profile, inspect_package_file};
use krait_run::overlay::{cleanup_fuse_mount, prepare_prefix, OverlayMode};
use krait_run::runners::{install_heroic_tool, install_lutris_runner, RunnerPreset};
use krait_run::steam::install_steam_compat_tool_with_preset;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn usage() -> &'static str {
    "Usage:\n  krait-run <game-dir-or-exe> [--target=scarlett|pc|xboxone] [--profile=series-x|series-s] [--runtime=native|wine] [--host-bin <path>] [--data-dir <path>] [--overlay=auto|fuse|symlink|none] [--offline]\n  krait-run bake <game-dir> [--data-dir <path>] [--bake-bin <path>] [--backend=hlsl|spirv] [--threads <N>]\n  krait-run inspect-pkg <xvd-or-msixvc>\n  krait-run install-steam-tool [--dest <dir>] [--gamescope] [--hdr] [--mangohud]\n  krait-run install-heroic-tool [--dest <dir>] [--gamescope] [--hdr] [--mangohud]\n  krait-run install-lutris-runner [--dest <dir>] [--gamescope] [--hdr] [--mangohud]"
}

fn find_bake_bin(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
        return None;
    }
    if let Ok(env_bin) = env::var("KRAIT_BAKE_BIN") {
        let p = PathBuf::from(env_bin);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(self_exe) = env::current_exe() {
        if let Some(dir) = self_exe.parent() {
            let sibling = dir.join("krait-shader-bake");
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    let build_candidate = PathBuf::from("build/shaders/rdna2-spirv/krait-shader-bake");
    if build_candidate.is_file() {
        return Some(build_candidate);
    }
    None
}

fn handle_bake(args: &[String]) -> Result<i32, String> {
    let mut game_dir: Option<PathBuf> = None;
    let mut data_dir = default_data_dir();
    let mut bake_bin: Option<PathBuf> = None;
    let mut backend = "hlsl".to_owned();
    let mut threads: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--data-dir" {
            i += 1;
            data_dir = PathBuf::from(args.get(i).ok_or("--data-dir requires a path")?);
        } else if let Some(v) = a.strip_prefix("--data-dir=") {
            data_dir = PathBuf::from(v);
        } else if a == "--bake-bin" {
            i += 1;
            bake_bin = Some(PathBuf::from(
                args.get(i).ok_or("--bake-bin requires a path")?,
            ));
        } else if let Some(v) = a.strip_prefix("--bake-bin=") {
            bake_bin = Some(PathBuf::from(v));
        } else if let Some(v) = a.strip_prefix("--backend=") {
            if v != "hlsl" && v != "spirv" {
                return Err(format!(
                    "invalid bake backend: {v} (expected hlsl or spirv)"
                ));
            }
            backend = v.to_owned();
        } else if a == "--threads" {
            i += 1;
            threads = Some(args.get(i).ok_or("--threads requires a count")?.clone());
        } else if let Some(v) = a.strip_prefix("--threads=") {
            threads = Some(v.to_owned());
        } else if a.starts_with('-') {
            return Err(format!("unknown flag for bake: {a}"));
        } else if game_dir.is_none() {
            game_dir = Some(PathBuf::from(a));
        } else {
            return Err(format!("unexpected extra argument for bake: {a}"));
        }
        i += 1;
    }

    let gdir = game_dir.ok_or("bake requires a game directory path")?;
    if !gdir.is_dir() {
        return Err(format!(
            "bake game directory does not exist: {}",
            gdir.display()
        ));
    }
    let tid = if gdir.join("MicrosoftGame.config").is_file() {
        let xml = fs::read_to_string(gdir.join("MicrosoftGame.config")).unwrap_or_default();
        parse_microsoft_game_config(&xml)
            .title_id
            .unwrap_or_else(|| "00000000".to_owned())
    } else {
        "00000000".to_owned()
    };

    let cache_dir = data_dir.join("shaders").join(&tid);
    fs::create_dir_all(&cache_dir)
        .map_err(|e| format!("failed to create shader cache dir: {e}"))?;
    let cache_file = cache_dir.join("cache_v1.bin");

    let baker = find_bake_bin(bake_bin.as_deref())
        .ok_or("krait-shader-bake binary not found (pass --bake-bin or set KRAIT_BAKE_BIN)")?;
    let mut cmd = Command::new(baker);
    cmd.arg(&gdir)
        .arg("--cache")
        .arg(&cache_file)
        .arg(format!("--backend={backend}"));
    if let Some(t) = threads {
        cmd.arg("--threads").arg(t);
    }
    let status = cmd
        .status()
        .map_err(|e| format!("failed to run krait-shader-bake: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

fn find_host_bin(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
        return None;
    }
    if let Ok(env_bin) = env::var("KRAIT_HOST_BIN") {
        let p = PathBuf::from(env_bin);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(self_exe) = env::current_exe() {
        if let Some(dir) = self_exe.parent() {
            let sibling = dir.join("krait-host");
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    let build_candidate = PathBuf::from("build/runtime/pe_loader/krait-host");
    if build_candidate.is_file() {
        return Some(build_candidate);
    }
    None
}

fn parse_runner_args(
    args: &[String],
    cmd: &str,
) -> Result<(Option<PathBuf>, RunnerPreset), String> {
    let mut dest: Option<PathBuf> = None;
    let mut preset = RunnerPreset::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dest" => {
                i += 1;
                dest = args.get(i).map(PathBuf::from);
            }
            other if other.starts_with("--dest=") => {
                dest = Some(PathBuf::from(&other["--dest=".len()..]));
            }
            "--gamescope" => preset.gamescope = true,
            "--hdr" => preset.hdr = true,
            "--mangohud" => preset.mangohud = true,
            other => return Err(format!("unknown argument for {cmd}: {other}")),
        }
        i += 1;
    }
    Ok((dest, preset))
}

fn handle_install_steam(args: &[String]) -> Result<(), String> {
    let (dest, preset) = parse_runner_args(args, "install-steam-tool")?;
    let dest_root = dest.unwrap_or_else(|| {
        env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(".local/share/Steam/compatibilitytools.d")
    });
    let self_exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("krait-run"));
    let installed = install_steam_compat_tool_with_preset(
        &dest_root,
        &self_exe,
        preset.gamescope,
        preset.hdr,
        preset.mangohud,
    )
    .map_err(|e| format!("failed to install Steam compatibility tool: {e}"))?;
    println!("Installed Proton-Krait to {}", installed.display());
    Ok(())
}

fn handle_install_heroic(args: &[String]) -> Result<(), String> {
    let (dest, preset) = parse_runner_args(args, "install-heroic-tool")?;
    let dest_root = dest.unwrap_or_else(|| {
        env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(".config/heroic/tools/proton")
    });
    let self_exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("krait-run"));
    let installed = install_heroic_tool(&dest_root, &self_exe, &preset)
        .map_err(|e| format!("failed to install Heroic runner: {e}"))?;
    println!(
        "Installed Heroic Proton-Krait tool to {}",
        installed.display()
    );
    Ok(())
}

fn handle_install_lutris(args: &[String]) -> Result<(), String> {
    let (dest, preset) = parse_runner_args(args, "install-lutris-runner")?;
    let dest_root = dest.unwrap_or_else(|| {
        env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(".local/share/lutris/runners")
    });
    let self_exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("krait-run"));
    let installed = install_lutris_runner(&dest_root, &self_exe, &preset)
        .map_err(|e| format!("failed to install Lutris runner: {e}"))?;
    println!("Installed Lutris Krait runner to {}", installed.display());
    Ok(())
}

fn run() -> Result<i32, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{}", usage());
        return Ok(0);
    }

    if args[0] == "install-steam-tool" {
        handle_install_steam(&args[1..])?;
        return Ok(0);
    }

    if args[0] == "install-heroic-tool" {
        handle_install_heroic(&args[1..])?;
        return Ok(0);
    }

    if args[0] == "install-lutris-runner" {
        handle_install_lutris(&args[1..])?;
        return Ok(0);
    }

    if args[0] == "bake" {
        return handle_bake(&args[1..]);
    }

    if args[0] == "inspect-pkg" {
        let pkg = args
            .get(1)
            .ok_or("inspect-pkg requires a package file path")?;
        let info = inspect_package_file(Path::new(pkg))?;
        println!("Magic:          {}", info.magic);
        println!("Format Version: {}", info.format_version);
        println!("Volume Flags:   0x{:08x}", info.volume_flags);
        println!("Content ID:     {}", info.content_id_hex);
        println!("Volume Size:    {} bytes", info.volume_size);
        println!("Xodus On PATH:  {}", detect_xodus_binary());
        return Ok(0);
    }

    let mut input: Option<PathBuf> = None;
    let mut target_family: Option<TargetFamily> = None;
    let mut profile = HardwareProfile::SeriesX;
    let mut runtime = RuntimeBackend::Native;
    let mut host_bin: Option<PathBuf> = None;
    let mut data_dir = default_data_dir();
    let mut overlay_mode = OverlayMode::Auto;
    let mut offline = true;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if let Some(val) = arg.strip_prefix("--target=") {
            target_family =
                Some(TargetFamily::parse(val).ok_or_else(|| format!("invalid target: {val}"))?);
        } else if let Some(val) = arg.strip_prefix("--profile=") {
            profile =
                HardwareProfile::parse(val).ok_or_else(|| format!("invalid profile: {val}"))?;
        } else if let Some(val) = arg.strip_prefix("--runtime=") {
            runtime =
                RuntimeBackend::parse(val).ok_or_else(|| format!("invalid runtime: {val}"))?;
        } else if let Some(val) = arg.strip_prefix("--overlay=") {
            overlay_mode =
                OverlayMode::parse(val).ok_or_else(|| format!("invalid overlay mode: {val}"))?;
        } else if arg == "--host-bin" {
            i += 1;
            host_bin = Some(PathBuf::from(
                args.get(i).ok_or("--host-bin requires a path")?,
            ));
        } else if let Some(val) = arg.strip_prefix("--host-bin=") {
            host_bin = Some(PathBuf::from(val));
        } else if arg == "--data-dir" {
            i += 1;
            data_dir = PathBuf::from(args.get(i).ok_or("--data-dir requires a path")?);
        } else if let Some(val) = arg.strip_prefix("--data-dir=") {
            data_dir = PathBuf::from(val);
        } else if arg == "--offline" {
            offline = true;
        } else if arg == "--online" {
            offline = false;
        } else if arg.starts_with('-') {
            return Err(format!("unknown flag: {arg}\n{}", usage()));
        } else if input.is_none() {
            input = Some(PathBuf::from(arg));
        } else {
            return Err(format!("unexpected extra argument: {arg}\n{}", usage()));
        }
        i += 1;
    }

    let input_path = input.ok_or_else(|| usage().to_owned())?;
    let (source_dir, exe_name, title_id) = if input_path.is_dir() {
        let manifest_path = input_path.join("MicrosoftGame.config");
        if !manifest_path.is_file() {
            return Err(format!(
                "MicrosoftGame.config not found in {}",
                input_path.display()
            ));
        }
        let xml = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("failed to read {}: {e}", manifest_path.display()))?;
        let manifest = parse_microsoft_game_config(&xml);
        let selected = select_executable(&manifest, target_family)
            .ok_or("no executable declared in MicrosoftGame.config")?;
        let exe_name = selected.name.clone();
        let tid = manifest.title_id.unwrap_or_else(|| "00000000".to_owned());
        (input_path, exe_name, tid)
    } else if input_path.is_file() {
        let parent = input_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let name = input_path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .ok_or("invalid executable path")?;
        let tid = if parent.join("MicrosoftGame.config").is_file() {
            let xml = fs::read_to_string(parent.join("MicrosoftGame.config")).unwrap_or_default();
            parse_microsoft_game_config(&xml)
                .title_id
                .unwrap_or_else(|| "00000000".to_owned())
        } else {
            "00000000".to_owned()
        };
        (parent, name, tid)
    } else {
        return Err(format!(
            "input path does not exist: {}",
            input_path.display()
        ));
    };

    let layout = prepare_prefix(&data_dir, &title_id, &source_dir, overlay_mode)
        .map_err(|e| format!("failed to prepare prefix: {e}"))?;
    let profile_dir = ensure_default_profile(&data_dir)
        .map_err(|e| format!("failed to initialize profile directory: {e}"))?;
    let exe_path = layout.game_drive_dir.join(&exe_name);
    if !exe_path.exists() {
        cleanup_fuse_mount(&layout);
        return Err(format!(
            "selected executable not found: {}",
            exe_path.display()
        ));
    }

    let import_report = layout.log_dir.join("unimplemented_imports.json");
    let status = match runtime {
        RuntimeBackend::Native => {
            let host = find_host_bin(host_bin.as_deref()).ok_or_else(|| {
                cleanup_fuse_mount(&layout);
                "krait-host binary not found (pass --host-bin or set KRAIT_HOST_BIN)".to_owned()
            })?;
            Command::new(host)
                .arg(&exe_path)
                .env("KRAIT_PROFILE", profile.as_env())
                .env("KRAIT_GAME_DIR", &layout.game_drive_dir)
                .env("KRAIT_SAVE_DIR", &layout.save_dir)
                .env("KRAIT_PROFILE_DIR", &profile_dir)
                .env("KRAIT_TEMP_DIR", &layout.temp_dir)
                .env("KRAIT_SHADER_CACHE_DIR", &layout.shader_dir)
                .env("KRAIT_IMPORT_REPORT", &import_report)
                .env("KRAIT_OFFLINE", if offline { "1" } else { "0" })
                .status()
                .map_err(|e| {
                    cleanup_fuse_mount(&layout);
                    format!("failed to spawn krait-host: {e}")
                })?
        }
        RuntimeBackend::Wine => Command::new("wine")
            .arg(&exe_path)
            .env("WINEPREFIX", &layout.prefix_dir)
            .env("KRAIT_PROFILE", profile.as_env())
            .env("KRAIT_GAME_DIR", &layout.game_drive_dir)
            .env("KRAIT_SAVE_DIR", &layout.save_dir)
            .env("KRAIT_TEMP_DIR", &layout.temp_dir)
            .env("KRAIT_OFFLINE", if offline { "1" } else { "0" })
            .status()
            .map_err(|e| {
                cleanup_fuse_mount(&layout);
                format!("failed to spawn wine: {e}")
            })?,
    };

    cleanup_fuse_mount(&layout);
    Ok(status.code().unwrap_or(1))
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code as u8),
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}
