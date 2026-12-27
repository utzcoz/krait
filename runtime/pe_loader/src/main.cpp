// SPDX-License-Identifier: GPL-3.0-only
#include <cstdlib>
#include <iostream>
#include <string>

#include "krait/kernelx.hpp"
#include "krait/log.hpp"
#include "krait/pe_loader.hpp"
#include "krait/telemetry.hpp"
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
