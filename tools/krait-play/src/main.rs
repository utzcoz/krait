// SPDX-License-Identifier: GPL-3.0-only

use krait_play::capture::{CaptureFormat, CaptureMode};
use krait_play::playbook::{load_playbook, run_auto_play, run_playbook};
use krait_play::protocol::{send_request, PlayRequest};
use krait_play::session::{
    clean_state_dir, default_state_dir, run_daemon, socket_path, start_session, stop_all_sessions,
    StartConfig,
};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> &'static str {
    "Usage:\n  krait-play start <game-dir-or-exe> [--runtime=proton|wine|native] [--state-dir <path>] [--proton-dir <path>] [--play-shims-dir <path>] [--wait-ready <secs>] [--offline|--online] [--no-bridge] [-- <krait-run-args>...]\n  krait-play status [--state-dir <path>] [--json]\n  krait-play focus [--state-dir <path>]\n  krait-play capture [--name <label>] [--grid] [--mode=active|fullscreen] [--format=png|ppm] [--max-width <px>] [--state-dir <path>] [--json]\n  krait-play pad-tap <button> [--hold-ms <ms>] [--state-dir <path>]\n  krait-play pad-hold <button> [--state-dir <path>]\n  krait-play pad-release <button> [--state-dir <path>]\n  krait-play pad-stick <left|right> <x> <y> [--state-dir <path>]\n  krait-play pad-trigger <left|right|lt|rt> <value> [--state-dir <path>]\n  krait-play pad-reset [--state-dir <path>]\n  krait-play key-tap <key> [--hold-ms <ms>] [--state-dir <path>]\n  krait-play key-hold <key> [--state-dir <path>]\n  krait-play key-release <key> [--state-dir <path>]\n  krait-play mouse-move <x> <y> [--state-dir <path>]\n  krait-play mouse-click <x> <y> [--button=left|right|middle] [--hold-ms <ms>] [--state-dir <path>]\n  krait-play run-playbook <file.json> [--state-dir <path>]\n  krait-play auto-play --policy=<arena-kite|story-advance|policy-exec> [--duration <secs>] [--mode=active|fullscreen] [--exec <cmd>] [--state-dir <path>]\n  krait-play stop [--all] [--state-dir <path>] [--proton-dir <path>]\n  krait-play clean [--state-dir <path>] [--proton-dir <path>]"
}

fn parse_start_config(args: &[String]) -> Result<StartConfig, String> {
    let mut game_path: Option<PathBuf> = None;
    let mut state_dir = default_state_dir();
    let mut runtime = "proton".to_owned();
    let mut wait_ready_secs = 0u64;
    let mut extra_args = Vec::new();
    let mut play_shims_dir = None;
    let mut proton_dir = None;
    let mut online = false;
    let mut no_bridge = false;

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            extra_args.extend(args[i + 1..].iter().cloned());
            break;
        } else if a == "--state-dir" {
            i += 1;
            state_dir = PathBuf::from(args.get(i).ok_or("--state-dir requires a path")?);
        } else if let Some(v) = a.strip_prefix("--state-dir=") {
            state_dir = PathBuf::from(v);
        } else if let Some(v) = a.strip_prefix("--runtime=") {
            runtime = v.to_owned();
        } else if a == "--proton-dir" {
            i += 1;
            proton_dir = Some(PathBuf::from(
                args.get(i).ok_or("--proton-dir requires a path")?,
            ));
        } else if let Some(v) = a.strip_prefix("--proton-dir=") {
            proton_dir = Some(PathBuf::from(v));
        } else if a == "--play-shims-dir" {
            i += 1;
            play_shims_dir = Some(PathBuf::from(
                args.get(i).ok_or("--play-shims-dir requires a path")?,
            ));
        } else if let Some(v) = a.strip_prefix("--play-shims-dir=") {
            play_shims_dir = Some(PathBuf::from(v));
        } else if a == "--wait-ready" {
            i += 1;
            wait_ready_secs = args
                .get(i)
                .ok_or("--wait-ready requires seconds")?
                .parse()
                .map_err(|_| "invalid --wait-ready value")?;
        } else if let Some(v) = a.strip_prefix("--wait-ready=") {
            wait_ready_secs = v.parse().map_err(|_| "invalid --wait-ready value")?;
        } else if a == "--offline" {
            online = false;
        } else if a == "--online" {
            online = true;
        } else if a == "--no-bridge" {
            no_bridge = true;
        } else if a.starts_with('-') {
            return Err(format!("unknown flag: {a}"));
        } else if game_path.is_none() {
            game_path = Some(PathBuf::from(a));
        } else {
            return Err(format!("unexpected extra argument: {a}"));
        }
        i += 1;
    }

    Ok(StartConfig {
        game_path: game_path.ok_or("missing <game-dir-or-exe>")?,
        state_dir,
        runtime,
        wait_ready_secs,
        extra_args,
        play_shims_dir,
        proton_dir,
        online,
        no_bridge,
    })
}

fn parse_finite_f32(raw: &str, label: &str) -> Result<f32, String> {
    let val: f32 = raw.parse().map_err(|_| format!("invalid {label}"))?;
    if !val.is_finite() {
        return Err(format!("{label} must be finite"));
    }
    Ok(val)
}

fn extract_state_and_json(args: &[String]) -> Result<(PathBuf, bool, Vec<String>), String> {
    let mut state_dir = default_state_dir();
    let mut json = false;
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--state-dir" => {
                i += 1;
                state_dir = PathBuf::from(args.get(i).ok_or("--state-dir requires a path")?);
            }
            s if s.starts_with("--state-dir=") => {
                state_dir = PathBuf::from(&s["--state-dir=".len()..]);
            }
            "--json" => json = true,
            other => rest.push(other.to_owned()),
        }
        i += 1;
    }
    Ok((state_dir, json, rest))
}

fn run() -> Result<i32, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{}", usage());
        return Ok(0);
    }

    let cmd = args[0].as_str();
    let tail = &args[1..];

    match cmd {
        "daemon" => {
            let cfg = parse_start_config(tail)?;
            run_daemon(cfg)?;
            Ok(0)
        }
        "start" => {
            let cfg = parse_start_config(tail)?;
            let st = start_session(cfg)?;
            println!("{}", serde_json::to_string_pretty(&st).unwrap_or_default());
            Ok(if st.alive { 0 } else { 1 })
        }
        "stop" => {
            let mut state_dir = default_state_dir();
            let mut proton_dir = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--all" => {}
                    "--state-dir" => {
                        i += 1;
                        state_dir =
                            PathBuf::from(tail.get(i).ok_or("--state-dir requires a path")?);
                    }
                    s if s.starts_with("--state-dir=") => {
                        state_dir = PathBuf::from(&s["--state-dir=".len()..]);
                    }
                    "--proton-dir" => {
                        i += 1;
                        proton_dir = Some(PathBuf::from(
                            tail.get(i).ok_or("--proton-dir requires a path")?,
                        ));
                    }
                    s if s.starts_with("--proton-dir=") => {
                        proton_dir = Some(PathBuf::from(&s["--proton-dir=".len()..]));
                    }
                    other => return Err(format!("unknown flag for stop: {other}")),
                }
                i += 1;
            }
            stop_all_sessions(&state_dir, proton_dir.as_deref())?;
            println!("Stopped krait-play session.");
            Ok(0)
        }
        "clean" => {
            let mut state_dir = default_state_dir();
            let mut proton_dir = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--state-dir" => {
                        i += 1;
                        state_dir =
                            PathBuf::from(tail.get(i).ok_or("--state-dir requires a path")?);
                    }
                    s if s.starts_with("--state-dir=") => {
                        state_dir = PathBuf::from(&s["--state-dir=".len()..]);
                    }
                    "--proton-dir" => {
                        i += 1;
                        proton_dir = Some(PathBuf::from(
                            tail.get(i).ok_or("--proton-dir requires a path")?,
                        ));
                    }
                    s if s.starts_with("--proton-dir=") => {
                        proton_dir = Some(PathBuf::from(&s["--proton-dir=".len()..]));
                    }
                    other => return Err(format!("unknown flag for clean: {other}")),
                }
                i += 1;
            }
            clean_state_dir(&state_dir, proton_dir.as_deref())?;
            println!("Cleaned {}.", state_dir.display());
            Ok(0)
        }
        "status" => {
            let (state_dir, json, _) = extract_state_and_json(tail)?;
            let resp = send_request(&socket_path(&state_dir), &PlayRequest::Status)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&resp).unwrap_or_default()
                );
            } else if let Some(st) = resp.status {
                println!(
                    "alive={} runtime={} title_id={} bridge_ready={} game_pid={:?} bridge_pid={:?} pkt={} uptime={:.1}s",
                    st.alive, st.runtime, st.title_id, st.bridge_ready, st.game_pid, st.bridge_pid, st.packet_number, st.uptime_secs
                );
            }
            Ok(if resp.ok { 0 } else { 1 })
        }
        "focus" => {
            let (state_dir, _, _) = extract_state_and_json(tail)?;
            let resp = send_request(&socket_path(&state_dir), &PlayRequest::Focus)?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "capture" => {
            let (state_dir, json, rest) = extract_state_and_json(tail)?;
            let mut name = None;
            let mut grid = false;
            let mut mode = CaptureMode::Active;
            let mut format = CaptureFormat::Png;
            let mut max_width = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--grid" => grid = true,
                    "--name" => {
                        i += 1;
                        name = Some(rest.get(i).ok_or("--name requires a value")?.clone());
                    }
                    s if s.starts_with("--name=") => {
                        name = Some(s["--name=".len()..].to_owned());
                    }
                    s if s.starts_with("--mode=") => {
                        mode = CaptureMode::parse(&s["--mode=".len()..])?;
                    }
                    "--mode" => {
                        i += 1;
                        mode = CaptureMode::parse(rest.get(i).ok_or("--mode requires a value")?)?;
                    }
                    s if s.starts_with("--format=") => {
                        format = CaptureFormat::parse(&s["--format=".len()..])?;
                    }
                    "--format" => {
                        i += 1;
                        format =
                            CaptureFormat::parse(rest.get(i).ok_or("--format requires a value")?)?;
                    }
                    s if s.starts_with("--max-width=") => {
                        max_width = Some(
                            s["--max-width=".len()..]
                                .parse()
                                .map_err(|_| "invalid --max-width")?,
                        );
                    }
                    "--max-width" => {
                        i += 1;
                        max_width = Some(
                            rest.get(i)
                                .ok_or("--max-width requires pixels")?
                                .parse()
                                .map_err(|_| "invalid --max-width")?,
                        );
                    }
                    other => return Err(format!("unknown flag for capture: {other}")),
                }
                i += 1;
            }
            let resp = send_request(
                &socket_path(&state_dir),
                &PlayRequest::Capture {
                    name,
                    grid,
                    mode,
                    format,
                    max_width,
                },
            )?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&resp).unwrap_or_default()
                );
            } else if let Some(f) = resp.frame {
                println!("{}", f.path);
                if let Some(gp) = f.grid_path {
                    println!("grid: {gp}");
                }
                println!(
                    "size={}x{} luma={:.1} std={:.1} black={} motion={:?}",
                    f.width,
                    f.height,
                    f.mean_luma,
                    f.color_variance,
                    f.is_near_black,
                    f.motion_delta
                );
            } else if let Some(msg) = resp.message {
                eprintln!("{msg}");
            }
            Ok(if resp.ok { 0 } else { 1 })
        }
        "pad-tap" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            let mut button = None;
            let mut hold_ms = 100u64;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--hold-ms" => {
                        i += 1;
                        hold_ms = rest
                            .get(i)
                            .ok_or("--hold-ms requires a number")?
                            .parse()
                            .map_err(|_| "invalid --hold-ms")?;
                    }
                    s if s.starts_with("--hold-ms=") => {
                        hold_ms = s["--hold-ms=".len()..]
                            .parse()
                            .map_err(|_| "invalid --hold-ms")?;
                    }
                    other if button.is_none() => button = Some(other.to_owned()),
                    other => return Err(format!("unexpected arg for pad-tap: {other}")),
                }
                i += 1;
            }
            let resp = send_request(
                &socket_path(&state_dir),
                &PlayRequest::PadTap {
                    button: button.ok_or("pad-tap requires <button>")?,
                    hold_ms,
                },
            )?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "pad-hold" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            let button = rest.first().ok_or("pad-hold requires <button>")?.clone();
            let resp = send_request(&socket_path(&state_dir), &PlayRequest::PadHold { button })?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "pad-release" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            let button = rest.first().ok_or("pad-release requires <button>")?.clone();
            let resp = send_request(
                &socket_path(&state_dir),
                &PlayRequest::PadRelease { button },
            )?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "pad-stick" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            if rest.len() < 3 {
                return Err("pad-stick requires <left|right> <x> <y>".to_owned());
            }
            let x = parse_finite_f32(&rest[1], "x coordinate")?;
            let y = parse_finite_f32(&rest[2], "y coordinate")?;
            let resp = send_request(
                &socket_path(&state_dir),
                &PlayRequest::PadStick {
                    stick: rest[0].clone(),
                    x,
                    y,
                },
            )?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "pad-trigger" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            if rest.len() < 2 {
                return Err("pad-trigger requires <left|right|lt|rt> <value>".to_owned());
            }
            let value = parse_finite_f32(&rest[1], "trigger value")?;
            let resp = send_request(
                &socket_path(&state_dir),
                &PlayRequest::PadTrigger {
                    trigger: rest[0].clone(),
                    value,
                },
            )?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "pad-reset" => {
            let (state_dir, _, _) = extract_state_and_json(tail)?;
            let resp = send_request(&socket_path(&state_dir), &PlayRequest::PadReset)?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "key-tap" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            let mut key = None;
            let mut hold_ms = 100u64;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--hold-ms" => {
                        i += 1;
                        hold_ms = rest
                            .get(i)
                            .ok_or("--hold-ms requires a number")?
                            .parse()
                            .map_err(|_| "invalid --hold-ms")?;
                    }
                    s if s.starts_with("--hold-ms=") => {
                        hold_ms = s["--hold-ms=".len()..]
                            .parse()
                            .map_err(|_| "invalid --hold-ms")?;
                    }
                    other if key.is_none() => key = Some(other.to_owned()),
                    other => return Err(format!("unexpected arg for key-tap: {other}")),
                }
                i += 1;
            }
            let resp = send_request(
                &socket_path(&state_dir),
                &PlayRequest::KeyTap {
                    key: key.ok_or("key-tap requires <key>")?,
                    hold_ms,
                },
            )?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "key-hold" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            let key = rest.first().ok_or("key-hold requires <key>")?.clone();
            let resp = send_request(&socket_path(&state_dir), &PlayRequest::KeyHold { key })?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "key-release" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            let key = rest.first().ok_or("key-release requires <key>")?.clone();
            let resp = send_request(&socket_path(&state_dir), &PlayRequest::KeyRelease { key })?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "mouse-move" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            if rest.len() < 2 {
                return Err("mouse-move requires <x> <y>".to_owned());
            }
            let x = parse_finite_f32(&rest[0], "x coordinate")?;
            let y = parse_finite_f32(&rest[1], "y coordinate")?;
            let resp = send_request(&socket_path(&state_dir), &PlayRequest::MouseMove { x, y })?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "mouse-click" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            let mut coords = Vec::new();
            let mut button = "left".to_owned();
            let mut hold_ms = 100u64;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    s if s.starts_with("--button=") => {
                        button = s["--button=".len()..].to_owned();
                    }
                    "--button" => {
                        i += 1;
                        button = rest.get(i).ok_or("--button requires a value")?.clone();
                    }
                    "--hold-ms" => {
                        i += 1;
                        hold_ms = rest
                            .get(i)
                            .ok_or("--hold-ms requires a number")?
                            .parse()
                            .map_err(|_| "invalid --hold-ms")?;
                    }
                    s if s.starts_with("--hold-ms=") => {
                        hold_ms = s["--hold-ms=".len()..]
                            .parse()
                            .map_err(|_| "invalid --hold-ms")?;
                    }
                    other => coords.push(other.to_owned()),
                }
                i += 1;
            }
            if coords.len() < 2 {
                return Err("mouse-click requires <x> <y>".to_owned());
            }
            let x = parse_finite_f32(&coords[0], "x coordinate")?;
            let y = parse_finite_f32(&coords[1], "y coordinate")?;
            let resp = send_request(
                &socket_path(&state_dir),
                &PlayRequest::MouseClick {
                    x,
                    y,
                    button,
                    hold_ms,
                },
            )?;
            println!("{}", resp.message.unwrap_or_default());
            Ok(if resp.ok { 0 } else { 1 })
        }
        "run-playbook" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            let file = rest.first().ok_or("run-playbook requires <file.json>")?;
            let pb = load_playbook(&PathBuf::from(file))?;
            let count = run_playbook(&socket_path(&state_dir), &pb)?;
            println!("Executed {count} playbook step(s).");
            Ok(0)
        }
        "auto-play" => {
            let (state_dir, _, rest) = extract_state_and_json(tail)?;
            let mut policy = "arena-kite".to_owned();
            let mut duration = 5u64;
            let mut mode = CaptureMode::Active;
            let mut exec_cmd: Option<String> = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    s if s.starts_with("--policy=") => {
                        policy = s["--policy=".len()..].to_owned();
                    }
                    "--policy" => {
                        i += 1;
                        policy = rest.get(i).ok_or("--policy requires a value")?.clone();
                    }
                    "--duration" => {
                        i += 1;
                        duration = rest
                            .get(i)
                            .ok_or("--duration requires seconds")?
                            .parse()
                            .map_err(|_| "invalid --duration")?;
                    }
                    s if s.starts_with("--duration=") => {
                        duration = s["--duration=".len()..]
                            .parse()
                            .map_err(|_| "invalid --duration")?;
                    }
                    s if s.starts_with("--mode=") => {
                        mode = CaptureMode::parse(&s["--mode=".len()..])?;
                    }
                    "--exec" => {
                        i += 1;
                        exec_cmd = Some(rest.get(i).ok_or("--exec requires a command")?.clone());
                    }
                    other => return Err(format!("unknown flag for auto-play: {other}")),
                }
                i += 1;
            }
            let ticks = run_auto_play(
                &socket_path(&state_dir),
                &policy,
                duration,
                mode,
                exec_cmd.as_deref(),
            )?;
            println!("Completed auto-play policy '{policy}' ({ticks} ticks).");
            Ok(0)
        }
        other => Err(format!("unknown subcommand '{other}'\n{}", usage())),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_start_config_offline_and_online_flags() {
        let base = vec!["/path/to/SampleTitle".to_owned()];
        assert!(!parse_start_config(&base).unwrap().online);

        let online_args = vec!["/path/to/SampleTitle".to_owned(), "--online".to_owned()];
        assert!(parse_start_config(&online_args).unwrap().online);

        let offline_args = vec!["/path/to/SampleTitle".to_owned(), "--offline".to_owned()];
        assert!(!parse_start_config(&offline_args).unwrap().online);

        let override_args = vec![
            "/path/to/SampleTitle".to_owned(),
            "--online".to_owned(),
            "--offline".to_owned(),
        ];
        assert!(!parse_start_config(&override_args).unwrap().online);
    }

    #[test]
    fn rejects_non_finite_floats() {
        assert!(parse_finite_f32("NaN", "x").is_err());
        assert!(parse_finite_f32("inf", "x").is_err());
        assert!(parse_finite_f32("-inf", "x").is_err());
        assert_eq!(parse_finite_f32("0.25", "x").unwrap(), 0.25);
    }
}
