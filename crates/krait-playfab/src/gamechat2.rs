// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::sync::{Mutex, OnceLock};

pub const GAMECHAT2_STATE_CHANGE_TEXT_RECEIVED: u32 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GameChat2TextMessageStateChange {
    pub state_change_type: u32,
    pub sender_xuid: u64,
    pub message: *const c_char,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GameChat2DataFrame {
    pub endpoint_id: u64,
    pub data_size: u32,
    pub data: *const u8,
}

struct ActiveChatBatch {
    _ptrs: Box<[*const c_void]>,
    changes: Box<[GameChat2TextMessageStateChange]>,
    _texts: Vec<CString>,
}

struct ActiveFrameBatch {
    _ptrs: Box<[*const c_void]>,
    frames: Box<[GameChat2DataFrame]>,
    _payloads: Vec<Vec<u8>>,
}

unsafe impl Send for ActiveChatBatch {}
unsafe impl Send for ActiveFrameBatch {}

struct Chat2State {
    initialized: bool,
    users: Vec<u64>,
    bitrate: u32,
    mic_muted: bool,
    remote_muted: HashMap<u64, bool>,
    relationships: HashMap<u64, u32>,
    stt_enabled: bool,
    pending_texts: Vec<(u64, CString)>,
    active_chat_batches: HashMap<usize, ActiveChatBatch>,
    pending_frames: Vec<(u64, Vec<u8>)>,
    active_frame_batches: HashMap<usize, ActiveFrameBatch>,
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
            pending_texts: Vec::new(),
            active_chat_batches: HashMap::new(),
            pending_frames: Vec::new(),
            active_frame_batches: HashMap::new(),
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
    let mut st = chat2_state().lock().unwrap();
    if st.pending_texts.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let items = std::mem::take(&mut st.pending_texts);
    let mut texts = Vec::with_capacity(items.len());
    let mut raw_changes = Vec::with_capacity(items.len());
    for (xuid, cstr) in items {
        raw_changes.push(GameChat2TextMessageStateChange {
            state_change_type: GAMECHAT2_STATE_CHANGE_TEXT_RECEIVED,
            sender_xuid: xuid,
            message: cstr.as_ptr(),
        });
        texts.push(cstr);
    }
    let changes = raw_changes.into_boxed_slice();
    let ptrs: Box<[*const c_void]> = changes
        .iter()
        .map(|sc| (sc as *const GameChat2TextMessageStateChange).cast::<c_void>())
        .collect::<Vec<_>>()
        .into_boxed_slice();
    let count = ptrs.len() as u32;
    let array_ptr = ptrs.as_ptr();
    st.active_chat_batches.insert(
        array_ptr as usize,
        ActiveChatBatch {
            _ptrs: ptrs,
            changes,
            _texts: texts,
        },
    );
    if !out_count.is_null() {
        *out_count = count;
    }
    if !out_changes.is_null() {
        *out_changes = array_ptr;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2FinishProcessingStateChanges(
    _count: u32,
    changes: *const *const c_void,
) -> i32 {
    if !changes.is_null() {
        let mut st = chat2_state().lock().unwrap();
        if let Some(b) = st.active_chat_batches.remove(&(changes as usize)) {
            let _ = b.changes.len();
            drop(b);
        }
    }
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
    let mut st = chat2_state().lock().unwrap();
    if st.pending_frames.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let items = std::mem::take(&mut st.pending_frames);
    let mut payloads = Vec::with_capacity(items.len());
    let mut raw_frames = Vec::with_capacity(items.len());
    for (ep, bytes) in items {
        raw_frames.push(GameChat2DataFrame {
            endpoint_id: ep,
            data_size: bytes.len() as u32,
            data: if bytes.is_empty() {
                ptr::null()
            } else {
                bytes.as_ptr()
            },
        });
        payloads.push(bytes);
    }
    let frames = raw_frames.into_boxed_slice();
    let ptrs: Box<[*const c_void]> = frames
        .iter()
        .map(|fr| (fr as *const GameChat2DataFrame).cast::<c_void>())
        .collect::<Vec<_>>()
        .into_boxed_slice();
    let count = ptrs.len() as u32;
    let array_ptr = ptrs.as_ptr();
    st.active_frame_batches.insert(
        array_ptr as usize,
        ActiveFrameBatch {
            _ptrs: ptrs,
            frames,
            _payloads: payloads,
        },
    );
    if !out_count.is_null() {
        *out_count = count;
    }
    if !out_frames.is_null() {
        *out_frames = array_ptr;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2FinishProcessingDataFrames(
    _count: u32,
    frames: *const *const c_void,
) -> i32 {
    if !frames.is_null() {
        let mut st = chat2_state().lock().unwrap();
        if let Some(b) = st.active_frame_batches.remove(&(frames as usize)) {
            let _ = b.frames.len();
            drop(b);
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2ProcessIncomingData(
    source_endpoint_id: u64,
    data_size: u32,
    data: *const u8,
) -> i32 {
    if data_size > 0 && !data.is_null() {
        let bytes = std::slice::from_raw_parts(data, data_size as usize).to_vec();
        chat2_state()
            .lock()
            .unwrap()
            .pending_frames
            .push((source_endpoint_id, bytes));
    }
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
pub unsafe extern "win64" fn GameChat2SendChatText(text: *const c_char) -> i32 {
    if !text.is_null() {
        let msg = CStr::from_ptr(text).to_owned();
        let mut st = chat2_state().lock().unwrap();
        let sender = st.users.first().copied().unwrap_or(0);
        st.pending_texts.push((sender, msg));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetSpeechToTextConversionPreference(enabled: u8) -> i32 {
    chat2_state().lock().unwrap().stt_enabled = enabled != 0;
    KRAIT_STATUS_SUCCESS
}
