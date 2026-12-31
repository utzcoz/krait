// SPDX-License-Identifier: GPL-3.0-only

use serde::{Deserialize, Serialize};
use std::env;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

pub const THUMB_W: usize = 32;
pub const THUMB_H: usize = 18;
pub const THUMB_LEN: usize = THUMB_W * THUMB_H * 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CaptureMode {
    #[default]
    Active,
    Fullscreen,
}

impl CaptureMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "active" | "window" => Ok(Self::Active),
            "fullscreen" | "full" => Ok(Self::Fullscreen),
            _ => Err(format!(
                "invalid capture mode '{s}' (expected active or fullscreen)"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CaptureFormat {
    #[default]
    Png,
    Ppm,
}

impl CaptureFormat {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "png" => Ok(Self::Png),
            "ppm" | "p6" => Ok(Self::Ppm),
            _ => Err(format!(
                "invalid capture format '{s}' (expected png or ppm)"
            )),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Ppm => "ppm",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameStats {
    pub path: String,
    pub grid_path: Option<String>,
    pub width: u32,
    pub height: u32,
    pub mean_luma: f32,
    pub color_variance: f32,
    pub is_near_black: bool,
    pub motion_delta: Option<f32>,
    pub thumb_hash: String,
}

fn find_in_path(name: &str) -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|d| d.join(name).is_file())
}

pub fn capture_screen(out_path: &Path, mode: CaptureMode) -> Result<(), String> {
    capture_screen_with_format(out_path, mode, CaptureFormat::Png).map(|_| ())
}

fn run_capture_cmd(
    cmd: &mut Command,
    timeout: Duration,
    label: &str,
) -> Result<std::process::ExitStatus, String> {
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to invoke {label}: {e}"))?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Ok(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{label} timed out"));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(format!("failed to wait for {label}: {e}")),
        }
    }
}

pub fn capture_screen_with_format(
    out_path: &Path,
    mode: CaptureMode,
    format: CaptureFormat,
) -> Result<CaptureFormat, String> {
    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create capture dir {}: {e}", parent.display()))?;
    }
    let _ = fs::remove_file(out_path);
    let timeout = Duration::from_secs(15);

    let display = env::var("DISPLAY").unwrap_or_else(|_| ":0".to_owned());
    let wayland = env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".to_owned());

    if find_in_path("spectacle") {
        let mut cmd = Command::new("spectacle");
        cmd.arg("-b").arg("-n");
        match mode {
            CaptureMode::Active => {
                cmd.arg("-a").arg("-e").arg("-S");
            }
            CaptureMode::Fullscreen => {
                cmd.arg("-f");
            }
        }
        cmd.arg("-o")
            .arg(out_path)
            .env("DISPLAY", &display)
            .env("WAYLAND_DISPLAY", &wayland);
        let status = run_capture_cmd(&mut cmd, timeout, "spectacle")?;
        if status.success() && out_path.is_file() {
            return Ok(format);
        }
        if mode == CaptureMode::Active {
            let mut fb = Command::new("spectacle");
            fb.args(["-b", "-n", "-f", "-o"])
                .arg(out_path)
                .env("DISPLAY", &display)
                .env("WAYLAND_DISPLAY", &wayland);
            let status_fb = run_capture_cmd(&mut fb, timeout, "spectacle fallback")?;
            if status_fb.success() && out_path.is_file() {
                return Ok(format);
            }
        }
    }

    let png_fallback = if format == CaptureFormat::Ppm {
        out_path.with_extension("png")
    } else {
        out_path.to_path_buf()
    };
    let _ = fs::remove_file(&png_fallback);

    if find_in_path("import") {
        let mut cmd = Command::new("import");
        cmd.args(["-window", "root"])
            .arg(&png_fallback)
            .env("DISPLAY", &display);
        let status = run_capture_cmd(&mut cmd, timeout, "import")?;
        if status.success() && png_fallback.is_file() {
            return Ok(CaptureFormat::Png);
        }
    }

    if find_in_path("scrot") {
        let mut cmd = Command::new("scrot");
        if mode == CaptureMode::Active {
            cmd.arg("-u");
        }
        cmd.arg("-o").arg(&png_fallback).env("DISPLAY", &display);
        let status = run_capture_cmd(&mut cmd, timeout, "scrot")?;
        if status.success() && png_fallback.is_file() {
            return Ok(CaptureFormat::Png);
        }
    }

    Err("no working screenshot capture tool found (spectacle, import, or scrot)".to_owned())
}

const MAX_PPM_FILE_BYTES: u64 = 256 * 1024 * 1024;

pub fn decode_ppm_rgb(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let meta =
        fs::metadata(path).map_err(|e| format!("failed to stat PPM {}: {e}", path.display()))?;
    if meta.len() > MAX_PPM_FILE_BYTES {
        return Err(format!(
            "PPM file {} exceeds maximum allowed size ({MAX_PPM_FILE_BYTES} bytes)",
            path.display()
        ));
    }
    let bytes =
        fs::read(path).map_err(|e| format!("failed to read PPM {}: {e}", path.display()))?;
    let mut pos = 0usize;
    let mut next_token = || -> Result<String, String> {
        loop {
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos < bytes.len() && bytes[pos] == b'#' {
                while pos < bytes.len() && bytes[pos] != b'\n' {
                    pos += 1;
                }
                continue;
            }
            break;
        }
        let start = pos;
        while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() && bytes[pos] != b'#' {
            pos += 1;
        }
        if pos == start {
            return Err("unexpected EOF in PPM header".to_owned());
        }
        std::str::from_utf8(&bytes[start..pos])
            .map(str::to_owned)
            .map_err(|_| "invalid UTF-8 in PPM header".to_owned())
    };

    let magic = next_token()?;
    if magic != "P6" {
        return Err(format!("unsupported PPM magic '{magic}' (expected P6)"));
    }
    let w: u32 = next_token()?
        .parse()
        .map_err(|_| "invalid PPM width".to_owned())?;
    let h: u32 = next_token()?
        .parse()
        .map_err(|_| "invalid PPM height".to_owned())?;
    let maxval: u32 = next_token()?
        .parse()
        .map_err(|_| "invalid PPM maxval".to_owned())?;
    if w == 0 || h == 0 || maxval != 255 {
        return Err(format!(
            "unsupported PPM dimensions/maxval: {w}x{h} maxval={maxval}"
        ));
    }
    if pos >= bytes.len() || !bytes[pos].is_ascii_whitespace() {
        return Err("missing whitespace after PPM maxval".to_owned());
    }
    pos += 1;
    let expected = (w as usize)
        .checked_mul(h as usize)
        .and_then(|p| p.checked_mul(3))
        .ok_or("PPM dimensions overflow")?;
    let end = pos
        .checked_add(expected)
        .ok_or("PPM payload offset overflow")?;
    let payload = bytes.get(pos..end).ok_or("truncated PPM pixel payload")?;
    Ok((w, h, payload.to_vec()))
}

pub fn encode_ppm_rgb(path: &Path, w: u32, h: u32, rgb: &[u8]) -> Result<(), String> {
    let expected = (w as usize)
        .checked_mul(h as usize)
        .and_then(|p| p.checked_mul(3))
        .ok_or("PPM dimensions overflow")?;
    if rgb.len() != expected {
        return Err("PPM pixel buffer length mismatch".to_owned());
    }
    let header = format!("P6\n{w} {h}\n255\n");
    let mut out = Vec::with_capacity(header.len() + expected);
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(rgb);
    fs::write(path, out).map_err(|e| format!("failed to write PPM {}: {e}", path.display()))
}

pub fn downscale_rgb_nearest(w: u32, h: u32, rgb: &[u8], max_width: u32) -> (u32, u32, Vec<u8>) {
    let src_expected = (w as usize)
        .checked_mul(h as usize)
        .and_then(|p| p.checked_mul(3));
    if max_width == 0
        || w <= max_width
        || w == 0
        || h == 0
        || src_expected.is_none_or(|len| rgb.len() < len)
    {
        return (w, h, rgb.to_vec());
    }
    let dst_w = max_width;
    let dst_h = ((u64::from(h) * u64::from(dst_w) + u64::from(w) / 2) / u64::from(w)).max(1) as u32;
    let Some(dst_len) = (dst_w as usize)
        .checked_mul(dst_h as usize)
        .and_then(|p| p.checked_mul(3))
        .filter(|&n| n <= MAX_PNG_RGBA_BYTES)
    else {
        return (w, h, rgb.to_vec());
    };
    let mut out = vec![0u8; dst_len];
    for dy in 0..dst_h {
        let sy = ((u64::from(dy) * u64::from(h)) / u64::from(dst_h)).min(u64::from(h - 1)) as usize;
        for dx in 0..dst_w {
            let sx =
                ((u64::from(dx) * u64::from(w)) / u64::from(dst_w)).min(u64::from(w - 1)) as usize;
            let s_idx = (sy * w as usize + sx) * 3;
            let d_idx = (dy as usize * dst_w as usize + dx as usize) * 3;
            out[d_idx..d_idx + 3].copy_from_slice(&rgb[s_idx..s_idx + 3]);
        }
    }
    (dst_w, dst_h, out)
}

fn downscale_rgba_nearest(w: u32, h: u32, rgba: &[u8], max_width: u32) -> (u32, u32, Vec<u8>) {
    let src_expected = (w as usize)
        .checked_mul(h as usize)
        .and_then(|p| p.checked_mul(4));
    if max_width == 0
        || w <= max_width
        || w == 0
        || h == 0
        || src_expected.is_none_or(|len| rgba.len() < len)
    {
        return (w, h, rgba.to_vec());
    }
    let dst_w = max_width;
    let dst_h = ((u64::from(h) * u64::from(dst_w) + u64::from(w) / 2) / u64::from(w)).max(1) as u32;
    let Some(dst_len) = (dst_w as usize)
        .checked_mul(dst_h as usize)
        .and_then(|p| p.checked_mul(4))
        .filter(|&n| n <= MAX_PNG_RGBA_BYTES)
    else {
        return (w, h, rgba.to_vec());
    };
    let mut out = vec![0u8; dst_len];
    for dy in 0..dst_h {
        let sy = ((u64::from(dy) * u64::from(h)) / u64::from(dst_h)).min(u64::from(h - 1)) as usize;
        for dx in 0..dst_w {
            let sx =
                ((u64::from(dx) * u64::from(w)) / u64::from(dst_w)).min(u64::from(w - 1)) as usize;
            let s_idx = (sy * w as usize + sx) * 4;
            let d_idx = (dy as usize * dst_w as usize + dx as usize) * 4;
            out[d_idx..d_idx + 4].copy_from_slice(&rgba[s_idx..s_idx + 4]);
        }
    }
    (dst_w, dst_h, out)
}

fn analyze_pixels(
    path: &Path,
    w: u32,
    h: u32,
    pixels: &[u8],
    stride: usize,
    prev_thumb: Option<&[u8]>,
) -> Result<(FrameStats, Vec<u8>), String> {
    if w == 0 || h == 0 {
        return Err("decoded image has zero dimension".to_owned());
    }
    if stride < 3 {
        return Err("unsupported pixel stride".to_owned());
    }
    let required = (w as usize)
        .checked_mul(h as usize)
        .and_then(|p| p.checked_mul(stride))
        .ok_or("image dimensions overflow")?;
    if pixels.len() < required {
        return Err("image pixel buffer shorter than dimensions".to_owned());
    }

    let mut thumb = vec![0u8; THUMB_LEN];
    let mut luma_sum = 0.0f64;
    let mut luma_sq_sum = 0.0f64;
    let mut samples = 0.0f64;

    for ty in 0..THUMB_H {
        let sy = ((ty as u64 * u64::from(h)) / THUMB_H as u64).min(u64::from(h - 1)) as usize;
        for tx in 0..THUMB_W {
            let sx = ((tx as u64 * u64::from(w)) / THUMB_W as u64).min(u64::from(w - 1)) as usize;
            let src_idx = (sy * w as usize + sx) * stride;
            let r = pixels[src_idx];
            let g = pixels[src_idx + 1];
            let b = pixels[src_idx + 2];
            let dst_idx = (ty * THUMB_W + tx) * 3;
            thumb[dst_idx] = r;
            thumb[dst_idx + 1] = g;
            thumb[dst_idx + 2] = b;
            let luma = 0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b);
            luma_sum += luma;
            luma_sq_sum += luma * luma;
            samples += 1.0;
        }
    }

    let mean_luma = (luma_sum / samples) as f32;
    let variance = ((luma_sq_sum / samples) - f64::from(mean_luma) * f64::from(mean_luma)).max(0.0);
    let color_variance = variance.sqrt() as f32;
    let is_near_black = mean_luma < 4.0 && color_variance < 4.0;

    let motion_delta = prev_thumb.and_then(|prev| {
        if prev.len() != thumb.len() {
            return None;
        }
        let sum_abs: u64 = prev
            .iter()
            .zip(thumb.iter())
            .map(|(&a, &b)| u64::from(a.abs_diff(b)))
            .sum();
        Some((sum_abs as f64 / (thumb.len() as f64 * 255.0)) as f32)
    });

    let hash = fnv1a_hex(&thumb);
    let stats = FrameStats {
        path: path.to_string_lossy().into_owned(),
        grid_path: None,
        width: w,
        height: h,
        mean_luma,
        color_variance,
        is_near_black,
        motion_delta,
        thumb_hash: hash,
    };
    Ok((stats, thumb))
}

pub fn analyze_ppm(
    path: &Path,
    prev_thumb: Option<&[u8]>,
    max_width: Option<u32>,
) -> Result<(FrameStats, Vec<u8>), String> {
    let (w, h, rgb) = decode_ppm_rgb(path)?;
    if let Some(mw) = max_width {
        if mw > 0 && w > mw {
            let (dw, dh, small) = downscale_rgb_nearest(w, h, &rgb, mw);
            encode_ppm_rgb(path, dw, dh, &small)?;
            return analyze_pixels(path, dw, dh, &small, 3, prev_thumb);
        }
    }
    analyze_pixels(path, w, h, &rgb, 3, prev_thumb)
}

pub fn analyze_png_with_resize(
    path: &Path,
    prev_thumb: Option<&[u8]>,
    max_width: Option<u32>,
) -> Result<(FrameStats, Vec<u8>), String> {
    let (w, h, rgba) = decode_png_rgba(path)?;
    if let Some(mw) = max_width {
        if mw > 0 && w > mw {
            let (dw, dh, small) = downscale_rgba_nearest(w, h, &rgba, mw);
            encode_png_rgba(path, dw, dh, &small)?;
            return analyze_pixels(path, dw, dh, &small, 4, prev_thumb);
        }
    }
    analyze_pixels(path, w, h, &rgba, 4, prev_thumb)
}

const MAX_PNG_RGBA_BYTES: usize = 256 * 1024 * 1024;

pub fn decode_png_rgba(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let file = File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("failed to read PNG header {}: {e}", path.display()))?;
    let (hdr_w, hdr_h) = reader.info().size();
    let rgba_len = (hdr_w as usize)
        .checked_mul(hdr_h as usize)
        .and_then(|p| p.checked_mul(4))
        .ok_or("PNG dimensions overflow")?;
    if rgba_len > MAX_PNG_RGBA_BYTES {
        return Err(format!(
            "PNG dimensions {hdr_w}x{hdr_h} exceed maximum decoded size ({MAX_PNG_RGBA_BYTES} bytes)"
        ));
    }
    let out_size = reader.output_buffer_size();
    if out_size > MAX_PNG_RGBA_BYTES {
        return Err(format!(
            "PNG output buffer ({out_size} bytes) exceeds maximum decoded size ({MAX_PNG_RGBA_BYTES} bytes)"
        ));
    }
    let mut buf = vec![0u8; out_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("failed to decode PNG frame {}: {e}", path.display()))?;
    let buf_size = info.buffer_size();
    if buf_size > buf.len() {
        return Err(format!(
            "PNG frame buffer size ({buf_size}) exceeds output buffer ({})",
            buf.len()
        ));
    }
    let data = &buf[..buf_size];
    let w = info.width;
    let h = info.height;
    let pixels = (w as usize)
        .checked_mul(h as usize)
        .ok_or("PNG dimensions overflow")?;
    let expected_bytes = match info.color_type {
        png::ColorType::Rgba => pixels.checked_mul(4),
        png::ColorType::Rgb => pixels.checked_mul(3),
        png::ColorType::GrayscaleAlpha => pixels.checked_mul(2),
        png::ColorType::Grayscale => Some(pixels),
        png::ColorType::Indexed => {
            return Err("unexpected indexed PNG after EXPAND transformation".to_owned());
        }
    }
    .ok_or("PNG buffer size overflow")?;
    if data.len() < expected_bytes {
        return Err(format!(
            "truncated PNG pixel buffer: got {} bytes, expected {expected_bytes}",
            data.len()
        ));
    }
    let mut rgba = vec![0u8; pixels.checked_mul(4).ok_or("PNG buffer size overflow")?];
    match info.color_type {
        png::ColorType::Rgba => {
            rgba.copy_from_slice(&data[..expected_bytes]);
        }
        png::ColorType::Rgb => {
            for i in 0..pixels {
                rgba[i * 4] = data[i * 3];
                rgba[i * 4 + 1] = data[i * 3 + 1];
                rgba[i * 4 + 2] = data[i * 3 + 2];
                rgba[i * 4 + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for i in 0..pixels {
                let g = data[i * 2];
                rgba[i * 4] = g;
                rgba[i * 4 + 1] = g;
                rgba[i * 4 + 2] = g;
                rgba[i * 4 + 3] = data[i * 2 + 1];
            }
        }
        png::ColorType::Grayscale => {
            for i in 0..pixels {
                let g = data[i];
                rgba[i * 4] = g;
                rgba[i * 4 + 1] = g;
                rgba[i * 4 + 2] = g;
                rgba[i * 4 + 3] = 255;
            }
        }
        png::ColorType::Indexed => {
            return Err("unexpected indexed PNG after EXPAND transformation".to_owned());
        }
    }
    Ok((w, h, rgba))
}

pub fn encode_png_rgba(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    let file =
        File::create(path).map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let bw = BufWriter::new(file);
    let mut encoder = png::Encoder::new(bw, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("failed to write PNG header: {e}"))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| format!("failed to write PNG data: {e}"))
}

fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

pub fn analyze_png(
    path: &Path,
    prev_thumb: Option<&[u8]>,
) -> Result<(FrameStats, Vec<u8>), String> {
    analyze_png_with_resize(path, prev_thumb, None)
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        _ => [0; 7],
    }
}

fn draw_blend_px(
    rgba: &mut [u8],
    w: usize,
    h: usize,
    x: usize,
    y: usize,
    rgb: [u8; 3],
    alpha: f32,
) {
    if x >= w || y >= h {
        return;
    }
    let idx = (y * w + x) * 4;
    for c in 0..3 {
        let base = f32::from(rgba[idx + c]);
        let over = f32::from(rgb[c]);
        rgba[idx + c] = (base * (1.0 - alpha) + over * alpha).round() as u8;
    }
    rgba[idx + 3] = 255;
}

fn draw_label(rgba: &mut [u8], w: usize, h: usize, x0: usize, y0: usize, text: &str, scale: usize) {
    let label_w = text.len() * 6 * scale + 4;
    let label_h = 7 * scale + 4;
    for dy in 0..label_h {
        for dx in 0..label_w {
            draw_blend_px(rgba, w, h, x0 + dx, y0 + dy, [0, 0, 0], 0.65);
        }
    }
    for (ci, ch) in text.chars().enumerate() {
        let rows = glyph_5x7(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            draw_blend_px(
                                rgba,
                                w,
                                h,
                                x0 + 2 + ci * 6 * scale + rx * scale + sx,
                                y0 + 2 + ry * scale + sy,
                                [0, 255, 220],
                                0.95,
                            );
                        }
                    }
                }
            }
        }
    }
}

pub fn render_grid_overlay(src_png: &Path, dst_png: &Path) -> Result<(), String> {
    let (w_u32, h_u32, mut rgba) = decode_png_rgba(src_png)?;
    let w = w_u32 as usize;
    let h = h_u32 as usize;
    let scale = if w >= 1600 { 2 } else { 1 };

    for step in 1..10 {
        let x = (w * step) / 10;
        let y = (h * step) / 10;
        let color = if step == 5 {
            [255, 220, 0]
        } else {
            [0, 255, 220]
        };
        let alpha = if step == 5 { 0.65 } else { 0.42 };
        for py in 0..h {
            draw_blend_px(&mut rgba, w, h, x, py, color, alpha);
        }
        for px in 0..w {
            draw_blend_px(&mut rgba, w, h, px, y, color, alpha);
        }
        let label = format!("0.{step}");
        draw_label(&mut rgba, w, h, x + 2, 4, &label, scale);
        draw_label(&mut rgba, w, h, 4, y + 2, &label, scale);
    }

    encode_png_rgba(dst_png, w_u32, h_u32, &rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn analyzes_luma_motion_and_renders_grid_overlay() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("krait_cap_test_{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let black = dir.join("black.png");
        let color = dir.join("color.png");
        let grid = dir.join("color_grid.png");

        let w = 160u32;
        let h = 90u32;
        let black_rgba = vec![0u8; (w * h * 4) as usize];
        encode_png_rgba(&black, w, h, &black_rgba).unwrap();
        let (st_black, th_black) = analyze_png(&black, None).unwrap();
        assert!(st_black.is_near_black);
        assert!(st_black.motion_delta.is_none());

        let mut color_rgba = vec![255u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = (y * w as usize + x) * 4;
                color_rgba[i] = (x * 255 / w as usize) as u8;
                color_rgba[i + 1] = (y * 255 / h as usize) as u8;
                color_rgba[i + 2] = 128;
                color_rgba[i + 3] = 255;
            }
        }
        encode_png_rgba(&color, w, h, &color_rgba).unwrap();
        let (st_color, _) = analyze_png(&color, Some(&th_black)).unwrap();
        assert!(!st_color.is_near_black);
        assert!(st_color.motion_delta.unwrap() > 0.2);

        render_grid_overlay(&color, &grid).unwrap();
        let (gw, gh, g_rgba) = decode_png_rgba(&grid).unwrap();
        assert_eq!((gw, gh), (w, h));
        assert_ne!(g_rgba, color_rgba);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ppm_roundtrip_downscale_and_error_handling() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("krait_ppm_test_{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let ppm_path = dir.join("frame.ppm");

        let w = 640u32;
        let h = 360u32;
        let mut rgb = vec![0u8; (w * h * 3) as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = (y * w as usize + x) * 3;
                rgb[i] = (x * 255 / w as usize) as u8;
                rgb[i + 1] = (y * 255 / h as usize) as u8;
                rgb[i + 2] = 64;
            }
        }
        encode_ppm_rgb(&ppm_path, w, h, &rgb).unwrap();
        let (rw, rh, decoded) = decode_ppm_rgb(&ppm_path).unwrap();
        assert_eq!((rw, rh), (w, h));
        assert_eq!(decoded, rgb);

        let (st_full, th_full) = analyze_ppm(&ppm_path, None, None).unwrap();
        assert_eq!((st_full.width, st_full.height), (w, h));
        assert!(!st_full.is_near_black);

        let (st_small, _) = analyze_ppm(&ppm_path, Some(&th_full), Some(320)).unwrap();
        assert_eq!((st_small.width, st_small.height), (320, 180));
        assert!(st_small.motion_delta.unwrap() < 0.02);

        let bad_path = dir.join("bad.ppm");
        fs::write(&bad_path, b"P3\n2 2\n255\n").unwrap();
        assert!(decode_ppm_rgb(&bad_path).is_err());

        fs::write(&bad_path, b"P6\n2 2\n255\n123").unwrap();
        assert!(decode_ppm_rgb(&bad_path).is_err());

        fs::write(&bad_path, b"P6\n4294967295 1\n255\n123").unwrap();
        assert!(decode_ppm_rgb(&bad_path).is_err());

        let (sw, sh, small_rgb) = downscale_rgb_nearest(100, 50, &vec![7u8; 100 * 50 * 3], 250);
        assert_eq!((sw, sh), (100, 50));
        assert_eq!(small_rgb.len(), 100 * 50 * 3);

        // Short pixel buffers must not panic in downscale or analyze.
        let (dw, dh, unchanged) = downscale_rgb_nearest(100, 50, &[1, 2, 3], 10);
        assert_eq!((dw, dh, unchanged.len()), (100, 50, 3));
        assert!(analyze_pixels(Path::new("x.ppm"), 10, 10, &[1, 2, 3], 3, None).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_oversized_png_dimensions_before_allocating() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("krait_huge_png_{stamp}.png"));
        // Minimal PNG signature + IHDR claiming 16384x16384 RGBA (1 GiB decoded).
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(b"IHDR");
        ihdr.extend_from_slice(&16384u32.to_be_bytes());
        ihdr.extend_from_slice(&16384u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(&ihdr);
        bytes.extend_from_slice(&0u32.to_be_bytes()); // CRC ignored when header rejected early
        fs::write(&path, &bytes).unwrap();
        let res = decode_png_rgba(&path);
        let _ = fs::remove_file(&path);
        assert!(res.is_err());
    }

    #[test]
    fn rejects_truncated_malformed_png_safely() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("krait_trunc_png_{stamp}.png"));
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(b"IHDR");
        ihdr.extend_from_slice(&4u32.to_be_bytes());
        ihdr.extend_from_slice(&4u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(&ihdr);
        bytes.extend_from_slice(&0u32.to_be_bytes());
        fs::write(&path, &bytes).unwrap();
        let res = decode_png_rgba(&path);
        let _ = fs::remove_file(&path);
        assert!(res.is_err());
    }
}
