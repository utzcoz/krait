// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::c_void;

pub type KraitXAudio2Handle = *mut c_void;
pub type KraitXAudio2VoiceHandle = *mut c_void;
pub type KraitX3DHandle = *mut c_void;
pub type KraitSpatialAudioClientHandle = *mut c_void;
pub type KraitSpatialAudioStreamHandle = *mut c_void;
pub type KraitSpatialAudioObjectHandle = *mut c_void;

pub const KRAIT_WAVE_FORMAT_PCM: u16 = 0x0001;
pub const KRAIT_WAVE_FORMAT_IEEE_FLOAT: u16 = 0x0003;
pub const KRAIT_WAVE_FORMAT_XMA2: u16 = 0x0166;
pub const KRAIT_WAVE_FORMAT_XBOX_OPUS: u16 = 0x704F;

pub const KRAIT_AUDIO_OBJECT_TYPE_NONE: u32 = 0x0000_0000;
pub const KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC: u32 = 0x0000_0001;
pub const KRAIT_AUDIO_OBJECT_TYPE_FRONT_LEFT: u32 = 0x0000_0002;
pub const KRAIT_AUDIO_OBJECT_TYPE_FRONT_RIGHT: u32 = 0x0000_0004;
pub const KRAIT_AUDIO_OBJECT_TYPE_FRONT_CENTER: u32 = 0x0000_0008;
pub const KRAIT_AUDIO_OBJECT_TYPE_LOW_FREQUENCY: u32 = 0x0000_0010;
pub const KRAIT_AUDIO_OBJECT_TYPE_BACK_LEFT: u32 = 0x0000_0020;
pub const KRAIT_AUDIO_OBJECT_TYPE_BACK_RIGHT: u32 = 0x0000_0040;
pub const KRAIT_AUDIO_OBJECT_TYPE_SIDE_LEFT: u32 = 0x0000_0080;
pub const KRAIT_AUDIO_OBJECT_TYPE_SIDE_RIGHT: u32 = 0x0000_0100;
pub const KRAIT_AUDIO_OBJECT_TYPE_TOP_FRONT_LEFT: u32 = 0x0000_0200;
pub const KRAIT_AUDIO_OBJECT_TYPE_TOP_FRONT_RIGHT: u32 = 0x0000_0400;
pub const KRAIT_AUDIO_OBJECT_TYPE_TOP_BACK_LEFT: u32 = 0x0000_0800;
pub const KRAIT_AUDIO_OBJECT_TYPE_TOP_BACK_RIGHT: u32 = 0x0000_1000;
pub const KRAIT_AUDIO_OBJECT_TYPE_MASK_7_1_4: u32 = 0x0000_1FFE;

pub const KRAIT_XAPO_NONE: u32 = 0;
pub const KRAIT_XAPO_GAIN: u32 = 1;
pub const KRAIT_XAPO_REVERB: u32 = 2;
pub const KRAIT_XAPO_VOLUME_METER: u32 = 3;
pub const KRAIT_XAPO_CUSTOM: u32 = 4;

pub type KraitXapoProcessCallback = Option<unsafe extern "win64" fn(*mut c_void, *mut f32, u64)>;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitXapoDesc {
    pub kind: u32,
    pub enabled: u32,
    pub param0: f32,
    pub param1: f32,
    pub custom_cb: KraitXapoProcessCallback,
    pub custom_ctx: *mut c_void,
}

impl Default for KraitXapoDesc {
    fn default() -> Self {
        Self {
            kind: KRAIT_XAPO_NONE,
            enabled: 0,
            param0: 0.0,
            param1: 0.0,
            custom_cb: None,
            custom_ctx: std::ptr::null_mut(),
        }
    }
}

// Callback pointers are opaque C ABI handles forwarded from the host application.
unsafe impl Send for KraitXapoDesc {}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KraitVec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KraitX3DListener {
    pub orient_front: KraitVec3,
    pub orient_top: KraitVec3,
    pub position: KraitVec3,
    pub velocity: KraitVec3,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KraitX3DEmitter {
    pub orient_front: KraitVec3,
    pub orient_top: KraitVec3,
    pub position: KraitVec3,
    pub velocity: KraitVec3,
    pub inner_radius: f32,
    pub curve_distance_scaler: f32,
    pub doppler_scaler: f32,
    pub channel_count: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KraitX3DDspSettings {
    pub src_channel_count: u32,
    pub dst_channel_count: u32,
    pub matrix_coefficients: [f32; 8],
    pub doppler_factor: f32,
    pub emitter_to_listener_distance: f32,
    pub lpf_direct_coefficient: f32,
}

#[repr(C, packed)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KraitWaveFormatEx {
    pub format_tag: u16,
    pub channels: u16,
    pub samples_per_sec: u32,
    pub avg_bytes_per_sec: u32,
    pub block_align: u16,
    pub bits_per_sample: u16,
    pub cb_size: u16,
}

#[repr(C, packed)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KraitXma2WaveFormatEx {
    pub wfx: KraitWaveFormatEx,
    pub num_streams: u16,
    pub channel_mask: u32,
    pub samples_encoded: u32,
    pub bytes_per_block: u32,
    pub play_begin: u32,
    pub play_length: u32,
    pub loop_begin: u32,
    pub loop_length: u32,
    pub loop_count: u8,
    pub encoder_version: u8,
    pub block_count: u16,
}

const _: () = assert!(core::mem::size_of::<KraitWaveFormatEx>() == 18);
const _: () = assert!(core::mem::size_of::<KraitXma2WaveFormatEx>() == 52);

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitAudioBuffer {
    pub flags: u32,
    pub audio_bytes: u32,
    pub audio_data: *const u8,
    pub play_begin: u32,
    pub play_length: u32,
    pub loop_begin: u32,
    pub loop_length: u32,
    pub loop_count: u32,
    pub context: *mut c_void,
}

impl Default for KraitAudioBuffer {
    fn default() -> Self {
        Self {
            flags: 0,
            audio_bytes: 0,
            audio_data: std::ptr::null(),
            play_begin: 0,
            play_length: 0,
            loop_begin: 0,
            loop_length: 0,
            loop_count: 0,
            context: std::ptr::null_mut(),
        }
    }
}
