// SPDX-License-Identifier: GPL-3.0-only
#include <cstdlib>
#include <iostream>
#include <string>

#include "krait/crash_handler.hpp"
#include "krait/d3d12_xs.hpp"
#include "krait/dstorage_xs.hpp"
#include "krait/gameinput.hpp"
#include "krait/kernelx.hpp"
#include "krait/log.hpp"
#include "krait/pe_loader.hpp"
#include "krait/telemetry.hpp"
#include "krait/xaudio2_x.hpp"
#include "krait/xcurl.hpp"
#include "krait/xg_xs.hpp"
#include "krait/xgameruntime.hpp"
#include "krait/xmem.hpp"

namespace {

void RegisterCoreSymbols(krait::SymbolTable& symbols) {
    symbols.RegisterNamed("kernelx.dll", "XSystemGetDeviceType", reinterpret_cast<void*>(&XSystemGetDeviceType));
    symbols.RegisterNamed("kernelx.dll", "XMemVirtualAlloc", reinterpret_cast<void*>(&XMemVirtualAlloc));
    symbols.RegisterNamed("kernelx.dll", "XMemVirtualFree", reinterpret_cast<void*>(&XMemVirtualFree));
    symbols.RegisterNamed("kernelx.dll", "XMemVirtualProtect", reinterpret_cast<void*>(&XMemVirtualProtect));
    symbols.RegisterNamed("kernelx.dll", "XMemVirtualQuery", reinterpret_cast<void*>(&XMemVirtualQuery));
    symbols.RegisterNamed("kernelx.dll", "XMemAlloc", reinterpret_cast<void*>(&XMemAlloc));
    symbols.RegisterNamed("kernelx.dll", "XMemFree", reinterpret_cast<void*>(&XMemFree));
    symbols.RegisterNamed("kernelx.dll", "KraitSetThreadAffinityMask",
                          reinterpret_cast<void*>(&KraitSetThreadAffinityMask));
    symbols.RegisterNamed("kernelx.dll", "KraitSetThreadIdealProcessor",
                          reinterpret_cast<void*>(&KraitSetThreadIdealProcessor));
    symbols.RegisterNamed("kernelx.dll", "KraitGetSystemInfo", reinterpret_cast<void*>(&KraitGetSystemInfo));
    symbols.RegisterNamed("kernelx.dll", "KraitGetLogicalProcessorInformationEx",
                          reinterpret_cast<void*>(&KraitGetLogicalProcessorInformationEx));
    symbols.RegisterNamed("kernelx.dll", "KraitWaitOnAddress", reinterpret_cast<void*>(&KraitWaitOnAddress));
    symbols.RegisterNamed("kernelx.dll", "KraitWakeByAddressSingle",
                          reinterpret_cast<void*>(&KraitWakeByAddressSingle));
    symbols.RegisterNamed("kernelx.dll", "KraitWakeByAddressAll", reinterpret_cast<void*>(&KraitWakeByAddressAll));
    symbols.RegisterNamed("kernelx.dll", "KraitConvertThreadToFiber",
                          reinterpret_cast<void*>(&KraitConvertThreadToFiber));
    symbols.RegisterNamed("kernelx.dll", "KraitCreateFiber", reinterpret_cast<void*>(&KraitCreateFiber));
    symbols.RegisterNamed("kernelx.dll", "KraitSwitchToFiber", reinterpret_cast<void*>(&KraitSwitchToFiber));
    symbols.RegisterNamed("kernelx.dll", "KraitDeleteFiber", reinterpret_cast<void*>(&KraitDeleteFiber));
    symbols.RegisterNamed("kernelx.dll", "KraitGetFiberData", reinterpret_cast<void*>(&KraitGetFiberData));
    symbols.RegisterNamed("kernelx.dll", "KraitResolveGamePath", reinterpret_cast<void*>(&KraitResolveGamePath));
    symbols.RegisterNamed("kernelx.dll", "KraitQueryPerformanceCounter",
                          reinterpret_cast<void*>(&KraitQueryPerformanceCounter));
    symbols.RegisterNamed("kernelx.dll", "KraitQueryPerformanceFrequency",
                          reinterpret_cast<void*>(&KraitQueryPerformanceFrequency));
    symbols.RegisterNamed("kernelx.dll", "KraitSleep", reinterpret_cast<void*>(&KraitSleep));
    symbols.RegisterNamed("kernelx.dll", "KraitTestReport", reinterpret_cast<void*>(&KraitTestReport));
    symbols.RegisterNamed("kernelx.dll", "KraitOrdinalPing", reinterpret_cast<void*>(&KraitOrdinalPing));
    symbols.RegisterOrdinal("kernelx.dll", 42, reinterpret_cast<void*>(&KraitOrdinalPing));

    symbols.RegisterNamed("xmem.dll", "XMemVirtualAlloc", reinterpret_cast<void*>(&XMemVirtualAlloc));
    symbols.RegisterNamed("xmem.dll", "XMemVirtualFree", reinterpret_cast<void*>(&XMemVirtualFree));
    symbols.RegisterNamed("xmem.dll", "XMemVirtualProtect", reinterpret_cast<void*>(&XMemVirtualProtect));
    symbols.RegisterNamed("xmem.dll", "XMemVirtualQuery", reinterpret_cast<void*>(&XMemVirtualQuery));
    symbols.RegisterNamed("xmem.dll", "XMemAlloc", reinterpret_cast<void*>(&XMemAlloc));
    symbols.RegisterNamed("xmem.dll", "XMemFree", reinterpret_cast<void*>(&XMemFree));
    symbols.RegisterNamed("xmem.dll", "KraitVirtualAlloc", reinterpret_cast<void*>(&KraitVirtualAlloc));
    symbols.RegisterNamed("xmem.dll", "KraitVirtualFree", reinterpret_cast<void*>(&KraitVirtualFree));

    symbols.RegisterNamed("etwplus.dll", "EtwEventRegister", reinterpret_cast<void*>(&EtwEventRegister));
    symbols.RegisterNamed("etwplus.dll", "EtwEventWrite", reinterpret_cast<void*>(&EtwEventWrite));
    symbols.RegisterNamed("etwplus.dll", "EtwEventUnregister", reinterpret_cast<void*>(&EtwEventUnregister));

    symbols.RegisterNamed("pixevt.dll", "PIXBeginEvent", reinterpret_cast<void*>(&PIXBeginEvent));
    symbols.RegisterNamed("pixevt.dll", "PIXEndEvent", reinterpret_cast<void*>(&PIXEndEvent));
    symbols.RegisterNamed("pixevt.dll", "PIXSetMarker", reinterpret_cast<void*>(&PIXSetMarker));

    symbols.RegisterNamed("xgameruntime.dll", "XGameRuntimeInitialize",
                          reinterpret_cast<void*>(&XGameRuntimeInitialize));
    symbols.RegisterNamed("xgameruntime.dll", "XGameRuntimeUninitialize",
                          reinterpret_cast<void*>(&XGameRuntimeUninitialize));
    symbols.RegisterNamed("xgameruntime.dll", "XTaskQueueCreate", reinterpret_cast<void*>(&XTaskQueueCreate));
    symbols.RegisterNamed("xgameruntime.dll", "XTaskQueueCloseHandle", reinterpret_cast<void*>(&XTaskQueueCloseHandle));
    symbols.RegisterNamed("xgameruntime.dll", "XTaskQueueSubmitCallback",
                          reinterpret_cast<void*>(&XTaskQueueSubmitCallback));
    symbols.RegisterNamed("xgameruntime.dll", "XTaskQueueDispatch", reinterpret_cast<void*>(&XTaskQueueDispatch));
    symbols.RegisterNamed("xgameruntime.dll", "XAsyncGetStatus", reinterpret_cast<void*>(&XAsyncGetStatus));
    symbols.RegisterNamed("xgameruntime.dll", "XUserAddAsync", reinterpret_cast<void*>(&XUserAddAsync));
    symbols.RegisterNamed("xgameruntime.dll", "XUserAddResult", reinterpret_cast<void*>(&XUserAddResult));
    symbols.RegisterNamed("xgameruntime.dll", "XUserGetId", reinterpret_cast<void*>(&XUserGetId));
    symbols.RegisterNamed("xgameruntime.dll", "XUserGetGamertag", reinterpret_cast<void*>(&XUserGetGamertag));
    symbols.RegisterNamed("xgameruntime.dll", "XUserGetState", reinterpret_cast<void*>(&XUserGetState));
    symbols.RegisterNamed("xgameruntime.dll", "XUserGetLocale", reinterpret_cast<void*>(&XUserGetLocale));
    symbols.RegisterNamed("xgameruntime.dll", "XUserGetTokenAndSignatureAsync",
                          reinterpret_cast<void*>(&XUserGetTokenAndSignatureAsync));
    symbols.RegisterNamed("xgameruntime.dll", "XUserGetTokenAndSignatureResult",
                          reinterpret_cast<void*>(&XUserGetTokenAndSignatureResult));
    symbols.RegisterNamed("xgameruntime.dll", "XUserCloseHandle", reinterpret_cast<void*>(&XUserCloseHandle));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveInitializeProvider",
                          reinterpret_cast<void*>(&XGameSaveInitializeProvider));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveCloseProvider",
                          reinterpret_cast<void*>(&XGameSaveCloseProvider));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveCreateContainer",
                          reinterpret_cast<void*>(&XGameSaveCreateContainer));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveCloseContainer",
                          reinterpret_cast<void*>(&XGameSaveCloseContainer));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveCreateUpdate", reinterpret_cast<void*>(&XGameSaveCreateUpdate));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveSubmitBlobWrite",
                          reinterpret_cast<void*>(&XGameSaveSubmitBlobWrite));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveSubmitBlobDelete",
                          reinterpret_cast<void*>(&XGameSaveSubmitBlobDelete));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveSubmitUpdate", reinterpret_cast<void*>(&XGameSaveSubmitUpdate));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveCloseUpdate", reinterpret_cast<void*>(&XGameSaveCloseUpdate));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveReadBlobData", reinterpret_cast<void*>(&XGameSaveReadBlobData));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveGetRemainingQuota",
                          reinterpret_cast<void*>(&XGameSaveGetRemainingQuota));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveEnumerateContainerInfo",
                          reinterpret_cast<void*>(&XGameSaveEnumerateContainerInfo));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveEnumerateBlobInfo",
                          reinterpret_cast<void*>(&XGameSaveEnumerateBlobInfo));
    symbols.RegisterNamed("xgameruntime.dll", "XStoreCreateContext", reinterpret_cast<void*>(&XStoreCreateContext));
    symbols.RegisterNamed("xgameruntime.dll", "XStoreCloseContext", reinterpret_cast<void*>(&XStoreCloseContext));
    symbols.RegisterNamed("xgameruntime.dll", "XStoreQueryGameLicenseAsync",
                          reinterpret_cast<void*>(&XStoreQueryGameLicenseAsync));
    symbols.RegisterNamed("xgameruntime.dll", "XStoreQueryGameLicenseResult",
                          reinterpret_cast<void*>(&XStoreQueryGameLicenseResult));
    symbols.RegisterNamed("xgameruntime.dll", "XStoreEnumerateProductsAsync",
                          reinterpret_cast<void*>(&XStoreEnumerateProductsAsync));
    symbols.RegisterNamed("xgameruntime.dll", "XStoreEnumerateProductsResult",
                          reinterpret_cast<void*>(&XStoreEnumerateProductsResult));
    symbols.RegisterNamed("xgameruntime.dll", "XNetworkingGetConnectivityHint",
                          reinterpret_cast<void*>(&XNetworkingGetConnectivityHint));

    symbols.RegisterNamed("XCurl.dll", "KraitCurlSlistAppend", reinterpret_cast<void*>(&KraitCurlSlistAppend));
    symbols.RegisterNamed("XCurl.dll", "KraitCurlSlistFreeAll", reinterpret_cast<void*>(&KraitCurlSlistFreeAll));
    symbols.RegisterNamed("XCurl.dll", "KraitCurlGlobalInit", reinterpret_cast<void*>(&KraitCurlGlobalInit));
    symbols.RegisterNamed("XCurl.dll", "KraitCurlGlobalCleanup", reinterpret_cast<void*>(&KraitCurlGlobalCleanup));
    symbols.RegisterNamed("XCurl.dll", "KraitCurlEasyInit", reinterpret_cast<void*>(&KraitCurlEasyInit));
    symbols.RegisterNamed("XCurl.dll", "KraitCurlEasyCleanup", reinterpret_cast<void*>(&KraitCurlEasyCleanup));
    symbols.RegisterNamed("XCurl.dll", "KraitCurlEasySetOptPtr", reinterpret_cast<void*>(&KraitCurlEasySetOptPtr));
    symbols.RegisterNamed("XCurl.dll", "KraitCurlEasySetOptLong", reinterpret_cast<void*>(&KraitCurlEasySetOptLong));
    symbols.RegisterNamed("XCurl.dll", "KraitCurlEasyPerform", reinterpret_cast<void*>(&KraitCurlEasyPerform));
    symbols.RegisterNamed("XCurl.dll", "KraitCurlEasyGetInfoLong", reinterpret_cast<void*>(&KraitCurlEasyGetInfoLong));
    symbols.RegisterNamed("XCurl.dll", "KraitCurlProbeTlsContext", reinterpret_cast<void*>(&KraitCurlProbeTlsContext));

    symbols.RegisterNamed("gameinput.dll", "GameInputCreate", reinterpret_cast<void*>(&GameInputCreate));
    symbols.RegisterNamed("gameinput.dll", "GameInputRelease", reinterpret_cast<void*>(&GameInputRelease));
    symbols.RegisterNamed("gameinput.dll", "GameInputGetDeviceInfo", reinterpret_cast<void*>(&GameInputGetDeviceInfo));
    symbols.RegisterNamed("gameinput.dll", "GameInputGetCurrentGamepadReading",
                          reinterpret_cast<void*>(&GameInputGetCurrentGamepadReading));
    symbols.RegisterNamed("gameinput.dll", "GameInputGetCurrentKeyboardReading",
                          reinterpret_cast<void*>(&GameInputGetCurrentKeyboardReading));
    symbols.RegisterNamed("gameinput.dll", "GameInputGetCurrentMouseReading",
                          reinterpret_cast<void*>(&GameInputGetCurrentMouseReading));
    symbols.RegisterNamed("gameinput.dll", "GameInputSetRumbleState",
                          reinterpret_cast<void*>(&GameInputSetRumbleState));
    symbols.RegisterNamed("gameinput.dll", "GameInputRegisterDeviceCallback",
                          reinterpret_cast<void*>(&GameInputRegisterDeviceCallback));
    symbols.RegisterNamed("gameinput.dll", "GameInputUnregisterDeviceCallback",
                          reinterpret_cast<void*>(&GameInputUnregisterDeviceCallback));
    symbols.RegisterNamed("gameinput.dll", "GameInputRegisterReadingCallback",
                          reinterpret_cast<void*>(&GameInputRegisterReadingCallback));
    symbols.RegisterNamed("gameinput.dll", "GameInputUnregisterReadingCallback",
                          reinterpret_cast<void*>(&GameInputUnregisterReadingCallback));
    symbols.RegisterNamed("gameinput.dll", "GameInputCreateDispatcher",
                          reinterpret_cast<void*>(&GameInputCreateDispatcher));
    symbols.RegisterNamed("gameinput.dll", "GameInputDispatchEvents",
                          reinterpret_cast<void*>(&GameInputDispatchEvents));
    symbols.RegisterNamed("gameinput.dll", "GameInputReleaseDispatcher",
                          reinterpret_cast<void*>(&GameInputReleaseDispatcher));
    symbols.RegisterNamed("gameinput.dll", "GameInputProbeBackendName",
                          reinterpret_cast<void*>(&GameInputProbeBackendName));
    symbols.RegisterNamed("gameinput.dll", "GameInputEnumerateEvdevDevices",
                          reinterpret_cast<void*>(&GameInputEnumerateEvdevDevices));

    symbols.RegisterNamed("xg_xs.dll", "XGGetFormatInfo", reinterpret_cast<void*>(&XGGetFormatInfo));
    symbols.RegisterNamed("xg_xs.dll", "XGCreateTexture2DComputer",
                          reinterpret_cast<void*>(&XGCreateTexture2DComputer));
    symbols.RegisterNamed("xg_xs.dll", "XGReleaseTextureComputer", reinterpret_cast<void*>(&XGReleaseTextureComputer));
    symbols.RegisterNamed("xg_xs.dll", "XGSuggestSwizzleMode", reinterpret_cast<void*>(&XGSuggestSwizzleMode));
    symbols.RegisterNamed("xg_xs.dll", "XGComputeTexture2DLayout", reinterpret_cast<void*>(&XGComputeTexture2DLayout));
    symbols.RegisterNamed("xg_xs.dll", "XGCopyTexture2DLinearToTiled",
                          reinterpret_cast<void*>(&XGCopyTexture2DLinearToTiled));
    symbols.RegisterNamed("xg_xs.dll", "XGCopyTexture2DTiledToLinear",
                          reinterpret_cast<void*>(&XGCopyTexture2DTiledToLinear));
    symbols.RegisterNamed("xg_xs.dll", "XGCreateTexture3DComputer",
                          reinterpret_cast<void*>(&XGCreateTexture3DComputer));
    symbols.RegisterNamed("xg_xs.dll", "XGComputeTexture3DLayout", reinterpret_cast<void*>(&XGComputeTexture3DLayout));
    symbols.RegisterNamed("xg_xs.dll", "XGCopyTexture3DLinearToTiled",
                          reinterpret_cast<void*>(&XGCopyTexture3DLinearToTiled));
    symbols.RegisterNamed("xg_xs.dll", "XGCopyTexture3DTiledToLinear",
                          reinterpret_cast<void*>(&XGCopyTexture3DTiledToLinear));

    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XboxCreateDevice", reinterpret_cast<void*>(&D3D12XboxCreateDevice));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XQueryInterface", reinterpret_cast<void*>(&D3D12XQueryInterface));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XAddRef", reinterpret_cast<void*>(&D3D12XAddRef));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XRelease", reinterpret_cast<void*>(&D3D12XRelease));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XGetCaps", reinterpret_cast<void*>(&D3D12XGetCaps));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XConfigureVirtualMemory",
                          reinterpret_cast<void*>(&D3D12XConfigureVirtualMemory));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XCreatePlacedResource",
                          reinterpret_cast<void*>(&D3D12XCreatePlacedResource));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XCreateCommandQueue",
                          reinterpret_cast<void*>(&D3D12XCreateCommandQueue));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XCreateCommandList", reinterpret_cast<void*>(&D3D12XCreateCommandList));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XCreateFence", reinterpret_cast<void*>(&D3D12XCreateFence));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XCreateComputePipelineStateSpirv",
                          reinterpret_cast<void*>(&D3D12XCreateComputePipelineStateSpirv));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XCreateGraphicsPipelineStateSpirv",
                          reinterpret_cast<void*>(&D3D12XCreateGraphicsPipelineStateSpirv));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XSetPipelineState", reinterpret_cast<void*>(&D3D12XSetPipelineState));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XSetComputeRoot32BitConstants",
                          reinterpret_cast<void*>(&D3D12XSetComputeRoot32BitConstants));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XSetGraphicsRoot32BitConstants",
                          reinterpret_cast<void*>(&D3D12XSetGraphicsRoot32BitConstants));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XSetComputeRootBufferView",
                          reinterpret_cast<void*>(&D3D12XSetComputeRootBufferView));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XSetGraphicsRootBufferView",
                          reinterpret_cast<void*>(&D3D12XSetGraphicsRootBufferView));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XDispatch", reinterpret_cast<void*>(&D3D12XDispatch));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XDrawInstanced", reinterpret_cast<void*>(&D3D12XDrawInstanced));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XResetCommandList", reinterpret_cast<void*>(&D3D12XResetCommandList));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XCloseCommandList", reinterpret_cast<void*>(&D3D12XCloseCommandList));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XClearRenderTarget", reinterpret_cast<void*>(&D3D12XClearRenderTarget));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XUploadTiledTexture",
                          reinterpret_cast<void*>(&D3D12XUploadTiledTexture));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XWriteBufferImmediate",
                          reinterpret_cast<void*>(&D3D12XWriteBufferImmediate));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XCopyBuffer", reinterpret_cast<void*>(&D3D12XCopyBuffer));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XFlushCpuCache", reinterpret_cast<void*>(&D3D12XFlushCpuCache));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XInsertWaitUntilIdle",
                          reinterpret_cast<void*>(&D3D12XInsertWaitUntilIdle));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XKickOff", reinterpret_cast<void*>(&D3D12XKickOff));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XSuspend", reinterpret_cast<void*>(&D3D12XSuspend));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XResume", reinterpret_cast<void*>(&D3D12XResume));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XExecuteCommandLists",
                          reinterpret_cast<void*>(&D3D12XExecuteCommandLists));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XSignalFence", reinterpret_cast<void*>(&D3D12XSignalFence));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XGetFenceCompletedValue",
                          reinterpret_cast<void*>(&D3D12XGetFenceCompletedValue));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XWaitForFence", reinterpret_cast<void*>(&D3D12XWaitForFence));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XRegisterFrameEvents",
                          reinterpret_cast<void*>(&D3D12XRegisterFrameEvents));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XWaitFrameEvent", reinterpret_cast<void*>(&D3D12XWaitFrameEvent));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XPresentX", reinterpret_cast<void*>(&D3D12XPresentX));
    symbols.RegisterNamed("d3d12_xs.dll", "D3D12XGetRuntimeStats", reinterpret_cast<void*>(&D3D12XGetRuntimeStats));

    symbols.RegisterNamed("dstorage_xs.dll", "DStorageGetFactory", reinterpret_cast<void*>(&DStorageGetFactory));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageReleaseFactory",
                          reinterpret_cast<void*>(&DStorageReleaseFactory));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageSetConfiguration",
                          reinterpret_cast<void*>(&DStorageSetConfiguration));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageSetConfiguration1",
                          reinterpret_cast<void*>(&DStorageSetConfiguration1));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageCreateCompressionCodec",
                          reinterpret_cast<void*>(&DStorageCreateCompressionCodec));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageReleaseCodec", reinterpret_cast<void*>(&DStorageReleaseCodec));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageCodecCompressBufferBound",
                          reinterpret_cast<void*>(&DStorageCodecCompressBufferBound));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageCodecCompressBuffer",
                          reinterpret_cast<void*>(&DStorageCodecCompressBuffer));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageCodecDecompressBuffer",
                          reinterpret_cast<void*>(&DStorageCodecDecompressBuffer));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageSetStagingBufferSize",
                          reinterpret_cast<void*>(&DStorageSetStagingBufferSize));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageOpenFile", reinterpret_cast<void*>(&DStorageOpenFile));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageCloseFile", reinterpret_cast<void*>(&DStorageCloseFile));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageCreateQueue", reinterpret_cast<void*>(&DStorageCreateQueue));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageReleaseQueue", reinterpret_cast<void*>(&DStorageReleaseQueue));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageCreateStatusArray",
                          reinterpret_cast<void*>(&DStorageCreateStatusArray));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageReleaseStatusArray",
                          reinterpret_cast<void*>(&DStorageReleaseStatusArray));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageIsComplete", reinterpret_cast<void*>(&DStorageIsComplete));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageGetHResult", reinterpret_cast<void*>(&DStorageGetHResult));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageEnqueueRequest",
                          reinterpret_cast<void*>(&DStorageEnqueueRequest));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageEnqueueStatus", reinterpret_cast<void*>(&DStorageEnqueueStatus));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageEnqueueSignal", reinterpret_cast<void*>(&DStorageEnqueueSignal));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageCancelRequestsWithTag",
                          reinterpret_cast<void*>(&DStorageCancelRequestsWithTag));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageSubmit", reinterpret_cast<void*>(&DStorageSubmit));
    symbols.RegisterNamed("dstorage_xs.dll", "DStorageRetrieveErrorRecord",
                          reinterpret_cast<void*>(&DStorageRetrieveErrorRecord));

    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2Create", reinterpret_cast<void*>(&XAudio2Create));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2Release", reinterpret_cast<void*>(&XAudio2Release));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2CreateMasteringVoice",
                          reinterpret_cast<void*>(&XAudio2CreateMasteringVoice));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2CreateSubmixVoice",
                          reinterpret_cast<void*>(&XAudio2CreateSubmixVoice));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2CreateSourceVoice",
                          reinterpret_cast<void*>(&XAudio2CreateSourceVoice));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2DestroyVoice", reinterpret_cast<void*>(&XAudio2DestroyVoice));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2SubmitSourceBuffer",
                          reinterpret_cast<void*>(&XAudio2SubmitSourceBuffer));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2SubmitSourceBufferAsync",
                          reinterpret_cast<void*>(&XAudio2SubmitSourceBufferAsync));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2FlushAsyncDecode",
                          reinterpret_cast<void*>(&XAudio2FlushAsyncDecode));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2SetOutputVoice", reinterpret_cast<void*>(&XAudio2SetOutputVoice));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2SetEffectChain", reinterpret_cast<void*>(&XAudio2SetEffectChain));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2GetLastVolumeMeterRms",
                          reinterpret_cast<void*>(&XAudio2GetLastVolumeMeterRms));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2StartVoice", reinterpret_cast<void*>(&XAudio2StartVoice));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2StopVoice", reinterpret_cast<void*>(&XAudio2StopVoice));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2SetVoiceVolume", reinterpret_cast<void*>(&XAudio2SetVoiceVolume));
    symbols.RegisterNamed("xaudio2_9.dll", "XAudio2RenderFrames", reinterpret_cast<void*>(&XAudio2RenderFrames));
    symbols.RegisterNamed("xaudio2_9.dll", "X3DAudioInitialize", reinterpret_cast<void*>(&X3DAudioInitialize));
    symbols.RegisterNamed("xaudio2_9.dll", "X3DAudioRelease", reinterpret_cast<void*>(&X3DAudioRelease));
    symbols.RegisterNamed("xaudio2_9.dll", "X3DAudioCalculate", reinterpret_cast<void*>(&X3DAudioCalculate));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioClientCreate",
                          reinterpret_cast<void*>(&KraitSpatialAudioClientCreate));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioClientRelease",
                          reinterpret_cast<void*>(&KraitSpatialAudioClientRelease));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioGetMaxDynamicObjectCount",
                          reinterpret_cast<void*>(&KraitSpatialAudioGetMaxDynamicObjectCount));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioIsFormatSupported",
                          reinterpret_cast<void*>(&KraitSpatialAudioIsFormatSupported));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioGetNativeStaticMask",
                          reinterpret_cast<void*>(&KraitSpatialAudioGetNativeStaticMask));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioActivateStream",
                          reinterpret_cast<void*>(&KraitSpatialAudioActivateStream));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioStreamRelease",
                          reinterpret_cast<void*>(&KraitSpatialAudioStreamRelease));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioStreamStart",
                          reinterpret_cast<void*>(&KraitSpatialAudioStreamStart));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioStreamStop",
                          reinterpret_cast<void*>(&KraitSpatialAudioStreamStop));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioStreamBeginUpdatingObjects",
                          reinterpret_cast<void*>(&KraitSpatialAudioStreamBeginUpdatingObjects));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioStreamEndUpdatingObjects",
                          reinterpret_cast<void*>(&KraitSpatialAudioStreamEndUpdatingObjects));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioActivateObject",
                          reinterpret_cast<void*>(&KraitSpatialAudioActivateObject));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioObjectRelease",
                          reinterpret_cast<void*>(&KraitSpatialAudioObjectRelease));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioObjectSetPosition",
                          reinterpret_cast<void*>(&KraitSpatialAudioObjectSetPosition));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioObjectSetVolume",
                          reinterpret_cast<void*>(&KraitSpatialAudioObjectSetVolume));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioObjectSetEndOfStream",
                          reinterpret_cast<void*>(&KraitSpatialAudioObjectSetEndOfStream));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioObjectGetBuffer",
                          reinterpret_cast<void*>(&KraitSpatialAudioObjectGetBuffer));
    symbols.RegisterNamed("xaudio2_9.dll", "KraitSpatialAudioStreamRenderStereo",
                          reinterpret_cast<void*>(&KraitSpatialAudioStreamRenderStereo));

    symbols.RegisterAlias("d3d12_x.dll", "d3d12_xs.dll");
    symbols.RegisterAlias("d3d12.dll", "d3d12_xs.dll");
    symbols.RegisterAlias("xg_x.dll", "xg_xs.dll");
    symbols.RegisterAlias("xg.dll", "xg_xs.dll");
    symbols.RegisterAlias("dstorage_x.dll", "dstorage_xs.dll");
    symbols.RegisterAlias("dstorage.dll", "dstorage_xs.dll");
    symbols.RegisterAlias("dstoragecore.dll", "dstorage_xs.dll");
    symbols.RegisterAlias("xaudio2_x.dll", "xaudio2_9.dll");
    symbols.RegisterAlias("xaudio2_9redist.dll", "xaudio2_9.dll");
    symbols.RegisterAlias("xaudio2_8.dll", "xaudio2_9.dll");
    symbols.RegisterAlias("winpixeventruntime.dll", "pixevt.dll");
    symbols.RegisterAlias("gameinputredist.dll", "gameinput.dll");
    symbols.RegisterAlias("kernelbase.dll", "kernelx.dll");
    symbols.RegisterAlias("kernel32.dll", "kernelx.dll");
}

} // namespace

int main(int argc, char** argv) {
    if (argc < 2) {
        std::cerr << "Usage: krait-host <pe32plus-exe>\n";
        return 1;
    }

    krait_kernelx_init_from_env();
    krait::InstallCrashHandler();

    krait::SymbolTable symbols;
    RegisterCoreSymbols(symbols);

    krait::LoadedPe image;
    std::string error;
    if (!krait::PeLoader::LoadFile(argv[1], symbols, image, error)) {
        krait::KraitLogger::Instance().Log(krait::LogChannel::Loader, krait::LogLevel::Error, error);
        return 2;
    }

    krait::SetCrashImageRange(reinterpret_cast<uint64_t>(image.mapped_base), image.image_size);

    krait::KraitLogger::Instance().Log(krait::LogChannel::Loader, krait::LogLevel::Info,
                                       std::string("executing PE32+ image subsystem=") +
                                           std::to_string(image.subsystem) +
                                           " resolved=" + std::to_string(image.resolved_import_count) +
                                           " delay=" + std::to_string(image.delay_import_count) +
                                           " pdata=" + std::to_string(image.exception_entry_count));

    const int32_t rc = krait::PeLoader::Execute(image);
    if (const char* report_path = std::getenv("KRAIT_IMPORT_REPORT")) {
        krait::PeLoader::WriteImportReport(image, report_path);
    }
    krait::PeLoader::LogMissingImportSummary(image);
    return rc;
}
