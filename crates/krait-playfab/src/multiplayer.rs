// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{cstr_to_string, make_c_string};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::sync::{Arc, Mutex, OnceLock};

struct LobbyObj {
    id: CString,
    conn_str: CString,
    max_members: u32,
    access_policy: u32,
    owner: CString,
    membership_lock: u32,
    members: Vec<CString>,
    member_ptrs: Vec<*const c_char>,
    lobby_props: HashMap<String, CString>,
    lobby_key_cache: Vec<CString>,
    lobby_key_ptrs: Vec<*const c_char>,
    search_props: HashMap<String, CString>,
    search_key_cache: Vec<CString>,
    search_key_ptrs: Vec<*const c_char>,
    member_props: HashMap<String, CString>,
    member_key_cache: Vec<CString>,
    member_key_ptrs: Vec<*const c_char>,
}

unsafe impl Send for LobbyObj {}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct PfStateChange {
    state_change_type: u32,
}

struct ActiveBatch {
    ptrs: Box<[*const c_void]>,
    _changes: Box<[PfStateChange]>,
}

unsafe impl Send for ActiveBatch {}

struct TicketObj {
    id: CString,
    status: u32,
    context: usize,
}

struct MultiplayerState {
    initialized: bool,
    entity_token: String,
    affinity_mask: u64,
    lobby_state_changes: Vec<u32>,
    active_lobby_batches: HashMap<usize, ActiveBatch>,
    mm_state_changes: Vec<u32>,
    active_mm_batches: HashMap<usize, ActiveBatch>,
}

fn mp_state() -> &'static Mutex<MultiplayerState> {
    static ST: OnceLock<Mutex<MultiplayerState>> = OnceLock::new();
    ST.get_or_init(|| {
        Mutex::new(MultiplayerState {
            initialized: false,
            entity_token: String::new(),
            affinity_mask: 0,
            lobby_state_changes: Vec::new(),
            active_lobby_batches: HashMap::new(),
            mm_state_changes: Vec::new(),
            active_mm_batches: HashMap::new(),
        })
    })
}

fn build_active_batch(types: Vec<u32>) -> (u32, *const *const c_void, ActiveBatch) {
    let mut changes: Box<[PfStateChange]> = types
        .into_iter()
        .map(|state_change_type| PfStateChange { state_change_type })
        .collect();
    let ptrs: Box<[*const c_void]> = changes
        .iter_mut()
        .map(|c| (c as *mut PfStateChange).cast::<c_void>().cast_const())
        .collect();
    let count = ptrs.len() as u32;
    let base = ptrs.as_ptr();
    (
        count,
        base,
        ActiveBatch {
            ptrs,
            _changes: changes,
        },
    )
}

fn new_lobby_ptr(max_members: u32, access_policy: u32) -> *mut c_void {
    let lobby = LobbyObj {
        id: make_c_string("krait-lobby-0001"),
        conn_str: make_c_string("krait://lobby/0001"),
        max_members: max_members.max(1),
        access_policy,
        owner: make_c_string("krait-entity-local"),
        membership_lock: 0,
        members: vec![make_c_string("krait-entity-local")],
        member_ptrs: Vec::new(),
        lobby_props: HashMap::new(),
        lobby_key_cache: Vec::new(),
        lobby_key_ptrs: Vec::new(),
        search_props: HashMap::new(),
        search_key_cache: Vec::new(),
        search_key_ptrs: Vec::new(),
        member_props: HashMap::new(),
        member_key_cache: Vec::new(),
        member_key_ptrs: Vec::new(),
    };
    Box::into_raw(Box::new(Arc::new(Mutex::new(lobby)))).cast()
}

fn new_ticket_ptr(ctx: *mut c_void) -> *mut c_void {
    Box::into_raw(Box::new(Mutex::new(TicketObj {
        id: make_c_string("krait-mm-ticket-0001"),
        status: 3, // WaitingForMatch
        context: ctx as usize,
    })))
    .cast()
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerInitialize(
    _title_id: *const c_char,
    out_handle: *mut *mut c_void,
) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    mp_state().lock().unwrap().initialized = true;
    *out_handle = 0x5046_4D50_usize as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerUninitialize(_handle: *mut c_void) -> i32 {
    let mut st = mp_state().lock().unwrap();
    st.initialized = false;
    st.lobby_state_changes.clear();
    st.active_lobby_batches.clear();
    st.mm_state_changes.clear();
    st.active_mm_batches.clear();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerSetEntityToken(
    _handle: *mut c_void,
    _entity_key: *const c_void,
    entity_token: *const c_char,
) -> i32 {
    mp_state().lock().unwrap().entity_token = cstr_to_string(entity_token);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerSetThreadAffinityMask(
    _thread_type: u32,
    affinity_mask: u64,
) -> i32 {
    mp_state().lock().unwrap().affinity_mask = affinity_mask;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerSetMemoryCallbacks(
    _alloc_fn: *mut c_void,
    _free_fn: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerGetErrorMessage(error: i32) -> *const c_char {
    static OK_MSG: OnceLock<CString> = OnceLock::new();
    static ERR_MSG: OnceLock<CString> = OnceLock::new();
    if error == 0 {
        OK_MSG.get_or_init(|| make_c_string("Success")).as_ptr()
    } else {
        ERR_MSG
            .get_or_init(|| make_c_string("PlayFabMultiplayer error"))
            .as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerStartProcessingLobbyStateChanges(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_changes: *mut *const *const c_void,
) -> i32 {
    let mut st = mp_state().lock().unwrap();
    let drained = std::mem::take(&mut st.lobby_state_changes);
    if drained.is_empty() {
        if !out_count.is_null() {
            *out_count = 0;
        }
        if !out_changes.is_null() {
            *out_changes = ptr::null();
        }
        return KRAIT_STATUS_SUCCESS;
    }
    let (count, base, batch) = build_active_batch(drained);
    let key = batch.ptrs.as_ptr() as usize;
    st.active_lobby_batches.insert(key, batch);
    if !out_count.is_null() {
        *out_count = count;
    }
    if !out_changes.is_null() {
        *out_changes = base;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerFinishProcessingLobbyStateChanges(
    _handle: *mut c_void,
    _count: u32,
    changes: *const *const c_void,
) -> i32 {
    if !changes.is_null() {
        mp_state()
            .lock()
            .unwrap()
            .active_lobby_batches
            .remove(&(changes as usize));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerStartProcessingMatchmakingStateChanges(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_changes: *mut *const *const c_void,
) -> i32 {
    let mut st = mp_state().lock().unwrap();
    let drained = std::mem::take(&mut st.mm_state_changes);
    if drained.is_empty() {
        if !out_count.is_null() {
            *out_count = 0;
        }
        if !out_changes.is_null() {
            *out_changes = ptr::null();
        }
        return KRAIT_STATUS_SUCCESS;
    }
    let (count, base, batch) = build_active_batch(drained);
    let key = batch.ptrs.as_ptr() as usize;
    st.active_mm_batches.insert(key, batch);
    if !out_count.is_null() {
        *out_count = count;
    }
    if !out_changes.is_null() {
        *out_changes = base;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerFinishProcessingMatchmakingStateChanges(
    _handle: *mut c_void,
    _count: u32,
    changes: *const *const c_void,
) -> i32 {
    if !changes.is_null() {
        mp_state()
            .lock()
            .unwrap()
            .active_mm_batches
            .remove(&(changes as usize));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerCreateAndJoinLobby(
    _handle: *mut c_void,
    _creator: *const c_void,
    _create_cfg: *const c_void,
    _join_cfg: *const c_void,
    _async_ctx: *mut c_void,
    out_lobby: *mut *mut c_void,
) -> i32 {
    if out_lobby.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_lobby = new_lobby_ptr(16, 0);
    mp_state().lock().unwrap().lobby_state_changes.push(1);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerCreateAndClaimServerLobby(
    _handle: *mut c_void,
    _server: *const c_void,
    _create_cfg: *const c_void,
    _async_ctx: *mut c_void,
    out_lobby: *mut *mut c_void,
) -> i32 {
    PFMultiplayerCreateAndJoinLobby(
        _handle,
        ptr::null(),
        ptr::null(),
        ptr::null(),
        ptr::null_mut(),
        out_lobby,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerJoinLobby(
    handle: *mut c_void,
    _joiner: *const c_void,
    _conn_str: *const c_char,
    _cfg: *const c_void,
    _async_ctx: *mut c_void,
    out_lobby: *mut *mut c_void,
) -> i32 {
    PFMultiplayerCreateAndJoinLobby(
        handle,
        ptr::null(),
        ptr::null(),
        ptr::null(),
        ptr::null_mut(),
        out_lobby,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerJoinLobbyAsServer(
    handle: *mut c_void,
    _server: *const c_void,
    _conn_str: *const c_char,
    _cfg: *const c_void,
    _async_ctx: *mut c_void,
    out_lobby: *mut *mut c_void,
) -> i32 {
    PFMultiplayerCreateAndJoinLobby(
        handle,
        ptr::null(),
        ptr::null(),
        ptr::null(),
        ptr::null_mut(),
        out_lobby,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerFindLobbies(
    _handle: *mut c_void,
    _searching_entity: *const c_void,
    _config: *const c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    mp_state().lock().unwrap().lobby_state_changes.push(2);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerCreateMatchmakingTicket(
    _handle: *mut c_void,
    _local_user_count: u32,
    _local_users: *const c_void,
    _local_user_attrs: *const *const c_char,
    _config: *const c_void,
    async_ctx: *mut c_void,
    out_ticket: *mut *mut c_void,
) -> i32 {
    if out_ticket.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_ticket = new_ticket_ptr(async_ctx);
    mp_state().lock().unwrap().mm_state_changes.push(1);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerCreateServerBackfillTicket(
    handle: *mut c_void,
    _server: *const c_void,
    _config: *const c_void,
    async_ctx: *mut c_void,
    out_ticket: *mut *mut c_void,
) -> i32 {
    PFMultiplayerCreateMatchmakingTicket(
        handle,
        0,
        ptr::null(),
        ptr::null(),
        ptr::null(),
        async_ctx,
        out_ticket,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerJoinMatchmakingTicketFromId(
    handle: *mut c_void,
    _local_user_count: u32,
    _local_users: *const c_void,
    _local_user_attrs: *const *const c_char,
    _ticket_id: *const c_char,
    _queue_name: *const c_char,
    async_ctx: *mut c_void,
    out_ticket: *mut *mut c_void,
) -> i32 {
    PFMultiplayerCreateMatchmakingTicket(
        handle,
        0,
        ptr::null(),
        ptr::null(),
        ptr::null(),
        async_ctx,
        out_ticket,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetLobbyId(
    lobby: *mut c_void,
    out_id: *mut *const c_char,
) -> i32 {
    if lobby.is_null() || out_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_id = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>())
        .lock()
        .unwrap()
        .id
        .as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetConnectionString(
    lobby: *mut c_void,
    out_str: *mut *const c_char,
) -> i32 {
    if lobby.is_null() || out_str.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_str = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>())
        .lock()
        .unwrap()
        .conn_str
        .as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetMaxMemberCount(
    lobby: *mut c_void,
    out_count: *mut u32,
) -> i32 {
    if lobby.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>())
        .lock()
        .unwrap()
        .max_members;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetAccessPolicy(
    lobby: *mut c_void,
    out_policy: *mut u32,
) -> i32 {
    if lobby.is_null() || out_policy.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_policy = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>())
        .lock()
        .unwrap()
        .access_policy;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetOwner(
    lobby: *mut c_void,
    out_owner: *mut *const c_char,
) -> i32 {
    if lobby.is_null() || out_owner.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_owner = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>())
        .lock()
        .unwrap()
        .owner
        .as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetMembers(
    lobby: *mut c_void,
    out_count: *mut u32,
    out_members: *mut *const c_void,
) -> i32 {
    if lobby.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut g = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>()).lock().unwrap();
    g.member_ptrs = g.members.iter().map(|s| s.as_ptr()).collect();
    *out_count = g.member_ptrs.len() as u32;
    if !out_members.is_null() {
        *out_members = if g.member_ptrs.is_empty() {
            ptr::null()
        } else {
            g.member_ptrs.as_ptr().cast()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetMemberConnectionStatus(
    _lobby: *mut c_void,
    _member: *const c_void,
    out_status: *mut u32,
) -> i32 {
    if !out_status.is_null() {
        *out_status = 1; // Connected
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetMembershipLock(
    lobby: *mut c_void,
    out_lock: *mut u32,
) -> i32 {
    if lobby.is_null() || out_lock.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_lock = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>())
        .lock()
        .unwrap()
        .membership_lock;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetLobbyProperty(
    lobby: *mut c_void,
    key: *const c_char,
    out_val: *mut *const c_char,
) -> i32 {
    if lobby.is_null() || out_val.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let g = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>()).lock().unwrap();
    *out_val = g
        .lobby_props
        .get(&cstr_to_string(key))
        .map_or(ptr::null(), |v| v.as_ptr());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetLobbyPropertyKeys(
    lobby: *mut c_void,
    out_count: *mut u32,
    out_keys: *mut *const *const c_char,
) -> i32 {
    if lobby.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut g = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>()).lock().unwrap();
    let mut keys: Vec<String> = g.lobby_props.keys().cloned().collect();
    keys.sort();
    g.lobby_key_cache = keys.into_iter().map(|k| make_c_string(&k)).collect();
    g.lobby_key_ptrs = g.lobby_key_cache.iter().map(|s| s.as_ptr()).collect();
    *out_count = g.lobby_key_ptrs.len() as u32;
    if !out_keys.is_null() {
        *out_keys = if g.lobby_key_ptrs.is_empty() {
            ptr::null()
        } else {
            g.lobby_key_ptrs.as_ptr()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetMemberProperty(
    lobby: *mut c_void,
    _member: *const c_void,
    key: *const c_char,
    out_val: *mut *const c_char,
) -> i32 {
    if lobby.is_null() || out_val.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let g = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>()).lock().unwrap();
    *out_val = g
        .member_props
        .get(&cstr_to_string(key))
        .map_or(ptr::null(), |v| v.as_ptr());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetMemberPropertyKeys(
    lobby: *mut c_void,
    _member: *const c_void,
    out_count: *mut u32,
    out_keys: *mut *const *const c_char,
) -> i32 {
    if lobby.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut g = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>()).lock().unwrap();
    let mut keys: Vec<String> = g.member_props.keys().cloned().collect();
    keys.sort();
    g.member_key_cache = keys.into_iter().map(|k| make_c_string(&k)).collect();
    g.member_key_ptrs = g.member_key_cache.iter().map(|s| s.as_ptr()).collect();
    *out_count = g.member_key_ptrs.len() as u32;
    if !out_keys.is_null() {
        *out_keys = if g.member_key_ptrs.is_empty() {
            ptr::null()
        } else {
            g.member_key_ptrs.as_ptr()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetSearchProperty(
    lobby: *mut c_void,
    key: *const c_char,
    out_val: *mut *const c_char,
) -> i32 {
    if lobby.is_null() || out_val.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let g = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>()).lock().unwrap();
    *out_val = g
        .search_props
        .get(&cstr_to_string(key))
        .map_or(ptr::null(), |v| v.as_ptr());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetSearchPropertyKeys(
    lobby: *mut c_void,
    out_count: *mut u32,
    out_keys: *mut *const *const c_char,
) -> i32 {
    if lobby.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut g = (&*lobby.cast::<Arc<Mutex<LobbyObj>>>()).lock().unwrap();
    let mut keys: Vec<String> = g.search_props.keys().cloned().collect();
    keys.sort();
    g.search_key_cache = keys.into_iter().map(|k| make_c_string(&k)).collect();
    g.search_key_ptrs = g.search_key_cache.iter().map(|s| s.as_ptr()).collect();
    *out_count = g.search_key_ptrs.len() as u32;
    if !out_keys.is_null() {
        *out_keys = if g.search_key_ptrs.is_empty() {
            ptr::null()
        } else {
            g.search_key_ptrs.as_ptr()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyPostUpdate(
    lobby: *mut c_void,
    key: *const c_char,
    val: *const c_char,
    _async_ctx: *mut c_void,
) -> i32 {
    if lobby.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !key.is_null() {
        (&*lobby.cast::<Arc<Mutex<LobbyObj>>>())
            .lock()
            .unwrap()
            .lobby_props
            .insert(cstr_to_string(key), make_c_string(&cstr_to_string(val)));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyPostUpdateAsServer(
    lobby: *mut c_void,
    key: *const c_char,
    val: *const c_char,
    async_ctx: *mut c_void,
) -> i32 {
    PFLobbyPostUpdate(lobby, key, val, async_ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyAddMember(
    lobby: *mut c_void,
    member: *const c_char,
    _async_ctx: *mut c_void,
) -> i32 {
    if lobby.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*lobby.cast::<Arc<Mutex<LobbyObj>>>())
        .lock()
        .unwrap()
        .members
        .push(make_c_string(&cstr_to_string(member)));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyForceRemoveMember(
    lobby: *mut c_void,
    member: *const c_char,
    _prevent_rejoin: u8,
    _async_ctx: *mut c_void,
) -> i32 {
    if lobby.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let name = make_c_string(&cstr_to_string(member));
    (&*lobby.cast::<Arc<Mutex<LobbyObj>>>())
        .lock()
        .unwrap()
        .members
        .retain(|m| m != &name);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyLeave(
    lobby: *mut c_void,
    _local_user: *const c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    if !lobby.is_null() {
        drop(Box::from_raw(lobby.cast::<Arc<Mutex<LobbyObj>>>()));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyLeaveAsServer(
    lobby: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    PFLobbyLeave(lobby, ptr::null(), ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbySendInvite(
    _lobby: *mut c_void,
    _sender: *const c_void,
    _invitee: *const c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyArrangeJoinById(
    _handle: *mut c_void,
    _local_user: *const c_void,
    _lobby_id: *const c_char,
    _async_ctx: *mut c_void,
    out_lobby: *mut *mut c_void,
) -> i32 {
    if out_lobby.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_lobby = new_lobby_ptr(16, 0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetServer(
    _lobby: *mut c_void,
    out_server: *mut *const c_void,
) -> i32 {
    if !out_server.is_null() {
        *out_server = ptr::null();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyServerDeleteLobby(
    lobby: *mut c_void,
    async_ctx: *mut c_void,
) -> i32 {
    PFLobbyLeave(lobby, ptr::null(), async_ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketGetTicketId(
    ticket: *mut c_void,
    out_id: *mut *const c_char,
) -> i32 {
    if ticket.is_null() || out_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_id = (&*ticket.cast::<Mutex<TicketObj>>())
        .lock()
        .unwrap()
        .id
        .as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketGetStatus(
    ticket: *mut c_void,
    out_status: *mut u32,
) -> i32 {
    if ticket.is_null() || out_status.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_status = (&*ticket.cast::<Mutex<TicketObj>>()).lock().unwrap().status;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketGetMatch(
    _ticket: *mut c_void,
    out_match: *mut *const c_void,
) -> i32 {
    if !out_match.is_null() {
        *out_match = ptr::null();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketCancel(ticket: *mut c_void) -> i32 {
    if ticket.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*ticket.cast::<Mutex<TicketObj>>()).lock().unwrap().status = 4; // Canceled
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketSetCustomContext(
    ticket: *mut c_void,
    ctx: *mut c_void,
) -> i32 {
    if ticket.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*ticket.cast::<Mutex<TicketObj>>())
        .lock()
        .unwrap()
        .context = ctx as usize;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketGetCustomContext(
    ticket: *mut c_void,
    out_ctx: *mut *mut c_void,
) -> i32 {
    if ticket.is_null() || out_ctx.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_ctx = (&*ticket.cast::<Mutex<TicketObj>>())
        .lock()
        .unwrap()
        .context as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketCloseHandle(ticket: *mut c_void) {
    if !ticket.is_null() {
        drop(Box::from_raw(ticket.cast::<Mutex<TicketObj>>()));
    }
}
