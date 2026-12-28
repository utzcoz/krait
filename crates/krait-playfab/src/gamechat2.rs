// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::{Mutex, OnceLock};

struct Chat2State {
    initialized: bool,
    users: Vec<u64>,
    bitrate: u32,
    mic_muted: bool,
    remote_muted: HashMap<u64, bool>,
    relationships: HashMap<u64, u32>,
    stt_enabled: bool,
}

fn chat2_state() -> &'static Mutex<Chat2State> {
    static ST: OnceLock<Mutex<Chat2State>> = OnceLock::new();
    ST.get_or_init(|| {
        Mutex::new(Chat2State {
            initialized: false,
            users: Vec::new(),
            bitrate: 24_000,
            mic_muted: false,
            remote_muted: HashMap::new(),
            relationships: HashMap::new(),
            stt_enabled: false,
        })
    })
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2Initialize(_max_users: u32) -> i32 {
    chat2_state().lock().unwrap().initialized = true;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2Cleanup() -> i32 {
    let mut st = chat2_state().lock().unwrap();
    st.initialized = false;
    st.users.clear();
    st.remote_muted.clear();
    st.relationships.clear();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2AddLocalUser(xuid: u64) -> i32 {
    let mut st = chat2_state().lock().unwrap();
    if !st.users.contains(&xuid) {
        st.users.push(xuid);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2AddRemoteUser(xuid: u64, _endpoint_id: u64) -> i32 {
    GameChat2AddLocalUser(xuid)
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2RemoveUser(xuid: u64) -> i32 {
    let mut st = chat2_state().lock().unwrap();
    st.users.retain(|&u| u != xuid);
    st.remote_muted.remove(&xuid);
    st.relationships.remove(&xuid);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2GetUsers(out_count: *mut u32, out_xuids: *mut u64) -> i32 {
    if out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = chat2_state().lock().unwrap();
    let cap = *out_count as usize;
    *out_count = st.users.len() as u32;
    if !out_xuids.is_null() && cap > 0 {
        let n = st.users.len().min(cap);
        ptr::copy_nonoverlapping(st.users.as_ptr(), out_xuids, n);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2StartProcessingStateChanges(
    out_count: *mut u32,
    out_changes: *mut *const *const c_void,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    if !out_changes.is_null() {
        *out_changes = ptr::null();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2FinishProcessingStateChanges(
    _count: u32,
    _changes: *const *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2StartProcessingDataFrames(
    out_count: *mut u32,
    out_frames: *mut *const *const c_void,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    if !out_frames.is_null() {
        *out_frames = ptr::null();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2FinishProcessingDataFrames(
    _count: u32,
    _frames: *const *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2ProcessIncomingData(
    _source_endpoint_id: u64,
    _data_size: u32,
    _data: *const u8,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetMemoryCallbacks(
    _alloc_fn: *mut c_void,
    _free_fn: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetThreadProcessor(_ty: u32, _processor: u32) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetAudioEncodingBitrate(bitrate: u32) -> i32 {
    chat2_state().lock().unwrap().bitrate = bitrate;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetCommunicationRelationship(
    target_xuid: u64,
    relationship: u32,
) -> i32 {
    chat2_state()
        .lock()
        .unwrap()
        .relationships
        .insert(target_xuid, relationship);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2GetCommunicationRelationship(
    target_xuid: u64,
    out_relationship: *mut u32,
) -> i32 {
    if out_relationship.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_relationship = chat2_state()
        .lock()
        .unwrap()
        .relationships
        .get(&target_xuid)
        .copied()
        .unwrap_or(0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetMicrophoneMuted(muted: u8) -> i32 {
    chat2_state().lock().unwrap().mic_muted = muted != 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2GetMicrophoneMuted(out_muted: *mut u8) -> i32 {
    if out_muted.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_muted = u8::from(chat2_state().lock().unwrap().mic_muted);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetRemoteUserMuted(target_xuid: u64, muted: u8) -> i32 {
    chat2_state()
        .lock()
        .unwrap()
        .remote_muted
        .insert(target_xuid, muted != 0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2GetRemoteUserMuted(
    target_xuid: u64,
    out_muted: *mut u8,
) -> i32 {
    if out_muted.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_muted = u8::from(
        chat2_state()
            .lock()
            .unwrap()
            .remote_muted
            .get(&target_xuid)
            .copied()
            .unwrap_or(false),
    );
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SendChatText(_text: *const c_char) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetSpeechToTextConversionPreference(enabled: u8) -> i32 {
    chat2_state().lock().unwrap().stt_enabled = enabled != 0;
    KRAIT_STATUS_SUCCESS
}
