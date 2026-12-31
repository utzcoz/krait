// SPDX-License-Identifier: GPL-3.0-only

use crate::models::{GameEntry, GameSource, GameStatus};
use krait_cloud::http::{percent_encode_segment, send, HttpRequest};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

fn normalize_image_url(raw: &str) -> String {
    if raw.starts_with("//") {
        format!("https:{raw}")
    } else {
        raw.to_owned()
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
        let product_id = item
            .get("modernTitleId")
            .and_then(Value::as_str)
            .filter(|s| s.len() == 12 && s.starts_with('9'))
            .map(str::to_owned)
            .or_else(|| {
                item.get("detail")
                    .and_then(|d| d.get("productId"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            });
        let publisher = item
            .get("detail")
            .and_then(|d| d.get("publisherName"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let description = item
            .get("detail")
            .and_then(|d| d.get("shortDescription").or_else(|| d.get("description")))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let cover_url = item
            .get("displayImage")
            .and_then(Value::as_str)
            .map(normalize_image_url)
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
                            .map(normalize_image_url)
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
        let devices = item
            .get("devices")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();

        let base_id = product_id.clone().unwrap_or_else(|| {
            if title_id != "00000000" {
                title_id.clone()
            } else {
                format!("title-{}", &krait_cloud::sha256_hex(name.as_bytes())[..12])
            }
        });
        let id = ensure_unique_id(base_id, &mut used_ids);
        out.push(GameEntry {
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
            ..Default::default()
        });
    }
    Ok(out)
}

pub fn parse_inventory_product_ids(raw: &str) -> Result<Vec<String>, String> {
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
    Ok(ids)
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
                imgs.iter()
                    .find(|i| {
                        matches!(
                            i.get("ImagePurpose").and_then(Value::as_str),
                            Some("Poster" | "BoxArt" | "TitledHeroArt" | "SuperHeroArt")
                        )
                    })
                    .or_else(|| imgs.first())
                    .and_then(|i| i.get("Uri").and_then(Value::as_str))
                    .map(normalize_image_url)
            });
        let tid_val = prod
            .get("Properties")
            .and_then(|p| p.get("XboxTitleId"))
            .or_else(|| {
                prod.get("AlternateIds")
                    .and_then(Value::as_array)
                    .and_then(|arr| {
                        arr.iter()
                            .find(|a| {
                                a.get("IdType").and_then(Value::as_str) == Some("XboxTitleId")
                            })
                            .and_then(|a| a.get("Value"))
                    })
            });
        let title_id = normalize_xbox_title_id(tid_val);

        out.push(GameEntry {
            id: pid.to_owned(),
            title,
            title_id,
            product_id: Some(pid.to_owned()),
            publisher,
            description,
            cover_url,
            source: GameSource::StoreCatalog,
            status: GameStatus::NotInstalled,
            devices: vec!["PC".to_owned()],
            ..Default::default()
        });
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
        "https://titlehub.xboxlive.com/users/xuid({xuid})/titles/titlehistory/decoration/achievement,image,scid,detail"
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
    let url = "https://inventory.xboxlive.com/users/me/inventory?itemTypes=Game&availability=All";
    let req = HttpRequest::new("GET", url)
        .header("Authorization", licensing_auth_header)
        .header("x-xbl-contract-version", "4")
        .header("Accept", "application/json");
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("Inventory API returned HTTP {}", resp.status));
    }
    let body = String::from_utf8_lossy(&resp.body);
    parse_inventory_product_ids(&body)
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
    if !url.starts_with("https://") {
        return Err("cover URL must use https://".to_owned());
    }
    let req = HttpRequest::new("GET", url).max_response_bytes(4 * 1024 * 1024);
    let resp = send(&req)?;
    if !(200..300).contains(&resp.status) || resp.body.is_empty() {
        return Err(format!("cover download failed (HTTP {})", resp.status));
    }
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
                "displayImage": "//example.org/tile.png",
                "devices": ["PC", "XboxSeries"],
                "detail": {
                    "productId": "9SAMPLE00001",
                    "publisherName": "SamplePub",
                    "shortDescription": "Sample description"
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
            ]
        }"#;
        let ids = parse_inventory_product_ids(inv_json).unwrap();
        assert_eq!(ids, vec!["9SAMPLE00001", "9SAMPLE00002"]);

        let dc_json = r#"{
            "Products": [{
                "ProductId": "9SAMPLE00002",
                "Properties": { "XboxTitleId": "87654321" },
                "LocalizedProperties": [{
                    "ProductTitle": "SampleCatalogTitle",
                    "PublisherName": "SamplePub",
                    "ShortDescription": "Catalog summary",
                    "Images": [{
                        "ImagePurpose": "Poster",
                        "Uri": "//example.org/poster.jpg"
                    }]
                }]
            }]
        }"#;
        let dc = parse_display_catalog_json(dc_json).unwrap();
        assert_eq!(dc.len(), 1);
        assert_eq!(dc[0].title, "SampleCatalogTitle");
        assert_eq!(dc[0].title_id, "87654321");
        assert_eq!(
            dc[0].cover_url.as_deref(),
            Some("https://example.org/poster.jpg")
        );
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
}
