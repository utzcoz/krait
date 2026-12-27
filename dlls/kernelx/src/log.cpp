// SPDX-License-Identifier: GPL-3.0-only
#include "krait/log.hpp"

#include <cstdio>
#include <cstdlib>

namespace krait {

namespace {

std::string JsonEscape(std::string_view input) {
    std::string out;
    out.reserve(input.size());
    for (char ch : input) {
        switch (ch) {
        case '"':
            out += "\\\"";
            break;
        case '\\':
            out += "\\\\";
            break;
        case '\n':
            out += "\\n";
            break;
        case '\r':
            out += "\\r";
            break;
        case '\t':
            out += "\\t";
            break;
        default:
            out.push_back(ch);
            break;
        }
    }
    return out;
}

std::string_view Trim(std::string_view sv) {
    while (!sv.empty() && (sv.front() == ' ' || sv.front() == '\t')) {
        sv.remove_prefix(1);
    }
    while (!sv.empty() && (sv.back() == ' ' || sv.back() == '\t')) {
        sv.remove_suffix(1);
    }
    return sv;
}

} // namespace

KraitLogger::KraitLogger() {
    levels_.fill(LogLevel::Warn);
}

KraitLogger::~KraitLogger() {
    std::lock_guard lock(mutex_);
    if (log_file_) {
        std::fclose(log_file_);
        log_file_ = nullptr;
    }
}

bool KraitLogger::SetLogFile(const std::string& path) {
    std::lock_guard lock(mutex_);
    if (log_file_) {
        std::fclose(log_file_);
        log_file_ = nullptr;
    }
    if (path.empty()) {
        return true;
    }
    log_file_ = std::fopen(path.c_str(), "ab");
    return log_file_ != nullptr;
}

KraitLogger& KraitLogger::Instance() {
    static KraitLogger instance;
    return instance;
}

const char* KraitLogger::ChannelName(LogChannel channel) {
    switch (channel) {
    case LogChannel::Loader:
        return "loader";
    case LogChannel::Kernelx:
        return "kernelx";
    case LogChannel::Uma:
        return "uma";
    case LogChannel::D3d12xs:
        return "d3d12xs";
    case LogChannel::Xg:
        return "xg";
    case LogChannel::Shader:
        return "shader";
    case LogChannel::Dstorage:
        return "dstorage";
    case LogChannel::Gdk:
        return "gdk";
    case LogChannel::Audio:
        return "audio";
    case LogChannel::Input:
        return "input";
    case LogChannel::Count:
        return "unknown";
    }
    return "unknown";
}

const char* KraitLogger::LevelName(LogLevel level) {
    switch (level) {
    case LogLevel::Off:
        return "off";
    case LogLevel::Error:
        return "error";
    case LogLevel::Warn:
        return "warn";
    case LogLevel::Info:
        return "info";
    case LogLevel::Debug:
        return "debug";
    case LogLevel::Trace:
        return "trace";
    }
    return "warn";
}

bool KraitLogger::ParseChannel(std::string_view name, LogChannel& out) {
    for (size_t i = 0; i < static_cast<size_t>(LogChannel::Count); ++i) {
        const auto ch = static_cast<LogChannel>(i);
        if (name == ChannelName(ch)) {
            out = ch;
            return true;
        }
    }
    return false;
}

bool KraitLogger::ParseLevel(std::string_view name, LogLevel& out) {
    if (name == "off") {
        out = LogLevel::Off;
        return true;
    }
    if (name == "error") {
        out = LogLevel::Error;
        return true;
    }
    if (name == "warn") {
        out = LogLevel::Warn;
        return true;
    }
    if (name == "info") {
        out = LogLevel::Info;
        return true;
    }
    if (name == "debug") {
        out = LogLevel::Debug;
        return true;
    }
    if (name == "trace") {
        out = LogLevel::Trace;
        return true;
    }
    return false;
}

void KraitLogger::Configure(std::string_view spec, bool json_format) {
    std::lock_guard lock(mutex_);
    json_format_ = json_format;
    levels_.fill(LogLevel::Warn);

    size_t pos = 0;
    while (pos < spec.size()) {
        const size_t comma = spec.find(',', pos);
        const std::string_view token =
            Trim(spec.substr(pos, comma == std::string_view::npos ? spec.size() - pos : comma - pos));
        pos = (comma == std::string_view::npos) ? spec.size() : comma + 1;
        if (token.empty()) {
            continue;
        }
        const size_t eq = token.find('=');
        if (eq == std::string_view::npos) {
            LogLevel global_level{};
            if (ParseLevel(token, global_level)) {
                levels_.fill(global_level);
            }
            continue;
        }
        const std::string_view ch_name = Trim(token.substr(0, eq));
        const std::string_view lv_name = Trim(token.substr(eq + 1));
        LogLevel level{};
        if (!ParseLevel(lv_name, level)) {
            continue;
        }
        if (ch_name == "all" || ch_name == "*") {
            levels_.fill(level);
            continue;
        }
        LogChannel channel{};
        if (ParseChannel(ch_name, channel)) {
            levels_[static_cast<size_t>(channel)] = level;
        }
    }
}

void KraitLogger::ConfigureFromEnv() {
    const char* log_spec = std::getenv("KRAIT_LOG");
    const char* fmt = std::getenv("KRAIT_LOG_FORMAT");
    const bool json = (fmt != nullptr && std::string_view(fmt) == "json");
    Configure(log_spec ? std::string_view(log_spec) : std::string_view("warn"), json);
    if (const char* log_file = std::getenv("KRAIT_LOG_FILE")) {
        if (log_file[0] != '\0') {
            SetLogFile(log_file);
        }
    }
}

void KraitLogger::SetChannelLevel(LogChannel channel, LogLevel level) {
    std::lock_guard lock(mutex_);
    if (static_cast<size_t>(channel) < levels_.size()) {
        levels_[static_cast<size_t>(channel)] = level;
    }
}

LogLevel KraitLogger::GetChannelLevel(LogChannel channel) const {
    std::lock_guard lock(mutex_);
    if (static_cast<size_t>(channel) < levels_.size()) {
        return levels_[static_cast<size_t>(channel)];
    }
    return LogLevel::Off;
}

bool KraitLogger::ShouldLog(LogChannel channel, LogLevel level) const {
    const LogLevel configured = GetChannelLevel(channel);
    return level != LogLevel::Off && static_cast<uint8_t>(level) <= static_cast<uint8_t>(configured);
}

std::string KraitLogger::FormatLine(LogChannel channel, LogLevel level, std::string_view message) const {
    if (json_format_) {
        return std::string("{\"channel\":\"") + ChannelName(channel) + "\",\"level\":\"" + LevelName(level) +
               "\",\"message\":\"" + JsonEscape(message) + "\"}\n";
    }
    return std::string("[krait:") + ChannelName(channel) + ":" + LevelName(level) + "] " + std::string(message) + "\n";
}

void KraitLogger::Log(LogChannel channel, LogLevel level, std::string_view message) {
    std::lock_guard lock(mutex_);
    const LogLevel configured = levels_[static_cast<size_t>(channel)];
    if (level == LogLevel::Off || static_cast<uint8_t>(level) > static_cast<uint8_t>(configured)) {
        return;
    }
    const std::string line = FormatLine(channel, level, message);
    std::fwrite(line.data(), 1, line.size(), stderr);
    std::fflush(stderr);
    if (log_file_) {
        std::fwrite(line.data(), 1, line.size(), log_file_);
        std::fflush(log_file_);
    }
}

} // namespace krait
