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
constexpr uint32_t kDirException = 3;
constexpr uint32_t kDirBaseReloc = 5;
constexpr uint32_t kDirTls = 9;
constexpr uint32_t kDirDelayImport = 13;
constexpr size_t kStubSlotSize = 64;

constexpr uint32_t kScnMemExecute = 0x20000000u;
constexpr uint32_t kScnMemRead = 0x40000000u;
constexpr uint32_t kScnMemWrite = 0x80000000u;

constexpr uint16_t kRelBasedAbsolute = 0;
constexpr uint16_t kRelBasedHighLow = 3;
constexpr uint16_t kRelBasedDir64 = 10;

[[gnu::noinline]] void RecordMissingImportCallImpl(void* state_ptr, uint32_t slot_idx, uint64_t caller_rip) {
    auto* state = static_cast<StubTableState*>(state_ptr);
    if (!state) {
        return;
    }
    std::lock_guard<std::mutex> lock(state->mutex);
    if (slot_idx >= state->entries.size()) {
        return;
    }
    auto& entry = state->entries[slot_idx];
    entry.call_count += 1;
    if (entry.first_caller_rva == 0 && caller_rip != 0) {
        if (caller_rip >= state->image_base && caller_rip < state->image_base + state->image_size) {
            entry.first_caller_rva = caller_rip - state->image_base;
        } else {
            entry.first_caller_rva = caller_rip;
        }
    }
}

extern "C" KRAIT_MS_ABI void KraitRecordMissingImportCall(void* state_ptr, uint32_t slot_idx, uint64_t caller_rip) {
    RecordMissingImportCallImpl(state_ptr, slot_idx, caller_rip);
}

void EmitMsAbiStub(uint8_t* dst, void* state_ptr, uint32_t slot_idx, void* helper_fn) {
#if defined(__x86_64__)
    size_t pos = 0;
    /* endbr64 */
    dst[pos++] = 0xF3;
    dst[pos++] = 0x0F;
    dst[pos++] = 0x1E;
    dst[pos++] = 0xFA;
    /* mov r8, [rsp] */
    dst[pos++] = 0x4C;
    dst[pos++] = 0x8B;
    dst[pos++] = 0x04;
    dst[pos++] = 0x24;
    /* mov rcx, imm64(state_ptr) */
    dst[pos++] = 0x48;
    dst[pos++] = 0xB9;
    const uint64_t st_val = reinterpret_cast<uint64_t>(state_ptr);
    std::memcpy(dst + pos, &st_val, 8);
    pos += 8;
    /* mov edx, imm32(slot_idx) */
    dst[pos++] = 0xBA;
    std::memcpy(dst + pos, &slot_idx, 4);
    pos += 4;
    /* mov rax, imm64(helper_fn) */
    dst[pos++] = 0x48;
    dst[pos++] = 0xB8;
    const uint64_t fn_val = reinterpret_cast<uint64_t>(helper_fn);
    std::memcpy(dst + pos, &fn_val, 8);
    pos += 8;
    /* sub rsp, 0x28 */
    dst[pos++] = 0x48;
    dst[pos++] = 0x83;
    dst[pos++] = 0xEC;
    dst[pos++] = 0x28;
    /* call rax */
    dst[pos++] = 0xFF;
    dst[pos++] = 0xD0;
    /* add rsp, 0x28 */
    dst[pos++] = 0x48;
    dst[pos++] = 0x83;
    dst[pos++] = 0xC4;
    dst[pos++] = 0x28;
    /* xor eax, eax */
    dst[pos++] = 0x31;
    dst[pos++] = 0xC0;
    /* ret */
    dst[pos++] = 0xC3;
#else
    (void)dst;
    (void)state_ptr;
    (void)slot_idx;
    (void)helper_fn;
#endif
}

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
    if (stub_page && stub_page_size > 0) {
        ::munmap(stub_page, stub_page_size);
    }
    delete stub_state;
    if (mapped_base && image_size > 0) {
        ::munmap(mapped_base, image_size);
    }
}

LoadedPe::LoadedPe(LoadedPe&& other) noexcept
    : mapped_base(other.mapped_base), image_size(other.image_size), preferred_image_base(other.preferred_image_base),
      entry_point_rva(other.entry_point_rva), subsystem(other.subsystem),
      unresolved_imports(std::move(other.unresolved_imports)), resolved_import_count(other.resolved_import_count),
      delay_import_count(other.delay_import_count), exception_entry_count(other.exception_entry_count),
      tls_callbacks(std::move(other.tls_callbacks)), stub_page(other.stub_page), stub_page_size(other.stub_page_size),
      stub_state(other.stub_state) {
    other.mapped_base = nullptr;
    other.image_size = 0;
    other.stub_page = nullptr;
    other.stub_page_size = 0;
    other.stub_state = nullptr;
}

LoadedPe& LoadedPe::operator=(LoadedPe&& other) noexcept {
    if (this != &other) {
        if (stub_page && stub_page_size > 0) {
            ::munmap(stub_page, stub_page_size);
        }
        delete stub_state;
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
        delay_import_count = other.delay_import_count;
        exception_entry_count = other.exception_entry_count;
        tls_callbacks = std::move(other.tls_callbacks);
        stub_page = other.stub_page;
        stub_page_size = other.stub_page_size;
        stub_state = other.stub_state;
        other.mapped_base = nullptr;
        other.image_size = 0;
        other.stub_page = nullptr;
        other.stub_page_size = 0;
        other.stub_state = nullptr;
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

void SymbolTable::RegisterAlias(const std::string& alias_dll, const std::string& target_dll) {
    aliases_[NormalizeDll(alias_dll)] = NormalizeDll(target_dll);
}

std::vector<std::string> SymbolTable::ResolveCandidateDlls(const std::string& dll) const {
    const std::string norm = NormalizeDll(dll);
    std::vector<std::string> candidates;
    auto push_unique = [&](const std::string& name) {
        if (std::find(candidates.begin(), candidates.end(), name) == candidates.end()) {
            candidates.push_back(name);
        }
    };
    push_unique(norm);
    if (auto it = aliases_.find(norm); it != aliases_.end()) {
        push_unique(it->second);
    }
    if (norm.rfind("api-ms-win-core-", 0) == 0 || norm.rfind("ext-ms-win-", 0) == 0) {
        push_unique("kernelx.dll");
        push_unique("xmem.dll");
    }
    if (std::find(candidates.begin(), candidates.end(), "kernelx.dll") != candidates.end()) {
        push_unique("xmem.dll");
    }
    return candidates;
}

void* SymbolTable::LookupNamed(const std::string& dll, const std::string& symbol) const {
    for (const std::string& candidate : ResolveCandidateDlls(dll)) {
        auto it = named_.find(candidate + "::" + symbol);
        if (it != named_.end()) {
            return it->second;
        }
    }
    return nullptr;
}

void* SymbolTable::LookupOrdinal(const std::string& dll, uint16_t ordinal) const {
    for (const std::string& candidate : ResolveCandidateDlls(dll)) {
        auto it = ordinals_.find(candidate + "::#" + std::to_string(ordinal));
        if (it != ordinals_.end()) {
            return it->second;
        }
    }
    return nullptr;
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

    std::vector<std::pair<uint32_t, uint32_t>> pending_stubs; /* (iat_rva, unresolved_idx) */
    auto resolve_import_table = [&](const std::string& dll_name, uint32_t lookup_rva, uint32_t iat_rva,
                                    bool is_delay) -> bool {
        size_t idx = 0;
        while (static_cast<size_t>(lookup_rva) + (idx + 1) * 8 <= size_of_image &&
               static_cast<size_t>(iat_rva) + (idx + 1) * 8 <= size_of_image) {
            const uint64_t entry = ReadU64(image.mapped_base + lookup_rva + idx * 8);
            if (entry == 0) {
                break;
            }
            void* resolved = nullptr;
            if ((entry & (1ULL << 63)) != 0) {
                const uint16_t ordinal = static_cast<uint16_t>(entry & 0xFFFFu);
                resolved = symbols.LookupOrdinal(dll_name, ordinal);
                if (!resolved) {
                    const uint32_t slot = static_cast<uint32_t>(image.unresolved_imports.size());
                    image.unresolved_imports.push_back(UnresolvedImport{dll_name, "#" + std::to_string(ordinal), 0, 0});
                    pending_stubs.emplace_back(static_cast<uint32_t>(iat_rva + idx * 8), slot);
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
                    const uint32_t slot = static_cast<uint32_t>(image.unresolved_imports.size());
                    image.unresolved_imports.push_back(UnresolvedImport{dll_name, sym_name, 0, 0});
                    pending_stubs.emplace_back(static_cast<uint32_t>(iat_rva + idx * 8), slot);
                }
            }
            if (resolved) {
                image.resolved_import_count += 1;
                if (is_delay) {
                    image.delay_import_count += 1;
                }
            } else {
                resolved = reinterpret_cast<void*>(&MissingImportStub);
            }
            const uint64_t ptr_val = reinterpret_cast<uint64_t>(resolved);
            std::memcpy(image.mapped_base + iat_rva + idx * 8, &ptr_val, sizeof(ptr_val));
            idx += 1;
        }
        return true;
    };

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
            const std::string dll_name(reinterpret_cast<const char*>(image.mapped_base + name_rva));
            const uint32_t lookup_rva = orig_thunk_rva != 0 ? orig_thunk_rva : iat_rva;
            if (!resolve_import_table(dll_name, lookup_rva, iat_rva, false)) {
                return false;
            }
        }
    }

    const ImageDataDirectory delay_dir = get_dir(kDirDelayImport);
    if (delay_dir.rva != 0 && delay_dir.size >= 32) {
        if (static_cast<size_t>(delay_dir.rva) + delay_dir.size > size_of_image) {
            error = "delay-import directory out of bounds";
            return false;
        }
        size_t pos = 0;
        while (pos + 32 <= delay_dir.size) {
            const uint8_t* desc = image.mapped_base + delay_dir.rva + pos;
            const uint32_t attrs = ReadU32(desc);
            const uint32_t raw_name = ReadU32(desc + 4);
            const uint32_t raw_iat = ReadU32(desc + 12);
            const uint32_t raw_int = ReadU32(desc + 16);
            pos += 32;
            if (raw_name == 0 && raw_iat == 0 && raw_int == 0) {
                break;
            }
            auto to_rva = [&](uint32_t field, uint32_t& out_rva) -> bool {
                if (field == 0) {
                    out_rva = 0;
                    return true;
                }
                if ((attrs & 1u) != 0) {
                    out_rva = field;
                    return true;
                }
                if (image_base <= 0xFFFFFFFFULL && field >= static_cast<uint32_t>(image_base)) {
                    out_rva = field - static_cast<uint32_t>(image_base);
                    return true;
                }
                return false;
            };
            uint32_t dll_rva = 0;
            uint32_t iat_rva = 0;
            uint32_t int_rva = 0;
            if (!to_rva(raw_name, dll_rva) || !to_rva(raw_iat, iat_rva) || !to_rva(raw_int, int_rva)) {
                error = "invalid legacy VA in delay-import descriptor";
                return false;
            }
            if (dll_rva >= size_of_image || iat_rva >= size_of_image || (int_rva != 0 && int_rva >= size_of_image)) {
                error = "delay-import descriptor RVA out of bounds";
                return false;
            }
            const std::string dll_name(reinterpret_cast<const char*>(image.mapped_base + dll_rva));
            const uint32_t lookup_rva = int_rva != 0 ? int_rva : iat_rva;
            if (!resolve_import_table(dll_name, lookup_rva, iat_rva, true)) {
                return false;
            }
        }
    }

    const ImageDataDirectory exc_dir = get_dir(kDirException);
    if (exc_dir.rva != 0 && exc_dir.size >= 12) {
        if (static_cast<size_t>(exc_dir.rva) + exc_dir.size > size_of_image) {
            error = "exception (.pdata) directory out of bounds";
            return false;
        }
        image.exception_entry_count = exc_dir.size / 12u;
    }

    if (!pending_stubs.empty()) {
        const size_t raw_sz = pending_stubs.size() * kStubSlotSize;
        const size_t page_sz = (raw_sz + 4095u) & ~4095ULL;
        void* stub_mem = ::mmap(nullptr, page_sz, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (stub_mem != MAP_FAILED) {
            image.stub_page = static_cast<uint8_t*>(stub_mem);
            image.stub_page_size = page_sz;
            image.stub_state = new StubTableState();
            image.stub_state->image_base = reinterpret_cast<uint64_t>(image.mapped_base);
            image.stub_state->image_size = image.image_size;
            image.stub_state->entries = image.unresolved_imports;
            for (const auto& [iat_off, slot] : pending_stubs) {
                uint8_t* slot_ptr = image.stub_page + static_cast<size_t>(slot) * kStubSlotSize;
                EmitMsAbiStub(slot_ptr, image.stub_state, slot, reinterpret_cast<void*>(&KraitRecordMissingImportCall));
                const uint64_t ptr_val = reinterpret_cast<uint64_t>(slot_ptr);
                std::memcpy(image.mapped_base + iat_off, &ptr_val, sizeof(ptr_val));
            }
            ::mprotect(image.stub_page, image.stub_page_size, PROT_READ | PROT_EXEC);
        }
    }

    const ImageDataDirectory tls_dir = get_dir(kDirTls);
    if (tls_dir.rva != 0 && tls_dir.size >= 40 && static_cast<size_t>(tls_dir.rva) + 40 <= size_of_image) {
        const uint64_t cb_array_va = ReadU64(image.mapped_base + tls_dir.rva + 24);
        const uint64_t img_lo = reinterpret_cast<uint64_t>(image.mapped_base);
        const uint64_t img_hi = img_lo + size_of_image;
        if (cb_array_va >= img_lo && cb_array_va + 8 <= img_hi) {
            const uint64_t max_cbs = std::min<uint64_t>(64u, (img_hi - cb_array_va) / 8u);
            for (uint64_t i = 0; i < max_cbs; ++i) {
                const uint64_t fn_va = ReadU64(reinterpret_cast<const uint8_t*>(cb_array_va + i * 8u));
                if (fn_va == 0) {
                    break;
                }
                if (fn_va >= img_lo && fn_va < img_hi) {
                    image.tls_callbacks.push_back(fn_va);
                }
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
    using TlsCallbackFn = void(KRAIT_MS_ABI*)(void* dll_handle, uint32_t reason, void* reserved);
    for (uint64_t cb_va : image.tls_callbacks) {
        auto cb = reinterpret_cast<TlsCallbackFn>(cb_va);
        cb(image.mapped_base, 1u /* DLL_PROCESS_ATTACH */, nullptr);
    }
    using EntryFn = int32_t(KRAIT_MS_ABI*)(void);
    auto entry = reinterpret_cast<EntryFn>(image.mapped_base + image.entry_point_rva);
    return entry();
}

void PeLoader::SyncUnresolvedStats(LoadedPe& image) {
    if (!image.stub_state) {
        return;
    }
    std::lock_guard<std::mutex> lock(image.stub_state->mutex);
    image.unresolved_imports = image.stub_state->entries;
}

bool PeLoader::WriteImportReport(LoadedPe& image, const std::string& output_path) {
    SyncUnresolvedStats(image);
    std::ofstream out(output_path);
    if (!out) {
        return false;
    }
    out << "{\n";
    out << "  \"subsystem\": " << image.subsystem << ",\n";
    out << "  \"resolved_count\": " << image.resolved_import_count << ",\n";
    out << "  \"delay_import_count\": " << image.delay_import_count << ",\n";
    out << "  \"exception_entry_count\": " << image.exception_entry_count << ",\n";
    out << "  \"unresolved\": [";
    for (size_t i = 0; i < image.unresolved_imports.size(); ++i) {
        if (i > 0) {
            out << ", ";
        }
        const auto& u = image.unresolved_imports[i];
        out << "{\"dll\": \"" << JsonEscape(u.dll) << "\", \"symbol\": \"" << JsonEscape(u.symbol)
            << "\", \"call_count\": " << u.call_count << ", \"first_caller_rva\": " << u.first_caller_rva << "}";
    }
    out << "]\n}\n";
    return out.good();
}

void PeLoader::LogMissingImportSummary(LoadedPe& image) {
    SyncUnresolvedStats(image);
    size_t called = 0;
    for (const auto& u : image.unresolved_imports) {
        if (u.call_count > 0) {
            called += 1;
            std::fprintf(stderr, "[krait:loader] missing import called: %s::%s count=%llu first_caller_rva=0x%llx\n",
                         u.dll.c_str(), u.symbol.c_str(), static_cast<unsigned long long>(u.call_count),
                         static_cast<unsigned long long>(u.first_caller_rva));
        }
    }
    if (called > 0) {
        std::fprintf(stderr, "[krait:loader] total missing imports invoked: %zu / %zu\n", called,
                     image.unresolved_imports.size());
    }
}

} // namespace krait
