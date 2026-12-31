// SPDX-License-Identifier: GPL-3.0-only

use krait_inspect::manifest::{ExecutableEntry, GameManifest};
use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetFamily {
    Scarlett,
    Pc,
    XboxOne,
}

impl TargetFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            TargetFamily::Scarlett => "Scarlett",
            TargetFamily::Pc => "PC",
            TargetFamily::XboxOne => "XboxOne",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "scarlett" | "xs" | "series" => Some(TargetFamily::Scarlett),
            "pc" | "gdk" => Some(TargetFamily::Pc),
            "xboxone" | "durango" | "era" => Some(TargetFamily::XboxOne),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareProfile {
    SeriesX,
    SeriesS,
}

impl HardwareProfile {
    pub fn as_env(self) -> &'static str {
        match self {
            HardwareProfile::SeriesX => "series-x",
            HardwareProfile::SeriesS => "series-s",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "series-x" | "sx" | "anaconda" => Some(HardwareProfile::SeriesX),
            "series-s" | "ss" | "lockhart" => Some(HardwareProfile::SeriesS),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeBackend {
    Native,
    Wine,
    Proton,
}

impl RuntimeBackend {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "native" | "host" => Some(RuntimeBackend::Native),
            "wine" => Some(RuntimeBackend::Wine),
            "proton" => Some(RuntimeBackend::Proton),
            _ => None,
        }
    }
}

pub fn select_executable_for_runtime(
    manifest: &GameManifest,
    preferred: Option<TargetFamily>,
    prefer_pc: bool,
) -> Option<&ExecutableEntry> {
    if let Some(target) = preferred {
        let name = target.as_str();
        if let Some(found) = manifest
            .executables
            .iter()
            .find(|e| {
                e.target_device_family.eq_ignore_ascii_case(name)
                    && e.id.eq_ignore_ascii_case("Game")
            })
            .or_else(|| {
                manifest
                    .executables
                    .iter()
                    .find(|e| e.target_device_family.eq_ignore_ascii_case(name))
            })
        {
            return Some(found);
        }
    }

    let order = if prefer_pc {
        ["PC", "Scarlett", "XboxOne"]
    } else {
        ["Scarlett", "PC", "XboxOne"]
    };
    for family in order {
        if let Some(found) = manifest
            .executables
            .iter()
            .find(|e| {
                e.target_device_family.eq_ignore_ascii_case(family)
                    && e.id.eq_ignore_ascii_case("Game")
            })
            .or_else(|| {
                manifest
                    .executables
                    .iter()
                    .find(|e| e.target_device_family.eq_ignore_ascii_case(family))
            })
        {
            return Some(found);
        }
    }

    manifest.executables.first()
}

pub fn select_executable(
    manifest: &GameManifest,
    preferred: Option<TargetFamily>,
) -> Option<&ExecutableEntry> {
    select_executable_for_runtime(manifest, preferred, false)
}

pub fn default_data_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("krait");
        }
    }
    if let Ok(home) = env::var("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("krait");
    }
    PathBuf::from(".krait")
}

#[cfg(test)]
mod tests {
    use super::*;
    use krait_inspect::manifest::parse_microsoft_game_config;

    #[test]
    fn smart_delivery_prefers_scarlett_then_override() {
        let xml = r#"<Game configVersion="1">
          <TitleId>AABBCCDD</TitleId>
          <ExecutableList>
            <Executable Name="GamePC.exe" TargetDeviceFamily="PC" Id="Game" />
            <Executable Name="GameOne.exe" TargetDeviceFamily="XboxOne" Id="Game" />
            <Executable Name="GameXS.exe" TargetDeviceFamily="Scarlett" Id="Game" />
          </ExecutableList>
        </Game>"#;
        let m = parse_microsoft_game_config(xml);
        assert_eq!(select_executable(&m, None).unwrap().name, "GameXS.exe");
        assert_eq!(
            select_executable(&m, Some(TargetFamily::Pc)).unwrap().name,
            "GamePC.exe"
        );
        assert_eq!(
            select_executable(&m, Some(TargetFamily::XboxOne))
                .unwrap()
                .name,
            "GameOne.exe"
        );
        assert_eq!(
            select_executable_for_runtime(&m, None, true).unwrap().name,
            "GamePC.exe"
        );
        assert_eq!(
            RuntimeBackend::parse("proton"),
            Some(RuntimeBackend::Proton)
        );
        assert_eq!(RuntimeBackend::parse("wine"), Some(RuntimeBackend::Wine));
        assert_eq!(
            RuntimeBackend::parse("native"),
            Some(RuntimeBackend::Native)
        );
    }
}
