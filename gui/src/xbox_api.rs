// SPDX-License-Identifier: GPL-3.0-only

use crate::models::{GameEntry, GameSource, GameStatus, ItemKind, PackageKind, SupportStatus};
use krait_cloud::http::{percent_encode_segment, send, HttpRequest};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub fn normalize_xbox_image_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("//") {
        return format!("https:{trimmed}");
    }
    let upgrades = [
        (
            "http://store-images.s-microsoft.com/",
            "https://store-images.s-microsoft.com/",
        ),
        (
            "http://images-eds.xboxlive.com/",
            "https://images-eds-ssl.xboxlive.com/",
        ),
        (
            "http://images-eds-ssl.xboxlive.com/",
            "https://images-eds-ssl.xboxlive.com/",
        ),
        (
            "http://dlassets.xboxlive.com/",
            "https://dlassets-ssl.xboxlive.com/",
        ),
        (
            "http://dlassets-ssl.xboxlive.com/",
            "https://dlassets-ssl.xboxlive.com/",
        ),
    ];
    let lower = trimmed.to_ascii_lowercase();
    for (prefix, replacement) in upgrades {
        if lower.starts_with(prefix) {
            return format!("{replacement}{}", &trimmed[prefix.len()..]);
        }
    }
    trimmed.to_owned()
}

pub fn build_xbox_thumbnail_url(url: &str, width: u32, height: u32) -> String {
    let normalized = normalize_xbox_image_url(url);
    let lower = normalized.to_ascii_lowercase();
    let resizable = lower.starts_with("https://store-images.s-microsoft.com/")
        || lower.starts_with("https://images-eds-ssl.xboxlive.com/");
    if resizable && !lower.contains("w=") && !lower.contains("format=") {
        let sep = if normalized.contains('?') { '&' } else { '?' };
        format!("{normalized}{sep}w={width}&h={height}&q=85&format=jpg")
    } else {
        normalized
    }
}

pub fn normalize_xbox_title_id(val: Option<&Value>) -> String {
    match val {
        Some(Value::Number(n)) => match n.as_u64() {
            Some(v) if v > 0 && v <= u32::MAX as u64 => format!("{v:08X}"),
            _ => "00000000".to_owned(),
        },
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return "00000000".to_owned();
            }
            if let Some(hex) = trimmed
                .strip_prefix("0x")
                .or_else(|| trimmed.strip_prefix("0X"))
            {
                return u32::from_str_radix(hex, 16)
                    .ok()
                    .filter(|&v| v != 0)
                    .map(|v| format!("{v:08X}"))
                    .unwrap_or_else(|| "00000000".to_owned());
            }
            if trimmed.bytes().all(|b| b.is_ascii_digit()) {
                if trimmed.len() == 8 {
                    return trimmed.to_ascii_uppercase();
                }
                return trimmed
                    .parse::<u32>()
                    .ok()
                    .filter(|&v| v != 0)
                    .map(|v| format!("{v:08X}"))
                    .unwrap_or_else(|| "00000000".to_owned());
            }
            if trimmed.len() <= 8 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
                return u32::from_str_radix(trimmed, 16)
                    .ok()
                    .filter(|&v| v != 0)
                    .map(|v| format!("{v:08X}"))
                    .unwrap_or_else(|| "00000000".to_owned());
            }
            "00000000".to_owned()
        }
        _ => "00000000".to_owned(),
    }
}

fn title_id_to_decimal_u32(title_id: &str) -> Option<u32> {
    let trimmed = title_id.trim();
    if trimmed.is_empty() || trimmed == "00000000" {
        return None;
    }
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        return u32::from_str_radix(hex, 16).ok().filter(|&v| v != 0);
    }
    if trimmed.len() <= 8 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return u32::from_str_radix(trimmed, 16).ok().filter(|&v| v != 0);
    }
    trimmed.parse::<u32>().ok().filter(|&v| v != 0)
}

fn looks_like_store_product_id(s: &str) -> bool {
    s.len() == 12 && s.starts_with('9') && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn push_unique_device(devices: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    if !devices.iter().any(|d| d.eq_ignore_ascii_case(trimmed)) {
        devices.push(trimmed.to_owned());
    }
}

fn map_platform_name_to_device(name: &str) -> Option<&'static str> {
    let lower = name.trim().to_ascii_lowercase();
    if lower == "windows.desktop"
        || lower == "windows.universal"
        || lower == "pc"
        || lower == "win32"
    {
        Some("PC")
    } else if lower == "windows.xbox" || lower == "xboxseries" {
        Some("XboxSeries")
    } else if lower == "xboxone" {
        Some("XboxOne")
    } else if lower == "xbox360" {
        Some("Xbox360")
    } else if lower == "windows.mobile" || lower == "mobile" || lower == "android" || lower == "ios"
    {
        Some("Mobile")
    } else {
        None
    }
}

pub fn classify_entry_support(entry: &mut GameEntry, cik_count: usize) {
    if entry.is_installed() {
        if matches!(
            entry.package_kind,
            PackageKind::ConsoleXvc | PackageKind::ConsoleXvd
        ) {
            entry.support_status = SupportStatus::ConsoleReady;
            entry.support_reason =
                Some("Unpacked console package ready for Scarlett/native runtime.".to_owned());
        } else {
            if entry.package_kind == PackageKind::Unknown {
                entry.package_kind = PackageKind::PcGdk;
            }
            entry.support_status = SupportStatus::Supported;
            entry.support_reason = Some("Installed local PC GDK/desktop package.".to_owned());
        }
        return;
    }

    let has_pc = entry.devices.iter().any(|d| {
        matches!(
            d.to_ascii_lowercase().as_str(),
            "pc" | "win32" | "windows.desktop" | "windows.universal"
        )
    });
    let has_xbox = entry.devices.iter().any(|d| {
        matches!(
            d.to_ascii_lowercase().as_str(),
            "xbox" | "xboxseries" | "xboxone" | "xbox360" | "windows.xbox"
        )
    });
    let has_mobile = entry.devices.iter().any(|d| {
        matches!(
            d.to_ascii_lowercase().as_str(),
            "mobile" | "android" | "ios" | "windows.mobile"
        )
    });

    if has_pc {
        if entry.package_kind == PackageKind::Msixvc2 {
            entry.support_status = SupportStatus::NotSupported;
            entry.support_reason =
                Some("Encrypted MSIXVC2 requires external Gaming Services extraction.".to_owned());
        } else {
            entry.package_kind = PackageKind::PcGdk;
            entry.support_status = SupportStatus::Supported;
            entry.support_reason =
                Some("Windows PC / Play Anywhere package supported via Proton.".to_owned());
        }
    } else if has_xbox {
        if entry.package_kind == PackageKind::Unknown {
            entry.package_kind = PackageKind::ConsoleXvc;
        }
        entry.support_status = SupportStatus::ConsoleNeedsKey;
        entry.support_reason = if cik_count > 0 {
            Some(
                "Console-only package (Windows.Xbox). Import .xvc/.xvd using your local CIK store."
                    .to_owned(),
            )
        } else {
            Some(
                "Console-only title (Windows.Xbox). Supply a user .cik key and .xvc/.xvd package to unpack."
                    .to_owned(),
            )
        };
    } else if has_mobile {
        entry.package_kind = PackageKind::Mobile;
        entry.support_status = SupportStatus::NotSupported;
        entry.support_reason =
            Some("Mobile-only package; no Windows PC or Xbox package available.".to_owned());
    } else if entry.package_kind == PackageKind::Msixvc2 {
        entry.support_status = SupportStatus::NotSupported;
        entry.support_reason =
            Some("Encrypted MSIXVC2 requires external Gaming Services extraction.".to_owned());
    } else {
        entry.support_status = SupportStatus::NotSupported;
        entry.support_reason =
            Some("No supported Windows PC or Xbox package metadata found.".to_owned());
    }
}

fn ensure_unique_id(base: String, used_ids: &mut HashSet<String>) -> String {
    if used_ids.insert(base.to_ascii_lowercase()) {
        return base;
    }
    let mut n = 2u32;
    loop {
        let cand = format!("{base}-{n}");
        if used_ids.insert(cand.to_ascii_lowercase()) {
            return cand;
        }
        n += 1;
    }
}

fn extract_availability_product_id(detail: &Value) -> Option<String> {
    let avails = detail.get("availabilities").and_then(Value::as_array)?;
    let mut fallback: Option<String> = None;
    for av in avails {
        let pid = av
            .get("ProductId")
            .or_else(|| av.get("productId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| looks_like_store_product_id(s));
        let Some(pid) = pid else {
            continue;
        };
        let is_pc = av
            .get("Platforms")
            .or_else(|| av.get("platforms"))
            .and_then(Value::as_array)
            .is_some_and(|plats| {
                plats.iter().filter_map(Value::as_str).any(|p| {
                    matches!(
                        p.to_ascii_lowercase().as_str(),
                        "pc" | "desktop" | "windows.desktop" | "windows.universal"
                    )
                })
            });
        if is_pc {
            return Some(pid.to_owned());
        }
        if fallback.is_none() {
            fallback = Some(pid.to_owned());
        }
    }
    fallback
}

pub fn parse_titlehub_json(raw: &str) -> Result<Vec<GameEntry>, String> {
    let val: Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid TitleHub JSON: {e}"))?;
    let titles = val
        .get("titles")
        .and_then(Value::as_array)
        .ok_or("TitleHub response missing 'titles' array")?;

    let mut out = Vec::new();
    let mut used_ids = HashSet::new();
    for item in titles {
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let title_id = normalize_xbox_title_id(item.get("titleId"));
        let detail = item.get("detail");
        let product_id = item
            .get("modernTitleId")
            .and_then(Value::as_str)
            .filter(|s| looks_like_store_product_id(s))
            .map(str::to_owned)
            .or_else(|| {
                detail
                    .and_then(|d| d.get("productId"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
            .or_else(|| detail.and_then(extract_availability_product_id));
        let publisher = detail
            .and_then(|d| d.get("publisherName"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let description = detail
            .and_then(|d| d.get("shortDescription").or_else(|| d.get("description")))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let cover_url = item
            .get("displayImage")
            .and_then(Value::as_str)
            .map(normalize_xbox_image_url)
            .or_else(|| {
                item.get("images")
                    .and_then(Value::as_array)
                    .and_then(|arr| {
                        arr.iter()
                            .find(|img| {
                                matches!(
                                    img.get("type").and_then(Value::as_str),
                                    Some("BoxArt" | "Poster" | "Tile" | "Hero")
                                )
                            })
                            .or_else(|| arr.first())
                            .and_then(|img| img.get("url").and_then(Value::as_str))
                            .map(normalize_xbox_image_url)
                    })
            });
        let ach = item.get("achievement");
        let achievements_unlocked = ach
            .and_then(|a| a.get("currentAchievements"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        let achievements_total = ach
            .and_then(|a| a.get("totalAchievements"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        let gamerscore = ach
            .and_then(|a| a.get("currentGamerscore"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;

        let mut devices = Vec::new();
        if let Some(arr) = item.get("devices").and_then(Value::as_array) {
            for d in arr.iter().filter_map(Value::as_str) {
                push_unique_device(&mut devices, d);
            }
        }
        if let Some(avails) = detail
            .and_then(|d| d.get("availabilities"))
            .and_then(Value::as_array)
        {
            for av in avails {
                if let Some(plats) = av
                    .get("Platforms")
                    .or_else(|| av.get("platforms"))
                    .and_then(Value::as_array)
                {
                    for p in plats.iter().filter_map(Value::as_str) {
                        if let Some(mapped) = map_platform_name_to_device(p) {
                            push_unique_device(&mut devices, mapped);
                        } else {
                            push_unique_device(&mut devices, p);
                        }
                    }
                }
            }
        }

        // Note: TitleHub sets `mediaItemType: "Application"` even for games, so rely on `type`.
        let item_kind = match item
            .get("type")
            .and_then(Value::as_str)
            .map(|s| s.to_ascii_lowercase())
            .as_deref()
        {
            Some("application" | "app") => ItemKind::Application,
            _ => ItemKind::Game,
        };

        let multiplayer_capable = detail
            .and_then(|d| d.get("capabilities"))
            .and_then(Value::as_array)
            .is_some_and(|caps| {
                caps.iter().filter_map(Value::as_str).any(|c| {
                    let lc = c.to_ascii_lowercase();
                    lc.contains("multiplayer") || lc.contains("coop")
                })
            });

        let base_id = product_id.clone().unwrap_or_else(|| {
            if title_id != "00000000" {
                title_id.clone()
            } else {
                format!("title-{}", &krait_cloud::sha256_hex(name.as_bytes())[..12])
            }
        });
        let id = ensure_unique_id(base_id, &mut used_ids);
        let mut entry = GameEntry {
            id,
            title: name.to_owned(),
            title_id,
            product_id,
            publisher,
            description,
            cover_url,
            source: GameSource::XboxAccount,
            status: GameStatus::NotInstalled,
            achievements_unlocked,
            achievements_total,
            gamerscore,
            devices,
            item_kind,
            multiplayer_capable,
            ..Default::default()
        };
        classify_entry_support(&mut entry, 0);
        out.push(entry);
    }
    Ok(out)
}

pub fn parse_inventory_page(raw: &str) -> Result<(Vec<String>, Option<String>), String> {
    let val: Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid inventory JSON: {e}"))?;
    let items = val
        .get("items")
        .or_else(|| val.get("Items"))
        .and_then(Value::as_array)
        .ok_or("inventory response missing 'items' array")?;

    let mut ids = Vec::new();
    for item in items {
        let pid = item
            .get("productId")
            .or_else(|| item.get("ProductId"))
            .and_then(Value::as_str);
        if let Some(p) = pid {
            if p.len() == 12 && !ids.iter().any(|x: &String| x.eq_ignore_ascii_case(p)) {
                ids.push(p.to_owned());
            }
        }
    }
    let continuation = val
        .get("pagingInfo")
        .or_else(|| val.get("PagingInfo"))
        .and_then(|p| {
            p.get("continuationToken")
                .or_else(|| p.get("ContinuationToken"))
        })
        .or_else(|| val.get("continuationToken"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Ok((ids, continuation))
}

pub fn parse_inventory_product_ids(raw: &str) -> Result<Vec<String>, String> {
    Ok(parse_inventory_page(raw)?.0)
}

pub fn parse_collections_page(raw: &str) -> Result<(Vec<String>, Option<String>), String> {
    let val: Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid collections JSON: {e}"))?;
    let items = val
        .get("items")
        .or_else(|| val.get("Items"))
        .and_then(Value::as_array)
        .ok_or("collections response missing 'items' array")?;
    let mut ids = Vec::new();
    for item in items {
        if let Some(pid) = item
            .get("productId")
            .or_else(|| item.get("ProductId"))
            .and_then(Value::as_str)
        {
            if pid.len() == 12 && !ids.iter().any(|x: &String| x.eq_ignore_ascii_case(pid)) {
                ids.push(pid.to_owned());
            }
        }
    }
    let continuation = val
        .get("continuationToken")
        .or_else(|| val.get("ContinuationToken"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Ok((ids, continuation))
}

pub fn parse_display_catalog_json(raw: &str) -> Result<Vec<GameEntry>, String> {
    let val: Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid DisplayCatalog JSON: {e}"))?;
    let products = if let Some(arr) = val.get("Products").and_then(Value::as_array) {
        arr.clone()
    } else if let Some(prod) = val.get("Product") {
        vec![prod.clone()]
    } else {
        return Err("DisplayCatalog response missing 'Products' or 'Product'".to_owned());
    };

    let mut out = Vec::new();
    let mut used_ids = HashSet::new();
    for prod in products {
        let Some(pid) = prod.get("ProductId").and_then(Value::as_str) else {
            continue;
        };
        if !used_ids.insert(pid.to_ascii_lowercase()) {
            continue;
        }
        let loc = prod
            .get("LocalizedProperties")
            .and_then(Value::as_array)
            .and_then(|a| a.first());
        let title = loc
            .and_then(|l| l.get("ProductTitle"))
            .and_then(Value::as_str)
            .unwrap_or(pid)
            .to_owned();
        let publisher = loc
            .and_then(|l| l.get("PublisherName"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let description = loc
            .and_then(|l| {
                l.get("ShortDescription")
                    .or_else(|| l.get("ProductDescription"))
            })
            .and_then(Value::as_str)
            .map(str::to_owned);
        let cover_url = loc
            .and_then(|l| l.get("Images"))
            .and_then(Value::as_array)
            .and_then(|imgs| {
                ["BoxArt", "TitledHeroArt", "Poster", "SuperHeroArt", "Tile"]
                    .iter()
                    .find_map(|purpose| {
                        imgs.iter().find(|i| {
                            i.get("ImagePurpose").and_then(Value::as_str) == Some(*purpose)
                        })
                    })
                    .or_else(|| imgs.first())
                    .and_then(|i| i.get("Uri").and_then(Value::as_str))
                    .map(normalize_xbox_image_url)
            });
        let props = prod.get("Properties");
        let tid_val = props.and_then(|p| p.get("XboxTitleId")).or_else(|| {
            prod.get("AlternateIds")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter()
                        .find(|a| a.get("IdType").and_then(Value::as_str) == Some("XboxTitleId"))
                        .and_then(|a| a.get("Value"))
                })
        });
        let title_id = normalize_xbox_title_id(tid_val);

        let item_kind = match prod
            .get("ProductKind")
            .and_then(Value::as_str)
            .map(|s| s.to_ascii_lowercase())
            .as_deref()
        {
            Some("application" | "app") => ItemKind::Application,
            _ => ItemKind::Game,
        };

        let multiplayer_capable = props
            .and_then(|p| p.get("Attributes"))
            .and_then(Value::as_array)
            .is_some_and(|attrs| {
                attrs.iter().any(|a| {
                    a.get("Name").and_then(Value::as_str).is_some_and(|n| {
                        let ln = n.to_ascii_lowercase();
                        ln.contains("onlinemultiplayer")
                            || ln.contains("crossplatformmultiplayer")
                            || ln.contains("coopsupportonline")
                            || ln.contains("multiplayer")
                    })
                })
            });

        let mut pkg_devices = Vec::new();
        let mut avail_devices = Vec::new();
        let mut saw_msixvc = false;
        let mut saw_msixvc2 = false;
        let mut saw_xvc = false;
        let mut saw_appx = false;

        if let Some(dsas) = prod
            .get("DisplaySkuAvailabilities")
            .and_then(Value::as_array)
        {
            for dsa in dsas {
                if let Some(pkgs) = dsa
                    .get("Sku")
                    .and_then(|s| s.get("Properties"))
                    .and_then(|p| p.get("Packages"))
                    .and_then(Value::as_array)
                {
                    for pkg in pkgs {
                        if let Some(fmt) = pkg.get("PackageFormat").and_then(Value::as_str) {
                            match fmt.to_ascii_uppercase().as_str() {
                                "MSIXVC" => saw_msixvc = true,
                                "MSIXVC2" => saw_msixvc2 = true,
                                "XVC" => saw_xvc = true,
                                "APPX" | "EAPPX" | "MSIX" => saw_appx = true,
                                _ => {}
                            }
                        }
                        if let Some(deps) =
                            pkg.get("PlatformDependencies").and_then(Value::as_array)
                        {
                            for dep in deps {
                                if let Some(pn) = dep.get("PlatformName").and_then(Value::as_str) {
                                    if let Some(mapped) = map_platform_name_to_device(pn) {
                                        push_unique_device(&mut pkg_devices, mapped);
                                    } else {
                                        push_unique_device(&mut pkg_devices, pn);
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(avails) = dsa.get("Availabilities").and_then(Value::as_array) {
                    for av in avails {
                        if let Some(plats) = av
                            .get("Conditions")
                            .and_then(|c| c.get("ClientConditions"))
                            .and_then(|cc| cc.get("AllowedPlatforms"))
                            .and_then(Value::as_array)
                        {
                            for ap in plats {
                                if let Some(pn) = ap.get("PlatformName").and_then(Value::as_str) {
                                    if let Some(mapped) = map_platform_name_to_device(pn) {
                                        push_unique_device(&mut avail_devices, mapped);
                                    } else {
                                        push_unique_device(&mut avail_devices, pn);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Prefer real package PlatformDependencies over storefront AllowedPlatforms.
        let devices = if !pkg_devices.is_empty() {
            pkg_devices
        } else {
            avail_devices
        };

        let has_pc = devices.iter().any(|d| d.eq_ignore_ascii_case("PC"));
        let has_xbox = devices.iter().any(|d| {
            matches!(
                d.to_ascii_lowercase().as_str(),
                "xboxseries" | "xboxone" | "xbox"
            )
        });
        let has_mobile = devices.iter().any(|d| d.eq_ignore_ascii_case("Mobile"));
        let package_kind = if has_pc && (saw_msixvc || saw_appx || !saw_msixvc2) {
            PackageKind::PcGdk
        } else if saw_msixvc2 && !saw_msixvc && !saw_appx {
            PackageKind::Msixvc2
        } else if has_xbox || saw_xvc {
            PackageKind::ConsoleXvc
        } else if has_mobile {
            PackageKind::Mobile
        } else {
            PackageKind::Unknown
        };

        let mut entry = GameEntry {
            id: pid.to_owned(),
            title,
            title_id,
            product_id: Some(pid.to_owned()),
            publisher,
            description,
            cover_url,
            source: GameSource::StoreCatalog,
            status: GameStatus::NotInstalled,
            devices,
            item_kind,
            package_kind,
            multiplayer_capable,
            ..Default::default()
        };
        classify_entry_support(&mut entry, 0);
        out.push(entry);
    }
    Ok(out)
}

pub fn fetch_titlehub_library(xuid: u64, auth_header: &str) -> Result<Vec<GameEntry>, String> {
    fetch_titlehub_library_with_lang(xuid, auth_header, "en-US")
}

pub fn fetch_titlehub_library_with_lang(
    xuid: u64,
    auth_header: &str,
    accept_language: &str,
) -> Result<Vec<GameEntry>, String> {
    let url = format!(
        "https://titlehub.xboxlive.com/users/xuid({xuid})/titles/titlehistory/decoration/achievement,image,scid,detail?maxItems=1000"
    );
    let req = HttpRequest::new("GET", url)
        .header("Authorization", auth_header)
        .header("x-xbl-contract-version", "2")
        .header("Accept-Language", accept_language)
        .header("Accept", "application/json");
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("TitleHub returned HTTP {}", resp.status));
    }
    let body = String::from_utf8_lossy(&resp.body);
    parse_titlehub_json(&body)
}

pub fn fetch_store_entitlements(licensing_auth_header: &str) -> Result<Vec<String>, String> {
    let mut all_ids = Vec::new();
    let mut last_err: Option<String> = None;

    for item_type in ["Game"] {
        let mut token: Option<String> = None;
        for _page in 0..25 {
            let url = match token.as_deref() {
                Some(tok) => format!(
                    "https://inventory.xboxlive.com/users/me/inventory?itemType={item_type}&continuationToken={}",
                    percent_encode_segment(tok)
                ),
                None => format!(
                    "https://inventory.xboxlive.com/users/me/inventory?itemType={item_type}"
                ),
            };
            let req = HttpRequest::new("GET", url)
                .header("Authorization", licensing_auth_header)
                .header("x-xbl-contract-version", "4")
                .header("Accept", "application/json");
            let resp = match send(&req) {
                Ok(r) => r,
                Err(e) => {
                    last_err = Some(e);
                    break;
                }
            };
            if !(200..300).contains(&resp.status) {
                last_err = Some(format!(
                    "Inventory API ({item_type}) returned HTTP {}",
                    resp.status
                ));
                break;
            }
            let body = String::from_utf8_lossy(&resp.body);
            match parse_inventory_page(&body) {
                Ok((ids, cont)) => {
                    for id in ids {
                        if !all_ids.iter().any(|x: &String| x.eq_ignore_ascii_case(&id)) {
                            all_ids.push(id);
                        }
                    }
                    token = cont;
                    if token.is_none() {
                        break;
                    }
                }
                Err(e) => {
                    last_err = Some(e);
                    break;
                }
            }
        }
    }

    if all_ids.is_empty() {
        if let Some(err) = last_err {
            return Err(err);
        }
    }
    Ok(all_ids)
}

pub fn fetch_collections_product_ids(
    xuid: u64,
    licensing_auth_header: &str,
    market: &str,
) -> Result<Vec<String>, String> {
    let mkt = if market.trim().is_empty() {
        "US"
    } else {
        market.trim()
    };
    let mut all_ids = Vec::new();
    let mut continuation: Option<String> = None;

    for _page in 0..25 {
        let mut payload = json!({
            "beneficiaries": [{
                "identityType": "xuid",
                "identityValue": xuid.to_string(),
                "localTicketReference": "me"
            }],
            "market": mkt,
            "maxPageSize": 100
        });
        if let Some(ref tok) = continuation {
            payload["continuationToken"] = Value::String(tok.clone());
        }
        let req = HttpRequest::new(
            "POST",
            "https://collections.mp.microsoft.com/v7.0/collections/query",
        )
        .header("Authorization", licensing_auth_header)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(payload.to_string().into_bytes());
        let resp = send(&req)?;
        if !(200..300).contains(&resp.status) {
            return Err(format!("Collections API returned HTTP {}", resp.status));
        }
        let body = String::from_utf8_lossy(&resp.body);
        let (ids, cont) = parse_collections_page(&body)?;
        for id in ids {
            if !all_ids.iter().any(|x: &String| x.eq_ignore_ascii_case(&id)) {
                all_ids.push(id);
            }
        }
        continuation = cont;
        if continuation.is_none() {
            break;
        }
    }
    Ok(all_ids)
}

pub fn fetch_display_catalog(
    product_ids: &[String],
    market: &str,
) -> Result<Vec<GameEntry>, String> {
    fetch_display_catalog_with_languages(product_ids, market, "en-US")
}

pub fn fetch_display_catalog_with_languages(
    product_ids: &[String],
    market: &str,
    languages: &str,
) -> Result<Vec<GameEntry>, String> {
    if product_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut results = Vec::new();
    let mkt = percent_encode_segment(if market.trim().is_empty() {
        "US"
    } else {
        market.trim()
    });
    let langs_enc = percent_encode_segment(if languages.trim().is_empty() {
        "en-US"
    } else {
        languages.trim()
    });
    for chunk in product_ids.chunks(20) {
        let big_ids = chunk
            .iter()
            .map(|id| percent_encode_segment(id))
            .collect::<Vec<_>>()
            .join(",");
        let url = format!(
            "https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds={big_ids}&market={mkt}&languages={langs_enc}"
        );
        let req = HttpRequest::new("GET", url).header("Accept", "application/json");
        let resp = send(&req)?;
        if !(200..300).contains(&resp.status) {
            return Err(format!("DisplayCatalog returned HTTP {}", resp.status));
        }
        let body = String::from_utf8_lossy(&resp.body);
        results.extend(parse_display_catalog_json(&body)?);
    }
    Ok(results)
}

pub fn fetch_display_catalog_by_title_id(
    title_id: &str,
    market: &str,
    languages: &str,
) -> Result<Option<GameEntry>, String> {
    let Some(dec) = title_id_to_decimal_u32(title_id) else {
        return Ok(None);
    };
    let mkt = percent_encode_segment(if market.trim().is_empty() {
        "US"
    } else {
        market.trim()
    });
    let langs_enc = percent_encode_segment(if languages.trim().is_empty() {
        "en-US"
    } else {
        languages.trim()
    });
    let url = format!(
        "https://displaycatalog.mp.microsoft.com/v7.0/products/lookup?alternateId=XboxTitleId&Value={dec}&market={mkt}&languages={langs_enc}&fieldsTemplate=Details"
    );
    let req = HttpRequest::new("GET", url)
        .header("Accept", "application/json")
        .header("MS-CV", "DGU1mcuYo0WMMp+F.1");
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!(
            "DisplayCatalog lookup returned HTTP {}",
            resp.status
        ));
    }
    let body = String::from_utf8_lossy(&resp.body);
    Ok(parse_display_catalog_json(&body)?.into_iter().next())
}

fn apply_catalog_enrichment(entry: &mut GameEntry, cat: &GameEntry) {
    if entry.product_id.is_none() && cat.product_id.is_some() {
        entry.product_id = cat.product_id.clone();
    }
    if entry.publisher.is_none() && cat.publisher.is_some() {
        entry.publisher = cat.publisher.clone();
    }
    if entry.description.is_none() && cat.description.is_some() {
        entry.description = cat.description.clone();
    }
    if entry.cover_url.is_none() && cat.cover_url.is_some() {
        entry.cover_url = cat.cover_url.clone();
    }
    entry.item_kind = cat.item_kind;
    if cat.package_kind != PackageKind::Unknown {
        entry.package_kind = cat.package_kind;
    }
    entry.multiplayer_capable |= cat.multiplayer_capable;
    if !cat.devices.is_empty() && cat.package_kind != PackageKind::Unknown {
        let cat_has_pc = cat.devices.iter().any(|d| d.eq_ignore_ascii_case("PC"));
        if !cat_has_pc {
            entry.devices.retain(|d| {
                !matches!(
                    d.to_ascii_lowercase().as_str(),
                    "pc" | "win32" | "windows.desktop" | "windows.universal"
                )
            });
        }
    }
    for dev in &cat.devices {
        push_unique_device(&mut entry.devices, dev);
    }
}

pub fn enrich_account_library(
    mut entries: Vec<GameEntry>,
    market: &str,
    languages: &str,
    cik_count: usize,
) -> Vec<GameEntry> {
    let mut pids = Vec::new();
    for e in &entries {
        if let Some(ref pid) = e.product_id {
            if !pids.iter().any(|x: &String| x.eq_ignore_ascii_case(pid)) {
                pids.push(pid.clone());
            }
        }
    }

    if !pids.is_empty() {
        if let Ok(catalog_entries) = fetch_display_catalog_with_languages(&pids, market, languages)
        {
            let mut by_pid: HashMap<String, GameEntry> = HashMap::new();
            for ce in catalog_entries {
                if let Some(ref pid) = ce.product_id {
                    by_pid.insert(pid.to_ascii_uppercase(), ce);
                }
            }
            for e in &mut entries {
                if let Some(ref pid) = e.product_id {
                    if let Some(ce) = by_pid.get(&pid.to_ascii_uppercase()) {
                        apply_catalog_enrichment(e, ce);
                    }
                }
            }
        }
    }

    let mut tid_lookups = 0usize;
    for e in &mut entries {
        if e.product_id.is_none() && e.title_id != "00000000" && tid_lookups < 20 {
            tid_lookups += 1;
            if let Ok(Some(ce)) = fetch_display_catalog_by_title_id(&e.title_id, market, languages)
            {
                apply_catalog_enrichment(e, &ce);
            }
        }
        classify_entry_support(e, cik_count);
    }

    entries
}

pub const GAMEPASS_PC_SIGL_ID: &str = "fdd9e2a7-0fee-49f6-ad69-4354098401ff";

pub fn parse_gamepass_sigl_json(raw: &str) -> Result<Vec<String>, String> {
    let val: Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid Game Pass SIGL JSON: {e}"))?;
    let arr = val
        .as_array()
        .ok_or("Game Pass SIGL response is not a JSON array")?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in arr {
        let Some(pid) = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| s.len() == 12 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        else {
            continue;
        };
        if seen.insert(pid.to_ascii_uppercase()) {
            out.push(pid.to_owned());
        }
    }
    Ok(out)
}

pub fn fetch_gamepass_pc_product_ids(market: &str, language: &str) -> Result<Vec<String>, String> {
    let mkt = percent_encode_segment(if market.trim().is_empty() {
        "US"
    } else {
        market.trim()
    });
    let lang = percent_encode_segment(if language.trim().is_empty() {
        "en-us"
    } else {
        language.trim()
    });
    let url = format!(
        "https://catalog.gamepass.com/sigls/v2?id={GAMEPASS_PC_SIGL_ID}&language={lang}&market={mkt}"
    );
    let req = HttpRequest::new("GET", url).header("Accept", "application/json");
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("Game Pass catalog returned HTTP {}", resp.status));
    }
    let body = String::from_utf8_lossy(&resp.body);
    parse_gamepass_sigl_json(&body)
}

pub fn download_cover_art(url: &str, covers_dir: &Path, key: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(covers_dir)
        .map_err(|e| format!("failed to create cover cache {}: {e}", covers_dir.display()))?;
    let clean_key: String = key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let safe_key = if clean_key.is_empty() || clean_key.len() != key.len() {
        let hash = &krait_cloud::sha256_hex(key.as_bytes())[..8];
        if clean_key.is_empty() {
            format!("cover_{hash}")
        } else {
            format!("{clean_key}_{hash}")
        }
    } else {
        clean_key
    };
    for ext in ["png", "jpg", "webp"] {
        let cached = covers_dir.join(format!("{safe_key}.{ext}"));
        if cached.is_file() {
            return Ok(cached);
        }
    }
    let thumb_url = build_xbox_thumbnail_url(url, 480, 270);
    let fallback_url = normalize_xbox_image_url(url);
    if !thumb_url.starts_with("https://") {
        return Err("cover URL must use https://".to_owned());
    }
    let req = HttpRequest::new("GET", thumb_url.clone()).max_response_bytes(4 * 1024 * 1024);
    let resp = match send(&req) {
        Ok(r) if (200..300).contains(&r.status) && !r.body.is_empty() => r,
        Ok(r) if fallback_url != thumb_url && fallback_url.starts_with("https://") => {
            let fb_req = HttpRequest::new("GET", fallback_url).max_response_bytes(4 * 1024 * 1024);
            let fb_resp = send(&fb_req)?;
            if !(200..300).contains(&fb_resp.status) || fb_resp.body.is_empty() {
                return Err(format!(
                    "cover download failed (HTTP {}, fallback HTTP {})",
                    r.status, fb_resp.status
                ));
            }
            fb_resp
        }
        Ok(r) => return Err(format!("cover download failed (HTTP {})", r.status)),
        Err(e) => return Err(e),
    };
    let ext = if resp.body.starts_with(b"\x89PNG") {
        "png"
    } else if resp.body.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpg"
    } else if resp.body.len() >= 12 && &resp.body[0..4] == b"RIFF" && &resp.body[8..12] == b"WEBP" {
        "webp"
    } else {
        return Err("unsupported cover image format".to_owned());
    };
    let final_path = covers_dir.join(format!("{safe_key}.{ext}"));
    krait_cloud::atomic_write(&final_path, &resp.body)
        .map_err(|e| format!("failed to write cover {}: {e}", final_path.display()))?;
    Ok(final_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_titlehub_inventory_and_display_catalog_json() {
        let th_json = r#"{
            "titles": [{
                "titleId": "12345678",
                "name": "SampleTitle",
                "type": "Game",
                "mediaItemType": "Application",
                "displayImage": "//example.org/tile.png",
                "devices": ["PC", "XboxSeries"],
                "detail": {
                    "publisherName": "SamplePub",
                    "shortDescription": "Sample description",
                    "capabilities": ["OnlineMultiplayer"],
                    "availabilities": [
                        { "ProductId": "9SAMPLE00009", "Platforms": ["Xbox"] },
                        { "ProductId": "9SAMPLE00001", "Platforms": ["PC", "Xbox"] }
                    ]
                },
                "achievement": {
                    "currentAchievements": 4,
                    "totalAchievements": 20,
                    "currentGamerscore": 120
                }
            }]
        }"#;
        let parsed = parse_titlehub_json(th_json).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].title, "SampleTitle");
        assert_eq!(parsed[0].product_id.as_deref(), Some("9SAMPLE00001"));
        assert_eq!(parsed[0].item_kind, ItemKind::Game);
        assert!(parsed[0].multiplayer_capable);
        assert_eq!(parsed[0].support_status, SupportStatus::Supported);
        assert_eq!(
            parsed[0].cover_url.as_deref(),
            Some("https://example.org/tile.png")
        );
        assert_eq!(parsed[0].achievements_unlocked, 4);
        assert_eq!(parsed[0].gamerscore, 120);

        let inv_json = r#"{
            "items": [
                { "productId": "9SAMPLE00001" },
                { "productId": "9SAMPLE00002" },
                { "productId": "9SAMPLE00001" }
            ],
            "pagingInfo": { "continuationToken": "next-page-1" }
        }"#;
        let (ids, cont) = parse_inventory_page(inv_json).unwrap();
        assert_eq!(ids, vec!["9SAMPLE00001", "9SAMPLE00002"]);
        assert_eq!(cont.as_deref(), Some("next-page-1"));
        assert_eq!(parse_inventory_product_ids(inv_json).unwrap(), ids);

        let col_json = r#"{
            "items": [{ "productId": "9SAMPLE00003" }],
            "continuationToken": ""
        }"#;
        let (cids, ccont) = parse_collections_page(col_json).unwrap();
        assert_eq!(cids, vec!["9SAMPLE00003"]);
        assert!(ccont.is_none());

        let dc_json = r#"{
            "Products": [
                {
                    "ProductId": "9SAMPLE00002",
                    "ProductKind": "Application",
                    "Properties": {
                        "XboxTitleId": "87654321",
                        "Attributes": [{ "Name": "OnlineMultiplayer" }]
                    },
                    "LocalizedProperties": [{
                        "ProductTitle": "SampleCatalogApp",
                        "PublisherName": "SamplePub",
                        "ShortDescription": "Catalog summary",
                        "Images": [{
                            "ImagePurpose": "Poster",
                            "Uri": "//example.org/poster.jpg"
                        }]
                    }],
                    "DisplaySkuAvailabilities": [{
                        "Sku": {
                            "Properties": {
                                "Packages": [{
                                    "PackageFormat": "MSIXVC",
                                    "PlatformDependencies": [{ "PlatformName": "Windows.Desktop" }]
                                }]
                            }
                        }
                    }]
                },
                {
                    "ProductId": "9CONSOLE0001",
                    "ProductKind": "Game",
                    "Properties": { "XboxTitleId": "11223344" },
                    "DisplaySkuAvailabilities": [{
                        "Sku": {
                            "Properties": {
                                "Packages": [{
                                    "PackageFormat": "XVC",
                                    "PlatformDependencies": [{ "PlatformName": "Windows.Xbox" }]
                                }]
                            }
                        }
                    }]
                },
                {
                    "ProductId": "9MOBILE00001",
                    "ProductKind": "Application",
                    "DisplaySkuAvailabilities": [{
                        "Sku": {
                            "Properties": {
                                "Packages": [{
                                    "PlatformDependencies": [{ "PlatformName": "Windows.Mobile" }]
                                }]
                            }
                        }
                    }]
                }
            ]
        }"#;
        let dc = parse_display_catalog_json(dc_json).unwrap();
        assert_eq!(dc.len(), 3);
        assert_eq!(dc[0].title, "SampleCatalogApp");
        assert_eq!(dc[0].item_kind, ItemKind::Application);
        assert_eq!(dc[0].package_kind, PackageKind::PcGdk);
        assert_eq!(dc[0].support_status, SupportStatus::Supported);
        assert!(dc[0].multiplayer_capable);
        assert_eq!(dc[0].devices, vec!["PC"]);

        assert_eq!(dc[1].item_kind, ItemKind::Game);
        assert_eq!(dc[1].package_kind, PackageKind::ConsoleXvc);
        assert_eq!(dc[1].support_status, SupportStatus::ConsoleNeedsKey);
        assert_eq!(dc[1].devices, vec!["XboxSeries"]);

        assert_eq!(dc[2].package_kind, PackageKind::Mobile);
        assert_eq!(dc[2].support_status, SupportStatus::NotSupported);
        assert_eq!(dc[2].devices, vec!["Mobile"]);
    }

    #[test]
    fn download_cover_art_reuses_cached_png_without_network() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("krait_gui_cover_cache_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let expected = dir.join("12345678.png");
        fs::write(&expected, b"\x89PNG").unwrap();
        let got = download_cover_art("http://127.0.0.1:1/unreachable.png", &dir, "12345678")
            .expect("cached cover must avoid network");
        assert_eq!(got, expected);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalizes_title_ids_disambiguates_and_rejects_http_covers() {
        assert_eq!(
            normalize_xbox_title_id(Some(&serde_json::json!("2030093255"))),
            "7900C3C7"
        );
        assert_eq!(
            normalize_xbox_title_id(Some(&serde_json::json!(2030093255u64))),
            "7900C3C7"
        );
        assert_eq!(
            normalize_xbox_title_id(Some(&serde_json::json!("0x00001234"))),
            "00001234"
        );
        assert_eq!(
            normalize_xbox_title_id(Some(&serde_json::json!("0"))),
            "00000000"
        );

        let th_json = r#"{
            "titles": [
                { "name": "Alpha" },
                { "name": "Beta" },
                { "titleId": 2030093255, "name": "Gamma" }
            ]
        }"#;
        let parsed = parse_titlehub_json(th_json).unwrap();
        assert_eq!(parsed.len(), 3);
        assert_ne!(parsed[0].id, "00000000");
        assert_ne!(parsed[0].id, parsed[1].id);
        assert_eq!(parsed[2].title_id, "7900C3C7");

        let dc_json = r#"{
            "Products": [
                { "ProductId": "9SAMPLE00001", "Properties": { "XboxTitleId": 2030093255 } },
                { "ProductId": "9SAMPLE00001", "Properties": { "XboxTitleId": 2030093255 } }
            ]
        }"#;
        let dc = parse_display_catalog_json(dc_json).unwrap();
        assert_eq!(dc.len(), 1);
        assert_eq!(dc[0].title_id, "7900C3C7");

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("krait_gui_cover_https_{nanos}"));
        assert!(download_cover_art("http://example.org/cover.png", &dir, "a/b").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn classifies_installed_and_console_support_states() {
        let mut pc = GameEntry {
            title: "LocalPc".to_owned(),
            install_dir: Some(PathBuf::from("/tmp/pc")),
            status: GameStatus::Installed,
            ..Default::default()
        };
        classify_entry_support(&mut pc, 0);
        assert_eq!(pc.support_status, SupportStatus::Supported);
        assert_eq!(pc.package_kind, PackageKind::PcGdk);

        let mut console_local = GameEntry {
            title: "LocalXvc".to_owned(),
            install_dir: Some(PathBuf::from("/tmp/xvc")),
            status: GameStatus::Installed,
            package_kind: PackageKind::ConsoleXvc,
            ..Default::default()
        };
        classify_entry_support(&mut console_local, 1);
        assert_eq!(console_local.support_status, SupportStatus::ConsoleReady);

        let mut console_remote = GameEntry {
            title: "RemoteXvc".to_owned(),
            devices: vec!["XboxSeries".to_owned()],
            ..Default::default()
        };
        classify_entry_support(&mut console_remote, 2);
        assert_eq!(
            console_remote.support_status,
            SupportStatus::ConsoleNeedsKey
        );
        assert!(console_remote
            .support_reason
            .as_deref()
            .unwrap_or("")
            .contains("CIK"));
    }

    #[test]
    fn display_catalog_prefers_package_deps_over_allowed_platforms() {
        let dc_json = r#"{
            "Products": [{
                "ProductId": "9CONSOLESTOR",
                "ProductKind": "Game",
                "DisplaySkuAvailabilities": [{
                    "Sku": {
                        "Properties": {
                            "Packages": [{
                                "PackageFormat": "XVC",
                                "PlatformDependencies": [{ "PlatformName": "Windows.Xbox" }]
                            }]
                        }
                    },
                    "Availabilities": [{
                        "Conditions": {
                            "ClientConditions": {
                                "AllowedPlatforms": [
                                    { "PlatformName": "Windows.Desktop" },
                                    { "PlatformName": "Windows.Xbox" }
                                ]
                            }
                        }
                    }]
                }]
            }]
        }"#;
        let dc = parse_display_catalog_json(dc_json).unwrap();
        assert_eq!(dc.len(), 1);
        assert_eq!(dc[0].devices, vec!["XboxSeries"]);
        assert_eq!(dc[0].package_kind, PackageKind::ConsoleXvc);
        assert_eq!(dc[0].support_status, SupportStatus::ConsoleNeedsKey);

        let mut th_entry = GameEntry {
            title: "ConsoleWithStorePc".to_owned(),
            devices: vec!["PC".to_owned(), "XboxSeries".to_owned()],
            ..Default::default()
        };
        apply_catalog_enrichment(&mut th_entry, &dc[0]);
        classify_entry_support(&mut th_entry, 0);
        assert_eq!(th_entry.devices, vec!["XboxSeries"]);
        assert_eq!(th_entry.package_kind, PackageKind::ConsoleXvc);
        assert_eq!(th_entry.support_status, SupportStatus::ConsoleNeedsKey);
    }

    #[test]
    fn upgrades_xbox_image_urls_and_appends_thumbnail_params() {
        assert_eq!(
            build_xbox_thumbnail_url(
                "http://store-images.s-microsoft.com/image/apps.123",
                480,
                270
            ),
            "https://store-images.s-microsoft.com/image/apps.123?w=480&h=270&q=85&format=jpg"
        );
        assert_eq!(
            build_xbox_thumbnail_url("http://images-eds.xboxlive.com/image?url=abc", 480, 270),
            "https://images-eds-ssl.xboxlive.com/image?url=abc&w=480&h=270&q=85&format=jpg"
        );
        assert_eq!(
            normalize_xbox_image_url("http://example.org/cover.png"),
            "http://example.org/cover.png"
        );
    }

    #[test]
    fn parses_gamepass_sigl_json_skipping_header_and_dups() {
        let raw = r#"[
            { "siglId": "fdd9e2a7-0fee-49f6-ad69-4354098401ff", "title": "PC Game Pass" },
            { "id": "9SAMPLEGP001" },
            { "id": "9samplegp001" },
            { "id": "9SAMPLEGP002" },
            { "id": "short" }
        ]"#;
        let ids = parse_gamepass_sigl_json(raw).unwrap();
        assert_eq!(ids, vec!["9SAMPLEGP001", "9SAMPLEGP002"]);
    }

    #[test]
    fn display_catalog_picks_cover_url_by_deterministic_purpose_priority() {
        let dc_json = r#"{
            "Products": [
                {
                    "ProductId": "9IMGPRIO0001",
                    "ProductKind": "Game",
                    "LocalizedProperties": [{
                        "ProductTitle": "PriorityBoxArt",
                        "Images": [
                            { "ImagePurpose": "Tile", "Uri": "//example.org/tile.png" },
                            { "ImagePurpose": "SuperHeroArt", "Uri": "//example.org/super.png" },
                            { "ImagePurpose": "Poster", "Uri": "//example.org/poster.png" },
                            { "ImagePurpose": "TitledHeroArt", "Uri": "//example.org/hero.png" },
                            { "ImagePurpose": "BoxArt", "Uri": "//example.org/boxart.png" }
                        ]
                    }]
                },
                {
                    "ProductId": "9IMGPRIO0002",
                    "ProductKind": "Game",
                    "LocalizedProperties": [{
                        "ProductTitle": "PriorityHero",
                        "Images": [
                            { "ImagePurpose": "Tile", "Uri": "//example.org/tile.png" },
                            { "ImagePurpose": "Poster", "Uri": "//example.org/poster.png" },
                            { "ImagePurpose": "TitledHeroArt", "Uri": "//example.org/hero.png" }
                        ]
                    }]
                },
                {
                    "ProductId": "9IMGPRIO0003",
                    "ProductKind": "Game",
                    "LocalizedProperties": [{
                        "ProductTitle": "PriorityFallback",
                        "Images": [
                            { "ImagePurpose": "Screenshot", "Uri": "//example.org/shot.png" }
                        ]
                    }]
                }
            ]
        }"#;
        let dc = parse_display_catalog_json(dc_json).unwrap();
        assert_eq!(dc.len(), 3);
        assert_eq!(
            dc[0].cover_url.as_deref(),
            Some("https://example.org/boxart.png")
        );
        assert_eq!(
            dc[1].cover_url.as_deref(),
            Some("https://example.org/hero.png")
        );
        assert_eq!(
            dc[2].cover_url.as_deref(),
            Some("https://example.org/shot.png")
        );
    }
}
