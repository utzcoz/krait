// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_TELEMETRY_HPP
#define KRAIT_TELEMETRY_HPP

#include <cstdint>
#include <string>

#include "krait_pe_abi.h"

namespace krait {

using PixLabelCallback = void (*)(int kind, const char* label, uint32_t color);

void PixSetLabelCallback(PixLabelCallback cb);
std::string PixCurrentBreadcrumb();
void ResetTelemetryCounters();
uint64_t EtwEventCount();
uint64_t PixMarkerCount();

} // namespace krait

extern "C" {

KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t EtwEventRegister(const void* provider_id, const void* enable_cb, void* ctx,
                                                       uint64_t* handle);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t EtwEventWrite(uint64_t handle, const void* descriptor, uint32_t count,
                                                    const void* data);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t EtwEventUnregister(uint64_t handle);

KRAIT_DLLEXPORT KRAIT_MS_ABI void PIXBeginEvent(void* cmd_list, uint32_t color, const char* format);
KRAIT_DLLEXPORT KRAIT_MS_ABI void PIXEndEvent(void* cmd_list);
KRAIT_DLLEXPORT KRAIT_MS_ABI void PIXSetMarker(void* cmd_list, uint32_t color, const char* format);

} // extern "C"

#endif // KRAIT_TELEMETRY_HPP
