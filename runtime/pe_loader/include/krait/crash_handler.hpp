// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_CRASH_HANDLER_HPP
#define KRAIT_CRASH_HANDLER_HPP

#include <cstdint>
#include <string>

namespace krait {

struct CrashContext {
    int signal_number = 0;
    uint64_t fault_va = 0;
    uint64_t instruction_ptr = 0;
};

std::string FormatCrashReport(const CrashContext& ctx);
void InstallCrashHandler();

} // namespace krait

#endif // KRAIT_CRASH_HANDLER_HPP
