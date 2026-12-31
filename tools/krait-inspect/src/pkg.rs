// SPDX-License-Identifier: GPL-3.0-only

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const XVD_MAGIC: &[u8; 8] = b"msft-xvd";
const XVD_FLAG_ENCRYPTION_DISABLED: u32 = 1 << 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PkgFormat {
    XvdV1,
    Msixvc2,
}

impl PkgFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            PkgFormat::XvdV1 => "xvd_v1",
            PkgFormat::Msixvc2 => "msixvc2",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkgHeaderSummary {
    pub format: PkgFormat,
    pub magic: String,
    pub header_offset: usize,
    pub format_version: u32,
    pub flags: u32,
    pub segment_count: u32,
    pub encrypted: bool,
    pub file_size: u64,
    pub drive_size: u64,
}

fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn read_u64_le(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

pub fn parse_pkg_header(
    buf: &[u8],
    file_size: u64,
    is_msixvc2_ext: bool,
) -> Result<PkgHeaderSummary, String> {
    for &off in &[0usize, 0x200usize] {
        if buf.len() >= off + 8 {
            if &buf[off..off + 7] == b"MSIXVC2" || &buf[off..off + 7] == b"msixvc2" {
                let flags = if buf.len() >= off + 16 {
                    read_u32_le(buf, off + 12)
                } else {
                    0
                };
                return Ok(PkgHeaderSummary {
                    format: PkgFormat::Msixvc2,
                    magic: "MSIXVC2".to_owned(),
                    header_offset: off,
                    format_version: if buf.len() >= off + 12 {
                        read_u32_le(buf, off + 8)
                    } else {
                        2
                    },
                    flags,
                    segment_count: if buf.len() >= off + 20 {
                        read_u32_le(buf, off + 16)
                    } else {
                        0
                    },
                    encrypted: (flags & 1) != 0,
                    file_size,
                    drive_size: 0,
                });
            }
            if &buf[off..off + 4] == b"XVC2" || &buf[off..off + 4] == b"xvc2" {
                let flags = if buf.len() >= off + 16 {
                    read_u32_le(buf, off + 12)
                } else {
                    0
                };
                return Ok(PkgHeaderSummary {
                    format: PkgFormat::Msixvc2,
                    magic: "XVC2".to_owned(),
                    header_offset: off,
                    format_version: if buf.len() >= off + 12 {
                        read_u32_le(buf, off + 8)
                    } else {
                        2
                    },
                    flags,
                    segment_count: if buf.len() >= off + 20 {
                        read_u32_le(buf, off + 16)
                    } else {
                        0
                    },
                    encrypted: (flags & 1) != 0,
                    file_size,
                    drive_size: 0,
                });
            }
        }
    }

    if buf.len() >= 0x220 && &buf[0x200..0x208] == XVD_MAGIC {
        let flags = read_u32_le(buf, 0x208);
        let version = read_u32_le(buf, 0x20C);
        let drive_size = read_u64_le(buf, 0x218);
        let format = if version >= 4 {
            PkgFormat::Msixvc2
        } else {
            PkgFormat::XvdV1
        };
        let segment_count = if format == PkgFormat::Msixvc2 && buf.len() >= 0x29C {
            read_u32_le(buf, 0x298)
        } else {
            0
        };
        return Ok(PkgHeaderSummary {
            format,
            magic: "msft-xvd".to_owned(),
            header_offset: 0x200,
            format_version: version,
            flags,
            segment_count,
            encrypted: (flags & XVD_FLAG_ENCRYPTION_DISABLED) == 0,
            file_size,
            drive_size,
        });
    }

    if is_msixvc2_ext && buf.len() >= 16 {
        return Ok(PkgHeaderSummary {
            format: PkgFormat::Msixvc2,
            magic: "ext:.msixvc2".to_owned(),
            header_offset: 0,
            format_version: read_u32_le(buf, 8),
            flags: read_u32_le(buf, 12),
            segment_count: 0,
            encrypted: false,
            file_size,
            drive_size: 0,
        });
    }

    Err("unrecognized Xbox package header (expected msft-xvd, MSIXVC2, or XVC2)".to_owned())
}

pub fn inspect_pkg_file(path: &Path) -> Result<PkgHeaderSummary, String> {
    let mut file =
        File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut buf = [0u8; 0x1000];
    let mut total = 0usize;
    while total < buf.len() {
        match file.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("failed to read {}: {e}", path.display())),
        }
    }
    let is_ext = path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("msixvc2"));
    parse_pkg_header(&buf[..total], file_size, is_ext)
}

pub fn format_pkg_text(summary: &PkgHeaderSummary) -> String {
    let mut out = String::new();
    out.push_str(&format!("Format:         {}\n", summary.format.as_str()));
    out.push_str(&format!(
        "Magic:          {} (offset 0x{:x})\n",
        summary.magic, summary.header_offset
    ));
    out.push_str(&format!("Format Version: {}\n", summary.format_version));
    out.push_str(&format!("Flags:          0x{:08x}\n", summary.flags));
    if summary.segment_count > 0 || summary.format == PkgFormat::Msixvc2 {
        out.push_str(&format!("Segments:       {}\n", summary.segment_count));
    }
    out.push_str(&format!(
        "Encrypted:      {}\n",
        if summary.encrypted { "yes" } else { "no" }
    ));
    out.push_str(&format!("File Size:      {} bytes\n", summary.file_size));
    if summary.drive_size > 0 {
        out.push_str(&format!("Drive Size:     {} bytes\n", summary.drive_size));
    }
    out
}

pub fn format_pkg_json(summary: &PkgHeaderSummary) -> String {
    format!(
        "{{\n  \"format\": \"{}\",\n  \"magic\": \"{}\",\n  \"header_offset\": {},\n  \"format_version\": {},\n  \"flags\": {},\n  \"segment_count\": {},\n  \"encrypted\": {},\n  \"file_size\": {},\n  \"drive_size\": {}\n}}\n",
        summary.format.as_str(),
        summary.magic,
        summary.header_offset,
        summary.format_version,
        summary.flags,
        summary.segment_count,
        summary.encrypted,
        summary.file_size,
        summary.drive_size
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_xvd_v1_and_msixvc2_headers() {
        let mut xvd = vec![0u8; 0x300];
        xvd[0x200..0x208].copy_from_slice(XVD_MAGIC);
        xvd[0x208..0x20C].copy_from_slice(&XVD_FLAG_ENCRYPTION_DISABLED.to_le_bytes());
        xvd[0x20C..0x210].copy_from_slice(&3u32.to_le_bytes());
        xvd[0x218..0x220].copy_from_slice(&65536u64.to_le_bytes());
        let s1 = parse_pkg_header(&xvd, 65536, false).unwrap();
        assert_eq!(s1.format, PkgFormat::XvdV1);
        assert!(!s1.encrypted);
        assert!(format_pkg_json(&s1).contains("\"format\": \"xvd_v1\""));

        xvd[0x20C..0x210].copy_from_slice(&4u32.to_le_bytes());
        xvd[0x298..0x29C].copy_from_slice(&12u32.to_le_bytes());
        let s2 = parse_pkg_header(&xvd, 65536, false).unwrap();
        assert_eq!(s2.format, PkgFormat::Msixvc2);
        assert_eq!(s2.segment_count, 12);
        assert!(format_pkg_text(&s2).contains("msixvc2"));

        let mut m2 = vec![0u8; 64];
        m2[0..7].copy_from_slice(b"MSIXVC2");
        m2[8..12].copy_from_slice(&2u32.to_le_bytes());
        m2[12..16].copy_from_slice(&1u32.to_le_bytes());
        m2[16..20].copy_from_slice(&42u32.to_le_bytes());
        let s3 = parse_pkg_header(&m2, 1024, false).unwrap();
        assert_eq!(s3.format, PkgFormat::Msixvc2);
        assert!(s3.encrypted);
        assert_eq!(s3.segment_count, 42);
    }
}
