// SPDX-License-Identifier: GPL-3.0-only

use crate::capture::{CaptureFormat, CaptureMode, FrameStats};
use crate::protocol::{send_request, PlayRequest};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playbook {
    #[serde(default)]
    pub name: String,
    pub steps: Vec<PlayStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PlayStep {
    Wait {
        ms: u64,
    },
    Focus,
    Capture {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        grid: bool,
        #[serde(default)]
        mode: CaptureMode,
    },
    WaitNonBlack {
        #[serde(default = "default_timeout_ms")]
        timeout_ms: u64,
        #[serde(default = "default_poll_ms")]
        poll_ms: u64,
        #[serde(default)]
        mode: CaptureMode,
    },
    WaitFrameChange {
        #[serde(default = "default_threshold")]
        threshold: f32,
        #[serde(default = "default_timeout_ms")]
        timeout_ms: u64,
        #[serde(default = "default_poll_ms")]
        poll_ms: u64,
        #[serde(default)]
        mode: CaptureMode,
    },
    PadTap {
        button: String,
        #[serde(default = "default_hold_ms")]
        hold_ms: u64,
    },
    PadHold {
        button: String,
    },
    PadRelease {
        button: String,
    },
    PadStick {
        stick: String,
        x: f32,
        y: f32,
    },
    PadTrigger {
        trigger: String,
        value: f32,
    },
    PadReset,
    KeyTap {
        key: String,
        #[serde(default = "default_hold_ms")]
        hold_ms: u64,
    },
    KeyHold {
        key: String,
    },
    KeyRelease {
        key: String,
    },
    MouseMove {
        x: f32,
        y: f32,
    },
    MouseClick {
        x: f32,
        y: f32,
        #[serde(default = "default_mouse_btn")]
        button: String,
        #[serde(default = "default_hold_ms")]
        hold_ms: u64,
    },
    AssertAlive,
    Repeat {
        count: u32,
        steps: Vec<PlayStep>,
    },
}

fn default_timeout_ms() -> u64 {
    15_000
}

fn default_poll_ms() -> u64 {
    500
}

fn default_threshold() -> f32 {
    0.04
}

fn default_hold_ms() -> u64 {
    100
}

fn default_mouse_btn() -> String {
    "left".to_owned()
}

pub fn load_playbook(path: &Path) -> Result<Playbook, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read playbook {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("invalid playbook JSON {}: {e}", path.display()))
}

pub fn run_playbook(sock: &Path, pb: &Playbook) -> Result<usize, String> {
    run_steps(sock, &pb.steps)
}

fn require_ok(
    resp: crate::protocol::PlayResponse,
    action: &str,
) -> Result<crate::protocol::PlayResponse, String> {
    if resp.ok {
        Ok(resp)
    } else {
        Err(resp.message.unwrap_or_else(|| format!("{action} failed")))
    }
}

fn run_steps(sock: &Path, steps: &[PlayStep]) -> Result<usize, String> {
    run_steps_inner(sock, steps, 0)
}

const MAX_REPEAT_DEPTH: usize = 32;
const MAX_WAIT_MS: u64 = 300_000;
const MAX_POLL_TIMEOUT_MS: u64 = 86_400_000;
const MAX_AUTOPLAY_SECS: u64 = 86_400;

fn run_steps_inner(sock: &Path, steps: &[PlayStep], depth: usize) -> Result<usize, String> {
    if depth > MAX_REPEAT_DEPTH {
        return Err(format!(
            "playbook repeat nesting exceeds maximum depth ({MAX_REPEAT_DEPTH})"
        ));
    }
    let mut executed = 0usize;
    for step in steps {
        match step {
            PlayStep::Wait { ms } => {
                thread::sleep(Duration::from_millis((*ms).min(MAX_WAIT_MS)));
            }
            PlayStep::Focus => {
                let r = send_request(sock, &PlayRequest::Focus)?;
                require_ok(r, "focus")?;
            }
            PlayStep::Capture { name, grid, mode } => {
                let r = send_request(
                    sock,
                    &PlayRequest::Capture {
                        name: name.clone(),
                        grid: *grid,
                        mode: *mode,
                        format: CaptureFormat::Png,
                        max_width: None,
                    },
                )?;
                require_ok(r, "capture")?;
            }
            PlayStep::WaitNonBlack {
                timeout_ms,
                poll_ms,
                mode,
            } => {
                let capped = (*timeout_ms).min(MAX_POLL_TIMEOUT_MS);
                let deadline = Instant::now()
                    .checked_add(Duration::from_millis(capped))
                    .ok_or("wait_non_black timeout overflow")?;
                let mut ready = false;
                while Instant::now() < deadline {
                    let r = require_ok(
                        send_request(
                            sock,
                            &PlayRequest::Capture {
                                name: Some("poll_non_black".to_owned()),
                                grid: false,
                                mode: *mode,
                                format: CaptureFormat::Ppm,
                                max_width: Some(320),
                            },
                        )?,
                        "capture",
                    )?;
                    if let Some(frame) = r.frame {
                        if !frame.is_near_black {
                            ready = true;
                            break;
                        }
                    }
                    thread::sleep(Duration::from_millis((*poll_ms).clamp(100, MAX_WAIT_MS)));
                }
                if !ready {
                    return Err(format!(
                        "timed out waiting for non-black frame ({timeout_ms}ms)"
                    ));
                }
            }
            PlayStep::WaitFrameChange {
                threshold,
                timeout_ms,
                poll_ms,
                mode,
            } => {
                let capped = (*timeout_ms).min(MAX_POLL_TIMEOUT_MS);
                let deadline = Instant::now()
                    .checked_add(Duration::from_millis(capped))
                    .ok_or("wait_frame_change timeout overflow")?;
                let mut changed = false;
                while Instant::now() < deadline {
                    let r = require_ok(
                        send_request(
                            sock,
                            &PlayRequest::Capture {
                                name: Some("poll_change".to_owned()),
                                grid: false,
                                mode: *mode,
                                format: CaptureFormat::Ppm,
                                max_width: Some(320),
                            },
                        )?,
                        "capture",
                    )?;
                    if let Some(frame) = r.frame {
                        if frame.motion_delta.is_some_and(|d| d >= *threshold) {
                            changed = true;
                            break;
                        }
                    }
                    thread::sleep(Duration::from_millis((*poll_ms).clamp(100, MAX_WAIT_MS)));
                }
                if !changed {
                    return Err(format!(
                        "timed out waiting for frame change ({timeout_ms}ms)"
                    ));
                }
            }
            PlayStep::PadTap { button, hold_ms } => {
                require_ok(
                    send_request(
                        sock,
                        &PlayRequest::PadTap {
                            button: button.clone(),
                            hold_ms: *hold_ms,
                        },
                    )?,
                    "pad_tap",
                )?;
            }
            PlayStep::PadHold { button } => {
                require_ok(
                    send_request(
                        sock,
                        &PlayRequest::PadHold {
                            button: button.clone(),
                        },
                    )?,
                    "pad_hold",
                )?;
            }
            PlayStep::PadRelease { button } => {
                require_ok(
                    send_request(
                        sock,
                        &PlayRequest::PadRelease {
                            button: button.clone(),
                        },
                    )?,
                    "pad_release",
                )?;
            }
            PlayStep::PadStick { stick, x, y } => {
                require_ok(
                    send_request(
                        sock,
                        &PlayRequest::PadStick {
                            stick: stick.clone(),
                            x: *x,
                            y: *y,
                        },
                    )?,
                    "pad_stick",
                )?;
            }
            PlayStep::PadTrigger { trigger, value } => {
                require_ok(
                    send_request(
                        sock,
                        &PlayRequest::PadTrigger {
                            trigger: trigger.clone(),
                            value: *value,
                        },
                    )?,
                    "pad_trigger",
                )?;
            }
            PlayStep::PadReset => {
                require_ok(send_request(sock, &PlayRequest::PadReset)?, "pad_reset")?;
            }
            PlayStep::KeyTap { key, hold_ms } => {
                require_ok(
                    send_request(
                        sock,
                        &PlayRequest::KeyTap {
                            key: key.clone(),
                            hold_ms: *hold_ms,
                        },
                    )?,
                    "key_tap",
                )?;
            }
            PlayStep::KeyHold { key } => {
                require_ok(
                    send_request(sock, &PlayRequest::KeyHold { key: key.clone() })?,
                    "key_hold",
                )?;
            }
            PlayStep::KeyRelease { key } => {
                require_ok(
                    send_request(sock, &PlayRequest::KeyRelease { key: key.clone() })?,
                    "key_release",
                )?;
            }
            PlayStep::MouseMove { x, y } => {
                require_ok(
                    send_request(sock, &PlayRequest::MouseMove { x: *x, y: *y })?,
                    "mouse_move",
                )?;
            }
            PlayStep::MouseClick {
                x,
                y,
                button,
                hold_ms,
            } => {
                require_ok(
                    send_request(
                        sock,
                        &PlayRequest::MouseClick {
                            x: *x,
                            y: *y,
                            button: button.clone(),
                            hold_ms: *hold_ms,
                        },
                    )?,
                    "mouse_click",
                )?;
            }
            PlayStep::AssertAlive => {
                let r = require_ok(send_request(sock, &PlayRequest::Status)?, "status")?;
                if !r.status.is_some_and(|s| s.alive) {
                    return Err("game process is no longer alive".to_owned());
                }
            }
            PlayStep::Repeat { count, steps: sub } => {
                for _ in 0..*count {
                    executed = executed.saturating_add(run_steps_inner(sock, sub, depth + 1)?);
                }
            }
        }
        executed = executed.saturating_add(1);
    }
    Ok(executed)
}

pub fn run_auto_play(
    sock: &Path,
    policy: &str,
    duration_secs: u64,
    mode: CaptureMode,
    exec_cmd: Option<&str>,
) -> Result<usize, String> {
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(
            duration_secs.clamp(1, MAX_AUTOPLAY_SECS),
        ))
        .ok_or("auto-play duration overflow")?;
    let start = Instant::now();
    let mut ticks = 0usize;

    match policy {
        "arena-kite" => {
            let mut next_check = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                let t = start.elapsed().as_secs_f32();
                let x = (t * 1.4 * PI).cos().clamp(-1.0, 1.0);
                let y = (t * 0.9 * PI).sin().clamp(-1.0, 1.0);
                require_ok(
                    send_request(
                        sock,
                        &PlayRequest::PadStick {
                            stick: "left".to_owned(),
                            x,
                            y,
                        },
                    )?,
                    "pad_stick",
                )?;
                ticks += 1;
                if Instant::now() >= next_check {
                    let st = require_ok(send_request(sock, &PlayRequest::Status)?, "status")?;
                    if !st.status.is_some_and(|s| s.alive) {
                        let _ = send_request(sock, &PlayRequest::PadReset);
                        return Err("game exited during arena-kite auto-play".to_owned());
                    }
                    require_ok(
                        send_request(
                            sock,
                            &PlayRequest::Capture {
                                name: Some("autoplay_latest".to_owned()),
                                grid: false,
                                mode,
                                format: CaptureFormat::Ppm,
                                max_width: Some(320),
                            },
                        )?,
                        "capture",
                    )?;
                    next_check = Instant::now() + Duration::from_secs(2);
                }
                thread::sleep(Duration::from_millis(40));
            }
            let _ = send_request(sock, &PlayRequest::PadReset);
            Ok(ticks)
        }
        "story-advance" => {
            while Instant::now() < deadline {
                let r = require_ok(
                    send_request(
                        sock,
                        &PlayRequest::Capture {
                            name: Some("story_latest".to_owned()),
                            grid: false,
                            mode,
                            format: CaptureFormat::Ppm,
                            max_width: Some(320),
                        },
                    )?,
                    "capture",
                )?;
                if r.frame.is_some_and(|f| !f.is_near_black) {
                    require_ok(
                        send_request(
                            sock,
                            &PlayRequest::PadTap {
                                button: "a".to_owned(),
                                hold_ms: 90,
                            },
                        )?,
                        "pad_tap",
                    )?;
                }
                ticks += 1;
                thread::sleep(Duration::from_millis(1200));
            }
            Ok(ticks)
        }
        "policy-exec" => {
            let cmd_str = exec_cmd.ok_or("--policy=policy-exec requires --exec <command>")?;
            while Instant::now() < deadline {
                let r = require_ok(
                    send_request(
                        sock,
                        &PlayRequest::Capture {
                            name: Some("policy_latest".to_owned()),
                            grid: false,
                            mode,
                            format: CaptureFormat::Ppm,
                            max_width: Some(320),
                        },
                    )?,
                    "capture",
                )?;
                let stats: FrameStats = r
                    .frame
                    .ok_or_else(|| "capture returned no frame statistics".to_owned())?;
                let input_json = serde_json::to_string(&stats).map_err(|e| e.to_string())?;
                let mut child = Command::new("sh")
                    .arg("-c")
                    .arg(cmd_str)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|e| format!("failed to spawn policy command: {e}"))?;
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(input_json.as_bytes());
                    let _ = stdin.write_all(b"\n");
                }
                let mut stdout_pipe = child.stdout.take();
                let mut stderr_pipe = child.stderr.take();
                let out_reader = thread::spawn(move || {
                    let mut buf = Vec::new();
                    if let Some(ref mut s) = stdout_pipe {
                        use std::io::Read;
                        let _ = s.take(1024 * 1024).read_to_end(&mut buf);
                    }
                    buf
                });
                let err_reader = thread::spawn(move || {
                    let mut buf = Vec::new();
                    if let Some(ref mut s) = stderr_pipe {
                        use std::io::Read;
                        let _ = s.take(64 * 1024).read_to_end(&mut buf);
                    }
                    buf
                });
                let cmd_deadline = Instant::now() + Duration::from_secs(30);
                let status = loop {
                    match child.try_wait() {
                        Ok(Some(st)) => break st,
                        Ok(None) => {
                            if Instant::now() >= cmd_deadline {
                                let _ = child.kill();
                                let _ = child.wait();
                                let _ = out_reader.join();
                                let _ = err_reader.join();
                                return Err("policy command timed out after 30s".to_owned());
                            }
                            thread::sleep(Duration::from_millis(20));
                        }
                        Err(e) => {
                            let _ = out_reader.join();
                            let _ = err_reader.join();
                            return Err(format!("failed to wait on policy command: {e}"));
                        }
                    }
                };
                let stdout_bytes = out_reader.join().unwrap_or_default();
                let stderr_bytes = err_reader.join().unwrap_or_default();
                if !status.success() {
                    let err_txt = String::from_utf8_lossy(&stderr_bytes);
                    return Err(format!(
                        "policy command exited with {status}: {}",
                        err_txt.trim()
                    ));
                }
                let text = String::from_utf8_lossy(&stdout_bytes);
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Ok(action) = serde_json::from_str::<PlayRequest>(trimmed) {
                        require_ok(send_request(sock, &action)?, "policy_action")?;
                    }
                }
                ticks += 1;
                thread::sleep(Duration::from_millis(250));
            }
            Ok(ticks)
        }
        other => Err(format!(
            "unknown auto-play policy '{other}' (expected arena-kite, story-advance, or policy-exec)"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{PlayResponse, SessionStatus};
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_and_executes_playbook_against_mock_daemon() {
        let json = r#"{
            "name": "SampleTitle Smoke",
            "steps": [
                { "action": "focus" },
                { "action": "wait", "ms": 10 },
                { "action": "pad_tap", "button": "a", "hold_ms": 50 },
                { "action": "pad_stick", "stick": "left", "x": 0.5, "y": -0.5 },
                { "action": "repeat", "count": 2, "steps": [
                    { "action": "key_tap", "key": "enter" }
                ]},
                { "action": "assert_alive" },
                { "action": "pad_reset" }
            ]
        }"#;
        let pb: Playbook = serde_json::from_str(json).unwrap();
        assert_eq!(pb.name, "SampleTitle Smoke");

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sock_path = std::env::temp_dir().join(format!("krait_pb_mock_{stamp}.sock"));
        let _ = fs::remove_file(&sock_path);
        let listener = UnixListener::bind(&sock_path).unwrap();
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_c = Arc::clone(&seen);

        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(7) {
                let Ok(stream) = stream else { break };
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                seen_c.lock().unwrap().push(line.trim().to_owned());
                let mut resp = PlayResponse::ok("ok");
                resp.status = Some(SessionStatus {
                    alive: true,
                    runtime: "proton".to_owned(),
                    title_id: "12345678".to_owned(),
                    bridge_ready: true,
                    game_pid: Some(1),
                    bridge_pid: Some(2),
                    packet_number: 3,
                    uptime_secs: 1.0,
                });
                let mut writer = &stream;
                writer
                    .write_all(serde_json::to_string(&resp).unwrap().as_bytes())
                    .unwrap();
                writer.write_all(b"\n").unwrap();
                writer.flush().unwrap();
            }
        });

        let count = run_playbook(&sock_path, &pb).unwrap();
        handle.join().unwrap();
        let _ = fs::remove_file(&sock_path);
        assert_eq!(count, 9);
        assert_eq!(seen.lock().unwrap().len(), 7);
    }

    #[test]
    fn playbook_and_policy_exec_propagate_daemon_errors() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sock_path = std::env::temp_dir().join(format!("krait_pb_err_{stamp}.sock"));
        let _ = fs::remove_file(&sock_path);
        let listener = UnixListener::bind(&sock_path).unwrap();
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(2) {
                let Ok(stream) = stream else { break };
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let resp = PlayResponse::err("mock failure");
                let mut writer = &stream;
                writer
                    .write_all(serde_json::to_string(&resp).unwrap().as_bytes())
                    .unwrap();
                writer.write_all(b"\n").unwrap();
                writer.flush().unwrap();
            }
        });

        let pb = Playbook {
            name: "err".to_owned(),
            steps: vec![PlayStep::PadTap {
                button: "a".to_owned(),
                hold_ms: 10,
            }],
        };
        assert!(run_playbook(&sock_path, &pb)
            .unwrap_err()
            .contains("mock failure"));
        assert!(run_auto_play(
            &sock_path,
            "policy-exec",
            5,
            CaptureMode::Active,
            Some("true")
        )
        .unwrap_err()
        .contains("mock failure"));
        handle.join().unwrap();
        let _ = fs::remove_file(&sock_path);
    }

    #[test]
    fn rejects_excessive_repeat_nesting_depth() {
        let mut step = PlayStep::Wait { ms: 0 };
        for _ in 0..=(MAX_REPEAT_DEPTH + 1) {
            step = PlayStep::Repeat {
                count: 1,
                steps: vec![step],
            };
        }
        let err = run_steps(Path::new("/nonexistent.sock"), &[step]).unwrap_err();
        assert!(err.contains("maximum depth"));
    }
}
