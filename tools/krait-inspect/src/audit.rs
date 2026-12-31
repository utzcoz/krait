// SPDX-License-Identifier: GPL-3.0-only

use crate::manifest::{parse_microsoft_game_config, GameManifest};
use crate::pe::{parse_pe, ImportSymbol};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DllCategory {
    Bundled,
    WineWin32,
    ProtonGraphicsAudioInput,
    XboxGdk,
    XboxConsole,
    ExternalUnknown,
}

impl DllCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            DllCategory::Bundled => "bundled",
            DllCategory::WineWin32 => "wine_win32",
            DllCategory::ProtonGraphicsAudioInput => "proton_gfx_audio_input",
            DllCategory::XboxGdk => "xbox_gdk",
            DllCategory::XboxConsole => "xbox_console",
            DllCategory::ExternalUnknown => "external_unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditedBinary {
    pub rel_path: String,
    pub subsystem: u16,
    pub subsystem_name: String,
    pub is_pe32_plus: bool,
    pub import_dll_count: usize,
    pub export_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditedDll {
    pub name: String,
    pub category: DllCategory,
    pub total_symbols: usize,
    pub implemented_symbols: Vec<String>,
    pub missing_symbols: Vec<String>,
    pub imported_by: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct GameAuditReport {
    pub root: String,
    pub manifest: Option<GameManifest>,
    pub binaries: Vec<AuditedBinary>,
    pub parse_warnings: Vec<String>,
    pub dlls: Vec<AuditedDll>,
}

const XAL_EXPORTS: &[&str] = &[
    "XalAddUserWithUiAsync",
    "XalAddUserWithUiResult",
    "XalCleanupAsync",
    "XalCleanupResult",
    "XalFindUserByLocalId",
    "XalGetDeviceUserIsPresent",
    "XalGetMaxUsers",
    "XalGetVersion",
    "XalInitialize",
    "XalMemGetFunctions",
    "XalMemSetFunctions",
    "XalPlatformStorageClearResult",
    "XalPlatformStorageReadResult",
    "XalPlatformStorageSetEventHandlers",
    "XalPlatformStorageWriteResult",
    "XalPlatformWebSetEventHandler",
    "XalPlatformWebShowUrlResult",
    "XalSignOutUserAsync",
    "XalSignOutUserResult",
    "XalTryAddDefaultUserSilentlyAsync",
    "XalTryAddDefaultUserSilentlyResult",
    "XalUserCheckPrivilege",
    "XalUserCloseHandle",
    "XalUserCompare",
    "XalUserDuplicateHandle",
    "XalUserGetAgeGroup",
    "XalUserGetGamerPictureAsync",
    "XalUserGetGamerPictureResult",
    "XalUserGetGamerPictureResultSize",
    "XalUserGetGamertag",
    "XalUserGetId",
    "XalUserGetIsGuest",
    "XalUserGetLocalId",
    "XalUserGetState",
    "XalUserGetTokenAndSignatureSilentlyAsync",
    "XalUserGetTokenAndSignatureSilentlyResult",
    "XalUserGetTokenAndSignatureSilentlyResultSize",
    "XalUserIsDevice",
    "XalUserRegisterForChangeEvent",
    "XalUserResolveIssueWithUiAsync",
    "XalUserResolveIssueWithUiResult",
    "XalUserUnregisterForChangeEvent",
];

const PLAYFAB_CORE_EXPORTS: &[&str] = &[
    "PFAuthenticationLoginWithCustomIDAsync",
    "PFAuthenticationLoginWithCustomIDResult",
    "PFAuthenticationLoginWithXUserAsync",
    "PFAuthenticationLoginWithXUserResult",
    "PFAuthenticationReLoginWithXUserAsync",
    "PFAuthenticationReLoginWithXUserResult",
    "PFAuthenticationValidateEntityTokenAsync",
    "PFAuthenticationValidateEntityTokenResult",
    "PFEntityCloseHandle",
    "PFEntityDuplicateHandle",
    "PFEntityGetAPIEndpoint",
    "PFEntityGetAPIEndpointSize",
    "PFEntityGetEntityKey",
    "PFEntityGetEntityKeySize",
    "PFEntityGetEntityTokenAsync",
    "PFEntityGetEntityTokenResult",
    "PFEntityGetEntityTokenResultSize",
    "PFEntityRegisterTokenExpiredEventHandler",
    "PFEntityRegisterTokenRefreshedEventHandler",
    "PFEntityUnregisterTokenExpiredEventHandler",
    "PFEntityUnregisterTokenRefreshedEventHandler",
    "PFEventPipelineCloseHandle",
    "PFEventPipelineCreateTelemetryPipelineHandleWithEntity",
    "PFEventPipelineEmitEvent",
    "PFInitialize",
    "PFLocalUserCloseHandle",
    "PFLocalUserCreateHandleWithXboxUser",
    "PFLocalUserDuplicateHandle",
    "PFLocalUserGetEntityHandle",
    "PFLocalUserTryLoginAsync",
    "PFLocalUserTryLoginResult",
    "PFMemGetFunctions",
    "PFMemIsUsingCustomMemoryFunctions",
    "PFMemSetFunctions",
    "PFServiceConfigCloseHandle",
    "PFServiceConfigCreateHandle",
    "PFServiceConfigDuplicateHandle",
    "PFServiceConfigGetAPIEndpoint",
    "PFServiceConfigGetAPIEndpointSize",
    "PFServiceConfigGetTitleId",
    "PFServiceConfigGetTitleIdSize",
    "PFTraceEnableTraceToFile",
    "PFTraceGetTraceLevel",
    "PFTraceSetTraceLevel",
    "PFUninitializeAsync",
    "PFUninitializeResult",
];

const PLAYFAB_SERVICES_EXPORTS: &[&str] = &[
    "PFCatalogSearchItemsAsync",
    "PFCatalogSearchItemsResult",
    "PFCatalogSearchItemsResultSize",
    "PFCloudScriptExecuteEntityCloudScriptAsync",
    "PFCloudScriptExecuteEntityCloudScriptResult",
    "PFCloudScriptExecuteEntityCloudScriptResultSize",
    "PFDataGetObjectsAsync",
    "PFDataGetObjectsResult",
    "PFDataGetObjectsResultSize",
    "PFDataSetObjectsAsync",
    "PFDataSetObjectsResult",
    "PFFriendsClientGetFriendsListAsync",
    "PFFriendsClientGetFriendsListResult",
    "PFFriendsClientGetFriendsListResultSize",
    "PFInventoryGetInventoryItemsAsync",
    "PFInventoryGetInventoryItemsResult",
    "PFInventoryGetInventoryItemsResultSize",
    "PFLeaderboardsGetLeaderboardAsync",
    "PFLeaderboardsGetLeaderboardResult",
    "PFLeaderboardsGetLeaderboardResultSize",
    "PFPlayerDataManagementClientGetUserDataAsync",
    "PFPlayerDataManagementClientGetUserDataResult",
    "PFPlayerDataManagementClientGetUserDataResultSize",
    "PFPlayerDataManagementClientUpdateUserDataAsync",
    "PFPlayerDataManagementClientUpdateUserDataResult",
    "PFProfilesGetProfileAsync",
    "PFProfilesGetProfileResult",
    "PFProfilesGetProfileResultSize",
    "PFServicesInitialize",
    "PFServicesUninitializeAsync",
    "PFServicesUninitializeResult",
    "PFStatisticsGetStatisticsAsync",
    "PFStatisticsGetStatisticsResult",
    "PFStatisticsGetStatisticsResultSize",
    "PFTitleDataManagementClientGetTitleDataAsync",
    "PFTitleDataManagementClientGetTitleDataResult",
    "PFTitleDataManagementClientGetTitleDataResultSize",
];

const PLAYFAB_GAMESAVE_EXPORTS: &[&str] = &[
    "PFGameSaveFilesAddUserWithUiAsync",
    "PFGameSaveFilesAddUserWithUiResult",
    "PFGameSaveFilesGetFolder",
    "PFGameSaveFilesGetFolderSize",
    "PFGameSaveFilesGetRemainingQuota",
    "PFGameSaveFilesInitialize",
    "PFGameSaveFilesIsConnectedToCloud",
    "PFGameSaveFilesResetCloudAsync",
    "PFGameSaveFilesResetCloudResult",
    "PFGameSaveFilesSetActiveDeviceChangedCallback",
    "PFGameSaveFilesSetUiActiveDeviceContentionResponse",
    "PFGameSaveFilesSetUiCallbacks",
    "PFGameSaveFilesSetUiConflictResponse",
    "PFGameSaveFilesSetUiOutOfStorageResponse",
    "PFGameSaveFilesSetUiProgressResponse",
    "PFGameSaveFilesSetUiSyncFailedResponse",
    "PFGameSaveFilesUninitializeAsync",
    "PFGameSaveFilesUninitializeResult",
    "PFGameSaveFilesUploadWithUiAsync",
    "PFGameSaveFilesUploadWithUiResult",
];

const PLAYFAB_MULTIPLAYER_EXPORTS: &[&str] = &[
    "PFLobbyAddMember",
    "PFLobbyArrangeJoinById",
    "PFLobbyForceRemoveMember",
    "PFLobbyGetAccessPolicy",
    "PFLobbyGetConnectionString",
    "PFLobbyGetLobbyId",
    "PFLobbyGetLobbyProperty",
    "PFLobbyGetLobbyPropertyKeys",
    "PFLobbyGetMaxMemberCount",
    "PFLobbyGetMemberConnectionStatus",
    "PFLobbyGetMemberProperty",
    "PFLobbyGetMemberPropertyKeys",
    "PFLobbyGetMembers",
    "PFLobbyGetMembershipLock",
    "PFLobbyGetOwner",
    "PFLobbyGetSearchProperty",
    "PFLobbyGetSearchPropertyKeys",
    "PFLobbyGetServer",
    "PFLobbyLeave",
    "PFLobbyLeaveAsServer",
    "PFLobbyPostUpdate",
    "PFLobbyPostUpdateAsServer",
    "PFLobbySendInvite",
    "PFLobbyServerDeleteLobby",
    "PFMatchmakingTicketCancel",
    "PFMatchmakingTicketCloseHandle",
    "PFMatchmakingTicketGetCustomContext",
    "PFMatchmakingTicketGetMatch",
    "PFMatchmakingTicketGetStatus",
    "PFMatchmakingTicketGetTicketId",
    "PFMatchmakingTicketSetCustomContext",
    "PFMultiplayerCreateAndClaimServerLobby",
    "PFMultiplayerCreateAndJoinLobby",
    "PFMultiplayerCreateMatchmakingTicket",
    "PFMultiplayerCreateServerBackfillTicket",
    "PFMultiplayerFindLobbies",
    "PFMultiplayerFinishProcessingLobbyStateChanges",
    "PFMultiplayerFinishProcessingMatchmakingStateChanges",
    "PFMultiplayerGetErrorMessage",
    "PFMultiplayerInitialize",
    "PFMultiplayerJoinLobby",
    "PFMultiplayerJoinLobbyAsServer",
    "PFMultiplayerJoinMatchmakingTicketFromId",
    "PFMultiplayerSetEntityToken",
    "PFMultiplayerSetMemoryCallbacks",
    "PFMultiplayerSetThreadAffinityMask",
    "PFMultiplayerStartProcessingLobbyStateChanges",
    "PFMultiplayerStartProcessingMatchmakingStateChanges",
    "PFMultiplayerUninitialize",
];

const PARTY_EXPORTS: &[&str] = &[
    "PartyCleanup",
    "PartyConnectToNetwork",
    "PartyCreateLocalUser",
    "PartyCreateLocalUserWithEntityType",
    "PartyCreateNewNetwork",
    "PartyDeserializeNetworkDescriptor",
    "PartyDestroyLocalUser",
    "PartyDeviceCreateChatControl",
    "PartyDeviceDestroyChatControl",
    "PartyEndpointCancelMessages",
    "PartyEndpointFlushLocalData",
    "PartyEndpointGetEntityId",
    "PartyEndpointGetLocalUser",
    "PartyEndpointGetUniqueIdentifier",
    "PartyEndpointSendMessage",
    "PartyFinishProcessingStateChanges",
    "PartyGetChatControls",
    "PartyGetErrorMessage",
    "PartyGetLocalDevice",
    "PartyGetLocalUsers",
    "PartyGetNetworks",
    "PartyGetOption",
    "PartyInitialize",
    "PartyLocalChatControlGetChatIndicator",
    "PartyLocalChatControlSendText",
    "PartyLocalChatControlSetAudioInputMuted",
    "PartyLocalChatControlSetAudioRenderVolume",
    "PartyLocalChatControlSetPermissions",
    "PartyLocalChatControlSetTextChatOptions",
    "PartyLocalChatControlSynthesizeTextToSpeech",
    "PartyNetworkAuthenticateLocalUser",
    "PartyNetworkConnectChatControl",
    "PartyNetworkCreateEndpoint",
    "PartyNetworkDestroyEndpoint",
    "PartyNetworkDisconnectChatControl",
    "PartyNetworkGetNetworkDescriptor",
    "PartyNetworkLeaveNetwork",
    "PartyNetworkRemoveLocalUser",
    "PartySerializeNetworkDescriptor",
    "PartySetMemoryCallbacks",
    "PartySetOption",
    "PartySetThreadAffinityMask",
    "PartyStartProcessingStateChanges",
];

const PARTY_XBL_EXPORTS: &[&str] = &[
    "PartyXblCleanup",
    "PartyXblCompleteGetTokenAndSignatureRequest",
    "PartyXblCreateLocalChatUser",
    "PartyXblCreateRemoteChatUser",
    "PartyXblDestroyChatUser",
    "PartyXblFinishProcessingStateChanges",
    "PartyXblGetChatUsers",
    "PartyXblGetEntityIdsFromXboxLiveUserIds",
    "PartyXblGetErrorMessage",
    "PartyXblInitialize",
    "PartyXblLoginToPlayFab",
    "PartyXblSetMemoryCallbacks",
    "PartyXblSetThreadAffinityMask",
    "PartyXblStartProcessingStateChanges",
];

const GAMECHAT2_EXPORTS: &[&str] = &[
    "GameChat2AddLocalUser",
    "GameChat2AddRemoteUser",
    "GameChat2Cleanup",
    "GameChat2FinishProcessingDataFrames",
    "GameChat2FinishProcessingStateChanges",
    "GameChat2GetCommunicationRelationship",
    "GameChat2GetMicrophoneMuted",
    "GameChat2GetRemoteUserMuted",
    "GameChat2GetUsers",
    "GameChat2Initialize",
    "GameChat2ProcessIncomingData",
    "GameChat2RemoveUser",
    "GameChat2SendChatText",
    "GameChat2SetAudioEncodingBitrate",
    "GameChat2SetCommunicationRelationship",
    "GameChat2SetMemoryCallbacks",
    "GameChat2SetMicrophoneMuted",
    "GameChat2SetRemoteUserMuted",
    "GameChat2SetSpeechToTextConversionPreference",
    "GameChat2SetThreadProcessor",
    "GameChat2StartProcessingDataFrames",
    "GameChat2StartProcessingStateChanges",
];

const LIBHTTPCLIENT_EXPORTS: &[&str] = &[
    "HCAddCallRoutedHandler",
    "HCAddWebSocketRoutedHandler",
    "HCCleanup",
    "HCCleanupAsync",
    "HCGetHttpCallPerformFunction",
    "HCGetLibVersion",
    "HCGetWebSocketConnectResult",
    "HCGetWebSocketFunctions",
    "HCGetWebSocketSendMessageResult",
    "HCHttpCallCloseHandle",
    "HCHttpCallCreate",
    "HCHttpCallDuplicateHandle",
    "HCHttpCallGetContext",
    "HCHttpCallGetId",
    "HCHttpCallGetRequestUrl",
    "HCHttpCallPerformAsync",
    "HCHttpCallRequestEnableGzipCompression",
    "HCHttpCallRequestGetHeader",
    "HCHttpCallRequestGetHeaderAtIndex",
    "HCHttpCallRequestGetNumHeaders",
    "HCHttpCallRequestGetRequestBodyBytes",
    "HCHttpCallRequestGetRequestBodyReadFunction",
    "HCHttpCallRequestGetRequestBodyString",
    "HCHttpCallRequestGetRetryAllowed",
    "HCHttpCallRequestGetRetryCacheId",
    "HCHttpCallRequestGetRetryDelay",
    "HCHttpCallRequestGetTimeout",
    "HCHttpCallRequestGetTimeoutWindow",
    "HCHttpCallRequestGetUrl",
    "HCHttpCallRequestSetHeader",
    "HCHttpCallRequestSetRequestBodyBytes",
    "HCHttpCallRequestSetRequestBodyReadFunction",
    "HCHttpCallRequestSetRequestBodyString",
    "HCHttpCallRequestSetRetryAllowed",
    "HCHttpCallRequestSetRetryCacheId",
    "HCHttpCallRequestSetRetryDelay",
    "HCHttpCallRequestSetSSLValidation",
    "HCHttpCallRequestSetTimeout",
    "HCHttpCallRequestSetTimeoutWindow",
    "HCHttpCallRequestSetUrl",
    "HCHttpCallResponseAppendResponseBodyBytes",
    "HCHttpCallResponseGetHeader",
    "HCHttpCallResponseGetHeaderAtIndex",
    "HCHttpCallResponseGetNetworkErrorCode",
    "HCHttpCallResponseGetNumHeaders",
    "HCHttpCallResponseGetPlatformNetworkErrorMessage",
    "HCHttpCallResponseGetResponseBodyBytes",
    "HCHttpCallResponseGetResponseBodyBytesSize",
    "HCHttpCallResponseGetResponseBodyWriteFunction",
    "HCHttpCallResponseGetResponseString",
    "HCHttpCallResponseGetStatusCode",
    "HCHttpCallResponseSetGzipCompressed",
    "HCHttpCallResponseSetHeader",
    "HCHttpCallResponseSetHeaderWithLength",
    "HCHttpCallResponseSetNetworkErrorCode",
    "HCHttpCallResponseSetPlatformNetworkErrorMessage",
    "HCHttpCallResponseSetResponseBodyBytes",
    "HCHttpCallResponseSetResponseBodyWriteFunction",
    "HCHttpCallResponseSetStatusCode",
    "HCHttpCallSetContext",
    "HCHttpCallSetTracing",
    "HCHttpDisableAssertsForSSLValidationInDevSandboxes",
    "HCInitialize",
    "HCIsInitialized",
    "HCMemGetFunctions",
    "HCMemSetFunctions",
    "HCMockAddMock",
    "HCMockCallCloseHandle",
    "HCMockCallCreate",
    "HCMockCallDuplicateHandle",
    "HCMockClearMocks",
    "HCMockRemoveMock",
    "HCMockResponseSetHeader",
    "HCMockResponseSetNetworkErrorCode",
    "HCMockResponseSetResponseBodyBytes",
    "HCMockResponseSetStatusCode",
    "HCMockSetMockMatchedCallback",
    "HCRemoveCallRoutedHandler",
    "HCRemoveWebSocketRoutedHandler",
    "HCSetGlobalProxy",
    "HCSetHttpCallPerformFunction",
    "HCSetWebSocketFunctions",
    "HCSettingsGetTraceLevel",
    "HCSettingsSetTraceLevel",
    "HCTraceCleanup",
    "HCTraceImplMessage",
    "HCTraceImplMessage_v",
    "HCTraceImplScopeId",
    "HCTraceInit",
    "HCTraceSetClientCallback",
    "HCTraceSetEtwEnabled",
    "HCTraceSetPlatformCallbacks",
    "HCTraceSetTraceToDebugger",
    "HCWebSocketCloseHandle",
    "HCWebSocketConnectAsync",
    "HCWebSocketCreate",
    "HCWebSocketDisconnect",
    "HCWebSocketDuplicateHandle",
    "HCWebSocketGetBinaryMessageFragmentEventFunction",
    "HCWebSocketGetEventFunctions",
    "HCWebSocketGetHeader",
    "HCWebSocketGetHeaderAtIndex",
    "HCWebSocketGetNumHeaders",
    "HCWebSocketGetProxyUri",
    "HCWebSocketSendBinaryMessageAsync",
    "HCWebSocketSendMessageAsync",
    "HCWebSocketSetBinaryMessageFragmentEventFunction",
    "HCWebSocketSetHeader",
    "HCWebSocketSetMaxReceiveBufferSize",
    "HCWebSocketSetProxyUri",
    "HCWinHttpResume",
    "HCWinHttpSuspend",
];

const XGAMERUNTIME_EXPORTS: &[&str] = &[
    "InitializeApiImpl",
    "InitializeApiImplEx",
    "InitializeApiImplEx2",
    "QueryApiImpl",
    "UninitializeApiImpl",
    "XAppBroadcastGetStatus",
    "XAppBroadcastIsAppBroadcasting",
    "XAppBroadcastRegisterIsAppBroadcastingChanged",
    "XAppBroadcastShowUI",
    "XAppBroadcastUnregisterIsAppBroadcastingChanged",
    "XAppCaptureCloseLocalStream",
    "XAppCaptureCloseScreenshotStream",
    "XAppCaptureDisableRecord",
    "XAppCaptureEnableRecord",
    "XAppCaptureGetVideoCaptureSettings",
    "XAppCaptureMetadataAddDoubleEvent",
    "XAppCaptureMetadataAddInt32Event",
    "XAppCaptureMetadataAddStringEvent",
    "XAppCaptureMetadataRemainingStorageBytesAvailable",
    "XAppCaptureMetadataStartDoubleState",
    "XAppCaptureMetadataStartInt32State",
    "XAppCaptureMetadataStartStringState",
    "XAppCaptureMetadataStopAllStates",
    "XAppCaptureMetadataStopState",
    "XAppCaptureOpenScreenshotStream",
    "XAppCaptureReadLocalStream",
    "XAppCaptureReadScreenshotStream",
    "XAppCaptureRecordDiagnosticClip",
    "XAppCaptureRecordTimespan",
    "XAppCaptureRegisterMetadataPurged",
    "XAppCaptureTakeDiagnosticScreenshot",
    "XAppCaptureTakeScreenshot",
    "XAppCaptureUnRegisterMetadataPurged",
    "XAsyncBegin",
    "XAsyncBeginAlloc",
    "XAsyncCancel",
    "XAsyncComplete",
    "XAsyncGetResult",
    "XAsyncGetResultSize",
    "XAsyncGetStatus",
    "XAsyncRun",
    "XAsyncSchedule",
    "XClosedCaptionGetProperties",
    "XClosedCaptionSetEnabled",
    "XDisplayAcquireTimeoutDeferral",
    "XDisplayCloseTimeoutDeferralHandle",
    "XDisplayTryEnableHdrMode",
    "XErrorReport",
    "XErrorSetCallback",
    "XErrorSetOptions",
    "XGameEventWrite",
    "XGameGetXboxTitleId",
    "XGameInviteRegisterForEvent",
    "XGameInviteUnregisterForEvent",
    "XGameProtocolRegisterForActivation",
    "XGameProtocolUnregisterForActivation",
    "XGameRuntimeInitialize",
    "XGameRuntimeIsFeatureAvailable",
    "XGameRuntimeUninitialize",
    "XGameSaveCloseContainer",
    "XGameSaveCloseProvider",
    "XGameSaveCloseUpdate",
    "XGameSaveCreateContainer",
    "XGameSaveCreateUpdate",
    "XGameSaveDeleteContainer",
    "XGameSaveDeleteContainerAsync",
    "XGameSaveDeleteContainerResult",
    "XGameSaveEnumerateBlobInfo",
    "XGameSaveEnumerateBlobInfoByName",
    "XGameSaveEnumerateContainerInfo",
    "XGameSaveEnumerateContainerInfoByName",
    "XGameSaveFilesGetFolderWithUiAsync",
    "XGameSaveFilesGetFolderWithUiResult",
    "XGameSaveFilesGetRemainingQuota",
    "XGameSaveGetContainerInfo",
    "XGameSaveGetRemainingQuota",
    "XGameSaveGetRemainingQuotaAsync",
    "XGameSaveGetRemainingQuotaResult",
    "XGameSaveInitializeProvider",
    "XGameSaveInitializeProviderAsync",
    "XGameSaveInitializeProviderResult",
    "XGameSaveReadBlobData",
    "XGameSaveReadBlobDataAsync",
    "XGameSaveReadBlobDataResult",
    "XGameSaveSubmitBlobDelete",
    "XGameSaveSubmitBlobWrite",
    "XGameSaveSubmitUpdate",
    "XGameSaveSubmitUpdateAsync",
    "XGameSaveSubmitUpdateResult",
    "XGameStreamingGetClientCount",
    "XGameStreamingGetClientIPAddress",
    "XGameStreamingGetClients",
    "XGameStreamingGetConnectionState",
    "XGameStreamingGetDisplayDetails",
    "XGameStreamingGetLastFrameDisplayed",
    "XGameStreamingGetServerLocationName",
    "XGameStreamingGetServerLocationNameSize",
    "XGameStreamingGetSessionId",
    "XGameStreamingGetStreamAddedLatency",
    "XGameStreamingGetStreamPhysicalDimensions",
    "XGameStreamingGetTouchBundleVersion",
    "XGameStreamingGetTouchBundleVersionNameSize",
    "XGameStreamingHideTouchControls",
    "XGameStreamingHideTouchControlsOnClient",
    "XGameStreamingInitialize",
    "XGameStreamingIsStreaming",
    "XGameStreamingIsTouchInputEnabled",
    "XGameStreamingRegisterClientPropertiesChanged",
    "XGameStreamingRegisterConnectionStateChanged",
    "XGameStreamingSetResolution",
    "XGameStreamingShowTouchControlLayout",
    "XGameStreamingShowTouchControlLayoutOnClient",
    "XGameStreamingShowTouchControlsWithStateUpdate",
    "XGameStreamingShowTouchControlsWithStateUpdateOnClient",
    "XGameStreamingUninitialize",
    "XGameStreamingUnregisterClientPropertiesChanged",
    "XGameStreamingUnregisterConnectionStateChanged",
    "XGameStreamingUpdateTouchControlsState",
    "XGameStreamingUpdateTouchControlsStateOnClient",
    "XGameUiSetNotificationPositionHint",
    "XGameUiShowAchievementsAsync",
    "XGameUiShowAchievementsResult",
    "XGameUiShowErrorDialogAsync",
    "XGameUiShowErrorDialogResult",
    "XGameUiShowMessageDialogAsync",
    "XGameUiShowMessageDialogResult",
    "XGameUiShowMultiplayerActivityGameInviteAsync",
    "XGameUiShowMultiplayerActivityGameInviteResult",
    "XGameUiShowPlayerPickerAsync",
    "XGameUiShowPlayerPickerResult",
    "XGameUiShowPlayerPickerResultCount",
    "XGameUiShowPlayerProfileCardAsync",
    "XGameUiShowPlayerProfileCardResult",
    "XGameUiShowSendGameInviteAsync",
    "XGameUiShowSendGameInviteResult",
    "XGameUiShowTextEntryAsync",
    "XGameUiShowTextEntryResult",
    "XGameUiShowTextEntryResultSize",
    "XGameUiShowWebAuthenticationAsync",
    "XGameUiShowWebAuthenticationResult",
    "XGameUiShowWebAuthenticationResultSize",
    "XGameUiShowWebAuthenticationWithOptionsAsync",
    "XGameUiTextEntryClose",
    "XGameUiTextEntryGetExtents",
    "XGameUiTextEntryGetState",
    "XGameUiTextEntryOpen",
    "XGameUiTextEntryUpdatePositionHint",
    "XGameUiTextEntryUpdateVisibility",
    "XHighContrastGetMode",
    "XLaunchGetLaunchUri",
    "XLaunchNewGame",
    "XLaunchRestartOnCrash",
    "XLaunchUri",
    "XNetworkingGetConnectivityHint",
    "XNetworkingQueryConfigurationSetting",
    "XNetworkingQueryPreferredLocalUdpMultiplayerPort",
    "XNetworkingQueryPreferredLocalUdpMultiplayerPortAsync",
    "XNetworkingQueryPreferredLocalUdpMultiplayerPortAsyncResult",
    "XNetworkingQuerySecurityInformationForUrlAsync",
    "XNetworkingQuerySecurityInformationForUrlAsyncResult",
    "XNetworkingQuerySecurityInformationForUrlAsyncResultSize",
    "XNetworkingQuerySecurityInformationForUrlUtf16Async",
    "XNetworkingQuerySecurityInformationForUrlUtf16AsyncResult",
    "XNetworkingQuerySecurityInformationForUrlUtf16AsyncResultSize",
    "XNetworkingQueryStatistics",
    "XNetworkingRegisterConnectivityHintChanged",
    "XNetworkingRegisterPreferredLocalUdpMultiplayerPortChanged",
    "XNetworkingUnregisterConnectivityHintChanged",
    "XNetworkingUnregisterPreferredLocalUdpMultiplayerPortChanged",
    "XNetworkingVerifyServerCertificate",
    "XPackageChangeChunkInstallOrder",
    "XPackageCloseInstallationMonitorHandle",
    "XPackageCloseMountHandle",
    "XPackageCreateInstallationMonitor",
    "XPackageEnumerateChunkAvailability",
    "XPackageEnumerateFeatures",
    "XPackageEnumeratePackages",
    "XPackageEstimateDownloadSize",
    "XPackageFindChunkAvailability",
    "XPackageGetCurrentProcessPackageIdentifier",
    "XPackageGetInstallationProgress",
    "XPackageGetMountPath",
    "XPackageGetMountPathSize",
    "XPackageGetUserLocale",
    "XPackageGetWriteStats",
    "XPackageInstallChunks",
    "XPackageInstallChunksAsync",
    "XPackageInstallChunksResult",
    "XPackageIsPackagedProcess",
    "XPackageMountWithUiAsync",
    "XPackageMountWithUiResult",
    "XPackageRegisterInstallationProgressChanged",
    "XPackageRegisterPackageInstalled",
    "XPackageUninstallChunks",
    "XPackageUninstallPackage",
    "XPackageUninstallUWPInstance",
    "XPackageUnregisterInstallationProgressChanged",
    "XPackageUnregisterPackageInstalled",
    "XPackageUpdateInstallationMonitor",
    "XPersistentLocalStorageGetPath",
    "XPersistentLocalStorageGetPathSize",
    "XPersistentLocalStorageGetSpaceInfo",
    "XPersistentLocalStoragePromptUserForSpaceAsync",
    "XPersistentLocalStoragePromptUserForSpaceResult",
    "XSpeechSynthesizerCloseHandle",
    "XSpeechSynthesizerCloseStreamHandle",
    "XSpeechSynthesizerCreate",
    "XSpeechSynthesizerCreateStreamFromSsml",
    "XSpeechSynthesizerCreateStreamFromText",
    "XSpeechSynthesizerEnumerateInstalledVoices",
    "XSpeechSynthesizerGetStreamData",
    "XSpeechSynthesizerGetStreamDataSize",
    "XSpeechSynthesizerSetCustomVoice",
    "XSpeechSynthesizerSetDefaultVoice",
    "XSpeechToTextBeginHypothesisString",
    "XSpeechToTextCancelHypothesisString",
    "XSpeechToTextFinalizeHypothesisString",
    "XSpeechToTextSendString",
    "XSpeechToTextSetPositionHint",
    "XSpeechToTextUpdateHypothesisString",
    "XStoreAcquireLicenseForDurablesAsync",
    "XStoreAcquireLicenseForDurablesResult",
    "XStoreAcquireLicenseForPackageAsync",
    "XStoreAcquireLicenseForPackageResult",
    "XStoreCanAcquireLicenseForPackageAsync",
    "XStoreCanAcquireLicenseForPackageResult",
    "XStoreCanAcquireLicenseForStoreIdAsync",
    "XStoreCanAcquireLicenseForStoreIdResult",
    "XStoreCloseContext",
    "XStoreCloseContextHandle",
    "XStoreCloseLicenseHandle",
    "XStoreCloseProductsQueryHandle",
    "XStoreCreateContext",
    "XStoreDownloadAndInstallPackageUpdatesAsync",
    "XStoreDownloadAndInstallPackageUpdatesResult",
    "XStoreDownloadAndInstallPackagesAsync",
    "XStoreDownloadAndInstallPackagesResult",
    "XStoreDownloadAndInstallPackagesResultCount",
    "XStoreDownloadPackageUpdatesAsync",
    "XStoreDownloadPackageUpdatesResult",
    "XStoreEnumerateProductsAsync",
    "XStoreEnumerateProductsQuery",
    "XStoreEnumerateProductsResult",
    "XStoreGetUserCollectionsIdAsync",
    "XStoreGetUserCollectionsIdResult",
    "XStoreGetUserCollectionsIdResultSize",
    "XStoreGetUserPurchaseIdAsync",
    "XStoreGetUserPurchaseIdResult",
    "XStoreGetUserPurchaseIdResultSize",
    "XStoreIsAvailabilityPurchasable",
    "XStoreIsLicenseValid",
    "XStoreProductsQueryHasMorePages",
    "XStoreProductsQueryNextPageAsync",
    "XStoreProductsQueryNextPageResult",
    "XStoreQueryAddOnLicensesAsync",
    "XStoreQueryAddOnLicensesResult",
    "XStoreQueryAddOnLicensesResultCount",
    "XStoreQueryAssociatedProductsAsync",
    "XStoreQueryAssociatedProductsResult",
    "XStoreQueryConsumableBalanceRemainingAsync",
    "XStoreQueryConsumableBalanceRemainingResult",
    "XStoreQueryEntitledProductsAsync",
    "XStoreQueryEntitledProductsResult",
    "XStoreQueryGameAndDlcPackageUpdatesAsync",
    "XStoreQueryGameAndDlcPackageUpdatesResult",
    "XStoreQueryGameAndDlcPackageUpdatesResultCount",
    "XStoreQueryGameLicenseAsync",
    "XStoreQueryGameLicenseResult",
    "XStoreQueryLicenseTokenAsync",
    "XStoreQueryLicenseTokenResult",
    "XStoreQueryLicenseTokenResultSize",
    "XStoreQueryPackageIdentifier",
    "XStoreQueryProductForCurrentGameAsync",
    "XStoreQueryProductForCurrentGameResult",
    "XStoreQueryProductForPackageAsync",
    "XStoreQueryProductForPackageResult",
    "XStoreQueryProductsAsync",
    "XStoreQueryProductsResult",
    "XStoreRegisterGameLicenseChanged",
    "XStoreRegisterPackageLicenseLost",
    "XStoreReportConsumableFulfillmentAsync",
    "XStoreReportConsumableFulfillmentResult",
    "XStoreShowAssociatedProductsUIAsync",
    "XStoreShowAssociatedProductsUIResult",
    "XStoreShowProductPageUIAsync",
    "XStoreShowProductPageUIResult",
    "XStoreShowPurchaseUIAsync",
    "XStoreShowPurchaseUIResult",
    "XStoreShowRateAndReviewUIAsync",
    "XStoreShowRateAndReviewUIResult",
    "XStoreShowRedeemTokenUIAsync",
    "XStoreShowRedeemTokenUIResult",
    "XStoreUnregisterGameLicenseChanged",
    "XStoreUnregisterPackageLicenseLost",
    "XSystemGetAnalyticsInfo",
    "XSystemGetAppSpecificDeviceId",
    "XSystemGetConsoleId",
    "XSystemGetDeviceType",
    "XSystemGetRuntimeInfo",
    "XSystemGetXboxLiveSandboxId",
    "XSystemHandleTrack",
    "XSystemIsHandleValid",
    "XSystemIsRemoteConnectEnabled",
    "XTaskQueueCloseHandle",
    "XTaskQueueCreate",
    "XTaskQueueCreateComposite",
    "XTaskQueueDispatch",
    "XTaskQueueDuplicateHandle",
    "XTaskQueueGetCurrentProcessTaskQueue",
    "XTaskQueueGetPort",
    "XTaskQueueRegisterMonitor",
    "XTaskQueueRegisterWaiter",
    "XTaskQueueSetCurrentProcessTaskQueue",
    "XTaskQueueSubmitCallback",
    "XTaskQueueSubmitDelayedCallback",
    "XTaskQueueTerminate",
    "XTaskQueueUnregisterMonitor",
    "XTaskQueueUnregisterWaiter",
    "XThreadAssertNotTimeSensitive",
    "XThreadIsTimeSensitive",
    "XThreadSetTimeSensitive",
    "XUserAddAsync",
    "XUserAddByIdWithUiAsync",
    "XUserAddByIdWithUiResult",
    "XUserAddResult",
    "XUserCheckPrivilege",
    "XUserCloseHandle",
    "XUserCloseSignOutDeferralHandle",
    "XUserCompare",
    "XUserDuplicateHandle",
    "XUserFindControllerForUserWithUiAsync",
    "XUserFindControllerForUserWithUiResult",
    "XUserFindForDevice",
    "XUserFindUserById",
    "XUserFindUserByLocalId",
    "XUserGetAgeGroup",
    "XUserGetDefaultAudioEndpointUtf16",
    "XUserGetGamerPictureAsync",
    "XUserGetGamerPictureResult",
    "XUserGetGamerPictureResultSize",
    "XUserGetGamertag",
    "XUserGetId",
    "XUserGetIsGuest",
    "XUserGetLocalId",
    "XUserGetLocale",
    "XUserGetMaxUsers",
    "XUserGetSignOutDeferral",
    "XUserGetState",
    "XUserGetTokenAndSignatureAsync",
    "XUserGetTokenAndSignatureResult",
    "XUserGetTokenAndSignatureResultSize",
    "XUserGetTokenAndSignatureUtf16Async",
    "XUserGetTokenAndSignatureUtf16Result",
    "XUserGetTokenAndSignatureUtf16ResultSize",
    "XUserIsStoreUser",
    "XUserRegisterForChangeEvent",
    "XUserRegisterForDefaultAudioEndpointUtf16Changed",
    "XUserRegisterForDeviceAssociationChanged",
    "XUserResolveIssueWithUiAsync",
    "XUserResolveIssueWithUiResult",
    "XUserResolveIssueWithUiUtf16Async",
    "XUserResolveIssueWithUiUtf16Result",
    "XUserResolvePrivilegeWithUiAsync",
    "XUserResolvePrivilegeWithUiResult",
    "XUserUnregisterForChangeEvent",
    "XUserUnregisterForDefaultAudioEndpointUtf16Changed",
    "XUserUnregisterForDeviceAssociationChanged",
];

const XSAPI_EXPORTS: &[&str] = &[
    "XblAchievementsGetAchievementAsync",
    "XblAchievementsGetAchievementResult",
    "XblAchievementsGetAchievementsForTitleIdAsync",
    "XblAchievementsGetAchievementsForTitleIdResult",
    "XblAchievementsResultCloseHandle",
    "XblAchievementsResultDuplicateHandle",
    "XblAchievementsResultGetAchievements",
    "XblAchievementsResultGetNextAsync",
    "XblAchievementsResultGetNextResult",
    "XblAchievementsResultHasNext",
    "XblAchievementsUpdateAchievementAsync",
    "XblAchievementsUpdateAchievementForTitleIdAsync",
    "XblAddServiceCallRoutedHandler",
    "XblCleanupAsync",
    "XblContextCloseHandle",
    "XblContextCreateHandle",
    "XblContextDuplicateHandle",
    "XblContextGetUser",
    "XblContextGetXboxUserId",
    "XblContextSettingsGetHttpRetryDelay",
    "XblContextSettingsGetHttpTimeoutWindow",
    "XblContextSettingsGetLongHttpTimeout",
    "XblContextSettingsGetUseCrossPlatformQosServers",
    "XblContextSettingsGetWebsocketTimeoutWindow",
    "XblContextSettingsSetHttpRetryDelay",
    "XblContextSettingsSetHttpTimeoutWindow",
    "XblContextSettingsSetLongHttpTimeout",
    "XblContextSettingsSetUseCrossPlatformQosServers",
    "XblContextSettingsSetWebsocketTimeoutWindow",
    "XblDisableAssertsForXboxLiveThrottlingInDevSandboxes",
    "XblEventsWriteInGameEvent",
    "XblFormatSecureDeviceAddress",
    "XblGetAsyncQueue",
    "XblGetErrorCondition",
    "XblGetScid",
    "XblHttpCallCloseHandle",
    "XblHttpCallCreate",
    "XblHttpCallDuplicateHandle",
    "XblHttpCallGetHeader",
    "XblHttpCallGetHeaderAtIndex",
    "XblHttpCallGetNetworkErrorCode",
    "XblHttpCallGetNumHeaders",
    "XblHttpCallGetPlatformNetworkErrorMessage",
    "XblHttpCallGetRequestUrl",
    "XblHttpCallGetResponseBodyBytes",
    "XblHttpCallGetResponseBodyBytesSize",
    "XblHttpCallGetResponseString",
    "XblHttpCallGetStatusCode",
    "XblHttpCallPerformAsync",
    "XblHttpCallRequestSetHeader",
    "XblHttpCallRequestSetLongHttpCall",
    "XblHttpCallRequestSetRequestBodyBytes",
    "XblHttpCallRequestSetRequestBodyString",
    "XblHttpCallRequestSetRetryAllowed",
    "XblHttpCallRequestSetRetryCacheId",
    "XblHttpCallSetTracing",
    "XblInitialize",
    "XblLeaderboardGetLeaderboardAsync",
    "XblLeaderboardGetLeaderboardResult",
    "XblLeaderboardGetLeaderboardResultSize",
    "XblLeaderboardResultGetNextAsync",
    "XblLeaderboardResultGetNextResult",
    "XblLeaderboardResultGetNextResultSize",
    "XblMatchmakingCreateMatchTicketAsync",
    "XblMatchmakingCreateMatchTicketResult",
    "XblMatchmakingDeleteMatchTicketAsync",
    "XblMatchmakingGetHopperStatisticsAsync",
    "XblMatchmakingGetHopperStatisticsResult",
    "XblMatchmakingGetHopperStatisticsResultSize",
    "XblMatchmakingGetMatchTicketDetailsAsync",
    "XblMatchmakingGetMatchTicketDetailsResult",
    "XblMatchmakingGetMatchTicketDetailsResultSize",
    "XblMemGetFunctions",
    "XblMemSetFunctions",
    "XblMultiplayerActivityDeleteActivityAsync",
    "XblMultiplayerActivityFlushRecentPlayersAsync",
    "XblMultiplayerActivityGetActivityAsync",
    "XblMultiplayerActivityGetActivityResult",
    "XblMultiplayerActivityGetActivityResultSize",
    "XblMultiplayerActivitySendInvitesAsync",
    "XblMultiplayerActivitySetActivityAsync",
    "XblMultiplayerActivityUpdateRecentPlayers",
    "XblMultiplayerAddConnectionIdChangedHandler",
    "XblMultiplayerAddSessionChangedHandler",
    "XblMultiplayerAddSubscriptionLostHandler",
    "XblMultiplayerClearActivityAsync",
    "XblMultiplayerCreateSearchHandleAsync",
    "XblMultiplayerCreateSearchHandleResult",
    "XblMultiplayerDeleteSearchHandleAsync",
    "XblMultiplayerEventArgsFindMatchCompleted",
    "XblMultiplayerEventArgsMember",
    "XblMultiplayerEventArgsMembers",
    "XblMultiplayerEventArgsMembersCount",
    "XblMultiplayerEventArgsPerformQoSMeasurements",
    "XblMultiplayerEventArgsPropertiesJson",
    "XblMultiplayerEventArgsTournamentGameSessionReady",
    "XblMultiplayerEventArgsTournamentRegistrationStateChanged",
    "XblMultiplayerEventArgsXuid",
    "XblMultiplayerGetActivitiesForSocialGroupAsync",
    "XblMultiplayerGetActivitiesForSocialGroupResult",
    "XblMultiplayerGetActivitiesForSocialGroupResultCount",
    "XblMultiplayerGetActivitiesForUsersAsync",
    "XblMultiplayerGetActivitiesForUsersResult",
    "XblMultiplayerGetActivitiesForUsersResultCount",
    "XblMultiplayerGetActivitiesWithPropertiesForSocialGroupAsync",
    "XblMultiplayerGetActivitiesWithPropertiesForSocialGroupResult",
    "XblMultiplayerGetActivitiesWithPropertiesForSocialGroupResultSize",
    "XblMultiplayerGetActivitiesWithPropertiesForUsersAsync",
    "XblMultiplayerGetActivitiesWithPropertiesForUsersResult",
    "XblMultiplayerGetActivitiesWithPropertiesForUsersResultSize",
    "XblMultiplayerGetSearchHandlesAsync",
    "XblMultiplayerGetSearchHandlesResult",
    "XblMultiplayerGetSearchHandlesResultCount",
    "XblMultiplayerGetSessionAsync",
    "XblMultiplayerGetSessionByHandleAsync",
    "XblMultiplayerGetSessionByHandleResult",
    "XblMultiplayerGetSessionResult",
    "XblMultiplayerManagerAutoFillMembersDuringMatchmaking",
    "XblMultiplayerManagerCancelMatch",
    "XblMultiplayerManagerDoWork",
    "XblMultiplayerManagerEstimatedMatchWaitTime",
    "XblMultiplayerManagerFindMatch",
    "XblMultiplayerManagerGameSessionActive",
    "XblMultiplayerManagerGameSessionConstants",
    "XblMultiplayerManagerGameSessionCorrelationId",
    "XblMultiplayerManagerGameSessionHost",
    "XblMultiplayerManagerGameSessionIsHost",
    "XblMultiplayerManagerGameSessionMembers",
    "XblMultiplayerManagerGameSessionMembersCount",
    "XblMultiplayerManagerGameSessionPropertiesJson",
    "XblMultiplayerManagerGameSessionSessionReference",
    "XblMultiplayerManagerGameSessionSetProperties",
    "XblMultiplayerManagerGameSessionSetSynchronizedHost",
    "XblMultiplayerManagerGameSessionSetSynchronizedProperties",
    "XblMultiplayerManagerInitialize",
    "XblMultiplayerManagerJoinGame",
    "XblMultiplayerManagerJoinGameFromLobby",
    "XblMultiplayerManagerJoinLobby",
    "XblMultiplayerManagerJoinability",
    "XblMultiplayerManagerLeaveGame",
    "XblMultiplayerManagerLobbySessionAddLocalUser",
    "XblMultiplayerManagerLobbySessionConstants",
    "XblMultiplayerManagerLobbySessionCorrelationId",
    "XblMultiplayerManagerLobbySessionDeleteLocalMemberProperties",
    "XblMultiplayerManagerLobbySessionHost",
    "XblMultiplayerManagerLobbySessionInviteFriends",
    "XblMultiplayerManagerLobbySessionInviteUsers",
    "XblMultiplayerManagerLobbySessionIsHost",
    "XblMultiplayerManagerLobbySessionLastTournamentTeamResult",
    "XblMultiplayerManagerLobbySessionLocalMembers",
    "XblMultiplayerManagerLobbySessionLocalMembersCount",
    "XblMultiplayerManagerLobbySessionMembers",
    "XblMultiplayerManagerLobbySessionMembersCount",
    "XblMultiplayerManagerLobbySessionPropertiesJson",
    "XblMultiplayerManagerLobbySessionRemoveLocalUser",
    "XblMultiplayerManagerLobbySessionSessionReference",
    "XblMultiplayerManagerLobbySessionSetLocalMemberConnectionAddress",
    "XblMultiplayerManagerLobbySessionSetLocalMemberProperties",
    "XblMultiplayerManagerLobbySessionSetProperties",
    "XblMultiplayerManagerLobbySessionSetSynchronizedHost",
    "XblMultiplayerManagerLobbySessionSetSynchronizedProperties",
    "XblMultiplayerManagerMatchStatus",
    "XblMultiplayerManagerMemberAreMembersOnSameDevice",
    "XblMultiplayerManagerSetAutoFillMembersDuringMatchmaking",
    "XblMultiplayerManagerSetJoinability",
    "XblMultiplayerManagerSetQosMeasurements",
    "XblMultiplayerQuerySessionsAsync",
    "XblMultiplayerQuerySessionsResult",
    "XblMultiplayerQuerySessionsResultCount",
    "XblMultiplayerRemoveConnectionIdChangedHandler",
    "XblMultiplayerRemoveSessionChangedHandler",
    "XblMultiplayerRemoveSubscriptionLostHandler",
    "XblMultiplayerSearchHandleCloseHandle",
    "XblMultiplayerSearchHandleDuplicateHandle",
    "XblMultiplayerSearchHandleGetCreationTime",
    "XblMultiplayerSearchHandleGetCustomSessionPropertiesJson",
    "XblMultiplayerSearchHandleGetId",
    "XblMultiplayerSearchHandleGetJoinRestriction",
    "XblMultiplayerSearchHandleGetMemberCounts",
    "XblMultiplayerSearchHandleGetNumberAttributes",
    "XblMultiplayerSearchHandleGetSessionClosed",
    "XblMultiplayerSearchHandleGetSessionOwnerXuids",
    "XblMultiplayerSearchHandleGetSessionReference",
    "XblMultiplayerSearchHandleGetStringAttributes",
    "XblMultiplayerSearchHandleGetTags",
    "XblMultiplayerSearchHandleGetVisibility",
    "XblMultiplayerSendInvitesAsync",
    "XblMultiplayerSendInvitesResult",
    "XblMultiplayerSessionAddMemberReservation",
    "XblMultiplayerSessionArbitrationServer",
    "XblMultiplayerSessionArbitrationStatus",
    "XblMultiplayerSessionCloseHandle",
    "XblMultiplayerSessionCompare",
    "XblMultiplayerSessionConstantsSetArbitrationTimeouts",
    "XblMultiplayerSessionConstantsSetCapabilities",
    "XblMultiplayerSessionConstantsSetCloudComputePackageJson",
    "XblMultiplayerSessionConstantsSetMaxMembersInSession",
    "XblMultiplayerSessionConstantsSetMeasurementServerAddressesJson",
    "XblMultiplayerSessionConstantsSetMemberInitialization",
    "XblMultiplayerSessionConstantsSetPeerToHostRequirements",
    "XblMultiplayerSessionConstantsSetPeerToPeerRequirements",
    "XblMultiplayerSessionConstantsSetQosConnectivityMetrics",
    "XblMultiplayerSessionConstantsSetTimeouts",
    "XblMultiplayerSessionConstantsSetVisibility",
    "XblMultiplayerSessionCreateHandle",
    "XblMultiplayerSessionCurrentUser",
    "XblMultiplayerSessionCurrentUserDeleteCustomPropertyJson",
    "XblMultiplayerSessionCurrentUserSetCustomPropertyJson",
    "XblMultiplayerSessionCurrentUserSetEncounters",
    "XblMultiplayerSessionCurrentUserSetGroups",
    "XblMultiplayerSessionCurrentUserSetMembersInGroup",
    "XblMultiplayerSessionCurrentUserSetQosMeasurements",
    "XblMultiplayerSessionCurrentUserSetRoles",
    "XblMultiplayerSessionCurrentUserSetSecureDeviceAddressBase64",
    "XblMultiplayerSessionCurrentUserSetServerQosMeasurements",
    "XblMultiplayerSessionCurrentUserSetStatus",
    "XblMultiplayerSessionDeleteCustomPropertyJson",
    "XblMultiplayerSessionDuplicateHandle",
    "XblMultiplayerSessionEtag",
    "XblMultiplayerSessionGetInfo",
    "XblMultiplayerSessionGetInitializationInfo",
    "XblMultiplayerSessionGetMember",
    "XblMultiplayerSessionGetRoleByName",
    "XblMultiplayerSessionHostCandidates",
    "XblMultiplayerSessionJoin",
    "XblMultiplayerSessionLeave",
    "XblMultiplayerSessionMatchmakingServer",
    "XblMultiplayerSessionMembers",
    "XblMultiplayerSessionMembersAccepted",
    "XblMultiplayerSessionPropertiesSetJoinRestriction",
    "XblMultiplayerSessionPropertiesSetKeywords",
    "XblMultiplayerSessionPropertiesSetReadRestriction",
    "XblMultiplayerSessionPropertiesSetTurnCollection",
    "XblMultiplayerSessionRawServersJson",
    "XblMultiplayerSessionReferenceCreate",
    "XblMultiplayerSessionReferenceIsValid",
    "XblMultiplayerSessionReferenceParseFromUriPath",
    "XblMultiplayerSessionReferenceToUriPath",
    "XblMultiplayerSessionRoleTypes",
    "XblMultiplayerSessionSessionConstants",
    "XblMultiplayerSessionSessionProperties",
    "XblMultiplayerSessionSessionReference",
    "XblMultiplayerSessionSetAllocateCloudCompute",
    "XblMultiplayerSessionSetClosed",
    "XblMultiplayerSessionSetCustomPropertyJson",
    "XblMultiplayerSessionSetHostDeviceToken",
    "XblMultiplayerSessionSetInitializationSucceeded",
    "XblMultiplayerSessionSetLocked",
    "XblMultiplayerSessionSetMatchmakingResubmit",
    "XblMultiplayerSessionSetMatchmakingServerConnectionPath",
    "XblMultiplayerSessionSetMatchmakingTargetSessionConstantsJson",
    "XblMultiplayerSessionSetMutableRoleSettings",
    "XblMultiplayerSessionSetRawServersJson",
    "XblMultiplayerSessionSetServerConnectionStringCandidates",
    "XblMultiplayerSessionSetSessionChangeSubscription",
    "XblMultiplayerSessionSubscribedChangeTypes",
    "XblMultiplayerSessionTimeOfSession",
    "XblMultiplayerSessionTournamentsServer",
    "XblMultiplayerSessionWriteStatus",
    "XblMultiplayerSetActivityAsync",
    "XblMultiplayerSetSubscriptionsEnabled",
    "XblMultiplayerSetTransferHandleAsync",
    "XblMultiplayerSetTransferHandleResult",
    "XblMultiplayerSubscriptionsEnabled",
    "XblMultiplayerWriteSessionAsync",
    "XblMultiplayerWriteSessionByHandleAsync",
    "XblMultiplayerWriteSessionByHandleResult",
    "XblMultiplayerWriteSessionResult",
    "XblPresenceAddDevicePresenceChangedHandler",
    "XblPresenceAddTitlePresenceChangedHandler",
    "XblPresenceGetPresenceAsync",
    "XblPresenceGetPresenceForMultipleUsersAsync",
    "XblPresenceGetPresenceForMultipleUsersResult",
    "XblPresenceGetPresenceForMultipleUsersResultCount",
    "XblPresenceGetPresenceForSocialGroupAsync",
    "XblPresenceGetPresenceForSocialGroupResult",
    "XblPresenceGetPresenceForSocialGroupResultCount",
    "XblPresenceGetPresenceResult",
    "XblPresenceRecordCloseHandle",
    "XblPresenceRecordDuplicateHandle",
    "XblPresenceRecordGetDeviceRecords",
    "XblPresenceRecordGetUserState",
    "XblPresenceRecordGetXuid",
    "XblPresenceRemoveDevicePresenceChangedHandler",
    "XblPresenceRemoveTitlePresenceChangedHandler",
    "XblPresenceSetPresenceAsync",
    "XblPresenceSubscribeToDevicePresenceChange",
    "XblPresenceSubscribeToTitlePresenceChange",
    "XblPresenceUnsubscribeFromDevicePresenceChange",
    "XblPresenceUnsubscribeFromTitlePresenceChange",
    "XblPrivacyBatchCheckPermissionAsync",
    "XblPrivacyBatchCheckPermissionResult",
    "XblPrivacyBatchCheckPermissionResultSize",
    "XblPrivacyCheckPermissionAsync",
    "XblPrivacyCheckPermissionForAnonymousUserAsync",
    "XblPrivacyCheckPermissionForAnonymousUserResult",
    "XblPrivacyCheckPermissionForAnonymousUserResultSize",
    "XblPrivacyCheckPermissionResult",
    "XblPrivacyCheckPermissionResultSize",
    "XblPrivacyGetAvoidListAsync",
    "XblPrivacyGetAvoidListResult",
    "XblPrivacyGetAvoidListResultCount",
    "XblPrivacyGetMuteListAsync",
    "XblPrivacyGetMuteListResult",
    "XblPrivacyGetMuteListResultCount",
    "XblProfileGetUserProfileAsync",
    "XblProfileGetUserProfileResult",
    "XblProfileGetUserProfilesAsync",
    "XblProfileGetUserProfilesForSocialGroupAsync",
    "XblProfileGetUserProfilesForSocialGroupResult",
    "XblProfileGetUserProfilesForSocialGroupResultCount",
    "XblProfileGetUserProfilesResult",
    "XblProfileGetUserProfilesResultCount",
    "XblRealTimeActivityActivate",
    "XblRealTimeActivityAddConnectionStateChangeHandler",
    "XblRealTimeActivityAddResyncHandler",
    "XblRealTimeActivityAddSubscriptionErrorHandler",
    "XblRealTimeActivityDeactivate",
    "XblRealTimeActivityRemoveConnectionStateChangeHandler",
    "XblRealTimeActivityRemoveResyncHandler",
    "XblRealTimeActivityRemoveSubscriptionErrorHandler",
    "XblRealTimeActivitySubscriptionGetId",
    "XblRealTimeActivitySubscriptionGetState",
    "XblRemoveServiceCallRoutedHandler",
    "XblSetOverrideConfiguration",
    "XblSocialAddSocialRelationshipChangedHandler",
    "XblSocialGetSocialRelationshipsAsync",
    "XblSocialGetSocialRelationshipsResult",
    "XblSocialManagerAddLocalUser",
    "XblSocialManagerCreateSocialUserGroupFromFilters",
    "XblSocialManagerCreateSocialUserGroupFromList",
    "XblSocialManagerDestroySocialUserGroup",
    "XblSocialManagerDoWork",
    "XblSocialManagerGetLocalUserCount",
    "XblSocialManagerGetLocalUsers",
    "XblSocialManagerPresenceRecordIsUserPlayingTitle",
    "XblSocialManagerRemoveLocalUser",
    "XblSocialManagerSetRichPresencePollingStatus",
    "XblSocialManagerUpdateSocialUserGroup",
    "XblSocialManagerUserGroupGetFilters",
    "XblSocialManagerUserGroupGetLocalUser",
    "XblSocialManagerUserGroupGetType",
    "XblSocialManagerUserGroupGetUsers",
    "XblSocialManagerUserGroupGetUsersTrackedByGroup",
    "XblSocialRelationshipResultCloseHandle",
    "XblSocialRelationshipResultDuplicateHandle",
    "XblSocialRelationshipResultGetNextAsync",
    "XblSocialRelationshipResultGetNextResult",
    "XblSocialRelationshipResultGetRelationships",
    "XblSocialRelationshipResultGetTotalCount",
    "XblSocialRelationshipResultHasNext",
    "XblSocialRemoveSocialRelationshipChangedHandler",
    "XblSocialSubmitBatchReputationFeedbackAsync",
    "XblSocialSubmitReputationFeedbackAsync",
    "XblSocialSubscribeToSocialRelationshipChange",
    "XblSocialUnsubscribeFromSocialRelationshipChange",
    "XblStringVerifyStringAsync",
    "XblStringVerifyStringResult",
    "XblStringVerifyStringResultSize",
    "XblStringVerifyStringsAsync",
    "XblStringVerifyStringsResult",
    "XblStringVerifyStringsResultSize",
    "XblTitleManagedStatsDeleteStatsAsync",
    "XblTitleManagedStatsUpdateStatsAsync",
    "XblTitleManagedStatsWriteAsync",
    "XblTitleStorageBlobMetadataResultCloseHandle",
    "XblTitleStorageBlobMetadataResultDuplicateHandle",
    "XblTitleStorageBlobMetadataResultGetItems",
    "XblTitleStorageBlobMetadataResultGetNextAsync",
    "XblTitleStorageBlobMetadataResultGetNextResult",
    "XblTitleStorageBlobMetadataResultHasNext",
    "XblTitleStorageDeleteBlobAsync",
    "XblTitleStorageDownloadBlobAsync",
    "XblTitleStorageDownloadBlobResult",
    "XblTitleStorageGetBlobMetadataAsync",
    "XblTitleStorageGetBlobMetadataResult",
    "XblTitleStorageGetQuotaAsync",
    "XblTitleStorageGetQuotaResult",
    "XblTitleStorageUploadBlobAsync",
    "XblTitleStorageUploadBlobResult",
    "XblUserStatisticsAddStatisticChangedHandler",
    "XblUserStatisticsGetMultipleUserStatisticsAsync",
    "XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsAsync",
    "XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsResult",
    "XblUserStatisticsGetMultipleUserStatisticsForMultipleServiceConfigurationsResultSize",
    "XblUserStatisticsGetMultipleUserStatisticsResult",
    "XblUserStatisticsGetMultipleUserStatisticsResultSize",
    "XblUserStatisticsGetSingleUserStatisticAsync",
    "XblUserStatisticsGetSingleUserStatisticResult",
    "XblUserStatisticsGetSingleUserStatisticResultSize",
    "XblUserStatisticsGetSingleUserStatisticsAsync",
    "XblUserStatisticsGetSingleUserStatisticsResult",
    "XblUserStatisticsGetSingleUserStatisticsResultSize",
    "XblUserStatisticsRemoveStatisticChangedHandler",
    "XblUserStatisticsSubscribeToStatisticChange",
    "XblUserStatisticsUnsubscribeFromStatisticChange",
    "XblWrapper_XblInitialize",
];

pub const XG_EXPORTS: &[&str] = &[
    "XGGetFormatInfo",
    "XGCreateTexture1DComputer",
    "XGComputeTexture1DLayout",
    "XGCreateTexture2DComputer",
    "XGReleaseTextureComputer",
    "XGSuggestSwizzleMode",
    "XGComputeTexture2DLayout",
    "XGCopyTexture2DLinearToTiled",
    "XGCopyTexture2DTiledToLinear",
    "XGCreateTexture3DComputer",
    "XGComputeTexture3DLayout",
    "XGCopyTexture3DLinearToTiled",
    "XGCopyTexture3DTiledToLinear",
    "XGComputeCmaskSize",
    "XGComputeHtileSize",
    "XGComputeFmaskSize",
];

pub const D3D12X_EXPORTS: &[&str] = &[
    "D3D12XboxCreateDevice",
    "D3D12XQueryInterface",
    "D3D12XAddRef",
    "D3D12XRelease",
    "D3D12XGetCaps",
    "D3D12XConfigureVirtualMemory",
    "D3D12XCreatePlacedResource",
    "D3D12XCreateCommandQueue",
    "D3D12XCreateCommandList",
    "D3D12XCreateFence",
    "D3D12XCreateComputePipelineStateSpirv",
    "D3D12XCreateGraphicsPipelineStateSpirv",
    "D3D12XSetPipelineState",
    "D3D12XSetComputeRoot32BitConstants",
    "D3D12XSetGraphicsRoot32BitConstants",
    "D3D12XSetComputeRootBufferView",
    "D3D12XSetGraphicsRootBufferView",
    "D3D12XDispatch",
    "D3D12XDrawInstanced",
    "D3D12XResetCommandList",
    "D3D12XCloseCommandList",
    "D3D12XClearRenderTarget",
    "D3D12XUploadTiledTexture",
    "D3D12XWriteBufferImmediate",
    "D3D12XCopyBuffer",
    "D3D12XFlushCpuCache",
    "D3D12XInsertWaitUntilIdle",
    "D3D12XKickOff",
    "D3D12XSuspend",
    "D3D12XResume",
    "D3D12XExecuteCommandLists",
    "D3D12XSignalFence",
    "D3D12XGetFenceCompletedValue",
    "D3D12XWaitForFence",
    "D3D12XRegisterFrameEvents",
    "D3D12XWaitFrameEvent",
    "D3D12XPresentX",
    "D3D12XGetRuntimeStats",
];

pub const DSTORAGE_EXPORTS: &[&str] = &[
    "DStorageGetFactory",
    "DStorageReleaseFactory",
    "DStorageSetConfiguration",
    "DStorageSetConfiguration1",
    "DStorageCreateCompressionCodec",
    "DStorageSetStagingBufferSize",
    "DStorageOpenFile",
    "DStorageCloseFile",
    "DStorageCreateQueue",
    "DStorageReleaseQueue",
    "DStorageCreateStatusArray",
    "DStorageReleaseStatusArray",
    "DStorageIsComplete",
    "DStorageGetHResult",
    "DStorageEnqueueRequest",
    "DStorageEnqueueStatus",
    "DStorageEnqueueSignal",
    "DStorageCancelRequestsWithTag",
    "DStorageSubmit",
    "DStorageRetrieveErrorRecord",
];

pub const XAUDIO2_EXPORTS: &[&str] = &[
    "XAudio2Create",
    "XAudio2Release",
    "XAudio2CreateMasteringVoice",
    "XAudio2CreateSubmixVoice",
    "XAudio2CreateSourceVoice",
    "XAudio2DestroyVoice",
    "XAudio2SubmitSourceBuffer",
    "XAudio2SubmitSourceBufferAsync",
    "XAudio2FlushAsyncDecode",
    "XAudio2SetOutputVoice",
    "XAudio2SetEffectChain",
    "XAudio2GetLastVolumeMeterRms",
    "XAudio2StartVoice",
    "XAudio2StopVoice",
    "XAudio2SetVoiceVolume",
    "XAudio2RenderFrames",
    "X3DAudioInitialize",
    "X3DAudioRelease",
    "X3DAudioCalculate",
    "KraitSpatialAudioClientCreate",
    "KraitSpatialAudioClientRelease",
    "KraitSpatialAudioGetMaxDynamicObjectCount",
    "KraitSpatialAudioIsFormatSupported",
    "KraitSpatialAudioGetNativeStaticMask",
    "KraitSpatialAudioActivateStream",
    "KraitSpatialAudioStreamRelease",
    "KraitSpatialAudioStreamStart",
    "KraitSpatialAudioStreamStop",
    "KraitSpatialAudioStreamBeginUpdatingObjects",
    "KraitSpatialAudioStreamEndUpdatingObjects",
    "KraitSpatialAudioActivateObject",
    "KraitSpatialAudioObjectRelease",
    "KraitSpatialAudioObjectSetPosition",
    "KraitSpatialAudioObjectSetVolume",
    "KraitSpatialAudioObjectSetEndOfStream",
    "KraitSpatialAudioObjectGetBuffer",
    "KraitSpatialAudioStreamRenderStereo",
];

pub const WINML_EXPORTS: &[&str] = &[
    "MLCreateOperatorRegistry",
    "WinMLCreateRuntime",
    "WinMlGetActivationFactory",
    "LearningModelCreateFromFilePath",
    "LearningModelCreateFromBuffer",
    "LearningModelClose",
    "LearningModelDeviceCreate",
    "LearningModelDeviceClose",
    "LearningModelSessionCreate",
    "LearningModelSessionClose",
    "LearningModelBindingCreate",
    "LearningModelBindingBind",
    "LearningModelBindingClear",
    "LearningModelBindingClose",
    "LearningModelSessionEvaluate",
    "LearningModelEvaluationResultGetOutput",
    "LearningModelEvaluationResultClose",
    "TensorFloatCreate",
    "TensorFloatGetData",
    "TensorFloatClose",
];

pub fn krait_implemented_exports() -> HashMap<&'static str, HashSet<&'static str>> {
    let entries: &[(&'static str, &[&'static str])] = &[
        (
            "kernelx.dll",
            &[
                "XSystemGetDeviceType",
                "XMemVirtualAlloc",
                "XMemVirtualFree",
                "XMemVirtualProtect",
                "XMemVirtualQuery",
                "XMemAlloc",
                "XMemFree",
                "XMemAllocDefault",
                "XMemFreeDefault",
                "XMemSetAllocationHooks",
                "XMemGetAllocationSize",
                "KraitSetThreadAffinityMask",
                "KraitSetThreadIdealProcessor",
                "KraitGetSystemInfo",
                "KraitGetLogicalProcessorInformationEx",
                "KraitWaitOnAddress",
                "KraitWakeByAddressSingle",
                "KraitWakeByAddressAll",
                "KraitConvertThreadToFiber",
                "KraitCreateFiber",
                "KraitSwitchToFiber",
                "KraitDeleteFiber",
                "KraitGetFiberData",
                "KraitResolveGamePath",
                "KraitQueryPerformanceCounter",
                "KraitQueryPerformanceFrequency",
                "KraitSleep",
                "KraitCreateEvent",
                "KraitSetEvent",
                "KraitResetEvent",
                "KraitWaitForSingleObject",
                "KraitCloseHandle",
                "KraitTlsAlloc",
                "KraitTlsFree",
                "KraitTlsGetValue",
                "KraitTlsSetValue",
                "KraitGetTickCount64",
                "KraitGetCurrentThreadId",
                "KraitGetCurrentProcessId",
                "KraitTestReport",
                "#42",
            ],
        ),
        (
            "xmem.dll",
            &[
                "XMemVirtualAlloc",
                "XMemVirtualFree",
                "XMemVirtualProtect",
                "XMemVirtualQuery",
                "XMemAlloc",
                "XMemFree",
                "XMemAllocDefault",
                "XMemFreeDefault",
                "XMemSetAllocationHooks",
                "XMemGetAllocationSize",
                "KraitVirtualAlloc",
                "KraitVirtualFree",
            ],
        ),
        (
            "etwplus.dll",
            &[
                "EtwEventRegister",
                "EtwEventUnregister",
                "EtwEventWrite",
                "EtwEventWriteTransfer",
                "EtwEventWriteString",
                "EtwEventWriteEx",
                "EtwEventEnabled",
                "EtwEventProviderEnabled",
                "EtwEventActivityIdControl",
                "EtwEventSetInformation",
                "EtwRegisterTraceGuidsW",
                "EtwRegisterTraceGuidsA",
                "EtwUnregisterTraceGuids",
                "EtwTraceMessage",
            ],
        ),
        (
            "pixevt.dll",
            &[
                "PIXBeginEvent",
                "PIXEndEvent",
                "PIXSetMarker",
                "PIXBeginEventOnCommandList",
                "PIXEndEventOnCommandList",
                "PIXSetMarkerOnCommandList",
                "PIXBeginEventOnCommandQueue",
                "PIXEndEventOnCommandQueue",
                "PIXSetMarkerOnCommandQueue",
                "PIXReportCounter",
                "PIXNotifyWakeFromFenceSignal",
                "PIXGetThreadInfo",
                "PIXEventsReplaceBlock",
                "PIXGetCaptureState",
                "PIXBeginCapture",
                "PIXEndCapture",
                "PIXLoadLatestWinPixGpuCapturerLibrary",
                "PIXLoadLatestWinPixTimingCapturerLibrary",
                "PIXSetTargetWindow",
                "PIXGpuCaptureNextFrames",
            ],
        ),
        (
            "pix_x.dll",
            &[
                "PIXBeginEvent",
                "PIXEndEvent",
                "PIXSetMarker",
                "PIXBeginEventOnCommandList",
                "PIXEndEventOnCommandList",
                "PIXSetMarkerOnCommandList",
                "PIXBeginEventOnCommandQueue",
                "PIXEndEventOnCommandQueue",
                "PIXSetMarkerOnCommandQueue",
                "PIXReportCounter",
                "PIXNotifyWakeFromFenceSignal",
                "PIXGetThreadInfo",
                "PIXEventsReplaceBlock",
                "PIXGetCaptureState",
                "PIXBeginCapture",
                "PIXEndCapture",
                "PIXLoadLatestWinPixGpuCapturerLibrary",
                "PIXLoadLatestWinPixTimingCapturerLibrary",
                "PIXSetTargetWindow",
                "PIXGpuCaptureNextFrames",
            ],
        ),
        (
            "winpixeventruntime.dll",
            &[
                "PIXBeginEvent",
                "PIXEndEvent",
                "PIXSetMarker",
                "PIXBeginEventOnCommandList",
                "PIXEndEventOnCommandList",
                "PIXSetMarkerOnCommandList",
                "PIXBeginEventOnCommandQueue",
                "PIXEndEventOnCommandQueue",
                "PIXSetMarkerOnCommandQueue",
                "PIXReportCounter",
                "PIXNotifyWakeFromFenceSignal",
                "PIXGetThreadInfo",
                "PIXEventsReplaceBlock",
                "PIXGetCaptureState",
                "PIXBeginCapture",
                "PIXEndCapture",
                "PIXLoadLatestWinPixGpuCapturerLibrary",
                "PIXLoadLatestWinPixTimingCapturerLibrary",
                "PIXSetTargetWindow",
                "PIXGpuCaptureNextFrames",
            ],
        ),
        (
            "xgameruntime.dll",
            &[
                "InitializeApiImpl",
                "InitializeApiImplEx",
                "InitializeApiImplEx2",
                "QueryApiImpl",
                "UninitializeApiImpl",
                "XAppBroadcastGetStatus",
                "XAppBroadcastIsAppBroadcasting",
                "XAppBroadcastRegisterIsAppBroadcastingChanged",
                "XAppBroadcastShowUI",
                "XAppBroadcastUnregisterIsAppBroadcastingChanged",
                "XAppCaptureCloseLocalStream",
                "XAppCaptureCloseScreenshotStream",
                "XAppCaptureDisableRecord",
                "XAppCaptureEnableRecord",
                "XAppCaptureGetVideoCaptureSettings",
                "XAppCaptureMetadataAddDoubleEvent",
                "XAppCaptureMetadataAddInt32Event",
                "XAppCaptureMetadataAddStringEvent",
                "XAppCaptureMetadataRemainingStorageBytesAvailable",
                "XAppCaptureMetadataStartDoubleState",
                "XAppCaptureMetadataStartInt32State",
                "XAppCaptureMetadataStartStringState",
                "XAppCaptureMetadataStopAllStates",
                "XAppCaptureMetadataStopState",
                "XAppCaptureOpenScreenshotStream",
                "XAppCaptureReadLocalStream",
                "XAppCaptureReadScreenshotStream",
                "XAppCaptureRecordDiagnosticClip",
                "XAppCaptureRecordTimespan",
                "XAppCaptureRegisterMetadataPurged",
                "XAppCaptureTakeDiagnosticScreenshot",
                "XAppCaptureTakeScreenshot",
                "XAppCaptureUnRegisterMetadataPurged",
                "XAsyncBegin",
                "XAsyncBeginAlloc",
                "XAsyncCancel",
                "XAsyncComplete",
                "XAsyncGetResult",
                "XAsyncGetResultSize",
                "XAsyncGetStatus",
                "XAsyncRun",
                "XAsyncSchedule",
                "XClosedCaptionGetProperties",
                "XClosedCaptionSetEnabled",
                "XDisplayAcquireTimeoutDeferral",
                "XDisplayCloseTimeoutDeferralHandle",
                "XDisplayTryEnableHdrMode",
                "XErrorReport",
                "XErrorSetCallback",
                "XErrorSetOptions",
                "XGameEventWrite",
                "XGameGetXboxTitleId",
                "XGameInviteRegisterForEvent",
                "XGameInviteUnregisterForEvent",
                "XGameProtocolRegisterForActivation",
                "XGameProtocolUnregisterForActivation",
                "XGameRuntimeInitialize",
                "XGameRuntimeIsFeatureAvailable",
                "XGameRuntimeUninitialize",
                "XGameSaveCloseContainer",
                "XGameSaveCloseProvider",
                "XGameSaveCloseUpdate",
                "XGameSaveCreateContainer",
                "XGameSaveCreateUpdate",
                "XGameSaveDeleteContainer",
                "XGameSaveDeleteContainerAsync",
                "XGameSaveDeleteContainerResult",
                "XGameSaveEnumerateBlobInfo",
                "XGameSaveEnumerateBlobInfoByName",
                "XGameSaveEnumerateContainerInfo",
                "XGameSaveEnumerateContainerInfoByName",
                "XGameSaveFilesGetFolderWithUiAsync",
                "XGameSaveFilesGetFolderWithUiResult",
                "XGameSaveFilesGetRemainingQuota",
                "XGameSaveGetContainerInfo",
                "XGameSaveGetRemainingQuota",
                "XGameSaveGetRemainingQuotaAsync",
                "XGameSaveGetRemainingQuotaResult",
                "XGameSaveInitializeProvider",
                "XGameSaveInitializeProviderAsync",
                "XGameSaveInitializeProviderResult",
                "XGameSaveReadBlobData",
                "XGameSaveReadBlobDataAsync",
                "XGameSaveReadBlobDataResult",
                "XGameSaveSubmitBlobDelete",
                "XGameSaveSubmitBlobWrite",
                "XGameSaveSubmitUpdate",
                "XGameSaveSubmitUpdateAsync",
                "XGameSaveSubmitUpdateResult",
                "XGameStreamingGetClientCount",
                "XGameStreamingGetClientIPAddress",
                "XGameStreamingGetClients",
                "XGameStreamingGetConnectionState",
                "XGameStreamingGetDisplayDetails",
                "XGameStreamingGetLastFrameDisplayed",
                "XGameStreamingGetServerLocationName",
                "XGameStreamingGetServerLocationNameSize",
                "XGameStreamingGetSessionId",
                "XGameStreamingGetStreamAddedLatency",
                "XGameStreamingGetStreamPhysicalDimensions",
                "XGameStreamingGetTouchBundleVersion",
                "XGameStreamingGetTouchBundleVersionNameSize",
                "XGameStreamingHideTouchControls",
                "XGameStreamingHideTouchControlsOnClient",
                "XGameStreamingInitialize",
                "XGameStreamingIsStreaming",
                "XGameStreamingIsTouchInputEnabled",
                "XGameStreamingRegisterClientPropertiesChanged",
                "XGameStreamingRegisterConnectionStateChanged",
                "XGameStreamingSetResolution",
                "XGameStreamingShowTouchControlLayout",
                "XGameStreamingShowTouchControlLayoutOnClient",
                "XGameStreamingShowTouchControlsWithStateUpdate",
                "XGameStreamingShowTouchControlsWithStateUpdateOnClient",
                "XGameStreamingUninitialize",
                "XGameStreamingUnregisterClientPropertiesChanged",
                "XGameStreamingUnregisterConnectionStateChanged",
                "XGameStreamingUpdateTouchControlsState",
                "XGameStreamingUpdateTouchControlsStateOnClient",
                "XGameUiSetNotificationPositionHint",
                "XGameUiShowAchievementsAsync",
                "XGameUiShowAchievementsResult",
                "XGameUiShowErrorDialogAsync",
                "XGameUiShowErrorDialogResult",
                "XGameUiShowMessageDialogAsync",
                "XGameUiShowMessageDialogResult",
                "XGameUiShowMultiplayerActivityGameInviteAsync",
                "XGameUiShowMultiplayerActivityGameInviteResult",
                "XGameUiShowPlayerPickerAsync",
                "XGameUiShowPlayerPickerResult",
                "XGameUiShowPlayerPickerResultCount",
                "XGameUiShowPlayerProfileCardAsync",
                "XGameUiShowPlayerProfileCardResult",
                "XGameUiShowSendGameInviteAsync",
                "XGameUiShowSendGameInviteResult",
                "XGameUiShowTextEntryAsync",
                "XGameUiShowTextEntryResult",
                "XGameUiShowTextEntryResultSize",
                "XGameUiShowWebAuthenticationAsync",
                "XGameUiShowWebAuthenticationResult",
                "XGameUiShowWebAuthenticationResultSize",
                "XGameUiShowWebAuthenticationWithOptionsAsync",
                "XGameUiTextEntryClose",
                "XGameUiTextEntryGetExtents",
                "XGameUiTextEntryGetState",
                "XGameUiTextEntryOpen",
                "XGameUiTextEntryUpdatePositionHint",
                "XGameUiTextEntryUpdateVisibility",
                "XHighContrastGetMode",
                "XLaunchGetLaunchUri",
                "XLaunchNewGame",
                "XLaunchRestartOnCrash",
                "XLaunchUri",
                "XNetworkingGetConnectivityHint",
                "XNetworkingQueryConfigurationSetting",
                "XNetworkingQueryPreferredLocalUdpMultiplayerPort",
                "XNetworkingQueryPreferredLocalUdpMultiplayerPortAsync",
                "XNetworkingQueryPreferredLocalUdpMultiplayerPortAsyncResult",
                "XNetworkingQuerySecurityInformationForUrlAsync",
                "XNetworkingQuerySecurityInformationForUrlAsyncResult",
                "XNetworkingQuerySecurityInformationForUrlAsyncResultSize",
                "XNetworkingQuerySecurityInformationForUrlUtf16Async",
                "XNetworkingQuerySecurityInformationForUrlUtf16AsyncResult",
                "XNetworkingQuerySecurityInformationForUrlUtf16AsyncResultSize",
                "XNetworkingQueryStatistics",
                "XNetworkingRegisterConnectivityHintChanged",
                "XNetworkingRegisterPreferredLocalUdpMultiplayerPortChanged",
                "XNetworkingUnregisterConnectivityHintChanged",
                "XNetworkingUnregisterPreferredLocalUdpMultiplayerPortChanged",
                "XNetworkingVerifyServerCertificate",
                "XPackageChangeChunkInstallOrder",
                "XPackageCloseInstallationMonitorHandle",
                "XPackageCloseMountHandle",
                "XPackageCreateInstallationMonitor",
                "XPackageEnumerateChunkAvailability",
                "XPackageEnumerateFeatures",
                "XPackageEnumeratePackages",
                "XPackageEstimateDownloadSize",
                "XPackageFindChunkAvailability",
                "XPackageGetCurrentProcessPackageIdentifier",
                "XPackageGetInstallationProgress",
                "XPackageGetMountPath",
                "XPackageGetMountPathSize",
                "XPackageGetUserLocale",
                "XPackageGetWriteStats",
                "XPackageInstallChunks",
                "XPackageInstallChunksAsync",
                "XPackageInstallChunksResult",
                "XPackageIsPackagedProcess",
                "XPackageMountWithUiAsync",
                "XPackageMountWithUiResult",
                "XPackageRegisterInstallationProgressChanged",
                "XPackageRegisterPackageInstalled",
                "XPackageUninstallChunks",
                "XPackageUninstallPackage",
                "XPackageUninstallUWPInstance",
                "XPackageUnregisterInstallationProgressChanged",
                "XPackageUnregisterPackageInstalled",
                "XPackageUpdateInstallationMonitor",
                "XPersistentLocalStorageGetPath",
                "XPersistentLocalStorageGetPathSize",
                "XPersistentLocalStorageGetSpaceInfo",
                "XPersistentLocalStoragePromptUserForSpaceAsync",
                "XPersistentLocalStoragePromptUserForSpaceResult",
                "XSpeechSynthesizerCloseHandle",
                "XSpeechSynthesizerCloseStreamHandle",
                "XSpeechSynthesizerCreate",
                "XSpeechSynthesizerCreateStreamFromSsml",
                "XSpeechSynthesizerCreateStreamFromText",
                "XSpeechSynthesizerEnumerateInstalledVoices",
                "XSpeechSynthesizerGetStreamData",
                "XSpeechSynthesizerGetStreamDataSize",
                "XSpeechSynthesizerSetCustomVoice",
                "XSpeechSynthesizerSetDefaultVoice",
                "XSpeechToTextBeginHypothesisString",
                "XSpeechToTextCancelHypothesisString",
                "XSpeechToTextFinalizeHypothesisString",
                "XSpeechToTextSendString",
                "XSpeechToTextSetPositionHint",
                "XSpeechToTextUpdateHypothesisString",
                "XStoreAcquireLicenseForDurablesAsync",
                "XStoreAcquireLicenseForDurablesResult",
                "XStoreAcquireLicenseForPackageAsync",
                "XStoreAcquireLicenseForPackageResult",
                "XStoreCanAcquireLicenseForPackageAsync",
                "XStoreCanAcquireLicenseForPackageResult",
                "XStoreCanAcquireLicenseForStoreIdAsync",
                "XStoreCanAcquireLicenseForStoreIdResult",
                "XStoreCloseContext",
                "XStoreCloseContextHandle",
                "XStoreCloseLicenseHandle",
                "XStoreCloseProductsQueryHandle",
                "XStoreCreateContext",
                "XStoreDownloadAndInstallPackageUpdatesAsync",
                "XStoreDownloadAndInstallPackageUpdatesResult",
                "XStoreDownloadAndInstallPackagesAsync",
                "XStoreDownloadAndInstallPackagesResult",
                "XStoreDownloadAndInstallPackagesResultCount",
                "XStoreDownloadPackageUpdatesAsync",
                "XStoreDownloadPackageUpdatesResult",
                "XStoreEnumerateProductsAsync",
                "XStoreEnumerateProductsQuery",
                "XStoreEnumerateProductsResult",
                "XStoreGetUserCollectionsIdAsync",
                "XStoreGetUserCollectionsIdResult",
                "XStoreGetUserCollectionsIdResultSize",
                "XStoreGetUserPurchaseIdAsync",
                "XStoreGetUserPurchaseIdResult",
                "XStoreGetUserPurchaseIdResultSize",
                "XStoreIsAvailabilityPurchasable",
                "XStoreIsLicenseValid",
                "XStoreProductsQueryHasMorePages",
                "XStoreProductsQueryNextPageAsync",
                "XStoreProductsQueryNextPageResult",
                "XStoreQueryAddOnLicensesAsync",
                "XStoreQueryAddOnLicensesResult",
                "XStoreQueryAddOnLicensesResultCount",
                "XStoreQueryAssociatedProductsAsync",
                "XStoreQueryAssociatedProductsResult",
                "XStoreQueryConsumableBalanceRemainingAsync",
                "XStoreQueryConsumableBalanceRemainingResult",
                "XStoreQueryEntitledProductsAsync",
                "XStoreQueryEntitledProductsResult",
                "XStoreQueryGameAndDlcPackageUpdatesAsync",
                "XStoreQueryGameAndDlcPackageUpdatesResult",
                "XStoreQueryGameAndDlcPackageUpdatesResultCount",
                "XStoreQueryGameLicenseAsync",
                "XStoreQueryGameLicenseResult",
                "XStoreQueryLicenseTokenAsync",
                "XStoreQueryLicenseTokenResult",
                "XStoreQueryLicenseTokenResultSize",
                "XStoreQueryPackageIdentifier",
                "XStoreQueryProductForCurrentGameAsync",
                "XStoreQueryProductForCurrentGameResult",
                "XStoreQueryProductForPackageAsync",
                "XStoreQueryProductForPackageResult",
                "XStoreQueryProductsAsync",
                "XStoreQueryProductsResult",
                "XStoreRegisterGameLicenseChanged",
                "XStoreRegisterPackageLicenseLost",
                "XStoreReportConsumableFulfillmentAsync",
                "XStoreReportConsumableFulfillmentResult",
                "XStoreShowAssociatedProductsUIAsync",
                "XStoreShowAssociatedProductsUIResult",
                "XStoreShowProductPageUIAsync",
                "XStoreShowProductPageUIResult",
                "XStoreShowPurchaseUIAsync",
                "XStoreShowPurchaseUIResult",
                "XStoreShowRateAndReviewUIAsync",
                "XStoreShowRateAndReviewUIResult",
                "XStoreShowRedeemTokenUIAsync",
                "XStoreShowRedeemTokenUIResult",
                "XStoreUnregisterGameLicenseChanged",
                "XStoreUnregisterPackageLicenseLost",
                "XSystemGetAnalyticsInfo",
                "XSystemGetAppSpecificDeviceId",
                "XSystemGetConsoleId",
                "XSystemGetDeviceType",
                "XSystemGetRuntimeInfo",
                "XSystemGetXboxLiveSandboxId",
                "XSystemHandleTrack",
                "XSystemIsHandleValid",
                "XSystemIsRemoteConnectEnabled",
                "XTaskQueueCloseHandle",
                "XTaskQueueCreate",
                "XTaskQueueCreateComposite",
                "XTaskQueueDispatch",
                "XTaskQueueDuplicateHandle",
                "XTaskQueueGetCurrentProcessTaskQueue",
                "XTaskQueueGetPort",
                "XTaskQueueRegisterMonitor",
                "XTaskQueueRegisterWaiter",
                "XTaskQueueSetCurrentProcessTaskQueue",
                "XTaskQueueSubmitCallback",
                "XTaskQueueSubmitDelayedCallback",
                "XTaskQueueTerminate",
                "XTaskQueueUnregisterMonitor",
                "XTaskQueueUnregisterWaiter",
                "XThreadAssertNotTimeSensitive",
                "XThreadIsTimeSensitive",
                "XThreadSetTimeSensitive",
                "XUserAddAsync",
                "XUserAddByIdWithUiAsync",
                "XUserAddByIdWithUiResult",
                "XUserAddResult",
                "XUserCheckPrivilege",
                "XUserCloseHandle",
                "XUserCloseSignOutDeferralHandle",
                "XUserCompare",
                "XUserDuplicateHandle",
                "XUserFindControllerForUserWithUiAsync",
                "XUserFindControllerForUserWithUiResult",
                "XUserFindForDevice",
                "XUserFindUserById",
                "XUserFindUserByLocalId",
                "XUserGetAgeGroup",
                "XUserGetDefaultAudioEndpointUtf16",
                "XUserGetGamerPictureAsync",
                "XUserGetGamerPictureResult",
                "XUserGetGamerPictureResultSize",
                "XUserGetGamertag",
                "XUserGetId",
                "XUserGetIsGuest",
                "XUserGetLocalId",
                "XUserGetLocale",
                "XUserGetMaxUsers",
                "XUserGetSignOutDeferral",
                "XUserGetState",
                "XUserGetTokenAndSignatureAsync",
                "XUserGetTokenAndSignatureResult",
                "XUserGetTokenAndSignatureResultSize",
                "XUserGetTokenAndSignatureUtf16Async",
                "XUserGetTokenAndSignatureUtf16Result",
                "XUserGetTokenAndSignatureUtf16ResultSize",
                "XUserIsStoreUser",
                "XUserRegisterForChangeEvent",
                "XUserRegisterForDefaultAudioEndpointUtf16Changed",
                "XUserRegisterForDeviceAssociationChanged",
                "XUserResolveIssueWithUiAsync",
                "XUserResolveIssueWithUiResult",
                "XUserResolveIssueWithUiUtf16Async",
                "XUserResolveIssueWithUiUtf16Result",
                "XUserResolvePrivilegeWithUiAsync",
                "XUserResolvePrivilegeWithUiResult",
                "XUserUnregisterForChangeEvent",
                "XUserUnregisterForDefaultAudioEndpointUtf16Changed",
                "XUserUnregisterForDeviceAssociationChanged",
            ],
        ),
        (
            "xgameruntime.thunks.dll",
            &[
                "InitializeApiImpl",
                "InitializeApiImplEx",
                "InitializeApiImplEx2",
                "QueryApiImpl",
                "UninitializeApiImpl",
                "XAppBroadcastGetStatus",
                "XAppBroadcastIsAppBroadcasting",
                "XAppBroadcastRegisterIsAppBroadcastingChanged",
                "XAppBroadcastShowUI",
                "XAppBroadcastUnregisterIsAppBroadcastingChanged",
                "XAppCaptureCloseLocalStream",
                "XAppCaptureCloseScreenshotStream",
                "XAppCaptureDisableRecord",
                "XAppCaptureEnableRecord",
                "XAppCaptureGetVideoCaptureSettings",
                "XAppCaptureMetadataAddDoubleEvent",
                "XAppCaptureMetadataAddInt32Event",
                "XAppCaptureMetadataAddStringEvent",
                "XAppCaptureMetadataRemainingStorageBytesAvailable",
                "XAppCaptureMetadataStartDoubleState",
                "XAppCaptureMetadataStartInt32State",
                "XAppCaptureMetadataStartStringState",
                "XAppCaptureMetadataStopAllStates",
                "XAppCaptureMetadataStopState",
                "XAppCaptureOpenScreenshotStream",
                "XAppCaptureReadLocalStream",
                "XAppCaptureReadScreenshotStream",
                "XAppCaptureRecordDiagnosticClip",
                "XAppCaptureRecordTimespan",
                "XAppCaptureRegisterMetadataPurged",
                "XAppCaptureTakeDiagnosticScreenshot",
                "XAppCaptureTakeScreenshot",
                "XAppCaptureUnRegisterMetadataPurged",
                "XAsyncBegin",
                "XAsyncBeginAlloc",
                "XAsyncCancel",
                "XAsyncComplete",
                "XAsyncGetResult",
                "XAsyncGetResultSize",
                "XAsyncGetStatus",
                "XAsyncRun",
                "XAsyncSchedule",
                "XClosedCaptionGetProperties",
                "XClosedCaptionSetEnabled",
                "XDisplayAcquireTimeoutDeferral",
                "XDisplayCloseTimeoutDeferralHandle",
                "XDisplayTryEnableHdrMode",
                "XErrorReport",
                "XErrorSetCallback",
                "XErrorSetOptions",
                "XGameEventWrite",
                "XGameGetXboxTitleId",
                "XGameInviteRegisterForEvent",
                "XGameInviteUnregisterForEvent",
                "XGameProtocolRegisterForActivation",
                "XGameProtocolUnregisterForActivation",
                "XGameRuntimeInitialize",
                "XGameRuntimeIsFeatureAvailable",
                "XGameRuntimeUninitialize",
                "XGameSaveCloseContainer",
                "XGameSaveCloseProvider",
                "XGameSaveCloseUpdate",
                "XGameSaveCreateContainer",
                "XGameSaveCreateUpdate",
                "XGameSaveDeleteContainer",
                "XGameSaveDeleteContainerAsync",
                "XGameSaveDeleteContainerResult",
                "XGameSaveEnumerateBlobInfo",
                "XGameSaveEnumerateBlobInfoByName",
                "XGameSaveEnumerateContainerInfo",
                "XGameSaveEnumerateContainerInfoByName",
                "XGameSaveFilesGetFolderWithUiAsync",
                "XGameSaveFilesGetFolderWithUiResult",
                "XGameSaveFilesGetRemainingQuota",
                "XGameSaveGetContainerInfo",
                "XGameSaveGetRemainingQuota",
                "XGameSaveGetRemainingQuotaAsync",
                "XGameSaveGetRemainingQuotaResult",
                "XGameSaveInitializeProvider",
                "XGameSaveInitializeProviderAsync",
                "XGameSaveInitializeProviderResult",
                "XGameSaveReadBlobData",
                "XGameSaveReadBlobDataAsync",
                "XGameSaveReadBlobDataResult",
                "XGameSaveSubmitBlobDelete",
                "XGameSaveSubmitBlobWrite",
                "XGameSaveSubmitUpdate",
                "XGameSaveSubmitUpdateAsync",
                "XGameSaveSubmitUpdateResult",
                "XGameStreamingGetClientCount",
                "XGameStreamingGetClientIPAddress",
                "XGameStreamingGetClients",
                "XGameStreamingGetConnectionState",
                "XGameStreamingGetDisplayDetails",
                "XGameStreamingGetLastFrameDisplayed",
                "XGameStreamingGetServerLocationName",
                "XGameStreamingGetServerLocationNameSize",
                "XGameStreamingGetSessionId",
                "XGameStreamingGetStreamAddedLatency",
                "XGameStreamingGetStreamPhysicalDimensions",
                "XGameStreamingGetTouchBundleVersion",
                "XGameStreamingGetTouchBundleVersionNameSize",
                "XGameStreamingHideTouchControls",
                "XGameStreamingHideTouchControlsOnClient",
                "XGameStreamingInitialize",
                "XGameStreamingIsStreaming",
                "XGameStreamingIsTouchInputEnabled",
                "XGameStreamingRegisterClientPropertiesChanged",
                "XGameStreamingRegisterConnectionStateChanged",
                "XGameStreamingSetResolution",
                "XGameStreamingShowTouchControlLayout",
                "XGameStreamingShowTouchControlLayoutOnClient",
                "XGameStreamingShowTouchControlsWithStateUpdate",
                "XGameStreamingShowTouchControlsWithStateUpdateOnClient",
                "XGameStreamingUninitialize",
                "XGameStreamingUnregisterClientPropertiesChanged",
                "XGameStreamingUnregisterConnectionStateChanged",
                "XGameStreamingUpdateTouchControlsState",
                "XGameStreamingUpdateTouchControlsStateOnClient",
                "XGameUiSetNotificationPositionHint",
                "XGameUiShowAchievementsAsync",
                "XGameUiShowAchievementsResult",
                "XGameUiShowErrorDialogAsync",
                "XGameUiShowErrorDialogResult",
                "XGameUiShowMessageDialogAsync",
                "XGameUiShowMessageDialogResult",
                "XGameUiShowMultiplayerActivityGameInviteAsync",
                "XGameUiShowMultiplayerActivityGameInviteResult",
                "XGameUiShowPlayerPickerAsync",
                "XGameUiShowPlayerPickerResult",
                "XGameUiShowPlayerPickerResultCount",
                "XGameUiShowPlayerProfileCardAsync",
                "XGameUiShowPlayerProfileCardResult",
                "XGameUiShowSendGameInviteAsync",
                "XGameUiShowSendGameInviteResult",
                "XGameUiShowTextEntryAsync",
                "XGameUiShowTextEntryResult",
                "XGameUiShowTextEntryResultSize",
                "XGameUiShowWebAuthenticationAsync",
                "XGameUiShowWebAuthenticationResult",
                "XGameUiShowWebAuthenticationResultSize",
                "XGameUiShowWebAuthenticationWithOptionsAsync",
                "XGameUiTextEntryClose",
                "XGameUiTextEntryGetExtents",
                "XGameUiTextEntryGetState",
                "XGameUiTextEntryOpen",
                "XGameUiTextEntryUpdatePositionHint",
                "XGameUiTextEntryUpdateVisibility",
                "XHighContrastGetMode",
                "XLaunchGetLaunchUri",
                "XLaunchNewGame",
                "XLaunchRestartOnCrash",
                "XLaunchUri",
                "XNetworkingGetConnectivityHint",
                "XNetworkingQueryConfigurationSetting",
                "XNetworkingQueryPreferredLocalUdpMultiplayerPort",
                "XNetworkingQueryPreferredLocalUdpMultiplayerPortAsync",
                "XNetworkingQueryPreferredLocalUdpMultiplayerPortAsyncResult",
                "XNetworkingQuerySecurityInformationForUrlAsync",
                "XNetworkingQuerySecurityInformationForUrlAsyncResult",
                "XNetworkingQuerySecurityInformationForUrlAsyncResultSize",
                "XNetworkingQuerySecurityInformationForUrlUtf16Async",
                "XNetworkingQuerySecurityInformationForUrlUtf16AsyncResult",
                "XNetworkingQuerySecurityInformationForUrlUtf16AsyncResultSize",
                "XNetworkingQueryStatistics",
                "XNetworkingRegisterConnectivityHintChanged",
                "XNetworkingRegisterPreferredLocalUdpMultiplayerPortChanged",
                "XNetworkingUnregisterConnectivityHintChanged",
                "XNetworkingUnregisterPreferredLocalUdpMultiplayerPortChanged",
                "XNetworkingVerifyServerCertificate",
                "XPackageChangeChunkInstallOrder",
                "XPackageCloseInstallationMonitorHandle",
                "XPackageCloseMountHandle",
                "XPackageCreateInstallationMonitor",
                "XPackageEnumerateChunkAvailability",
                "XPackageEnumerateFeatures",
                "XPackageEnumeratePackages",
                "XPackageEstimateDownloadSize",
                "XPackageFindChunkAvailability",
                "XPackageGetCurrentProcessPackageIdentifier",
                "XPackageGetInstallationProgress",
                "XPackageGetMountPath",
                "XPackageGetMountPathSize",
                "XPackageGetUserLocale",
                "XPackageGetWriteStats",
                "XPackageInstallChunks",
                "XPackageInstallChunksAsync",
                "XPackageInstallChunksResult",
                "XPackageIsPackagedProcess",
                "XPackageMountWithUiAsync",
                "XPackageMountWithUiResult",
                "XPackageRegisterInstallationProgressChanged",
                "XPackageRegisterPackageInstalled",
                "XPackageUninstallChunks",
                "XPackageUninstallPackage",
                "XPackageUninstallUWPInstance",
                "XPackageUnregisterInstallationProgressChanged",
                "XPackageUnregisterPackageInstalled",
                "XPackageUpdateInstallationMonitor",
                "XPersistentLocalStorageGetPath",
                "XPersistentLocalStorageGetPathSize",
                "XPersistentLocalStorageGetSpaceInfo",
                "XPersistentLocalStoragePromptUserForSpaceAsync",
                "XPersistentLocalStoragePromptUserForSpaceResult",
                "XSpeechSynthesizerCloseHandle",
                "XSpeechSynthesizerCloseStreamHandle",
                "XSpeechSynthesizerCreate",
                "XSpeechSynthesizerCreateStreamFromSsml",
                "XSpeechSynthesizerCreateStreamFromText",
                "XSpeechSynthesizerEnumerateInstalledVoices",
                "XSpeechSynthesizerGetStreamData",
                "XSpeechSynthesizerGetStreamDataSize",
                "XSpeechSynthesizerSetCustomVoice",
                "XSpeechSynthesizerSetDefaultVoice",
                "XSpeechToTextBeginHypothesisString",
                "XSpeechToTextCancelHypothesisString",
                "XSpeechToTextFinalizeHypothesisString",
                "XSpeechToTextSendString",
                "XSpeechToTextSetPositionHint",
                "XSpeechToTextUpdateHypothesisString",
                "XStoreAcquireLicenseForDurablesAsync",
                "XStoreAcquireLicenseForDurablesResult",
                "XStoreAcquireLicenseForPackageAsync",
                "XStoreAcquireLicenseForPackageResult",
                "XStoreCanAcquireLicenseForPackageAsync",
                "XStoreCanAcquireLicenseForPackageResult",
                "XStoreCanAcquireLicenseForStoreIdAsync",
                "XStoreCanAcquireLicenseForStoreIdResult",
                "XStoreCloseContext",
                "XStoreCloseContextHandle",
                "XStoreCloseLicenseHandle",
                "XStoreCloseProductsQueryHandle",
                "XStoreCreateContext",
                "XStoreDownloadAndInstallPackageUpdatesAsync",
                "XStoreDownloadAndInstallPackageUpdatesResult",
                "XStoreDownloadAndInstallPackagesAsync",
                "XStoreDownloadAndInstallPackagesResult",
                "XStoreDownloadAndInstallPackagesResultCount",
                "XStoreDownloadPackageUpdatesAsync",
                "XStoreDownloadPackageUpdatesResult",
                "XStoreEnumerateProductsQuery",
                "XStoreGetUserCollectionsIdAsync",
                "XStoreGetUserCollectionsIdResult",
                "XStoreGetUserCollectionsIdResultSize",
                "XStoreGetUserPurchaseIdAsync",
                "XStoreGetUserPurchaseIdResult",
                "XStoreGetUserPurchaseIdResultSize",
                "XStoreIsAvailabilityPurchasable",
                "XStoreIsLicenseValid",
                "XStoreProductsQueryHasMorePages",
                "XStoreProductsQueryNextPageAsync",
                "XStoreProductsQueryNextPageResult",
                "XStoreQueryAddOnLicensesAsync",
                "XStoreQueryAddOnLicensesResult",
                "XStoreQueryAddOnLicensesResultCount",
                "XStoreQueryAssociatedProductsAsync",
                "XStoreQueryAssociatedProductsResult",
                "XStoreQueryConsumableBalanceRemainingAsync",
                "XStoreQueryConsumableBalanceRemainingResult",
                "XStoreQueryEntitledProductsAsync",
                "XStoreQueryEntitledProductsResult",
                "XStoreQueryGameAndDlcPackageUpdatesAsync",
                "XStoreQueryGameAndDlcPackageUpdatesResult",
                "XStoreQueryGameAndDlcPackageUpdatesResultCount",
                "XStoreQueryGameLicenseAsync",
                "XStoreQueryGameLicenseResult",
                "XStoreQueryLicenseTokenAsync",
                "XStoreQueryLicenseTokenResult",
                "XStoreQueryLicenseTokenResultSize",
                "XStoreQueryPackageIdentifier",
                "XStoreQueryProductForCurrentGameAsync",
                "XStoreQueryProductForCurrentGameResult",
                "XStoreQueryProductForPackageAsync",
                "XStoreQueryProductForPackageResult",
                "XStoreQueryProductsAsync",
                "XStoreQueryProductsResult",
                "XStoreRegisterGameLicenseChanged",
                "XStoreRegisterPackageLicenseLost",
                "XStoreReportConsumableFulfillmentAsync",
                "XStoreReportConsumableFulfillmentResult",
                "XStoreShowAssociatedProductsUIAsync",
                "XStoreShowAssociatedProductsUIResult",
                "XStoreShowProductPageUIAsync",
                "XStoreShowProductPageUIResult",
                "XStoreShowPurchaseUIAsync",
                "XStoreShowPurchaseUIResult",
                "XStoreShowRateAndReviewUIAsync",
                "XStoreShowRateAndReviewUIResult",
                "XStoreShowRedeemTokenUIAsync",
                "XStoreShowRedeemTokenUIResult",
                "XStoreUnregisterGameLicenseChanged",
                "XStoreUnregisterPackageLicenseLost",
                "XSystemGetAnalyticsInfo",
                "XSystemGetAppSpecificDeviceId",
                "XSystemGetConsoleId",
                "XSystemGetDeviceType",
                "XSystemGetRuntimeInfo",
                "XSystemGetXboxLiveSandboxId",
                "XSystemHandleTrack",
                "XSystemIsHandleValid",
                "XSystemIsRemoteConnectEnabled",
                "XTaskQueueCloseHandle",
                "XTaskQueueCreate",
                "XTaskQueueCreateComposite",
                "XTaskQueueDispatch",
                "XTaskQueueDuplicateHandle",
                "XTaskQueueGetCurrentProcessTaskQueue",
                "XTaskQueueGetPort",
                "XTaskQueueRegisterMonitor",
                "XTaskQueueRegisterWaiter",
                "XTaskQueueSetCurrentProcessTaskQueue",
                "XTaskQueueSubmitCallback",
                "XTaskQueueSubmitDelayedCallback",
                "XTaskQueueTerminate",
                "XTaskQueueUnregisterMonitor",
                "XTaskQueueUnregisterWaiter",
                "XThreadAssertNotTimeSensitive",
                "XThreadIsTimeSensitive",
                "XThreadSetTimeSensitive",
                "XUserAddAsync",
                "XUserAddByIdWithUiAsync",
                "XUserAddByIdWithUiResult",
                "XUserAddResult",
                "XUserCheckPrivilege",
                "XUserCloseHandle",
                "XUserCloseSignOutDeferralHandle",
                "XUserCompare",
                "XUserDuplicateHandle",
                "XUserFindControllerForUserWithUiAsync",
                "XUserFindControllerForUserWithUiResult",
                "XUserFindForDevice",
                "XUserFindUserById",
                "XUserFindUserByLocalId",
                "XUserGetAgeGroup",
                "XUserGetDefaultAudioEndpointUtf16",
                "XUserGetGamerPictureAsync",
                "XUserGetGamerPictureResult",
                "XUserGetGamerPictureResultSize",
                "XUserGetGamertag",
                "XUserGetId",
                "XUserGetIsGuest",
                "XUserGetLocalId",
                "XUserGetLocale",
                "XUserGetMaxUsers",
                "XUserGetSignOutDeferral",
                "XUserGetState",
                "XUserGetTokenAndSignatureAsync",
                "XUserGetTokenAndSignatureResult",
                "XUserGetTokenAndSignatureResultSize",
                "XUserGetTokenAndSignatureUtf16Async",
                "XUserGetTokenAndSignatureUtf16Result",
                "XUserGetTokenAndSignatureUtf16ResultSize",
                "XUserIsStoreUser",
                "XUserRegisterForChangeEvent",
                "XUserRegisterForDefaultAudioEndpointUtf16Changed",
                "XUserRegisterForDeviceAssociationChanged",
                "XUserResolveIssueWithUiAsync",
                "XUserResolveIssueWithUiResult",
                "XUserResolveIssueWithUiUtf16Async",
                "XUserResolveIssueWithUiUtf16Result",
                "XUserResolvePrivilegeWithUiAsync",
                "XUserResolvePrivilegeWithUiResult",
                "XUserUnregisterForChangeEvent",
                "XUserUnregisterForDefaultAudioEndpointUtf16Changed",
                "XUserUnregisterForDeviceAssociationChanged",
            ],
        ),
        (
            "xcurl.dll",
            &[
                "KraitCurlSlistAppend",
                "KraitCurlSlistFreeAll",
                "KraitCurlGlobalInit",
                "KraitCurlGlobalCleanup",
                "KraitCurlEasyInit",
                "KraitCurlEasyCleanup",
                "KraitCurlEasySetOptPtr",
                "KraitCurlEasySetOptLong",
                "KraitCurlEasyPerform",
                "KraitCurlEasyGetInfoLong",
                "KraitCurlProbeTlsContext",
                "curl_easy_cleanup",
                "curl_easy_duphandle",
                "curl_easy_escape",
                "curl_easy_getinfo",
                "curl_easy_init",
                "curl_easy_perform",
                "curl_easy_reset",
                "curl_easy_setopt",
                "curl_easy_strerror",
                "curl_easy_unescape",
                "curl_escape",
                "curl_formadd",
                "curl_formfree",
                "curl_formget",
                "curl_free",
                "curl_getdate",
                "curl_global_cleanup",
                "curl_global_init",
                "curl_global_init_mem",
                "curl_global_sslset",
                "curl_mime_addpart",
                "curl_mime_data",
                "curl_mime_data_cb",
                "curl_mime_encoder",
                "curl_mime_filedata",
                "curl_mime_filename",
                "curl_mime_free",
                "curl_mime_headers",
                "curl_mime_init",
                "curl_mime_name",
                "curl_mime_subparts",
                "curl_mime_type",
                "curl_multi_add_handle",
                "curl_multi_cleanup",
                "curl_multi_info_read",
                "curl_multi_init",
                "curl_multi_perform",
                "curl_multi_poll",
                "curl_multi_remove_handle",
                "curl_multi_setopt",
                "curl_multi_strerror",
                "curl_multi_wait",
                "curl_multi_wakeup",
                "curl_share_cleanup",
                "curl_share_init",
                "curl_share_setopt",
                "curl_share_strerror",
                "curl_slist_append",
                "curl_slist_free_all",
                "curl_unescape",
                "curl_url",
                "curl_url_cleanup",
                "curl_url_dup",
                "curl_url_get",
                "curl_url_set",
                "curl_version",
                "curl_version_info",
                "xcurl_global_init_mem",
                "xcurl_global_resume",
                "xcurl_global_set_request_limit",
                "xcurl_global_suspend",
            ],
        ),
        (
            "libhttpclient.gdk.dll",
            &[
                "HCAddCallRoutedHandler",
                "HCAddWebSocketRoutedHandler",
                "HCCleanup",
                "HCCleanupAsync",
                "HCGetHttpCallPerformFunction",
                "HCGetLibVersion",
                "HCGetWebSocketConnectResult",
                "HCGetWebSocketFunctions",
                "HCGetWebSocketSendMessageResult",
                "HCHttpCallCloseHandle",
                "HCHttpCallCreate",
                "HCHttpCallDuplicateHandle",
                "HCHttpCallGetContext",
                "HCHttpCallGetId",
                "HCHttpCallGetRequestUrl",
                "HCHttpCallPerformAsync",
                "HCHttpCallRequestEnableGzipCompression",
                "HCHttpCallRequestGetHeader",
                "HCHttpCallRequestGetHeaderAtIndex",
                "HCHttpCallRequestGetNumHeaders",
                "HCHttpCallRequestGetRequestBodyBytes",
                "HCHttpCallRequestGetRequestBodyReadFunction",
                "HCHttpCallRequestGetRequestBodyString",
                "HCHttpCallRequestGetRetryAllowed",
                "HCHttpCallRequestGetRetryCacheId",
                "HCHttpCallRequestGetRetryDelay",
                "HCHttpCallRequestGetTimeout",
                "HCHttpCallRequestGetTimeoutWindow",
                "HCHttpCallRequestGetUrl",
                "HCHttpCallRequestSetHeader",
                "HCHttpCallRequestSetRequestBodyBytes",
                "HCHttpCallRequestSetRequestBodyReadFunction",
                "HCHttpCallRequestSetRequestBodyString",
                "HCHttpCallRequestSetRetryAllowed",
                "HCHttpCallRequestSetRetryCacheId",
                "HCHttpCallRequestSetRetryDelay",
                "HCHttpCallRequestSetSSLValidation",
                "HCHttpCallRequestSetTimeout",
                "HCHttpCallRequestSetTimeoutWindow",
                "HCHttpCallRequestSetUrl",
                "HCHttpCallResponseAppendResponseBodyBytes",
                "HCHttpCallResponseGetHeader",
                "HCHttpCallResponseGetHeaderAtIndex",
                "HCHttpCallResponseGetNetworkErrorCode",
                "HCHttpCallResponseGetNumHeaders",
                "HCHttpCallResponseGetPlatformNetworkErrorMessage",
                "HCHttpCallResponseGetResponseBodyBytes",
                "HCHttpCallResponseGetResponseBodyBytesSize",
                "HCHttpCallResponseGetResponseBodyWriteFunction",
                "HCHttpCallResponseGetResponseString",
                "HCHttpCallResponseGetStatusCode",
                "HCHttpCallResponseSetGzipCompressed",
                "HCHttpCallResponseSetHeader",
                "HCHttpCallResponseSetHeaderWithLength",
                "HCHttpCallResponseSetNetworkErrorCode",
                "HCHttpCallResponseSetPlatformNetworkErrorMessage",
                "HCHttpCallResponseSetResponseBodyBytes",
                "HCHttpCallResponseSetResponseBodyWriteFunction",
                "HCHttpCallResponseSetStatusCode",
                "HCHttpCallSetContext",
                "HCHttpCallSetTracing",
                "HCHttpDisableAssertsForSSLValidationInDevSandboxes",
                "HCInitialize",
                "HCIsInitialized",
                "HCMemGetFunctions",
                "HCMemSetFunctions",
                "HCMockAddMock",
                "HCMockCallCloseHandle",
                "HCMockCallCreate",
                "HCMockCallDuplicateHandle",
                "HCMockClearMocks",
                "HCMockRemoveMock",
                "HCMockResponseSetHeader",
                "HCMockResponseSetNetworkErrorCode",
                "HCMockResponseSetResponseBodyBytes",
                "HCMockResponseSetStatusCode",
                "HCMockSetMockMatchedCallback",
                "HCRemoveCallRoutedHandler",
                "HCRemoveWebSocketRoutedHandler",
                "HCSetGlobalProxy",
                "HCSetHttpCallPerformFunction",
                "HCSetWebSocketFunctions",
                "HCSettingsGetTraceLevel",
                "HCSettingsSetTraceLevel",
                "HCTraceCleanup",
                "HCTraceImplMessage",
                "HCTraceImplMessage_v",
                "HCTraceImplScopeId",
                "HCTraceInit",
                "HCTraceSetClientCallback",
                "HCTraceSetEtwEnabled",
                "HCTraceSetPlatformCallbacks",
                "HCTraceSetTraceToDebugger",
                "HCWebSocketCloseHandle",
                "HCWebSocketConnectAsync",
                "HCWebSocketCreate",
                "HCWebSocketDisconnect",
                "HCWebSocketDuplicateHandle",
                "HCWebSocketGetBinaryMessageFragmentEventFunction",
                "HCWebSocketGetEventFunctions",
                "HCWebSocketGetHeader",
                "HCWebSocketGetHeaderAtIndex",
                "HCWebSocketGetNumHeaders",
                "HCWebSocketGetProxyUri",
                "HCWebSocketSendBinaryMessageAsync",
                "HCWebSocketSendMessageAsync",
                "HCWebSocketSetBinaryMessageFragmentEventFunction",
                "HCWebSocketSetHeader",
                "HCWebSocketSetMaxReceiveBufferSize",
                "HCWebSocketSetProxyUri",
                "HCWinHttpResume",
                "HCWinHttpSuspend",
            ],
        ),
        (
            "gameinput.dll",
            &[
                "GameInputCreate",
                "GameInputInitialize",
                "GameInputRelease",
                "GameInputCloseWaitHandle",
                "GameInputDeviceCreateMapper",
                "GameInputGetDeviceInfo",
                "GameInputGetCurrentGamepadReading",
                "GameInputGetCurrentKeyboardReading",
                "GameInputGetCurrentMouseReading",
                "GameInputSetRumbleState",
                "GameInputRegisterDeviceCallback",
                "GameInputUnregisterDeviceCallback",
                "GameInputRegisterReadingCallback",
                "GameInputUnregisterReadingCallback",
                "GameInputCreateDispatcher",
                "GameInputDispatchEvents",
                "GameInputReleaseDispatcher",
                "GameInputProbeBackendName",
                "GameInputEnumerateEvdevDevices",
            ],
        ),
        (
            "gameinputredist.dll",
            &[
                "GameInputCreate",
                "GameInputInitialize",
                "GameInputRelease",
                "GameInputCloseWaitHandle",
                "GameInputDeviceCreateMapper",
                "GameInputGetDeviceInfo",
                "GameInputGetCurrentGamepadReading",
                "GameInputGetCurrentKeyboardReading",
                "GameInputGetCurrentMouseReading",
                "GameInputSetRumbleState",
                "GameInputRegisterDeviceCallback",
                "GameInputUnregisterDeviceCallback",
                "GameInputRegisterReadingCallback",
                "GameInputUnregisterReadingCallback",
                "GameInputCreateDispatcher",
                "GameInputDispatchEvents",
                "GameInputReleaseDispatcher",
                "GameInputProbeBackendName",
                "GameInputEnumerateEvdevDevices",
            ],
        ),
        ("xg_xs.dll", XG_EXPORTS),
        ("xg_x.dll", XG_EXPORTS),
        ("d3d12_xs.dll", D3D12X_EXPORTS),
        ("d3d12_x.dll", D3D12X_EXPORTS),
        ("dstorage_xs.dll", DSTORAGE_EXPORTS),
        ("dstorage_x.dll", DSTORAGE_EXPORTS),
        ("dstorage.dll", DSTORAGE_EXPORTS),
        ("dstoragecore.dll", DSTORAGE_EXPORTS),
        ("xaudio2_9.dll", XAUDIO2_EXPORTS),
        ("xaudio2_x.dll", XAUDIO2_EXPORTS),
        ("xaudio2_9redist.dll", XAUDIO2_EXPORTS),
        ("microsoft.xbox.services.dll", XSAPI_EXPORTS),
        ("xsapi.dll", XSAPI_EXPORTS),
        ("microsoft.xbox.services.gdk.c.thunks.dll", XSAPI_EXPORTS),
        (
            "microsoft.xbox.services.141.gdk.c.thunks.dll",
            XSAPI_EXPORTS,
        ),
        (
            "microsoft.xbox.services.142.gdk.c.thunks.dll",
            XSAPI_EXPORTS,
        ),
        ("microsoft.xbox.services.c.thunks.dll", XSAPI_EXPORTS),
        ("microsoft.xbox.services.api.c.dll", XSAPI_EXPORTS),
        ("xgamingruntimethunks.dll", XGAMERUNTIME_EXPORTS),
        ("xruntime.dll", XGAMERUNTIME_EXPORTS),
        ("libhttpclient.dll", LIBHTTPCLIENT_EXPORTS),
        ("libhttpclient.141.gdk.c.dll", LIBHTTPCLIENT_EXPORTS),
        ("libhttpclient.142.gdk.c.dll", LIBHTTPCLIENT_EXPORTS),
        ("libhttpclient.141.win32.c.dll", LIBHTTPCLIENT_EXPORTS),
        ("xal.dll", XAL_EXPORTS),
        ("xal.win32.dll", XAL_EXPORTS),
        ("xal.gdk.dll", XAL_EXPORTS),
        ("xal.141.win32.dll", XAL_EXPORTS),
        ("xal.142.win32.dll", XAL_EXPORTS),
        ("playfabcore.dll", PLAYFAB_CORE_EXPORTS),
        ("playfabcore.gdk.dll", PLAYFAB_CORE_EXPORTS),
        ("playfabcore.win32.dll", PLAYFAB_CORE_EXPORTS),
        ("libplayfabcore.dll", PLAYFAB_CORE_EXPORTS),
        ("playfabservices.dll", PLAYFAB_SERVICES_EXPORTS),
        ("playfabservices.gdk.dll", PLAYFAB_SERVICES_EXPORTS),
        ("playfabservices.win32.dll", PLAYFAB_SERVICES_EXPORTS),
        ("playfabgamesave.dll", PLAYFAB_GAMESAVE_EXPORTS),
        ("playfabgamesavegdk.dll", PLAYFAB_GAMESAVE_EXPORTS),
        ("playfabgamesavewin.dll", PLAYFAB_GAMESAVE_EXPORTS),
        ("playfabmultiplayerwin.dll", PLAYFAB_MULTIPLAYER_EXPORTS),
        ("playfabmultiplayergdk.dll", PLAYFAB_MULTIPLAYER_EXPORTS),
        ("playfabmultiplayer.dll", PLAYFAB_MULTIPLAYER_EXPORTS),
        ("party.dll", PARTY_EXPORTS),
        ("partywin.dll", PARTY_EXPORTS),
        ("partygdk.dll", PARTY_EXPORTS),
        ("partywin7.dll", PARTY_EXPORTS),
        ("partyxboxlive.dll", PARTY_XBL_EXPORTS),
        ("partyxboxlivewin.dll", PARTY_XBL_EXPORTS),
        ("partyxboxlivegdk.dll", PARTY_XBL_EXPORTS),
        ("gamechat2.dll", GAMECHAT2_EXPORTS),
        ("microsoft.xbox.gamechat.dll", GAMECHAT2_EXPORTS),
        (
            "gamingservicesproxy.dll",
            &[
                "DllGetClassObject",
                "DllGetActivationFactory",
                "DllCanUnloadNow",
                "GetGamingServicesProxy",
                "GSProxyInitialize",
                "GSProxyUninitialize",
                "GSProxyCheckLicense",
                "GSProxyQueryEntitlement",
                "GSProxyGetInstallationState",
                "GSProxyGetUserToken",
                "GSProxyRegisterPackageChangeCallback",
                "GSProxyUnregisterPackageChangeCallback",
            ],
        ),
        (
            "gamingservices.dll",
            &[
                "DllGetClassObject",
                "DllGetActivationFactory",
                "DllCanUnloadNow",
                "GamingServicesInitialize",
                "GamingServicesUninitialize",
                "GamingServicesGetVersion",
                "GamingServicesGetServiceStatus",
                "GamingServicesIsRunning",
                "GamingServicesGetSandboxId",
                "GamingServicesGetDeviceId",
            ],
        ),
        (
            "gamingservicesnet.dll",
            &[
                "GamingServicesNetInitialize",
                "GamingServicesNetUninitialize",
                "GamingServicesNetGetConnectionState",
                "GamingServicesNetCreateSocket",
                "GamingServicesNetCloseSocket",
            ],
        ),
        (
            "gamingtcuihelpers.dll",
            &[
                "ShowGameInviteUI",
                "ShowProfileCardUI",
                "ShowChangeFriendRelationshipUI",
                "ShowTitleAchievementsUI",
                "ShowPlayerPickerUI",
                "ShowGamerCardUI",
                "ShowMessageDialogUI",
                "ShowStoreProductUI",
                "ShowAccountPickerUI",
                "CheckGamingPrivilegeWithUI",
                "CheckGamingPrivilegeSilently",
                "ShowGameInviteUIForUser",
                "ShowProfileCardUIForUser",
                "ShowTitleAchievementsUIForUser",
                "ShowPlayerPickerUIForUser",
                "ShowCustomizeUserProfileUI",
                "ShowFindFriendsUI",
                "ShowGameInfoUI",
                "ShowUserSettingsUI",
                "ShowVirtualKeyboardUI",
            ],
        ),
        (
            "xstore.dll",
            &[
                "XStoreCreateContext",
                "XStoreCloseContext",
                "XStoreCloseContextHandle",
                "XStoreQueryGameLicenseAsync",
                "XStoreQueryGameLicenseResult",
                "XStoreIsLicenseValid",
                "XStoreCloseLicenseHandle",
                "XStoreQueryAddOnLicensesAsync",
                "XStoreQueryAddOnLicensesResultCount",
                "XStoreQueryAddOnLicensesResult",
            ],
        ),
        (
            "xgameplatform.dll",
            &[
                "XGamePlatformInitialize",
                "XGamePlatformUninitialize",
                "XGamePlatformGetDeviceType",
                "XGamePlatformGetDeviceId",
                "XGamePlatformGetSandboxId",
                "XGamePlatformGetTitleId",
                "XGamePlatformGetSystemVersion",
                "XGamePlatformIsGamingServicesAvailable",
                "XGamePlatformGetPowerState",
                "XGamePlatformRegisterSuspendHandler",
                "XGamePlatformUnregisterSuspendHandler",
                "XGamePlatformRegisterConstrainedHandler",
                "XGamePlatformUnregisterConstrainedHandler",
            ],
        ),
        (
            "windows.gaming.xboxlive.storage.dll",
            &[
                "DllGetActivationFactory",
                "DllCanUnloadNow",
                "XblStorageCreateProvider",
                "XblStorageCloseProvider",
                "XblStorageGetContainer",
                "XblStorageWriteBlob",
                "XblStorageReadBlob",
                "XblStorageDeleteBlob",
                "XblStorageGetRemainingQuota",
            ],
        ),
        (
            "xboxliveinproc.dll",
            &[
                "XblInProcInitialize",
                "XblInProcCleanup",
                "XblInProcGetDefaultUser",
                "XblInProcSignInSilently",
                "XblInProcSignInWithUi",
                "XblInProcGetGamertag",
                "XblInProcGetXboxUserId",
                "XblInProcGetTokenAndSignature",
                "XblInProcUnlockAchievement",
                "XblInProcGetAchievementProgress",
                "XblInProcWriteStat",
                "XblInProcGetStat",
            ],
        ),
        (
            "eraadapter.dll",
            &[
                "EraAdapterInitialize",
                "EraAdapterUninitialize",
                "EraAdapterGetDeviceType",
                "EraAdapterGetTitleId",
                "EraAdapterGetSandboxId",
                "EraAdapterGetLocalUser",
                "EraAdapterGetUserGamertag",
                "EraAdapterGetUserXuid",
                "EraAdapterQueryLicense",
                "EraAdapterMountSaveStorage",
                "EraAdapterGetSavePath",
                "EraAdapterGetConsoleRegion",
                "EraAdapterGetMemoryBudget",
            ],
        ),
        (
            "microsoft.gaming.xboxgamebar.dll",
            &[
                "DllGetActivationFactory",
                "DllCanUnloadNow",
                "XboxGameBarIsEnabled",
                "XboxGameBarGetVersion",
                "XboxGameBarIsVisible",
                "XboxGameBarSetVisible",
                "XboxGameBarRequestForeground",
                "XboxGameBarCenterWindow",
                "XboxGameBarPinWidget",
                "XboxGameBarUnpinWidget",
                "XboxGameBarGetDisplayMode",
                "XboxGameBarCreateWidget",
                "XboxGameBarDestroyWidget",
            ],
        ),
        (
            "directml.dll",
            &[
                "DMLCreateDevice",
                "DMLCreateDevice1",
                "DMLCreateDeviceAndDirectMLOperator",
                "DMLCreateDeviceX",
            ],
        ),
        (
            "dml_xs.dll",
            &[
                "DMLCreateDevice",
                "DMLCreateDevice1",
                "DMLCreateDeviceAndDirectMLOperator",
                "DMLCreateDeviceX",
            ],
        ),
        ("windows.ai.machinelearning.dll", WINML_EXPORTS),
        ("microsoft.ai.machinelearning.dll", WINML_EXPORTS),
        (
            "acp.dll",
            &[
                "AcpHalCreate",
                "AcpHalRelease",
                "AcpHalAllocateShapeContexts",
                "AcpHalReleaseShapeContexts",
                "AcpHalGetMemoryUsage",
                "AcpHalCreateXmaContext",
                "AcpHalDestroyXmaContext",
                "AcpHalSubmitXmaPacket",
                "AcpHalGetXmaPosition",
                "AcpHalCreateOpusContext",
                "AcpHalDestroyOpusContext",
                "AcpHalDecodeOpusPacket",
                "AcpHalCreateSrcContext",
                "AcpHalDestroySrcContext",
                "AcpHalProcessSrc",
                "AcpHalCreateEqContext",
                "AcpHalDestroyEqContext",
                "AcpHalCreateMixerContext",
                "AcpHalDestroyMixerContext",
                "AcpHalSetMixerGain",
                "AcpHalMixBuffers",
                "AcpHalConnectNodes",
                "AcpHalDisconnectNodes",
                "AcpHalSubmitCommands",
                "AcpHalQueryQueueStatus",
                "AcpHalWaitForApuInterrupt",
                "AcpHalGetApuStatus",
            ],
        ),
        (
            "combase_x.dll",
            &[
                "CoInitializeEx",
                "CoUninitialize",
                "CoCreateInstance",
                "CoCreateInstanceFromApp",
                "CoGetClassObject",
                "CoTaskMemAlloc",
                "CoTaskMemRealloc",
                "CoTaskMemFree",
                "CoCreateGuid",
                "CoCreateFreeThreadedMarshaler",
                "CoGetApartmentType",
                "CoGetContextToken",
                "CoIncrementMTAUsage",
                "CoDecrementMTAUsage",
                "RoInitialize",
                "RoUninitialize",
                "RoActivateInstance",
                "RoGetActivationFactory",
                "WindowsCreateString",
                "WindowsCreateStringReference",
                "WindowsDeleteString",
                "WindowsDuplicateString",
                "WindowsGetStringRawBuffer",
                "WindowsGetStringLen",
                "WindowsIsStringEmpty",
                "WindowsCompareStringOrdinal",
                "WindowsConcatString",
                "WindowsSubstring",
                "StringFromGUID2",
                "CLSIDFromString",
                "IIDFromString",
            ],
        ),
        (
            "ws2_32_x.dll",
            &[
                "WSAStartup",
                "WSACleanup",
                "WSAGetLastError",
                "WSASetLastError",
                "socket",
                "closesocket",
                "ioctlsocket",
                "bind",
                "listen",
                "accept",
                "connect",
                "send",
                "recv",
                "sendto",
                "recvfrom",
                "shutdown",
                "setsockopt",
                "getsockopt",
                "getsockname",
                "getpeername",
                "select",
                "WSAPoll",
                "getaddrinfo",
                "freeaddrinfo",
                "getnameinfo",
                "gethostname",
                "inet_pton",
                "inet_ntop",
                "htons",
                "htonl",
                "ntohs",
                "ntohl",
                "WSACreateEvent",
                "WSACloseEvent",
                "WSASetEvent",
                "WSAResetEvent",
                "WSAWaitForMultipleEvents",
                "WSAAddressToStringA",
                "WSAAddressToStringW",
                "WSAStringToAddressA",
                "WSAStringToAddressW",
            ],
        ),
        (
            "toolhelpx.dll",
            &[
                "CreateToolhelp32Snapshot",
                "Module32First",
                "Module32Next",
                "Module32FirstW",
                "Module32NextW",
                "Thread32First",
                "Thread32Next",
                "Process32First",
                "Process32Next",
                "Heap32ListFirst",
                "Heap32ListNext",
                "Heap32First",
                "Heap32Next",
                "Toolhelp32ReadProcessMemory",
            ],
        ),
        (
            "dbghelpx.dll",
            &[
                "SymInitialize",
                "SymInitializeW",
                "SymCleanup",
                "SymGetOptions",
                "SymSetOptions",
                "SymFromAddr",
                "SymFromAddrW",
                "SymFromName",
                "SymGetLineFromAddr64",
                "SymGetModuleInfo64",
                "SymGetModuleBase64",
                "SymLoadModuleEx",
                "SymLoadModuleExW",
                "SymUnloadModule64",
                "SymRefreshModuleList",
                "StackWalk64",
                "MiniDumpWriteDump",
                "UnDecorateSymbolName",
                "ImageNtHeader",
                "ImageRvaToVa",
                "ImageDirectoryEntryToData",
                "SymFunctionTableAccess64",
                "SymSetSearchPath",
                "SymGetSearchPath",
            ],
        ),
        (
            "dxcompiler_xs.dll",
            &[
                "DxcCreateInstance",
                "DxcCreateInstance2",
                "DxcCreateInstanceX",
            ],
        ),
        (
            "dxc_xs.dll",
            &[
                "DxcCreateInstance",
                "DxcCreateInstance2",
                "DxcCreateInstanceX",
            ],
        ),
        (
            "d3d11_x.dll",
            &[
                "D3D11XCreateDeviceX",
                "D3D11XCreateDeviceXAndSwapChain",
                "D3D11XCreateComputeContextX",
                "D3D11XCreateFastSemanticsDevice",
                "D3D11XCreateDmaEngineContext",
                "D3D11XCreateGraphicsContextX",
                "D3D11XCreatePerformanceContextX",
                "D3D11XGetDeviceRemovedReason",
                "D3D11XQueryInterface",
                "D3D11XAddRef",
                "D3D11XRelease",
            ],
        ),
    ];

    let mut map = HashMap::new();
    for (dll, syms) in entries {
        map.insert(*dll, syms.iter().copied().collect());
    }
    map
}

pub fn classify_dll(dll_lower: &str, bundled: &HashSet<String>) -> DllCategory {
    if bundled.contains(dll_lower) {
        return DllCategory::Bundled;
    }

    match dll_lower {
        "kernelx.dll" | "xmem.dll" | "d3d12_xs.dll" | "d3d12_x.dll" | "d3d11_x.dll"
        | "xg_xs.dll" | "xg_x.dll" | "dstorage_xs.dll" | "dstorage_x.dll" | "etwplus.dll"
        | "pixevt.dll" | "pix_x.dll" | "acp.dll" | "combase_x.dll" | "ws2_32_x.dll"
        | "toolhelpx.dll" | "dbghelpx.dll" | "xruntime.dll" | "dxcompiler_xs.dll"
        | "dxc_xs.dll" | "dml_xs.dll" => {
            return DllCategory::XboxConsole;
        }
        "xgameruntime.dll"
        | "xgameruntime.thunks.dll"
        | "xcurl.dll"
        | "libhttpclient.gdk.dll"
        | "gameinput.dll"
        | "gameinputredist.dll"
        | "xstore.dll"
        | "xsapi.dll"
        | "gamingservicesproxy.dll"
        | "microsoft.xbox.services.dll"
        | "microsoft.xbox.services.gdk.c.thunks.dll"
        | "microsoft.xbox.services.141.gdk.c.thunks.dll"
        | "microsoft.xbox.services.142.gdk.c.thunks.dll"
        | "microsoft.xbox.services.c.thunks.dll"
        | "microsoft.xbox.services.api.c.dll"
        | "xgamingruntimethunks.dll"
        | "libhttpclient.dll"
        | "libhttpclient.141.gdk.c.dll"
        | "libhttpclient.142.gdk.c.dll"
        | "libhttpclient.141.win32.c.dll"
        | "xal.dll"
        | "xal.win32.dll"
        | "xal.gdk.dll"
        | "xal.141.win32.dll"
        | "xal.142.win32.dll"
        | "gamingservices.dll"
        | "gamingservicesnet.dll"
        | "gamingtcuihelpers.dll"
        | "xboxliveinproc.dll"
        | "windows.gaming.xboxlive.storage.dll"
        | "eraadapter.dll"
        | "xgameplatform.dll"
        | "microsoft.gaming.xboxgamebar.dll"
        | "playfabcore.dll"
        | "playfabcore.gdk.dll"
        | "playfabcore.win32.dll"
        | "libplayfabcore.dll"
        | "playfabservices.dll"
        | "playfabservices.gdk.dll"
        | "playfabservices.win32.dll"
        | "playfabgamesave.dll"
        | "playfabgamesavegdk.dll"
        | "playfabgamesavewin.dll"
        | "playfabmultiplayerwin.dll"
        | "playfabmultiplayergdk.dll"
        | "playfabmultiplayer.dll"
        | "party.dll"
        | "partywin.dll"
        | "partygdk.dll"
        | "partywin7.dll"
        | "partyxboxlive.dll"
        | "partyxboxlivewin.dll"
        | "partyxboxlivegdk.dll"
        | "gamechat2.dll"
        | "microsoft.xbox.gamechat.dll"
        | "winpixeventruntime.dll"
        | "dstorage.dll"
        | "dstoragecore.dll"
        | "directml.dll"
        | "windows.ai.machinelearning.dll"
        | "microsoft.ai.machinelearning.dll" => {
            return DllCategory::XboxGdk;
        }
        _ => {}
    }

    if dll_lower.starts_with("api-ms-win-gaming-")
        || dll_lower.starts_with("api-ms-win-crt-")
        || dll_lower.starts_with("api-ms-win-core-")
        || dll_lower.starts_with("api-ms-win-security-")
        || dll_lower.starts_with("api-ms-win-shcore-")
        || dll_lower.starts_with("api-ms-win-eventing-")
        || dll_lower.starts_with("ext-ms-win-")
        || matches!(
            dll_lower,
            "kernel32.dll"
                | "kernelbase.dll"
                | "ntdll.dll"
                | "user32.dll"
                | "gdi32.dll"
                | "advapi32.dll"
                | "shell32.dll"
                | "shlwapi.dll"
                | "ole32.dll"
                | "oleaut32.dll"
                | "combase.dll"
                | "comdlg32.dll"
                | "comctl32.dll"
                | "ws2_32.dll"
                | "iphlpapi.dll"
                | "winhttp.dll"
                | "wininet.dll"
                | "winmm.dll"
                | "bcrypt.dll"
                | "crypt32.dll"
                | "secur32.dll"
                | "rpcrt4.dll"
                | "version.dll"
                | "dbghelp.dll"
                | "psapi.dll"
                | "setupapi.dll"
                | "imm32.dll"
                | "dwmapi.dll"
                | "uxtheme.dll"
                | "shcore.dll"
                | "msvcrt.dll"
                | "ucrtbase.dll"
                | "vcruntime140.dll"
                | "vcruntime140_1.dll"
                | "msvcp140.dll"
                | "msvcp140_1.dll"
                | "msvcp140_2.dll"
                | "concrt140.dll"
                | "vcomp140.dll"
                | "wintrust.dll"
                | "netapi32.dll"
                | "userenv.dll"
                | "powrprof.dll"
                | "cfgmgr32.dll"
                | "propsys.dll"
                | "hid.dll"
                | "wldap32.dll"
                | "normaliz.dll"
                | "mpr.dll"
                | "mswsock.dll"
                | "dnsapi.dll"
                | "ncrypt.dll"
                | "credui.dll"
                | "uiautomationcore.dll"
                | "wer.dll"
                | "pdh.dll"
                | "vccorlib140.dll"
                | "vccorlib140_app.dll"
                | "vcruntime140_app.dll"
                | "vcruntime140_1_app.dll"
                | "msvcp140_app.dll"
                | "msvcp140_1_app.dll"
                | "msvcp140_2_app.dll"
                | "concrt140_app.dll"
                | "vcomp140_app.dll"
                | "bcryptprimitives.dll"
                | "wintypes.dll"
                | "twinapi.appcore.dll"
                | "coremessaging.dll"
                | "windows.ui.dll"
                | "windows.storage.dll"
                | "windows.media.speech.dll"
                | "mscoree.dll"
        )
    {
        return DllCategory::WineWin32;
    }

    if matches!(
        dll_lower,
        "d3d12.dll"
            | "d3d12core.dll"
            | "d3d11.dll"
            | "d3d10.dll"
            | "d3d9.dll"
            | "dxgi.dll"
            | "d3dcompiler_47.dll"
            | "d3dcompiler_43.dll"
            | "dxcompiler.dll"
            | "dxil.dll"
            | "d2d1.dll"
            | "dwrite.dll"
            | "vulkan-1.dll"
            | "opengl32.dll"
            | "xaudio2_9.dll"
            | "xaudio2_8.dll"
            | "xaudio2_7.dll"
            | "x3daudio1_7.dll"
            | "xapofx1_5.dll"
            | "xinput1_4.dll"
            | "xinput1_3.dll"
            | "xinput9_1_0.dll"
            | "dinput8.dll"
            | "dsound.dll"
            | "mf.dll"
            | "mfplat.dll"
            | "mfreadwrite.dll"
            | "mfuuid.dll"
            | "avrt.dll"
            | "mmdevapi.dll"
            | "windows.gaming.input.dll"
            | "dstorage.dll"
            | "dstoragecore.dll"
            | "openal32.dll"
            | "xaudio2_9redist.dll"
            | "xinputuap.dll"
            | "audioses.dll"
            | "d3d11on12.dll"
            | "d3d12sdklayers.dll"
            | "amd_ags_x64.dll"
    ) {
        return DllCategory::ProtonGraphicsAudioInput;
    }

    DllCategory::ExternalUnknown
}

const MAX_AUDIT_PE_BYTES: u64 = 512 * 1024 * 1024;

fn collect_pe_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_symlink() && ft.is_dir() {
            collect_pe_files(&path, out);
        } else if !ft.is_symlink()
            && ft.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("dll"))
        {
            out.push(path);
        }
    }
}

pub fn audit_game_dir(root: &Path) -> Result<GameAuditReport, String> {
    if !root.is_dir() {
        return Err(format!("game directory does not exist: {}", root.display()));
    }

    let manifest = crate::manifest::find_game_config(root)
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|xml| parse_microsoft_game_config(&xml));

    let mut pe_paths = Vec::new();
    collect_pe_files(root, &mut pe_paths);
    pe_paths.sort();

    let mut bundled_dlls: HashSet<String> = HashSet::new();
    for p in &pe_paths {
        if let (Some(name), Some(ext)) = (
            p.file_name().and_then(|n| n.to_str()),
            p.extension().and_then(|e| e.to_str()),
        ) {
            if ext.eq_ignore_ascii_case("dll") {
                bundled_dlls.insert(name.to_ascii_lowercase());
            }
        }
    }

    let mut binaries = Vec::new();
    let mut parse_warnings = Vec::new();
    let mut dll_syms: BTreeMap<String, (String, BTreeSet<String>, BTreeSet<String>)> =
        BTreeMap::new();

    for path in &pe_paths {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .display()
            .to_string();
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(e) => {
                parse_warnings.push(format!("{rel}: stat error: {e}"));
                continue;
            }
        };
        if meta.len() > MAX_AUDIT_PE_BYTES {
            parse_warnings.push(format!(
                "{rel}: skipped ({} bytes exceeds audit limit)",
                meta.len()
            ));
            continue;
        }
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                parse_warnings.push(format!("{rel}: read error: {e}"));
                continue;
            }
        };
        let report = match parse_pe(&bytes) {
            Ok(r) => r,
            Err(e) => {
                parse_warnings.push(format!("{rel}: PE parse skipped: {e}"));
                continue;
            }
        };
        binaries.push(AuditedBinary {
            rel_path: rel.clone(),
            subsystem: report.subsystem,
            subsystem_name: report.subsystem_name,
            is_pe32_plus: report.is_pe32_plus,
            import_dll_count: report.imports.len(),
            export_count: report.exports.len(),
        });

        for dll in &report.imports {
            let key = dll.name.to_ascii_lowercase();
            let entry = dll_syms
                .entry(key)
                .or_insert_with(|| (dll.name.clone(), BTreeSet::new(), BTreeSet::new()));
            entry.2.insert(rel.clone());
            for sym in &dll.symbols {
                let label = match sym {
                    ImportSymbol::Named { name, .. } => name.clone(),
                    ImportSymbol::Ordinal(ord) => format!("#{ord}"),
                };
                entry.1.insert(label);
            }
        }
    }

    let registry = krait_implemented_exports();
    let mut dlls = Vec::new();
    for (key, (orig_name, syms, importers)) in dll_syms {
        let category = classify_dll(&key, &bundled_dlls);
        let mut implemented = Vec::new();
        let mut missing = Vec::new();
        if matches!(category, DllCategory::XboxGdk | DllCategory::XboxConsole)
            || (category == DllCategory::Bundled && registry.contains_key(key.as_str()))
        {
            let known = registry.get(key.as_str());
            for sym in &syms {
                if known.is_some_and(|set| set.contains(sym.as_str())) {
                    implemented.push(sym.clone());
                } else {
                    missing.push(sym.clone());
                }
            }
        }
        dlls.push(AuditedDll {
            name: orig_name,
            category,
            total_symbols: syms.len(),
            implemented_symbols: implemented,
            missing_symbols: missing,
            imported_by: importers.into_iter().collect(),
        });
    }

    dlls.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| a.name.cmp(&b.name))
    });

    Ok(GameAuditReport {
        root: root.display().to_string(),
        manifest,
        binaries,
        parse_warnings,
        dlls,
    })
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn format_audit_text(report: &GameAuditReport) -> String {
    let mut out = String::new();
    out.push_str(&format!("Audit Root: {}\n", report.root));
    if let Some(m) = &report.manifest {
        out.push_str(&format!(
            "Title:      {} (TitleId={})\n",
            m.display_name.as_deref().unwrap_or("<unknown>"),
            m.title_id.as_deref().unwrap_or("<none>")
        ));
        for exe in &m.executables {
            out.push_str(&format!(
                "  Exec:     {} (TargetDeviceFamily={}, Id={})\n",
                exe.name, exe.target_device_family, exe.id
            ));
        }
    }
    out.push_str(&format!(
        "Binaries:   {} parsed ({} warning(s))\n",
        report.binaries.len(),
        report.parse_warnings.len()
    ));
    for b in &report.binaries {
        out.push_str(&format!(
            "  {} [{} {}] imports={} exports={}\n",
            b.rel_path,
            if b.is_pe32_plus { "PE32+" } else { "PE32" },
            b.subsystem_name,
            b.import_dll_count,
            b.export_count
        ));
    }

    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for d in &report.dlls {
        *counts.entry(d.category.as_str()).or_insert(0) += 1;
    }
    out.push_str(&format!("Imported DLLs ({}):", report.dlls.len()));
    for (cat, n) in counts {
        out.push_str(&format!(" {cat}={n}"));
    }
    out.push('\n');

    for d in &report.dlls {
        if matches!(d.category, DllCategory::XboxGdk | DllCategory::XboxConsole)
            || (d.category == DllCategory::Bundled
                && (!d.implemented_symbols.is_empty() || !d.missing_symbols.is_empty()))
        {
            out.push_str(&format!(
                "  [{}] {} ({} ok, {} missing)\n",
                d.category.as_str(),
                d.name,
                d.implemented_symbols.len(),
                d.missing_symbols.len()
            ));
            for m in &d.missing_symbols {
                out.push_str(&format!("    MISSING {m}\n"));
            }
        } else if d.category == DllCategory::ExternalUnknown {
            out.push_str(&format!(
                "  [{}] {} ({} symbols)\n",
                d.category.as_str(),
                d.name,
                d.total_symbols
            ));
        }
    }

    for w in &report.parse_warnings {
        out.push_str(&format!("WARN: {w}\n"));
    }
    out
}

pub fn format_audit_json(report: &GameAuditReport) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"root\": \"{}\",\n", json_escape(&report.root)));
    out.push_str(&format!("  \"binary_count\": {},\n", report.binaries.len()));
    out.push_str("  \"binaries\": [");
    for (i, b) in report.binaries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "\n    {{\"path\": \"{}\", \"subsystem\": {}, \"subsystem_name\": \"{}\", \"pe32_plus\": {}, \"import_dll_count\": {}, \"export_count\": {}}}",
            json_escape(&b.rel_path),
            b.subsystem,
            json_escape(&b.subsystem_name),
            b.is_pe32_plus,
            b.import_dll_count,
            b.export_count
        ));
    }
    if !report.binaries.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("],\n  \"dlls\": [");
    for (i, d) in report.dlls.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let impl_json: Vec<String> = d
            .implemented_symbols
            .iter()
            .map(|s| format!("\"{}\"", json_escape(s)))
            .collect();
        let miss_json: Vec<String> = d
            .missing_symbols
            .iter()
            .map(|s| format!("\"{}\"", json_escape(s)))
            .collect();
        out.push_str(&format!(
            "\n    {{\"name\": \"{}\", \"category\": \"{}\", \"total_symbols\": {}, \"implemented\": [{}], \"missing\": [{}]}}",
            json_escape(&d.name),
            d.category.as_str(),
            d.total_symbols,
            impl_json.join(", "),
            miss_json.join(", ")
        ));
    }
    if !report.dlls.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("],\n  \"warnings\": [");
    let warn_json: Vec<String> = report
        .parse_warnings
        .iter()
        .map(|w| format!("\"{}\"", json_escape(w)))
        .collect();
    out.push_str(&warn_json.join(", "));
    out.push_str("]\n}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn put_u16(buf: &mut [u8], off: usize, v: u16) {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u64(buf: &mut [u8], off: usize, v: u64) {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }

    fn build_pe_with_imports(imports: &[(&str, &[&str])], subsystem: u16) -> Vec<u8> {
        let mut pe = vec![0u8; 0x2000];
        pe[0] = b'M';
        pe[1] = b'Z';
        put_u32(&mut pe, 0x3C, 0x40);
        pe[0x40..0x44].copy_from_slice(b"PE\0\0");

        let coff = 0x44;
        put_u16(&mut pe, coff, 0x8664); // AMD64
        put_u16(&mut pe, coff + 2, 1);
        put_u16(&mut pe, coff + 16, 240);

        let opt = coff + 20;
        put_u16(&mut pe, opt, 0x020B);
        put_u32(&mut pe, opt + 56, 0x2000);
        put_u32(&mut pe, opt + 60, 0x200);
        put_u16(&mut pe, opt + 68, subsystem);
        put_u32(&mut pe, opt + 108, 16);
        let imp_rva = 0x1000usize;
        let desc_bytes = (imports.len() + 1) * 20;
        put_u32(&mut pe, opt + 112 + 8, imp_rva as u32);
        put_u32(&mut pe, opt + 112 + 12, desc_bytes as u32);

        let sec = opt + 240;
        pe[sec..sec + 5].copy_from_slice(b".data");
        put_u32(&mut pe, sec + 8, 0x1000);
        put_u32(&mut pe, sec + 12, 0x1000);
        put_u32(&mut pe, sec + 16, 0x1000);
        put_u32(&mut pe, sec + 20, 0x1000);

        let mut cursor = imp_rva + desc_bytes;
        for (idx, (dll, syms)) in imports.iter().enumerate() {
            let desc = imp_rva + idx * 20;
            let name_rva = cursor;
            pe[cursor..cursor + dll.len()].copy_from_slice(dll.as_bytes());
            cursor += dll.len() + 1;
            cursor = (cursor + 7) & !7;

            let thunk_rva = cursor;
            cursor += (syms.len() + 1) * 8;
            for (sidx, sym) in syms.iter().enumerate() {
                let ibn_rva = cursor;
                put_u16(&mut pe, cursor, 0);
                pe[cursor + 2..cursor + 2 + sym.len()].copy_from_slice(sym.as_bytes());
                cursor += 2 + sym.len() + 1;
                cursor = (cursor + 7) & !7;
                put_u64(&mut pe, thunk_rva + sidx * 8, ibn_rva as u64);
            }
            put_u32(&mut pe, desc, thunk_rva as u32);
            put_u32(&mut pe, desc + 12, name_rva as u32);
            put_u32(&mut pe, desc + 16, thunk_rva as u32);
        }
        pe
    }

    #[test]
    fn audits_game_directory_categories_and_gaps() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("krait_audit_test_{stamp}"));
        fs::create_dir_all(root.join("Content")).unwrap();
        fs::write(
            root.join("MicrosoftGame.config"),
            r#"<Game configVersion="1"><Identity Name="AuditTitle"/><TitleId>DEADBEEF</TitleId><ExecutableList><Executable Name="Game.exe" TargetDeviceFamily="PC" Id="Game"/></ExecutableList></Game>"#,
        )
        .unwrap();

        let exe = build_pe_with_imports(
            &[
                ("kernel32.dll", &["CreateFileW"]),
                ("d3d12.dll", &["D3D12CreateDevice"]),
                (
                    "xgameruntime.dll",
                    &["XGameRuntimeInitialize", "XFutureMissingApi"],
                ),
                ("kernelx.dll", &["XMemVirtualAlloc", "XUnknownConsoleApi"]),
                ("helper.dll", &["HelperInit"]),
                ("custom_vendor.dll", &["VendorCall"]),
            ],
            2,
        );
        let helper = build_pe_with_imports(&[("kernel32.dll", &["Sleep"])], 2);
        fs::write(root.join("Game.exe"), exe).unwrap();
        fs::write(root.join("Content/helper.dll"), helper).unwrap();

        let report = audit_game_dir(&root).unwrap();
        assert_eq!(report.binaries.len(), 2);
        assert!(report.parse_warnings.is_empty());

        let find = |name: &str| {
            report
                .dlls
                .iter()
                .find(|d| d.name.eq_ignore_ascii_case(name))
                .unwrap()
        };
        assert_eq!(find("helper.dll").category, DllCategory::Bundled);
        assert_eq!(find("kernel32.dll").category, DllCategory::WineWin32);
        assert_eq!(
            find("d3d12.dll").category,
            DllCategory::ProtonGraphicsAudioInput
        );
        let gdk = find("xgameruntime.dll");
        assert_eq!(gdk.category, DllCategory::XboxGdk);
        assert_eq!(gdk.implemented_symbols, vec!["XGameRuntimeInitialize"]);
        assert_eq!(gdk.missing_symbols, vec!["XFutureMissingApi"]);

        let kx = find("kernelx.dll");
        assert_eq!(kx.category, DllCategory::XboxConsole);
        assert_eq!(kx.implemented_symbols, vec!["XMemVirtualAlloc"]);
        assert_eq!(kx.missing_symbols, vec!["XUnknownConsoleApi"]);

        assert_eq!(
            find("custom_vendor.dll").category,
            DllCategory::ExternalUnknown
        );

        let txt = format_audit_text(&report);
        assert!(txt.contains("MISSING XFutureMissingApi"));
        let json = format_audit_json(&report);
        assert!(json.contains("\"category\": \"xbox_gdk\""));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn classifies_extended_xbox_gdk_playfab_and_console_dlls() {
        let empty = HashSet::new();
        for dll in [
            "xal.dll",
            "xal.gdk.dll",
            "playfabcore.dll",
            "playfabservices.dll",
            "playfabgamesave.dll",
            "playfabmultiplayergdk.dll",
            "partywin.dll",
            "partyxboxlivewin.dll",
            "gamechat2.dll",
            "xgamingruntimethunks.dll",
            "winpixeventruntime.dll",
            "directml.dll",
        ] {
            assert_eq!(classify_dll(dll, &empty), DllCategory::XboxGdk, "{dll}");
        }
        for dll in [
            "d3d12_x.dll",
            "d3d11_x.dll",
            "xg_x.dll",
            "dstorage_x.dll",
            "toolhelpx.dll",
            "dbghelpx.dll",
            "xruntime.dll",
            "pix_x.dll",
            "dxcompiler_xs.dll",
            "dml_xs.dll",
        ] {
            assert_eq!(classify_dll(dll, &empty), DllCategory::XboxConsole, "{dll}");
        }
        assert_eq!(
            classify_dll("xaudio2_9redist.dll", &empty),
            DllCategory::ProtonGraphicsAudioInput
        );
        assert_eq!(
            classify_dll("xinputuap.dll", &empty),
            DllCategory::ProtonGraphicsAudioInput
        );
        assert_eq!(
            classify_dll("api-ms-win-gaming-tcui-l1-1-0.dll", &empty),
            DllCategory::WineWin32
        );
        assert_eq!(classify_dll("mscoree.dll", &empty), DllCategory::WineWin32);
        let map = krait_implemented_exports();
        assert!(map["gameinput.dll"].contains("GameInputDeviceCreateMapper"));
        assert!(map["gameinputredist.dll"].contains("GameInputDeviceCreateMapper"));
        assert!(map["xal.dll"].len() >= 35);
        assert!(map["playfabcore.dll"].len() >= 35);
        assert!(map["playfabservices.dll"].len() >= 25);
        assert!(map["playfabgamesave.dll"].len() >= 18);
        assert!(map["playfabmultiplayergdk.dll"].len() >= 40);
        assert!(map["partywin.dll"].len() >= 30);
        assert!(map["partyxboxlivewin.dll"].len() >= 12);
        assert!(map["gamechat2.dll"].len() >= 20);
        assert!(map["libhttpclient.dll"].len() >= 112);
        assert_eq!(map["kernelx.dll"].len(), 41);
        assert_eq!(map["xmem.dll"].len(), 12);
        assert_eq!(map["xg_xs.dll"].len(), 16);
        assert_eq!(map["xg_x.dll"].len(), 16);
        assert_eq!(map["d3d12_x.dll"].len(), 38);
        assert_eq!(map["etwplus.dll"].len(), 14);
        assert_eq!(map["pixevt.dll"].len(), 20);
        assert_eq!(map["winpixeventruntime.dll"].len(), 20);
        assert_eq!(map["dstorage.dll"].len(), 20);
        assert_eq!(map["dstoragecore.dll"].len(), 20);
        assert_eq!(map["xaudio2_x.dll"].len(), 37);
        assert_eq!(map["xaudio2_9redist.dll"].len(), 37);
        assert_eq!(classify_dll("dstorage.dll", &empty), DllCategory::XboxGdk);
        assert_eq!(
            classify_dll("dstoragecore.dll", &empty),
            DllCategory::XboxGdk
        );
        // Ensure zero XboxConsole or XboxGdk DLLs lack implemented export entries.
        for dll in [
            "kernelx.dll",
            "xmem.dll",
            "d3d12_xs.dll",
            "d3d12_x.dll",
            "d3d11_x.dll",
            "xg_xs.dll",
            "xg_x.dll",
            "dstorage_xs.dll",
            "dstorage_x.dll",
            "etwplus.dll",
            "pixevt.dll",
            "pix_x.dll",
            "acp.dll",
            "combase_x.dll",
            "ws2_32_x.dll",
            "toolhelpx.dll",
            "dbghelpx.dll",
            "xruntime.dll",
            "dxcompiler_xs.dll",
            "dxc_xs.dll",
            "dml_xs.dll",
            "xgameruntime.dll",
            "xgameruntime.thunks.dll",
            "xcurl.dll",
            "libhttpclient.gdk.dll",
            "gameinput.dll",
            "gameinputredist.dll",
            "xstore.dll",
            "xsapi.dll",
            "gamingservicesproxy.dll",
            "gamingservices.dll",
            "gamingservicesnet.dll",
            "gamingtcuihelpers.dll",
            "xboxliveinproc.dll",
            "windows.gaming.xboxlive.storage.dll",
            "eraadapter.dll",
            "xgameplatform.dll",
            "microsoft.gaming.xboxgamebar.dll",
            "winpixeventruntime.dll",
            "dstorage.dll",
            "dstoragecore.dll",
            "directml.dll",
            "windows.ai.machinelearning.dll",
            "microsoft.ai.machinelearning.dll",
        ] {
            assert!(
                map.contains_key(dll),
                "missing krait_implemented_exports entry for {dll}"
            );
        }
    }
}
