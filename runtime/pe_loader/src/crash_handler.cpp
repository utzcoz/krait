// SPDX-License-Identifier: GPL-3.0-only
#include "krait/crash_handler.hpp"

#include <csignal>
#include <cstdio>
#include <sstream>
#include <ucontext.h>
#include <unistd.h>

#include "krait/telemetry.hpp"
#include "krait/xmem.hpp"

namespace krait {

namespace {

using SigAction = struct sigaction;
SigAction g_prev_segv{};
SigAction g_prev_bus{};

void CrashSignalHandler(int sig, siginfo_t* info, void* uctx) {
    CrashContext ctx{};
    ctx.signal_number = sig;
    if (info && info->si_addr) {
        ctx.fault_va = reinterpret_cast<uint64_t>(info->si_addr);
    }
#if defined(__x86_64__)
    if (uctx) {
        const auto* uc = static_cast<const ucontext_t*>(uctx);
        ctx.instruction_ptr = static_cast<uint64_t>(uc->uc_mcontext.gregs[REG_RIP]);
    }
#endif
    const std::string report = FormatCrashReport(ctx);
    const ssize_t ignored = ::write(STDERR_FILENO, report.data(), report.size());
    (void)ignored;

    const SigAction& prev = (sig == SIGBUS) ? g_prev_bus : g_prev_segv;
    if ((prev.sa_flags & SA_SIGINFO) && prev.sa_sigaction) {
        prev.sa_sigaction(sig, info, uctx);
        return;
    }
    ::signal(sig, SIG_DFL);
    ::raise(sig);
}

} // namespace

std::string FormatCrashReport(const CrashContext& ctx) {
    std::ostringstream ss;
    ss << "=== Krait Crash Report ===\n";
    ss << "signal=" << ctx.signal_number << " ("
       << (ctx.signal_number == SIGSEGV  ? "SIGSEGV"
           : ctx.signal_number == SIGBUS ? "SIGBUS"
                                         : "OTHER")
       << ")\n";
    ss << std::hex;
    ss << "rip=0x" << ctx.instruction_ptr << "\n";
    ss << "fault_va=0x" << ctx.fault_va << "\n";
    ss << std::dec;

    const auto region = UmaRegionRegistry::Instance().Lookup(ctx.fault_va);
    if (region) {
        ss << std::hex << "uma_region=base:0x" << region->base_va << " size:0x" << region->size << " protect:0x"
           << region->win_protect << " flags:0x" << region->flags << std::dec << "\n";
    } else {
        ss << "uma_region=none\n";
    }

    const std::string breadcrumb = PixCurrentBreadcrumb();
    ss << "pix_breadcrumb=" << (breadcrumb.empty() ? "<none>" : breadcrumb) << "\n";
    return ss.str();
}

void InstallCrashHandler() {
    SigAction sa{};
    sa.sa_sigaction = &CrashSignalHandler;
    sa.sa_flags = SA_SIGINFO | SA_NODEFER;
    sigemptyset(&sa.sa_mask);
    ::sigaction(SIGSEGV, &sa, &g_prev_segv);
    ::sigaction(SIGBUS, &sa, &g_prev_bus);
}

} // namespace krait
