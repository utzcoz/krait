// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{lock_or_recover, RawCString, RawSlice};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::sync::{Mutex, OnceLock};

const MAX_PRE_ENCODE_BUFFERS: usize = 256;
const MAX_POST_DECODE_SINK_BUFFERS: usize = 16;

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
    _ptrs: RawSlice<*const c_void>,
    changes: RawSlice<GameChat2TextMessageStateChange>,
    _texts: Vec<RawCString>,
}

struct ActiveFrameBatch {
    _ptrs: RawSlice<*const c_void>,
    frames: RawSlice<GameChat2DataFrame>,
    _payloads: Vec<RawSlice<u8>>,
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
    lock_or_recover(chat2_state()).initialized = true;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2Cleanup() -> i32 {
    let mut st = lock_or_recover(chat2_state());
    st.initialized = false;
    st.users.clear();
    st.remote_muted.clear();
    st.relationships.clear();
    st.pending_texts.clear();
    st.active_chat_batches.clear();
    st.pending_frames.clear();
    st.active_frame_batches.clear();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2AddLocalUser(xuid: u64) -> i32 {
    let mut st = lock_or_recover(chat2_state());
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
    let mut st = lock_or_recover(chat2_state());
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
    let st = lock_or_recover(chat2_state());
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
    if out_count.is_null() || out_changes.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = 0;
    *out_changes = ptr::null();
    let mut st = lock_or_recover(chat2_state());
    if st.pending_texts.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let items = std::mem::take(&mut st.pending_texts);
    let mut texts = Vec::with_capacity(items.len());
    let mut raw_changes = Vec::with_capacity(items.len());
    for (xuid, cstr) in items {
        let raw = RawCString::from_cstring(cstr);
        raw_changes.push(GameChat2TextMessageStateChange {
            state_change_type: GAMECHAT2_STATE_CHANGE_TEXT_RECEIVED,
            sender_xuid: xuid,
            message: raw.as_ptr(),
        });
        texts.push(raw);
    }
    let changes = RawSlice::from_vec(raw_changes);
    let changes_base = changes.as_mut_ptr();
    let ptrs_vec: Vec<*const c_void> = (0..changes.len())
        .map(|i| changes_base.add(i).cast::<c_void>().cast_const())
        .collect();
    let ptrs = RawSlice::from_vec(ptrs_vec);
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
    *out_count = count;
    *out_changes = array_ptr;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2FinishProcessingStateChanges(
    _count: u32,
    changes: *const *const c_void,
) -> i32 {
    if !changes.is_null() {
        let mut st = lock_or_recover(chat2_state());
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
    if out_count.is_null() || out_frames.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = 0;
    *out_frames = ptr::null();
    let mut st = lock_or_recover(chat2_state());
    if st.pending_frames.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let items = std::mem::take(&mut st.pending_frames);
    let mut payloads = Vec::with_capacity(items.len());
    let mut raw_frames = Vec::with_capacity(items.len());
    for (ep, bytes) in items {
        let payload = RawSlice::from_vec(bytes);
        raw_frames.push(GameChat2DataFrame {
            endpoint_id: ep,
            data_size: payload.len() as u32,
            data: payload.as_ptr(),
        });
        payloads.push(payload);
    }
    let frames = RawSlice::from_vec(raw_frames);
    let frames_base = frames.as_mut_ptr();
    let ptrs_vec: Vec<*const c_void> = (0..frames.len())
        .map(|i| frames_base.add(i).cast::<c_void>().cast_const())
        .collect();
    let ptrs = RawSlice::from_vec(ptrs_vec);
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
    *out_count = count;
    *out_frames = array_ptr;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2FinishProcessingDataFrames(
    _count: u32,
    frames: *const *const c_void,
) -> i32 {
    if !frames.is_null() {
        let mut st = lock_or_recover(chat2_state());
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
        lock_or_recover(chat2_state())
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
    lock_or_recover(chat2_state()).bitrate = bitrate;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetCommunicationRelationship(
    target_xuid: u64,
    relationship: u32,
) -> i32 {
    lock_or_recover(chat2_state())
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
    *out_relationship = lock_or_recover(chat2_state())
        .relationships
        .get(&target_xuid)
        .copied()
        .unwrap_or(0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetMicrophoneMuted(muted: u8) -> i32 {
    lock_or_recover(chat2_state()).mic_muted = muted != 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2GetMicrophoneMuted(out_muted: *mut u8) -> i32 {
    if out_muted.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_muted = u8::from(lock_or_recover(chat2_state()).mic_muted);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetRemoteUserMuted(target_xuid: u64, muted: u8) -> i32 {
    lock_or_recover(chat2_state())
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
        lock_or_recover(chat2_state())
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
        let mut st = lock_or_recover(chat2_state());
        let sender = st.users.first().copied().unwrap_or(0);
        st.pending_texts.push((sender, msg));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChat2SetSpeechToTextConversionPreference(enabled: u8) -> i32 {
    lock_or_recover(chat2_state()).stt_enabled = enabled != 0;
    KRAIT_STATUS_SUCCESS
}

// ============================================================================
// Standard WinGDK GameChat2 C API (72 exports)
// ============================================================================

pub const GAME_CHAT_AUDIO_ENCODING_BITRATE_DEFAULT: u32 = 24_000;
pub const GAME_CHAT_INDICATOR_SILENT: u32 = 0;
pub const GAME_CHAT_INDICATOR_TALKING: u32 = 1;
pub const GAME_CHAT_INDICATOR_LOCAL_MICROPHONE_MUTED: u32 = 2;
pub const GAME_CHAT_STATE_CHANGE_TEXT_CHAT_RECEIVED: u32 = 0;
pub const GAME_CHAT_STATE_CHANGE_TRANSCRIBED_CHAT_RECEIVED: u32 = 1;
pub const GAME_CHAT_STATE_CHANGE_TEXT_CONVERSION_PREFERENCE_CHANGED: u32 = 2;
pub const GAME_CHAT_STATE_CHANGE_COMMUNICATION_RELATIONSHIP_ADJUSTER_CHANGED: u32 = 3;
pub const GAME_CHAT_STREAM_STATE_CHANGE_PRE_ENCODE_CREATED: u32 = 0;
pub const GAME_CHAT_STREAM_STATE_CHANGE_PRE_ENCODE_CLOSED: u32 = 1;
pub const GAME_CHAT_STREAM_STATE_CHANGE_PRE_ENCODE_DESTROYED: u32 = 2;
pub const GAME_CHAT_STREAM_STATE_CHANGE_POST_DECODE_SOURCE_CREATED: u32 = 3;
pub const GAME_CHAT_STREAM_STATE_CHANGE_POST_DECODE_SOURCE_CLOSED: u32 = 4;
pub const GAME_CHAT_STREAM_STATE_CHANGE_POST_DECODE_SOURCE_DESTROYED: u32 = 5;
pub const GAME_CHAT_STREAM_STATE_CHANGE_POST_DECODE_SINK_CREATED: u32 = 6;
pub const GAME_CHAT_STREAM_STATE_CHANGE_POST_DECODE_SINK_CLOSED: u32 = 7;
pub const GAME_CHAT_STREAM_STATE_CHANGE_POST_DECODE_SINK_DESTROYED: u32 = 8;

pub type GameChatMemAllocFunc =
    unsafe extern "win64" fn(size: usize, memory_type_id: u32) -> *mut c_void;
pub type GameChatMemFreeFunc = unsafe extern "win64" fn(pointer: *mut c_void, memory_type_id: u32);

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GameChatAudioFormat {
    pub sample_rate: u32,
    pub channel_mask: u32,
    pub channel_count: u16,
    pub bits_per_sample: u16,
    pub sample_type: u32,
    pub is_interleaved: u8,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GameChatStateChange {
    pub state_change_type: u32,
    pub sender: *mut c_void,
    pub message_utf16: *const u16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GameChatDataFrame {
    pub target_endpoint_count: u32,
    pub target_endpoint_identifiers: *const *mut c_void,
    pub transport_requirement: u32,
    pub packet_byte_count: u32,
    pub packet_buffer: *const u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GameChatStreamStateChange {
    pub state_change_type: u32,
    pub stream_handle: *mut c_void,
}

#[derive(Clone)]
struct ChatUserEntry {
    handle: usize,
    xuid_utf16: Vec<u16>,
    is_local: bool,
    _endpoint_id: usize,
    custom_context: usize,
    mic_muted: bool,
    remote_muted: bool,
    volume: f32,
    stt_enabled: bool,
    tts_enabled: bool,
    relationships: HashMap<usize, u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChatStreamKind {
    PreEncode,
    PostDecodeSource,
    PostDecodeSink,
}

struct ChatStreamEntry {
    handle: usize,
    kind: ChatStreamKind,
    is_open: bool,
    custom_context: usize,
    device_id_utf16: Vec<u16>,
    users: Vec<usize>,
    preprocessed_format: GameChatAudioFormat,
    processed_format: GameChatAudioFormat,
    queued_buffers: VecDeque<Vec<u8>>,
    checked_out_buffers: HashMap<usize, RawSlice<u8>>,
}

struct ChatMgrActiveStateBatch {
    _ptrs: RawSlice<*const c_void>,
    _changes: RawSlice<GameChatStateChange>,
    _texts: Vec<RawSlice<u16>>,
}

struct ChatMgrActiveFrameBatch {
    _ptrs: RawSlice<*const c_void>,
    _frames: RawSlice<GameChatDataFrame>,
    _payloads: Vec<RawSlice<u8>>,
    _endpoints: Vec<RawSlice<*mut c_void>>,
}

struct ChatMgrActiveStreamBatch {
    _ptrs: RawSlice<*const c_void>,
    _changes: RawSlice<GameChatStreamStateChange>,
}

unsafe impl Send for ChatMgrActiveStateBatch {}
unsafe impl Send for ChatMgrActiveFrameBatch {}
unsafe impl Send for ChatMgrActiveStreamBatch {}

struct ChatManagerState {
    initialized: bool,
    next_id: usize,
    audio_bitrate: u32,
    audio_manipulation_mode: u32,
    debug_memory_mode: u32,
    legacy_uwp_era_compat: bool,
    mem_alloc: usize,
    mem_free: usize,
    thread_processors: HashMap<u32, u32>,
    thread_affinities: HashMap<u32, u64>,
    users: Vec<ChatUserEntry>,
    streams: Vec<ChatStreamEntry>,
    pending_state_changes: Vec<(u32, usize, Vec<u16>)>,
    pending_data_frames: Vec<(usize, Vec<u8>)>,
    pending_stream_changes: Vec<(u32, usize)>,
    active_state_batches: HashMap<usize, ChatMgrActiveStateBatch>,
    active_frame_batches: HashMap<usize, ChatMgrActiveFrameBatch>,
    active_stream_batches: HashMap<usize, ChatMgrActiveStreamBatch>,
    last_fail_fast: Option<String>,
}

impl Default for ChatManagerState {
    fn default() -> Self {
        Self {
            initialized: false,
            next_id: 0x1000,
            audio_bitrate: GAME_CHAT_AUDIO_ENCODING_BITRATE_DEFAULT,
            audio_manipulation_mode: 0,
            debug_memory_mode: 0,
            legacy_uwp_era_compat: false,
            mem_alloc: 0,
            mem_free: 0,
            thread_processors: HashMap::new(),
            thread_affinities: HashMap::new(),
            users: Vec::new(),
            streams: Vec::new(),
            pending_state_changes: Vec::new(),
            pending_data_frames: Vec::new(),
            pending_stream_changes: Vec::new(),
            active_state_batches: HashMap::new(),
            active_frame_batches: HashMap::new(),
            active_stream_batches: HashMap::new(),
            last_fail_fast: None,
        }
    }
}

fn chat_mgr_state() -> &'static Mutex<ChatManagerState> {
    static ST: OnceLock<Mutex<ChatManagerState>> = OnceLock::new();
    ST.get_or_init(|| Mutex::new(ChatManagerState::default()))
}

unsafe fn utf16_ptr_to_vec(p: *const u16) -> Vec<u16> {
    if p.is_null() {
        return vec![0];
    }
    let mut len = 0usize;
    while *p.add(len) != 0 && len < 256 {
        len += 1;
    }
    let mut v = Vec::with_capacity(len + 1);
    v.extend_from_slice(std::slice::from_raw_parts(p, len));
    v.push(0);
    v
}

fn default_pcm_format() -> GameChatAudioFormat {
    GameChatAudioFormat {
        sample_rate: 48_000,
        channel_mask: 0x4,
        channel_count: 1,
        bits_per_sample: 16,
        sample_type: 0,
        is_interleaved: 1,
        _pad: [0; 3],
    }
}

fn alloc_handle(st: &mut ChatManagerState) -> usize {
    let id = st.next_id;
    st.next_id = st.next_id.wrapping_add(1).max(0x1000);
    id
}

fn find_user_mut(st: &mut ChatManagerState, handle: *mut c_void) -> Option<&mut ChatUserEntry> {
    let key = handle as usize;
    st.users.iter_mut().find(|u| u.handle == key)
}

fn find_user(st: &ChatManagerState, handle: *mut c_void) -> Option<&ChatUserEntry> {
    let key = handle as usize;
    st.users.iter().find(|u| u.handle == key)
}

fn find_stream_mut(
    st: &mut ChatManagerState,
    handle: *mut c_void,
    kind: ChatStreamKind,
) -> Option<&mut ChatStreamEntry> {
    let key = handle as usize;
    st.streams
        .iter_mut()
        .find(|s| s.handle == key && s.kind == kind)
}

fn find_stream(
    st: &ChatManagerState,
    handle: *mut c_void,
    kind: ChatStreamKind,
) -> Option<&ChatStreamEntry> {
    let key = handle as usize;
    st.streams
        .iter()
        .find(|s| s.handle == key && s.kind == kind)
}

fn add_user_internal(
    st: &mut ChatManagerState,
    xuid_utf16: Vec<u16>,
    is_local: bool,
    _endpoint_id: usize,
) -> *mut c_void {
    if let Some(existing) = st
        .users
        .iter()
        .find(|u| u.xuid_utf16 == xuid_utf16 && u.is_local == is_local)
    {
        return existing.handle as *mut c_void;
    }
    let handle = alloc_handle(st);
    st.users.push(ChatUserEntry {
        handle,
        xuid_utf16,
        is_local,
        _endpoint_id,
        custom_context: 0,
        mic_muted: false,
        remote_muted: false,
        volume: 1.0,
        stt_enabled: false,
        tts_enabled: false,
        relationships: HashMap::new(),
    });
    if is_local {
        let pre_h = alloc_handle(st);
        st.streams.push(ChatStreamEntry {
            handle: pre_h,
            kind: ChatStreamKind::PreEncode,
            is_open: true,
            custom_context: 0,
            device_id_utf16: vec![0],
            users: vec![handle],
            preprocessed_format: default_pcm_format(),
            processed_format: default_pcm_format(),
            queued_buffers: VecDeque::new(),
            checked_out_buffers: HashMap::new(),
        });
        st.pending_stream_changes
            .push((GAME_CHAT_STREAM_STATE_CHANGE_PRE_ENCODE_CREATED, pre_h));
        let sink_h = alloc_handle(st);
        st.streams.push(ChatStreamEntry {
            handle: sink_h,
            kind: ChatStreamKind::PostDecodeSink,
            is_open: true,
            custom_context: 0,
            device_id_utf16: "default\0".encode_utf16().collect(),
            users: vec![handle],
            preprocessed_format: default_pcm_format(),
            processed_format: default_pcm_format(),
            queued_buffers: VecDeque::new(),
            checked_out_buffers: HashMap::new(),
        });
        st.pending_stream_changes.push((
            GAME_CHAT_STREAM_STATE_CHANGE_POST_DECODE_SINK_CREATED,
            sink_h,
        ));
    } else {
        let src_h = alloc_handle(st);
        st.streams.push(ChatStreamEntry {
            handle: src_h,
            kind: ChatStreamKind::PostDecodeSource,
            is_open: true,
            custom_context: 0,
            device_id_utf16: vec![0],
            users: vec![handle],
            preprocessed_format: default_pcm_format(),
            processed_format: default_pcm_format(),
            queued_buffers: VecDeque::new(),
            checked_out_buffers: HashMap::new(),
        });
        st.pending_stream_changes.push((
            GAME_CHAT_STREAM_STATE_CHANGE_POST_DECODE_SOURCE_CREATED,
            src_h,
        ));
    }
    handle as *mut c_void
}

unsafe fn write_stream_list(
    st: &ChatManagerState,
    kind: ChatStreamKind,
    out_count: *mut u32,
    out_streams: *mut *const *mut c_void,
    out_buf: *mut *mut c_void,
    buf_cap: u32,
) -> i32 {
    let matches: Vec<*mut c_void> = st
        .streams
        .iter()
        .filter(|s| s.kind == kind && s.is_open)
        .map(|s| s.handle as *mut c_void)
        .collect();
    if !out_count.is_null() {
        *out_count = matches.len() as u32;
    }
    if !out_buf.is_null() && buf_cap > 0 {
        let n = matches.len().min(buf_cap as usize);
        ptr::copy_nonoverlapping(matches.as_ptr(), out_buf, n);
    }
    if !out_streams.is_null() {
        *out_streams = ptr::null();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerInitialize(
    _max_chat_user_count: u32,
    _default_audio_render_volume: f32,
    _speech_to_text_conversion_privilege_check_disabled: u8,
    _combine_capture_buffers_into_single_packet: u8,
    _use_bluetooth_hf_profile: u8,
    audio_manipulation_mode: u32,
) -> i32 {
    let mut st = lock_or_recover(chat_mgr_state());
    st.initialized = true;
    st.audio_manipulation_mode = audio_manipulation_mode;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerCleanup() -> i32 {
    let mut st = lock_or_recover(chat_mgr_state());
    *st = ChatManagerState::default();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerAddLocalUser(
    xbox_user_id: *const u16,
    out_chat_user: *mut *mut c_void,
) -> i32 {
    if xbox_user_id.is_null() || out_chat_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let xuid = utf16_ptr_to_vec(xbox_user_id);
    let mut st = lock_or_recover(chat_mgr_state());
    *out_chat_user = add_user_internal(&mut st, xuid, true, 0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerAddRemoteUser(
    xbox_user_id: *const u16,
    endpoint_identifier: *mut c_void,
    out_chat_user: *mut *mut c_void,
) -> i32 {
    if xbox_user_id.is_null() || out_chat_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let xuid = utf16_ptr_to_vec(xbox_user_id);
    let mut st = lock_or_recover(chat_mgr_state());
    *out_chat_user = add_user_internal(&mut st, xuid, false, endpoint_identifier as usize);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerRemoveUser(chat_user: *mut c_void) -> i32 {
    if chat_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let key = chat_user as usize;
    let mut st = lock_or_recover(chat_mgr_state());
    st.users.retain(|u| u.handle != key);
    for u in &mut st.users {
        u.relationships.remove(&key);
    }
    let mut removed = Vec::new();
    st.streams.retain(|s| {
        if s.users.contains(&key) {
            let ty = match s.kind {
                ChatStreamKind::PreEncode => GAME_CHAT_STREAM_STATE_CHANGE_PRE_ENCODE_DESTROYED,
                ChatStreamKind::PostDecodeSource => {
                    GAME_CHAT_STREAM_STATE_CHANGE_POST_DECODE_SOURCE_DESTROYED
                }
                ChatStreamKind::PostDecodeSink => {
                    GAME_CHAT_STREAM_STATE_CHANGE_POST_DECODE_SINK_DESTROYED
                }
            };
            removed.push((ty, s.handle));
            false
        } else {
            true
        }
    });
    st.pending_stream_changes.extend(removed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerGetChatUsers(
    out_count: *mut u32,
    out_users: *mut *mut c_void,
) -> i32 {
    if out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let cap = *out_count as usize;
    *out_count = st.users.len() as u32;
    if !out_users.is_null() && cap > 0 {
        for (i, u) in st.users.iter().take(cap).enumerate() {
            *out_users.add(i) = u.handle as *mut c_void;
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerGetAudioEncodingBitrate(out_bitrate: *mut u32) -> i32 {
    if out_bitrate.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_bitrate = lock_or_recover(chat_mgr_state()).audio_bitrate;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerSetAudioEncodingBitrate(bitrate: u32) -> i32 {
    lock_or_recover(chat_mgr_state()).audio_bitrate = bitrate;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerGetAudioManipulationMode(out_mode: *mut u32) -> i32 {
    if out_mode.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_mode = lock_or_recover(chat_mgr_state()).audio_manipulation_mode;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerGetDebugMemoryMode(out_mode: *mut u32) -> i32 {
    if out_mode.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_mode = lock_or_recover(chat_mgr_state()).debug_memory_mode;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerSetDebugMemoryMode(mode: u32) -> i32 {
    lock_or_recover(chat_mgr_state()).debug_memory_mode = mode;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerSetLegacyUwpEraCompatModeEnabled(enabled: u8) -> i32 {
    lock_or_recover(chat_mgr_state()).legacy_uwp_era_compat = enabled != 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerSetMemFunctions(
    alloc_fn: Option<GameChatMemAllocFunc>,
    free_fn: Option<GameChatMemFreeFunc>,
) -> i32 {
    let mut st = lock_or_recover(chat_mgr_state());
    st.mem_alloc = alloc_fn.map(|f| f as usize).unwrap_or(0);
    st.mem_free = free_fn.map(|f| f as usize).unwrap_or(0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerGetMemFunctions(
    out_alloc: *mut Option<GameChatMemAllocFunc>,
    out_free: *mut Option<GameChatMemFreeFunc>,
) -> i32 {
    if out_alloc.is_null() || out_free.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    *out_alloc = if st.mem_alloc != 0 {
        Some(std::mem::transmute::<usize, GameChatMemAllocFunc>(
            st.mem_alloc,
        ))
    } else {
        None
    };
    *out_free = if st.mem_free != 0 {
        Some(std::mem::transmute::<usize, GameChatMemFreeFunc>(
            st.mem_free,
        ))
    } else {
        None
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerSetThreadProcessor(
    thread_type: u32,
    processor_number: u32,
) -> i32 {
    lock_or_recover(chat_mgr_state())
        .thread_processors
        .insert(thread_type, processor_number);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerGetThreadProcessor(
    thread_type: u32,
    out_processor: *mut u32,
) -> i32 {
    if out_processor.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_processor = lock_or_recover(chat_mgr_state())
        .thread_processors
        .get(&thread_type)
        .copied()
        .unwrap_or(0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerSetThreadAffinityMask(
    thread_type: u32,
    affinity_mask: u64,
) -> i32 {
    lock_or_recover(chat_mgr_state())
        .thread_affinities
        .insert(thread_type, affinity_mask);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerGetThreadAffinityMask(
    thread_type: u32,
    out_affinity_mask: *mut u64,
) -> i32 {
    if out_affinity_mask.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_affinity_mask = lock_or_recover(chat_mgr_state())
        .thread_affinities
        .get(&thread_type)
        .copied()
        .unwrap_or(0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerGetPreEncodeAudioStreams(
    out_count: *mut u32,
    out_streams: *mut *mut c_void,
) -> i32 {
    if out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let cap = *out_count;
    write_stream_list(
        &st,
        ChatStreamKind::PreEncode,
        out_count,
        ptr::null_mut(),
        out_streams,
        cap,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerGetPostDecodeAudioSourceStreams(
    out_count: *mut u32,
    out_streams: *mut *mut c_void,
) -> i32 {
    if out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let cap = *out_count;
    write_stream_list(
        &st,
        ChatStreamKind::PostDecodeSource,
        out_count,
        ptr::null_mut(),
        out_streams,
        cap,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerGetPostDecodeAudioSinkStreams(
    out_count: *mut u32,
    out_streams: *mut *mut c_void,
) -> i32 {
    if out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let cap = *out_count;
    write_stream_list(
        &st,
        ChatStreamKind::PostDecodeSink,
        out_count,
        ptr::null_mut(),
        out_streams,
        cap,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerProcessIncomingPacket(
    source_endpoint_identifier: *mut c_void,
    packet_byte_count: u32,
    packet_buffer: *const u8,
) -> i32 {
    if packet_byte_count > 0 && packet_buffer.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if packet_byte_count > 0 {
        let bytes = std::slice::from_raw_parts(packet_buffer, packet_byte_count as usize).to_vec();
        lock_or_recover(chat_mgr_state())
            .pending_data_frames
            .push((source_endpoint_identifier as usize, bytes));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerStartProcessingStateChanges(
    out_count: *mut u32,
    out_changes: *mut *const *const c_void,
) -> i32 {
    if out_count.is_null() || out_changes.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = 0;
    *out_changes = ptr::null();
    let mut st = lock_or_recover(chat_mgr_state());
    if st.pending_state_changes.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let items = std::mem::take(&mut st.pending_state_changes);
    let mut texts = Vec::with_capacity(items.len());
    let mut raw_changes = Vec::with_capacity(items.len());
    for (ty, sender, utf16) in items {
        let text = RawSlice::from_vec(utf16);
        raw_changes.push(GameChatStateChange {
            state_change_type: ty,
            sender: sender as *mut c_void,
            message_utf16: text.as_ptr(),
        });
        texts.push(text);
    }
    let changes = RawSlice::from_vec(raw_changes);
    let changes_base = changes.as_mut_ptr();
    let ptrs_vec: Vec<*const c_void> = (0..changes.len())
        .map(|i| changes_base.add(i).cast::<c_void>().cast_const())
        .collect();
    let ptrs = RawSlice::from_vec(ptrs_vec);
    let count = ptrs.len() as u32;
    let array_ptr = ptrs.as_ptr();
    st.active_state_batches.insert(
        array_ptr as usize,
        ChatMgrActiveStateBatch {
            _ptrs: ptrs,
            _changes: changes,
            _texts: texts,
        },
    );
    *out_count = count;
    *out_changes = array_ptr;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerFinishProcessingStateChanges(
    _count: u32,
    changes: *const *const c_void,
) -> i32 {
    if !changes.is_null() {
        lock_or_recover(chat_mgr_state())
            .active_state_batches
            .remove(&(changes as usize));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerStartProcessingDataFrames(
    out_count: *mut u32,
    out_frames: *mut *const *const c_void,
) -> i32 {
    if out_count.is_null() || out_frames.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = 0;
    *out_frames = ptr::null();
    let mut st = lock_or_recover(chat_mgr_state());
    if st.pending_data_frames.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let items = std::mem::take(&mut st.pending_data_frames);
    let mut payloads = Vec::with_capacity(items.len());
    let mut endpoints = Vec::with_capacity(items.len());
    let mut raw_frames = Vec::with_capacity(items.len());
    for (ep, bytes) in items {
        let ep_slice = RawSlice::from_vec(vec![ep as *mut c_void]);
        let payload = RawSlice::from_vec(bytes);
        raw_frames.push(GameChatDataFrame {
            target_endpoint_count: 1,
            target_endpoint_identifiers: ep_slice.as_ptr(),
            transport_requirement: 0,
            packet_byte_count: payload.len() as u32,
            packet_buffer: payload.as_ptr(),
        });
        endpoints.push(ep_slice);
        payloads.push(payload);
    }
    let frames = RawSlice::from_vec(raw_frames);
    let frames_base = frames.as_mut_ptr();
    let ptrs_vec: Vec<*const c_void> = (0..frames.len())
        .map(|i| frames_base.add(i).cast::<c_void>().cast_const())
        .collect();
    let ptrs = RawSlice::from_vec(ptrs_vec);
    let count = ptrs.len() as u32;
    let array_ptr = ptrs.as_ptr();
    st.active_frame_batches.insert(
        array_ptr as usize,
        ChatMgrActiveFrameBatch {
            _ptrs: ptrs,
            _frames: frames,
            _payloads: payloads,
            _endpoints: endpoints,
        },
    );
    *out_count = count;
    *out_frames = array_ptr;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerFinishProcessingDataFrames(
    _count: u32,
    frames: *const *const c_void,
) -> i32 {
    if !frames.is_null() {
        lock_or_recover(chat_mgr_state())
            .active_frame_batches
            .remove(&(frames as usize));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerStartProcessingStreamStateChanges(
    out_count: *mut u32,
    out_changes: *mut *const *const c_void,
) -> i32 {
    if out_count.is_null() || out_changes.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = 0;
    *out_changes = ptr::null();
    let mut st = lock_or_recover(chat_mgr_state());
    if st.pending_stream_changes.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let items = std::mem::take(&mut st.pending_stream_changes);
    let raw_changes: Vec<GameChatStreamStateChange> = items
        .into_iter()
        .map(|(ty, h)| GameChatStreamStateChange {
            state_change_type: ty,
            stream_handle: h as *mut c_void,
        })
        .collect();
    let changes = RawSlice::from_vec(raw_changes);
    let changes_base = changes.as_mut_ptr();
    let ptrs_vec: Vec<*const c_void> = (0..changes.len())
        .map(|i| changes_base.add(i).cast::<c_void>().cast_const())
        .collect();
    let ptrs = RawSlice::from_vec(ptrs_vec);
    let count = ptrs.len() as u32;
    let array_ptr = ptrs.as_ptr();
    st.active_stream_batches.insert(
        array_ptr as usize,
        ChatMgrActiveStreamBatch {
            _ptrs: ptrs,
            _changes: changes,
        },
    );
    *out_count = count;
    *out_changes = array_ptr;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatManagerFinishProcessingStreamStateChanges(
    _count: u32,
    changes: *const *const c_void,
) -> i32 {
    if !changes.is_null() {
        lock_or_recover(chat_mgr_state())
            .active_stream_batches
            .remove(&(changes as usize));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserGetXboxUserId(
    chat_user: *mut c_void,
    out_xbox_user_id: *mut *const u16,
) -> i32 {
    if chat_user.is_null() || out_xbox_user_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user(&st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_xbox_user_id = u.xuid_utf16.as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserGetIsLocal(
    chat_user: *mut c_void,
    out_is_local: *mut u8,
) -> i32 {
    if chat_user.is_null() || out_is_local.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user(&st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_is_local = u8::from(u.is_local);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserGetCustomUserContext(
    chat_user: *mut c_void,
    out_context: *mut *mut c_void,
) -> i32 {
    if chat_user.is_null() || out_context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user(&st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_context = u.custom_context as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserSetCustomUserContext(
    chat_user: *mut c_void,
    context: *mut c_void,
) -> i32 {
    if chat_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user_mut(&mut st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    u.custom_context = context as usize;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserGetChatIndicator(
    chat_user: *mut c_void,
    out_indicator: *mut u32,
) -> i32 {
    if chat_user.is_null() || out_indicator.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user(&st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_indicator = if u.is_local && u.mic_muted {
        GAME_CHAT_INDICATOR_LOCAL_MICROPHONE_MUTED
    } else {
        GAME_CHAT_INDICATOR_SILENT
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserGetAudioRenderVolume(
    chat_user: *mut c_void,
    target_user: *mut c_void,
    out_volume: *mut f32,
) -> i32 {
    let _ = target_user;
    if chat_user.is_null() || out_volume.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user(&st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_volume = u.volume;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserSetAudioRenderVolume(
    chat_user: *mut c_void,
    target_user: *mut c_void,
    volume: f32,
) -> i32 {
    let _ = target_user;
    if chat_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user_mut(&mut st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    u.volume = volume.clamp(0.0, 1.0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserGetMicrophoneMuted(
    chat_user: *mut c_void,
    out_muted: *mut u8,
) -> i32 {
    if chat_user.is_null() || out_muted.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user(&st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_muted = u8::from(u.mic_muted);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserSetMicrophoneMuted(chat_user: *mut c_void, muted: u8) -> i32 {
    if chat_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user_mut(&mut st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    u.mic_muted = muted != 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserGetRemoteUserMuted(
    chat_user: *mut c_void,
    target_user: *mut c_void,
    out_muted: *mut u8,
) -> i32 {
    let _ = chat_user;
    if target_user.is_null() || out_muted.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user(&st, target_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_muted = u8::from(u.remote_muted);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserSetRemoteUserMuted(
    chat_user: *mut c_void,
    target_user: *mut c_void,
    muted: u8,
) -> i32 {
    let _ = chat_user;
    if target_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user_mut(&mut st, target_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    u.remote_muted = muted != 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserSetCommunicationRelationship(
    chat_user: *mut c_void,
    target_user: *mut c_void,
    relationship: u32,
) -> i32 {
    if chat_user.is_null() || target_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user_mut(&mut st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    u.relationships.insert(target_user as usize, relationship);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserGetEffectiveCommunicationRelationship(
    chat_user: *mut c_void,
    target_user: *mut c_void,
    out_relationship: *mut u32,
    out_adjuster: *mut u32,
) -> i32 {
    if chat_user.is_null() || target_user.is_null() || out_relationship.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user(&st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_relationship = u
        .relationships
        .get(&(target_user as usize))
        .copied()
        .unwrap_or(0);
    if !out_adjuster.is_null() {
        *out_adjuster = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserGetSpeechToTextConversionPreferenceEnabled(
    chat_user: *mut c_void,
    out_enabled: *mut u8,
) -> i32 {
    if chat_user.is_null() || out_enabled.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user(&st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_enabled = u8::from(u.stt_enabled);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserGetTextToSpeechConversionPreferenceEnabled(
    chat_user: *mut c_void,
    out_enabled: *mut u8,
) -> i32 {
    if chat_user.is_null() || out_enabled.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(u) = find_user(&st, chat_user) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_enabled = u8::from(u.tts_enabled);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserSendChatText(
    chat_user: *mut c_void,
    message: *const u16,
) -> i32 {
    if chat_user.is_null() || message.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let text = utf16_ptr_to_vec(message);
    let mut st = lock_or_recover(chat_mgr_state());
    st.pending_state_changes.push((
        GAME_CHAT_STATE_CHANGE_TEXT_CHAT_RECEIVED,
        chat_user as usize,
        text,
    ));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn ChatUserSynthesizeTextToSpeech(
    chat_user: *mut c_void,
    message: *const u16,
) -> i32 {
    if chat_user.is_null() || message.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let text = utf16_ptr_to_vec(message);
    let mut st = lock_or_recover(chat_mgr_state());
    st.pending_state_changes.push((
        GAME_CHAT_STATE_CHANGE_TRANSCRIBED_CHAT_RECEIVED,
        chat_user as usize,
        text,
    ));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn GameChatFailFastWithInform(message: *const c_char, code: i32) {
    let msg = if message.is_null() {
        String::new()
    } else {
        CStr::from_ptr(message).to_string_lossy().into_owned()
    };
    lock_or_recover(chat_mgr_state()).last_fail_fast = Some(format!("{code:#x}: {msg}"));
}

unsafe fn stream_get_users(
    stream: *mut c_void,
    kind: ChatStreamKind,
    out_count: *mut u32,
    out_users: *mut *mut c_void,
) -> i32 {
    if stream.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, kind) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let cap = *out_count as usize;
    *out_count = s.users.len() as u32;
    if !out_users.is_null() && cap > 0 {
        for (i, &u) in s.users.iter().take(cap).enumerate() {
            *out_users.add(i) = u as *mut c_void;
        }
    }
    KRAIT_STATUS_SUCCESS
}

unsafe fn stream_get_next_buffer(
    stream: *mut c_void,
    kind: ChatStreamKind,
    out_byte_count: *mut u32,
    out_buffer: *mut *const u8,
) -> i32 {
    if stream.is_null() || out_byte_count.is_null() || out_buffer.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream_mut(&mut st, stream, kind) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let Some(buf) = s.queued_buffers.pop_front() else {
        *out_byte_count = 0;
        *out_buffer = ptr::null();
        return KRAIT_STATUS_SUCCESS;
    };
    let len = buf.len() as u32;
    let raw = RawSlice::from_vec(buf);
    let p = raw.as_ptr();
    s.checked_out_buffers.insert(p as usize, raw);
    *out_byte_count = len;
    *out_buffer = p;
    KRAIT_STATUS_SUCCESS
}

unsafe fn stream_return_buffer(
    stream: *mut c_void,
    kind: ChatStreamKind,
    buffer: *const u8,
) -> i32 {
    if stream.is_null() || buffer.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream_mut(&mut st, stream, kind) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    s.checked_out_buffers.remove(&(buffer as usize));
    KRAIT_STATUS_SUCCESS
}

// PreEncodeAudioStream (10)
#[no_mangle]
pub unsafe extern "win64" fn PreEncodeAudioStreamGetAvailableBufferCount(
    stream: *mut c_void,
    out_count: *mut u32,
) -> i32 {
    if stream.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PreEncode) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_count = s.queued_buffers.len() as u32;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PreEncodeAudioStreamGetCustomStreamContext(
    stream: *mut c_void,
    out_context: *mut *mut c_void,
) -> i32 {
    if stream.is_null() || out_context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PreEncode) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_context = s.custom_context as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PreEncodeAudioStreamSetCustomStreamContext(
    stream: *mut c_void,
    context: *mut c_void,
) -> i32 {
    if stream.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream_mut(&mut st, stream, ChatStreamKind::PreEncode) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    s.custom_context = context as usize;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PreEncodeAudioStreamGetNextBuffer(
    stream: *mut c_void,
    out_byte_count: *mut u32,
    out_buffer: *mut *const u8,
) -> i32 {
    stream_get_next_buffer(
        stream,
        ChatStreamKind::PreEncode,
        out_byte_count,
        out_buffer,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn PreEncodeAudioStreamReturnBuffer(
    stream: *mut c_void,
    buffer: *const u8,
) -> i32 {
    stream_return_buffer(stream, ChatStreamKind::PreEncode, buffer)
}

#[no_mangle]
pub unsafe extern "win64" fn PreEncodeAudioStreamGetPreprocessedFormat(
    stream: *mut c_void,
    out_format: *mut GameChatAudioFormat,
) -> i32 {
    if stream.is_null() || out_format.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PreEncode) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_format = s.preprocessed_format;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PreEncodeAudioStreamSetProcessedFormat(
    stream: *mut c_void,
    format: *const GameChatAudioFormat,
) -> i32 {
    if stream.is_null() || format.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream_mut(&mut st, stream, ChatStreamKind::PreEncode) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    s.processed_format = *format;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PreEncodeAudioStreamGetUsers(
    stream: *mut c_void,
    out_count: *mut u32,
    out_users: *mut *mut c_void,
) -> i32 {
    stream_get_users(stream, ChatStreamKind::PreEncode, out_count, out_users)
}

#[no_mangle]
pub unsafe extern "win64" fn PreEncodeAudioStreamIsOpen(
    stream: *mut c_void,
    out_is_open: *mut u8,
) -> i32 {
    if stream.is_null() || out_is_open.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PreEncode) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_is_open = u8::from(s.is_open);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PreEncodeAudioStreamSubmitBuffer(
    stream: *mut c_void,
    byte_count: u32,
    buffer: *const u8,
) -> i32 {
    if stream.is_null() || (byte_count > 0 && buffer.is_null()) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream_mut(&mut st, stream, ChatStreamKind::PreEncode) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if byte_count > 0 {
        let bytes = std::slice::from_raw_parts(buffer, byte_count as usize).to_vec();
        while s.queued_buffers.len() >= MAX_PRE_ENCODE_BUFFERS {
            s.queued_buffers.pop_front();
        }
        s.queued_buffers.push_back(bytes);
    }
    KRAIT_STATUS_SUCCESS
}

// PostDecodeAudioSourceStream (8)
#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSourceStreamGetAvailableBufferCount(
    stream: *mut c_void,
    out_count: *mut u32,
) -> i32 {
    if stream.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PostDecodeSource) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_count = s.queued_buffers.len() as u32;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSourceStreamGetCustomStreamContext(
    stream: *mut c_void,
    out_context: *mut *mut c_void,
) -> i32 {
    if stream.is_null() || out_context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PostDecodeSource) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_context = s.custom_context as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSourceStreamSetCustomStreamContext(
    stream: *mut c_void,
    context: *mut c_void,
) -> i32 {
    if stream.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream_mut(&mut st, stream, ChatStreamKind::PostDecodeSource) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    s.custom_context = context as usize;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSourceStreamGetNextBuffer(
    stream: *mut c_void,
    out_byte_count: *mut u32,
    out_buffer: *mut *const u8,
) -> i32 {
    stream_get_next_buffer(
        stream,
        ChatStreamKind::PostDecodeSource,
        out_byte_count,
        out_buffer,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSourceStreamReturnBuffer(
    stream: *mut c_void,
    buffer: *const u8,
) -> i32 {
    stream_return_buffer(stream, ChatStreamKind::PostDecodeSource, buffer)
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSourceStreamGetPreprocessedFormat(
    stream: *mut c_void,
    out_format: *mut GameChatAudioFormat,
) -> i32 {
    if stream.is_null() || out_format.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PostDecodeSource) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_format = s.preprocessed_format;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSourceStreamGetUsers(
    stream: *mut c_void,
    out_count: *mut u32,
    out_users: *mut *mut c_void,
) -> i32 {
    stream_get_users(
        stream,
        ChatStreamKind::PostDecodeSource,
        out_count,
        out_users,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSourceStreamIsOpen(
    stream: *mut c_void,
    out_is_open: *mut u8,
) -> i32 {
    if stream.is_null() || out_is_open.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PostDecodeSource) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_is_open = u8::from(s.is_open);
    KRAIT_STATUS_SUCCESS
}

// PostDecodeAudioSinkStream (8)
#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSinkStreamCanReceiveAudioFromSourceStream(
    sink_stream: *mut c_void,
    source_stream: *mut c_void,
    out_can_receive: *mut u8,
    out_volume: *mut f32,
) -> i32 {
    if sink_stream.is_null() || source_stream.is_null() || out_can_receive.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let valid = find_stream(&st, sink_stream, ChatStreamKind::PostDecodeSink).is_some()
        && find_stream(&st, source_stream, ChatStreamKind::PostDecodeSource).is_some();
    *out_can_receive = u8::from(valid);
    if !out_volume.is_null() {
        *out_volume = if valid { 1.0 } else { 0.0 };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSinkStreamGetCustomStreamContext(
    stream: *mut c_void,
    out_context: *mut *mut c_void,
) -> i32 {
    if stream.is_null() || out_context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PostDecodeSink) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_context = s.custom_context as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSinkStreamSetCustomStreamContext(
    stream: *mut c_void,
    context: *mut c_void,
) -> i32 {
    if stream.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream_mut(&mut st, stream, ChatStreamKind::PostDecodeSink) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    s.custom_context = context as usize;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSinkStreamGetDeviceId(
    stream: *mut c_void,
    out_device_id: *mut *const u16,
) -> i32 {
    if stream.is_null() || out_device_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PostDecodeSink) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_device_id = s.device_id_utf16.as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSinkStreamGetUsers(
    stream: *mut c_void,
    out_count: *mut u32,
    out_users: *mut *mut c_void,
) -> i32 {
    stream_get_users(stream, ChatStreamKind::PostDecodeSink, out_count, out_users)
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSinkStreamIsOpen(
    stream: *mut c_void,
    out_is_open: *mut u8,
) -> i32 {
    if stream.is_null() || out_is_open.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream(&st, stream, ChatStreamKind::PostDecodeSink) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_is_open = u8::from(s.is_open);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSinkStreamSetProcessedFormat(
    stream: *mut c_void,
    format: *const GameChatAudioFormat,
) -> i32 {
    if stream.is_null() || format.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream_mut(&mut st, stream, ChatStreamKind::PostDecodeSink) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    s.processed_format = *format;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PostDecodeAudioSinkStreamSubmitMixedBuffer(
    stream: *mut c_void,
    byte_count: u32,
    buffer: *const u8,
) -> i32 {
    if stream.is_null() || (byte_count > 0 && buffer.is_null()) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(chat_mgr_state());
    let Some(s) = find_stream_mut(&mut st, stream, ChatStreamKind::PostDecodeSink) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if byte_count > 0 {
        let bytes = std::slice::from_raw_parts(buffer, byte_count as usize).to_vec();
        while s.queued_buffers.len() >= MAX_POST_DECODE_SINK_BUFFERS {
            s.queued_buffers.pop_front();
        }
        s.queued_buffers.push_back(bytes);
    }
    KRAIT_STATUS_SUCCESS
}
