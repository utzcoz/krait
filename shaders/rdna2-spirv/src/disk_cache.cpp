// SPDX-License-Identifier: GPL-3.0-only
#include "krait/shader/disk_cache.hpp"

#include <cerrno>
#include <climits>
#include <cstring>
#include <fcntl.h>
#include <filesystem>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>

namespace krait::shader {

namespace {

constexpr char kCacheMagic[4] = {'K', 'R', 'S', 'C'};
constexpr uint32_t kCacheVersion = 1u;

uint32_t ReadU32(const uint8_t* p) {
    uint32_t v = 0;
    std::memcpy(&v, p, sizeof(v));
    return v;
}

void AppendU32(std::vector<uint8_t>& out, uint32_t v) {
    const uint8_t* b = reinterpret_cast<const uint8_t*>(&v);
    out.insert(out.end(), b, b + sizeof(v));
}

bool WriteAll(int fd, const void* data, size_t len) {
    const auto* ptr = static_cast<const uint8_t*>(data);
    size_t done = 0;
    while (done < len) {
        const ssize_t n = ::write(fd, ptr + done, len - done);
        if (n < 0) {
            if (errno == EINTR) {
                continue;
            }
            return false;
        }
        if (n == 0) {
            return false;
        }
        done += static_cast<size_t>(n);
    }
    return true;
}

class ScopedFileLock {
  public:
    explicit ScopedFileLock(const std::string& path) {
        fd_ = ::open(path.c_str(), O_RDWR | O_CREAT, 0644);
        if (fd_ < 0) {
            return;
        }
        int rc = 0;
        do {
            rc = ::flock(fd_, LOCK_EX);
        } while (rc < 0 && errno == EINTR);
        if (rc < 0) {
            ::close(fd_);
            fd_ = -1;
            return;
        }
        locked_ = true;
    }

    ~ScopedFileLock() {
        if (fd_ >= 0) {
            if (locked_) {
                (void)::flock(fd_, LOCK_UN);
            }
            ::close(fd_);
        }
    }

    ScopedFileLock(const ScopedFileLock&) = delete;
    ScopedFileLock& operator=(const ScopedFileLock&) = delete;

    bool Valid() const { return fd_ >= 0 && locked_; }
    int Fd() const { return fd_; }

  private:
    int fd_ = -1;
    bool locked_ = false;
};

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

    ScopedFileLock flock(file_path_);
    if (!flock.Valid()) {
        return false;
    }
    struct stat st = {};
    if (::fstat(flock.Fd(), &st) != 0) {
        return false;
    }
    if (st.st_size >= 8) {
        return LoadExistingLocked(flock.Fd());
    }

    /* Fresh or truncated (< 8 byte) cache file: initialize clean KRSC header. */
    if (::ftruncate(flock.Fd(), 0) != 0 || ::lseek(flock.Fd(), 0, SEEK_SET) != 0) {
        return false;
    }
    uint8_t header[8]{};
    std::memcpy(header, kCacheMagic, 4);
    std::memcpy(header + 4, &kCacheVersion, sizeof(kCacheVersion));
    return WriteAll(flock.Fd(), header, sizeof(header));
}

void ShaderDiskCache::Close() {
    std::lock_guard<std::mutex> lock(mutex_);
    file_path_.clear();
    entries_.clear();
}

bool ShaderDiskCache::LoadExistingLocked(int fd) {
    struct stat st = {};
    if (::fstat(fd, &st) != 0 || st.st_size < 8) {
        return false;
    }
    const size_t fsize = static_cast<size_t>(st.st_size);
    std::vector<uint8_t> buf(fsize);
    if (::lseek(fd, 0, SEEK_SET) != 0) {
        return false;
    }
    size_t read_done = 0;
    while (read_done < fsize) {
        const ssize_t n = ::read(fd, buf.data() + read_done, fsize - read_done);
        if (n < 0) {
            if (errno == EINTR) {
                continue;
            }
            return false;
        }
        if (n == 0) {
            return false;
        }
        read_done += static_cast<size_t>(n);
    }
    if (std::memcmp(buf.data(), kCacheMagic, 4) != 0 || ReadU32(buf.data() + 4) != kCacheVersion) {
        return false;
    }

    size_t pos = 8;
    while (pos + 48 <= buf.size()) {
        const size_t entry_start = pos;
        ShaderCacheKey key{};
        std::memcpy(key.digest.data(), buf.data() + entry_start, 32);
        const uint32_t stage = ReadU32(buf.data() + entry_start + 32);
        const uint32_t backend = ReadU32(buf.data() + entry_start + 36);
        const uint32_t payload_sz = ReadU32(buf.data() + entry_start + 40);
        const uint32_t stored_crc = ReadU32(buf.data() + entry_start + 44);
        const size_t payload_start = entry_start + 48;
        if (payload_sz > buf.size() - payload_start) {
            stats_.corrupt_entries_skipped += 1;
            pos = entry_start;
            break;
        }
        const uint32_t actual_crc = ComputeCrc32(buf.data() + payload_start, payload_sz);
        if (actual_crc != stored_crc || stage > static_cast<uint32_t>(ShaderStage::RayTracing)) {
            stats_.corrupt_entries_skipped += 1;
            pos = payload_start + payload_sz;
            continue;
        }
        ShaderCacheEntry entry{};
        entry.stage = static_cast<ShaderStage>(stage);
        entry.backend_id = backend;
        entry.bytes.assign(buf.data() + payload_start, buf.data() + payload_start + payload_sz);
        entries_[key] = std::move(entry);
        pos = payload_start + payload_sz;
    }
    if (pos < buf.size()) {
        (void)::ftruncate(fd, static_cast<off_t>(pos));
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
    if (file_path_.empty() || bytes.size() > UINT32_MAX) {
        return false;
    }
    const uint32_t stage_u32 = static_cast<uint32_t>(stage);
    const uint32_t payload_sz = static_cast<uint32_t>(bytes.size());
    const uint32_t crc = ComputeCrc32(bytes.data(), bytes.size());

    std::vector<uint8_t> record;
    record.reserve(48u + bytes.size());
    record.insert(record.end(), key.digest.begin(), key.digest.end());
    AppendU32(record, stage_u32);
    AppendU32(record, backend_id);
    AppendU32(record, payload_sz);
    AppendU32(record, crc);
    record.insert(record.end(), bytes.begin(), bytes.end());

    ScopedFileLock flock(file_path_);
    if (!flock.Valid()) {
        return false;
    }
    const off_t orig_end = ::lseek(flock.Fd(), 0, SEEK_END);
    if (orig_end < 0) {
        return false;
    }
    if (!WriteAll(flock.Fd(), record.data(), record.size())) {
        (void)::ftruncate(flock.Fd(), orig_end);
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
