// SPDX-License-Identifier: GPL-3.0-only
#include "krait_test_assert.hpp"
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "krait/crash_handler.hpp"
#include "krait/pe_loader.hpp"
#include "krait/telemetry.hpp"
#include "krait/xmem.hpp"

namespace {

void WriteU16(std::vector<uint8_t>& buf, size_t off, uint16_t val) {
    std::memcpy(buf.data() + off, &val, sizeof(val));
}

void WriteU32(std::vector<uint8_t>& buf, size_t off, uint32_t val) {
    std::memcpy(buf.data() + off, &val, sizeof(val));
}

void WriteU64(std::vector<uint8_t>& buf, size_t off, uint64_t val) {
    std::memcpy(buf.data() + off, &val, sizeof(val));
}

/* Build a minimal AMD64 PE32+ with one missing import, one TLS callback, and a relocation block. */
std::vector<uint8_t> BuildSyntheticPeWithTlsAndMissingImport() {
    constexpr uint64_t kImageBase = 0x140000000ULL;
    constexpr uint32_t kTextRva = 0x1000u;
    constexpr uint32_t kDataRva = 0x2000u;
    constexpr uint32_t kRelocRva = 0x3000u;
    constexpr uint32_t kImageSize = 0x4000u;

    std::vector<uint8_t> pe(kImageSize, 0);
    pe[0] = 'M';
    pe[1] = 'Z';
    WriteU32(pe, 0x3C, 0x40);
    const size_t pe_off = 0x40;
    std::memcpy(pe.data() + pe_off, "PE\0\0", 4);

    const size_t coff = pe_off + 4;
    WriteU16(pe, coff + 0, 0x8664); // AMD64
    WriteU16(pe, coff + 2, 3);      // 3 sections
    WriteU16(pe, coff + 16, 240);   // PE32+ optional header size

    const size_t opt = coff + 20;
    WriteU16(pe, opt + 0, 0x020B);      // PE32+
    WriteU32(pe, opt + 16, kTextRva);   // EntryPoint RVA
    WriteU64(pe, opt + 24, kImageBase); // ImageBase
    WriteU32(pe, opt + 56, kImageSize); // SizeOfImage
    WriteU32(pe, opt + 60, 0x400);      // SizeOfHeaders
    WriteU16(pe, opt + 68, 14);         // IMAGE_SUBSYSTEM_XBOX
    WriteU32(pe, opt + 108, 16);        // NumberOfRvaAndSizes

    // Directory 1: Import
    WriteU32(pe, opt + 112 + 1 * 8, kDataRva);
    WriteU32(pe, opt + 112 + 1 * 8 + 4, 40);
    // Directory 5: BaseReloc
    WriteU32(pe, opt + 112 + 5 * 8, kRelocRva);
    WriteU32(pe, opt + 112 + 5 * 8 + 4, 12);
    // Directory 9: TLS
    WriteU32(pe, opt + 112 + 9 * 8, kDataRva + 0x100);
    WriteU32(pe, opt + 112 + 9 * 8 + 4, 40);

    auto write_sec = [&](size_t idx, const char* name, uint32_t rva, uint32_t sz, uint32_t ch) {
        const size_t s = opt + 240 + idx * 40;
        std::memcpy(pe.data() + s, name, std::strlen(name));
        WriteU32(pe, s + 8, sz);
        WriteU32(pe, s + 12, rva);
        WriteU32(pe, s + 16, sz);
        WriteU32(pe, s + 20, rva);
        WriteU32(pe, s + 36, ch);
    };
    write_sec(0, ".text", kTextRva, 0x1000, 0x60000020u); // RX
    write_sec(1, ".rdata", kDataRva, 0x1000, 0x40000040u);
    write_sec(2, ".reloc", kRelocRva, 0x1000, 0x40000040u);

    // .rdata: Import descriptor at kDataRva, INT/IAT at kDataRva+0x40, name at kDataRva+0x60, dll at kDataRva+0x80
    WriteU32(pe, kDataRva + 0, kDataRva + 0x40);  // OriginalFirstThunk
    WriteU32(pe, kDataRva + 12, kDataRva + 0x80); // Name
    WriteU32(pe, kDataRva + 16, kDataRva + 0x50); // FirstThunk (IAT)
    WriteU64(pe, kDataRva + 0x40, kDataRva + 0x60);
    WriteU64(pe, kDataRva + 0x50, kDataRva + 0x60);
    std::memcpy(pe.data() + kDataRva + 0x62, "MissingStubFunc", 16);
    std::memcpy(pe.data() + kDataRva + 0x80, "missing.dll", 12);

    // TLS directory at kDataRva+0x100; AddressOfCallBacks at +24 points to kDataRva+0x140
    WriteU64(pe, kDataRva + 0x100 + 24, kImageBase + kDataRva + 0x140);
    // Callback array has one entry pointing to kTextRva + 0x40 (sets byte at kDataRva+0x200 to 0x77)
    WriteU64(pe, kDataRva + 0x140, kImageBase + kTextRva + 0x40);
    WriteU64(pe, kDataRva + 0x148, 0);

    // Relocation entries for kDataRva + 0x118 and kDataRva + 0x140 (both DIR64 = type 10)
    WriteU32(pe, kRelocRva + 0, kDataRva);
    WriteU32(pe, kRelocRva + 4, 12);
    WriteU16(pe, kRelocRva + 8, static_cast<uint16_t>((10u << 12) | 0x118u));
    WriteU16(pe, kRelocRva + 10, static_cast<uint16_t>((10u << 12) | 0x140u));

    // Entry point at kTextRva (x86-64 ms_abi):
    // endbr64
    // sub rsp, 0x28
    // call qword ptr [rip + disp_to_iat]   (calls MissingStubFunc once)
    // call qword ptr [rip + disp_to_iat]   (calls MissingStubFunc twice)
    // mov eax, dword ptr [rip + disp_to_flag]
    // add rsp, 0x28
    // ret
    size_t p = kTextRva;
    pe[p++] = 0xF3;
    pe[p++] = 0x0F;
    pe[p++] = 0x1E;
    pe[p++] = 0xFA;
    pe[p++] = 0x48;
    pe[p++] = 0x83;
    pe[p++] = 0xEC;
    pe[p++] = 0x28;
    auto emit_call_rip = [&](uint32_t target_rva) {
        pe[p++] = 0xFF;
        pe[p++] = 0x15;
        const int32_t disp = static_cast<int32_t>(target_rva) - static_cast<int32_t>(p + 4);
        std::memcpy(pe.data() + p, &disp, 4);
        p += 4;
    };
    emit_call_rip(kDataRva + 0x50);
    emit_call_rip(kDataRva + 0x50);
    pe[p++] = 0x8B;
    pe[p++] = 0x05;
    const int32_t flag_disp = static_cast<int32_t>(kDataRva + 0x200) - static_cast<int32_t>(p + 4);
    std::memcpy(pe.data() + p, &flag_disp, 4);
    p += 4;
    pe[p++] = 0x48;
    pe[p++] = 0x83;
    pe[p++] = 0xC4;
    pe[p++] = 0x28;
    pe[p++] = 0xC3;

    // TLS callback at kTextRva + 0x40: endbr64, writes 0x77 to kDataRva + 0x200, then ret.
    size_t t = kTextRva + 0x40;
    pe[t++] = 0xF3;
    pe[t++] = 0x0F;
    pe[t++] = 0x1E;
    pe[t++] = 0xFA;
    pe[t++] = 0xC7;
    pe[t++] = 0x05;
    const int32_t tls_flag_disp = static_cast<int32_t>(kDataRva + 0x200) - static_cast<int32_t>(t + 8);
    std::memcpy(pe.data() + t, &tls_flag_disp, 4);
    t += 4;
    const uint32_t tls_marker = 0x77u;
    std::memcpy(pe.data() + t, &tls_marker, 4);
    t += 4;
    pe[t++] = 0xC3;

    // Make .rdata writable so TLS callback can write the marker.
    WriteU32(pe, opt + 240 + 1 * 40 + 36, 0xC0000040u);
    return pe;
}

} // namespace

int main() {
    const auto pe_bytes = BuildSyntheticPeWithTlsAndMissingImport();
    krait::SymbolTable symbols;
    krait::LoadedPe image;
    std::string error;
    KRAIT_CHECK(krait::PeLoader::LoadBuffer(pe_bytes.data(), pe_bytes.size(), symbols, image, error));
    KRAIT_CHECK(image.tls_callbacks.size() == 1);
    KRAIT_CHECK(image.unresolved_imports.size() == 1);

    const int32_t rc = krait::PeLoader::Execute(image);
    KRAIT_CHECK(rc == 0x77); // Proves TLS callback executed before entry point.

    const auto report_path = std::filesystem::temp_directory_path() / "krait_pe_loader_report.json";
    KRAIT_CHECK(krait::PeLoader::WriteImportReport(image, report_path.string()));
    KRAIT_CHECK(image.unresolved_imports[0].call_count == 2);
    KRAIT_CHECK(image.unresolved_imports[0].first_caller_rva > 0x1000u &&
                image.unresolved_imports[0].first_caller_rva < 0x1040u);

    std::ifstream in(report_path);
    const std::string json((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
    KRAIT_CHECK(json.find("\"call_count\": 2") != std::string::npos);
    KRAIT_CHECK(json.find("\"first_caller_rva\":") != std::string::npos);
    std::filesystem::remove(report_path);

    // Verify crash report formatter includes registers, UMA region, PIX breadcrumb, and backtrace.
    krait::SetCrashImageRange(reinterpret_cast<uint64_t>(image.mapped_base), image.image_size);
    void* mem = XMemVirtualAlloc(nullptr, 65536, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
                                 KRAIT_PAGE_READWRITE);
    PIXBeginEvent(nullptr, 0xFF0000FFu, "LoaderTest");
    krait::CrashContext ctx{};
    ctx.signal_number = 11;
    ctx.fault_va = reinterpret_cast<uint64_t>(mem) + 64;
    ctx.instruction_ptr = reinterpret_cast<uint64_t>(image.mapped_base) + 0x1000;
    ctx.rsp = 0x1000;
    ctx.rbp = 0x2000;
    ctx.rax = 0x33;
    ctx.backtrace_addrs = {reinterpret_cast<uint64_t>(image.mapped_base) + 0x1010};
    const std::string report = krait::FormatCrashReport(ctx);
    PIXEndEvent(nullptr);
    XMemVirtualFree(mem, 0, KRAIT_MEM_RELEASE);
    KRAIT_CHECK(report.find("regs: rsp=0x1000") != std::string::npos);
    KRAIT_CHECK(report.find("uma_region=base:") != std::string::npos);
    KRAIT_CHECK(report.find("pix_breadcrumb=LoaderTest") != std::string::npos);
    KRAIT_CHECK(report.find("<pe_image>+0x1010") != std::string::npos);

    std::puts("pe_loader_unit_test passed");
    return 0;
}
