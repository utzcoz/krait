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

unsafe extern "win64" fn test_gc_alloc(_size: usize, _ty: u32) -> *mut c_void {
    ptr::null_mut()
}

unsafe extern "win64" fn test_gc_free(_ptr: *mut c_void, _ty: u32) {}

#[test]
fn gamechat2_full_72_export_surface_and_edge_cases() {
    unsafe {
        assert_eq!(ChatManagerInitialize(16, 0.8, 0, 1, 0, 1), 0);
        let mut mode = 0u32;
        assert_eq!(ChatManagerGetAudioManipulationMode(&mut mode), 0);
        assert_eq!(mode, 1);

        assert_eq!(ChatManagerSetAudioEncodingBitrate(48_000), 0);
        let mut br = 0u32;
        assert_eq!(ChatManagerGetAudioEncodingBitrate(&mut br), 0);
        assert_eq!(br, 48_000);

        assert_eq!(ChatManagerSetDebugMemoryMode(2), 0);
        let mut dbg = 0u32;
        assert_eq!(ChatManagerGetDebugMemoryMode(&mut dbg), 0);
        assert_eq!(dbg, 2);
        assert_eq!(ChatManagerSetLegacyUwpEraCompatModeEnabled(1), 0);

        assert_eq!(
            ChatManagerSetMemFunctions(Some(test_gc_alloc), Some(test_gc_free)),
            0
        );
        let mut ga: Option<GameChatMemAllocFunc> = None;
        let mut gf: Option<GameChatMemFreeFunc> = None;
        assert_eq!(ChatManagerGetMemFunctions(&mut ga, &mut gf), 0);
        assert!(ga.is_some() && gf.is_some());

        assert_eq!(ChatManagerSetThreadProcessor(0, 3), 0);
        let mut proc_idx = 0u32;
        assert_eq!(ChatManagerGetThreadProcessor(0, &mut proc_idx), 0);
        assert_eq!(proc_idx, 3);
        assert_eq!(ChatManagerSetThreadAffinityMask(0, 0x0F), 0);
        let mut aff = 0u64;
        assert_eq!(ChatManagerGetThreadAffinityMask(0, &mut aff), 0);
        assert_eq!(aff, 0x0F);

        let local_xuid: Vec<u16> = "2533276054864201\0".encode_utf16().collect();
        let remote_xuid: Vec<u16> = "2533276054864202\0".encode_utf16().collect();
        let mut local_user: *mut c_void = ptr::null_mut();
        let mut remote_user: *mut c_void = ptr::null_mut();
        assert_eq!(
            ChatManagerAddLocalUser(local_xuid.as_ptr(), &mut local_user),
            0
        );
        assert_eq!(
            ChatManagerAddRemoteUser(
                remote_xuid.as_ptr(),
                0x55usize as *mut c_void,
                &mut remote_user
            ),
            0
        );
        assert!(!local_user.is_null() && !remote_user.is_null());

        let mut ucnt = 4u32;
        let mut users = [ptr::null_mut(); 4];
        assert_eq!(ChatManagerGetChatUsers(&mut ucnt, users.as_mut_ptr()), 0);
        assert_eq!(ucnt, 2);

        let mut out_xuid: *const u16 = ptr::null();
        assert_eq!(ChatUserGetXboxUserId(local_user, &mut out_xuid), 0);
        assert_eq!(*out_xuid, '2' as u16);
        let mut is_local = 0u8;
        assert_eq!(ChatUserGetIsLocal(local_user, &mut is_local), 0);
        assert_eq!(is_local, 1);
        assert_eq!(ChatUserGetIsLocal(remote_user, &mut is_local), 0);
        assert_eq!(is_local, 0);

        assert_eq!(
            ChatUserSetCustomUserContext(local_user, 0xABCDusize as *mut c_void),
            0
        );
        let mut uctx: *mut c_void = ptr::null_mut();
        assert_eq!(ChatUserGetCustomUserContext(local_user, &mut uctx), 0);
        assert_eq!(uctx as usize, 0xABCD);

        // Volume clamps to [0.0, 1.0].
        assert_eq!(
            ChatUserSetAudioRenderVolume(remote_user, local_user, 2.5),
            0
        );
        let mut vol = 0.0f32;
        assert_eq!(
            ChatUserGetAudioRenderVolume(remote_user, local_user, &mut vol),
            0
        );
        assert!((vol - 1.0).abs() < f32::EPSILON);
        assert_eq!(
            ChatUserSetAudioRenderVolume(remote_user, local_user, -0.5),
            0
        );
        assert_eq!(
            ChatUserGetAudioRenderVolume(remote_user, local_user, &mut vol),
            0
        );
        assert!(vol.abs() < f32::EPSILON);

        // Mute state drives chat indicator.
        assert_eq!(ChatUserSetMicrophoneMuted(local_user, 1), 0);
        let mut muted = 0u8;
        assert_eq!(ChatUserGetMicrophoneMuted(local_user, &mut muted), 0);
        assert_eq!(muted, 1);
        let mut ind = 0u32;
        assert_eq!(ChatUserGetChatIndicator(local_user, &mut ind), 0);
        assert_eq!(ind, GAME_CHAT_INDICATOR_LOCAL_MICROPHONE_MUTED);
        assert_eq!(ChatUserSetRemoteUserMuted(local_user, remote_user, 1), 0);
        assert_eq!(
            ChatUserGetRemoteUserMuted(local_user, remote_user, &mut muted),
            0
        );
        assert_eq!(muted, 1);

        // Communication relationship + STT/TTS preferences.
        assert_eq!(
            ChatUserSetCommunicationRelationship(local_user, remote_user, 0x7),
            0
        );
        let mut rel = 0u32;
        let mut adj = 9u32;
        assert_eq!(
            ChatUserGetEffectiveCommunicationRelationship(
                local_user,
                remote_user,
                &mut rel,
                &mut adj
            ),
            0
        );
        assert_eq!(rel, 0x7);
        assert_eq!(adj, 0);
        let mut pref = 1u8;
        assert_eq!(
            ChatUserGetSpeechToTextConversionPreferenceEnabled(local_user, &mut pref),
            0
        );
        assert_eq!(
            ChatUserGetTextToSpeechConversionPreferenceEnabled(local_user, &mut pref),
            0
        );

        // Text chat, TTS, and incoming packet batches.
        let hello: Vec<u16> = "hi\0".encode_utf16().collect();
        assert_eq!(ChatUserSendChatText(local_user, hello.as_ptr()), 0);
        assert_eq!(
            ChatUserSynthesizeTextToSpeech(local_user, hello.as_ptr()),
            0
        );
        let mut sc_cnt = 0u32;
        let mut sc_arr: *const *const c_void = ptr::null();
        assert_eq!(
            ChatManagerStartProcessingStateChanges(&mut sc_cnt, &mut sc_arr),
            0
        );
        assert_eq!(sc_cnt, 2);
        assert_eq!(ChatManagerFinishProcessingStateChanges(sc_cnt, sc_arr), 0);

        let pkt = [1u8, 2, 3, 4];
        assert_eq!(
            ChatManagerProcessIncomingPacket(
                0x55usize as *mut c_void,
                pkt.len() as u32,
                pkt.as_ptr()
            ),
            0
        );
        let mut df_cnt = 0u32;
        let mut df_arr: *const *const c_void = ptr::null();
        assert_eq!(
            ChatManagerStartProcessingDataFrames(&mut df_cnt, &mut df_arr),
            0
        );
        assert_eq!(df_cnt, 1);
        assert_eq!(ChatManagerFinishProcessingDataFrames(df_cnt, df_arr), 0);

        // Stream state changes and all 3 audio stream families.
        let mut ss_cnt = 0u32;
        let mut ss_arr: *const *const c_void = ptr::null();
        assert_eq!(
            ChatManagerStartProcessingStreamStateChanges(&mut ss_cnt, &mut ss_arr),
            0
        );
        assert_eq!(ss_cnt, 3);
        assert_eq!(
            ChatManagerFinishProcessingStreamStateChanges(ss_cnt, ss_arr),
            0
        );

        let mut pre_h = ptr::null_mut();
        let mut src_h = ptr::null_mut();
        let mut sink_h = ptr::null_mut();
        let mut n = 1u32;
        assert_eq!(ChatManagerGetPreEncodeAudioStreams(&mut n, &mut pre_h), 0);
        assert_eq!(n, 1);
        n = 1;
        assert_eq!(
            ChatManagerGetPostDecodeAudioSourceStreams(&mut n, &mut src_h),
            0
        );
        assert_eq!(n, 1);
        n = 1;
        assert_eq!(
            ChatManagerGetPostDecodeAudioSinkStreams(&mut n, &mut sink_h),
            0
        );
        assert_eq!(n, 1);

        let mut is_open = 0u8;
        let mut fmt = GameChatAudioFormat::default();
        let mut sctx = ptr::null_mut();
        let mut su = ptr::null_mut();
        let mut avail = 0u32;
        let mut blen = 0u32;
        let mut bptr: *const u8 = ptr::null();
        let pcm = [0u8; 64];

        // PreEncode
        assert_eq!(PreEncodeAudioStreamIsOpen(pre_h, &mut is_open), 0);
        assert_eq!(is_open, 1);
        assert_eq!(
            PreEncodeAudioStreamGetPreprocessedFormat(pre_h, &mut fmt),
            0
        );
        assert_eq!(fmt.sample_rate, 48_000);
        assert_eq!(PreEncodeAudioStreamSetProcessedFormat(pre_h, &fmt), 0);
        assert_eq!(
            PreEncodeAudioStreamSetCustomStreamContext(pre_h, 0x11usize as *mut c_void),
            0
        );
        assert_eq!(
            PreEncodeAudioStreamGetCustomStreamContext(pre_h, &mut sctx),
            0
        );
        assert_eq!(sctx as usize, 0x11);
        n = 1;
        assert_eq!(PreEncodeAudioStreamGetUsers(pre_h, &mut n, &mut su), 0);
        assert_eq!(n, 1);
        assert_eq!(
            PreEncodeAudioStreamSubmitBuffer(pre_h, pcm.len() as u32, pcm.as_ptr()),
            0
        );
        assert_eq!(
            PreEncodeAudioStreamGetAvailableBufferCount(pre_h, &mut avail),
            0
        );
        assert_eq!(avail, 1);
        assert_eq!(
            PreEncodeAudioStreamGetNextBuffer(pre_h, &mut blen, &mut bptr),
            0
        );
        assert_eq!(blen, 64);
        assert_eq!(PreEncodeAudioStreamReturnBuffer(pre_h, bptr), 0);

        // PostDecodeSource
        assert_eq!(PostDecodeAudioSourceStreamIsOpen(src_h, &mut is_open), 0);
        assert_eq!(is_open, 1);
        assert_eq!(
            PostDecodeAudioSourceStreamGetPreprocessedFormat(src_h, &mut fmt),
            0
        );
        assert_eq!(
            PostDecodeAudioSourceStreamSetCustomStreamContext(src_h, 0x22usize as *mut c_void),
            0
        );
        assert_eq!(
            PostDecodeAudioSourceStreamGetCustomStreamContext(src_h, &mut sctx),
            0
        );
        assert_eq!(sctx as usize, 0x22);
        n = 1;
        assert_eq!(
            PostDecodeAudioSourceStreamGetUsers(src_h, &mut n, &mut su),
            0
        );
        assert_eq!(n, 1);
        assert_eq!(
            PostDecodeAudioSourceStreamGetAvailableBufferCount(src_h, &mut avail),
            0
        );
        assert_eq!(
            PostDecodeAudioSourceStreamGetNextBuffer(src_h, &mut blen, &mut bptr),
            0
        );
        assert_eq!(blen, 0);
        assert_eq!(
            PostDecodeAudioSourceStreamReturnBuffer(src_h, ptr::null()),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        // PostDecodeSink
        assert_eq!(PostDecodeAudioSinkStreamIsOpen(sink_h, &mut is_open), 0);
        assert_eq!(is_open, 1);
        let mut dev_id: *const u16 = ptr::null();
        assert_eq!(PostDecodeAudioSinkStreamGetDeviceId(sink_h, &mut dev_id), 0);
        assert!(!dev_id.is_null());
        assert_eq!(
            PostDecodeAudioSinkStreamSetCustomStreamContext(sink_h, 0x33usize as *mut c_void),
            0
        );
        assert_eq!(
            PostDecodeAudioSinkStreamGetCustomStreamContext(sink_h, &mut sctx),
            0
        );
        assert_eq!(sctx as usize, 0x33);
        n = 1;
        assert_eq!(
            PostDecodeAudioSinkStreamGetUsers(sink_h, &mut n, &mut su),
            0
        );
        assert_eq!(n, 1);
        let mut can_recv = 0u8;
        let mut recv_vol = 0.0f32;
        assert_eq!(
            PostDecodeAudioSinkStreamCanReceiveAudioFromSourceStream(
                sink_h,
                src_h,
                &mut can_recv,
                &mut recv_vol
            ),
            0
        );
        assert_eq!(can_recv, 1);
        assert_eq!(PostDecodeAudioSinkStreamSetProcessedFormat(sink_h, &fmt), 0);
        assert_eq!(
            PostDecodeAudioSinkStreamSubmitMixedBuffer(sink_h, pcm.len() as u32, pcm.as_ptr()),
            0
        );

        let fail_msg = CString::new("diagnostic").unwrap();
        GameChatFailFastWithInform(fail_msg.as_ptr(), -1);
        assert_eq!(ChatManagerRemoveUser(remote_user), 0);
        assert_eq!(ChatManagerRemoveUser(local_user), 0);
        assert_eq!(ChatManagerCleanup(), 0);
    }
}

#[test]
fn test_playfab_handle_registry_arena_and_cleanup_regressions() {
    let _g = lock_global();
    unsafe {
        // Party double-destroy, entity-id after local user destruction, XBL cleanup, and null out checks.
        let mut ph: *mut c_void = ptr::null_mut();
        assert_eq!(PartyInitialize(ptr::null(), &mut ph), KRAIT_STATUS_SUCCESS);
        let mut lu: *mut c_void = ptr::null_mut();
        let eid = CString::new("ep-owner").unwrap();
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
        assert_eq!(PartyDestroyLocalUser(ph, lu), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            PartyDestroyLocalUser(ph, lu),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let mut eid_out: *const c_char = ptr::dangling();
        assert_eq!(
            PartyEndpointGetEntityId(ep, &mut eid_out),
            KRAIT_STATUS_SUCCESS
        );
        assert!(eid_out.is_null());
        let mut sc_cnt = 0u32;
        assert_eq!(
            PartyStartProcessingStateChanges(ph, &mut sc_cnt, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            PartyNetworkDestroyEndpoint(net, ep, ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PartyNetworkDestroyEndpoint(net, ep, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(PartyCleanup(ph), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            PartyNetworkLeaveNetwork(net, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        let mut xh: *mut c_void = ptr::null_mut();
        assert_eq!(
            PartyXblInitialize(ptr::null_mut(), 1, &mut xh),
            KRAIT_STATUS_SUCCESS
        );
        let mut xu: *mut c_void = ptr::null_mut();
        assert_eq!(
            PartyXblCreateLocalChatUser(xh, 7, ptr::null_mut(), &mut xu),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(PartyXblCleanup(xh), KRAIT_STATUS_SUCCESS);
        let mut xcnt = 9u32;
        let mut xptr: *const *mut c_void = ptr::dangling();
        assert_eq!(
            PartyXblGetChatUsers(xh, &mut xcnt, &mut xptr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(xcnt, 0);
        assert!(xptr.is_null());
        assert_eq!(
            PartyXblDestroyChatUser(xh, xu),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        // Multiplayer: repeated leave/delete stays valid until disconnect batch finishes,
        // and property pointers stay valid after overwriting the same key.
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
        let k = CString::new("mode").unwrap();
        let v1 = CString::new("first").unwrap();
        let v2 = CString::new("second").unwrap();
        assert_eq!(
            PFLobbyPostUpdate(lobby, k.as_ptr(), v1.as_ptr(), ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        let mut p1: *const c_char = ptr::null();
        assert_eq!(
            PFLobbyGetLobbyProperty(lobby, k.as_ptr(), &mut p1),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFLobbyPostUpdate(lobby, k.as_ptr(), v2.as_ptr(), ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(CStr::from_ptr(p1).to_str().unwrap(), "first");
        assert_eq!(
            PFLobbyLeave(lobby, ptr::null(), ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFLobbyLeave(lobby, ptr::null(), ptr::null_mut()),
            KRAIT_STATUS_SUCCESS
        );
        let mut max_m = 0u32;
        assert_eq!(
            PFLobbyGetMaxMemberCount(lobby, &mut max_m),
            KRAIT_STATUS_SUCCESS
        );
        let mut lcnt = 0u32;
        let mut larr: *const *const c_void = ptr::null();
        assert_eq!(
            PFMultiplayerStartProcessingLobbyStateChanges(mp, &mut lcnt, &mut larr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFMultiplayerFinishProcessingLobbyStateChanges(mp, lcnt, larr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFLobbyGetMaxMemberCount(lobby, &mut max_m),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(PFMultiplayerUninitialize(mp), KRAIT_STATUS_SUCCESS);

        // GameChat2Cleanup clears pending texts/frames and null out pointers are rejected.
        assert_eq!(GameChat2Initialize(4), KRAIT_STATUS_SUCCESS);
        let txt = CString::new("queued").unwrap();
        assert_eq!(GameChat2SendChatText(txt.as_ptr()), KRAIT_STATUS_SUCCESS);
        let raw = [1u8, 2, 3];
        assert_eq!(
            GameChat2ProcessIncomingData(1, raw.len() as u32, raw.as_ptr()),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            GameChat2StartProcessingStateChanges(&mut lcnt, ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(GameChat2Cleanup(), KRAIT_STATUS_SUCCESS);
        assert_eq!(GameChat2Initialize(4), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            GameChat2StartProcessingStateChanges(&mut lcnt, &mut larr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(lcnt, 0);
        assert_eq!(
            GameChat2StartProcessingDataFrames(&mut lcnt, &mut larr),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(lcnt, 0);
        assert_eq!(GameChat2Cleanup(), KRAIT_STATUS_SUCCESS);
    }
}

#[test]
fn playfab_unified_sdk_v2_namespaces_and_core_logins() {
    unsafe {
        let mut cfg: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFServiceConfigCreateHandle(ptr::null(), ptr::null(), &mut cfg),
            KRAIT_STATUS_SUCCESS
        );
        let mut custom_data: *mut c_void = ptr::dangling_mut::<c_void>();
        assert_eq!(
            PFServiceConfigGetCustomData(cfg, &mut custom_data),
            KRAIT_STATUS_SUCCESS
        );
        assert!(custom_data.is_null());

        let mut blk = KraitAsyncBlock::default();
        assert_eq!(
            PFAuthenticationLoginWithXboxAsync(cfg, ptr::null(), &mut blk),
            KRAIT_STATUS_SUCCESS
        );
        let mut sz = 0usize;
        assert_eq!(
            PFAuthenticationLoginWithXboxGetResultSize(&mut blk, &mut sz),
            KRAIT_STATUS_SUCCESS
        );
        assert!(sz > 0);
        let mut entity: *mut c_void = ptr::null_mut();
        assert_eq!(
            PFAuthenticationLoginWithXboxGetResult(&mut blk, &mut entity),
            KRAIT_STATUS_SUCCESS
        );
        let mut is_tp = 0u8;
        assert_eq!(
            PFEntityIsTitlePlayer(entity, &mut is_tp),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(is_tp, 1);

        let mut sk_sz = 0usize;
        assert_eq!(
            PFEntityGetSecretKeySize(entity, &mut sk_sz),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(sk_sz, 1);

        // Stateful AccountManagement display name update + fetch.
        let new_name = CString::new("UnifiedTester").unwrap();
        let mut ablk = KraitAsyncBlock::default();
        assert_eq!(
            PFAccountManagementClientUpdateUserTitleDisplayNameAsync(
                entity,
                new_name.as_ptr(),
                &mut ablk
            ),
            KRAIT_STATUS_SUCCESS
        );
        let mut buf = [0u8; 256];
        let mut used = 0usize;
        assert_eq!(
            PFAccountManagementClientGetAccountInfoAsync(entity, ptr::null(), &mut ablk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFAccountManagementClientGetAccountInfoGetResult(
                &mut ablk,
                buf.len(),
                buf.as_mut_ptr(),
                &mut used
            ),
            KRAIT_STATUS_SUCCESS
        );
        let acct_json = std::str::from_utf8(&buf[..used.saturating_sub(1)]).unwrap();
        assert!(acct_json.contains("UnifiedTester"));

        // Stateful Groups create/list/delete.
        let gname = CString::new("AlphaSquad").unwrap();
        assert_eq!(
            PFGroupsCreateGroupAsync(entity, gname.as_ptr(), &mut ablk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGroupsListMembershipAsync(entity, ptr::null(), &mut ablk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGroupsListMembershipGetResult(&mut ablk, buf.len(), buf.as_mut_ptr(), &mut used),
            KRAIT_STATUS_SUCCESS
        );
        assert!(std::str::from_utf8(&buf[..used.saturating_sub(1)])
            .unwrap()
            .contains("AlphaSquad"));
        assert_eq!(
            PFGroupsDeleteGroupAsync(entity, gname.as_ptr(), &mut ablk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFGroupsDeleteGroupGetResult(&mut ablk),
            KRAIT_STATUS_SUCCESS
        );

        // QoS / Localization / Experiments / Inventory / Statistics smoke check.
        assert_eq!(
            PFMultiplayerServerListQosServersForTitleAsync(entity, ptr::null(), &mut ablk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFLocalizationGetLanguageListAsync(entity, ptr::null(), &mut ablk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFLocalizationGetLanguageListGetResult(
                &mut ablk,
                buf.len(),
                buf.as_mut_ptr(),
                &mut used
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert!(std::str::from_utf8(&buf[..used.saturating_sub(1)])
            .unwrap()
            .contains("zh-Hans"));
        assert_eq!(
            PFExperimentsClientGetTreatmentAssignmentAsync(entity, ptr::null(), &mut ablk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFInventoryPurchaseInventoryItemsAsync(entity, ptr::null(), &mut ablk),
            KRAIT_STATUS_SUCCESS
        );

        let stat_name = CString::new("score").unwrap();
        assert_eq!(
            PFStatisticsUpdateStatisticsAsync(entity, stat_name.as_ptr(), 9001, &mut ablk),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            PFStatisticsDeleteStatisticsAsync(entity, stat_name.as_ptr(), &mut ablk),
            KRAIT_STATUS_SUCCESS
        );

        PFEntityCloseHandle(entity);
        PFServiceConfigCloseHandle(cfg);
    }
}

#[test]
fn playfab_kpf1_udp_loopback_roundtrip() {
    let a = KraitUdpMesh::bind("127.0.0.1:0").expect("bind mesh A");
    let b = KraitUdpMesh::bind("127.0.0.1:0").expect("bind mesh B");
    let b_addr = b.local_addr().unwrap();

    a.send_frame(b_addr, KPF_CHANNEL_PARTY, 42, b"party-ping")
        .unwrap();
    a.send_frame(b_addr, KPF_CHANNEL_GAMECHAT2, 77, b"chat-hello")
        .unwrap();

    let mut received = Vec::new();
    for _ in 0..50 {
        while let Some((frame, _src)) = b.try_recv_frame().unwrap() {
            received.push(frame);
        }
        if received.len() == 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(received.len(), 2);
    assert_eq!(received[0].channel, KPF_CHANNEL_PARTY);
    assert_eq!(received[0].sender_id, 42);
    assert_eq!(received[0].payload, b"party-ping");
    assert_eq!(received[1].channel, KPF_CHANNEL_GAMECHAT2);
    assert_eq!(received[1].sender_id, 77);
    assert_eq!(received[1].payload, b"chat-hello");

    assert!(decode_kpf_frame(b"BAD!").is_err());
    let mut bad_ver = encode_kpf_frame(KPF_CHANNEL_PARTY, 1, b"x").unwrap();
    bad_ver[4] = 99;
    assert!(decode_kpf_frame(&bad_ver).is_err());
}
