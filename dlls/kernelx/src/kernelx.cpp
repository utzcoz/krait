// SPDX-License-Identifier: GPL-3.0-only
#include "krait/kernelx.hpp"

#include <fcntl.h>
#include <linux/futex.h>
#include <linux/userfaultfd.h>
#include <pthread.h>
#include <sched.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <time.h>
#include <ucontext.h>
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <cctype>
#include <cerrno>
#include <chrono>
#include <climits>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <mutex>
#include <string>
#include <string_view>
#include <thread>
#include <unordered_map>
#include <vector>

#include "krait/log.hpp"
#include "krait/xmem.hpp"

namespace fs = std::filesystem;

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

constexpr size_t kMaxFiberStackBytes = 64u * 1024u * 1024u;
constexpr size_t kWaitBucketCount = 256u;

alignas(64) std::atomic<uint32_t> g_wait_buckets[kWaitBucketCount];

std::atomic<uint32_t>& WaitBucketFor(const void* addr) {
    const uintptr_t p = reinterpret_cast<uintptr_t>(addr);
    const size_t idx = ((p >> 2) ^ (p >> 10)) & (kWaitBucketCount - 1u);
    return g_wait_buckets[idx];
}

bool AddressMatchesAtomic(volatile void* address, const void* compare_address, size_t sz) {
    const uintptr_t a = reinterpret_cast<uintptr_t>(address);
    if (sz == 1u) {
        const uint8_t cur = __atomic_load_n(reinterpret_cast<const volatile uint8_t*>(address), __ATOMIC_ACQUIRE);
        uint8_t cmp = 0;
        std::memcpy(&cmp, compare_address, 1u);
        return cur == cmp;
    }
    if (sz == 2u && (a % 2u) == 0u) {
        const uint16_t cur = __atomic_load_n(reinterpret_cast<const volatile uint16_t*>(address), __ATOMIC_ACQUIRE);
        uint16_t cmp = 0;
        std::memcpy(&cmp, compare_address, 2u);
        return cur == cmp;
    }
    if (sz == 4u && (a % 4u) == 0u) {
        const uint32_t cur = __atomic_load_n(reinterpret_cast<const volatile uint32_t*>(address), __ATOMIC_ACQUIRE);
        uint32_t cmp = 0;
        std::memcpy(&cmp, compare_address, 4u);
        return cur == cmp;
    }
    if (sz == 8u && (a % 8u) == 0u) {
        const uint64_t cur = __atomic_load_n(reinterpret_cast<const volatile uint64_t*>(address), __ATOMIC_ACQUIRE);
        uint64_t cmp = 0;
        std::memcpy(&cmp, compare_address, 8u);
        return cur == cmp;
    }
    const auto* p = reinterpret_cast<const volatile uint8_t*>(address);
    const auto* c = static_cast<const uint8_t*>(compare_address);
    for (size_t i = 0; i < sz; ++i) {
        if (__atomic_load_n(p + i, __ATOMIC_ACQUIRE) != c[i]) {
            return false;
        }
    }
    return true;
}

struct FiberObj {
    ucontext_t ctx{};
    std::vector<uint8_t> stack;
    KraitFiberStartFn start_fn = nullptr;
    void* param = nullptr;
    bool is_thread_fiber = false;
};

struct ThreadFiberSlot {
    FiberObj* current = nullptr;
    FiberObj* thread_fiber = nullptr;
};

struct FiberState {
    std::mutex mutex;
    std::unordered_map<std::thread::id, ThreadFiberSlot> slots;
};

FiberState& GetFiberState() {
    static FiberState state;
    return state;
}

std::once_flag g_fiber_key_once;
pthread_key_t g_fiber_cleanup_key{};
bool g_fiber_key_ready = false;

void FiberThreadExitDtor(void* raw) {
    if (!raw) {
        return;
    }
    auto* fiber = static_cast<FiberObj*>(raw);
    if (fiber->is_thread_fiber) {
        {
            auto& st = GetFiberState();
            std::lock_guard<std::mutex> lock(st.mutex);
            st.slots.erase(std::this_thread::get_id());
        }
        delete fiber;
    }
}

bool EnsureFiberCleanupKey() {
    std::call_once(g_fiber_key_once, []() {
        g_fiber_key_ready = (::pthread_key_create(&g_fiber_cleanup_key, &FiberThreadExitDtor) == 0);
    });
    return g_fiber_key_ready;
}

FiberObj* GetCurrentFiber() {
    auto& st = GetFiberState();
    std::lock_guard<std::mutex> lock(st.mutex);
    auto it = st.slots.find(std::this_thread::get_id());
    return it == st.slots.end() ? nullptr : it->second.current;
}

void SetCurrentFiber(FiberObj* fiber) {
    auto& st = GetFiberState();
    std::lock_guard<std::mutex> lock(st.mutex);
    const std::thread::id tid = std::this_thread::get_id();
    if (fiber) {
        auto it = st.slots.find(tid);
        if (it != st.slots.end()) {
            it->second.current = fiber;
        } else {
            st.slots.emplace(tid, ThreadFiberSlot{fiber, nullptr});
        }
    } else {
        st.slots.erase(tid);
    }
}

void FiberOsStackExitTrampoline(uint32_t lo, uint32_t hi) {
    const uintptr_t ptr_val = static_cast<uintptr_t>(lo) | (static_cast<uintptr_t>(hi) << 32);
    auto* fiber = reinterpret_cast<FiberObj*>(ptr_val);
    delete fiber;
    ::pthread_exit(nullptr);
}

[[noreturn]] void ExitCurrentCreatedFiber(FiberObj* fiber) {
    ThreadFiberSlot slot{};
    {
        auto& st = GetFiberState();
        std::lock_guard<std::mutex> lock(st.mutex);
        auto it = st.slots.find(std::this_thread::get_id());
        if (it != st.slots.end()) {
            slot = it->second;
            st.slots.erase(it);
        }
    }
    if (EnsureFiberCleanupKey()) {
        ::pthread_setspecific(g_fiber_cleanup_key, nullptr);
    }

    uintptr_t os_rsp = 0;
    if (slot.thread_fiber && slot.thread_fiber != fiber) {
#if defined(__x86_64__)
        os_rsp = static_cast<uintptr_t>(slot.thread_fiber->ctx.uc_mcontext.gregs[REG_RSP]);
#endif
        delete slot.thread_fiber;
    }

    constexpr size_t kTrampSize = 65536u;
    pthread_attr_t attr{};
    if (::pthread_getattr_np(::pthread_self(), &attr) == 0) {
        void* stackaddr = nullptr;
        size_t stacksize = 0;
        const bool ok = (::pthread_attr_getstack(&attr, &stackaddr, &stacksize) == 0);
        ::pthread_attr_destroy(&attr);
        if (ok && stackaddr && stacksize >= kTrampSize) {
            const uintptr_t stack_lo = reinterpret_cast<uintptr_t>(stackaddr);
            const uintptr_t stack_hi = stack_lo + stacksize;
            uintptr_t tramp_sp = stack_lo;
            if (os_rsp != 0 && os_rsp >= stack_lo + kTrampSize + 4096u && os_rsp <= stack_hi) {
                tramp_sp = ((os_rsp - 4096u) & ~static_cast<uintptr_t>(15u)) - kTrampSize;
            }
            ucontext_t exit_ctx{};
            if (::getcontext(&exit_ctx) == 0) {
                exit_ctx.uc_stack.ss_sp = reinterpret_cast<void*>(tramp_sp);
                exit_ctx.uc_stack.ss_size = kTrampSize;
                exit_ctx.uc_link = nullptr;
                const uintptr_t ptr_val = reinterpret_cast<uintptr_t>(fiber);
                const uint32_t lo = static_cast<uint32_t>(ptr_val & 0xFFFFFFFFu);
                const uint32_t hi = static_cast<uint32_t>((ptr_val >> 32) & 0xFFFFFFFFu);
                ::makecontext(&exit_ctx, reinterpret_cast<void (*)()>(&FiberOsStackExitTrampoline), 2, lo, hi);
                ::setcontext(&exit_ctx);
            }
        }
    }
    ::pthread_exit(nullptr);
}

void FiberEntryTrampoline(uint32_t lo, uint32_t hi) {
    const uintptr_t ptr_val = static_cast<uintptr_t>(lo) | (static_cast<uintptr_t>(hi) << 32);
    auto* fiber = reinterpret_cast<FiberObj*>(ptr_val);
    if (fiber && fiber->start_fn) {
        fiber->start_fn(fiber->param);
    }
    ExitCurrentCreatedFiber(fiber);
}

bool EqualsIgnoreCase(std::string_view a, std::string_view b) {
    if (a.size() != b.size()) {
        return false;
    }
    for (size_t i = 0; i < a.size(); ++i) {
        if (std::tolower(static_cast<unsigned char>(a[i])) != std::tolower(static_cast<unsigned char>(b[i]))) {
            return false;
        }
    }
    return true;
}

bool ResolveCaseInsensitive(const fs::path& root, std::string_view rel, std::string& out_resolved) {
    std::vector<std::string_view> stack;
    size_t pos = 0;
    while (pos < rel.size()) {
        while (pos < rel.size() && (rel[pos] == '\\' || rel[pos] == '/')) {
            ++pos;
        }
        if (pos >= rel.size()) {
            break;
        }
        size_t end = pos;
        while (end < rel.size() && rel[end] != '\\' && rel[end] != '/') {
            ++end;
        }
        const std::string_view seg = rel.substr(pos, end - pos);
        pos = end;
        if (seg == ".") {
            continue;
        }
        if (seg == "..") {
            if (stack.empty()) {
                return false;
            }
            stack.pop_back();
            continue;
        }
        if (seg.find(':') != std::string_view::npos) {
            return false;
        }
        stack.push_back(seg);
    }

    fs::path current = root;
    for (std::string_view seg : stack) {
        fs::path exact = current / std::string(seg);
        std::error_code ec;
        if (fs::exists(exact, ec)) {
            current = std::move(exact);
            continue;
        }
        bool matched = false;
        if (fs::is_directory(current, ec)) {
            for (const auto& entry : fs::directory_iterator(current, ec)) {
                const std::string name = entry.path().filename().string();
                if (EqualsIgnoreCase(name, seg)) {
                    current = entry.path();
                    matched = true;
                    break;
                }
            }
        }
        if (!matched) {
            current /= std::string(seg);
        }
    }
    out_resolved = current.string();
    return true;
}

[[gnu::noinline]] int32_t ProbeUserfaultfd() {
#ifdef UFFD_USER_MODE_ONLY
    const long fd = ::syscall(__NR_userfaultfd, O_CLOEXEC | O_NONBLOCK | UFFD_USER_MODE_ONLY);
#else
    const long fd = ::syscall(__NR_userfaultfd, O_CLOEXEC | O_NONBLOCK);
#endif
    if (fd < 0) {
        return KRAIT_STATUS_NOT_SUPPORTED;
    }
    ::close(static_cast<int>(fd));
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] int32_t ResolveGamePathImpl(const char* guest_path, char* out_host_path, uint64_t out_size) {
    if (!guest_path || !out_host_path || out_size == 0) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::string_view sv(guest_path);
    if (sv.size() < 2 || sv[1] != ':') {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const char drive = static_cast<char>(std::toupper(static_cast<unsigned char>(sv[0])));
    const char* env_root = nullptr;
    if (drive == 'G') {
        env_root = std::getenv("KRAIT_GAME_DIR");
    } else if (drive == 'T') {
        env_root = std::getenv("KRAIT_TEMP_DIR");
    } else if (drive == 'D') {
        env_root = std::getenv("KRAIT_SAVE_DIR");
    } else {
        return KRAIT_STATUS_NOT_FOUND;
    }
    if (!env_root || env_root[0] == '\0') {
        return KRAIT_STATUS_NOT_FOUND;
    }
    std::string_view rel = sv.substr(2);
    std::string resolved;
    if (!ResolveCaseInsensitive(fs::path(env_root), rel, resolved)) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    if (resolved.size() + 1 > out_size) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    std::memcpy(out_host_path, resolved.c_str(), resolved.size() + 1);
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] void* ConvertThreadToFiberImpl(void* param) {
    if (auto* existing = GetCurrentFiber()) {
        existing->param = param;
        return existing;
    }
    auto* fiber = new FiberObj();
    fiber->param = param;
    fiber->is_thread_fiber = true;
    {
        auto& st = GetFiberState();
        std::lock_guard<std::mutex> lock(st.mutex);
        st.slots[std::this_thread::get_id()] = ThreadFiberSlot{fiber, fiber};
    }
    if (EnsureFiberCleanupKey()) {
        ::pthread_setspecific(g_fiber_cleanup_key, fiber);
    }
    return fiber;
}

[[gnu::noinline]] void* CreateFiberImpl(uint64_t stack_size, KraitFiberStartFn start_fn, void* param) {
    if (!start_fn || stack_size > kMaxFiberStackBytes) {
        return nullptr;
    }
    const size_t sz = std::max<size_t>(static_cast<size_t>(stack_size), 65536u);
    auto* fiber = new FiberObj();
    fiber->stack.resize(sz);
    fiber->start_fn = start_fn;
    fiber->param = param;
    if (::getcontext(&fiber->ctx) != 0) {
        delete fiber;
        return nullptr;
    }
    fiber->ctx.uc_stack.ss_sp = fiber->stack.data();
    fiber->ctx.uc_stack.ss_size = fiber->stack.size();
    fiber->ctx.uc_link = nullptr;
    const uintptr_t ptr_val = reinterpret_cast<uintptr_t>(fiber);
    const uint32_t lo = static_cast<uint32_t>(ptr_val & 0xFFFFFFFFu);
    const uint32_t hi = static_cast<uint32_t>((ptr_val >> 32) & 0xFFFFFFFFu);
    ::makecontext(&fiber->ctx, reinterpret_cast<void (*)()>(&FiberEntryTrampoline), 2, lo, hi);
    return fiber;
}

[[gnu::noinline]] void SwitchToFiberImpl(void* target_raw) {
    auto* target = static_cast<FiberObj*>(target_raw);
    auto* current = GetCurrentFiber();
    if (!target || !current || target == current) {
        return;
    }
    SetCurrentFiber(target);
    ::swapcontext(&current->ctx, &target->ctx);
}

[[gnu::noinline]] void DeleteFiberImpl(void* fiber_raw) {
    auto* fiber = static_cast<FiberObj*>(fiber_raw);
    if (!fiber) {
        return;
    }
    if (GetCurrentFiber() == fiber) {
        if (fiber->is_thread_fiber) {
            if (EnsureFiberCleanupKey()) {
                ::pthread_setspecific(g_fiber_cleanup_key, nullptr);
            }
            {
                auto& st = GetFiberState();
                std::lock_guard<std::mutex> lock(st.mutex);
                st.slots.erase(std::this_thread::get_id());
            }
            delete fiber;
            return;
        }
        ExitCurrentCreatedFiber(fiber);
    }
    if (fiber->is_thread_fiber && EnsureFiberCleanupKey()) {
        auto& st = GetFiberState();
        std::lock_guard<std::mutex> lock(st.mutex);
        auto it = st.slots.find(std::this_thread::get_id());
        if (it != st.slots.end() && it->second.thread_fiber == fiber) {
            it->second.thread_fiber = nullptr;
            ::pthread_setspecific(g_fiber_cleanup_key, nullptr);
        }
    }
    delete fiber;
}

[[gnu::noinline]] void* GetFiberDataImpl() {
    auto* fiber = GetCurrentFiber();
    return fiber ? fiber->param : nullptr;
}

[[gnu::noinline]] int32_t GetLogicalProcessorInfoImpl(KraitProcessorRelation* out_entries, uint32_t max_entries,
                                                      uint32_t* out_count) {
    if (!out_count) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const uint32_t logical = TopologyMapper::ReportedLogicalCpuCount();
    const uint32_t cores = std::max(1u, (logical + 1u) / 2u);
    const uint64_t all_mask = (logical >= 64u) ? ~0ULL : ((1ULL << logical) - 1ULL);

    std::vector<KraitProcessorRelation> entries;
    entries.reserve(cores + 1 + cores * 2 + 1);
    for (uint32_t c = 0; c < cores; ++c) {
        const uint32_t t0 = c * 2u;
        const uint32_t t1 = c * 2u + 1u;
        uint64_t mask = (t0 < 64u) ? (1ULL << t0) : 0ULL;
        if (t1 < logical && t1 < 64u) {
            mask |= (1ULL << t1);
        }
        entries.push_back(KraitProcessorRelation{KRAIT_RELATION_PROCESSOR_CORE, 0u, mask, 0u});
        entries.push_back(KraitProcessorRelation{KRAIT_RELATION_CACHE, 1u, mask, 32u * 1024u});
        entries.push_back(KraitProcessorRelation{KRAIT_RELATION_CACHE, 2u, mask, 512u * 1024u});
    }
    entries.push_back(KraitProcessorRelation{KRAIT_RELATION_CACHE, 3u, all_mask, 4u * 1024u * 1024u});
    entries.push_back(KraitProcessorRelation{KRAIT_RELATION_PROCESSOR_PACKAGE, 0u, all_mask, 0u});

    *out_count = static_cast<uint32_t>(entries.size());
    if (!out_entries || max_entries < entries.size()) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    std::memcpy(out_entries, entries.data(), entries.size() * sizeof(KraitProcessorRelation));
    return KRAIT_STATUS_SUCCESS;
}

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
    const uint32_t guest_cpus = std::min<uint32_t>(ReportedLogicalCpuCount(), 64u);
    uint64_t host_mask = 0;
    for (uint32_t bit = 0; bit < guest_cpus; ++bit) {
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
    krait::KraitLogger::Instance().Log(krait::LogChannel::Kernelx, krait::LogLevel::Info,
                                       krait::g_device_type.load(std::memory_order_relaxed) ==
                                               KRAIT_CONSOLE_DEVICE_SERIES_S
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
        if (gpu_optimal_bytes)
            *gpu_optimal_bytes = krait::kSeriesSGpuOptimal;
        if (standard_bytes)
            *standard_bytes = krait::kSeriesSStandard;
    } else {
        if (gpu_optimal_bytes)
            *gpu_optimal_bytes = krait::kSeriesXGpuOptimal;
        if (standard_bytes)
            *standard_bytes = krait::kSeriesXStandard;
    }
}

int32_t krait_kernelx_unix_call(uint32_t op, void* params) {
    switch (op) {
    case KRAIT_KX_INIT:
        krait_kernelx_init_from_env();
        return KRAIT_STATUS_SUCCESS;

    case KRAIT_KX_UMA_REGISTER: {
        if (!params)
            return KRAIT_STATUS_INVALID_PARAMETER;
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
        if (!params)
            return KRAIT_STATUS_INVALID_PARAMETER;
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
        if (!params)
            return KRAIT_STATUS_INVALID_PARAMETER;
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
        if (!params)
            return KRAIT_STATUS_INVALID_PARAMETER;
        auto* p = static_cast<krait_uma_query_params*>(params);
        return XMemVirtualQuery(reinterpret_cast<const void*>(p->query_va), p);
    }

    case KRAIT_KX_UMA_PRE_KERNEL_IO: {
        if (!params)
            return KRAIT_STATUS_INVALID_PARAMETER;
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
        return krait::ProbeUserfaultfd();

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

KRAIT_MS_ABI uint32_t KraitSetThreadIdealProcessor(uint32_t guest_cpu) {
    const uint32_t host_cpus = krait::TopologyMapper::HostLogicalCpuCount();
    const uint32_t mapped = guest_cpu % host_cpus;
    cpu_set_t set;
    CPU_ZERO(&set);
    CPU_SET(mapped, &set);
    ::sched_setaffinity(0, sizeof(set), &set);
    return mapped;
}

KRAIT_MS_ABI int32_t KraitGetSystemInfo(struct KraitSystemInfo* out_info) {
    if (!out_info) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    const uint32_t logical = krait::TopologyMapper::ReportedLogicalCpuCount();
    out_info->processor_count = logical;
    out_info->physical_core_count = std::max(1u, (logical + 1u) / 2u);
    out_info->page_size = static_cast<uint32_t>(::sysconf(_SC_PAGESIZE));
    out_info->allocation_granularity = 65536u;
    krait_kernelx_get_memory_budget(&out_info->gpu_optimal_bytes, &out_info->standard_bytes);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t KraitGetLogicalProcessorInformationEx(struct KraitProcessorRelation* out_entries,
                                                           uint32_t max_entries, uint32_t* out_count) {
    return krait::GetLogicalProcessorInfoImpl(out_entries, max_entries, out_count);
}

KRAIT_MS_ABI int32_t KraitQueryPerformanceCounter(int64_t* out) {
    if (!out) {
        return 0;
    }
    timespec ts{};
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
    timespec req{};
    req.tv_sec = static_cast<time_t>(milliseconds / 1000u);
    req.tv_nsec = static_cast<long>(milliseconds % 1000u) * 1000000L;
    ::nanosleep(&req, nullptr);
}

KRAIT_MS_ABI int32_t KraitWaitOnAddress(volatile void* address, const void* compare_address, uint64_t address_size,
                                        uint32_t timeout_ms) {
    if (!address || !compare_address ||
        (address_size != 1 && address_size != 2 && address_size != 4 && address_size != 8)) {
        return 0;
    }
    const size_t sz = static_cast<size_t>(address_size);
    std::atomic<uint32_t>& bucket = krait::WaitBucketFor(const_cast<const void*>(address));
    const uint32_t seq = bucket.load(std::memory_order_acquire);
    std::atomic_thread_fence(std::memory_order_seq_cst);
    if (!krait::AddressMatchesAtomic(address, compare_address, sz)) {
        return 1;
    }

    const bool infinite = (timeout_ms == 0xFFFFFFFFu);
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(infinite ? 0u : timeout_ms);
    for (;;) {
        timespec ts{};
        timespec* ts_ptr = nullptr;
        if (!infinite) {
            const auto now = std::chrono::steady_clock::now();
            if (now >= deadline) {
                return krait::AddressMatchesAtomic(address, compare_address, sz) ? 0 : 1;
            }
            const auto rem_ns = std::chrono::duration_cast<std::chrono::nanoseconds>(deadline - now).count();
            ts.tv_sec = static_cast<time_t>(rem_ns / 1000000000LL);
            ts.tv_nsec = static_cast<long>(rem_ns % 1000000000LL);
            ts_ptr = &ts;
        }
        const long rc =
            ::syscall(SYS_futex, reinterpret_cast<uintptr_t>(&bucket), FUTEX_WAIT_PRIVATE, seq, ts_ptr, nullptr, 0);
        if (rc == 0 || errno == EAGAIN) {
            return 1;
        }
        if (errno == EINTR) {
            if (!krait::AddressMatchesAtomic(address, compare_address, sz)) {
                return 1;
            }
            continue;
        }
        return krait::AddressMatchesAtomic(address, compare_address, sz) ? 0 : 1;
    }
}

KRAIT_MS_ABI void KraitWakeByAddressSingle(void* address) {
    if (address) {
        std::atomic<uint32_t>& bucket = krait::WaitBucketFor(address);
        std::atomic_thread_fence(std::memory_order_seq_cst);
        bucket.fetch_add(1u, std::memory_order_acq_rel);
        ::syscall(SYS_futex, reinterpret_cast<uintptr_t>(&bucket), FUTEX_WAKE_PRIVATE, INT_MAX, nullptr, nullptr, 0);
    }
}

KRAIT_MS_ABI void KraitWakeByAddressAll(void* address) {
    if (address) {
        std::atomic<uint32_t>& bucket = krait::WaitBucketFor(address);
        std::atomic_thread_fence(std::memory_order_seq_cst);
        bucket.fetch_add(1u, std::memory_order_acq_rel);
        ::syscall(SYS_futex, reinterpret_cast<uintptr_t>(&bucket), FUTEX_WAKE_PRIVATE, INT_MAX, nullptr, nullptr, 0);
    }
}

KRAIT_MS_ABI void* KraitConvertThreadToFiber(void* param) {
    return krait::ConvertThreadToFiberImpl(param);
}

KRAIT_MS_ABI void* KraitCreateFiber(uint64_t stack_size, KraitFiberStartFn start_fn, void* param) {
    return krait::CreateFiberImpl(stack_size, start_fn, param);
}

KRAIT_MS_ABI void KraitSwitchToFiber(void* fiber) {
    krait::SwitchToFiberImpl(fiber);
}

KRAIT_MS_ABI void KraitDeleteFiber(void* fiber) {
    krait::DeleteFiberImpl(fiber);
}

KRAIT_MS_ABI void* KraitGetFiberData(void) {
    return krait::GetFiberDataImpl();
}

KRAIT_MS_ABI int32_t KraitResolveGamePath(const char* guest_path, char* out_host_path, uint64_t out_size) {
    return krait::ResolveGamePathImpl(guest_path, out_host_path, out_size);
}

KRAIT_MS_ABI uint32_t KraitOrdinalPing(void) {
    return krait::kOrdinalPingValue;
}

KRAIT_MS_ABI int32_t KraitTestReport(uint64_t signature) {
    const uint64_t expected = static_cast<uint64_t>(XSystemGetDeviceType()) ^ krait::kTestSignatureSeed ^
                              static_cast<uint64_t>(krait::kOrdinalPingValue);
    if (signature == expected) {
        krait::KraitLogger::Instance().Log(krait::LogChannel::Kernelx, krait::LogLevel::Info,
                                           "KraitTestReport signature verified");
        return 0;
    }
    return 1;
}

} // extern "C"
