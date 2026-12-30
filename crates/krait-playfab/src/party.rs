// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{cstr_to_string, make_c_string};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::sync::{Mutex, OnceLock};

struct PartyLocalUserObj {
    entity_id: CString,
}

struct PartyEndpointObj {
    uid: u16,
    local_user: usize,
    sent_count: u64,
}

struct PartyNetworkObj {
    descriptor: CString,
    endpoints: Vec<usize>,
}

struct PartyChatControlObj {
    volume: f32,
    permissions: u32,
    text_options: u32,
    muted: bool,
}

struct PartyXblChatUserObj {
    xuid: u64,
    is_local: bool,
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

struct ActivePartyBatch {
    _ptrs: Box<[*const c_void]>,
    changes: Box<[PartyEndpointMessageReceivedStateChange]>,
    _backing: Vec<QueuedPartyMessage>,
}

unsafe impl Send for QueuedPartyMessage {}
unsafe impl Send for ActivePartyBatch {}

struct PartyGlobalState {
    initialized: bool,
    xbl_initialized: bool,
    options: HashMap<u32, u64>,
    local_users: Vec<usize>,
    local_user_ptrs: Vec<*mut c_void>,
    networks: Vec<usize>,
    network_ptrs: Vec<*mut c_void>,
    chat_controls: Vec<usize>,
    chat_control_ptrs: Vec<*mut c_void>,
    xbl_chat_users: Vec<usize>,
    xbl_chat_user_ptrs: Vec<*mut c_void>,
    next_endpoint_uid: u16,
    pending_messages: Vec<QueuedPartyMessage>,
    active_batches: HashMap<usize, ActivePartyBatch>,
}

unsafe impl Send for PartyGlobalState {}

fn party_state() -> &'static Mutex<PartyGlobalState> {
    static ST: OnceLock<Mutex<PartyGlobalState>> = OnceLock::new();
    ST.get_or_init(|| {
        Mutex::new(PartyGlobalState {
            initialized: false,
            xbl_initialized: false,
            options: HashMap::new(),
            local_users: Vec::new(),
            local_user_ptrs: Vec::new(),
            networks: Vec::new(),
            network_ptrs: Vec::new(),
            chat_controls: Vec::new(),
            chat_control_ptrs: Vec::new(),
            xbl_chat_users: Vec::new(),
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
    party_state().lock().unwrap().initialized = true;
    *out_handle = 0x5041_5254_usize as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyCleanup(_handle: *mut c_void) -> i32 {
    let mut st = party_state().lock().unwrap();
    st.initialized = false;
    for u in st.local_users.drain(..) {
        drop(Box::from_raw(u as *mut PartyLocalUserObj));
    }
    st.local_user_ptrs.clear();
    for n in st.networks.drain(..) {
        let mut net = Box::from_raw(n as *mut PartyNetworkObj);
        for ep in net.endpoints.drain(..) {
            drop(Box::from_raw(ep as *mut PartyEndpointObj));
        }
    }
    st.network_ptrs.clear();
    for c in st.chat_controls.drain(..) {
        drop(Box::from_raw(c as *mut PartyChatControlObj));
    }
    st.chat_control_ptrs.clear();
    for x in st.xbl_chat_users.drain(..) {
        drop(Box::from_raw(x as *mut PartyXblChatUserObj));
    }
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
    party_state().lock().unwrap().options.insert(option, val);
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
    *out_val = party_state()
        .lock()
        .unwrap()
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
    if !out_count.is_null() {
        *out_count = 0;
    }
    if !out_changes.is_null() {
        *out_changes = ptr::null();
    }
    let mut st = party_state().lock().unwrap();
    if st.pending_messages.is_empty() {
        return KRAIT_STATUS_SUCCESS;
    }
    let mut backing = std::mem::take(&mut st.pending_messages);
    let changes: Box<[PartyEndpointMessageReceivedStateChange]> = backing
        .iter_mut()
        .map(|msg| PartyEndpointMessageReceivedStateChange {
            state_change_type: PARTY_STATE_CHANGE_TYPE_ENDPOINT_MESSAGE_RECEIVED,
            sender_endpoint: msg.sender as *mut c_void,
            receiver_endpoint_count: msg.receivers.len() as u32,
            receiver_endpoints: if msg.receivers.is_empty() {
                ptr::null()
            } else {
                msg.receivers.as_ptr()
            },
            options: msg.options,
            message_size: msg.payload.len() as u32,
            message_buffer: if msg.payload.is_empty() {
                ptr::null()
            } else {
                msg.payload.as_ptr().cast()
            },
        })
        .collect::<Vec<_>>()
        .into_boxed_slice();
    let ptrs: Box<[*const c_void]> = changes
        .iter()
        .map(|sc| (sc as *const PartyEndpointMessageReceivedStateChange).cast::<c_void>())
        .collect::<Vec<_>>()
        .into_boxed_slice();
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
    if !out_count.is_null() {
        *out_count = count;
    }
    if !out_changes.is_null() {
        *out_changes = array_ptr;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyFinishProcessingStateChanges(
    _handle: *mut c_void,
    _count: u32,
    changes: *const *const c_void,
) -> i32 {
    if !changes.is_null() {
        let mut st = party_state().lock().unwrap();
        let batch = st.active_batches.remove(&(changes as usize));
        if let Some(b) = batch {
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
    let ptr = Box::into_raw(Box::new(PartyLocalUserObj {
        entity_id: make_c_string(&cstr_to_string(entity_id)),
    }))
    .cast();
    party_state().lock().unwrap().local_users.push(ptr as usize);
    *out_user = ptr;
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
    if !user.is_null() {
        party_state()
            .lock()
            .unwrap()
            .local_users
            .retain(|&u| u != user as usize);
        drop(Box::from_raw(user.cast::<PartyLocalUserObj>()));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyGetLocalUsers(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_users: *mut *const *mut c_void,
) -> i32 {
    let mut st = party_state().lock().unwrap();
    st.local_user_ptrs = st.local_users.iter().map(|&p| p as *mut c_void).collect();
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
    let desc = make_c_string("krait://party/net-0001");
    let dptr = desc.as_ptr();
    let net = Box::into_raw(Box::new(PartyNetworkObj {
        descriptor: desc,
        endpoints: Vec::new(),
    }))
    .cast();
    party_state().lock().unwrap().networks.push(net as usize);
    if !out_descriptor.is_null() {
        *out_descriptor = dptr;
    }
    *out_network = net;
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
    let mut st = party_state().lock().unwrap();
    st.network_ptrs = st.networks.iter().map(|&p| p as *mut c_void).collect();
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
    if !network.is_null() {
        party_state()
            .lock()
            .unwrap()
            .networks
            .retain(|&n| n != network as usize);
        let mut net = Box::from_raw(network.cast::<PartyNetworkObj>());
        for ep in net.endpoints.drain(..) {
            drop(Box::from_raw(ep as *mut PartyEndpointObj));
        }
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
    *out_desc = (&*network.cast::<PartyNetworkObj>()).descriptor.as_ptr();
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
    let uid = {
        let mut st = party_state().lock().unwrap();
        let u = st.next_endpoint_uid;
        st.next_endpoint_uid = st.next_endpoint_uid.wrapping_add(1).max(1);
        u
    };
    let ep = Box::into_raw(Box::new(PartyEndpointObj {
        uid,
        local_user: local_user as usize,
        sent_count: 0,
    }))
    .cast();
    (&mut *network.cast::<PartyNetworkObj>())
        .endpoints
        .push(ep as usize);
    *out_endpoint = ep;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyNetworkDestroyEndpoint(
    network: *mut c_void,
    endpoint: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    if !network.is_null() && !endpoint.is_null() {
        (&mut *network.cast::<PartyNetworkObj>())
            .endpoints
            .retain(|&e| e != endpoint as usize);
        drop(Box::from_raw(endpoint.cast::<PartyEndpointObj>()));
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
    *out_uid = (&*endpoint.cast::<PartyEndpointObj>()).uid;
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
    *out_user = (&*endpoint.cast::<PartyEndpointObj>()).local_user as *mut c_void;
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
    let u = (&*endpoint.cast::<PartyEndpointObj>()).local_user as *mut PartyLocalUserObj;
    *out_id = if u.is_null() {
        ptr::null()
    } else {
        (&*u).entity_id.as_ptr()
    };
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
    (&mut *endpoint.cast::<PartyEndpointObj>()).sent_count += 1;
    if buffer_count > 0 && !buffers.is_null() {
        let bufs =
            std::slice::from_raw_parts(buffers.cast::<PartyDataBuffer>(), buffer_count as usize);
        let mut payload = Vec::new();
        for b in bufs {
            if !b.buffer.is_null() && b.buffer_byte_count > 0 {
                payload.extend_from_slice(std::slice::from_raw_parts(
                    b.buffer.cast::<u8>(),
                    b.buffer_byte_count as usize,
                ));
            }
        }
        let receivers = if target_count > 0 && !targets.is_null() {
            std::slice::from_raw_parts(targets, target_count as usize).to_vec()
        } else {
            let st = party_state().lock().unwrap();
            let mut all = Vec::new();
            for &net_addr in &st.networks {
                let net = &*(net_addr as *const PartyNetworkObj);
                for &ep_addr in &net.endpoints {
                    all.push(ep_addr as *mut c_void);
                }
            }
            all
        };
        party_state()
            .lock()
            .unwrap()
            .pending_messages
            .push(QueuedPartyMessage {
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
    let cc = Box::into_raw(Box::new(PartyChatControlObj {
        volume: 1.0,
        permissions: 0xFF,
        text_options: 0,
        muted: false,
    }))
    .cast();
    party_state()
        .lock()
        .unwrap()
        .chat_controls
        .push(cc as usize);
    *out_control = cc;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyDeviceDestroyChatControl(
    _device: *mut c_void,
    control: *mut c_void,
    _async_ctx: *mut c_void,
) -> i32 {
    if !control.is_null() {
        party_state()
            .lock()
            .unwrap()
            .chat_controls
            .retain(|&c| c != control as usize);
        drop(Box::from_raw(control.cast::<PartyChatControlObj>()));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyGetChatControls(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_controls: *mut *const *mut c_void,
) -> i32 {
    let mut st = party_state().lock().unwrap();
    st.chat_control_ptrs = st.chat_controls.iter().map(|&p| p as *mut c_void).collect();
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
    (&mut *control.cast::<PartyChatControlObj>()).volume = volume.clamp(0.0, 1.0);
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
    (&mut *control.cast::<PartyChatControlObj>()).permissions = permissions;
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
    (&mut *control.cast::<PartyChatControlObj>()).text_options = options;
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
    (&mut *control.cast::<PartyChatControlObj>()).muted = muted != 0;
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
    party_state().lock().unwrap().xbl_initialized = true;
    *out_handle = 0x5058_424C_usize as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblCleanup(_handle: *mut c_void) -> i32 {
    let mut st = party_state().lock().unwrap();
    st.xbl_initialized = false;
    st.xbl_chat_users.clear();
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
    let u = Box::into_raw(Box::new(PartyXblChatUserObj {
        xuid,
        is_local: true,
    }))
    .cast();
    party_state()
        .lock()
        .unwrap()
        .xbl_chat_users
        .push(u as usize);
    *out_user = u;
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
    let u = Box::into_raw(Box::new(PartyXblChatUserObj {
        xuid,
        is_local: false,
    }))
    .cast();
    party_state()
        .lock()
        .unwrap()
        .xbl_chat_users
        .push(u as usize);
    *out_user = u;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblDestroyChatUser(
    _handle: *mut c_void,
    user: *mut c_void,
) -> i32 {
    if !user.is_null() {
        let u = &*user.cast::<PartyXblChatUserObj>();
        let _ = (u.xuid, u.is_local);
        party_state()
            .lock()
            .unwrap()
            .xbl_chat_users
            .retain(|&x| x != user as usize);
        drop(Box::from_raw(user.cast::<PartyXblChatUserObj>()));
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PartyXblGetChatUsers(
    _handle: *mut c_void,
    out_count: *mut u32,
    out_users: *mut *const *mut c_void,
) -> i32 {
    let mut st = party_state().lock().unwrap();
    st.xbl_chat_user_ptrs = st
        .xbl_chat_users
        .iter()
        .map(|&p| p as *mut c_void)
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
