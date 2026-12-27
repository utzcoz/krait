// SPDX-License-Identifier: GPL-3.0-only
#include "krait/kernelx.hpp"

#include <sched.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#include <atomic>
#include <cstdlib>
#include <string_view>

#include "krait/log.hpp"
#include "krait/xmem.hpp"

namespace krait {

namespace {

constexpr uint64_t kGiB = 1024ULL * 1024ULL * 1024ULL;
constexpr uint64_t kSeriesXGpuOptimal = 10ULL * kGiB;
constexpr uint64_t kSeriesXStandard = 6ULL * kGiB;
constexpr uint64_t kSeriesSGpuOptimal = 8ULL * kGiB;
constexpr uint64_t kSeriesSStandard = 2ULL * kGiB;
constexpr uint64_t kTestSignatureSeed = 0x4B52414954ULL;
constexpr uint32_t kOrdinalPingValue = 0x00424242u;

std::atomic<uint32_t> g_device_type{KRAIT_CONSOLE_DEVICE_SERIES_X};

} // namespace

uint32_t TopologyMapper::HostLogicalCpuCount() {
    const long count = ::sysconf(_SC_NPROCESSORS_ONLN);
    if (count <= 0) {
        return 1u;
    }
    return static_cast<uint32_t>(count);
}

uint32_t TopologyMapper::ReportedLogicalCpuCount() {
    const char* mode = std::getenv("KRAIT_TOPOLOGY");
    if (mode && std::string_view(mode) == "host") {
        return HostLogicalCpuCount();
    }
    return kConsoleTitleThreads;
}

uint64_t TopologyMapper::MapGuestMaskToHostMask(uint64_t guest_mask, uint32_t host_cpus) {
    if (host_cpus == 0 || guest_mask == 0) {
        return 0;
    }
    const uint32_t effective_host = host_cpus > 64u ? 64u : host_cpus;
    uint64_t host_mask = 0;
    for (uint32_t bit = 0; bit < kConsoleTitleThreads; ++bit) {
        if ((guest_mask & (1ULL << bit)) != 0) {
            const uint32_t mapped = bit % effective_host;
            host_mask |= (1ULL << mapped);
        }
    }
    if (host_mask == 0) {
        host_mask = 1ULL;
    }
    return host_mask;
}

} // namespace krait

extern "C" {

void krait_kernelx_init_from_env(void) {
    krait::KraitLogger::Instance().ConfigureFromEnv();
    const char* profile = std::getenv("KRAIT_PROFILE");
    if (profile && std::string_view(profile) == "series-s") {
        krait::g_device_type.store(KRAIT_CONSOLE_DEVICE_SERIES_S, std::memory_order_relaxed);
    } else {
        krait::g_device_type.store(KRAIT_CONSOLE_DEVICE_SERIES_X, std::memory_order_relaxed);
    }
    krait::KraitLogger::Instance().Log(
        krait::LogChannel::Kernelx,
        krait::LogLevel::Info,
        krait::g_device_type.load(std::memory_order_relaxed) == KRAIT_CONSOLE_DEVICE_SERIES_S
            ? "initialized with Series S hardware profile"
            : "initialized with Series X hardware profile");
}

void krait_kernelx_set_profile(uint32_t device_type) {
    if (device_type == KRAIT_CONSOLE_DEVICE_SERIES_S) {
        krait::g_device_type.store(KRAIT_CONSOLE_DEVICE_SERIES_S, std::memory_order_relaxed);
    } else {
        krait::g_device_type.store(KRAIT_CONSOLE_DEVICE_SERIES_X, std::memory_order_relaxed);
    }
}

void krait_kernelx_get_memory_budget(uint64_t* gpu_optimal_bytes, uint64_t* standard_bytes) {
    const uint32_t dev = krait::g_device_type.load(std::memory_order_relaxed);
    if (dev == KRAIT_CONSOLE_DEVICE_SERIES_S) {
        if (gpu_optimal_bytes) *gpu_optimal_bytes = krait::kSeriesSGpuOptimal;
        if (standard_bytes) *standard_bytes = krait::kSeriesSStandard;
    } else {
        if (gpu_optimal_bytes) *gpu_optimal_bytes = krait::kSeriesXGpuOptimal;
        if (standard_bytes) *standard_bytes = krait::kSeriesXStandard;
    }
}

int32_t krait_kernelx_unix_call(uint32_t op, void* params) {
    switch (op) {
        case KRAIT_KX_INIT:
            krait_kernelx_init_from_env();
            return KRAIT_STATUS_SUCCESS;

        case KRAIT_KX_UMA_REGISTER: {
            if (!params) return KRAIT_STATUS_INVALID_PARAMETER;
            auto* p = static_cast<krait_uma_register_params*>(params);
            if (p->abi_version != KRAIT_UNIX_ABI_VERSION) {
                p->out_status = KRAIT_STATUS_ABI_MISMATCH;
                return KRAIT_STATUS_ABI_MISMATCH;
            }
            krait::UmaRegion r{};
            r.base_va = p->base_va;
            r.size = p->size;
            r.page_size = p->page_size_bytes > 0 ? p->page_size_bytes : 4096u;
            r.win_protect = p->win_protect;
            r.flags = p->flags;
            const bool ok = krait::UmaRegionRegistry::Instance().Register(std::move(r));
            p->out_status = ok ? KRAIT_STATUS_SUCCESS : KRAIT_STATUS_INVALID_PARAMETER;
            return p->out_status;
        }

        case KRAIT_KX_UMA_UNREGISTER: {
            if (!params) return KRAIT_STATUS_INVALID_PARAMETER;
            auto* p = static_cast<krait_uma_range_params*>(params);
            if (p->abi_version != KRAIT_UNIX_ABI_VERSION) {
                p->out_status = KRAIT_STATUS_ABI_MISMATCH;
                return KRAIT_STATUS_ABI_MISMATCH;
            }
            const bool ok = krait::UmaRegionRegistry::Instance().Unregister(p->base_va);
            p->out_status = ok ? KRAIT_STATUS_SUCCESS : KRAIT_STATUS_NOT_FOUND;
            return p->out_status;
        }

        case KRAIT_KX_UMA_PROTECT: {
            if (!params) return KRAIT_STATUS_INVALID_PARAMETER;
            auto* p = static_cast<krait_uma_range_params*>(params);
            if (p->abi_version != KRAIT_UNIX_ABI_VERSION) {
                p->out_status = KRAIT_STATUS_ABI_MISMATCH;
                return KRAIT_STATUS_ABI_MISMATCH;
            }
            const bool ok = krait::UmaRegionRegistry::Instance().UpdateProtect(p->base_va, p->size, p->win_protect);
            p->out_status = ok ? KRAIT_STATUS_SUCCESS : KRAIT_STATUS_NOT_FOUND;
            return p->out_status;
        }

        case KRAIT_KX_UMA_QUERY: {
            if (!params) return KRAIT_STATUS_INVALID_PARAMETER;
            auto* p = static_cast<krait_uma_query_params*>(params);
            return XMemVirtualQuery(reinterpret_cast<const void*>(p->query_va), p);
        }

        case KRAIT_KX_UMA_PRE_KERNEL_IO: {
            if (!params) return KRAIT_STATUS_INVALID_PARAMETER;
            auto* p = static_cast<krait_uma_range_params*>(params);
            if (p->abi_version != KRAIT_UNIX_ABI_VERSION) {
                p->out_status = KRAIT_STATUS_ABI_MISMATCH;
                return KRAIT_STATUS_ABI_MISMATCH;
            }
            const bool ok = krait::UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(p->base_va, p->size);
            p->out_status = ok ? KRAIT_STATUS_SUCCESS : KRAIT_STATUS_NOT_FOUND;
            return p->out_status;
        }

        case KRAIT_KX_UFFD_ENABLE:
            return KRAIT_STATUS_NOT_SUPPORTED;

        default:
            return KRAIT_STATUS_INVALID_PARAMETER;
    }
}

KRAIT_MS_ABI uint32_t XSystemGetDeviceType(void) {
    return krait::g_device_type.load(std::memory_order_relaxed);
}

KRAIT_MS_ABI uint64_t KraitSetThreadAffinityMask(uint64_t guest_mask) {
    const uint32_t host_cpus = krait::TopologyMapper::HostLogicalCpuCount();
    const uint64_t host_mask = krait::TopologyMapper::MapGuestMaskToHostMask(guest_mask, host_cpus);
    cpu_set_t set;
    CPU_ZERO(&set);
    for (uint32_t cpu = 0; cpu < 64 && cpu < host_cpus; ++cpu) {
        if ((host_mask & (1ULL << cpu)) != 0) {
            CPU_SET(cpu, &set);
        }
    }
    ::sched_setaffinity(0, sizeof(set), &set);
    return host_mask;
}

KRAIT_MS_ABI int32_t KraitQueryPerformanceCounter(int64_t* out) {
    if (!out) {
        return 0;
    }
    struct timespec ts{};
    if (::clock_gettime(CLOCK_MONOTONIC_RAW, &ts) != 0) {
        return 0;
    }
    *out = static_cast<int64_t>(ts.tv_sec) * 1000000000LL + static_cast<int64_t>(ts.tv_nsec);
    return 1;
}

KRAIT_MS_ABI int32_t KraitQueryPerformanceFrequency(int64_t* out) {
    if (!out) {
        return 0;
    }
    *out = 1000000000LL;
    return 1;
}

KRAIT_MS_ABI void KraitSleep(uint32_t milliseconds) {
    struct timespec req{};
    req.tv_sec = static_cast<time_t>(milliseconds / 1000u);
    req.tv_nsec = static_cast<long>(milliseconds % 1000u) * 1000000L;
    ::nanosleep(&req, nullptr);
}

KRAIT_MS_ABI uint32_t KraitOrdinalPing(void) {
    return krait::kOrdinalPingValue;
}

KRAIT_MS_ABI int32_t KraitTestReport(uint64_t signature) {
    const uint64_t expected = static_cast<uint64_t>(XSystemGetDeviceType()) ^
                              krait::kTestSignatureSeed ^
                              static_cast<uint64_t>(krait::kOrdinalPingValue);
    if (signature == expected) {
        krait::KraitLogger::Instance().Log(
            krait::LogChannel::Kernelx, krait::LogLevel::Info, "KraitTestReport signature verified");
        return 0;
    }
    return 1;
}

} // extern "C"
