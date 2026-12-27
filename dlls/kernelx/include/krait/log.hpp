// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_LOG_HPP
#define KRAIT_LOG_HPP

#include <array>
#include <cstdint>
#include <cstdio>
#include <mutex>
#include <string>
#include <string_view>

namespace krait {

enum class LogLevel : uint8_t {
    Off = 0,
    Error = 1,
    Warn = 2,
    Info = 3,
    Debug = 4,
    Trace = 5,
};

enum class LogChannel : size_t {
    Loader = 0,
    Kernelx = 1,
    Uma = 2,
    D3d12xs = 3,
    Xg = 4,
    Shader = 5,
    Dstorage = 6,
    Gdk = 7,
    Audio = 8,
    Input = 9,
    Count = 10,
};

class KraitLogger {
  public:
    static KraitLogger& Instance();

    void Configure(std::string_view spec, bool json_format = false);
    void ConfigureFromEnv();
    bool SetLogFile(const std::string& path);
    void SetChannelLevel(LogChannel channel, LogLevel level);
    LogLevel GetChannelLevel(LogChannel channel) const;
    bool ShouldLog(LogChannel channel, LogLevel level) const;
    void Log(LogChannel channel, LogLevel level, std::string_view message);
    std::string FormatLine(LogChannel channel, LogLevel level, std::string_view message) const;

    static const char* ChannelName(LogChannel channel);
    static const char* LevelName(LogLevel level);
    static bool ParseChannel(std::string_view name, LogChannel& out);
    static bool ParseLevel(std::string_view name, LogLevel& out);

  private:
    KraitLogger();

    ~KraitLogger();

    mutable std::mutex mutex_;
    std::array<LogLevel, static_cast<size_t>(LogChannel::Count)> levels_{};
    bool json_format_ = false;
    FILE* log_file_ = nullptr;
};

} // namespace krait

#endif // KRAIT_LOG_HPP
