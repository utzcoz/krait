// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{alloc_token, copy_cstr_out, MINI_PNG, MINI_WAV};
use krait_abi::{
    KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_NO_MEMORY,
    KRAIT_STATUS_SUCCESS,
};
use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static CLOSED_CAPTION_ENABLED: AtomicBool = AtomicBool::new(false);
static CAPTURE_ENABLED: AtomicBool = AtomicBool::new(true);
static STREAMING_INITIALIZED: AtomicBool = AtomicBool::new(false);
static NEXT_HYPOTHESIS_ID: AtomicU32 = AtomicU32::new(1);

struct SpeechSynthObj {
    _default_voice: bool,
}

struct SpeechStreamObj {
    data: Vec<u8>,
}

struct CaptureStreamObj {
    data: Vec<u8>,
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechSynthesizerCreate(out_handle: *mut *mut c_void) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_handle = Box::into_raw(Box::new(SpeechSynthObj {
        _default_voice: true,
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechSynthesizerCloseHandle(handle: *mut c_void) -> i32 {
    if handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    drop(Box::from_raw(handle.cast::<SpeechSynthObj>()));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechSynthesizerCreateStreamFromText(
    synth: *mut c_void,
    _text: *const c_char,
    out_stream: *mut *mut c_void,
) -> i32 {
    if synth.is_null() || out_stream.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_stream = Box::into_raw(Box::new(SpeechStreamObj {
        data: MINI_WAV.to_vec(),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechSynthesizerCreateStreamFromSsml(
    synth: *mut c_void,
    ssml: *const c_char,
    out_stream: *mut *mut c_void,
) -> i32 {
    XSpeechSynthesizerCreateStreamFromText(synth, ssml, out_stream)
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechSynthesizerGetStreamDataSize(
    stream: *mut c_void,
    out_size: *mut usize,
) -> i32 {
    if stream.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = (*stream.cast::<SpeechStreamObj>()).data.len();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechSynthesizerGetStreamData(
    stream: *mut c_void,
    buf_size: usize,
    buf: *mut u8,
    out_written: *mut usize,
) -> i32 {
    if stream.is_null() || buf.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let s = &*stream.cast::<SpeechStreamObj>();
    if buf_size < s.data.len() {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::copy_nonoverlapping(s.data.as_ptr(), buf, s.data.len());
    if !out_written.is_null() {
        *out_written = s.data.len();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechSynthesizerCloseStreamHandle(stream: *mut c_void) -> i32 {
    if stream.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    drop(Box::from_raw(stream.cast::<SpeechStreamObj>()));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechSynthesizerEnumerateInstalledVoices(
    _ctx: *mut c_void,
    _cb: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechSynthesizerSetCustomVoice(
    _synth: *mut c_void,
    _voice_id: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechSynthesizerSetDefaultVoice(_synth: *mut c_void) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechToTextBeginHypothesisString(
    _speaker: *const c_char,
    _content: *const c_char,
    _format: u32,
    out_hypothesis_id: *mut u32,
) -> i32 {
    if out_hypothesis_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_hypothesis_id = NEXT_HYPOTHESIS_ID.fetch_add(1, Ordering::Relaxed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechToTextCancelHypothesisString(_id: u32) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechToTextFinalizeHypothesisString(
    _id: u32,
    _content: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechToTextSendString(
    _speaker: *const c_char,
    _content: *const c_char,
    _format: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechToTextSetPositionHint(_hint: u32) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSpeechToTextUpdateHypothesisString(
    _id: u32,
    _content: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppBroadcastGetStatus(
    _user: *mut c_void,
    out_status: *mut u32,
) -> i32 {
    if out_status.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_status = 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppBroadcastIsAppBroadcasting() -> u8 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XAppBroadcastRegisterIsAppBroadcastingChanged(
    _queue: *mut c_void,
    _ctx: *mut c_void,
    _cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppBroadcastShowUI(_user: *mut c_void) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppBroadcastUnregisterIsAppBroadcastingChanged(
    token: u64,
    _wait: u8,
) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureCloseLocalStream(handle: *mut c_void) -> i32 {
    if handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    drop(Box::from_raw(handle.cast::<CaptureStreamObj>()));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureCloseScreenshotStream(handle: *mut c_void) -> i32 {
    XAppCaptureCloseLocalStream(handle)
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureDisableRecord() -> i32 {
    CAPTURE_ENABLED.store(false, Ordering::Relaxed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureEnableRecord() -> i32 {
    CAPTURE_ENABLED.store(true, Ordering::Relaxed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureGetVideoCaptureSettings(out_settings: *mut u8) -> i32 {
    if out_settings.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    ptr::write_bytes(out_settings, 0, 24);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureMetadataAddDoubleEvent(
    _name: *const c_char,
    _value: f64,
    _ev_type: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureMetadataAddInt32Event(
    _name: *const c_char,
    _value: i32,
    _ev_type: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureMetadataAddStringEvent(
    _name: *const c_char,
    _value: *const c_char,
    _ev_type: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureMetadataRemainingStorageBytesAvailable(
    out_value: *mut u64,
) -> i32 {
    if out_value.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_value = 1024 * 1024;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureMetadataStartDoubleState(
    _name: *const c_char,
    _value: f64,
    _ev_type: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureMetadataStartInt32State(
    _name: *const c_char,
    _value: i32,
    _ev_type: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureMetadataStartStringState(
    _name: *const c_char,
    _value: *const c_char,
    _ev_type: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureMetadataStopAllStates() -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureMetadataStopState(_name: *const c_char) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureOpenScreenshotStream(
    _local_id: *const c_char,
    _kind: u32,
    out_handle: *mut *mut c_void,
    out_total: *mut u64,
) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_handle = Box::into_raw(Box::new(CaptureStreamObj {
        data: MINI_PNG.to_vec(),
    }))
    .cast();
    if !out_total.is_null() {
        *out_total = MINI_PNG.len() as u64;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureReadLocalStream(
    handle: *mut c_void,
    start_offset: usize,
    bytes_to_read: u32,
    buffer: *mut u8,
    bytes_written: *mut u32,
) -> i32 {
    if handle.is_null() || buffer.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let s = &*handle.cast::<CaptureStreamObj>();
    let n = if start_offset < s.data.len() {
        (s.data.len() - start_offset).min(bytes_to_read as usize)
    } else {
        0
    };
    if n > 0 {
        ptr::copy_nonoverlapping(s.data.as_ptr().add(start_offset), buffer, n);
    }
    if !bytes_written.is_null() {
        *bytes_written = n as u32;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureReadScreenshotStream(
    handle: *mut c_void,
    start_offset: u64,
    bytes_to_read: u32,
    buffer: *mut u8,
    bytes_written: *mut u32,
) -> i32 {
    XAppCaptureReadLocalStream(
        handle,
        start_offset as usize,
        bytes_to_read,
        buffer,
        bytes_written,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureRecordDiagnosticClip(
    _start: i64,
    _duration_ms: u32,
    _prefix: *const c_char,
    result: *mut u8,
) -> i32 {
    if !result.is_null() {
        ptr::write_bytes(result, 0, 256);
    }
    KRAIT_STATUS_SUCCESS
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XAppCaptureLocalResult {
    pub clip_handle: *mut c_void,
    pub file_size_in_bytes: usize,
    pub clip_start_timestamp: [u16; 8],
    pub duration_in_ms: u64,
    pub width: u32,
    pub height: u32,
    pub encoding: u32,
    pub color_format: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XClosedCaptionProperties {
    pub background_color: u32,
    pub font_color: u32,
    pub window_color: u32,
    pub font_edge_attribute: u32,
    pub font_style: u32,
    pub font_scale_bits: u32,
    pub enabled: u8,
    pub pad: [u8; 3],
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureRecordTimespan(
    _start: *const i64,
    _duration_ms: u32,
    result: *mut u8,
) -> i32 {
    if !result.is_null() {
        ptr::write_bytes(result, 0, std::mem::size_of::<XAppCaptureLocalResult>());
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureRegisterMetadataPurged(
    _queue: *mut c_void,
    _ctx: *mut c_void,
    _cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureTakeDiagnosticScreenshot(
    _gamescreen_only: u8,
    _capture_flags: u32,
    _filename_prefix: *const c_char,
    result: *mut u8,
) -> i32 {
    if !result.is_null() {
        ptr::write_bytes(result, 0, 256);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureTakeScreenshot(
    _user: *mut c_void,
    local_id: *mut c_char,
) -> i32 {
    if !local_id.is_null() {
        return copy_cstr_out(local_id, 64, "krait-shot-0001", ptr::null_mut());
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAppCaptureUnRegisterMetadataPurged(token: u64, _wait: u8) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetClientCount() -> u32 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetClientIPAddress(
    _client: u64,
    size: usize,
    ip: *mut c_char,
) -> i32 {
    if !ip.is_null() && size > 0 {
        *ip = 0;
    }
    KRAIT_STATUS_NOT_FOUND
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetClients(
    _count: u32,
    _clients: *mut u64,
    out_used: *mut u32,
) -> i32 {
    if !out_used.is_null() {
        *out_used = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetConnectionState(_client: u64) -> u32 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetDisplayDetails(
    _client: u64,
    _max_pixels: u32,
    _widest: f32,
    _tallest: f32,
    out_details: *mut u8,
) -> i32 {
    if out_details.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    ptr::write_bytes(out_details, 0, 32);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetLastFrameDisplayed(
    _client: u64,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetServerLocationNameSize() -> usize {
    6
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetServerLocationName(
    size: usize,
    name: *mut c_char,
) -> i32 {
    copy_cstr_out(name, size, "local", ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetSessionId(
    _client: u64,
    size: usize,
    session_id: *mut c_char,
) -> i32 {
    copy_cstr_out(session_id, size, "", ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetStreamAddedLatency(
    _client: u64,
    avg_us: *mut u32,
    std_dev_us: *mut u32,
) -> i32 {
    if !avg_us.is_null() {
        *avg_us = 0;
    }
    if !std_dev_us.is_null() {
        *std_dev_us = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetStreamPhysicalDimensions(
    _client: u64,
    width_mm: *mut u32,
    height_mm: *mut u32,
) -> i32 {
    if !width_mm.is_null() {
        *width_mm = 0;
    }
    if !height_mm.is_null() {
        *height_mm = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetTouchBundleVersionNameSize(_client: u64) -> usize {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingGetTouchBundleVersion(
    _client: u64,
    version: *mut u8,
    name_size: usize,
    name: *mut c_char,
) -> i32 {
    if !version.is_null() {
        ptr::write_bytes(
            version,
            0,
            std::mem::size_of::<crate::package_system::XVersion>(),
        );
    }
    if !name.is_null() && name_size > 0 {
        *name = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingHideTouchControls() {}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingHideTouchControlsOnClient(_client: u64) {}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingInitialize() -> i32 {
    STREAMING_INITIALIZED.store(true, Ordering::Relaxed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingIsStreaming() -> u8 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingIsTouchInputEnabled(
    _client: u64,
    out_enabled: *mut u8,
) -> i32 {
    if out_enabled.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_enabled = 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingRegisterClientPropertiesChanged(
    _client: u64,
    _queue: *mut c_void,
    _ctx: *mut c_void,
    _cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingRegisterConnectionStateChanged(
    _queue: *mut c_void,
    _ctx: *mut c_void,
    _cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingSetResolution(_width: u32, _height: u32) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingShowTouchControlLayout(_layout: *const c_char) {}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingShowTouchControlLayoutOnClient(
    _client: u64,
    _layout: *const c_char,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingShowTouchControlsWithStateUpdate(
    _layout: *const c_char,
    _count: u32,
    _ops: *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingShowTouchControlsWithStateUpdateOnClient(
    _client: u64,
    _layout: *const c_char,
    _count: u32,
    _ops: *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingUninitialize() {
    STREAMING_INITIALIZED.store(false, Ordering::Relaxed);
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingUnregisterClientPropertiesChanged(
    _client: u64,
    token: u64,
    _wait: u8,
) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingUnregisterConnectionStateChanged(
    token: u64,
    _wait: u8,
) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingUpdateTouchControlsState(
    _count: u32,
    _ops: *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameStreamingUpdateTouchControlsStateOnClient(
    _client: u64,
    _count: u32,
    _ops: *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XClosedCaptionGetProperties(out_props: *mut u8) -> i32 {
    if out_props.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let props = XClosedCaptionProperties {
        font_scale_bits: 0x3F80_0000,
        enabled: u8::from(CLOSED_CAPTION_ENABLED.load(Ordering::Relaxed)),
        ..Default::default()
    };
    ptr::write_unaligned(out_props.cast::<XClosedCaptionProperties>(), props);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XClosedCaptionSetEnabled(enabled: u8) -> i32 {
    CLOSED_CAPTION_ENABLED.store(enabled != 0, Ordering::Relaxed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XHighContrastGetMode(out_mode: *mut u32) -> i32 {
    if out_mode.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_mode = 0;
    KRAIT_STATUS_SUCCESS
}
