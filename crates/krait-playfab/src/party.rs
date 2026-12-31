// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{cstr_to_string, lock_or_recover, make_c_string, RawCString, RawSlice};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::sync::{Mutex, OnceLock};

struct PartyLocalUserObj {
    entity_id: RawCString,
}

struct PartyEndpointObj {
    uid: u16,
    network_id: usize,
    local_user_id: usize,
    sent_count: u64,
}

struct PartyNetworkObj {
    descriptor: RawCString,
    endpoints: Vec<usize>,
}

struct PartyChatControlObj {
    volume: f32,
    permissions: u32,
    text_options: u32,
    muted: bool,
}

struct PartyXblChatUserObj {
    _xuid: u64,
    _is_local: bool,
}

pub const PARTY_STATE_CHANGE_TYPE_ENDPOINT_MESSAGE_RECEIVED: u32 = 18;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PartyDataBuffer {
    pub buffer: *const c_void,
    pub buffer_byte_count: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PartyEndpointMessageReceivedStateChange {
    pub state_change_type: u32,
    pub sender_endpoint: *mut c_void,
    pub receiver_endpoint_count: u32,
    pub receiver_endpoints: *const *mut c_void,
    pub options: u32,
    pub message_size: u32,
    pub message_buffer: *const c_void,
}

struct QueuedPartyMessage {
    sender: usize,
    receivers: Vec<*mut c_void>,
    options: u32,
    payload: Vec<u8>,
}

struct ActivePartyBacking {
    _receivers: RawSlice<*mut c_void>,
    _payload: RawSlice<u8>,
}

unsafe impl Send for ActivePartyBacking {}

struct ActivePartyBatch {
    _ptrs: RawSlice<*const c_void>,
    changes: RawSlice<PartyEndpointMessageReceivedStateChange>,
    _backing: Vec<ActivePartyBacking>,
}

unsafe impl Send for QueuedPartyMessage {}
unsafe impl Send for ActivePartyBatch {}

struct PartyGlobalState {
    initialized: bool,
    xbl_initialized: bool,
    next_handle_id: usize,
    options: HashMap<u32, u64>,
    local_users: HashMap<usize, PartyLocalUserObj>,
    local_user_ptrs: Vec<*mut c_void>,
    networks: HashMap<usize, PartyNetworkObj>,
    network_ptrs: Vec<*mut c_void>,
    endpoints: HashMap<usize, PartyEndpointObj>,
    chat_controls: HashMap<usize, PartyChatControlObj>,
    chat_control_ptrs: Vec<*mut c_void>,
    xbl_chat_users: HashMap<usize, PartyXblChatUserObj>,
    xbl_chat_user_ptrs: Vec<*mut c_void>,
    next_endpoint_uid: u16,
    pending_messages: Vec<QueuedPartyMessage>,
    active_batches: HashMap<usize, ActivePartyBatch>,
}

unsafe impl Send for PartyGlobalState {}

impl PartyGlobalState {
    fn alloc_id(&mut self) -> usize {
        let id = self.next_handle_id;
        self.next_handle_id = self.next_handle_id.wrapping_add(1).max(0x5000_0001);
        id
    }
}

fn party_state() -> &'static Mutex<PartyGlobalState> {
    static ST: OnceLock<Mutex<PartyGlobalState>> = OnceLock::new();
    ST.get_or_init(|| {
        Mutex::new(PartyGlobalState {
            initialized: false,
            xbl_initialized: false,
            next_handle_id: 0x5000_0001,
            options: HashMap::new(),
            local_users: HashMap::new(),
            local_user_ptrs: Vec::new(),
            networks: HashMap::new(),
            network_ptrs: Vec::new(),
            endpoints: HashMap::new(),
            chat_controls: HashMap::new(),
            chat_control_ptrs: Vec::new(),
            xbl_chat_users: HashMap::new(),
            xbl_chat_user_ptrs: Vec::new(),
            next_endpoint_uid: 1,
            pending_messages: Vec::new(),
            active_batches: HashMap::new(),
        })
    })
}

#[no_mangle]
pub unsafe extern "win64" fn PartyInitialize(
    _title_id: *const c_char,
    out_handle: *mut *mut c_void,
) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    lock_or_recover(party_state()).initialized = true;
    *out_handle = 0x5041_5254_usize as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyCleanup(_handle: *mut c_void) -> i32 {
    let mut st = lock_or_recover(party_state());
    st.initialized = false;
    st.local_users.clear();
    st.local_user_ptrs.clear();
    st.networks.clear();
    st.network_ptrs.clear();
    st.endpoints.clear();
    st.chat_controls.clear();
    st.chat_control_ptrs.clear();
    st.xbl_chat_users.clear();
    st.xbl_chat_user_ptrs.clear();
    st.pending_messages.clear();
    st.active_batches.clear();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyGetErrorMessage(
    _handle: *mut c_void,
    error: i32,
    out_msg: *mut *const c_char,
) -> i32 {
    static OK: OnceLock<CString> = OnceLock::new();
    static ERR: OnceLock<CString> = OnceLock::new();
    if out_msg.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_msg = if error == 0 {
        OK.get_or_init(|| make_c_string("Success")).as_ptr()
    } else {
        ERR.get_or_init(|| make_c_string("Party error")).as_ptr()
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartySetMemoryCallbacks(
    _alloc_fn: *mut c_void,
    _free_fn: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartySetThreadAffinityMask(_ty: u32, _mask: u64) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartySetOption(_obj: *const c_void, option: u32, val: u64) -> i32 {
    lock_or_recover(party_state()).options.insert(option, val);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyGetOption(
    _obj: *const c_void,
    option: u32,
    out_val: *mut u64,
) -> i32 {
    if out_val.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_val = lock_or_recover(party_state())
        .options
        .get(&option)
        .copied()
        .unwrap_or(0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyStartProcessingStateChanges(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_changes: *mut *const *const c_void,
) -> i32 {
    if out_count.is_null() || out_changes.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = 0;
    *out_changes = ptr::null();
    let mut st = lock_or_recover(party_state());
    if st.pending_messages.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let items = std::mem::take(&mut st.pending_messages);
    let mut backing = Vec::with_capacity(items.len());
    let mut raw_changes = Vec::with_capacity(items.len());
    for msg in items {
        let receivers = RawSlice::from_vec(msg.receivers);
        let payload = RawSlice::from_vec(msg.payload);
        raw_changes.push(PartyEndpointMessageReceivedStateChange {
            state_change_type: PARTY_STATE_CHANGE_TYPE_ENDPOINT_MESSAGE_RECEIVED,
            sender_endpoint: msg.sender as *mut c_void,
            receiver_endpoint_count: receivers.len() as u32,
            receiver_endpoints: receivers.as_ptr(),
            options: msg.options,
            message_size: payload.len() as u32,
            message_buffer: payload.as_ptr().cast(),
        });
        backing.push(ActivePartyBacking {
            _receivers: receivers,
            _payload: payload,
        });
    }
    let changes = RawSlice::from_vec(raw_changes);
    let changes_base = changes.as_mut_ptr();
    let ptrs_vec: Vec<*const c_void> = (0..changes.len())
        .map(|i| changes_base.add(i).cast::<c_void>().cast_const())
        .collect();
    let ptrs = RawSlice::from_vec(ptrs_vec);
    let count = ptrs.len() as u32;
    let array_ptr = ptrs.as_ptr();
    st.active_batches.insert(
        array_ptr as usize,
        ActivePartyBatch {
            _ptrs: ptrs,
            changes,
            _backing: backing,
        },
    );
    *out_count = count;
    *out_changes = array_ptr;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyFinishProcessingStateChanges(
    _handle: *mut c_void,
    _count: u32,
    changes: *const *const c_void,
) -> i32 {
    if !changes.is_null() {
        let mut st = lock_or_recover(party_state());
        if let Some(b) = st.active_batches.remove(&(changes as usize)) {
            let _ = b.changes.len();
            drop(b);
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyCreateLocalUser(
    _handle: *mut c_void,
    entity_id: *const c_char,
    _entity_token: *const c_char,
    out_user: *mut *mut c_void,
) -> i32 {
    if out_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let eid = RawCString::from_str_lossy(&cstr_to_string(entity_id));
    let mut st = lock_or_recover(party_state());
    let id = st.alloc_id();
    st.local_users
        .insert(id, PartyLocalUserObj { entity_id: eid });
    *out_user = id as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyCreateLocalUserWithEntityType(
    handle: *mut c_void,
    entity_id: *const c_char,
    _entity_type: *const c_char,
    entity_token: *const c_char,
    out_user: *mut *mut c_void,
) -> i32 {
    PartyCreateLocalUser(handle, entity_id, entity_token, out_user)
}

#[no_mangle]
pub unsafe extern "win64" fn PartyDestroyLocalUser(_handle: *mut c_void, user: *mut c_void) -> i32 {
    if user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let removed = lock_or_recover(party_state())
        .local_users
        .remove(&(user as usize))
        .is_some();
    if removed {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn PartyGetLocalUsers(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_users: *mut *const *mut c_void,
) -> i32 {
    let mut st = lock_or_recover(party_state());
    st.local_user_ptrs = st.local_users.keys().map(|&id| id as *mut c_void).collect();
    if !out_count.is_null() {
        *out_count = st.local_user_ptrs.len() as u32;
    }
    if !out_users.is_null() {
        *out_users = if st.local_user_ptrs.is_empty() {
            ptr::null()
        } else {
            st.local_user_ptrs.as_ptr()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyGetLocalDevice(
    _handle: *mut c_void,
    out_device: *mut *mut c_void,
) -> i32 {
    if !out_device.is_null() {
        *out_device = 0x5044_4556_usize as *mut c_void;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyCreateNewNetwork(
    _handle: *mut c_void,
    _local_user: *mut c_void,
    _cfg: *const c_void,
    _inv_count: u32,
    _inv_cfg: *const c_void,
    _async_ctx: *mut c_void,
    out_descriptor: *mut *const c_char,
    out_network: *mut *mut c_void,
) -> i32 {
    if out_network.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let descriptor = RawCString::from_str_lossy("krait://party/net-0001");
    let dptr = descriptor.as_ptr();
    let mut st = lock_or_recover(party_state());
    let id = st.alloc_id();
    st.networks.insert(
        id,
        PartyNetworkObj {
            descriptor,
            endpoints: Vec::new(),
        },
    );
    if !out_descriptor.is_null() {
        *out_descriptor = dptr;
    }
    *out_network = id as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyConnectToNetwork(
    handle: *mut c_void,
    _descriptor: *const c_char,
    _async_ctx: *mut c_void,
    out_network: *mut *mut c_void,
) -> i32 {
    PartyCreateNewNetwork(
        handle,
        ptr::null_mut(),
        ptr::null(),
        0,
        ptr::null(),
        ptr::null_mut(),
        ptr::null_mut(),
        out_network,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn PartyGetNetworks(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_networks: *mut *const *mut c_void,
) -> i32 {
    let mut st = lock_or_recover(party_state());
    st.network_ptrs = st.networks.keys().map(|&id| id as *mut c_void).collect();
    if !out_count.is_null() {
        *out_count = st.network_ptrs.len() as u32;
    }
    if !out_networks.is_null() {
        *out_networks = if st.network_ptrs.is_empty() {
            ptr::null()
        } else {
            st.network_ptrs.as_ptr()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyNetworkLeaveNetwork(
    network: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    if network.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(party_state());
    let Some(net) = st.networks.remove(&(network as usize)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    for ep_id in net.endpoints {
        st.endpoints.remove(&ep_id);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyNetworkAuthenticateLocalUser(
    _network: *mut c_void,
    _local_user: *mut c_void,
    _invitation_id: *const c_char,
    _async_ctx: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyNetworkRemoveLocalUser(
    _network: *mut c_void,
    _local_user: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyNetworkGetNetworkDescriptor(
    network: *mut c_void,
    out_desc: *mut *const c_char,
) -> i32 {
    if network.is_null() || out_desc.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(party_state());
    let Some(net) = st.networks.get(&(network as usize)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_desc = net.descriptor.as_ptr();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartySerializeNetworkDescriptor(
    desc: *const c_char,
    out_buf: *mut c_char,
    buf_size: usize,
) -> i32 {
    crate::copy_cstr(out_buf, buf_size, &cstr_to_string(desc))
}

#[no_mangle]
pub unsafe extern "win64" fn PartyDeserializeNetworkDescriptor(
    serialized: *const c_char,
    out_buf: *mut c_char,
    buf_size: usize,
) -> i32 {
    crate::copy_cstr(out_buf, buf_size, &cstr_to_string(serialized))
}

#[no_mangle]
pub unsafe extern "win64" fn PartyNetworkCreateEndpoint(
    network: *mut c_void,
    local_user: *mut c_void,
    _prop_count: u32,
    _keys: *const *const c_char,
    _vals: *const *const c_void,
    _async_ctx: *mut c_void,
    out_endpoint: *mut *mut c_void,
) -> i32 {
    if network.is_null() || out_endpoint.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let net_id = network as usize;
    let mut st = lock_or_recover(party_state());
    if !st.networks.contains_key(&net_id) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let uid = st.next_endpoint_uid;
    st.next_endpoint_uid = st.next_endpoint_uid.wrapping_add(1).max(1);
    let ep_id = st.alloc_id();
    st.endpoints.insert(
        ep_id,
        PartyEndpointObj {
            uid,
            network_id: net_id,
            local_user_id: local_user as usize,
            sent_count: 0,
        },
    );
    if let Some(net) = st.networks.get_mut(&net_id) {
        net.endpoints.push(ep_id);
    }
    *out_endpoint = ep_id as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyNetworkDestroyEndpoint(
    network: *mut c_void,
    endpoint: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    if network.is_null() || endpoint.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let net_id = network as usize;
    let ep_id = endpoint as usize;
    let mut st = lock_or_recover(party_state());
    let Some(ep) = st.endpoints.get(&ep_id) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if ep.network_id != net_id {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    st.endpoints.remove(&ep_id);
    if let Some(net) = st.networks.get_mut(&net_id) {
        net.endpoints.retain(|&id| id != ep_id);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyEndpointGetUniqueIdentifier(
    endpoint: *mut c_void,
    out_uid: *mut u16,
) -> i32 {
    if endpoint.is_null() || out_uid.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(party_state());
    let Some(ep) = st.endpoints.get(&(endpoint as usize)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_uid = ep.uid;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyEndpointGetLocalUser(
    endpoint: *mut c_void,
    out_user: *mut *mut c_void,
) -> i32 {
    if endpoint.is_null() || out_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(party_state());
    let Some(ep) = st.endpoints.get(&(endpoint as usize)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_user = ep.local_user_id as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyEndpointGetEntityId(
    endpoint: *mut c_void,
    out_id: *mut *const c_char,
) -> i32 {
    if endpoint.is_null() || out_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(party_state());
    let Some(ep) = st.endpoints.get(&(endpoint as usize)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    *out_id = st
        .local_users
        .get(&ep.local_user_id)
        .map_or(ptr::null(), |u| u.entity_id.as_ptr());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyEndpointSendMessage(
    endpoint: *mut c_void,
    target_count: u32,
    targets: *const *mut c_void,
    options: u32,
    buffer_count: u32,
    buffers: *const c_void,
    _msg_ctx: *mut c_void,
) -> i32 {
    if endpoint.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let payload = if buffer_count > 0 && !buffers.is_null() {
        let bufs =
            std::slice::from_raw_parts(buffers.cast::<PartyDataBuffer>(), buffer_count as usize);
        let mut out = Vec::new();
        for b in bufs {
            if !b.buffer.is_null() && b.buffer_byte_count > 0 {
                out.extend_from_slice(std::slice::from_raw_parts(
                    b.buffer.cast::<u8>(),
                    b.buffer_byte_count as usize,
                ));
            }
        }
        Some(out)
    } else {
        None
    };
    let explicit_targets = if target_count > 0 && !targets.is_null() {
        Some(std::slice::from_raw_parts(targets, target_count as usize).to_vec())
    } else {
        None
    };
    let mut st = lock_or_recover(party_state());
    let Some(ep) = st.endpoints.get_mut(&(endpoint as usize)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    ep.sent_count = ep.sent_count.saturating_add(1);
    if let Some(payload) = payload {
        let receivers = explicit_targets.unwrap_or_else(|| {
            st.networks
                .values()
                .flat_map(|net| net.endpoints.iter().map(|&id| id as *mut c_void))
                .collect()
        });
        st.pending_messages.push(QueuedPartyMessage {
            sender: endpoint as usize,
            receivers,
            options,
            payload,
        });
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyEndpointCancelMessages(
    _endpoint: *mut c_void,
    _target_count: u32,
    _targets: *const *mut c_void,
    _options: u32,
    _out_canceled: *mut u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyEndpointFlushLocalData(_endpoint: *mut c_void) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyDeviceCreateChatControl(
    _device: *mut c_void,
    _local_user: *mut c_void,
    _language_code: *const c_char,
    _async_ctx: *mut c_void,
    out_control: *mut *mut c_void,
) -> i32 {
    if out_control.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(party_state());
    let id = st.alloc_id();
    st.chat_controls.insert(
        id,
        PartyChatControlObj {
            volume: 1.0,
            permissions: 0xFF,
            text_options: 0,
            muted: false,
        },
    );
    *out_control = id as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyDeviceDestroyChatControl(
    _device: *mut c_void,
    control: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    if control.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let removed = lock_or_recover(party_state())
        .chat_controls
        .remove(&(control as usize))
        .is_some();
    if removed {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn PartyGetChatControls(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_controls: *mut *const *mut c_void,
) -> i32 {
    let mut st = lock_or_recover(party_state());
    st.chat_control_ptrs = st
        .chat_controls
        .keys()
        .map(|&id| id as *mut c_void)
        .collect();
    if !out_count.is_null() {
        *out_count = st.chat_control_ptrs.len() as u32;
    }
    if !out_controls.is_null() {
        *out_controls = if st.chat_control_ptrs.is_empty() {
            ptr::null()
        } else {
            st.chat_control_ptrs.as_ptr()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyLocalChatControlSetAudioRenderVolume(
    control: *mut c_void,
    _target: *mut c_void,
    volume: f32,
) -> i32 {
    if control.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(party_state());
    let Some(cc) = st.chat_controls.get_mut(&(control as usize)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    cc.volume = volume.clamp(0.0, 1.0);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyLocalChatControlSetPermissions(
    control: *mut c_void,
    _target: *mut c_void,
    permissions: u32,
) -> i32 {
    if control.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(party_state());
    let Some(cc) = st.chat_controls.get_mut(&(control as usize)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    cc.permissions = permissions;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyLocalChatControlSetTextChatOptions(
    control: *mut c_void,
    options: u32,
) -> i32 {
    if control.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(party_state());
    let Some(cc) = st.chat_controls.get_mut(&(control as usize)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    cc.text_options = options;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyLocalChatControlSetAudioInputMuted(
    control: *mut c_void,
    muted: u8,
) -> i32 {
    if control.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(party_state());
    let Some(cc) = st.chat_controls.get_mut(&(control as usize)) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    cc.muted = muted != 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyLocalChatControlSendText(
    _control: *mut c_void,
    _target_count: u32,
    _targets: *const *mut c_void,
    _chat_text: *const c_char,
    _data_size: u32,
    _data: *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyLocalChatControlSynthesizeTextToSpeech(
    _control: *mut c_void,
    _kind: u32,
    _text: *const c_char,
    _async_ctx: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyLocalChatControlGetChatIndicator(
    _control: *mut c_void,
    _target: *mut c_void,
    out_indicator: *mut u32,
) -> i32 {
    if !out_indicator.is_null() {
        *out_indicator = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyNetworkConnectChatControl(
    _network: *mut c_void,
    _control: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyNetworkDisconnectChatControl(
    _network: *mut c_void,
    _control: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

// ============================================================================
// PartyXboxLive (14)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn PartyXblInitialize(
    _handle: *mut c_void,
    _title_id: u64,
    out_handle: *mut *mut c_void,
) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    lock_or_recover(party_state()).xbl_initialized = true;
    *out_handle = 0x5058_424C_usize as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblCleanup(_handle: *mut c_void) -> i32 {
    let mut st = lock_or_recover(party_state());
    st.xbl_initialized = false;
    st.xbl_chat_users.clear();
    st.xbl_chat_user_ptrs.clear();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblGetErrorMessage(
    _handle: *mut c_void,
    error: i32,
    out_msg: *mut *const c_char,
) -> i32 {
    PartyGetErrorMessage(ptr::null_mut(), error, out_msg)
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblSetMemoryCallbacks(
    _alloc_fn: *mut c_void,
    _free_fn: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblSetThreadAffinityMask(_ty: u32, _mask: u64) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblStartProcessingStateChanges(
    _handle: *mut c_void,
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
pub unsafe extern "win64" fn PartyXblFinishProcessingStateChanges(
    _handle: *mut c_void,
    _count: u32,
    _changes: *const *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblCreateLocalChatUser(
    _handle: *mut c_void,
    xuid: u64,
    _async_ctx: *mut c_void,
    out_user: *mut *mut c_void,
) -> i32 {
    if out_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(party_state());
    let id = st.alloc_id();
    st.xbl_chat_users.insert(
        id,
        PartyXblChatUserObj {
            _xuid: xuid,
            _is_local: true,
        },
    );
    *out_user = id as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblCreateRemoteChatUser(
    _handle: *mut c_void,
    xuid: u64,
    out_user: *mut *mut c_void,
) -> i32 {
    if out_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut st = lock_or_recover(party_state());
    let id = st.alloc_id();
    st.xbl_chat_users.insert(
        id,
        PartyXblChatUserObj {
            _xuid: xuid,
            _is_local: false,
        },
    );
    *out_user = id as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblDestroyChatUser(
    _handle: *mut c_void,
    user: *mut c_void,
) -> i32 {
    if user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let removed = lock_or_recover(party_state())
        .xbl_chat_users
        .remove(&(user as usize))
        .is_some();
    if removed {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblGetChatUsers(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_users: *mut *const *mut c_void,
) -> i32 {
    let mut st = lock_or_recover(party_state());
    st.xbl_chat_user_ptrs = st
        .xbl_chat_users
        .keys()
        .map(|&id| id as *mut c_void)
        .collect();
    if !out_count.is_null() {
        *out_count = st.xbl_chat_user_ptrs.len() as u32;
    }
    if !out_users.is_null() {
        *out_users = if st.xbl_chat_user_ptrs.is_empty() {
            ptr::null()
        } else {
            st.xbl_chat_user_ptrs.as_ptr()
        };
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblLoginToPlayFab(
    _handle: *mut c_void,
    _local_chat_user: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblGetEntityIdsFromXboxLiveUserIds(
    _handle: *mut c_void,
    _count: u32,
    _xuids: *const u64,
    _local_chat_user: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblCompleteGetTokenAndSignatureRequest(
    _handle: *mut c_void,
    _correlation_id: u32,
    _succeeded: u8,
    _token: *const c_char,
    _signature: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}
