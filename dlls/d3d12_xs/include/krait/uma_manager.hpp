// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_UMA_MANAGER_HPP
#define KRAIT_UMA_MANAGER_HPP

#include <atomic>
#include <cstdint>
#include <memory>
#include <mutex>
#include <thread>
#include <unordered_map>
#include <vector>

#include <vulkan/vulkan.h>

namespace krait {

enum class UmaTier : uint32_t {
    Tier1ZeroCopy = 1,
    Tier2ShadowDirty = 2,
};

enum class UmaTrackerMode : uint32_t {
    MprotectSigsegv = 1,
    UserfaultfdWp = 2,
};

struct UmaManagerStats {
    uint64_t upload_bytes = 0;
    uint64_t readback_bytes = 0;
    uint64_t fault_count = 0;
    uint64_t flush_batches = 0;
    uint64_t active_regions = 0;
    uint32_t tier = 2;
    uint32_t tracker = 1;
};

struct UmaBufferBinding {
    uint64_t base_va = 0;
    uint64_t size = 0;
    VkBuffer buffer = VK_NULL_HANDLE;
    VkDeviceMemory memory = VK_NULL_HANDLE;
    VkDeviceAddress device_addr = 0;
    UmaTier tier = UmaTier::Tier2ShadowDirty;
};

class UmaMemoryManager {
  public:
    UmaMemoryManager() = default;
    ~UmaMemoryManager();

    UmaMemoryManager(const UmaMemoryManager&) = delete;
    UmaMemoryManager& operator=(const UmaMemoryManager&) = delete;

    bool Initialize(VkInstance instance, VkPhysicalDevice phys_dev, VkDevice device, VkQueue queue,
                    uint32_t queue_family, bool has_external_host_mem, bool has_buffer_device_address,
                    uint64_t min_host_ptr_alignment, std::mutex* queue_mutex = nullptr);
    void Shutdown();

    UmaTier ActiveTier() const { return active_tier_; }
    UmaTrackerMode ActiveTracker() const { return tracker_mode_; }

    bool EnsureRegionMapped(uint64_t any_va, UmaBufferBinding& out_binding);
    bool FlushDirtyUploads(VkCommandBuffer cmd);
    bool ReadbackGpuToHost(uint64_t va, uint64_t size);
    void UnmapRegion(uint64_t base_va);

    UmaManagerStats GetStats() const;
    static uint64_t SignalFaultCount();
    static void ResetSignalFaultCount();

  private:
    struct TrackedRegion {
        uint64_t base_va = 0;
        uint64_t size = 0;
        uint32_t host_page_size = 4096;
        UmaTier tier = UmaTier::Tier2ShadowDirty;

        VkBuffer gpu_buffer = VK_NULL_HANDLE;
        VkDeviceMemory gpu_memory = VK_NULL_HANDLE;
        VkDeviceAddress gpu_device_addr = 0;

        VkBuffer staging_buffer = VK_NULL_HANDLE;
        VkDeviceMemory staging_memory = VK_NULL_HANDLE;
        void* staging_mapped = nullptr;

        int signal_slot = -1;
        bool write_protected = false;
        bool uffd_registered = false;
    };

    uint32_t FindMemoryType(uint32_t type_filter, VkMemoryPropertyFlags props) const;
    bool CreateBuffer(uint64_t size, VkBufferUsageFlags usage, VkMemoryPropertyFlags props, VkBuffer& out_buf,
                      VkDeviceMemory& out_mem) const;
    bool TryMapTier1HostPointer(uint64_t base_va, uint64_t size, TrackedRegion& out_reg);
    bool MapTier2Shadow(uint64_t base_va, uint64_t size, TrackedRegion& out_reg);
    void ArmWriteProtect(TrackedRegion& reg);
    void DisarmWriteProtect(TrackedRegion& reg);
    void DestroyRegion(TrackedRegion& reg);
    bool TryEnableUserfaultfd();
    void StopUserfaultfd();

    VkInstance instance_ = VK_NULL_HANDLE;
    VkPhysicalDevice phys_dev_ = VK_NULL_HANDLE;
    VkDevice device_ = VK_NULL_HANDLE;
    VkQueue queue_ = VK_NULL_HANDLE;
    uint32_t queue_family_ = 0;
    VkCommandPool internal_cmd_pool_ = VK_NULL_HANDLE;
    VkPhysicalDeviceMemoryProperties mem_props_{};

    bool has_external_host_mem_ = false;
    bool has_bda_ = false;
    uint64_t min_host_ptr_alignment_ = 4096;
    UmaTier active_tier_ = UmaTier::Tier2ShadowDirty;
    UmaTrackerMode tracker_mode_ = UmaTrackerMode::MprotectSigsegv;
    bool force_tier2_ = false;
    PFN_vkGetMemoryHostPointerPropertiesEXT fn_get_host_ptr_props_ = nullptr;

    int uffd_fd_ = -1;
    std::atomic<bool> uffd_stop_{false};
    std::thread uffd_thread_;
    std::mutex* queue_mutex_ = nullptr;

    mutable std::mutex mutex_;
    std::unordered_map<uint64_t, TrackedRegion> regions_;
    std::atomic<uint64_t> upload_bytes_{0};
    std::atomic<uint64_t> readback_bytes_{0};
    std::atomic<uint64_t> flush_batches_{0};
};

} // namespace krait

#endif // KRAIT_UMA_MANAGER_HPP
