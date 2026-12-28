// SPDX-License-Identifier: GPL-3.0-only

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use krait_playfab::*;
use krait_xgameruntime::KraitAsyncBlock;
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::ptr;
use std::sync::{Mutex, MutexGuard};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn lock_global() -> MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn setup_env(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("krait_pf_{}_{}", std::process::id(), tag));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("save")).unwrap();
    std::env::set_var("KRAIT_SAVE_DIR", dir.join("save"));
    dir
}

unsafe extern "win64" fn test_alloc(size: usize, _ty: u32) -> *mut c_void {
    let layout = std::alloc::Layout::from_size_align(size.max(1), 8).unwrap();
    std::alloc::alloc(layout).cast()
}

unsafe extern "win64" fn test_free(p: *mut c_void, _ty: u32) {
    if !p.is_null() {
        let layout = std::alloc::Layout::from_size_align(1, 8).unwrap();
        std::alloc::dealloc(p.cast(), layout);
    }
}

#[test]
fn test_pf_core_lifecycle_config_and_trace() {
    let _g = lock_global();
    unsafe {
        assert_eq!(PFInitialize(ptr::null_mut()), KRAIT_STATUS_SUCCESS);
        assert_eq!(PFMemIsUsingCustomMemoryFunctions(), 0);
        assert_eq!(
            PFMemSetFunctions(Some(test_alloc), Some(test_free)),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(PFMemIsUsingCustomMemoryFunctions(), 1);
        let mut a = None;
        let mut f = None;
        assert_eq!(PFMemGetFunctions(&mut a, &mut f), KRAIT_STATUS_SUCCESS);
        assert!(a.is_some() && f.is_some());
        assert_eq!(PFMemSetFunctions(None, None), KRAIT_STATUS_SUCCESS);

        let ep = CString::new("https://pf.example.org").unwrap();
        let tid = CString::new("ABCD1").unwrap();
        let mut cfg: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFServiceConfigCreateHandle(ep.as_ptr(), tid.as_ptr(), &mut cfg),
            KRAIT_STATUS_SUCCESS
        );
        let mut dup: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFServiceConfigDuplicateHandle(cfg, &mut dup),
            KRAIT_STATUS_SUCCESS
        );

        let mut sz = 0usize;
        let mut used = 0usize;
        assert_eq!(
            PFServiceConfigGetAPIEndpointSize(dup, &mut sz),
            KRAIT_STATUS_SUCCESS
        );
        let mut buf = vec![0 as c_char; sz];
        assert_eq!(
            PFServiceConfigGetAPIEndpoint(dup, sz, buf.as_mut_ptr(), &mut used),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            CStr::from_ptr(buf.as_ptr()).to_str().unwrap(),
            "https://pf.example.org"
        );

        assert_eq!(
            PFServiceConfigGetTitleIdSize(dup, &mut sz),
            KRAIT_STATUS_SUCCESS
        );
        let mut tbuf = vec![0 as c_char; sz];
        assert_eq!(
            PFServiceConfigGetTitleId(dup, sz, tbuf.as_mut_ptr(), &mut used),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(CStr::from_ptr(tbuf.as_ptr()).to_str().unwrap(), "ABCD1");

        PFTraceSetTraceLevel(3);
        assert_eq!(PFTraceGetTraceLevel(), 3);
        assert_eq!(PFTraceEnableTraceToFile(ptr::null()), KRAIT_STATUS_SUCCESS);

        PFServiceConfigCloseHandle(dup);
        PFServiceConfigCloseHandle(cfg);
        let mut blk = KraitAsyncBlock::default();
        assert_eq!(PFUninitializeAsync(&mut blk), KRAIT_STATUS_SUCCESS);
        assert_eq!(PFUninitializeResult(&mut blk), KRAIT_STATUS_SUCCESS);
    }
}

#[test]
fn test_pf_core_auth_entity_and_telemetry() {
    let _g = lock_global();
    unsafe {
        assert_eq!(PFInitialize(ptr::null_mut()), KRAIT_STATUS_SUCCESS);
        let mut blk = KraitAsyncBlock::default();
        let mut ent: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFAuthenticationLoginWithXUserAsync(ptr::null_mut(), ptr::null(), &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFAuthenticationLoginWithXUserResult(&mut blk, &mut ent),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFAuthenticationReLoginWithXUserAsync(ent, ptr::null(), &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFAuthenticationReLoginWithXUserResult(&mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFAuthenticationValidateEntityTokenAsync(ent, ptr::null(), &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFAuthenticationValidateEntityTokenResult(&mut blk),
            KRAIT_STATUS_SUCCESS
        );

        let mut sz = 0usize;
        let mut used = 0usize;
        assert_eq!(
            PFEntityGetEntityTokenAsync(ent, &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFEntityGetEntityTokenResultSize(&mut blk, &mut sz),
            KRAIT_STATUS_SUCCESS
        );
        let mut tok = vec![0 as c_char; sz];
        assert_eq!(
            PFEntityGetEntityTokenResult(&mut blk, sz, tok.as_mut_ptr(), &mut used),
            KRAIT_STATUS_SUCCESS
        );
        assert!(CStr::from_ptr(tok.as_ptr())
            .to_str()
            .unwrap()
            .contains("offline"));

        assert_eq!(PFEntityGetEntityKeySize(ent, &mut sz), KRAIT_STATUS_SUCCESS);
        let mut kbuf = vec![0 as c_char; sz];
        assert_eq!(
            PFEntityGetEntityKey(ent, sz, kbuf.as_mut_ptr(), &mut used),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFEntityGetAPIEndpointSize(ent, &mut sz),
            KRAIT_STATUS_SUCCESS
        );
        let mut ebuf = vec![0 as c_char; sz];
        assert_eq!(
            PFEntityGetAPIEndpoint(ent, sz, ebuf.as_mut_ptr(), &mut used),
            KRAIT_STATUS_SUCCESS
        );

        let mut t1 = 0u64;
        let mut t2 = 0u64;
        assert_eq!(
            PFEntityRegisterTokenExpiredEventHandler(
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut t1
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFEntityRegisterTokenRefreshedEventHandler(
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut t2
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(PFEntityUnregisterTokenExpiredEventHandler(t1), 1);
        assert_eq!(PFEntityUnregisterTokenRefreshedEventHandler(t2), 1);

        let mut pipe: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFEventPipelineCreateTelemetryPipelineHandleWithEntity(ent, ptr::null_mut(), &mut pipe),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFEventPipelineEmitEvent(pipe, ptr::null(), ptr::null(), ptr::null()),
            KRAIT_STATUS_SUCCESS
        );
        PFEventPipelineCloseHandle(pipe);

        let mut lu: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFLocalUserCreateHandleWithXboxUser(
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut lu
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut lu_ent: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFLocalUserGetEntityHandle(lu, &mut lu_ent),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFLocalUserTryLoginAsync(lu, 1, &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        let mut login_ent: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFLocalUserTryLoginResult(&mut blk, &mut login_ent),
            KRAIT_STATUS_SUCCESS
        );
        PFEntityCloseHandle(login_ent);
        PFEntityCloseHandle(lu_ent);
        PFLocalUserCloseHandle(lu);
        PFEntityCloseHandle(ent);
    }
}

#[test]
fn test_pf_services_persistent_data_and_queries() {
    let _g = lock_global();
    let dir = setup_env("svc");
    unsafe {
        assert_eq!(PFServicesInitialize(ptr::null_mut()), KRAIT_STATUS_SUCCESS);
        let mut blk = KraitAsyncBlock::default();
        let k = CString::new("difficulty").unwrap();
        let v = CString::new("hard").unwrap();
        assert_eq!(
            PFPlayerDataManagementClientUpdateUserDataAsync(
                ptr::null_mut(),
                k.as_ptr(),
                v.as_ptr(),
                &mut blk
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFPlayerDataManagementClientUpdateUserDataResult(&mut blk),
            KRAIT_STATUS_SUCCESS
        );

        assert_eq!(
            PFPlayerDataManagementClientGetUserDataAsync(ptr::null_mut(), ptr::null(), &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        let mut sz = 0usize;
        let mut used = 0usize;
        assert_eq!(
            PFPlayerDataManagementClientGetUserDataResultSize(&mut blk, &mut sz),
            KRAIT_STATUS_SUCCESS
        );
        let mut buf = vec![0u8; sz];
        assert_eq!(
            PFPlayerDataManagementClientGetUserDataResult(
                &mut blk,
                sz,
                buf.as_mut_ptr(),
                &mut used
            ),
            KRAIT_STATUS_SUCCESS
        );
        let json = CStr::from_ptr(buf.as_ptr().cast()).to_str().unwrap();
        assert!(json.contains("\"difficulty\":\"hard\""));

        assert_eq!(
            PFDataSetObjectsAsync(ptr::null_mut(), k.as_ptr(), v.as_ptr(), &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(PFDataSetObjectsResult(&mut blk), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            PFDataGetObjectsAsync(ptr::null_mut(), ptr::null(), &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFDataGetObjectsResultSize(&mut blk, &mut sz),
            KRAIT_STATUS_SUCCESS
        );
        let mut obuf = vec![0u8; sz];
        assert_eq!(
            PFDataGetObjectsResult(&mut blk, sz, obuf.as_mut_ptr(), &mut used),
            KRAIT_STATUS_SUCCESS
        );

        for f in [
            PFTitleDataManagementClientGetTitleDataAsync,
            PFProfilesGetProfileAsync,
            PFInventoryGetInventoryItemsAsync,
            PFCatalogSearchItemsAsync,
            PFFriendsClientGetFriendsListAsync,
            PFStatisticsGetStatisticsAsync,
            PFLeaderboardsGetLeaderboardAsync,
            PFCloudScriptExecuteEntityCloudScriptAsync,
        ] {
            assert_eq!(
                f(ptr::null_mut(), ptr::null(), &mut blk),
                KRAIT_STATUS_SUCCESS
            );
        }
        assert_eq!(PFServicesUninitializeAsync(&mut blk), KRAIT_STATUS_SUCCESS);
        assert_eq!(PFServicesUninitializeResult(&mut blk), KRAIT_STATUS_SUCCESS);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pf_gamesave_folder_quota_and_reset() {
    let _g = lock_global();
    let dir = setup_env("gs");
    unsafe {
        assert_eq!(PFGameSaveFilesInitialize(ptr::null()), KRAIT_STATUS_SUCCESS);
        let mut blk = KraitAsyncBlock::default();
        assert_eq!(
            PFGameSaveFilesAddUserWithUiAsync(ptr::null_mut(), 0, &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesAddUserWithUiResult(&mut blk),
            KRAIT_STATUS_SUCCESS
        );

        let mut sz = 0usize;
        let mut used = 0usize;
        assert_eq!(
            PFGameSaveFilesGetFolderSize(ptr::null_mut(), &mut sz),
            KRAIT_STATUS_SUCCESS
        );
        let mut fbuf = vec![0 as c_char; sz];
        assert_eq!(
            PFGameSaveFilesGetFolder(ptr::null_mut(), sz, fbuf.as_mut_ptr(), &mut used),
            KRAIT_STATUS_SUCCESS
        );
        let folder = CStr::from_ptr(fbuf.as_ptr()).to_str().unwrap();
        assert!(!folder.is_empty());

        let mut quota = 0i64;
        assert_eq!(
            PFGameSaveFilesGetRemainingQuota(ptr::null_mut(), &mut quota),
            KRAIT_STATUS_SUCCESS
        );
        assert!(quota > 0);
        let mut cloud = 1u8;
        assert_eq!(
            PFGameSaveFilesIsConnectedToCloud(ptr::null_mut(), &mut cloud),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(cloud, 0);

        assert_eq!(
            PFGameSaveFilesUploadWithUiAsync(ptr::null_mut(), 0, &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesUploadWithUiResult(&mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesSetUiCallbacks(ptr::null()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesSetUiProgressResponse(ptr::null_mut(), 0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesSetUiSyncFailedResponse(ptr::null_mut(), 0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesSetUiActiveDeviceContentionResponse(ptr::null_mut(), 0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesSetUiConflictResponse(ptr::null_mut(), 0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesSetUiOutOfStorageResponse(ptr::null_mut(), 0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesSetActiveDeviceChangedCallback(
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesResetCloudAsync(ptr::null_mut(), &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesResetCloudResult(&mut blk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGameSaveFilesUninitializeAsync(&mut blk),
            KRAIT_STATUS_SUCCESS
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pf_multiplayer_lobbies_and_matchmaking() {
    let _g = lock_global();
    unsafe {
        let mut mp: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFMultiplayerInitialize(ptr::null(), &mut mp),
            KRAIT_STATUS_SUCCESS
        );
        let mut lobby: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFMultiplayerCreateAndJoinLobby(
                mp,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                &mut lobby
            ),
            KRAIT_STATUS_SUCCESS
        );

        let mut sc_count = 0u32;
        let mut sc_arr: *const *const c_void = ptr::null();
        assert_eq!(
            PFMultiplayerStartProcessingLobbyStateChanges(mp, &mut sc_count, &mut sc_arr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(sc_count, 1);
        assert_eq!(
            PFMultiplayerFinishProcessingLobbyStateChanges(mp, sc_count, sc_arr),
            KRAIT_STATUS_SUCCESS
        );

        let mut id: *const c_char = ptr::null();
        assert_eq!(PFLobbyGetLobbyId(lobby, &mut id), KRAIT_STATUS_SUCCESS);
        assert_eq!(CStr::from_ptr(id).to_str().unwrap(), "krait-lobby-0001");
        let k = CString::new("map").unwrap();
        let v = CString::new("arena").unwrap();
        assert_eq!(
            PFLobbyPostUpdate(lobby, k.as_ptr(), v.as_ptr(), ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        let mut got: *const c_char = ptr::null();
        assert_eq!(
            PFLobbyGetLobbyProperty(lobby, k.as_ptr(), &mut got),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(CStr::from_ptr(got).to_str().unwrap(), "arena");

        let mut mcnt = 0u32;
        assert_eq!(
            PFLobbyGetMembers(lobby, &mut mcnt, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(mcnt, 1);
        let m2 = CString::new("peer2").unwrap();
        assert_eq!(
            PFLobbyAddMember(lobby, m2.as_ptr(), ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFLobbyGetMembers(lobby, &mut mcnt, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(mcnt, 2);
        assert_eq!(
            PFLobbyForceRemoveMember(lobby, m2.as_ptr(), 0, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFLobbyLeave(lobby, ptr::null(), ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );

        let mut ticket: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFMultiplayerCreateMatchmakingTicket(
                mp,
                0,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                &mut ticket
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut status = 0u32;
        assert_eq!(
            PFMatchmakingTicketGetStatus(ticket, &mut status),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(status, 3);
        assert_eq!(PFMatchmakingTicketCancel(ticket), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            PFMatchmakingTicketGetStatus(ticket, &mut status),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(status, 4);
        PFMatchmakingTicketCloseHandle(ticket);
        assert_eq!(PFMultiplayerUninitialize(mp), KRAIT_STATUS_SUCCESS);
    }
}

#[test]
fn test_party_and_party_xbl() {
    let _g = lock_global();
    unsafe {
        let mut h: *mut c_void = ptr::null_mut();
        assert_eq!(PartyInitialize(ptr::null(), &mut h), KRAIT_STATUS_SUCCESS);
        assert_eq!(PartySetOption(ptr::null(), 1, 42), KRAIT_STATUS_SUCCESS);
        let mut ov = 0u64;
        assert_eq!(
            PartyGetOption(ptr::null(), 1, &mut ov),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(ov, 42);

        let eid = CString::new("player1").unwrap();
        let mut lu: *mut c_void = ptr::null_mut();
        assert_eq!(
            PartyCreateLocalUser(h, eid.as_ptr(), ptr::null(), &mut lu),
            KRAIT_STATUS_SUCCESS
        );
        let mut net: *mut c_void = ptr::null_mut();
        let mut desc: *const c_char = ptr::null();
        assert_eq!(
            PartyCreateNewNetwork(
                h,
                lu,
                ptr::null(),
                0,
                ptr::null(),
                ptr::null_mut(),
                &mut desc,
                &mut net
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut sbuf = [0 as c_char; 64];
        assert_eq!(
            PartySerializeNetworkDescriptor(desc, sbuf.as_mut_ptr(), 64),
            KRAIT_STATUS_SUCCESS
        );

        let mut ep: *mut c_void = ptr::null_mut();
        assert_eq!(
            PartyNetworkCreateEndpoint(
                net,
                lu,
                0,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                &mut ep
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut uid = 0u16;
        assert_eq!(
            PartyEndpointGetUniqueIdentifier(ep, &mut uid),
            KRAIT_STATUS_SUCCESS
        );
        assert!(uid > 0);
        assert_eq!(
            PartyEndpointSendMessage(ep, 0, ptr::null(), 0, 0, ptr::null(), ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );

        let mut dev: *mut c_void = ptr::null_mut();
        assert_eq!(PartyGetLocalDevice(h, &mut dev), KRAIT_STATUS_SUCCESS);
        let mut cc: *mut c_void = ptr::null_mut();
        assert_eq!(
            PartyDeviceCreateChatControl(dev, lu, ptr::null(), ptr::null_mut(), &mut cc),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PartyLocalChatControlSetAudioRenderVolume(cc, ptr::null_mut(), 0.75),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PartyDeviceDestroyChatControl(dev, cc, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PartyNetworkDestroyEndpoint(net, ep, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PartyNetworkLeaveNetwork(net, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(PartyDestroyLocalUser(h, lu), KRAIT_STATUS_SUCCESS);
        assert_eq!(PartyCleanup(h), KRAIT_STATUS_SUCCESS);

        let mut xh: *mut c_void = ptr::null_mut();
        assert_eq!(
            PartyXblInitialize(ptr::null_mut(), 1, &mut xh),
            KRAIT_STATUS_SUCCESS
        );
        let mut xu: *mut c_void = ptr::null_mut();
        assert_eq!(
            PartyXblCreateLocalChatUser(xh, 1001, ptr::null_mut(), &mut xu),
            KRAIT_STATUS_SUCCESS
        );
        let mut xcnt = 0u32;
        assert_eq!(
            PartyXblGetChatUsers(xh, &mut xcnt, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(xcnt, 1);
        assert_eq!(PartyXblDestroyChatUser(xh, xu), KRAIT_STATUS_SUCCESS);
        assert_eq!(PartyXblCleanup(xh), KRAIT_STATUS_SUCCESS);
    }
}

#[test]
fn test_gamechat2_users_mute_and_relationships() {
    let _g = lock_global();
    unsafe {
        assert_eq!(GameChat2Initialize(8), KRAIT_STATUS_SUCCESS);
        assert_eq!(GameChat2AddLocalUser(11), KRAIT_STATUS_SUCCESS);
        assert_eq!(GameChat2AddRemoteUser(22, 1), KRAIT_STATUS_SUCCESS);
        let mut cnt = 4u32;
        let mut xuids = [0u64; 4];
        assert_eq!(
            GameChat2GetUsers(&mut cnt, xuids.as_mut_ptr()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(cnt, 2);
        assert_eq!(&xuids[..2], &[11, 22]);

        assert_eq!(
            GameChat2SetCommunicationRelationship(22, 7),
            KRAIT_STATUS_SUCCESS
        );
        let mut rel = 0u32;
        assert_eq!(
            GameChat2GetCommunicationRelationship(22, &mut rel),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(rel, 7);

        assert_eq!(GameChat2SetMicrophoneMuted(1), KRAIT_STATUS_SUCCESS);
        let mut muted = 0u8;
        assert_eq!(
            GameChat2GetMicrophoneMuted(&mut muted),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(muted, 1);

        assert_eq!(GameChat2SetRemoteUserMuted(22, 1), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            GameChat2GetRemoteUserMuted(22, &mut muted),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(muted, 1);

        assert_eq!(
            GameChat2SetAudioEncodingBitrate(32_000),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            GameChat2SetSpeechToTextConversionPreference(1),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(GameChat2SendChatText(ptr::null()), KRAIT_STATUS_SUCCESS);
        assert_eq!(GameChat2RemoveUser(22), KRAIT_STATUS_SUCCESS);
        assert_eq!(GameChat2Cleanup(), KRAIT_STATUS_SUCCESS);
    }
}

#[test]
fn test_playfab_error_paths() {
    unsafe {
        assert_eq!(
            PFServiceConfigCreateHandle(ptr::null(), ptr::null(), ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            PFMultiplayerInitialize(ptr::null(), ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            PartyInitialize(ptr::null(), ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            PartyXblInitialize(ptr::null_mut(), 0, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            GameChat2GetUsers(ptr::null_mut(), ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            GameChat2GetMicrophoneMuted(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
    }
}

#[test]
fn test_party_and_gamechat2_loopback_delivery() {
    let _g = lock_global();
    unsafe {
        let mut ph: *mut c_void = ptr::null_mut();
        assert_eq!(PartyInitialize(ptr::null(), &mut ph), KRAIT_STATUS_SUCCESS);
        let mut lu: *mut c_void = ptr::null_mut();
        let eid = CString::new("user1").unwrap();
        assert_eq!(
            PartyCreateLocalUser(ph, eid.as_ptr(), ptr::null(), &mut lu),
            KRAIT_STATUS_SUCCESS
        );
        let mut net: *mut c_void = ptr::null_mut();
        assert_eq!(
            PartyCreateNewNetwork(
                ph,
                lu,
                ptr::null(),
                0,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut net
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut ep: *mut c_void = ptr::null_mut();
        assert_eq!(
            PartyNetworkCreateEndpoint(
                net,
                lu,
                0,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                &mut ep
            ),
            KRAIT_STATUS_SUCCESS
        );
        let payload = b"hello-party-loopback";
        let buf = PartyDataBuffer {
            buffer: payload.as_ptr().cast(),
            buffer_byte_count: payload.len() as u32,
        };
        assert_eq!(
            PartyEndpointSendMessage(
                ep,
                1,
                &ep,
                0,
                1,
                (&buf as *const PartyDataBuffer).cast(),
                ptr::null_mut()
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut sc_count = 0u32;
        let mut sc_arr: *const *const c_void = ptr::null();
        assert_eq!(
            PartyStartProcessingStateChanges(ph, &mut sc_count, &mut sc_arr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(sc_count, 1);
        assert!(!sc_arr.is_null());
        let sc = &*(*sc_arr).cast::<PartyEndpointMessageReceivedStateChange>();
        assert_eq!(
            sc.state_change_type,
            PARTY_STATE_CHANGE_TYPE_ENDPOINT_MESSAGE_RECEIVED
        );
        assert_eq!(sc.message_size as usize, payload.len());
        let got =
            std::slice::from_raw_parts(sc.message_buffer.cast::<u8>(), sc.message_size as usize);
        assert_eq!(got, payload);
        assert_eq!(
            PartyFinishProcessingStateChanges(ph, sc_count, sc_arr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PartyNetworkDestroyEndpoint(net, ep, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PartyNetworkLeaveNetwork(net, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(PartyDestroyLocalUser(ph, lu), KRAIT_STATUS_SUCCESS);
        assert_eq!(PartyCleanup(ph), KRAIT_STATUS_SUCCESS);

        // GameChat2 text message & incoming data frame delivery.
        assert_eq!(GameChat2Initialize(8), KRAIT_STATUS_SUCCESS);
        assert_eq!(GameChat2AddLocalUser(4242), KRAIT_STATUS_SUCCESS);
        let msg = CString::new("gg wp").unwrap();
        assert_eq!(GameChat2SendChatText(msg.as_ptr()), KRAIT_STATUS_SUCCESS);
        let mut ccount = 0u32;
        let mut carr: *const *const c_void = ptr::null();
        assert_eq!(
            GameChat2StartProcessingStateChanges(&mut ccount, &mut carr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(ccount, 1);
        let csc = &*(*carr).cast::<GameChat2TextMessageStateChange>();
        assert_eq!(csc.state_change_type, GAMECHAT2_STATE_CHANGE_TEXT_RECEIVED);
        assert_eq!(csc.sender_xuid, 4242);
        assert_eq!(CStr::from_ptr(csc.message).to_str().unwrap(), "gg wp");
        assert_eq!(
            GameChat2FinishProcessingStateChanges(ccount, carr),
            KRAIT_STATUS_SUCCESS
        );

        let frame = [0xDEu8, 0xAD, 0xBE, 0xEF];
        assert_eq!(
            GameChat2ProcessIncomingData(77, frame.len() as u32, frame.as_ptr()),
            KRAIT_STATUS_SUCCESS
        );
        let mut fcount = 0u32;
        let mut farr: *const *const c_void = ptr::null();
        assert_eq!(
            GameChat2StartProcessingDataFrames(&mut fcount, &mut farr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(fcount, 1);
        let fr = &*(*farr).cast::<GameChat2DataFrame>();
        assert_eq!(fr.endpoint_id, 77);
        assert_eq!(
            std::slice::from_raw_parts(fr.data, fr.data_size as usize),
            &frame
        );
        assert_eq!(
            GameChat2FinishProcessingDataFrames(fcount, farr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(GameChat2Cleanup(), KRAIT_STATUS_SUCCESS);
    }
}
