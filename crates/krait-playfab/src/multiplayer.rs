// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{cstr_to_string, lock_or_recover, make_c_string, RawCString, RawSlice};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::sync::{Arc, Mutex, OnceLock};

const MAX_RETIRED_LOBBIES: usize = 256;

struct LobbyObj {
    id: RawCString,
    conn_str: RawCString,
    max_members: u32,
    access_policy: u32,
    owner: RawCString,
    membership_lock: u32,
    leaving: bool,
    str_arena: HashMap<String, RawCString>,
    members: Vec<String>,
    member_ptrs: Vec<*const c_char>,
    lobby_props: HashMap<String, *const c_char>,
    lobby_key_ptrs: Vec<*const c_char>,
    search_props: HashMap<String, *const c_char>,
    search_key_ptrs: Vec<*const c_char>,
    member_props: HashMap<String, *const c_char>,
    member_key_ptrs: Vec<*const c_char>,
}

unsafe impl Send for LobbyObj {}

impl LobbyObj {
    fn intern(&mut self, s: &str) -> *const c_char {
        self.str_arena
            .entry(s.to_owned())
            .or_insert_with(|| RawCString::from_str_lossy(s))
            .as_ptr()
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct PfStateChange {
    state_change_type: u32,
}

struct ActiveBatch {
    ptrs: RawSlice<*const c_void>,
    _changes: RawSlice<PfStateChange>,
    retired_lobbies: Vec<usize>,
}

unsafe impl Send for ActiveBatch {}

struct TicketObj {
    id: RawCString,
    status: u32,
    context: usize,
}

struct MultiplayerState {
    initialized: bool,
    next_handle_id: usize,
    entity_token: String,
    affinity_mask: u64,
    lobbies: HashMap<usize, Arc<Mutex<LobbyObj>>>,
    leaving_lobbies: Vec<usize>,
    tickets: HashMap<usize, Arc<Mutex<TicketObj>>>,
    lobby_state_changes: Vec<u32>,
    active_lobby_batches: HashMap<usize, ActiveBatch>,
    mm_state_changes: Vec<u32>,
    active_mm_batches: HashMap<usize, ActiveBatch>,
}

impl MultiplayerState {
    fn alloc_id(&mut self) -> usize {
        let id = self.next_handle_id;
        self.next_handle_id = self.next_handle_id.wrapping_add(1).max(0x4C4F_4201);
        id
    }
}

fn mp_state() -> &'static Mutex<MultiplayerState> {
    static ST: OnceLock<Mutex<MultiplayerState>> = OnceLock::new();
    ST.get_or_init(|| {
        Mutex::new(MultiplayerState {
            initialized: false,
            next_handle_id: 0x4C4F_4201,
            entity_token: String::new(),
            affinity_mask: 0,
            lobbies: HashMap::new(),
            leaving_lobbies: Vec::new(),
            tickets: HashMap::new(),
            lobby_state_changes: Vec::new(),
            active_lobby_batches: HashMap::new(),
            mm_state_changes: Vec::new(),
            active_mm_batches: HashMap::new(),
        })
    })
}

fn build_active_batch(
    types: Vec<u32>,
    retired_lobbies: Vec<usize>,
) -> (u32, *const *const c_void, ActiveBatch) {
    let raw_changes: Vec<PfStateChange> = types
        .into_iter()
        .map(|state_change_type| PfStateChange { state_change_type })
        .collect();
    let changes = RawSlice::from_vec(raw_changes);
    let changes_base = changes.as_mut_ptr();
    let ptrs_vec: Vec<*const c_void> = (0..changes.len())
        .map(|i| unsafe { changes_base.add(i).cast::<c_void>().cast_const() })
        .collect();
    let ptrs = RawSlice::from_vec(ptrs_vec);
    let count = ptrs.len() as u32;
    let base = ptrs.as_ptr();
    (
        count,
        base,
        ActiveBatch {
            ptrs,
            _changes: changes,
            retired_lobbies,
        },
    )
}

fn insert_lobby(max_members: u32, access_policy: u32, push_state_change: bool) -> *mut c_void {
    let mut lobby = LobbyObj {
        id: RawCString::from_str_lossy("krait-lobby-0001"),
        conn_str: RawCString::from_str_lossy("krait://lobby/0001"),
        max_members: max_members.max(1),
        access_policy,
        owner: RawCString::from_str_lossy("krait-entity-local"),
        membership_lock: 0,
        leaving: false,
        str_arena: HashMap::new(),
        members: vec!["krait-entity-local".to_owned()],
        member_ptrs: Vec::new(),
        lobby_props: HashMap::new(),
        lobby_key_ptrs: Vec::new(),
        search_props: HashMap::new(),
        search_key_ptrs: Vec::new(),
        member_props: HashMap::new(),
        member_key_ptrs: Vec::new(),
    };
    let _ = lobby.intern("krait-entity-local");
    let mut st = lock_or_recover(mp_state());
    let id = st.alloc_id();
    st.lobbies.insert(id, Arc::new(Mutex::new(lobby)));
    if push_state_change {
        st.lobby_state_changes.push(1);
    }
    id as *mut c_void
}

fn get_lobby(lobby: *mut c_void) -> Option<Arc<Mutex<LobbyObj>>> {
    if lobby.is_null() {
        return None;
    }
    lock_or_recover(mp_state())
        .lobbies
        .get(&(lobby as usize))
        .cloned()
}

fn get_ticket(ticket: *mut c_void) -> Option<Arc<Mutex<TicketObj>>> {
    if ticket.is_null() {
        return None;
    }
    lock_or_recover(mp_state())
        .tickets
        .get(&(ticket as usize))
        .cloned()
}

fn insert_ticket(ctx: *mut c_void) -> *mut c_void {
    let ticket = Arc::new(Mutex::new(TicketObj {
        id: RawCString::from_str_lossy("krait-mm-ticket-0001"),
        status: 3, // WaitingForMatch
        context: ctx as usize,
    }));
    let mut st = lock_or_recover(mp_state());
    let id = st.alloc_id();
    st.tickets.insert(id, ticket);
    st.mm_state_changes.push(1);
    id as *mut c_void
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerInitialize(
    _title_id: *const c_char,
    out_handle: *mut *mut c_void,
) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    lock_or_recover(mp_state()).initialized = true;
    *out_handle = 0x5046_4D50_usize as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerUninitialize(_handle: *mut c_void) -> i32 {
    let mut st = lock_or_recover(mp_state());
    st.initialized = false;
    st.lobbies.clear();
    st.leaving_lobbies.clear();
    st.tickets.clear();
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
    lock_or_recover(mp_state()).entity_token = cstr_to_string(entity_token);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerSetThreadAffinityMask(
    _thread_type: u32,
    affinity_mask: u64,
) -> i32 {
    lock_or_recover(mp_state()).affinity_mask = affinity_mask;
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
    if out_count.is_null() || out_changes.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = 0;
    *out_changes = ptr::null();
    let mut st = lock_or_recover(mp_state());
    let drained = std::mem::take(&mut st.lobby_state_changes);
    if drained.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let retired = std::mem::take(&mut st.leaving_lobbies);
    let (count, base, batch) = build_active_batch(drained, retired);
    let key = batch.ptrs.as_ptr() as usize;
    st.active_lobby_batches.insert(key, batch);
    *out_count = count;
    *out_changes = base;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerFinishProcessingLobbyStateChanges(
    _handle: *mut c_void,
    _count: u32,
    changes: *const *const c_void,
) -> i32 {
    if !changes.is_null() {
        let mut st = lock_or_recover(mp_state());
        if let Some(batch) = st.active_lobby_batches.remove(&(changes as usize)) {
            for lobby_id in batch.retired_lobbies {
                st.lobbies.remove(&lobby_id);
            }
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerStartProcessingMatchmakingStateChanges(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_changes: *mut *const *const c_void,
) -> i32 {
    if out_count.is_null() || out_changes.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = 0;
    *out_changes = ptr::null();
    let mut st = lock_or_recover(mp_state());
    let drained = std::mem::take(&mut st.mm_state_changes);
    if drained.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let (count, base, batch) = build_active_batch(drained, Vec::new());
    let key = batch.ptrs.as_ptr() as usize;
    st.active_mm_batches.insert(key, batch);
    *out_count = count;
    *out_changes = base;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerFinishProcessingMatchmakingStateChanges(
    _handle: *mut c_void,
    _count: u32,
    changes: *const *const c_void,
) -> i32 {
    if !changes.is_null() {
        lock_or_recover(mp_state())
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
    *out_lobby = insert_lobby(16, 0, true);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMultiplayerCreateAndClaimServerLobby(
    handle: *mut c_void,
    _server: *const c_void,
    _create_cfg: *const c_void,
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
    lock_or_recover(mp_state()).lobby_state_changes.push(2);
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
    *out_ticket = insert_ticket(async_ctx);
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
    let (Some(obj), false) = (get_lobby(lobby), out_id.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_id = lock_or_recover(&obj).id.as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetConnectionString(
    lobby: *mut c_void,
    out_str: *mut *const c_char,
) -> i32 {
    let (Some(obj), false) = (get_lobby(lobby), out_str.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_str = lock_or_recover(&obj).conn_str.as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetMaxMemberCount(
    lobby: *mut c_void,
    out_count: *mut u32,
) -> i32 {
    let (Some(obj), false) = (get_lobby(lobby), out_count.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_count = lock_or_recover(&obj).max_members;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetAccessPolicy(
    lobby: *mut c_void,
    out_policy: *mut u32,
) -> i32 {
    let (Some(obj), false) = (get_lobby(lobby), out_policy.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_policy = lock_or_recover(&obj).access_policy;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetOwner(
    lobby: *mut c_void,
    out_owner: *mut *const c_char,
) -> i32 {
    let (Some(obj), false) = (get_lobby(lobby), out_owner.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_owner = lock_or_recover(&obj).owner.as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetMembers(
    lobby: *mut c_void,
    out_count: *mut u32,
    out_members: *mut *const c_void,
) -> i32 {
    let (Some(obj), false) = (get_lobby(lobby), out_count.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut g = lock_or_recover(&obj);
    let members = g.members.clone();
    let ptrs: Vec<*const c_char> = members.iter().map(|m| g.intern(m)).collect();
    g.member_ptrs = ptrs;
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
    let (Some(obj), false) = (get_lobby(lobby), out_lock.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_lock = lock_or_recover(&obj).membership_lock;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetLobbyProperty(
    lobby: *mut c_void,
    key: *const c_char,
    out_val: *mut *const c_char,
) -> i32 {
    let (Some(obj), false) = (get_lobby(lobby), out_val.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let g = lock_or_recover(&obj);
    *out_val = g
        .lobby_props
        .get(&cstr_to_string(key))
        .copied()
        .unwrap_or(ptr::null());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetLobbyPropertyKeys(
    lobby: *mut c_void,
    out_count: *mut u32,
    out_keys: *mut *const *const c_char,
) -> i32 {
    let (Some(obj), false) = (get_lobby(lobby), out_count.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut g = lock_or_recover(&obj);
    let mut keys: Vec<String> = g.lobby_props.keys().cloned().collect();
    keys.sort();
    g.lobby_key_ptrs = keys.iter().map(|k| g.intern(k)).collect();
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
    let (Some(obj), false) = (get_lobby(lobby), out_val.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let g = lock_or_recover(&obj);
    *out_val = g
        .member_props
        .get(&cstr_to_string(key))
        .copied()
        .unwrap_or(ptr::null());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetMemberPropertyKeys(
    lobby: *mut c_void,
    _member: *const c_void,
    out_count: *mut u32,
    out_keys: *mut *const *const c_char,
) -> i32 {
    let (Some(obj), false) = (get_lobby(lobby), out_count.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut g = lock_or_recover(&obj);
    let mut keys: Vec<String> = g.member_props.keys().cloned().collect();
    keys.sort();
    g.member_key_ptrs = keys.iter().map(|k| g.intern(k)).collect();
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
    let (Some(obj), false) = (get_lobby(lobby), out_val.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let g = lock_or_recover(&obj);
    *out_val = g
        .search_props
        .get(&cstr_to_string(key))
        .copied()
        .unwrap_or(ptr::null());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyGetSearchPropertyKeys(
    lobby: *mut c_void,
    out_count: *mut u32,
    out_keys: *mut *const *const c_char,
) -> i32 {
    let (Some(obj), false) = (get_lobby(lobby), out_count.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut g = lock_or_recover(&obj);
    let mut keys: Vec<String> = g.search_props.keys().cloned().collect();
    keys.sort();
    g.search_key_ptrs = keys.iter().map(|k| g.intern(k)).collect();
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
    let Some(obj) = get_lobby(lobby) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if !key.is_null() {
        let k = cstr_to_string(key);
        let v = cstr_to_string(val);
        let mut g = lock_or_recover(&obj);
        let vptr = g.intern(&v);
        g.lobby_props.insert(k, vptr);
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
    let Some(obj) = get_lobby(lobby) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let name = cstr_to_string(member);
    let mut g = lock_or_recover(&obj);
    let _ = g.intern(&name);
    g.members.push(name);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyForceRemoveMember(
    lobby: *mut c_void,
    member: *const c_char,
    _prevent_rejoin: u8,
    _async_ctx: *mut c_void,
) -> i32 {
    let Some(obj) = get_lobby(lobby) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let name = cstr_to_string(member);
    lock_or_recover(&obj).members.retain(|m| m != &name);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLobbyLeave(
    lobby: *mut c_void,
    _local_user: *const c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    if lobby.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let lobby_id = lobby as usize;
    let mut st = lock_or_recover(mp_state());
    let Some(obj) = st.lobbies.get(&lobby_id).cloned() else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let first_leave = {
        let mut g = lock_or_recover(&obj);
        if g.leaving {
            false
        } else {
            g.leaving = true;
            true
        }
    };
    if first_leave {
        if st.leaving_lobbies.len() >= MAX_RETIRED_LOBBIES {
            let old = st.leaving_lobbies.remove(0);
            st.lobbies.remove(&old);
        }
        st.leaving_lobbies.push(lobby_id);
        st.lobby_state_changes.push(3);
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
    *out_lobby = insert_lobby(16, 0, false);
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
    let (Some(obj), false) = (get_ticket(ticket), out_id.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_id = lock_or_recover(&obj).id.as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketGetStatus(
    ticket: *mut c_void,
    out_status: *mut u32,
) -> i32 {
    let (Some(obj), false) = (get_ticket(ticket), out_status.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_status = lock_or_recover(&obj).status;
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
    let Some(obj) = get_ticket(ticket) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    lock_or_recover(&obj).status = 4; // Canceled
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketSetCustomContext(
    ticket: *mut c_void,
    ctx: *mut c_void,
) -> i32 {
    let Some(obj) = get_ticket(ticket) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    lock_or_recover(&obj).context = ctx as usize;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketGetCustomContext(
    ticket: *mut c_void,
    out_ctx: *mut *mut c_void,
) -> i32 {
    let (Some(obj), false) = (get_ticket(ticket), out_ctx.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_ctx = lock_or_recover(&obj).context as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMatchmakingTicketCloseHandle(ticket: *mut c_void) {
    if !ticket.is_null() {
        lock_or_recover(mp_state())
            .tickets
            .remove(&(ticket as usize));
    }
}
