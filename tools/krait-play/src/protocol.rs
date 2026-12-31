// SPDX-License-Identifier: GPL-3.0-only

use crate::capture::{CaptureFormat, CaptureMode, FrameStats};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum PlayRequest {
    Status,
    Focus,
    Wait {
        ms: u64,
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
    Capture {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        grid: bool,
        #[serde(default)]
        mode: CaptureMode,
        #[serde(default)]
        format: CaptureFormat,
        #[serde(default)]
        max_width: Option<u32>,
    },
    Stop,
}

fn default_hold_ms() -> u64 {
    100
}

fn default_mouse_btn() -> String {
    "left".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionStatus {
    pub alive: bool,
    pub runtime: String,
    pub title_id: String,
    pub bridge_ready: bool,
    pub game_pid: Option<u32>,
    pub bridge_pid: Option<u32>,
    pub packet_number: u32,
    pub uptime_secs: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<SessionStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<FrameStats>,
}

impl PlayResponse {
    pub fn ok(msg: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: Some(msg.into()),
            status: None,
            frame: None,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: Some(msg.into()),
            status: None,
            frame: None,
        }
    }
}

const MAX_RESPONSE_BYTES: u64 = 256 * 1024;

pub fn send_request_with_timeout(
    sock_path: &Path,
    req: &PlayRequest,
    timeout: Duration,
) -> Result<PlayResponse, String> {
    let mut stream = UnixStream::connect(sock_path)
        .map_err(|e| format!("failed to connect to {}: {e}", sock_path.display()))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let payload = serde_json::to_string(req).map_err(|e| e.to_string())?;
    stream
        .write_all(payload.as_bytes())
        .and_then(|()| stream.write_all(b"\n"))
        .and_then(|()| stream.flush())
        .map_err(|e| format!("failed to send request: {e}"))?;
    let mut line = String::new();
    let reader = BufReader::new(stream);
    let n = reader
        .take(MAX_RESPONSE_BYTES + 1)
        .read_line(&mut line)
        .map_err(|e| format!("failed to read response: {e}"))?;
    if n as u64 > MAX_RESPONSE_BYTES {
        return Err("daemon response exceeds maximum size".to_owned());
    }
    serde_json::from_str(&line).map_err(|e| format!("invalid daemon response: {e}"))
}

pub fn send_request(sock_path: &Path, req: &PlayRequest) -> Result<PlayResponse, String> {
    send_request_with_timeout(sock_path, req, Duration::from_secs(60))
}
