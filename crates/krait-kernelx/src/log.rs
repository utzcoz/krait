// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Off = 0,
    Error = 1,
    Warn = 2,
    Info = 3,
    Debug = 4,
    Trace = 5,
}

#[repr(usize)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogChannel {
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
}

pub const LOG_CHANNEL_COUNT: usize = 10;

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

struct LoggerInner {
    levels: [LogLevel; LOG_CHANNEL_COUNT],
    json_format: bool,
    log_file: Option<File>,
}

use std::sync::atomic::{AtomicU8, Ordering};

pub struct KraitLogger {
    levels_atomic: [AtomicU8; LOG_CHANNEL_COUNT],
    inner: Mutex<LoggerInner>,
}

impl KraitLogger {
    pub fn instance() -> &'static Self {
        static INSTANCE: OnceLock<KraitLogger> = OnceLock::new();
        INSTANCE.get_or_init(|| Self {
            levels_atomic: core::array::from_fn(|_| AtomicU8::new(LogLevel::Warn as u8)),
            inner: Mutex::new(LoggerInner {
                levels: [LogLevel::Warn; LOG_CHANNEL_COUNT],
                json_format: false,
                log_file: None,
            }),
        })
    }

    pub fn channel_name(channel: LogChannel) -> &'static str {
        match channel {
            LogChannel::Loader => "loader",
            LogChannel::Kernelx => "kernelx",
            LogChannel::Uma => "uma",
            LogChannel::D3d12xs => "d3d12xs",
            LogChannel::Xg => "xg",
            LogChannel::Shader => "shader",
            LogChannel::Dstorage => "dstorage",
            LogChannel::Gdk => "gdk",
            LogChannel::Audio => "audio",
            LogChannel::Input => "input",
        }
    }

    pub fn level_name(level: LogLevel) -> &'static str {
        match level {
            LogLevel::Off => "off",
            LogLevel::Error => "error",
            LogLevel::Warn => "warn",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
            LogLevel::Trace => "trace",
        }
    }

    pub fn parse_channel(name: &str) -> Option<LogChannel> {
        match name {
            "loader" => Some(LogChannel::Loader),
            "kernelx" => Some(LogChannel::Kernelx),
            "uma" => Some(LogChannel::Uma),
            "d3d12xs" => Some(LogChannel::D3d12xs),
            "xg" => Some(LogChannel::Xg),
            "shader" => Some(LogChannel::Shader),
            "dstorage" => Some(LogChannel::Dstorage),
            "gdk" => Some(LogChannel::Gdk),
            "audio" => Some(LogChannel::Audio),
            "input" => Some(LogChannel::Input),
            _ => None,
        }
    }

    pub fn parse_level(name: &str) -> Option<LogLevel> {
        match name {
            "off" => Some(LogLevel::Off),
            "error" => Some(LogLevel::Error),
            "warn" => Some(LogLevel::Warn),
            "info" => Some(LogLevel::Info),
            "debug" => Some(LogLevel::Debug),
            "trace" => Some(LogLevel::Trace),
            _ => None,
        }
    }

    pub fn configure(&self, spec: &str, json_format: bool) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.json_format = json_format;
        inner.levels = [LogLevel::Warn; LOG_CHANNEL_COUNT];

        for raw in spec.split(',') {
            let token = raw.trim();
            if token.is_empty() {
                continue;
            }
            if let Some((ch_raw, lv_raw)) = token.split_once('=') {
                let ch_name = ch_raw.trim();
                let lv_name = lv_raw.trim();
                let Some(level) = Self::parse_level(lv_name) else {
                    continue;
                };
                if ch_name == "all" || ch_name == "*" {
                    inner.levels = [level; LOG_CHANNEL_COUNT];
                } else if let Some(ch) = Self::parse_channel(ch_name) {
                    inner.levels[ch as usize] = level;
                }
            } else if let Some(global_level) = Self::parse_level(token) {
                inner.levels = [global_level; LOG_CHANNEL_COUNT];
            }
        }
        for (i, &lv) in inner.levels.iter().enumerate() {
            self.levels_atomic[i].store(lv as u8, Ordering::Release);
        }
    }

    pub fn configure_from_env(&self) {
        let spec = std::env::var("KRAIT_LOG").unwrap_or_else(|_| "warn".to_owned());
        let json = std::env::var("KRAIT_LOG_FORMAT")
            .map(|v| v == "json")
            .unwrap_or(false);
        self.configure(&spec, json);
        if let Ok(path) = std::env::var("KRAIT_LOG_FILE") {
            if !path.is_empty() {
                let _ = self.set_log_file(&path);
            }
        }
    }

    pub fn set_log_file(&self, path: &str) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.log_file = None;
        if path.is_empty() {
            return true;
        }
        match OpenOptions::new().create(true).append(true).open(path) {
            Ok(file) => {
                inner.log_file = Some(file);
                true
            }
            Err(_) => false,
        }
    }

    pub fn set_channel_level(&self, channel: LogChannel, level: LogLevel) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.levels[channel as usize] = level;
        self.levels_atomic[channel as usize].store(level as u8, Ordering::Release);
    }

    pub fn get_channel_level(&self, channel: LogChannel) -> LogLevel {
        match self.levels_atomic[channel as usize].load(Ordering::Acquire) {
            0 => LogLevel::Off,
            1 => LogLevel::Error,
            2 => LogLevel::Warn,
            3 => LogLevel::Info,
            4 => LogLevel::Debug,
            _ => LogLevel::Trace,
        }
    }

    pub fn should_log(&self, channel: LogChannel, level: LogLevel) -> bool {
        let configured = self.get_channel_level(channel);
        level != LogLevel::Off && level <= configured
    }

    fn format_line_inner(
        json_format: bool,
        channel: LogChannel,
        level: LogLevel,
        msg: &str,
    ) -> String {
        if json_format {
            format!(
                "{{\"channel\":\"{}\",\"level\":\"{}\",\"message\":\"{}\"}}\n",
                Self::channel_name(channel),
                Self::level_name(level),
                json_escape(msg)
            )
        } else {
            format!(
                "[krait:{}:{}] {}\n",
                Self::channel_name(channel),
                Self::level_name(level),
                msg
            )
        }
    }

    pub fn format_line(&self, channel: LogChannel, level: LogLevel, message: &str) -> String {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::format_line_inner(inner.json_format, channel, level, message)
    }

    pub fn log(&self, channel: LogChannel, level: LogLevel, message: &str) {
        if !self.should_log(channel, level) {
            return;
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let line = Self::format_line_inner(inner.json_format, channel, level, message);
        let mut stderr = std::io::stderr();
        let _ = stderr.write_all(line.as_bytes());
        let _ = stderr.flush();
        if let Some(ref mut file) = inner.log_file {
            let _ = file.write_all(line.as_bytes());
            let _ = file.flush();
        }
    }
}
