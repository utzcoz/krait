// SPDX-License-Identifier: GPL-3.0-only

use crate::bridge::{parse_mouse_button, parse_vk, BridgeClient};
use crate::capture::{
    analyze_png_with_resize, analyze_ppm, capture_screen_with_format, render_grid_overlay,
    CaptureFormat,
};
use crate::gamepad::{
    parse_button, parse_stick, parse_trigger, to_wine_z_path, GamepadStateFile, KpgState,
};
use crate::protocol::{send_request_with_timeout, PlayRequest, PlayResponse, SessionStatus};
use krait_inspect::manifest::{find_game_config, parse_microsoft_game_config};
use krait_run::proton::{find_proton_dir, find_steam_client_dir};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_WAIT_MS: u64 = 30_000;
const MAX_HOLD_MS: u64 = 30_000;

static STOP_SIGNAL: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_stop_signal(_sig: libc::c_int) {
    STOP_SIGNAL.store(true, Ordering::SeqCst);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMeta {
    pub title_id: String,
    pub runtime: String,
    pub prefix_rel: String,
    pub game_pid: Option<u32>,
    pub bridge_pid: Option<u32>,
    #[serde(default)]
    pub daemon_pid: Option<u32>,
    #[serde(default)]
    pub game_starttime: Option<u64>,
    #[serde(default)]
    pub bridge_starttime: Option<u64>,
    #[serde(default)]
    pub daemon_starttime: Option<u64>,
    pub started_epoch: u64,
}

#[derive(Debug, Clone)]
pub struct StartConfig {
    pub game_path: PathBuf,
    pub state_dir: PathBuf,
    pub runtime: String,
    pub wait_ready_secs: u64,
    pub extra_args: Vec<String>,
    pub play_shims_dir: Option<PathBuf>,
    pub proton_dir: Option<PathBuf>,
    pub online: bool,
    pub no_bridge: bool,
}

pub fn default_state_dir() -> PathBuf {
    if let Some(v) = env::var_os("KRAIT_PLAY_DIR") {
        let p = PathBuf::from(v);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    if let Some(xdg) = env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(xdg).join("krait-play");
    }
    if let Some(home) = env::var_os("HOME") {
        return PathBuf::from(home).join(".local/state/krait-play");
    }
    PathBuf::from(".krait-play")
}

pub fn active_session_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("active")
}

pub fn socket_path(state_dir: &Path) -> PathBuf {
    active_session_dir(state_dir).join("control.sock")
}

fn find_sibling_or_path(name: &str, dev_rel: &str) -> Option<PathBuf> {
    if let Ok(self_exe) = env::current_exe() {
        if let Some(dir) = self_exe.parent() {
            let sibling = dir.join(name);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    let dev = PathBuf::from(dev_rel);
    if dev.is_file() {
        return Some(dev);
    }
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

pub fn find_krait_run_bin() -> Option<PathBuf> {
    if let Some(v) = env::var_os("KRAIT_RUN_BIN") {
        let p = PathBuf::from(v);
        if p.is_file() {
            return Some(p);
        }
    }
    find_sibling_or_path("krait-run", "target/debug/krait-run")
}

pub fn find_play_shims_dir(explicit: Option<&Path>) -> Option<PathBuf> {
    let check =
        |p: &Path| p.join("xinput1_4.dll").is_file() && p.join("krait-input-bridge.exe").is_file();
    if let Some(p) = explicit {
        return check(p).then(|| p.to_path_buf());
    }
    if let Some(v) = env::var_os("KRAIT_PLAY_SHIMS_DIR") {
        let p = PathBuf::from(v);
        return check(&p).then_some(p);
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let c = dir.join("pe_play_dlls");
            if check(&c) {
                return Some(c);
            }
            if let Some(prefix) = dir.parent() {
                let c = prefix.join("lib/krait/pe-play-shims");
                if check(&c) {
                    return Some(c);
                }
            }
        }
        for anc in exe.ancestors().skip(1).take(4) {
            let c = anc.join("build/pe_play_dlls");
            if check(&c) {
                return Some(c);
            }
        }
    }
    let rel = PathBuf::from("build/pe_play_dlls");
    check(&rel).then_some(rel)
}

fn sanitize_title_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "00000000".to_owned()
    } else {
        cleaned
    }
}

fn detect_title_id(game_path: &Path) -> String {
    let dir = if game_path.is_dir() {
        game_path
    } else {
        game_path.parent().unwrap_or(game_path)
    };
    if let Some(cfg) = find_game_config(dir) {
        if let Ok(xml) = fs::read_to_string(cfg) {
            if let Some(tid) = parse_microsoft_game_config(&xml).title_id {
                return sanitize_title_id(&tid);
            }
        }
    }
    "00000000".to_owned()
}

fn write_json_private<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let data = serde_json::to_vec_pretty(value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(&data)?;
    f.flush()
}

fn validate_kill_pid(pid: u32) -> Option<libc::pid_t> {
    if pid <= 1 || pid > i32::MAX as u32 {
        None
    } else {
        Some(pid as libc::pid_t)
    }
}

fn kill_process_group(pid: u32) {
    let Some(kpid) = validate_kill_pid(pid) else {
        return;
    };
    unsafe {
        let _ = libc::kill(-kpid, libc::SIGKILL);
        let _ = libc::kill(kpid, libc::SIGKILL);
    }
}

fn graceful_stop_process_group(pid: u32, grace: Duration) {
    let Some(kpid) = validate_kill_pid(pid) else {
        return;
    };
    unsafe {
        let _ = libc::kill(-kpid, libc::SIGTERM);
        let _ = libc::kill(kpid, libc::SIGTERM);
    }
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        let alive = unsafe { libc::kill(kpid, 0) == 0 };
        if !alive {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    kill_process_group(pid);
}

fn wait_or_kill_pid(pid: u32, timeout: Duration) {
    let Some(kpid) = validate_kill_pid(pid) else {
        return;
    };
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let alive = unsafe { libc::kill(kpid, 0) == 0 };
        if !alive {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    kill_process_group(pid);
}

fn parse_net_wm_pid(xprop_output: &str) -> Option<u32> {
    for line in xprop_output.lines() {
        if let Some((_, rhs)) = line.split_once('=') {
            if let Ok(pid) = rhs.trim().parse::<u32>() {
                if validate_kill_pid(pid).is_some() {
                    return Some(pid);
                }
            }
        }
    }
    None
}

fn parse_window_ids(xwininfo_output: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for line in xwininfo_output.lines() {
        let trimmed = line.trim();
        if trimmed.contains("\"steam_proton\"") || trimmed.contains("(\"steam_proton\"") {
            if let Some(id) = trimmed.split_whitespace().next() {
                if id.starts_with("0x") {
                    ids.push(id.to_owned());
                }
            }
        }
    }
    ids
}

fn read_proc_starttime(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rparen = stat.rfind(')')?;
    let rest = stat.get(rparen + 1..)?;
    rest.split_whitespace().nth(19)?.parse::<u64>().ok()
}

fn verify_pid_starttime(pid: u32, expected: Option<u64>) -> bool {
    if validate_kill_pid(pid).is_none() {
        return false;
    }
    if let Some(exp) = expected {
        return read_proc_starttime(pid) == Some(exp);
    }
    let my_uid = unsafe { libc::geteuid() };
    fs::metadata(format!("/proc/{pid}"))
        .map(|m| m.uid() == my_uid)
        .unwrap_or(false)
}

fn is_safe_rel_prefix(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

fn proc_matches_prefix(pid: u32, prefix_dir: &Path) -> bool {
    let my_uid = unsafe { libc::geteuid() };
    let Ok(meta) = fs::metadata(format!("/proc/{pid}")) else {
        return false;
    };
    if meta.uid() != my_uid {
        return false;
    }
    let Ok(environ) = fs::read(format!("/proc/{pid}/environ")) else {
        return false;
    };
    let pfx_sub = prefix_dir.join("pfx");
    let targets = [
        prefix_dir.to_path_buf(),
        pfx_sub.clone(),
        fs::canonicalize(prefix_dir).unwrap_or_else(|_| prefix_dir.to_path_buf()),
        fs::canonicalize(&pfx_sub).unwrap_or(pfx_sub),
    ];
    for entry in environ.split(|&b| b == 0) {
        let Ok(kv) = std::str::from_utf8(entry) else {
            continue;
        };
        let val = kv
            .strip_prefix("STEAM_COMPAT_DATA_PATH=")
            .or_else(|| kv.strip_prefix("WINEPREFIX="));
        if let Some(v) = val {
            let vp = Path::new(v);
            let vc = fs::canonicalize(vp).unwrap_or_else(|_| vp.to_path_buf());
            if targets.iter().any(|t| t == vp || t == &vc) {
                return true;
            }
        }
    }
    false
}

fn run_cmd_with_timeout(cmd: &mut Command, timeout: Duration) {
    let Ok(mut child) = cmd.spawn() else {
        return;
    };
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

fn kill_session_proton_windows(prefix_dir: &Path) {
    let Ok(out) = Command::new("xwininfo")
        .args(["-root", "-tree"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return;
    };
    if !out.status.success() {
        return;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for wid in parse_window_ids(&text) {
        if let Ok(xp) = Command::new("xprop")
            .args(["-id", &wid, "_NET_WM_PID"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            if let Some(pid) = parse_net_wm_pid(&String::from_utf8_lossy(&xp.stdout)) {
                if proc_matches_prefix(pid, prefix_dir) {
                    kill_process_group(pid);
                }
            }
        }
    }
}

fn kill_wineserver_for_prefix(runtime: &str, proton_dir: Option<&Path>, prefix_dir: &Path) {
    if !prefix_dir.exists() {
        return;
    }
    if runtime == "proton" {
        if let Some(pdir) = find_proton_dir(proton_dir) {
            let ws = pdir.join("files/bin/wineserver");
            if ws.is_file() {
                for flag in ["-k", "-k9", "-w"] {
                    let mut cmd = Command::new(&ws);
                    cmd.arg(flag)
                        .env("WINEPREFIX", prefix_dir.join("pfx"))
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null());
                    run_cmd_with_timeout(&mut cmd, Duration::from_secs(3));
                }
            }
        }
    } else if runtime == "wine" {
        for flag in ["-k", "-k9"] {
            let mut cmd = Command::new("wineserver");
            cmd.arg(flag)
                .env("WINEPREFIX", prefix_dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            run_cmd_with_timeout(&mut cmd, Duration::from_secs(3));
        }
    }
}

fn cleanup_stale_mem_overlays() {
    let my_uid = unsafe { libc::geteuid() };
    let mut bases = Vec::new();
    if let Some(xdg) = env::var_os("XDG_RUNTIME_DIR") {
        bases.push(PathBuf::from(xdg));
    }
    bases.push(PathBuf::from("/dev/shm"));
    for base in bases {
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("krait-mem-") {
                continue;
            }
            let parts: Vec<&str> = name.split('-').collect();
            let dead = if parts.len() >= 4 {
                if let Ok(pid) = parts[parts.len() - 2].parse::<i32>() {
                    if pid > 1 {
                        if let Ok(meta) = fs::symlink_metadata(entry.path()) {
                            meta.is_dir()
                                && meta.uid() == my_uid
                                && unsafe { libc::kill(pid, 0) } == -1
                                && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if dead {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

pub fn stop_all_sessions(state_dir: &Path, proton_dir: Option<&Path>) -> Result<(), String> {
    let sdir = active_session_dir(state_dir);
    let sock = sdir.join("control.sock");
    if sock.exists() {
        let _ = send_request_with_timeout(&sock, &PlayRequest::Stop, Duration::from_secs(2));
        let deadline = Instant::now() + Duration::from_secs(2);
        while sock.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }
    }

    let meta_path = sdir.join("session.json");
    if let Ok(raw) = fs::read_to_string(&meta_path) {
        if let Ok(meta) = serde_json::from_str::<SessionMeta>(&raw) {
            if let Some(dpid) = meta.daemon_pid {
                if dpid != std::process::id() && verify_pid_starttime(dpid, meta.daemon_starttime) {
                    wait_or_kill_pid(dpid, Duration::from_secs(2));
                }
            }
            if let Some(bpid) = meta.bridge_pid {
                if verify_pid_starttime(bpid, meta.bridge_starttime) {
                    kill_process_group(bpid);
                }
            }
            if let Some(gpid) = meta.game_pid {
                if verify_pid_starttime(gpid, meta.game_starttime) {
                    kill_process_group(gpid);
                }
            }
            if is_safe_rel_prefix(&meta.prefix_rel) {
                let prefix_dir = sdir.join(&meta.prefix_rel);
                kill_wineserver_for_prefix(&meta.runtime, proton_dir, &prefix_dir);
            }
        }
    }

    let _ = fs::remove_file(&meta_path);
    let _ = fs::remove_file(&sock);
    let _ = fs::remove_file(sdir.join("launch_ready.flag"));
    cleanup_stale_mem_overlays();
    Ok(())
}

pub fn clean_state_dir(state_dir: &Path, proton_dir: Option<&Path>) -> Result<(), String> {
    stop_all_sessions(state_dir, proton_dir)?;
    if state_dir.exists() {
        fs::remove_dir_all(state_dir).map_err(|e| {
            format!(
                "failed to remove state directory {}: {e}",
                state_dir.display()
            )
        })?;
    }
    Ok(())
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn absolute_path(p: &Path) -> io::Result<PathBuf> {
    if p.is_absolute() {
        Ok(p.to_path_buf())
    } else {
        Ok(env::current_dir()?.join(p))
    }
}

fn spawn_input_bridge(
    runtime: &str,
    proton_dir: Option<&Path>,
    prefix_dir: &Path,
    bridge_exe: &Path,
    cmd_path: &Path,
    ack_path: &Path,
    log_file: &File,
) -> Result<Option<Child>, String> {
    if runtime != "proton" && runtime != "wine" {
        return Ok(None);
    }
    let wine_cmd_path = to_wine_z_path(cmd_path);
    let wine_ack_path = to_wine_z_path(ack_path);
    let out_log = log_file
        .try_clone()
        .map_err(|e| format!("failed to clone bridge log handle: {e}"))?;
    let err_log = log_file
        .try_clone()
        .map_err(|e| format!("failed to clone bridge log handle: {e}"))?;

    let mut cmd = if runtime == "proton" {
        let pdir = find_proton_dir(proton_dir).ok_or("Proton directory not found")?;
        let steam_dir = find_steam_client_dir();
        let mut c = Command::new(pdir.join("proton"));
        c.arg("run")
            .arg(bridge_exe)
            .env("STEAM_COMPAT_DATA_PATH", prefix_dir)
            .env("STEAM_COMPAT_CLIENT_INSTALL_PATH", steam_dir)
            .env("STEAM_COMPAT_APP_ID", "0");
        c
    } else {
        let mut c = Command::new("wine");
        c.arg(bridge_exe).env("WINEPREFIX", prefix_dir);
        c
    };

    cmd.env("KRAIT_BRIDGE_CMD_FILE", wine_cmd_path)
        .env("KRAIT_BRIDGE_ACK_FILE", wine_ack_path)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out_log))
        .stderr(Stdio::from(err_log))
        .process_group(0);

    let child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn krait-input-bridge.exe: {e}"))?;
    Ok(Some(child))
}

struct DaemonState {
    started_at: Instant,
    runtime: String,
    title_id: String,
    frames_dir: PathBuf,
    frame_counter: u64,
    prev_thumb: Option<Vec<u8>>,
    gamepad: GamepadStateFile,
    bridge: BridgeClient,
    game_child: Option<Child>,
    bridge_child: Option<Child>,
    bridge_ready: bool,
}

fn sleep_interruptible(ms: u64) {
    let clamped = ms.min(MAX_WAIT_MS);
    let Some(deadline) = Instant::now().checked_add(Duration::from_millis(clamped)) else {
        return;
    };
    while !STOP_SIGNAL.load(Ordering::SeqCst) {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let step = Duration::from_millis(25).min(deadline - now);
        thread::sleep(step);
    }
}

impl DaemonState {
    fn refresh_children(&mut self) {
        if let Some(ref mut ch) = self.game_child {
            if let Ok(Some(_)) = ch.try_wait() {
                self.game_child = None;
            }
        }
        if let Some(ref mut ch) = self.bridge_child {
            if let Ok(Some(_)) = ch.try_wait() {
                self.bridge_child = None;
                self.bridge_ready = false;
            }
        }
        if !self.bridge_ready && self.bridge.latest_ack().is_some() {
            self.bridge_ready = true;
        }
    }

    fn status(&mut self) -> SessionStatus {
        self.refresh_children();
        SessionStatus {
            alive: self.game_child.is_some(),
            runtime: self.runtime.clone(),
            title_id: self.title_id.clone(),
            bridge_ready: self.bridge_ready,
            game_pid: self.game_child.as_ref().map(Child::id),
            bridge_pid: self.bridge_child.as_ref().map(Child::id),
            packet_number: self.gamepad.state().packet_number,
            uptime_secs: self.started_at.elapsed().as_secs_f64(),
        }
    }

    fn handle_request(&mut self, req: PlayRequest) -> (PlayResponse, bool) {
        self.refresh_children();
        let bridge_wait = Duration::from_millis(900);
        match req {
            PlayRequest::Status => {
                let st = self.status();
                let mut resp = PlayResponse::ok("status");
                resp.status = Some(st);
                (resp, false)
            }
            PlayRequest::Focus => match self.bridge.focus(bridge_wait) {
                Ok(Some(ack)) if ack.status == "OK" => (
                    PlayResponse::ok(format!(
                        "{} rect=({}, {}, {}x{})",
                        ack.status, ack.x, ack.y, ack.w, ack.h
                    )),
                    false,
                ),
                Ok(Some(ack)) => (
                    PlayResponse::err(format!("input bridge rejected focus: {}", ack.status)),
                    false,
                ),
                Ok(None) => (PlayResponse::err("input bridge focus timed out"), false),
                Err(e) => (PlayResponse::err(e.to_string()), false),
            },
            PlayRequest::Wait { ms } => {
                let clamped = ms.min(MAX_WAIT_MS);
                sleep_interruptible(clamped);
                (PlayResponse::ok(format!("waited {clamped}ms")), false)
            }
            PlayRequest::PadTap { button, hold_ms } => match parse_button(&button) {
                Ok(mask) => {
                    let hold = hold_ms.clamp(16, MAX_HOLD_MS);
                    let s = self.gamepad.state_mut();
                    s.buttons |= mask;
                    s.packet_number = s.packet_number.wrapping_add(1);
                    if let Err(e) = self.gamepad.flush() {
                        return (PlayResponse::err(e.to_string()), false);
                    }
                    sleep_interruptible(hold);
                    let s2 = self.gamepad.state_mut();
                    s2.buttons &= !mask;
                    s2.packet_number = s2.packet_number.wrapping_add(1);
                    if let Err(e) = self.gamepad.flush() {
                        return (PlayResponse::err(e.to_string()), false);
                    }
                    (
                        PlayResponse::ok(format!("pad_tap {button} ({hold}ms)")),
                        false,
                    )
                }
                Err(e) => (PlayResponse::err(e), false),
            },
            PlayRequest::PadHold { button } => match parse_button(&button) {
                Ok(mask) => {
                    let s = self.gamepad.state_mut();
                    s.buttons |= mask;
                    s.packet_number = s.packet_number.wrapping_add(1);
                    match self.gamepad.flush() {
                        Ok(()) => (PlayResponse::ok(format!("pad_hold {button}")), false),
                        Err(e) => (PlayResponse::err(e.to_string()), false),
                    }
                }
                Err(e) => (PlayResponse::err(e), false),
            },
            PlayRequest::PadRelease { button } => match parse_button(&button) {
                Ok(mask) => {
                    let s = self.gamepad.state_mut();
                    s.buttons &= !mask;
                    s.packet_number = s.packet_number.wrapping_add(1);
                    match self.gamepad.flush() {
                        Ok(()) => (PlayResponse::ok(format!("pad_release {button}")), false),
                        Err(e) => (PlayResponse::err(e.to_string()), false),
                    }
                }
                Err(e) => (PlayResponse::err(e), false),
            },
            PlayRequest::PadStick { stick, x, y } => match parse_stick(&stick) {
                Ok(st) => {
                    self.gamepad.state_mut().set_stick(st, x, y);
                    match self.gamepad.flush() {
                        Ok(()) => (
                            PlayResponse::ok(format!("pad_stick {stick} ({x:.2}, {y:.2})")),
                            false,
                        ),
                        Err(e) => (PlayResponse::err(e.to_string()), false),
                    }
                }
                Err(e) => (PlayResponse::err(e), false),
            },
            PlayRequest::PadTrigger { trigger, value } => match parse_trigger(&trigger) {
                Ok(tr) => {
                    self.gamepad.state_mut().set_trigger(tr, value);
                    match self.gamepad.flush() {
                        Ok(()) => (
                            PlayResponse::ok(format!("pad_trigger {trigger} {value:.2}")),
                            false,
                        ),
                        Err(e) => (PlayResponse::err(e.to_string()), false),
                    }
                }
                Err(e) => (PlayResponse::err(e), false),
            },
            PlayRequest::PadReset => {
                self.gamepad.state_mut().reset_inputs();
                match self.gamepad.flush() {
                    Ok(()) => (PlayResponse::ok("pad_reset"), false),
                    Err(e) => (PlayResponse::err(e.to_string()), false),
                }
            }
            PlayRequest::KeyTap { key, hold_ms } => match parse_vk(&key) {
                Ok(vk) => {
                    let hold = hold_ms.clamp(10, MAX_HOLD_MS) as u32;
                    match self.bridge.key_tap(vk, hold, bridge_wait) {
                        Ok(Some(ack)) if ack.status == "OK" => {
                            (PlayResponse::ok(format!("key_tap {key} ({hold}ms)")), false)
                        }
                        Ok(Some(ack)) => (
                            PlayResponse::err(format!(
                                "input bridge rejected key_tap: {}",
                                ack.status
                            )),
                            false,
                        ),
                        Ok(None) => (PlayResponse::err("input bridge key_tap timed out"), false),
                        Err(e) => (PlayResponse::err(e.to_string()), false),
                    }
                }
                Err(e) => (PlayResponse::err(e), false),
            },
            PlayRequest::KeyHold { key } => match parse_vk(&key) {
                Ok(vk) => match self.bridge.key_down(vk, bridge_wait) {
                    Ok(Some(ack)) if ack.status == "OK" => {
                        (PlayResponse::ok(format!("key_hold {key}")), false)
                    }
                    Ok(Some(ack)) => (
                        PlayResponse::err(format!(
                            "input bridge rejected key_hold: {}",
                            ack.status
                        )),
                        false,
                    ),
                    Ok(None) => (PlayResponse::err("input bridge key_hold timed out"), false),
                    Err(e) => (PlayResponse::err(e.to_string()), false),
                },
                Err(e) => (PlayResponse::err(e), false),
            },
            PlayRequest::KeyRelease { key } => match parse_vk(&key) {
                Ok(vk) => match self.bridge.key_up(vk, bridge_wait) {
                    Ok(Some(ack)) if ack.status == "OK" => {
                        (PlayResponse::ok(format!("key_release {key}")), false)
                    }
                    Ok(Some(ack)) => (
                        PlayResponse::err(format!(
                            "input bridge rejected key_release: {}",
                            ack.status
                        )),
                        false,
                    ),
                    Ok(None) => (
                        PlayResponse::err("input bridge key_release timed out"),
                        false,
                    ),
                    Err(e) => (PlayResponse::err(e.to_string()), false),
                },
                Err(e) => (PlayResponse::err(e), false),
            },
            PlayRequest::MouseMove { x, y } => match self.bridge.mouse_move(x, y, bridge_wait) {
                Ok(Some(ack)) if ack.status == "OK" => (
                    PlayResponse::ok(format!("mouse_move ({}, {})", ack.x, ack.y)),
                    false,
                ),
                Ok(Some(ack)) => (
                    PlayResponse::err(format!("input bridge rejected mouse_move: {}", ack.status)),
                    false,
                ),
                Ok(None) => (
                    PlayResponse::err("input bridge mouse_move timed out"),
                    false,
                ),
                Err(e) => (PlayResponse::err(e.to_string()), false),
            },
            PlayRequest::MouseClick {
                x,
                y,
                button,
                hold_ms,
            } => match parse_mouse_button(&button) {
                Ok(btn) => {
                    let hold = hold_ms.clamp(10, MAX_HOLD_MS) as u32;
                    match self.bridge.mouse_click(x, y, btn, hold, bridge_wait) {
                        Ok(Some(ack)) if ack.status == "OK" => (
                            PlayResponse::ok(format!(
                                "mouse_click {button} at ({}, {})",
                                ack.x, ack.y
                            )),
                            false,
                        ),
                        Ok(Some(ack)) => (
                            PlayResponse::err(format!(
                                "input bridge rejected mouse_click: {}",
                                ack.status
                            )),
                            false,
                        ),
                        Ok(None) => (
                            PlayResponse::err("input bridge mouse_click timed out"),
                            false,
                        ),
                        Err(e) => (PlayResponse::err(e.to_string()), false),
                    }
                }
                Err(e) => (PlayResponse::err(e), false),
            },
            PlayRequest::Capture {
                name,
                grid,
                mode,
                format,
                max_width,
            } => {
                self.frame_counter += 1;
                let base_name = name.unwrap_or_else(|| format!("frame_{:04}", self.frame_counter));
                let safe: String = base_name
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                    .collect();
                let stem = if safe.is_empty() {
                    format!("frame_{:04}", self.frame_counter)
                } else {
                    safe
                };
                let effective_format = if grid { CaptureFormat::Png } else { format };
                let out_path = self
                    .frames_dir
                    .join(format!("{stem}.{}", effective_format.extension()));
                let actual_format =
                    match capture_screen_with_format(&out_path, mode, effective_format) {
                        Ok(f) => f,
                        Err(e) => return (PlayResponse::err(e), false),
                    };
                let actual_path = if actual_format != effective_format {
                    out_path.with_extension(actual_format.extension())
                } else {
                    out_path
                };
                let analyzed = match actual_format {
                    CaptureFormat::Ppm => {
                        analyze_ppm(&actual_path, self.prev_thumb.as_deref(), max_width)
                    }
                    CaptureFormat::Png => {
                        analyze_png_with_resize(&actual_path, self.prev_thumb.as_deref(), max_width)
                    }
                };
                match analyzed {
                    Ok((mut stats, thumb)) => {
                        self.prev_thumb = Some(thumb);
                        if grid && actual_format == CaptureFormat::Png {
                            let grid_path = self.frames_dir.join(format!("{stem}_grid.png"));
                            if render_grid_overlay(&actual_path, &grid_path).is_ok() {
                                stats.grid_path = Some(grid_path.to_string_lossy().into_owned());
                            }
                        }
                        let mut resp = PlayResponse::ok(stats.path.clone());
                        resp.frame = Some(stats);
                        (resp, false)
                    }
                    Err(e) => (PlayResponse::err(e), false),
                }
            }
            PlayRequest::Stop => (PlayResponse::ok("stopping"), true),
        }
    }
}

pub fn run_daemon(mut cfg: StartConfig) -> Result<(), String> {
    STOP_SIGNAL.store(false, Ordering::SeqCst);
    unsafe {
        libc::signal(libc::SIGTERM, handle_stop_signal as *const () as usize);
        libc::signal(libc::SIGINT, handle_stop_signal as *const () as usize);
    }

    cfg.state_dir = absolute_path(&cfg.state_dir).map_err(|e| e.to_string())?;
    cfg.game_path = absolute_path(&cfg.game_path).map_err(|e| e.to_string())?;
    if let Some(p) = cfg.proton_dir.take() {
        cfg.proton_dir = Some(absolute_path(&p).map_err(|e| e.to_string())?);
    }
    if let Some(p) = cfg.play_shims_dir.take() {
        cfg.play_shims_dir = Some(absolute_path(&p).map_err(|e| e.to_string())?);
    }

    stop_all_sessions(&cfg.state_dir, cfg.proton_dir.as_deref())?;

    let abs_sdir = active_session_dir(&cfg.state_dir);
    let frames_dir = abs_sdir.join("frames");
    let runtime_data = abs_sdir.join("runtime_data");
    fs::create_dir_all(&frames_dir)
        .map_err(|e| format!("failed to create {}: {e}", frames_dir.display()))?;
    fs::create_dir_all(&runtime_data)
        .map_err(|e| format!("failed to create {}: {e}", runtime_data.display()))?;
    fs::set_permissions(&abs_sdir, fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("failed to secure session dir: {e}"))?;

    let krait_run = find_krait_run_bin()
        .ok_or("krait-run binary not found (build workspace or set KRAIT_RUN_BIN)")?;
    let play_shims = find_play_shims_dir(cfg.play_shims_dir.as_deref()).ok_or(
        "playtest PE shims not found (build CMake target krait_pe_play_shims or set KRAIT_PLAY_SHIMS_DIR)",
    )?;

    let gamepad_path = abs_sdir.join("gamepad_state.bin");
    let ready_path = abs_sdir.join("launch_ready.flag");
    let cmd_path = abs_sdir.join("bridge_cmd.txt");
    let ack_path = abs_sdir.join("bridge_ack.txt");
    let sock_path = abs_sdir.join("control.sock");
    let game_log_path = abs_sdir.join("game.log");
    let bridge_log_path = abs_sdir.join("bridge.log");
    let meta_path = abs_sdir.join("session.json");
    let _ = fs::remove_file(&ready_path);

    let gamepad = GamepadStateFile::create(&gamepad_path, KpgState::default())
        .map_err(|e| format!("failed to create gamepad state file: {e}"))?;
    let bridge = BridgeClient::create(cmd_path.clone(), ack_path.clone())
        .map_err(|e| format!("failed to create bridge files: {e}"))?;

    let title_id = detect_title_id(&cfg.game_path);
    let prefix_rel = format!("runtime_data/prefixes/{title_id}");
    let prefix_dir = abs_sdir.join(&prefix_rel);

    let game_log = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&game_log_path)
        .map_err(|e| format!("failed to open game log: {e}"))?;
    let game_log_err = game_log.try_clone().map_err(|e| e.to_string())?;
    let bridge_log = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&bridge_log_path)
        .map_err(|e| format!("failed to open bridge log: {e}"))?;

    let _ = fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path)
        .map_err(|e| format!("failed to bind {}: {e}", sock_path.display()))?;
    fs::set_permissions(&sock_path, fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("failed to secure {}: {e}", sock_path.display()))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("failed to set socket non-blocking: {e}"))?;

    let mut game_cmd = Command::new(&krait_run);
    game_cmd
        .arg(&cfg.game_path)
        .arg(format!("--runtime={}", cfg.runtime))
        .arg("--data-dir")
        .arg(&runtime_data)
        .arg("--extra-pe-shims-dir")
        .arg(&play_shims);
    if cfg.online {
        game_cmd.arg("--online");
    }
    if let Some(ref pdir) = cfg.proton_dir {
        game_cmd.arg("--proton-dir").arg(pdir);
    }
    for extra in &cfg.extra_args {
        game_cmd.arg(extra);
    }
    let gamepad_state_env = if matches!(cfg.runtime.as_str(), "proton" | "wine") {
        to_wine_z_path(&gamepad_path)
    } else {
        gamepad_path.to_string_lossy().into_owned()
    };
    game_cmd
        .env("KRAIT_GAMEPAD_STATE_FILE", gamepad_state_env)
        .env("KRAIT_LAUNCH_READY_FILE", &ready_path)
        .stdin(Stdio::null())
        .stdout(Stdio::from(game_log))
        .stderr(Stdio::from(game_log_err))
        .process_group(0);

    let game_child = game_cmd.spawn().map_err(|e| {
        let _ = fs::remove_file(&sock_path);
        format!("failed to spawn krait-run: {e}")
    })?;
    let game_pid = game_child.id();
    let daemon_pid = std::process::id();

    let mut meta = SessionMeta {
        title_id: title_id.clone(),
        runtime: cfg.runtime.clone(),
        prefix_rel: prefix_rel.clone(),
        game_pid: Some(game_pid),
        bridge_pid: None,
        daemon_pid: Some(daemon_pid),
        game_starttime: read_proc_starttime(game_pid),
        bridge_starttime: None,
        daemon_starttime: read_proc_starttime(daemon_pid),
        started_epoch: unix_now_secs(),
    };
    let _ = write_json_private(&meta_path, &meta);

    let mut daemon = DaemonState {
        started_at: Instant::now(),
        runtime: cfg.runtime.clone(),
        title_id,
        frames_dir,
        frame_counter: 0,
        prev_thumb: None,
        gamepad,
        bridge,
        game_child: Some(game_child),
        bridge_child: None,
        bridge_ready: false,
    };

    let mut bridge_spawn_attempted = cfg.no_bridge;
    let mut launch_ready_at: Option<Instant> = None;
    let bridge_exe = play_shims.join("krait-input-bridge.exe");

    let mut should_stop = false;
    while !should_stop && !STOP_SIGNAL.load(Ordering::SeqCst) {
        daemon.refresh_children();
        if !bridge_spawn_attempted && daemon.game_child.is_some() {
            if launch_ready_at.is_none() && ready_path.is_file() {
                launch_ready_at = Some(Instant::now());
            }
            if launch_ready_at.is_some_and(|t| t.elapsed() >= Duration::from_millis(1500)) {
                bridge_spawn_attempted = true;
                if let Ok(Some(ch)) = spawn_input_bridge(
                    &cfg.runtime,
                    cfg.proton_dir.as_deref(),
                    &prefix_dir,
                    &bridge_exe,
                    &cmd_path,
                    &ack_path,
                    &bridge_log,
                ) {
                    let bpid = ch.id();
                    meta.bridge_pid = Some(bpid);
                    meta.bridge_starttime = read_proc_starttime(bpid);
                    let _ = write_json_private(&meta_path, &meta);
                    daemon.bridge_child = Some(ch);
                }
            }
        }

        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                match read_request(&stream) {
                    Some(Ok(req)) => {
                        let (resp, stop) = daemon.handle_request(req);
                        write_response(&stream, &resp);
                        if stop {
                            should_stop = true;
                        }
                    }
                    Some(Err(msg)) => {
                        write_response(&stream, &PlayResponse::err(msg));
                    }
                    None => {}
                }
            }
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(25));
            }
        }
    }

    daemon.gamepad.state_mut().reset_inputs();
    let _ = daemon.gamepad.flush();
    let _ = daemon.bridge.quit();
    thread::sleep(Duration::from_millis(120));

    if let Some(ref mut ch) = daemon.bridge_child {
        graceful_stop_process_group(ch.id(), Duration::from_millis(1500));
        let _ = ch.wait();
    }
    if let Some(ref mut ch) = daemon.game_child {
        graceful_stop_process_group(ch.id(), Duration::from_millis(1500));
        let _ = ch.wait();
    }
    kill_wineserver_for_prefix(&cfg.runtime, cfg.proton_dir.as_deref(), &prefix_dir);
    kill_session_proton_windows(&prefix_dir);
    let _ = fs::remove_file(&sock_path);
    let _ = fs::remove_file(&ready_path);
    let _ = fs::remove_file(&meta_path);
    cleanup_stale_mem_overlays();
    Ok(())
}

const MAX_REQUEST_BYTES: u64 = 64 * 1024;

fn read_request(stream: &UnixStream) -> Option<Result<PlayRequest, String>> {
    use std::io::Read;
    let reader = BufReader::new(stream);
    let mut line = String::new();
    let read = match reader.take(MAX_REQUEST_BYTES + 1).read_line(&mut line) {
        Ok(n) => n,
        Err(_) => return Some(Err("invalid request".to_owned())),
    };
    if read == 0 || line.trim().is_empty() {
        return None;
    }
    if read as u64 > MAX_REQUEST_BYTES {
        return Some(Err("request exceeds maximum size".to_owned()));
    }
    Some(serde_json::from_str(&line).map_err(|_| "invalid request".to_owned()))
}

fn write_response(mut stream: &UnixStream, resp: &PlayResponse) {
    if let Ok(bytes) = serde_json::to_vec(resp) {
        let _ = stream.write_all(&bytes);
        let _ = stream.write_all(b"\n");
        let _ = stream.flush();
    }
}

pub fn start_session(mut cfg: StartConfig) -> Result<SessionStatus, String> {
    cfg.state_dir = absolute_path(&cfg.state_dir).map_err(|e| e.to_string())?;
    cfg.game_path = absolute_path(&cfg.game_path).map_err(|e| e.to_string())?;
    if let Some(p) = cfg.proton_dir.take() {
        cfg.proton_dir = Some(absolute_path(&p).map_err(|e| e.to_string())?);
    }
    if let Some(p) = cfg.play_shims_dir.take() {
        cfg.play_shims_dir = Some(absolute_path(&p).map_err(|e| e.to_string())?);
    }
    if !cfg.game_path.exists() {
        return Err(format!(
            "game path does not exist: {}",
            cfg.game_path.display()
        ));
    }
    stop_all_sessions(&cfg.state_dir, cfg.proton_dir.as_deref())?;

    let sdir = active_session_dir(&cfg.state_dir);
    fs::create_dir_all(&sdir).map_err(|e| format!("failed to create {}: {e}", sdir.display()))?;
    let daemon_log_path = sdir.join("daemon.log");
    let daemon_log = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&daemon_log_path)
        .map_err(|e| format!("failed to open daemon log: {e}"))?;
    let daemon_err = daemon_log.try_clone().map_err(|e| e.to_string())?;

    let self_exe = env::current_exe().map_err(|e| format!("failed to resolve current exe: {e}"))?;
    let mut cmd = Command::new(self_exe);
    cmd.arg("daemon")
        .arg(&cfg.game_path)
        .arg(format!("--runtime={}", cfg.runtime))
        .arg("--state-dir")
        .arg(&cfg.state_dir);
    if cfg.online {
        cmd.arg("--online");
    }
    if cfg.no_bridge {
        cmd.arg("--no-bridge");
    }
    if let Some(ref pdir) = cfg.proton_dir {
        cmd.arg("--proton-dir").arg(pdir);
    }
    if let Some(ref sshims) = cfg.play_shims_dir {
        cmd.arg("--play-shims-dir").arg(sshims);
    }
    if !cfg.extra_args.is_empty() {
        cmd.arg("--");
        for extra in &cfg.extra_args {
            cmd.arg(extra);
        }
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::from(daemon_log))
        .stderr(Stdio::from(daemon_err))
        .process_group(0);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to start krait-play daemon: {e}"))?;

    let sock = socket_path(&cfg.state_dir);
    let sock_deadline = Instant::now() + Duration::from_secs(15);
    while !sock.exists() && Instant::now() < sock_deadline {
        if let Ok(Some(exit)) = child.try_wait() {
            let log_tail = fs::read_to_string(&daemon_log_path).unwrap_or_default();
            return Err(format!("daemon exited early ({exit}): {log_tail}"));
        }
        thread::sleep(Duration::from_millis(100));
    }
    if !sock.exists() {
        kill_process_group(child.id());
        let _ = child.kill();
        let _ = child.wait();
        return Err("timed out waiting for krait-play control socket".to_owned());
    }

    if cfg.wait_ready_secs > 0 {
        thread::sleep(Duration::from_secs(cfg.wait_ready_secs));
    }

    let resp = send_request_with_timeout(&sock, &PlayRequest::Status, Duration::from_secs(10))?;
    resp.status.ok_or_else(|| {
        resp.message
            .unwrap_or_else(|| "daemon returned no status".to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_meta_contains_only_sanitized_fields() {
        let meta = SessionMeta {
            title_id: "12345678".to_owned(),
            runtime: "proton".to_owned(),
            prefix_rel: "runtime_data/prefixes/12345678".to_owned(),
            game_pid: Some(42),
            bridge_pid: Some(43),
            daemon_pid: Some(41),
            game_starttime: None,
            bridge_starttime: None,
            daemon_starttime: None,
            started_epoch: 1000,
        };
        let json = serde_json::to_string(&meta).unwrap();
        assert!(json.contains("\"title_id\":\"12345678\""));
        assert!(!json.contains("SampleGame"));
        assert!(!json.contains("/root"));
        let legacy: SessionMeta = serde_json::from_str(
            r#"{"title_id":"12345678","runtime":"proton","prefix_rel":"runtime_data/prefixes/12345678","game_pid":42,"bridge_pid":null,"started_epoch":1000}"#,
        )
        .unwrap();
        assert_eq!(legacy.daemon_pid, None);
    }

    #[test]
    fn validates_kill_pids_and_sanitizes_title_ids() {
        assert_eq!(validate_kill_pid(0), None);
        assert_eq!(validate_kill_pid(1), None);
        assert_eq!(validate_kill_pid(u32::MAX), None);
        assert_eq!(validate_kill_pid((i32::MAX as u32) + 1), None);
        assert_eq!(validate_kill_pid(42), Some(42));
        assert_eq!(parse_net_wm_pid("_NET_WM_PID(CARDINAL) = 1\n"), None);
        assert_eq!(
            parse_net_wm_pid("_NET_WM_PID(CARDINAL) = 4294967295\n"),
            None
        );

        assert_eq!(sanitize_title_id("../../etc"), "etc");
        assert_eq!(sanitize_title_id(".."), "00000000");
        assert_eq!(sanitize_title_id("."), "00000000");
        assert_eq!(sanitize_title_id("///"), "00000000");
        assert_eq!(sanitize_title_id("4B52-4149_a"), "4B52-4149_a");
    }

    #[test]
    fn read_request_rejects_invalid_and_oversized_payloads() {
        let (a, mut b) = UnixStream::pair().unwrap();
        b.write_all(b"{bad json\n").unwrap();
        drop(b);
        assert!(matches!(read_request(&a), Some(Err(m)) if m == "invalid request"));

        let (a, mut b) = UnixStream::pair().unwrap();
        let big = vec![b'x'; (MAX_REQUEST_BYTES as usize) + 16];
        thread::spawn(move || {
            let _ = b.write_all(&big);
        });
        assert!(matches!(read_request(&a), Some(Err(m)) if m.contains("maximum size")));
    }

    #[test]
    fn absolute_path_resolves_relative_state_dir() {
        let resolved = absolute_path(Path::new(".krait-play")).unwrap();
        assert!(resolved.is_absolute());
        assert!(resolved.ends_with(".krait-play"));
    }

    #[test]
    fn parses_x11_steam_proton_window_ids_and_pids() {
        let tree = r#"
     0x3600003 "SampleTitle": ("steam_proton" "steam_proton")  1920x1080+0+0
     0x4200001 "OtherApp": ("other" "Other")  800x600+0+0
     0x3800009 (has no name): ("steam_proton" "steam_proton")  640x480+0+0
"#;
        assert_eq!(
            parse_window_ids(tree),
            vec!["0x3600003".to_owned(), "0x3800009".to_owned()]
        );
        assert_eq!(
            parse_net_wm_pid("_NET_WM_PID(CARDINAL) = 12345\n"),
            Some(12345)
        );
        assert_eq!(parse_net_wm_pid("_NET_WM_PID:  not found.\n"), None);
        assert_eq!(parse_net_wm_pid("_NET_WM_PID(CARDINAL) = 0\n"), None);
    }

    #[test]
    fn verifies_proc_starttime_safe_prefix_and_prefix_scoping() {
        let me = std::process::id();
        let st = read_proc_starttime(me);
        assert!(st.is_some());
        assert!(verify_pid_starttime(me, st));
        assert!(!verify_pid_starttime(me, st.map(|v| v.wrapping_add(1))));
        assert!(is_safe_rel_prefix("runtime_data/prefixes/12345678"));
        assert!(!is_safe_rel_prefix("../escape"));
        assert!(!is_safe_rel_prefix("/abs/path"));
        assert!(!is_safe_rel_prefix(""));
        assert!(!proc_matches_prefix(
            me,
            Path::new("/nonexistent/krait/pfx")
        ));
    }
}
