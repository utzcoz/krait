// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_PE_LOADER_HPP
#define KRAIT_PE_LOADER_HPP

#include <cstdint>
#include <mutex>
#include <string>
#include <unordered_map>
#include <utility>
#include <vector>

namespace krait {

struct UnresolvedImport {
    std::string dll;
    std::string symbol;
    uint64_t call_count = 0;
    uint64_t first_caller_rva = 0;
};

struct StubTableState {
    uint64_t image_base = 0;
    uint64_t image_size = 0;
    std::mutex mutex;
    std::vector<UnresolvedImport> entries;
};

struct LoadedPe {
    uint8_t* mapped_base = nullptr;
    size_t image_size = 0;
    uint64_t preferred_image_base = 0;
    uint32_t entry_point_rva = 0;
    uint16_t subsystem = 0;
    std::vector<UnresolvedImport> unresolved_imports;
    size_t resolved_import_count = 0;
    size_t delay_import_count = 0;
    size_t exception_entry_count = 0;
    std::vector<uint64_t> tls_callbacks;
    uint8_t* stub_page = nullptr;
    size_t stub_page_size = 0;
    StubTableState* stub_state = nullptr;

    ~LoadedPe();
    LoadedPe() = default;
    LoadedPe(const LoadedPe&) = delete;
    LoadedPe& operator=(const LoadedPe&) = delete;
    LoadedPe(LoadedPe&& other) noexcept;
    LoadedPe& operator=(LoadedPe&& other) noexcept;
};

class SymbolTable {
  public:
    void RegisterNamed(const std::string& dll, const std::string& symbol, void* addr);
    void RegisterOrdinal(const std::string& dll, uint16_t ordinal, void* addr);
    void RegisterAlias(const std::string& alias_dll, const std::string& target_dll);
    void* LookupNamed(const std::string& dll, const std::string& symbol) const;
    void* LookupOrdinal(const std::string& dll, uint16_t ordinal) const;

  private:
    static std::string NormalizeDll(const std::string& dll);
    std::vector<std::string> ResolveCandidateDlls(const std::string& dll) const;

    std::unordered_map<std::string, void*> named_;
    std::unordered_map<std::string, void*> ordinals_;
    std::unordered_map<std::string, std::string> aliases_;
};

class PeLoader {
  public:
    static bool LoadFile(const std::string& path, const SymbolTable& symbols, LoadedPe& out, std::string& error);
    static bool LoadBuffer(const uint8_t* data, size_t size, const SymbolTable& symbols, LoadedPe& out,
                           std::string& error);
    static int32_t Execute(const LoadedPe& image);
    static void SyncUnresolvedStats(LoadedPe& image);
    static bool WriteImportReport(LoadedPe& image, const std::string& output_path);
    static void LogMissingImportSummary(LoadedPe& image);
};

} // namespace krait

#endif // KRAIT_PE_LOADER_HPP
