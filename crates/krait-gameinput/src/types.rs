// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::c_void;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl Guid {
    pub const fn new(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4,
        }
    }
}

pub const IID_IUNKNOWN: Guid = Guid::new(
    0x0000_0000,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);
pub const IID_IGAMEINPUT_V0: Guid = Guid::new(
    0x11BE_2A7E,
    0x4254,
    0x445A,
    [0x9C, 0x09, 0xFF, 0xC4, 0x0F, 0x00, 0x69, 0x18],
);
pub const IID_IGAMEINPUT_V1: Guid = Guid::new(
    0x40FF_B7E4,
    0x6150,
    0x407A,
    [0xB4, 0x39, 0x13, 0x2B, 0xAD, 0xC0, 0x8D, 0x2D],
);
pub const IID_IGAMEINPUT_V2: Guid = Guid::new(
    0xB036_61A3,
    0x4137,
    0x4608,
    [0x97, 0x13, 0x30, 0x99, 0x2B, 0x5D, 0x90, 0x35],
);
pub const IID_IGAMEINPUT_V3: Guid = Guid::new(
    0xC447_72B4,
    0x5248,
    0x4719,
    [0xA8, 0x24, 0x41, 0xAA, 0x3C, 0x6E, 0xA1, 0x46],
);
pub const IID_IGAMEINPUT_V3_1: Guid = Guid::new(
    0x20EF_B127,
    0xB677,
    0x493D,
    [0x87, 0x2E, 0x3C, 0x8F, 0x10, 0xA4, 0xB9, 0xC2],
);
pub const IID_IGAMEINPUT_V4: Guid = Guid::new(
    0xD558_83C5,
    0x6359,
    0x482A,
    [0xB9, 0x35, 0x52, 0xBB, 0x4D, 0x7F, 0xB2, 0x57],
);
pub const IID_IGAMEINPUT_DEVICE_V1: Guid = Guid::new(
    0x31DD_86FC,
    0x4C1B,
    0x408A,
    [0x86, 0x8F, 0x43, 0x9B, 0x3C, 0xD4, 0x71, 0x25],
);
pub const IID_IGAMEINPUT_READING_V1: Guid = Guid::new(
    0x2156_947B,
    0xE1FA,
    0x4DE0,
    [0xA3, 0x0B, 0xD8, 0x12, 0x93, 0x1D, 0xBD, 0x8D],
);
pub const IID_ICLASS_FACTORY: Guid = Guid::new(
    0x0000_0001,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);
pub const IID_IGAMEINPUT_MAPPER: Guid = Guid::new(
    0x72A1_9DF2,
    0x20DD,
    0x41DB,
    [0xB3, 0x99, 0xF2, 0xBC, 0xA9, 0x6C, 0xE2, 0x57],
);
pub const IID_IGAMEINPUT_READING: Guid = Guid::new(
    0x2156_947A,
    0xE1FA,
    0x4DE0,
    [0xA3, 0x0B, 0xD8, 0x12, 0x93, 0x1D, 0xBD, 0x8D],
);
pub const IID_IGAMEINPUT_DEVICE: Guid = Guid::new(
    0x31DD_86FB,
    0x4C1B,
    0x408A,
    [0x86, 0x8F, 0x43, 0x9B, 0x3C, 0xD4, 0x71, 0x25],
);
pub const IID_IGAMEINPUT_DISPATCHER: Guid = Guid::new(
    0x415E_ED2E,
    0x98CB,
    0x42C2,
    [0x8F, 0x28, 0xB9, 0x46, 0x01, 0x07, 0x4E, 0x31],
);
pub const IID_IGAMEINPUT_FORCE_FEEDBACK_EFFECT: Guid = Guid::new(
    0x51BD_A05E,
    0xF742,
    0x45D9,
    [0xB0, 0x85, 0x94, 0x44, 0xAE, 0x48, 0x38, 0x1D],
);
pub const IID_IGAMEINPUT_RAW_DEVICE_REPORT: Guid = Guid::new(
    0x61F0_8CF1,
    0x1FFC,
    0x40CA,
    [0xA2, 0xB8, 0xE1, 0xAB, 0x8B, 0xC5, 0xB6, 0xDC],
);

pub const S_OK: i32 = 0;
pub const E_NOTIMPL: i32 = 0x8000_4001_u32 as i32;
pub const E_NOINTERFACE: i32 = 0x8000_4002_u32 as i32;
pub const E_POINTER: i32 = 0x8000_4003_u32 as i32;
pub const E_INVALIDARG: i32 = 0x8007_0057_u32 as i32;

pub const GAMEINPUT_E_DEVICE_DISCONNECTED: i32 = 0x838A_0001_u32 as i32;
pub const GAMEINPUT_E_DEVICE_NOT_FOUND: i32 = 0x838A_0002_u32 as i32;
pub const GAMEINPUT_E_READING_NOT_FOUND: i32 = 0x838A_0003_u32 as i32;
pub const GAMEINPUT_E_REFERENCE_READING_TOO_OLD: i32 = 0x838A_0004_u32 as i32;
pub const GAMEINPUT_E_FEEDBACK_NOT_SUPPORTED: i32 = 0x838A_0007_u32 as i32;
pub const GAMEINPUT_E_OBJECT_NO_LONGER_EXISTS: i32 = 0x838A_0008_u32 as i32;
pub const GAMEINPUT_E_CALLBACK_NOT_FOUND: i32 = 0x838A_0009_u32 as i32;
pub const GAMEINPUT_E_HAPTIC_INFO_NOT_FOUND: i32 = 0x838A_000A_u32 as i32;
pub const GAMEINPUT_E_AGGREGATE_OPERATION_NOT_SUPPORTED: i32 = 0x838A_000B_u32 as i32;
pub const GAMEINPUT_E_INPUT_KIND_NOT_PRESENT: i32 = 0x838A_000C_u32 as i32;

pub const GAMEINPUT_KIND_UNKNOWN: u32 = 0x0000_0000;
pub const GAMEINPUT_KIND_RAW_DEVICE_REPORT: u32 = 0x0000_0001;
pub const GAMEINPUT_KIND_CONTROLLER_AXIS: u32 = 0x0000_0002;
pub const GAMEINPUT_KIND_CONTROLLER_BUTTON: u32 = 0x0000_0004;
pub const GAMEINPUT_KIND_CONTROLLER_SWITCH: u32 = 0x0000_0008;
pub const GAMEINPUT_KIND_CONTROLLER: u32 = 0x0000_000E;
pub const GAMEINPUT_KIND_KEYBOARD: u32 = 0x0000_0010;
pub const GAMEINPUT_KIND_MOUSE: u32 = 0x0000_0020;
pub const GAMEINPUT_KIND_SENSORS: u32 = 0x0000_0040;
pub const GAMEINPUT_KIND_TOUCH: u32 = 0x0000_0100;
pub const GAMEINPUT_KIND_MOTION: u32 = 0x0000_1000;
pub const GAMEINPUT_KIND_ARCADE_STICK: u32 = 0x0001_0000;
pub const GAMEINPUT_KIND_FLIGHT_STICK: u32 = 0x0002_0000;
pub const GAMEINPUT_KIND_GAMEPAD: u32 = 0x0004_0000;
pub const GAMEINPUT_KIND_RACING_WHEEL: u32 = 0x0008_0000;
pub const GAMEINPUT_KIND_SYSTEM_BUTTON: u32 = 0x0020_0000;
pub const GAMEINPUT_KIND_UI_NAVIGATION: u32 = 0x0100_0000;
pub const GAMEINPUT_KIND_ANY: u32 = 0x012F_117F;

pub const GAMEINPUT_NO_ENUMERATION: u32 = 0;
pub const GAMEINPUT_ASYNC_ENUMERATION: u32 = 1;
pub const GAMEINPUT_BLOCKING_ENUMERATION: u32 = 2;

pub const GAMEINPUT_DEFAULT_FOCUS_POLICY: u32 = 0x0000_0000;
pub const GAMEINPUT_DISABLE_BACKGROUND_INPUT: u32 = 0x0000_0001;
pub const GAMEINPUT_EXCLUSIVE_FOREGROUND_INPUT: u32 = 0x0000_0002;
pub const GAMEINPUT_DISABLE_BACKGROUND_GUIDE_BUTTON: u32 = 0x0000_0004;
pub const GAMEINPUT_EXCLUSIVE_FOREGROUND_GUIDE_BUTTON: u32 = 0x0000_0008;
pub const GAMEINPUT_DISABLE_BACKGROUND_SHARE_BUTTON: u32 = 0x0000_0010;
pub const GAMEINPUT_EXCLUSIVE_FOREGROUND_SHARE_BUTTON: u32 = 0x0000_0020;

pub const GAMEINPUT_DEVICE_NO_STATUS: u32 = 0x0000_0000;
pub const GAMEINPUT_DEVICE_CONNECTED: u32 = 0x0000_0001;
pub const GAMEINPUT_DEVICE_INPUT_ENABLED: u32 = 0x0000_0002;
pub const GAMEINPUT_DEVICE_OUTPUT_ENABLED: u32 = 0x0000_0004;
pub const GAMEINPUT_DEVICE_RAW_IO_ENABLED: u32 = 0x0000_0008;
pub const GAMEINPUT_DEVICE_AUDIO_CAPTURE: u32 = 0x0000_0010;
pub const GAMEINPUT_DEVICE_AUDIO_RENDER: u32 = 0x0000_0020;
pub const GAMEINPUT_DEVICE_SYNCHRONIZED: u32 = 0x0000_0040;
pub const GAMEINPUT_DEVICE_WIRELESS: u32 = 0x0000_0080;
pub const GAMEINPUT_DEVICE_USER_IDLE: u32 = 0x0010_0000;
pub const GAMEINPUT_DEVICE_ANY_STATUS: u32 = 0xFFFF_FFFF;

pub const GAMEINPUT_BATTERY_UNKNOWN: i32 = -1;
pub const GAMEINPUT_BATTERY_NOT_PRESENT: i32 = 0;
pub const GAMEINPUT_BATTERY_DISCHARGING: i32 = 1;
pub const GAMEINPUT_BATTERY_IDLE: i32 = 2;
pub const GAMEINPUT_BATTERY_CHARGING: i32 = 3;

pub const GAMEINPUT_FAMILY_VIRTUAL: i32 = -1;
pub const GAMEINPUT_FAMILY_AGGREGATE: i32 = 0;
pub const GAMEINPUT_FAMILY_XBOX_ONE: i32 = 1;
pub const GAMEINPUT_FAMILY_XBOX_360: i32 = 2;
pub const GAMEINPUT_FAMILY_HID: i32 = 3;
pub const GAMEINPUT_FAMILY_I8042: i32 = 4;

pub const GAMEINPUT_DEVICE_CAPABILITY_NONE: u32 = 0x0000_0000;
pub const GAMEINPUT_DEVICE_CAPABILITY_AUDIO: u32 = 0x0000_0001;
pub const GAMEINPUT_DEVICE_CAPABILITY_PLUGIN_MODULE: u32 = 0x0000_0002;
pub const GAMEINPUT_DEVICE_CAPABILITY_POWER_OFF: u32 = 0x0000_0004;
pub const GAMEINPUT_DEVICE_CAPABILITY_SYNCHRONIZATION: u32 = 0x0000_0008;
pub const GAMEINPUT_DEVICE_CAPABILITY_WIRELESS: u32 = 0x0000_0010;

pub const GAMEINPUT_SWITCH_CENTER: i32 = 0;
pub const GAMEINPUT_SWITCH_UP: i32 = 1;
pub const GAMEINPUT_SWITCH_UP_RIGHT: i32 = 2;
pub const GAMEINPUT_SWITCH_RIGHT: i32 = 3;
pub const GAMEINPUT_SWITCH_DOWN_RIGHT: i32 = 4;
pub const GAMEINPUT_SWITCH_DOWN: i32 = 5;
pub const GAMEINPUT_SWITCH_DOWN_LEFT: i32 = 6;
pub const GAMEINPUT_SWITCH_LEFT: i32 = 7;
pub const GAMEINPUT_SWITCH_UP_LEFT: i32 = 8;

pub const GAMEINPUT_SYSTEM_BUTTON_NONE: u32 = 0x0000_0000;
pub const GAMEINPUT_SYSTEM_BUTTON_GUIDE: u32 = 0x0000_0001;
pub const GAMEINPUT_SYSTEM_BUTTON_SHARE: u32 = 0x0000_0002;

pub const GAMEINPUT_FEEDBACK_EFFECT_STOPPED: u32 = 0;
pub const GAMEINPUT_FEEDBACK_EFFECT_RUNNING: u32 = 1;
pub const GAMEINPUT_FEEDBACK_EFFECT_PAUSED: u32 = 2;

pub const GAMEINPUT_FEEDBACK_AXIS_NONE: u32 = 0x0000_0000;
pub const GAMEINPUT_FEEDBACK_AXIS_LINEAR_X: u32 = 0x0000_0001;
pub const GAMEINPUT_FEEDBACK_AXIS_LINEAR_Y: u32 = 0x0000_0002;
pub const GAMEINPUT_FEEDBACK_AXIS_LINEAR_Z: u32 = 0x0000_0004;
pub const GAMEINPUT_FEEDBACK_AXIS_ANGULAR_X: u32 = 0x0000_0008;
pub const GAMEINPUT_FEEDBACK_AXIS_ANGULAR_Y: u32 = 0x0000_0010;
pub const GAMEINPUT_FEEDBACK_AXIS_ANGULAR_Z: u32 = 0x0000_0020;
pub const GAMEINPUT_FEEDBACK_AXIS_NORMAL: u32 = 0x0000_0040;

pub const GAMEINPUT_FORCE_FEEDBACK_CONSTANT: u32 = 0;
pub const GAMEINPUT_FORCE_FEEDBACK_RAMP: u32 = 1;
pub const GAMEINPUT_FORCE_FEEDBACK_SINE_WAVE: u32 = 2;
pub const GAMEINPUT_FORCE_FEEDBACK_SQUARE_WAVE: u32 = 3;
pub const GAMEINPUT_FORCE_FEEDBACK_TRIANGLE_WAVE: u32 = 4;
pub const GAMEINPUT_FORCE_FEEDBACK_SAWTOOTH_UP_WAVE: u32 = 5;
pub const GAMEINPUT_FORCE_FEEDBACK_SAWTOOTH_DOWN_WAVE: u32 = 6;
pub const GAMEINPUT_FORCE_FEEDBACK_SPRING: u32 = 7;
pub const GAMEINPUT_FORCE_FEEDBACK_FRICTION: u32 = 8;
pub const GAMEINPUT_FORCE_FEEDBACK_DAMPER: u32 = 9;
pub const GAMEINPUT_FORCE_FEEDBACK_INERTIA: u32 = 10;

pub const GAMEINPUT_RAW_DEVICE_REPORT_INPUT: u32 = 0;
pub const GAMEINPUT_RAW_DEVICE_REPORT_OUTPUT: u32 = 1;
pub const GAMEINPUT_RAW_DEVICE_REPORT_FEATURE: u32 = 2;

pub const GAMEINPUT_RUMBLE_NONE: u32 = 0x0000_0000;
pub const GAMEINPUT_RUMBLE_LOW_FREQUENCY: u32 = 0x0000_0001;
pub const GAMEINPUT_RUMBLE_HIGH_FREQUENCY: u32 = 0x0000_0002;
pub const GAMEINPUT_RUMBLE_LEFT_TRIGGER: u32 = 0x0000_0004;
pub const GAMEINPUT_RUMBLE_RIGHT_TRIGGER: u32 = 0x0000_0008;

pub const GAMEINPUT_MOUSE_NONE: u32 = 0x0000_0000;
pub const GAMEINPUT_MOUSE_LEFT_BUTTON: u32 = 0x0000_0001;
pub const GAMEINPUT_MOUSE_RIGHT_BUTTON: u32 = 0x0000_0002;
pub const GAMEINPUT_MOUSE_MIDDLE_BUTTON: u32 = 0x0000_0004;
pub const GAMEINPUT_MOUSE_BUTTON_4: u32 = 0x0000_0008;
pub const GAMEINPUT_MOUSE_BUTTON_5: u32 = 0x0000_0010;
pub const GAMEINPUT_MOUSE_WHEEL_TILT_LEFT: u32 = 0x0000_0020;
pub const GAMEINPUT_MOUSE_WHEEL_TILT_RIGHT: u32 = 0x0000_0040;

pub const GAMEINPUT_GAMEPAD_NONE: u32 = 0x0000_0000;
pub const GAMEINPUT_GAMEPAD_MENU: u32 = 0x0000_0001;
pub const GAMEINPUT_GAMEPAD_VIEW: u32 = 0x0000_0002;
pub const GAMEINPUT_GAMEPAD_A: u32 = 0x0000_0004;
pub const GAMEINPUT_GAMEPAD_B: u32 = 0x0000_0008;
pub const GAMEINPUT_GAMEPAD_X: u32 = 0x0000_0010;
pub const GAMEINPUT_GAMEPAD_Y: u32 = 0x0000_0020;
pub const GAMEINPUT_GAMEPAD_DPAD_UP: u32 = 0x0000_0040;
pub const GAMEINPUT_GAMEPAD_DPAD_DOWN: u32 = 0x0000_0080;
pub const GAMEINPUT_GAMEPAD_DPAD_LEFT: u32 = 0x0000_0100;
pub const GAMEINPUT_GAMEPAD_DPAD_RIGHT: u32 = 0x0000_0200;
pub const GAMEINPUT_GAMEPAD_LEFT_SHOULDER: u32 = 0x0000_0400;
pub const GAMEINPUT_GAMEPAD_RIGHT_SHOULDER: u32 = 0x0000_0800;
pub const GAMEINPUT_GAMEPAD_LEFT_THUMBSTICK: u32 = 0x0000_1000;
pub const GAMEINPUT_GAMEPAD_RIGHT_THUMBSTICK: u32 = 0x0000_2000;

pub const GAMEINPUT_ARCADE_STICK_NONE: u32 = 0x0000_0000;
pub const GAMEINPUT_ARCADE_STICK_MENU: u32 = 0x0000_0001;
pub const GAMEINPUT_ARCADE_STICK_VIEW: u32 = 0x0000_0002;
pub const GAMEINPUT_ARCADE_STICK_UP: u32 = 0x0000_0004;
pub const GAMEINPUT_ARCADE_STICK_DOWN: u32 = 0x0000_0008;
pub const GAMEINPUT_ARCADE_STICK_LEFT: u32 = 0x0000_0010;
pub const GAMEINPUT_ARCADE_STICK_RIGHT: u32 = 0x0000_0020;
pub const GAMEINPUT_ARCADE_STICK_ACTION1: u32 = 0x0000_0040;
pub const GAMEINPUT_ARCADE_STICK_ACTION2: u32 = 0x0000_0080;
pub const GAMEINPUT_ARCADE_STICK_ACTION3: u32 = 0x0000_0100;
pub const GAMEINPUT_ARCADE_STICK_ACTION4: u32 = 0x0000_0200;
pub const GAMEINPUT_ARCADE_STICK_ACTION5: u32 = 0x0000_0400;
pub const GAMEINPUT_ARCADE_STICK_ACTION6: u32 = 0x0000_0800;
pub const GAMEINPUT_ARCADE_STICK_SPECIAL1: u32 = 0x0000_1000;
pub const GAMEINPUT_ARCADE_STICK_SPECIAL2: u32 = 0x0000_2000;

pub const GAMEINPUT_FLIGHT_STICK_NONE: u32 = 0x0000_0000;
pub const GAMEINPUT_FLIGHT_STICK_MENU: u32 = 0x0000_0001;
pub const GAMEINPUT_FLIGHT_STICK_VIEW: u32 = 0x0000_0002;
pub const GAMEINPUT_FLIGHT_STICK_FIRE_PRIMARY: u32 = 0x0000_0004;
pub const GAMEINPUT_FLIGHT_STICK_FIRE_SECONDARY: u32 = 0x0000_0008;

pub const GAMEINPUT_RACING_WHEEL_NONE: u32 = 0x0000_0000;
pub const GAMEINPUT_RACING_WHEEL_MENU: u32 = 0x0000_0001;
pub const GAMEINPUT_RACING_WHEEL_VIEW: u32 = 0x0000_0002;
pub const GAMEINPUT_RACING_WHEEL_PREVIOUS_GEAR: u32 = 0x0000_0004;
pub const GAMEINPUT_RACING_WHEEL_NEXT_GEAR: u32 = 0x0000_0008;
pub const GAMEINPUT_RACING_WHEEL_DPAD_UP: u32 = 0x0000_0010;
pub const GAMEINPUT_RACING_WHEEL_DPAD_DOWN: u32 = 0x0000_0020;
pub const GAMEINPUT_RACING_WHEEL_DPAD_LEFT: u32 = 0x0000_0040;
pub const GAMEINPUT_RACING_WHEEL_DPAD_RIGHT: u32 = 0x0000_0080;

pub const GAMEINPUT_UI_NAV_NONE: u32 = 0x0000_0000;
pub const GAMEINPUT_UI_NAV_MENU: u32 = 0x0000_0001;
pub const GAMEINPUT_UI_NAV_VIEW: u32 = 0x0000_0002;
pub const GAMEINPUT_UI_NAV_ACCEPT: u32 = 0x0000_0004;
pub const GAMEINPUT_UI_NAV_CANCEL: u32 = 0x0000_0008;
pub const GAMEINPUT_UI_NAV_UP: u32 = 0x0000_0010;
pub const GAMEINPUT_UI_NAV_DOWN: u32 = 0x0000_0020;
pub const GAMEINPUT_UI_NAV_LEFT: u32 = 0x0000_0040;
pub const GAMEINPUT_UI_NAV_RIGHT: u32 = 0x0000_0080;
pub const GAMEINPUT_UI_NAV_CONTEXT1: u32 = 0x0000_0100;
pub const GAMEINPUT_UI_NAV_CONTEXT2: u32 = 0x0000_0200;
pub const GAMEINPUT_UI_NAV_CONTEXT3: u32 = 0x0000_0400;
pub const GAMEINPUT_UI_NAV_CONTEXT4: u32 = 0x0000_0800;
pub const GAMEINPUT_UI_NAV_PAGE_UP: u32 = 0x0000_1000;
pub const GAMEINPUT_UI_NAV_PAGE_DOWN: u32 = 0x0000_2000;
pub const GAMEINPUT_UI_NAV_PAGE_LEFT: u32 = 0x0000_4000;
pub const GAMEINPUT_UI_NAV_PAGE_RIGHT: u32 = 0x0000_8000;
pub const GAMEINPUT_UI_NAV_SCROLL_UP: u32 = 0x0001_0000;
pub const GAMEINPUT_UI_NAV_SCROLL_DOWN: u32 = 0x0002_0000;
pub const GAMEINPUT_UI_NAV_SCROLL_LEFT: u32 = 0x0004_0000;
pub const GAMEINPUT_UI_NAV_SCROLL_RIGHT: u32 = 0x0008_0000;

pub const GAMEINPUT_SENSOR_ACCURACY_UNKNOWN: u32 = 0;
pub const GAMEINPUT_SENSOR_ACCURACY_UNRELIABLE: u32 = 1;
pub const GAMEINPUT_SENSOR_ACCURACY_APPROXIMATE: u32 = 2;
pub const GAMEINPUT_SENSOR_ACCURACY_HIGH: u32 = 3;

pub const GAMEINPUT_FEEDBACK_MOTOR_COUNT: usize = 4;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AppLocalDeviceId {
    pub value: [u8; 32],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GameInputVersion {
    pub major: u16,
    pub minor: u16,
    pub build: u16,
    pub revision: u16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GameInputString {
    pub size_in_bytes: u32,
    pub code_points: u32,
    pub data: *const u8,
}

impl Default for GameInputString {
    fn default() -> Self {
        Self {
            size_in_bytes: 0,
            code_points: 0,
            data: std::ptr::null(),
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct GameInputBatteryState {
    pub charge_rate: f32,
    pub max_charge_rate: f32,
    pub remaining_capacity: f32,
    pub full_charge_capacity: f32,
    pub status: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameInputKeyState {
    pub scan_code: u32,
    pub code_point: u32,
    pub virtual_key: u8,
    pub is_dead_key: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameInputMouseState {
    pub buttons: u32,
    pub position_x: i64,
    pub position_y: i64,
    pub wheel_x: i64,
    pub wheel_y: i64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputTouchState {
    pub touch_id: u64,
    pub sensor_index: u32,
    pub position_x: f32,
    pub position_y: f32,
    pub pressure: f32,
    pub proximity: f32,
    pub contact_rect_top: f32,
    pub contact_rect_left: f32,
    pub contact_rect_right: f32,
    pub contact_rect_bottom: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputMotionState {
    pub acceleration_in_g_x: f32,
    pub acceleration_in_g_y: f32,
    pub acceleration_in_g_z: f32,
    pub angular_velocity_in_rad_per_sec_x: f32,
    pub angular_velocity_in_rad_per_sec_y: f32,
    pub angular_velocity_in_rad_per_sec_z: f32,
    pub heading_in_degrees_from_magnetic_north: f32,
    pub heading_accuracy: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputSensorsState {
    pub acceleration_in_g_x: f32,
    pub acceleration_in_g_y: f32,
    pub acceleration_in_g_z: f32,
    pub angular_velocity_in_rad_per_sec_x: f32,
    pub angular_velocity_in_rad_per_sec_y: f32,
    pub angular_velocity_in_rad_per_sec_z: f32,
    pub heading_in_degrees_from_magnetic_north: f32,
    pub heading_accuracy: u32,
    pub orientation_w: f32,
    pub orientation_x: f32,
    pub orientation_y: f32,
    pub orientation_z: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameInputArcadeStickState {
    pub buttons: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputFlightStickState {
    pub buttons: u32,
    pub hat_switch: i32,
    pub roll: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub throttle: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputGamepadState {
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_thumbstick_x: f32,
    pub left_thumbstick_y: f32,
    pub right_thumbstick_x: f32,
    pub right_thumbstick_y: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputRacingWheelState {
    pub buttons: u32,
    pub pattern_shifter_gear: i32,
    pub wheel: f32,
    pub throttle: f32,
    pub brake: f32,
    pub clutch: f32,
    pub handbrake: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameInputUiNavigationState {
    pub buttons: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputRumbleParams {
    pub low_frequency: f32,
    pub high_frequency: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputHapticFeedbackParams {
    pub waveform_index: u32,
    pub duration: u64,
    pub intensity: f32,
    pub play_count: u32,
    pub repeat_delay: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputForceFeedbackEnvelope {
    pub time_to_attack: u64,
    pub time_to_sustain: u64,
    pub time_to_release: u64,
    pub attack_gain: f32,
    pub sustain_gain: f32,
    pub release_gain: f32,
    pub play_count: u32,
    pub repeat_delay: u64,
}

const _: () = assert!(core::mem::size_of::<GameInputForceFeedbackEnvelope>() == 48);
const _: () = assert!(core::mem::offset_of!(GameInputForceFeedbackEnvelope, attack_gain) == 24);
const _: () = assert!(core::mem::offset_of!(GameInputForceFeedbackEnvelope, repeat_delay) == 40);

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputForceFeedbackMagnitude {
    pub linear_x: f32,
    pub linear_y: f32,
    pub linear_z: f32,
    pub angular_x: f32,
    pub angular_y: f32,
    pub angular_z: f32,
    pub normal: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputForceFeedbackConstantParams {
    pub envelope: GameInputForceFeedbackEnvelope,
    pub magnitude: GameInputForceFeedbackMagnitude,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputForceFeedbackRampParams {
    pub envelope: GameInputForceFeedbackEnvelope,
    pub start_magnitude: GameInputForceFeedbackMagnitude,
    pub end_magnitude: GameInputForceFeedbackMagnitude,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputForceFeedbackPeriodicParams {
    pub envelope: GameInputForceFeedbackEnvelope,
    pub magnitude: GameInputForceFeedbackMagnitude,
    pub frequency: f32,
    pub phase: f32,
    pub bias: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputForceFeedbackConditionParams {
    pub magnitude: GameInputForceFeedbackMagnitude,
    pub positive_coefficient: f32,
    pub negative_coefficient: f32,
    pub max_positive_magnitude: f32,
    pub max_negative_magnitude: f32,
    pub dead_zone: f32,
    pub bias: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union GameInputForceFeedbackParamsData {
    pub constant: GameInputForceFeedbackConstantParams,
    pub ramp: GameInputForceFeedbackRampParams,
    pub sine_wave: GameInputForceFeedbackPeriodicParams,
    pub square_wave: GameInputForceFeedbackPeriodicParams,
    pub triangle_wave: GameInputForceFeedbackPeriodicParams,
    pub sawtooth_up_wave: GameInputForceFeedbackPeriodicParams,
    pub sawtooth_down_wave: GameInputForceFeedbackPeriodicParams,
    pub spring: GameInputForceFeedbackConditionParams,
    pub friction: GameInputForceFeedbackConditionParams,
    pub damper: GameInputForceFeedbackConditionParams,
    pub inertia: GameInputForceFeedbackConditionParams,
}

impl Default for GameInputForceFeedbackParamsData {
    fn default() -> Self {
        Self {
            constant: GameInputForceFeedbackConstantParams::default(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GameInputForceFeedbackParams {
    pub kind: u32,
    pub data: GameInputForceFeedbackParamsData,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameInputRawDeviceReportItemInfo {
    pub bit_offset: u32,
    pub bit_size: u32,
    pub logical_min: i64,
    pub logical_max: i64,
    pub physical_min: f64,
    pub physical_max: f64,
    pub flags: u32,
    pub collection: u32,
    pub item_id: u32,
    pub item_string: *const c_void,
}

unsafe impl Sync for GameInputRawDeviceReportItemInfo {}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameInputRawDeviceReportInfo {
    pub kind: u32,
    pub id: u32,
    pub size: u32,
    pub item_count: u32,
    pub items: *const c_void,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GameInputDeviceInfo {
    pub info_size: u32,
    pub vendor_id: u16,
    pub product_id: u16,
    pub revision_number: u16,
    pub interface_number: u8,
    pub collection_number: u8,
    pub usage_page: u16,
    pub usage_id: u16,
    pub hardware_version: GameInputVersion,
    pub firmware_version: GameInputVersion,
    pub device_id: AppLocalDeviceId,
    pub device_root_id: AppLocalDeviceId,
    pub device_family: i32,
    pub capabilities: u32,
    pub supported_input: u32,
    pub supported_rumble_motors: u32,
    pub input_report_count: u32,
    pub output_report_count: u32,
    pub feature_report_count: u32,
    pub controller_axis_count: u32,
    pub controller_button_count: u32,
    pub controller_switch_count: u32,
    pub touch_point_count: u32,
    pub touch_sensor_count: u32,
    pub force_feedback_motor_count: u32,
    pub haptic_feedback_motor_count: u32,
    pub device_string_count: u32,
    pub device_descriptor_size: u32,
    pub input_report_info: *const GameInputRawDeviceReportInfo,
    pub output_report_info: *const GameInputRawDeviceReportInfo,
    pub feature_report_info: *const GameInputRawDeviceReportInfo,
    pub display_name: *const GameInputString,
    pub device_strings: *const GameInputString,
    pub device_descriptor_data: *const c_void,
    pub supported_system_buttons: u32,
}

const _: () = assert!(core::mem::offset_of!(GameInputDeviceInfo, hardware_version) == 16);
const _: () = assert!(core::mem::offset_of!(GameInputDeviceInfo, firmware_version) == 24);
const _: () = assert!(core::mem::offset_of!(GameInputDeviceInfo, device_id) == 32);

impl Default for GameInputDeviceInfo {
    fn default() -> Self {
        Self {
            info_size: std::mem::size_of::<Self>() as u32,
            vendor_id: 0,
            product_id: 0,
            revision_number: 0,
            interface_number: 0,
            collection_number: 0,
            usage_page: 0,
            usage_id: 0,
            hardware_version: GameInputVersion::default(),
            firmware_version: GameInputVersion::default(),
            device_id: AppLocalDeviceId::default(),
            device_root_id: AppLocalDeviceId::default(),
            device_family: GAMEINPUT_FAMILY_VIRTUAL,
            capabilities: GAMEINPUT_DEVICE_CAPABILITY_NONE,
            supported_input: GAMEINPUT_KIND_UNKNOWN,
            supported_rumble_motors: GAMEINPUT_RUMBLE_NONE,
            input_report_count: 0,
            output_report_count: 0,
            feature_report_count: 0,
            controller_axis_count: 0,
            controller_button_count: 0,
            controller_switch_count: 0,
            touch_point_count: 0,
            touch_sensor_count: 0,
            force_feedback_motor_count: 0,
            haptic_feedback_motor_count: 0,
            device_string_count: 0,
            device_descriptor_size: 0,
            input_report_info: std::ptr::null(),
            output_report_info: std::ptr::null(),
            feature_report_info: std::ptr::null(),
            display_name: std::ptr::null(),
            device_strings: std::ptr::null(),
            device_descriptor_data: std::ptr::null(),
            supported_system_buttons: GAMEINPUT_SYSTEM_BUTTON_NONE,
        }
    }
}

pub type GameInputReadingCallback = unsafe extern "win64" fn(
    callback_token: u64,
    context: *mut c_void,
    reading: *mut c_void,
    has_overrun_occurred: u8,
);

pub type GameInputDeviceCallback = unsafe extern "win64" fn(
    callback_token: u64,
    context: *mut c_void,
    device: *mut c_void,
    timestamp: u64,
    current_status: u32,
    previous_status: u32,
);

pub type GameInputSystemButtonCallback = unsafe extern "win64" fn(
    callback_token: u64,
    context: *mut c_void,
    device: *mut c_void,
    timestamp: u64,
    current_buttons: u32,
    previous_buttons: u32,
);

pub type GameInputKeyboardLayoutCallback = unsafe extern "win64" fn(
    callback_token: u64,
    context: *mut c_void,
    device: *mut c_void,
    timestamp: u64,
    current_layout: u32,
    previous_layout: u32,
);

pub const GAMEINPUT_ELEMENT_NONE: u32 = 0;
pub const GAMEINPUT_ELEMENT_AXIS: u32 = 1;
pub const GAMEINPUT_ELEMENT_BUTTON: u32 = 2;
pub const GAMEINPUT_ELEMENT_SWITCH: u32 = 3;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameInputAxisMapping {
    pub controller_element_kind: u32,
    pub controller_index: u32,
    pub is_inverted: u8,
    pub from_positive_only: u8,
    pub pad: [u8; 2],
    pub reference_element_kind: u32,
    pub reference_element_index: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameInputButtonMapping {
    pub controller_element_kind: u32,
    pub controller_index: u32,
    pub is_inverted: u8,
    pub pad: [u8; 3],
    pub switch_position_mask: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameInputSwitchMapping {
    pub controller_element_kind: u32,
    pub controller_index: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameInputSystemButtonState {
    pub buttons: u32,
}
