// SPDX-License-Identifier: GPL-3.0-only
#include "krait_test_assert.hpp"
#include <atomic>
#include <csignal>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <string>
#include <sys/mman.h>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>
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

int RunCrashChildMode(const char* mode) {
    if (std::strcmp(mode, "--crash-test-recover") == 0) {
        static std::atomic<int> g_rec_count{0};
        static uint8_t* g_guard_page = nullptr;
        g_guard_page = static_cast<uint8_t*>(::mmap(nullptr, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0));
        if (g_guard_page == MAP_FAILED) {
            return 90;
        }
        struct sigaction rec = {};
        rec.sa_flags = SA_SIGINFO | SA_NODEFER;
        sigemptyset(&rec.sa_mask);
        rec.sa_sigaction = [](int, siginfo_t* info, void*) {
            const uintptr_t addr = reinterpret_cast<uintptr_t>(info ? info->si_addr : nullptr);
            const uintptr_t page = reinterpret_cast<uintptr_t>(g_guard_page);
            if (g_guard_page && addr >= page && addr < page + 4096u) {
                ::mprotect(g_guard_page, 4096, PROT_READ | PROT_WRITE);
                g_rec_count.fetch_add(1, std::memory_order_relaxed);
                return;
            }
            struct sigaction dfl = {};
            dfl.sa_handler = SIG_DFL;
            sigemptyset(&dfl.sa_mask);
            ::sigaction(SIGSEGV, &dfl, nullptr);
        };
        ::sigaction(SIGSEGV, &rec, nullptr);
        krait::InstallCrashHandler();
        std::thread t1([&]() { g_guard_page[0] = 1; });
        std::thread t2([&]() { g_guard_page[1] = 2; });
        t1.join();
        t2.join();
        if (g_rec_count.load() < 1 || g_guard_page[0] != 1 || g_guard_page[1] != 2) {
            return 91;
        }
        return 0;
    }
    if (std::strcmp(mode, "--crash-test-fatal") == 0) {
        krait::InstallCrashHandler();
        volatile int* bad = nullptr;
        *bad = 1;
        return 92;
    }
    return 93;
}

int main(int argc, char** argv) {
    if (argc >= 2 && std::strncmp(argv[1], "--crash-test-", 13) == 0) {
        return RunCrashChildMode(argv[1]);
    }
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

    // Verify console DLL alias registration and GameCore API-set fallback.
    krait::SymbolTable alias_syms;
    int dummy_d3d = 1;
    int dummy_xa = 2;
    int dummy_kx = 3;
    int dummy_xm = 4;
    alias_syms.RegisterNamed("d3d12_xs.dll", "D3D12XboxCreateDevice", &dummy_d3d);
    alias_syms.RegisterNamed("xaudio2_9.dll", "XAudio2Create", &dummy_xa);
    alias_syms.RegisterNamed("kernelx.dll", "KraitQueryPerformanceCounter", &dummy_kx);
    alias_syms.RegisterNamed("xmem.dll", "XMemVirtualAlloc", &dummy_xm);
    alias_syms.RegisterAlias("d3d12_x.dll", "d3d12_xs.dll");
    alias_syms.RegisterAlias("xaudio2_x.dll", "xaudio2_9.dll");
    KRAIT_CHECK(alias_syms.LookupNamed("d3d12_x.dll", "D3D12XboxCreateDevice") == &dummy_d3d);
    KRAIT_CHECK(alias_syms.LookupNamed("XAUDIO2_X.DLL", "XAudio2Create") == &dummy_xa);
    KRAIT_CHECK(alias_syms.LookupNamed("api-ms-win-core-memory-l1-1-0.dll", "XMemVirtualAlloc") == &dummy_xm);
    KRAIT_CHECK(alias_syms.LookupNamed("api-ms-win-core-profile-l1-1-0.dll", "KraitQueryPerformanceCounter") ==
                &dummy_kx);

    // Build a synthetic PE32+ with delay-load imports (one resolved via API-set, one unresolved) and .pdata.
    auto delay_pe = BuildSyntheticPeWithTlsAndMissingImport();
    constexpr uint32_t kDataRva = 0x2000u;
    constexpr uint32_t kTextRva = 0x1000u;
    constexpr size_t kOptOff = 0x40u + 4u + 20u;
    // Directory 3: Exception (.pdata), 1 entry (12 bytes) at kDataRva + 0x300
    WriteU32(delay_pe, kOptOff + 112 + 3 * 8, kDataRva + 0x300);
    WriteU32(delay_pe, kOptOff + 112 + 3 * 8 + 4, 12);
    WriteU32(delay_pe, kDataRva + 0x300, kTextRva);
    WriteU32(delay_pe, kDataRva + 0x304, kTextRva + 0x20);
    WriteU32(delay_pe, kDataRva + 0x308, kDataRva + 0x320);

    // Directory 13: Delay-load import descriptor (RVA-based, attrs = 1) at kDataRva + 0x400
    WriteU32(delay_pe, kOptOff + 112 + 13 * 8, kDataRva + 0x400);
    WriteU32(delay_pe, kOptOff + 112 + 13 * 8 + 4, 64);
    WriteU32(delay_pe, kDataRva + 0x400 + 0, 1u);                // grAttrs = dlattrRva
    WriteU32(delay_pe, kDataRva + 0x400 + 4, kDataRva + 0x480);  // rvaDLLName
    WriteU32(delay_pe, kDataRva + 0x400 + 12, kDataRva + 0x460); // rvaIAT (null-terminated at +0x470)
    WriteU32(delay_pe, kDataRva + 0x400 + 16, kDataRva + 0x440); // rvaINT (null-terminated at +0x450)
    WriteU64(delay_pe, kDataRva + 0x440, kDataRva + 0x4B0);
    WriteU64(delay_pe, kDataRva + 0x448, kDataRva + 0x4D0);
    WriteU64(delay_pe, kDataRva + 0x460, kDataRva + 0x4B0);
    WriteU64(delay_pe, kDataRva + 0x468, kDataRva + 0x4D0);
    std::memcpy(delay_pe.data() + kDataRva + 0x480, "api-ms-win-core-profile-l1-1-0.dll", 35);
    std::memcpy(delay_pe.data() + kDataRva + 0x4B2, "KraitQueryPerformanceCounter", 29);
    std::memcpy(delay_pe.data() + kDataRva + 0x4D2, "MissingDelayFunc", 17);

    krait::LoadedPe delay_img;
    KRAIT_CHECK(krait::PeLoader::LoadBuffer(delay_pe.data(), delay_pe.size(), alias_syms, delay_img, error));
    KRAIT_CHECK(delay_img.delay_import_count == 1);
    KRAIT_CHECK(delay_img.exception_entry_count == 1);
    KRAIT_CHECK(delay_img.unresolved_imports.size() == 2); // 1 normal + 1 delay-load
    const auto delay_report_path = std::filesystem::temp_directory_path() / "krait_pe_loader_delay_report.json";
    KRAIT_CHECK(krait::PeLoader::WriteImportReport(delay_img, delay_report_path.string()));
    std::ifstream delay_in(delay_report_path);
    const std::string delay_json((std::istreambuf_iterator<char>(delay_in)), std::istreambuf_iterator<char>());
    KRAIT_CHECK(delay_json.find("\"delay_import_count\": 1") != std::string::npos);
    KRAIT_CHECK(delay_json.find("\"exception_entry_count\": 1") != std::string::npos);
    std::filesystem::remove(delay_report_path);

    // Regression: Execute on empty LoadedPe must fail safely.
    krait::LoadedPe empty_img;
    KRAIT_CHECK(krait::PeLoader::Execute(empty_img) == -1);

    // Regression: reject OOB .bss section virtual_size (raw_size == 0).
    {
        auto bad_pe = BuildSyntheticPeWithTlsAndMissingImport();
        const size_t sec0 = 0x40u + 4u + 20u + 240u;
        WriteU32(bad_pe, sec0 + 40 * 2 + 8, 0x5000u); // virtual_size exceeds size_of_image (0x4000)
        WriteU32(bad_pe, sec0 + 40 * 2 + 12, 0x3000u);
        WriteU32(bad_pe, sec0 + 40 * 2 + 16, 0u);
        krait::LoadedPe out_img;
        std::string err;
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_pe.data(), bad_pe.size(), symbols, out_img, err));
    }

    // Regression: reject entry_point_rva == 0 or >= size_of_image.
    {
        auto bad_pe = BuildSyntheticPeWithTlsAndMissingImport();
        WriteU32(bad_pe, 0x40u + 4u + 20u + 16u, 0u);
        krait::LoadedPe out_img;
        std::string err;
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_pe.data(), bad_pe.size(), symbols, out_img, err));
        WriteU32(bad_pe, 0x40u + 4u + 20u + 16u, 0x4000u);
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_pe.data(), bad_pe.size(), symbols, out_img, err));
    }

    // Regression: reject TLS callback array wraparound and OOB TLS directory.
    {
        auto bad_pe = BuildSyntheticPeWithTlsAndMissingImport();
        WriteU64(bad_pe, 0x2000u + 0x100u + 24u, 0xFFFFFFFFFFFFFFFCULL);
        WriteU32(bad_pe, 0x3000u + 4u, 8u); // disable DIR64 reloc on cb_array_va
        WriteU32(bad_pe, 0x40u + 4u + 20u + 112u + 5u * 8u + 4u, 8u);
        krait::LoadedPe out_img;
        std::string err;
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_pe.data(), bad_pe.size(), symbols, out_img, err));

        auto bad_tls_dir = BuildSyntheticPeWithTlsAndMissingImport();
        WriteU32(bad_tls_dir, 0x40u + 4u + 20u + 112u + 9u * 8u, 0x3FF0u);
        WriteU32(bad_tls_dir, 0x40u + 4u + 20u + 112u + 9u * 8u + 4u, 40u);
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_tls_dir.data(), bad_tls_dir.size(), symbols, out_img, err));
    }

    // Regression: reject stripped relocations on relocated image and invalid/unknown reloc blocks.
    {
        auto stripped = BuildSyntheticPeWithTlsAndMissingImport();
        WriteU16(stripped, 0x40u + 4u + 18u, 0x0001u); // IMAGE_FILE_RELOCS_STRIPPED
        WriteU64(stripped, 0x40u + 4u + 20u + 24u, 0x7FFF00000000ULL);
        krait::LoadedPe out_img;
        std::string err;
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(stripped.data(), stripped.size(), symbols, out_img, err));

        auto bad_reloc = BuildSyntheticPeWithTlsAndMissingImport();
        WriteU64(bad_reloc, 0x40u + 4u + 20u + 24u, 0x7FFF00000000ULL);
        WriteU16(bad_reloc, 0x3000u + 8u, static_cast<uint16_t>((9u << 12) | 0x10u)); // unknown type 9
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_reloc.data(), bad_reloc.size(), symbols, out_img, err));
    }

    // Regression: reject iat_rva == 0 and upper bits set in import-by-name thunk.
    {
        auto bad_iat = BuildSyntheticPeWithTlsAndMissingImport();
        WriteU32(bad_iat, 0x2000u + 16u, 0u);
        krait::LoadedPe out_img;
        std::string err;
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_iat.data(), bad_iat.size(), symbols, out_img, err));

        auto bad_ibn = BuildSyntheticPeWithTlsAndMissingImport();
        WriteU64(bad_ibn, 0x2000u + 0x40u, (1ULL << 33) | (0x2000u + 0x60u));
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_ibn.data(), bad_ibn.size(), symbols, out_img, err));
    }

    // Regression: JsonEscape escapes control characters in WriteImportReport.
    {
        krait::LoadedPe esc_img;
        esc_img.unresolved_imports.push_back(krait::UnresolvedImport{"bad\ndll", "sym\x01name", 0, 0});
        const auto esc_path = std::filesystem::temp_directory_path() / "krait_pe_loader_esc_report.json";
        KRAIT_CHECK(krait::PeLoader::WriteImportReport(esc_img, esc_path.string()));
        std::ifstream ein(esc_path);
        const std::string esc_json((std::istreambuf_iterator<char>(ein)), std::istreambuf_iterator<char>());
        KRAIT_CHECK(esc_json.find("bad\\ndll") != std::string::npos);
        KRAIT_CHECK(esc_json.find("sym\\u0001name") != std::string::npos);
        std::filesystem::remove(esc_path);
    }

    // Regression: idempotent InstallCrashHandler and wraparound-safe FormatCrashReport.
    krait::InstallCrashHandler();
    krait::InstallCrashHandler();
    krait::SetCrashImageRange(UINT64_MAX - 0x10u, 0x100u);
    krait::CrashContext wrap_ctx{};
    wrap_ctx.signal_number = 11;
    wrap_ctx.backtrace_addrs = {0x10u};
    const std::string wrap_report = krait::FormatCrashReport(wrap_ctx);
    KRAIT_CHECK(wrap_report.find("<pe_image>") == std::string::npos);

    // Regression: reject num_sections == 0.
    {
        auto bad = BuildSyntheticPeWithTlsAndMissingImport();
        WriteU16(bad, 0x40u + 4u + 2u, 0u);
        krait::LoadedPe out_img;
        std::string err;
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad.data(), bad.size(), symbols, out_img, err));
    }

    // Regression: reject non-executable and OOB TLS callback targets.
    {
        auto bad_nonexec = BuildSyntheticPeWithTlsAndMissingImport();
        WriteU64(bad_nonexec, 0x2000u + 0x140u, 0x140000000ULL + 0x2000u + 0x200u);
        krait::LoadedPe out_img;
        std::string err;
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_nonexec.data(), bad_nonexec.size(), symbols, out_img, err));

        auto bad_oob = BuildSyntheticPeWithTlsAndMissingImport();
        WriteU64(bad_oob, 0x2000u + 0x140u, 0x140000000ULL + 0x5000u);
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_oob.data(), bad_oob.size(), symbols, out_img, err));
    }

    // Regression: reject W|X section and merged W+X page.
    {
        auto bad_wx = BuildSyntheticPeWithTlsAndMissingImport();
        const size_t sec0 = 0x40u + 4u + 20u + 240u;
        WriteU32(bad_wx, sec0 + 36u, 0xE0000020u); // RWX
        krait::LoadedPe out_img;
        std::string err;
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_wx.data(), bad_wx.size(), symbols, out_img, err));

        auto bad_merge = BuildSyntheticPeWithTlsAndMissingImport();
        // Move section 2 (.reloc) onto the same page as .text with RW permissions.
        WriteU32(bad_merge, sec0 + 40u * 2u + 8u, 0x100u);
        WriteU32(bad_merge, sec0 + 40u * 2u + 12u, 0x1800u);
        WriteU32(bad_merge, sec0 + 40u * 2u + 16u, 0x100u);
        WriteU32(bad_merge, sec0 + 40u * 2u + 20u, 0x3000u);
        WriteU32(bad_merge, sec0 + 40u * 2u + 36u, 0xC0000040u); // RW sharing page 0x1000 with RX
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(bad_merge.data(), bad_merge.size(), symbols, out_img, err));
    }

    // Regression: verify PE header (r--), gap (---), .text (r-x), and .data (rw-) page protections.
    {
        constexpr uint64_t kBase = 0x140000000ULL;
        constexpr uint32_t kImgSz = 0x4000u;
        std::vector<uint8_t> pe(kImgSz, 0);
        pe[0] = 'M';
        pe[1] = 'Z';
        WriteU32(pe, 0x3C, 0x40);
        std::memcpy(pe.data() + 0x40, "PE\0\0", 4);
        const size_t coff = 0x44;
        WriteU16(pe, coff + 0, 0x8664);
        WriteU16(pe, coff + 2, 2);
        WriteU16(pe, coff + 16, 240);
        const size_t opt = coff + 20;
        WriteU16(pe, opt + 0, 0x020B);
        WriteU32(pe, opt + 16, 0x1000u);
        WriteU64(pe, opt + 24, kBase);
        WriteU32(pe, opt + 56, kImgSz);
        WriteU32(pe, opt + 60, 0x400u);
        WriteU16(pe, opt + 68, 14);
        WriteU32(pe, opt + 108, 16);
        auto wsec = [&](size_t idx, const char* name, uint32_t rva, uint32_t sz, uint32_t ch) {
            const size_t s = opt + 240 + idx * 40;
            std::memcpy(pe.data() + s, name, std::strlen(name));
            WriteU32(pe, s + 8, sz);
            WriteU32(pe, s + 12, rva);
            WriteU32(pe, s + 16, sz);
            WriteU32(pe, s + 20, rva);
            WriteU32(pe, s + 36, ch);
        };
        wsec(0, ".text", 0x1000u, 0x1000u, 0x60000020u); // RX; page 0x2000 is an unmapped gap
        wsec(1, ".data", 0x3000u, 0x1000u, 0xC0000040u); // RW
        pe[0x1000u] = 0xC3u;

        krait::LoadedPe prot_img;
        std::string err;
        KRAIT_CHECK(krait::PeLoader::LoadBuffer(pe.data(), pe.size(), symbols, prot_img, err));

        auto get_perm = [](uintptr_t addr) -> std::string {
            std::ifstream maps("/proc/self/maps");
            std::string line;
            while (std::getline(maps, line)) {
                std::istringstream iss(line);
                std::string range, perms;
                if (!(iss >> range >> perms)) {
                    continue;
                }
                const size_t dash = range.find('-');
                if (dash == std::string::npos) {
                    continue;
                }
                const uintptr_t lo = static_cast<uintptr_t>(std::stoull(range.substr(0, dash), nullptr, 16));
                const uintptr_t hi = static_cast<uintptr_t>(std::stoull(range.substr(dash + 1), nullptr, 16));
                if (addr >= lo && addr < hi) {
                    return perms.substr(0, 3);
                }
            }
            return "";
        };
        const uintptr_t base = reinterpret_cast<uintptr_t>(prot_img.mapped_base);
        KRAIT_CHECK(get_perm(base + 0x0000u) == "r--");
        KRAIT_CHECK(get_perm(base + 0x1000u) == "r-x");
        KRAIT_CHECK(get_perm(base + 0x2000u) == "---");
        KRAIT_CHECK(get_perm(base + 0x3000u) == "rw-");
    }

    // Regression: legacy VA delay-import (grAttrs = 0) rejects mismatched preferred-base VA when relocated.
    {
        auto va_pe = BuildSyntheticPeWithTlsAndMissingImport();
        constexpr uint64_t kRelocBase = 0x7FFF00000000ULL;
        WriteU64(va_pe, kOptOff + 24, kRelocBase);
        WriteU32(va_pe, kOptOff + 112 + 13 * 8, kDataRva + 0x400);
        WriteU32(va_pe, kOptOff + 112 + 13 * 8 + 4, 64);
        WriteU32(va_pe, kDataRva + 0x400 + 0, 0u); // legacy VA attrs
        WriteU32(va_pe, kDataRva + 0x400 + 4, 0x40002480u);
        WriteU32(va_pe, kDataRva + 0x400 + 12, 0x40002460u);
        WriteU32(va_pe, kDataRva + 0x400 + 16, 0x40002440u);
        krait::LoadedPe out_img;
        std::string err;
        KRAIT_CHECK(!krait::PeLoader::LoadBuffer(va_pe.data(), va_pe.size(), alias_syms, out_img, err));
    }

    // Regression: CrashHandler chains concurrent recoverable SIGSEGVs silently and reports fatal SIGSEGV.
    auto run_child = [&](const char* flag, int& out_status, std::string& out_stderr) {
        int pipefd[2]{-1, -1};
        KRAIT_CHECK(::pipe(pipefd) == 0);
        const pid_t pid = ::fork();
        KRAIT_CHECK(pid >= 0);
        if (pid == 0) {
            ::close(pipefd[0]);
            ::dup2(pipefd[1], STDERR_FILENO);
            ::close(pipefd[1]);
            ::execl(argv[0], argv[0], flag, nullptr);
            ::_exit(99);
        }
        ::close(pipefd[1]);
        out_stderr.clear();
        char buf[256];
        for (;;) {
            const ssize_t n = ::read(pipefd[0], buf, sizeof(buf));
            if (n <= 0) {
                break;
            }
            out_stderr.append(buf, static_cast<size_t>(n));
        }
        ::close(pipefd[0]);
        KRAIT_CHECK(::waitpid(pid, &out_status, 0) == pid);
    };

    {
        int status = 0;
        std::string stderr_out;
        run_child("--crash-test-recover", status, stderr_out);
        KRAIT_CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 0);
        KRAIT_CHECK(stderr_out.find("=== Krait Crash ===") == std::string::npos);
    }

    {
        int status = 0;
        std::string stderr_out;
        run_child("--crash-test-fatal", status, stderr_out);
        KRAIT_CHECK(WIFSIGNALED(status) && WTERMSIG(status) == SIGSEGV);
        KRAIT_CHECK(stderr_out.find("=== Krait Crash ===") != std::string::npos);
    }

    std::puts("pe_loader_unit_test passed");
    return 0;
}
