// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_KERNELX_HPP
#define KRAIT_KERNELX_HPP

#include <cstdint>

#include "krait_pe_abi.h"
#include "krait_unix_abi.h"

namespace krait {

class TopologyMapper {
  public:
    static constexpr uint32_t kConsoleTitleCores = 7u;
    static constexpr uint32_t kConsoleTitleThreads = 14u;

    static uint32_t HostLogicalCpuCount();
    static uint32_t ReportedLogicalCpuCount();
    static uint64_t MapGuestMaskToHostMask(uint64_t guest_mask, uint32_t host_cpus);
};

} // namespace krait

extern "C" {

KRAIT_DLLEXPORT void krait_kernelx_init_from_env(void);
KRAIT_DLLEXPORT void krait_kernelx_set_profile(uint32_t device_type);
KRAIT_DLLEXPORT void krait_kernelx_get_memory_budget(uint64_t* gpu_optimal_bytes, uint64_t* standard_bytes);
KRAIT_DLLEXPORT int32_t krait_kernelx_unix_call(uint32_t op, void* params);

KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t XSystemGetDeviceType(void);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint64_t KraitSetThreadAffinityMask(uint64_t guest_mask);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitQueryPerformanceCounter(int64_t* out);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitQueryPerformanceFrequency(int64_t* out);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitSleep(uint32_t milliseconds);

KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t KraitOrdinalPing(void);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitTestReport(uint64_t signature);

} // extern "C"

#endif // KRAIT_KERNELX_HPP
