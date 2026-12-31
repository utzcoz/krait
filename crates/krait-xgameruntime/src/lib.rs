// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

pub mod gamesave;
pub mod media_streaming;
pub mod networking_ui;
pub mod package_system;
pub mod store;
pub mod task_async;
pub mod user;

pub use gamesave::*;
pub use media_streaming::*;
pub use networking_ui::*;
pub use package_system::*;
pub use store::*;
pub use task_async::*;
pub use user::*;

use krait_abi::{
    KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_NO_MEMORY,
    KRAIT_STATUS_SUCCESS,
};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_void, CStr};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub type KraitTaskQueueHandle = *mut c_void;
pub type KraitUserHandle = *mut c_void;
pub type KraitGameSaveProviderHandle = *mut c_void;
pub type KraitGameSaveContainerHandle = *mut c_void;
pub type KraitGameSaveUpdateHandle = *mut c_void;
pub type KraitStoreContextHandle = *mut c_void;

pub const KRAIT_TASK_QUEUE_DISPATCH_MANUAL: u32 = 0;
pub const KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL: u32 = 1;
pub const KRAIT_TASK_QUEUE_DISPATCH_SERIALIZED_THREADPOOL: u32 = 2;
pub const KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE: u32 = 3;

pub const KRAIT_TASK_QUEUE_PORT_WORK: u32 = 0;
pub const KRAIT_TASK_QUEUE_PORT_COMPLETION: u32 = 1;

pub const KRAIT_USER_STATE_SIGNED_IN: u32 = 0;
pub const KRAIT_USER_STATE_SIGNING_OUT: u32 = 1;
pub const KRAIT_USER_STATE_SIGNED_OUT: u32 = 2;

pub const KRAIT_CONNECTIVITY_UNKNOWN: u32 = 0;
pub const KRAIT_CONNECTIVITY_NONE: u32 = 1;
pub const KRAIT_CONNECTIVITY_LOCAL_ACCESS: u32 = 2;
pub const KRAIT_CONNECTIVITY_INTERNET_ACCESS: u32 = 3;

pub const KRAIT_NETWORK_INIT_UNINITIALIZED: u32 = 0;
pub const KRAIT_NETWORK_INIT_INITIALIZED: u32 = 1;

pub(crate) const DEFAULT_XUID: u64 = 0x0009_0000_4B52_4149;
pub(crate) const DEFAULT_SAVE_QUOTA: i64 = 256 * 1024 * 1024;
pub(crate) const IANA_ETHERNET: u32 = 6;

pub(crate) const MINI_PNG: [u8; 67] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

pub(crate) const MINI_WAV: [u8; 76] = [
    b'R', b'I', b'F', b'F', 0x44, 0x00, 0x00, 0x00, b'W', b'A', b'V', b'E', b'f', b'm', b't', b' ',
    0x10, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x80, 0x3E, 0x00, 0x00, 0x00, 0x7D, 0x00, 0x00,
    0x02, 0x00, 0x10, 0x00, b'd', b'a', b't', b'a', 0x20, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

pub type KraitTaskQueueCallback = extern "win64" fn(context: *mut c_void, canceled: u32);
pub type KraitAsyncCallback = extern "win64" fn(async_block: *mut KraitAsyncBlock);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KraitAsyncBlock {
    pub queue: KraitTaskQueueHandle,
    pub context: *mut c_void,
    pub callback: Option<KraitAsyncCallback>,
    pub status: i32,
    pub completed: u32,
    pub result_ptr: *mut c_void,
}

impl Default for KraitAsyncBlock {
    fn default() -> Self {
        Self {
            queue: ptr::null_mut(),
            context: ptr::null_mut(),
            callback: None,
            status: 0,
            completed: 0,
            result_ptr: ptr::null_mut(),
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitStoreLicense {
    pub is_active: u32,
    pub is_trial: u32,
    pub dlc_count: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitGameSaveContainerInfo {
    pub name: [c_char; 128],
    pub total_size: u64,
    pub blob_count: u32,
    pub reserved: u32,
}

impl Default for KraitGameSaveContainerInfo {
    fn default() -> Self {
        Self {
            name: [0; 128],
            total_size: 0,
            blob_count: 0,
            reserved: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitGameSaveBlobInfo {
    pub name: [c_char; 128],
    pub size: u64,
}

impl Default for KraitGameSaveBlobInfo {
    fn default() -> Self {
        Self {
            name: [0; 128],
            size: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KraitStoreProductInfo {
    pub store_id: [c_char; 64],
    pub title: [c_char; 128],
    pub is_base_game: u32,
    pub is_owned: u32,
}

impl Default for KraitStoreProductInfo {
    fn default() -> Self {
        Self {
            store_id: [0; 64],
            title: [0; 128],
            is_base_game: 0,
            is_owned: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KraitConnectivityHint {
    pub connectivity_level: u32,
    pub network_initialized: u32,
    pub iana_interface_type: u32,
    pub is_offline_mode: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct ProfileData {
    pub(crate) gamertag: String,
    pub(crate) xuid: u64,
    pub(crate) locale: String,
}

impl Default for ProfileData {
    fn default() -> Self {
        Self {
            gamertag: "KraitPlayer".to_owned(),
            xuid: DEFAULT_XUID,
            locale: "en-US".to_owned(),
        }
    }
}

#[derive(Default)]
pub(crate) struct RuntimeState {
    pub(crate) init_refcount: i32,
    pub(crate) offline_mode: bool,
    pub(crate) full_download_bandwidth: bool,
    pub(crate) save_root: PathBuf,
    pub(crate) profile_dir: PathBuf,
    pub(crate) game_dir: Option<PathBuf>,
    pub(crate) profile: ProfileData,
}

pub(crate) fn runtime_state() -> &'static Mutex<RuntimeState> {
    static STATE: OnceLock<Mutex<RuntimeState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(RuntimeState {
            offline_mode: true,
            ..RuntimeState::default()
        })
    })
}

pub(crate) fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn alloc_token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0x1000);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) struct AsyncMeta {
    pub(crate) result_size: usize,
    pub(crate) canceled: bool,
    pub(crate) completed_flag: Arc<AtomicBool>,
    pub(crate) provider_ctx: usize,
    pub(crate) provider_fn: usize,
    pub(crate) result_bytes: Vec<u8>,
}

impl Default for AsyncMeta {
    fn default() -> Self {
        Self {
            result_size: 0,
            canceled: false,
            completed_flag: Arc::new(AtomicBool::new(false)),
            provider_ctx: 0,
            provider_fn: 0,
            result_bytes: Vec::new(),
        }
    }
}

pub(crate) fn async_meta_table() -> &'static Mutex<HashMap<usize, AsyncMeta>> {
    static TBL: OnceLock<Mutex<HashMap<usize, AsyncMeta>>> = OnceLock::new();
    TBL.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) struct TaskItem {
    pub(crate) context: *mut c_void,
    pub(crate) callback: KraitTaskQueueCallback,
}

unsafe impl Send for TaskItem {}

pub(crate) struct TaskPortInner {
    pub(crate) items: VecDeque<TaskItem>,
    pub(crate) stopping: bool,
    pub(crate) terminated: bool,
    pub(crate) in_flight: usize,
    pub(crate) worker_tid: Option<thread::ThreadId>,
}

pub(crate) struct TaskPort {
    pub(crate) mode: u32,
    pub(crate) shared: Arc<(Mutex<TaskPortInner>, Condvar)>,
    pub(crate) worker: Option<JoinHandle<()>>,
}

impl Drop for TaskPort {
    fn drop(&mut self) {
        let worker = self.worker.take();
        {
            let (lock, cv) = &*self.shared;
            let mut inner = lock_or_recover(lock);
            inner.stopping = true;
            cv.notify_all();
        }
        if let Some(handle) = worker {
            if handle.thread().id() != thread::current().id() {
                let _ = handle.join();
            }
        }
        let remaining: Vec<TaskItem> = {
            let (lock, _) = &*self.shared;
            let mut inner = lock_or_recover(lock);
            inner.items.drain(..).collect()
        };
        for it in remaining {
            (it.callback)(it.context, 1);
        }
    }
}

pub(crate) struct TaskQueueObj {
    pub(crate) ports: [Arc<Mutex<TaskPort>>; 2],
    pub(crate) monitors: Mutex<Vec<(u64, usize, usize)>>,
}

pub(crate) struct UserInner {
    pub(crate) xuid: u64,
    pub(crate) local_id: u64,
    pub(crate) gamertag: String,
    pub(crate) locale: String,
    pub(crate) state: u32,
}

pub(crate) struct UserObj {
    pub(crate) inner: Arc<UserInner>,
}

pub(crate) struct SaveProviderObj {
    pub(crate) root_dir: PathBuf,
    pub(crate) _scid: String,
}

pub(crate) struct SaveContainerObj {
    pub(crate) dir: PathBuf,
    pub(crate) _name: String,
}

pub(crate) struct SaveOp {
    pub(crate) is_delete: bool,
    pub(crate) blob_name: String,
    pub(crate) data: Vec<u8>,
}

pub(crate) struct SaveUpdateObj {
    pub(crate) container_dir: PathBuf,
    pub(crate) _display_name: String,
    pub(crate) ops: Vec<SaveOp>,
}

pub(crate) struct StoreContextObj {
    pub(crate) _xuid: u64,
}

pub(crate) unsafe fn cstr_to_opt_str<'a>(ptr_val: *const c_char) -> Option<&'a str> {
    if ptr_val.is_null() {
        None
    } else {
        CStr::from_ptr(ptr_val).to_str().ok()
    }
}

pub(crate) fn is_safe_name(raw: *const c_char) -> Option<String> {
    let s = unsafe { cstr_to_opt_str(raw)? };
    if s.is_empty() || s.contains("..") || s.contains('/') || s.contains('\\') {
        None
    } else {
        Some(s.to_owned())
    }
}

pub(crate) fn is_safe_container_name(raw: *const c_char) -> Option<String> {
    let s = unsafe { cstr_to_opt_str(raw)? };
    if s.is_empty() || s.contains(':') {
        return None;
    }
    let normalized = s.replace('\\', "/");
    if normalized.starts_with('/') || normalized.ends_with('/') || normalized.contains("//") {
        return None;
    }
    for part in normalized.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return None;
        }
    }
    Some(normalized)
}

pub(crate) fn copy_c_string(dst: &mut [c_char], src: &str) {
    let bytes = src.as_bytes();
    let max_copy = dst.len().saturating_sub(1);
    let n = bytes.len().min(max_copy);
    for (slot, &b) in dst[..n].iter_mut().zip(&bytes[..n]) {
        *slot = b as c_char;
    }
    if n < dst.len() {
        dst[n] = 0;
    }
}

pub(crate) unsafe fn copy_cstr_out(
    dst: *mut c_char,
    dst_size: usize,
    src: &str,
    out_used: *mut usize,
) -> i32 {
    if !out_used.is_null() {
        *out_used = src.len() + 1;
    }
    if dst.is_null() || dst_size == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if src.len() + 1 > dst_size {
        return KRAIT_STATUS_NO_MEMORY;
    }
    let slice = std::slice::from_raw_parts_mut(dst, dst_size);
    copy_c_string(slice, src);
    KRAIT_STATUS_SUCCESS
}

pub(crate) unsafe fn copy_wstr_out(
    dst: *mut u16,
    dst_chars: usize,
    src: &str,
    out_used: *mut usize,
) -> i32 {
    let units: Vec<u16> = src.encode_utf16().collect();
    if !out_used.is_null() {
        *out_used = units.len() + 1;
    }
    if dst.is_null() || dst_chars == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if units.len() + 1 > dst_chars {
        return KRAIT_STATUS_NO_MEMORY;
    }
    ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
    *dst.add(units.len()) = 0;
    KRAIT_STATUS_SUCCESS
}

pub(crate) fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let pattern = format!("\"{key}\"");
    let key_pos = json.find(&pattern)?;
    let colon = json[key_pos + pattern.len()..].find(':')? + key_pos + pattern.len();
    let q1 = json[colon + 1..].find('"')? + colon + 1;
    let q2 = json[q1 + 1..].find('"')? + q1 + 1;
    Some(json[q1 + 1..q2].to_owned())
}

pub(crate) fn extract_json_u64(json: &str, key: &str, fallback: u64) -> u64 {
    let pattern = format!("\"{key}\"");
    let Some(key_pos) = json.find(&pattern) else {
        return fallback;
    };
    let Some(rel_colon) = json[key_pos + pattern.len()..].find(':') else {
        return fallback;
    };
    let rest = json[key_pos + pattern.len() + rel_colon + 1..].trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    let token = &rest[..end];
    if let Some(hex) = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).unwrap_or(fallback)
    } else {
        token.parse::<u64>().unwrap_or(fallback)
    }
}

fn load_or_create_profile_locked(state: &mut RuntimeState) {
    state.profile = ProfileData::default();
    if state.profile_dir.as_os_str().is_empty() {
        return;
    }
    let _ = fs::create_dir_all(&state.profile_dir);
    let profile_path = state.profile_dir.join("profile.json");
    if profile_path.is_file() {
        if let Ok(text) = fs::read_to_string(&profile_path) {
            if let Some(gt) = extract_json_string(&text, "gamertag") {
                if !gt.is_empty() {
                    state.profile.gamertag = gt;
                }
            }
            if let Some(loc) = extract_json_string(&text, "locale") {
                if !loc.is_empty() {
                    state.profile.locale = loc;
                }
            }
            state.profile.xuid = extract_json_u64(&text, "xuid", DEFAULT_XUID);
        }
        return;
    }
    let content = format!(
        "{{\n  \"gamertag\": \"{}\",\n  \"xuid\": {},\n  \"locale\": \"{}\"\n}}\n",
        state.profile.gamertag, state.profile.xuid, state.profile.locale
    );
    let _ = fs::write(&profile_path, content);
}

pub(crate) fn count_local_dlc(game_dir: Option<&Path>) -> u32 {
    let mut count = crate::package_system::discover_local_dlc(game_dir).len() as u32;
    if let Some(gdir) = game_dir {
        let dlc_dir = gdir.join("DLC");
        if dlc_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&dlc_dir) {
                count =
                    count.saturating_add(
                        entries.flatten().filter(|e| e.path().is_file()).count() as u32
                    );
            }
        }
    }
    count
}

pub(crate) fn start_port(mode: u32) -> Arc<Mutex<TaskPort>> {
    let shared = Arc::new((
        Mutex::new(TaskPortInner {
            items: VecDeque::new(),
            stopping: false,
            terminated: false,
            in_flight: 0,
            worker_tid: None,
        }),
        Condvar::new(),
    ));
    let worker = if mode == KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL
        || mode == KRAIT_TASK_QUEUE_DISPATCH_SERIALIZED_THREADPOOL
    {
        let shared_w = Arc::clone(&shared);
        Some(thread::spawn(move || {
            {
                let (lock, _) = &*shared_w;
                lock_or_recover(lock).worker_tid = Some(thread::current().id());
            }
            loop {
                let (item, canceled) = {
                    let (lock, cv) = &*shared_w;
                    let mut inner = lock_or_recover(lock);
                    while !inner.stopping && !inner.terminated && inner.items.is_empty() {
                        inner = cv.wait(inner).unwrap_or_else(PoisonError::into_inner);
                    }
                    if let Some(it) = inner.items.pop_front() {
                        let c = u32::from(inner.terminated);
                        inner.in_flight += 1;
                        (Some(it), c)
                    } else if inner.stopping || inner.terminated {
                        return;
                    } else {
                        (None, 0)
                    }
                };
                if let Some(it) = item {
                    (it.callback)(it.context, canceled);
                    let (lock, cv) = &*shared_w;
                    let mut inner = lock_or_recover(lock);
                    inner.in_flight = inner.in_flight.saturating_sub(1);
                    if inner.in_flight == 0 {
                        cv.notify_all();
                    }
                }
            }
        }))
    } else {
        None
    };
    Arc::new(Mutex::new(TaskPort {
        mode,
        shared,
        worker,
    }))
}

extern "win64" fn async_completion_thunk(ctx: *mut c_void, _canceled: u32) {
    if !ctx.is_null() {
        unsafe {
            let blk = ctx.cast::<KraitAsyncBlock>();
            if let Some(cb) = (*blk).callback {
                cb(blk);
            }
        }
    }
}

pub(crate) unsafe fn complete_async(
    async_blk: *mut KraitAsyncBlock,
    status: i32,
    result_ptr: *mut c_void,
) {
    if async_blk.is_null() {
        return;
    }
    (*async_blk).status = status;
    (*async_blk).result_ptr = result_ptr;
    (*async_blk).completed = 1;
    if let Some(cb) = (*async_blk).callback {
        if !(*async_blk).queue.is_null() {
            let _ = XTaskQueueSubmitCallback(
                (*async_blk).queue,
                KRAIT_TASK_QUEUE_PORT_COMPLETION,
                async_blk.cast(),
                Some(async_completion_thunk),
            );
        } else {
            cb(async_blk);
        }
    }
}

pub(crate) fn dir_size_recursive(root: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            total = total.saturating_add(dir_size_recursive(&path));
        } else if let Ok(meta) = path.metadata() {
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

#[no_mangle]
pub unsafe extern "win64" fn XGameRuntimeInitialize() -> i32 {
    let mut state = lock_or_recover(runtime_state());
    if state.init_refcount == 0 {
        state.offline_mode = std::env::var("KRAIT_OFFLINE").map_or(true, |v| v != "0");
        state.save_root = std::env::var_os("KRAIT_SAVE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("krait_saves"));
        state.profile_dir = std::env::var_os("KRAIT_PROFILE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| state.save_root.join("profile"));
        state.game_dir = std::env::var_os("KRAIT_GAME_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        load_or_create_profile_locked(&mut state);
        if let Ok(gt) = std::env::var("KRAIT_GAMERTAG") {
            let trimmed = gt.trim();
            if !trimmed.is_empty() {
                state.profile.gamertag = trimmed.to_owned();
            }
        }
        if let Ok(xuid_raw) = std::env::var("KRAIT_XUID") {
            if let Ok(parsed) = xuid_raw.trim().parse::<u64>() {
                if parsed != 0 {
                    state.profile.xuid = parsed;
                }
            }
        }
    }
    state.init_refcount += 1;
    KRAIT_STATUS_SUCCESS
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XGameRuntimeOptions {
    pub options: u32,
    pub _pad: u32,
    pub game_config_source: *const c_char,
}

const _: () = assert!(core::mem::size_of::<XGameRuntimeOptions>() == 16);

#[no_mangle]
pub unsafe extern "win64" fn XGameRuntimeInitializeWithOptions(
    options: *const XGameRuntimeOptions,
) -> i32 {
    let hr = XGameRuntimeInitialize();
    if hr != KRAIT_STATUS_SUCCESS {
        return hr;
    }
    if !options.is_null() {
        let src = (*options).game_config_source;
        if !src.is_null() {
            if let Ok(raw) = CStr::from_ptr(src).to_str() {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    let p = Path::new(trimmed);
                    let resolved = if p.is_dir() {
                        Some(p.to_path_buf())
                    } else if p.is_file() {
                        p.parent()
                            .filter(|par| !par.as_os_str().is_empty())
                            .map(Path::to_path_buf)
                    } else {
                        None
                    };
                    if let Some(dir) = resolved {
                        lock_or_recover(runtime_state()).game_dir = Some(dir);
                    }
                }
            }
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameRuntimeUninitialize() {
    let mut state = lock_or_recover(runtime_state());
    if state.init_refcount > 0 {
        state.init_refcount -= 1;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueCreate(
    work_mode: u32,
    completion_mode: u32,
    out_queue: *mut KraitTaskQueueHandle,
) -> i32 {
    if out_queue.is_null()
        || work_mode > KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE
        || completion_mode > KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE
    {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let q = Arc::new(TaskQueueObj {
        ports: [start_port(work_mode), start_port(completion_mode)],
        monitors: Mutex::new(Vec::new()),
    });
    *out_queue = Arc::into_raw(q).cast_mut().cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueCloseHandle(queue: KraitTaskQueueHandle) {
    if queue.is_null() {
        return;
    }
    drop(Arc::from_raw(queue.cast::<TaskQueueObj>()));
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueSubmitCallback(
    queue: KraitTaskQueueHandle,
    port_idx: u32,
    context: *mut c_void,
    callback: Option<KraitTaskQueueCallback>,
) -> i32 {
    let Some(cb) = callback else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if queue.is_null() || port_idx > KRAIT_TASK_QUEUE_PORT_COMPLETION {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    Arc::increment_strong_count(queue.cast::<TaskQueueObj>());
    let q = Arc::from_raw(queue.cast::<TaskQueueObj>());
    let (mode, shared) = {
        let port = lock_or_recover(&q.ports[port_idx as usize]);
        (port.mode, Arc::clone(&port.shared))
    };
    if mode == KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE {
        cb(context, 0);
        return KRAIT_STATUS_SUCCESS;
    }
    let (lock, cv) = &*shared;
    {
        let mut inner = lock_or_recover(lock);
        if inner.terminated {
            drop(inner);
            cb(context, 1);
            return KRAIT_STATUS_SUCCESS;
        }
        inner.items.push_back(TaskItem {
            context,
            callback: cb,
        });
    }
    cv.notify_one();
    task_async::fire_queue_monitors(queue, port_idx);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XTaskQueueDispatch(
    queue: KraitTaskQueueHandle,
    port_idx: u32,
    timeout_ms: u32,
) -> u32 {
    if queue.is_null() || port_idx > KRAIT_TASK_QUEUE_PORT_COMPLETION {
        return 0;
    }
    Arc::increment_strong_count(queue.cast::<TaskQueueObj>());
    let q = Arc::from_raw(queue.cast::<TaskQueueObj>());
    let shared = Arc::clone(&lock_or_recover(&q.ports[port_idx as usize]).shared);
    let (item, canceled) = {
        let (lock, cv) = &*shared;
        let mut inner = lock_or_recover(lock);
        if inner.items.is_empty() {
            if timeout_ms == 0 || inner.terminated {
                return 0;
            }
            let (guard, timeout) = cv
                .wait_timeout_while(inner, Duration::from_millis(u64::from(timeout_ms)), |st| {
                    !st.stopping && !st.terminated && st.items.is_empty()
                })
                .unwrap_or_else(PoisonError::into_inner);
            inner = guard;
            if (timeout.timed_out() || inner.terminated) && inner.items.is_empty() {
                return 0;
            }
        }
        let canceled = u32::from(inner.terminated);
        (inner.items.pop_front(), canceled)
    };
    match item {
        Some(it) => {
            (it.callback)(it.context, canceled);
            1
        }
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XAsyncGetStatus(async_blk: *mut KraitAsyncBlock, _wait: u32) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if (*async_blk).completed == 0 {
        1
    } else {
        (*async_blk).status
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XUserAddAsync(_options: u32, async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let profile = lock_or_recover(runtime_state()).profile.clone();
    let user = Box::into_raw(Box::new(UserObj {
        inner: Arc::new(UserInner {
            xuid: profile.xuid,
            local_id: 1,
            gamertag: profile.gamertag,
            locale: profile.locale,
            state: KRAIT_USER_STATE_SIGNED_IN,
        }),
    }));
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, user.cast());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserAddResult(
    async_blk: *mut KraitAsyncBlock,
    out_user: *mut KraitUserHandle,
) -> i32 {
    if async_blk.is_null() || out_user.is_null() || (*async_blk).result_ptr.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_user = (*async_blk).result_ptr;
    (*async_blk).result_ptr = ptr::null_mut();
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetId(user: KraitUserHandle, out_xuid: *mut u64) -> i32 {
    if user.is_null() || out_xuid.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_xuid = (&*user.cast::<UserObj>()).inner.xuid;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetGamertag(
    user: KraitUserHandle,
    buffer: *mut c_char,
    buffer_size: u64,
    out_used: *mut u64,
) -> i32 {
    if user.is_null() || buffer.is_null() || buffer_size == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let u = &(*user.cast::<UserObj>()).inner;
    let slice = std::slice::from_raw_parts_mut(buffer, buffer_size as usize);
    copy_c_string(slice, &u.gamertag);
    if !out_used.is_null() {
        *out_used = (u.gamertag.len().min(slice.len().saturating_sub(1)) + 1) as u64;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetState(user: KraitUserHandle, out_state: *mut u32) -> i32 {
    if user.is_null() || out_state.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_state = (&*user.cast::<UserObj>()).inner.state;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetLocale(
    user: KraitUserHandle,
    buffer: *mut c_char,
    buffer_size: u64,
    out_used: *mut u64,
) -> i32 {
    if user.is_null() || buffer.is_null() || buffer_size == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let u = &(*user.cast::<UserObj>()).inner;
    let slice = std::slice::from_raw_parts_mut(buffer, buffer_size as usize);
    copy_c_string(slice, &u.locale);
    if !out_used.is_null() {
        *out_used = (u.locale.len().min(slice.len().saturating_sub(1)) + 1) as u64;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetTokenAndSignatureAsync(
    user: KraitUserHandle,
    _http_method: *const c_char,
    _url: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if user.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let token = user::resolve_token_string();
    let heap_tok = Box::into_raw(Box::new(token));
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, heap_tok.cast());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XUserGetTokenAndSignatureResult(
    async_blk: *mut KraitAsyncBlock,
    token_buf: *mut c_char,
    token_buf_size: u64,
    out_used: *mut u64,
) -> i32 {
    if async_blk.is_null()
        || (*async_blk).result_ptr.is_null()
        || token_buf.is_null()
        || token_buf_size == 0
    {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tok_ref = &*(*async_blk).result_ptr.cast::<String>();
    let needed = (tok_ref.len() + 1) as u64;
    if !out_used.is_null() {
        *out_used = needed;
    }
    if token_buf_size < needed {
        return KRAIT_STATUS_NO_MEMORY;
    }
    let tok = Box::from_raw((*async_blk).result_ptr.cast::<String>());
    (*async_blk).result_ptr = ptr::null_mut();
    let slice = std::slice::from_raw_parts_mut(token_buf, token_buf_size as usize);
    copy_c_string(slice, &tok);
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XUserCloseHandle(user: KraitUserHandle) {
    if !user.is_null() {
        drop(Box::from_raw(user.cast::<UserObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveInitializeProvider(
    _user: KraitUserHandle,
    scid: *const c_char,
    _sync_on_demand: u32,
    out_provider: *mut KraitGameSaveProviderHandle,
) -> i32 {
    let Some(scid_str) = cstr_to_opt_str(scid) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if out_provider.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let root = lock_or_recover(runtime_state()).save_root.join("xgamesave");
    if fs::create_dir_all(&root).is_err() {
        return KRAIT_STATUS_NO_MEMORY;
    }
    let prov = Box::into_raw(Box::new(SaveProviderObj {
        root_dir: root,
        _scid: scid_str.to_owned(),
    }));
    *out_provider = prov.cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveCloseProvider(provider: KraitGameSaveProviderHandle) {
    if !provider.is_null() {
        drop(Box::from_raw(provider.cast::<SaveProviderObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveCreateContainer(
    provider: KraitGameSaveProviderHandle,
    name: *const c_char,
    out_container: *mut KraitGameSaveContainerHandle,
) -> i32 {
    let Some(name_str) = is_safe_container_name(name) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if provider.is_null() || out_container.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let p = &*provider.cast::<SaveProviderObj>();
    let dir = p.root_dir.join(&name_str);
    if fs::create_dir_all(&dir).is_err() {
        return KRAIT_STATUS_NO_MEMORY;
    }
    let cont = Box::into_raw(Box::new(SaveContainerObj {
        dir,
        _name: name_str,
    }));
    *out_container = cont.cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveCloseContainer(container: KraitGameSaveContainerHandle) {
    if !container.is_null() {
        drop(Box::from_raw(container.cast::<SaveContainerObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveCreateUpdate(
    container: KraitGameSaveContainerHandle,
    display_name: *const c_char,
    out_update: *mut KraitGameSaveUpdateHandle,
) -> i32 {
    if container.is_null() || out_update.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let c = &*container.cast::<SaveContainerObj>();
    let disp = cstr_to_opt_str(display_name).unwrap_or("").to_owned();
    let upd = Box::into_raw(Box::new(SaveUpdateObj {
        container_dir: c.dir.clone(),
        _display_name: disp,
        ops: Vec::new(),
    }));
    *out_update = upd.cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveSubmitBlobWrite(
    update: KraitGameSaveUpdateHandle,
    blob_name: *const c_char,
    data: *const u8,
    size: u64,
) -> i32 {
    let Some(name_str) = is_safe_name(blob_name) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if update.is_null() || (size > 0 && data.is_null()) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let u = &mut *update.cast::<SaveUpdateObj>();
    let payload = if size > 0 {
        std::slice::from_raw_parts(data, size as usize).to_vec()
    } else {
        Vec::new()
    };
    u.ops.push(SaveOp {
        is_delete: false,
        blob_name: name_str,
        data: payload,
    });
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveSubmitBlobDelete(
    update: KraitGameSaveUpdateHandle,
    blob_name: *const c_char,
) -> i32 {
    let Some(name_str) = is_safe_name(blob_name) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if update.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let u = &mut *update.cast::<SaveUpdateObj>();
    u.ops.push(SaveOp {
        is_delete: true,
        blob_name: name_str,
        data: Vec::new(),
    });
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveSubmitUpdate(update: KraitGameSaveUpdateHandle) -> i32 {
    if update.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let u = &mut *update.cast::<SaveUpdateObj>();
    let _ = fs::create_dir_all(&u.container_dir);
    for op in &u.ops {
        let target = u.container_dir.join(&op.blob_name);
        if op.is_delete {
            let _ = fs::remove_file(&target);
            continue;
        }
        let tmp = u.container_dir.join(format!("{}.tmp", op.blob_name));
        if fs::write(&tmp, &op.data).is_err() || fs::rename(&tmp, &target).is_err() {
            return KRAIT_STATUS_NO_MEMORY;
        }
    }
    u.ops.clear();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveCloseUpdate(update: KraitGameSaveUpdateHandle) {
    if !update.is_null() {
        drop(Box::from_raw(update.cast::<SaveUpdateObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveReadBlobData(
    container: KraitGameSaveContainerHandle,
    blob_name: *const c_char,
    buffer: *mut u8,
    buffer_size: u64,
    out_read: *mut u64,
) -> i32 {
    let Some(name_str) = is_safe_name(blob_name) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    if container.is_null() || out_read.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let c = &*container.cast::<SaveContainerObj>();
    let Ok(bytes) = fs::read(c.dir.join(name_str)) else {
        return KRAIT_STATUS_NOT_FOUND;
    };
    *out_read = bytes.len() as u64;
    if buffer.is_null() || buffer_size < bytes.len() as u64 {
        return KRAIT_STATUS_NO_MEMORY;
    }
    if !bytes.is_empty() {
        ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveGetRemainingQuota(
    provider: KraitGameSaveProviderHandle,
    out_remaining_bytes: *mut i64,
) -> i32 {
    if provider.is_null() || out_remaining_bytes.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let p = &*provider.cast::<SaveProviderObj>();
    let used = dir_size_recursive(&p.root_dir) as i64;
    *out_remaining_bytes = (DEFAULT_SAVE_QUOTA - used).max(0);
    KRAIT_STATUS_SUCCESS
}

fn collect_containers_recursive(
    dir: &std::path::Path,
    rel: &str,
    pfx: &str,
    out: &mut Vec<KraitGameSaveContainerInfo>,
    depth: u32,
) {
    if depth > 8 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut has_subdirs = false;
    let mut blob_count = 0u32;
    let mut total_size = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = path.metadata() else {
            continue;
        };
        if meta.is_dir() {
            has_subdirs = true;
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let child_rel = if rel.is_empty() {
                name.to_owned()
            } else {
                format!("{rel}/{name}")
            };
            collect_containers_recursive(&path, &child_rel, pfx, out, depth + 1);
        } else if meta.is_file() {
            blob_count += 1;
            total_size += meta.len();
        }
    }
    if !rel.is_empty()
        && (blob_count > 0 || !has_subdirs)
        && (pfx.is_empty() || rel.starts_with(pfx))
    {
        let mut info = KraitGameSaveContainerInfo::default();
        copy_c_string(&mut info.name, rel);
        info.blob_count = blob_count;
        info.total_size = total_size;
        out.push(info);
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveEnumerateContainerInfo(
    provider: KraitGameSaveProviderHandle,
    prefix: *const c_char,
    out_items: *mut KraitGameSaveContainerInfo,
    max_items: u32,
    out_count: *mut u32,
) -> i32 {
    if provider.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let p = &*provider.cast::<SaveProviderObj>();
    let pfx = cstr_to_opt_str(prefix).unwrap_or("");
    let mut items = Vec::new();
    collect_containers_recursive(&p.root_dir, "", pfx, &mut items, 0);
    *out_count = items.len() as u32;
    if !out_items.is_null() && max_items > 0 {
        let n = items.len().min(max_items as usize);
        ptr::copy_nonoverlapping(items.as_ptr(), out_items, n);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameSaveEnumerateBlobInfo(
    container: KraitGameSaveContainerHandle,
    prefix: *const c_char,
    out_items: *mut KraitGameSaveBlobInfo,
    max_items: u32,
    out_count: *mut u32,
) -> i32 {
    if container.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let c = &*container.cast::<SaveContainerObj>();
    let pfx = cstr_to_opt_str(prefix).unwrap_or("");
    let mut items = Vec::new();
    if let Ok(entries) = fs::read_dir(&c.dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = path.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !pfx.is_empty() && !name.starts_with(pfx) {
                continue;
            }
            let mut info = KraitGameSaveBlobInfo::default();
            copy_c_string(&mut info.name, name);
            info.size = meta.len();
            items.push(info);
        }
    }
    *out_count = items.len() as u32;
    if !out_items.is_null() && max_items > 0 {
        let n = items.len().min(max_items as usize);
        ptr::copy_nonoverlapping(items.as_ptr(), out_items, n);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreCreateContext(
    user: KraitUserHandle,
    out_context: *mut KraitStoreContextHandle,
) -> i32 {
    if out_context.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let xuid = if user.is_null() {
        DEFAULT_XUID
    } else {
        (&*user.cast::<UserObj>()).inner.xuid
    };
    *out_context = Box::into_raw(Box::new(StoreContextObj { _xuid: xuid })).cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreCloseContext(context: KraitStoreContextHandle) {
    if !context.is_null() {
        drop(Box::from_raw(context.cast::<StoreContextObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryGameLicenseAsync(
    context: KraitStoreContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let gdir = lock_or_recover(runtime_state()).game_dir.clone();
    let license = Box::into_raw(Box::new(KraitStoreLicense {
        is_active: 1,
        is_trial: 0,
        dlc_count: count_local_dlc(gdir.as_deref()),
        reserved: 0,
    }));
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, license.cast());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryGameLicenseResult(
    async_blk: *mut KraitAsyncBlock,
    out_license: *mut KraitStoreLicense,
) -> i32 {
    if async_blk.is_null() || out_license.is_null() || (*async_blk).result_ptr.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let lic = Box::from_raw((*async_blk).result_ptr.cast::<KraitStoreLicense>());
    *out_license = *lic;
    (*async_blk).result_ptr = ptr::null_mut();
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreEnumerateProductsAsync(
    context: KraitStoreContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let mut list = Vec::new();
    let mut base = KraitStoreProductInfo {
        is_base_game: 1,
        is_owned: 1,
        ..Default::default()
    };
    let sid = std::env::var("KRAIT_STORE_ID")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "BASE_GAME".to_owned());
    copy_c_string(&mut base.store_id, &sid);
    copy_c_string(&mut base.title, "Base Title");
    list.push(base);

    let gdir = lock_or_recover(runtime_state()).game_dir.clone();
    if let Some(dir) = gdir {
        let dlc_dir = dir.join("DLC");
        if let Ok(entries) = fs::read_dir(dlc_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() || p.is_file() {
                    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                        let mut dlc = KraitStoreProductInfo {
                            is_base_game: 0,
                            is_owned: 1,
                            ..Default::default()
                        };
                        copy_c_string(&mut dlc.store_id, name);
                        copy_c_string(&mut dlc.title, name);
                        list.push(dlc);
                    }
                }
            }
        }
    }
    let boxed = Box::into_raw(Box::new(list));
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, boxed.cast());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreEnumerateProductsResult(
    async_blk: *mut KraitAsyncBlock,
    out_items: *mut KraitStoreProductInfo,
    max_items: u32,
    out_count: *mut u32,
) -> i32 {
    if async_blk.is_null() || (*async_blk).result_ptr.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let list = Box::from_raw((*async_blk).result_ptr.cast::<Vec<KraitStoreProductInfo>>());
    (*async_blk).result_ptr = ptr::null_mut();
    *out_count = list.len() as u32;
    if !out_items.is_null() && max_items > 0 {
        let n = list.len().min(max_items as usize);
        ptr::copy_nonoverlapping(list.as_ptr(), out_items, n);
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XNetworkingGetConnectivityHint(
    out_hint: *mut KraitConnectivityHint,
) -> i32 {
    if out_hint.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let offline = lock_or_recover(runtime_state()).offline_mode;
    *out_hint = KraitConnectivityHint {
        connectivity_level: if offline {
            KRAIT_CONNECTIVITY_NONE
        } else {
            KRAIT_CONNECTIVITY_INTERNET_ACCESS
        },
        network_initialized: KRAIT_NETWORK_INIT_INITIALIZED,
        iana_interface_type: IANA_ETHERNET,
        is_offline_mode: u32::from(offline),
    };
    KRAIT_STATUS_SUCCESS
}
