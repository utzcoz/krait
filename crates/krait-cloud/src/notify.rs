// SPDX-License-Identifier: GPL-3.0-only

use crate::achievements::{AchievementRecord, AchievementSummary};
use std::env;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct NotificationConfig {
    pub enabled: bool,
    pub icon_path: Option<PathBuf>,
    pub timeout_ms: u32,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            icon_path: find_krait_icon(),
            timeout_ms: 5000,
        }
    }
}

impl NotificationConfig {
    pub fn from_env() -> Self {
        let enabled = env::var("KRAIT_NOTIFICATIONS")
            .ok()
            .is_none_or(|v| !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no"));
        Self {
            enabled,
            icon_path: find_krait_icon(),
            timeout_ms: 5000,
        }
    }

    pub fn disabled() -> Self {
        Self {
            enabled: false,
            icon_path: None,
            timeout_ms: 0,
        }
    }
}

fn find_krait_icon() -> Option<PathBuf> {
    if let Ok(exe) = env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(4) {
            let cand = ancestor.join("assets/krait-icon.png");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let rel = PathBuf::from("assets/krait-icon.png");
    rel.is_file().then_some(rel)
}

fn has_desktop_session() -> bool {
    env::var_os("DISPLAY").is_some()
        || env::var_os("WAYLAND_DISPLAY").is_some()
        || env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
}

fn spawn_toast(cfg: &NotificationConfig, summary: &str, body: &str) -> bool {
    if !cfg.enabled || !has_desktop_session() {
        return false;
    }

    let mut ns = Command::new("notify-send");
    ns.args([
        "--app-name=Krait",
        &format!("--expire-time={}", cfg.timeout_ms),
    ]);
    if let Some(ref icon) = cfg.icon_path {
        ns.arg(format!("--icon={}", icon.display()));
    }
    ns.arg("--")
        .arg(summary)
        .arg(body)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Ok(mut child) = ns.spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        return true;
    }

    let icon_str = cfg
        .icon_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let mut gdbus = Command::new("gdbus");
    gdbus
        .args([
            "call",
            "--session",
            "--dest=org.freedesktop.Notifications",
            "--object-path=/org/freedesktop/Notifications",
            "--method=org.freedesktop.Notifications.Notify",
            "--",
            "Krait",
            "0",
            &icon_str,
            summary,
            body,
            "[]",
            "{}",
            &cfg.timeout_ms.to_string(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Ok(mut child) = gdbus.spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        return true;
    }
    false
}

pub fn notify_achievement_unlocked(
    cfg: &NotificationConfig,
    title_name: &str,
    ach: &AchievementRecord,
) -> bool {
    let gs_suffix = if ach.gamerscore > 0 {
        format!(" ({} G)", ach.gamerscore)
    } else {
        String::new()
    };
    let label = if ach.name.trim().is_empty() {
        ach.id.as_str()
    } else {
        ach.name.as_str()
    };
    let heading = if title_name.trim().is_empty() {
        format!("Achievement Unlocked{gs_suffix}")
    } else {
        format!("{title_name} — Achievement Unlocked{gs_suffix}")
    };
    let body = if ach.description.trim().is_empty() {
        label.to_owned()
    } else {
        format!("{label}\n{}", ach.description.trim())
    };
    spawn_toast(cfg, &heading, &body)
}

pub fn notify_achievements_summary(
    cfg: &NotificationConfig,
    title_name: &str,
    summary: &AchievementSummary,
) -> bool {
    let heading = if title_name.trim().is_empty() {
        "Achievements".to_owned()
    } else {
        format!("{title_name} — Achievements")
    };
    let body = format!(
        "Unlocked {}/{} ({}/{} G)",
        summary.unlocked_count,
        summary.total_count,
        summary.earned_gamerscore,
        summary.total_gamerscore
    );
    spawn_toast(cfg, &heading, &body)
}
