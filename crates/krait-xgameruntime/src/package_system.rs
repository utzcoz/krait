// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    alloc_token, complete_async, copy_cstr_out, lock_or_recover, runtime_state, KraitAsyncBlock,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;

const DEFAULT_PKG_ID: &str = "Krait.LocalPackage_1.0.0.0_x64__krait";
const DEFAULT_SANDBOX: &str = "RETAIL";
const DEFAULT_CLIENT_ID: &str = "00000000-0000-4000-8000-4B5241495431";

#[derive(Debug, Clone)]
pub(crate) struct LocalDlcPackage {
    pub(crate) dir_name: String,
    pub(crate) package_id: String,
    pub(crate) store_id: String,
    pub(crate) display_name: String,
    pub(crate) path: PathBuf,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct XPackageDetails {
    pub package_identifier: *const c_char,
    pub version: XVersion,
    pub kind: u32,
    pub _pad0: u32,
    pub display_name: *const c_char,
    pub description: *const c_char,
    pub publisher: *const c_char,
    pub store_id: *const c_char,
    pub installing: u8,
    pub _pad1: [u8; 7],
    pub index: u32,
    pub count: u32,
}

pub type XPackageEnumerationCallback =
    unsafe extern "win64" fn(context: *mut c_void, details: *const XPackageDetails) -> u8;

fn extract_xml_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let needle = format!("<{tag}");
    let mut rest = xml;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        let end = after.find('>')?;
        let header = &after[..end];
        let attr_needle = format!("{attr}=\"");
        if let Some(apos) = header.find(&attr_needle) {
            let val_start = &header[apos + attr_needle.len()..];
            if let Some(vend) = val_start.find('"') {
                let val = val_start[..vend].trim();
                if !val.is_empty() {
                    return Some(val.to_owned());
                }
            }
        }
        rest = &after[end + 1..];
    }
    None
}

fn extract_xml_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)?;
    let val = xml[start..start + end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_owned())
    }
}

pub(crate) fn discover_local_dlc(game_dir: Option<&Path>) -> Vec<LocalDlcPackage> {
    let mut roots = Vec::new();
    if let Ok(env_dir) = std::env::var("KRAIT_DLC_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            roots.push(PathBuf::from(trimmed));
        }
    }
    if let Some(gdir) = game_dir {
        roots.push(gdir.join("DLC"));
    }

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        children.sort();
        for dir in children {
            let key = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
            if !seen.insert(key) {
                continue;
            }
            let Some(dir_name) = dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let mut package_id = format!("{dir_name}_1.0.0.0_x64__krait");
            let mut store_id = dir_name.to_owned();
            let mut display_name = dir_name.to_owned();
            let cfg_path = dir.join("MicrosoftGame.config");
            if let Ok(xml) = fs::read_to_string(&cfg_path) {
                if let Some(name) = extract_xml_attr(&xml, "Identity", "Name") {
                    package_id = format!("{name}_1.0.0.0_x64__krait");
                }
                if let Some(sid) = extract_xml_tag_text(&xml, "StoreId") {
                    store_id = sid;
                }
                if let Some(dn) = extract_xml_attr(&xml, "ShellVisuals", "DefaultDisplayName") {
                    display_name = dn;
                }
            }
            out.push(LocalDlcPackage {
                dir_name: dir_name.to_owned(),
                package_id,
                store_id,
                display_name,
                path: dir,
            });
        }
    }
    out
}

fn resolve_mount_path(pkg_id: *const c_char) -> String {
    let gdir = lock_or_recover(runtime_state()).game_dir.clone();
    if !pkg_id.is_null() {
        if let Ok(req) = unsafe { CStr::from_ptr(pkg_id) }.to_str() {
            let trimmed = req.trim();
            if !trimmed.is_empty() {
                for dlc in discover_local_dlc(gdir.as_deref()) {
                    if dlc.package_id.eq_ignore_ascii_case(trimmed)
                        || dlc.store_id.eq_ignore_ascii_case(trimmed)
                        || dlc.dir_name.eq_ignore_ascii_case(trimmed)
                    {
                        return dlc.path.to_string_lossy().into_owned();
                    }
                }
            }
        }
    }
    gdir.map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| std::env::temp_dir().to_string_lossy().into_owned())
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XVersion {
    pub major: u16,
    pub minor: u16,
    pub build: u16,
    pub revision: u16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XSystemAnalyticsInfo {
    pub os_version: XVersion,
    pub hosting_os_version: XVersion,
    pub family: [c_char; 64],
    pub form: [c_char; 64],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XSystemRuntimeInfo {
    pub runtime_version: XVersion,
    pub available_version: XVersion,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XPackageInstallationProgress {
    pub total_bytes: u64,
    pub installed_bytes: u64,
    pub launch_bytes: u64,
    pub launchable: u8,
    pub completed: u8,
    pub reserved: [u8; 6],
}

fn copy_fixed_cstr<const N: usize>(src: &str) -> [c_char; N] {
    let mut out = [0 as c_char; N];
    let bytes = src.as_bytes();
    let count = bytes.len().min(N.saturating_sub(1));
    for (dst, b) in out.iter_mut().take(count).zip(bytes.iter().take(count)) {
        *dst = *b as c_char;
    }
    out
}

struct MountObj {
    path: String,
}

struct MonitorObj {
    completed: bool,
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageChangeChunkInstallOrder(
    _pkg_id: *const c_char,
    _chunk_count: u32,
    _chunk_ids: *const u32,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageCloseInstallationMonitorHandle(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<MonitorObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageCloseMountHandle(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<MountObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageCreateInstallationMonitor(
    _pkg_id: *const c_char,
    _selector_count: u32,
    _selectors: *const c_void,
    _min_interval_ms: u32,
    _queue: *mut c_void,
    out_monitor: *mut *mut c_void,
) -> i32 {
    if out_monitor.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_monitor = Box::into_raw(Box::new(MonitorObj { completed: true })).cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageEnumerateChunkAvailability(
    _pkg_id: *const c_char,
    _chunk_type: u32,
    _selector_count: u32,
    _selectors: *const c_void,
    _ctx: *mut c_void,
    _cb: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageEnumerateFeatures(
    _pkg_id: *const c_char,
    _ctx: *mut c_void,
    _cb: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageEnumeratePackages(
    kind: u32,
    _scope: u32,
    ctx: *mut c_void,
    cb: *mut c_void,
) -> i32 {
    if cb.is_null() {
        return KRAIT_STATUS_SUCCESS;
    }
    let func: XPackageEnumerationCallback = std::mem::transmute(cb);
    let version = XVersion {
        major: 1,
        minor: 0,
        build: 0,
        revision: 0,
    };
    let empty = CString::new("").unwrap_or_default();
    let publisher = CString::new("Krait").unwrap_or_default();
    if kind == 0 {
        let pid = CString::new(DEFAULT_PKG_ID).unwrap_or_default();
        let name = CString::new("KraitLocalGame").unwrap_or_default();
        let details = XPackageDetails {
            package_identifier: pid.as_ptr(),
            version,
            kind: 0,
            _pad0: 0,
            display_name: name.as_ptr(),
            description: empty.as_ptr(),
            publisher: publisher.as_ptr(),
            store_id: empty.as_ptr(),
            installing: 0,
            _pad1: [0; 7],
            index: 0,
            count: 1,
        };
        let _ = func(ctx, &details);
    } else if kind == 1 {
        let gdir = lock_or_recover(runtime_state()).game_dir.clone();
        let dlcs = discover_local_dlc(gdir.as_deref());
        let total = dlcs.len() as u32;
        for (idx, dlc) in dlcs.iter().enumerate() {
            let pid = CString::new(dlc.package_id.as_str()).unwrap_or_default();
            let name = CString::new(dlc.display_name.as_str()).unwrap_or_default();
            let sid = CString::new(dlc.store_id.as_str()).unwrap_or_default();
            let details = XPackageDetails {
                package_identifier: pid.as_ptr(),
                version,
                kind: 1,
                _pad0: 0,
                display_name: name.as_ptr(),
                description: empty.as_ptr(),
                publisher: publisher.as_ptr(),
                store_id: sid.as_ptr(),
                installing: 0,
                _pad1: [0; 7],
                index: idx as u32,
                count: total,
            };
            if func(ctx, &details) == 0 {
                break;
            }
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageEstimateDownloadSize(
    _pkg_id: *const c_char,
    _selector_count: u32,
    _selectors: *const c_void,
    download_size: *mut u64,
    should_confirm: *mut u8,
) -> i32 {
    if !download_size.is_null() {
        *download_size = 0;
    }
    if !should_confirm.is_null() {
        *should_confirm = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageFindChunkAvailability(
    _pkg_id: *const c_char,
    _selector_count: u32,
    _selectors: *const c_void,
    availability: *mut u32,
) -> i32 {
    if !availability.is_null() {
        *availability = 0; // Ready
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageGetCurrentProcessPackageIdentifier(
    buf_size: usize,
    buf: *mut c_char,
) -> i32 {
    copy_cstr_out(buf, buf_size, DEFAULT_PKG_ID, ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageGetInstallationProgress(
    monitor: *mut c_void,
    out_progress: *mut XPackageInstallationProgress,
) {
    if !monitor.is_null() && !out_progress.is_null() {
        let completed = u8::from((*monitor.cast::<MonitorObj>()).completed);
        *out_progress = XPackageInstallationProgress {
            total_bytes: 1_048_576,
            installed_bytes: 1_048_576,
            launch_bytes: 1_048_576,
            launchable: 1,
            completed,
            reserved: [0; 6],
        };
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageGetMountPathSize(
    mount_handle: *mut c_void,
    out_size: *mut usize,
) -> i32 {
    if mount_handle.is_null() || out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let m = &*mount_handle.cast::<MountObj>();
    *out_size = m.path.len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageGetMountPath(
    mount_handle: *mut c_void,
    path_size: usize,
    path: *mut c_char,
) -> i32 {
    if mount_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let m = &*mount_handle.cast::<MountObj>();
    copy_cstr_out(path, path_size, &m.path, ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageGetUserLocale(buf_size: usize, buf: *mut c_char) -> i32 {
    copy_cstr_out(buf, buf_size, "en-US", ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageGetWriteStats(stats: *mut u64) -> i32 {
    if stats.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    ptr::write_bytes(stats, 0, 4);
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageInstallChunks(
    pkg_id: *const c_char,
    selector_count: u32,
    selectors: *const c_void,
    min_interval_ms: u32,
    _suppress_confirm: u8,
    queue: *mut c_void,
    out_monitor: *mut *mut c_void,
) -> i32 {
    XPackageCreateInstallationMonitor(
        pkg_id,
        selector_count,
        selectors,
        min_interval_ms,
        queue,
        out_monitor,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageInstallChunksAsync(
    _pkg_id: *const c_char,
    _selector_count: u32,
    _selectors: *const c_void,
    _min_interval_ms: u32,
    _suppress_confirm: u8,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageInstallChunksResult(
    _async_blk: *mut KraitAsyncBlock,
    out_monitor: *mut *mut c_void,
) -> i32 {
    XPackageCreateInstallationMonitor(ptr::null(), 0, ptr::null(), 0, ptr::null_mut(), out_monitor)
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageIsPackagedProcess() -> u8 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageMountWithUiAsync(
    pkg_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let m = Box::into_raw(Box::new(MountObj {
        path: resolve_mount_path(pkg_id),
    }));
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, m.cast());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageMountWithUiResult(
    async_blk: *mut KraitAsyncBlock,
    out_mount: *mut *mut c_void,
) -> i32 {
    if async_blk.is_null() || out_mount.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_mount = if (*async_blk).result_ptr.is_null() {
        Box::into_raw(Box::new(MountObj {
            path: resolve_mount_path(ptr::null()),
        }))
        .cast()
    } else {
        let m = (*async_blk).result_ptr;
        (*async_blk).result_ptr = ptr::null_mut();
        m
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageRegisterInstallationProgressChanged(
    _monitor: *mut c_void,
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
pub unsafe extern "win64" fn XPackageUnregisterInstallationProgressChanged(
    _monitor: *mut c_void,
    token: u64,
    _wait: u8,
) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageRegisterPackageInstalled(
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
pub unsafe extern "win64" fn XPackageUnregisterPackageInstalled(token: u64, _wait: u8) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageUninstallChunks(
    _pkg_id: *const c_char,
    _selector_count: u32,
    _selectors: *const c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageUninstallPackage(_pkg_id: *const c_char) -> u8 {
    1
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageUninstallUWPInstance(_pkg_name: *const c_char) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XPackageUpdateInstallationMonitor(monitor: *mut c_void) -> u8 {
    u8::from(!monitor.is_null())
}

#[no_mangle]
pub unsafe extern "win64" fn XSystemGetAnalyticsInfo() -> XSystemAnalyticsInfo {
    let os_version = XVersion {
        major: 10,
        minor: 0,
        build: 22621,
        revision: 0,
    };
    XSystemAnalyticsInfo {
        os_version,
        hosting_os_version: os_version,
        family: copy_fixed_cstr("Windows.Desktop"),
        form: copy_fixed_cstr("Unknown"),
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XSystemGetAppSpecificDeviceId(
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    copy_cstr_out(buf, size, "KRAIT-DEVICE-0001", out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XSystemGetConsoleId(
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    copy_cstr_out(buf, size, "KRAIT-CONSOLE-0001", out_used)
}

pub unsafe extern "win64" fn XSystemGetDeviceType() -> u32 {
    1 // XSystemDeviceType::Pc
}

#[no_mangle]
pub unsafe extern "win64" fn XSystemGetRuntimeInfo() -> XSystemRuntimeInfo {
    let version = XVersion {
        major: 10,
        minor: 0,
        build: 22621,
        revision: 0,
    };
    XSystemRuntimeInfo {
        runtime_version: version,
        available_version: version,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XSystemGetXboxLiveSandboxId(
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    copy_cstr_out(buf, size, DEFAULT_SANDBOX, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XSystemHandleTrack(
    _track_fn: *mut c_void,
    _ctx: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSystemIsHandleValid(handle: *mut c_void) -> u8 {
    u8::from(!handle.is_null())
}

#[no_mangle]
pub unsafe extern "win64" fn XSystemIsRemoteConnectEnabled() -> u8 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XGameGetXboxTitleId(out_title_id: *mut u32) -> i32 {
    if out_title_id.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tid = std::env::var("KRAIT_TITLE_ID")
        .ok()
        .and_then(|s| {
            let trimmed = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"));
            if let Some(hex) = trimmed {
                u32::from_str_radix(hex, 16).ok()
            } else {
                s.parse::<u32>().ok()
            }
        })
        .unwrap_or(0x4B52_4149);
    *out_title_id = tid;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameEventWrite(
    _user: *mut c_void,
    _name: *const c_char,
    _dimensions: *const c_char,
    _measurements: *const c_char,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XLaunchGetLaunchUri(
    size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    copy_cstr_out(buf, size, "", out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn XLaunchNewGame(
    _exe_path: *const c_char,
    _args: *const c_char,
    _default_user: *mut c_void,
) {
}

#[no_mangle]
pub unsafe extern "win64" fn XLaunchRestartOnCrash(_args: *const c_char, _reserved: u32) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XLaunchUri(_user: *mut c_void, _uri: *const c_char) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XDisplayAcquireTimeoutDeferral(out_handle: *mut *mut c_void) -> i32 {
    if out_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_handle = 0x4453_5031_usize as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XDisplayCloseTimeoutDeferralHandle(_handle: *mut c_void) {}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct XDisplayHdrModeInfo {
    pub min_tone_map_luminance: f32,
    pub max_tone_map_luminance: f32,
    pub max_full_frame_tone_map_luminance: f32,
}

#[no_mangle]
pub unsafe extern "win64" fn XDisplayTryEnableHdrMode(
    out_result: *mut u32,
    out_limits: *mut u8,
) -> i32 {
    if !out_result.is_null() {
        *out_result = 0;
    }
    if !out_limits.is_null() {
        ptr::write_bytes(out_limits, 0, std::mem::size_of::<XDisplayHdrModeInfo>());
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XDisplayGetHdrMode(
    out_mode: *mut u32,
    out_limits: *mut XDisplayHdrModeInfo,
) -> i32 {
    if out_mode.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let hdr_on = std::env::var("KRAIT_HDR_ENABLED").is_ok_and(|v| v.trim() == "1");
    if hdr_on {
        *out_mode = 1;
        if !out_limits.is_null() {
            *out_limits = XDisplayHdrModeInfo {
                min_tone_map_luminance: 0.005,
                max_tone_map_luminance: 1000.0,
                max_full_frame_tone_map_luminance: 400.0,
            };
        }
    } else {
        *out_mode = 0;
        if !out_limits.is_null() {
            *out_limits = XDisplayHdrModeInfo::default();
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XSystemAllowFullDownloadBandwidth(enable: u8) -> i32 {
    lock_or_recover(runtime_state()).full_download_bandwidth = enable != 0;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XGameGetClientId(
    buf_size: usize,
    buf: *mut c_char,
    out_used: *mut usize,
) -> i32 {
    let cid = std::env::var("KRAIT_CLIENT_ID")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_CLIENT_ID.to_owned());
    copy_cstr_out(buf, buf_size, &cid, out_used)
}

// ============================================================================
// Process Lifetime Management (PLM) state machine & deferrals
// ============================================================================

pub const KRAIT_PLM_STATE_RUNNING: u32 = 0;
pub const KRAIT_PLM_STATE_CONSTRAINED: u32 = 1;
pub const KRAIT_PLM_STATE_SUSPENDING: u32 = 2;
pub const KRAIT_PLM_STATE_SUSPENDED: u32 = 3;
pub const KRAIT_PLM_STATE_RESUMING: u32 = 4;

pub type KraitPlmStateCallback = unsafe extern "win64" fn(state: u32, ctx: *mut c_void);

struct PlmState {
    current: u32,
    callbacks: Vec<(u64, usize, usize)>,
    deferrals: std::collections::HashSet<u64>,
}

fn plm_state() -> &'static std::sync::Mutex<PlmState> {
    static ST: std::sync::OnceLock<std::sync::Mutex<PlmState>> = std::sync::OnceLock::new();
    ST.get_or_init(|| {
        std::sync::Mutex::new(PlmState {
            current: KRAIT_PLM_STATE_RUNNING,
            callbacks: Vec::new(),
            deferrals: std::collections::HashSet::new(),
        })
    })
}

#[no_mangle]
pub unsafe extern "win64" fn KraitPlmRegisterStateCallback(
    callback: Option<KraitPlmStateCallback>,
    ctx: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    let (Some(cb), false) = (callback, out_token.is_null()) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let tok = alloc_token();
    lock_or_recover(plm_state())
        .callbacks
        .push((tok, cb as usize, ctx as usize));
    *out_token = tok;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitPlmUnregisterStateCallback(token: u64) -> i32 {
    let mut st = lock_or_recover(plm_state());
    let before = st.callbacks.len();
    st.callbacks.retain(|&(t, _, _)| t != token);
    if st.callbacks.len() < before {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitPlmTransitionState(new_state: u32) -> i32 {
    if new_state > KRAIT_PLM_STATE_RESUMING {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let snapshot: Vec<(usize, usize)> = {
        let mut st = lock_or_recover(plm_state());
        st.current = new_state;
        st.callbacks.iter().map(|&(_, f, c)| (f, c)).collect()
    };
    for (fp, ctx) in snapshot {
        let cb: KraitPlmStateCallback = std::mem::transmute(fp);
        cb(new_state, ctx as *mut c_void);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitPlmGetState() -> u32 {
    lock_or_recover(plm_state()).current
}

#[no_mangle]
pub unsafe extern "win64" fn KraitPlmAcquireDeferral(out_token: *mut u64) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let tok = alloc_token();
    lock_or_recover(plm_state()).deferrals.insert(tok);
    *out_token = tok;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitPlmCompleteDeferral(token: u64) -> i32 {
    if lock_or_recover(plm_state()).deferrals.remove(&token) {
        KRAIT_STATUS_SUCCESS
    } else {
        KRAIT_STATUS_INVALID_PARAMETER
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitPlmActiveDeferralCount() -> u32 {
    lock_or_recover(plm_state()).deferrals.len() as u32
}
