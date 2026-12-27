// SPDX-License-Identifier: GPL-3.0-only
#include <cassert>
#include <cstdint>
#include <cstdio>
#include <string>
#include <thread>
#include <vector>

#include "krait/kernelx.hpp"
#include "krait/log.hpp"
#include "krait/telemetry.hpp"
#include "krait/xmem.hpp"

int main() {
    auto& reg = krait::UmaRegionRegistry::Instance();
    reg.Clear();

    // Test XMemVirtualAlloc, dirty-page tracking, pre-kernel I/O, protect, query, and free.
    void* ptr = XMemVirtualAlloc(nullptr, 131072ULL, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
                                 KRAIT_PAGE_READWRITE | KRAIT_PAGE_GPU_COHERENT);
    assert(ptr != nullptr);
    assert(reg.RegionCount() == 1);
    assert(reg.TotalAllocatedBytes() == 131072ULL);

    const uint64_t base_va = reinterpret_cast<uint64_t>(ptr);
    krait_uma_query_params qp{};
    qp.abi_version = KRAIT_UNIX_ABI_VERSION;
    assert(XMemVirtualQuery(ptr, &qp) == KRAIT_STATUS_SUCCESS);
    assert(qp.out_found == 1);
    assert(qp.out_base_va == base_va);
    assert(qp.out_size == 131072ULL);
    assert(qp.out_page_size_bytes == 65536u);
    assert((qp.out_flags & KRAIT_UMA_MEM_GRAPHICS) != 0);
    assert((qp.out_flags & KRAIT_UMA_GPU_COHERENT) != 0);

    // Reject mismatched ABI version.
    krait_uma_query_params bad_qp{};
    bad_qp.abi_version = KRAIT_UNIX_ABI_VERSION + 99u;
    assert(krait_kernelx_unix_call(KRAIT_KX_UMA_QUERY, &bad_qp) == KRAIT_STATUS_ABI_MISMATCH);

    // Protect read-only, then verify MarkCpuRangeWritableBeforeKernelIo restores writeability and dirties pages.
    uint32_t old_prot = 0;
    assert(XMemVirtualProtect(ptr, 65536ULL, KRAIT_PAGE_READONLY, &old_prot) == 1);
    assert((old_prot & KRAIT_PAGE_READWRITE) != 0);

    krait_uma_range_params io_params{};
    io_params.abi_version = KRAIT_UNIX_ABI_VERSION;
    io_params.base_va = base_va;
    io_params.size = 65536ULL;
    assert(krait_kernelx_unix_call(KRAIT_KX_UMA_PRE_KERNEL_IO, &io_params) == KRAIT_STATUS_SUCCESS);

    auto* bytes = static_cast<uint8_t*>(ptr);
    bytes[0] = 0x5A;
    bytes[65535] = 0xA5;

    std::vector<krait::PageRange> dirty;
    reg.DrainDirtyRanges(base_va, dirty);
    assert(dirty.size() == 1);
    assert(dirty[0].offset == 0);
    assert(dirty[0].size == 65536ULL);

    dirty.clear();
    reg.DrainDirtyRanges(base_va, dirty);
    assert(dirty.empty());

    assert(XMemVirtualFree(ptr, 0, KRAIT_MEM_RELEASE) == 1);
    assert(reg.RegionCount() == 0);

    // Test hardware profile budgets.
    uint64_t gpu_opt = 0;
    uint64_t std_mem = 0;
    krait_kernelx_set_profile(KRAIT_CONSOLE_DEVICE_SERIES_X);
    assert(XSystemGetDeviceType() == KRAIT_CONSOLE_DEVICE_SERIES_X);
    krait_kernelx_get_memory_budget(&gpu_opt, &std_mem);
    assert(gpu_opt == 10ULL * 1024 * 1024 * 1024);
    assert(std_mem == 6ULL * 1024 * 1024 * 1024);

    krait_kernelx_set_profile(KRAIT_CONSOLE_DEVICE_SERIES_S);
    assert(XSystemGetDeviceType() == KRAIT_CONSOLE_DEVICE_SERIES_S);
    krait_kernelx_get_memory_budget(&gpu_opt, &std_mem);
    assert(gpu_opt == 8ULL * 1024 * 1024 * 1024);
    assert(std_mem == 2ULL * 1024 * 1024 * 1024);

    // Test Zen 2 topology mapping on large and small host counts.
    assert(krait::TopologyMapper::ReportedLogicalCpuCount() >= 1);
    assert(krait::TopologyMapper::MapGuestMaskToHostMask(0x3FFFULL, 32) == 0x3FFFULL);
    assert(krait::TopologyMapper::MapGuestMaskToHostMask(1ULL << 9, 8) == (1ULL << 1));
    assert(krait::TopologyMapper::MapGuestMaskToHostMask(0x3FFFULL, 4) == 0x0FULL);

    // Test QPC timers.
    int64_t freq = 0;
    int64_t t0 = 0;
    int64_t t1 = 0;
    assert(KraitQueryPerformanceFrequency(&freq) == 1 && freq == 1000000000LL);
    assert(KraitQueryPerformanceCounter(&t0) == 1);
    assert(KraitQueryPerformanceCounter(&t1) == 1);
    assert(t1 >= t0);

    // Test logger channel parsing and formatting.
    auto& logger = krait::KraitLogger::Instance();
    logger.Configure("kernelx=debug,uma=error", true);
    assert(logger.ShouldLog(krait::LogChannel::Kernelx, krait::LogLevel::Debug));
    assert(!logger.ShouldLog(krait::LogChannel::Kernelx, krait::LogLevel::Trace));
    assert(!logger.ShouldLog(krait::LogChannel::Uma, krait::LogLevel::Warn));
    const std::string line = logger.FormatLine(krait::LogChannel::Kernelx, krait::LogLevel::Info, "hello");
    assert(line.find("\"channel\":\"kernelx\"") != std::string::npos);

    // Test telemetry stubs and PIX breadcrumb stack.
    krait::ResetTelemetryCounters();
    uint64_t etw_handle = 0;
    assert(EtwEventRegister(nullptr, nullptr, nullptr, &etw_handle) == 0 && etw_handle > 0);
    assert(EtwEventWrite(etw_handle, nullptr, 0, nullptr) == 0);
    assert(EtwEventUnregister(etw_handle) == 0);
    assert(krait::EtwEventCount() == 1);

    PIXBeginEvent(nullptr, 0xFF0000u, "Frame");
    PIXBeginEvent(nullptr, 0x00FF00u, "ShadowPass");
    const std::string bc = krait::PixCurrentBreadcrumb();
    if (bc != "Frame / ShadowPass") {
        std::fprintf(stderr, "unexpected PIX breadcrumb: '%s'\n", bc.c_str());
        assert(bc == "Frame / ShadowPass");
    }
    std::string worker_bc;
    std::thread worker([&worker_bc]() {
        PIXBeginEvent(nullptr, 0x112233u, "WorkerPass");
        worker_bc = krait::PixCurrentBreadcrumb();
        PIXEndEvent(nullptr);
        assert(krait::PixCurrentBreadcrumb().empty());
    });
    worker.join();
    assert(worker_bc == "WorkerPass");
    assert(krait::PixCurrentBreadcrumb() == "Frame / ShadowPass");
    PIXEndEvent(nullptr);
    assert(krait::PixCurrentBreadcrumb() == "Frame");
    PIXSetMarker(nullptr, 0x0000FFu, "Flush");
    PIXEndEvent(nullptr);
    assert(krait::PixCurrentBreadcrumb().empty());
    assert(krait::PixMarkerCount() == 4);

    std::puts("kernelx_unit_test passed");
    return 0;
}
