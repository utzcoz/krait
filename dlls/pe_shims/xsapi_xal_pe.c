// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

extern void OutputDebugStringA(const char* msg);
static uint64_t g_next_handle = 1u;

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:xsapi_xal] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

int32_t XblAchievementsGetAchievementAsync(void) {
    return 0;
}
int32_t XblAchievementsGetAchievementResult(void) {
    return 0;
}
int32_t XblAchievementsGetAchievementsForTitleIdAsync(void) {
    return 0;
}
int32_t XblAchievementsGetAchievementsForTitleIdResult(void) {
    return 0;
}
void XblAchievementsResultCloseHandle(void* h) {
    (void)h;
}
int32_t XblAchievementsResultDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblAchievementsResultGetAchievements(void) {
    return 0;
}
int32_t XblAchievementsResultGetNextAsync(void) {
    return 0;
}
int32_t XblAchievementsResultGetNextResult(void) {
    return 0;
}
int32_t XblAchievementsResultHasNext(void) {
    return 0;
}
int32_t XblAchievementsUpdateAchievementAsync(void) {
    return 0;
}
int32_t XblAchievementsUpdateAchievementForTitleIdAsync(void) {
    return 0;
}
int32_t XblAddServiceCallRoutedHandler(void) {
    return 0;
}
int32_t XblCleanupAsync(void) {
    return 0;
}
void XblContextCloseHandle(void* h) {
    (void)h;
}
int32_t XblContextCreateHandle(void* u, void** out) {
    (void)u;
    if (out) {
        *out = (void*)(uintptr_t)(g_next_handle++);
    }
    return 0;
}
int32_t XblContextDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblContextGetUser(void) {
    return 0;
}
int32_t XblContextGetXboxUserId(void) {
    return 0;
}
int32_t XblContextSettingsGetHttpRetryDelay(void) {
    return 0;
}
int32_t XblContextSettingsGetHttpTimeoutWindow(void) {
    return 0;
}
int32_t XblContextSettingsGetLongHttpTimeout(void) {
    return 0;
}
int32_t XblContextSettingsGetUseCrossPlatformQosServers(void) {
    return 0;
}
int32_t XblContextSettingsGetWebsocketTimeoutWindow(void) {
    return 0;
}
int32_t XblContextSettingsSetHttpRetryDelay(void) {
    return 0;
}
int32_t XblContextSettingsSetHttpTimeoutWindow(void) {
    return 0;
}
int32_t XblContextSettingsSetLongHttpTimeout(void) {
    return 0;
}
int32_t XblContextSettingsSetUseCrossPlatformQosServers(void) {
    return 0;
}
int32_t XblContextSettingsSetWebsocketTimeoutWindow(void) {
    return 0;
}
int32_t XblDisableAssertsForXboxLiveThrottlingInDevSandboxes(void) {
    return 0;
}
int32_t XblEventsWriteInGameEvent(void) {
    return 0;
}
int32_t XblFormatSecureDeviceAddress(void) {
    return 0;
}
int32_t XblGetAsyncQueue(void) {
    return 0;
}
uint32_t XblGetErrorCondition(int32_t hr) {
    return hr == 0 ? 0u : 1u;
}
int32_t XblGetScid(const char** out) {
    if (out) {
        *out = "00000000-0000-0000-0000-000000000000";
    }
    return 0;
}
void XblHttpCallCloseHandle(void* h) {
    (void)h;
}
int32_t XblHttpCallCreate(void) {
    return 0;
}
int32_t XblHttpCallDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblHttpCallGetHeader(void) {
    return 0;
}
int32_t XblHttpCallGetHeaderAtIndex(void) {
    return 0;
}
int32_t XblHttpCallGetNetworkErrorCode(void) {
    return 0;
}
int32_t XblHttpCallGetNumHeaders(void) {
    return 0;
}
int32_t XblHttpCallGetPlatformNetworkErrorMessage(void) {
    return 0;
}
int32_t XblHttpCallGetRequestUrl(void) {
    return 0;
}
int32_t XblHttpCallGetResponseBodyBytes(void) {
    return 0;
}
int32_t XblHttpCallGetResponseBodyBytesSize(void) {
    return 0;
}
int32_t XblHttpCallGetResponseString(void) {
    return 0;
}
int32_t XblHttpCallGetStatusCode(void) {
    return 0;
}
int32_t XblHttpCallPerformAsync(void) {
    return 0;
}
int32_t XblHttpCallRequestSetHeader(void) {
    return 0;
}
int32_t XblHttpCallRequestSetLongHttpCall(void) {
    return 0;
}
int32_t XblHttpCallRequestSetRequestBodyBytes(void) {
    return 0;
}
int32_t XblHttpCallRequestSetRequestBodyString(void) {
    return 0;
}
int32_t XblHttpCallRequestSetRetryAllowed(void) {
    return 0;
}
int32_t XblHttpCallRequestSetRetryCacheId(void) {
    return 0;
}
int32_t XblHttpCallSetTracing(void) {
    return 0;
}
int32_t XblInitialize(void) {
    return 0;
}
int32_t XblLeaderboardGetLeaderboardAsync(void) {
    return 0;
}
int32_t XblLeaderboardGetLeaderboardResult(void) {
    return 0;
}
int32_t XblLeaderboardGetLeaderboardResultSize(void) {
    return 0;
}
int32_t XblLeaderboardResultGetNextAsync(void) {
    return 0;
}
int32_t XblLeaderboardResultGetNextResult(void) {
    return 0;
}
int32_t XblLeaderboardResultGetNextResultSize(void) {
    return 0;
}
int32_t XblMatchmakingCreateMatchTicketAsync(void) {
    return 0;
}
int32_t XblMatchmakingCreateMatchTicketResult(void) {
    return 0;
}
int32_t XblMatchmakingDeleteMatchTicketAsync(void) {
    return 0;
}
int32_t XblMatchmakingGetHopperStatisticsAsync(void) {
    return 0;
}
int32_t XblMatchmakingGetHopperStatisticsResult(void) {
    return 0;
}
int32_t XblMatchmakingGetHopperStatisticsResultSize(void) {
    return 0;
}
int32_t XblMatchmakingGetMatchTicketDetailsAsync(void) {
    return 0;
}
int32_t XblMatchmakingGetMatchTicketDetailsResult(void) {
    return 0;
}
int32_t XblMatchmakingGetMatchTicketDetailsResultSize(void) {
    return 0;
}
int32_t XblMemGetFunctions(void) {
    return 0;
}
int32_t XblMemSetFunctions(void) {
    return 0;
}
int32_t XblMultiplayerActivityDeleteActivityAsync(void) {
    return 0;
}
int32_t XblMultiplayerActivityFlushRecentPlayersAsync(void) {
    return 0;
}
int32_t XblMultiplayerActivityGetActivityAsync(void) {
    return 0;
}
int32_t XblMultiplayerActivityGetActivityResult(void) {
    return 0;
}
int32_t XblMultiplayerActivityGetActivityResultSize(void) {
    return 0;
}
int32_t XblMultiplayerActivitySendInvitesAsync(void) {
    return 0;
}
int32_t XblMultiplayerActivitySetActivityAsync(void) {
    return 0;
}
int32_t XblMultiplayerActivityUpdateRecentPlayers(void) {
    return 0;
}
int32_t XblMultiplayerAddConnectionIdChangedHandler(void) {
    return 0;
}
int32_t XblMultiplayerAddSessionChangedHandler(void) {
    return 0;
}
int32_t XblMultiplayerAddSubscriptionLostHandler(void) {
    return 0;
}
int32_t XblMultiplayerClearActivityAsync(void) {
    return 0;
}
int32_t XblMultiplayerCreateSearchHandleAsync(void) {
    return 0;
}
int32_t XblMultiplayerCreateSearchHandleResult(void) {
    return 0;
}
int32_t XblMultiplayerDeleteSearchHandleAsync(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsFindMatchCompleted(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsMember(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsMembers(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsMembersCount(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsPerformQoSMeasurements(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsPropertiesJson(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsTournamentGameSessionReady(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsTournamentRegistrationStateChanged(void) {
    return 0;
}
int32_t XblMultiplayerEventArgsXuid(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesForSocialGroupAsync(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesForSocialGroupResult(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesForSocialGroupResultCount(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesForUsersAsync(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesForUsersResult(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesForUsersResultCount(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForSocialGroupAsync(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForSocialGroupResult(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForSocialGroupResultSize(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForUsersAsync(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForUsersResult(void) {
    return 0;
}
int32_t XblMultiplayerGetActivitiesWithPropertiesForUsersResultSize(void) {
    return 0;
}
int32_t XblMultiplayerGetSearchHandlesAsync(void) {
    return 0;
}
int32_t XblMultiplayerGetSearchHandlesResult(void) {
    return 0;
}
int32_t XblMultiplayerGetSearchHandlesResultCount(void) {
    return 0;
}
int32_t XblMultiplayerGetSessionAsync(void) {
    return 0;
}
int32_t XblMultiplayerGetSessionByHandleAsync(void) {
    return 0;
}
int32_t XblMultiplayerGetSessionByHandleResult(void) {
    return 0;
}
int32_t XblMultiplayerGetSessionResult(void) {
    return 0;
}
int32_t XblMultiplayerManagerAutoFillMembersDuringMatchmaking(void) {
    return 0;
}
int32_t XblMultiplayerManagerCancelMatch(void) {
    return 0;
}
int32_t XblMultiplayerManagerDoWork(void) {
    return 0;
}
int32_t XblMultiplayerManagerEstimatedMatchWaitTime(void) {
    return 0;
}
int32_t XblMultiplayerManagerFindMatch(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionActive(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionConstants(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionCorrelationId(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionIsHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionMembers(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionMembersCount(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionPropertiesJson(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionSessionReference(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionSetProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionSetSynchronizedHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerGameSessionSetSynchronizedProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerInitialize(void) {
    return 0;
}
int32_t XblMultiplayerManagerJoinGame(void) {
    return 0;
}
int32_t XblMultiplayerManagerJoinGameFromLobby(void) {
    return 0;
}
int32_t XblMultiplayerManagerJoinLobby(void) {
    return 0;
}
int32_t XblMultiplayerManagerJoinability(void) {
    return 0;
}
int32_t XblMultiplayerManagerLeaveGame(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionAddLocalUser(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionConstants(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionCorrelationId(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionDeleteLocalMemberProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionInviteFriends(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionInviteUsers(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionIsHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionLastTournamentTeamResult(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionLocalMembers(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionLocalMembersCount(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionMembers(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionMembersCount(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionPropertiesJson(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionRemoveLocalUser(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSessionReference(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSetLocalMemberConnectionAddress(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSetLocalMemberProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSetProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSetSynchronizedHost(void) {
    return 0;
}
int32_t XblMultiplayerManagerLobbySessionSetSynchronizedProperties(void) {
    return 0;
}
int32_t XblMultiplayerManagerMatchStatus(void) {
    return 0;
}
int32_t XblMultiplayerManagerMemberAreMembersOnSameDevice(void) {
    return 0;
}
int32_t XblMultiplayerManagerSetAutoFillMembersDuringMatchmaking(void) {
    return 0;
}
int32_t XblMultiplayerManagerSetJoinability(void) {
    return 0;
}
int32_t XblMultiplayerManagerSetQosMeasurements(void) {
    return 0;
}
int32_t XblMultiplayerQuerySessionsAsync(void) {
    return 0;
}
int32_t XblMultiplayerQuerySessionsResult(void) {
    return 0;
}
int32_t XblMultiplayerQuerySessionsResultCount(void) {
    return 0;
}
int32_t XblMultiplayerRemoveConnectionIdChangedHandler(void) {
    return 0;
}
int32_t XblMultiplayerRemoveSessionChangedHandler(void) {
    return 0;
}
int32_t XblMultiplayerRemoveSubscriptionLostHandler(void) {
    return 0;
}
void XblMultiplayerSearchHandleCloseHandle(void* h) {
    (void)h;
}
int32_t XblMultiplayerSearchHandleDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblMultiplayerSearchHandleGetCreationTime(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetCustomSessionPropertiesJson(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetId(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetJoinRestriction(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetMemberCounts(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetNumberAttributes(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetSessionClosed(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetSessionOwnerXuids(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetSessionReference(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetStringAttributes(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetTags(void) {
    return 0;
}
int32_t XblMultiplayerSearchHandleGetVisibility(void) {
    return 0;
}
int32_t XblMultiplayerSendInvitesAsync(void) {
    return 0;
}
int32_t XblMultiplayerSendInvitesResult(void) {
    return 0;
}
int32_t XblMultiplayerSessionAddMemberReservation(void) {
    return 0;
}
int32_t XblMultiplayerSessionArbitrationServer(void) {
    return 0;
}
int32_t XblMultiplayerSessionArbitrationStatus(void) {
    return 0;
}
void XblMultiplayerSessionCloseHandle(void* h) {
    (void)h;
}
int32_t XblMultiplayerSessionCompare(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetArbitrationTimeouts(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetCapabilities(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetCloudComputePackageJson(void) {
    return 0;
}
void XblMultiplayerSessionConstantsSetMaxMembersInSession(void* h, uint32_t m) {
    (void)h;
    (void)m;
}
int32_t XblMultiplayerSessionConstantsSetMeasurementServerAddressesJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetMemberInitialization(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetPeerToHostRequirements(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetPeerToPeerRequirements(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetQosConnectivityMetrics(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetTimeouts(void) {
    return 0;
}
int32_t XblMultiplayerSessionConstantsSetVisibility(void) {
    return 0;
}
int32_t XblMultiplayerSessionCreateHandle(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUser(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserDeleteCustomPropertyJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetCustomPropertyJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetEncounters(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetGroups(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetMembersInGroup(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetQosMeasurements(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetRoles(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetSecureDeviceAddressBase64(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetServerQosMeasurements(void) {
    return 0;
}
int32_t XblMultiplayerSessionCurrentUserSetStatus(void) {
    return 0;
}
int32_t XblMultiplayerSessionDeleteCustomPropertyJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblMultiplayerSessionEtag(void) {
    return 0;
}
int32_t XblMultiplayerSessionGetInfo(void) {
    return 0;
}
int32_t XblMultiplayerSessionGetInitializationInfo(void) {
    return 0;
}
int32_t XblMultiplayerSessionGetMember(void) {
    return 0;
}
int32_t XblMultiplayerSessionGetRoleByName(void) {
    return 0;
}
int32_t XblMultiplayerSessionHostCandidates(void) {
    return 0;
}
int32_t XblMultiplayerSessionJoin(void) {
    return 0;
}
int32_t XblMultiplayerSessionLeave(void) {
    return 0;
}
int32_t XblMultiplayerSessionMatchmakingServer(void) {
    return 0;
}
int32_t XblMultiplayerSessionMembers(void) {
    return 0;
}
int32_t XblMultiplayerSessionMembersAccepted(void) {
    return 0;
}
int32_t XblMultiplayerSessionPropertiesSetJoinRestriction(void) {
    return 0;
}
int32_t XblMultiplayerSessionPropertiesSetKeywords(void) {
    return 0;
}
int32_t XblMultiplayerSessionPropertiesSetReadRestriction(void) {
    return 0;
}
int32_t XblMultiplayerSessionPropertiesSetTurnCollection(void) {
    return 0;
}
int32_t XblMultiplayerSessionRawServersJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionReferenceCreate(void) {
    return 0;
}
int32_t XblMultiplayerSessionReferenceIsValid(void) {
    return 0;
}
int32_t XblMultiplayerSessionReferenceParseFromUriPath(void) {
    return 0;
}
int32_t XblMultiplayerSessionReferenceToUriPath(void) {
    return 0;
}
int32_t XblMultiplayerSessionRoleTypes(void) {
    return 0;
}
int32_t XblMultiplayerSessionSessionConstants(void) {
    return 0;
}
int32_t XblMultiplayerSessionSessionProperties(void) {
    return 0;
}
int32_t XblMultiplayerSessionSessionReference(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetAllocateCloudCompute(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetClosed(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetCustomPropertyJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetHostDeviceToken(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetInitializationSucceeded(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetLocked(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetMatchmakingResubmit(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetMatchmakingServerConnectionPath(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetMatchmakingTargetSessionConstantsJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetMutableRoleSettings(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetRawServersJson(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetServerConnectionStringCandidates(void) {
    return 0;
}
int32_t XblMultiplayerSessionSetSessionChangeSubscription(void) {
    return 0;
}
int32_t XblMultiplayerSessionSubscribedChangeTypes(void) {
    return 0;
}
int32_t XblMultiplayerSessionTimeOfSession(void) {
    return 0;
}
int32_t XblMultiplayerSessionTournamentsServer(void) {
    return 0;
}
int32_t XblMultiplayerSessionWriteStatus(void) {
    return 0;
}
int32_t XblMultiplayerSetActivityAsync(void) {
    return 0;
}
int32_t XblMultiplayerSetSubscriptionsEnabled(void) {
    return 0;
}
int32_t XblMultiplayerSetTransferHandleAsync(void) {
    return 0;
}
int32_t XblMultiplayerSetTransferHandleResult(void) {
    return 0;
}
int32_t XblMultiplayerSubscriptionsEnabled(void) {
    return 0;
}
int32_t XblMultiplayerWriteSessionAsync(void) {
    return 0;
}
int32_t XblMultiplayerWriteSessionByHandleAsync(void) {
    return 0;
}
int32_t XblMultiplayerWriteSessionByHandleResult(void) {
    return 0;
}
int32_t XblMultiplayerWriteSessionResult(void) {
    return 0;
}
int32_t XblPresenceAddDevicePresenceChangedHandler(void) {
    return 0;
}
int32_t XblPresenceAddTitlePresenceChangedHandler(void) {
    return 0;
}
int32_t XblPresenceGetPresenceAsync(void) {
    return 0;
}
int32_t XblPresenceGetPresenceForMultipleUsersAsync(void) {
    return 0;
}
int32_t XblPresenceGetPresenceForMultipleUsersResult(void) {
    return 0;
}
int32_t XblPresenceGetPresenceForMultipleUsersResultCount(void) {
    return 0;
}
int32_t XblPresenceGetPresenceForSocialGroupAsync(void) {
    return 0;
}
int32_t XblPresenceGetPresenceForSocialGroupResult(void) {
    return 0;
}
int32_t XblPresenceGetPresenceForSocialGroupResultCount(void) {
    return 0;
}
int32_t XblPresenceGetPresenceResult(void) {
    return 0;
}
void XblPresenceRecordCloseHandle(void* h) {
    (void)h;
}
int32_t XblPresenceRecordDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblPresenceRecordGetDeviceRecords(void) {
    return 0;
}
int32_t XblPresenceRecordGetUserState(void) {
    return 0;
}
int32_t XblPresenceRecordGetXuid(void) {
    return 0;
}
int32_t XblPresenceRemoveDevicePresenceChangedHandler(void) {
    return 0;
}
int32_t XblPresenceRemoveTitlePresenceChangedHandler(void) {
    return 0;
}
int32_t XblPresenceSetPresenceAsync(void) {
    return 0;
}
int32_t XblPresenceSubscribeToDevicePresenceChange(void) {
    return 0;
}
int32_t XblPresenceSubscribeToTitlePresenceChange(void) {
    return 0;
}
int32_t XblPresenceUnsubscribeFromDevicePresenceChange(void) {
    return 0;
}
int32_t XblPresenceUnsubscribeFromTitlePresenceChange(void) {
    return 0;
}
int32_t XblPrivacyBatchCheckPermissionAsync(void) {
    return 0;
}
int32_t XblPrivacyBatchCheckPermissionResult(void) {
    return 0;
}
int32_t XblPrivacyBatchCheckPermissionResultSize(void) {
    return 0;
}
int32_t XblPrivacyCheckPermissionAsync(void) {
    return 0;
}
int32_t XblPrivacyCheckPermissionForAnonymousUserAsync(void) {
    return 0;
}
int32_t XblPrivacyCheckPermissionForAnonymousUserResult(void) {
    return 0;
}
int32_t XblPrivacyCheckPermissionForAnonymousUserResultSize(void) {
    return 0;
}
int32_t XblPrivacyCheckPermissionResult(void) {
    return 0;
}
int32_t XblPrivacyCheckPermissionResultSize(void) {
    return 0;
}
int32_t XblPrivacyGetAvoidListAsync(void) {
    return 0;
}
int32_t XblPrivacyGetAvoidListResult(void) {
    return 0;
}
int32_t XblPrivacyGetAvoidListResultCount(void) {
    return 0;
}
int32_t XblPrivacyGetMuteListAsync(void) {
    return 0;
}
int32_t XblPrivacyGetMuteListResult(void) {
    return 0;
}
int32_t XblPrivacyGetMuteListResultCount(void) {
    return 0;
}
int32_t XblProfileGetUserProfileAsync(void) {
    return 0;
}
int32_t XblProfileGetUserProfileResult(void) {
    return 0;
}
int32_t XblProfileGetUserProfilesAsync(void) {
    return 0;
}
int32_t XblProfileGetUserProfilesForSocialGroupAsync(void) {
    return 0;
}
int32_t XblProfileGetUserProfilesForSocialGroupResult(void) {
    return 0;
}
int32_t XblProfileGetUserProfilesForSocialGroupResultCount(void) {
    return 0;
}
int32_t XblProfileGetUserProfilesResult(void) {
    return 0;
}
int32_t XblProfileGetUserProfilesResultCount(void) {
    return 0;
}
int32_t XblRealTimeActivityActivate(void) {
    return 0;
}
int32_t XblRealTimeActivityAddConnectionStateChangeHandler(void) {
    return 0;
}
int32_t XblRealTimeActivityAddResyncHandler(void) {
    return 0;
}
int32_t XblRealTimeActivityAddSubscriptionErrorHandler(void) {
    return 0;
}
int32_t XblRealTimeActivityDeactivate(void) {
    return 0;
}
int32_t XblRealTimeActivityRemoveConnectionStateChangeHandler(void) {
    return 0;
}
int32_t XblRealTimeActivityRemoveResyncHandler(void) {
    return 0;
}
int32_t XblRealTimeActivityRemoveSubscriptionErrorHandler(void) {
    return 0;
}
int32_t XblRealTimeActivitySubscriptionGetId(void) {
    return 0;
}
int32_t XblRealTimeActivitySubscriptionGetState(void) {
    return 0;
}
int32_t XblRemoveServiceCallRoutedHandler(void) {
    return 0;
}
int32_t XblSetOverrideConfiguration(void) {
    return 0;
}
int32_t XblSocialAddSocialRelationshipChangedHandler(void) {
    return 0;
}
int32_t XblSocialGetSocialRelationshipsAsync(void) {
    return 0;
}
int32_t XblSocialGetSocialRelationshipsResult(void) {
    return 0;
}
int32_t XblSocialManagerAddLocalUser(void) {
    return 0;
}
int32_t XblSocialManagerCreateSocialUserGroupFromFilters(void) {
    return 0;
}
int32_t XblSocialManagerCreateSocialUserGroupFromList(void) {
    return 0;
}
int32_t XblSocialManagerDestroySocialUserGroup(void) {
    return 0;
}
int32_t XblSocialManagerDoWork(void) {
    return 0;
}
int32_t XblSocialManagerGetLocalUserCount(void) {
    return 0;
}
int32_t XblSocialManagerGetLocalUsers(void) {
    return 0;
}
uint8_t XblSocialManagerPresenceRecordIsUserPlayingTitle(void* r, uint32_t t) {
    (void)r;
    (void)t;
    return 0u;
}
int32_t XblSocialManagerRemoveLocalUser(void) {
    return 0;
}
int32_t XblSocialManagerSetRichPresencePollingStatus(void) {
    return 0;
}
int32_t XblSocialManagerUpdateSocialUserGroup(void) {
    return 0;
}
int32_t XblSocialManagerUserGroupGetFilters(void) {
    return 0;
}
int32_t XblSocialManagerUserGroupGetLocalUser(void) {
    return 0;
}
int32_t XblSocialManagerUserGroupGetType(void) {
    return 0;
}
int32_t XblSocialManagerUserGroupGetUsers(void) {
    return 0;
}
int32_t XblSocialManagerUserGroupGetUsersTrackedByGroup(void) {
    return 0;
}
void XblSocialRelationshipResultCloseHandle(void* h) {
    (void)h;
}
int32_t XblSocialRelationshipResultDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblSocialRelationshipResultGetNextAsync(void) {
    return 0;
}
int32_t XblSocialRelationshipResultGetNextResult(void) {
    return 0;
}
int32_t XblSocialRelationshipResultGetRelationships(void) {
    return 0;
}
int32_t XblSocialRelationshipResultGetTotalCount(void) {
    return 0;
}
int32_t XblSocialRelationshipResultHasNext(void) {
    return 0;
}
int32_t XblSocialRemoveSocialRelationshipChangedHandler(void) {
    return 0;
}
int32_t XblSocialSubmitBatchReputationFeedbackAsync(void) {
    return 0;
}
int32_t XblSocialSubmitReputationFeedbackAsync(void) {
    return 0;
}
int32_t XblSocialSubscribeToSocialRelationshipChange(void) {
    return 0;
}
int32_t XblSocialUnsubscribeFromSocialRelationshipChange(void) {
    return 0;
}
int32_t XblStringVerifyStringAsync(void) {
    return 0;
}
int32_t XblStringVerifyStringResult(void) {
    return 0;
}
int32_t XblStringVerifyStringResultSize(void) {
    return 0;
}
int32_t XblStringVerifyStringsAsync(void) {
    return 0;
}
int32_t XblStringVerifyStringsResult(void) {
    return 0;
}
int32_t XblStringVerifyStringsResultSize(void) {
    return 0;
}
int32_t XblTitleManagedStatsDeleteStatsAsync(void) {
    return 0;
}
int32_t XblTitleManagedStatsUpdateStatsAsync(void) {
    return 0;
}
int32_t XblTitleManagedStatsWriteAsync(void) {
    return 0;
}
void XblTitleStorageBlobMetadataResultCloseHandle(void* h) {
    (void)h;
}
int32_t XblTitleStorageBlobMetadataResultDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XblTitleStorageBlobMetadataResultGetItems(void) {
    return 0;
}
int32_t XblTitleStorageBlobMetadataResultGetNextAsync(void) {
    return 0;
}
int32_t XblTitleStorageBlobMetadataResultGetNextResult(void) {
    return 0;
}
int32_t XblTitleStorageBlobMetadataResultHasNext(void) {
    return 0;
}
int32_t XblTitleStorageDeleteBlobAsync(void) {
    return 0;
}
int32_t XblTitleStorageDownloadBlobAsync(void) {
    return 0;
}
int32_t XblTitleStorageDownloadBlobResult(void) {
    return 0;
}
int32_t XblTitleStorageGetBlobMetadataAsync(void) {
    return 0;
}
int32_t XblTitleStorageGetBlobMetadataResult(void) {
    return 0;
}
int32_t XblTitleStorageGetQuotaAsync(void) {
    return 0;
}
int32_t XblTitleStorageGetQuotaResult(void) {
    return 0;
}
int32_t XblTitleStorageUploadBlobAsync(void) {
    return 0;
}
int32_t XblTitleStorageUploadBlobResult(void) {
    return 0;
}
int32_t XblUserStatisticsAddStatisticChangedHandler(void) {
    return 0;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsAsync(void) {
    return 0;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsAsync(void) {
    return 0;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsResult(void) {
    return 0;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsResultSize(void) {
    return 0;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsResult(void) {
    return 0;
}
int32_t XblUserStatisticsGetMultipleUserStatisticsResultSize(void) {
    return 0;
}
int32_t XblUserStatisticsGetSingleUserStatisticAsync(void) {
    return 0;
}
int32_t XblUserStatisticsGetSingleUserStatisticResult(void) {
    return 0;
}
int32_t XblUserStatisticsGetSingleUserStatisticResultSize(void) {
    return 0;
}
int32_t XblUserStatisticsGetSingleUserStatisticsAsync(void) {
    return 0;
}
int32_t XblUserStatisticsGetSingleUserStatisticsResult(void) {
    return 0;
}
int32_t XblUserStatisticsGetSingleUserStatisticsResultSize(void) {
    return 0;
}
int32_t XblUserStatisticsRemoveStatisticChangedHandler(void) {
    return 0;
}
int32_t XblUserStatisticsSubscribeToStatisticChange(void) {
    return 0;
}
int32_t XblUserStatisticsUnsubscribeFromStatisticChange(void) {
    return 0;
}
int32_t XblWrapper_XblInitialize(void) {
    return 0;
}

int32_t XalAddUserWithUiAsync(void) {
    return 0;
}
int32_t XalAddUserWithUiResult(void) {
    return 0;
}
int32_t XalCleanupAsync(void) {
    return 0;
}
int32_t XalCleanupResult(void) {
    return 0;
}
int32_t XalFindUserByLocalId(void) {
    return 0;
}
uint8_t XalGetDeviceUserIsPresent(void) {
    return 1u;
}
uint32_t XalGetMaxUsers(void) {
    return 4u;
}
int32_t XalGetVersion(uint32_t* ma, uint32_t* mi, uint32_t* b) {
    if (ma) {
        *ma = 2u;
    }
    if (mi) {
        *mi = 0u;
    }
    if (b) {
        *b = 0u;
    }
    return 0;
}
int32_t XalInitialize(void) {
    return 0;
}
int32_t XalMemGetFunctions(void) {
    return 0;
}
int32_t XalMemSetFunctions(void) {
    return 0;
}
int32_t XalPlatformStorageClearResult(void) {
    return 0;
}
int32_t XalPlatformStorageReadResult(void) {
    return 0;
}
int32_t XalPlatformStorageSetEventHandlers(void) {
    return 0;
}
int32_t XalPlatformStorageWriteResult(void) {
    return 0;
}
int32_t XalPlatformWebSetEventHandler(void) {
    return 0;
}
int32_t XalPlatformWebShowUrlResult(void) {
    return 0;
}
int32_t XalSignOutUserAsync(void) {
    return 0;
}
int32_t XalSignOutUserResult(void) {
    return 0;
}
int32_t XalTryAddDefaultUserSilentlyAsync(void) {
    return 0;
}
int32_t XalTryAddDefaultUserSilentlyResult(void) {
    return 0;
}
int32_t XalUserCheckPrivilege(void) {
    return 0;
}
void XalUserCloseHandle(void* h) {
    (void)h;
}
int32_t XalUserCompare(void) {
    return 0;
}
int32_t XalUserDuplicateHandle(void* h, void** out) {
    if (out) {
        *out = h;
    }
    return 0;
}
int32_t XalUserGetAgeGroup(void) {
    return 0;
}
int32_t XalUserGetGamerPictureAsync(void) {
    return 0;
}
int32_t XalUserGetGamerPictureResult(void) {
    return 0;
}
int32_t XalUserGetGamerPictureResultSize(void) {
    return 0;
}
int32_t XalUserGetGamertag(void) {
    return 0;
}
int32_t XalUserGetId(void) {
    return 0;
}
int32_t XalUserGetIsGuest(void) {
    return 0;
}
int32_t XalUserGetLocalId(void) {
    return 0;
}
int32_t XalUserGetState(void) {
    return 0;
}
int32_t XalUserGetTokenAndSignatureSilentlyAsync(void) {
    return 0;
}
int32_t XalUserGetTokenAndSignatureSilentlyResult(void) {
    return 0;
}
int32_t XalUserGetTokenAndSignatureSilentlyResultSize(void) {
    return 0;
}
int32_t XalUserIsDevice(void) {
    return 0;
}
int32_t XalUserRegisterForChangeEvent(void) {
    return 0;
}
int32_t XalUserResolveIssueWithUiAsync(void) {
    return 0;
}
int32_t XalUserResolveIssueWithUiResult(void) {
    return 0;
}
int32_t XalUserUnregisterForChangeEvent(void) {
    return 0;
}
