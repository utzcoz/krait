#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

INSPECT_BIN="$1"
PE_DIR="$2"

for spec in \
    "xgameruntime.dll:XGameRuntimeInitialize:XTaskQueueCreateComposite:XTaskQueueRegisterWaiter:XAsyncRun:XAsyncGetResult:XUserAddAsync:XUserGetGamerPictureAsync:XGameSaveInitializeProvider:XGameSaveDeleteContainer:XGameSaveGetContainerInfo:XGameSaveEnumerateContainerInfoByName:XGameSaveEnumerateBlobInfoByName:XGameSaveFilesGetFolderWithUiAsync:XStoreQueryGameLicenseAsync:XStoreQueryProductsAsync:XPackageMountWithUiAsync:XPersistentLocalStorageGetPath:XGameUiShowMessageDialogAsync:XAppCaptureTakeScreenshot:XAppBroadcastGetStatus:XGameStreamingInitialize:XSpeechSynthesizerCreate:XSpeechToTextBeginHypothesisString:XThreadSetTimeSensitive:XSystemGetRuntimeInfo:XDisplayTryEnableHdrMode:XClosedCaptionGetProperties:XHighContrastGetMode:XGameRuntimeIsFeatureAvailable:InitializeApiImplEx2:QueryApiImpl:UninitializeApiImpl:XErrorReport" \
    "etwplus.dll:EtwEventRegister:EtwEventUnregister:EtwEventWrite:EtwEventWriteTransfer:EtwEventWriteString:EtwEventWriteEx:EtwEventEnabled:EtwEventProviderEnabled:EtwEventActivityIdControl:EtwEventSetInformation:EtwRegisterTraceGuidsW:EtwRegisterTraceGuidsA:EtwUnregisterTraceGuids:EtwTraceMessage" \
    "pixevt.dll:PIXBeginEvent:PIXEndEvent:PIXSetMarker:PIXBeginEventOnCommandList:PIXEndEventOnCommandList:PIXSetMarkerOnCommandList:PIXBeginEventOnCommandQueue:PIXEndEventOnCommandQueue:PIXSetMarkerOnCommandQueue:PIXReportCounter:PIXNotifyWakeFromFenceSignal:PIXGetThreadInfo:PIXEventsReplaceBlock:PIXGetCaptureState:PIXBeginCapture:PIXEndCapture:PIXLoadLatestWinPixGpuCapturerLibrary:PIXLoadLatestWinPixTimingCapturerLibrary:PIXSetTargetWindow:PIXGpuCaptureNextFrames" \
    "WinPixEventRuntime.dll:PIXBeginEvent:PIXEndEvent:PIXSetMarker:PIXBeginEventOnCommandList:PIXEndEventOnCommandList:PIXSetMarkerOnCommandList:PIXBeginEventOnCommandQueue:PIXEndEventOnCommandQueue:PIXSetMarkerOnCommandQueue:PIXReportCounter:PIXNotifyWakeFromFenceSignal:PIXGetThreadInfo:PIXEventsReplaceBlock:PIXGetCaptureState:PIXBeginCapture:PIXEndCapture:PIXLoadLatestWinPixGpuCapturerLibrary:PIXLoadLatestWinPixTimingCapturerLibrary:PIXSetTargetWindow:PIXGpuCaptureNextFrames" \
    "GameInput.dll:GameInputCreate:GameInputInitialize:GameInputCloseWaitHandle:GameInputDeviceCreateMapper" \
    "GameInputRedist.dll:GameInputCreate:GameInputInitialize:GameInputCloseWaitHandle:GameInputDeviceCreateMapper" \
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
    "XCurl.dll:curl_global_init:curl_easy_init:curl_easy_perform:curl_multi_init:curl_version" \
    "libHttpClient.GDK.dll:HCInitialize:HCCleanup:HCHttpCallCreate:HCHttpCallPerformAsync:HCWebSocketCreate" \
    "Microsoft.Xbox.Services.GDK.C.Thunks.dll:XblInitialize:XblCleanupAsync:XblContextCreateHandle:XblGetErrorCondition" \
    "Xal.dll:XalInitialize:XalCleanupAsync:XalGetVersion:XalUserGetGamertag" \
    "PlayFabCore.dll:PFInitialize:PFUninitializeAsync:PFServiceConfigCreateHandle:PFEntityCloseHandle" \
    "PlayFabServices.dll:PFServicesInitialize:PFProfilesGetProfileAsync:PFLeaderboardsGetLeaderboardAsync" \
    "PlayFabGameSave.dll:PFGameSaveFilesInitialize:PFGameSaveFilesGetFolder:PFGameSaveFilesGetRemainingQuota" \
    "PlayFabMultiplayerGDK.dll:PFMultiplayerInitialize:PFMultiplayerCreateAndJoinLobby:PFMultiplayerGetErrorMessage" \
    "PartyWin.dll:PartyInitialize:PartyCleanup:PartyCreateLocalUser:PartyCreateNewNetwork" \
    "PartyXboxLiveWin.dll:PartyXblInitialize:PartyXblCleanup:PartyXblLoginToPlayFab" \
    "GameChat2.dll:GameChat2Initialize:GameChat2Cleanup:GameChat2AddLocalUser:GameChat2AddRemoteUser" \
    "dstorage.dll:DStorageGetFactory:DStorageSetConfiguration:DStorageSetConfiguration1:DStorageCreateCompressionCodec" \
    "dstoragecore.dll:DStorageGetFactory:DStorageSetConfiguration:DStorageSetConfiguration1:DStorageCreateCompressionCodec"; do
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
    "xgameruntime.dll": 365,
    "XCurl.dll": 61,
    "libHttpClient.GDK.dll": 112,
    "Microsoft.Xbox.Services.GDK.C.Thunks.dll": 397,
    "Xal.dll": 42,
    "PlayFabCore.dll": 46,
    "PlayFabServices.dll": 37,
    "PlayFabGameSave.dll": 20,
    "PlayFabMultiplayerGDK.dll": 49,
    "PartyWin.dll": 43,
    "PartyXboxLiveWin.dll": 14,
    "GameChat2.dll": 22,
}
if dll_name in min_counts:
    req_n = min_counts[dll_name]
    assert len(exports) >= req_n, f"{dll_name}: expected >= {req_n} exports, got {len(exports)}"
for sym in required:
    assert sym in exports, f"{dll_name}: missing export {sym} (got {sorted(exports)[:10]}...)"

print(f"Verified {dll_name}: PE32+ AMD64, {len(exports)} exports, imports={sorted(imports)}")
PY
done
