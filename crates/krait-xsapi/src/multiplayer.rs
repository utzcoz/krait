// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    alloc_fn_ctx, complete_ok, copy_cstr, cstr_from_fixed, cstr_to_string, make_c_string,
    XblContextHandle, XblFunctionContext, XBL_DEFAULT_SCID,
};
use krait_abi::{
    KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_NO_MEMORY,
    KRAIT_STATUS_SUCCESS,
};
use krait_xgameruntime::{KraitAsyncBlock, KraitUserHandle, XUserGetId};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::sync::{Arc, Mutex, OnceLock};

const XBL_CREATE_MATCH_TICKET_RESPONSE_SIZE: usize = 48;
const XBL_MATCH_TICKET_DETAILS_RESPONSE_SIZE: usize = 512;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XblMultiplayerManagerMember {
    pub member_id: u32,
    pub _pad0: u32,
    pub team_id: *const c_char,
    pub initial_team: *const c_char,
    pub xbox_user_id: u64,
    pub debug_gamertag: *const c_char,
    pub is_local: u8,
    pub is_in_lobby: u8,
    pub is_in_game: u8,
    pub _pad1: u8,
    pub status: u32,
    pub connection_address: *const c_char,
    pub properties_json: *const c_char,
    pub device_token: *const c_char,
}

const _: () = assert!(core::mem::size_of::<XblMultiplayerManagerMember>() == 72);

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XblMultiplayerSessionReference {
    pub scid: [c_char; 40],
    pub session_template_name: [c_char; 100],
    pub session_name: [c_char; 100],
}

const _: () = assert!(core::mem::size_of::<XblMultiplayerSessionReference>() == 240);

impl Default for XblMultiplayerSessionReference {
    fn default() -> Self {
        Self {
            scid: [0; 40],
            session_template_name: [0; 100],
            session_name: [0; 100],
        }
    }
}

#[derive(Default)]
struct SessionInner {
    closed: bool,
    locked: bool,
    max_members: u32,
    visibility: u32,
    join_restriction: u32,
    read_restriction: u32,
    properties: HashMap<String, String>,
    raw_servers_json: CString,
    retained_raw_servers_json: Vec<CString>,
    host_device_token: CString,
    _correlation_id: CString,
    etag: CString,
    subscribed_types: u32,
    write_status: i32,
    init_succeeded: bool,
    joined: bool,
    member_count: u32,
}

struct SessionObj {
    session_ref: XblMultiplayerSessionReference,
    inner: Arc<Mutex<SessionInner>>,
}

struct SearchHandleInner {
    id: CString,
    session_ref: XblMultiplayerSessionReference,
    closed: bool,
    visibility: u32,
    join_restriction: u32,
    props_json: CString,
}

struct SearchHandleObj {
    inner: Arc<SearchHandleInner>,
}

struct ManagerState {
    initialized: bool,
    lobby_active: bool,
    game_active: bool,
    lobby_member_xuids: Vec<u64>,
    game_member_xuids: Vec<u64>,
    auto_fill: bool,
    joinability: u32,
    match_status: u32,
    subscriptions_enabled: bool,
    activity_json: String,
    correlation_id: CString,
    props_json: CString,
    lobby_ref: XblMultiplayerSessionReference,
    game_ref: XblMultiplayerSessionReference,
}

fn manager_state() -> &'static Mutex<ManagerState> {
    static ST: OnceLock<Mutex<ManagerState>> = OnceLock::new();
    ST.get_or_init(|| {
        Mutex::new(ManagerState {
            initialized: false,
            lobby_active: false,
            game_active: false,
            lobby_member_xuids: Vec::new(),
            game_member_xuids: Vec::new(),
            auto_fill: false,
            joinability: 0,
            match_status: 0,
            subscriptions_enabled: false,
            activity_json: String::new(),
            correlation_id: make_c_string("krait-corr-0001"),
            props_json: make_c_string("{}"),
            lobby_ref: XblMultiplayerSessionReference::default(),
            game_ref: XblMultiplayerSessionReference::default(),
        })
    })
}

fn new_session_ptr(
    xuid: u64,
    session_ref: XblMultiplayerSessionReference,
    max_members: u32,
) -> *mut c_void {
    let _ = xuid;
    let obj = SessionObj {
        session_ref,
        inner: Arc::new(Mutex::new(SessionInner {
            max_members,
            etag: make_c_string("1"),
            _correlation_id: make_c_string("krait-session-corr"),
            raw_servers_json: make_c_string("{}"),
            host_device_token: make_c_string("krait-host"),
            ..SessionInner::default()
        })),
    };
    Box::into_raw(Box::new(obj)).cast()
}

// Box each entry so returned pointers stay valid even when the Vec reallocates.
#[allow(clippy::vec_box)]
fn game_ref_pool() -> &'static Mutex<Vec<Box<XblMultiplayerSessionReference>>> {
    static GAME_REFS: OnceLock<Mutex<Vec<Box<XblMultiplayerSessionReference>>>> = OnceLock::new();
    GAME_REFS.get_or_init(|| Mutex::new(Vec::new()))
}

#[allow(clippy::vec_box)]
fn lobby_ref_pool() -> &'static Mutex<Vec<Box<XblMultiplayerSessionReference>>> {
    static LOBBY_REFS: OnceLock<Mutex<Vec<Box<XblMultiplayerSessionReference>>>> = OnceLock::new();
    LOBBY_REFS.get_or_init(|| Mutex::new(Vec::new()))
}

pub(crate) fn clear_session_ref_cache() {
    crate::lock_unpoisoned(game_ref_pool()).clear();
    crate::lock_unpoisoned(lobby_ref_pool()).clear();
}

fn stable_session_ref_ptr(
    sref: XblMultiplayerSessionReference,
    is_game: bool,
) -> *const XblMultiplayerSessionReference {
    let pool = if is_game {
        game_ref_pool()
    } else {
        lobby_ref_pool()
    };
    let mut guard = crate::lock_unpoisoned(pool);
    if let Some(existing) = guard.iter().find(|r| ***r == sref) {
        return existing.as_ref();
    }
    let boxed = Box::new(sref);
    let ptr: *const XblMultiplayerSessionReference = boxed.as_ref();
    guard.push(boxed);
    ptr
}

fn new_search_handle_ptr() -> *mut c_void {
    Box::into_raw(Box::new(SearchHandleObj {
        inner: Arc::new(SearchHandleInner {
            id: make_c_string("krait-search-0001"),
            session_ref: XblMultiplayerSessionReference::default(),
            closed: false,
            visibility: 0,
            join_restriction: 0,
            props_json: make_c_string("{}"),
        }),
    }))
    .cast()
}

fn empty_cstr_ptr() -> *const c_char {
    static EMPTY: OnceLock<CString> = OnceLock::new();
    EMPTY.get_or_init(|| make_c_string("{}")).as_ptr()
}

// ============================================================================
// XblMatchmaking (9)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblMatchmakingCreateMatchTicketAsync(
    _context: XblContextHandle,
    _session_ref: XblMultiplayerSessionReference,
    _hopper_name: *const c_char,
    _timeout_secs: u64,
    _preserve_session: u32,
    _ticket_attrs_json: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, XBL_CREATE_MATCH_TICKET_RESPONSE_SIZE)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMatchmakingCreateMatchTicketResult(
    _async_blk: *mut KraitAsyncBlock,
    out_ticket: *mut c_char,
) -> i32 {
    if !out_ticket.is_null() {
        ptr::write_bytes(
            out_ticket.cast::<u8>(),
            0,
            XBL_CREATE_MATCH_TICKET_RESPONSE_SIZE,
        );
        let _ = copy_cstr(out_ticket, 40, "krait-ticket-0001");
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMatchmakingDeleteMatchTicketAsync(
    _context: XblContextHandle,
    _scid: *const c_char,
    _hopper_name: *const c_char,
    _ticket_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMatchmakingGetHopperStatisticsAsync(
    _context: XblContextHandle,
    _scid: *const c_char,
    _hopper_name: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 32)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMatchmakingGetHopperStatisticsResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if !out_size.is_null() {
        *out_size = 32;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMatchmakingGetHopperStatisticsResult(
    _async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_res: *mut *mut c_void,
    out_used: *mut usize,
) -> i32 {
    if !out_used.is_null() {
        *out_used = 32;
    }
    if buf.is_null() || buf_size < 32 {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::write_bytes(buf, 0, 32);
    if !out_res.is_null() {
        *out_res = buf.cast();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMatchmakingGetMatchTicketDetailsAsync(
    _context: XblContextHandle,
    _scid: *const c_char,
    _hopper_name: *const c_char,
    _ticket_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, XBL_MATCH_TICKET_DETAILS_RESPONSE_SIZE)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMatchmakingGetMatchTicketDetailsResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if !out_size.is_null() {
        *out_size = XBL_MATCH_TICKET_DETAILS_RESPONSE_SIZE;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMatchmakingGetMatchTicketDetailsResult(
    _async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_res: *mut *mut c_void,
    out_used: *mut usize,
) -> i32 {
    if !out_used.is_null() {
        *out_used = XBL_MATCH_TICKET_DETAILS_RESPONSE_SIZE;
    }
    if buf.is_null() || buf_size < XBL_MATCH_TICKET_DETAILS_RESPONSE_SIZE {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::write_bytes(buf, 0, XBL_MATCH_TICKET_DETAILS_RESPONSE_SIZE);
    if !out_res.is_null() {
        *out_res = buf.cast();
    }
    KRAIT_STATUS_SUCCESS
}

// ============================================================================
// XblMultiplayerActivity (8)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerActivityDeleteActivityAsync(
    _context: XblContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .activity_json
        .clear();
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerActivityFlushRecentPlayersAsync(
    _context: XblContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerActivityGetActivityAsync(
    _context: XblContextHandle,
    _xuids: *const u64,
    _count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 16)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerActivityGetActivityResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if !out_size.is_null() {
        *out_size = 16;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerActivityGetActivityResult(
    _async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_items: *mut *mut c_void,
    out_count: *mut usize,
    out_used: *mut usize,
) -> i32 {
    if !out_used.is_null() {
        *out_used = 16;
    }
    if buf.is_null() || buf_size < 16 {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::write_bytes(buf, 0, 16);
    if !out_count.is_null() {
        *out_count = 0;
    }
    if !out_items.is_null() {
        *out_items = buf.cast();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerActivitySendInvitesAsync(
    _context: XblContextHandle,
    _xuids: *const u64,
    _count: usize,
    _allow_cross_platform: u8,
    _connection_str: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerActivitySetActivityAsync(
    _context: XblContextHandle,
    _info: *const c_void,
    _allow_cross_platform: u8,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .activity_json = "{}".to_owned();
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerActivityUpdateRecentPlayers(
    _context: XblContextHandle,
    _updates: *const c_void,
    _count: usize,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

// ============================================================================
// XblMultiplayer handlers, activities, queries, search handles
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerAddConnectionIdChangedHandler(
    _context: XblContextHandle,
    _handler: *mut c_void,
    _ctx: *mut c_void,
) -> XblFunctionContext {
    alloc_fn_ctx()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerRemoveConnectionIdChangedHandler(
    _context: XblContextHandle,
    _token: XblFunctionContext,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerAddSessionChangedHandler(
    _context: XblContextHandle,
    _handler: *mut c_void,
    _ctx: *mut c_void,
) -> XblFunctionContext {
    alloc_fn_ctx()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerRemoveSessionChangedHandler(
    _context: XblContextHandle,
    _token: XblFunctionContext,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerAddSubscriptionLostHandler(
    _context: XblContextHandle,
    _handler: *mut c_void,
    _ctx: *mut c_void,
) -> XblFunctionContext {
    alloc_fn_ctx()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerRemoveSubscriptionLostHandler(
    _context: XblContextHandle,
    _token: XblFunctionContext,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerClearActivityAsync(
    _context: XblContextHandle,
    _scid: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSetActivityAsync(
    _context: XblContextHandle,
    _session_ref: *const XblMultiplayerSessionReference,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerCreateSearchHandleAsync(
    _context: XblContextHandle,
    _session_ref: *const XblMultiplayerSessionReference,
    _tags: *const c_void,
    _tags_count: usize,
    _num_attrs: *const c_void,
    _num_count: usize,
    _str_attrs: *const c_void,
    _str_count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).result_ptr = new_search_handle_ptr();
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerCreateSearchHandleResult(
    async_blk: *mut KraitAsyncBlock,
    out_handle: *mut *mut c_void,
) -> i32 {
    if async_blk.is_null() || out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_handle = if (*async_blk).result_ptr.is_null() {
        new_search_handle_ptr()
    } else {
        let p = (*async_blk).result_ptr;
        (*async_blk).result_ptr = ptr::null_mut();
        p
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerDeleteSearchHandleAsync(
    _context: XblContextHandle,
    _handle_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerEventArgsFindMatchCompleted(
    _args: *mut c_void,
    out_status: *mut u32,
    out_failure: *mut u32,
) -> i32 {
    if !out_status.is_null() {
        *out_status = 0;
    }
    if !out_failure.is_null() {
        *out_failure = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerEventArgsMember(
    _args: *mut c_void,
    out_member: *mut *const c_void,
) -> i32 {
    if !out_member.is_null() {
        *out_member = ptr::null();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerEventArgsMembersCount(
    _args: *mut c_void,
    out_count: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerEventArgsMembers(
    _args: *mut c_void,
    _count: usize,
    _out_members: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerEventArgsPerformQoSMeasurements(
    _args: *mut c_void,
    out_qos: *mut *const c_void,
) -> i32 {
    if !out_qos.is_null() {
        *out_qos = ptr::null();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerEventArgsPropertiesJson(
    _args: *mut c_void,
    out_json: *mut *const c_char,
) -> i32 {
    if !out_json.is_null() {
        *out_json = empty_cstr_ptr();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerEventArgsTournamentGameSessionReady(
    _args: *mut c_void,
    out_time: *mut i64,
) -> i32 {
    if !out_time.is_null() {
        *out_time = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerEventArgsTournamentRegistrationStateChanged(
    _args: *mut c_void,
    out_state: *mut u32,
) -> i32 {
    if !out_state.is_null() {
        *out_state = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerEventArgsXuid(
    _args: *mut c_void,
    out_xuid: *mut u64,
) -> i32 {
    if !out_xuid.is_null() {
        *out_xuid = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesForSocialGroupAsync(
    _context: XblContextHandle,
    _scid: *const c_char,
    _xuid: u64,
    _social_group: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesForSocialGroupResultCount(
    _async_blk: *mut KraitAsyncBlock,
    out_count: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesForSocialGroupResult(
    _async_blk: *mut KraitAsyncBlock,
    _count: usize,
    _out: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesForUsersAsync(
    _context: XblContextHandle,
    _scid: *const c_char,
    _xuids: *const u64,
    _count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesForUsersResultCount(
    _async_blk: *mut KraitAsyncBlock,
    out_count: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesForUsersResult(
    _async_blk: *mut KraitAsyncBlock,
    _count: usize,
    _out: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesWithPropertiesForSocialGroupAsync(
    _context: XblContextHandle,
    _scid: *const c_char,
    _xuid: u64,
    _social_group: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 16)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesWithPropertiesForSocialGroupResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if !out_size.is_null() {
        *out_size = 16;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesWithPropertiesForSocialGroupResult(
    _async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_results: *mut *mut c_void,
    out_count: *mut usize,
    out_used: *mut usize,
) -> i32 {
    if !out_used.is_null() {
        *out_used = 16;
    }
    if buf.is_null() || buf_size < 16 {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::write_bytes(buf, 0, 16);
    if !out_results.is_null() {
        *out_results = ptr::null_mut();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesWithPropertiesForUsersAsync(
    _context: XblContextHandle,
    _scid: *const c_char,
    _xuids: *const u64,
    _count: usize,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 16)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesWithPropertiesForUsersResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if !out_size.is_null() {
        *out_size = 16;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetActivitiesWithPropertiesForUsersResult(
    _async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_results: *mut *mut c_void,
    out_count: *mut usize,
    out_used: *mut usize,
) -> i32 {
    if !out_used.is_null() {
        *out_used = 16;
    }
    if buf.is_null() || buf_size < 16 {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::write_bytes(buf, 0, 16);
    if !out_results.is_null() {
        *out_results = ptr::null_mut();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetSearchHandlesAsync(
    _context: XblContextHandle,
    _scid: *const c_char,
    _template: *const c_char,
    _filter: *const c_char,
    _order_by: *const c_char,
    _order_asc: u8,
    _skip: usize,
    _max_items: usize,
    _social_group: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetSearchHandlesResultCount(
    _async_blk: *mut KraitAsyncBlock,
    out_count: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetSearchHandlesResult(
    _async_blk: *mut KraitAsyncBlock,
    _handles: *mut *mut c_void,
    _count: usize,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetSessionAsync(
    _context: XblContextHandle,
    session_ref: *const XblMultiplayerSessionReference,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let sref = if session_ref.is_null() {
        XblMultiplayerSessionReference::default()
    } else {
        *session_ref
    };
    (*async_blk).result_ptr = new_session_ptr(0, sref, 16);
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetSessionResult(
    async_blk: *mut KraitAsyncBlock,
    out_handle: *mut *mut c_void,
) -> i32 {
    if async_blk.is_null() || out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_handle = if (*async_blk).result_ptr.is_null() {
        new_session_ptr(0, XblMultiplayerSessionReference::default(), 16)
    } else {
        let p = (*async_blk).result_ptr;
        (*async_blk).result_ptr = ptr::null_mut();
        p
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetSessionByHandleAsync(
    context: XblContextHandle,
    _handle_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XblMultiplayerGetSessionAsync(context, ptr::null(), async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerGetSessionByHandleResult(
    async_blk: *mut KraitAsyncBlock,
    out_handle: *mut *mut c_void,
) -> i32 {
    XblMultiplayerGetSessionResult(async_blk, out_handle)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerQuerySessionsAsync(
    _context: XblContextHandle,
    _filter: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerQuerySessionsResultCount(
    _async_blk: *mut KraitAsyncBlock,
    out_count: *mut usize,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerQuerySessionsResult(
    _async_blk: *mut KraitAsyncBlock,
    _count: usize,
    _out: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSendInvitesAsync(
    _context: XblContextHandle,
    _session_ref: *const XblMultiplayerSessionReference,
    _xuids: *const u64,
    _count: usize,
    _title_id: u32,
    _context_str: *const c_char,
    _custom_activation: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSendInvitesResult(
    _async_blk: *mut KraitAsyncBlock,
    _count: usize,
    _out_handles: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSetSubscriptionsEnabled(
    _context: XblContextHandle,
    enabled: u8,
) -> i32 {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .subscriptions_enabled = enabled != 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSubscriptionsEnabled(_context: XblContextHandle) -> u8 {
    u8::from(
        manager_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .subscriptions_enabled,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSetTransferHandleAsync(
    _context: XblContextHandle,
    _target_ref: XblMultiplayerSessionReference,
    _origin_ref: XblMultiplayerSessionReference,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 64)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSetTransferHandleResult(
    _async_blk: *mut KraitAsyncBlock,
    out_id: *mut c_char,
) -> i32 {
    if !out_id.is_null() {
        let _ = copy_cstr(out_id, 64, "krait-transfer-0001");
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerWriteSessionAsync(
    _context: XblContextHandle,
    session: *mut c_void,
    _write_mode: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !session.is_null() {
        let s = &*session.cast::<SessionObj>();
        s.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .write_status = 0;
        (*async_blk).result_ptr = Box::into_raw(Box::new(SessionObj {
            session_ref: s.session_ref,
            inner: Arc::clone(&s.inner),
        }))
        .cast();
    }
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerWriteSessionResult(
    async_blk: *mut KraitAsyncBlock,
    out_handle: *mut *mut c_void,
) -> i32 {
    XblMultiplayerGetSessionResult(async_blk, out_handle)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerWriteSessionByHandleAsync(
    context: XblContextHandle,
    session: *mut c_void,
    write_mode: u32,
    _handle_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XblMultiplayerWriteSessionAsync(context, session, write_mode, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerWriteSessionByHandleResult(
    async_blk: *mut KraitAsyncBlock,
    out_handle: *mut *mut c_void,
) -> i32 {
    XblMultiplayerGetSessionResult(async_blk, out_handle)
}

// ============================================================================
// XblMultiplayerSearchHandle (14)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleDuplicateHandle(
    handle: *mut c_void,
    out_dup: *mut *mut c_void,
) -> i32 {
    if handle.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src = &*handle.cast::<SearchHandleObj>();
    *out_dup = Box::into_raw(Box::new(SearchHandleObj {
        inner: Arc::clone(&src.inner),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleCloseHandle(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<SearchHandleObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetCreationTime(
    _handle: *mut c_void,
    out_time: *mut i64,
) -> i32 {
    if !out_time.is_null() {
        *out_time = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetCustomSessionPropertiesJson(
    handle: *mut c_void,
    out_json: *mut *const c_char,
) -> i32 {
    if handle.is_null() || out_json.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_json = (&*handle.cast::<SearchHandleObj>())
        .inner
        .props_json
        .as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetId(
    handle: *mut c_void,
    out_id: *mut *const c_char,
) -> i32 {
    if handle.is_null() || out_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_id = (&*handle.cast::<SearchHandleObj>()).inner.id.as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetJoinRestriction(
    handle: *mut c_void,
    out_res: *mut u32,
) -> i32 {
    if handle.is_null() || out_res.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_res = (&*handle.cast::<SearchHandleObj>()).inner.join_restriction;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetMemberCounts(
    _handle: *mut c_void,
    out_max: *mut usize,
    out_cur: *mut usize,
) -> i32 {
    if !out_max.is_null() {
        *out_max = 16;
    }
    if !out_cur.is_null() {
        *out_cur = 1;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetNumberAttributes(
    _handle: *mut c_void,
    out_attrs: *mut *const c_void,
    out_count: *mut usize,
) -> i32 {
    if !out_attrs.is_null() {
        *out_attrs = ptr::null();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetSessionClosed(
    handle: *mut c_void,
    out_closed: *mut u8,
) -> i32 {
    if handle.is_null() || out_closed.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_closed = u8::from((&*handle.cast::<SearchHandleObj>()).inner.closed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetSessionOwnerXuids(
    _handle: *mut c_void,
    out_xuids: *mut *const u64,
    out_count: *mut usize,
) -> i32 {
    if !out_xuids.is_null() {
        *out_xuids = ptr::null();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetSessionReference(
    handle: *mut c_void,
    out_ref: *mut XblMultiplayerSessionReference,
) -> i32 {
    if handle.is_null() || out_ref.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_ref = (&*handle.cast::<SearchHandleObj>()).inner.session_ref;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetStringAttributes(
    _handle: *mut c_void,
    out_attrs: *mut *const c_void,
    out_count: *mut usize,
) -> i32 {
    if !out_attrs.is_null() {
        *out_attrs = ptr::null();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetTags(
    _handle: *mut c_void,
    out_tags: *mut *const c_void,
    out_count: *mut usize,
) -> i32 {
    if !out_tags.is_null() {
        *out_tags = ptr::null();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSearchHandleGetVisibility(
    handle: *mut c_void,
    out_vis: *mut u32,
) -> i32 {
    if handle.is_null() || out_vis.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_vis = (&*handle.cast::<SearchHandleObj>()).inner.visibility;
    KRAIT_STATUS_SUCCESS
}

// ============================================================================
// XblMultiplayerManager (49)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerInitialize(
    _lobby_session_template_name: *const c_char,
    _queue: *mut c_void,
) -> i32 {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .initialized = true;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerDoWork(
    out_events: *mut *const c_void,
    out_count: *mut usize,
) -> i32 {
    if !out_events.is_null() {
        *out_events = ptr::null();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerAutoFillMembersDuringMatchmaking() -> u8 {
    u8::from(
        manager_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .auto_fill,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerSetAutoFillMembersDuringMatchmaking(
    auto_fill: u8,
) {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .auto_fill = auto_fill != 0;
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerCancelMatch() {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .match_status = 0;
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerEstimatedMatchWaitTime() -> u64 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerFindMatch(
    _hopper_name: *const c_char,
    _attrs_json: *const c_char,
    _timeout_secs: u32,
) -> i32 {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .match_status = 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerMatchStatus() -> u32 {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .match_status
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerJoinability() -> u32 {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .joinability
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerSetJoinability(
    joinability: u32,
    _context: *mut c_void,
) -> i32 {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .joinability = joinability;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerSetQosMeasurements(
    _measurements_json: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerJoinGame(
    _session_name: *const c_char,
    _template_name: *const c_char,
    _scid: *const c_char,
) -> i32 {
    let mut st = manager_state().lock().unwrap_or_else(|e| e.into_inner());
    st.game_active = true;
    st.game_member_xuids = if st.lobby_member_xuids.is_empty() {
        vec![crate::XBL_DEFAULT_XUID]
    } else {
        st.lobby_member_xuids.clone()
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerJoinGameFromLobby(
    _template_name: *const c_char,
) -> i32 {
    let mut st = manager_state().lock().unwrap_or_else(|e| e.into_inner());
    st.game_active = true;
    st.game_member_xuids = if st.lobby_member_xuids.is_empty() {
        vec![crate::XBL_DEFAULT_XUID]
    } else {
        st.lobby_member_xuids.clone()
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerJoinLobby(
    _handle_id: *const c_char,
    user: KraitUserHandle,
) -> i32 {
    let mut xuid = crate::XBL_DEFAULT_XUID;
    if !user.is_null() {
        let _ = XUserGetId(user, &mut xuid);
    }
    let mut st = manager_state().lock().unwrap_or_else(|e| e.into_inner());
    st.lobby_active = true;
    if st.lobby_member_xuids.is_empty() {
        st.lobby_member_xuids.push(xuid);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLeaveGame() -> i32 {
    let mut st = manager_state().lock().unwrap_or_else(|e| e.into_inner());
    st.game_active = false;
    st.game_member_xuids.clear();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionActive() -> u8 {
    u8::from(
        manager_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .game_active,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionConstants() -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionCorrelationId() -> *const c_char {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .correlation_id
        .as_ptr()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionHost(_out_host: *mut c_void) -> i32 {
    KRAIT_STATUS_NOT_FOUND
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionIsHost(_xuid: u64) -> u8 {
    1
}

unsafe fn write_manager_members(
    xuids: &[u64],
    in_lobby: bool,
    in_game: bool,
    count: usize,
    out: *mut c_void,
) -> i32 {
    if xuids.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    if out.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if count < xuids.len() {
        return KRAIT_STATUS_NO_MEMORY;
    }
    let empty = empty_cstr_ptr();
    let dst = out.cast::<XblMultiplayerManagerMember>();
    for (i, &xuid) in xuids.iter().enumerate() {
        ptr::write_unaligned(
            dst.add(i),
            XblMultiplayerManagerMember {
                member_id: (i as u32) + 1,
                _pad0: 0,
                team_id: empty,
                initial_team: empty,
                xbox_user_id: xuid,
                debug_gamertag: empty,
                is_local: 1,
                is_in_lobby: u8::from(in_lobby),
                is_in_game: u8::from(in_game),
                _pad1: 0,
                status: 2,
                connection_address: empty,
                properties_json: empty,
                device_token: empty,
            },
        );
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionMembersCount() -> usize {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .game_member_xuids
        .len()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionMembers(
    count: usize,
    out: *mut c_void,
) -> i32 {
    let st = manager_state().lock().unwrap_or_else(|e| e.into_inner());
    write_manager_members(&st.game_member_xuids, st.lobby_active, true, count, out)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionPropertiesJson() -> *const c_char {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .props_json
        .as_ptr()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionSessionReference(
) -> *const XblMultiplayerSessionReference {
    let sref = manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .game_ref;
    stable_session_ref_ptr(sref, true)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionSetProperties(
    _name: *const c_char,
    _value_json: *const c_char,
    _context: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionSetSynchronizedHost(
    _device_token: *const c_char,
    _context: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerGameSessionSetSynchronizedProperties(
    _name: *const c_char,
    _value_json: *const c_char,
    _context: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionAddLocalUser(
    user: KraitUserHandle,
) -> i32 {
    if user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut xuid = crate::XBL_DEFAULT_XUID;
    let _ = XUserGetId(user, &mut xuid);
    let mut st = manager_state().lock().unwrap_or_else(|e| e.into_inner());
    st.lobby_active = true;
    st.lobby_member_xuids.push(xuid);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionRemoveLocalUser(
    user: KraitUserHandle,
) -> i32 {
    if user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut xuid = crate::XBL_DEFAULT_XUID;
    let _ = XUserGetId(user, &mut xuid);
    let mut st = manager_state().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(pos) = st.lobby_member_xuids.iter().rposition(|&x| x == xuid) {
        st.lobby_member_xuids.remove(pos);
    } else {
        st.lobby_member_xuids.pop();
    }
    if st.lobby_member_xuids.is_empty() {
        st.lobby_active = false;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionConstants() -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionCorrelationId() -> *const c_char {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .correlation_id
        .as_ptr()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionDeleteLocalMemberProperties(
    _user: KraitUserHandle,
    _name: *const c_char,
    _context: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionHost(_out_host: *mut c_void) -> i32 {
    KRAIT_STATUS_NOT_FOUND
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionInviteFriends(
    _user: KraitUserHandle,
    _context_str: *const c_char,
    _custom_activation: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionInviteUsers(
    _user: KraitUserHandle,
    _xuids: *const u64,
    _count: usize,
    _context_str: *const c_char,
    _custom_activation: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionIsHost(_xuid: u64) -> u8 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionLastTournamentTeamResult(
) -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionLocalMembersCount() -> usize {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .lobby_member_xuids
        .len()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionLocalMembers(
    count: usize,
    out: *mut c_void,
) -> i32 {
    let st = manager_state().lock().unwrap_or_else(|e| e.into_inner());
    write_manager_members(&st.lobby_member_xuids, true, st.game_active, count, out)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionMembersCount() -> usize {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .lobby_member_xuids
        .len()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionMembers(
    count: usize,
    out: *mut c_void,
) -> i32 {
    let st = manager_state().lock().unwrap_or_else(|e| e.into_inner());
    write_manager_members(&st.lobby_member_xuids, true, st.game_active, count, out)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionPropertiesJson() -> *const c_char {
    manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .props_json
        .as_ptr()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionSessionReference(
) -> *const XblMultiplayerSessionReference {
    let sref = manager_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .lobby_ref;
    stable_session_ref_ptr(sref, false)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionSetLocalMemberConnectionAddress(
    _user: KraitUserHandle,
    _addr: *const c_char,
    _context: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionSetLocalMemberProperties(
    _user: KraitUserHandle,
    _name: *const c_char,
    _value_json: *const c_char,
    _context: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionSetProperties(
    _name: *const c_char,
    _value_json: *const c_char,
    _context: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionSetSynchronizedHost(
    _device_token: *const c_char,
    _context: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerLobbySessionSetSynchronizedProperties(
    _name: *const c_char,
    _value_json: *const c_char,
    _context: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerManagerMemberAreMembersOnSameDevice(
    _first: *const c_void,
    _second: *const c_void,
) -> u8 {
    1
}

// ============================================================================
// XblMultiplayerSession (65)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCreateHandle(
    xuid: u64,
    session_ref: *const XblMultiplayerSessionReference,
    _init_args: *const c_void,
) -> *mut c_void {
    let sref = if session_ref.is_null() {
        XblMultiplayerSessionReference::default()
    } else {
        *session_ref
    };
    new_session_ptr(xuid, sref, 16)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionDuplicateHandle(
    session: *mut c_void,
    out_dup: *mut *mut c_void,
) -> i32 {
    if session.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src = &*session.cast::<SessionObj>();
    *out_dup = Box::into_raw(Box::new(SessionObj {
        session_ref: src.session_ref,
        inner: Arc::clone(&src.inner),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCloseHandle(session: *mut c_void) {
    if !session.is_null() {
        drop(Box::from_raw(session.cast::<SessionObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionAddMemberReservation(
    session: *mut c_void,
    _xuid: u64,
    _member_constants_json: *const c_char,
    _initialize_requested: u8,
) -> i32 {
    if session.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*session.cast::<SessionObj>())
        .inner
        .lock()
        .unwrap()
        .member_count += 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionArbitrationServer(
    _session: *mut c_void,
) -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionArbitrationStatus(_session: *mut c_void) -> u32 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCompare(
    first: *mut c_void,
    second: *mut c_void,
) -> u32 {
    if first.is_null() || second.is_null() {
        return u32::from(first != second);
    }
    let a = &*first.cast::<SessionObj>();
    let b = &*second.cast::<SessionObj>();
    u32::from(!Arc::ptr_eq(&a.inner, &b.inner))
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetArbitrationTimeouts(
    _session: *mut c_void,
    _forfeit: u64,
    _results: u64,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetCapabilities(
    _session: *mut c_void,
    _caps: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetCloudComputePackageJson(
    _session: *mut c_void,
    _json: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetMaxMembersInSession(
    session: *mut c_void,
    max_members: u32,
) {
    if !session.is_null() {
        (&*session.cast::<SessionObj>())
            .inner
            .lock()
            .unwrap()
            .max_members = max_members;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetMeasurementServerAddressesJson(
    _session: *mut c_void,
    _json: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetMemberInitialization(
    _session: *mut c_void,
    _init: *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetPeerToHostRequirements(
    _session: *mut c_void,
    _reqs: *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetPeerToPeerRequirements(
    _session: *mut c_void,
    _reqs: *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetQosConnectivityMetrics(
    _session: *mut c_void,
    _enable_latency: u8,
    _enable_bw_down: u8,
    _enable_bw_up: u8,
    _enable_custom: u8,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetTimeouts(
    _session: *mut c_void,
    _reserved: u64,
    _inactive: u64,
    _ready: u64,
    _empty: u64,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionConstantsSetVisibility(
    session: *mut c_void,
    visibility: u32,
) {
    if !session.is_null() {
        (&*session.cast::<SessionObj>())
            .inner
            .lock()
            .unwrap()
            .visibility = visibility;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUser(
    _session: *mut c_void,
) -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUserDeleteCustomPropertyJson(
    _session: *mut c_void,
    _name: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUserSetCustomPropertyJson(
    _session: *mut c_void,
    _name: *const c_char,
    _json: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUserSetEncounters(
    _session: *mut c_void,
    _encounters: *const *const c_char,
    _count: usize,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUserSetGroups(
    _session: *mut c_void,
    _groups: *const *const c_char,
    _count: usize,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUserSetMembersInGroup(
    _session: *mut c_void,
    _members: *const u32,
    _count: usize,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUserSetQosMeasurements(
    _session: *mut c_void,
    _json: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUserSetRoles(
    _session: *mut c_void,
    _roles: *const c_void,
    _count: usize,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUserSetSecureDeviceAddressBase64(
    _session: *mut c_void,
    _addr: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUserSetServerQosMeasurements(
    _session: *mut c_void,
    _json: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionCurrentUserSetStatus(
    _session: *mut c_void,
    _status: u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionDeleteCustomPropertyJson(
    session: *mut c_void,
    name: *const c_char,
) -> i32 {
    if session.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*session.cast::<SessionObj>())
        .inner
        .lock()
        .unwrap()
        .properties
        .remove(&cstr_to_string(name));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionEtag(session: *mut c_void) -> *const c_char {
    if session.is_null() {
        return empty_cstr_ptr();
    }
    (&*session.cast::<SessionObj>())
        .inner
        .lock()
        .unwrap()
        .etag
        .as_ptr()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionGetInfo(_session: *mut c_void) -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionGetInitializationInfo(
    _session: *mut c_void,
) -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionGetMember(
    _session: *mut c_void,
    _member_id: u32,
) -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionGetRoleByName(
    _session: *mut c_void,
    _role_type_name: *const c_char,
    _role_name: *const c_char,
    out_role: *mut *const c_void,
) -> i32 {
    if !out_role.is_null() {
        *out_role = ptr::null();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionHostCandidates(
    _session: *mut c_void,
    out_tokens: *mut *const *const c_char,
    out_count: *mut usize,
) -> i32 {
    if !out_tokens.is_null() {
        *out_tokens = ptr::null();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionJoin(
    session: *mut c_void,
    _member_constants_json: *const c_char,
    _init_requested: u8,
    _join_with_active: u8,
) -> i32 {
    if session.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let s = (&*session.cast::<SessionObj>()).inner.lock();
    let mut g = s.unwrap();
    g.joined = true;
    g.member_count = g.member_count.max(1);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionLeave(session: *mut c_void) -> i32 {
    if session.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let s = (&*session.cast::<SessionObj>()).inner.lock();
    let mut g = s.unwrap();
    g.joined = false;
    g.member_count = g.member_count.saturating_sub(1);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionMatchmakingServer(
    _session: *mut c_void,
) -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionMembers(
    _session: *mut c_void,
    out_members: *mut *const c_void,
    out_count: *mut usize,
) -> i32 {
    if !out_members.is_null() {
        *out_members = ptr::null();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionMembersAccepted(session: *mut c_void) -> u32 {
    if session.is_null() {
        return 0;
    }
    (&*session.cast::<SessionObj>())
        .inner
        .lock()
        .unwrap()
        .member_count
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionPropertiesSetJoinRestriction(
    session: *mut c_void,
    join_restriction: u32,
) {
    if !session.is_null() {
        (&*session.cast::<SessionObj>())
            .inner
            .lock()
            .unwrap()
            .join_restriction = join_restriction;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionPropertiesSetKeywords(
    _session: *mut c_void,
    _keywords: *const *const c_char,
    _count: usize,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionPropertiesSetReadRestriction(
    session: *mut c_void,
    read_restriction: u32,
) {
    if !session.is_null() {
        (&*session.cast::<SessionObj>())
            .inner
            .lock()
            .unwrap()
            .read_restriction = read_restriction;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionPropertiesSetTurnCollection(
    _session: *mut c_void,
    _turns: *const u32,
    _count: usize,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionRawServersJson(
    session: *mut c_void,
) -> *const c_char {
    if session.is_null() {
        return empty_cstr_ptr();
    }
    (&*session.cast::<SessionObj>())
        .inner
        .lock()
        .unwrap()
        .raw_servers_json
        .as_ptr()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionReferenceCreate(
    scid: *const c_char,
    session_template_name: *const c_char,
    session_name: *const c_char,
) -> XblMultiplayerSessionReference {
    let mut r = XblMultiplayerSessionReference::default();
    let sc = if scid.is_null() {
        XBL_DEFAULT_SCID.to_owned()
    } else {
        cstr_to_string(scid)
    };
    let _ = copy_cstr(r.scid.as_mut_ptr(), r.scid.len(), &sc);
    let _ = copy_cstr(
        r.session_template_name.as_mut_ptr(),
        r.session_template_name.len(),
        &cstr_to_string(session_template_name),
    );
    let _ = copy_cstr(
        r.session_name.as_mut_ptr(),
        r.session_name.len(),
        &cstr_to_string(session_name),
    );
    r
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionReferenceIsValid(
    session_ref: *const XblMultiplayerSessionReference,
) -> u8 {
    if session_ref.is_null() {
        return 0;
    }
    let r = &*session_ref;
    u8::from(r.scid[0] != 0 && r.session_template_name[0] != 0 && r.session_name[0] != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionReferenceParseFromUriPath(
    path: *const c_char,
    out_ref: *mut XblMultiplayerSessionReference,
) -> i32 {
    if path.is_null() || out_ref.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let s = cstr_to_string(path);
    let parts: Vec<&str> = s.split('/').filter(|p| !p.is_empty()).collect();
    let mut r = XblMultiplayerSessionReference::default();
    if parts.len() >= 6 {
        let _ = copy_cstr(r.scid.as_mut_ptr(), r.scid.len(), parts[1]);
        let _ = copy_cstr(
            r.session_template_name.as_mut_ptr(),
            r.session_template_name.len(),
            parts[3],
        );
        let _ = copy_cstr(r.session_name.as_mut_ptr(), r.session_name.len(), parts[5]);
    }
    *out_ref = r;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionReferenceToUriPath(
    session_ref: *const XblMultiplayerSessionReference,
    out_path: *mut c_char,
    out_size: usize,
) -> i32 {
    if session_ref.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let r = &*session_ref;
    let scid = cstr_from_fixed(&r.scid);
    let tmpl = cstr_from_fixed(&r.session_template_name);
    let name = cstr_from_fixed(&r.session_name);
    let uri = format!("/serviceconfigs/{scid}/sessiontemplates/{tmpl}/sessions/{name}");
    copy_cstr(out_path, out_size, &uri)
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionRoleTypes(
    _session: *mut c_void,
    out_roles: *mut *const c_void,
    out_count: *mut usize,
) -> i32 {
    if !out_roles.is_null() {
        *out_roles = ptr::null();
    }
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSessionConstants(
    _session: *mut c_void,
) -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSessionProperties(
    _session: *mut c_void,
) -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSessionReference(
    session: *mut c_void,
) -> *const XblMultiplayerSessionReference {
    static DEF: OnceLock<XblMultiplayerSessionReference> = OnceLock::new();
    if session.is_null() {
        return DEF.get_or_init(XblMultiplayerSessionReference::default);
    }
    &(*session.cast::<SessionObj>()).session_ref
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetAllocateCloudCompute(
    _session: *mut c_void,
    _allocate: u8,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetClosed(session: *mut c_void, closed: u8) {
    if !session.is_null() {
        (&*session.cast::<SessionObj>())
            .inner
            .lock()
            .unwrap()
            .closed = closed != 0;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetCustomPropertyJson(
    session: *mut c_void,
    name: *const c_char,
    value_json: *const c_char,
) -> i32 {
    if session.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*session.cast::<SessionObj>())
        .inner
        .lock()
        .unwrap()
        .properties
        .insert(cstr_to_string(name), cstr_to_string(value_json));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetHostDeviceToken(
    session: *mut c_void,
    token: *const c_char,
) {
    if !session.is_null() {
        (&*session.cast::<SessionObj>())
            .inner
            .lock()
            .unwrap()
            .host_device_token = make_c_string(&cstr_to_string(token));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetInitializationSucceeded(
    session: *mut c_void,
    succeeded: u8,
) {
    if !session.is_null() {
        (&*session.cast::<SessionObj>())
            .inner
            .lock()
            .unwrap()
            .init_succeeded = succeeded != 0;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetLocked(session: *mut c_void, locked: u8) {
    if !session.is_null() {
        (&*session.cast::<SessionObj>())
            .inner
            .lock()
            .unwrap()
            .locked = locked != 0;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetMatchmakingResubmit(
    _session: *mut c_void,
    _resubmit: u8,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetMatchmakingServerConnectionPath(
    _session: *mut c_void,
    _path: *const c_char,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetMatchmakingTargetSessionConstantsJson(
    _session: *mut c_void,
    _json: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetMutableRoleSettings(
    _session: *mut c_void,
    _role_type: *const c_char,
    _role: *const c_char,
    _max_members: *const u32,
    _target_members: *const u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetRawServersJson(
    session: *mut c_void,
    json: *const c_char,
) -> i32 {
    if session.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut guard = (&*session.cast::<SessionObj>())
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let prev = std::mem::replace(
        &mut guard.raw_servers_json,
        make_c_string(&cstr_to_string(json)),
    );
    guard.retained_raw_servers_json.push(prev);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetServerConnectionStringCandidates(
    _session: *mut c_void,
    _candidates: *const *const c_char,
    _count: usize,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSetSessionChangeSubscription(
    session: *mut c_void,
    change_types: u32,
) -> i32 {
    if session.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*session.cast::<SessionObj>())
        .inner
        .lock()
        .unwrap()
        .subscribed_types = change_types;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionSubscribedChangeTypes(
    session: *mut c_void,
) -> u32 {
    if session.is_null() {
        return 0;
    }
    (&*session.cast::<SessionObj>())
        .inner
        .lock()
        .unwrap()
        .subscribed_types
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionTimeOfSession(_session: *mut c_void) -> i64 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionTournamentsServer(
    _session: *mut c_void,
) -> *const c_void {
    ptr::null()
}

#[no_mangle]
pub unsafe extern "win64" fn XblMultiplayerSessionWriteStatus(session: *mut c_void) -> i32 {
    if session.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*session.cast::<SessionObj>())
        .inner
        .lock()
        .unwrap()
        .write_status
}
