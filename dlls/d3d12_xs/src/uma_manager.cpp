// SPDX-License-Identifier: GPL-3.0-only
#include "krait/uma_manager.hpp"

#include <csignal>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <linux/userfaultfd.h>
#include <poll.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <thread>
#include <unistd.h>

#include "krait/log.hpp"
#include "krait/xmem.hpp"

namespace krait {

namespace {

constexpr size_t kMaxSignalRegions = 128;

struct SignalRegionSlot {
    std::atomic<bool> active{false};
    std::atomic<uint64_t> base_va{0};
    std::atomic<uint64_t> size{0};
    std::atomic<uint32_t> host_page_size{4096};
    std::atomic<size_t> word_count{0};
    std::atomic<std::atomic<uint64_t>*> dirty_words{nullptr};
};

SignalRegionSlot g_slots[kMaxSignalRegions];
std::atomic<uint64_t> g_signal_fault_count{0};
std::mutex g_sig_mutex;
bool g_sig_installed = false;
struct sigaction g_prev_sigsegv{};

void KraitUmaSigsegvHandler(int sig, siginfo_t* info, void* ucontext) {
    if (info && info->si_addr) {
        const uint64_t fault_va = reinterpret_cast<uint64_t>(info->si_addr);
        for (size_t i = 0; i < kMaxSignalRegions; ++i) {
            if (!g_slots[i].active.load(std::memory_order_acquire)) {
                continue;
            }
            const uint64_t base = g_slots[i].base_va.load(std::memory_order_relaxed);
            const uint64_t size = g_slots[i].size.load(std::memory_order_relaxed);
            if (fault_va >= base && fault_va < base + size) {
                const uint32_t ps = g_slots[i].host_page_size.load(std::memory_order_relaxed);
                const uint64_t page_idx = (fault_va - base) / ps;
                const size_t word_idx = static_cast<size_t>(page_idx / 64u);
                const uint64_t bit = 1ULL << (page_idx % 64u);
                std::atomic<uint64_t>* words = g_slots[i].dirty_words.load(std::memory_order_acquire);
                if (words && word_idx < g_slots[i].word_count.load(std::memory_order_relaxed)) {
                    words[word_idx].fetch_or(bit, std::memory_order_release);
                }
                const uint64_t aligned_page = fault_va & ~(static_cast<uint64_t>(ps) - 1u);
                ::mprotect(reinterpret_cast<void*>(aligned_page), ps, PROT_READ | PROT_WRITE);
                g_signal_fault_count.fetch_add(1, std::memory_order_relaxed);
                return;
            }
        }
    }

    if ((g_prev_sigsegv.sa_flags & SA_SIGINFO) && g_prev_sigsegv.sa_sigaction) {
        g_prev_sigsegv.sa_sigaction(sig, info, ucontext);
        return;
    }
    if (g_prev_sigsegv.sa_handler == SIG_IGN) {
        return;
    }
    if (g_prev_sigsegv.sa_handler != SIG_DFL && g_prev_sigsegv.sa_handler != nullptr) {
        g_prev_sigsegv.sa_handler(sig);
        return;
    }
    ::signal(SIGSEGV, SIG_DFL);
    ::raise(SIGSEGV);
}

void EnsureSigsegvHandlerInstalled() {
    std::lock_guard<std::mutex> lock(g_sig_mutex);
    if (g_sig_installed) {
        return;
    }
    struct sigaction sa{};
    sa.sa_sigaction = &KraitUmaSigsegvHandler;
    sa.sa_flags = SA_SIGINFO | SA_NODEFER;
    sigemptyset(&sa.sa_mask);
    if (::sigaction(SIGSEGV, &sa, &g_prev_sigsegv) == 0) {
        g_sig_installed = true;
    }
}

int AllocateSignalSlot(uint64_t base_va, uint64_t size, uint32_t host_page_size) {
    const size_t pages = static_cast<size_t>((size + host_page_size - 1u) / host_page_size);
    const size_t word_count = (pages + 63u) / 64u;
    auto* words = new std::atomic<uint64_t>[word_count];
    for (size_t i = 0; i < word_count; ++i) {
        words[i].store(0, std::memory_order_relaxed);
    }

    std::lock_guard<std::mutex> lock(g_sig_mutex);
    for (size_t i = 0; i < kMaxSignalRegions; ++i) {
        if (!g_slots[i].active.load(std::memory_order_relaxed)) {
            g_slots[i].base_va.store(base_va, std::memory_order_relaxed);
            g_slots[i].size.store(size, std::memory_order_relaxed);
            g_slots[i].host_page_size.store(host_page_size, std::memory_order_relaxed);
            g_slots[i].word_count.store(word_count, std::memory_order_relaxed);
            g_slots[i].dirty_words.store(words, std::memory_order_release);
            g_slots[i].active.store(true, std::memory_order_release);
            return static_cast<int>(i);
        }
    }
    delete[] words;
    return -1;
}

void ReleaseSignalSlot(int slot) {
    if (slot < 0 || static_cast<size_t>(slot) >= kMaxSignalRegions) {
        return;
    }
    std::atomic<uint64_t>* words = nullptr;
    {
        std::lock_guard<std::mutex> lock(g_sig_mutex);
        g_slots[slot].active.store(false, std::memory_order_release);
        words = g_slots[slot].dirty_words.exchange(nullptr, std::memory_order_acq_rel);
        g_slots[slot].word_count.store(0, std::memory_order_relaxed);
        g_slots[slot].base_va.store(0, std::memory_order_relaxed);
        g_slots[slot].size.store(0, std::memory_order_relaxed);
    }
    delete[] words;
}

uint32_t HostPageSize() {
    static const uint32_t ps = static_cast<uint32_t>(::sysconf(_SC_PAGESIZE));
    return ps > 0 ? ps : 4096u;
}

std::thread g_uffd_thread;
std::mutex g_uffd_thread_mutex;

} // namespace

UmaMemoryManager::~UmaMemoryManager() {
    Shutdown();
}

uint64_t UmaMemoryManager::SignalFaultCount() {
    return g_signal_fault_count.load(std::memory_order_relaxed);
}

void UmaMemoryManager::ResetSignalFaultCount() {
    g_signal_fault_count.store(0, std::memory_order_relaxed);
}

bool UmaMemoryManager::TryEnableUserfaultfd() {
#ifdef UFFD_USER_MODE_ONLY
    const long fd = ::syscall(__NR_userfaultfd, O_CLOEXEC | O_NONBLOCK | UFFD_USER_MODE_ONLY);
#else
    const long fd = ::syscall(__NR_userfaultfd, O_CLOEXEC | O_NONBLOCK);
#endif
    if (fd < 0) {
        return false;
    }
    struct uffdio_api api{};
    api.api = UFFD_API;
    api.features = UFFD_FEATURE_PAGEFAULT_FLAG_WP;
    if (::ioctl(static_cast<int>(fd), UFFDIO_API, &api) != 0) {
        ::close(static_cast<int>(fd));
        return false;
    }
    uffd_fd_ = static_cast<int>(fd);
    uffd_stop_.store(false, std::memory_order_relaxed);

    std::lock_guard<std::mutex> lock(g_uffd_thread_mutex);
    g_uffd_thread = std::thread([this]() {
        while (!uffd_stop_.load(std::memory_order_acquire)) {
            struct pollfd pfd{};
            pfd.fd = uffd_fd_;
            pfd.events = POLLIN;
            const int pr = ::poll(&pfd, 1, 20);
            if (pr <= 0 || !(pfd.revents & POLLIN)) {
                continue;
            }
            struct uffd_msg msg{};
            const ssize_t n = ::read(uffd_fd_, &msg, sizeof(msg));
            if (n != static_cast<ssize_t>(sizeof(msg)) || msg.event != UFFD_EVENT_PAGEFAULT) {
                continue;
            }
            const uint64_t addr = msg.arg.pagefault.address;
            const uint32_t ps = HostPageSize();
            const uint64_t aligned = addr & ~(static_cast<uint64_t>(ps) - 1u);
            UmaRegionRegistry::Instance().MarkCpuDirtyRange(aligned, ps);

            struct uffdio_writeprotect wp{};
            wp.range.start = aligned;
            wp.range.len = ps;
            wp.mode = 0;
            ::ioctl(uffd_fd_, UFFDIO_WRITEPROTECT, &wp);
            g_signal_fault_count.fetch_add(1, std::memory_order_relaxed);
        }
    });
    return true;
}

void UmaMemoryManager::StopUserfaultfd() {
    if (uffd_fd_ < 0) {
        return;
    }
    uffd_stop_.store(true, std::memory_order_release);
    {
        std::lock_guard<std::mutex> lock(g_uffd_thread_mutex);
        if (g_uffd_thread.joinable()) {
            g_uffd_thread.join();
        }
    }
    ::close(uffd_fd_);
    uffd_fd_ = -1;
}

bool UmaMemoryManager::Initialize(
    VkInstance instance,
    VkPhysicalDevice phys_dev,
    VkDevice device,
    VkQueue queue,
    uint32_t queue_family,
    bool has_external_host_mem,
    bool has_buffer_device_address,
    uint64_t min_host_ptr_alignment) {
    Shutdown();
    instance_ = instance;
    phys_dev_ = phys_dev;
    device_ = device;
    queue_ = queue;
    queue_family_ = queue_family;
    has_external_host_mem_ = has_external_host_mem;
    has_bda_ = has_buffer_device_address;
    min_host_ptr_alignment_ = min_host_ptr_alignment > 0 ? min_host_ptr_alignment : 4096u;

    vkGetPhysicalDeviceMemoryProperties(phys_dev_, &mem_props_);
    if (has_external_host_mem_) {
        fn_get_host_ptr_props_ = reinterpret_cast<PFN_vkGetMemoryHostPointerPropertiesEXT>(
            vkGetDeviceProcAddr(device_, "vkGetMemoryHostPointerPropertiesEXT"));
    }

    const char* mode_env = std::getenv("KRAIT_UMA_MODE");
    force_tier2_ = (mode_env && std::strcmp(mode_env, "tier2") == 0);
    const bool force_tier1 = (mode_env && std::strcmp(mode_env, "tier1") == 0);

    if (!force_tier2_ && (force_tier1 || (has_external_host_mem_ && fn_get_host_ptr_props_ != nullptr))) {
        active_tier_ = UmaTier::Tier1ZeroCopy;
    } else {
        active_tier_ = UmaTier::Tier2ShadowDirty;
    }

    EnsureSigsegvHandlerInstalled();

    const char* tracker_env = std::getenv("KRAIT_UMA_TRACKER");
    if (tracker_env && std::strcmp(tracker_env, "uffd") == 0 && TryEnableUserfaultfd()) {
        tracker_mode_ = UmaTrackerMode::UserfaultfdWp;
    } else {
        tracker_mode_ = UmaTrackerMode::MprotectSigsegv;
    }

    VkCommandPoolCreateInfo pool_ci{};
    pool_ci.sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO;
    pool_ci.queueFamilyIndex = queue_family_;
    pool_ci.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
    if (vkCreateCommandPool(device_, &pool_ci, nullptr, &internal_cmd_pool_) != VK_SUCCESS) {
        Shutdown();
        return false;
    }

    KraitLogger::Instance().Log(
        LogChannel::Uma,
        LogLevel::Info,
        std::string("UMA manager initialized tier=") +
            (active_tier_ == UmaTier::Tier1ZeroCopy ? "tier1" : "tier2") +
            " tracker=" + (tracker_mode_ == UmaTrackerMode::UserfaultfdWp ? "uffd" : "mprotect"));
    return true;
}

void UmaMemoryManager::Shutdown() {
    StopUserfaultfd();
    std::lock_guard<std::mutex> lock(mutex_);
    for (auto& [_, reg] : regions_) {
        DestroyRegion(reg);
    }
    regions_.clear();
    if (device_ != VK_NULL_HANDLE && internal_cmd_pool_ != VK_NULL_HANDLE) {
        vkDestroyCommandPool(device_, internal_cmd_pool_, nullptr);
    }
    internal_cmd_pool_ = VK_NULL_HANDLE;
    device_ = VK_NULL_HANDLE;
    phys_dev_ = VK_NULL_HANDLE;
    instance_ = VK_NULL_HANDLE;
    queue_ = VK_NULL_HANDLE;
    fn_get_host_ptr_props_ = nullptr;
}

uint32_t UmaMemoryManager::FindMemoryType(uint32_t type_filter, VkMemoryPropertyFlags props) const {
    for (uint32_t i = 0; i < mem_props_.memoryTypeCount; ++i) {
        if ((type_filter & (1u << i)) && ((mem_props_.memoryTypes[i].propertyFlags & props) == props)) {
            return i;
        }
    }
    return UINT32_MAX;
}

bool UmaMemoryManager::CreateBuffer(
    uint64_t size,
    VkBufferUsageFlags usage,
    VkMemoryPropertyFlags props,
    VkBuffer& out_buf,
    VkDeviceMemory& out_mem) const {
    VkBufferCreateInfo bci{};
    bci.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    bci.size = size;
    bci.usage = usage;
    bci.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateBuffer(device_, &bci, nullptr, &out_buf) != VK_SUCCESS) {
        return false;
    }

    VkMemoryRequirements req{};
    vkGetBufferMemoryRequirements(device_, out_buf, &req);
    const uint32_t mem_type = FindMemoryType(req.memoryTypeBits, props);
    if (mem_type == UINT32_MAX) {
        vkDestroyBuffer(device_, out_buf, nullptr);
        out_buf = VK_NULL_HANDLE;
        return false;
    }

    VkMemoryAllocateFlagsInfo flags_info{};
    flags_info.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO;
    flags_info.flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT;

    VkMemoryAllocateInfo mai{};
    mai.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    mai.allocationSize = req.size;
    mai.memoryTypeIndex = mem_type;
    if (has_bda_ && (usage & VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT)) {
        mai.pNext = &flags_info;
    }

    if (vkAllocateMemory(device_, &mai, nullptr, &out_mem) != VK_SUCCESS) {
        vkDestroyBuffer(device_, out_buf, nullptr);
        out_buf = VK_NULL_HANDLE;
        return false;
    }
    if (vkBindBufferMemory(device_, out_buf, out_mem, 0) != VK_SUCCESS) {
        vkFreeMemory(device_, out_mem, nullptr);
        vkDestroyBuffer(device_, out_buf, nullptr);
        out_mem = VK_NULL_HANDLE;
        out_buf = VK_NULL_HANDLE;
        return false;
    }
    return true;
}

bool UmaMemoryManager::TryMapTier1HostPointer(uint64_t base_va, uint64_t size, TrackedRegion& out_reg) {
    if (!has_external_host_mem_ || !fn_get_host_ptr_props_) {
        return false;
    }
    if ((base_va % min_host_ptr_alignment_) != 0u || (size % min_host_ptr_alignment_) != 0u) {
        return false;
    }
    void* host_ptr = reinterpret_cast<void*>(base_va);
    VkMemoryHostPointerPropertiesEXT host_props{};
    host_props.sType = VK_STRUCTURE_TYPE_MEMORY_HOST_POINTER_PROPERTIES_EXT;
    if (fn_get_host_ptr_props_(
            device_, VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT, host_ptr, &host_props) != VK_SUCCESS) {
        return false;
    }

    VkExternalMemoryBufferCreateInfo ext_buf{};
    ext_buf.sType = VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_BUFFER_CREATE_INFO;
    ext_buf.handleTypes = VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT;

    VkBufferUsageFlags usage = VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT |
                               VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT |
                               VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_INDEX_BUFFER_BIT;
    if (has_bda_) {
        usage |= VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT;
    }

    VkBufferCreateInfo bci{};
    bci.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    bci.pNext = &ext_buf;
    bci.size = size;
    bci.usage = usage;
    bci.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateBuffer(device_, &bci, nullptr, &out_reg.gpu_buffer) != VK_SUCCESS) {
        return false;
    }

    VkMemoryRequirements req{};
    vkGetBufferMemoryRequirements(device_, out_reg.gpu_buffer, &req);
    const uint32_t type_mask = req.memoryTypeBits & host_props.memoryTypeBits;
    const uint32_t mem_type = FindMemoryType(type_mask, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    if (mem_type == UINT32_MAX) {
        vkDestroyBuffer(device_, out_reg.gpu_buffer, nullptr);
        out_reg.gpu_buffer = VK_NULL_HANDLE;
        return false;
    }

    VkImportMemoryHostPointerInfoEXT import_info{};
    import_info.sType = VK_STRUCTURE_TYPE_IMPORT_MEMORY_HOST_POINTER_INFO_EXT;
    import_info.handleType = VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT;
    import_info.pHostPointer = host_ptr;

    VkMemoryAllocateFlagsInfo flags_info{};
    flags_info.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO;
    flags_info.flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT;
    if (has_bda_) {
        import_info.pNext = &flags_info;
    }

    VkMemoryAllocateInfo mai{};
    mai.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    mai.pNext = &import_info;
    mai.allocationSize = size;
    mai.memoryTypeIndex = mem_type;

    if (vkAllocateMemory(device_, &mai, nullptr, &out_reg.gpu_memory) != VK_SUCCESS) {
        vkDestroyBuffer(device_, out_reg.gpu_buffer, nullptr);
        out_reg.gpu_buffer = VK_NULL_HANDLE;
        return false;
    }
    if (vkBindBufferMemory(device_, out_reg.gpu_buffer, out_reg.gpu_memory, 0) != VK_SUCCESS) {
        vkFreeMemory(device_, out_reg.gpu_memory, nullptr);
        vkDestroyBuffer(device_, out_reg.gpu_buffer, nullptr);
        out_reg.gpu_memory = VK_NULL_HANDLE;
        out_reg.gpu_buffer = VK_NULL_HANDLE;
        return false;
    }

    if (has_bda_) {
        VkBufferDeviceAddressInfo bda_info{};
        bda_info.sType = VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO;
        bda_info.buffer = out_reg.gpu_buffer;
        out_reg.gpu_device_addr = vkGetBufferDeviceAddress(device_, &bda_info);
    }
    out_reg.tier = UmaTier::Tier1ZeroCopy;
    return true;
}

bool UmaMemoryManager::MapTier2Shadow(uint64_t base_va, uint64_t size, TrackedRegion& out_reg) {
    VkBufferUsageFlags gpu_usage = VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT |
                                   VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT |
                                   VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_INDEX_BUFFER_BIT;
    if (has_bda_) {
        gpu_usage |= VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT;
    }

    if (!CreateBuffer(size, gpu_usage, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, out_reg.gpu_buffer, out_reg.gpu_memory)) {
        if (!CreateBuffer(size, gpu_usage, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                          out_reg.gpu_buffer, out_reg.gpu_memory)) {
            return false;
        }
    }

    if (!CreateBuffer(
            size,
            VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            out_reg.staging_buffer,
            out_reg.staging_memory)) {
        vkFreeMemory(device_, out_reg.gpu_memory, nullptr);
        vkDestroyBuffer(device_, out_reg.gpu_buffer, nullptr);
        out_reg.gpu_memory = VK_NULL_HANDLE;
        out_reg.gpu_buffer = VK_NULL_HANDLE;
        return false;
    }

    if (vkMapMemory(device_, out_reg.staging_memory, 0, size, 0, &out_reg.staging_mapped) != VK_SUCCESS) {
        DestroyRegion(out_reg);
        return false;
    }

    if (has_bda_) {
        VkBufferDeviceAddressInfo bda_info{};
        bda_info.sType = VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO;
        bda_info.buffer = out_reg.gpu_buffer;
        out_reg.gpu_device_addr = vkGetBufferDeviceAddress(device_, &bda_info);
    }

    out_reg.tier = UmaTier::Tier2ShadowDirty;
    out_reg.host_page_size = HostPageSize();
    out_reg.signal_slot = AllocateSignalSlot(base_va, size, out_reg.host_page_size);

    /* Mark all pages initially dirty so initial host contents upload on first submit. */
    if (out_reg.signal_slot >= 0) {
        const size_t pages = static_cast<size_t>((size + out_reg.host_page_size - 1u) / out_reg.host_page_size);
        std::atomic<uint64_t>* words = g_slots[out_reg.signal_slot].dirty_words.load(std::memory_order_acquire);
        const size_t wc = g_slots[out_reg.signal_slot].word_count.load(std::memory_order_relaxed);
        for (size_t i = 0; i < wc; ++i) {
            uint64_t mask = ~0ULL;
            if (i + 1u == wc && (pages % 64u) != 0u) {
                mask = (1ULL << (pages % 64u)) - 1ULL;
            }
            words[i].store(mask, std::memory_order_release);
        }
    }

    if (tracker_mode_ == UmaTrackerMode::UserfaultfdWp && uffd_fd_ >= 0) {
        struct uffdio_register ureg{};
        ureg.range.start = base_va;
        ureg.range.len = size;
        ureg.mode = UFFDIO_REGISTER_MODE_WP;
        if (::ioctl(uffd_fd_, UFFDIO_REGISTER, &ureg) == 0) {
            out_reg.uffd_registered = true;
        }
    }
    return true;
}

void UmaMemoryManager::ArmWriteProtect(TrackedRegion& reg) {
    if (reg.tier != UmaTier::Tier2ShadowDirty) {
        return;
    }
    if (reg.uffd_registered && uffd_fd_ >= 0) {
        struct uffdio_writeprotect wp{};
        wp.range.start = reg.base_va;
        wp.range.len = reg.size;
        wp.mode = UFFDIO_WRITEPROTECT_MODE_WP;
        ::ioctl(uffd_fd_, UFFDIO_WRITEPROTECT, &wp);
        reg.write_protected = true;
        return;
    }
    if (::mprotect(reinterpret_cast<void*>(reg.base_va), reg.size, PROT_READ) == 0) {
        reg.write_protected = true;
    }
}

void UmaMemoryManager::DisarmWriteProtect(TrackedRegion& reg) {
    if (reg.tier != UmaTier::Tier2ShadowDirty) {
        return;
    }
    if (reg.uffd_registered && uffd_fd_ >= 0) {
        struct uffdio_writeprotect wp{};
        wp.range.start = reg.base_va;
        wp.range.len = reg.size;
        wp.mode = 0;
        ::ioctl(uffd_fd_, UFFDIO_WRITEPROTECT, &wp);
    } else {
        ::mprotect(reinterpret_cast<void*>(reg.base_va), reg.size, PROT_READ | PROT_WRITE);
    }
    reg.write_protected = false;
}

void UmaMemoryManager::DestroyRegion(TrackedRegion& reg) {
    if (reg.tier == UmaTier::Tier2ShadowDirty && reg.write_protected) {
        DisarmWriteProtect(reg);
    }
    if (reg.uffd_registered && uffd_fd_ >= 0) {
        struct uffdio_range range{reg.base_va, reg.size};
        ::ioctl(uffd_fd_, UFFDIO_UNREGISTER, &range);
        reg.uffd_registered = false;
    }
    if (reg.signal_slot >= 0) {
        ReleaseSignalSlot(reg.signal_slot);
        reg.signal_slot = -1;
    }
    if (device_ != VK_NULL_HANDLE) {
        if (reg.staging_mapped && reg.staging_memory != VK_NULL_HANDLE) {
            vkUnmapMemory(device_, reg.staging_memory);
        }
        if (reg.staging_buffer != VK_NULL_HANDLE) {
            vkDestroyBuffer(device_, reg.staging_buffer, nullptr);
        }
        if (reg.staging_memory != VK_NULL_HANDLE) {
            vkFreeMemory(device_, reg.staging_memory, nullptr);
        }
        if (reg.gpu_buffer != VK_NULL_HANDLE) {
            vkDestroyBuffer(device_, reg.gpu_buffer, nullptr);
        }
        if (reg.gpu_memory != VK_NULL_HANDLE) {
            vkFreeMemory(device_, reg.gpu_memory, nullptr);
        }
    }
    reg.staging_mapped = nullptr;
    reg.staging_buffer = VK_NULL_HANDLE;
    reg.staging_memory = VK_NULL_HANDLE;
    reg.gpu_buffer = VK_NULL_HANDLE;
    reg.gpu_memory = VK_NULL_HANDLE;
    reg.gpu_device_addr = 0;
}

bool UmaMemoryManager::EnsureRegionMapped(uint64_t any_va, UmaBufferBinding& out_binding) {
    auto snap = UmaRegionRegistry::Instance().Lookup(any_va);
    if (!snap) {
        return false;
    }

    std::lock_guard<std::mutex> lock(mutex_);
    auto it = regions_.find(snap->base_va);
    if (it == regions_.end()) {
        TrackedRegion reg{};
        reg.base_va = snap->base_va;
        reg.size = snap->size;
        bool ok = false;
        if (!force_tier2_ && active_tier_ == UmaTier::Tier1ZeroCopy) {
            ok = TryMapTier1HostPointer(snap->base_va, snap->size, reg);
        }
        if (!ok) {
            ok = MapTier2Shadow(snap->base_va, snap->size, reg);
        }
        if (!ok) {
            return false;
        }
        UmaRegionRegistry::Instance().BindVulkanBuffer(
            reg.base_va,
            reinterpret_cast<uint64_t>(reg.gpu_buffer),
            reg.gpu_device_addr);
        it = regions_.emplace(reg.base_va, reg).first;
    }

    const TrackedRegion& r = it->second;
    out_binding.base_va = r.base_va;
    out_binding.size = r.size;
    out_binding.buffer = r.gpu_buffer;
    out_binding.memory = r.gpu_memory;
    out_binding.device_addr = r.gpu_device_addr;
    out_binding.tier = r.tier;
    return true;
}

bool UmaMemoryManager::FlushDirtyUploads(VkCommandBuffer cmd) {
    std::lock_guard<std::mutex> lock(mutex_);
    bool any_uploaded = false;
    std::vector<VkBufferCopy> copies;
    std::vector<PageRange> registry_ranges;

    for (auto& [_, reg] : regions_) {
        if (reg.tier != UmaTier::Tier2ShadowDirty || !reg.staging_mapped) {
            continue;
        }
        copies.clear();
        registry_ranges.clear();

        /* Merge dirty bits raised via UmaRegionRegistry (e.g. MarkCpuRangeWritableBeforeKernelIo). */
        UmaRegionRegistry::Instance().DrainDirtyRanges(reg.base_va, registry_ranges);
        for (const PageRange& pr : registry_ranges) {
            if (pr.size == 0) {
                continue;
            }
            const uint64_t end = std::min(pr.offset + pr.size, reg.size);
            std::memcpy(
                static_cast<uint8_t*>(reg.staging_mapped) + pr.offset,
                reinterpret_cast<const uint8_t*>(reg.base_va) + pr.offset,
                end - pr.offset);
            copies.push_back(VkBufferCopy{pr.offset, pr.offset, end - pr.offset});
            upload_bytes_.fetch_add(end - pr.offset, std::memory_order_relaxed);
        }

        if (reg.signal_slot >= 0) {
            const size_t wc = g_slots[reg.signal_slot].word_count.load(std::memory_order_relaxed);
            std::atomic<uint64_t>* words = g_slots[reg.signal_slot].dirty_words.load(std::memory_order_acquire);
            const size_t total_pages = static_cast<size_t>((reg.size + reg.host_page_size - 1u) / reg.host_page_size);
            bool in_run = false;
            uint64_t run_start = 0;
            for (size_t wi = 0; wi < wc && words; ++wi) {
                const uint64_t bits = words[wi].exchange(0, std::memory_order_acq_rel);
                for (uint32_t bi = 0; bi < 64u; ++bi) {
                    const size_t page = wi * 64u + bi;
                    if (page >= total_pages) {
                        break;
                    }
                    const bool dirty = (bits & (1ULL << bi)) != 0u;
                    if (dirty) {
                        if (!in_run) {
                            in_run = true;
                            run_start = static_cast<uint64_t>(page) * reg.host_page_size;
                        }
                    } else if (in_run) {
                        const uint64_t run_end = std::min(static_cast<uint64_t>(page) * reg.host_page_size, reg.size);
                        std::memcpy(
                            static_cast<uint8_t*>(reg.staging_mapped) + run_start,
                            reinterpret_cast<const uint8_t*>(reg.base_va) + run_start,
                            run_end - run_start);
                        copies.push_back(VkBufferCopy{run_start, run_start, run_end - run_start});
                        upload_bytes_.fetch_add(run_end - run_start, std::memory_order_relaxed);
                        in_run = false;
                    }
                }
            }
            if (in_run) {
                const uint64_t run_end = reg.size;
                std::memcpy(
                    static_cast<uint8_t*>(reg.staging_mapped) + run_start,
                    reinterpret_cast<const uint8_t*>(reg.base_va) + run_start,
                    run_end - run_start);
                copies.push_back(VkBufferCopy{run_start, run_start, run_end - run_start});
                upload_bytes_.fetch_add(run_end - run_start, std::memory_order_relaxed);
            }
        }

        if (!copies.empty()) {
            vkCmdCopyBuffer(cmd, reg.staging_buffer, reg.gpu_buffer, static_cast<uint32_t>(copies.size()), copies.data());
            VkMemoryBarrier barrier{};
            barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
            barrier.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
            barrier.dstAccessMask = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT;
            vkCmdPipelineBarrier(
                cmd,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                0,
                1,
                &barrier,
                0,
                nullptr,
                0,
                nullptr);
            any_uploaded = true;
            flush_batches_.fetch_add(1, std::memory_order_relaxed);
        }

        ArmWriteProtect(reg);
    }
    return any_uploaded;
}

bool UmaMemoryManager::ReadbackGpuToHost(uint64_t va, uint64_t size) {
    if (size == 0) {
        return false;
    }
    std::lock_guard<std::mutex> lock(mutex_);
    TrackedRegion* target = nullptr;
    for (auto& [_, reg] : regions_) {
        if (va >= reg.base_va && va + size <= reg.base_va + reg.size) {
            target = &reg;
            break;
        }
    }
    if (!target) {
        return false;
    }
    if (target->tier == UmaTier::Tier1ZeroCopy) {
        /* Coherent host-imported memory is already visible to CPU. */
        readback_bytes_.fetch_add(size, std::memory_order_relaxed);
        return true;
    }

    VkCommandBufferAllocateInfo cbai{};
    cbai.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO;
    cbai.commandPool = internal_cmd_pool_;
    cbai.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    cbai.commandBufferCount = 1;
    VkCommandBuffer cmd = VK_NULL_HANDLE;
    if (vkAllocateCommandBuffers(device_, &cbai, &cmd) != VK_SUCCESS) {
        return false;
    }

    VkCommandBufferBeginInfo bi{};
    bi.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
    bi.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
    vkBeginCommandBuffer(cmd, &bi);

    VkMemoryBarrier pre{};
    pre.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    pre.srcAccessMask = VK_ACCESS_MEMORY_WRITE_BIT | VK_ACCESS_TRANSFER_WRITE_BIT | VK_ACCESS_SHADER_WRITE_BIT;
    pre.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
    vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 1, &pre, 0, nullptr, 0, nullptr);

    const uint64_t offset = va - target->base_va;
    VkBufferCopy copy{offset, offset, size};
    vkCmdCopyBuffer(cmd, target->gpu_buffer, target->staging_buffer, 1, &copy);

    VkMemoryBarrier post{};
    post.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    post.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    post.dstAccessMask = VK_ACCESS_HOST_READ_BIT;
    vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT, 0, 1, &post, 0, nullptr, 0, nullptr);

    vkEndCommandBuffer(cmd);

    VkFenceCreateInfo fci{};
    fci.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO;
    VkFence fence = VK_NULL_HANDLE;
    vkCreateFence(device_, &fci, nullptr, &fence);

    VkSubmitInfo si{};
    si.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;
    si.commandBufferCount = 1;
    si.pCommandBuffers = &cmd;
    const VkResult sr = vkQueueSubmit(queue_, 1, &si, fence);
    if (sr == VK_SUCCESS) {
        vkWaitForFences(device_, 1, &fence, VK_TRUE, UINT64_MAX);
    }
    vkDestroyFence(device_, fence, nullptr);
    vkFreeCommandBuffers(device_, internal_cmd_pool_, 1, &cmd);
    if (sr != VK_SUCCESS) {
        return false;
    }

    const bool was_protected = target->write_protected;
    if (was_protected) {
        DisarmWriteProtect(*target);
    }
    std::memcpy(
        reinterpret_cast<uint8_t*>(va),
        static_cast<const uint8_t*>(target->staging_mapped) + offset,
        size);
    if (was_protected) {
        ArmWriteProtect(*target);
    }
    readback_bytes_.fetch_add(size, std::memory_order_relaxed);
    return true;
}

void UmaMemoryManager::UnmapRegion(uint64_t base_va) {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = regions_.find(base_va);
    if (it != regions_.end()) {
        DestroyRegion(it->second);
        regions_.erase(it);
    }
}

UmaManagerStats UmaMemoryManager::GetStats() const {
    std::lock_guard<std::mutex> lock(mutex_);
    return UmaManagerStats{
        .upload_bytes = upload_bytes_.load(std::memory_order_relaxed),
        .readback_bytes = readback_bytes_.load(std::memory_order_relaxed),
        .fault_count = SignalFaultCount(),
        .flush_batches = flush_batches_.load(std::memory_order_relaxed),
        .active_regions = regions_.size(),
        .tier = static_cast<uint32_t>(active_tier_),
        .tracker = static_cast<uint32_t>(tracker_mode_),
    };
}

} // namespace krait
