// SPDX-License-Identifier: GPL-3.0-only
#include "krait/crash_handler.hpp"

#include <dlfcn.h>
#include <execinfo.h>
#include <ucontext.h>
#include <unistd.h>

#include <atomic>
#include <csignal>
#include <cstdio>
#include <sstream>

#include "krait/telemetry.hpp"
#include "krait/xmem.hpp"

namespace krait {

namespace {

using SigAction = struct sigaction;
SigAction g_prev_segv{};
SigAction g_prev_bus{};
std::atomic<uint64_t> g_image_base{0};
std::atomic<uint64_t> g_image_size{0};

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
        ctx.rsp = static_cast<uint64_t>(uc->uc_mcontext.gregs[REG_RSP]);
        ctx.rbp = static_cast<uint64_t>(uc->uc_mcontext.gregs[REG_RBP]);
        ctx.rax = static_cast<uint64_t>(uc->uc_mcontext.gregs[REG_RAX]);
        ctx.rcx = static_cast<uint64_t>(uc->uc_mcontext.gregs[REG_RCX]);
        ctx.rdx = static_cast<uint64_t>(uc->uc_mcontext.gregs[REG_RDX]);
    }
#endif
    void* raw_frames[24]{};
    const int nframes = ::backtrace(raw_frames, 24);
    for (int i = 0; i < nframes; ++i) {
        ctx.backtrace_addrs.push_back(reinterpret_cast<uint64_t>(raw_frames[i]));
    }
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

void SetCrashImageRange(uint64_t base, uint64_t size) {
    g_image_base.store(base, std::memory_order_release);
    g_image_size.store(size, std::memory_order_release);
}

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
    ss << "regs: rsp=0x" << ctx.rsp << " rbp=0x" << ctx.rbp << " rax=0x" << ctx.rax << " rcx=0x" << ctx.rcx << " rdx=0x"
       << ctx.rdx << "\n";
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

    if (!ctx.backtrace_addrs.empty()) {
        const uint64_t img_base = g_image_base.load(std::memory_order_acquire);
        const uint64_t img_size = g_image_size.load(std::memory_order_acquire);
        ss << "backtrace:\n";
        for (size_t i = 0; i < ctx.backtrace_addrs.size(); ++i) {
            const uint64_t addr = ctx.backtrace_addrs[i];
            ss << "  #" << i << " 0x" << std::hex << addr << std::dec;
            if (img_size > 0 && addr >= img_base && addr < img_base + img_size) {
                ss << " <pe_image>+0x" << std::hex << (addr - img_base) << std::dec;
            } else {
                Dl_info info{};
                if (::dladdr(reinterpret_cast<const void*>(addr), &info) != 0 && info.dli_sname) {
                    const uint64_t sym_off = addr - reinterpret_cast<uint64_t>(info.dli_saddr);
                    ss << " " << info.dli_sname << "+0x" << std::hex << sym_off << std::dec;
                }
            }
            ss << "\n";
        }
    }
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
