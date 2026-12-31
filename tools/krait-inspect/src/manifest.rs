// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityInfo {
    pub name: String,
    pub publisher: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutableEntry {
    pub name: String,
    pub target_device_family: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameManifest {
    pub identity: Option<IdentityInfo>,
    pub title_id: Option<String>,
    pub display_name: Option<String>,
    pub square_150_logo: Option<String>,
    pub splash_screen_image: Option<String>,
    pub store_id: Option<String>,
    pub msa_app_id: Option<String>,
    pub scid: Option<String>,
    pub executables: Vec<ExecutableEntry>,
}

fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let bytes = xml.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            out.push(b as char);
            if b == q {
                quote = None;
            }
            i += 1;
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
            out.push(b as char);
            i += 1;
        } else if bytes[i..].starts_with(b"<!--") {
            i += 4;
            if let Some(rel) = xml[i..].find("-->") {
                i += rel + 3;
            } else {
                break;
            }
        } else {
            let ch = xml[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn unescape_xml(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let ent = &after[..semi];
            let decoded = match ent {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "amp" => Some('&'),
                s if s.starts_with("#x") || s.starts_with("#X") => u32::from_str_radix(&s[2..], 16)
                    .ok()
                    .and_then(char::from_u32),
                s if s.starts_with('#') => s[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn extract_attr(tag: &str, attr: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let mut i = 0;
    // Skip leading '<tagName'.
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
        i += 1;
    }
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' || bytes[i] == b'/' {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = &tag[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1; // skip '='
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote == b'"' || quote == b'\'' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            if i < bytes.len() {
                if name == attr {
                    return Some(unescape_xml(&tag[val_start..i]));
                }
                i += 1;
            } else {
                break;
            }
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                i += 1;
            }
            if name == attr {
                return Some(unescape_xml(&tag[val_start..i]));
            }
        }
    }
    None
}

fn extract_element_text(xml: &str, tag: &str) -> Option<String> {
    let lower = xml.to_ascii_lowercase();
    let tag_lower = tag.to_ascii_lowercase();
    let open_prefix = format!("<{tag_lower}");
    let close_needle = format!("</{tag_lower}");
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(&open_prefix) {
        let start = pos + rel;
        let next_idx = start + open_prefix.len();
        let next_ch = xml.as_bytes().get(next_idx).copied().unwrap_or(0);
        let boundary_ok = next_ch == b'>' || next_ch == b'/' || next_ch.is_ascii_whitespace();
        let open_end = find_tag_end(xml, next_idx)?;
        if boundary_ok {
            let open_tag = xml[start..open_end].trim_end();
            if !open_tag.ends_with("/>") {
                if let Some(crel) = lower[open_end..].find(&close_needle) {
                    let close_start = open_end + crel;
                    return Some(unescape_xml(xml[open_end..close_start].trim()));
                }
            }
        }
        pos = open_end;
    }
    None
}

fn find_tag_end(xml: &str, start: usize) -> Option<usize> {
    let bytes = xml.as_bytes();
    let mut i = start;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn find_tags<'a>(xml: &'a str, tag_name: &str) -> Vec<&'a str> {
    let needle = format!("<{tag_name}");
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = xml[pos..].find(&needle) {
        let start = pos + rel;
        let next_idx = start + needle.len();
        let next_ch = xml.as_bytes().get(next_idx).copied().unwrap_or(b' ');
        let boundary_ok = next_ch.is_ascii_whitespace() || next_ch == b'>' || next_ch == b'/';
        if let Some(end) = find_tag_end(xml, next_idx) {
            if boundary_ok {
                out.push(&xml[start..end]);
            }
            pos = end;
        } else {
            break;
        }
    }
    out
}

pub fn parse_microsoft_game_config(xml: &str) -> GameManifest {
    let cleaned = strip_xml_comments(xml);
    let xml = cleaned.as_str();
    let identity = find_tags(xml, "Identity").first().map(|tag| IdentityInfo {
        name: extract_attr(tag, "Name").unwrap_or_default(),
        publisher: extract_attr(tag, "Publisher").unwrap_or_default(),
        version: extract_attr(tag, "Version").unwrap_or_default(),
    });

    let title_id = extract_element_text(xml, "TitleId");

    let shell_visuals = find_tags(xml, "ShellVisuals");
    let display_name = shell_visuals
        .first()
        .and_then(|tag| extract_attr(tag, "DefaultDisplayName"));
    let square_150_logo = shell_visuals
        .first()
        .and_then(|tag| extract_attr(tag, "Square150x150Logo"));
    let splash_screen_image = shell_visuals
        .first()
        .and_then(|tag| extract_attr(tag, "SplashScreenImage"));
    let store_id = extract_element_text(xml, "StoreId");
    let msa_app_id = extract_element_text(xml, "MSAAppId");
    let scid = extract_element_text(xml, "ServiceConfigId")
        .or_else(|| extract_element_text(xml, "Scid"))
        .or_else(|| {
            find_tags(xml, "ExtendedAttribute")
                .into_iter()
                .find_map(|tag| {
                    let name = extract_attr(tag, "Name")?;
                    if name.eq_ignore_ascii_case("Scid")
                        || name.eq_ignore_ascii_case("ServiceConfigId")
                    {
                        extract_attr(tag, "Value").filter(|v| !v.trim().is_empty())
                    } else {
                        None
                    }
                })
        });

    let executables = find_tags(xml, "Executable")
        .into_iter()
        .map(|tag| ExecutableEntry {
            name: extract_attr(tag, "Name").unwrap_or_default(),
            target_device_family: extract_attr(tag, "TargetDeviceFamily").unwrap_or_default(),
            id: extract_attr(tag, "Id").unwrap_or_default(),
        })
        .collect();

    GameManifest {
        identity,
        title_id,
        display_name,
        square_150_logo,
        splash_screen_image,
        store_id,
        msa_app_id,
        scid,
        executables,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestKind {
    MicrosoftGameConfig,
    AppxManifest,
}

/// Parses a legacy/UWP `AppxManifest.xml` into a `GameManifest`.
pub fn parse_appx_manifest(xml: &str) -> GameManifest {
    let cleaned = strip_xml_comments(xml);
    let xml = cleaned.as_str();
    let identity = find_tags(xml, "Identity").first().map(|tag| IdentityInfo {
        name: extract_attr(tag, "Name").unwrap_or_default(),
        publisher: extract_attr(tag, "Publisher").unwrap_or_default(),
        version: extract_attr(tag, "Version").unwrap_or_default(),
    });

    let target_family = find_tags(xml, "TargetDeviceFamily")
        .first()
        .and_then(|tag| extract_attr(tag, "Name"))
        .map(|n| {
            if n.contains("Xbox") {
                "XboxOne".to_owned()
            } else {
                "PC".to_owned()
            }
        })
        .unwrap_or_else(|| "PC".to_owned());

    let visuals = find_tags(xml, "uap:VisualElements")
        .into_iter()
        .chain(find_tags(xml, "VisualElements"))
        .next();
    let display_name = visuals
        .and_then(|tag| extract_attr(tag, "DisplayName"))
        .or_else(|| extract_element_text(xml, "DisplayName"));
    let square_150_logo = visuals.and_then(|tag| extract_attr(tag, "Square150x150Logo"));
    let splash_screen_image = find_tags(xml, "uap:SplashScreen")
        .into_iter()
        .chain(find_tags(xml, "SplashScreen"))
        .next()
        .and_then(|tag| extract_attr(tag, "Image"));

    let title_id = extract_element_text(xml, "TitleId");
    let store_id = extract_element_text(xml, "StoreId");
    let msa_app_id = extract_element_text(xml, "MSAAppId");
    let scid =
        extract_element_text(xml, "ServiceConfigId").or_else(|| extract_element_text(xml, "Scid"));

    let executables = find_tags(xml, "Application")
        .into_iter()
        .filter_map(|tag| {
            let exe = extract_attr(tag, "Executable").filter(|s| !s.trim().is_empty())?;
            let id = extract_attr(tag, "Id").unwrap_or_else(|| "App".to_owned());
            Some(ExecutableEntry {
                name: exe,
                target_device_family: target_family.clone(),
                id,
            })
        })
        .collect();

    GameManifest {
        identity,
        title_id,
        display_name,
        square_150_logo,
        splash_screen_image,
        store_id,
        msa_app_id,
        scid,
        executables,
    }
}

pub fn parse_game_manifest(kind: ManifestKind, xml: &str) -> GameManifest {
    match kind {
        ManifestKind::MicrosoftGameConfig => parse_microsoft_game_config(xml),
        ManifestKind::AppxManifest => parse_appx_manifest(xml),
    }
}

fn find_file_case_insensitive(dir: &Path, target: &str) -> Option<PathBuf> {
    let canonical = dir.join(target);
    if canonical.is_file() {
        return Some(canonical);
    }
    let entries = fs::read_dir(dir).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(target))
        })
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    matches.sort();
    matches.into_iter().next()
}

/// Locates `MicrosoftGame.config` inside `dir`, matching case-insensitively on Linux filesystems.
pub fn find_game_config(dir: &Path) -> Option<PathBuf> {
    find_file_case_insensitive(dir, "MicrosoftGame.config")
}

/// Locates `MicrosoftGame.config` or falls back to `AppxManifest.xml` inside `dir`.
pub fn find_game_manifest(dir: &Path) -> Option<(PathBuf, ManifestKind)> {
    if let Some(p) = find_file_case_insensitive(dir, "MicrosoftGame.config") {
        return Some((p, ManifestKind::MicrosoftGameConfig));
    }
    find_file_case_insensitive(dir, "AppxManifest.xml").map(|p| (p, ManifestKind::AppxManifest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn finds_microsoft_game_config_case_insensitively() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "krait-manifest-case-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("MicrosoftGame.Config");
        fs::write(&cfg, "<Game></Game>").unwrap();
        assert_eq!(find_game_config(&dir).as_deref(), Some(cfg.as_path()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_smart_delivery_manifest() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<Game configVersion="1">
  <Identity Name="Example.Title" Publisher="CN=00000000-0000-0000-0000-000000000000" Version="1.2.3.4" />
  <TitleId>4B524149</TitleId>
  <ExecutableList>
    <Executable Name="TitleScarlett.exe" TargetDeviceFamily="Scarlett" Id="Game" />
    <Executable Name="TitlePC.exe" TargetDeviceFamily="PC" Id="Game" />
  </ExecutableList>
  <ShellVisuals DefaultDisplayName="Krait &amp; Test" Square150x150Logo="logo.png" SplashScreenImage="splash.png" />
  <StoreId>9NEXAMPLE123</StoreId>
  <MSAAppId>0000000048123456</MSAAppId>
  <ServiceConfigId>00000000-0000-0000-0000-00004b524149</ServiceConfigId>
</Game>"#;
        let m = parse_microsoft_game_config(xml);
        assert_eq!(m.title_id.as_deref(), Some("4B524149"));
        assert_eq!(m.display_name.as_deref(), Some("Krait & Test"));
        assert_eq!(m.square_150_logo.as_deref(), Some("logo.png"));
        assert_eq!(m.splash_screen_image.as_deref(), Some("splash.png"));
        assert_eq!(m.store_id.as_deref(), Some("9NEXAMPLE123"));
        assert_eq!(m.msa_app_id.as_deref(), Some("0000000048123456"));
        assert_eq!(
            m.scid.as_deref(),
            Some("00000000-0000-0000-0000-00004b524149")
        );
        assert_eq!(m.identity.as_ref().unwrap().name, "Example.Title");
        assert_eq!(m.identity.as_ref().unwrap().version, "1.2.3.4");
        assert_eq!(m.executables.len(), 2);
        assert_eq!(m.executables[0].name, "TitleScarlett.exe");
        assert_eq!(m.executables[0].target_device_family, "Scarlett");
        assert_eq!(m.executables[1].target_device_family, "PC");
    }

    #[test]
    fn parses_extended_attribute_scid() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<Game configVersion="1">
  <TitleId>12345678</TitleId>
  <ExtendedAttributeList>
    <ExtendedAttribute Name="SandboxIds" Value="TEST.0" />
    <ExtendedAttribute Name="Scid" Value="00000000-0000-0000-0000-000012345678" />
  </ExtendedAttributeList>
</Game>"#;
        let m = parse_microsoft_game_config(xml);
        assert_eq!(m.title_id.as_deref(), Some("12345678"));
        assert_eq!(
            m.scid.as_deref(),
            Some("00000000-0000-0000-0000-000012345678")
        );
    }

    #[test]
    fn ignores_comments_handles_quoted_gt_and_unescapes_amp_last() {
        let xml = r#"<Game>
  <!-- <TitleId>DEADBEEF</TitleId> -->
  <TitleId>12345678</TitleId>
  <ShellVisuals Note="Name='Fake'" DefaultDisplayName="A &gt; B &amp;lt; C" />
  <Executable Desc="a > b" Name="SampleGame.exe" TargetDeviceFamily="PC" Id="Game" />
</Game>"#;
        let m = parse_microsoft_game_config(xml);
        assert_eq!(m.title_id.as_deref(), Some("12345678"));
        assert_eq!(m.display_name.as_deref(), Some("A > B &lt; C"));
        assert_eq!(m.executables.len(), 1);
        assert_eq!(m.executables[0].name, "SampleGame.exe");
    }

    #[test]
    fn parses_attributed_elements_numeric_entities_and_quoted_comments() {
        let xml = r#"<Game>
  <TitleId xmlns="urn:test">12345678</TitleId>
  <ShellVisuals Note="keep <!-- inside attr -->" DefaultDisplayName="Krait&#39;s&#x27; Demo&#8482; &amp;#39;" />
  <Executable Name="SampleGame.exe" TargetDeviceFamily="PC" Id="Game" />
</Game>"#;
        let m = parse_microsoft_game_config(xml);
        assert_eq!(m.title_id.as_deref(), Some("12345678"));
        assert_eq!(
            m.display_name.as_deref(),
            Some("Krait's' Demo\u{2122} &#39;")
        );
        assert_eq!(m.executables.len(), 1);
        assert_eq!(m.executables[0].name, "SampleGame.exe");
    }

    #[test]
    fn parses_appx_manifest_and_falls_back_when_game_config_absent() {
        let appx = r#"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
         xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10">
  <Identity Name="SampleUwp.Title" Publisher="CN=SamplePublisher" Version="2.3.4.5" />
  <Properties>
    <DisplayName>Sample UWP Title</DisplayName>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.22621.0" />
  </Dependencies>
  <Applications>
    <Application Id="App" Executable="SampleGame.exe" EntryPoint="Sample.App">
      <uap:VisualElements DisplayName="Sample UWP Title" Square150x150Logo="Assets\Logo.png">
        <uap:SplashScreen Image="Assets\Splash.png" />
      </uap:VisualElements>
    </Application>
  </Applications>
</Package>"#;
        let m = parse_appx_manifest(appx);
        assert_eq!(m.identity.as_ref().unwrap().name, "SampleUwp.Title");
        assert_eq!(m.identity.as_ref().unwrap().publisher, "CN=SamplePublisher");
        assert_eq!(m.identity.as_ref().unwrap().version, "2.3.4.5");
        assert_eq!(m.display_name.as_deref(), Some("Sample UWP Title"));
        assert_eq!(m.square_150_logo.as_deref(), Some("Assets\\Logo.png"));
        assert_eq!(m.splash_screen_image.as_deref(), Some("Assets\\Splash.png"));
        assert_eq!(m.executables.len(), 1);
        assert_eq!(m.executables[0].name, "SampleGame.exe");
        assert_eq!(m.executables[0].id, "App");
        assert_eq!(m.executables[0].target_device_family, "PC");

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "krait-manifest-appx-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let appx_path = dir.join("AppxManifest.xml");
        fs::write(&appx_path, appx).unwrap();
        let found = find_game_manifest(&dir).unwrap();
        assert_eq!(found.0, appx_path);
        assert_eq!(found.1, ManifestKind::AppxManifest);
        let parsed = parse_game_manifest(found.1, appx);
        assert_eq!(parsed.executables[0].name, "SampleGame.exe");
        let _ = fs::remove_dir_all(&dir);
    }
}
