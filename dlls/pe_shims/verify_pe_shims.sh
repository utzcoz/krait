#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

INSPECT_BIN="$1"
PE_DIR="$2"

for spec in \
    "xgameruntime.dll:XGameRuntimeInitialize:XGameRuntimeInitializeWithOptions:XTaskQueueCreateComposite:XTaskQueueRegisterWaiter:XAsyncRun:XAsyncGetResult:XUserAddAsync:XUserFindUserByDevice:XUserGetMsaTokenSilentlyAsync:XUserGetGamerPictureAsync:XGameSaveInitializeProvider:XGameSaveDeleteContainer:XGameSaveGetContainerInfo:XGameSaveEnumerateContainerInfoByName:XGameSaveEnumerateBlobInfoByName:XGameSaveFilesGetFolderWithUiAsync:XGameInviteRegisterForEvent:XGameInviteRegisterForPendingEvent:XGameProtocolRegisterForActivation:XStoreQueryGameLicenseAsync:XStoreQueryProductsAsync:XStoreShowGiftingUIAsync:XPackageMountWithUiAsync:XPersistentLocalStorageGetPath:XGameUiShowMessageDialogAsync:XAppCaptureTakeScreenshot:XAppBroadcastGetStatus:XGameStreamingInitialize:XSpeechSynthesizerCreate:XSpeechToTextBeginHypothesisString:XThreadSetTimeSensitive:XSystemGetRuntimeInfo:XSystemAllowFullDownloadBandwidth:XGameGetClientId:XDisplayGetHdrMode:XDisplayTryEnableHdrMode:XClosedCaptionGetProperties:XHighContrastGetMode:XGameRuntimeIsFeatureAvailable:InitializeApiImplEx2:QueryApiImpl:UninitializeApiImpl:XErrorReport" \
    "etwplus.dll:EtwEventRegister:EtwEventUnregister:EtwEventWrite:EtwEventWriteTransfer:EtwEventWriteString:EtwEventWriteEx:EtwEventEnabled:EtwEventProviderEnabled:EtwEventActivityIdControl:EtwEventSetInformation:EtwRegisterTraceGuidsW:EtwRegisterTraceGuidsA:EtwUnregisterTraceGuids:EtwTraceMessage" \
    "pixevt.dll:PIXBeginEvent:PIXEndEvent:PIXSetMarker:PIXBeginEventOnCommandList:PIXEndEventOnCommandList:PIXSetMarkerOnCommandList:PIXBeginEventOnCommandQueue:PIXEndEventOnCommandQueue:PIXSetMarkerOnCommandQueue:PIXReportCounter:PIXNotifyWakeFromFenceSignal:PIXGetThreadInfo:PIXEventsReplaceBlock:PIXGetCaptureState:PIXBeginCapture:PIXEndCapture:PIXLoadLatestWinPixGpuCapturerLibrary:PIXLoadLatestWinPixTimingCapturerLibrary:PIXSetTargetWindow:PIXGpuCaptureNextFrames" \
    "WinPixEventRuntime.dll:PIXBeginEvent:PIXEndEvent:PIXSetMarker:PIXBeginEventOnCommandList:PIXEndEventOnCommandList:PIXSetMarkerOnCommandList:PIXBeginEventOnCommandQueue:PIXEndEventOnCommandQueue:PIXSetMarkerOnCommandQueue:PIXReportCounter:PIXNotifyWakeFromFenceSignal:PIXGetThreadInfo:PIXEventsReplaceBlock:PIXGetCaptureState:PIXBeginCapture:PIXEndCapture:PIXLoadLatestWinPixGpuCapturerLibrary:PIXLoadLatestWinPixTimingCapturerLibrary:PIXSetTargetWindow:PIXGpuCaptureNextFrames" \
    "GameInput.dll:GameInputCreate:GameInputInitialize:GameInputCloseWaitHandle:GameInputDeviceCreateMapper:DllGetClassObject:DllCanUnloadNow" \
    "GameInputRedist.dll:GameInputCreate:GameInputInitialize:GameInputCloseWaitHandle:GameInputDeviceCreateMapper:DllGetClassObject:DllCanUnloadNow" \
    "GamingServicesProxy.dll:GetGamingServicesProxy:GSProxyInitialize:GSProxyCheckLicense:GSProxyQueryEntitlement" \
    "GamingServices.dll:GamingServicesInitialize:GamingServicesGetVersion:GamingServicesIsRunning" \
    "GamingServicesNet.dll:GamingServicesNetInitialize:GamingServicesNetCreateSocket:GamingServicesNetCloseSocket" \
    "GamingTcuiHelpers.dll:ShowGameInviteUI:ShowProfileCardUI:CheckGamingPrivilegeWithUI:CheckGamingPrivilegeSilently:ShowVirtualKeyboardUI" \
    "XStore.dll:XStoreCreateContext:XStoreCloseContext:XStoreQueryGameLicenseAsync:XStoreIsLicenseValid" \
    "XGamePlatform.dll:XGamePlatformInitialize:XGamePlatformGetDeviceType:XGamePlatformIsGamingServicesAvailable" \
    "Windows.Gaming.XboxLive.Storage.dll:DllGetActivationFactory:XblStorageCreateProvider:XblStorageWriteBlob:XblStorageReadBlob" \
    "XboxLiveInProc.dll:XblInProcInitialize:XblInProcGetDefaultUser:XblInProcGetGamertag:XblInProcUnlockAchievement" \
    "EraAdapter.dll:EraAdapterInitialize:EraAdapterGetDeviceType:EraAdapterQueryLicense:EraAdapterGetMemoryBudget" \
    "Microsoft.Gaming.XboxGameBar.dll:DllGetActivationFactory:XboxGameBarIsEnabled:XboxGameBarCreateWidget" \
    "DirectML.dll:DMLCreateDevice:DMLCreateDevice1:DMLCreateDeviceAndDirectMLOperator:DMLCreateDeviceX" \
    "dml_xs.dll:DMLCreateDevice:DMLCreateDevice1:DMLCreateDeviceAndDirectMLOperator:DMLCreateDeviceX" \
    "Windows.AI.MachineLearning.dll:MLCreateOperatorRegistry:WinMLCreateRuntime:LearningModelSessionEvaluate:TensorFloatCreate" \
    "Microsoft.AI.MachineLearning.dll:MLCreateOperatorRegistry:WinMLCreateRuntime:LearningModelSessionEvaluate:TensorFloatCreate" \
    "acp.dll:AcpHalCreate:AcpHalCreateXmaContext:AcpHalProcessSrc:AcpHalMixBuffers" \
    "combase_x.dll:CoInitializeEx:CoTaskMemAlloc:RoInitialize:WindowsCreateString:StringFromGUID2" \
    "ws2_32_x.dll:WSAStartup:socket:bind:listen:accept:connect:send:recv:WSACreateEvent:WSAAddressToStringA" \
    "toolhelpx.dll:CreateToolhelp32Snapshot:Module32First:Thread32First:Process32First:Toolhelp32ReadProcessMemory" \
    "dbghelpx.dll:SymInitialize:SymFromAddr:SymLoadModuleEx:MiniDumpWriteDump:ImageNtHeader" \
    "dxcompiler_xs.dll:DxcCreateInstance:DxcCreateInstance2:DxcCreateInstanceX" \
    "dxc_xs.dll:DxcCreateInstance:DxcCreateInstance2:DxcCreateInstanceX" \
    "d3d11_x.dll:D3D11XCreateDeviceX:D3D11XCreateDeviceXAndSwapChain:D3D11XCreateDmaEngineContext" \
    "XCurl.dll:curl_global_init:curl_easy_init:curl_easy_perform:curl_easy_pause:curl_multi_init:curl_multi_timeout:curl_ws_recv:curl_version" \
    "libHttpClient.GDK.dll:HCInitialize:HCCleanup:HCHttpCallCreate:HCHttpCallPerformAsync:HCWebSocketCreate" \
    "Microsoft.Xbox.Services.GDK.C.Thunks.dll:XblInitialize:XblCleanupAsync:XblContextCreateHandle:XblGetErrorCondition:XblAchievementsManagerAddLocalUser:XblAchievementsManagerDoWork:XblAchievementsManagerUpdateAchievement:XblNotificationSubscribeToNotificationsAsync" \
    "Xal.dll:XalInitialize:XalCleanupAsync:XalGetVersion:XalUserGetGamertag" \
    "PlayFabCore.dll:PFInitialize:PFUninitializeAsync:PFServiceConfigCreateHandle:PFEntityCloseHandle:PFAuthenticationLoginWithXboxAsync:PFEntityIsTitlePlayer:PFServiceConfigGetCustomData" \
    "PlayFabServices.dll:PFServicesInitialize:PFProfilesGetProfileAsync:PFLeaderboardsGetLeaderboardAsync:PFAccountManagementClientGetAccountInfoAsync:PFGroupsCreateGroupAsync:PFInventoryPurchaseInventoryItemsAsync:PFMultiplayerServerListQosServersForTitleAsync:PFSegmentsClientGetPlayerSegmentsAsync:PFLocalizationGetLanguageListAsync:PFExperimentsClientGetTreatmentAssignmentAsync" \
    "PlayFabGameSave.dll:PFGameSaveFilesInitialize:PFGameSaveFilesGetFolder:PFGameSaveFilesGetRemainingQuota" \
    "PlayFabMultiplayerGDK.dll:PFMultiplayerInitialize:PFMultiplayerCreateAndJoinLobby:PFMultiplayerGetErrorMessage" \
    "PartyWin.dll:PartyInitialize:PartyCleanup:PartyCreateLocalUser:PartyCreateNewNetwork" \
    "PartyXboxLiveWin.dll:PartyXblInitialize:PartyXblCleanup:PartyXblLoginToPlayFab" \
    "GameChat2.dll:ChatManagerInitialize:ChatManagerAddLocalUser:ChatUserGetXboxUserId:PreEncodeAudioStreamGetNextBuffer:PostDecodeAudioSinkStreamSubmitMixedBuffer:GameChatFailFastWithInform:GameChat2Initialize:GameChat2Cleanup:GameChat2AddLocalUser:GameChat2AddRemoteUser" \
    "dstorage.dll:DStorageGetFactory:DStorageSetConfiguration:DStorageSetConfiguration1:DStorageCreateCompressionCodec" \
    "dstoragecore.dll:DStorageGetFactory:DStorageSetConfiguration:DStorageSetConfiguration1:DStorageCreateCompressionCodec" \
    "dstorage_xs.dll:DStorageGetFactory:DStorageSetConfiguration:DStorageSetConfiguration1:DStorageCreateCompressionCodec" \
    "dstorage_x.dll:DStorageGetFactory:DStorageSetConfiguration:DStorageSetConfiguration1:DStorageCreateCompressionCodec" \
    "kernelx.dll:XSystemGetDeviceType:XMemVirtualAlloc:XMemAlloc:KraitWaitOnAddress:KraitCreateFiber:KraitOrdinal42" \
    "xmem.dll:XMemVirtualAlloc:XMemVirtualFree:XMemAlloc:XMemFree:KraitVirtualAlloc:KraitVirtualFree" \
    "d3d12_xs.dll:D3D12XboxCreateDevice:D3D12XCreatePlacedResource:D3D12XPresentX:D3D12XGetRuntimeStats" \
    "d3d12_x.dll:D3D12XboxCreateDevice:D3D12XCreatePlacedResource:D3D12XPresentX:D3D12XGetRuntimeStats" \
    "xg_xs.dll:XGGetFormatInfo:XGCreateTexture2DComputer:XGCopyTexture2DLinearToTiled:XGComputeHtileSize" \
    "xg_x.dll:XGGetFormatInfo:XGCreateTexture2DComputer:XGCopyTexture2DLinearToTiled:XGComputeHtileSize" \
    "xaudio2_x.dll:XAudio2Create:X3DAudioInitialize:KraitSpatialAudioClientCreate:KraitSpatialAudioStreamRenderStereo" \
    "pix_x.dll:PIXBeginEvent:PIXEndEvent:PIXSetMarker:PIXBeginCapture:PIXEndCapture" \
    "xruntime.dll:XGameRuntimeInitialize:XUserAddAsync:XGameSaveInitializeProvider:XStoreQueryGameLicenseAsync:XGameInviteRegisterForPendingEvent" \
    "xgameruntime.thunks.dll:XGameRuntimeInitialize:XUserAddAsync:XGameSaveInitializeProvider:XStoreQueryGameLicenseAsync:XGameInviteRegisterForPendingEvent" \
    "XGamingRuntimeThunks.dll:XGameRuntimeInitialize:XUserAddAsync:XGameSaveInitializeProvider:XStoreQueryGameLicenseAsync:XGameInviteRegisterForPendingEvent" \
    "libHttpClient.dll:HCInitialize:HCCleanup:HCHttpCallCreate:HCHttpCallPerformAsync:HCWebSocketCreate" \
    "Xal.GDK.dll:XalInitialize:XalCleanupAsync:XalGetVersion:XalUserGetGamertag" \
    "Xal.Win32.dll:XalInitialize:XalCleanupAsync:XalGetVersion:XalUserGetGamertag" \
    "PlayFabCore.GDK.dll:PFInitialize:PFUninitializeAsync:PFServiceConfigCreateHandle:PFEntityCloseHandle" \
    "PlayFabServices.GDK.dll:PFServicesInitialize:PFProfilesGetProfileAsync:PFLeaderboardsGetLeaderboardAsync" \
    "PlayFabGameSaveGDK.dll:PFGameSaveFilesInitialize:PFGameSaveFilesGetFolder:PFGameSaveFilesGetRemainingQuota" \
    "Party.dll:PartyInitialize:PartyCleanup:PartyCreateLocalUser:PartyCreateNewNetwork" \
    "PartyGDK.dll:PartyInitialize:PartyCleanup:PartyCreateLocalUser:PartyCreateNewNetwork" \
    "PartyXboxLiveGDK.dll:PartyXblInitialize:PartyXblCleanup:PartyXblLoginToPlayFab" \
    "Microsoft.WindowsAppRuntime.Bootstrap.dll:MddBootstrapInitialize:MddBootstrapInitialize2:MddBootstrapShutdown" \
    "gamingtcui.dll:ProcessPendingGameUI:ShowGameInviteUI:ShowProfileCardUI:CheckGamingPrivilegeWithUI:ShowVirtualKeyboardUI" \
    "api-ms-win-gaming-tcui-l1-1-0.dll:ProcessPendingGameUI:ShowGameInviteUI:ShowProfileCardUI:CheckGamingPrivilegeWithUI" \
    "api-ms-win-gaming-tcui-l1-1-1.dll:ProcessPendingGameUI:ShowGameInviteUI:ShowProfileCardUI:CheckGamingPrivilegeWithUI" \
    "api-ms-win-gaming-tcui-l1-1-2.dll:ProcessPendingGameUI:ShowGameInviteUI:ShowProfileCardUI:CheckGamingPrivilegeWithUI" \
    "api-ms-win-gaming-tcui-l1-1-3.dll:ProcessPendingGameUI:ShowGameInviteUI:ShowProfileCardUI:CheckGamingPrivilegeWithUI" \
    "api-ms-win-gaming-tcui-l1-1-4.dll:ProcessPendingGameUI:ShowGameInviteUI:ShowProfileCardUI:CheckGamingPrivilegeWithUI" \
    "api-ms-win-gaming-deviceinformation-l1-1-0.dll:GetGamingDeviceModelInformation" \
    "api-ms-win-gaming-expandedresources-l1-1-0.dll:HasExpandedResources:GetExpandedResourceExclusiveCpuCount:ReleaseExclusiveCpuSets" \
    "gamemode.dll:GameModeIsActive:GameModeSetActive" \
    "XAudio2_9Redist.dll:XAudio2Create:XAudio2CreateWithVersionInfo:CreateAudioVolumeMeter:CreateAudioReverb:X3DAudioInitialize:X3DAudioCalculate" \
    "Windows.Services.Store.dll:DllGetActivationFactory:DllGetClassObject:DllCanUnloadNow" \
    "Windows.ApplicationModel.Store.dll:DllGetActivationFactory:DllGetClassObject:DllCanUnloadNow" \
    "Windows.Gaming.UI.dll:DllGetActivationFactory:DllGetClassObject:DllCanUnloadNow" \
    "Windows.Gaming.Preview.GamesEnumeration.dll:DllGetActivationFactory:DllGetClassObject:DllCanUnloadNow" \
    "Microsoft.Xbox.Services.dll:XblInitialize:XblCleanupAsync:XblContextCreateHandle:XblGetErrorCondition" \
    "Microsoft.Xbox.Services.141.GDK.C.Thunks.dll:XblInitialize:XblCleanupAsync:XblContextCreateHandle:XblGetErrorCondition" \
    "Microsoft.Xbox.Services.142.GDK.C.Thunks.dll:XblInitialize:XblCleanupAsync:XblContextCreateHandle:XblGetErrorCondition" \
    "Microsoft.Xbox.Services.143.GDK.C.Thunks.dll:XblInitialize:XblCleanupAsync:XblContextCreateHandle:XblGetErrorCondition" \
    "Microsoft.Xbox.Services.C.Thunks.dll:XblInitialize:XblCleanupAsync:XblContextCreateHandle:XblGetErrorCondition" \
    "Microsoft.Xbox.Services.API.C.dll:XblInitialize:XblCleanupAsync:XblContextCreateHandle:XblGetErrorCondition" \
    "xsapi.dll:XblInitialize:XblCleanupAsync:XblContextCreateHandle:XblGetErrorCondition" \
    "libHttpClient.141.GDK.C.dll:HCInitialize:HCCleanup:HCHttpCallCreate:HCHttpCallPerformAsync:HCWebSocketCreate" \
    "libHttpClient.142.GDK.C.dll:HCInitialize:HCCleanup:HCHttpCallCreate:HCHttpCallPerformAsync:HCWebSocketCreate" \
    "libHttpClient.143.GDK.C.dll:HCInitialize:HCCleanup:HCHttpCallCreate:HCHttpCallPerformAsync:HCWebSocketCreate" \
    "libHttpClient.141.Win32.C.dll:HCInitialize:HCCleanup:HCHttpCallCreate:HCHttpCallPerformAsync:HCWebSocketCreate" \
    "libHttpClient.142.Win32.C.dll:HCInitialize:HCCleanup:HCHttpCallCreate:HCHttpCallPerformAsync:HCWebSocketCreate" \
    "libHttpClient.143.Win32.C.dll:HCInitialize:HCCleanup:HCHttpCallCreate:HCHttpCallPerformAsync:HCWebSocketCreate" \
    "Xal.141.Win32.dll:XalInitialize:XalCleanupAsync:XalGetVersion:XalUserGetGamertag" \
    "Xal.142.Win32.dll:XalInitialize:XalCleanupAsync:XalGetVersion:XalUserGetGamertag" \
    "Xal.143.Win32.dll:XalInitialize:XalCleanupAsync:XalGetVersion:XalUserGetGamertag" \
    "PlayFabCore.Win32.dll:PFInitialize:PFUninitializeAsync:PFServiceConfigCreateHandle:PFEntityCloseHandle" \
    "libPlayFabCore.dll:PFInitialize:PFUninitializeAsync:PFServiceConfigCreateHandle:PFEntityCloseHandle" \
    "PlayFabServices.Win32.dll:PFServicesInitialize:PFProfilesGetProfileAsync:PFLeaderboardsGetLeaderboardAsync" \
    "PlayFabGameSaveWin.dll:PFGameSaveFilesInitialize:PFGameSaveFilesGetFolder:PFGameSaveFilesGetRemainingQuota" \
    "PlayFabMultiplayer.dll:PFMultiplayerInitialize:PFMultiplayerCreateAndJoinLobby:PFMultiplayerGetErrorMessage" \
    "PlayFabMultiplayerWin.dll:PFMultiplayerInitialize:PFMultiplayerCreateAndJoinLobby:PFMultiplayerGetErrorMessage" \
    "PartyWin7.dll:PartyInitialize:PartyCleanup:PartyCreateLocalUser:PartyCreateNewNetwork" \
    "PartyXboxLive.dll:PartyXblInitialize:PartyXblCleanup:PartyXblLoginToPlayFab" \
    "Microsoft.Xbox.GameChat.dll:ChatManagerInitialize:ChatManagerAddLocalUser:GameChat2Initialize:GameChat2Cleanup" \
    "dxgi_xs.dll:CreateDXGIFactory:CreateDXGIFactory1:CreateDXGIFactory2:DXGIDeclareAdapterRemovalSupport" \
    "dxgi_x.dll:CreateDXGIFactory:CreateDXGIFactory1:CreateDXGIFactory2:DXGIDeclareAdapterRemovalSupport" \
    "mmdevapi_x.dll:ActivateAudioInterfaceAsync:MMDevCreateEnumerator" \
    "mfplat_x.dll:MFStartup:MFShutdown:MFCreateAttributes:MFCreateMediaType:MFCreateSample:MFCreateDXGIDeviceManager" \
    "mfreadwrite_x.dll:MFCreateSourceReaderFromURL:MFCreateSourceReaderFromByteStream:MFCreateSinkWriterFromURL" \
    "mf_x.dll:MFCreateMediaSession:MFCreateTopology:MFCreateAudioRendererActivate:MFCreateVideoRendererActivate" \
    "bcrypt_x.dll:BCryptOpenAlgorithmProvider:BCryptCreateHash:BCryptHashData:BCryptFinishHash:BCryptGenRandom" \
    "crypt32_x.dll:CertOpenStore:CertCloseStore:CertGetCertificateChain:CryptProtectData:CryptUnprotectData" \
    "winhttp_x.dll:WinHttpOpen:WinHttpConnect:WinHttpOpenRequest:WinHttpSendRequest:WinHttpReceiveResponse" \
    "sechost_x.dll:OpenSCManagerA:OpenServiceA:CloseServiceHandle:QueryServiceStatus:LookupAccountSidW" \
    "xinputuap.dll:XInputGetState:XInputSetState:XInputGetCapabilities:XInputEnable:XInputGetBatteryInformation" \
    "acphal.dll:AcpHalCreate:AcpHalCreateXmaContext:AcpHalProcessSrc:AcpHalMixBuffers" \
    "dxcompiler_x.dll:DxcCreateInstance:DxcCreateInstance2:DxcCreateInstanceX" \
    "dml_x.dll:DMLCreateDevice:DMLCreateDevice1:DMLCreateDeviceAndDirectMLOperator:DMLCreateDeviceX" \
    "vccorlib140_app.dll:KraitAppCrtInit:KraitAppCrtTerminate:KraitAppCrtGetAbiVersion" \
    "vcruntime140_app.dll:memcpy:memmove:memset:memcmp:KraitAppCrtGetAbiVersion" \
    "msvcp140_app.dll:KraitAppCrtInit:KraitAppCrtTerminate:KraitAppCrtGetAbiVersion" \
    "concrt140_app.dll:KraitAppCrtInit:KraitAppCrtTerminate:KraitAppCrtGetAbiVersion" \
    "ucrtbase_app.dll:malloc:calloc:realloc:free:strlen:strcmp:memcpy:memset" \
    "api-ms-win-appmodel-runtime-l1-1-0.dll:GetCurrentPackageFullName:GetCurrentPackageFamilyName:GetCurrentPackageId:GetCurrentPackageInfo:GetCurrentPackagePath:GetPackagePathByFullName:OpenPackageInfoByFullName:ClosePackageInfo:FindPackagesByPackageFamily:PackageIdFromFullName" \
    "api-ms-win-appmodel-runtime-l1-1-1.dll:GetCurrentPackageFullName:GetCurrentPackageFamilyName:AppPolicyGetProcessTerminationMethod:AppPolicyGetWindowingModel" \
    "api-ms-win-appmodel-runtime-l1-1-2.dll:GetCurrentPackageFullName:GetCurrentPackageInfo2:GetCurrentPackagePath2:GetPackageInfo2:GetPackagePathByFullName2:AppPolicyGetCreateFileAccess" \
    "Windows.ApplicationModel.dll:DllGetActivationFactory:DllGetClassObject:DllCanUnloadNow" \
    "Windows.Storage.dll:DllGetActivationFactory:DllGetClassObject:DllCanUnloadNow" \
    "Windows.System.UserProfile.dll:DllGetActivationFactory:DllGetClassObject:DllCanUnloadNow" \
    "Windows.Security.Authentication.Web.Core.dll:DllGetActivationFactory:DllGetClassObject:DllCanUnloadNow" \
    "Windows.UI.ViewManagement.dll:DllGetActivationFactory:DllGetClassObject:DllCanUnloadNow" \
    "Windows.Networking.Connectivity.dll:DllGetActivationFactory:DllGetClassObject:DllCanUnloadNow"; do
    IFS=':' read -r dll_name syms <<< "$spec"
    dll_path="${PE_DIR}/${dll_name}"
    if [[ ! -f "$dll_path" ]]; then
        echo "error: missing PE shim DLL: $dll_path" >&2
        exit 1
    fi
    json="$("$INSPECT_BIN" "$dll_path" --json)"
    python3 - "$dll_name" "$json" "$syms" <<'PY'
import json, sys

dll_name = sys.argv[1]
data = json.loads(sys.argv[2])
required = sys.argv[3].split(":")

assert data["pe32_plus"] is True, f"{dll_name}: expected PE32+"
assert data["machine_id"] == 0x8664, f"{dll_name}: expected AMD64"

imports = {d["dll"].lower() for d in data["imports"]}
assert imports <= {"kernel32.dll"}, f"{dll_name}: unexpected imports {imports}"

exports = {e["name"] for e in data["exports"] if e["name"]}
min_counts = {
    "xgameruntime.dll": 367,
    "XCurl.dll": 72,
    "libHttpClient.GDK.dll": 112,
    "Microsoft.Xbox.Services.GDK.C.Thunks.dll": 397,
    "Xal.dll": 42,
    "PlayFabCore.dll": 46,
    "PlayFabServices.dll": 37,
    "PlayFabGameSave.dll": 20,
    "PlayFabMultiplayerGDK.dll": 49,
    "PartyWin.dll": 43,
    "PartyXboxLiveWin.dll": 14,
    "GameChat2.dll": 94,
    "kernelx.dll": 41,
    "xmem.dll": 12,
    "d3d12_xs.dll": 38,
    "d3d12_x.dll": 38,
    "xg_xs.dll": 16,
    "xg_x.dll": 16,
    "xaudio2_x.dll": 37,
    "xruntime.dll": 367,
    "xgameruntime.thunks.dll": 367,
    "XGamingRuntimeThunks.dll": 367,
    "libHttpClient.dll": 112,
    "Xal.GDK.dll": 42,
    "Xal.Win32.dll": 42,
    "PlayFabCore.GDK.dll": 46,
    "PlayFabServices.GDK.dll": 37,
    "PlayFabGameSaveGDK.dll": 20,
    "Party.dll": 43,
    "PartyGDK.dll": 43,
    "PartyXboxLiveGDK.dll": 14,
    "Microsoft.Xbox.Services.dll": 397,
    "Microsoft.Xbox.Services.141.GDK.C.Thunks.dll": 397,
    "Microsoft.Xbox.Services.142.GDK.C.Thunks.dll": 397,
    "Microsoft.Xbox.Services.143.GDK.C.Thunks.dll": 397,
    "Microsoft.Xbox.Services.C.Thunks.dll": 397,
    "Microsoft.Xbox.Services.API.C.dll": 397,
    "xsapi.dll": 397,
    "libHttpClient.141.GDK.C.dll": 112,
    "libHttpClient.142.GDK.C.dll": 112,
    "libHttpClient.143.GDK.C.dll": 112,
    "libHttpClient.141.Win32.C.dll": 112,
    "libHttpClient.142.Win32.C.dll": 112,
    "libHttpClient.143.Win32.C.dll": 112,
    "Xal.141.Win32.dll": 42,
    "Xal.142.Win32.dll": 42,
    "Xal.143.Win32.dll": 42,
    "PlayFabCore.Win32.dll": 46,
    "libPlayFabCore.dll": 46,
    "PlayFabServices.Win32.dll": 37,
    "PlayFabGameSaveWin.dll": 20,
    "PlayFabMultiplayer.dll": 49,
    "PlayFabMultiplayerWin.dll": 49,
    "PartyWin7.dll": 43,
    "PartyXboxLive.dll": 14,
    "Microsoft.Xbox.GameChat.dll": 94,
    "gamingtcui.dll": 30,
    "api-ms-win-gaming-tcui-l1-1-0.dll": 30,
    "api-ms-win-gaming-tcui-l1-1-1.dll": 30,
    "api-ms-win-gaming-tcui-l1-1-2.dll": 30,
    "api-ms-win-gaming-tcui-l1-1-3.dll": 30,
    "api-ms-win-gaming-tcui-l1-1-4.dll": 30,
    "XAudio2_9Redist.dll": 6,
    "api-ms-win-appmodel-runtime-l1-1-0.dll": 19,
    "api-ms-win-appmodel-runtime-l1-1-1.dll": 24,
    "api-ms-win-appmodel-runtime-l1-1-2.dll": 28,
}
if dll_name in min_counts:
    req_n = min_counts[dll_name]
    assert len(exports) >= req_n, f"{dll_name}: expected >= {req_n} exports, got {len(exports)}"
for sym in required:
    assert sym in exports, f"{dll_name}: missing export {sym} (got {sorted(exports)[:10]}...)"

print(f"Verified {dll_name}: PE32+ AMD64, {len(exports)} exports, imports={sorted(imports)}")
PY
done
