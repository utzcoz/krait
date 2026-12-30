// SPDX-License-Identifier: GPL-3.0-only
#include "krait/crash_handler.hpp"

#include <dlfcn.h>
#include <ucontext.h>
#include <unistd.h>

#include <atomic>
#include <csignal>
#include <cstdio>
#include <cstring>
#include <mutex>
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
std::atomic<int> g_in_crash_handler{0};
std::once_flag g_install_once;
alignas(16) char g_alt_stack[32768];

void AppendStr(char* dst, size_t cap, size_t& pos, const char* s) {
    while (*s != '\0' && pos < cap) {
        dst[pos++] = *s++;
    }
}

void AppendHexU64(char* dst, size_t cap, size_t& pos, uint64_t val) {
    static constexpr char kHex[] = "0123456789abcdef";
    AppendStr(dst, cap, pos, "0x");
    char tmp[16];
    int n = 0;
    if (val == 0) {
        tmp[n++] = '0';
    } else {
        while (val != 0 && n < 16) {
            tmp[n++] = kHex[val & 0xFu];
            val >>= 4;
        }
    }
    while (n > 0 && pos < cap) {
        dst[pos++] = tmp[--n];
    }
}

void AppendDecI32(char* dst, size_t cap, size_t& pos, int32_t val) {
    if (val < 0 && pos < cap) {
        dst[pos++] = '-';
    }
    const uint32_t mag = (val < 0) ? (0u - static_cast<uint32_t>(val)) : static_cast<uint32_t>(val);
    char tmp[12];
    int n = 0;
    if (mag == 0) {
        tmp[n++] = '0';
    } else {
        uint32_t cur = mag;
        while (cur != 0 && n < 12) {
            tmp[n++] = static_cast<char>('0' + (cur % 10u));
            cur /= 10u;
        }
    }
    while (n > 0 && pos < cap) {
        dst[pos++] = tmp[--n];
    }
}

void CrashSignalHandler(int sig, siginfo_t* info, void* uctx) {
    if (g_in_crash_handler.exchange(1, std::memory_order_acq_rel) != 0) {
        ::_exit(128 + (sig & 0x7F));
    }

    uint64_t fault_va = 0;
    uint64_t rip = 0;
    uint64_t rsp = 0;
    uint64_t rbp = 0;
    uint64_t rax = 0;
    if (info && info->si_addr) {
        fault_va = reinterpret_cast<uint64_t>(info->si_addr);
    }
#if defined(__x86_64__)
    if (uctx) {
        const auto* uc = static_cast<const ucontext_t*>(uctx);
        rip = static_cast<uint64_t>(uc->uc_mcontext.gregs[REG_RIP]);
        rsp = static_cast<uint64_t>(uc->uc_mcontext.gregs[REG_RSP]);
        rbp = static_cast<uint64_t>(uc->uc_mcontext.gregs[REG_RBP]);
        rax = static_cast<uint64_t>(uc->uc_mcontext.gregs[REG_RAX]);
    }
#endif

    char buf[512];
    size_t pos = 0;
    AppendStr(buf, sizeof(buf), pos, "=== Krait Crash ===\nsignal=");
    AppendDecI32(buf, sizeof(buf), pos, sig);
    AppendStr(buf, sizeof(buf), pos, sig == SIGSEGV ? " (SIGSEGV)" : (sig == SIGBUS ? " (SIGBUS)" : " (OTHER)"));
    AppendStr(buf, sizeof(buf), pos, " rip=");
    AppendHexU64(buf, sizeof(buf), pos, rip);
    AppendStr(buf, sizeof(buf), pos, " fault_va=");
    AppendHexU64(buf, sizeof(buf), pos, fault_va);
    AppendStr(buf, sizeof(buf), pos, " rsp=");
    AppendHexU64(buf, sizeof(buf), pos, rsp);
    AppendStr(buf, sizeof(buf), pos, " rbp=");
    AppendHexU64(buf, sizeof(buf), pos, rbp);
    AppendStr(buf, sizeof(buf), pos, " rax=");
    AppendHexU64(buf, sizeof(buf), pos, rax);
    AppendStr(buf, sizeof(buf), pos, "\n");
    const ssize_t ignored = ::write(STDERR_FILENO, buf, pos);
    (void)ignored;

    const SigAction& prev = (sig == SIGBUS) ? g_prev_bus : g_prev_segv;
    g_in_crash_handler.store(0, std::memory_order_release);
    if ((prev.sa_flags & SA_SIGINFO) && prev.sa_sigaction && prev.sa_sigaction != &CrashSignalHandler) {
        prev.sa_sigaction(sig, info, uctx);
        return;
    }
    if (!(prev.sa_flags & SA_SIGINFO) && prev.sa_handler != SIG_DFL && prev.sa_handler != SIG_IGN &&
        prev.sa_handler != nullptr) {
        prev.sa_handler(sig);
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
            if (img_size > 0 && addr >= img_base && (addr - img_base) < img_size) {
                ss << " <pe_image>+0x" << std::hex << (addr - img_base) << std::dec;
            } else {
                Dl_info info{};
                if (::dladdr(reinterpret_cast<const void*>(addr), &info) != 0 && info.dli_sname) {
                    const uint64_t sym_addr = reinterpret_cast<uint64_t>(info.dli_saddr);
                    if (info.dli_saddr && addr >= sym_addr) {
                        ss << " " << info.dli_sname << "+0x" << std::hex << (addr - sym_addr) << std::dec;
                    } else {
                        ss << " " << info.dli_sname;
                    }
                }
            }
            ss << "\n";
        }
    }
    return ss.str();
}

void InstallCrashHandler() {
    std::call_once(g_install_once, []() {
        stack_t ss{};
        ss.ss_sp = g_alt_stack;
        ss.ss_size = sizeof(g_alt_stack);
        ss.ss_flags = 0;
        (void)::sigaltstack(&ss, nullptr);

        SigAction sa{};
        sa.sa_sigaction = &CrashSignalHandler;
        sa.sa_flags = SA_SIGINFO | SA_ONSTACK;
        sigemptyset(&sa.sa_mask);
        ::sigaction(SIGSEGV, &sa, &g_prev_segv);
        ::sigaction(SIGBUS, &sa, &g_prev_bus);
    });
}

} // namespace krait
