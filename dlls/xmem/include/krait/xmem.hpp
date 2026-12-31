// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_XMEM_HPP
#define KRAIT_XMEM_HPP

#include <cstdint>
#include <map>
#include <optional>
#include <shared_mutex>
#include <vector>

#include "krait_pe_abi.h"
#include "krait_unix_abi.h"

namespace krait {

struct PageRange {
    uint64_t offset;
    uint64_t size;
};

struct UmaRegion {
    uint64_t base_va = 0;
    uint64_t size = 0;
    uint32_t page_size = 4096;
    uint32_t win_protect = KRAIT_PAGE_READWRITE;
    uint32_t flags = KRAIT_UMA_NONE;
    uint64_t vk_buffer = 0;
    uint64_t vk_device_addr = 0;
    int32_t dmabuf_fd = -1;
    uint64_t pre_io_writable_count = 0;
    bool owned_mapping = false;
    std::vector<uint64_t> dirty_bitmap;
};

struct UmaRegionSnapshot {
    uint64_t base_va = 0;
    uint64_t size = 0;
    uint32_t page_size = 4096;
    uint32_t win_protect = 0;
    uint32_t flags = 0;
    uint64_t vk_buffer = 0;
    uint64_t vk_device_addr = 0;
    int32_t dmabuf_fd = -1;
    uint64_t pre_io_writable_count = 0;
    bool owned_mapping = false;
};

class UmaRegionRegistry {
  public:
    static UmaRegionRegistry& Instance();

    bool Register(UmaRegion region);
    bool Unregister(uint64_t base_va);
    std::optional<UmaRegionSnapshot> UnregisterAndReturn(uint64_t base_va);
    std::optional<UmaRegionSnapshot> Lookup(uint64_t va) const;
    bool UpdateProtect(uint64_t va, uint64_t size, uint32_t win_protect);
    bool ProtectRegionRange(uint64_t va, uint64_t size, uint32_t new_protect, uint32_t* old_protect);
    void MarkCpuDirtyRange(uint64_t va, uint64_t size);
    bool MarkCpuRangeWritableBeforeKernelIo(uint64_t va, uint64_t size);
    void DrainDirtyRanges(uint64_t base_va, std::vector<PageRange>& out);
    bool BindVulkanBuffer(uint64_t base_va, uint64_t vk_buffer, uint64_t vk_device_addr);
    std::vector<UmaRegionSnapshot> SnapshotAll() const;

    size_t RegionCount() const;
    uint64_t TotalAllocatedBytes() const;
    void Clear();

  private:
    static size_t PageCountFor(uint64_t size, uint32_t page_size);
    static void SetDirtyBits(UmaRegion& region, uint64_t start_va, uint64_t end_va);
    UmaRegion* FindContainingLocked(uint64_t va);
    const UmaRegion* FindContainingLocked(uint64_t va) const;

    mutable std::shared_mutex mutex_;
    std::map<uint64_t, UmaRegion> regions_;
};

int WinProtectToPosix(uint32_t win_protect);

} // namespace krait

extern "C" {

KRAIT_DLLEXPORT KRAIT_MS_ABI void* XMemVirtualAlloc(void* base, uint64_t size, uint32_t alloc_type, uint32_t protect);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XMemVirtualFree(void* base, uint64_t size, uint32_t free_type);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XMemVirtualProtect(void* base, uint64_t size, uint32_t new_protect,
                                                        uint32_t* old_protect);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XMemVirtualQuery(const void* addr, struct krait_uma_query_params* out);
KRAIT_DLLEXPORT KRAIT_MS_ABI void* XMemAlloc(uint64_t size, uint64_t attributes);
KRAIT_DLLEXPORT KRAIT_MS_ABI void XMemFree(void* ptr, uint64_t attributes);
KRAIT_DLLEXPORT KRAIT_MS_ABI void* KraitVirtualAlloc(void* base, uint64_t size, uint32_t alloc_type, uint32_t protect);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitVirtualFree(void* base, uint64_t size, uint32_t free_type);

} // extern "C"

#endif // KRAIT_XMEM_HPP
