// SPDX-License-Identifier: GPL-3.0-only
#include "krait/xmem.hpp"

#include <sys/mman.h>
#include <unistd.h>

#include <algorithm>
#include <cstdint>
#include <cstdlib>
#include <mutex>

namespace krait {

namespace {

uint64_t AlignUp(uint64_t value, uint64_t alignment) {
    if (alignment == 0) {
        return value;
    }
    return (value + alignment - 1) & ~(alignment - 1);
}

uint64_t AlignDown(uint64_t value, uint64_t alignment) {
    if (alignment == 0) {
        return value;
    }
    return value & ~(alignment - 1);
}

uint64_t HostPageSize() {
    static const uint64_t page_size = static_cast<uint64_t>(::sysconf(_SC_PAGESIZE));
    return page_size > 0 ? page_size : 4096u;
}

UmaRegionSnapshot ToSnapshot(const UmaRegion& r) {
    return UmaRegionSnapshot{
        .base_va = r.base_va,
        .size = r.size,
        .page_size = r.page_size,
        .win_protect = r.win_protect,
        .flags = r.flags,
        .vk_buffer = r.vk_buffer,
        .vk_device_addr = r.vk_device_addr,
        .dmabuf_fd = r.dmabuf_fd,
        .pre_io_writable_count = r.pre_io_writable_count,
        .owned_mapping = r.owned_mapping,
    };
}

} // namespace

int WinProtectToPosix(uint32_t win_protect) {
    const uint32_t base = win_protect & 0xFFu;
    switch (base) {
    case KRAIT_PAGE_NOACCESS:
        return PROT_NONE;
    case KRAIT_PAGE_READONLY:
        return PROT_READ;
    case KRAIT_PAGE_READWRITE:
        return PROT_READ | PROT_WRITE;
    case KRAIT_PAGE_EXECUTE_READ:
        return PROT_READ | PROT_EXEC;
    case KRAIT_PAGE_EXECUTE_READWRITE:
        return PROT_READ | PROT_WRITE | PROT_EXEC;
    default:
        return PROT_READ | PROT_WRITE;
    }
}

UmaRegionRegistry& UmaRegionRegistry::Instance() {
    static UmaRegionRegistry instance;
    return instance;
}

size_t UmaRegionRegistry::PageCountFor(uint64_t size, uint32_t page_size) {
    const uint64_t ps = page_size > 0 ? page_size : 4096u;
    return static_cast<size_t>((size + ps - 1) / ps);
}

void UmaRegionRegistry::SetDirtyBits(UmaRegion& region, uint64_t start_va, uint64_t end_va) {
    const uint64_t region_end = region.base_va + region.size;
    const uint64_t lo = std::max(start_va, region.base_va);
    const uint64_t hi = std::min(end_va, region_end);
    if (lo >= hi || region.page_size == 0) {
        return;
    }
    const size_t first_page = static_cast<size_t>((lo - region.base_va) / region.page_size);
    const size_t last_page = static_cast<size_t>((hi - 1 - region.base_va) / region.page_size);
    for (size_t page = first_page; page <= last_page; ++page) {
        const size_t word = page / 64;
        const size_t bit = page % 64;
        if (word < region.dirty_bitmap.size()) {
            region.dirty_bitmap[word] |= (1ULL << bit);
        }
    }
}

UmaRegion* UmaRegionRegistry::FindContainingLocked(uint64_t va) {
    auto it = regions_.upper_bound(va);
    if (it == regions_.begin()) {
        return nullptr;
    }
    --it;
    const UmaRegion& r = it->second;
    if (va >= r.base_va && va < r.base_va + r.size) {
        return &it->second;
    }
    return nullptr;
}

const UmaRegion* UmaRegionRegistry::FindContainingLocked(uint64_t va) const {
    auto it = regions_.upper_bound(va);
    if (it == regions_.begin()) {
        return nullptr;
    }
    --it;
    const UmaRegion& r = it->second;
    if (va >= r.base_va && va < r.base_va + r.size) {
        return &r;
    }
    return nullptr;
}

bool UmaRegionRegistry::Register(UmaRegion region) {
    if (region.size == 0 || region.page_size == 0) {
        return false;
    }
    if (region.base_va + region.size < region.base_va) {
        return false;
    }
    const size_t pages = PageCountFor(region.size, region.page_size);
    region.dirty_bitmap.assign((pages + 63) / 64, 0);

    std::unique_lock lock(mutex_);
    auto next = regions_.lower_bound(region.base_va);
    if (next != regions_.end() && next->first < region.base_va + region.size) {
        return false;
    }
    if (next != regions_.begin()) {
        auto prev = std::prev(next);
        if (prev->second.base_va + prev->second.size > region.base_va) {
            return false;
        }
    }
    regions_.emplace(region.base_va, std::move(region));
    return true;
}

bool UmaRegionRegistry::Unregister(uint64_t base_va) {
    std::unique_lock lock(mutex_);
    return regions_.erase(base_va) > 0;
}

std::optional<UmaRegionSnapshot> UmaRegionRegistry::Lookup(uint64_t va) const {
    std::shared_lock lock(mutex_);
    const UmaRegion* r = FindContainingLocked(va);
    if (!r) {
        return std::nullopt;
    }
    return ToSnapshot(*r);
}

bool UmaRegionRegistry::UpdateProtect(uint64_t va, uint64_t size, uint32_t win_protect) {
    if (size == 0) {
        return false;
    }
    std::unique_lock lock(mutex_);
    UmaRegion* r = FindContainingLocked(va);
    if (!r) {
        return false;
    }
    r->win_protect = win_protect;
    return true;
}

void UmaRegionRegistry::MarkCpuDirtyRange(uint64_t va, uint64_t size) {
    if (size == 0) {
        return;
    }
    const uint64_t end = va + size;
    std::unique_lock lock(mutex_);
    auto it = regions_.lower_bound(va);
    if (it != regions_.begin()) {
        --it;
    }
    for (; it != regions_.end() && it->second.base_va < end; ++it) {
        SetDirtyBits(it->second, va, end);
    }
}

bool UmaRegionRegistry::MarkCpuRangeWritableBeforeKernelIo(uint64_t va, uint64_t size) {
    if (size == 0) {
        return false;
    }
    const uint64_t end = va + size;
    bool touched = false;
    std::unique_lock lock(mutex_);
    auto it = regions_.lower_bound(va);
    if (it != regions_.begin()) {
        --it;
    }
    for (; it != regions_.end() && it->second.base_va < end; ++it) {
        UmaRegion& r = it->second;
        const uint64_t lo = std::max(va, r.base_va);
        const uint64_t hi = std::min(end, r.base_va + r.size);
        if (lo >= hi) {
            continue;
        }
        if (r.owned_mapping) {
            const uint64_t ps = HostPageSize();
            const uint64_t aligned_lo = AlignDown(lo, ps);
            const uint64_t aligned_hi = AlignUp(hi, ps);
            ::mprotect(reinterpret_cast<void*>(aligned_lo), aligned_hi - aligned_lo, PROT_READ | PROT_WRITE);
        }
        SetDirtyBits(r, lo, hi);
        r.pre_io_writable_count += 1;
        touched = true;
    }
    return touched;
}

void UmaRegionRegistry::DrainDirtyRanges(uint64_t base_va, std::vector<PageRange>& out) {
    std::unique_lock lock(mutex_);
    auto it = regions_.find(base_va);
    if (it == regions_.end()) {
        return;
    }
    UmaRegion& r = it->second;
    const size_t total_pages = PageCountFor(r.size, r.page_size);
    bool in_run = false;
    uint64_t run_start = 0;

    for (size_t page = 0; page < total_pages; ++page) {
        const size_t word = page / 64;
        const uint64_t mask = 1ULL << (page % 64);
        const bool dirty = (r.dirty_bitmap[word] & mask) != 0;
        if (dirty) {
            r.dirty_bitmap[word] &= ~mask;
            if (!in_run) {
                in_run = true;
                run_start = static_cast<uint64_t>(page) * r.page_size;
            }
        } else if (in_run) {
            const uint64_t run_end = std::min(static_cast<uint64_t>(page) * r.page_size, r.size);
            out.push_back(PageRange{run_start, run_end - run_start});
            in_run = false;
        }
    }
    if (in_run) {
        out.push_back(PageRange{run_start, r.size - run_start});
    }
}

bool UmaRegionRegistry::BindVulkanBuffer(uint64_t base_va, uint64_t vk_buffer, uint64_t vk_device_addr) {
    std::unique_lock lock(mutex_);
    auto it = regions_.find(base_va);
    if (it == regions_.end()) {
        return false;
    }
    it->second.vk_buffer = vk_buffer;
    it->second.vk_device_addr = vk_device_addr;
    return true;
}

std::vector<UmaRegionSnapshot> UmaRegionRegistry::SnapshotAll() const {
    std::shared_lock lock(mutex_);
    std::vector<UmaRegionSnapshot> out;
    out.reserve(regions_.size());
    for (const auto& [_, r] : regions_) {
        out.push_back(ToSnapshot(r));
    }
    return out;
}

size_t UmaRegionRegistry::RegionCount() const {
    std::shared_lock lock(mutex_);
    return regions_.size();
}

uint64_t UmaRegionRegistry::TotalAllocatedBytes() const {
    std::shared_lock lock(mutex_);
    uint64_t total = 0;
    for (const auto& [_, r] : regions_) {
        total += r.size;
    }
    return total;
}

void UmaRegionRegistry::Clear() {
    std::unique_lock lock(mutex_);
    regions_.clear();
}

} // namespace krait

extern "C" {

KRAIT_MS_ABI void* XMemVirtualAlloc(void* base, uint64_t size, uint32_t alloc_type, uint32_t protect) {
    if (size == 0) {
        return nullptr;
    }

    uint32_t logical_page = static_cast<uint32_t>(krait::HostPageSize());
    if (alloc_type & KRAIT_MEM_LARGE_PAGES) {
        logical_page = 2097152u;
    } else if (alloc_type & KRAIT_MEM_GRAPHICS) {
        logical_page = 65536u;
    }
    const uint64_t aligned_size = (size + logical_page - 1) & ~(static_cast<uint64_t>(logical_page) - 1);
    const int posix_prot = krait::WinProtectToPosix(protect);

    void* ptr = ::mmap(base, aligned_size, posix_prot, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (ptr == MAP_FAILED) {
        return nullptr;
    }

    krait::UmaRegion region{};
    region.base_va = reinterpret_cast<uint64_t>(ptr);
    region.size = aligned_size;
    region.page_size = logical_page;
    region.win_protect = protect;
    region.owned_mapping = true;
    if (alloc_type & KRAIT_MEM_GRAPHICS) {
        region.flags |= KRAIT_UMA_MEM_GRAPHICS;
    }
    if (alloc_type & KRAIT_MEM_LARGE_PAGES) {
        region.flags |= KRAIT_UMA_PAGE_2M;
    } else if (alloc_type & KRAIT_MEM_GRAPHICS) {
        region.flags |= KRAIT_UMA_PAGE_64K;
    }
    if (protect & KRAIT_PAGE_GPU_COHERENT) {
        region.flags |= KRAIT_UMA_GPU_COHERENT;
    }
    if (protect & KRAIT_PAGE_GPU_READONLY) {
        region.flags |= KRAIT_UMA_GPU_READONLY;
    }
    if (protect & KRAIT_PAGE_WRITECOMBINE) {
        region.flags |= KRAIT_UMA_WRITE_COMBINE;
    }

    if (!krait::UmaRegionRegistry::Instance().Register(std::move(region))) {
        ::munmap(ptr, aligned_size);
        return nullptr;
    }
    return ptr;
}

KRAIT_MS_ABI int32_t XMemVirtualFree(void* base, uint64_t size, uint32_t free_type) {
    (void)size;
    if (!base || (free_type & KRAIT_MEM_RELEASE) == 0) {
        return 0;
    }
    const uint64_t va = reinterpret_cast<uint64_t>(base);
    auto snap = krait::UmaRegionRegistry::Instance().Lookup(va);
    if (!snap || snap->base_va != va) {
        return 0;
    }
    krait::UmaRegionRegistry::Instance().Unregister(va);
    if (snap->owned_mapping) {
        return ::munmap(base, snap->size) == 0 ? 1 : 0;
    }
    return 1;
}

KRAIT_MS_ABI int32_t XMemVirtualProtect(void* base, uint64_t size, uint32_t new_protect, uint32_t* old_protect) {
    if (!base || size == 0) {
        return 0;
    }
    const uint64_t va = reinterpret_cast<uint64_t>(base);
    auto snap = krait::UmaRegionRegistry::Instance().Lookup(va);
    if (!snap) {
        return 0;
    }
    if (old_protect) {
        *old_protect = snap->win_protect;
    }
    const uint64_t ps = krait::HostPageSize();
    const uint64_t aligned_start = va & ~(ps - 1);
    const uint64_t aligned_end = (va + size + ps - 1) & ~(ps - 1);
    if (::mprotect(reinterpret_cast<void*>(aligned_start), aligned_end - aligned_start,
                   krait::WinProtectToPosix(new_protect)) != 0) {
        return 0;
    }
    krait::UmaRegionRegistry::Instance().UpdateProtect(va, size, new_protect);
    return 1;
}

KRAIT_MS_ABI int32_t XMemVirtualQuery(const void* addr, struct krait_uma_query_params* out) {
    if (!out || out->abi_version != KRAIT_UNIX_ABI_VERSION) {
        return KRAIT_STATUS_ABI_MISMATCH;
    }
    const uint64_t va = reinterpret_cast<uint64_t>(addr);
    auto snap = krait::UmaRegionRegistry::Instance().Lookup(va);
    out->query_va = va;
    if (!snap) {
        out->out_found = 0;
        out->out_status = KRAIT_STATUS_NOT_FOUND;
        return KRAIT_STATUS_NOT_FOUND;
    }
    out->out_found = 1;
    out->out_base_va = snap->base_va;
    out->out_size = snap->size;
    out->out_flags = snap->flags;
    out->out_page_size_bytes = snap->page_size;
    out->out_win_protect = snap->win_protect;
    out->out_status = KRAIT_STATUS_SUCCESS;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void* XMemAlloc(uint64_t size, uint64_t attributes) {
    (void)attributes;
    return XMemVirtualAlloc(nullptr, size, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
                            KRAIT_PAGE_READWRITE);
}

KRAIT_MS_ABI void XMemFree(void* ptr, uint64_t attributes) {
    (void)attributes;
    XMemVirtualFree(ptr, 0, KRAIT_MEM_RELEASE);
}

KRAIT_MS_ABI void* KraitVirtualAlloc(void* base, uint64_t size, uint32_t alloc_type, uint32_t protect) {
    if (alloc_type & KRAIT_MEM_GRAPHICS) {
        return XMemVirtualAlloc(base, size, alloc_type, protect);
    }
    return XMemVirtualAlloc(base, size, alloc_type, protect);
}

KRAIT_MS_ABI int32_t KraitVirtualFree(void* base, uint64_t size, uint32_t free_type) {
    return XMemVirtualFree(base, size, free_type);
}

} // extern "C"
