// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    complete_ok, cstr_to_string, load_kv_json, lock_or_recover, read_json_result,
    read_json_result_size, save_kv_json, write_json_result,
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
    let mut st = lock_or_recover(services_state());
    st.initialized = true;
    st.player_data = load_kv_json("playfab", "player_data.json");
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn PFServicesUninitializeAsync(async_blk: *mut KraitAsyncBlock) -> i32 {
    lock_or_recover(services_state()).initialized = false;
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
    let json = map_to_json(&lock_or_recover(services_state()).player_data);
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
        let mut st = lock_or_recover(services_state());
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
    let json = map_to_json(&lock_or_recover(services_state()).entity_objects);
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
        lock_or_recover(services_state())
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
    let st = lock_or_recover(services_ext_state());
    let items: Vec<String> = st
        .friends
        .iter()
        .map(|f| format!("{{\"FriendPlayFabId\":\"{}\"}}", crate::json_escape(f)))
        .collect();
    let json = format!("{{\"Friends\":[{}]}}", items.join(","));
    write_json_result(async_blk, &json)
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
    let st = lock_or_recover(services_ext_state());
    let mut keys: Vec<&String> = st.statistics.keys().collect();
    keys.sort();
    let pairs: Vec<String> = keys
        .into_iter()
        .map(|k| format!("\"{}\":{}", crate::json_escape(k), st.statistics[k]))
        .collect();
    let json = format!("{{\"Statistics\":{{{}}}}}", pairs.join(","));
    write_json_result(async_blk, &json)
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

// ============================================================================
// Extended PlayFab Unified SDK v2 namespaces
// ============================================================================

#[derive(Default)]
struct ServicesExtState {
    display_name: String,
    contact_email: String,
    xbox_linked: bool,
    profile_language: String,
    files: HashMap<String, String>,
    friends: Vec<String>,
    groups: HashMap<String, Vec<String>>,
    statistics: HashMap<String, i32>,
}

fn services_ext_state() -> &'static Mutex<ServicesExtState> {
    static ST: OnceLock<Mutex<ServicesExtState>> = OnceLock::new();
    ST.get_or_init(|| {
        Mutex::new(ServicesExtState {
            display_name: "KraitPlayer".to_owned(),
            profile_language: "en".to_owned(),
            ..ServicesExtState::default()
        })
    })
}

unsafe fn pf_status_result(async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

macro_rules! pf_json_endpoint {
    ($async_fn:ident, $size_fn:ident, $res_fn:ident, $json_expr:expr) => {
        #[no_mangle]
        pub unsafe extern "win64" fn $async_fn(
            _entity: *mut c_void,
            _request: *const c_void,
            async_blk: *mut KraitAsyncBlock,
        ) -> i32 {
            let payload: String = ($json_expr).to_owned();
            write_json_result(async_blk, &payload)
        }

        #[no_mangle]
        pub unsafe extern "win64" fn $size_fn(
            async_blk: *mut KraitAsyncBlock,
            out_size: *mut usize,
        ) -> i32 {
            read_json_result_size(async_blk, out_size)
        }

        #[no_mangle]
        pub unsafe extern "win64" fn $res_fn(
            async_blk: *mut KraitAsyncBlock,
            buf_size: usize,
            buf: *mut u8,
            out_used: *mut usize,
        ) -> i32 {
            read_json_result(async_blk, buf_size, buf, out_used)
        }
    };
}

macro_rules! pf_void_endpoint {
    ($async_fn:ident, $res_fn:ident) => {
        #[no_mangle]
        pub unsafe extern "win64" fn $async_fn(
            _entity: *mut c_void,
            _request: *const c_void,
            async_blk: *mut KraitAsyncBlock,
        ) -> i32 {
            complete_ok(async_blk, 0)
        }

        #[no_mangle]
        pub unsafe extern "win64" fn $res_fn(async_blk: *mut KraitAsyncBlock) -> i32 {
            pf_status_result(async_blk)
        }
    };
}

// AccountManagement
pf_json_endpoint!(
    PFAccountManagementClientGetAccountInfoAsync,
    PFAccountManagementClientGetAccountInfoGetResultSize,
    PFAccountManagementClientGetAccountInfoGetResult,
    {
        let st = lock_or_recover(services_ext_state());
        format!(
            "{{\"AccountInfo\":{{\"PlayFabId\":\"KRAIT0001\",\"TitleInfo\":{{\"DisplayName\":\"{}\"}},\"PrivateInfo\":{{\"Email\":\"{}\"}},\"XboxInfo\":{{\"Linked\":{}}}}}}}",
            crate::json_escape(&st.display_name),
            crate::json_escape(&st.contact_email),
            st.xbox_linked
        )
    }
);
#[no_mangle]
pub unsafe extern "win64" fn PFAccountManagementClientUpdateUserTitleDisplayNameAsync(
    _entity: *mut c_void,
    request: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    let mut st = lock_or_recover(services_ext_state());
    if !request.is_null() {
        let name = cstr_to_string(request);
        if !name.is_empty() {
            st.display_name = name;
        }
    }
    let json = format!(
        "{{\"DisplayName\":\"{}\"}}",
        crate::json_escape(&st.display_name)
    );
    write_json_result(async_blk, &json)
}
#[no_mangle]
pub unsafe extern "win64" fn PFAccountManagementClientUpdateUserTitleDisplayNameGetResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}
#[no_mangle]
pub unsafe extern "win64" fn PFAccountManagementClientUpdateUserTitleDisplayNameGetResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}
#[no_mangle]
pub unsafe extern "win64" fn PFAccountManagementClientAddOrUpdateContactEmailAsync(
    _entity: *mut c_void,
    email: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if !email.is_null() {
        lock_or_recover(services_ext_state()).contact_email = cstr_to_string(email);
    }
    complete_ok(async_blk, 0)
}
#[no_mangle]
pub unsafe extern "win64" fn PFAccountManagementClientAddOrUpdateContactEmailGetResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    pf_status_result(async_blk)
}
#[no_mangle]
pub unsafe extern "win64" fn PFAccountManagementClientLinkXboxAccountAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    lock_or_recover(services_ext_state()).xbox_linked = true;
    complete_ok(async_blk, 0)
}
#[no_mangle]
pub unsafe extern "win64" fn PFAccountManagementClientLinkXboxAccountGetResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    pf_status_result(async_blk)
}
#[no_mangle]
pub unsafe extern "win64" fn PFAccountManagementClientUnlinkXboxAccountAsync(
    _entity: *mut c_void,
    _request: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    lock_or_recover(services_ext_state()).xbox_linked = false;
    complete_ok(async_blk, 0)
}
#[no_mangle]
pub unsafe extern "win64" fn PFAccountManagementClientUnlinkXboxAccountGetResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    pf_status_result(async_blk)
}

// Data Files
pf_json_endpoint!(
    PFDataInitiateFileUploadsAsync,
    PFDataInitiateFileUploadsGetResultSize,
    PFDataInitiateFileUploadsGetResult,
    "{\"UploadDetails\":[],\"ProfileVersion\":1}"
);
pf_json_endpoint!(
    PFDataFinalizeFileUploadsAsync,
    PFDataFinalizeFileUploadsGetResultSize,
    PFDataFinalizeFileUploadsGetResult,
    "{\"Metadata\":{},\"ProfileVersion\":1}"
);
pf_json_endpoint!(
    PFDataGetFilesAsync,
    PFDataGetFilesGetResultSize,
    PFDataGetFilesGetResult,
    {
        let st = lock_or_recover(services_ext_state());
        format!(
            "{{\"Metadata\":{},\"ProfileVersion\":1}}",
            map_to_json(&st.files)
        )
    }
);
pf_json_endpoint!(
    PFDataDeleteFilesAsync,
    PFDataDeleteFilesGetResultSize,
    PFDataDeleteFilesGetResult,
    "{\"ProfileVersion\":1}"
);

// Economy / Inventory / Catalog
pf_json_endpoint!(
    PFInventoryAddInventoryItemsAsync,
    PFInventoryAddInventoryItemsGetResultSize,
    PFInventoryAddInventoryItemsGetResult,
    "{\"TransactionIds\":[\"local-tx\"]}"
);
pf_json_endpoint!(
    PFInventorySubtractInventoryItemsAsync,
    PFInventorySubtractInventoryItemsGetResultSize,
    PFInventorySubtractInventoryItemsGetResult,
    "{\"TransactionIds\":[\"local-tx\"]}"
);
pf_json_endpoint!(
    PFInventoryDeleteInventoryItemsAsync,
    PFInventoryDeleteInventoryItemsGetResultSize,
    PFInventoryDeleteInventoryItemsGetResult,
    "{\"TransactionIds\":[\"local-tx\"]}"
);
pf_json_endpoint!(
    PFInventoryPurchaseInventoryItemsAsync,
    PFInventoryPurchaseInventoryItemsGetResultSize,
    PFInventoryPurchaseInventoryItemsGetResult,
    "{\"TransactionIds\":[\"local-tx\"]}"
);
pf_json_endpoint!(
    PFCatalogGetItemsAsync,
    PFCatalogGetItemsGetResultSize,
    PFCatalogGetItemsGetResult,
    "{\"Items\":[]}"
);
pf_json_endpoint!(
    PFCatalogGetItemAsync,
    PFCatalogGetItemGetResultSize,
    PFCatalogGetItemGetResult,
    "{\"Item\":null}"
);

// Friends
#[no_mangle]
pub unsafe extern "win64" fn PFFriendsClientAddFriendAsync(
    _entity: *mut c_void,
    friend_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if !friend_id.is_null() {
        let fid = cstr_to_string(friend_id);
        let mut st = lock_or_recover(services_ext_state());
        if !fid.is_empty() && !st.friends.contains(&fid) {
            st.friends.push(fid);
        }
    }
    write_json_result(async_blk, "{\"Created\":true}")
}
#[no_mangle]
pub unsafe extern "win64" fn PFFriendsClientAddFriendGetResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}
#[no_mangle]
pub unsafe extern "win64" fn PFFriendsClientAddFriendGetResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}
#[no_mangle]
pub unsafe extern "win64" fn PFFriendsClientRemoveFriendAsync(
    _entity: *mut c_void,
    friend_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if !friend_id.is_null() {
        let fid = cstr_to_string(friend_id);
        lock_or_recover(services_ext_state())
            .friends
            .retain(|f| f != &fid);
    }
    complete_ok(async_blk, 0)
}
#[no_mangle]
pub unsafe extern "win64" fn PFFriendsClientRemoveFriendGetResult(
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    pf_status_result(async_blk)
}

// Groups
#[no_mangle]
pub unsafe extern "win64" fn PFGroupsCreateGroupAsync(
    _entity: *mut c_void,
    group_name: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    let gname = if group_name.is_null() {
        "local-group".to_owned()
    } else {
        cstr_to_string(group_name)
    };
    let mut st = lock_or_recover(services_ext_state());
    st.groups.entry(gname.clone()).or_default();
    let json = format!(
        "{{\"GroupName\":\"{}\",\"Group\":{{\"Id\":\"{}\",\"Type\":\"group\"}}}}",
        crate::json_escape(&gname),
        crate::json_escape(&gname)
    );
    write_json_result(async_blk, &json)
}
#[no_mangle]
pub unsafe extern "win64" fn PFGroupsCreateGroupGetResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}
#[no_mangle]
pub unsafe extern "win64" fn PFGroupsCreateGroupGetResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}
#[no_mangle]
pub unsafe extern "win64" fn PFGroupsDeleteGroupAsync(
    _entity: *mut c_void,
    group_name: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if !group_name.is_null() {
        lock_or_recover(services_ext_state())
            .groups
            .remove(&cstr_to_string(group_name));
    }
    complete_ok(async_blk, 0)
}
#[no_mangle]
pub unsafe extern "win64" fn PFGroupsDeleteGroupGetResult(async_blk: *mut KraitAsyncBlock) -> i32 {
    pf_status_result(async_blk)
}
pf_json_endpoint!(
    PFGroupsGetGroupAsync,
    PFGroupsGetGroupGetResultSize,
    PFGroupsGetGroupGetResult,
    "{\"GroupName\":\"local-group\",\"Group\":{\"Id\":\"local-group\",\"Type\":\"group\"}}"
);
pf_json_endpoint!(
    PFGroupsListMembershipAsync,
    PFGroupsListMembershipGetResultSize,
    PFGroupsListMembershipGetResult,
    {
        let st = lock_or_recover(services_ext_state());
        let mut keys: Vec<&String> = st.groups.keys().collect();
        keys.sort();
        let entries: Vec<String> = keys
            .into_iter()
            .map(|k| {
                format!(
                    "{{\"GroupName\":\"{}\",\"Group\":{{\"Id\":\"{}\",\"Type\":\"group\"}}}}",
                    crate::json_escape(k),
                    crate::json_escape(k)
                )
            })
            .collect();
        format!("{{\"Groups\":[{}]}}", entries.join(","))
    }
);
pf_json_endpoint!(
    PFGroupsListGroupMembersAsync,
    PFGroupsListGroupMembersGetResultSize,
    PFGroupsListGroupMembersGetResult,
    "{\"Members\":[]}"
);
pf_void_endpoint!(PFGroupsAddMembersAsync, PFGroupsAddMembersGetResult);
pf_void_endpoint!(PFGroupsRemoveMembersAsync, PFGroupsRemoveMembersGetResult);

// Statistics & Leaderboards
#[no_mangle]
pub unsafe extern "win64" fn PFStatisticsUpdateStatisticsAsync(
    _entity: *mut c_void,
    name: *const c_char,
    value: i32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if !name.is_null() {
        lock_or_recover(services_ext_state())
            .statistics
            .insert(cstr_to_string(name), value);
    }
    write_json_result(async_blk, "{\"ColumnDetails\":{}}")
}
#[no_mangle]
pub unsafe extern "win64" fn PFStatisticsUpdateStatisticsGetResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}
#[no_mangle]
pub unsafe extern "win64" fn PFStatisticsUpdateStatisticsGetResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}
#[no_mangle]
pub unsafe extern "win64" fn PFStatisticsDeleteStatisticsAsync(
    _entity: *mut c_void,
    name: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if !name.is_null() {
        lock_or_recover(services_ext_state())
            .statistics
            .remove(&cstr_to_string(name));
    }
    write_json_result(async_blk, "{}")
}
#[no_mangle]
pub unsafe extern "win64" fn PFStatisticsDeleteStatisticsGetResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}
#[no_mangle]
pub unsafe extern "win64" fn PFStatisticsDeleteStatisticsGetResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}
pf_json_endpoint!(
    PFLeaderboardsGetLeaderboardAroundEntityAsync,
    PFLeaderboardsGetLeaderboardAroundEntityGetResultSize,
    PFLeaderboardsGetLeaderboardAroundEntityGetResult,
    "{\"Rankings\":[]}"
);
pf_json_endpoint!(
    PFLeaderboardsGetFriendLeaderboardForEntityAsync,
    PFLeaderboardsGetFriendLeaderboardForEntityGetResultSize,
    PFLeaderboardsGetFriendLeaderboardForEntityGetResult,
    "{\"Rankings\":[]}"
);

// TitleData / PlayerData / Profiles
pf_json_endpoint!(
    PFTitleDataManagementClientGetTimeAsync,
    PFTitleDataManagementClientGetTimeGetResultSize,
    PFTitleDataManagementClientGetTimeGetResult,
    "{\"Time\":\"2027-01-01T00:00:00Z\"}"
);
pf_json_endpoint!(
    PFPlayerDataManagementClientGetUserReadOnlyDataAsync,
    PFPlayerDataManagementClientGetUserReadOnlyDataGetResultSize,
    PFPlayerDataManagementClientGetUserReadOnlyDataGetResult,
    "{\"Data\":{}}"
);
pf_json_endpoint!(
    PFPlayerDataManagementClientGetUserPublisherDataAsync,
    PFPlayerDataManagementClientGetUserPublisherDataGetResultSize,
    PFPlayerDataManagementClientGetUserPublisherDataGetResult,
    "{\"Data\":{}}"
);
pf_json_endpoint!(
    PFProfilesGetProfilesAsync,
    PFProfilesGetProfilesGetResultSize,
    PFProfilesGetProfilesGetResult,
    {
        let st = lock_or_recover(services_ext_state());
        format!(
            "{{\"Profiles\":[{{\"DisplayName\":\"{}\",\"Language\":\"{}\"}}]}}",
            crate::json_escape(&st.display_name),
            crate::json_escape(&st.profile_language)
        )
    }
);
#[no_mangle]
pub unsafe extern "win64" fn PFProfilesSetProfileLanguageAsync(
    _entity: *mut c_void,
    lang: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if !lang.is_null() {
        lock_or_recover(services_ext_state()).profile_language = cstr_to_string(lang);
    }
    write_json_result(async_blk, "{\"OperationResult\":\"Success\"}")
}
#[no_mangle]
pub unsafe extern "win64" fn PFProfilesSetProfileLanguageGetResultSize(
    async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    read_json_result_size(async_blk, out_size)
}
#[no_mangle]
pub unsafe extern "win64" fn PFProfilesSetProfileLanguageGetResult(
    async_blk: *mut KraitAsyncBlock,
    buf_size: usize,
    buf: *mut u8,
    out_used: *mut usize,
) -> i32 {
    read_json_result(async_blk, buf_size, buf, out_used)
}

// MultiplayerServer / Segments / Localization / PushNotifications / PlatformSpecific / Experiments
pf_json_endpoint!(
    PFMultiplayerServerListQosServersForTitleAsync,
    PFMultiplayerServerListQosServersForTitleGetResultSize,
    PFMultiplayerServerListQosServersForTitleGetResult,
    "{\"QosServers\":[{\"Region\":\"EastUs\",\"ServerUrl\":\"qos.local.example.org\"}]}"
);
pf_json_endpoint!(
    PFMultiplayerServerRequestMultiplayerServerAsync,
    PFMultiplayerServerRequestMultiplayerServerGetResultSize,
    PFMultiplayerServerRequestMultiplayerServerGetResult,
    "{\"IPV4Address\":\"127.0.0.1\",\"Ports\":[]}"
);
pf_json_endpoint!(
    PFSegmentsClientGetPlayerSegmentsAsync,
    PFSegmentsClientGetPlayerSegmentsGetResultSize,
    PFSegmentsClientGetPlayerSegmentsGetResult,
    "{\"Segments\":[]}"
);
pf_json_endpoint!(
    PFLocalizationGetLanguageListAsync,
    PFLocalizationGetLanguageListGetResultSize,
    PFLocalizationGetLanguageListGetResult,
    "{\"LanguageList\":[\"en\",\"zh-Hans\",\"zh-Hant\"]}"
);
pf_void_endpoint!(
    PFPushNotificationsClientSendPushNotificationAsync,
    PFPushNotificationsClientSendPushNotificationGetResult
);
pf_json_endpoint!(
    PFPlatformSpecificClientConsumeMicrosoftStoreEntitlementsAsync,
    PFPlatformSpecificClientConsumeMicrosoftStoreEntitlementsGetResultSize,
    PFPlatformSpecificClientConsumeMicrosoftStoreEntitlementsGetResult,
    "{\"Items\":[]}"
);
pf_json_endpoint!(
    PFExperimentsClientGetTreatmentAssignmentAsync,
    PFExperimentsClientGetTreatmentAssignmentGetResultSize,
    PFExperimentsClientGetTreatmentAssignmentGetResult,
    "{\"TreatmentAssignment\":{\"Variables\":[],\"Variants\":[]}}"
);
