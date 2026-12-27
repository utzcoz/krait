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

enum KraitRelationKind : uint32_t {
    KRAIT_RELATION_PROCESSOR_CORE = 0,
    KRAIT_RELATION_CACHE = 2,
    KRAIT_RELATION_PROCESSOR_PACKAGE = 3,
};

struct KraitSystemInfo {
    uint32_t processor_count;
    uint32_t physical_core_count;
    uint32_t page_size;
    uint32_t allocation_granularity;
    uint64_t gpu_optimal_bytes;
    uint64_t standard_bytes;
};

struct KraitProcessorRelation {
    uint32_t kind;
    uint32_t cache_level;
    uint64_t group_mask;
    uint64_t cache_size_bytes;
};

typedef KRAIT_MS_ABI void (*KraitFiberStartFn)(void* param);

KRAIT_DLLEXPORT void krait_kernelx_init_from_env(void);
KRAIT_DLLEXPORT void krait_kernelx_set_profile(uint32_t device_type);
KRAIT_DLLEXPORT void krait_kernelx_get_memory_budget(uint64_t* gpu_optimal_bytes, uint64_t* standard_bytes);
KRAIT_DLLEXPORT int32_t krait_kernelx_unix_call(uint32_t op, void* params);

KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t XSystemGetDeviceType(void);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint64_t KraitSetThreadAffinityMask(uint64_t guest_mask);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t KraitSetThreadIdealProcessor(uint32_t guest_cpu);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitGetSystemInfo(struct KraitSystemInfo* out_info);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitGetLogicalProcessorInformationEx(struct KraitProcessorRelation* out_entries,
                                                                           uint32_t max_entries, uint32_t* out_count);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitQueryPerformanceCounter(int64_t* out);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitQueryPerformanceFrequency(int64_t* out);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitSleep(uint32_t milliseconds);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitWaitOnAddress(volatile void* address, const void* compare_address,
                                                        uint64_t address_size, uint32_t timeout_ms);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitWakeByAddressSingle(void* address);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitWakeByAddressAll(void* address);

KRAIT_DLLEXPORT KRAIT_MS_ABI void* KraitConvertThreadToFiber(void* param);
KRAIT_DLLEXPORT KRAIT_MS_ABI void* KraitCreateFiber(uint64_t stack_size, KraitFiberStartFn start_fn, void* param);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitSwitchToFiber(void* fiber);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitDeleteFiber(void* fiber);
KRAIT_DLLEXPORT KRAIT_MS_ABI void* KraitGetFiberData(void);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitResolveGamePath(const char* guest_path, char* out_host_path,
                                                          uint64_t out_size);

KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t KraitOrdinalPing(void);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitTestReport(uint64_t signature);

} // extern "C"

#endif // KRAIT_KERNELX_HPP
