// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

pub fn parse_vk(name: &str) -> Result<u32, String> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.len() == 1 {
        let b = lower.as_bytes()[0];
        if b.is_ascii_lowercase() {
            return Ok(u32::from(b - b'a' + 0x41));
        }
        if b.is_ascii_digit() {
            return Ok(u32::from(b));
        }
    }
    match lower.as_str() {
        "enter" | "return" => Ok(0x0D),
        "esc" | "escape" => Ok(0x1B),
        "space" | "spacebar" => Ok(0x20),
        "tab" => Ok(0x09),
        "backspace" | "bksp" => Ok(0x08),
        "left" | "arrow_left" => Ok(0x25),
        "up" | "arrow_up" => Ok(0x26),
        "right" | "arrow_right" => Ok(0x27),
        "down" | "arrow_down" => Ok(0x28),
        "shift" | "lshift" => Ok(0x10),
        "ctrl" | "control" | "lctrl" => Ok(0x11),
        "alt" | "lalt" => Ok(0x12),
        "home" => Ok(0x24),
        "end" => Ok(0x23),
        "pgup" | "page_up" => Ok(0x21),
        "pgdn" | "page_down" => Ok(0x22),
        "insert" | "ins" => Ok(0x2D),
        "delete" | "del" => Ok(0x2E),
        "f1" => Ok(0x70),
        "f2" => Ok(0x71),
        "f3" => Ok(0x72),
        "f4" => Ok(0x73),
        "f5" => Ok(0x74),
        "f6" => Ok(0x75),
        "f7" => Ok(0x76),
        "f8" => Ok(0x77),
        "f9" => Ok(0x78),
        "f10" => Ok(0x79),
        "f11" => Ok(0x7A),
        "f12" => Ok(0x7B),
        _ => Err(format!("unknown key name: {name}")),
    }
}

pub fn parse_mouse_button(name: &str) -> Result<i32, String> {
    match name.trim().to_ascii_lowercase().as_str() {
        "left" | "lmb" | "0" => Ok(0),
        "right" | "rmb" | "1" => Ok(1),
        "middle" | "mmb" | "2" => Ok(2),
        _ => Err(format!(
            "unknown mouse button '{name}' (expected left, right, or middle)"
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAck {
    pub status: String,
    pub seq: u64,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub struct BridgeClient {
    cmd_path: PathBuf,
    ack_path: PathBuf,
}

impl BridgeClient {
    pub fn create(cmd_path: PathBuf, ack_path: PathBuf) -> io::Result<Self> {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&cmd_path)?;
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&ack_path)?;
        Ok(Self { cmd_path, ack_path })
    }

    pub fn cmd_path(&self) -> &Path {
        &self.cmd_path
    }

    pub fn ack_path(&self) -> &Path {
        &self.ack_path
    }

    pub fn send_line(&self, line: &str) -> io::Result<()> {
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&self.cmd_path)?;
        writeln!(f, "{line}")?;
        f.flush()
    }

    pub fn latest_ack(&self) -> Option<BridgeAck> {
        let text = fs::read_to_string(&self.ack_path).ok()?;
        let line = text.lines().rev().find(|l| !l.trim().is_empty())?;
        let mut parts = line.split_whitespace();
        let status = parts.next()?.to_owned();
        let seq = parts.next()?.parse().ok()?;
        let x = parts.next()?.parse().ok()?;
        let y = parts.next()?.parse().ok()?;
        let w = parts.next()?.parse().ok()?;
        let h = parts.next()?.parse().ok()?;
        Some(BridgeAck {
            status,
            seq,
            x,
            y,
            w,
            h,
        })
    }

    pub fn send_and_wait(&self, line: &str, timeout: Duration) -> io::Result<Option<BridgeAck>> {
        let prev_seq = self.latest_ack().map(|a| a.seq).unwrap_or(0);
        self.send_line(line)?;
        let deadline = Instant::now()
            .checked_add(timeout)
            .unwrap_or_else(|| Instant::now() + Duration::from_secs(60));
        while Instant::now() < deadline {
            if let Some(ack) = self.latest_ack() {
                if ack.seq > prev_seq {
                    return Ok(Some(ack));
                }
            }
            thread::sleep(Duration::from_millis(15));
        }
        Ok(None)
    }

    pub fn focus(&self, timeout: Duration) -> io::Result<Option<BridgeAck>> {
        self.send_and_wait("FOCUS", timeout)
    }

    pub fn key_down(&self, vk: u32, timeout: Duration) -> io::Result<Option<BridgeAck>> {
        self.send_and_wait(&format!("KEY_DOWN {vk}"), timeout)
    }

    pub fn key_up(&self, vk: u32, timeout: Duration) -> io::Result<Option<BridgeAck>> {
        self.send_and_wait(&format!("KEY_UP {vk}"), timeout)
    }

    pub fn key_tap(
        &self,
        vk: u32,
        hold_ms: u32,
        timeout: Duration,
    ) -> io::Result<Option<BridgeAck>> {
        let hold = hold_ms.clamp(10, 30_000);
        let wait = timeout.saturating_add(Duration::from_millis(u64::from(hold)));
        self.send_and_wait(&format!("KEY_TAP {vk} {hold}"), wait)
    }

    pub fn mouse_move(&self, nx: f32, ny: f32, timeout: Duration) -> io::Result<Option<BridgeAck>> {
        let ix = (nx.clamp(0.0, 1.0) * 10000.0).round() as i32;
        let iy = (ny.clamp(0.0, 1.0) * 10000.0).round() as i32;
        self.send_and_wait(&format!("MOUSE_MOVE {ix} {iy}"), timeout)
    }

    pub fn mouse_click(
        &self,
        nx: f32,
        ny: f32,
        btn: i32,
        hold_ms: u32,
        timeout: Duration,
    ) -> io::Result<Option<BridgeAck>> {
        let hold = hold_ms.clamp(10, 30_000);
        let wait = timeout.saturating_add(Duration::from_millis(u64::from(hold)));
        let ix = (nx.clamp(0.0, 1.0) * 10000.0).round() as i32;
        let iy = (ny.clamp(0.0, 1.0) * 10000.0).round() as i32;
        self.send_and_wait(&format!("MOUSE_CLICK {ix} {iy} {btn} {hold}"), wait)
    }

    pub fn quit(&self) -> io::Result<()> {
        self.send_line("QUIT")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_vk_and_mouse_buttons() {
        assert_eq!(parse_vk("enter").unwrap(), 0x0D);
        assert_eq!(parse_vk("Escape").unwrap(), 0x1B);
        assert_eq!(parse_vk("space").unwrap(), 0x20);
        assert_eq!(parse_vk("a").unwrap(), 0x41);
        assert_eq!(parse_vk("z").unwrap(), 0x5A);
        assert_eq!(parse_vk("0").unwrap(), 0x30);
        assert_eq!(parse_vk("f12").unwrap(), 0x7B);
        assert_eq!(parse_vk("up").unwrap(), 0x26);
        assert!(parse_vk("nonexistent_key").is_err());

        assert_eq!(parse_mouse_button("left").unwrap(), 0);
        assert_eq!(parse_mouse_button("right").unwrap(), 1);
        assert_eq!(parse_mouse_button("middle").unwrap(), 2);
        assert!(parse_mouse_button("thumb").is_err());
    }

    #[test]
    fn bridge_client_appends_commands_and_parses_acks() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let cmd = std::env::temp_dir().join(format!("krait_br_cmd_{stamp}.txt"));
        let ack = std::env::temp_dir().join(format!("krait_br_ack_{stamp}.txt"));
        let cli = BridgeClient::create(cmd.clone(), ack.clone()).unwrap();
        cli.send_line("FOCUS").unwrap();
        fs::write(&ack, "READY 1 0 0 0 0\nOK 2 10 20 1280 720\n").unwrap();
        let parsed = cli.latest_ack().unwrap();
        assert_eq!(parsed.status, "OK");
        assert_eq!(parsed.seq, 2);
        assert_eq!(parsed.w, 1280);
        assert_eq!(parsed.h, 720);
        assert_eq!(fs::read_to_string(&cmd).unwrap(), "FOCUS\n");
        let _ = fs::remove_file(&cmd);
        let _ = fs::remove_file(&ack);
    }
}
