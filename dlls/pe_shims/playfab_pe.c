// SPDX-License-Identifier: GPL-3.0-only
#include <stddef.h>
#include <stdint.h>

extern void OutputDebugStringA(const char* msg);
static uint64_t g_next_handle = 1u;

typedef struct KraitPfAsyncBlock {
    void* queue;
    void* context;
    void (*callback)(struct KraitPfAsyncBlock* async);
    uint8_t internal[32];
} KraitPfAsyncBlock;

static void pf_zero(void* dst, size_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    size_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static void pf_copy(void* dst, const void* src, size_t n) {
    volatile uint8_t* d = (volatile uint8_t*)dst;
    const uint8_t* s = (const uint8_t*)src;
    size_t i;
    for (i = 0u; i < n; ++i) {
        d[i] = s[i];
    }
}

static void pf_complete_async(KraitPfAsyncBlock* async) {
    int32_t hr = 0;
    size_t sz = 0u;
    if (!async) {
        return;
    }
    pf_zero(async->internal, sizeof(async->internal));
    pf_copy(&async->internal[0], &hr, sizeof(hr));
    pf_copy(&async->internal[8], &sz, sizeof(sz));
    __atomic_store_n(&async->internal[16], 1u, __ATOMIC_RELEASE);
    if (async->callback) {
        async->callback(async);
    }
}

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:playfab] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

int32_t GameChat2AddLocalUser(void) {
    return 0;
}
int32_t GameChat2AddRemoteUser(void) {
    return 0;
}
int32_t GameChat2Cleanup(void) {
    return 0;
}
int32_t GameChat2FinishProcessingDataFrames(void) {
    return 0;
}
int32_t GameChat2FinishProcessingStateChanges(void) {
    return 0;
}
int32_t GameChat2GetCommunicationRelationship(void) {
    return 0;
}
int32_t GameChat2GetMicrophoneMuted(void) {
    return 0;
}
int32_t GameChat2GetRemoteUserMuted(void) {
    return 0;
}
int32_t GameChat2GetUsers(void) {
    return 0;
}
int32_t GameChat2Initialize(const char* id, void** out) {
    (void)id;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_handle++);
    }
    return 0;
}
int32_t GameChat2ProcessIncomingData(void) {
    return 0;
}
int32_t GameChat2RemoveUser(void) {
    return 0;
}
int32_t GameChat2SendChatText(void) {
    return 0;
}
int32_t GameChat2SetAudioEncodingBitrate(void) {
    return 0;
}
int32_t GameChat2SetCommunicationRelationship(void) {
    return 0;
}
int32_t GameChat2SetMemoryCallbacks(void) {
    return 0;
}
int32_t GameChat2SetMicrophoneMuted(void) {
    return 0;
}
int32_t GameChat2SetRemoteUserMuted(void) {
    return 0;
}
int32_t GameChat2SetSpeechToTextConversionPreference(void) {
    return 0;
}
int32_t GameChat2SetThreadProcessor(void) {
    return 0;
}
int32_t GameChat2StartProcessingDataFrames(void) {
    return 0;
}
int32_t GameChat2StartProcessingStateChanges(void) {
    return 0;
}
int32_t PFAuthenticationLoginWithCustomIDAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFAuthenticationLoginWithCustomIDResult(KraitPfAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(g_next_handle++);
    }
    (void)p0;
    return 0;
}
int32_t PFAuthenticationLoginWithXUserAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFAuthenticationLoginWithXUserResult(KraitPfAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(g_next_handle++);
    }
    (void)p0;
    return 0;
}
int32_t PFAuthenticationReLoginWithXUserAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFAuthenticationReLoginWithXUserResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFAuthenticationValidateEntityTokenAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFAuthenticationValidateEntityTokenResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFCatalogSearchItemsAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFCatalogSearchItemsResult(KraitPfAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFCatalogSearchItemsResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
int32_t PFCloudScriptExecuteEntityCloudScriptAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFCloudScriptExecuteEntityCloudScriptResult(KraitPfAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFCloudScriptExecuteEntityCloudScriptResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
int32_t PFDataGetObjectsAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFDataGetObjectsResult(KraitPfAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFDataGetObjectsResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
int32_t PFDataSetObjectsAsync(void* p0, const char* p1, const char* p2, KraitPfAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    pf_complete_async(p3);
    return 0;
}
int32_t PFDataSetObjectsResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
void PFEntityCloseHandle(void* h) {
    (void)h;
}
int32_t PFEntityDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t PFEntityGetAPIEndpoint(void) {
    return 0;
}
int32_t PFEntityGetAPIEndpointSize(void) {
    return 0;
}
int32_t PFEntityGetEntityKey(void) {
    return 0;
}
int32_t PFEntityGetEntityKeySize(void) {
    return 0;
}
int32_t PFEntityGetEntityTokenAsync(void* p0, KraitPfAsyncBlock* p1) {
    (void)p0;
    pf_complete_async(p1);
    return 0;
}
int32_t PFEntityGetEntityTokenResult(KraitPfAsyncBlock* p0, size_t p1, char* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFEntityGetEntityTokenResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
int32_t PFEntityRegisterTokenExpiredEventHandler(void) {
    return 0;
}
int32_t PFEntityRegisterTokenRefreshedEventHandler(void) {
    return 0;
}
int32_t PFEntityUnregisterTokenExpiredEventHandler(void) {
    return 0;
}
int32_t PFEntityUnregisterTokenRefreshedEventHandler(void) {
    return 0;
}
void PFEventPipelineCloseHandle(void* h) {
    (void)h;
}
int32_t PFEventPipelineCreateTelemetryPipelineHandleWithEntity(void) {
    return 0;
}
int32_t PFEventPipelineEmitEvent(void) {
    return 0;
}
int32_t PFFriendsClientGetFriendsListAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFFriendsClientGetFriendsListResult(KraitPfAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFFriendsClientGetFriendsListResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
int32_t PFGameSaveFilesAddUserWithUiAsync(void* p0, uint32_t p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFGameSaveFilesAddUserWithUiResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFGameSaveFilesGetFolder(void) {
    return 0;
}
int32_t PFGameSaveFilesGetFolderSize(void) {
    return 0;
}
int32_t PFGameSaveFilesGetRemainingQuota(void) {
    return 0;
}
int32_t PFGameSaveFilesInitialize(void) {
    return 0;
}
int32_t PFGameSaveFilesIsConnectedToCloud(void) {
    return 0;
}
int32_t PFGameSaveFilesResetCloudAsync(void* p0, KraitPfAsyncBlock* p1) {
    (void)p0;
    pf_complete_async(p1);
    return 0;
}
int32_t PFGameSaveFilesResetCloudResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFGameSaveFilesSetActiveDeviceChangedCallback(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiActiveDeviceContentionResponse(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiCallbacks(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiConflictResponse(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiOutOfStorageResponse(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiProgressResponse(void) {
    return 0;
}
int32_t PFGameSaveFilesSetUiSyncFailedResponse(void) {
    return 0;
}
int32_t PFGameSaveFilesUninitializeAsync(KraitPfAsyncBlock* p0) {
    pf_complete_async(p0);
    return 0;
}
int32_t PFGameSaveFilesUninitializeResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFGameSaveFilesUploadWithUiAsync(void* p0, uint32_t p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFGameSaveFilesUploadWithUiResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFInitialize(void) {
    return 0;
}
int32_t PFInventoryGetInventoryItemsAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFInventoryGetInventoryItemsResult(KraitPfAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFInventoryGetInventoryItemsResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
int32_t PFLeaderboardsGetLeaderboardAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFLeaderboardsGetLeaderboardResult(KraitPfAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFLeaderboardsGetLeaderboardResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
int32_t PFLobbyAddMember(void) {
    return 0;
}
int32_t PFLobbyArrangeJoinById(void) {
    return 0;
}
int32_t PFLobbyForceRemoveMember(void) {
    return 0;
}
int32_t PFLobbyGetAccessPolicy(void) {
    return 0;
}
int32_t PFLobbyGetConnectionString(void) {
    return 0;
}
int32_t PFLobbyGetLobbyId(void) {
    return 0;
}
int32_t PFLobbyGetLobbyProperty(void) {
    return 0;
}
int32_t PFLobbyGetLobbyPropertyKeys(void) {
    return 0;
}
int32_t PFLobbyGetMaxMemberCount(void) {
    return 0;
}
int32_t PFLobbyGetMemberConnectionStatus(void) {
    return 0;
}
int32_t PFLobbyGetMemberProperty(void) {
    return 0;
}
int32_t PFLobbyGetMemberPropertyKeys(void) {
    return 0;
}
int32_t PFLobbyGetMembers(void) {
    return 0;
}
int32_t PFLobbyGetMembershipLock(void) {
    return 0;
}
int32_t PFLobbyGetOwner(void) {
    return 0;
}
int32_t PFLobbyGetSearchProperty(void) {
    return 0;
}
int32_t PFLobbyGetSearchPropertyKeys(void) {
    return 0;
}
int32_t PFLobbyGetServer(void) {
    return 0;
}
int32_t PFLobbyLeave(void) {
    return 0;
}
int32_t PFLobbyLeaveAsServer(void) {
    return 0;
}
int32_t PFLobbyPostUpdate(void) {
    return 0;
}
int32_t PFLobbyPostUpdateAsServer(void) {
    return 0;
}
int32_t PFLobbySendInvite(void) {
    return 0;
}
int32_t PFLobbyServerDeleteLobby(void) {
    return 0;
}
void PFLocalUserCloseHandle(void* h) {
    (void)h;
}
int32_t PFLocalUserCreateHandleWithXboxUser(void) {
    return 0;
}
int32_t PFLocalUserDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t PFLocalUserGetEntityHandle(void) {
    return 0;
}
int32_t PFLocalUserTryLoginAsync(void* p0, uint8_t p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFLocalUserTryLoginResult(KraitPfAsyncBlock* p0, void** p1) {
    if (p1) {
        *p1 = (void*)(uintptr_t)(g_next_handle++);
    }
    (void)p0;
    return 0;
}
int32_t PFMatchmakingTicketCancel(void) {
    return 0;
}
void PFMatchmakingTicketCloseHandle(void* h) {
    (void)h;
}
int32_t PFMatchmakingTicketGetCustomContext(void) {
    return 0;
}
int32_t PFMatchmakingTicketGetMatch(void) {
    return 0;
}
int32_t PFMatchmakingTicketGetStatus(void) {
    return 0;
}
int32_t PFMatchmakingTicketGetTicketId(void) {
    return 0;
}
int32_t PFMatchmakingTicketSetCustomContext(void) {
    return 0;
}
int32_t PFMemGetFunctions(void) {
    return 0;
}
uint8_t PFMemIsUsingCustomMemoryFunctions(void) {
    return 0u;
}
int32_t PFMemSetFunctions(void) {
    return 0;
}
int32_t PFMultiplayerCreateAndClaimServerLobby(void) {
    return 0;
}
int32_t PFMultiplayerCreateAndJoinLobby(void) {
    return 0;
}
int32_t PFMultiplayerCreateMatchmakingTicket(void) {
    return 0;
}
int32_t PFMultiplayerCreateServerBackfillTicket(void) {
    return 0;
}
int32_t PFMultiplayerFindLobbies(void) {
    return 0;
}
int32_t PFMultiplayerFinishProcessingLobbyStateChanges(void) {
    return 0;
}
int32_t PFMultiplayerFinishProcessingMatchmakingStateChanges(void) {
    return 0;
}
const char* PFMultiplayerGetErrorMessage(uint32_t err) {
    (void)err;
    return "ok";
}
int32_t PFMultiplayerInitialize(const char* id, void** out) {
    (void)id;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_handle++);
    }
    return 0;
}
int32_t PFMultiplayerJoinLobby(void) {
    return 0;
}
int32_t PFMultiplayerJoinLobbyAsServer(void) {
    return 0;
}
int32_t PFMultiplayerJoinMatchmakingTicketFromId(void) {
    return 0;
}
int32_t PFMultiplayerSetEntityToken(void) {
    return 0;
}
int32_t PFMultiplayerSetMemoryCallbacks(void) {
    return 0;
}
int32_t PFMultiplayerSetThreadAffinityMask(void) {
    return 0;
}
int32_t PFMultiplayerStartProcessingLobbyStateChanges(void) {
    return 0;
}
int32_t PFMultiplayerStartProcessingMatchmakingStateChanges(void) {
    return 0;
}
int32_t PFMultiplayerUninitialize(void) {
    return 0;
}
int32_t PFPlayerDataManagementClientGetUserDataAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFPlayerDataManagementClientGetUserDataResult(KraitPfAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFPlayerDataManagementClientGetUserDataResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
int32_t PFPlayerDataManagementClientUpdateUserDataAsync(void* p0, const char* p1, const char* p2,
                                                        KraitPfAsyncBlock* p3) {
    (void)p0;
    (void)p1;
    (void)p2;
    pf_complete_async(p3);
    return 0;
}
int32_t PFPlayerDataManagementClientUpdateUserDataResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFProfilesGetProfileAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFProfilesGetProfileResult(KraitPfAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFProfilesGetProfileResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
void PFServiceConfigCloseHandle(void* h) {
    (void)h;
}
int32_t PFServiceConfigCreateHandle(void) {
    return 0;
}
int32_t PFServiceConfigDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t PFServiceConfigGetAPIEndpoint(void) {
    return 0;
}
int32_t PFServiceConfigGetAPIEndpointSize(void) {
    return 0;
}
int32_t PFServiceConfigGetTitleId(void) {
    return 0;
}
int32_t PFServiceConfigGetTitleIdSize(void) {
    return 0;
}
int32_t PFServicesInitialize(void) {
    return 0;
}
int32_t PFServicesUninitializeAsync(KraitPfAsyncBlock* p0) {
    pf_complete_async(p0);
    return 0;
}
int32_t PFServicesUninitializeResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PFStatisticsGetStatisticsAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFStatisticsGetStatisticsResult(KraitPfAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFStatisticsGetStatisticsResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
int32_t PFTitleDataManagementClientGetTitleDataAsync(void* p0, const void* p1, KraitPfAsyncBlock* p2) {
    (void)p0;
    (void)p1;
    pf_complete_async(p2);
    return 0;
}
int32_t PFTitleDataManagementClientGetTitleDataResult(KraitPfAsyncBlock* p0, size_t p1, uint8_t* p2, size_t* p3) {
    if (p2 && p1 >= 3u) {
        p2[0] = '{';
        p2[1] = '}';
        p2[2] = '\0';
    }
    if (p3) {
        *p3 = 3u;
    }
    (void)p0;
    return 0;
}
int32_t PFTitleDataManagementClientGetTitleDataResultSize(KraitPfAsyncBlock* p0, size_t* p1) {
    (void)p0;
    if (p1) {
        *p1 = 3u;
    }
    return 0;
}
int32_t PFTraceEnableTraceToFile(void) {
    return 0;
}
int32_t PFTraceGetTraceLevel(void) {
    return 0;
}
int32_t PFTraceSetTraceLevel(void) {
    return 0;
}
int32_t PFUninitializeAsync(KraitPfAsyncBlock* p0) {
    pf_complete_async(p0);
    return 0;
}
int32_t PFUninitializeResult(KraitPfAsyncBlock* p0) {
    (void)p0;
    return 0;
}
int32_t PartyCleanup(void) {
    return 0;
}
int32_t PartyConnectToNetwork(void) {
    return 0;
}
int32_t PartyCreateLocalUser(void) {
    return 0;
}
int32_t PartyCreateLocalUserWithEntityType(void) {
    return 0;
}
int32_t PartyCreateNewNetwork(void) {
    return 0;
}
int32_t PartyDeserializeNetworkDescriptor(void) {
    return 0;
}
int32_t PartyDestroyLocalUser(void) {
    return 0;
}
int32_t PartyDeviceCreateChatControl(void) {
    return 0;
}
int32_t PartyDeviceDestroyChatControl(void) {
    return 0;
}
int32_t PartyEndpointCancelMessages(void) {
    return 0;
}
int32_t PartyEndpointFlushLocalData(void) {
    return 0;
}
int32_t PartyEndpointGetEntityId(void) {
    return 0;
}
int32_t PartyEndpointGetLocalUser(void) {
    return 0;
}
int32_t PartyEndpointGetUniqueIdentifier(void) {
    return 0;
}
int32_t PartyEndpointSendMessage(void) {
    return 0;
}
int32_t PartyFinishProcessingStateChanges(void) {
    return 0;
}
int32_t PartyGetChatControls(void) {
    return 0;
}
int32_t PartyGetErrorMessage(void) {
    return 0;
}
int32_t PartyGetLocalDevice(void) {
    return 0;
}
int32_t PartyGetLocalUsers(void) {
    return 0;
}
int32_t PartyGetNetworks(void) {
    return 0;
}
int32_t PartyGetOption(void) {
    return 0;
}
int32_t PartyInitialize(const char* id, void** out) {
    (void)id;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_handle++);
    }
    return 0;
}
int32_t PartyLocalChatControlGetChatIndicator(void) {
    return 0;
}
int32_t PartyLocalChatControlSendText(void) {
    return 0;
}
int32_t PartyLocalChatControlSetAudioInputMuted(void) {
    return 0;
}
int32_t PartyLocalChatControlSetAudioRenderVolume(void) {
    return 0;
}
int32_t PartyLocalChatControlSetPermissions(void) {
    return 0;
}
int32_t PartyLocalChatControlSetTextChatOptions(void) {
    return 0;
}
int32_t PartyLocalChatControlSynthesizeTextToSpeech(void) {
    return 0;
}
int32_t PartyNetworkAuthenticateLocalUser(void) {
    return 0;
}
int32_t PartyNetworkConnectChatControl(void) {
    return 0;
}
int32_t PartyNetworkCreateEndpoint(void) {
    return 0;
}
int32_t PartyNetworkDestroyEndpoint(void) {
    return 0;
}
int32_t PartyNetworkDisconnectChatControl(void) {
    return 0;
}
int32_t PartyNetworkGetNetworkDescriptor(void) {
    return 0;
}
int32_t PartyNetworkLeaveNetwork(void) {
    return 0;
}
int32_t PartyNetworkRemoveLocalUser(void) {
    return 0;
}
int32_t PartySerializeNetworkDescriptor(void) {
    return 0;
}
int32_t PartySetMemoryCallbacks(void) {
    return 0;
}
int32_t PartySetOption(void) {
    return 0;
}
int32_t PartySetThreadAffinityMask(void) {
    return 0;
}
int32_t PartyStartProcessingStateChanges(void) {
    return 0;
}
int32_t PartyXblCleanup(void) {
    return 0;
}
int32_t PartyXblCompleteGetTokenAndSignatureRequest(void) {
    return 0;
}
int32_t PartyXblCreateLocalChatUser(void) {
    return 0;
}
int32_t PartyXblCreateRemoteChatUser(void) {
    return 0;
}
int32_t PartyXblDestroyChatUser(void) {
    return 0;
}
int32_t PartyXblFinishProcessingStateChanges(void) {
    return 0;
}
int32_t PartyXblGetChatUsers(void) {
    return 0;
}
int32_t PartyXblGetEntityIdsFromXboxLiveUserIds(void) {
    return 0;
}
int32_t PartyXblGetErrorMessage(void) {
    return 0;
}
int32_t PartyXblInitialize(const char* id, void** out) {
    (void)id;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_handle++);
    }
    return 0;
}
int32_t PartyXblLoginToPlayFab(void) {
    return 0;
}
int32_t PartyXblSetMemoryCallbacks(void) {
    return 0;
}
int32_t PartyXblSetThreadAffinityMask(void) {
    return 0;
}
int32_t PartyXblStartProcessingStateChanges(void) {
    return 0;
}
