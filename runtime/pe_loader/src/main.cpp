// SPDX-License-Identifier: GPL-3.0-only
#include <cstdlib>
#include <iostream>
#include <string>

#include "krait/gameinput.hpp"
#include "krait/kernelx.hpp"
#include "krait/log.hpp"
#include "krait/pe_loader.hpp"
#include "krait/telemetry.hpp"
#include "krait/xcurl.hpp"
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
    symbols.RegisterNamed("kernelx.dll", "KraitSetThreadAffinityMask", reinterpret_cast<void*>(&KraitSetThreadAffinityMask));
    symbols.RegisterNamed("kernelx.dll", "KraitQueryPerformanceCounter", reinterpret_cast<void*>(&KraitQueryPerformanceCounter));
    symbols.RegisterNamed("kernelx.dll", "KraitQueryPerformanceFrequency", reinterpret_cast<void*>(&KraitQueryPerformanceFrequency));
    symbols.RegisterNamed("kernelx.dll", "KraitSleep", reinterpret_cast<void*>(&KraitSleep));
    symbols.RegisterNamed("kernelx.dll", "KraitTestReport", reinterpret_cast<void*>(&KraitTestReport));
    symbols.RegisterOrdinal("kernelx.dll", 42, reinterpret_cast<void*>(&KraitOrdinalPing));

    symbols.RegisterNamed("xmem.dll", "XMemVirtualAlloc", reinterpret_cast<void*>(&XMemVirtualAlloc));
    symbols.RegisterNamed("xmem.dll", "XMemVirtualFree", reinterpret_cast<void*>(&XMemVirtualFree));
    symbols.RegisterNamed("xmem.dll", "XMemVirtualProtect", reinterpret_cast<void*>(&XMemVirtualProtect));
    symbols.RegisterNamed("xmem.dll", "XMemVirtualQuery", reinterpret_cast<void*>(&XMemVirtualQuery));
    symbols.RegisterNamed("xmem.dll", "XMemAlloc", reinterpret_cast<void*>(&XMemAlloc));
    symbols.RegisterNamed("xmem.dll", "XMemFree", reinterpret_cast<void*>(&XMemFree));

    symbols.RegisterNamed("etwplus.dll", "EtwEventRegister", reinterpret_cast<void*>(&EtwEventRegister));
    symbols.RegisterNamed("etwplus.dll", "EtwEventWrite", reinterpret_cast<void*>(&EtwEventWrite));
    symbols.RegisterNamed("etwplus.dll", "EtwEventUnregister", reinterpret_cast<void*>(&EtwEventUnregister));

    symbols.RegisterNamed("pixevt.dll", "PIXBeginEvent", reinterpret_cast<void*>(&PIXBeginEvent));
    symbols.RegisterNamed("pixevt.dll", "PIXEndEvent", reinterpret_cast<void*>(&PIXEndEvent));
    symbols.RegisterNamed("pixevt.dll", "PIXSetMarker", reinterpret_cast<void*>(&PIXSetMarker));

    symbols.RegisterNamed("xgameruntime.dll", "XGameRuntimeInitialize", reinterpret_cast<void*>(&XGameRuntimeInitialize));
    symbols.RegisterNamed("xgameruntime.dll", "XGameRuntimeUninitialize", reinterpret_cast<void*>(&XGameRuntimeUninitialize));
    symbols.RegisterNamed("xgameruntime.dll", "XTaskQueueCreate", reinterpret_cast<void*>(&XTaskQueueCreate));
    symbols.RegisterNamed("xgameruntime.dll", "XTaskQueueCloseHandle", reinterpret_cast<void*>(&XTaskQueueCloseHandle));
    symbols.RegisterNamed("xgameruntime.dll", "XTaskQueueSubmitCallback", reinterpret_cast<void*>(&XTaskQueueSubmitCallback));
    symbols.RegisterNamed("xgameruntime.dll", "XTaskQueueDispatch", reinterpret_cast<void*>(&XTaskQueueDispatch));
    symbols.RegisterNamed("xgameruntime.dll", "XAsyncGetStatus", reinterpret_cast<void*>(&XAsyncGetStatus));
    symbols.RegisterNamed("xgameruntime.dll", "XUserAddAsync", reinterpret_cast<void*>(&XUserAddAsync));
    symbols.RegisterNamed("xgameruntime.dll", "XUserAddResult", reinterpret_cast<void*>(&XUserAddResult));
    symbols.RegisterNamed("xgameruntime.dll", "XUserGetId", reinterpret_cast<void*>(&XUserGetId));
    symbols.RegisterNamed("xgameruntime.dll", "XUserGetGamertag", reinterpret_cast<void*>(&XUserGetGamertag));
    symbols.RegisterNamed("xgameruntime.dll", "XUserGetState", reinterpret_cast<void*>(&XUserGetState));
    symbols.RegisterNamed("xgameruntime.dll", "XUserCloseHandle", reinterpret_cast<void*>(&XUserCloseHandle));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveInitializeProvider", reinterpret_cast<void*>(&XGameSaveInitializeProvider));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveCloseProvider", reinterpret_cast<void*>(&XGameSaveCloseProvider));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveCreateContainer", reinterpret_cast<void*>(&XGameSaveCreateContainer));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveCloseContainer", reinterpret_cast<void*>(&XGameSaveCloseContainer));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveCreateUpdate", reinterpret_cast<void*>(&XGameSaveCreateUpdate));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveSubmitBlobWrite", reinterpret_cast<void*>(&XGameSaveSubmitBlobWrite));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveSubmitBlobDelete", reinterpret_cast<void*>(&XGameSaveSubmitBlobDelete));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveSubmitUpdate", reinterpret_cast<void*>(&XGameSaveSubmitUpdate));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveCloseUpdate", reinterpret_cast<void*>(&XGameSaveCloseUpdate));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveReadBlobData", reinterpret_cast<void*>(&XGameSaveReadBlobData));
    symbols.RegisterNamed("xgameruntime.dll", "XGameSaveGetRemainingQuota", reinterpret_cast<void*>(&XGameSaveGetRemainingQuota));
    symbols.RegisterNamed("xgameruntime.dll", "XStoreCreateContext", reinterpret_cast<void*>(&XStoreCreateContext));
    symbols.RegisterNamed("xgameruntime.dll", "XStoreCloseContext", reinterpret_cast<void*>(&XStoreCloseContext));
    symbols.RegisterNamed("xgameruntime.dll", "XStoreQueryGameLicenseAsync", reinterpret_cast<void*>(&XStoreQueryGameLicenseAsync));
    symbols.RegisterNamed("xgameruntime.dll", "XStoreQueryGameLicenseResult", reinterpret_cast<void*>(&XStoreQueryGameLicenseResult));
    symbols.RegisterNamed("xgameruntime.dll", "XNetworkingGetConnectivityHint", reinterpret_cast<void*>(&XNetworkingGetConnectivityHint));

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
    symbols.RegisterNamed("gameinput.dll", "GameInputGetCurrentGamepadReading", reinterpret_cast<void*>(&GameInputGetCurrentGamepadReading));
    symbols.RegisterNamed("gameinput.dll", "GameInputSetRumbleState", reinterpret_cast<void*>(&GameInputSetRumbleState));
    symbols.RegisterNamed("gameinput.dll", "GameInputRegisterDeviceCallback", reinterpret_cast<void*>(&GameInputRegisterDeviceCallback));
    symbols.RegisterNamed("gameinput.dll", "GameInputUnregisterDeviceCallback", reinterpret_cast<void*>(&GameInputUnregisterDeviceCallback));
    symbols.RegisterNamed("gameinput.dll", "GameInputEnumerateEvdevDevices", reinterpret_cast<void*>(&GameInputEnumerateEvdevDevices));
}

} // namespace

int main(int argc, char** argv) {
    if (argc < 2) {
        std::cerr << "Usage: krait-host <pe32plus-exe>\n";
        return 1;
    }

    krait_kernelx_init_from_env();

    krait::SymbolTable symbols;
    RegisterCoreSymbols(symbols);

    krait::LoadedPe image;
    std::string error;
    if (!krait::PeLoader::LoadFile(argv[1], symbols, image, error)) {
        krait::KraitLogger::Instance().Log(krait::LogChannel::Loader, krait::LogLevel::Error, error);
        return 2;
    }

    if (const char* report_path = std::getenv("KRAIT_IMPORT_REPORT")) {
        krait::PeLoader::WriteImportReport(image, report_path);
    }

    krait::KraitLogger::Instance().Log(
        krait::LogChannel::Loader,
        krait::LogLevel::Info,
        std::string("executing PE32+ image subsystem=") + std::to_string(image.subsystem));

    const int32_t rc = krait::PeLoader::Execute(image);
    return rc;
}
