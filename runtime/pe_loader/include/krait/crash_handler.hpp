// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_CRASH_HANDLER_HPP
#define KRAIT_CRASH_HANDLER_HPP

#include <cstdint>
#include <string>
#include <vector>

namespace krait {

struct CrashContext {
    int signal_number = 0;
    uint64_t fault_va = 0;
    uint64_t instruction_ptr = 0;
    uint64_t rsp = 0;
    uint64_t rbp = 0;
    uint64_t rax = 0;
    uint64_t rcx = 0;
    uint64_t rdx = 0;
    std::vector<uint64_t> backtrace_addrs;
};

void SetCrashImageRange(uint64_t base, uint64_t size);
std::string FormatCrashReport(const CrashContext& ctx);
void InstallCrashHandler();

} // namespace krait

#endif // KRAIT_CRASH_HANDLER_HPP
