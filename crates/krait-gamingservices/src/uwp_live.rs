// SPDX-License-Identifier: GPL-3.0-only

use crate::{copy_cstr_to_buf, cstr_to_string, E_FAIL, E_INVALIDARG, E_NOT_FOUND, E_POINTER, S_OK};
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

struct StorageProvider {
    root: PathBuf,
    containers: HashMap<u64, PathBuf>,
}

struct InProcState {
    initialized: bool,
    signed_in: bool,
    achievements: HashMap<u32, u32>,
    stats: HashMap<String, f64>,
}

struct GameBarState {
    visible: bool,
    display_mode: u32,
    widgets: HashMap<u64, bool>,
}

struct UwpState {
    storage: HashMap<u64, StorageProvider>,
    inproc: InProcState,
    gamebar: GameBarState,
}

fn state() -> &'static Mutex<UwpState> {
    static STATE: OnceLock<Mutex<UwpState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(UwpState {
            storage: HashMap::new(),
            inproc: InProcState {
                initialized: false,
                signed_in: false,
                achievements: HashMap::new(),
                stats: HashMap::new(),
            },
            gamebar: GameBarState {
                visible: false,
                display_mode: 0,
                widgets: HashMap::new(),
            },
        })
    })
}

static ERA_INIT: AtomicBool = AtomicBool::new(false);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn default_save_root(scope: &str) -> PathBuf {
    if let Ok(d) = std::env::var("KRAIT_SAVE_DIR") {
        if !d.is_empty() {
            return PathBuf::from(d).join(scope);
        }
    }
    std::env::temp_dir().join("krait_uwp_saves").join(scope)
}

fn safe_segment(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "default".to_owned()
    } else {
        cleaned
    }
}

// ============================================================================
// Windows.Gaming.XboxLive.Storage
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblStorageCreateProvider(
    scid: *const c_char,
    out_provider: *mut *mut c_void,
) -> i32 {
    if out_provider.is_null() {
        return E_POINTER;
    }
    let scope = safe_segment(&cstr_to_string(scid));
    let root = default_save_root(&scope);
    if fs::create_dir_all(&root).is_err() {
        return E_FAIL;
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    state().lock().unwrap().storage.insert(
        id,
        StorageProvider {
            root,
            containers: HashMap::new(),
        },
    );
    *out_provider = id as usize as *mut c_void;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XblStorageCloseProvider(provider: *mut c_void) -> i32 {
    let id = provider as usize as u64;
    if state().lock().unwrap().storage.remove(&id).is_some() {
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblStorageGetContainer(
    provider: *mut c_void,
    container_name: *const c_char,
    out_container: *mut *mut c_void,
) -> i32 {
    if out_container.is_null() || container_name.is_null() {
        return E_INVALIDARG;
    }
    let pid = provider as usize as u64;
    let cname = safe_segment(&cstr_to_string(container_name));
    let mut st = state().lock().unwrap();
    let Some(prov) = st.storage.get_mut(&pid) else {
        return E_INVALIDARG;
    };
    let dir = prov.root.join(cname);
    if fs::create_dir_all(&dir).is_err() {
        return E_FAIL;
    }
    let cid = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    prov.containers.insert(cid, dir);
    *out_container = cid as usize as *mut c_void;
    S_OK
}

fn find_container_path(st: &UwpState, cid: u64) -> Option<PathBuf> {
    st.storage
        .values()
        .find_map(|p| p.containers.get(&cid).cloned())
}

#[no_mangle]
pub unsafe extern "win64" fn XblStorageWriteBlob(
    container: *mut c_void,
    blob_name: *const c_char,
    data: *const u8,
    size: u32,
) -> i32 {
    if blob_name.is_null() || (size > 0 && data.is_null()) {
        return E_INVALIDARG;
    }
    let cid = container as usize as u64;
    let dir = {
        let st = state().lock().unwrap();
        find_container_path(&st, cid)
    };
    let Some(dir) = dir else {
        return E_INVALIDARG;
    };
    let path = dir.join(safe_segment(&cstr_to_string(blob_name)));
    let bytes = if size == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(data, size as usize)
    };
    if fs::write(path, bytes).is_ok() {
        S_OK
    } else {
        E_FAIL
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblStorageReadBlob(
    container: *mut c_void,
    blob_name: *const c_char,
    out_buf: *mut u8,
    buf_size: u32,
    out_read: *mut u32,
) -> i32 {
    if blob_name.is_null() || out_read.is_null() {
        return E_INVALIDARG;
    }
    let cid = container as usize as u64;
    let dir = {
        let st = state().lock().unwrap();
        find_container_path(&st, cid)
    };
    let Some(dir) = dir else {
        return E_INVALIDARG;
    };
    let path = dir.join(safe_segment(&cstr_to_string(blob_name)));
    let Ok(bytes) = fs::read(path) else {
        return E_NOT_FOUND;
    };
    *out_read = bytes.len() as u32;
    if out_buf.is_null() || (buf_size as usize) < bytes.len() {
        return E_INVALIDARG;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XblStorageDeleteBlob(
    container: *mut c_void,
    blob_name: *const c_char,
) -> i32 {
    if blob_name.is_null() {
        return E_INVALIDARG;
    }
    let cid = container as usize as u64;
    let dir = {
        let st = state().lock().unwrap();
        find_container_path(&st, cid)
    };
    let Some(dir) = dir else {
        return E_INVALIDARG;
    };
    let path = dir.join(safe_segment(&cstr_to_string(blob_name)));
    if fs::remove_file(path).is_ok() {
        S_OK
    } else {
        E_NOT_FOUND
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XblStorageGetRemainingQuota(
    provider: *mut c_void,
    out_bytes: *mut i64,
) -> i32 {
    if out_bytes.is_null() {
        return E_POINTER;
    }
    let pid = provider as usize as u64;
    if !state().lock().unwrap().storage.contains_key(&pid) {
        return E_INVALIDARG;
    }
    *out_bytes = 256 * 1024 * 1024;
    S_OK
}

// ============================================================================
// XboxLiveInProc
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XblInProcInitialize() -> i32 {
    state().lock().unwrap().inproc.initialized = true;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcCleanup() -> i32 {
    let mut st = state().lock().unwrap();
    st.inproc.initialized = false;
    st.inproc.signed_in = false;
    st.inproc.achievements.clear();
    st.inproc.stats.clear();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcGetDefaultUser(out_user: *mut u64) -> i32 {
    if out_user.is_null() {
        return E_POINTER;
    }
    *out_user = 0x0009_0000_0000_0001;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcSignInSilently(out_user: *mut u64) -> i32 {
    state().lock().unwrap().inproc.signed_in = true;
    XblInProcGetDefaultUser(out_user)
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcSignInWithUi(out_user: *mut u64) -> i32 {
    XblInProcSignInSilently(out_user)
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcGetGamertag(out_buf: *mut c_char, buf_size: u32) -> i32 {
    copy_cstr_to_buf("KraitPlayer", out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcGetXboxUserId(out_xuid: *mut u64) -> i32 {
    XblInProcGetDefaultUser(out_xuid)
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcGetTokenAndSignature(
    out_buf: *mut c_char,
    buf_size: u32,
) -> i32 {
    copy_cstr_to_buf("krait-offline-xbl-token", out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcUnlockAchievement(
    achievement_id: u32,
    percent_complete: u32,
) -> i32 {
    let pct = percent_complete.min(100);
    state()
        .lock()
        .unwrap()
        .inproc
        .achievements
        .insert(achievement_id, pct);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcGetAchievementProgress(
    achievement_id: u32,
    out_percent: *mut u32,
) -> i32 {
    if out_percent.is_null() {
        return E_POINTER;
    }
    *out_percent = state()
        .lock()
        .unwrap()
        .inproc
        .achievements
        .get(&achievement_id)
        .copied()
        .unwrap_or(0);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcWriteStat(name: *const c_char, value: f64) -> i32 {
    if name.is_null() {
        return E_INVALIDARG;
    }
    let key = cstr_to_string(name);
    state().lock().unwrap().inproc.stats.insert(key, value);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XblInProcGetStat(name: *const c_char, out_value: *mut f64) -> i32 {
    if name.is_null() || out_value.is_null() {
        return E_INVALIDARG;
    }
    let key = cstr_to_string(name);
    *out_value = state()
        .lock()
        .unwrap()
        .inproc
        .stats
        .get(&key)
        .copied()
        .unwrap_or(0.0);
    S_OK
}

// ============================================================================
// EraAdapter (Xbox One / UWP bridge)
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterInitialize() -> i32 {
    ERA_INIT.store(true, Ordering::Release);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterUninitialize() -> i32 {
    ERA_INIT.store(false, Ordering::Release);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterGetDeviceType(out_type: *mut u32) -> i32 {
    if out_type.is_null() {
        return E_POINTER;
    }
    *out_type = krait_abi::KRAIT_CONSOLE_DEVICE_SERIES_X;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterGetTitleId(out_title_id: *mut u32) -> i32 {
    crate::XGamePlatformGetTitleId(out_title_id)
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterGetSandboxId(out_buf: *mut c_char, buf_size: u32) -> i32 {
    copy_cstr_to_buf("RETAIL", out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterGetLocalUser(out_user: *mut u64) -> i32 {
    XblInProcGetDefaultUser(out_user)
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterGetUserGamertag(out_buf: *mut c_char, buf_size: u32) -> i32 {
    copy_cstr_to_buf("KraitPlayer", out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterGetUserXuid(out_xuid: *mut u64) -> i32 {
    XblInProcGetDefaultUser(out_xuid)
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterQueryLicense(out_licensed: *mut u8) -> i32 {
    if out_licensed.is_null() {
        return E_POINTER;
    }
    *out_licensed = 1;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterMountSaveStorage(
    out_buf: *mut c_char,
    buf_size: u32,
) -> i32 {
    let dir = default_save_root("era");
    let _ = fs::create_dir_all(&dir);
    copy_cstr_to_buf(&dir.to_string_lossy(), out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterGetSavePath(out_buf: *mut c_char, buf_size: u32) -> i32 {
    EraAdapterMountSaveStorage(out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterGetConsoleRegion(
    out_buf: *mut c_char,
    buf_size: u32,
) -> i32 {
    copy_cstr_to_buf("en-US", out_buf, buf_size)
}

#[no_mangle]
pub unsafe extern "win64" fn EraAdapterGetMemoryBudget(
    out_gpu_bytes: *mut u64,
    out_sys_bytes: *mut u64,
) -> i32 {
    if out_gpu_bytes.is_null() || out_sys_bytes.is_null() {
        return E_POINTER;
    }
    *out_gpu_bytes = 10 * 1024 * 1024 * 1024;
    *out_sys_bytes = 6 * 1024 * 1024 * 1024;
    S_OK
}

// ============================================================================
// Microsoft.Gaming.XboxGameBar
// ============================================================================

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarIsEnabled() -> u8 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarGetVersion(
    out_major: *mut u32,
    out_minor: *mut u32,
) -> i32 {
    if out_major.is_null() || out_minor.is_null() {
        return E_POINTER;
    }
    *out_major = 7;
    *out_minor = 0;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarIsVisible() -> u8 {
    u8::from(state().lock().unwrap().gamebar.visible)
}

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarSetVisible(visible: u8) -> i32 {
    state().lock().unwrap().gamebar.visible = visible != 0;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarRequestForeground() -> i32 {
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarCenterWindow() -> i32 {
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarPinWidget(widget_handle: u64, pinned: u8) -> i32 {
    let mut st = state().lock().unwrap();
    if let Some(slot) = st.gamebar.widgets.get_mut(&widget_handle) {
        *slot = pinned != 0;
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarUnpinWidget(widget_handle: u64) -> i32 {
    XboxGameBarPinWidget(widget_handle, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarGetDisplayMode(out_mode: *mut u32) -> i32 {
    if out_mode.is_null() {
        return E_POINTER;
    }
    *out_mode = state().lock().unwrap().gamebar.display_mode;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarCreateWidget(out_widget: *mut u64) -> i32 {
    if out_widget.is_null() {
        return E_POINTER;
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    state().lock().unwrap().gamebar.widgets.insert(id, false);
    *out_widget = id;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn XboxGameBarDestroyWidget(widget_handle: u64) -> i32 {
    if state()
        .lock()
        .unwrap()
        .gamebar
        .widgets
        .remove(&widget_handle)
        .is_some()
    {
        S_OK
    } else {
        E_INVALIDARG
    }
}
