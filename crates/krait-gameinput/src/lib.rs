// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

pub mod com;
pub mod evdev;
pub mod types;

pub use com::*;
pub use evdev::{EvdevAbsRange, EvdevGamepadMapper, EvdevGamepadSample, RawInputEvent};
pub use types::*;

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_SUCCESS};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_void, CString};
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

pub(crate) struct CallbackState {
    pub(crate) stopped: AtomicBool,
    pub(crate) in_flight: Mutex<Vec<std::thread::ThreadId>>,
    pub(crate) cv: Condvar,
}

impl CallbackState {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            stopped: AtomicBool::new(false),
            in_flight: Mutex::new(Vec::new()),
            cv: Condvar::new(),
        })
    }

    pub(crate) fn enter(&self) -> Option<CallbackGuard<'_>> {
        if self.stopped.load(Ordering::Acquire) {
            return None;
        }
        let mut g = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopped.load(Ordering::Acquire) {
            return None;
        }
        let tid = std::thread::current().id();
        g.push(tid);
        Some(CallbackGuard { state: self, tid })
    }

    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    pub(crate) fn wait_idle(&self, timeout_us: u64) -> bool {
        let self_tid = std::thread::current().id();
        let mut g = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_empty() {
            return true;
        }
        if g.contains(&self_tid) || timeout_us == 0 {
            return false;
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_micros(timeout_us);
        while !g.is_empty() {
            let now = std::time::Instant::now();
            if now >= deadline {
                return false;
            }
            let (ng, _) = self.cv.wait_timeout(g, deadline - now).unwrap();
            g = ng;
        }
        true
    }
}

pub(crate) struct CallbackGuard<'a> {
    state: &'a CallbackState,
    tid: std::thread::ThreadId,
}

impl Drop for CallbackGuard<'_> {
    fn drop(&mut self) {
        let mut g = self
            .state
            .in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = g.iter().rposition(|&t| t == self.tid) {
            g.swap_remove(pos);
        }
        if g.is_empty() {
            self.state.cv.notify_all();
        }
    }
}

pub type KraitGameInputHandle = *mut c_void;
pub type KraitGameInputDispatcherHandle = *mut c_void;

pub const KRAIT_GAMEINPUT_KIND_UNKNOWN: u32 = 0;
pub const KRAIT_GAMEINPUT_KIND_GAMEPAD: u32 = 1 << 0;
pub const KRAIT_GAMEINPUT_KIND_KEYBOARD: u32 = 1 << 1;
pub const KRAIT_GAMEINPUT_KIND_MOUSE: u32 = 1 << 2;

pub const KRAIT_BTN_NONE: u32 = 0;
pub const KRAIT_BTN_MENU: u32 = 1 << 0;
pub const KRAIT_BTN_VIEW: u32 = 1 << 1;
pub const KRAIT_BTN_A: u32 = 1 << 2;
pub const KRAIT_BTN_B: u32 = 1 << 3;
pub const KRAIT_BTN_X: u32 = 1 << 4;
pub const KRAIT_BTN_Y: u32 = 1 << 5;
pub const KRAIT_BTN_DPAD_UP: u32 = 1 << 6;
pub const KRAIT_BTN_DPAD_DOWN: u32 = 1 << 7;
pub const KRAIT_BTN_DPAD_LEFT: u32 = 1 << 8;
pub const KRAIT_BTN_DPAD_RIGHT: u32 = 1 << 9;
pub const KRAIT_BTN_LEFT_SHOULDER: u32 = 1 << 10;
pub const KRAIT_BTN_RIGHT_SHOULDER: u32 = 1 << 11;
pub const KRAIT_BTN_LEFT_THUMB: u32 = 1 << 12;
pub const KRAIT_BTN_RIGHT_THUMB: u32 = 1 << 13;
pub const KRAIT_BTN_SHARE: u32 = 1 << 14;

pub const READING_HISTORY_CAPACITY: usize = 256;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitGameInputDeviceInfo {
    pub device_id: u32,
    pub supported_kinds: u32,
    pub vendor_id: u16,
    pub product_id: u16,
    pub connected: u32,
    pub display_name: [c_char; 64],
}

impl Default for KraitGameInputDeviceInfo {
    fn default() -> Self {
        Self {
            device_id: 0,
            supported_kinds: 0,
            vendor_id: 0,
            product_id: 0,
            connected: 0,
            display_name: [0; 64],
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KraitGamepadState {
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_thumbstick_x: f32,
    pub left_thumbstick_y: f32,
    pub right_thumbstick_x: f32,
    pub right_thumbstick_y: f32,
    pub timestamp_ns: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KraitRumbleParams {
    pub low_frequency: f32,
    pub high_frequency: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KraitMouseState {
    pub buttons: u32,
    pub position_x: i64,
    pub position_y: i64,
    pub wheel_x: i64,
    pub wheel_y: i64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitKeyboardState {
    pub keys: [u8; 256],
}

impl Default for KraitKeyboardState {
    fn default() -> Self {
        Self { keys: [0u8; 256] }
    }
}

pub type KraitDeviceStatusCallback =
    extern "win64" fn(callback_token: u64, context: *mut c_void, device_id: u32, connected: u32);

pub type KraitReadingCallback = extern "win64" fn(
    callback_token: u64,
    context: *mut c_void,
    device_id: u32,
    kind: u32,
    timestamp_ns: u64,
);

#[derive(Clone, Copy)]
pub(crate) struct CallbackEntry {
    pub(crate) token: u64,
    pub(crate) context: *mut c_void,
    pub(crate) cb: KraitDeviceStatusCallback,
}
unsafe impl Send for CallbackEntry {}

#[derive(Clone, Copy)]
pub(crate) struct ReadingCallbackEntry {
    pub(crate) token: u64,
    pub(crate) device_id: u32,
    pub(crate) kind_mask: u32,
    pub(crate) context: *mut c_void,
    pub(crate) cb: KraitReadingCallback,
}
unsafe impl Send for ReadingCallbackEntry {}

#[derive(Clone)]
pub(crate) struct ComReadingCallbackEntry {
    pub(crate) token: u64,
    pub(crate) device_filter: Option<u32>,
    pub(crate) kind_mask: u32,
    pub(crate) context: *mut c_void,
    pub(crate) cb: GameInputReadingCallback,
    pub(crate) state: Arc<CallbackState>,
}
unsafe impl Send for ComReadingCallbackEntry {}

#[derive(Clone)]
pub(crate) struct ComDeviceCallbackEntry {
    pub(crate) token: u64,
    pub(crate) device_filter: Option<u32>,
    pub(crate) kind_mask: u32,
    pub(crate) status_filter: u32,
    pub(crate) context: *mut c_void,
    pub(crate) cb: GameInputDeviceCallback,
    pub(crate) state: Arc<CallbackState>,
}
unsafe impl Send for ComDeviceCallbackEntry {}

#[derive(Clone)]
pub(crate) struct ComSystemButtonCallbackEntry {
    pub(crate) token: u64,
    pub(crate) device_filter: Option<u32>,
    pub(crate) button_filter: u32,
    pub(crate) context: *mut c_void,
    pub(crate) cb: GameInputSystemButtonCallback,
    pub(crate) state: Arc<CallbackState>,
}
unsafe impl Send for ComSystemButtonCallbackEntry {}

#[derive(Clone)]
pub(crate) struct ComKeyboardLayoutCallbackEntry {
    pub(crate) token: u64,
    pub(crate) device_filter: Option<u32>,
    pub(crate) context: *mut c_void,
    pub(crate) cb: GameInputKeyboardLayoutCallback,
    pub(crate) state: Arc<CallbackState>,
}
unsafe impl Send for ComKeyboardLayoutCallbackEntry {}

#[derive(Clone)]
pub(crate) struct RawReportSnapshot {
    pub(crate) id: u32,
    pub(crate) kind: u32,
    pub(crate) data: Vec<u8>,
}

#[derive(Clone)]
pub(crate) struct ReadingSnapshot {
    pub(crate) sequence: u64,
    pub(crate) timestamp_us: u64,
    pub(crate) device_id: u32,
    pub(crate) kind: u32,
    pub(crate) gamepad: Option<GameInputGamepadState>,
    pub(crate) keys: Vec<GameInputKeyState>,
    pub(crate) mouse: Option<GameInputMouseState>,
    pub(crate) touches: Vec<GameInputTouchState>,
    pub(crate) motion: Option<GameInputMotionState>,
    pub(crate) sensors: Option<GameInputSensorsState>,
    pub(crate) arcade_stick: Option<GameInputArcadeStickState>,
    pub(crate) flight_stick: Option<GameInputFlightStickState>,
    pub(crate) racing_wheel: Option<GameInputRacingWheelState>,
    pub(crate) ui_navigation: Option<GameInputUiNavigationState>,
    pub(crate) controller_axes: Vec<f32>,
    pub(crate) controller_buttons: Vec<u8>,
    pub(crate) controller_switches: Vec<i32>,
    pub(crate) raw_report: Option<RawReportSnapshot>,
    pub(crate) system_buttons: u32,
}

pub(crate) enum QueuedEvent {
    LegacyReading {
        entry: ReadingCallbackEntry,
        device_id: u32,
        kind: u32,
        timestamp_ns: u64,
    },
    ComReading {
        entry: ComReadingCallbackEntry,
        snapshot: Arc<ReadingSnapshot>,
        has_overrun: bool,
    },
    ComDevice {
        entry: ComDeviceCallbackEntry,
        device_id: u32,
        timestamp_us: u64,
        current_status: u32,
        previous_status: u32,
    },
    ComSystemButton {
        entry: ComSystemButtonCallbackEntry,
        device_id: u32,
        timestamp_us: u64,
        current_buttons: u32,
        previous_buttons: u32,
    },
    ComKeyboardLayout {
        entry: ComKeyboardLayoutCallbackEntry,
        device_id: u32,
        timestamp_us: u64,
        current_layout: u32,
        previous_layout: u32,
    },
}

pub(crate) struct OwnedEventFd {
    pub(crate) fd: i32,
}

impl Drop for OwnedEventFd {
    fn drop(&mut self) {
        if self.fd >= 0 {
            unsafe {
                libc::close(self.fd);
            }
            self.fd = -1;
        }
    }
}

struct DispatcherState {
    queue: VecDeque<QueuedEvent>,
    wait_fds: Vec<Arc<OwnedEventFd>>,
}

impl DispatcherState {
    fn drain_wait_fds_locked(&mut self) {
        if !self.queue.is_empty() {
            return;
        }
        let mut buf = 0u64;
        for efd in &self.wait_fds {
            unsafe {
                let _ = libc::read(
                    efd.fd,
                    (&mut buf as *mut u64).cast::<c_void>(),
                    std::mem::size_of::<u64>(),
                );
            }
        }
    }
}

pub(crate) struct DispatcherInner {
    state: Mutex<DispatcherState>,
}

impl DispatcherInner {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(DispatcherState {
                queue: VecDeque::new(),
                wait_fds: Vec::new(),
            }),
        }
    }

    pub(crate) fn push_event(&self, ev: QueuedEvent) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.queue.push_back(ev);
        let val: u64 = 1;
        for efd in &st.wait_fds {
            unsafe {
                let _ = libc::write(
                    efd.fd,
                    (&val as *const u64).cast::<c_void>(),
                    std::mem::size_of::<u64>(),
                );
            }
        }
    }

    pub(crate) fn register_wait_fd(&self, efd: Arc<OwnedEventFd>) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !st.queue.is_empty() {
            let val: u64 = 1;
            unsafe {
                let _ = libc::write(
                    efd.fd,
                    (&val as *const u64).cast::<c_void>(),
                    std::mem::size_of::<u64>(),
                );
            }
        }
        st.wait_fds.push(efd);
    }

    pub(crate) fn unregister_wait_fd(&self, efd: &Arc<OwnedEventFd>) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.wait_fds.retain(|f| !Arc::ptr_eq(f, efd));
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .queue
            .is_empty()
    }

    pub(crate) fn pop_next(&self) -> Option<QueuedEvent> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let ev = st.queue.pop_front();
        if ev.is_none() {
            st.drain_wait_fds_locked();
        }
        ev
    }

    pub(crate) fn purge_token(&self, token: u64) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.queue.retain(|ev| match ev {
            QueuedEvent::LegacyReading { entry, .. } => entry.token != token,
            QueuedEvent::ComReading { entry, .. } => entry.token != token,
            QueuedEvent::ComDevice { entry, .. } => entry.token != token,
            QueuedEvent::ComSystemButton { entry, .. } => entry.token != token,
            QueuedEvent::ComKeyboardLayout { entry, .. } => entry.token != token,
        });
        st.drain_wait_fds_locked();
    }
}

pub(crate) struct DeviceRecord {
    pub(crate) info_version: u64,
    pub(crate) connected: bool,
    pub(crate) is_aggregate: bool,
    pub(crate) aggregate_kind: u32,
    pub(crate) info: KraitGameInputDeviceInfo,
    pub(crate) app_local_id: AppLocalDeviceId,
    pub(crate) status: u32,
    pub(crate) family: i32,
    pub(crate) capabilities: u32,
    pub(crate) com_supported_input: u32,
    pub(crate) supported_rumble_motors: u32,
    pub(crate) supported_system_buttons: u32,
    pub(crate) battery: GameInputBatteryState,
    pub(crate) state: KraitGamepadState,
    pub(crate) kb_state: KraitKeyboardState,
    pub(crate) mouse_state: KraitMouseState,
    pub(crate) rumble: KraitRumbleParams,
    pub(crate) motor_gains: [f32; GAMEINPUT_FEEDBACK_MOTOR_COUNT],
    pub(crate) motor_powered: [bool; GAMEINPUT_FEEDBACK_MOTOR_COUNT],
    pub(crate) haptic: [GameInputHapticFeedbackParams; GAMEINPUT_FEEDBACK_MOTOR_COUNT],
    pub(crate) input_sync_enabled: bool,
    pub(crate) sync_hint_count: u64,
    pub(crate) feature_reports: HashMap<u32, Vec<u8>>,
    pub(crate) last_output_reports: HashMap<u32, Vec<u8>>,
    pub(crate) keyboard_layout_id: u32,
    pub(crate) system_buttons: u32,
    pub(crate) history: VecDeque<Arc<ReadingSnapshot>>,
    pub(crate) evicted_before_seq: u64,
}

pub(crate) struct InputGlobalState {
    pub(crate) next_device_id: u32,
    pub(crate) next_token: u64,
    pub(crate) next_sequence: u64,
    pub(crate) deadzone: f32,
    pub(crate) focus_policy: u32,
    pub(crate) oem_devices: Vec<(u16, u16, u8, u8)>,
    pub(crate) devices: HashMap<u32, DeviceRecord>,
    pub(crate) live_device_objects: HashMap<usize, u32>,
    pub(crate) callbacks: Vec<CallbackEntry>,
    pub(crate) reading_callbacks: Vec<ReadingCallbackEntry>,
    pub(crate) com_reading_callbacks: Vec<ComReadingCallbackEntry>,
    pub(crate) com_device_callbacks: Vec<ComDeviceCallbackEntry>,
    pub(crate) com_system_button_callbacks: Vec<ComSystemButtonCallbackEntry>,
    pub(crate) com_keyboard_layout_callbacks: Vec<ComKeyboardLayoutCallbackEntry>,
    pub(crate) dispatchers: Vec<Arc<DispatcherInner>>,
}

pub(crate) fn input_state() -> &'static Mutex<InputGlobalState> {
    static STATE: OnceLock<Mutex<InputGlobalState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(InputGlobalState {
            next_device_id: 1,
            next_token: 1,
            next_sequence: 1,
            deadzone: 0.08,
            focus_policy: GAMEINPUT_DEFAULT_FOCUS_POLICY,
            oem_devices: Vec::new(),
            devices: HashMap::new(),
            live_device_objects: HashMap::new(),
            callbacks: Vec::new(),
            reading_callbacks: Vec::new(),
            com_reading_callbacks: Vec::new(),
            com_device_callbacks: Vec::new(),
            com_system_button_callbacks: Vec::new(),
            com_keyboard_layout_callbacks: Vec::new(),
            dispatchers: Vec::new(),
        })
    })
}

pub(crate) fn monotonic_now_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut ts);
    }
    (ts.tv_sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(ts.tv_nsec as u64)
}

pub(crate) fn monotonic_now_us() -> u64 {
    monotonic_now_ns() / 1000
}

pub(crate) fn clamp_unit(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn apply_radial_deadzone(x: &mut f32, y: &mut f32, deadzone: f32) {
    let mag = (*x * *x + *y * *y).sqrt();
    if mag <= deadzone {
        *x = 0.0;
        *y = 0.0;
        return;
    }
    let clamped = mag.min(1.0);
    let scaled = (clamped - deadzone) / (1.0 - deadzone);
    let scale = scaled / mag;
    *x *= scale;
    *y *= scale;
}

pub(crate) fn copy_c_string(dst: &mut [c_char], src: &str) {
    let bytes = src.as_bytes();
    let n = bytes.len().min(dst.len().saturating_sub(1));
    for (slot, &b) in dst[..n].iter_mut().zip(&bytes[..n]) {
        *slot = b as c_char;
    }
    if n < dst.len() {
        dst[n] = 0;
    }
}

pub(crate) fn c_char_slice_to_string(src: &[c_char]) -> String {
    let bytes: Vec<u8> = src
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

pub(crate) fn make_app_local_id(device_id: u32) -> AppLocalDeviceId {
    let mut id = AppLocalDeviceId::default();
    let tag = b"KRAIT-GI";
    id.value[..tag.len()].copy_from_slice(tag);
    id.value[8..12].copy_from_slice(&device_id.to_le_bytes());
    id
}

pub(crate) fn legacy_kind_from_com_kind(kind: u32) -> u32 {
    let mut out = 0u32;
    if (kind & GAMEINPUT_KIND_GAMEPAD) != 0 {
        out |= KRAIT_GAMEINPUT_KIND_GAMEPAD;
    }
    if (kind & GAMEINPUT_KIND_KEYBOARD) != 0 {
        out |= KRAIT_GAMEINPUT_KIND_KEYBOARD;
    }
    if (kind & GAMEINPUT_KIND_MOUSE) != 0 {
        out |= KRAIT_GAMEINPUT_KIND_MOUSE;
    }
    out
}

pub(crate) fn notify_device_callbacks(device_id: u32, connected: u32) {
    let previous_status = if connected != 0 {
        GAMEINPUT_DEVICE_NO_STATUS
    } else {
        GAMEINPUT_DEVICE_CONNECTED
            | GAMEINPUT_DEVICE_INPUT_ENABLED
            | GAMEINPUT_DEVICE_OUTPUT_ENABLED
    };
    let current_status = if connected != 0 {
        GAMEINPUT_DEVICE_CONNECTED
            | GAMEINPUT_DEVICE_INPUT_ENABLED
            | GAMEINPUT_DEVICE_OUTPUT_ENABLED
    } else {
        GAMEINPUT_DEVICE_NO_STATUS
    };
    notify_device_status_change(device_id, current_status, previous_status);
}

pub(crate) fn notify_device_status_change(
    device_id: u32,
    current_status: u32,
    previous_status: u32,
) {
    let timestamp_us = monotonic_now_us();
    let connected = u32::from((current_status & GAMEINPUT_DEVICE_CONNECTED) != 0);
    let (legacy_cbs, com_cbs, com_supported_input, dispatchers) = {
        let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        let supported = st
            .devices
            .get(&device_id)
            .map_or(GAMEINPUT_KIND_ANY, |r| r.com_supported_input);
        let legacy = st.callbacks.clone();
        let com: Vec<ComDeviceCallbackEntry> = st
            .com_device_callbacks
            .iter()
            .filter(|e| {
                !e.state.stopped.load(Ordering::Acquire)
                    && e.device_filter.is_none_or(|f| f == device_id)
                    && (e.kind_mask & supported) != 0
                    && ((e.status_filter == GAMEINPUT_DEVICE_ANY_STATUS)
                        || ((current_status ^ previous_status) & e.status_filter) != 0)
            })
            .cloned()
            .collect();
        (legacy, com, supported, st.dispatchers.clone())
    };
    let _ = com_supported_input;

    for entry in legacy_cbs {
        (entry.cb)(entry.token, entry.context, device_id, connected);
    }

    if !com_cbs.is_empty() {
        if let Some(disp) = dispatchers.into_iter().next() {
            for entry in com_cbs {
                disp.push_event(QueuedEvent::ComDevice {
                    entry,
                    device_id,
                    timestamp_us,
                    current_status,
                    previous_status,
                });
            }
        } else {
            for entry in com_cbs {
                com::invoke_com_device_callback(
                    entry,
                    device_id,
                    timestamp_us,
                    current_status,
                    previous_status,
                );
            }
        }
    }
}

fn push_reading_snapshot(
    rec: &mut DeviceRecord,
    mut snap: ReadingSnapshot,
    seq: u64,
) -> Arc<ReadingSnapshot> {
    snap.sequence = seq;
    snap.device_id = rec.info.device_id;
    if snap.timestamp_us == 0 {
        snap.timestamp_us = monotonic_now_us();
    }
    if rec.history.len() >= READING_HISTORY_CAPACITY {
        if let Some(evicted) = rec.history.pop_front() {
            rec.evicted_before_seq = rec.evicted_before_seq.max(evicted.sequence);
        }
    }
    let snap = Arc::new(snap);
    rec.history.push_back(Arc::clone(&snap));
    snap
}

fn dispatch_reading_notifications(snap: Arc<ReadingSnapshot>, legacy_kind: u32, timestamp_ns: u64) {
    let (legacy_matched, com_matched, dispatchers) = {
        let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        let legacy: Vec<ReadingCallbackEntry> = if legacy_kind != 0 {
            st.reading_callbacks
                .iter()
                .copied()
                .filter(|e| {
                    (e.device_id == 0 || e.device_id == snap.device_id)
                        && (e.kind_mask & legacy_kind) != 0
                })
                .collect()
        } else {
            Vec::new()
        };
        let com: Vec<ComReadingCallbackEntry> = st
            .com_reading_callbacks
            .iter()
            .filter(|e| {
                !e.state.stopped.load(Ordering::Acquire)
                    && e.device_filter.is_none_or(|f| f == snap.device_id)
                    && (e.kind_mask & snap.kind) != 0
            })
            .cloned()
            .collect();
        (legacy, com, st.dispatchers.clone())
    };

    if legacy_matched.is_empty() && com_matched.is_empty() {
        return;
    }

    if let Some(disp) = dispatchers.into_iter().next() {
        for &entry in &legacy_matched {
            disp.push_event(QueuedEvent::LegacyReading {
                entry,
                device_id: snap.device_id,
                kind: legacy_kind,
                timestamp_ns,
            });
        }
        for entry in com_matched {
            disp.push_event(QueuedEvent::ComReading {
                entry,
                snapshot: Arc::clone(&snap),
                has_overrun: false,
            });
        }
        return;
    }

    for entry in legacy_matched {
        (entry.cb)(
            entry.token,
            entry.context,
            snap.device_id,
            legacy_kind,
            timestamp_ns,
        );
    }
    for entry in com_matched {
        com::invoke_com_reading_callback(entry, Arc::clone(&snap), false);
    }
}

fn notify_system_buttons(device_id: u32, current_buttons: u32, previous_buttons: u32) {
    let timestamp_us = monotonic_now_us();
    let changed = current_buttons ^ previous_buttons;
    let (matched, dispatchers) = {
        let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        let matched: Vec<ComSystemButtonCallbackEntry> = st
            .com_system_button_callbacks
            .iter()
            .filter(|e| {
                !e.state.stopped.load(Ordering::Acquire)
                    && e.device_filter.is_none_or(|f| f == device_id)
                    && e.button_filter != 0
                    && (changed & e.button_filter) != 0
            })
            .cloned()
            .collect();
        (matched, st.dispatchers.clone())
    };
    if matched.is_empty() {
        return;
    }
    if let Some(disp) = dispatchers.into_iter().next() {
        for entry in matched {
            disp.push_event(QueuedEvent::ComSystemButton {
                entry,
                device_id,
                timestamp_us,
                current_buttons,
                previous_buttons,
            });
        }
        return;
    }
    for entry in matched {
        com::invoke_com_system_button_callback(
            entry,
            device_id,
            timestamp_us,
            current_buttons,
            previous_buttons,
        );
    }
}

fn notify_keyboard_layout(device_id: u32, current_layout: u32, previous_layout: u32) {
    let timestamp_us = monotonic_now_us();
    let (matched, dispatchers) = {
        let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        let matched: Vec<ComKeyboardLayoutCallbackEntry> = st
            .com_keyboard_layout_callbacks
            .iter()
            .filter(|e| {
                !e.state.stopped.load(Ordering::Acquire)
                    && e.device_filter.is_none_or(|f| f == device_id)
            })
            .cloned()
            .collect();
        (matched, st.dispatchers.clone())
    };
    if matched.is_empty() {
        return;
    }
    if let Some(disp) = dispatchers.into_iter().next() {
        for entry in matched {
            disp.push_event(QueuedEvent::ComKeyboardLayout {
                entry,
                device_id,
                timestamp_us,
                current_layout,
                previous_layout,
            });
        }
        return;
    }
    for entry in matched {
        com::invoke_com_keyboard_layout_callback(
            entry,
            device_id,
            timestamp_us,
            current_layout,
            previous_layout,
        );
    }
}

fn empty_snapshot(kind: u32, timestamp_us: u64) -> ReadingSnapshot {
    ReadingSnapshot {
        sequence: 0,
        timestamp_us,
        device_id: 0,
        kind,
        gamepad: None,
        keys: Vec::new(),
        mouse: None,
        touches: Vec::new(),
        motion: None,
        sensors: None,
        arcade_stick: None,
        flight_stick: None,
        racing_wheel: None,
        ui_navigation: None,
        controller_axes: Vec::new(),
        controller_buttons: Vec::new(),
        controller_switches: Vec::new(),
        raw_report: None,
        system_buttons: GAMEINPUT_SYSTEM_BUTTON_NONE,
    }
}

pub struct VirtualGamepad;

impl VirtualGamepad {
    pub fn attach() -> u32 {
        let id = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            let id = st.next_device_id;
            st.next_device_id += 1;
            let mut info = KraitGameInputDeviceInfo {
                device_id: id,
                supported_kinds: KRAIT_GAMEINPUT_KIND_GAMEPAD
                    | KRAIT_GAMEINPUT_KIND_KEYBOARD
                    | KRAIT_GAMEINPUT_KIND_MOUSE,
                vendor_id: 0x045E,
                product_id: 0x0B12,
                connected: 1,
                ..Default::default()
            };
            copy_c_string(&mut info.display_name, "Krait Virtual Xbox Controller");
            let status = GAMEINPUT_DEVICE_CONNECTED
                | GAMEINPUT_DEVICE_INPUT_ENABLED
                | GAMEINPUT_DEVICE_OUTPUT_ENABLED
                | GAMEINPUT_DEVICE_RAW_IO_ENABLED;
            st.devices.insert(
                id,
                DeviceRecord {
                    info_version: 1,
                    connected: true,
                    is_aggregate: false,
                    aggregate_kind: GAMEINPUT_KIND_UNKNOWN,
                    info,
                    app_local_id: make_app_local_id(id),
                    status,
                    family: GAMEINPUT_FAMILY_XBOX_ONE,
                    capabilities: GAMEINPUT_DEVICE_CAPABILITY_POWER_OFF
                        | GAMEINPUT_DEVICE_CAPABILITY_SYNCHRONIZATION,
                    com_supported_input: GAMEINPUT_KIND_ANY,
                    supported_rumble_motors: GAMEINPUT_RUMBLE_LOW_FREQUENCY
                        | GAMEINPUT_RUMBLE_HIGH_FREQUENCY
                        | GAMEINPUT_RUMBLE_LEFT_TRIGGER
                        | GAMEINPUT_RUMBLE_RIGHT_TRIGGER,
                    supported_system_buttons: GAMEINPUT_SYSTEM_BUTTON_GUIDE
                        | GAMEINPUT_SYSTEM_BUTTON_SHARE,
                    battery: GameInputBatteryState {
                        charge_rate: 0.0,
                        max_charge_rate: 0.0,
                        remaining_capacity: 1.0,
                        full_charge_capacity: 1.0,
                        status: GAMEINPUT_BATTERY_IDLE,
                    },
                    state: KraitGamepadState::default(),
                    kb_state: KraitKeyboardState::default(),
                    mouse_state: KraitMouseState::default(),
                    rumble: KraitRumbleParams::default(),
                    motor_gains: [1.0; GAMEINPUT_FEEDBACK_MOTOR_COUNT],
                    motor_powered: [true; GAMEINPUT_FEEDBACK_MOTOR_COUNT],
                    haptic: [GameInputHapticFeedbackParams::default();
                        GAMEINPUT_FEEDBACK_MOTOR_COUNT],
                    input_sync_enabled: false,
                    sync_hint_count: 0,
                    feature_reports: HashMap::new(),
                    last_output_reports: HashMap::new(),
                    keyboard_layout_id: 0x0409,
                    system_buttons: GAMEINPUT_SYSTEM_BUTTON_NONE,
                    history: VecDeque::with_capacity(READING_HISTORY_CAPACITY),
                    evicted_before_seq: 0,
                },
            );
            id
        };
        notify_device_callbacks(id, 1);
        id
    }

    pub fn detach(device_id: u32) {
        let existed = input_state()
            .lock()
            .unwrap()
            .devices
            .remove(&device_id)
            .is_some();
        if existed {
            notify_device_callbacks(device_id, 0);
        }
    }

    pub fn set_device_info(device_id: u32, mut info: KraitGameInputDeviceInfo) {
        let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rec) = st.devices.get_mut(&device_id) {
            info.device_id = device_id;
            rec.info = info;
        }
    }

    pub fn inject_state(device_id: u32, mut state: KraitGamepadState) {
        let (snap, ts_ns) = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            let deadzone = st.deadzone;
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            state.left_trigger = clamp_unit(state.left_trigger);
            state.right_trigger = clamp_unit(state.right_trigger);
            apply_radial_deadzone(
                &mut state.left_thumbstick_x,
                &mut state.left_thumbstick_y,
                deadzone,
            );
            apply_radial_deadzone(
                &mut state.right_thumbstick_x,
                &mut state.right_thumbstick_y,
                deadzone,
            );
            if state.timestamp_ns == 0 {
                state.timestamp_ns = monotonic_now_ns();
            }
            let ts_ns = state.timestamp_ns;
            rec.state = state;
            let mut snap = empty_snapshot(GAMEINPUT_KIND_GAMEPAD, ts_ns / 1000);
            snap.gamepad = Some(GameInputGamepadState {
                buttons: state.buttons,
                left_trigger: state.left_trigger,
                right_trigger: state.right_trigger,
                left_thumbstick_x: state.left_thumbstick_x,
                left_thumbstick_y: state.left_thumbstick_y,
                right_thumbstick_x: state.right_thumbstick_x,
                right_thumbstick_y: state.right_thumbstick_y,
            });
            let snap = push_reading_snapshot(rec, snap, seq);
            (snap, ts_ns)
        };
        dispatch_reading_notifications(snap, KRAIT_GAMEINPUT_KIND_GAMEPAD, ts_ns);
    }

    pub fn inject_keyboard_state(device_id: u32, state: KraitKeyboardState) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            rec.kb_state = state;
            let mut snap = empty_snapshot(GAMEINPUT_KIND_KEYBOARD, ts_ns / 1000);
            for (vk, &pressed) in state.keys.iter().enumerate() {
                if pressed != 0 {
                    snap.keys.push(GameInputKeyState {
                        scan_code: vk as u32,
                        code_point: vk as u32,
                        virtual_key: vk as u8,
                        is_dead_key: 0,
                    });
                }
            }
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, KRAIT_GAMEINPUT_KIND_KEYBOARD, ts_ns);
    }

    pub fn inject_key_states(device_id: u32, keys: &[GameInputKeyState]) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            rec.kb_state = KraitKeyboardState::default();
            for k in keys {
                rec.kb_state.keys[k.virtual_key as usize] = 1;
            }
            let mut snap = empty_snapshot(GAMEINPUT_KIND_KEYBOARD, ts_ns / 1000);
            snap.keys = keys.to_vec();
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, KRAIT_GAMEINPUT_KIND_KEYBOARD, ts_ns);
    }

    pub fn inject_mouse_state(device_id: u32, state: KraitMouseState) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            rec.mouse_state = state;
            let mut snap = empty_snapshot(GAMEINPUT_KIND_MOUSE, ts_ns / 1000);
            snap.mouse = Some(GameInputMouseState {
                buttons: state.buttons,
                position_x: state.position_x,
                position_y: state.position_y,
                wheel_x: state.wheel_x,
                wheel_y: state.wheel_y,
            });
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, KRAIT_GAMEINPUT_KIND_MOUSE, ts_ns);
    }

    pub fn inject_touch_states(device_id: u32, touches: &[GameInputTouchState]) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            let mut snap = empty_snapshot(GAMEINPUT_KIND_TOUCH, ts_ns / 1000);
            snap.touches = touches.to_vec();
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, 0, ts_ns);
    }

    pub fn inject_motion_state(device_id: u32, motion: GameInputMotionState) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            let mut snap = empty_snapshot(GAMEINPUT_KIND_MOTION, ts_ns / 1000);
            snap.motion = Some(motion);
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, 0, ts_ns);
    }

    pub fn inject_sensors_state(device_id: u32, sensors: GameInputSensorsState) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            let mut snap = empty_snapshot(GAMEINPUT_KIND_SENSORS, ts_ns / 1000);
            snap.sensors = Some(sensors);
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, 0, ts_ns);
    }

    pub fn inject_arcade_stick_state(device_id: u32, state: GameInputArcadeStickState) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            let mut snap = empty_snapshot(GAMEINPUT_KIND_ARCADE_STICK, ts_ns / 1000);
            snap.arcade_stick = Some(state);
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, 0, ts_ns);
    }

    pub fn inject_flight_stick_state(device_id: u32, state: GameInputFlightStickState) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            let mut snap = empty_snapshot(GAMEINPUT_KIND_FLIGHT_STICK, ts_ns / 1000);
            snap.flight_stick = Some(state);
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, 0, ts_ns);
    }

    pub fn inject_racing_wheel_state(device_id: u32, state: GameInputRacingWheelState) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            let mut snap = empty_snapshot(GAMEINPUT_KIND_RACING_WHEEL, ts_ns / 1000);
            snap.racing_wheel = Some(state);
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, 0, ts_ns);
    }

    pub fn inject_ui_navigation_state(device_id: u32, state: GameInputUiNavigationState) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            let mut snap = empty_snapshot(GAMEINPUT_KIND_UI_NAVIGATION, ts_ns / 1000);
            snap.ui_navigation = Some(state);
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, 0, ts_ns);
    }

    pub fn inject_controller_state(device_id: u32, axes: &[f32], buttons: &[u8], switches: &[i32]) {
        let ts_ns = monotonic_now_ns();
        let mut kind = 0u32;
        if !axes.is_empty() {
            kind |= GAMEINPUT_KIND_CONTROLLER_AXIS;
        }
        if !buttons.is_empty() {
            kind |= GAMEINPUT_KIND_CONTROLLER_BUTTON;
        }
        if !switches.is_empty() {
            kind |= GAMEINPUT_KIND_CONTROLLER_SWITCH;
        }
        if kind == 0 {
            kind = GAMEINPUT_KIND_CONTROLLER;
        }
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            let mut snap = empty_snapshot(kind, ts_ns / 1000);
            snap.controller_axes = axes.to_vec();
            snap.controller_buttons = buttons.to_vec();
            snap.controller_switches = switches.to_vec();
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, 0, ts_ns);
    }

    pub fn inject_raw_report(device_id: u32, report_id: u32, report_kind: u32, data: &[u8]) {
        let ts_ns = monotonic_now_ns();
        let snap = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            if !st.devices.contains_key(&device_id) {
                return;
            }
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let rec = st.devices.get_mut(&device_id).unwrap();
            let mut snap = empty_snapshot(GAMEINPUT_KIND_RAW_DEVICE_REPORT, ts_ns / 1000);
            snap.raw_report = Some(RawReportSnapshot {
                id: report_id,
                kind: report_kind,
                data: data.to_vec(),
            });
            push_reading_snapshot(rec, snap, seq)
        };
        dispatch_reading_notifications(snap, 0, ts_ns);
    }

    pub fn inject_system_buttons(device_id: u32, buttons: u32) {
        let ts_ns = monotonic_now_ns();
        let ts_us = ts_ns / 1000;
        let (prev, snap) = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            let seq = st.next_sequence;
            st.next_sequence += 1;
            let Some(rec) = st.devices.get_mut(&device_id) else {
                return;
            };
            let prev = rec.system_buttons;
            rec.system_buttons = buttons;
            let mut s = empty_snapshot(GAMEINPUT_KIND_SYSTEM_BUTTON, ts_us);
            s.device_id = device_id;
            s.system_buttons = buttons;
            let snap = push_reading_snapshot(rec, s, seq);
            (prev, snap)
        };
        dispatch_reading_notifications(snap, 0, ts_ns);
        notify_system_buttons(device_id, buttons, prev);
    }

    pub fn inject_keyboard_layout(device_id: u32, layout_id: u32) {
        let prev = {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            let Some(rec) = st.devices.get_mut(&device_id) else {
                return;
            };
            let prev = rec.keyboard_layout_id;
            rec.keyboard_layout_id = layout_id;
            prev
        };
        notify_keyboard_layout(device_id, layout_id, prev);
    }

    pub fn set_battery_state(device_id: u32, battery: GameInputBatteryState) {
        if let Some(rec) = input_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .devices
            .get_mut(&device_id)
        {
            rec.battery = battery;
        }
    }

    pub fn last_rumble(device_id: u32) -> KraitRumbleParams {
        input_state()
            .lock()
            .unwrap()
            .devices
            .get(&device_id)
            .map_or_else(KraitRumbleParams::default, |r| r.rumble)
    }

    pub fn last_haptic(device_id: u32, motor_index: u32) -> GameInputHapticFeedbackParams {
        let idx = motor_index as usize;
        if idx >= GAMEINPUT_FEEDBACK_MOTOR_COUNT {
            return GameInputHapticFeedbackParams::default();
        }
        input_state()
            .lock()
            .unwrap()
            .devices
            .get(&device_id)
            .map_or_else(GameInputHapticFeedbackParams::default, |r| r.haptic[idx])
    }

    pub fn motor_gain(device_id: u32, motor_index: u32) -> f32 {
        let idx = motor_index as usize;
        if idx >= GAMEINPUT_FEEDBACK_MOTOR_COUNT {
            return 0.0;
        }
        input_state()
            .lock()
            .unwrap()
            .devices
            .get(&device_id)
            .map_or(0.0, |r| r.motor_gains[idx])
    }

    pub fn focus_policy() -> u32 {
        input_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .focus_policy
    }

    pub fn app_local_device_id(device_id: u32) -> Option<AppLocalDeviceId> {
        input_state()
            .lock()
            .unwrap()
            .devices
            .get(&device_id)
            .map(|r| r.app_local_id)
    }

    pub fn sync_hint_count(device_id: u32) -> u64 {
        input_state()
            .lock()
            .unwrap()
            .devices
            .get(&device_id)
            .map_or(0, |r| r.sync_hint_count)
    }

    pub fn is_input_sync_enabled(device_id: u32) -> bool {
        input_state()
            .lock()
            .unwrap()
            .devices
            .get(&device_id)
            .is_some_and(|r| r.input_sync_enabled)
    }

    pub fn last_raw_output(device_id: u32, report_id: u32) -> Option<Vec<u8>> {
        input_state()
            .lock()
            .unwrap()
            .devices
            .get(&device_id)
            .and_then(|r| r.last_output_reports.get(&report_id).cloned())
    }

    pub fn set_deadzone(radius: f32) {
        input_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .deadzone = radius.clamp(0.0, 0.9);
    }
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputCreate(out_input: *mut KraitGameInputHandle) -> i32 {
    if out_input.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_input = com::create_game_input_ptr().cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputRelease(input: KraitGameInputHandle) {
    if !input.is_null() {
        com::release_game_input_ptr(input.cast());
    }
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputGetDeviceInfo(
    input: KraitGameInputHandle,
    device_id: u32,
    out_info: *mut KraitGameInputDeviceInfo,
) -> i32 {
    if input.is_null() || out_info.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(rec) = st.devices.get(&device_id) else {
        return KRAIT_STATUS_NOT_FOUND;
    };
    *out_info = rec.info;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputGetCurrentGamepadReading(
    input: KraitGameInputHandle,
    device_id: u32,
    out_state: *mut KraitGamepadState,
) -> i32 {
    if input.is_null() || out_state.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(rec) = st.devices.get(&device_id) else {
        return KRAIT_STATUS_NOT_FOUND;
    };
    if !rec.connected {
        return KRAIT_STATUS_NOT_FOUND;
    }
    *out_state = rec.state;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputGetCurrentKeyboardReading(
    input: KraitGameInputHandle,
    device_id: u32,
    out_state: *mut KraitKeyboardState,
) -> i32 {
    if input.is_null() || out_state.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(rec) = st.devices.get(&device_id) else {
        return KRAIT_STATUS_NOT_FOUND;
    };
    if !rec.connected {
        return KRAIT_STATUS_NOT_FOUND;
    }
    *out_state = rec.kb_state;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputGetCurrentMouseReading(
    input: KraitGameInputHandle,
    device_id: u32,
    out_state: *mut KraitMouseState,
) -> i32 {
    if input.is_null() || out_state.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(rec) = st.devices.get(&device_id) else {
        return KRAIT_STATUS_NOT_FOUND;
    };
    if !rec.connected {
        return KRAIT_STATUS_NOT_FOUND;
    }
    *out_state = rec.mouse_state;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputSetRumbleState(
    input: KraitGameInputHandle,
    device_id: u32,
    params: *const KraitRumbleParams,
) -> i32 {
    if input.is_null() || params.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(rec) = st.devices.get_mut(&device_id) else {
        return KRAIT_STATUS_NOT_FOUND;
    };
    if !rec.connected {
        return KRAIT_STATUS_NOT_FOUND;
    }
    let p = *params;
    rec.rumble = KraitRumbleParams {
        low_frequency: clamp_unit(p.low_frequency),
        high_frequency: clamp_unit(p.high_frequency),
        left_trigger: clamp_unit(p.left_trigger),
        right_trigger: clamp_unit(p.right_trigger),
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputRegisterDeviceCallback(
    input: KraitGameInputHandle,
    context: *mut c_void,
    callback: Option<KraitDeviceStatusCallback>,
    out_token: *mut u64,
) -> i32 {
    let Some(cb) = callback else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if input.is_null() || out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let token = st.next_token;
    st.next_token += 1;
    st.callbacks.push(CallbackEntry { token, context, cb });
    *out_token = token;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputUnregisterDeviceCallback(
    _input: KraitGameInputHandle,
    token: u64,
) {
    input_state()
        .lock()
        .unwrap()
        .callbacks
        .retain(|e| e.token != token);
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputRegisterReadingCallback(
    input: KraitGameInputHandle,
    device_id: u32,
    kind_mask: u32,
    context: *mut c_void,
    callback: Option<KraitReadingCallback>,
    out_token: *mut u64,
) -> i32 {
    let Some(cb) = callback else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if input.is_null() || out_token.is_null() || kind_mask == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let token = st.next_token;
    st.next_token += 1;
    st.reading_callbacks.push(ReadingCallbackEntry {
        token,
        device_id,
        kind_mask,
        context,
        cb,
    });
    *out_token = token;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputUnregisterReadingCallback(
    _input: KraitGameInputHandle,
    token: u64,
) {
    input_state()
        .lock()
        .unwrap()
        .reading_callbacks
        .retain(|e| e.token != token);
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputCreateDispatcher(
    input: KraitGameInputHandle,
    out_dispatcher: *mut KraitGameInputDispatcherHandle,
) -> i32 {
    if input.is_null() || out_dispatcher.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_dispatcher = com::create_dispatcher_ptr().cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputDispatchEvents(
    dispatcher: KraitGameInputDispatcherHandle,
    quota_us: u64,
    out_dispatched_count: *mut u32,
) -> i32 {
    if dispatcher.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let (dispatched, _more) = com::dispatch_events_inner(dispatcher.cast(), quota_us);
    if !out_dispatched_count.is_null() {
        *out_dispatched_count = dispatched;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputReleaseDispatcher(
    dispatcher: KraitGameInputDispatcherHandle,
) {
    if dispatcher.is_null() {
        return;
    }
    com::release_dispatcher_ptr(dispatcher.cast());
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputProbeBackendName(out_buf: *mut c_char, buf_size: u32) -> i32 {
    if out_buf.is_null() || buf_size == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut name = "evdev";
    let sdl_lib = CString::new("libSDL3.so.0").unwrap();
    let sdl_sym = CString::new("SDL_Init").unwrap();
    let handle = libc::dlopen(sdl_lib.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
    if !handle.is_null() {
        if !libc::dlsym(handle, sdl_sym.as_ptr()).is_null() {
            name = "sdl3";
        }
        libc::dlclose(handle);
    }
    let slice = std::slice::from_raw_parts_mut(out_buf, buf_size as usize);
    copy_c_string(slice, name);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputEnumerateEvdevDevices() -> u32 {
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return 0;
    };
    const EVIOCGID: libc::c_ulong = 0x8008_4502;
    let mut count = 0u32;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("event") {
            continue;
        }
        count += 1;
        if let Ok(cpath) = CString::new(entry.path().to_string_lossy().into_owned()) {
            let fd = libc::open(cpath.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK);
            if fd >= 0 {
                let mut id = [0u16; 4];
                let _ = libc::ioctl(fd, EVIOCGID, id.as_mut_ptr());
                libc::close(fd);
            }
        }
    }
    count
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputPollEvdev(
    input: KraitGameInputHandle,
    out_events_read: *mut u32,
) -> i32 {
    if !out_events_read.is_null() {
        *out_events_read = 0;
    }
    if input.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let read = evdev::poll_evdev_devices();
    if !out_events_read.is_null() {
        *out_events_read = read;
    }
    KRAIT_STATUS_SUCCESS
}
