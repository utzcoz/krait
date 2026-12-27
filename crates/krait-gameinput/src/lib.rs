// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_SUCCESS};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_void, CString};
use std::fs;
use std::sync::{Arc, Mutex, OnceLock};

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
struct CallbackEntry {
    token: u64,
    context: *mut c_void,
    cb: KraitDeviceStatusCallback,
}
unsafe impl Send for CallbackEntry {}

#[derive(Clone, Copy)]
struct ReadingCallbackEntry {
    token: u64,
    device_id: u32,
    kind_mask: u32,
    context: *mut c_void,
    cb: KraitReadingCallback,
}
unsafe impl Send for ReadingCallbackEntry {}

struct QueuedReadingEvent {
    entry: ReadingCallbackEntry,
    device_id: u32,
    kind: u32,
    timestamp_ns: u64,
}

struct DispatcherInner {
    queue: Mutex<VecDeque<QueuedReadingEvent>>,
}

struct GameInputDispatcherObj {
    inner: Arc<DispatcherInner>,
}

struct GameInputObj {
    _ref_count: u32,
}

struct DeviceRecord {
    connected: bool,
    info: KraitGameInputDeviceInfo,
    state: KraitGamepadState,
    kb_state: KraitKeyboardState,
    mouse_state: KraitMouseState,
    rumble: KraitRumbleParams,
}

struct InputGlobalState {
    next_device_id: u32,
    next_token: u64,
    deadzone: f32,
    devices: HashMap<u32, DeviceRecord>,
    callbacks: Vec<CallbackEntry>,
    reading_callbacks: Vec<ReadingCallbackEntry>,
    dispatchers: Vec<Arc<DispatcherInner>>,
}

fn input_state() -> &'static Mutex<InputGlobalState> {
    static STATE: OnceLock<Mutex<InputGlobalState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(InputGlobalState {
            next_device_id: 1,
            next_token: 1,
            deadzone: 0.08,
            devices: HashMap::new(),
            callbacks: Vec::new(),
            reading_callbacks: Vec::new(),
            dispatchers: Vec::new(),
        })
    })
}

fn monotonic_now_ns() -> u64 {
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

fn clamp_unit(v: f32) -> f32 {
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

fn copy_c_string(dst: &mut [c_char], src: &str) {
    let bytes = src.as_bytes();
    let n = bytes.len().min(dst.len().saturating_sub(1));
    for (slot, &b) in dst[..n].iter_mut().zip(&bytes[..n]) {
        *slot = b as c_char;
    }
    if n < dst.len() {
        dst[n] = 0;
    }
}

fn notify_device_callbacks(device_id: u32, connected: u32) {
    let snapshot: Vec<CallbackEntry> = input_state().lock().unwrap().callbacks.clone();
    for entry in snapshot {
        (entry.cb)(entry.token, entry.context, device_id, connected);
    }
}

fn notify_reading_callbacks(device_id: u32, kind: u32, timestamp_ns: u64) {
    let (matched, dispatchers) = {
        let st = input_state().lock().unwrap();
        let matched: Vec<ReadingCallbackEntry> = st
            .reading_callbacks
            .iter()
            .copied()
            .filter(|e| (e.device_id == 0 || e.device_id == device_id) && (e.kind_mask & kind) != 0)
            .collect();
        (matched, st.dispatchers.clone())
    };
    if matched.is_empty() {
        return;
    }
    if !dispatchers.is_empty() {
        for disp in dispatchers {
            let mut q = disp.queue.lock().unwrap();
            for &entry in &matched {
                q.push_back(QueuedReadingEvent {
                    entry,
                    device_id,
                    kind,
                    timestamp_ns,
                });
            }
        }
        return;
    }
    for entry in matched {
        (entry.cb)(entry.token, entry.context, device_id, kind, timestamp_ns);
    }
}

pub struct VirtualGamepad;

impl VirtualGamepad {
    pub fn attach() -> u32 {
        let id = {
            let mut st = input_state().lock().unwrap();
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
            st.devices.insert(
                id,
                DeviceRecord {
                    connected: true,
                    info,
                    state: KraitGamepadState::default(),
                    kb_state: KraitKeyboardState::default(),
                    mouse_state: KraitMouseState::default(),
                    rumble: KraitRumbleParams::default(),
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
        let mut st = input_state().lock().unwrap();
        if let Some(rec) = st.devices.get_mut(&device_id) {
            info.device_id = device_id;
            rec.info = info;
        }
    }

    pub fn inject_state(device_id: u32, mut state: KraitGamepadState) {
        let ts = {
            let mut st = input_state().lock().unwrap();
            let deadzone = st.deadzone;
            let Some(rec) = st.devices.get_mut(&device_id) else {
                return;
            };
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
            let ts = state.timestamp_ns;
            rec.state = state;
            ts
        };
        notify_reading_callbacks(device_id, KRAIT_GAMEINPUT_KIND_GAMEPAD, ts);
    }

    pub fn inject_keyboard_state(device_id: u32, state: KraitKeyboardState) {
        let ts = monotonic_now_ns();
        {
            let mut st = input_state().lock().unwrap();
            let Some(rec) = st.devices.get_mut(&device_id) else {
                return;
            };
            rec.kb_state = state;
        }
        notify_reading_callbacks(device_id, KRAIT_GAMEINPUT_KIND_KEYBOARD, ts);
    }

    pub fn inject_mouse_state(device_id: u32, state: KraitMouseState) {
        let ts = monotonic_now_ns();
        {
            let mut st = input_state().lock().unwrap();
            let Some(rec) = st.devices.get_mut(&device_id) else {
                return;
            };
            rec.mouse_state = state;
        }
        notify_reading_callbacks(device_id, KRAIT_GAMEINPUT_KIND_MOUSE, ts);
    }

    pub fn last_rumble(device_id: u32) -> KraitRumbleParams {
        input_state()
            .lock()
            .unwrap()
            .devices
            .get(&device_id)
            .map_or_else(KraitRumbleParams::default, |r| r.rumble)
    }

    pub fn set_deadzone(radius: f32) {
        input_state().lock().unwrap().deadzone = radius.clamp(0.0, 0.9);
    }
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputCreate(out_input: *mut KraitGameInputHandle) -> i32 {
    if out_input.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_input = Box::into_raw(Box::new(GameInputObj { _ref_count: 1 })).cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputRelease(input: KraitGameInputHandle) {
    if !input.is_null() {
        drop(Box::from_raw(input.cast::<GameInputObj>()));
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
    let st = input_state().lock().unwrap();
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
    let st = input_state().lock().unwrap();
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
    let st = input_state().lock().unwrap();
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
    let st = input_state().lock().unwrap();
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
    let mut st = input_state().lock().unwrap();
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
    let mut st = input_state().lock().unwrap();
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
    let mut st = input_state().lock().unwrap();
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
    let inner = Arc::new(DispatcherInner {
        queue: Mutex::new(VecDeque::new()),
    });
    input_state()
        .lock()
        .unwrap()
        .dispatchers
        .push(Arc::clone(&inner));
    *out_dispatcher = Box::into_raw(Box::new(GameInputDispatcherObj { inner })).cast();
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
    let disp = &*dispatcher.cast::<GameInputDispatcherObj>();
    let start_ns = monotonic_now_ns();
    let deadline_ns = if quota_us > 0 {
        start_ns.saturating_add(quota_us.saturating_mul(1000))
    } else {
        u64::MAX
    };
    let mut dispatched = 0u32;
    loop {
        let ev = disp.inner.queue.lock().unwrap().pop_front();
        let Some(ev) = ev else {
            break;
        };
        (ev.entry.cb)(
            ev.entry.token,
            ev.entry.context,
            ev.device_id,
            ev.kind,
            ev.timestamp_ns,
        );
        dispatched += 1;
        if monotonic_now_ns() >= deadline_ns {
            break;
        }
    }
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
    let disp = Box::from_raw(dispatcher.cast::<GameInputDispatcherObj>());
    input_state()
        .lock()
        .unwrap()
        .dispatchers
        .retain(|d| !Arc::ptr_eq(d, &disp.inner));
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
