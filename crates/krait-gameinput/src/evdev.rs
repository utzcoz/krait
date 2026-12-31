// SPDX-License-Identifier: GPL-3.0-only

use crate::types::{
    GAMEINPUT_SYSTEM_BUTTON_GUIDE, GAMEINPUT_SYSTEM_BUTTON_NONE, GAMEINPUT_SYSTEM_BUTTON_SHARE,
};
use crate::{
    input_state, KraitGamepadState, VirtualGamepad, KRAIT_BTN_A, KRAIT_BTN_B, KRAIT_BTN_DPAD_DOWN,
    KRAIT_BTN_DPAD_LEFT, KRAIT_BTN_DPAD_RIGHT, KRAIT_BTN_DPAD_UP, KRAIT_BTN_LEFT_SHOULDER,
    KRAIT_BTN_LEFT_THUMB, KRAIT_BTN_MENU, KRAIT_BTN_RIGHT_SHOULDER, KRAIT_BTN_RIGHT_THUMB,
    KRAIT_BTN_VIEW, KRAIT_BTN_X, KRAIT_BTN_Y,
};
use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::sync::{Mutex, OnceLock};

pub const EV_SYN: u16 = 0x00;
pub const SYN_REPORT: u16 = 0x00;
pub const EV_KEY: u16 = 0x01;
pub const EV_ABS: u16 = 0x03;

pub const BTN_SOUTH: u16 = 0x130;
pub const BTN_EAST: u16 = 0x131;
pub const BTN_X: u16 = 0x133;
pub const BTN_Y: u16 = 0x134;
pub const BTN_TL: u16 = 0x136;
pub const BTN_TR: u16 = 0x137;
pub const BTN_SELECT: u16 = 0x13A;
pub const BTN_START: u16 = 0x13B;
pub const BTN_MODE: u16 = 0x13C;
pub const BTN_THUMBL: u16 = 0x13D;
pub const BTN_THUMBR: u16 = 0x13E;
pub const BTN_DPAD_UP: u16 = 0x220;
pub const BTN_DPAD_DOWN: u16 = 0x221;
pub const BTN_DPAD_LEFT: u16 = 0x222;
pub const BTN_DPAD_RIGHT: u16 = 0x223;
pub const KEY_RECORD: u16 = 167;

pub const ABS_X: u16 = 0x00;
pub const ABS_Y: u16 = 0x01;
pub const ABS_Z: u16 = 0x02;
pub const ABS_RX: u16 = 0x03;
pub const ABS_RY: u16 = 0x04;
pub const ABS_RZ: u16 = 0x05;
pub const ABS_HAT0X: u16 = 0x10;
pub const ABS_HAT0Y: u16 = 0x11;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RawInputEvent {
    pub tv_sec: libc::time_t,
    pub tv_usec: libc::suseconds_t,
    pub type_: u16,
    pub code: u16,
    pub value: i32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct EvdevAbsRange {
    pub min: i32,
    pub max: i32,
}

impl EvdevAbsRange {
    pub fn signed_default() -> Self {
        Self {
            min: -32768,
            max: 32767,
        }
    }

    pub fn trigger_default() -> Self {
        Self { min: 0, max: 255 }
    }

    pub fn normalize_axis(self, value: i32) -> f32 {
        if self.max <= self.min {
            return 0.0;
        }
        let span = (self.max - self.min) as f32;
        let norm = ((value - self.min) as f32 / span) * 2.0 - 1.0;
        norm.clamp(-1.0, 1.0)
    }

    pub fn normalize_trigger(self, value: i32) -> f32 {
        if self.max <= self.min {
            return 0.0;
        }
        let span = (self.max - self.min) as f32;
        ((value - self.min) as f32 / span).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct EvdevGamepadSample {
    pub gamepad: KraitGamepadState,
    pub system_buttons: u32,
}

pub struct EvdevGamepadMapper {
    state: KraitGamepadState,
    system_buttons: u32,
    hat_x: i32,
    hat_y: i32,
    dirty: bool,
    ranges: [EvdevAbsRange; 6],
}

impl Default for EvdevGamepadMapper {
    fn default() -> Self {
        Self::new()
    }
}

impl EvdevGamepadMapper {
    pub fn new() -> Self {
        Self {
            state: KraitGamepadState::default(),
            system_buttons: GAMEINPUT_SYSTEM_BUTTON_NONE,
            hat_x: 0,
            hat_y: 0,
            dirty: false,
            ranges: [
                EvdevAbsRange::signed_default(),
                EvdevAbsRange::signed_default(),
                EvdevAbsRange::trigger_default(),
                EvdevAbsRange::signed_default(),
                EvdevAbsRange::signed_default(),
                EvdevAbsRange::trigger_default(),
            ],
        }
    }

    pub fn set_axis_range(&mut self, code: u16, range: EvdevAbsRange) {
        if (code as usize) < self.ranges.len() && range.max > range.min {
            self.ranges[code as usize] = range;
        }
    }

    fn set_btn(&mut self, mask: u32, pressed: bool) {
        if pressed {
            self.state.buttons |= mask;
        } else {
            self.state.buttons &= !mask;
        }
        self.dirty = true;
    }

    fn set_sys_btn(&mut self, mask: u32, pressed: bool) {
        if pressed {
            self.system_buttons |= mask;
        } else {
            self.system_buttons &= !mask;
        }
        self.dirty = true;
    }

    pub fn apply_event(&mut self, ev: RawInputEvent) -> Option<EvdevGamepadSample> {
        match ev.type_ {
            EV_KEY => {
                let pressed = ev.value != 0;
                match ev.code {
                    BTN_SOUTH => self.set_btn(KRAIT_BTN_A, pressed),
                    BTN_EAST => self.set_btn(KRAIT_BTN_B, pressed),
                    BTN_X => self.set_btn(KRAIT_BTN_X, pressed),
                    BTN_Y => self.set_btn(KRAIT_BTN_Y, pressed),
                    BTN_TL => self.set_btn(KRAIT_BTN_LEFT_SHOULDER, pressed),
                    BTN_TR => self.set_btn(KRAIT_BTN_RIGHT_SHOULDER, pressed),
                    BTN_THUMBL => self.set_btn(KRAIT_BTN_LEFT_THUMB, pressed),
                    BTN_THUMBR => self.set_btn(KRAIT_BTN_RIGHT_THUMB, pressed),
                    BTN_SELECT => self.set_btn(KRAIT_BTN_VIEW, pressed),
                    BTN_START => self.set_btn(KRAIT_BTN_MENU, pressed),
                    BTN_DPAD_UP => self.set_btn(KRAIT_BTN_DPAD_UP, pressed),
                    BTN_DPAD_DOWN => self.set_btn(KRAIT_BTN_DPAD_DOWN, pressed),
                    BTN_DPAD_LEFT => self.set_btn(KRAIT_BTN_DPAD_LEFT, pressed),
                    BTN_DPAD_RIGHT => self.set_btn(KRAIT_BTN_DPAD_RIGHT, pressed),
                    BTN_MODE => self.set_sys_btn(GAMEINPUT_SYSTEM_BUTTON_GUIDE, pressed),
                    KEY_RECORD => self.set_sys_btn(GAMEINPUT_SYSTEM_BUTTON_SHARE, pressed),
                    _ => {}
                }
            }
            EV_ABS => match ev.code {
                ABS_X => {
                    self.state.left_thumbstick_x =
                        self.ranges[ABS_X as usize].normalize_axis(ev.value);
                    self.dirty = true;
                }
                ABS_Y => {
                    self.state.left_thumbstick_y =
                        -self.ranges[ABS_Y as usize].normalize_axis(ev.value);
                    self.dirty = true;
                }
                ABS_Z => {
                    self.state.left_trigger =
                        self.ranges[ABS_Z as usize].normalize_trigger(ev.value);
                    self.dirty = true;
                }
                ABS_RX => {
                    self.state.right_thumbstick_x =
                        self.ranges[ABS_RX as usize].normalize_axis(ev.value);
                    self.dirty = true;
                }
                ABS_RY => {
                    self.state.right_thumbstick_y =
                        -self.ranges[ABS_RY as usize].normalize_axis(ev.value);
                    self.dirty = true;
                }
                ABS_RZ => {
                    self.state.right_trigger =
                        self.ranges[ABS_RZ as usize].normalize_trigger(ev.value);
                    self.dirty = true;
                }
                ABS_HAT0X => {
                    self.hat_x = ev.value;
                    self.set_btn(KRAIT_BTN_DPAD_LEFT, self.hat_x < 0);
                    self.set_btn(KRAIT_BTN_DPAD_RIGHT, self.hat_x > 0);
                }
                ABS_HAT0Y => {
                    self.hat_y = ev.value;
                    self.set_btn(KRAIT_BTN_DPAD_UP, self.hat_y < 0);
                    self.set_btn(KRAIT_BTN_DPAD_DOWN, self.hat_y > 0);
                }
                _ => {}
            },
            EV_SYN if ev.code == SYN_REPORT && self.dirty => {
                self.dirty = false;
                return Some(EvdevGamepadSample {
                    gamepad: self.state,
                    system_buttons: self.system_buttons,
                });
            }
            _ => {}
        }
        None
    }
}

#[repr(C)]
#[derive(Default)]
struct InputAbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[cfg(target_os = "linux")]
const fn ior(ty: u8, nr: u8, size: usize) -> libc::Ioctl {
    ((2u32 << 30) | ((size as u32) << 16) | ((ty as u32) << 8) | (nr as u32)) as libc::Ioctl
}

#[cfg(target_os = "linux")]
fn evdev_is_gamepad(fd: libc::c_int) -> bool {
    let mut key_bits = [0u8; 96];
    let rc = unsafe {
        libc::ioctl(
            fd,
            ior(b'E', 0x20 + EV_KEY as u8, key_bits.len()),
            key_bits.as_mut_ptr(),
        )
    };
    if rc < 0 {
        return false;
    }
    let has_bit = |code: u16| -> bool {
        let byte = (code / 8) as usize;
        let bit = code % 8;
        byte < key_bits.len() && (key_bits[byte] & (1u8 << bit)) != 0
    };
    has_bit(BTN_SOUTH) && (has_bit(BTN_EAST) || has_bit(BTN_START))
}

struct OpenEvdevDevice {
    fd: libc::c_int,
    device_id: u32,
    mapper: EvdevGamepadMapper,
}

impl Drop for OpenEvdevDevice {
    fn drop(&mut self) {
        if self.fd >= 0 {
            unsafe {
                libc::close(self.fd);
            }
        }
    }
}

struct EvdevRegistry {
    open: HashMap<String, OpenEvdevDevice>,
}

fn evdev_registry() -> &'static Mutex<EvdevRegistry> {
    static REG: OnceLock<Mutex<EvdevRegistry>> = OnceLock::new();
    REG.get_or_init(|| {
        Mutex::new(EvdevRegistry {
            open: HashMap::new(),
        })
    })
}

#[cfg(target_os = "linux")]
pub fn poll_evdev_devices() -> u32 {
    let mut reg = evdev_registry().lock().unwrap_or_else(|e| e.into_inner());
    let mut seen = Vec::new();
    let mut events_read = 0u32;

    if let Ok(entries) = fs::read_dir("/dev/input") {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if !fname.starts_with("event") {
                continue;
            }
            let path = entry.path().to_string_lossy().into_owned();
            seen.push(path.clone());
            if reg.open.contains_key(&path) {
                continue;
            }
            let Ok(cpath) = CString::new(path.as_str()) else {
                continue;
            };
            let fd = unsafe { libc::open(cpath.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK) };
            if fd < 0 {
                continue;
            }
            if !evdev_is_gamepad(fd) {
                unsafe {
                    libc::close(fd);
                }
                continue;
            }
            let mut mapper = EvdevGamepadMapper::new();
            for abs_code in [ABS_X, ABS_Y, ABS_Z, ABS_RX, ABS_RY, ABS_RZ] {
                let mut info = InputAbsInfo::default();
                let rc = unsafe {
                    libc::ioctl(
                        fd,
                        ior(
                            b'E',
                            0x40 + abs_code as u8,
                            std::mem::size_of::<InputAbsInfo>(),
                        ),
                        &mut info,
                    )
                };
                if rc >= 0 && info.maximum > info.minimum {
                    mapper.set_axis_range(
                        abs_code,
                        EvdevAbsRange {
                            min: info.minimum,
                            max: info.maximum,
                        },
                    );
                }
            }
            let device_id = VirtualGamepad::attach();
            reg.open.insert(
                path,
                OpenEvdevDevice {
                    fd,
                    device_id,
                    mapper,
                },
            );
        }
    }

    reg.open.retain(|path, dev| {
        if seen.contains(path) {
            true
        } else {
            VirtualGamepad::detach(dev.device_id);
            false
        }
    });

    let mut samples: Vec<(u32, EvdevGamepadSample)> = Vec::new();
    for dev in reg.open.values_mut() {
        let mut ev = RawInputEvent::default();
        let ev_sz = std::mem::size_of::<RawInputEvent>();
        for _ in 0..64 {
            let n = unsafe { libc::read(dev.fd, (&mut ev as *mut RawInputEvent).cast(), ev_sz) };
            if n != ev_sz as isize {
                break;
            }
            events_read += 1;
            if let Some(sample) = dev.mapper.apply_event(ev) {
                samples.push((dev.device_id, sample));
            }
        }
    }
    drop(reg);

    for (device_id, sample) in samples {
        VirtualGamepad::inject_state(device_id, sample.gamepad);
        VirtualGamepad::inject_system_buttons(device_id, sample.system_buttons);
        let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rec) = st.devices.get_mut(&device_id) {
            rec.system_buttons = sample.system_buttons;
        }
    }

    events_read
}

#[cfg(not(target_os = "linux"))]
pub fn poll_evdev_devices() -> u32 {
    0
}
