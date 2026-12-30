// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    complete_ok, cstr_to_string, load_kv_json, read_json_result, read_json_result_size,
    save_kv_json, write_json_result,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use krait_xgameruntime::KraitAsyncBlock;
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::sync::{Mutex, OnceLock};

struct ServicesState {
    initialized: bool,
    player_data: HashMap<String, String>,
    entity_objects: HashMap<String, String>,
}

fn services_state() -> &'static Mutex<ServicesState> {
    static ST: OnceLock<Mutex<ServicesState>> = OnceLock::new();
    ST.get_or_init(|| {
        Mutex::new(ServicesState {
            initialized: false,
            player_data: HashMap::new(),
            entity_objects: HashMap::new(),
        })
    })
}

fn map_to_json(map: &HashMap<String, String>) -> String {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    let mut out = String::from("{");
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "\"{}\":\"{}\"",
            crate::json_escape(k),
            crate::json_escape(&map[*k])
        ));
    }
    out.push('}');
    out
}

#[no_mangle]
pub unsafe extern "win64" fn PFServicesInitialize(_queue: *mut c_void) -> i32 {
    let mut st = services_state().lock().unwrap();
    st.initialized = true;
    st.player_data = load_kv_json("playfab", "player_data.json");
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFServicesUninitializeAsync(async_blk: *mut KraitAsyncBlock) -> i32 {
    services_state().lock().unwrap().initialized = false;
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFServicesUninitializeResult(async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn PFTitleDataManagementClientGetTitleDataAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    write_json_result(async_blk, "{\"Data\":{}}")
}

#[no_mangle]
pub unsafe extern "win64" fn PFTitleDataManagementClientGetTitleDataResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFTitleDataManagementClientGetTitleDataResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn PFPlayerDataManagementClientGetUserDataAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    let json = map_to_json(&services_state().lock().unwrap().player_data);
    write_json_result(async_blk, &json)
}

#[no_mangle]
pub unsafe extern "win64" fn PFPlayerDataManagementClientGetUserDataResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFPlayerDataManagementClientGetUserDataResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn PFPlayerDataManagementClientUpdateUserDataAsync(
    _entity: *mut c_void,
    key: *const c_char,
    value: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if !key.is_null() {
        let mut st = services_state().lock().unwrap();
        st.player_data
            .insert(cstr_to_string(key), cstr_to_string(value));
        save_kv_json("playfab", "player_data.json", &st.player_data);
    }
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFPlayerDataManagementClientUpdateUserDataResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn PFDataGetObjectsAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    let json = map_to_json(&services_state().lock().unwrap().entity_objects);
    write_json_result(async_blk, &json)
}

#[no_mangle]
pub unsafe extern "win64" fn PFDataGetObjectsResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFDataGetObjectsResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn PFDataSetObjectsAsync(
    _entity: *mut c_void,
    name: *const c_char,
    json_value: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if !name.is_null() {
        services_state()
            .lock()
            .unwrap()
            .entity_objects
            .insert(cstr_to_string(name), cstr_to_string(json_value));
    }
    complete_ok(async_blk, 0)
}

#[no_mangle]
pub unsafe extern "win64" fn PFDataSetObjectsResult(async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn PFProfilesGetProfileAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    write_json_result(async_blk, "{\"DisplayName\":\"KraitPlayer\"}")
}

#[no_mangle]
pub unsafe extern "win64" fn PFProfilesGetProfileResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFProfilesGetProfileResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn PFInventoryGetInventoryItemsAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    write_json_result(async_blk, "{\"Items\":[]}")
}

#[no_mangle]
pub unsafe extern "win64" fn PFInventoryGetInventoryItemsResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFInventoryGetInventoryItemsResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn PFCatalogSearchItemsAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    write_json_result(async_blk, "{\"Items\":[]}")
}

#[no_mangle]
pub unsafe extern "win64" fn PFCatalogSearchItemsResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFCatalogSearchItemsResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn PFFriendsClientGetFriendsListAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    write_json_result(async_blk, "{\"Friends\":[]}")
}

#[no_mangle]
pub unsafe extern "win64" fn PFFriendsClientGetFriendsListResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFFriendsClientGetFriendsListResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn PFStatisticsGetStatisticsAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    write_json_result(async_blk, "{\"Statistics\":{}}")
}

#[no_mangle]
pub unsafe extern "win64" fn PFStatisticsGetStatisticsResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFStatisticsGetStatisticsResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn PFLeaderboardsGetLeaderboardAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    write_json_result(async_blk, "{\"Rankings\":[]}")
}

#[no_mangle]
pub unsafe extern "win64" fn PFLeaderboardsGetLeaderboardResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFLeaderboardsGetLeaderboardResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}

#[no_mangle]
pub unsafe extern "win64" fn PFCloudScriptExecuteEntityCloudScriptAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    write_json_result(async_blk, "{\"FunctionResult\":null}")
}

#[no_mangle]
pub unsafe extern "win64" fn PFCloudScriptExecuteEntityCloudScriptResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}

#[no_mangle]
pub unsafe extern "win64" fn PFCloudScriptExecuteEntityCloudScriptResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}
