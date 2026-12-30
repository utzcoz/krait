// SPDX-License-Identifier: GPL-3.0-only
#include "krait/shader/disk_cache.hpp"

#include <cstring>
#include <filesystem>
#include <fstream>

namespace krait::shader {

namespace {

constexpr char kCacheMagic[4] = {'K', 'R', 'S', 'C'};
constexpr uint32_t kCacheVersion = 1u;

uint32_t ReadU32(const uint8_t* p) {
    uint32_t v = 0;
    std::memcpy(&v, p, sizeof(v));
    return v;
}

} // namespace

uint32_t ShaderDiskCache::ComputeCrc32(const uint8_t* data, size_t size) {
    uint32_t crc = 0xFFFFFFFFu;
    for (size_t i = 0; i < size; ++i) {
        crc ^= data[i];
        for (int bit = 0; bit < 8; ++bit) {
            const uint32_t mask = -(crc & 1u);
            crc = (crc >> 1) ^ (0xEDB88320u & mask);
        }
    }
    return ~crc;
}

bool ShaderDiskCache::Open(const std::string& file_path) {
    std::lock_guard<std::mutex> lock(mutex_);
    file_path_ = file_path;
    entries_.clear();
    stats_ = {};

    std::error_code ec;
    const auto parent = std::filesystem::path(file_path_).parent_path();
    if (!parent.empty()) {
        std::filesystem::create_directories(parent, ec);
    }

    if (std::filesystem::exists(file_path_, ec)) {
        return LoadExistingLocked();
    }

    std::ofstream out(file_path_, std::ios::binary | std::ios::trunc);
    if (!out) {
        return false;
    }
    out.write(kCacheMagic, 4);
    out.write(reinterpret_cast<const char*>(&kCacheVersion), sizeof(kCacheVersion));
    return out.good();
}

void ShaderDiskCache::Close() {
    std::lock_guard<std::mutex> lock(mutex_);
    file_path_.clear();
    entries_.clear();
}

bool ShaderDiskCache::LoadExistingLocked() {
    std::ifstream in(file_path_, std::ios::binary | std::ios::ate);
    if (!in) {
        return false;
    }
    const std::streamsize fsize = in.tellg();
    if (fsize < 8) {
        return false;
    }
    in.seekg(0, std::ios::beg);
    std::vector<uint8_t> buf(static_cast<size_t>(fsize));
    if (!in.read(reinterpret_cast<char*>(buf.data()), fsize)) {
        return false;
    }
    if (std::memcmp(buf.data(), kCacheMagic, 4) != 0 || ReadU32(buf.data() + 4) != kCacheVersion) {
        return false;
    }

    size_t pos = 8;
    while (pos + 48 <= buf.size()) {
        ShaderCacheKey key{};
        std::memcpy(key.digest.data(), buf.data() + pos, 32);
        const uint32_t stage = ReadU32(buf.data() + pos + 32);
        const uint32_t backend = ReadU32(buf.data() + pos + 36);
        const uint32_t payload_sz = ReadU32(buf.data() + pos + 40);
        const uint32_t stored_crc = ReadU32(buf.data() + pos + 44);
        pos += 48;
        if (pos + payload_sz > buf.size()) {
            stats_.corrupt_entries_skipped += 1;
            break;
        }
        const uint32_t actual_crc = ComputeCrc32(buf.data() + pos, payload_sz);
        if (actual_crc != stored_crc) {
            stats_.corrupt_entries_skipped += 1;
            pos += payload_sz;
            continue;
        }
        ShaderCacheEntry entry{};
        entry.stage = static_cast<ShaderStage>(stage);
        entry.backend_id = backend;
        entry.bytes.assign(buf.data() + pos, buf.data() + pos + payload_sz);
        entries_[key] = std::move(entry);
        pos += payload_sz;
    }
    in.close();
    if (pos < buf.size()) {
        std::error_code ec;
        std::filesystem::resize_file(file_path_, pos, ec);
    }
    stats_.entry_count = entries_.size();
    return true;
}

bool ShaderDiskCache::Lookup(const ShaderCacheKey& key, ShaderCacheEntry& out) {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = entries_.find(key);
    if (it == entries_.end()) {
        stats_.misses += 1;
        return false;
    }
    out = it->second;
    stats_.hits += 1;
    return true;
}

bool ShaderDiskCache::Store(const ShaderCacheKey& key, ShaderStage stage, uint32_t backend_id,
                            const std::vector<uint8_t>& bytes) {
    std::lock_guard<std::mutex> lock(mutex_);
    if (file_path_.empty()) {
        return false;
    }
    const uint32_t stage_u32 = static_cast<uint32_t>(stage);
    const uint32_t payload_sz = static_cast<uint32_t>(bytes.size());
    const uint32_t crc = ComputeCrc32(bytes.data(), bytes.size());

    std::ofstream out(file_path_, std::ios::binary | std::ios::app);
    if (!out) {
        return false;
    }
    out.write(reinterpret_cast<const char*>(key.digest.data()), 32);
    out.write(reinterpret_cast<const char*>(&stage_u32), sizeof(stage_u32));
    out.write(reinterpret_cast<const char*>(&backend_id), sizeof(backend_id));
    out.write(reinterpret_cast<const char*>(&payload_sz), sizeof(payload_sz));
    out.write(reinterpret_cast<const char*>(&crc), sizeof(crc));
    out.write(reinterpret_cast<const char*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
    if (!out.good()) {
        return false;
    }

    entries_[key] = ShaderCacheEntry{stage, backend_id, bytes};
    stats_.stores += 1;
    stats_.entry_count = entries_.size();
    return true;
}

ShaderCacheStats ShaderDiskCache::Stats() const {
    std::lock_guard<std::mutex> lock(mutex_);
    return stats_;
}

} // namespace krait::shader
