// SPDX-License-Identifier: GPL-3.0-only

use krait_cloud::achievements::{
    sync_achievements_with_backend, AchievementStore, XboxAchievementsClient,
};
use krait_cloud::notify::NotificationConfig;
use krait_cloud::sync::{sync_saves, ConflictPolicy, RemoteSpec, SyncDirection};
use krait_inspect::manifest::{find_game_manifest, parse_game_manifest};
use krait_run::auth_broker::AuthBrokerHandle;
use krait_run::cloud_sync::{
    auth_from_session, build_backend_with_options, handle_achievements_command,
    handle_checkpoint_command, handle_social_command, handle_sync_command,
    resolve_connected_storage_auth, sanitize_title_id, SessionMonitor, TitleSyncContext,
};
use krait_run::config::{
    default_data_dir, select_executable, select_executable_for_runtime, HardwareProfile,
    RuntimeBackend, TargetFamily,
};
use krait_run::msixvc::{
    detect_xodus_binary, ensure_default_profile, ensure_outside_repo, find_xodus_binary,
    inspect_package_file, load_xodus_session, refresh_xodus_xsts_session,
    resolve_online_session_for_title, run_xodus_auth, run_xodus_passthrough, unpack_package,
    xodus_submodule_present,
};
use krait_run::overlay::{
    cleanup_fuse_mount, cleanup_temp_dir, prepare_prefix_with_layers, OverlayMode,
};
use krait_run::proton::{
    apply_nvapi_env, apply_shader_cache_env, asf_decodebin_routing_enabled,
    collect_bundled_dll_names_recursive, find_gst_plugins_dir, find_pe_shims_dir, find_proton_dir,
    find_steam_client_dir, find_xodus_service_binary, invalidate_stale_gst_registry,
    merge_colon_path, merge_winedlloverrides, patch_proton_mf_bytestream_handlers_with,
    proton_gaming_registry_needs_seed, proton_mf_bytestream_needs_patch_with,
    proton_uses_mediaconv, remove_skipped_shims, seed_proton_gaming_registry,
    stage_pe_shims_with_skip, stage_proton_ca_bundle, wait_proton_wineserver, wait_wine_wineserver,
};
use krait_run::runners::{install_heroic_tool, install_lutris_runner, RunnerPreset};
use krait_run::steam::install_steam_compat_tool_with_preset;
use krait_run::xodus_bridge::{
    close_unmatched_wine_dll_fds, decode_bridge_argv, exec_via_xodus_bridge,
    is_encrypted_xodus_exe, parse_wine_dll_file_map, EphemeralRamOverlay, BRIDGE_ACTIVE_ENV,
    BRIDGE_ARGV_ENV,
};
use krait_run::xvc::{
    format_msixvc2_report, format_xvc_report, inspect_package_auto, PackageInspection,
};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, ExitStatus};
use std::sync::atomic::{AtomicI32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static SIGNAL_RECEIVED: AtomicI32 = AtomicI32::new(0);

extern "C" fn handle_termination_signal(sig: libc::c_int) {
    SIGNAL_RECEIVED.store(sig, Ordering::Release);
}

fn install_signal_handlers() {
    SIGNAL_RECEIVED.store(0, Ordering::Release);
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = handle_termination_signal as *const () as usize;
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_flags = 0;
        libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
        libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
    }
}

fn scrub_sensitive_child_env(cmd: &mut Command) {
    cmd.env_remove("KRAIT_CLOUD_PASS")
        .env_remove("KRAIT_CLOUD_TOKEN")
        .env_remove("KRAIT_CLOUD_USER")
        .env_remove("WINE_DLL_FILE_MAP")
        .env_remove("KRAIT_LAUNCH_READY_FILE")
        .env_remove(BRIDGE_ACTIVE_ENV)
        .env_remove(BRIDGE_ARGV_ENV);
}

fn terminate_child_gracefully(child: &mut Child, timeout: Duration) {
    let pid = child.id() as i32;
    if pid > 1 {
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => thread::sleep(Duration::from_millis(25)),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn wait_child_with_signals(
    child: &mut Child,
    mut on_signal: impl FnMut(),
) -> io::Result<ExitStatus> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if SIGNAL_RECEIVED.load(Ordering::Acquire) != 0 {
            on_signal();
            terminate_child_gracefully(child, Duration::from_secs(3));
            return child.wait();
        }
        thread::sleep(Duration::from_millis(25));
    }
}

struct ChildKillGuard(Option<Child>);

impl ChildKillGuard {
    fn terminate(&mut self) {
        if let Some(mut child) = self.0.take() {
            terminate_child_gracefully(&mut child, Duration::from_secs(2));
        }
    }
}

impl Drop for ChildKillGuard {
    fn drop(&mut self) {
        self.terminate();
    }
}

fn usage() -> &'static str {
    "Usage:\n  krait-run <game-dir-or-exe> [--target=scarlett|pc|xboxone] [--profile=series-x|series-s] [--runtime=native|wine|proton] [--market <M>] [--host-bin <path>] [--proton-dir <path>] [--proton-log] [--nvapi] [--pe-shims-dir <path>] [--extra-pe-shims-dir <path>] [--no-pe-shims] [--override-bundled] [--gst-plugins-dir <path>] [--no-media-codec] [--start-xodus-service] [--cloud-sync] [--allow-cloud-write] [--cloud-remote <spec>] [--sync-conflict=newest|local|remote|both] [--scid <uuid>] [--no-notifications] [--data-dir <path>] [--overlay=auto|fuse|kernel|symlink|none] [--unsafe-rw-game-dir] [--clean-temp] [--steam-compat] [--offline|--online]\n  krait-run audit <game-dir> [--market <M>] [--json]\n  krait-run sync <game-dir-or-title-id> [--pull|--push|--status] [--allow-cloud-write] [--remote <spec>] [--scid <uuid>] [--conflict=newest|local|remote|both] [--data-dir <path>] [--json]\n  krait-run achievements <game-dir-or-title-id> [--list] [--unlocked] [--sync] [--remote <spec>] [--unlock <id> [--name <n>] [--description <d>] [--gamerscore <g>]] [--progress <id> <pct>] [--reset] [--scid <uuid>] [--data-dir <path>] [--no-notifications] [--json]\n  krait-run social [--friends] [--presence] [--xuid <xuid>] [--data-dir <path>] [--json]\n  krait-run checkpoint <game-dir-or-title-id> [--save|--restore|--list] [--name <label>] [--data-dir <path>] [--json]\n  krait-run wgs-import <wgs-dir> <game-dir-or-title-id> [--data-dir <path>] [--json]\n  krait-run wgs-export <game-dir-or-title-id> <wgs-dir> [--scid <uuid>] [--data-dir <path>] [--json]\n  krait-run bake <game-dir> [--data-dir <path>] [--bake-bin <path>] [--backend=hlsl|spirv] [--threads <N>]\n  krait-run inspect-pkg <xvd-or-xvc-or-msixvc>\n  krait-run unpack-pkg <xvd-or-xvc-or-msixvc> --out <dir> [--cik <file-or-dir>]\n  krait-run xodus-status [--data-dir <path>]\n  krait-run xodus-auth\n  krait-run xodus-token [--relying-party <url>] [--data-dir <path>]\n  krait-run xodus-logout [--device]\n  krait-run xodus-download <product> [--market <M>] [--dry-run]\n  krait-run xodus-streaming <source> <dest-dir> [--market <M>] [--parallel <N>]\n  krait-run xodus-extract <msixvc-path> <dest-dir> [--market <M>]\n  krait-run install-steam-tool [--dest <dir>] [--gamescope] [--hdr] [--mangohud]\n  krait-run install-heroic-tool [--dest <dir>] [--gamescope] [--hdr] [--mangohud]\n  krait-run install-lutris-runner [--dest <dir>] [--gamescope] [--hdr] [--mangohud]"
}

fn find_inspect_bin() -> Option<PathBuf> {
    if let Ok(env_bin) = env::var("KRAIT_INSPECT_BIN") {
        let p = PathBuf::from(env_bin);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(self_exe) = env::current_exe() {
        if let Some(dir) = self_exe.parent() {
            let sibling = dir.join("krait-inspect");
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    let dev_candidate = PathBuf::from("target/debug/krait-inspect");
    if dev_candidate.is_file() {
        return Some(dev_candidate);
    }
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let cand = dir.join("krait-inspect");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn validate_exe_rel_path(raw: &str) -> Result<String, String> {
    let normalized = raw.replace('\\', "/");
    if normalized.is_empty() || normalized.starts_with('/') || normalized.contains('\0') {
        return Err(format!("unsafe executable path in manifest: {raw}"));
    }
    for comp in Path::new(&normalized).components() {
        if matches!(
            comp,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        ) {
            return Err(format!("unsafe executable path in manifest: {raw}"));
        }
    }
    Ok(normalized)
}

struct FuseMountGuard {
    layout: krait_run::overlay::PrefixLayout,
    proton_dir: Option<PathBuf>,
    used_wine: bool,
    cleaned_up: bool,
}

impl FuseMountGuard {
    fn new(layout: krait_run::overlay::PrefixLayout) -> Self {
        Self {
            layout,
            proton_dir: None,
            used_wine: false,
            cleaned_up: false,
        }
    }

    fn cleanup(&mut self) {
        if self.cleaned_up {
            return;
        }
        self.cleaned_up = true;
        if self.layout.used_fuse {
            if let Some(ref pdir) = self.proton_dir {
                wait_proton_wineserver(pdir, &self.layout.prefix_dir);
            } else if self.used_wine {
                wait_wine_wineserver(&self.layout.prefix_dir);
            }
        }
        cleanup_fuse_mount(&self.layout);
    }
}

impl std::ops::Deref for FuseMountGuard {
    type Target = krait_run::overlay::PrefixLayout;

    fn deref(&self) -> &Self::Target {
        &self.layout
    }
}

impl Drop for FuseMountGuard {
    fn drop(&mut self) {
        self.cleanup();
    }
}

fn handle_audit(args: &[String], full_args: &[String]) -> Result<i32, String> {
    let mut game_dir: Option<PathBuf> = None;
    let mut market: Option<String> = None;
    let mut json = false;

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--market" {
            i += 1;
            market = Some(args.get(i).ok_or("--market requires a value")?.clone());
        } else if let Some(v) = a.strip_prefix("--market=") {
            market = Some(v.to_owned());
        } else if a == "--json" {
            json = true;
        } else if a.starts_with('-') {
            return Err(format!("unknown flag for audit: {a}"));
        } else if game_dir.is_none() {
            game_dir = Some(PathBuf::from(a));
        } else {
            return Err(format!("unexpected extra argument for audit: {a}"));
        }
        i += 1;
    }

    let gdir = game_dir.ok_or("audit requires a game directory path")?;
    if !gdir.is_dir() {
        return Err(format!(
            "audit game directory does not exist: {}",
            gdir.display()
        ));
    }

    let (title_id, exe_name) = if let Some((cfg_path, kind)) = find_game_manifest(&gdir) {
        let xml = fs::read_to_string(cfg_path).unwrap_or_default();
        let manifest = parse_game_manifest(kind, &xml);
        let tid = manifest
            .title_id
            .as_deref()
            .map(sanitize_title_id)
            .unwrap_or_else(|| "00000000".to_owned());
        let exe = select_executable(&manifest, None).map(|e| e.name.clone());
        (tid, exe)
    } else {
        ("00000000".to_owned(), None)
    };

    let needs_bridge = exe_name
        .as_deref()
        .is_some_and(|name| is_encrypted_xodus_exe(&gdir, &gdir.join(name)));
    let _ram_overlay = if needs_bridge {
        let Ok(raw_map) = env::var("WINE_DLL_FILE_MAP") else {
            return exec_via_xodus_bridge(&gdir, market.as_deref(), full_args);
        };
        let mapped = parse_wine_dll_file_map(&raw_map, &gdir);
        close_unmatched_wine_dll_fds(&raw_map, &mapped);
        if mapped.is_empty() {
            return Err(
                "xodus-cli bridge provided no matching WINE_DLL_FILE_MAP entries".to_owned(),
            );
        }
        Some(
            EphemeralRamOverlay::create(&gdir, &title_id, mapped)
                .map_err(|e| format!("failed to create ephemeral RAM overlay: {e}"))?,
        )
    } else {
        None
    };

    let effective_dir = _ram_overlay.as_ref().map_or(gdir.as_path(), |o| o.path());
    let inspect_bin = find_inspect_bin()
        .ok_or("krait-inspect binary not found (build workspace or set KRAIT_INSPECT_BIN)")?;
    let mut cmd = Command::new(inspect_bin);
    cmd.arg(effective_dir).arg("--audit");
    scrub_sensitive_child_env(&mut cmd);
    if json {
        cmd.arg("--json");
    }
    let status = cmd
        .status()
        .map_err(|e| format!("failed to run krait-inspect: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

fn signal_launch_ready() {
    if let Ok(raw) = env::var("KRAIT_LAUNCH_READY_FILE") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let _ = fs::write(trimmed, b"ready\n");
        }
    }
}

fn is_steam_verb(arg: &str) -> bool {
    matches!(
        arg,
        "run" | "waitforexitandrun" | "getcompatpath" | "getnativepath" | "runinprefix"
    )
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
    for rel in [
        "target/debug/krait-shader-bake",
        "target/release/krait-shader-bake",
    ] {
        let candidate = PathBuf::from(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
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
    let tid = if let Some((cfg_path, kind)) = find_game_manifest(&gdir) {
        let xml = fs::read_to_string(cfg_path).unwrap_or_default();
        parse_game_manifest(kind, &xml)
            .title_id
            .map(|t| sanitize_title_id(&t))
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
    scrub_sensitive_child_env(&mut cmd);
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
    for rel in ["target/debug/krait-host", "target/release/krait-host"] {
        let candidate = PathBuf::from(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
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

fn resolve_persistent_self_exe() -> PathBuf {
    if let Some(appimage) = env::var_os("APPIMAGE") {
        if !appimage.is_empty() {
            return PathBuf::from(appimage);
        }
    }
    env::current_exe().unwrap_or_else(|_| PathBuf::from("krait-run"))
}

fn handle_install_steam(args: &[String]) -> Result<(), String> {
    let (dest, preset) = parse_runner_args(args, "install-steam-tool")?;
    let dest_root = dest.unwrap_or_else(|| {
        env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(".local/share/Steam/compatibilitytools.d")
    });
    let self_exe = resolve_persistent_self_exe();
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
    let self_exe = resolve_persistent_self_exe();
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
    let self_exe = resolve_persistent_self_exe();
    let installed = install_lutris_runner(&dest_root, &self_exe, &preset)
        .map_err(|e| format!("failed to install Lutris runner: {e}"))?;
    println!("Installed Lutris Krait runner to {}", installed.display());
    Ok(())
}

fn second_positional_arg(args: &[String]) -> Option<&str> {
    let mut positionals = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "-m" || a == "--market" || a == "-p" || a == "--parallel" {
            i += 2;
            continue;
        }
        if a.starts_with('-') {
            i += 1;
            continue;
        }
        positionals.push(a);
        i += 1;
    }
    positionals.get(1).copied()
}

fn run() -> Result<i32, String> {
    let args: Vec<String> = if env::var(BRIDGE_ACTIVE_ENV).ok().as_deref() == Some("1")
        && env::var("WINE_DLL_FILE_MAP").is_ok()
    {
        let raw = env::var(BRIDGE_ARGV_ENV)
            .map_err(|_| "bridge active without KRAIT_XODUS_BRIDGE_ARGV".to_owned())?;
        decode_bridge_argv(&raw)?
    } else {
        env::args().skip(1).collect()
    };
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{}", usage());
        return Ok(0);
    }

    if args[0] == "audit" {
        return handle_audit(&args[1..], &args);
    }

    if args[0] == "sync" {
        return handle_sync_command(&args[1..]);
    }

    if args[0] == "achievements" {
        return handle_achievements_command(&args[1..]);
    }

    if args[0] == "social" {
        return handle_social_command(&args[1..]);
    }
    if args[0] == "wgs-import" || args[0] == "wgs-export" {
        let is_import = args[0] == "wgs-import";
        let mut positional: Vec<String> = Vec::new();
        let mut data_dir = default_data_dir();
        let mut scid_override: Option<String> = None;
        let mut json_out = false;
        let mut j = 1;
        while j < args.len() {
            match args[j].as_str() {
                "--data-dir" => {
                    j += 1;
                    data_dir = PathBuf::from(args.get(j).ok_or("--data-dir requires a path")?);
                }
                "--scid" => {
                    j += 1;
                    scid_override = Some(args.get(j).ok_or("--scid requires a UUID")?.clone());
                }
                "--json" => json_out = true,
                flag if flag.starts_with("--") => {
                    return Err(format!("unknown flag for {}: {flag}", args[0]));
                }
                val => positional.push(val.to_owned()),
            }
            j += 1;
        }
        if positional.len() != 2 {
            return Err(format!(
                "{} requires 2 positional arguments\n{}",
                args[0],
                usage()
            ));
        }
        let (wgs_dir, target) = if is_import {
            (PathBuf::from(&positional[0]), positional[1].as_str())
        } else {
            (PathBuf::from(&positional[1]), positional[0].as_str())
        };
        let sync_ctx = TitleSyncContext::from_target(target, &data_dir, scid_override.as_deref())?;
        let report = if is_import {
            krait_cloud::import_wgs_to_krait_saves(&wgs_dir, &sync_ctx.save_dir)
                .map_err(|e| format!("wgs-import failed: {e}"))?
        } else {
            krait_cloud::export_krait_saves_to_wgs(&sync_ctx.save_dir, &wgs_dir, &sync_ctx.scid)
                .map_err(|e| format!("wgs-export failed: {e}"))?
        };
        if json_out {
            println!(
                "{{\"containers\":{},\"blobs\":{},\"bytes\":{}}}",
                report.containers, report.blobs, report.bytes
            );
        } else {
            println!(
                "{}: {} container(s), {} blob(s), {} byte(s)",
                args[0], report.containers, report.blobs, report.bytes
            );
        }
        return Ok(0);
    }

    if args[0] == "checkpoint" {
        return handle_checkpoint_command(&args[1..]);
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
        let pkg_path = Path::new(pkg);
        match inspect_package_auto(pkg_path) {
            Ok(PackageInspection::XvdV1(report)) => {
                print!("{}", format_xvc_report(&report));
                println!("Xodus On PATH:  {}", detect_xodus_binary());
            }
            Ok(PackageInspection::Msixvc2(info)) => {
                print!("{}", format_msixvc2_report(&info));
                println!("Xodus On PATH:  {}", detect_xodus_binary());
            }
            Err(_) => {
                let info = inspect_package_file(pkg_path)?;
                println!("Magic:          {}", info.magic);
                println!("Format Version: {}", info.format_version);
                println!("Volume Flags:   0x{:08x}", info.volume_flags);
                println!("Content ID:     {}", info.content_id_hex);
                println!("Volume Size:    {} bytes", info.volume_size);
                println!("Xodus On PATH:  {}", detect_xodus_binary());
            }
        }
        return Ok(0);
    }

    if args[0] == "unpack-pkg" {
        let pkg = args
            .get(1)
            .ok_or("unpack-pkg requires a package file path")?;
        let mut out_dir: Option<PathBuf> = None;
        let mut cik_path: Option<PathBuf> = None;
        let mut j = 2;
        while j < args.len() {
            if args[j] == "--out" {
                j += 1;
                out_dir = Some(PathBuf::from(
                    args.get(j).ok_or("--out requires a directory path")?,
                ));
            } else if let Some(v) = args[j].strip_prefix("--out=") {
                out_dir = Some(PathBuf::from(v));
            } else if args[j] == "--cik" {
                j += 1;
                cik_path = Some(PathBuf::from(
                    args.get(j)
                        .ok_or("--cik requires a file or directory path")?,
                ));
            } else if let Some(v) = args[j].strip_prefix("--cik=") {
                cik_path = Some(PathBuf::from(v));
            } else {
                return Err(format!("unknown argument for unpack-pkg: {}", args[j]));
            }
            j += 1;
        }
        let dst = out_dir.ok_or("unpack-pkg requires --out <dir>")?;
        ensure_outside_repo(&dst)?;
        if let Ok(PackageInspection::Msixvc2(info)) = inspect_package_auto(Path::new(pkg)) {
            return Err(format!(
                "MSIXVC2 container detected (magic={}, version={}, segments={}); direct XVD v1 unpack is unsupported",
                info.magic, info.version, info.segment_count
            ));
        }
        let count = unpack_package(Path::new(pkg), &dst, cik_path.as_deref())?;
        println!("Extracted {count} file(s) to {}", dst.display());
        return Ok(0);
    }

    if args[0] == "xodus-status" {
        let mut data_dir = default_data_dir();
        if let Some(pos) = args.iter().position(|a| a == "--data-dir") {
            if let Some(p) = args.get(pos + 1) {
                data_dir = PathBuf::from(p);
            }
        }
        match find_xodus_binary() {
            Some(path) => println!("Xodus Binary:    {}", path.display()),
            None => println!("Xodus Binary:    not found"),
        }
        println!(
            "Xodus Submodule: {}",
            if xodus_submodule_present() {
                "present (third_party/xodus)"
            } else {
                "not initialized"
            }
        );
        match load_xodus_session(&data_dir) {
            Some(s) => println!(
                "Session:         present (gamertag={}, xuid={})",
                s.gamertag, s.xuid
            ),
            None => println!("Session:         none"),
        }
        return Ok(0);
    }

    if args[0] == "xodus-auth" || args[0] == "xodus-login" {
        let mut data_dir = default_data_dir();
        if let Some(pos) = args.iter().position(|a| a == "--data-dir") {
            if let Some(p) = args.get(pos + 1) {
                data_dir = PathBuf::from(p);
            }
        }
        let msg = run_xodus_auth(&data_dir)?;
        println!("{msg}");
        return Ok(0);
    }

    if args[0] == "xodus-token" {
        let mut data_dir = default_data_dir();
        let mut relying_party = "http://xboxlive.com".to_owned();
        let mut j = 1;
        while j < args.len() {
            match args[j].as_str() {
                "--relying-party" => {
                    j += 1;
                    relying_party = args.get(j).ok_or("--relying-party requires a URL")?.clone();
                }
                "--data-dir" => {
                    j += 1;
                    data_dir = PathBuf::from(args.get(j).ok_or("--data-dir requires a path")?);
                }
                other if other.starts_with("--relying-party=") => {
                    relying_party = other["--relying-party=".len()..].to_owned();
                }
                other if other.starts_with("--data-dir=") => {
                    data_dir = PathBuf::from(&other["--data-dir=".len()..]);
                }
                other => return Err(format!("unknown argument for xodus-token: {other}")),
            }
            j += 1;
        }
        let session = refresh_xodus_xsts_session(&data_dir, &relying_party)?;
        println!(
            "Refreshed XSTS session (gamertag={}, xuid={}, expires={})",
            session.gamertag,
            session.xuid,
            session
                .not_after_epoch
                .map(|e| e.to_string())
                .unwrap_or_else(|| "unknown".to_owned())
        );
        return Ok(0);
    }

    if args[0] == "xodus-logout" {
        return run_xodus_passthrough("logout", &args[1..]);
    }

    if args[0] == "xodus-download" {
        return run_xodus_passthrough("download", &args[1..]);
    }

    if args[0] == "xodus-streaming" {
        if let Some(dest) = second_positional_arg(&args[1..]) {
            ensure_outside_repo(Path::new(dest))?;
        }
        return run_xodus_passthrough("streaming", &args[1..]);
    }

    if args[0] == "xodus-extract" {
        if let Some(dest) = second_positional_arg(&args[1..]) {
            ensure_outside_repo(Path::new(dest))?;
        }
        return run_xodus_passthrough("extract", &args[1..]);
    }

    let mut input: Option<PathBuf> = None;
    let mut target_family: Option<TargetFamily> = None;
    let mut profile = HardwareProfile::SeriesX;
    let mut runtime = RuntimeBackend::Native;
    let mut runtime_explicit = false;
    let mut host_bin: Option<PathBuf> = None;
    let mut market: Option<String> = None;
    let mut proton_dir: Option<PathBuf> = None;
    let mut pe_shims_dir: Option<PathBuf> = None;
    let mut extra_pe_shims_dir: Option<PathBuf> = env::var_os("KRAIT_EXTRA_PE_SHIMS_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir());
    let mut gst_plugins_dir: Option<PathBuf> = None;
    let mut proton_log = false;
    let mut enable_nvapi = env::var("KRAIT_ENABLE_NVAPI")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let mut no_pe_shims = false;
    let mut no_media_codec = env::var("KRAIT_NO_MEDIA_CODEC")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let mut override_bundled = env::var("KRAIT_OVERRIDE_BUNDLED")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let mut start_xodus_service = false;
    let mut cloud_sync = env::var("KRAIT_CLOUD_SYNC")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let mut allow_cloud_write = env::var("KRAIT_CLOUD_ALLOW_WRITE")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let mut cloud_remote: Option<String> = env::var("KRAIT_CLOUD_REMOTE")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let mut sync_conflict = ConflictPolicy::Newest;
    let mut scid_override: Option<String> =
        env::var("KRAIT_SCID").ok().filter(|s| !s.trim().is_empty());
    let mut no_notifications = env::var("KRAIT_NOTIFICATIONS")
        .ok()
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no"));
    let mut data_dir = default_data_dir();
    let mut overlay_mode = OverlayMode::Auto;
    let mut unsafe_rw_game_dir = false;
    let mut clean_temp = false;
    let mut steam_compat = false;
    let mut offline = true;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if steam_compat && is_steam_verb(arg) {
            i += 1;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--target=") {
            target_family =
                Some(TargetFamily::parse(val).ok_or_else(|| format!("invalid target: {val}"))?);
        } else if let Some(val) = arg.strip_prefix("--profile=") {
            profile =
                HardwareProfile::parse(val).ok_or_else(|| format!("invalid profile: {val}"))?;
        } else if let Some(val) = arg.strip_prefix("--runtime=") {
            runtime =
                RuntimeBackend::parse(val).ok_or_else(|| format!("invalid runtime: {val}"))?;
            runtime_explicit = true;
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
        } else if arg == "--market" {
            i += 1;
            market = Some(args.get(i).ok_or("--market requires a value")?.clone());
        } else if let Some(val) = arg.strip_prefix("--market=") {
            market = Some(val.to_owned());
        } else if arg == "--proton-dir" {
            i += 1;
            proton_dir = Some(PathBuf::from(
                args.get(i).ok_or("--proton-dir requires a path")?,
            ));
        } else if let Some(val) = arg.strip_prefix("--proton-dir=") {
            proton_dir = Some(PathBuf::from(val));
        } else if arg == "--pe-shims-dir" {
            i += 1;
            pe_shims_dir = Some(PathBuf::from(
                args.get(i).ok_or("--pe-shims-dir requires a path")?,
            ));
        } else if let Some(val) = arg.strip_prefix("--pe-shims-dir=") {
            pe_shims_dir = Some(PathBuf::from(val));
        } else if arg == "--extra-pe-shims-dir" {
            i += 1;
            extra_pe_shims_dir = Some(PathBuf::from(
                args.get(i).ok_or("--extra-pe-shims-dir requires a path")?,
            ));
        } else if let Some(val) = arg.strip_prefix("--extra-pe-shims-dir=") {
            extra_pe_shims_dir = Some(PathBuf::from(val));
        } else if arg == "--gst-plugins-dir" {
            i += 1;
            gst_plugins_dir = Some(PathBuf::from(
                args.get(i).ok_or("--gst-plugins-dir requires a path")?,
            ));
        } else if let Some(val) = arg.strip_prefix("--gst-plugins-dir=") {
            gst_plugins_dir = Some(PathBuf::from(val));
        } else if arg == "--proton-log" {
            proton_log = true;
        } else if arg == "--nvapi" {
            enable_nvapi = true;
        } else if arg == "--no-pe-shims" {
            no_pe_shims = true;
        } else if arg == "--no-media-codec" {
            no_media_codec = true;
        } else if arg == "--override-bundled" {
            override_bundled = true;
        } else if arg == "--start-xodus-service" {
            start_xodus_service = true;
        } else if arg == "--cloud-sync" {
            cloud_sync = true;
        } else if arg == "--allow-cloud-write" {
            allow_cloud_write = true;
        } else if arg == "--cloud-remote" {
            i += 1;
            cloud_remote = Some(
                args.get(i)
                    .ok_or("--cloud-remote requires a value")?
                    .clone(),
            );
        } else if let Some(val) = arg.strip_prefix("--cloud-remote=") {
            cloud_remote = Some(val.to_owned());
        } else if let Some(val) = arg.strip_prefix("--sync-conflict=") {
            sync_conflict = ConflictPolicy::parse(val).ok_or_else(|| {
                format!("invalid --sync-conflict value: {val} (expected newest, local, remote, or both)")
            })?;
        } else if arg == "--scid" {
            i += 1;
            scid_override = Some(args.get(i).ok_or("--scid requires a value")?.clone());
        } else if let Some(val) = arg.strip_prefix("--scid=") {
            scid_override = Some(val.to_owned());
        } else if arg == "--no-notifications" {
            no_notifications = true;
        } else if arg == "--data-dir" {
            i += 1;
            data_dir = PathBuf::from(args.get(i).ok_or("--data-dir requires a path")?);
        } else if let Some(val) = arg.strip_prefix("--data-dir=") {
            data_dir = PathBuf::from(val);
        } else if arg == "--unsafe-rw-game-dir" {
            unsafe_rw_game_dir = true;
        } else if arg == "--clean-temp" {
            clean_temp = true;
        } else if arg == "--steam-compat" {
            steam_compat = true;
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

    if steam_compat && !runtime_explicit {
        runtime = RuntimeBackend::Proton;
    }

    let input_path = input.ok_or_else(|| usage().to_owned())?;
    if !data_dir.is_absolute() {
        data_dir = env::current_dir()
            .map_err(|e| format!("failed to resolve current directory: {e}"))?
            .join(data_dir);
    }
    let (source_dir, exe_name, title_id, store_id, msa_app_id, pkg_identity) =
        if input_path.is_dir() {
            let (manifest_path, kind) = find_game_manifest(&input_path).ok_or_else(|| {
                format!(
                    "MicrosoftGame.config or AppxManifest.xml not found in {}",
                    input_path.display()
                )
            })?;
            let xml = fs::read_to_string(&manifest_path)
                .map_err(|e| format!("failed to read {}: {e}", manifest_path.display()))?;
            let manifest = parse_game_manifest(kind, &xml);
            let prefer_pc = matches!(runtime, RuntimeBackend::Proton | RuntimeBackend::Wine);
            let selected = select_executable_for_runtime(&manifest, target_family, prefer_pc)
                .ok_or("no executable declared in manifest")?;
            let exe_name = validate_exe_rel_path(&selected.name)?;
            let tid = manifest
                .title_id
                .map(|t| sanitize_title_id(&t))
                .unwrap_or_else(|| "00000000".to_owned());
            (
                input_path,
                exe_name,
                tid,
                manifest.store_id,
                manifest.msa_app_id,
                manifest.identity,
            )
        } else if input_path.is_file() {
            let parent = input_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let name = input_path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .ok_or("invalid executable path")?;
            let manifest = find_game_manifest(&parent).map(|(cfg_path, kind)| {
                let xml = fs::read_to_string(cfg_path).unwrap_or_default();
                parse_game_manifest(kind, &xml)
            });
            let tid = manifest
                .as_ref()
                .and_then(|m| m.title_id.as_deref())
                .map(sanitize_title_id)
                .unwrap_or_else(|| "00000000".to_owned());
            let sid = manifest.as_ref().and_then(|m| m.store_id.clone());
            let aid = manifest.as_ref().and_then(|m| m.msa_app_id.clone());
            let pid = manifest.as_ref().and_then(|m| m.identity.clone());
            (parent, name, tid, sid, aid, pid)
        } else {
            return Err(format!(
                "input path does not exist: {}",
                input_path.display()
            ));
        };

    let pkg_env_vars: Vec<(&'static str, String)> = if let Some(ref id) = pkg_identity {
        let name = id.name.trim();
        let publisher = id.publisher.trim();
        let version = if id.version.trim().is_empty() {
            "1.0.0.0"
        } else {
            id.version.trim()
        };
        let pub_id = if publisher.is_empty() {
            "8wekyb3d8bbwe".to_owned()
        } else {
            krait_cloud::derive_publisher_id(publisher)
        };
        let pfn = krait_cloud::derive_package_family_name(name, publisher).unwrap_or_default();
        let full = if !name.is_empty() {
            format!("{name}_{version}_x64__{pub_id}")
        } else {
            String::new()
        };
        let mut vars = Vec::new();
        if !name.is_empty() {
            vars.push(("KRAIT_PACKAGE_NAME", name.to_owned()));
        }
        if !publisher.is_empty() {
            vars.push(("KRAIT_PACKAGE_PUBLISHER", publisher.to_owned()));
        }
        if !pub_id.is_empty() {
            vars.push(("KRAIT_PACKAGE_PUBLISHER_ID", pub_id));
        }
        if !pfn.is_empty() {
            vars.push(("KRAIT_PACKAGE_FAMILY_NAME", pfn));
        }
        if !full.is_empty() {
            vars.push(("KRAIT_PACKAGE_FULL_NAME", full));
        }
        vars.push(("KRAIT_PACKAGE_VERSION", version.to_owned()));
        vars.push((
            "KRAIT_PACKAGE_PATH",
            if matches!(runtime, RuntimeBackend::Native) {
                source_dir.display().to_string()
            } else {
                format!("Z:{}", source_dir.display().to_string().replace('/', "\\"))
            },
        ));
        vars
    } else {
        Vec::new()
    };

    install_signal_handlers();
    let needs_bridge = is_encrypted_xodus_exe(&source_dir, &source_dir.join(&exe_name));
    let _ram_overlay = if needs_bridge {
        let Ok(raw_map) = env::var("WINE_DLL_FILE_MAP") else {
            return exec_via_xodus_bridge(&source_dir, market.as_deref(), &args);
        };
        let mapped = parse_wine_dll_file_map(&raw_map, &source_dir);
        close_unmatched_wine_dll_fds(&raw_map, &mapped);
        if mapped.is_empty() {
            return Err(
                "xodus-cli bridge provided no matching WINE_DLL_FILE_MAP entries".to_owned(),
            );
        }
        Some(
            EphemeralRamOverlay::create_with_options(
                &source_dir,
                &title_id,
                mapped,
                overlay_mode == OverlayMode::None,
            )
            .map_err(|e| format!("failed to create ephemeral RAM overlay: {e}"))?,
        )
    } else {
        None
    };

    let mut layout = FuseMountGuard::new(
        prepare_prefix_with_layers(
            &data_dir,
            &title_id,
            &source_dir,
            _ram_overlay.as_ref().map(|o| o.path()),
            overlay_mode,
            unsafe_rw_game_dir,
        )
        .map_err(|e| format!("failed to prepare prefix: {e}"))?,
    );
    let effective_game_dir = layout.game_drive_dir.clone();
    let profile_dir = ensure_default_profile(&data_dir)
        .map_err(|e| format!("failed to initialize profile directory: {e}"))?;
    let mut saved_profile = krait_cloud::load_saved_profile(&profile_dir);
    let xodus_session = if !offline {
        resolve_online_session_for_title(&data_dir, msa_app_id.as_deref(), Some(&title_id))
    } else {
        None
    };
    let gamerpic_path = profile_dir.join("gamerpic.png");
    if !offline {
        if let Some(ref sess) = xodus_session {
            if sess.xuid != 0 && !sess.token.is_empty() {
                match krait_cloud::fetch_xbox_profile(sess.xuid, &sess.token) {
                    Ok(mut prof) => {
                        let prev_url = saved_profile
                            .as_ref()
                            .map(|p| p.gamerpic_url.clone())
                            .unwrap_or_default();
                        if let Some(prev_locale) = saved_profile
                            .as_ref()
                            .map(|p| p.locale.trim())
                            .filter(|l| !l.is_empty())
                        {
                            prof.locale = prev_locale.to_owned();
                        }
                        if !prof.gamerpic_url.is_empty()
                            && (!gamerpic_path.is_file() || prof.gamerpic_url != prev_url)
                        {
                            if let Err(e) =
                                krait_cloud::download_gamerpic(&prof.gamerpic_url, &gamerpic_path)
                            {
                                eprintln!("warning: failed to download gamerpic: {e}");
                            }
                        }
                        let _ = krait_cloud::save_profile(&profile_dir, &prof);
                        saved_profile = Some(prof);
                    }
                    Err(e) => {
                        eprintln!("warning: Xbox profile fetch failed: {e}");
                        let mut prof = saved_profile.clone().unwrap_or_default();
                        if !sess.gamertag.is_empty() {
                            prof.gamertag = sess.gamertag.clone();
                        }
                        prof.xuid = sess.xuid;
                        let _ = krait_cloud::save_profile(&profile_dir, &prof);
                        saved_profile = Some(prof);
                    }
                }
            }
        }
    }
    let xodus_token = xodus_session.as_ref().map(|s| s.token.clone());
    let enable_auth_sign = env::var("KRAIT_AUTH_SIGN").ok().as_deref() == Some("1");
    let mut auth_broker = if !offline {
        match AuthBrokerHandle::start_for_title(
            &layout.temp_dir,
            xodus_session.as_ref(),
            msa_app_id.clone(),
            Some(title_id.clone()),
            enable_auth_sign,
        ) {
            Ok(b) => Some(b),
            Err(e) => {
                eprintln!("warning: failed to start auth broker: {e}");
                None
            }
        }
    } else {
        None
    };
    let auth_dir_env = auth_broker.as_ref().map(|b| b.auth_dir().to_path_buf());
    let mut sync_ctx = TitleSyncContext::from_target(
        &source_dir.to_string_lossy(),
        &data_dir,
        scid_override.as_deref(),
    )?;
    fs::create_dir_all(&sync_ctx.achievements_dir)
        .map_err(|e| format!("failed to create achievements directory: {e}"))?;
    let _ = fs::remove_file(&sync_ctx.event_spool);
    let online_auth = xodus_session
        .as_ref()
        .map(|s| auth_from_session(s, &sync_ctx.title_id, &sync_ctx.scid));
    let notify_cfg = if no_notifications {
        NotificationConfig::disabled()
    } else {
        NotificationConfig::from_env()
    };

    if !offline {
        if let Some(ref auth) = online_auth {
            if let Ok(mut store) = AchievementStore::load_or_create(
                &sync_ctx.achievements_dir,
                &sync_ctx.title_id,
                &sync_ctx.scid,
                &sync_ctx.display_name,
            ) {
                let client = XboxAchievementsClient::new(auth.clone(), None);
                if let Err(e) = client.sync_store(&mut store) {
                    eprintln!("warning: pre-launch achievement sync failed: {e}");
                }
            }
        }
    }

    let cloud_sync_disabled = env::var("KRAIT_CLOUD_SYNC")
        .ok()
        .is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("false"));
    let resolved_cloud_remote = if cloud_sync {
        if let Some(ref raw) = cloud_remote {
            Some(raw.clone())
        } else if online_auth.is_some() {
            Some("xbox".to_owned())
        } else {
            return Err(
                "--cloud-sync requires --cloud-remote <dir-or-url> (or --online with a Xodus session)"
                    .to_owned(),
            );
        }
    } else if !offline && !cloud_sync_disabled && online_auth.is_some() {
        Some("xbox".to_owned())
    } else {
        None
    };

    let is_xbox_cloud_remote = resolved_cloud_remote
        .as_deref()
        .is_some_and(|r| matches!(RemoteSpec::parse(r), Ok(RemoteSpec::XboxLive)));
    let connected_storage_auth = if !offline && is_xbox_cloud_remote {
        resolve_connected_storage_auth(&data_dir, &mut sync_ctx, xodus_session.as_ref())
    } else {
        None
    };

    if let Some(ref remote_spec) = resolved_cloud_remote {
        let pull_auth = if is_xbox_cloud_remote {
            connected_storage_auth.as_ref().or(online_auth.as_ref())
        } else {
            online_auth.as_ref()
        };
        let backend = build_backend_with_options(remote_spec, pull_auth, false)?;
        match sync_saves(
            &layout.save_dir,
            &sync_ctx.title_id,
            &sync_ctx.scid,
            backend.as_ref(),
            SyncDirection::PullOnly,
            sync_conflict,
        ) {
            Ok(rep) => {
                if !rep.downloaded.is_empty() || !rep.conflicts.is_empty() {
                    eprintln!(
                        "cloud-sync pull: downloaded={} unchanged={} conflicts={}",
                        rep.downloaded.len(),
                        rep.unchanged,
                        rep.conflicts.len()
                    );
                }
            }
            Err(e) => eprintln!("warning: pre-launch cloud save pull failed: {e}"),
        }
    }

    let gamertag_env = env::var("KRAIT_GAMERTAG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            xodus_session
                .as_ref()
                .map(|s| s.gamertag.clone())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            saved_profile
                .as_ref()
                .map(|p| p.gamertag.clone())
                .filter(|s| !s.is_empty())
        });
    let modern_gt_env = env::var("KRAIT_MODERN_GAMERTAG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            saved_profile
                .as_ref()
                .map(|p| p.modern_gamertag.clone())
                .filter(|s| !s.is_empty())
        });
    let modern_suffix_env = env::var("KRAIT_MODERN_GAMERTAG_SUFFIX").ok().or_else(|| {
        saved_profile
            .as_ref()
            .map(|p| p.modern_gamertag_suffix.clone())
    });
    let unique_modern_gt_env = env::var("KRAIT_UNIQUE_MODERN_GAMERTAG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            saved_profile
                .as_ref()
                .map(|p| p.unique_modern_gamertag.clone())
                .filter(|s| !s.is_empty())
        });
    let xuid_env = env::var("KRAIT_XUID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            xodus_session
                .as_ref()
                .filter(|s| s.xuid != 0)
                .map(|s| s.xuid.to_string())
        })
        .or_else(|| {
            saved_profile
                .as_ref()
                .filter(|p| p.xuid != 0)
                .map(|p| p.xuid.to_string())
        });
    let gamerpic_native_env = env::var("KRAIT_GAMERPIC_FILE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            gamerpic_path
                .is_file()
                .then(|| gamerpic_path.to_string_lossy().into_owned())
        });
    let gamerpic_wine_env = gamerpic_native_env.as_deref().map(|p| {
        if p.starts_with('/') {
            format!("Z:{}", p.replace('/', "\\"))
        } else {
            p.to_owned()
        }
    });
    let notif_env = if notify_cfg.enabled { "1" } else { "0" };
    let exe_path = effective_game_dir.join(&exe_name);
    if !exe_path.exists() {
        return Err(format!(
            "selected executable not found: {}",
            exe_path.display()
        ));
    }

    let resolved_shims_dir =
        if matches!(runtime, RuntimeBackend::Wine | RuntimeBackend::Proton) && !no_pe_shims {
            find_pe_shims_dir(pe_shims_dir.as_deref())
        } else {
            None
        };
    let resolved_extra_shims_dir =
        if matches!(runtime, RuntimeBackend::Wine | RuntimeBackend::Proton) {
            extra_pe_shims_dir
                .as_deref()
                .and_then(|p| find_pe_shims_dir(Some(p)))
        } else {
            None
        };
    let gamepad_state_env = env::var("KRAIT_GAMEPAD_STATE_FILE")
        .ok()
        .filter(|s| !s.trim().is_empty());

    let bundled_skip = if !override_bundled && !matches!(runtime, RuntimeBackend::Native) {
        collect_bundled_dll_names_recursive(&source_dir)
    } else {
        std::collections::HashSet::new()
    };
    let always_stage: &[&str] = if offline {
        &[
            "xgameruntime.dll",
            "libHttpClient.GDK.dll",
            "libHttpClient.dll",
        ]
    } else {
        &["xgameruntime.dll"]
    };
    let import_report = layout.log_dir.join("unimplemented_imports.json");
    let mut staged_stems = Vec::new();
    let empty_skip = std::collections::HashSet::new();
    if let Some(ref sdir) = resolved_shims_dir {
        if _ram_overlay.is_none() && overlay_mode == OverlayMode::None {
            eprintln!("note: skipping game-dir PE shim staging because overlay=none");
        } else {
            let shim_dst = exe_path.parent().unwrap_or(&effective_game_dir);
            match stage_pe_shims_with_skip(
                sdir,
                shim_dst,
                override_bundled,
                always_stage,
                &bundled_skip,
            ) {
                Ok(stems) => staged_stems = stems,
                Err(e) => eprintln!("warning: failed to stage PE shims: {e}"),
            }
        }
    }
    if let Some(ref edir) = resolved_extra_shims_dir {
        if _ram_overlay.is_some() || overlay_mode != OverlayMode::None {
            let shim_dst = exe_path.parent().unwrap_or(&effective_game_dir);
            match stage_pe_shims_with_skip(edir, shim_dst, true, &[], &empty_skip) {
                Ok(stems) => {
                    staged_stems.extend(stems);
                    staged_stems.sort();
                    staged_stems.dedup();
                }
                Err(e) => eprintln!("warning: failed to stage extra PE shims: {e}"),
            }
        }
    }
    let dll_overrides = if staged_stems.is_empty() {
        None
    } else {
        Some(merge_winedlloverrides(
            env::var("WINEDLLOVERRIDES").ok().as_deref(),
            &staged_stems,
        ))
    };

    let monitor = SessionMonitor::start(sync_ctx.clone(), notify_cfg, online_auth.clone());

    let status = match runtime {
        RuntimeBackend::Native => {
            let host = find_host_bin(host_bin.as_deref()).ok_or_else(|| {
                "krait-host binary not found (pass --host-bin or set KRAIT_HOST_BIN)".to_owned()
            })?;
            let mut cmd = Command::new(host);
            scrub_sensitive_child_env(&mut cmd);
            cmd.arg(&exe_path)
                .env("KRAIT_PROFILE", profile.as_env())
                .env("KRAIT_TITLE_ID", &title_id)
                .env("KRAIT_GAME_DIR", &effective_game_dir)
                .env("KRAIT_SAVE_DIR", &layout.save_dir)
                .env("KRAIT_ACHIEVEMENTS_DIR", &sync_ctx.achievements_dir)
                .env("KRAIT_EVENT_SPOOL", &sync_ctx.event_spool)
                .env("KRAIT_SCID", &sync_ctx.scid)
                .env("KRAIT_NOTIFICATIONS", notif_env)
                .env("KRAIT_PROFILE_DIR", &profile_dir)
                .env("KRAIT_TEMP_DIR", &layout.temp_dir)
                .env("KRAIT_SHADER_CACHE_DIR", &layout.shader_dir)
                .env("KRAIT_IMPORT_REPORT", &import_report)
                .env("KRAIT_LOG_FILE", &layout.session_log_file)
                .env("KRAIT_OFFLINE", if offline { "1" } else { "0" });
            if let Some(ref gt) = gamertag_env {
                cmd.env("KRAIT_GAMERTAG", gt);
            }
            if let Some(ref mg) = modern_gt_env {
                cmd.env("KRAIT_MODERN_GAMERTAG", mg);
            }
            if let Some(ref ms) = modern_suffix_env {
                cmd.env("KRAIT_MODERN_GAMERTAG_SUFFIX", ms);
            }
            if let Some(ref um) = unique_modern_gt_env {
                cmd.env("KRAIT_UNIQUE_MODERN_GAMERTAG", um);
            }
            if let Some(ref xid) = xuid_env {
                cmd.env("KRAIT_XUID", xid);
            }
            if let Some(ref gp) = gamerpic_native_env {
                cmd.env("KRAIT_GAMERPIC_FILE", gp);
            }
            if let Some(ref sid) = store_id {
                cmd.env("KRAIT_STORE_ID", sid);
            }
            if let Some(ref aid) = msa_app_id {
                cmd.env("KRAIT_MSA_APP_ID", aid);
            }
            for (k, v) in &pkg_env_vars {
                cmd.env(k, v);
            }
            if offline {
                cmd.env_remove("KRAIT_XODUS_TOKEN");
            } else if let Some(ref tok) = xodus_token {
                cmd.env("KRAIT_XODUS_TOKEN", tok);
            }
            if let Some(ref ad) = auth_dir_env {
                cmd.env("KRAIT_AUTH_DIR", ad);
            }
            if let Some(ref gpf) = gamepad_state_env {
                cmd.env("KRAIT_GAMEPAD_STATE_FILE", gpf);
            }
            signal_launch_ready();
            let mut child = cmd
                .spawn()
                .map_err(|e| format!("failed to spawn krait-host: {e}"))?;
            wait_child_with_signals(&mut child, || {})
                .map_err(|e| format!("failed to wait for krait-host: {e}"))?
        }
        RuntimeBackend::Wine => {
            layout.used_wine = true;
            if let Some(ref sdir) = resolved_shims_dir {
                let sys32 = layout.prefix_dir.join("drive_c/windows/system32");
                if !override_bundled {
                    remove_skipped_shims(sdir, &sys32, &bundled_skip, always_stage);
                }
                if let Ok(stems) =
                    stage_pe_shims_with_skip(sdir, &sys32, true, always_stage, &bundled_skip)
                {
                    staged_stems.extend(stems);
                    staged_stems.sort();
                    staged_stems.dedup();
                }
            }
            if let Some(ref edir) = resolved_extra_shims_dir {
                let sys32 = layout.prefix_dir.join("drive_c/windows/system32");
                if let Ok(stems) = stage_pe_shims_with_skip(edir, &sys32, true, &[], &empty_skip) {
                    staged_stems.extend(stems);
                    staged_stems.sort();
                    staged_stems.dedup();
                }
            }
            let wine_ca_staged = stage_proton_ca_bundle(&layout.prefix_dir)
                .ok()
                .flatten()
                .is_some();
            let wine_system_reg = layout.prefix_dir.join("system.reg");
            if wine_system_reg.is_file()
                && proton_gaming_registry_needs_seed(&wine_system_reg).unwrap_or(false)
            {
                wait_wine_wineserver(&layout.prefix_dir);
                if let Err(e) = seed_proton_gaming_registry(&wine_system_reg) {
                    eprintln!(
                        "warning: failed to seed gaming registry keys in {}: {e}",
                        wine_system_reg.display()
                    );
                }
            }
            let wine_overrides = if staged_stems.is_empty() {
                dll_overrides.clone()
            } else {
                Some(merge_winedlloverrides(
                    env::var("WINEDLLOVERRIDES").ok().as_deref(),
                    &staged_stems,
                ))
            };
            let mut cmd = Command::new("wine");
            scrub_sensitive_child_env(&mut cmd);
            cmd.arg(&exe_path)
                .current_dir(&effective_game_dir)
                .env("WINEPREFIX", &layout.prefix_dir)
                .env("KRAIT_PROFILE", profile.as_env())
                .env("KRAIT_TITLE_ID", &title_id)
                .env("KRAIT_GAME_DIR", &effective_game_dir)
                .env("KRAIT_SAVE_DIR", &layout.save_dir)
                .env("KRAIT_ACHIEVEMENTS_DIR", &sync_ctx.achievements_dir)
                .env("KRAIT_EVENT_SPOOL", &sync_ctx.event_spool)
                .env("KRAIT_SCID", &sync_ctx.scid)
                .env("KRAIT_NOTIFICATIONS", notif_env)
                .env("KRAIT_TEMP_DIR", &layout.temp_dir)
                .env("KRAIT_LOG_FILE", &layout.session_log_file)
                .env("KRAIT_OFFLINE", if offline { "1" } else { "0" });
            if let Some(ref gt) = gamertag_env {
                cmd.env("KRAIT_GAMERTAG", gt);
            }
            if let Some(ref mg) = modern_gt_env {
                cmd.env("KRAIT_MODERN_GAMERTAG", mg);
            }
            if let Some(ref ms) = modern_suffix_env {
                cmd.env("KRAIT_MODERN_GAMERTAG_SUFFIX", ms);
            }
            if let Some(ref um) = unique_modern_gt_env {
                cmd.env("KRAIT_UNIQUE_MODERN_GAMERTAG", um);
            }
            if let Some(ref xid) = xuid_env {
                cmd.env("KRAIT_XUID", xid);
            }
            if let Some(ref gp) = gamerpic_wine_env {
                cmd.env("KRAIT_GAMERPIC_FILE", gp);
            }
            if let Some(ref ov) = wine_overrides {
                cmd.env("WINEDLLOVERRIDES", ov);
            }
            if let Some(ref sid) = store_id {
                cmd.env("KRAIT_STORE_ID", sid);
            }
            if let Some(ref aid) = msa_app_id {
                cmd.env("KRAIT_MSA_APP_ID", aid);
            }
            for (k, v) in &pkg_env_vars {
                cmd.env(k, v);
            }
            if auth_dir_env.is_some() || offline {
                cmd.env_remove("KRAIT_XODUS_TOKEN");
            } else if let Some(ref tok) = xodus_token {
                cmd.env("KRAIT_XODUS_TOKEN", tok);
            }
            if let Some(ref ad) = auth_dir_env {
                cmd.env("KRAIT_AUTH_DIR", ad);
            }
            if let Err(e) = apply_shader_cache_env(&mut cmd, &layout.shader_dir) {
                eprintln!(
                    "warning: failed to configure shader cache under {}: {e}",
                    layout.shader_dir.display()
                );
            }
            if wine_ca_staged && env::var_os("CURL_CA_BUNDLE").is_none() {
                cmd.env("CURL_CA_BUNDLE", "C:\\windows\\system32\\ca-bundle.crt");
            }
            if let Some(ref gpf) = gamepad_state_env {
                cmd.env("KRAIT_GAMEPAD_STATE_FILE", gpf);
            }
            signal_launch_ready();
            let mut child = cmd
                .spawn()
                .map_err(|e| format!("failed to spawn wine: {e}"))?;
            wait_child_with_signals(&mut child, || {})
                .map_err(|e| format!("failed to wait for wine: {e}"))?
        }
        RuntimeBackend::Proton => {
            let pdir = find_proton_dir(proton_dir.as_deref()).ok_or_else(|| {
                "Proton not found (install Proton - Experimental in Steam, pass --proton-dir, or set KRAIT_PROTON_DIR)".to_owned()
            })?;
            layout.proton_dir = Some(pdir.clone());
            let proton_bin = pdir.join("proton");
            let steam_dir = find_steam_client_dir();
            let sys32 = layout.prefix_dir.join("pfx/drive_c/windows/system32");
            let system_reg = layout.prefix_dir.join("pfx/system.reg");
            let resolved_gst_dir = if !no_media_codec {
                find_gst_plugins_dir(gst_plugins_dir.as_deref())
            } else {
                None
            };

            if (resolved_shims_dir.is_some()
                || resolved_extra_shims_dir.is_some()
                || resolved_gst_dir.is_some())
                && (!sys32.is_dir() || !system_reg.is_file())
            {
                let mut init_cmd = Command::new(&proton_bin);
                scrub_sensitive_child_env(&mut init_cmd);
                let _ = init_cmd
                    .args(["run", "cmd.exe", "/c", "exit", "0"])
                    .env("STEAM_COMPAT_DATA_PATH", &layout.prefix_dir)
                    .env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &steam_dir)
                    .env("STEAM_COMPAT_APP_ID", "0")
                    .status();
                wait_proton_wineserver(&pdir, &layout.prefix_dir);
            }

            if let Some(ref sdir) = resolved_shims_dir {
                if !override_bundled {
                    remove_skipped_shims(sdir, &sys32, &bundled_skip, always_stage);
                }
                match stage_pe_shims_with_skip(sdir, &sys32, true, always_stage, &bundled_skip) {
                    Ok(stems) => {
                        staged_stems.extend(stems);
                        staged_stems.sort();
                        staged_stems.dedup();
                    }
                    Err(e) => {
                        eprintln!(
                            "warning: failed to stage PE shims into {}: {e}",
                            sys32.display()
                        );
                    }
                }
            }
            if let Some(ref edir) = resolved_extra_shims_dir {
                match stage_pe_shims_with_skip(edir, &sys32, true, &[], &empty_skip) {
                    Ok(stems) => {
                        staged_stems.extend(stems);
                        staged_stems.sort();
                        staged_stems.dedup();
                    }
                    Err(e) => {
                        eprintln!(
                            "warning: failed to stage extra PE shims into {}: {e}",
                            sys32.display()
                        );
                    }
                }
            }
            let pfx_dir = layout.prefix_dir.join("pfx");
            let proton_ca_staged = stage_proton_ca_bundle(&pfx_dir).ok().flatten().is_some();
            if system_reg.is_file()
                && proton_gaming_registry_needs_seed(&system_reg).unwrap_or(false)
            {
                wait_proton_wineserver(&pdir, &layout.prefix_dir);
                if let Err(e) = seed_proton_gaming_registry(&system_reg) {
                    eprintln!(
                        "warning: failed to seed gaming registry keys in {}: {e}",
                        system_reg.display()
                    );
                }
            }
            let gst_plugin_path = if let Some(ref gdir) = resolved_gst_dir {
                invalidate_stale_gst_registry(
                    &layout.prefix_dir,
                    &gdir.join("libgstkraitavdec.so"),
                );
                let include_asf = asf_decodebin_routing_enabled(&pdir);
                if proton_uses_mediaconv(&pdir)
                    && system_reg.is_file()
                    && proton_mf_bytestream_needs_patch_with(&system_reg, include_asf)
                        .unwrap_or(false)
                {
                    wait_proton_wineserver(&pdir, &layout.prefix_dir);
                    if let Err(e) =
                        patch_proton_mf_bytestream_handlers_with(&system_reg, include_asf)
                    {
                        eprintln!(
                            "warning: failed to update Media Foundation handlers in {}: {e}",
                            system_reg.display()
                        );
                    }
                }
                Some(merge_colon_path(
                    env::var("GST_PLUGIN_PATH_1_0").ok().as_deref(),
                    gdir,
                ))
            } else {
                None
            };
            let proton_overrides = if staged_stems.is_empty() {
                dll_overrides.clone()
            } else {
                Some(merge_winedlloverrides(
                    env::var("WINEDLLOVERRIDES").ok().as_deref(),
                    &staged_stems,
                ))
            };

            let mut xodus_svc = ChildKillGuard(if start_xodus_service {
                if let Some(svc_bin) = find_xodus_service_binary() {
                    let mut scmd = Command::new(&svc_bin);
                    scrub_sensitive_child_env(&mut scmd);
                    if env::var("KRAIT_ALLOW_XODUS_LOG").ok().as_deref() != Some("1") {
                        scmd.env_remove("XODUS_LOG");
                    }
                    match scmd.spawn() {
                        Ok(child) => Some(child),
                        Err(e) => {
                            eprintln!("warning: failed to start xodus-service: {e}");
                            None
                        }
                    }
                } else {
                    eprintln!(
                        "warning: --start-xodus-service requested, but xodus-service was not found"
                    );
                    None
                }
            } else {
                None
            });

            let mut cmd = Command::new(&proton_bin);
            scrub_sensitive_child_env(&mut cmd);
            cmd.arg("run")
                .arg(&exe_path)
                .current_dir(&effective_game_dir)
                .env("STEAM_COMPAT_DATA_PATH", &layout.prefix_dir)
                .env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &steam_dir)
                .env("STEAM_COMPAT_APP_ID", "0")
                .env("KRAIT_PROFILE", profile.as_env())
                .env("KRAIT_TITLE_ID", &title_id)
                .env("KRAIT_GAME_DIR", &effective_game_dir)
                .env("KRAIT_SAVE_DIR", &layout.save_dir)
                .env("KRAIT_ACHIEVEMENTS_DIR", &sync_ctx.achievements_dir)
                .env("KRAIT_EVENT_SPOOL", &sync_ctx.event_spool)
                .env("KRAIT_SCID", &sync_ctx.scid)
                .env("KRAIT_NOTIFICATIONS", notif_env)
                .env("KRAIT_TEMP_DIR", &layout.temp_dir)
                .env("KRAIT_LOG_FILE", &layout.session_log_file)
                .env("KRAIT_OFFLINE", if offline { "1" } else { "0" });
            if let Some(ref gt) = gamertag_env {
                cmd.env("KRAIT_GAMERTAG", gt);
            }
            if let Some(ref mg) = modern_gt_env {
                cmd.env("KRAIT_MODERN_GAMERTAG", mg);
            }
            if let Some(ref ms) = modern_suffix_env {
                cmd.env("KRAIT_MODERN_GAMERTAG_SUFFIX", ms);
            }
            if let Some(ref um) = unique_modern_gt_env {
                cmd.env("KRAIT_UNIQUE_MODERN_GAMERTAG", um);
            }
            if let Some(ref xid) = xuid_env {
                cmd.env("KRAIT_XUID", xid);
            }
            if let Some(ref gp) = gamerpic_wine_env {
                cmd.env("KRAIT_GAMERPIC_FILE", gp);
            }
            if let Some(ref ov) = proton_overrides {
                cmd.env("WINEDLLOVERRIDES", ov);
            }
            if let Some(ref gp) = gst_plugin_path {
                cmd.env("GST_PLUGIN_PATH_1_0", gp);
            }
            if proton_log {
                cmd.env("PROTON_LOG", "1")
                    .env("PROTON_LOG_DIR", &layout.log_dir);
            }
            apply_nvapi_env(&mut cmd, enable_nvapi);
            if let Err(e) = apply_shader_cache_env(&mut cmd, &layout.shader_dir) {
                eprintln!(
                    "warning: failed to configure shader cache under {}: {e}",
                    layout.shader_dir.display()
                );
            }
            if let Some(ref sid) = store_id {
                cmd.env("KRAIT_STORE_ID", sid);
            }
            if let Some(ref aid) = msa_app_id {
                cmd.env("KRAIT_MSA_APP_ID", aid);
            }
            for (k, v) in &pkg_env_vars {
                cmd.env(k, v);
            }
            if auth_dir_env.is_some() || offline {
                cmd.env_remove("KRAIT_XODUS_TOKEN");
            } else if proton_log {
                cmd.env_remove("KRAIT_XODUS_TOKEN");
                if xodus_token.is_some() {
                    eprintln!(
                        "warning: omitting KRAIT_XODUS_TOKEN from child environment because --proton-log is enabled without auth broker"
                    );
                }
            } else if let Some(ref tok) = xodus_token {
                cmd.env("KRAIT_XODUS_TOKEN", tok);
            }
            if let Some(ref ad) = auth_dir_env {
                cmd.env("KRAIT_AUTH_DIR", ad);
            }
            if proton_ca_staged && env::var_os("CURL_CA_BUNDLE").is_none() {
                cmd.env("CURL_CA_BUNDLE", "C:\\windows\\system32\\ca-bundle.crt");
            }
            if let Some(ref gpf) = gamepad_state_env {
                cmd.env("KRAIT_GAMEPAD_STATE_FILE", gpf);
            }
            signal_launch_ready();
            let mut child = cmd
                .spawn()
                .map_err(|e| format!("failed to spawn {}: {e}", proton_bin.display()))?;
            let res = wait_child_with_signals(&mut child, || {
                xodus_svc.terminate();
            });
            xodus_svc.terminate();
            res.map_err(|e| format!("failed to wait for {}: {e}", proton_bin.display()))?
        }
    };

    if let Some(ref mut broker) = auth_broker {
        broker.stop_and_join();
    }
    let _mon_stats = monitor.stop_and_join();

    if let Some(ref remote_spec) = resolved_cloud_remote {
        let push_auth = if is_xbox_cloud_remote {
            connected_storage_auth.as_ref().or(online_auth.as_ref())
        } else {
            online_auth.as_ref()
        };
        if let Ok(backend) = build_backend_with_options(remote_spec, push_auth, allow_cloud_write) {
            if !is_xbox_cloud_remote || (cloud_sync && allow_cloud_write) {
                match sync_saves(
                    &layout.save_dir,
                    &sync_ctx.title_id,
                    &sync_ctx.scid,
                    backend.as_ref(),
                    SyncDirection::Bidirectional,
                    sync_conflict,
                ) {
                    Ok(rep) => {
                        eprintln!(
                            "cloud-sync push: uploaded={} downloaded={} conflicts={}",
                            rep.uploaded.len(),
                            rep.downloaded.len(),
                            rep.conflicts.len()
                        );
                    }
                    Err(e) => eprintln!("warning: post-exit cloud save sync failed: {e}"),
                }
            } else if cloud_sync {
                eprintln!(
                    "note: Xbox Connected Storage is in safe read-only pull mode; pass --allow-cloud-write to push local saves"
                );
            }
            if let Ok(mut store) = AchievementStore::load_or_create(
                &sync_ctx.achievements_dir,
                &sync_ctx.title_id,
                &sync_ctx.scid,
                &sync_ctx.display_name,
            ) {
                let sync_res = if is_xbox_cloud_remote {
                    online_auth.as_ref().map(|a| {
                        XboxAchievementsClient::new(a.clone(), None).sync_store(&mut store)
                    })
                } else {
                    Some(sync_achievements_with_backend(
                        &mut store,
                        backend.as_ref(),
                        &sync_ctx.title_id,
                        &sync_ctx.scid,
                    ))
                };
                if let Some(Err(e)) = sync_res {
                    eprintln!("warning: post-exit achievement sync failed: {e}");
                }
            }
        }
    }

    layout.cleanup();
    if clean_temp && status.success() {
        cleanup_temp_dir(&layout);
    }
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
