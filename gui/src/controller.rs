// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerAction {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    Secondary,
    Search,
    PrevTab,
    NextTab,
    Guide,
    Menu,
    View,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControllerEvent {
    Connected { name: String, count: usize },
    Disconnected { count: usize },
    Action(ControllerAction),
}

pub struct ControllerHandle {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for ControllerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

// Linux input event constants.
const EV_SYN: u16 = 0x00;
const SYN_REPORT: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;

const BTN_SOUTH: u16 = 0x130;
const BTN_EAST: u16 = 0x131;
// Linux <linux/input-event-codes.h> aliases BTN_X == BTN_NORTH (0x133) and BTN_Y == BTN_WEST (0x134).
const BTN_X: u16 = 0x133;
const BTN_Y: u16 = 0x134;
const BTN_TL: u16 = 0x136;
const BTN_TR: u16 = 0x137;
const BTN_SELECT: u16 = 0x13a;
const BTN_START: u16 = 0x13b;
const BTN_MODE: u16 = 0x13c;
const BTN_DPAD_UP: u16 = 0x220;
const BTN_DPAD_DOWN: u16 = 0x221;
const BTN_DPAD_LEFT: u16 = 0x222;
const BTN_DPAD_RIGHT: u16 = 0x223;

const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_Z: u16 = 0x02;
const ABS_RZ: u16 = 0x05;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;

const JS_EVENT_BUTTON: u8 = 0x01;
const JS_EVENT_AXIS: u8 = 0x02;
const JS_EVENT_INIT: u8 = 0x80;

// KPG1 virtual gamepad state constants (matching krait-play).
const KPG_MAGIC: u32 = 0x4B50_4731;
const KPG_VERSION: u32 = 1;
const KPG_FILE_SIZE: usize = 64;
const XINPUT_DPAD_UP: u16 = 0x0001;
const XINPUT_DPAD_DOWN: u16 = 0x0002;
const XINPUT_DPAD_LEFT: u16 = 0x0004;
const XINPUT_DPAD_RIGHT: u16 = 0x0008;
const XINPUT_START: u16 = 0x0010;
const XINPUT_BACK: u16 = 0x0020;
const XINPUT_LEFT_SHOULDER: u16 = 0x0100;
const XINPUT_RIGHT_SHOULDER: u16 = 0x0200;
const XINPUT_GUIDE: u16 = 0x0400;
const XINPUT_A: u16 = 0x1000;
const XINPUT_B: u16 = 0x2000;
const XINPUT_X: u16 = 0x4000;
const XINPUT_Y: u16 = 0x8000;

const STICK_PRESS_THRESHOLD: f32 = 0.45;
const STICK_RELEASE_THRESHOLD: f32 = 0.25;
const TRIGGER_PRESS_THRESHOLD: f32 = 0.65;
const TRIGGER_RELEASE_THRESHOLD: f32 = 0.30;
const INITIAL_REPEAT_DELAY: Duration = Duration::from_millis(420);
const REPEAT_INTERVAL: Duration = Duration::from_millis(140);

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct InputEvent {
    tv_sec: libc::time_t,
    tv_usec: libc::suseconds_t,
    type_: u16,
    code: u16,
    value: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct InputAbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct JsEvent {
    time: u32,
    value: i16,
    type_: u8,
    number: u8,
}

#[cfg(target_os = "linux")]
const IOC_NRBITS: u32 = 8;
#[cfg(target_os = "linux")]
const IOC_TYPEBITS: u32 = 8;
#[cfg(target_os = "linux")]
const IOC_SIZEBITS: u32 = 14;
#[cfg(target_os = "linux")]
const IOC_NRSHIFT: u32 = 0;
#[cfg(target_os = "linux")]
const IOC_TYPESHIFT: u32 = IOC_NRSHIFT + IOC_NRBITS;
#[cfg(target_os = "linux")]
const IOC_SIZESHIFT: u32 = IOC_TYPESHIFT + IOC_TYPEBITS;
#[cfg(target_os = "linux")]
const IOC_DIRSHIFT: u32 = IOC_SIZESHIFT + IOC_SIZEBITS;
#[cfg(target_os = "linux")]
const IOC_READ: u32 = 2;

#[cfg(target_os = "linux")]
const fn ior(ty: u8, nr: u8, size: usize) -> libc::Ioctl {
    let raw = (IOC_READ << IOC_DIRSHIFT)
        | ((ty as u32) << IOC_TYPESHIFT)
        | ((nr as u32) << IOC_NRSHIFT)
        | ((size as u32) << IOC_SIZESHIFT);
    raw as libc::Ioctl
}

#[cfg(target_os = "linux")]
const fn eviocgname(len: usize) -> libc::Ioctl {
    ior(b'E', 0x06, len)
}

#[cfg(target_os = "linux")]
const fn eviocgbit(ev: u8, len: usize) -> libc::Ioctl {
    ior(b'E', 0x20 + ev, len)
}

#[cfg(target_os = "linux")]
const fn eviocgabs(abs: u8) -> libc::Ioctl {
    ior(b'E', 0x40 + abs, std::mem::size_of::<InputAbsInfo>())
}

#[cfg(target_os = "linux")]
const fn jsiocgname(len: usize) -> libc::Ioctl {
    ior(b'j', 0x13, len)
}

pub fn map_evdev_button(code: u16) -> Option<ControllerAction> {
    match code {
        BTN_SOUTH => Some(ControllerAction::Confirm),
        BTN_EAST => Some(ControllerAction::Back),
        BTN_X => Some(ControllerAction::Secondary),
        BTN_Y => Some(ControllerAction::Search),
        BTN_TL => Some(ControllerAction::PrevTab),
        BTN_TR => Some(ControllerAction::NextTab),
        BTN_MODE => Some(ControllerAction::Guide),
        BTN_START => Some(ControllerAction::Menu),
        BTN_SELECT => Some(ControllerAction::View),
        BTN_DPAD_UP => Some(ControllerAction::Up),
        BTN_DPAD_DOWN => Some(ControllerAction::Down),
        BTN_DPAD_LEFT => Some(ControllerAction::Left),
        BTN_DPAD_RIGHT => Some(ControllerAction::Right),
        _ => None,
    }
}

pub fn map_jsdev_button(number: u8) -> Option<ControllerAction> {
    match number {
        0 => Some(ControllerAction::Confirm),
        1 => Some(ControllerAction::Back),
        2 => Some(ControllerAction::Secondary),
        3 => Some(ControllerAction::Search),
        4 => Some(ControllerAction::PrevTab),
        5 => Some(ControllerAction::NextTab),
        6 => Some(ControllerAction::View),
        7 => Some(ControllerAction::Menu),
        8 => Some(ControllerAction::Guide),
        _ => None,
    }
}

pub fn normalize_axis(value: i32, min: i32, max: i32) -> f32 {
    if max <= min {
        return 0.0;
    }
    let span = (max as f64) - (min as f64);
    let mid = (min as f64) + span * 0.5;
    let half = span * 0.5;
    if half <= f64::EPSILON {
        return 0.0;
    }
    (((value as f64) - mid) / half).clamp(-1.0, 1.0) as f32
}

pub fn normalize_trigger(value: i32, min: i32, max: i32) -> f32 {
    if max <= min {
        return 0.0;
    }
    (((value as f64) - (min as f64)) / ((max as f64) - (min as f64))).clamp(0.0, 1.0) as f32
}

#[derive(Debug, Default)]
struct DirectionalRepeater {
    held: (i8, i8),
    next_repeat: Option<Instant>,
    stick_dir: (i8, i8),
    hat_dir: (i8, i8),
    dpad_up: bool,
    dpad_down: bool,
    dpad_left: bool,
    dpad_right: bool,
    lt_held: bool,
    rt_held: bool,
}

impl DirectionalRepeater {
    fn update_stick_x(&mut self, norm: f32) {
        self.stick_dir.0 = axis_with_hysteresis(norm, self.stick_dir.0);
    }

    fn update_stick_y(&mut self, norm: f32) {
        self.stick_dir.1 = axis_with_hysteresis(norm, self.stick_dir.1);
    }

    fn update_hat_x(&mut self, val: i32) {
        self.hat_dir.0 = val.signum() as i8;
    }

    fn update_hat_y(&mut self, val: i32) {
        self.hat_dir.1 = val.signum() as i8;
    }

    fn update_dpad(&mut self, action: ControllerAction, pressed: bool) {
        match action {
            ControllerAction::Up => self.dpad_up = pressed,
            ControllerAction::Down => self.dpad_down = pressed,
            ControllerAction::Left => self.dpad_left = pressed,
            ControllerAction::Right => self.dpad_right = pressed,
            _ => {}
        }
    }

    fn update_trigger(&mut self, is_left: bool, norm: f32) -> Option<ControllerAction> {
        let held = if is_left {
            &mut self.lt_held
        } else {
            &mut self.rt_held
        };
        if !*held && norm >= TRIGGER_PRESS_THRESHOLD {
            *held = true;
            return Some(if is_left {
                ControllerAction::PageUp
            } else {
                ControllerAction::PageDown
            });
        }
        if *held && norm <= TRIGGER_RELEASE_THRESHOLD {
            *held = false;
        }
        None
    }

    fn current_dir(&self) -> (i8, i8) {
        let dx = if self.dpad_left && !self.dpad_right {
            -1
        } else if self.dpad_right && !self.dpad_left {
            1
        } else if self.hat_dir.0 != 0 {
            self.hat_dir.0
        } else {
            self.stick_dir.0
        };
        let dy = if self.dpad_up && !self.dpad_down {
            -1
        } else if self.dpad_down && !self.dpad_up {
            1
        } else if self.hat_dir.1 != 0 {
            self.hat_dir.1
        } else {
            self.stick_dir.1
        };
        (dx, dy)
    }

    fn is_active(&self) -> bool {
        self.held != (0, 0)
    }

    fn poll(&mut self, now: Instant) -> Vec<ControllerAction> {
        let dir = self.current_dir();
        let mut out = Vec::new();
        if dir != self.held {
            self.held = dir;
            if dir != (0, 0) {
                push_dir_actions(dir, &mut out);
                self.next_repeat = Some(now + INITIAL_REPEAT_DELAY);
            } else {
                self.next_repeat = None;
            }
        } else if dir != (0, 0) {
            if let Some(deadline) = self.next_repeat {
                if now >= deadline {
                    push_dir_actions(dir, &mut out);
                    self.next_repeat = Some(now + REPEAT_INTERVAL);
                }
            }
        }
        out
    }
}

fn axis_with_hysteresis(norm: f32, prev: i8) -> i8 {
    match prev {
        1 if norm >= STICK_RELEASE_THRESHOLD => 1,
        -1 if norm <= -STICK_RELEASE_THRESHOLD => -1,
        _ if norm >= STICK_PRESS_THRESHOLD => 1,
        _ if norm <= -STICK_PRESS_THRESHOLD => -1,
        _ => 0,
    }
}

fn push_dir_actions(dir: (i8, i8), out: &mut Vec<ControllerAction>) {
    if dir.0 < 0 {
        out.push(ControllerAction::Left);
    } else if dir.0 > 0 {
        out.push(ControllerAction::Right);
    }
    if dir.1 < 0 {
        out.push(ControllerAction::Up);
    } else if dir.1 > 0 {
        out.push(ControllerAction::Down);
    }
}

const KPG_DISCONNECT_MISS_THRESHOLD: u8 = 3;

#[derive(Debug, Default)]
struct KpgVirtualState {
    connected: bool,
    prev_buttons: u16,
    miss_count: u8,
    repeater: DirectionalRepeater,
}

impl KpgVirtualState {
    fn record_read_miss(&mut self) {
        self.miss_count = self.miss_count.saturating_add(1);
        if self.miss_count >= KPG_DISCONNECT_MISS_THRESHOLD {
            self.connected = false;
            self.prev_buttons = 0;
            self.repeater = DirectionalRepeater::default();
        }
    }

    fn decode_packet(buf: &[u8]) -> Option<(bool, u16, u8, u8, i16, i16)> {
        if buf.len() < KPG_FILE_SIZE {
            return None;
        }
        let magic = u32::from_le_bytes(buf[0..4].try_into().ok()?);
        let version = u32::from_le_bytes(buf[4..8].try_into().ok()?);
        if magic != KPG_MAGIC || version != KPG_VERSION {
            return None;
        }
        let connected_mask = u32::from_le_bytes(buf[12..16].try_into().ok()?);
        let buttons = u16::from_le_bytes(buf[16..18].try_into().ok()?);
        let lt = buf[18];
        let rt = buf[19];
        let lx = i16::from_le_bytes(buf[20..22].try_into().ok()?);
        let ly = i16::from_le_bytes(buf[22..24].try_into().ok()?);
        Some((connected_mask != 0, buttons, lt, rt, lx, ly))
    }

    fn ingest(&mut self, buf: &[u8], now: Instant) -> Vec<ControllerAction> {
        let Some((connected, buttons, lt, rt, lx, ly)) = Self::decode_packet(buf) else {
            self.record_read_miss();
            return Vec::new();
        };
        self.miss_count = 0;
        if !connected {
            self.connected = false;
            self.prev_buttons = 0;
            self.repeater = DirectionalRepeater::default();
            return Vec::new();
        }
        self.connected = true;
        let rising = buttons & !self.prev_buttons;
        self.prev_buttons = buttons;

        let mut actions = Vec::new();
        for (mask, act) in [
            (XINPUT_A, ControllerAction::Confirm),
            (XINPUT_B, ControllerAction::Back),
            (XINPUT_X, ControllerAction::Secondary),
            (XINPUT_Y, ControllerAction::Search),
            (XINPUT_LEFT_SHOULDER, ControllerAction::PrevTab),
            (XINPUT_RIGHT_SHOULDER, ControllerAction::NextTab),
            (XINPUT_GUIDE, ControllerAction::Guide),
            (XINPUT_START, ControllerAction::Menu),
            (XINPUT_BACK, ControllerAction::View),
        ] {
            if rising & mask != 0 {
                actions.push(act);
            }
        }
        self.repeater
            .update_dpad(ControllerAction::Up, buttons & XINPUT_DPAD_UP != 0);
        self.repeater
            .update_dpad(ControllerAction::Down, buttons & XINPUT_DPAD_DOWN != 0);
        self.repeater
            .update_dpad(ControllerAction::Left, buttons & XINPUT_DPAD_LEFT != 0);
        self.repeater
            .update_dpad(ControllerAction::Right, buttons & XINPUT_DPAD_RIGHT != 0);
        let stick_x = normalize_axis(lx as i32, i16::MIN as i32, i16::MAX as i32);
        // XInput / KPG1 Y axis is positive-up; invert to screen-space positive-down.
        let stick_y = -normalize_axis(ly as i32, i16::MIN as i32, i16::MAX as i32);
        self.repeater.update_stick_x(stick_x);
        self.repeater.update_stick_y(stick_y);
        if let Some(a) = self.repeater.update_trigger(true, lt as f32 / 255.0) {
            actions.push(a);
        }
        if let Some(a) = self.repeater.update_trigger(false, rt as f32 / 255.0) {
            actions.push(a);
        }
        actions.extend(self.repeater.poll(now));
        actions
    }
}

struct OpenEvdev {
    file: fs::File,
    name: String,
    abs_ranges: HashMap<u16, (i32, i32)>,
    repeater: DirectionalRepeater,
}

struct OpenJsdev {
    file: fs::File,
    name: String,
    repeater: DirectionalRepeater,
}

#[cfg(target_os = "linux")]
fn bit_is_set(bits: &[u8], bit: usize) -> bool {
    let byte = bit / 8;
    let offset = bit % 8;
    bits.get(byte).is_some_and(|b| (b & (1 << offset)) != 0)
}

#[cfg(target_os = "linux")]
fn parse_c_name(buf: &[u8], fallback: &str) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let s = String::from_utf8_lossy(&buf[..end]).trim().to_owned();
    if s.is_empty() {
        fallback.to_owned()
    } else {
        s
    }
}

#[cfg(target_os = "linux")]
fn try_open_evdev(path: &Path) -> Option<OpenEvdev> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .ok()?;
    let fd = file.as_raw_fd();

    let mut ev_bits = [0u8; 8];
    let rc = unsafe { libc::ioctl(fd, eviocgbit(0, ev_bits.len()), ev_bits.as_mut_ptr()) };
    if rc < 0 || !bit_is_set(&ev_bits, EV_KEY as usize) {
        return None;
    }

    let mut key_bits = [0u8; 96];
    let rc = unsafe {
        libc::ioctl(
            fd,
            eviocgbit(EV_KEY as u8, key_bits.len()),
            key_bits.as_mut_ptr(),
        )
    };
    if rc < 0 || !bit_is_set(&key_bits, BTN_SOUTH as usize) {
        return None;
    }

    let mut name_buf = [0u8; 128];
    let nrc = unsafe { libc::ioctl(fd, eviocgname(name_buf.len()), name_buf.as_mut_ptr()) };
    let name = if nrc >= 0 {
        parse_c_name(&name_buf, "Game Controller")
    } else {
        "Game Controller".to_owned()
    };

    let mut abs_ranges = HashMap::new();
    for code in [ABS_X, ABS_Y, ABS_Z, ABS_RZ, ABS_HAT0X, ABS_HAT0Y] {
        let mut info = InputAbsInfo::default();
        let arc = unsafe { libc::ioctl(fd, eviocgabs(code as u8), &mut info as *mut InputAbsInfo) };
        if arc >= 0 {
            abs_ranges.insert(code, (info.minimum, info.maximum));
        }
    }

    Some(OpenEvdev {
        file,
        name,
        abs_ranges,
        repeater: DirectionalRepeater::default(),
    })
}

#[cfg(target_os = "linux")]
fn try_open_jsdev(path: &Path) -> Option<OpenJsdev> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .ok()?;
    let fd = file.as_raw_fd();
    let mut name_buf = [0u8; 128];
    let nrc = unsafe { libc::ioctl(fd, jsiocgname(name_buf.len()), name_buf.as_mut_ptr()) };
    let name = if nrc >= 0 {
        parse_c_name(&name_buf, "Game Controller")
    } else {
        "Game Controller".to_owned()
    };
    Some(OpenJsdev {
        file,
        name,
        repeater: DirectionalRepeater::default(),
    })
}

#[cfg(target_os = "linux")]
fn read_raw_structs<T: Copy>(fd: libc::c_int) -> Result<Vec<T>, bool> {
    let mut out = Vec::new();
    let elem_size = std::mem::size_of::<T>();
    let mut buf = [std::mem::MaybeUninit::<T>::uninit(); 32];
    let byte_cap = std::mem::size_of_val(&buf);
    loop {
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), byte_cap) };
        if n < 0 {
            let err = std::io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::EAGAIN) => break,
                Some(libc::EINTR) => continue,
                Some(libc::ENODEV) | Some(libc::EIO) | Some(libc::EBADF) => return Err(true),
                _ => break,
            }
        }
        if n == 0 {
            break;
        }
        let count = (n as usize) / elem_size;
        for slot in &buf[..count] {
            // SAFETY: kernel wrote count complete T elements into buf.
            out.push(unsafe { slot.assume_init() });
        }
        if (n as usize) < byte_cap {
            break;
        }
    }
    Ok(out)
}

#[cfg(target_os = "linux")]
fn scan_devices(
    evdevs: &mut HashMap<PathBuf, OpenEvdev>,
    jsdevs: &mut HashMap<PathBuf, OpenJsdev>,
    rejected_evdevs: &mut HashSet<PathBuf>,
    last_dir_mtime: &mut Option<std::time::SystemTime>,
) -> Option<String> {
    let mut first_new_name = None;
    let cur_mtime = fs::metadata("/dev/input")
        .ok()
        .and_then(|m| m.modified().ok());
    let dir_changed = cur_mtime != *last_dir_mtime || last_dir_mtime.is_none();
    if dir_changed {
        rejected_evdevs.clear();
        *last_dir_mtime = cur_mtime;
    } else if !evdevs.is_empty() && !rejected_evdevs.is_empty() {
        return None;
    }
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return None;
    };
    let mut ev_paths = Vec::new();
    let mut js_paths = Vec::new();
    let mut present_ev = HashSet::new();
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let s = fname.to_string_lossy();
        let path = entry.path();
        if s.starts_with("event") {
            present_ev.insert(path.clone());
            ev_paths.push(path);
        } else if s.starts_with("js") {
            js_paths.push(path);
        }
    }
    rejected_evdevs.retain(|p| present_ev.contains(p));
    ev_paths.sort();
    js_paths.sort();

    for path in ev_paths {
        if evdevs.contains_key(&path) || rejected_evdevs.contains(&path) {
            continue;
        }
        if let Some(dev) = try_open_evdev(&path) {
            if first_new_name.is_none() {
                first_new_name = Some(dev.name.clone());
            }
            evdevs.insert(path, dev);
        } else {
            rejected_evdevs.insert(path);
        }
    }
    if evdevs.is_empty() {
        for path in js_paths {
            if jsdevs.contains_key(&path) {
                continue;
            }
            if let Some(dev) = try_open_jsdev(&path) {
                if first_new_name.is_none() {
                    first_new_name = Some(dev.name.clone());
                }
                jsdevs.insert(path, dev);
            }
        }
    } else if !jsdevs.is_empty() {
        jsdevs.clear();
    }
    first_new_name
}

pub fn spawn_controller_monitor<F>(emit: F) -> ControllerHandle
where
    F: Fn(ControllerEvent) + Send + 'static,
{
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let kpg_path = env::var_os("KRAIT_GAMEPAD_STATE_FILE")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty());

    let worker = thread::spawn(move || {
        let mut evdevs: HashMap<PathBuf, OpenEvdev> = HashMap::new();
        let mut jsdevs: HashMap<PathBuf, OpenJsdev> = HashMap::new();
        let mut rejected_evdevs: HashSet<PathBuf> = HashSet::new();
        let mut last_dir_mtime: Option<std::time::SystemTime> = None;
        let mut kpg = KpgVirtualState::default();
        let mut kpg_file: Option<fs::File> = None;
        let mut last_scan: Option<Instant> = None;
        let mut last_count = 0usize;
        let mut last_name = String::new();

        while !stop_c.load(Ordering::Relaxed) {
            let now = Instant::now();
            #[cfg(target_os = "linux")]
            if last_scan.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(1500)) {
                if let Some(name) = scan_devices(
                    &mut evdevs,
                    &mut jsdevs,
                    &mut rejected_evdevs,
                    &mut last_dir_mtime,
                ) {
                    last_name = name;
                }
                last_scan = Some(now);
            }

            let mut actions = Vec::new();
            let mut disconnected_ev = Vec::new();
            for (path, dev) in &mut evdevs {
                #[cfg(target_os = "linux")]
                match read_raw_structs::<InputEvent>(dev.file.as_raw_fd()) {
                    Ok(events) => {
                        for ev in events {
                            match ev.type_ {
                                EV_SYN if ev.code == SYN_REPORT => {
                                    actions.extend(dev.repeater.poll(now));
                                }
                                EV_KEY => {
                                    if let Some(act) = map_evdev_button(ev.code) {
                                        if matches!(
                                            act,
                                            ControllerAction::Up
                                                | ControllerAction::Down
                                                | ControllerAction::Left
                                                | ControllerAction::Right
                                        ) {
                                            dev.repeater.update_dpad(act, ev.value != 0);
                                        } else if ev.value == 1 {
                                            actions.push(act);
                                        }
                                    }
                                }
                                EV_ABS => {
                                    let (min, max) = dev
                                        .abs_ranges
                                        .get(&ev.code)
                                        .copied()
                                        .unwrap_or((-32768, 32767));
                                    match ev.code {
                                        ABS_X => dev
                                            .repeater
                                            .update_stick_x(normalize_axis(ev.value, min, max)),
                                        ABS_Y => dev
                                            .repeater
                                            .update_stick_y(normalize_axis(ev.value, min, max)),
                                        ABS_HAT0X => dev.repeater.update_hat_x(ev.value),
                                        ABS_HAT0Y => dev.repeater.update_hat_y(ev.value),
                                        ABS_Z => {
                                            if let Some(a) = dev.repeater.update_trigger(
                                                true,
                                                normalize_trigger(ev.value, min, max),
                                            ) {
                                                actions.push(a);
                                            }
                                        }
                                        ABS_RZ => {
                                            if let Some(a) = dev.repeater.update_trigger(
                                                false,
                                                normalize_trigger(ev.value, min, max),
                                            ) {
                                                actions.push(a);
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                _ => {}
                            }
                        }
                        actions.extend(dev.repeater.poll(now));
                    }
                    Err(true) => disconnected_ev.push(path.clone()),
                    Err(false) => {}
                }
            }
            for p in disconnected_ev {
                evdevs.remove(&p);
            }

            let mut disconnected_js = Vec::new();
            for (path, dev) in &mut jsdevs {
                #[cfg(target_os = "linux")]
                match read_raw_structs::<JsEvent>(dev.file.as_raw_fd()) {
                    Ok(events) => {
                        for ev in events {
                            if ev.type_ & JS_EVENT_INIT != 0 {
                                continue;
                            }
                            let ty = ev.type_ & !JS_EVENT_INIT;
                            match ty {
                                JS_EVENT_BUTTON => {
                                    if ev.value != 0 {
                                        if let Some(act) = map_jsdev_button(ev.number) {
                                            actions.push(act);
                                        }
                                    }
                                }
                                JS_EVENT_AXIS => match ev.number {
                                    0 => {
                                        dev.repeater.update_stick_x(normalize_axis(
                                            ev.value as i32,
                                            -32767,
                                            32767,
                                        ));
                                        actions.extend(dev.repeater.poll(now));
                                    }
                                    1 => {
                                        dev.repeater.update_stick_y(normalize_axis(
                                            ev.value as i32,
                                            -32767,
                                            32767,
                                        ));
                                        actions.extend(dev.repeater.poll(now));
                                    }
                                    2 => {
                                        if let Some(a) = dev.repeater.update_trigger(
                                            true,
                                            normalize_trigger(ev.value as i32, -32767, 32767),
                                        ) {
                                            actions.push(a);
                                        }
                                    }
                                    5 => {
                                        if let Some(a) = dev.repeater.update_trigger(
                                            false,
                                            normalize_trigger(ev.value as i32, -32767, 32767),
                                        ) {
                                            actions.push(a);
                                        }
                                    }
                                    6 => {
                                        dev.repeater.update_hat_x(ev.value as i32);
                                        actions.extend(dev.repeater.poll(now));
                                    }
                                    7 => {
                                        dev.repeater.update_hat_y(ev.value as i32);
                                        actions.extend(dev.repeater.poll(now));
                                    }
                                    _ => {}
                                },
                                _ => {}
                            }
                        }
                        actions.extend(dev.repeater.poll(now));
                    }
                    Err(true) => disconnected_js.push(path.clone()),
                    Err(false) => {}
                }
            }
            for p in disconnected_js {
                jsdevs.remove(&p);
            }

            if let Some(ref kp) = kpg_path {
                let mut read_ok = false;
                if kpg_file.is_none() {
                    kpg_file = fs::File::open(kp).ok();
                }
                if let Some(ref mut f) = kpg_file {
                    let mut buf = [0u8; KPG_FILE_SIZE];
                    if f.seek(SeekFrom::Start(0)).is_ok() {
                        if let Ok(n) = f.read(&mut buf) {
                            actions.extend(kpg.ingest(&buf[..n], now));
                            read_ok = true;
                        }
                    }
                }
                if !read_ok {
                    kpg_file = None;
                    kpg.record_read_miss();
                }
            }

            let count = evdevs.len() + jsdevs.len() + usize::from(kpg.connected);
            if count != last_count {
                if count > last_count {
                    let name = if kpg.connected && evdevs.is_empty() && jsdevs.is_empty() {
                        "Virtual Xbox Controller".to_owned()
                    } else if !last_name.is_empty() {
                        last_name.clone()
                    } else if let Some(d) = evdevs.values().next() {
                        d.name.clone()
                    } else if let Some(d) = jsdevs.values().next() {
                        d.name.clone()
                    } else {
                        "Game Controller".to_owned()
                    };
                    emit(ControllerEvent::Connected { name, count });
                } else {
                    emit(ControllerEvent::Disconnected { count });
                }
                last_count = count;
            }
            for act in actions {
                emit(ControllerEvent::Action(act));
            }

            #[cfg(target_os = "linux")]
            {
                if (!evdevs.is_empty() || !jsdevs.is_empty()) && kpg_path.is_none() {
                    let any_active = evdevs.values().any(|d| d.repeater.is_active())
                        || jsdevs.values().any(|d| d.repeater.is_active());
                    let timeout_ms = if any_active { 16 } else { 250 };
                    let mut fds: Vec<libc::pollfd> = evdevs
                        .values()
                        .map(|d| libc::pollfd {
                            fd: d.file.as_raw_fd(),
                            events: libc::POLLIN,
                            revents: 0,
                        })
                        .chain(jsdevs.values().map(|d| libc::pollfd {
                            fd: d.file.as_raw_fd(),
                            events: libc::POLLIN,
                            revents: 0,
                        }))
                        .collect();
                    // SAFETY: fds points to a valid slice of pollfd structs for the duration of the call.
                    unsafe {
                        let _ = libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms);
                    }
                } else {
                    let sleep_ms = if kpg_path.is_some() { 16 } else { 200 };
                    thread::sleep(Duration::from_millis(sleep_ms));
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                let sleep_ms = if count > 0 || kpg_path.is_some() {
                    16
                } else {
                    200
                };
                thread::sleep(Duration::from_millis(sleep_ms));
            }
        }
    });

    ControllerHandle {
        stop,
        worker: Some(worker),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_input_abi_struct_sizes() {
        #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
        assert_eq!(std::mem::size_of::<InputEvent>(), 24);
        assert_eq!(std::mem::size_of::<InputAbsInfo>(), 24);
        assert_eq!(std::mem::size_of::<JsEvent>(), 8);
    }

    #[test]
    fn maps_evdev_and_jsdev_buttons() {
        assert_eq!(map_evdev_button(BTN_SOUTH), Some(ControllerAction::Confirm));
        assert_eq!(map_evdev_button(BTN_EAST), Some(ControllerAction::Back));
        assert_eq!(map_evdev_button(BTN_X), Some(ControllerAction::Secondary));
        assert_eq!(map_evdev_button(BTN_Y), Some(ControllerAction::Search));
        assert_eq!(map_evdev_button(BTN_TL), Some(ControllerAction::PrevTab));
        assert_eq!(map_evdev_button(BTN_TR), Some(ControllerAction::NextTab));
        assert_eq!(map_evdev_button(BTN_MODE), Some(ControllerAction::Guide));
        assert_eq!(map_evdev_button(BTN_START), Some(ControllerAction::Menu));
        assert_eq!(map_evdev_button(BTN_SELECT), Some(ControllerAction::View));
        assert_eq!(map_evdev_button(BTN_DPAD_UP), Some(ControllerAction::Up));
        assert_eq!(
            map_evdev_button(BTN_DPAD_DOWN),
            Some(ControllerAction::Down)
        );
        assert_eq!(
            map_evdev_button(BTN_DPAD_LEFT),
            Some(ControllerAction::Left)
        );
        assert_eq!(
            map_evdev_button(BTN_DPAD_RIGHT),
            Some(ControllerAction::Right)
        );
        assert_eq!(map_evdev_button(0x001e), None);

        assert_eq!(map_jsdev_button(0), Some(ControllerAction::Confirm));
        assert_eq!(map_jsdev_button(1), Some(ControllerAction::Back));
        assert_eq!(map_jsdev_button(2), Some(ControllerAction::Secondary));
        assert_eq!(map_jsdev_button(3), Some(ControllerAction::Search));
        assert_eq!(map_jsdev_button(8), Some(ControllerAction::Guide));
    }

    #[test]
    fn normalizes_axes_and_applies_deadzone_hysteresis_and_repeat() {
        assert!((normalize_axis(128, 0, 255)).abs() < 0.02);
        assert!((normalize_axis(255, 0, 255) - 1.0).abs() < 1e-4);
        assert!((normalize_axis(-32768, -32768, 32767) + 1.0).abs() < 1e-4);
        assert!((normalize_trigger(128, 0, 255) - 0.5).abs() < 0.02);

        let mut rep = DirectionalRepeater::default();
        let t0 = Instant::now();
        rep.update_stick_x(0.30);
        assert!(rep.poll(t0).is_empty());

        rep.update_stick_x(0.80);
        assert_eq!(rep.poll(t0), vec![ControllerAction::Right]);
        // Hysteresis keeps Right held at 0.35 without re-emitting.
        rep.update_stick_x(0.35);
        assert!(rep.poll(t0 + Duration::from_millis(100)).is_empty());
        // Repeat fires after initial delay.
        assert_eq!(
            rep.poll(t0 + Duration::from_millis(450)),
            vec![ControllerAction::Right]
        );
        // Release resets cleanly.
        rep.update_stick_x(0.10);
        assert!(rep.poll(t0 + Duration::from_millis(500)).is_empty());

        // Trigger hysteresis.
        assert_eq!(
            rep.update_trigger(true, 0.80),
            Some(ControllerAction::PageUp)
        );
        assert_eq!(rep.update_trigger(true, 0.50), None);
        assert_eq!(rep.update_trigger(true, 0.10), None);
        assert_eq!(
            rep.update_trigger(true, 0.90),
            Some(ControllerAction::PageUp)
        );
    }

    #[test]
    fn decodes_kpg1_virtual_gamepad_edges() {
        let mut buf = [0u8; KPG_FILE_SIZE];
        buf[0..4].copy_from_slice(&KPG_MAGIC.to_le_bytes());
        buf[4..8].copy_from_slice(&KPG_VERSION.to_le_bytes());
        buf[12..16].copy_from_slice(&1u32.to_le_bytes());
        let mut kpg = KpgVirtualState::default();
        let t0 = Instant::now();

        // Press A + Guide.
        let btns = XINPUT_A | XINPUT_GUIDE;
        buf[16..18].copy_from_slice(&btns.to_le_bytes());
        assert_eq!(
            kpg.ingest(&buf, t0),
            vec![ControllerAction::Confirm, ControllerAction::Guide]
        );
        assert!(kpg.connected);
        // Holding face buttons must not re-emit.
        assert!(kpg.ingest(&buf, t0 + Duration::from_millis(50)).is_empty());

        // Release and press again with positive Y stick (up).
        buf[16..18].copy_from_slice(&0u16.to_le_bytes());
        buf[22..24].copy_from_slice(&28000i16.to_le_bytes());
        assert_eq!(
            kpg.ingest(&buf, t0 + Duration::from_millis(100)),
            vec![ControllerAction::Up]
        );

        // Tolerate up to 2 transient short reads without disconnecting or re-triggering held buttons.
        buf[16..18].copy_from_slice(&XINPUT_A.to_le_bytes());
        assert_eq!(
            kpg.ingest(&buf, t0 + Duration::from_millis(120)),
            vec![ControllerAction::Confirm]
        );
        assert!(kpg
            .ingest(&[0u8; 4], t0 + Duration::from_millis(130))
            .is_empty());
        assert!(kpg.connected);
        assert!(kpg
            .ingest(&[0u8; 4], t0 + Duration::from_millis(140))
            .is_empty());
        assert!(kpg.connected);
        assert!(kpg.ingest(&buf, t0 + Duration::from_millis(150)).is_empty());
        // Three consecutive misses disconnect and reset button state.
        assert!(kpg
            .ingest(&[0u8; 4], t0 + Duration::from_millis(160))
            .is_empty());
        assert!(kpg
            .ingest(&[0u8; 4], t0 + Duration::from_millis(170))
            .is_empty());
        assert!(kpg
            .ingest(&[0u8; 4], t0 + Duration::from_millis(180))
            .is_empty());
        assert!(!kpg.connected);
    }
}
