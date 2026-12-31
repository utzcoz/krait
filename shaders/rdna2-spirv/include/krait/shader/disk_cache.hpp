// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_SHADER_DISK_CACHE_HPP
#define KRAIT_SHADER_DISK_CACHE_HPP

#include <cstdint>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

#include "krait/shader/container.hpp"

namespace krait::shader {

struct ShaderCacheEntry {
    ShaderStage stage = ShaderStage::Compute;
    uint32_t backend_id = 1;
    std::vector<uint8_t> bytes;
};

struct ShaderCacheStats {
    uint64_t hits = 0;
    uint64_t misses = 0;
    uint64_t stores = 0;
    uint64_t corrupt_entries_skipped = 0;
    uint64_t entry_count = 0;
};

class ShaderDiskCache {
  public:
    static uint32_t ComputeCrc32(const uint8_t* data, size_t size);

    bool Open(const std::string& file_path);
    void Close();

    bool Lookup(const ShaderCacheKey& key, ShaderCacheEntry& out);
    bool Store(const ShaderCacheKey& key, ShaderStage stage, uint32_t backend_id, const std::vector<uint8_t>& bytes);
    ShaderCacheStats Stats() const;
    const std::string& Path() const { return file_path_; }

  private:
    bool LoadExistingLocked(int fd);

    mutable std::mutex mutex_;
    std::string file_path_;
    std::unordered_map<ShaderCacheKey, ShaderCacheEntry, ShaderCacheKeyHash> entries_;
    ShaderCacheStats stats_{};
};

} // namespace krait::shader

#endif // KRAIT_SHADER_DISK_CACHE_HPP
