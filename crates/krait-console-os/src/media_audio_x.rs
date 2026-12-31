// SPDX-License-Identifier: GPL-3.0-only

use crate::{Guid, E_INVALIDARG, E_POINTER, IID_IUNKNOWN, S_OK};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static MF_LOCK_COUNT: AtomicU32 = AtomicU32::new(0);
static XINPUT_ENABLED: AtomicBool = AtomicBool::new(true);

#[repr(C)]
struct SimpleComVtbl {
    query_interface: unsafe extern "win64" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "win64" fn(*mut c_void) -> u32,
    release: unsafe extern "win64" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct SimpleComObj {
    vtbl: *const SimpleComVtbl,
    refs: AtomicU32,
    tag: u32,
}

unsafe extern "win64" fn simple_qi(
    this: *mut c_void,
    riid: *const Guid,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = ptr::null_mut();
    if riid.is_null() {
        return E_INVALIDARG;
    }
    let _ = IID_IUNKNOWN;
    simple_add_ref(this);
    *out = this;
    S_OK
}

unsafe extern "win64" fn simple_add_ref(this: *mut c_void) -> u32 {
    (&*this.cast::<SimpleComObj>())
        .refs
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "win64" fn simple_release(this: *mut c_void) -> u32 {
    let prev = (&*this.cast::<SimpleComObj>())
        .refs
        .fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(this.cast::<SimpleComObj>()));
        0
    } else {
        prev - 1
    }
}

static SIMPLE_VTBL: SimpleComVtbl = SimpleComVtbl {
    query_interface: simple_qi,
    add_ref: simple_add_ref,
    release: simple_release,
};

fn new_com_obj(tag: u32) -> *mut c_void {
    Box::into_raw(Box::new(SimpleComObj {
        vtbl: &SIMPLE_VTBL,
        refs: AtomicU32::new(1),
        tag,
    }))
    .cast()
}

// ============================================================================
// mmdevapi_x
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn ActivateAudioInterfaceAsync(
    _device_path: *const u16,
    _riid: *const Guid,
    _params: *const c_void,
    _handler: *mut c_void,
    out_op: *mut *mut c_void,
) -> i32 {
    if out_op.is_null() {
        return E_POINTER;
    }
    *out_op = new_com_obj(0x4D4D_4131);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MMDevCreateEnumerator(out_enum: *mut *mut c_void) -> i32 {
    if out_enum.is_null() {
        return E_POINTER;
    }
    *out_enum = new_com_obj(0x4D4D_4531);
    S_OK
}

// ============================================================================
// mfplat_x
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn MFStartup(_version: u32, _flags: u32) -> i32 {
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFShutdown() -> i32 {
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateAttributes(
    out_attrs: *mut *mut c_void,
    _init_size: u32,
) -> i32 {
    if out_attrs.is_null() {
        return E_POINTER;
    }
    *out_attrs = new_com_obj(0x4D46_4154);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateMediaType(out_type: *mut *mut c_void) -> i32 {
    if out_type.is_null() {
        return E_POINTER;
    }
    *out_type = new_com_obj(0x4D46_4D54);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateMemoryBuffer(_max_len: u32, out_buf: *mut *mut c_void) -> i32 {
    if out_buf.is_null() {
        return E_POINTER;
    }
    *out_buf = new_com_obj(0x4D46_4D42);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateSample(out_sample: *mut *mut c_void) -> i32 {
    if out_sample.is_null() {
        return E_POINTER;
    }
    *out_sample = new_com_obj(0x4D46_534D);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateAsyncResult(
    _punk_object: *mut c_void,
    _callback: *mut c_void,
    _punk_state: *mut c_void,
    out_result: *mut *mut c_void,
) -> i32 {
    if out_result.is_null() {
        return E_POINTER;
    }
    *out_result = new_com_obj(0x4D46_4152);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFPutWorkItem2(
    _queue: u32,
    _priority: i32,
    _callback: *mut c_void,
    _state: *mut c_void,
) -> i32 {
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFLockPlatform() -> i32 {
    MF_LOCK_COUNT.fetch_add(1, Ordering::Relaxed);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFUnlockPlatform() -> i32 {
    let mut cur = MF_LOCK_COUNT.load(Ordering::Relaxed);
    while cur > 0 {
        match MF_LOCK_COUNT.compare_exchange_weak(
            cur,
            cur - 1,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(next) => cur = next,
        }
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateDXGIDeviceManager(
    out_reset_token: *mut u32,
    out_manager: *mut *mut c_void,
) -> i32 {
    if out_manager.is_null() {
        return E_POINTER;
    }
    if !out_reset_token.is_null() {
        *out_reset_token = 1;
    }
    *out_manager = new_com_obj(0x4D46_4458);
    S_OK
}

// ============================================================================
// mfreadwrite_x
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn MFCreateSourceReaderFromURL(
    _url: *const u16,
    _attrs: *mut c_void,
    out_reader: *mut *mut c_void,
) -> i32 {
    if out_reader.is_null() {
        return E_POINTER;
    }
    *out_reader = new_com_obj(0x4D46_5352);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateSourceReaderFromByteStream(
    _stream: *mut c_void,
    _attrs: *mut c_void,
    out_reader: *mut *mut c_void,
) -> i32 {
    if out_reader.is_null() {
        return E_POINTER;
    }
    *out_reader = new_com_obj(0x4D46_5352);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateSourceReaderFromMediaSource(
    _source: *mut c_void,
    _attrs: *mut c_void,
    out_reader: *mut *mut c_void,
) -> i32 {
    if out_reader.is_null() {
        return E_POINTER;
    }
    *out_reader = new_com_obj(0x4D46_5352);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateSinkWriterFromURL(
    _url: *const u16,
    _stream: *mut c_void,
    _attrs: *mut c_void,
    out_writer: *mut *mut c_void,
) -> i32 {
    if out_writer.is_null() {
        return E_POINTER;
    }
    *out_writer = new_com_obj(0x4D46_5357);
    S_OK
}

// ============================================================================
// mf_x
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn MFCreateMediaSession(
    _config: *mut c_void,
    out_session: *mut *mut c_void,
) -> i32 {
    if out_session.is_null() {
        return E_POINTER;
    }
    *out_session = new_com_obj(0x4D46_4D53);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateTopology(out_topo: *mut *mut c_void) -> i32 {
    if out_topo.is_null() {
        return E_POINTER;
    }
    *out_topo = new_com_obj(0x4D46_5450);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateTopologyNode(
    _node_type: u32,
    out_node: *mut *mut c_void,
) -> i32 {
    if out_node.is_null() {
        return E_POINTER;
    }
    *out_node = new_com_obj(0x4D46_544E);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateAudioRendererActivate(out_act: *mut *mut c_void) -> i32 {
    if out_act.is_null() {
        return E_POINTER;
    }
    *out_act = new_com_obj(0x4D46_4152);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFCreateVideoRendererActivate(
    _hwnd: *mut c_void,
    out_act: *mut *mut c_void,
) -> i32 {
    if out_act.is_null() {
        return E_POINTER;
    }
    *out_act = new_com_obj(0x4D46_5652);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn MFGetService(
    _punk_object: *mut c_void,
    _guid_service: *const Guid,
    _riid: *const Guid,
    out_object: *mut *mut c_void,
) -> i32 {
    if out_object.is_null() {
        return E_POINTER;
    }
    *out_object = ptr::null_mut();
    0xC00D_36BAu32 as i32 // MF_E_UNSUPPORTED_SERVICE
}

// ============================================================================
// xinputuap
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct XInputGamepad {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct XInputState {
    pub packet_number: u32,
    pub gamepad: XInputGamepad,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct XInputVibration {
    pub left_motor_speed: u16,
    pub right_motor_speed: u16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct XInputCapabilities {
    pub dev_type: u8,
    pub sub_type: u8,
    pub flags: u16,
    pub gamepad: XInputGamepad,
    pub vibration: XInputVibration,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct XInputBatteryInformation {
    pub battery_type: u8,
    pub battery_level: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct XInputKeystroke {
    pub virtual_key: u16,
    pub unicode: u16,
    pub flags: u16,
    pub user_index: u8,
    pub hid_code: u8,
}

const ERROR_SUCCESS: u32 = 0;
const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;
const ERROR_EMPTY: u32 = 4306;

#[no_mangle]
pub unsafe extern "win64" fn XInputGetState(user_index: u32, out_state: *mut XInputState) -> u32 {
    if user_index >= 4 || out_state.is_null() {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    *out_state = XInputState::default();
    if user_index == 0 && XINPUT_ENABLED.load(Ordering::Relaxed) {
        ERROR_SUCCESS
    } else {
        ERROR_DEVICE_NOT_CONNECTED
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XInputSetState(
    user_index: u32,
    vibration: *const XInputVibration,
) -> u32 {
    if user_index >= 4 || vibration.is_null() {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if user_index == 0 {
        ERROR_SUCCESS
    } else {
        ERROR_DEVICE_NOT_CONNECTED
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XInputGetCapabilities(
    user_index: u32,
    _flags: u32,
    out_caps: *mut XInputCapabilities,
) -> u32 {
    if user_index != 0 || out_caps.is_null() {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    *out_caps = XInputCapabilities {
        dev_type: 1, // XINPUT_DEVTYPE_GAMEPAD
        sub_type: 1, // XINPUT_DEVSUBTYPE_GAMEPAD
        flags: 0,
        gamepad: XInputGamepad::default(),
        vibration: XInputVibration::default(),
    };
    ERROR_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XInputEnable(enable: i32) {
    XINPUT_ENABLED.store(enable != 0, Ordering::Relaxed);
}

#[no_mangle]
pub unsafe extern "win64" fn XInputGetBatteryInformation(
    user_index: u32,
    _dev_type: u8,
    out_info: *mut XInputBatteryInformation,
) -> u32 {
    if user_index != 0 || out_info.is_null() {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    *out_info = XInputBatteryInformation {
        battery_type: 1,  // BATTERY_TYPE_WIRED
        battery_level: 3, // BATTERY_LEVEL_FULL
    };
    ERROR_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XInputGetKeystroke(
    user_index: u32,
    _reserved: u32,
    out_keystroke: *mut XInputKeystroke,
) -> u32 {
    if user_index != 0 || out_keystroke.is_null() {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    *out_keystroke = XInputKeystroke::default();
    ERROR_EMPTY
}

#[no_mangle]
pub unsafe extern "win64" fn XInputGetAudioDeviceIds(
    user_index: u32,
    render_id: *mut u16,
    render_count: *mut u32,
    capture_id: *mut u16,
    capture_count: *mut u32,
) -> u32 {
    if user_index != 0 {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    if !render_count.is_null() {
        if !render_id.is_null() && *render_count > 0 {
            *render_id = 0;
        }
        *render_count = 0;
    }
    if !capture_count.is_null() {
        if !capture_id.is_null() && *capture_count > 0 {
            *capture_id = 0;
        }
        *capture_count = 0;
    }
    ERROR_SUCCESS
}
