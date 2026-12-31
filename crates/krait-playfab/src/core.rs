// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{alloc_token, complete_ok, copy_cstr, cstr_to_string, lock_or_recover};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use krait_xgameruntime::{KraitAsyncBlock, KraitUserHandle};
use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub type PFMemAllocFunction =
    unsafe extern "win64" fn(size: usize, memory_type: u32) -> *mut c_void;
pub type PFMemFreeFunction = unsafe extern "win64" fn(pointer: *mut c_void, memory_type: u32);

struct ServiceConfigInner {
    endpoint: String,
    title_id: String,
}

struct ServiceConfigObj {
    inner: Arc<ServiceConfigInner>,
}

struct EntityInner {
    entity_key: String,
    endpoint: String,
    token: String,
}

struct EntityObj {
    inner: Arc<EntityInner>,
}

struct LocalUserObj {
    inner: Arc<Mutex<(usize, Arc<EntityInner>)>>,
}

struct TelemetryPipelineObj {
    events_emitted: AtomicU32,
}

#[derive(Default)]
struct CoreGlobal {
    initialized: bool,
    mem_alloc: Option<PFMemAllocFunction>,
    mem_free: Option<PFMemFreeFunction>,
    trace_file: String,
}

fn core_state() -> &'static Mutex<CoreGlobal> {
    static ST: OnceLock<Mutex<CoreGlobal>> = OnceLock::new();
    ST.get_or_init(|| Mutex::new(CoreGlobal::default()))
}

static TRACE_LEVEL: AtomicU32 = AtomicU32::new(1);
static USING_CUSTOM_MEM: AtomicBool = AtomicBool::new(false);

fn new_entity_obj(endpoint: &str, key: &str) -> *mut c_void {
    Box::into_raw(Box::new(EntityObj {
        inner: Arc::new(EntityInner {
            entity_key: key.to_owned(),
            endpoint: endpoint.to_owned(),
            token: "offline-pf-entity-token".to_owned(),
        }),
    }))
    .cast()
}

#[no_mangle]
pub unsafe extern "win64" fn PFInitialize(_queue: *mut c_void) -> i32 {
    lock_or_recover(core_state()).initialized = true;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFUninitializeAsync(async_blk: *mut KraitAsyncBlock) -> i32 {
    lock_or_recover(core_state()).initialized = false;
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFUninitializeResult(async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn PFMemSetFunctions(
    alloc_fn: Option<PFMemAllocFunction>,
    free_fn: Option<PFMemFreeFunction>,
) -> i32 {
    let mut st = lock_or_recover(core_state());
    st.mem_alloc = alloc_fn;
    st.mem_free = free_fn;
    USING_CUSTOM_MEM.store(alloc_fn.is_some() || free_fn.is_some(), Ordering::Relaxed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMemGetFunctions(
    out_alloc: *mut Option<PFMemAllocFunction>,
    out_free: *mut Option<PFMemFreeFunction>,
) -> i32 {
    if out_alloc.is_null() || out_free.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let st = lock_or_recover(core_state());
    *out_alloc = st.mem_alloc;
    *out_free = st.mem_free;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFMemIsUsingCustomMemoryFunctions() -> u8 {
    u8::from(USING_CUSTOM_MEM.load(Ordering::Relaxed))
}

#[no_mangle]
pub unsafe extern "win64" fn PFServiceConfigCreateHandle(
    api_endpoint: *const c_char,
    title_id: *const c_char,
    out_handle: *mut *mut c_void,
) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let ep = cstr_to_string(api_endpoint);
    let tid = cstr_to_string(title_id);
    *out_handle = Box::into_raw(Box::new(ServiceConfigObj {
        inner: Arc::new(ServiceConfigInner {
            endpoint: if ep.is_empty() {
                "https://local.playfabapi.example.org".to_owned()
            } else {
                ep
            },
            title_id: if tid.is_empty() {
                "KRAIT".to_owned()
            } else {
                tid
            },
        }),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFServiceConfigDuplicateHandle(
    handle: *mut c_void,
    out_dup: *mut *mut c_void,
) -> i32 {
    if handle.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src = &*handle.cast::<ServiceConfigObj>();
    *out_dup = Box::into_raw(Box::new(ServiceConfigObj {
        inner: Arc::clone(&src.inner),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFServiceConfigCloseHandle(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<ServiceConfigObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn PFServiceConfigGetAPIEndpointSize(
    handle: *mut c_void,
    out_size: *mut usize,
) -> i32 {
    if handle.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = (&*handle.cast::<ServiceConfigObj>()).inner.endpoint.len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFServiceConfigGetAPIEndpoint(
    handle: *mut c_void,
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    if handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let ep = &(&*handle.cast::<ServiceConfigObj>()).inner.endpoint;
    if !out_used.is_null() {
        *out_used = ep.len() + 1;
    }
    copy_cstr(buf, size, ep)
}

#[no_mangle]
pub unsafe extern "win64" fn PFServiceConfigGetTitleIdSize(
    handle: *mut c_void,
    out_size: *mut usize,
) -> i32 {
    if handle.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = (&*handle.cast::<ServiceConfigObj>()).inner.title_id.len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFServiceConfigGetTitleId(
    handle: *mut c_void,
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    if handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tid = &(&*handle.cast::<ServiceConfigObj>()).inner.title_id;
    if !out_used.is_null() {
        *out_used = tid.len() + 1;
    }
    copy_cstr(buf, size, tid)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithXUserAsync(
    cfg: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let ep = if cfg.is_null() {
        "https://local.playfabapi.example.org".to_owned()
    } else {
        (&*cfg.cast::<ServiceConfigObj>()).inner.endpoint.clone()
    };
    (*async_blk).result_ptr = new_entity_obj(&ep, "title_player_account:local");
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithXUserResult(
    async_blk: *mut KraitAsyncBlock,
    out_entity: *mut *mut c_void,
) -> i32 {
    if async_blk.is_null() || out_entity.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_entity = if (*async_blk).result_ptr.is_null() {
        new_entity_obj(
            "https://local.playfabapi.example.org",
            "title_player_account:local",
        )
    } else {
        let p = (*async_blk).result_ptr;
        (*async_blk).result_ptr = ptr::null_mut();
        p
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithCustomIDAsync(
    cfg: *mut c_void,
    request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    PFAuthenticationLoginWithXUserAsync(cfg, request, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithCustomIDResult(
    async_blk: *mut KraitAsyncBlock,
    out_entity: *mut *mut c_void,
) -> i32 {
    PFAuthenticationLoginWithXUserResult(async_blk, out_entity)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationReLoginWithXUserAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationReLoginWithXUserResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationValidateEntityTokenAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationValidateEntityTokenResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn PFLocalUserCreateHandleWithXboxUser(
    cfg: *mut c_void,
    user: KraitUserHandle,
    _custom_ctx: *mut c_void,
    out_local_user: *mut *mut c_void,
) -> i32 {
    if out_local_user.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let ep = if cfg.is_null() {
        "https://local.playfabapi.example.org".to_owned()
    } else {
        (&*cfg.cast::<ServiceConfigObj>()).inner.endpoint.clone()
    };
    let ent = Arc::new(EntityInner {
        entity_key: "title_player_account:local".to_owned(),
        endpoint: ep,
        token: "offline-pf-entity-token".to_owned(),
    });
    *out_local_user = Box::into_raw(Box::new(LocalUserObj {
        inner: Arc::new(Mutex::new((user as usize, ent))),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLocalUserDuplicateHandle(
    handle: *mut c_void,
    out_dup: *mut *mut c_void,
) -> i32 {
    if handle.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src = &*handle.cast::<LocalUserObj>();
    *out_dup = Box::into_raw(Box::new(LocalUserObj {
        inner: Arc::clone(&src.inner),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFLocalUserCloseHandle(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<LocalUserObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn PFLocalUserTryLoginAsync(
    _local_user: *mut c_void,
    _create_account: u8,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFLocalUserTryLoginResult(
    async_blk: *mut KraitAsyncBlock,
    out_entity: *mut *mut c_void,
) -> i32 {
    PFAuthenticationLoginWithXUserResult(async_blk, out_entity)
}

#[no_mangle]
pub unsafe extern "win64" fn PFLocalUserGetEntityHandle(
    local_user: *mut c_void,
    out_entity: *mut *mut c_void,
) -> i32 {
    if local_user.is_null() || out_entity.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let u = &*local_user.cast::<LocalUserObj>();
    let ent = Arc::clone(&lock_or_recover(&u.inner).1);
    *out_entity = Box::into_raw(Box::new(EntityObj { inner: ent })).cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityDuplicateHandle(
    handle: *mut c_void,
    out_dup: *mut *mut c_void,
) -> i32 {
    if handle.is_null() || out_dup.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let src = &*handle.cast::<EntityObj>();
    *out_dup = Box::into_raw(Box::new(EntityObj {
        inner: Arc::clone(&src.inner),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityCloseHandle(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<EntityObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityGetEntityTokenAsync(
    _entity: *mut c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    complete_ok(async_blk, "offline-pf-entity-token".len() + 1)
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityGetEntityTokenResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = "offline-pf-entity-token".len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityGetEntityTokenResult(
    _async_blk: *mut KraitAsyncBlock,
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    let tok = "offline-pf-entity-token";
    if !out_used.is_null() {
        *out_used = tok.len() + 1;
    }
    copy_cstr(buf, size, tok)
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityGetEntityKeySize(
    entity: *mut c_void,
    out_size: *mut usize,
) -> i32 {
    if entity.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = (&*entity.cast::<EntityObj>()).inner.entity_key.len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityGetEntityKey(
    entity: *mut c_void,
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    if entity.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let e = &(&*entity.cast::<EntityObj>()).inner;
    let _ = &e.token;
    if !out_used.is_null() {
        *out_used = e.entity_key.len() + 1;
    }
    copy_cstr(buf, size, &e.entity_key)
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityGetAPIEndpointSize(
    entity: *mut c_void,
    out_size: *mut usize,
) -> i32 {
    if entity.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = (&*entity.cast::<EntityObj>()).inner.endpoint.len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityGetAPIEndpoint(
    entity: *mut c_void,
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    if entity.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let ep = &(&*entity.cast::<EntityObj>()).inner.endpoint;
    if !out_used.is_null() {
        *out_used = ep.len() + 1;
    }
    copy_cstr(buf, size, ep)
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityRegisterTokenExpiredEventHandler(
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
pub unsafe extern "win64" fn PFEntityUnregisterTokenExpiredEventHandler(token: u64) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityRegisterTokenRefreshedEventHandler(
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
pub unsafe extern "win64" fn PFEntityUnregisterTokenRefreshedEventHandler(token: u64) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFEventPipelineCreateTelemetryPipelineHandleWithEntity(
    _entity: *mut c_void,
    _queue: *mut c_void,
    out_handle: *mut *mut c_void,
) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_handle = Box::into_raw(Box::new(TelemetryPipelineObj {
        events_emitted: AtomicU32::new(0),
    }))
    .cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFEventPipelineCloseHandle(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<TelemetryPipelineObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn PFEventPipelineEmitEvent(
    handle: *mut c_void,
    _namespace: *const c_char,
    _name: *const c_char,
    _payload_json: *const c_char,
) -> i32 {
    if handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (&*handle.cast::<TelemetryPipelineObj>())
        .events_emitted
        .fetch_add(1, Ordering::Relaxed);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFTraceEnableTraceToFile(path: *const c_char) -> i32 {
    lock_or_recover(core_state()).trace_file = cstr_to_string(path);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFTraceGetTraceLevel() -> u32 {
    TRACE_LEVEL.load(Ordering::Relaxed)
}

#[no_mangle]
pub unsafe extern "win64" fn PFTraceSetTraceLevel(level: u32) {
    TRACE_LEVEL.store(level, Ordering::Relaxed);
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithXboxAsync(
    cfg: *mut c_void,
    request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    PFAuthenticationLoginWithXUserAsync(cfg, request, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithXboxGetResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if async_blk.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = 64;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithXboxGetResult(
    async_blk: *mut KraitAsyncBlock,
    out_entity: *mut *mut c_void,
) -> i32 {
    PFAuthenticationLoginWithXUserResult(async_blk, out_entity)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithSteamAsync(
    cfg: *mut c_void,
    request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    PFAuthenticationLoginWithXUserAsync(cfg, request, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithSteamGetResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    PFAuthenticationLoginWithXboxGetResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithSteamGetResult(
    async_blk: *mut KraitAsyncBlock,
    out_entity: *mut *mut c_void,
) -> i32 {
    PFAuthenticationLoginWithXUserResult(async_blk, out_entity)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithOpenIdConnectAsync(
    cfg: *mut c_void,
    request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    PFAuthenticationLoginWithXUserAsync(cfg, request, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithOpenIdConnectGetResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    PFAuthenticationLoginWithXboxGetResultSize(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFAuthenticationLoginWithOpenIdConnectGetResult(
    async_blk: *mut KraitAsyncBlock,
    out_entity: *mut *mut c_void,
) -> i32 {
    PFAuthenticationLoginWithXUserResult(async_blk, out_entity)
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityGetSecretKeySize(
    entity: *mut c_void,
    out_size: *mut usize,
) -> i32 {
    if entity.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityGetSecretKey(
    entity: *mut c_void,
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    if entity.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if !out_used.is_null() {
        *out_used = 1;
    }
    copy_cstr(buf, size, "")
}

#[no_mangle]
pub unsafe extern "win64" fn PFEntityIsTitlePlayer(
    entity: *mut c_void,
    out_is_title_player: *mut u8,
) -> i32 {
    if entity.is_null() || out_is_title_player.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let key = &(&*entity.cast::<EntityObj>()).inner.entity_key;
    *out_is_title_player = u8::from(key.starts_with("title_player_account"));
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFServiceConfigGetCustomData(
    handle: *mut c_void,
    out_data: *mut *mut c_void,
) -> i32 {
    if handle.is_null() || out_data.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_data = ptr::null_mut();
    KRAIT_STATUS_SUCCESS
}
