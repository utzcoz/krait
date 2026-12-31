// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::types::*;
use crate::{
    c_char_slice_to_string, clamp_unit, copy_c_string, input_state, make_app_local_id,
    monotonic_now_ns, monotonic_now_us, notify_device_status_change, CallbackState,
    ComDeviceCallbackEntry, ComKeyboardLayoutCallbackEntry, ComReadingCallbackEntry,
    ComSystemButtonCallbackEntry, DeviceRecord, DispatcherInner, KraitGameInputDeviceInfo,
    KraitRumbleParams, QueuedEvent, ReadingSnapshot, READING_HISTORY_CAPACITY,
};
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};

// ============================================================================
// Vtable definitions (exact GameInput v0/v1/v2 COM slot counts)
// ============================================================================

#[repr(C)]
pub struct IGameInputVtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut IGameInputObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut IGameInputObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut IGameInputObj) -> u32,
    pub GetCurrentTimestamp: unsafe extern "win64" fn(*mut IGameInputObj) -> u64,
    pub GetCurrentReading: unsafe extern "win64" fn(
        *mut IGameInputObj,
        u32,
        *mut IGameInputDeviceObj,
        *mut *mut IGameInputReadingObj,
    ) -> i32,
    pub GetNextReading: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputReadingObj,
        u32,
        *mut IGameInputDeviceObj,
        *mut *mut IGameInputReadingObj,
    ) -> i32,
    pub GetPreviousReading: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputReadingObj,
        u32,
        *mut IGameInputDeviceObj,
        *mut *mut IGameInputReadingObj,
    ) -> i32,
    pub GetTemporalReading: unsafe extern "win64" fn(
        *mut IGameInputObj,
        u64,
        *mut IGameInputDeviceObj,
        *mut *mut IGameInputReadingObj,
    ) -> i32,
    pub RegisterReadingCallback: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputDeviceObj,
        u32,
        f32,
        *mut c_void,
        Option<GameInputReadingCallback>,
        *mut u64,
    ) -> i32,
    pub RegisterDeviceCallback: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputDeviceObj,
        u32,
        u32,
        u32,
        *mut c_void,
        Option<GameInputDeviceCallback>,
        *mut u64,
    ) -> i32,
    pub RegisterSystemButtonCallback: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputDeviceObj,
        u32,
        *mut c_void,
        Option<GameInputSystemButtonCallback>,
        *mut u64,
    ) -> i32,
    pub RegisterKeyboardLayoutCallback: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputDeviceObj,
        *mut c_void,
        Option<GameInputKeyboardLayoutCallback>,
        *mut u64,
    ) -> i32,
    pub StopCallback: unsafe extern "win64" fn(*mut IGameInputObj, u64),
    pub UnregisterCallback: unsafe extern "win64" fn(*mut IGameInputObj, u64, u64) -> u8,
    pub CreateDispatcher:
        unsafe extern "win64" fn(*mut IGameInputObj, *mut *mut IGameInputDispatcherObj) -> i32,
    pub CreateAggregateDevice:
        unsafe extern "win64" fn(*mut IGameInputObj, u32, *mut *mut IGameInputDeviceObj) -> i32,
    pub FindDeviceFromId: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *const AppLocalDeviceId,
        *mut *mut IGameInputDeviceObj,
    ) -> i32,
    pub FindDeviceFromObject: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut c_void,
        *mut *mut IGameInputDeviceObj,
    ) -> i32,
    pub FindDeviceFromPlatformHandle: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut c_void,
        *mut *mut IGameInputDeviceObj,
    ) -> i32,
    pub FindDeviceFromPlatformString: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *const u16,
        *mut *mut IGameInputDeviceObj,
    ) -> i32,
    pub EnableOemDeviceSupport:
        unsafe extern "win64" fn(*mut IGameInputObj, u16, u16, u8, u8) -> i32,
    pub SetFocusPolicy: unsafe extern "win64" fn(*mut IGameInputObj, u32),
}

#[repr(C)]
pub struct IGameInputDeviceVtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut IGameInputDeviceObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut IGameInputDeviceObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut IGameInputDeviceObj) -> u32,
    pub GetDeviceInfo:
        unsafe extern "win64" fn(*mut IGameInputDeviceObj) -> *const GameInputDeviceInfo,
    pub GetDeviceStatus: unsafe extern "win64" fn(*mut IGameInputDeviceObj) -> u32,
    pub GetBatteryState:
        unsafe extern "win64" fn(*mut IGameInputDeviceObj, *mut GameInputBatteryState),
    pub CreateForceFeedbackEffect: unsafe extern "win64" fn(
        *mut IGameInputDeviceObj,
        u32,
        *const GameInputForceFeedbackParams,
        *mut *mut IGameInputForceFeedbackEffectObj,
    ) -> i32,
    pub IsForceFeedbackMotorPoweredOn:
        unsafe extern "win64" fn(*mut IGameInputDeviceObj, u32) -> u8,
    pub SetForceFeedbackMotorGain: unsafe extern "win64" fn(*mut IGameInputDeviceObj, u32, f32),
    pub SetHapticMotorState: unsafe extern "win64" fn(
        *mut IGameInputDeviceObj,
        u32,
        *const GameInputHapticFeedbackParams,
    ) -> i32,
    pub SetRumbleState:
        unsafe extern "win64" fn(*mut IGameInputDeviceObj, *const GameInputRumbleParams),
    pub SetInputSynchronizationState: unsafe extern "win64" fn(*mut IGameInputDeviceObj, u8),
    pub SendInputSynchronizationHint: unsafe extern "win64" fn(*mut IGameInputDeviceObj),
    pub PowerOff: unsafe extern "win64" fn(*mut IGameInputDeviceObj),
    pub CreateRawDeviceReport: unsafe extern "win64" fn(
        *mut IGameInputDeviceObj,
        u32,
        u32,
        *mut *mut IGameInputRawDeviceReportObj,
    ) -> i32,
    pub GetRawDeviceFeature: unsafe extern "win64" fn(
        *mut IGameInputDeviceObj,
        u32,
        *mut *mut IGameInputRawDeviceReportObj,
    ) -> i32,
    pub SetRawDeviceFeature: unsafe extern "win64" fn(
        *mut IGameInputDeviceObj,
        *mut IGameInputRawDeviceReportObj,
    ) -> i32,
    pub SendRawDeviceOutput: unsafe extern "win64" fn(
        *mut IGameInputDeviceObj,
        *mut IGameInputRawDeviceReportObj,
    ) -> i32,
    pub GetPnpPath: unsafe extern "win64" fn(*mut IGameInputDeviceObj, u32, *mut u8) -> i32,
}

#[repr(C)]
pub struct IGameInputReadingVtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut IGameInputReadingObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut IGameInputReadingObj) -> u32,
    pub GetInputKind: unsafe extern "win64" fn(*mut IGameInputReadingObj) -> u32,
    pub GetSequenceNumber: unsafe extern "win64" fn(*mut IGameInputReadingObj, u32) -> u64,
    pub GetTimestamp: unsafe extern "win64" fn(*mut IGameInputReadingObj) -> u64,
    pub GetDevice:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *mut *mut IGameInputDeviceObj),
    pub GetRawReport: unsafe extern "win64" fn(
        *mut IGameInputReadingObj,
        *mut *mut IGameInputRawDeviceReportObj,
    ) -> u8,
    pub GetControllerAxisCount: unsafe extern "win64" fn(*mut IGameInputReadingObj) -> u32,
    pub GetControllerAxisState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, u32, *mut f32) -> u32,
    pub GetControllerButtonCount: unsafe extern "win64" fn(*mut IGameInputReadingObj) -> u32,
    pub GetControllerButtonState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, u32, *mut u8) -> u32,
    pub GetControllerSwitchCount: unsafe extern "win64" fn(*mut IGameInputReadingObj) -> u32,
    pub GetControllerSwitchState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, u32, *mut i32) -> u32,
    pub GetKeyCount: unsafe extern "win64" fn(*mut IGameInputReadingObj) -> u32,
    pub GetKeyState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, u32, *mut GameInputKeyState) -> u32,
    pub GetMouseState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *mut GameInputMouseState) -> u8,
    pub GetTouchCount: unsafe extern "win64" fn(*mut IGameInputReadingObj) -> u32,
    pub GetTouchState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, u32, *mut GameInputTouchState) -> u32,
    pub GetMotionState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *mut GameInputMotionState) -> u8,
    pub GetArcadeStickState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *mut GameInputArcadeStickState) -> u8,
    pub GetFlightStickState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *mut GameInputFlightStickState) -> u8,
    pub GetGamepadState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *mut GameInputGamepadState) -> u8,
    pub GetRacingWheelState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *mut GameInputRacingWheelState) -> u8,
    pub GetUiNavigationState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *mut GameInputUiNavigationState) -> u8,
    pub GetSensorsState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *mut GameInputSensorsState) -> u8,
    pub GetSystemButtonState:
        unsafe extern "win64" fn(*mut IGameInputReadingObj, *mut GameInputSystemButtonState) -> u8,
}

#[repr(C)]
pub struct IGameInputDispatcherVtbl {
    pub QueryInterface: unsafe extern "win64" fn(
        *mut IGameInputDispatcherObj,
        *const Guid,
        *mut *mut c_void,
    ) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut IGameInputDispatcherObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut IGameInputDispatcherObj) -> u32,
    pub Dispatch: unsafe extern "win64" fn(*mut IGameInputDispatcherObj, u64) -> u8,
    pub OpenWaitHandle:
        unsafe extern "win64" fn(*mut IGameInputDispatcherObj, *mut *mut c_void) -> i32,
}

#[repr(C)]
pub struct IGameInputForceFeedbackEffectVtbl {
    pub QueryInterface: unsafe extern "win64" fn(
        *mut IGameInputForceFeedbackEffectObj,
        *const Guid,
        *mut *mut c_void,
    ) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut IGameInputForceFeedbackEffectObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut IGameInputForceFeedbackEffectObj) -> u32,
    pub GetDevice: unsafe extern "win64" fn(
        *mut IGameInputForceFeedbackEffectObj,
        *mut *mut IGameInputDeviceObj,
    ),
    pub GetMotorIndex: unsafe extern "win64" fn(*mut IGameInputForceFeedbackEffectObj) -> u32,
    pub GetGain: unsafe extern "win64" fn(*mut IGameInputForceFeedbackEffectObj) -> f32,
    pub SetGain: unsafe extern "win64" fn(*mut IGameInputForceFeedbackEffectObj, f32),
    pub GetParams: unsafe extern "win64" fn(
        *mut IGameInputForceFeedbackEffectObj,
        *mut GameInputForceFeedbackParams,
    ),
    pub SetParams: unsafe extern "win64" fn(
        *mut IGameInputForceFeedbackEffectObj,
        *const GameInputForceFeedbackParams,
    ) -> u8,
    pub GetState: unsafe extern "win64" fn(*mut IGameInputForceFeedbackEffectObj) -> u32,
    pub SetState: unsafe extern "win64" fn(*mut IGameInputForceFeedbackEffectObj, u32),
}

#[repr(C)]
pub struct IGameInputRawDeviceReportVtbl {
    pub QueryInterface: unsafe extern "win64" fn(
        *mut IGameInputRawDeviceReportObj,
        *const Guid,
        *mut *mut c_void,
    ) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut IGameInputRawDeviceReportObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut IGameInputRawDeviceReportObj) -> u32,
    pub GetDevice:
        unsafe extern "win64" fn(*mut IGameInputRawDeviceReportObj, *mut *mut IGameInputDeviceObj),
    pub GetReportInfo: unsafe extern "win64" fn(
        *mut IGameInputRawDeviceReportObj,
        *mut GameInputRawDeviceReportInfo,
    ),
    pub GetRawDataSize: unsafe extern "win64" fn(*mut IGameInputRawDeviceReportObj) -> usize,
    pub GetRawData:
        unsafe extern "win64" fn(*mut IGameInputRawDeviceReportObj, usize, *mut c_void) -> usize,
    pub SetRawData:
        unsafe extern "win64" fn(*mut IGameInputRawDeviceReportObj, usize, *const c_void) -> u8,
    pub GetItemValue:
        unsafe extern "win64" fn(*mut IGameInputRawDeviceReportObj, u32, *mut i64) -> u8,
    pub SetItemValue: unsafe extern "win64" fn(*mut IGameInputRawDeviceReportObj, u32, i64) -> u8,
    pub ResetItemValue: unsafe extern "win64" fn(*mut IGameInputRawDeviceReportObj, u32) -> u8,
    pub ResetAllItems: unsafe extern "win64" fn(*mut IGameInputRawDeviceReportObj) -> u8,
}

// ============================================================================
// COM object layouts
// ============================================================================

#[repr(C)]
pub struct IGameInputObj {
    pub lp_vtbl: *const IGameInputVtbl,
    pub lp_vtbl_v3: *const IGameInputV3Vtbl,
    ref_count: AtomicU32,
}

unsafe fn gi_from_v3(this: *mut IGameInputObj) -> *mut IGameInputObj {
    if this.is_null() {
        return std::ptr::null_mut();
    }
    this.cast::<u8>()
        .sub(std::mem::offset_of!(IGameInputObj, lp_vtbl_v3))
        .cast()
}

struct DeviceInfoBacking {
    _name_bytes: String,
    name_str: GameInputString,
    info: GameInputDeviceInfo,
}

struct DeviceInfoCache {
    current: *mut DeviceInfoBacking,
    version: u64,
    retained: Vec<*mut DeviceInfoBacking>,
}

unsafe impl Send for DeviceInfoCache {}

#[repr(C)]
pub struct IGameInputDeviceObj {
    pub lp_vtbl: *const IGameInputDeviceVtbl,
    ref_count: AtomicU32,
    device_id: u32,
    is_aggregate: bool,
    backing_cache: Mutex<DeviceInfoCache>,
}

impl Drop for IGameInputDeviceObj {
    fn drop(&mut self) {
        unsafe {
            let cache = self.backing_cache.get_mut().unwrap();
            if !cache.current.is_null() {
                drop(Box::from_raw(cache.current));
                cache.current = std::ptr::null_mut();
            }
            for p in cache.retained.drain(..) {
                if !p.is_null() {
                    drop(Box::from_raw(p));
                }
            }
        }
    }
}

#[repr(C)]
pub struct IGameInputReadingObj {
    pub lp_vtbl: *const IGameInputReadingVtbl,
    ref_count: AtomicU32,
    snapshot: Arc<ReadingSnapshot>,
}

#[repr(C)]
pub struct IGameInputDispatcherObj {
    pub lp_vtbl: *const IGameInputDispatcherVtbl,
    ref_count: AtomicU32,
    pub(crate) inner: Arc<DispatcherInner>,
}

struct EffectState {
    gain: f32,
    params: GameInputForceFeedbackParams,
    state: u32,
}

#[repr(C)]
pub struct IGameInputForceFeedbackEffectObj {
    pub lp_vtbl: *const IGameInputForceFeedbackEffectVtbl,
    ref_count: AtomicU32,
    device_id: u32,
    motor_index: u32,
    state: Mutex<EffectState>,
}

struct ReportState {
    data: Vec<u8>,
    item_values: HashMap<u32, i64>,
}

#[repr(C)]
pub struct IGameInputRawDeviceReportObj {
    pub lp_vtbl: *const IGameInputRawDeviceReportVtbl,
    ref_count: AtomicU32,
    device_id: u32,
    info: GameInputRawDeviceReportInfo,
    state: Mutex<ReportState>,
}

// ============================================================================
// Helpers for object creation, info backing, and refcounting
// ============================================================================

fn build_device_info_backing(rec: &DeviceRecord) -> *mut DeviceInfoBacking {
    let name_bytes = c_char_slice_to_string(&rec.info.display_name);
    let raw = Box::into_raw(Box::new(DeviceInfoBacking {
        name_str: GameInputString::default(),
        _name_bytes: name_bytes,
        info: GameInputDeviceInfo {
            vendor_id: rec.info.vendor_id,
            product_id: rec.info.product_id,
            hardware_version: GameInputVersion {
                major: 1,
                minor: 0,
                build: 0,
                revision: 0,
            },
            firmware_version: GameInputVersion {
                major: 1,
                minor: 0,
                build: 0,
                revision: 0,
            },
            device_id: rec.app_local_id,
            device_root_id: rec.app_local_id,
            device_family: rec.family,
            capabilities: rec.capabilities,
            supported_input: rec.com_supported_input,
            supported_rumble_motors: rec.supported_rumble_motors,
            force_feedback_motor_count: if rec.is_aggregate {
                0
            } else {
                GAMEINPUT_FEEDBACK_MOTOR_COUNT as u32
            },
            haptic_feedback_motor_count: if rec.is_aggregate {
                0
            } else {
                GAMEINPUT_FEEDBACK_MOTOR_COUNT as u32
            },
            supported_system_buttons: rec.supported_system_buttons,
            ..Default::default()
        },
    }));
    unsafe {
        let name_ref: &str = &(*raw)._name_bytes;
        (*raw).name_str = GameInputString {
            size_in_bytes: name_ref.len() as u32,
            code_points: name_ref.chars().count() as u32,
            data: name_ref.as_ptr(),
        };
        (*raw).info.display_name = &raw const (*raw).name_str;
    }
    raw
}

fn empty_device_info_backing(device_id: u32) -> *mut DeviceInfoBacking {
    let name_bytes = format!("Krait Device {device_id}");
    let app_id = make_app_local_id(device_id);
    let raw = Box::into_raw(Box::new(DeviceInfoBacking {
        name_str: GameInputString::default(),
        _name_bytes: name_bytes,
        info: GameInputDeviceInfo {
            device_id: app_id,
            device_root_id: app_id,
            ..Default::default()
        },
    }));
    unsafe {
        let name_ref: &str = &(*raw)._name_bytes;
        (*raw).name_str = GameInputString {
            size_in_bytes: name_ref.len() as u32,
            code_points: name_ref.chars().count() as u32,
            data: name_ref.as_ptr(),
        };
        (*raw).info.display_name = &raw const (*raw).name_str;
    }
    raw
}

pub(crate) fn create_game_input_ptr() -> *mut IGameInputObj {
    Box::into_raw(Box::new(IGameInputObj {
        lp_vtbl: &GAME_INPUT_VTBL,
        lp_vtbl_v3: &GAME_INPUT_V3_VTBL,
        ref_count: AtomicU32::new(1),
    }))
}

pub(crate) unsafe fn release_game_input_ptr(this: *mut IGameInputObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(this));
        return 0;
    }
    prev - 1
}

fn create_device_ptr(device_id: u32) -> *mut IGameInputDeviceObj {
    let (is_aggregate, version, backing) = {
        let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rec) = st.devices.get(&device_id) {
            (
                rec.is_aggregate,
                rec.info_version,
                build_device_info_backing(rec),
            )
        } else {
            (false, 0, empty_device_info_backing(device_id))
        }
    };
    let ptr = Box::into_raw(Box::new(IGameInputDeviceObj {
        lp_vtbl: &GAME_INPUT_DEVICE_VTBL,
        ref_count: AtomicU32::new(1),
        device_id,
        is_aggregate,
        backing_cache: Mutex::new(DeviceInfoCache {
            current: backing,
            version,
            retained: Vec::new(),
        }),
    }));
    input_state()
        .lock()
        .unwrap()
        .live_device_objects
        .insert(ptr as usize, device_id);
    ptr
}

unsafe fn release_device_ptr(this: *mut IGameInputDeviceObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        let dev_id = (*this).device_id;
        let is_agg = (*this).is_aggregate;
        {
            let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
            st.live_device_objects.remove(&(this as usize));
            if is_agg && !st.live_device_objects.values().any(|&id| id == dev_id) {
                st.devices.remove(&dev_id);
            }
        }
        drop(Box::from_raw(this));
        return 0;
    }
    prev - 1
}

fn create_reading_ptr(snapshot: Arc<ReadingSnapshot>) -> *mut IGameInputReadingObj {
    Box::into_raw(Box::new(IGameInputReadingObj {
        lp_vtbl: &GAME_INPUT_READING_VTBL,
        ref_count: AtomicU32::new(1),
        snapshot,
    }))
}

unsafe fn release_reading_ptr(this: *mut IGameInputReadingObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(this));
        return 0;
    }
    prev - 1
}

pub(crate) fn create_dispatcher_ptr() -> *mut IGameInputDispatcherObj {
    let inner = Arc::new(DispatcherInner::new());
    input_state()
        .lock()
        .unwrap()
        .dispatchers
        .push(Arc::clone(&inner));
    Box::into_raw(Box::new(IGameInputDispatcherObj {
        lp_vtbl: &GAME_INPUT_DISPATCHER_VTBL,
        ref_count: AtomicU32::new(1),
        inner,
    }))
}

pub(crate) unsafe fn release_dispatcher_ptr(this: *mut IGameInputDispatcherObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        let disp = Box::from_raw(this);
        input_state()
            .lock()
            .unwrap()
            .dispatchers
            .retain(|d| !Arc::ptr_eq(d, &disp.inner));
        return 0;
    }
    prev - 1
}

fn create_report_ptr(
    device_id: u32,
    report_id: u32,
    report_kind: u32,
    data: Vec<u8>,
) -> *mut IGameInputRawDeviceReportObj {
    let size = data.len() as u32;
    static DEFAULT_ITEMS: [GameInputRawDeviceReportItemInfo; 8] =
        [GameInputRawDeviceReportItemInfo {
            bit_offset: 0,
            bit_size: 8,
            logical_min: i64::MIN,
            logical_max: i64::MAX,
            physical_min: 0.0,
            physical_max: 0.0,
            flags: 0,
            collection: 0,
            item_id: 0,
            item_string: std::ptr::null(),
        }; 8];
    Box::into_raw(Box::new(IGameInputRawDeviceReportObj {
        lp_vtbl: &GAME_INPUT_RAW_DEVICE_REPORT_VTBL,
        ref_count: AtomicU32::new(1),
        device_id,
        info: GameInputRawDeviceReportInfo {
            kind: report_kind,
            id: report_id,
            size,
            item_count: DEFAULT_ITEMS.len() as u32,
            items: DEFAULT_ITEMS.as_ptr().cast(),
        },
        state: Mutex::new(ReportState {
            data,
            item_values: HashMap::new(),
        }),
    }))
}

unsafe fn release_report_ptr(this: *mut IGameInputRawDeviceReportObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(this));
        return 0;
    }
    prev - 1
}

fn create_effect_ptr(
    device_id: u32,
    motor_index: u32,
    params: GameInputForceFeedbackParams,
) -> *mut IGameInputForceFeedbackEffectObj {
    Box::into_raw(Box::new(IGameInputForceFeedbackEffectObj {
        lp_vtbl: &GAME_INPUT_FORCE_FEEDBACK_EFFECT_VTBL,
        ref_count: AtomicU32::new(1),
        device_id,
        motor_index,
        state: Mutex::new(EffectState {
            gain: 1.0,
            params,
            state: GAMEINPUT_FEEDBACK_EFFECT_STOPPED,
        }),
    }))
}

unsafe fn release_effect_ptr(this: *mut IGameInputForceFeedbackEffectObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(this));
        return 0;
    }
    prev - 1
}

// ============================================================================
// Callback invocation helpers (always called outside input_state().lock())
// ============================================================================

pub(crate) fn invoke_com_reading_callback(
    entry: ComReadingCallbackEntry,
    snapshot: Arc<ReadingSnapshot>,
    has_overrun: bool,
) {
    let Some(_guard) = entry.state.enter() else {
        return;
    };
    let reading_ptr = create_reading_ptr(snapshot);
    unsafe {
        (entry.cb)(
            entry.token,
            entry.context,
            reading_ptr.cast(),
            u8::from(has_overrun),
        );
        release_reading_ptr(reading_ptr);
    }
}

pub(crate) fn invoke_com_device_callback(
    entry: ComDeviceCallbackEntry,
    device_id: u32,
    timestamp_us: u64,
    current_status: u32,
    previous_status: u32,
) {
    let Some(_guard) = entry.state.enter() else {
        return;
    };
    let device_ptr = create_device_ptr(device_id);
    unsafe {
        (entry.cb)(
            entry.token,
            entry.context,
            device_ptr.cast(),
            timestamp_us,
            current_status,
            previous_status,
        );
        release_device_ptr(device_ptr);
    }
}

pub(crate) fn invoke_com_system_button_callback(
    entry: ComSystemButtonCallbackEntry,
    device_id: u32,
    timestamp_us: u64,
    current_buttons: u32,
    previous_buttons: u32,
) {
    let Some(_guard) = entry.state.enter() else {
        return;
    };
    let device_ptr = create_device_ptr(device_id);
    unsafe {
        (entry.cb)(
            entry.token,
            entry.context,
            device_ptr.cast(),
            timestamp_us,
            current_buttons,
            previous_buttons,
        );
        release_device_ptr(device_ptr);
    }
}

pub(crate) fn invoke_com_keyboard_layout_callback(
    entry: ComKeyboardLayoutCallbackEntry,
    device_id: u32,
    timestamp_us: u64,
    current_layout: u32,
    previous_layout: u32,
) {
    let Some(_guard) = entry.state.enter() else {
        return;
    };
    let device_ptr = create_device_ptr(device_id);
    unsafe {
        (entry.cb)(
            entry.token,
            entry.context,
            device_ptr.cast(),
            timestamp_us,
            current_layout,
            previous_layout,
        );
        release_device_ptr(device_ptr);
    }
}

pub(crate) unsafe fn dispatch_events_inner(
    this: *mut IGameInputDispatcherObj,
    quota_us: u64,
) -> (u32, bool) {
    let disp = &*this;
    let start_ns = monotonic_now_ns();
    let deadline_ns = if quota_us > 0 {
        start_ns.saturating_add(quota_us.saturating_mul(1000))
    } else {
        u64::MAX
    };
    let mut dispatched = 0u32;
    loop {
        let Some(ev) = disp.inner.pop_next() else {
            return (dispatched, false);
        };
        match ev {
            QueuedEvent::LegacyReading {
                entry,
                device_id,
                kind,
                timestamp_ns,
            } => {
                (entry.cb)(entry.token, entry.context, device_id, kind, timestamp_ns);
            }
            QueuedEvent::ComReading {
                entry,
                snapshot,
                has_overrun,
            } => {
                invoke_com_reading_callback(entry, snapshot, has_overrun);
            }
            QueuedEvent::ComDevice {
                entry,
                device_id,
                timestamp_us,
                current_status,
                previous_status,
            } => {
                invoke_com_device_callback(
                    entry,
                    device_id,
                    timestamp_us,
                    current_status,
                    previous_status,
                );
            }
            QueuedEvent::ComSystemButton {
                entry,
                device_id,
                timestamp_us,
                current_buttons,
                previous_buttons,
            } => {
                invoke_com_system_button_callback(
                    entry,
                    device_id,
                    timestamp_us,
                    current_buttons,
                    previous_buttons,
                );
            }
            QueuedEvent::ComKeyboardLayout {
                entry,
                device_id,
                timestamp_us,
                current_layout,
                previous_layout,
            } => {
                invoke_com_keyboard_layout_callback(
                    entry,
                    device_id,
                    timestamp_us,
                    current_layout,
                    previous_layout,
                );
            }
        }
        dispatched += 1;
        if monotonic_now_ns() >= deadline_ns {
            let more = !disp.inner.is_empty();
            return (dispatched, more);
        }
    }
}

fn decode_utf16_nul(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut units = Vec::new();
    unsafe {
        let mut cur = ptr;
        for _ in 0..512 {
            let u = *cur;
            if u == 0 {
                break;
            }
            units.push(u);
            cur = cur.add(1);
        }
    }
    String::from_utf16_lossy(&units)
}

unsafe fn device_filter_from_ptr(device: *mut IGameInputDeviceObj) -> (Option<u32>, u32) {
    if device.is_null() {
        return (None, GAMEINPUT_KIND_ANY);
    }
    if (*device).is_aggregate {
        let kind = input_state()
            .lock()
            .unwrap()
            .devices
            .get(&(*device).device_id)
            .map_or(GAMEINPUT_KIND_ANY, |r| r.aggregate_kind);
        (None, kind)
    } else {
        (Some((*device).device_id), GAMEINPUT_KIND_ANY)
    }
}

// ============================================================================
// IGameInput methods
// ============================================================================

unsafe extern "win64" fn gi_query_interface(
    this: *mut IGameInputObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if this.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IGAMEINPUT_V0 {
        gi_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    if id == IID_IGAMEINPUT_V1
        || id == IID_IGAMEINPUT_V2
        || id == IID_IGAMEINPUT_V3
        || id == IID_IGAMEINPUT_V3_1
        || id == IID_IGAMEINPUT_V4
    {
        gi_add_ref(this);
        *out_ppv = (&raw mut (*this).lp_vtbl_v3).cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn gi_add_ref(this: *mut IGameInputObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn gi_release(this: *mut IGameInputObj) -> u32 {
    release_game_input_ptr(this)
}

unsafe extern "win64" fn gi_get_current_timestamp(_this: *mut IGameInputObj) -> u64 {
    monotonic_now_us()
}

unsafe extern "win64" fn gi_get_current_reading(
    this: *mut IGameInputObj,
    input_kind: u32,
    device: *mut IGameInputDeviceObj,
    out_reading: *mut *mut IGameInputReadingObj,
) -> i32 {
    if this.is_null() || out_reading.is_null() {
        return E_POINTER;
    }
    *out_reading = std::ptr::null_mut();
    let (filter_dev, agg_mask) = device_filter_from_ptr(device);
    let agg_dev_id = if !device.is_null() && (*device).is_aggregate {
        Some((*device).device_id)
    } else {
        None
    };
    let effective_kind = input_kind & agg_mask;
    let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let best = if let Some(dev_id) = agg_dev_id {
        let Some(rec) = st.devices.get(&dev_id) else {
            return GAMEINPUT_E_DEVICE_NOT_FOUND;
        };
        if !rec.connected {
            return GAMEINPUT_E_DEVICE_DISCONNECTED;
        }
        let mut merged: Option<ReadingSnapshot> = None;
        let mut latest_seq = 0u64;
        let mut latest_ts = 0u64;
        for src in st
            .devices
            .values()
            .filter(|r| r.connected && !r.is_aggregate)
        {
            let Some(snap) = src
                .history
                .iter()
                .rev()
                .find(|s| (s.kind & effective_kind) != 0)
            else {
                continue;
            };
            if snap.sequence >= latest_seq {
                latest_seq = snap.sequence;
                latest_ts = snap.timestamp_us;
            }
            match merged.as_mut() {
                None => {
                    let mut m = (**snap).clone();
                    m.device_id = dev_id;
                    merged = Some(m);
                }
                Some(m) => {
                    m.kind |= snap.kind & effective_kind;
                    if let Some(sg) = snap.gamepad {
                        let mg = m.gamepad.get_or_insert_with(Default::default);
                        mg.buttons |= sg.buttons;
                        mg.left_trigger = mg.left_trigger.max(sg.left_trigger);
                        mg.right_trigger = mg.right_trigger.max(sg.right_trigger);
                        if sg.left_thumbstick_x.abs() > mg.left_thumbstick_x.abs() {
                            mg.left_thumbstick_x = sg.left_thumbstick_x;
                        }
                        if sg.left_thumbstick_y.abs() > mg.left_thumbstick_y.abs() {
                            mg.left_thumbstick_y = sg.left_thumbstick_y;
                        }
                        if sg.right_thumbstick_x.abs() > mg.right_thumbstick_x.abs() {
                            mg.right_thumbstick_x = sg.right_thumbstick_x;
                        }
                        if sg.right_thumbstick_y.abs() > mg.right_thumbstick_y.abs() {
                            mg.right_thumbstick_y = sg.right_thumbstick_y;
                        }
                    }
                    for k in &snap.keys {
                        if !m.keys.iter().any(|ek| ek.virtual_key == k.virtual_key) {
                            m.keys.push(*k);
                        }
                    }
                    if let Some(sm) = snap.mouse {
                        let mm = m.mouse.get_or_insert_with(Default::default);
                        mm.buttons |= sm.buttons;
                        mm.position_x = mm.position_x.saturating_add(sm.position_x);
                        mm.position_y = mm.position_y.saturating_add(sm.position_y);
                        mm.wheel_x = mm.wheel_x.saturating_add(sm.wheel_x);
                        mm.wheel_y = mm.wheel_y.saturating_add(sm.wheel_y);
                    }
                }
            }
        }
        if let Some(ref mut m) = merged {
            m.sequence = latest_seq;
            m.timestamp_us = latest_ts;
        }
        merged.map(Arc::new)
    } else if let Some(dev_id) = filter_dev {
        let Some(rec) = st.devices.get(&dev_id) else {
            return GAMEINPUT_E_DEVICE_NOT_FOUND;
        };
        if !rec.connected {
            return GAMEINPUT_E_DEVICE_DISCONNECTED;
        }
        rec.history
            .iter()
            .rev()
            .find(|s| (s.kind & effective_kind) != 0)
            .cloned()
    } else {
        st.devices
            .values()
            .filter(|r| r.connected && !r.is_aggregate)
            .filter_map(|r| {
                r.history
                    .iter()
                    .rev()
                    .find(|s| (s.kind & effective_kind) != 0)
            })
            .max_by_key(|s| s.sequence)
            .cloned()
    };
    let Some(snap) = best else {
        return GAMEINPUT_E_READING_NOT_FOUND;
    };
    *out_reading = create_reading_ptr(snap);
    S_OK
}

unsafe extern "win64" fn gi_get_next_reading(
    this: *mut IGameInputObj,
    reference_reading: *mut IGameInputReadingObj,
    input_kind: u32,
    device: *mut IGameInputDeviceObj,
    out_reading: *mut *mut IGameInputReadingObj,
) -> i32 {
    if this.is_null() || out_reading.is_null() {
        return E_POINTER;
    }
    *out_reading = std::ptr::null_mut();
    if reference_reading.is_null() {
        return E_INVALIDARG;
    }
    let ref_seq = (&*reference_reading).snapshot.sequence;
    let ref_dev = (&*reference_reading).snapshot.device_id;
    let (filter_dev, agg_mask) = device_filter_from_ptr(device);
    let effective_kind = input_kind & agg_mask;
    let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dev_id) = filter_dev {
        let Some(rec) = st.devices.get(&dev_id) else {
            return GAMEINPUT_E_DEVICE_NOT_FOUND;
        };
        if ref_dev == dev_id && ref_seq <= rec.evicted_before_seq {
            return GAMEINPUT_E_REFERENCE_READING_TOO_OLD;
        }
        let next = rec
            .history
            .iter()
            .find(|s| s.sequence > ref_seq && (s.kind & effective_kind) != 0)
            .cloned();
        let Some(snap) = next else {
            return GAMEINPUT_E_READING_NOT_FOUND;
        };
        *out_reading = create_reading_ptr(snap);
        return S_OK;
    }
    if let Some(rec) = st.devices.get(&ref_dev) {
        if ref_seq <= rec.evicted_before_seq {
            return GAMEINPUT_E_REFERENCE_READING_TOO_OLD;
        }
    }
    let next = st
        .devices
        .values()
        .filter(|r| !r.is_aggregate)
        .flat_map(|r| r.history.iter())
        .filter(|s| s.sequence > ref_seq && (s.kind & effective_kind) != 0)
        .min_by_key(|s| s.sequence)
        .cloned();
    let Some(snap) = next else {
        return GAMEINPUT_E_READING_NOT_FOUND;
    };
    *out_reading = create_reading_ptr(snap);
    S_OK
}

unsafe extern "win64" fn gi_get_previous_reading(
    this: *mut IGameInputObj,
    reference_reading: *mut IGameInputReadingObj,
    input_kind: u32,
    device: *mut IGameInputDeviceObj,
    out_reading: *mut *mut IGameInputReadingObj,
) -> i32 {
    if this.is_null() || out_reading.is_null() {
        return E_POINTER;
    }
    *out_reading = std::ptr::null_mut();
    if reference_reading.is_null() {
        return E_INVALIDARG;
    }
    let ref_seq = (&*reference_reading).snapshot.sequence;
    let ref_dev = (&*reference_reading).snapshot.device_id;
    let (filter_dev, agg_mask) = device_filter_from_ptr(device);
    let effective_kind = input_kind & agg_mask;
    let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dev_id) = filter_dev {
        let Some(rec) = st.devices.get(&dev_id) else {
            return GAMEINPUT_E_DEVICE_NOT_FOUND;
        };
        if ref_dev == dev_id && ref_seq <= rec.evicted_before_seq {
            return GAMEINPUT_E_REFERENCE_READING_TOO_OLD;
        }
        let prev = rec
            .history
            .iter()
            .rev()
            .find(|s| s.sequence < ref_seq && (s.kind & effective_kind) != 0)
            .cloned();
        let Some(snap) = prev else {
            return GAMEINPUT_E_READING_NOT_FOUND;
        };
        *out_reading = create_reading_ptr(snap);
        return S_OK;
    }
    if let Some(rec) = st.devices.get(&ref_dev) {
        if ref_seq <= rec.evicted_before_seq {
            return GAMEINPUT_E_REFERENCE_READING_TOO_OLD;
        }
    }
    let prev = st
        .devices
        .values()
        .filter(|r| !r.is_aggregate)
        .flat_map(|r| r.history.iter())
        .filter(|s| s.sequence < ref_seq && (s.kind & effective_kind) != 0)
        .max_by_key(|s| s.sequence)
        .cloned();
    let Some(snap) = prev else {
        return GAMEINPUT_E_READING_NOT_FOUND;
    };
    *out_reading = create_reading_ptr(snap);
    S_OK
}

unsafe extern "win64" fn gi_get_temporal_reading(
    this: *mut IGameInputObj,
    timestamp: u64,
    device: *mut IGameInputDeviceObj,
    out_reading: *mut *mut IGameInputReadingObj,
) -> i32 {
    if this.is_null() || out_reading.is_null() {
        return E_POINTER;
    }
    *out_reading = std::ptr::null_mut();
    let (filter_dev, agg_mask) = device_filter_from_ptr(device);
    let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let candidate = if let Some(dev_id) = filter_dev {
        let Some(rec) = st.devices.get(&dev_id) else {
            return GAMEINPUT_E_DEVICE_NOT_FOUND;
        };
        rec.history
            .iter()
            .rev()
            .find(|s| s.timestamp_us <= timestamp)
            .cloned()
    } else {
        st.devices
            .values()
            .filter(|r| !r.is_aggregate)
            .flat_map(|r| r.history.iter())
            .filter(|s| (s.kind & agg_mask) != 0 && s.timestamp_us <= timestamp)
            .max_by_key(|s| (s.timestamp_us, s.sequence))
            .cloned()
    };
    let Some(snap) = candidate else {
        return GAMEINPUT_E_READING_NOT_FOUND;
    };
    *out_reading = create_reading_ptr(snap);
    S_OK
}

unsafe extern "win64" fn gi_register_reading_callback(
    this: *mut IGameInputObj,
    device: *mut IGameInputDeviceObj,
    input_kind: u32,
    _analog_threshold: f32,
    context: *mut c_void,
    callback: Option<GameInputReadingCallback>,
    out_token: *mut u64,
) -> i32 {
    let Some(cb) = callback else {
        return E_INVALIDARG;
    };
    if this.is_null() || input_kind == 0 {
        return E_INVALIDARG;
    }
    let (device_filter, agg_mask) = device_filter_from_ptr(device);
    let kind_mask = input_kind & agg_mask;
    if kind_mask == 0 {
        return E_INVALIDARG;
    }
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let token = st.next_token;
    st.next_token += 1;
    st.com_reading_callbacks.push(ComReadingCallbackEntry {
        token,
        device_filter,
        kind_mask,
        context,
        cb,
        state: CallbackState::new(),
    });
    if !out_token.is_null() {
        *out_token = token;
    }
    S_OK
}

unsafe extern "win64" fn gi_register_device_callback(
    this: *mut IGameInputObj,
    device: *mut IGameInputDeviceObj,
    input_kind: u32,
    status_filter: u32,
    enumeration_kind: u32,
    context: *mut c_void,
    callback: Option<GameInputDeviceCallback>,
    out_token: *mut u64,
) -> i32 {
    let Some(cb) = callback else {
        return E_INVALIDARG;
    };
    if this.is_null() {
        return E_INVALIDARG;
    }
    let (device_filter, agg_mask) = device_filter_from_ptr(device);
    let base_kind = if input_kind == 0 {
        GAMEINPUT_KIND_ANY
    } else {
        input_kind
    };
    let kind_mask = base_kind & agg_mask;
    let (entry, initial_devices, dispatchers) = {
        let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        let token = st.next_token;
        st.next_token += 1;
        let entry = ComDeviceCallbackEntry {
            token,
            device_filter,
            kind_mask,
            status_filter,
            context,
            cb,
            state: CallbackState::new(),
        };
        st.com_device_callbacks.push(entry.clone());
        let initial: Vec<(u32, u32)> = if enumeration_kind != GAMEINPUT_NO_ENUMERATION {
            st.devices
                .values()
                .filter(|r| {
                    !r.is_aggregate
                        && r.connected
                        && device_filter.is_none_or(|f| f == r.info.device_id)
                        && (entry.kind_mask & r.com_supported_input) != 0
                        && (status_filter == GAMEINPUT_DEVICE_ANY_STATUS
                            || (r.status & status_filter) != 0)
                })
                .map(|r| (r.info.device_id, r.status))
                .collect()
        } else {
            Vec::new()
        };
        (entry, initial, st.dispatchers.clone())
    };
    if !out_token.is_null() {
        *out_token = entry.token;
    }
    let ts = monotonic_now_us();
    if enumeration_kind == GAMEINPUT_ASYNC_ENUMERATION {
        if let Some(disp) = dispatchers.into_iter().next() {
            for &(dev_id, status) in &initial_devices {
                disp.push_event(QueuedEvent::ComDevice {
                    entry: entry.clone(),
                    device_id: dev_id,
                    timestamp_us: ts,
                    current_status: status,
                    previous_status: GAMEINPUT_DEVICE_NO_STATUS,
                });
            }
            return S_OK;
        }
    }
    for (dev_id, status) in initial_devices {
        invoke_com_device_callback(
            entry.clone(),
            dev_id,
            ts,
            status,
            GAMEINPUT_DEVICE_NO_STATUS,
        );
    }
    S_OK
}

unsafe extern "win64" fn gi_register_system_button_callback(
    this: *mut IGameInputObj,
    device: *mut IGameInputDeviceObj,
    button_filter: u32,
    context: *mut c_void,
    callback: Option<GameInputSystemButtonCallback>,
    out_token: *mut u64,
) -> i32 {
    let Some(cb) = callback else {
        return E_INVALIDARG;
    };
    if this.is_null() {
        return E_INVALIDARG;
    }
    let (device_filter, _agg_mask) = device_filter_from_ptr(device);
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let token = st.next_token;
    st.next_token += 1;
    st.com_system_button_callbacks
        .push(ComSystemButtonCallbackEntry {
            token,
            device_filter,
            button_filter,
            context,
            cb,
            state: CallbackState::new(),
        });
    if !out_token.is_null() {
        *out_token = token;
    }
    S_OK
}

unsafe extern "win64" fn gi_register_keyboard_layout_callback(
    this: *mut IGameInputObj,
    device: *mut IGameInputDeviceObj,
    context: *mut c_void,
    callback: Option<GameInputKeyboardLayoutCallback>,
    out_token: *mut u64,
) -> i32 {
    let Some(cb) = callback else {
        return E_INVALIDARG;
    };
    if this.is_null() {
        return E_INVALIDARG;
    }
    let (device_filter, _agg_mask) = device_filter_from_ptr(device);
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let token = st.next_token;
    st.next_token += 1;
    st.com_keyboard_layout_callbacks
        .push(ComKeyboardLayoutCallbackEntry {
            token,
            device_filter,
            context,
            cb,
            state: CallbackState::new(),
        });
    if !out_token.is_null() {
        *out_token = token;
    }
    S_OK
}

unsafe extern "win64" fn gi_stop_callback(_this: *mut IGameInputObj, token: u64) {
    let dispatchers = {
        let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        for e in &st.com_reading_callbacks {
            if e.token == token {
                e.state.stop();
            }
        }
        for e in &st.com_device_callbacks {
            if e.token == token {
                e.state.stop();
            }
        }
        for e in &st.com_system_button_callbacks {
            if e.token == token {
                e.state.stop();
            }
        }
        for e in &st.com_keyboard_layout_callbacks {
            if e.token == token {
                e.state.stop();
            }
        }
        st.dispatchers.clone()
    };
    for disp in dispatchers {
        disp.purge_token(token);
    }
}

unsafe extern "win64" fn gi_unregister_callback(
    _this: *mut IGameInputObj,
    token: u64,
    timeout_us: u64,
) -> u8 {
    let (removed, states, dispatchers) = {
        let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        let mut removed = false;
        let mut states: Vec<Arc<CallbackState>> = Vec::new();
        let before = st.callbacks.len();
        st.callbacks.retain(|e| e.token != token);
        removed |= st.callbacks.len() != before;
        let before = st.reading_callbacks.len();
        st.reading_callbacks.retain(|e| e.token != token);
        removed |= st.reading_callbacks.len() != before;
        st.com_reading_callbacks.retain(|e| {
            if e.token == token {
                e.state.stop();
                states.push(Arc::clone(&e.state));
                removed = true;
                false
            } else {
                true
            }
        });
        st.com_device_callbacks.retain(|e| {
            if e.token == token {
                e.state.stop();
                states.push(Arc::clone(&e.state));
                removed = true;
                false
            } else {
                true
            }
        });
        st.com_system_button_callbacks.retain(|e| {
            if e.token == token {
                e.state.stop();
                states.push(Arc::clone(&e.state));
                removed = true;
                false
            } else {
                true
            }
        });
        st.com_keyboard_layout_callbacks.retain(|e| {
            if e.token == token {
                e.state.stop();
                states.push(Arc::clone(&e.state));
                removed = true;
                false
            } else {
                true
            }
        });
        (removed, states, st.dispatchers.clone())
    };
    for disp in dispatchers {
        disp.purge_token(token);
    }
    if !removed {
        return 0;
    }
    for s in states {
        if !s.wait_idle(timeout_us) {
            return 0;
        }
    }
    1
}

unsafe extern "win64" fn gi_create_dispatcher(
    this: *mut IGameInputObj,
    out_dispatcher: *mut *mut IGameInputDispatcherObj,
) -> i32 {
    if this.is_null() || out_dispatcher.is_null() {
        return E_POINTER;
    }
    *out_dispatcher = create_dispatcher_ptr();
    S_OK
}

unsafe extern "win64" fn gi_create_aggregate_device(
    this: *mut IGameInputObj,
    input_kind: u32,
    out_device: *mut *mut IGameInputDeviceObj,
) -> i32 {
    if this.is_null() || out_device.is_null() {
        return E_POINTER;
    }
    *out_device = std::ptr::null_mut();
    if input_kind == GAMEINPUT_KIND_UNKNOWN {
        return E_INVALIDARG;
    }
    let id = {
        let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        let id = st.next_device_id;
        st.next_device_id += 1;
        let mut info = KraitGameInputDeviceInfo {
            device_id: id,
            supported_kinds: crate::legacy_kind_from_com_kind(input_kind),
            vendor_id: 0x045E,
            product_id: 0x0000,
            connected: 1,
            ..Default::default()
        };
        copy_c_string(&mut info.display_name, "Krait Aggregate Input Device");
        st.devices.insert(
            id,
            DeviceRecord {
                info_version: 1,
                connected: true,
                is_aggregate: true,
                aggregate_kind: input_kind,
                info,
                app_local_id: make_app_local_id(id),
                status: GAMEINPUT_DEVICE_CONNECTED | GAMEINPUT_DEVICE_INPUT_ENABLED,
                family: GAMEINPUT_FAMILY_AGGREGATE,
                capabilities: GAMEINPUT_DEVICE_CAPABILITY_NONE,
                com_supported_input: input_kind,
                supported_rumble_motors: GAMEINPUT_RUMBLE_NONE,
                supported_system_buttons: GAMEINPUT_SYSTEM_BUTTON_NONE,
                battery: GameInputBatteryState {
                    status: GAMEINPUT_BATTERY_NOT_PRESENT,
                    ..Default::default()
                },
                state: Default::default(),
                kb_state: Default::default(),
                mouse_state: Default::default(),
                rumble: Default::default(),
                motor_gains: [0.0; GAMEINPUT_FEEDBACK_MOTOR_COUNT],
                motor_powered: [false; GAMEINPUT_FEEDBACK_MOTOR_COUNT],
                haptic: [GameInputHapticFeedbackParams::default(); GAMEINPUT_FEEDBACK_MOTOR_COUNT],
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
    *out_device = create_device_ptr(id);
    S_OK
}

unsafe extern "win64" fn gi_find_device_from_id(
    this: *mut IGameInputObj,
    value: *const AppLocalDeviceId,
    out_device: *mut *mut IGameInputDeviceObj,
) -> i32 {
    if this.is_null() || value.is_null() || out_device.is_null() {
        return E_POINTER;
    }
    *out_device = std::ptr::null_mut();
    let target = *value;
    let found = {
        let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        st.devices
            .values()
            .find(|r| r.connected && r.app_local_id == target)
            .map(|r| r.info.device_id)
    };
    let Some(dev_id) = found else {
        return GAMEINPUT_E_DEVICE_NOT_FOUND;
    };
    *out_device = create_device_ptr(dev_id);
    S_OK
}

unsafe extern "win64" fn gi_find_device_from_object(
    this: *mut IGameInputObj,
    value: *mut c_void,
    out_device: *mut *mut IGameInputDeviceObj,
) -> i32 {
    if this.is_null() || out_device.is_null() {
        return E_POINTER;
    }
    *out_device = std::ptr::null_mut();
    if value.is_null() {
        return GAMEINPUT_E_DEVICE_NOT_FOUND;
    }
    let dev_id = {
        let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        let Some(&id) = st.live_device_objects.get(&(value as usize)) else {
            return GAMEINPUT_E_DEVICE_NOT_FOUND;
        };
        if !st.devices.contains_key(&id) {
            return GAMEINPUT_E_DEVICE_NOT_FOUND;
        }
        id
    };
    *out_device = create_device_ptr(dev_id);
    S_OK
}

unsafe extern "win64" fn gi_find_device_from_platform_handle(
    this: *mut IGameInputObj,
    value: *mut c_void,
    out_device: *mut *mut IGameInputDeviceObj,
) -> i32 {
    if this.is_null() || out_device.is_null() {
        return E_POINTER;
    }
    *out_device = std::ptr::null_mut();
    let dev_id = value as usize as u32;
    if dev_id == 0 {
        return GAMEINPUT_E_DEVICE_NOT_FOUND;
    }
    let exists = input_state()
        .lock()
        .unwrap()
        .devices
        .get(&dev_id)
        .is_some_and(|r| r.connected);
    if !exists {
        return GAMEINPUT_E_DEVICE_NOT_FOUND;
    }
    *out_device = create_device_ptr(dev_id);
    S_OK
}

unsafe extern "win64" fn gi_find_device_from_platform_string(
    this: *mut IGameInputObj,
    value: *const u16,
    out_device: *mut *mut IGameInputDeviceObj,
) -> i32 {
    if this.is_null() || value.is_null() || out_device.is_null() {
        return E_POINTER;
    }
    *out_device = std::ptr::null_mut();
    let query = decode_utf16_nul(value).to_ascii_lowercase();
    if query.is_empty() {
        return GAMEINPUT_E_DEVICE_NOT_FOUND;
    }
    let found = {
        let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        st.devices
            .values()
            .find(|r| {
                if !r.connected {
                    return false;
                }
                let uri = format!("krait://device/{}", r.info.device_id);
                let name = c_char_slice_to_string(&r.info.display_name).to_ascii_lowercase();
                query == uri || query == name
            })
            .map(|r| r.info.device_id)
    };
    let Some(dev_id) = found else {
        return GAMEINPUT_E_DEVICE_NOT_FOUND;
    };
    *out_device = create_device_ptr(dev_id);
    S_OK
}

unsafe extern "win64" fn gi_enable_oem_device_support(
    this: *mut IGameInputObj,
    vendor_id: u16,
    product_id: u16,
    interface_number: u8,
    collection_number: u8,
) -> i32 {
    if this.is_null() {
        return E_POINTER;
    }
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let entry = (vendor_id, product_id, interface_number, collection_number);
    if !st.oem_devices.contains(&entry) {
        st.oem_devices.push(entry);
    }
    S_OK
}

unsafe extern "win64" fn gi_set_focus_policy(_this: *mut IGameInputObj, policy: u32) {
    input_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .focus_policy = policy;
}

static GAME_INPUT_VTBL: IGameInputVtbl = IGameInputVtbl {
    QueryInterface: gi_query_interface,
    AddRef: gi_add_ref,
    Release: gi_release,
    GetCurrentTimestamp: gi_get_current_timestamp,
    GetCurrentReading: gi_get_current_reading,
    GetNextReading: gi_get_next_reading,
    GetPreviousReading: gi_get_previous_reading,
    GetTemporalReading: gi_get_temporal_reading,
    RegisterReadingCallback: gi_register_reading_callback,
    RegisterDeviceCallback: gi_register_device_callback,
    RegisterSystemButtonCallback: gi_register_system_button_callback,
    RegisterKeyboardLayoutCallback: gi_register_keyboard_layout_callback,
    StopCallback: gi_stop_callback,
    UnregisterCallback: gi_unregister_callback,
    CreateDispatcher: gi_create_dispatcher,
    CreateAggregateDevice: gi_create_aggregate_device,
    FindDeviceFromId: gi_find_device_from_id,
    FindDeviceFromObject: gi_find_device_from_object,
    FindDeviceFromPlatformHandle: gi_find_device_from_platform_handle,
    FindDeviceFromPlatformString: gi_find_device_from_platform_string,
    EnableOemDeviceSupport: gi_enable_oem_device_support,
    SetFocusPolicy: gi_set_focus_policy,
};

// ============================================================================
// IGameInputDevice methods
// ============================================================================

unsafe extern "win64" fn dev_query_interface(
    this: *mut IGameInputDeviceObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if this.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IGAMEINPUT_DEVICE || id == IID_IGAMEINPUT_DEVICE_V1 {
        dev_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn dev_add_ref(this: *mut IGameInputDeviceObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn dev_release(this: *mut IGameInputDeviceObj) -> u32 {
    release_device_ptr(this)
}

unsafe extern "win64" fn dev_get_device_info(
    this: *mut IGameInputDeviceObj,
) -> *const GameInputDeviceInfo {
    if this.is_null() {
        return std::ptr::null();
    }
    let mut cache = (*this)
        .backing_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(rec) = input_state()
        .lock()
        .unwrap()
        .devices
        .get(&(*this).device_id)
    {
        if cache.current.is_null() || rec.info_version != cache.version {
            let prev = cache.current;
            if !prev.is_null() {
                cache.retained.push(prev);
            }
            cache.current = build_device_info_backing(rec);
            cache.version = rec.info_version;
        }
    }
    let ptr = cache.current;
    if ptr.is_null() {
        std::ptr::null()
    } else {
        &raw const (*ptr).info
    }
}

unsafe extern "win64" fn dev_get_device_status(this: *mut IGameInputDeviceObj) -> u32 {
    if this.is_null() {
        return GAMEINPUT_DEVICE_NO_STATUS;
    }
    input_state()
        .lock()
        .unwrap()
        .devices
        .get(&(*this).device_id)
        .map_or(GAMEINPUT_DEVICE_NO_STATUS, |r| r.status)
}

unsafe extern "win64" fn dev_get_battery_state(
    this: *mut IGameInputDeviceObj,
    out_state: *mut GameInputBatteryState,
) {
    if this.is_null() || out_state.is_null() {
        return;
    }
    *out_state = input_state()
        .lock()
        .unwrap()
        .devices
        .get(&(*this).device_id)
        .map_or_else(GameInputBatteryState::default, |r| r.battery);
}

unsafe extern "win64" fn dev_create_force_feedback_effect(
    this: *mut IGameInputDeviceObj,
    motor_index: u32,
    params: *const GameInputForceFeedbackParams,
    out_effect: *mut *mut IGameInputForceFeedbackEffectObj,
) -> i32 {
    if this.is_null() || params.is_null() || out_effect.is_null() {
        return E_POINTER;
    }
    *out_effect = std::ptr::null_mut();
    if (*this).is_aggregate {
        return GAMEINPUT_E_AGGREGATE_OPERATION_NOT_SUPPORTED;
    }
    if motor_index as usize >= GAMEINPUT_FEEDBACK_MOTOR_COUNT {
        return GAMEINPUT_E_FEEDBACK_NOT_SUPPORTED;
    }
    let exists = input_state()
        .lock()
        .unwrap()
        .devices
        .contains_key(&(*this).device_id);
    if !exists {
        return GAMEINPUT_E_DEVICE_NOT_FOUND;
    }
    *out_effect = create_effect_ptr((*this).device_id, motor_index, *params);
    S_OK
}

unsafe extern "win64" fn dev_is_ff_motor_powered_on(
    this: *mut IGameInputDeviceObj,
    motor_index: u32,
) -> u8 {
    if this.is_null()
        || (*this).is_aggregate
        || motor_index as usize >= GAMEINPUT_FEEDBACK_MOTOR_COUNT
    {
        return 0;
    }
    input_state()
        .lock()
        .unwrap()
        .devices
        .get(&(*this).device_id)
        .is_some_and(|r| r.connected && r.motor_powered[motor_index as usize])
        .into()
}

unsafe extern "win64" fn dev_set_ff_motor_gain(
    this: *mut IGameInputDeviceObj,
    motor_index: u32,
    gain: f32,
) {
    if this.is_null()
        || (*this).is_aggregate
        || motor_index as usize >= GAMEINPUT_FEEDBACK_MOTOR_COUNT
    {
        return;
    }
    if let Some(rec) = input_state()
        .lock()
        .unwrap()
        .devices
        .get_mut(&(*this).device_id)
    {
        rec.motor_gains[motor_index as usize] = clamp_unit(gain);
    }
}

unsafe extern "win64" fn dev_set_haptic_motor_state(
    this: *mut IGameInputDeviceObj,
    motor_index: u32,
    params: *const GameInputHapticFeedbackParams,
) -> i32 {
    if this.is_null() {
        return E_POINTER;
    }
    if (*this).is_aggregate {
        return GAMEINPUT_E_AGGREGATE_OPERATION_NOT_SUPPORTED;
    }
    if motor_index as usize >= GAMEINPUT_FEEDBACK_MOTOR_COUNT {
        return GAMEINPUT_E_HAPTIC_INFO_NOT_FOUND;
    }
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(rec) = st.devices.get_mut(&(*this).device_id) else {
        return GAMEINPUT_E_DEVICE_NOT_FOUND;
    };
    rec.haptic[motor_index as usize] = if params.is_null() {
        GameInputHapticFeedbackParams::default()
    } else {
        *params
    };
    S_OK
}

unsafe extern "win64" fn dev_set_rumble_state(
    this: *mut IGameInputDeviceObj,
    params: *const GameInputRumbleParams,
) {
    if this.is_null() || (*this).is_aggregate {
        return;
    }
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(rec) = st.devices.get_mut(&(*this).device_id) else {
        return;
    };
    if params.is_null() {
        rec.rumble = KraitRumbleParams::default();
    } else {
        let p = *params;
        rec.rumble = KraitRumbleParams {
            low_frequency: clamp_unit(p.low_frequency),
            high_frequency: clamp_unit(p.high_frequency),
            left_trigger: clamp_unit(p.left_trigger),
            right_trigger: clamp_unit(p.right_trigger),
        };
    }
}

unsafe extern "win64" fn dev_set_input_sync_state(this: *mut IGameInputDeviceObj, enabled: u8) {
    if this.is_null() || (*this).is_aggregate {
        return;
    }
    if let Some(rec) = input_state()
        .lock()
        .unwrap()
        .devices
        .get_mut(&(*this).device_id)
    {
        rec.input_sync_enabled = enabled != 0;
        if enabled != 0 {
            rec.status |= GAMEINPUT_DEVICE_SYNCHRONIZED;
        } else {
            rec.status &= !GAMEINPUT_DEVICE_SYNCHRONIZED;
        }
    }
}

unsafe extern "win64" fn dev_send_input_sync_hint(this: *mut IGameInputDeviceObj) {
    if this.is_null() || (*this).is_aggregate {
        return;
    }
    if let Some(rec) = input_state()
        .lock()
        .unwrap()
        .devices
        .get_mut(&(*this).device_id)
    {
        rec.sync_hint_count += 1;
    }
}

unsafe extern "win64" fn dev_power_off(this: *mut IGameInputDeviceObj) {
    if this.is_null() || (*this).is_aggregate {
        return;
    }
    let dev_id = (*this).device_id;
    let prev = {
        let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        let Some(rec) = st.devices.get_mut(&dev_id) else {
            return;
        };
        let prev = rec.status;
        rec.connected = false;
        rec.info.connected = 0;
        rec.status = GAMEINPUT_DEVICE_NO_STATUS;
        rec.info_version = rec.info_version.wrapping_add(1);
        prev
    };
    notify_device_status_change(dev_id, GAMEINPUT_DEVICE_NO_STATUS, prev);
}

unsafe extern "win64" fn dev_create_raw_device_report(
    this: *mut IGameInputDeviceObj,
    report_id: u32,
    report_kind: u32,
    out_report: *mut *mut IGameInputRawDeviceReportObj,
) -> i32 {
    if this.is_null() || out_report.is_null() {
        return E_POINTER;
    }
    *out_report = std::ptr::null_mut();
    if (*this).is_aggregate {
        return GAMEINPUT_E_AGGREGATE_OPERATION_NOT_SUPPORTED;
    }
    let data = if report_kind == GAMEINPUT_RAW_DEVICE_REPORT_FEATURE {
        input_state()
            .lock()
            .unwrap()
            .devices
            .get(&(*this).device_id)
            .and_then(|r| r.feature_reports.get(&report_id).cloned())
            .unwrap_or_else(|| vec![0u8; 64])
    } else {
        vec![0u8; 64]
    };
    *out_report = create_report_ptr((*this).device_id, report_id, report_kind, data);
    S_OK
}

unsafe extern "win64" fn dev_get_raw_device_feature(
    this: *mut IGameInputDeviceObj,
    report_id: u32,
    out_report: *mut *mut IGameInputRawDeviceReportObj,
) -> i32 {
    if this.is_null() || out_report.is_null() {
        return E_POINTER;
    }
    *out_report = std::ptr::null_mut();
    if (*this).is_aggregate {
        return GAMEINPUT_E_AGGREGATE_OPERATION_NOT_SUPPORTED;
    }
    let data = {
        let st = input_state().lock().unwrap_or_else(|e| e.into_inner());
        let Some(rec) = st.devices.get(&(*this).device_id) else {
            return GAMEINPUT_E_DEVICE_NOT_FOUND;
        };
        rec.feature_reports
            .get(&report_id)
            .cloned()
            .unwrap_or_else(|| vec![0u8; 64])
    };
    *out_report = create_report_ptr(
        (*this).device_id,
        report_id,
        GAMEINPUT_RAW_DEVICE_REPORT_FEATURE,
        data,
    );
    S_OK
}

unsafe extern "win64" fn dev_set_raw_device_feature(
    this: *mut IGameInputDeviceObj,
    report: *mut IGameInputRawDeviceReportObj,
) -> i32 {
    if this.is_null() || report.is_null() {
        return E_POINTER;
    }
    if (*this).is_aggregate {
        return GAMEINPUT_E_AGGREGATE_OPERATION_NOT_SUPPORTED;
    }
    let data = (*report)
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .data
        .clone();
    let report_id = (*report).info.id;
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(rec) = st.devices.get_mut(&(*this).device_id) else {
        return GAMEINPUT_E_DEVICE_NOT_FOUND;
    };
    rec.feature_reports.insert(report_id, data);
    S_OK
}

unsafe extern "win64" fn dev_send_raw_device_output(
    this: *mut IGameInputDeviceObj,
    report: *mut IGameInputRawDeviceReportObj,
) -> i32 {
    if this.is_null() || report.is_null() {
        return E_POINTER;
    }
    if (*this).is_aggregate {
        return GAMEINPUT_E_AGGREGATE_OPERATION_NOT_SUPPORTED;
    }
    let data = (*report)
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .data
        .clone();
    let report_id = (*report).info.id;
    let mut st = input_state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(rec) = st.devices.get_mut(&(*this).device_id) else {
        return GAMEINPUT_E_DEVICE_NOT_FOUND;
    };
    rec.last_output_reports.insert(report_id, data);
    S_OK
}

unsafe extern "win64" fn dev_get_pnp_path(
    this: *mut IGameInputDeviceObj,
    buf_size: u32,
    out_buf: *mut u8,
) -> i32 {
    if this.is_null() || out_buf.is_null() || buf_size == 0 {
        return E_INVALIDARG;
    }
    let id = (*this).device_id;
    let path = format!("\\\\?\\HID#VID_045E&PID_0B12#{id:04}");
    let bytes = path.as_bytes();
    if bytes.len() + 1 > buf_size as usize {
        return E_INVALIDARG;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
    *out_buf.add(bytes.len()) = 0;
    S_OK
}

static GAME_INPUT_DEVICE_VTBL: IGameInputDeviceVtbl = IGameInputDeviceVtbl {
    QueryInterface: dev_query_interface,
    AddRef: dev_add_ref,
    Release: dev_release,
    GetDeviceInfo: dev_get_device_info,
    GetDeviceStatus: dev_get_device_status,
    GetBatteryState: dev_get_battery_state,
    CreateForceFeedbackEffect: dev_create_force_feedback_effect,
    IsForceFeedbackMotorPoweredOn: dev_is_ff_motor_powered_on,
    SetForceFeedbackMotorGain: dev_set_ff_motor_gain,
    SetHapticMotorState: dev_set_haptic_motor_state,
    SetRumbleState: dev_set_rumble_state,
    SetInputSynchronizationState: dev_set_input_sync_state,
    SendInputSynchronizationHint: dev_send_input_sync_hint,
    PowerOff: dev_power_off,
    CreateRawDeviceReport: dev_create_raw_device_report,
    GetRawDeviceFeature: dev_get_raw_device_feature,
    SetRawDeviceFeature: dev_set_raw_device_feature,
    SendRawDeviceOutput: dev_send_raw_device_output,
    GetPnpPath: dev_get_pnp_path,
};

// ============================================================================
// IGameInputReading methods
// ============================================================================

unsafe extern "win64" fn rd_query_interface(
    this: *mut IGameInputReadingObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if this.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IGAMEINPUT_READING || id == IID_IGAMEINPUT_READING_V1 {
        rd_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn rd_add_ref(this: *mut IGameInputReadingObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn rd_release(this: *mut IGameInputReadingObj) -> u32 {
    release_reading_ptr(this)
}

unsafe extern "win64" fn rd_get_input_kind(this: *mut IGameInputReadingObj) -> u32 {
    if this.is_null() {
        return GAMEINPUT_KIND_UNKNOWN;
    }
    (&*this).snapshot.kind
}

unsafe extern "win64" fn rd_get_sequence_number(
    this: *mut IGameInputReadingObj,
    input_kind: u32,
) -> u64 {
    if this.is_null() || ((&*this).snapshot.kind & input_kind) == 0 {
        return 0;
    }
    (&*this).snapshot.sequence
}

unsafe extern "win64" fn rd_get_timestamp(this: *mut IGameInputReadingObj) -> u64 {
    if this.is_null() {
        return 0;
    }
    (&*this).snapshot.timestamp_us
}

unsafe extern "win64" fn rd_get_device(
    this: *mut IGameInputReadingObj,
    out_device: *mut *mut IGameInputDeviceObj,
) {
    if this.is_null() || out_device.is_null() {
        return;
    }
    *out_device = create_device_ptr((&*this).snapshot.device_id);
}

unsafe extern "win64" fn rd_get_raw_report(
    this: *mut IGameInputReadingObj,
    out_report: *mut *mut IGameInputRawDeviceReportObj,
) -> u8 {
    if this.is_null() || out_report.is_null() {
        return 0;
    }
    *out_report = std::ptr::null_mut();
    let Some(ref rep) = (&*this).snapshot.raw_report else {
        return 0;
    };
    *out_report = create_report_ptr(
        (&*this).snapshot.device_id,
        rep.id,
        rep.kind,
        rep.data.clone(),
    );
    1
}

unsafe extern "win64" fn rd_get_controller_axis_count(this: *mut IGameInputReadingObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (&*this).snapshot.controller_axes.len() as u32
}

unsafe extern "win64" fn rd_get_controller_axis_state(
    this: *mut IGameInputReadingObj,
    state_array_count: u32,
    state_array: *mut f32,
) -> u32 {
    if this.is_null() || state_array.is_null() || state_array_count == 0 {
        return 0;
    }
    let src = &(&*this).snapshot.controller_axes;
    let n = src.len().min(state_array_count as usize);
    std::ptr::copy_nonoverlapping(src.as_ptr(), state_array, n);
    n as u32
}

unsafe extern "win64" fn rd_get_controller_button_count(this: *mut IGameInputReadingObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (&*this).snapshot.controller_buttons.len() as u32
}

unsafe extern "win64" fn rd_get_controller_button_state(
    this: *mut IGameInputReadingObj,
    state_array_count: u32,
    state_array: *mut u8,
) -> u32 {
    if this.is_null() || state_array.is_null() || state_array_count == 0 {
        return 0;
    }
    let src = &(&*this).snapshot.controller_buttons;
    let n = src.len().min(state_array_count as usize);
    std::ptr::copy_nonoverlapping(src.as_ptr(), state_array, n);
    n as u32
}

unsafe extern "win64" fn rd_get_controller_switch_count(this: *mut IGameInputReadingObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (&*this).snapshot.controller_switches.len() as u32
}

unsafe extern "win64" fn rd_get_controller_switch_state(
    this: *mut IGameInputReadingObj,
    state_array_count: u32,
    state_array: *mut i32,
) -> u32 {
    if this.is_null() || state_array.is_null() || state_array_count == 0 {
        return 0;
    }
    let src = &(&*this).snapshot.controller_switches;
    let n = src.len().min(state_array_count as usize);
    std::ptr::copy_nonoverlapping(src.as_ptr(), state_array, n);
    n as u32
}

unsafe extern "win64" fn rd_get_key_count(this: *mut IGameInputReadingObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (&*this).snapshot.keys.len() as u32
}

unsafe extern "win64" fn rd_get_key_state(
    this: *mut IGameInputReadingObj,
    state_array_count: u32,
    state_array: *mut GameInputKeyState,
) -> u32 {
    if this.is_null() || state_array.is_null() || state_array_count == 0 {
        return 0;
    }
    let src = &(&*this).snapshot.keys;
    let n = src.len().min(state_array_count as usize);
    std::ptr::copy_nonoverlapping(src.as_ptr(), state_array, n);
    n as u32
}

unsafe extern "win64" fn rd_get_mouse_state(
    this: *mut IGameInputReadingObj,
    out_state: *mut GameInputMouseState,
) -> u8 {
    if this.is_null() || out_state.is_null() {
        return 0;
    }
    let Some(state) = (&*this).snapshot.mouse else {
        return 0;
    };
    *out_state = state;
    1
}

unsafe extern "win64" fn rd_get_touch_count(this: *mut IGameInputReadingObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (&*this).snapshot.touches.len() as u32
}

unsafe extern "win64" fn rd_get_touch_state(
    this: *mut IGameInputReadingObj,
    state_array_count: u32,
    state_array: *mut GameInputTouchState,
) -> u32 {
    if this.is_null() || state_array.is_null() || state_array_count == 0 {
        return 0;
    }
    let src = &(&*this).snapshot.touches;
    let n = src.len().min(state_array_count as usize);
    std::ptr::copy_nonoverlapping(src.as_ptr(), state_array, n);
    n as u32
}

unsafe extern "win64" fn rd_get_motion_state(
    this: *mut IGameInputReadingObj,
    out_state: *mut GameInputMotionState,
) -> u8 {
    if this.is_null() || out_state.is_null() {
        return 0;
    }
    let Some(state) = (&*this).snapshot.motion else {
        return 0;
    };
    *out_state = state;
    1
}

unsafe extern "win64" fn rd_get_arcade_stick_state(
    this: *mut IGameInputReadingObj,
    out_state: *mut GameInputArcadeStickState,
) -> u8 {
    if this.is_null() || out_state.is_null() {
        return 0;
    }
    let Some(state) = (&*this).snapshot.arcade_stick else {
        return 0;
    };
    *out_state = state;
    1
}

unsafe extern "win64" fn rd_get_flight_stick_state(
    this: *mut IGameInputReadingObj,
    out_state: *mut GameInputFlightStickState,
) -> u8 {
    if this.is_null() || out_state.is_null() {
        return 0;
    }
    let Some(state) = (&*this).snapshot.flight_stick else {
        return 0;
    };
    *out_state = state;
    1
}

unsafe extern "win64" fn rd_get_gamepad_state(
    this: *mut IGameInputReadingObj,
    out_state: *mut GameInputGamepadState,
) -> u8 {
    if this.is_null() || out_state.is_null() {
        return 0;
    }
    let Some(state) = (&*this).snapshot.gamepad else {
        return 0;
    };
    *out_state = state;
    1
}

unsafe extern "win64" fn rd_get_racing_wheel_state(
    this: *mut IGameInputReadingObj,
    out_state: *mut GameInputRacingWheelState,
) -> u8 {
    if this.is_null() || out_state.is_null() {
        return 0;
    }
    let Some(state) = (&*this).snapshot.racing_wheel else {
        return 0;
    };
    *out_state = state;
    1
}

unsafe extern "win64" fn rd_get_ui_navigation_state(
    this: *mut IGameInputReadingObj,
    out_state: *mut GameInputUiNavigationState,
) -> u8 {
    if this.is_null() || out_state.is_null() {
        return 0;
    }
    let Some(state) = (&*this).snapshot.ui_navigation else {
        return 0;
    };
    *out_state = state;
    1
}

unsafe extern "win64" fn rd_get_sensors_state(
    this: *mut IGameInputReadingObj,
    out_state: *mut GameInputSensorsState,
) -> u8 {
    if this.is_null() || out_state.is_null() {
        return 0;
    }
    let Some(state) = (&*this).snapshot.sensors else {
        return 0;
    };
    *out_state = state;
    1
}

unsafe extern "win64" fn rd_get_system_button_state(
    this: *mut IGameInputReadingObj,
    out_state: *mut GameInputSystemButtonState,
) -> u8 {
    if this.is_null() || out_state.is_null() {
        return 0;
    }
    let snap = &(&*this).snapshot;
    if (snap.kind & GAMEINPUT_KIND_SYSTEM_BUTTON) == 0 && snap.system_buttons == 0 {
        *out_state = GameInputSystemButtonState::default();
        return 0;
    }
    *out_state = GameInputSystemButtonState {
        buttons: snap.system_buttons,
    };
    1
}

static GAME_INPUT_READING_VTBL: IGameInputReadingVtbl = IGameInputReadingVtbl {
    QueryInterface: rd_query_interface,
    AddRef: rd_add_ref,
    Release: rd_release,
    GetInputKind: rd_get_input_kind,
    GetSequenceNumber: rd_get_sequence_number,
    GetTimestamp: rd_get_timestamp,
    GetDevice: rd_get_device,
    GetRawReport: rd_get_raw_report,
    GetControllerAxisCount: rd_get_controller_axis_count,
    GetControllerAxisState: rd_get_controller_axis_state,
    GetControllerButtonCount: rd_get_controller_button_count,
    GetControllerButtonState: rd_get_controller_button_state,
    GetControllerSwitchCount: rd_get_controller_switch_count,
    GetControllerSwitchState: rd_get_controller_switch_state,
    GetKeyCount: rd_get_key_count,
    GetKeyState: rd_get_key_state,
    GetMouseState: rd_get_mouse_state,
    GetTouchCount: rd_get_touch_count,
    GetTouchState: rd_get_touch_state,
    GetMotionState: rd_get_motion_state,
    GetArcadeStickState: rd_get_arcade_stick_state,
    GetFlightStickState: rd_get_flight_stick_state,
    GetGamepadState: rd_get_gamepad_state,
    GetRacingWheelState: rd_get_racing_wheel_state,
    GetUiNavigationState: rd_get_ui_navigation_state,
    GetSensorsState: rd_get_sensors_state,
    GetSystemButtonState: rd_get_system_button_state,
};

// ============================================================================
// IGameInputDispatcher methods
// ============================================================================

unsafe extern "win64" fn disp_query_interface(
    this: *mut IGameInputDispatcherObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if this.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IGAMEINPUT_DISPATCHER {
        disp_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn disp_add_ref(this: *mut IGameInputDispatcherObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn disp_release(this: *mut IGameInputDispatcherObj) -> u32 {
    release_dispatcher_ptr(this)
}

unsafe extern "win64" fn disp_dispatch(this: *mut IGameInputDispatcherObj, quota_us: u64) -> u8 {
    if this.is_null() {
        return 0;
    }
    let (_count, more) = dispatch_events_inner(this, quota_us);
    u8::from(more)
}

struct WaitHandleObj {
    caller_fd: i32,
    internal: Arc<crate::OwnedEventFd>,
    dispatcher: Weak<DispatcherInner>,
}

unsafe extern "win64" fn disp_open_wait_handle(
    this: *mut IGameInputDispatcherObj,
    out_handle: *mut *mut c_void,
) -> i32 {
    if this.is_null() || out_handle.is_null() {
        return E_POINTER;
    }
    *out_handle = std::ptr::null_mut();
    let efd = libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC);
    if efd < 0 {
        return E_INVALIDARG;
    }
    let internal_fd = libc::fcntl(efd, libc::F_DUPFD_CLOEXEC, 0);
    if internal_fd < 0 {
        libc::close(efd);
        return E_INVALIDARG;
    }
    let internal = Arc::new(crate::OwnedEventFd { fd: internal_fd });
    (*this).inner.register_wait_fd(Arc::clone(&internal));
    let obj = Box::new(WaitHandleObj {
        caller_fd: efd,
        internal,
        dispatcher: Arc::downgrade(&(*this).inner),
    });
    *out_handle = Box::into_raw(obj).cast();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn GameInputGetWaitHandleFd(handle: *mut c_void) -> i32 {
    if handle.is_null() {
        return -1;
    }
    (*handle.cast::<WaitHandleObj>()).caller_fd
}

static GAME_INPUT_DISPATCHER_VTBL: IGameInputDispatcherVtbl = IGameInputDispatcherVtbl {
    QueryInterface: disp_query_interface,
    AddRef: disp_add_ref,
    Release: disp_release,
    Dispatch: disp_dispatch,
    OpenWaitHandle: disp_open_wait_handle,
};

// ============================================================================
// IGameInputForceFeedbackEffect methods
// ============================================================================

unsafe extern "win64" fn ff_query_interface(
    this: *mut IGameInputForceFeedbackEffectObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if this.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IGAMEINPUT_FORCE_FEEDBACK_EFFECT {
        ff_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn ff_add_ref(this: *mut IGameInputForceFeedbackEffectObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn ff_release(this: *mut IGameInputForceFeedbackEffectObj) -> u32 {
    release_effect_ptr(this)
}

unsafe extern "win64" fn ff_get_device(
    this: *mut IGameInputForceFeedbackEffectObj,
    out_device: *mut *mut IGameInputDeviceObj,
) {
    if this.is_null() || out_device.is_null() {
        return;
    }
    *out_device = create_device_ptr((*this).device_id);
}

unsafe extern "win64" fn ff_get_motor_index(this: *mut IGameInputForceFeedbackEffectObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (*this).motor_index
}

unsafe extern "win64" fn ff_get_gain(this: *mut IGameInputForceFeedbackEffectObj) -> f32 {
    if this.is_null() {
        return 0.0;
    }
    (*this).state.lock().unwrap_or_else(|e| e.into_inner()).gain
}

unsafe extern "win64" fn ff_set_gain(this: *mut IGameInputForceFeedbackEffectObj, gain: f32) {
    if this.is_null() {
        return;
    }
    (*this).state.lock().unwrap_or_else(|e| e.into_inner()).gain = clamp_unit(gain);
}

unsafe extern "win64" fn ff_get_params(
    this: *mut IGameInputForceFeedbackEffectObj,
    out_params: *mut GameInputForceFeedbackParams,
) {
    if this.is_null() || out_params.is_null() {
        return;
    }
    *out_params = (*this)
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .params;
}

unsafe extern "win64" fn ff_set_params(
    this: *mut IGameInputForceFeedbackEffectObj,
    params: *const GameInputForceFeedbackParams,
) -> u8 {
    if this.is_null() || params.is_null() {
        return 0;
    }
    (*this)
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .params = *params;
    1
}

unsafe extern "win64" fn ff_get_state(this: *mut IGameInputForceFeedbackEffectObj) -> u32 {
    if this.is_null() {
        return GAMEINPUT_FEEDBACK_EFFECT_STOPPED;
    }
    (*this)
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .state
}

unsafe extern "win64" fn ff_set_state(this: *mut IGameInputForceFeedbackEffectObj, state: u32) {
    if this.is_null() {
        return;
    }
    (*this)
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .state = state;
}

static GAME_INPUT_FORCE_FEEDBACK_EFFECT_VTBL: IGameInputForceFeedbackEffectVtbl =
    IGameInputForceFeedbackEffectVtbl {
        QueryInterface: ff_query_interface,
        AddRef: ff_add_ref,
        Release: ff_release,
        GetDevice: ff_get_device,
        GetMotorIndex: ff_get_motor_index,
        GetGain: ff_get_gain,
        SetGain: ff_set_gain,
        GetParams: ff_get_params,
        SetParams: ff_set_params,
        GetState: ff_get_state,
        SetState: ff_set_state,
    };

// ============================================================================
// IGameInputRawDeviceReport methods
// ============================================================================

unsafe extern "win64" fn rep_query_interface(
    this: *mut IGameInputRawDeviceReportObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if this.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IGAMEINPUT_RAW_DEVICE_REPORT {
        rep_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn rep_add_ref(this: *mut IGameInputRawDeviceReportObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn rep_release(this: *mut IGameInputRawDeviceReportObj) -> u32 {
    release_report_ptr(this)
}

unsafe extern "win64" fn rep_get_device(
    this: *mut IGameInputRawDeviceReportObj,
    out_device: *mut *mut IGameInputDeviceObj,
) {
    if this.is_null() || out_device.is_null() {
        return;
    }
    *out_device = create_device_ptr((*this).device_id);
}

unsafe extern "win64" fn rep_get_report_info(
    this: *mut IGameInputRawDeviceReportObj,
    out_info: *mut GameInputRawDeviceReportInfo,
) {
    if this.is_null() || out_info.is_null() {
        return;
    }
    *out_info = (*this).info;
}

unsafe extern "win64" fn rep_get_raw_data_size(this: *mut IGameInputRawDeviceReportObj) -> usize {
    if this.is_null() {
        return 0;
    }
    (*this)
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .data
        .len()
}

unsafe extern "win64" fn rep_get_raw_data(
    this: *mut IGameInputRawDeviceReportObj,
    buffer_size: usize,
    buffer: *mut c_void,
) -> usize {
    if this.is_null() || buffer.is_null() || buffer_size == 0 {
        return 0;
    }
    let st = (*this).state.lock().unwrap_or_else(|e| e.into_inner());
    let n = st.data.len().min(buffer_size);
    std::ptr::copy_nonoverlapping(st.data.as_ptr(), buffer.cast::<u8>(), n);
    n
}

unsafe extern "win64" fn rep_set_raw_data(
    this: *mut IGameInputRawDeviceReportObj,
    buffer_size: usize,
    buffer: *const c_void,
) -> u8 {
    if this.is_null()
        || buffer.is_null()
        || (*this).info.kind == GAMEINPUT_RAW_DEVICE_REPORT_INPUT
        || buffer_size > isize::MAX as usize
    {
        return 0;
    }
    let mut st = (*this).state.lock().unwrap_or_else(|e| e.into_inner());
    if buffer_size != st.data.len() {
        return 0;
    }
    if buffer_size > 0 {
        let src = std::slice::from_raw_parts(buffer.cast::<u8>(), buffer_size);
        st.data.copy_from_slice(src);
    }
    1
}

unsafe extern "win64" fn rep_get_item_value(
    this: *mut IGameInputRawDeviceReportObj,
    item_index: u32,
    out_value: *mut i64,
) -> u8 {
    if this.is_null() || out_value.is_null() || item_index >= (*this).info.item_count {
        return 0;
    }
    let st = (*this).state.lock().unwrap_or_else(|e| e.into_inner());
    *out_value = st.item_values.get(&item_index).copied().unwrap_or(0);
    1
}

unsafe extern "win64" fn rep_set_item_value(
    this: *mut IGameInputRawDeviceReportObj,
    item_index: u32,
    value: i64,
) -> u8 {
    if this.is_null() || item_index >= (*this).info.item_count {
        return 0;
    }
    (*this)
        .state
        .lock()
        .unwrap()
        .item_values
        .insert(item_index, value);
    1
}

unsafe extern "win64" fn rep_reset_item_value(
    this: *mut IGameInputRawDeviceReportObj,
    item_index: u32,
) -> u8 {
    if this.is_null() || item_index >= (*this).info.item_count {
        return 0;
    }
    (*this)
        .state
        .lock()
        .unwrap()
        .item_values
        .remove(&item_index);
    1
}

unsafe extern "win64" fn rep_reset_all_items(this: *mut IGameInputRawDeviceReportObj) -> u8 {
    if this.is_null() {
        return 0;
    }
    (*this)
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .item_values
        .clear();
    1
}

static GAME_INPUT_RAW_DEVICE_REPORT_VTBL: IGameInputRawDeviceReportVtbl =
    IGameInputRawDeviceReportVtbl {
        QueryInterface: rep_query_interface,
        AddRef: rep_add_ref,
        Release: rep_release,
        GetDevice: rep_get_device,
        GetReportInfo: rep_get_report_info,
        GetRawDataSize: rep_get_raw_data_size,
        GetRawData: rep_get_raw_data,
        SetRawData: rep_set_raw_data,
        GetItemValue: rep_get_item_value,
        SetItemValue: rep_set_item_value,
        ResetItemValue: rep_reset_item_value,
        ResetAllItems: rep_reset_all_items,
    };

// ============================================================================
// Public COM entry points
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn GameInputInitialize(
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    let is_v0 = id == IID_IUNKNOWN || id == IID_IGAMEINPUT_V0;
    let is_v1234 = id == IID_IGAMEINPUT_V1
        || id == IID_IGAMEINPUT_V2
        || id == IID_IGAMEINPUT_V3
        || id == IID_IGAMEINPUT_V3_1
        || id == IID_IGAMEINPUT_V4;
    if !is_v0 && !is_v1234 {
        return E_NOINTERFACE;
    }
    let obj = create_game_input_ptr();
    *out_ppv = if is_v0 {
        obj.cast()
    } else {
        (&raw mut (*obj).lp_vtbl_v3).cast()
    };
    S_OK
}

#[repr(C)]
pub struct IClassFactoryVtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut IClassFactoryObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut IClassFactoryObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut IClassFactoryObj) -> u32,
    pub CreateInstance: unsafe extern "win64" fn(
        *mut IClassFactoryObj,
        *mut c_void,
        *const Guid,
        *mut *mut c_void,
    ) -> i32,
    pub LockServer: unsafe extern "win64" fn(*mut IClassFactoryObj, i32) -> i32,
}

#[repr(C)]
pub struct IClassFactoryObj {
    pub vtbl: *const IClassFactoryVtbl,
    ref_count: AtomicU32,
}

unsafe extern "win64" fn cf_qi(
    this: *mut IClassFactoryObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if this.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_ICLASS_FACTORY {
        cf_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn cf_add_ref(this: *mut IClassFactoryObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn cf_release(this: *mut IClassFactoryObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        let _ = Box::from_raw(this);
        0
    } else {
        prev - 1
    }
}

unsafe extern "win64" fn cf_create_instance(
    _this: *mut IClassFactoryObj,
    outer: *mut c_void,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if !outer.is_null() {
        return 0x8004_0110_u32 as i32; // CLASS_E_NOAGGREGATION
    }
    GameInputInitialize(riid, out_ppv)
}

unsafe extern "win64" fn cf_lock_server(_this: *mut IClassFactoryObj, _lock: i32) -> i32 {
    S_OK
}

static GAME_INPUT_CF_VTBL: IClassFactoryVtbl = IClassFactoryVtbl {
    QueryInterface: cf_qi,
    AddRef: cf_add_ref,
    Release: cf_release,
    CreateInstance: cf_create_instance,
    LockServer: cf_lock_server,
};

#[no_mangle]
pub unsafe extern "win64" fn DllGetClassObject(
    _rclsid: *const Guid,
    riid: *const Guid,
    ppv: *mut *mut c_void,
) -> i32 {
    if ppv.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    if riid.is_null() {
        return E_POINTER;
    }
    let obj = Box::into_raw(Box::new(IClassFactoryObj {
        vtbl: &GAME_INPUT_CF_VTBL,
        ref_count: AtomicU32::new(1),
    }));
    let hr = cf_qi(obj, riid, ppv);
    cf_release(obj);
    hr
}

#[no_mangle]
pub unsafe extern "win64" fn DllCanUnloadNow() -> i32 {
    1 // S_FALSE
}

// ============================================================================
// IGameInputMapper COM interface (GameInput v3)
// ============================================================================

#[repr(C)]
pub struct IGameInputMapperVtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut IGameInputMapperObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut IGameInputMapperObj) -> u32,
    pub GetArcadeStickButtonMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputButtonMapping) -> u8,
    pub GetArcadeStickAxisMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputAxisMapping) -> u8,
    pub GetFlightStickAxisMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputAxisMapping) -> u8,
    pub GetFlightStickButtonMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputButtonMapping) -> u8,
    pub GetFlightStickSwitchMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputSwitchMapping) -> u8,
    pub GetGamepadAxisMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputAxisMapping) -> u8,
    pub GetGamepadButtonMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputButtonMapping) -> u8,
    pub GetRacingWheelAxisMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputAxisMapping) -> u8,
    pub GetRacingWheelButtonMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputButtonMapping) -> u8,
    pub GetUiNavigationAxisMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputAxisMapping) -> u8,
    pub GetUiNavigationButtonMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputButtonMapping) -> u8,
    pub GetRawAxisMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputAxisMapping) -> u8,
    pub GetRawButtonMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputButtonMapping) -> u8,
    pub GetRawSwitchMappingInfo:
        unsafe extern "win64" fn(*mut IGameInputMapperObj, u32, *mut GameInputSwitchMapping) -> u8,
}

#[repr(C)]
pub struct IGameInputMapperObj {
    pub vtbl: *const IGameInputMapperVtbl,
    ref_count: AtomicU32,
    device_id: u32,
}

unsafe extern "win64" fn mapper_qi(
    this: *mut IGameInputMapperObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    if this.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = *riid;
    if id == IID_IUNKNOWN || id == IID_IGAMEINPUT_MAPPER {
        mapper_add_ref(this);
        *out_ppv = this.cast();
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn mapper_add_ref(this: *mut IGameInputMapperObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let obj = &*this;
    obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn mapper_release(this: *mut IGameInputMapperObj) -> u32 {
    if this.is_null() {
        return 0;
    }
    let obj = &*this;
    let prev = obj.ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        let _ = Box::from_raw(this);
        0
    } else {
        prev - 1
    }
}

unsafe fn write_axis_mapping(
    this: *mut IGameInputMapperObj,
    index: u32,
    max_axes: u32,
    out_mapping: *mut GameInputAxisMapping,
) -> u8 {
    if this.is_null() || out_mapping.is_null() || index >= max_axes {
        return 0;
    }
    let obj = &*this;
    let _ = obj.device_id;
    *out_mapping = GameInputAxisMapping {
        controller_element_kind: GAMEINPUT_ELEMENT_AXIS,
        controller_index: index,
        is_inverted: 0,
        from_positive_only: 0,
        pad: [0; 2],
        reference_element_kind: GAMEINPUT_ELEMENT_NONE,
        reference_element_index: 0,
    };
    1
}

unsafe fn write_button_mapping(
    this: *mut IGameInputMapperObj,
    index: u32,
    max_buttons: u32,
    out_mapping: *mut GameInputButtonMapping,
) -> u8 {
    if this.is_null() || out_mapping.is_null() || index >= max_buttons {
        return 0;
    }
    let obj = &*this;
    let _ = obj.device_id;
    *out_mapping = GameInputButtonMapping {
        controller_element_kind: GAMEINPUT_ELEMENT_BUTTON,
        controller_index: index,
        is_inverted: 0,
        pad: [0; 3],
        switch_position_mask: 0,
    };
    1
}

unsafe fn write_switch_mapping(
    this: *mut IGameInputMapperObj,
    index: u32,
    max_switches: u32,
    out_mapping: *mut GameInputSwitchMapping,
) -> u8 {
    if this.is_null() || out_mapping.is_null() || index >= max_switches {
        return 0;
    }
    let obj = &*this;
    let _ = obj.device_id;
    *out_mapping = GameInputSwitchMapping {
        controller_element_kind: GAMEINPUT_ELEMENT_SWITCH,
        controller_index: index,
    };
    1
}

unsafe extern "win64" fn mapper_arcade_btn(
    this: *mut IGameInputMapperObj,
    btn: u32,
    out: *mut GameInputButtonMapping,
) -> u8 {
    write_button_mapping(this, btn, 12, out)
}

unsafe extern "win64" fn mapper_arcade_axis(
    this: *mut IGameInputMapperObj,
    axis: u32,
    out: *mut GameInputAxisMapping,
) -> u8 {
    write_axis_mapping(this, axis, 2, out)
}

unsafe extern "win64" fn mapper_flight_axis(
    this: *mut IGameInputMapperObj,
    axis: u32,
    out: *mut GameInputAxisMapping,
) -> u8 {
    write_axis_mapping(this, axis, 4, out)
}

unsafe extern "win64" fn mapper_flight_btn(
    this: *mut IGameInputMapperObj,
    btn: u32,
    out: *mut GameInputButtonMapping,
) -> u8 {
    write_button_mapping(this, btn, 16, out)
}

unsafe extern "win64" fn mapper_flight_switch(
    this: *mut IGameInputMapperObj,
    sw: u32,
    out: *mut GameInputSwitchMapping,
) -> u8 {
    write_switch_mapping(this, sw, 2, out)
}

unsafe extern "win64" fn mapper_gamepad_axis(
    this: *mut IGameInputMapperObj,
    axis: u32,
    out: *mut GameInputAxisMapping,
) -> u8 {
    write_axis_mapping(this, axis, 6, out)
}

unsafe extern "win64" fn mapper_gamepad_btn(
    this: *mut IGameInputMapperObj,
    btn: u32,
    out: *mut GameInputButtonMapping,
) -> u8 {
    write_button_mapping(this, btn, 16, out)
}

unsafe extern "win64" fn mapper_racing_axis(
    this: *mut IGameInputMapperObj,
    axis: u32,
    out: *mut GameInputAxisMapping,
) -> u8 {
    write_axis_mapping(this, axis, 5, out)
}

unsafe extern "win64" fn mapper_racing_btn(
    this: *mut IGameInputMapperObj,
    btn: u32,
    out: *mut GameInputButtonMapping,
) -> u8 {
    write_button_mapping(this, btn, 16, out)
}

unsafe extern "win64" fn mapper_ui_axis(
    this: *mut IGameInputMapperObj,
    axis: u32,
    out: *mut GameInputAxisMapping,
) -> u8 {
    write_axis_mapping(this, axis, 4, out)
}

unsafe extern "win64" fn mapper_ui_btn(
    this: *mut IGameInputMapperObj,
    btn: u32,
    out: *mut GameInputButtonMapping,
) -> u8 {
    write_button_mapping(this, btn, 16, out)
}

unsafe extern "win64" fn mapper_raw_axis(
    this: *mut IGameInputMapperObj,
    axis: u32,
    out: *mut GameInputAxisMapping,
) -> u8 {
    write_axis_mapping(this, axis, 8, out)
}

unsafe extern "win64" fn mapper_raw_btn(
    this: *mut IGameInputMapperObj,
    btn: u32,
    out: *mut GameInputButtonMapping,
) -> u8 {
    write_button_mapping(this, btn, 32, out)
}

unsafe extern "win64" fn mapper_raw_switch(
    this: *mut IGameInputMapperObj,
    sw: u32,
    out: *mut GameInputSwitchMapping,
) -> u8 {
    write_switch_mapping(this, sw, 4, out)
}

static GAME_INPUT_MAPPER_VTBL: IGameInputMapperVtbl = IGameInputMapperVtbl {
    QueryInterface: mapper_qi,
    AddRef: mapper_add_ref,
    Release: mapper_release,
    GetArcadeStickButtonMappingInfo: mapper_arcade_btn,
    GetArcadeStickAxisMappingInfo: mapper_arcade_axis,
    GetFlightStickAxisMappingInfo: mapper_flight_axis,
    GetFlightStickButtonMappingInfo: mapper_flight_btn,
    GetFlightStickSwitchMappingInfo: mapper_flight_switch,
    GetGamepadAxisMappingInfo: mapper_gamepad_axis,
    GetGamepadButtonMappingInfo: mapper_gamepad_btn,
    GetRacingWheelAxisMappingInfo: mapper_racing_axis,
    GetRacingWheelButtonMappingInfo: mapper_racing_btn,
    GetUiNavigationAxisMappingInfo: mapper_ui_axis,
    GetUiNavigationButtonMappingInfo: mapper_ui_btn,
    GetRawAxisMappingInfo: mapper_raw_axis,
    GetRawButtonMappingInfo: mapper_raw_btn,
    GetRawSwitchMappingInfo: mapper_raw_switch,
};

#[no_mangle]
pub unsafe extern "win64" fn GameInputDeviceCreateMapper(
    device: *mut IGameInputDeviceObj,
    out_mapper: *mut *mut IGameInputMapperObj,
) -> i32 {
    if out_mapper.is_null() {
        return E_POINTER;
    }
    *out_mapper = std::ptr::null_mut();
    if device.is_null() {
        return E_INVALIDARG;
    }
    let dev = &*device;
    let mapper = Box::new(IGameInputMapperObj {
        vtbl: &GAME_INPUT_MAPPER_VTBL,
        ref_count: AtomicU32::new(1),
        device_id: dev.device_id,
    });
    *out_mapper = Box::into_raw(mapper);
    S_OK
}

#[repr(C)]
pub struct IGameInputV1Vtbl {
    pub QueryInterface:
        unsafe extern "win64" fn(*mut IGameInputObj, *const Guid, *mut *mut c_void) -> i32,
    pub AddRef: unsafe extern "win64" fn(*mut IGameInputObj) -> u32,
    pub Release: unsafe extern "win64" fn(*mut IGameInputObj) -> u32,
    pub GetCurrentTimestamp: unsafe extern "win64" fn(*mut IGameInputObj) -> u64,
    pub GetCurrentReading: unsafe extern "win64" fn(
        *mut IGameInputObj,
        u32,
        *mut IGameInputDeviceObj,
        *mut *mut IGameInputReadingObj,
    ) -> i32,
    pub GetNextReading: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputReadingObj,
        u32,
        *mut IGameInputDeviceObj,
        *mut *mut IGameInputReadingObj,
    ) -> i32,
    pub GetPreviousReading: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputReadingObj,
        u32,
        *mut IGameInputDeviceObj,
        *mut *mut IGameInputReadingObj,
    ) -> i32,
    pub RegisterReadingCallback: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputDeviceObj,
        u32,
        f32,
        *mut c_void,
        Option<GameInputReadingCallback>,
        *mut u64,
    ) -> i32,
    pub RegisterDeviceCallback: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputDeviceObj,
        u32,
        u32,
        u32,
        *mut c_void,
        Option<GameInputDeviceCallback>,
        *mut u64,
    ) -> i32,
    pub RegisterKeyboardLayoutCallback: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut IGameInputDeviceObj,
        *mut c_void,
        Option<GameInputKeyboardLayoutCallback>,
        *mut u64,
    ) -> i32,
    pub StopCallback: unsafe extern "win64" fn(*mut IGameInputObj, u64),
    pub UnregisterCallback: unsafe extern "win64" fn(*mut IGameInputObj, u64, u64) -> u8,
    pub CreateDispatcher:
        unsafe extern "win64" fn(*mut IGameInputObj, *mut *mut IGameInputDispatcherObj) -> i32,
    pub FindDeviceFromId: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *const AppLocalDeviceId,
        *mut *mut IGameInputDeviceObj,
    ) -> i32,
    pub FindDeviceFromPlatformString: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *const u16,
        *mut *mut IGameInputDeviceObj,
    ) -> i32,
    pub SetFocusPolicy: unsafe extern "win64" fn(*mut IGameInputObj, u32),
}

#[repr(C)]
pub struct IGameInputV2Vtbl {
    pub v1: IGameInputV1Vtbl,
    pub CreateAggregateDevice:
        unsafe extern "win64" fn(*mut IGameInputObj, u32, *mut *mut IGameInputDeviceObj) -> i32,
    pub EnableOemDeviceSupport:
        unsafe extern "win64" fn(*mut IGameInputObj, u16, u16, u8, u8) -> i32,
}

#[repr(C)]
pub struct IGameInputV3Vtbl {
    pub v2: IGameInputV2Vtbl,
    pub FindDeviceFromObject: unsafe extern "win64" fn(
        *mut IGameInputObj,
        *mut c_void,
        *mut *mut IGameInputDeviceObj,
    ) -> i32,
}

unsafe extern "win64" fn gi_v3_query_interface(
    this: *mut IGameInputObj,
    riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    gi_query_interface(gi_from_v3(this), riid, out_ppv)
}
unsafe extern "win64" fn gi_v3_add_ref(this: *mut IGameInputObj) -> u32 {
    gi_add_ref(gi_from_v3(this))
}
unsafe extern "win64" fn gi_v3_release(this: *mut IGameInputObj) -> u32 {
    gi_release(gi_from_v3(this))
}
unsafe extern "win64" fn gi_v3_get_current_timestamp(this: *mut IGameInputObj) -> u64 {
    gi_get_current_timestamp(gi_from_v3(this))
}
unsafe extern "win64" fn gi_v3_get_current_reading(
    this: *mut IGameInputObj,
    input_kind: u32,
    device: *mut IGameInputDeviceObj,
    out_reading: *mut *mut IGameInputReadingObj,
) -> i32 {
    gi_get_current_reading(gi_from_v3(this), input_kind, device, out_reading)
}
unsafe extern "win64" fn gi_v3_get_next_reading(
    this: *mut IGameInputObj,
    reference: *mut IGameInputReadingObj,
    input_kind: u32,
    device: *mut IGameInputDeviceObj,
    out_reading: *mut *mut IGameInputReadingObj,
) -> i32 {
    gi_get_next_reading(gi_from_v3(this), reference, input_kind, device, out_reading)
}
unsafe extern "win64" fn gi_v3_get_previous_reading(
    this: *mut IGameInputObj,
    reference: *mut IGameInputReadingObj,
    input_kind: u32,
    device: *mut IGameInputDeviceObj,
    out_reading: *mut *mut IGameInputReadingObj,
) -> i32 {
    gi_get_previous_reading(gi_from_v3(this), reference, input_kind, device, out_reading)
}
unsafe extern "win64" fn gi_v3_register_reading_callback(
    this: *mut IGameInputObj,
    device: *mut IGameInputDeviceObj,
    input_kind: u32,
    analog_threshold: f32,
    context: *mut c_void,
    callback: Option<GameInputReadingCallback>,
    out_token: *mut u64,
) -> i32 {
    gi_register_reading_callback(
        gi_from_v3(this),
        device,
        input_kind,
        analog_threshold,
        context,
        callback,
        out_token,
    )
}
unsafe extern "win64" fn gi_v3_register_device_callback(
    this: *mut IGameInputObj,
    device: *mut IGameInputDeviceObj,
    input_kind: u32,
    status_filter: u32,
    enumeration_kind: u32,
    context: *mut c_void,
    callback: Option<GameInputDeviceCallback>,
    out_token: *mut u64,
) -> i32 {
    gi_register_device_callback(
        gi_from_v3(this),
        device,
        input_kind,
        status_filter,
        enumeration_kind,
        context,
        callback,
        out_token,
    )
}
unsafe extern "win64" fn gi_v3_register_keyboard_layout_callback(
    this: *mut IGameInputObj,
    device: *mut IGameInputDeviceObj,
    context: *mut c_void,
    callback: Option<GameInputKeyboardLayoutCallback>,
    out_token: *mut u64,
) -> i32 {
    gi_register_keyboard_layout_callback(gi_from_v3(this), device, context, callback, out_token)
}
unsafe extern "win64" fn gi_v3_stop_callback(this: *mut IGameInputObj, token: u64) {
    gi_stop_callback(gi_from_v3(this), token)
}
unsafe extern "win64" fn gi_v3_unregister_callback(
    this: *mut IGameInputObj,
    token: u64,
    timeout_us: u64,
) -> u8 {
    gi_unregister_callback(gi_from_v3(this), token, timeout_us)
}
unsafe extern "win64" fn gi_v3_create_dispatcher(
    this: *mut IGameInputObj,
    out_dispatcher: *mut *mut IGameInputDispatcherObj,
) -> i32 {
    gi_create_dispatcher(gi_from_v3(this), out_dispatcher)
}
unsafe extern "win64" fn gi_v3_find_device_from_id(
    this: *mut IGameInputObj,
    value: *const AppLocalDeviceId,
    out_device: *mut *mut IGameInputDeviceObj,
) -> i32 {
    gi_find_device_from_id(gi_from_v3(this), value, out_device)
}
unsafe extern "win64" fn gi_v3_find_device_from_platform_string(
    this: *mut IGameInputObj,
    value: *const u16,
    out_device: *mut *mut IGameInputDeviceObj,
) -> i32 {
    gi_find_device_from_platform_string(gi_from_v3(this), value, out_device)
}
unsafe extern "win64" fn gi_v3_set_focus_policy(this: *mut IGameInputObj, policy: u32) {
    gi_set_focus_policy(gi_from_v3(this), policy)
}
unsafe extern "win64" fn gi_v3_create_aggregate_device(
    this: *mut IGameInputObj,
    input_kind: u32,
    out_device: *mut *mut IGameInputDeviceObj,
) -> i32 {
    gi_create_aggregate_device(gi_from_v3(this), input_kind, out_device)
}
unsafe extern "win64" fn gi_v3_enable_oem_device_support(
    this: *mut IGameInputObj,
    vendor_id: u16,
    product_id: u16,
    interface_number: u8,
    collection_number: u8,
) -> i32 {
    gi_enable_oem_device_support(
        gi_from_v3(this),
        vendor_id,
        product_id,
        interface_number,
        collection_number,
    )
}
unsafe extern "win64" fn gi_v3_find_device_from_object(
    this: *mut IGameInputObj,
    value: *mut c_void,
    out_device: *mut *mut IGameInputDeviceObj,
) -> i32 {
    gi_find_device_from_object(gi_from_v3(this), value, out_device)
}

static GAME_INPUT_V3_VTBL: IGameInputV3Vtbl = IGameInputV3Vtbl {
    v2: IGameInputV2Vtbl {
        v1: IGameInputV1Vtbl {
            QueryInterface: gi_v3_query_interface,
            AddRef: gi_v3_add_ref,
            Release: gi_v3_release,
            GetCurrentTimestamp: gi_v3_get_current_timestamp,
            GetCurrentReading: gi_v3_get_current_reading,
            GetNextReading: gi_v3_get_next_reading,
            GetPreviousReading: gi_v3_get_previous_reading,
            RegisterReadingCallback: gi_v3_register_reading_callback,
            RegisterDeviceCallback: gi_v3_register_device_callback,
            RegisterKeyboardLayoutCallback: gi_v3_register_keyboard_layout_callback,
            StopCallback: gi_v3_stop_callback,
            UnregisterCallback: gi_v3_unregister_callback,
            CreateDispatcher: gi_v3_create_dispatcher,
            FindDeviceFromId: gi_v3_find_device_from_id,
            FindDeviceFromPlatformString: gi_v3_find_device_from_platform_string,
            SetFocusPolicy: gi_v3_set_focus_policy,
        },
        CreateAggregateDevice: gi_v3_create_aggregate_device,
        EnableOemDeviceSupport: gi_v3_enable_oem_device_support,
    },
    FindDeviceFromObject: gi_v3_find_device_from_object,
};

#[no_mangle]
pub unsafe extern "win64" fn GameInputCloseWaitHandle(handle: *mut c_void) {
    if handle.is_null() {
        return;
    }
    let obj = Box::from_raw(handle.cast::<WaitHandleObj>());
    if let Some(disp) = obj.dispatcher.upgrade() {
        disp.unregister_wait_fd(&obj.internal);
    }
    drop(obj.internal);
    if obj.caller_fd >= 0 {
        libc::close(obj.caller_fd);
    }
}
