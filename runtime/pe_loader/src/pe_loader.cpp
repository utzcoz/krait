// SPDX-License-Identifier: GPL-3.0-only
#include "krait/pe_loader.hpp"

#include <sys/mman.h>

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <vector>

#include "krait_pe_abi.h"

namespace krait {

namespace {

constexpr uint16_t kMachineAmd64 = 0x8664;
constexpr uint16_t kPe32PlusMagic = 0x020B;
constexpr uint16_t kSubsystemGui = 2;
constexpr uint16_t kSubsystemCui = 3;

constexpr uint32_t kDirImport = 1;
constexpr uint32_t kDirBaseReloc = 5;

constexpr uint32_t kScnMemExecute = 0x20000000u;
constexpr uint32_t kScnMemRead = 0x40000000u;
constexpr uint32_t kScnMemWrite = 0x80000000u;

constexpr uint16_t kRelBasedAbsolute = 0;
constexpr uint16_t kRelBasedHighLow = 3;
constexpr uint16_t kRelBasedDir64 = 10;

KRAIT_MS_ABI int64_t MissingImportStub(void) {
    return 0;
}

uint16_t ReadU16(const uint8_t* p) {
    uint16_t v = 0;
    std::memcpy(&v, p, sizeof(v));
    return v;
}

uint32_t ReadU32(const uint8_t* p) {
    uint32_t v = 0;
    std::memcpy(&v, p, sizeof(v));
    return v;
}

uint64_t ReadU64(const uint8_t* p) {
    uint64_t v = 0;
    std::memcpy(&v, p, sizeof(v));
    return v;
}

std::string JsonEscape(const std::string& s) {
    std::string out;
    out.reserve(s.size());
    for (char ch : s) {
        if (ch == '"' || ch == '\\') {
            out.push_back('\\');
        }
        out.push_back(ch);
    }
    return out;
}

struct ImageDataDirectory {
    uint32_t rva;
    uint32_t size;
};

struct SectionHeader {
    uint32_t virtual_size;
    uint32_t virtual_address;
    uint32_t raw_size;
    uint32_t raw_offset;
    uint32_t characteristics;
};

} // namespace

LoadedPe::~LoadedPe() {
    if (mapped_base && image_size > 0) {
        ::munmap(mapped_base, image_size);
    }
}

LoadedPe::LoadedPe(LoadedPe&& other) noexcept
    : mapped_base(other.mapped_base), image_size(other.image_size), preferred_image_base(other.preferred_image_base),
      entry_point_rva(other.entry_point_rva), subsystem(other.subsystem),
      unresolved_imports(std::move(other.unresolved_imports)), resolved_import_count(other.resolved_import_count) {
    other.mapped_base = nullptr;
    other.image_size = 0;
}

LoadedPe& LoadedPe::operator=(LoadedPe&& other) noexcept {
    if (this != &other) {
        if (mapped_base && image_size > 0) {
            ::munmap(mapped_base, image_size);
        }
        mapped_base = other.mapped_base;
        image_size = other.image_size;
        preferred_image_base = other.preferred_image_base;
        entry_point_rva = other.entry_point_rva;
        subsystem = other.subsystem;
        unresolved_imports = std::move(other.unresolved_imports);
        resolved_import_count = other.resolved_import_count;
        other.mapped_base = nullptr;
        other.image_size = 0;
    }
    return *this;
}

std::string SymbolTable::NormalizeDll(const std::string& dll) {
    std::string out = dll;
    std::transform(out.begin(), out.end(), out.begin(),
                   [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
    return out;
}

void SymbolTable::RegisterNamed(const std::string& dll, const std::string& symbol, void* addr) {
    named_[NormalizeDll(dll) + "::" + symbol] = addr;
}

void SymbolTable::RegisterOrdinal(const std::string& dll, uint16_t ordinal, void* addr) {
    ordinals_[NormalizeDll(dll) + "::#" + std::to_string(ordinal)] = addr;
}

void* SymbolTable::LookupNamed(const std::string& dll, const std::string& symbol) const {
    auto it = named_.find(NormalizeDll(dll) + "::" + symbol);
    return it == named_.end() ? nullptr : it->second;
}

void* SymbolTable::LookupOrdinal(const std::string& dll, uint16_t ordinal) const {
    auto it = ordinals_.find(NormalizeDll(dll) + "::#" + std::to_string(ordinal));
    return it == ordinals_.end() ? nullptr : it->second;
}

bool PeLoader::LoadFile(const std::string& path, const SymbolTable& symbols, LoadedPe& out, std::string& error) {
    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (!in) {
        error = "failed to open PE file: " + path;
        return false;
    }
    const std::streamsize sz = in.tellg();
    if (sz <= 0) {
        error = "PE file is empty: " + path;
        return false;
    }
    in.seekg(0, std::ios::beg);
    std::vector<uint8_t> bytes(static_cast<size_t>(sz));
    if (!in.read(reinterpret_cast<char*>(bytes.data()), sz)) {
        error = "failed to read PE file: " + path;
        return false;
    }
    return LoadBuffer(bytes.data(), bytes.size(), symbols, out, error);
}

bool PeLoader::LoadBuffer(const uint8_t* data, size_t size, const SymbolTable& symbols, LoadedPe& out,
                          std::string& error) {
    if (!data || size < 64 || data[0] != 'M' || data[1] != 'Z') {
        error = "invalid DOS header";
        return false;
    }
    const uint32_t pe_off = ReadU32(data + 0x3C);
    if (static_cast<size_t>(pe_off) + 24 > size || std::memcmp(data + pe_off, "PE\0\0", 4) != 0) {
        error = "invalid PE signature";
        return false;
    }

    const uint8_t* coff = data + pe_off + 4;
    const uint16_t machine = ReadU16(coff);
    const uint16_t num_sections = ReadU16(coff + 2);
    const uint16_t opt_size = ReadU16(coff + 16);
    if (machine != kMachineAmd64) {
        error = "only AMD64 PE32+ binaries are supported";
        return false;
    }

    const uint8_t* opt = coff + 20;
    if (static_cast<size_t>(pe_off) + 24 + opt_size > size || opt_size < 112) {
        error = "truncated PE32+ optional header";
        return false;
    }
    if (ReadU16(opt) != kPe32PlusMagic) {
        error = "expected PE32+ optional header magic";
        return false;
    }

    const uint32_t entry_rva = ReadU32(opt + 16);
    const uint64_t image_base = ReadU64(opt + 24);
    const uint32_t size_of_image = ReadU32(opt + 56);
    const uint32_t size_of_headers = ReadU32(opt + 60);
    const uint16_t subsystem = ReadU16(opt + 68);
    const uint32_t num_dirs = ReadU32(opt + 108);

    if (subsystem != KRAIT_IMAGE_SUBSYSTEM_XBOX && subsystem != kSubsystemGui && subsystem != kSubsystemCui) {
        error = "unsupported PE subsystem: " + std::to_string(subsystem);
        return false;
    }
    if (size_of_image == 0 || size_of_headers > size || size_of_headers > size_of_image) {
        error = "invalid image or header size";
        return false;
    }

    auto get_dir = [&](uint32_t idx) -> ImageDataDirectory {
        if (idx >= num_dirs || 112 + (idx + 1) * 8 > opt_size) {
            return ImageDataDirectory{0, 0};
        }
        return ImageDataDirectory{
            ReadU32(opt + 112 + idx * 8),
            ReadU32(opt + 112 + idx * 8 + 4),
        };
    };

    const uint8_t* sec_table = opt + opt_size;
    if (static_cast<size_t>(sec_table - data) + static_cast<size_t>(num_sections) * 40 > size) {
        error = "truncated section header table";
        return false;
    }

    std::vector<SectionHeader> sections;
    sections.reserve(num_sections);
    for (uint16_t i = 0; i < num_sections; ++i) {
        const uint8_t* s = sec_table + static_cast<size_t>(i) * 40;
        sections.push_back(SectionHeader{
            .virtual_size = ReadU32(s + 8),
            .virtual_address = ReadU32(s + 12),
            .raw_size = ReadU32(s + 16),
            .raw_offset = ReadU32(s + 20),
            .characteristics = ReadU32(s + 36),
        });
    }

    void* mapping = ::mmap(reinterpret_cast<void*>(image_base), size_of_image, PROT_READ | PROT_WRITE,
                           MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (mapping == MAP_FAILED) {
        mapping = ::mmap(nullptr, size_of_image, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    }
    if (mapping == MAP_FAILED) {
        error = "mmap failed for PE image";
        return false;
    }

    LoadedPe image;
    image.mapped_base = static_cast<uint8_t*>(mapping);
    image.image_size = size_of_image;
    image.preferred_image_base = image_base;
    image.entry_point_rva = entry_rva;
    image.subsystem = subsystem;

    std::memcpy(image.mapped_base, data, size_of_headers);
    for (const SectionHeader& s : sections) {
        if (s.raw_size == 0) {
            continue;
        }
        if (static_cast<size_t>(s.raw_offset) + s.raw_size > size ||
            static_cast<size_t>(s.virtual_address) + s.raw_size > size_of_image) {
            error = "section exceeds image or file bounds";
            return false;
        }
        std::memcpy(image.mapped_base + s.virtual_address, data + s.raw_offset, s.raw_size);
    }

    const int64_t reloc_delta =
        static_cast<int64_t>(reinterpret_cast<uintptr_t>(image.mapped_base)) - static_cast<int64_t>(image_base);
    const ImageDataDirectory reloc_dir = get_dir(kDirBaseReloc);
    if (reloc_delta != 0 && reloc_dir.rva != 0 && reloc_dir.size >= 8) {
        if (static_cast<size_t>(reloc_dir.rva) + reloc_dir.size > size_of_image) {
            error = "relocation directory out of bounds";
            return false;
        }
        size_t pos = 0;
        while (pos + 8 <= reloc_dir.size) {
            const uint8_t* block = image.mapped_base + reloc_dir.rva + pos;
            const uint32_t page_rva = ReadU32(block);
            const uint32_t block_size = ReadU32(block + 4);
            if (block_size < 8 || pos + block_size > reloc_dir.size) {
                break;
            }
            const size_t entries = (block_size - 8) / 2;
            for (size_t i = 0; i < entries; ++i) {
                const uint16_t entry = ReadU16(block + 8 + i * 2);
                const uint16_t type = entry >> 12;
                const uint16_t offset = entry & 0x0FFFu;
                const size_t target_rva = static_cast<size_t>(page_rva) + offset;
                if (type == kRelBasedAbsolute) {
                    continue;
                }
                if (type == kRelBasedDir64 && target_rva + 8 <= size_of_image) {
                    uint64_t val = ReadU64(image.mapped_base + target_rva);
                    val = static_cast<uint64_t>(static_cast<int64_t>(val) + reloc_delta);
                    std::memcpy(image.mapped_base + target_rva, &val, sizeof(val));
                } else if (type == kRelBasedHighLow && target_rva + 4 <= size_of_image) {
                    uint32_t val = ReadU32(image.mapped_base + target_rva);
                    val = static_cast<uint32_t>(static_cast<int64_t>(val) + reloc_delta);
                    std::memcpy(image.mapped_base + target_rva, &val, sizeof(val));
                }
            }
            pos += block_size;
        }
    }

    const ImageDataDirectory imp_dir = get_dir(kDirImport);
    if (imp_dir.rva != 0 && imp_dir.size >= 20) {
        if (static_cast<size_t>(imp_dir.rva) + imp_dir.size > size_of_image) {
            error = "import directory out of bounds";
            return false;
        }
        size_t pos = 0;
        while (pos + 20 <= imp_dir.size) {
            const uint8_t* desc = image.mapped_base + imp_dir.rva + pos;
            const uint32_t orig_thunk_rva = ReadU32(desc);
            const uint32_t name_rva = ReadU32(desc + 12);
            const uint32_t iat_rva = ReadU32(desc + 16);
            pos += 20;
            if (orig_thunk_rva == 0 && name_rva == 0 && iat_rva == 0) {
                break;
            }
            if (name_rva >= size_of_image || iat_rva >= size_of_image) {
                error = "import descriptor RVA out of bounds";
                return false;
            }
            const char* dll_name_cstr = reinterpret_cast<const char*>(image.mapped_base + name_rva);
            const std::string dll_name(dll_name_cstr);
            const uint32_t lookup_rva = orig_thunk_rva != 0 ? orig_thunk_rva : iat_rva;
            size_t idx = 0;
            while (lookup_rva + (idx + 1) * 8 <= size_of_image && iat_rva + (idx + 1) * 8 <= size_of_image) {
                const uint64_t entry = ReadU64(image.mapped_base + lookup_rva + idx * 8);
                if (entry == 0) {
                    break;
                }
                void* resolved = nullptr;
                if ((entry & (1ULL << 63)) != 0) {
                    const uint16_t ordinal = static_cast<uint16_t>(entry & 0xFFFFu);
                    resolved = symbols.LookupOrdinal(dll_name, ordinal);
                    if (!resolved) {
                        image.unresolved_imports.push_back(UnresolvedImport{dll_name, "#" + std::to_string(ordinal)});
                    }
                } else {
                    const uint32_t ibn_rva = static_cast<uint32_t>(entry & 0x7FFFFFFFu);
                    if (ibn_rva + 2 >= size_of_image) {
                        error = "import-by-name RVA out of bounds";
                        return false;
                    }
                    const char* sym_name = reinterpret_cast<const char*>(image.mapped_base + ibn_rva + 2);
                    resolved = symbols.LookupNamed(dll_name, sym_name);
                    if (!resolved) {
                        image.unresolved_imports.push_back(UnresolvedImport{dll_name, sym_name});
                    }
                }
                if (resolved) {
                    image.resolved_import_count += 1;
                } else {
                    resolved = reinterpret_cast<void*>(&MissingImportStub);
                }
                const uint64_t ptr_val = reinterpret_cast<uint64_t>(resolved);
                std::memcpy(image.mapped_base + iat_rva + idx * 8, &ptr_val, sizeof(ptr_val));
                idx += 1;
            }
        }
    }

    for (const SectionHeader& s : sections) {
        const uint64_t span = std::max(s.virtual_size, s.raw_size);
        if (span == 0) {
            continue;
        }
        const uint64_t start = reinterpret_cast<uint64_t>(image.mapped_base) + s.virtual_address;
        const uint64_t aligned_start = start & ~4095ULL;
        const uint64_t aligned_end = (start + span + 4095ULL) & ~4095ULL;
        int prot = 0;
        if (s.characteristics & kScnMemRead)
            prot |= PROT_READ;
        if (s.characteristics & kScnMemWrite)
            prot |= PROT_WRITE;
        if (s.characteristics & kScnMemExecute)
            prot |= PROT_EXEC;
        if (prot == 0)
            prot = PROT_READ;
        ::mprotect(reinterpret_cast<void*>(aligned_start), aligned_end - aligned_start, prot);
    }

    out = std::move(image);
    return true;
}

int32_t PeLoader::Execute(const LoadedPe& image) {
    using EntryFn = int32_t(KRAIT_MS_ABI*)(void);
    auto entry = reinterpret_cast<EntryFn>(image.mapped_base + image.entry_point_rva);
    return entry();
}

bool PeLoader::WriteImportReport(const LoadedPe& image, const std::string& output_path) {
    std::ofstream out(output_path);
    if (!out) {
        return false;
    }
    out << "{\n";
    out << "  \"subsystem\": " << image.subsystem << ",\n";
    out << "  \"resolved_count\": " << image.resolved_import_count << ",\n";
    out << "  \"unresolved\": [";
    for (size_t i = 0; i < image.unresolved_imports.size(); ++i) {
        if (i > 0) {
            out << ", ";
        }
        out << "{\"dll\": \"" << JsonEscape(image.unresolved_imports[i].dll) << "\", \"symbol\": \""
            << JsonEscape(image.unresolved_imports[i].symbol) << "\"}";
    }
    out << "]\n}\n";
    return out.good();
}

} // namespace krait
