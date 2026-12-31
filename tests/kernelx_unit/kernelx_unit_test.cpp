// SPDX-License-Identifier: GPL-3.0-only
#include "krait_test_assert.hpp"
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <pthread.h>
#include <string>
#include <sys/mman.h>
#include <thread>
#include <vector>

#include "krait/kernelx.hpp"
#include "krait/log.hpp"
#include "krait/telemetry.hpp"
#include "krait/xmem.hpp"

namespace {

struct FiberTestCtx {
    void* main_fiber = nullptr;
    int value = 0;
};

KRAIT_MS_ABI void TestFiberProc(void* param) {
    auto* ctx = static_cast<FiberTestCtx*>(param);
    KRAIT_CHECK(KraitGetFiberData() == ctx);
    ctx->value = 42;
    KraitSwitchToFiber(ctx->main_fiber);
}

struct WorkerFiberCtx {
    void* self_fiber = nullptr;
    bool self_delete = false;
    std::atomic<int>* done = nullptr;
};

KRAIT_MS_ABI void WorkerFiberProc(void* param) {
    auto* ctx = static_cast<WorkerFiberCtx*>(param);
    if (ctx->done) {
        ctx->done->fetch_add(1, std::memory_order_release);
    }
    if (ctx->self_delete) {
        KraitDeleteFiber(ctx->self_fiber);
    }
}

void* FiberWorkerThreadEntry(void* arg) {
    auto* ctx = static_cast<WorkerFiberCtx*>(arg);
    (void)KraitConvertThreadToFiber(nullptr);
    ctx->self_fiber = KraitCreateFiber(65536, &WorkerFiberProc, ctx);
    KRAIT_CHECK(ctx->self_fiber != nullptr);
    KraitSwitchToFiber(ctx->self_fiber);
    return nullptr;
}

} // namespace

int main() {
    auto& reg = krait::UmaRegionRegistry::Instance();
    reg.Clear();

    // Test XMemVirtualAlloc, dirty-page tracking, pre-kernel I/O, protect, query, and free.
    void* ptr = XMemVirtualAlloc(nullptr, 131072ULL, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
                                 KRAIT_PAGE_READWRITE | KRAIT_PAGE_GPU_COHERENT);
    KRAIT_CHECK(ptr != nullptr);
    KRAIT_CHECK(reg.RegionCount() == 1);
    KRAIT_CHECK(reg.TotalAllocatedBytes() == 131072ULL);

    const uint64_t base_va = reinterpret_cast<uint64_t>(ptr);
    krait_uma_query_params qp{};
    qp.abi_version = KRAIT_UNIX_ABI_VERSION;
    KRAIT_CHECK(XMemVirtualQuery(ptr, &qp) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(qp.out_found == 1);
    KRAIT_CHECK(qp.out_base_va == base_va);
    KRAIT_CHECK(qp.out_size == 131072ULL);
    KRAIT_CHECK(qp.out_page_size_bytes == 65536u);
    KRAIT_CHECK((qp.out_flags & KRAIT_UMA_MEM_GRAPHICS) != 0);
    KRAIT_CHECK((qp.out_flags & KRAIT_UMA_GPU_COHERENT) != 0);

    // Reject mismatched ABI version.
    krait_uma_query_params bad_qp{};
    bad_qp.abi_version = KRAIT_UNIX_ABI_VERSION + 99u;
    KRAIT_CHECK(krait_kernelx_unix_call(KRAIT_KX_UMA_QUERY, &bad_qp) == KRAIT_STATUS_ABI_MISMATCH);

    // Protect read-only, then verify MarkCpuRangeWritableBeforeKernelIo restores writeability and dirties pages.
    uint32_t old_prot = 0;
    KRAIT_CHECK(XMemVirtualProtect(ptr, 65536ULL, KRAIT_PAGE_READONLY, &old_prot) == 1);
    KRAIT_CHECK((old_prot & KRAIT_PAGE_READWRITE) != 0);

    krait_uma_range_params io_params{};
    io_params.abi_version = KRAIT_UNIX_ABI_VERSION;
    io_params.base_va = base_va;
    io_params.size = 65536ULL;
    KRAIT_CHECK(krait_kernelx_unix_call(KRAIT_KX_UMA_PRE_KERNEL_IO, &io_params) == KRAIT_STATUS_SUCCESS);

    auto* bytes = static_cast<uint8_t*>(ptr);
    bytes[0] = 0x5A;
    bytes[65535] = 0xA5;

    std::vector<krait::PageRange> dirty;
    reg.DrainDirtyRanges(base_va, dirty);
    KRAIT_CHECK(dirty.size() == 1);
    KRAIT_CHECK(dirty[0].offset == 0);
    KRAIT_CHECK(dirty[0].size == 65536ULL);

    dirty.clear();
    reg.DrainDirtyRanges(base_va, dirty);
    KRAIT_CHECK(dirty.empty());

    KRAIT_CHECK(XMemVirtualFree(ptr, 0, KRAIT_MEM_RELEASE) == 1);
    KRAIT_CHECK(reg.RegionCount() == 0);

    // Test hardware profile budgets.
    uint64_t gpu_opt = 0;
    uint64_t std_mem = 0;
    krait_kernelx_set_profile(KRAIT_CONSOLE_DEVICE_SERIES_X);
    KRAIT_CHECK(XSystemGetDeviceType() == KRAIT_CONSOLE_DEVICE_SERIES_X);
    krait_kernelx_get_memory_budget(&gpu_opt, &std_mem);
    KRAIT_CHECK(gpu_opt == 10ULL * 1024 * 1024 * 1024);
    KRAIT_CHECK(std_mem == 6ULL * 1024 * 1024 * 1024);

    krait_kernelx_set_profile(KRAIT_CONSOLE_DEVICE_SERIES_S);
    KRAIT_CHECK(XSystemGetDeviceType() == KRAIT_CONSOLE_DEVICE_SERIES_S);
    krait_kernelx_get_memory_budget(&gpu_opt, &std_mem);
    KRAIT_CHECK(gpu_opt == 8ULL * 1024 * 1024 * 1024);
    KRAIT_CHECK(std_mem == 2ULL * 1024 * 1024 * 1024);

    // Test Zen 2 topology mapping on large and small host counts.
    KRAIT_CHECK(krait::TopologyMapper::ReportedLogicalCpuCount() >= 1);
    KRAIT_CHECK(krait::TopologyMapper::MapGuestMaskToHostMask(0x3FFFULL, 32) == 0x3FFFULL);
    KRAIT_CHECK(krait::TopologyMapper::MapGuestMaskToHostMask(1ULL << 9, 8) == (1ULL << 1));
    KRAIT_CHECK(krait::TopologyMapper::MapGuestMaskToHostMask(0x3FFFULL, 4) == 0x0FULL);

    // Test QPC timers.
    int64_t freq = 0;
    int64_t t0 = 0;
    int64_t t1 = 0;
    KRAIT_CHECK(KraitQueryPerformanceFrequency(&freq) == 1 && freq == 1000000000LL);
    KRAIT_CHECK(KraitQueryPerformanceCounter(&t0) == 1);
    KRAIT_CHECK(KraitQueryPerformanceCounter(&t1) == 1);
    KRAIT_CHECK(t1 >= t0);

    // Test logger channel parsing and formatting.
    auto& logger = krait::KraitLogger::Instance();
    logger.Configure("kernelx=debug,uma=error", true);
    KRAIT_CHECK(logger.ShouldLog(krait::LogChannel::Kernelx, krait::LogLevel::Debug));
    KRAIT_CHECK(!logger.ShouldLog(krait::LogChannel::Kernelx, krait::LogLevel::Trace));
    KRAIT_CHECK(!logger.ShouldLog(krait::LogChannel::Uma, krait::LogLevel::Warn));
    const std::string line = logger.FormatLine(krait::LogChannel::Kernelx, krait::LogLevel::Info, "hello");
    KRAIT_CHECK(line.find("\"channel\":\"kernelx\"") != std::string::npos);

    // Test telemetry stubs and PIX breadcrumb stack.
    krait::ResetTelemetryCounters();
    uint64_t etw_handle = 0;
    KRAIT_CHECK(EtwEventRegister(nullptr, nullptr, nullptr, &etw_handle) == 0 && etw_handle > 0);
    KRAIT_CHECK(EtwEventWrite(etw_handle, nullptr, 0, nullptr) == 0);
    KRAIT_CHECK(EtwEventUnregister(etw_handle) == 0);
    KRAIT_CHECK(krait::EtwEventCount() == 1);

    PIXBeginEvent(nullptr, 0xFF0000u, "Frame");
    const std::string bc_frame = krait::PixCurrentBreadcrumb();
    if (bc_frame != "Frame") {
        std::fprintf(stderr, "unexpected PIX breadcrumb after Frame (len=%zu markers=%llu): '%s'\n", bc_frame.size(),
                     static_cast<unsigned long long>(krait::PixMarkerCount()), bc_frame.c_str());
        KRAIT_CHECK(bc_frame == "Frame");
    }
    PIXBeginEvent(nullptr, 0x00FF00u, "ShadowPass");
    const std::string bc = krait::PixCurrentBreadcrumb();
    if (bc != "Frame / ShadowPass") {
        std::fprintf(stderr, "unexpected PIX breadcrumb (len=%zu markers=%llu): '%s'\n", bc.size(),
                     static_cast<unsigned long long>(krait::PixMarkerCount()), bc.c_str());
        KRAIT_CHECK(bc == "Frame / ShadowPass");
    }
    std::string worker_bc;
    std::thread worker([&worker_bc]() {
        PIXBeginEvent(nullptr, 0x112233u, "WorkerPass");
        worker_bc = krait::PixCurrentBreadcrumb();
        PIXEndEvent(nullptr);
        KRAIT_CHECK(krait::PixCurrentBreadcrumb().empty());
    });
    worker.join();
    KRAIT_CHECK(worker_bc == "WorkerPass");
    KRAIT_CHECK(krait::PixCurrentBreadcrumb() == "Frame / ShadowPass");
    PIXEndEvent(nullptr);
    KRAIT_CHECK(krait::PixCurrentBreadcrumb() == "Frame");
    PIXSetMarker(nullptr, 0x0000FFu, "Flush");
    PIXEndEvent(nullptr);
    KRAIT_CHECK(krait::PixCurrentBreadcrumb().empty());
    KRAIT_CHECK(krait::PixMarkerCount() == 4);

    // Test 2 MiB large pages and write-combine UMA flags.
    void* lp = XMemVirtualAlloc(nullptr, 4096ULL,
                                KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS | KRAIT_MEM_LARGE_PAGES,
                                KRAIT_PAGE_READWRITE | KRAIT_PAGE_WRITECOMBINE);
    KRAIT_CHECK(lp != nullptr);
    krait_uma_query_params lp_qp{};
    lp_qp.abi_version = KRAIT_UNIX_ABI_VERSION;
    KRAIT_CHECK(XMemVirtualQuery(lp, &lp_qp) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(lp_qp.out_page_size_bytes == 2097152u);
    KRAIT_CHECK(lp_qp.out_size == 2097152u);
    KRAIT_CHECK((lp_qp.out_flags & KRAIT_UMA_PAGE_2M) != 0);
    KRAIT_CHECK((lp_qp.out_flags & KRAIT_UMA_WRITE_COMBINE) != 0);
    KRAIT_CHECK(XMemVirtualFree(lp, 0, KRAIT_MEM_RELEASE) == 1);

    // Test ERA-compatible KraitVirtualAlloc / KraitVirtualFree.
    void* era = KraitVirtualAlloc(nullptr, 4096ULL, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
                                  KRAIT_PAGE_READWRITE);
    KRAIT_CHECK(era != nullptr);
    KRAIT_CHECK(KraitVirtualFree(era, 0, KRAIT_MEM_RELEASE) == 1);

    // Test KRAIT_KX_UFFD_ENABLE probe returns a valid status code.
    const int32_t uffd_rc = krait_kernelx_unix_call(KRAIT_KX_UFFD_ENABLE, nullptr);
    KRAIT_CHECK(uffd_rc == KRAIT_STATUS_SUCCESS || uffd_rc == KRAIT_STATUS_NOT_SUPPORTED);

    // Test system info, logical processor relations, and ideal processor mapping.
    krait_kernelx_set_profile(KRAIT_CONSOLE_DEVICE_SERIES_X);
    KraitSystemInfo si{};
    KRAIT_CHECK(KraitGetSystemInfo(&si) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(si.processor_count == 14u && si.physical_core_count == 7u);
    KRAIT_CHECK(si.gpu_optimal_bytes == 10ULL * 1024 * 1024 * 1024);
    uint32_t rel_count = 0;
    KRAIT_CHECK(KraitGetLogicalProcessorInformationEx(nullptr, 0, &rel_count) == KRAIT_STATUS_NO_MEMORY);
    KRAIT_CHECK(rel_count > 7u);
    std::vector<KraitProcessorRelation> rels(rel_count);
    KRAIT_CHECK(KraitGetLogicalProcessorInformationEx(rels.data(), rel_count, &rel_count) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(rels[0].kind == KRAIT_RELATION_PROCESSOR_CORE);
    KRAIT_CHECK(KraitSetThreadIdealProcessor(9) < krait::TopologyMapper::HostLogicalCpuCount());

    // Test futex-backed WaitOnAddress / WakeByAddressSingle.
    std::atomic<uint32_t> word{0};
    std::thread waker([&word]() {
        KraitSleep(10);
        word.store(1, std::memory_order_release);
        KraitWakeByAddressSingle(&word);
    });
    uint32_t expected = 0;
    KRAIT_CHECK(KraitWaitOnAddress(&word, &expected, sizeof(expected), 1000) == 1);
    waker.join();
    KRAIT_CHECK(word.load() == 1);

    // Test POSIX ucontext fibers.
    FiberTestCtx fctx{};
    fctx.main_fiber = KraitConvertThreadToFiber(&fctx);
    KRAIT_CHECK(fctx.main_fiber != nullptr && KraitGetFiberData() == &fctx);
    void* child = KraitCreateFiber(65536, &TestFiberProc, &fctx);
    KRAIT_CHECK(child != nullptr);
    KraitSwitchToFiber(child);
    KRAIT_CHECK(fctx.value == 42);
    KraitDeleteFiber(child);
    KraitDeleteFiber(fctx.main_fiber);

    // Test case-insensitive drive path mapping and log file mirroring.
    const auto tmp_dir = std::filesystem::temp_directory_path() / "krait_kx_path_test";
    std::filesystem::remove_all(tmp_dir);
    std::filesystem::create_directories(tmp_dir / "Data" / "SubDir");
    {
        std::ofstream f(tmp_dir / "Data" / "SubDir" / "Asset.Bin");
        f << "ok";
    }
    ::setenv("KRAIT_GAME_DIR", tmp_dir.c_str(), 1);
    char host_buf[512]{};
    KRAIT_CHECK(KraitResolveGamePath("G:\\data\\subdir\\asset.bin", host_buf, sizeof(host_buf)) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(std::filesystem::exists(host_buf));

    const auto log_path = tmp_dir / "session.log";
    KRAIT_CHECK(logger.SetLogFile(log_path.string()));
    logger.Configure("kernelx=info", true);
    logger.Log(krait::LogChannel::Kernelx, krait::LogLevel::Info, "file-mirror-test");
    KRAIT_CHECK(logger.SetLogFile(""));
    std::ifstream lf(log_path);
    std::string log_content((std::istreambuf_iterator<char>(lf)), std::istreambuf_iterator<char>());
    KRAIT_CHECK(log_content.find("file-mirror-test") != std::string::npos);

    // Regression: path traversal rejection and normalized internal "..".
    KRAIT_CHECK(KraitResolveGamePath("G:\\..\\..\\etc\\passwd", host_buf, sizeof(host_buf)) ==
                KRAIT_STATUS_INVALID_PARAMETER);
    KRAIT_CHECK(KraitResolveGamePath("G:\\Data\\..\\..\\escape", host_buf, sizeof(host_buf)) ==
                KRAIT_STATUS_INVALID_PARAMETER);
    KRAIT_CHECK(KraitResolveGamePath("G:\\Data\\SubDir\\..\\SubDir\\Asset.Bin", host_buf, sizeof(host_buf)) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(std::filesystem::exists(host_buf));
    std::filesystem::remove_all(tmp_dir);

    // Regression: KraitWaitOnAddress on 1-byte unaligned, 2-byte, 8-byte high-word mutation, and timeout.
    {
        uint8_t bytes4[4]{0xAA, 0x00, 0xBB, 0xCC};
        std::atomic_ref<uint8_t> b1(bytes4[1]);
        uint8_t cmp1 = 0;
        std::thread w1([&]() {
            KraitSleep(10);
            b1.store(1, std::memory_order_release);
            KraitWakeByAddressSingle(&bytes4[1]);
        });
        KRAIT_CHECK(KraitWaitOnAddress(&bytes4[1], &cmp1, 1, 1000) == 1);
        w1.join();
        KRAIT_CHECK(b1.load(std::memory_order_acquire) == 1);

        alignas(2) std::atomic<uint16_t> w16{0};
        uint16_t cmp16 = 0;
        std::thread w2([&]() {
            KraitSleep(10);
            w16.store(0x1234u, std::memory_order_release);
            KraitWakeByAddressAll(&w16);
        });
        KRAIT_CHECK(KraitWaitOnAddress(&w16, &cmp16, 2, 1000) == 1);
        w2.join();
        KRAIT_CHECK(w16.load(std::memory_order_acquire) == 0x1234u);

        alignas(8) std::atomic<uint64_t> w64{0x0000000100000000ULL};
        uint64_t cmp64 = 0x0000000100000000ULL;
        std::thread w3([&]() {
            KraitSleep(10);
            w64.store(0x0000000200000000ULL, std::memory_order_release);
            KraitWakeByAddressSingle(&w64);
        });
        KRAIT_CHECK(KraitWaitOnAddress(&w64, &cmp64, 8, 1000) == 1);
        w3.join();
        KRAIT_CHECK(w64.load(std::memory_order_acquire) == 0x0000000200000000ULL);

        std::atomic<uint32_t> never{7};
        uint32_t cmp_never = 7;
        KRAIT_CHECK(KraitWaitOnAddress(&never, &cmp_never, 4, 25) == 0);
    }

    // Regression: fiber self-delete and normal fiber return on pthread_create threads.
    {
        std::atomic<int> done{0};
        WorkerFiberCtx ret_ctx{nullptr, false, &done};
        WorkerFiberCtx del_ctx{nullptr, true, &done};
        pthread_t th1{};
        pthread_t th2{};
        KRAIT_CHECK(::pthread_create(&th1, nullptr, &FiberWorkerThreadEntry, &ret_ctx) == 0);
        KRAIT_CHECK(::pthread_create(&th2, nullptr, &FiberWorkerThreadEntry, &del_ctx) == 0);
        KRAIT_CHECK(::pthread_join(th1, nullptr) == 0);
        KRAIT_CHECK(::pthread_join(th2, nullptr) == 0);
        KRAIT_CHECK(done.load(std::memory_order_acquire) == 2);
    }

    // Regression: xmem overflow, OOB protect, WinProtectToPosix flags, non-owned pre-IO unprotect, concurrent free.
    {
        KRAIT_CHECK(XMemVirtualAlloc(nullptr, UINT64_MAX - 10u, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE,
                                     KRAIT_PAGE_READWRITE) == nullptr);
        KRAIT_CHECK(krait::WinProtectToPosix(KRAIT_PAGE_GUARD | KRAIT_PAGE_READWRITE) == PROT_NONE);
        KRAIT_CHECK(krait::WinProtectToPosix(KRAIT_PAGE_EXECUTE) == PROT_EXEC);
        KRAIT_CHECK(krait::WinProtectToPosix(KRAIT_PAGE_WRITECOPY) == (PROT_READ | PROT_WRITE));
        KRAIT_CHECK(krait::WinProtectToPosix(0xFFu) == PROT_NONE);

        void* p = XMemVirtualAlloc(nullptr, 65536ULL, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE, KRAIT_PAGE_READWRITE);
        KRAIT_CHECK(p != nullptr);
        KRAIT_CHECK(XMemVirtualProtect(p, 131072ULL, KRAIT_PAGE_READONLY, nullptr) == 0);

        std::atomic<int> freed_count{0};
        std::thread f1([&]() { freed_count.fetch_add(XMemVirtualFree(p, 0, KRAIT_MEM_RELEASE)); });
        std::thread f2([&]() { freed_count.fetch_add(XMemVirtualFree(p, 0, KRAIT_MEM_RELEASE)); });
        f1.join();
        f2.join();
        KRAIT_CHECK(freed_count.load() == 1);

        void* ext = ::mmap(nullptr, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        KRAIT_CHECK(ext != MAP_FAILED);
        krait::UmaRegion ext_reg{};
        ext_reg.base_va = reinterpret_cast<uint64_t>(ext);
        ext_reg.size = 4096;
        ext_reg.page_size = 4096;
        ext_reg.owned_mapping = false;
        KRAIT_CHECK(reg.Register(std::move(ext_reg)));
        KRAIT_CHECK(reg.MarkCpuRangeWritableBeforeKernelIo(reinterpret_cast<uint64_t>(ext), 4096));
        *static_cast<uint8_t*>(ext) = 0x42;
        KRAIT_CHECK(reg.Unregister(reinterpret_cast<uint64_t>(ext)));
        ::munmap(ext, 4096);
    }

    std::puts("kernelx_unit_test passed");
    return 0;
}
