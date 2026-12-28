// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::Path;

pub const KPG_MAGIC: u32 = 0x4B50_4731;
pub const KPG_VERSION: u32 = 1;
pub const KPG_FILE_SIZE: usize = 64;

pub const XINPUT_DPAD_UP: u16 = 0x0001;
pub const XINPUT_DPAD_DOWN: u16 = 0x0002;
pub const XINPUT_DPAD_LEFT: u16 = 0x0004;
pub const XINPUT_DPAD_RIGHT: u16 = 0x0008;
pub const XINPUT_START: u16 = 0x0010;
pub const XINPUT_BACK: u16 = 0x0020;
pub const XINPUT_LEFT_THUMB: u16 = 0x0040;
pub const XINPUT_RIGHT_THUMB: u16 = 0x0080;
pub const XINPUT_LEFT_SHOULDER: u16 = 0x0100;
pub const XINPUT_RIGHT_SHOULDER: u16 = 0x0200;
pub const XINPUT_GUIDE: u16 = 0x0400;
pub const XINPUT_A: u16 = 0x1000;
pub const XINPUT_B: u16 = 0x2000;
pub const XINPUT_X: u16 = 0x4000;
pub const XINPUT_Y: u16 = 0x8000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KpgState {
    pub packet_number: u32,
    pub connected_mask: u32,
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

impl Default for KpgState {
    fn default() -> Self {
        Self {
            packet_number: 1,
            connected_mask: 1,
            buttons: 0,
            left_trigger: 0,
            right_trigger: 0,
            thumb_lx: 0,
            thumb_ly: 0,
            thumb_rx: 0,
            thumb_ry: 0,
        }
    }
}

impl KpgState {
    pub fn reset_inputs(&mut self) {
        self.buttons = 0;
        self.left_trigger = 0;
        self.right_trigger = 0;
        self.thumb_lx = 0;
        self.thumb_ly = 0;
        self.thumb_rx = 0;
        self.thumb_ry = 0;
        self.packet_number = self.packet_number.wrapping_add(1);
    }

    pub fn encode(&self) -> [u8; KPG_FILE_SIZE] {
        let mut buf = [0u8; KPG_FILE_SIZE];
        buf[0..4].copy_from_slice(&KPG_MAGIC.to_le_bytes());
        buf[4..8].copy_from_slice(&KPG_VERSION.to_le_bytes());
        buf[8..12].copy_from_slice(&self.packet_number.to_le_bytes());
        buf[12..16].copy_from_slice(&self.connected_mask.to_le_bytes());
        buf[16..18].copy_from_slice(&self.buttons.to_le_bytes());
        buf[18] = self.left_trigger;
        buf[19] = self.right_trigger;
        buf[20..22].copy_from_slice(&self.thumb_lx.to_le_bytes());
        buf[22..24].copy_from_slice(&self.thumb_ly.to_le_bytes());
        buf[24..26].copy_from_slice(&self.thumb_rx.to_le_bytes());
        buf[26..28].copy_from_slice(&self.thumb_ry.to_le_bytes());
        buf
    }

    pub fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < KPG_FILE_SIZE {
            return None;
        }
        let magic = u32::from_le_bytes(buf[0..4].try_into().ok()?);
        let version = u32::from_le_bytes(buf[4..8].try_into().ok()?);
        if magic != KPG_MAGIC || version != KPG_VERSION {
            return None;
        }
        Some(Self {
            packet_number: u32::from_le_bytes(buf[8..12].try_into().ok()?),
            connected_mask: u32::from_le_bytes(buf[12..16].try_into().ok()?),
            buttons: u16::from_le_bytes(buf[16..18].try_into().ok()?),
            left_trigger: buf[18],
            right_trigger: buf[19],
            thumb_lx: i16::from_le_bytes(buf[20..22].try_into().ok()?),
            thumb_ly: i16::from_le_bytes(buf[22..24].try_into().ok()?),
            thumb_rx: i16::from_le_bytes(buf[24..26].try_into().ok()?),
            thumb_ry: i16::from_le_bytes(buf[26..28].try_into().ok()?),
        })
    }

    pub fn set_stick(&mut self, stick: Stick, x: f32, y: f32) {
        let sx = norm_to_i16(x);
        let sy = norm_to_i16(y);
        match stick {
            Stick::Left => {
                self.thumb_lx = sx;
                self.thumb_ly = sy;
            }
            Stick::Right => {
                self.thumb_rx = sx;
                self.thumb_ry = sy;
            }
        }
        self.packet_number = self.packet_number.wrapping_add(1);
    }

    pub fn set_trigger(&mut self, trigger: Trigger, value: f32) {
        let v = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        match trigger {
            Trigger::Left => self.left_trigger = v,
            Trigger::Right => self.right_trigger = v,
        }
        self.packet_number = self.packet_number.wrapping_add(1);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stick {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Left,
    Right,
}

pub fn norm_to_i16(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

pub fn parse_button(name: &str) -> Result<u16, String> {
    let lower = name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "a" | "cross" => Ok(XINPUT_A),
        "b" | "circle" => Ok(XINPUT_B),
        "x" | "square" => Ok(XINPUT_X),
        "y" | "triangle" => Ok(XINPUT_Y),
        "lb" | "l1" | "left_shoulder" => Ok(XINPUT_LEFT_SHOULDER),
        "rb" | "r1" | "right_shoulder" => Ok(XINPUT_RIGHT_SHOULDER),
        "start" | "menu" => Ok(XINPUT_START),
        "back" | "select" | "view" => Ok(XINPUT_BACK),
        "guide" | "xbox" | "home" => Ok(XINPUT_GUIDE),
        "ls" | "l3" | "left_thumb" => Ok(XINPUT_LEFT_THUMB),
        "rs" | "r3" | "right_thumb" => Ok(XINPUT_RIGHT_THUMB),
        "up" | "dpad_up" => Ok(XINPUT_DPAD_UP),
        "down" | "dpad_down" => Ok(XINPUT_DPAD_DOWN),
        "left" | "dpad_left" => Ok(XINPUT_DPAD_LEFT),
        "right" | "dpad_right" => Ok(XINPUT_DPAD_RIGHT),
        _ => Err(format!("unknown gamepad button: {name}")),
    }
}

pub fn parse_stick(name: &str) -> Result<Stick, String> {
    match name.trim().to_ascii_lowercase().as_str() {
        "left" | "l" | "ls" => Ok(Stick::Left),
        "right" | "r" | "rs" => Ok(Stick::Right),
        _ => Err(format!("unknown stick '{name}' (expected left or right)")),
    }
}

pub fn parse_trigger(name: &str) -> Result<Trigger, String> {
    match name.trim().to_ascii_lowercase().as_str() {
        "left" | "lt" | "l2" => Ok(Trigger::Left),
        "right" | "rt" | "r2" => Ok(Trigger::Right),
        _ => Err(format!(
            "unknown trigger '{name}' (expected left/lt or right/rt)"
        )),
    }
}

pub fn to_wine_z_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::from("Z:");
    for ch in raw.chars() {
        if ch == '/' {
            out.push('\\');
        } else {
            out.push(ch);
        }
    }
    out
}

pub struct GamepadStateFile {
    file: File,
    state: KpgState,
}

impl GamepadStateFile {
    pub fn create(path: &Path, state: KpgState) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path)?;
        let handle = Self { file, state };
        handle.flush()?;
        Ok(handle)
    }

    pub fn state(&self) -> &KpgState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut KpgState {
        &mut self.state
    }

    pub fn flush(&self) -> io::Result<()> {
        let bytes = self.state.encode();
        let rc = unsafe {
            libc::pwrite(
                self.file.as_raw_fd(),
                bytes.as_ptr().cast::<libc::c_void>(),
                bytes.len(),
                0,
            )
        };
        if rc != bytes.len() as isize {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn kpg_state_roundtrip_and_file_write() {
        let mut s = KpgState {
            buttons: parse_button("a").unwrap() | parse_button("start").unwrap(),
            ..Default::default()
        };
        s.set_stick(Stick::Left, -1.0, 0.5);
        s.set_trigger(Trigger::Right, 1.0);
        let bytes = s.encode();
        assert_eq!(bytes.len(), KPG_FILE_SIZE);
        let decoded = KpgState::decode(&bytes).unwrap();
        assert_eq!(decoded, s);
        assert_eq!(decoded.right_trigger, 255);
        assert_eq!(decoded.thumb_lx, -32767);

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp = std::env::temp_dir().join(format!("krait_kpg_test_{stamp}.bin"));
        let mut gf = GamepadStateFile::create(&tmp, s.clone()).unwrap();
        gf.state_mut().reset_inputs();
        gf.flush().unwrap();
        let raw = fs::read(&tmp).unwrap();
        let reloaded = KpgState::decode(&raw).unwrap();
        assert_eq!(reloaded.buttons, 0);
        assert_eq!(reloaded.thumb_lx, 0);
        assert!(reloaded.packet_number > s.packet_number);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn converts_unix_path_to_wine_z_path() {
        assert_eq!(
            to_wine_z_path(Path::new("/tmp/session/gamepad_state.bin")),
            "Z:\\tmp\\session\\gamepad_state.bin"
        );
    }
}
