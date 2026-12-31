// SPDX-License-Identifier: GPL-3.0-only

use std::fmt;

pub const IMAGE_SUBSYSTEM_XBOX: u16 = 14;
const IMAGE_FILE_MACHINE_I386: u16 = 0x014c;
const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_FILE_MACHINE_ARM64: u16 = 0xaa64;
const PE32_MAGIC: u16 = 0x010b;
const PE32_PLUS_MAGIC: u16 = 0x020b;

const DIR_INDEX_EXPORT: usize = 0;
const DIR_INDEX_IMPORT: usize = 1;
const DIR_INDEX_DELAY_IMPORT: usize = 13;
const TARGETED_PARSE_THRESHOLD_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportSymbol {
    Named { hint: u16, name: String },
    Ordinal(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedDll {
    pub name: String,
    pub symbols: Vec<ImportSymbol>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedSymbol {
    pub ordinal: u16,
    pub name: Option<String>,
    pub rva: u32,
    pub forwarder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionInfo {
    pub name: String,
    pub virtual_address: u32,
    pub virtual_size: u32,
    pub raw_data_offset: u32,
    pub raw_data_size: u32,
    pub characteristics: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeReport {
    pub machine: u16,
    pub machine_name: String,
    pub characteristics: u16,
    pub is_pe32_plus: bool,
    pub entry_point_rva: u32,
    pub image_base: u64,
    pub subsystem: u16,
    pub subsystem_name: String,
    pub sections: Vec<SectionInfo>,
    pub imports: Vec<ImportedDll>,
    pub delay_imports: Vec<ImportedDll>,
    pub exports: Vec<ExportedSymbol>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeError(pub String);

impl fmt::Display for PeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for PeError {}

fn read_u16(data: &[u8], off: usize) -> Result<u16, PeError> {
    let bytes = data
        .get(off..off + 2)
        .ok_or_else(|| PeError(format!("out of bounds reading u16 at 0x{off:x}")))?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], off: usize) -> Result<u32, PeError> {
    let bytes = data
        .get(off..off + 4)
        .ok_or_else(|| PeError(format!("out of bounds reading u32 at 0x{off:x}")))?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_u64(data: &[u8], off: usize) -> Result<u64, PeError> {
    let bytes = data
        .get(off..off + 8)
        .ok_or_else(|| PeError(format!("out of bounds reading u64 at 0x{off:x}")))?;
    Ok(u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

fn read_cstr(data: &[u8], off: usize) -> Result<String, PeError> {
    let slice = data
        .get(off..)
        .ok_or_else(|| PeError(format!("out of bounds reading cstr at 0x{off:x}")))?;
    let window = &slice[..slice.len().min(4097)];
    let end = window
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| PeError(format!("unterminated or oversized string at 0x{off:x}")))?;
    let limit = end.min(4096);
    Ok(String::from_utf8_lossy(&window[..limit]).into_owned())
}

pub fn machine_name(machine: u16) -> &'static str {
    match machine {
        IMAGE_FILE_MACHINE_I386 => "I386",
        IMAGE_FILE_MACHINE_AMD64 => "AMD64",
        IMAGE_FILE_MACHINE_ARM64 => "ARM64",
        _ => "UNKNOWN",
    }
}

pub fn subsystem_name(subsystem: u16) -> &'static str {
    match subsystem {
        0 => "IMAGE_SUBSYSTEM_UNKNOWN",
        1 => "IMAGE_SUBSYSTEM_NATIVE",
        2 => "IMAGE_SUBSYSTEM_WINDOWS_GUI",
        3 => "IMAGE_SUBSYSTEM_WINDOWS_CUI",
        9 => "IMAGE_SUBSYSTEM_WINDOWS_CE_GUI",
        10 => "IMAGE_SUBSYSTEM_EFI_APPLICATION",
        14 => "IMAGE_SUBSYSTEM_XBOX",
        16 => "IMAGE_SUBSYSTEM_WINDOWS_BOOT_APPLICATION",
        _ => "IMAGE_SUBSYSTEM_OTHER",
    }
}

fn rva_to_offset(sections: &[SectionInfo], rva: u32, header_size: u32) -> Option<usize> {
    if rva == 0 {
        return None;
    }
    if rva < header_size {
        return Some(rva as usize);
    }
    for sec in sections {
        let span = sec.virtual_size.max(sec.raw_data_size);
        let Some(end) = sec.virtual_address.checked_add(span) else {
            continue;
        };
        if rva >= sec.virtual_address && rva < end {
            let delta = rva - sec.virtual_address;
            if delta < sec.raw_data_size {
                return sec.raw_data_offset.checked_add(delta).map(|v| v as usize);
            }
            return None;
        }
    }
    None
}

const MAX_TOTAL_IMPORT_SYMBOLS: usize = 131_072;
const MAX_EXPORT_NAME_BYTES: usize = 16 * 1024 * 1024;

fn parse_thunk_list(
    data: &[u8],
    sections: &[SectionInfo],
    header_size: u32,
    is_pe32_plus: bool,
    thunk_rva: u32,
    seen_thunks: &mut std::collections::HashSet<usize>,
    total_symbols: &mut usize,
) -> Result<Vec<ImportSymbol>, PeError> {
    let mut symbols = Vec::new();
    let Some(mut thunk_off) = rva_to_offset(sections, thunk_rva, header_size) else {
        return Ok(symbols);
    };
    if !seen_thunks.insert(thunk_off) {
        return Ok(symbols);
    }
    let entry_size = if is_pe32_plus { 8 } else { 4 };
    for _ in 0..65536 {
        if thunk_off + entry_size > data.len() || *total_symbols >= MAX_TOTAL_IMPORT_SYMBOLS {
            break;
        }
        let val = if is_pe32_plus {
            read_u64(data, thunk_off)?
        } else {
            read_u32(data, thunk_off)? as u64
        };
        thunk_off += entry_size;
        if val == 0 {
            break;
        }
        let ordinal_flag = if is_pe32_plus { 1u64 << 63 } else { 1u64 << 31 };
        if (val & ordinal_flag) != 0 {
            symbols.push(ImportSymbol::Ordinal((val & 0xFFFF) as u16));
        } else {
            let ibn_rva = (val & 0x7FFF_FFFF) as u32;
            let ibn_off = rva_to_offset(sections, ibn_rva, header_size)
                .ok_or_else(|| PeError(format!("invalid import-by-name RVA 0x{ibn_rva:x}")))?;
            let hint = read_u16(data, ibn_off)?;
            let name = read_cstr(data, ibn_off + 2)?;
            symbols.push(ImportSymbol::Named { hint, name });
        }
        *total_symbols += 1;
    }
    Ok(symbols)
}

fn parse_imports(
    data: &[u8],
    sections: &[SectionInfo],
    header_size: u32,
    is_pe32_plus: bool,
    dir_rva: u32,
    dir_size: u32,
) -> Result<Vec<ImportedDll>, PeError> {
    if dir_rva == 0 || dir_size == 0 {
        return Ok(Vec::new());
    }
    let Some(mut desc_off) = rva_to_offset(sections, dir_rva, header_size) else {
        return Err(PeError(format!(
            "invalid import directory RVA 0x{dir_rva:x}"
        )));
    };

    let mut imports = Vec::new();
    let mut seen_thunks = std::collections::HashSet::<usize>::new();
    let mut total_symbols = 0usize;
    for _ in 0..4096 {
        if desc_off + 20 > data.len() || total_symbols >= MAX_TOTAL_IMPORT_SYMBOLS {
            break;
        }
        let orig_first_thunk = read_u32(data, desc_off)?;
        let name_rva = read_u32(data, desc_off + 12)?;
        let first_thunk = read_u32(data, desc_off + 16)?;
        desc_off += 20;

        if orig_first_thunk == 0 && name_rva == 0 && first_thunk == 0 {
            break;
        }

        let name_off = rva_to_offset(sections, name_rva, header_size)
            .ok_or_else(|| PeError(format!("invalid import DLL name RVA 0x{name_rva:x}")))?;
        let dll_name = read_cstr(data, name_off)?;

        let thunk_rva = if orig_first_thunk != 0
            && rva_to_offset(sections, orig_first_thunk, header_size).is_some()
        {
            orig_first_thunk
        } else {
            first_thunk
        };

        let symbols = parse_thunk_list(
            data,
            sections,
            header_size,
            is_pe32_plus,
            thunk_rva,
            &mut seen_thunks,
            &mut total_symbols,
        )?;

        imports.push(ImportedDll {
            name: dll_name,
            symbols,
        });
    }

    Ok(imports)
}

fn parse_delay_imports(
    data: &[u8],
    sections: &[SectionInfo],
    header_size: u32,
    is_pe32_plus: bool,
    image_base: u64,
    dir_rva: u32,
    dir_size: u32,
) -> Result<Vec<ImportedDll>, PeError> {
    if dir_rva == 0 || dir_size < 32 {
        return Ok(Vec::new());
    }
    let Some(mut desc_off) = rva_to_offset(sections, dir_rva, header_size) else {
        return Err(PeError(format!(
            "invalid delay-import directory RVA 0x{dir_rva:x}"
        )));
    };

    let mut imports = Vec::new();
    let mut seen_thunks = std::collections::HashSet::<usize>::new();
    let mut total_symbols = 0usize;
    for _ in 0..4096 {
        if desc_off + 32 > data.len() || total_symbols >= MAX_TOTAL_IMPORT_SYMBOLS {
            break;
        }
        let gr_attrs = read_u32(data, desc_off)?;
        let dll_name_val = read_u32(data, desc_off + 4)?;
        let iat_val = read_u32(data, desc_off + 12)?;
        let int_val = read_u32(data, desc_off + 16)?;
        desc_off += 32;

        if gr_attrs == 0 && dll_name_val == 0 && int_val == 0 {
            break;
        }

        let to_rva = |raw: u32| -> Option<u32> {
            if raw == 0 {
                return None;
            }
            if (gr_attrs & 1) != 0 {
                Some(raw)
            } else {
                let delta = u64::from(raw).checked_sub(image_base)?;
                u32::try_from(delta).ok()
            }
        };

        let Some(name_rva) = to_rva(dll_name_val) else {
            continue;
        };
        let Some(name_off) = rva_to_offset(sections, name_rva, header_size) else {
            continue;
        };
        let dll_name = read_cstr(data, name_off)?;

        let thunk_rva = to_rva(int_val)
            .filter(|&r| rva_to_offset(sections, r, header_size).is_some())
            .or_else(|| to_rva(iat_val));

        let symbols = if let Some(trva) = thunk_rva {
            parse_thunk_list(
                data,
                sections,
                header_size,
                is_pe32_plus,
                trva,
                &mut seen_thunks,
                &mut total_symbols,
            )?
        } else {
            Vec::new()
        };

        imports.push(ImportedDll {
            name: dll_name,
            symbols,
        });
    }

    Ok(imports)
}

fn parse_exports(
    data: &[u8],
    sections: &[SectionInfo],
    header_size: u32,
    dir_rva: u32,
    dir_size: u32,
) -> Result<Vec<ExportedSymbol>, PeError> {
    if dir_rva == 0 || dir_size < 40 {
        return Ok(Vec::new());
    }
    let Some(off) = rva_to_offset(sections, dir_rva, header_size) else {
        return Err(PeError(format!(
            "invalid export directory RVA 0x{dir_rva:x}"
        )));
    };

    let ordinal_base = read_u32(data, off + 16)?;
    let num_functions = read_u32(data, off + 20)? as usize;
    let num_names = read_u32(data, off + 24)? as usize;
    let addr_of_functions_rva = read_u32(data, off + 28)?;
    let addr_of_names_rva = read_u32(data, off + 32)?;
    let addr_of_ordinals_rva = read_u32(data, off + 36)?;

    let mut exports = Vec::new();
    let Some(funcs_off) = rva_to_offset(sections, addr_of_functions_rva, header_size) else {
        return Ok(exports);
    };

    let mut name_map = std::collections::HashMap::<usize, Vec<String>>::new();
    let mut name_bytes = 0usize;
    if let (Some(names_off), Some(ords_off)) = (
        rva_to_offset(sections, addr_of_names_rva, header_size),
        rva_to_offset(sections, addr_of_ordinals_rva, header_size),
    ) {
        let count = num_names.min(65536);
        for i in 0..count {
            if names_off + i * 4 + 4 > data.len()
                || ords_off + i * 2 + 2 > data.len()
                || name_bytes >= MAX_EXPORT_NAME_BYTES
            {
                break;
            }
            let n_rva = read_u32(data, names_off + i * 4)?;
            let ord_idx = read_u16(data, ords_off + i * 2)? as usize;
            if let Some(n_off) = rva_to_offset(sections, n_rva, header_size) {
                if let Ok(name) = read_cstr(data, n_off) {
                    name_bytes = name_bytes.saturating_add(name.len());
                    name_map.entry(ord_idx).or_default().push(name);
                }
            }
        }
    }

    let func_count = num_functions.min(65536);
    let dir_end = dir_rva.saturating_add(dir_size);
    for i in 0..func_count {
        if funcs_off + i * 4 + 4 > data.len() {
            break;
        }
        let rva = read_u32(data, funcs_off + i * 4)?;
        if rva == 0 {
            continue;
        }
        let ordinal = ordinal_base
            .checked_add(i as u32)
            .and_then(|v| u16::try_from(v).ok())
            .unwrap_or(u16::MAX);
        let forwarder = if rva >= dir_rva && rva < dir_end {
            rva_to_offset(sections, rva, header_size).and_then(|foff| read_cstr(data, foff).ok())
        } else {
            None
        };
        if let Some(names) = name_map.remove(&i) {
            for name in names {
                exports.push(ExportedSymbol {
                    ordinal,
                    name: Some(name),
                    rva,
                    forwarder: forwarder.clone(),
                });
            }
        } else {
            exports.push(ExportedSymbol {
                ordinal,
                name: None,
                rva,
                forwarder,
            });
        }
    }

    Ok(exports)
}

pub fn parse_pe(data: &[u8]) -> Result<PeReport, PeError> {
    if data.len() < 64 {
        return Err(PeError("file too small for DOS header".into()));
    }
    if &data[0..2] != b"MZ" {
        return Err(PeError("missing MZ DOS signature".into()));
    }

    let pe_off = read_u32(data, 0x3c)? as usize;
    let sig = data
        .get(pe_off..pe_off + 4)
        .ok_or_else(|| PeError("invalid e_lfanew offset".into()))?;
    if sig != b"PE\0\0" {
        return Err(PeError("missing PE signature".into()));
    }

    let coff_off = pe_off + 4;
    let machine = read_u16(data, coff_off)?;
    let num_sections = read_u16(data, coff_off + 2)? as usize;
    let size_of_opt_header = read_u16(data, coff_off + 16)? as usize;
    let characteristics = read_u16(data, coff_off + 18)?;

    let opt_off = coff_off + 20;
    if size_of_opt_header < 70 {
        return Err(PeError(format!(
            "PE optional header too small ({size_of_opt_header} bytes; need at least 70)"
        )));
    }
    let opt_end = opt_off
        .checked_add(size_of_opt_header)
        .ok_or_else(|| PeError("PE optional header offset overflow".into()))?;
    if opt_end > data.len() {
        return Err(PeError(
            "PE optional header extends past end of file".into(),
        ));
    }
    let magic = read_u16(data, opt_off)?;
    let is_pe32_plus = match magic {
        PE32_MAGIC => false,
        PE32_PLUS_MAGIC => true,
        _ => {
            return Err(PeError(format!(
                "unsupported PE optional header magic 0x{magic:x}"
            )))
        }
    };

    let entry_point_rva = read_u32(data, opt_off + 16)?;
    let image_base = if is_pe32_plus {
        read_u64(data, opt_off + 24)?
    } else {
        read_u32(data, opt_off + 28)? as u64
    };
    let size_of_headers = read_u32(data, opt_off + 60)?;
    let subsystem = read_u16(data, opt_off + 68)?;

    let (num_rva_off, dirs_off) = if is_pe32_plus {
        (opt_off + 108, opt_off + 112)
    } else {
        (opt_off + 92, opt_off + 96)
    };
    let num_dirs = if num_rva_off + 4 <= opt_off + size_of_opt_header {
        read_u32(data, num_rva_off)? as usize
    } else {
        0
    };

    let read_dir = |idx: usize| -> Result<(u32, u32), PeError> {
        if idx >= num_dirs {
            return Ok((0, 0));
        }
        let off = dirs_off + idx * 8;
        if off + 8 > opt_off + size_of_opt_header {
            return Ok((0, 0));
        }
        Ok((read_u32(data, off)?, read_u32(data, off + 4)?))
    };

    let (export_rva, export_size) = read_dir(DIR_INDEX_EXPORT)?;
    let (import_rva, import_size) = read_dir(DIR_INDEX_IMPORT)?;
    let (delay_import_rva, delay_import_size) = read_dir(DIR_INDEX_DELAY_IMPORT)?;

    let sec_table_off = opt_off + size_of_opt_header;
    let mut sections = Vec::with_capacity(num_sections.min(256));
    for i in 0..num_sections.min(256) {
        let s_off = sec_table_off + i * 40;
        let raw_name = data
            .get(s_off..s_off + 8)
            .ok_or_else(|| PeError(format!("truncated section header {i}")))?;
        let name_end = raw_name.iter().position(|&b| b == 0).unwrap_or(8);
        let name = String::from_utf8_lossy(&raw_name[..name_end]).into_owned();
        sections.push(SectionInfo {
            name,
            virtual_size: read_u32(data, s_off + 8)?,
            virtual_address: read_u32(data, s_off + 12)?,
            raw_data_size: read_u32(data, s_off + 16)?,
            raw_data_offset: read_u32(data, s_off + 20)?,
            characteristics: read_u32(data, s_off + 36)?,
        });
    }

    let imports = parse_imports(
        data,
        &sections,
        size_of_headers,
        is_pe32_plus,
        import_rva,
        import_size,
    )?;
    let delay_imports = parse_delay_imports(
        data,
        &sections,
        size_of_headers,
        is_pe32_plus,
        image_base,
        delay_import_rva,
        delay_import_size,
    )?;
    let exports = parse_exports(data, &sections, size_of_headers, export_rva, export_size)?;

    Ok(PeReport {
        machine,
        machine_name: machine_name(machine).to_owned(),
        characteristics,
        is_pe32_plus,
        entry_point_rva,
        image_base,
        subsystem,
        subsystem_name: subsystem_name(subsystem).to_owned(),
        sections,
        imports,
        delay_imports,
        exports,
    })
}

fn rva_in_section(sec: &SectionInfo, rva: u32) -> bool {
    if rva == 0 {
        return false;
    }
    let span = sec.virtual_size.max(sec.raw_data_size);
    let Some(end) = sec.virtual_address.checked_add(span) else {
        return false;
    };
    rva >= sec.virtual_address && rva < end
}

/// Parses a PE32/PE32+ file from disk, using targeted header and directory-section reads
/// for binaries larger than 4 MiB so large executables are audited with minimal RAM.
pub fn parse_pe_file(path: &std::path::Path) -> Result<PeReport, PeError> {
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom};

    let mut file = File::open(path).map_err(|e| PeError(format!("open error: {e}")))?;
    let file_len = file
        .metadata()
        .map_err(|e| PeError(format!("metadata error: {e}")))?
        .len();
    if file_len <= TARGETED_PARSE_THRESHOLD_BYTES {
        let mut bytes = Vec::with_capacity(file_len as usize);
        file.read_to_end(&mut bytes)
            .map_err(|e| PeError(format!("read error: {e}")))?;
        return parse_pe(&bytes);
    }

    let hdr_probe_len = file_len.min(64 * 1024) as usize;
    let mut hdr = vec![0u8; hdr_probe_len];
    file.read_exact(&mut hdr)
        .map_err(|e| PeError(format!("header read error: {e}")))?;
    if hdr.len() < 64 || &hdr[0..2] != b"MZ" {
        return Err(PeError("missing MZ DOS signature".into()));
    }
    let pe_off = read_u32(&hdr, 0x3c)? as usize;
    let sig_end = pe_off
        .checked_add(4)
        .ok_or_else(|| PeError("invalid e_lfanew offset".into()))?;
    if sig_end > hdr.len() || &hdr[pe_off..sig_end] != b"PE\0\0" {
        return Err(PeError("missing PE signature".into()));
    }
    let coff_off = sig_end;
    let machine = read_u16(&hdr, coff_off)?;
    let num_sections = read_u16(&hdr, coff_off + 2)? as usize;
    let size_of_opt_header = read_u16(&hdr, coff_off + 16)? as usize;
    let characteristics = read_u16(&hdr, coff_off + 18)?;
    let opt_off = coff_off + 20;
    if size_of_opt_header < 70 || opt_off.saturating_add(size_of_opt_header) > hdr.len() {
        return Err(PeError("invalid or truncated PE optional header".into()));
    }
    let magic = read_u16(&hdr, opt_off)?;
    let is_pe32_plus = match magic {
        PE32_MAGIC => false,
        PE32_PLUS_MAGIC => true,
        _ => {
            return Err(PeError(format!(
                "unsupported PE optional header magic 0x{magic:x}"
            )))
        }
    };
    let entry_point_rva = read_u32(&hdr, opt_off + 16)?;
    let image_base = if is_pe32_plus {
        read_u64(&hdr, opt_off + 24)?
    } else {
        read_u32(&hdr, opt_off + 28)? as u64
    };
    let size_of_headers = read_u32(&hdr, opt_off + 60)?;
    let subsystem = read_u16(&hdr, opt_off + 68)?;

    let (num_rva_off, dirs_off) = if is_pe32_plus {
        (opt_off + 108, opt_off + 112)
    } else {
        (opt_off + 92, opt_off + 96)
    };
    let num_dirs = if num_rva_off + 4 <= opt_off + size_of_opt_header {
        read_u32(&hdr, num_rva_off)? as usize
    } else {
        0
    };
    let read_dir = |idx: usize| -> Result<(u32, u32), PeError> {
        if idx >= num_dirs {
            return Ok((0, 0));
        }
        let off = dirs_off + idx * 8;
        if off + 8 > opt_off + size_of_opt_header {
            return Ok((0, 0));
        }
        Ok((read_u32(&hdr, off)?, read_u32(&hdr, off + 4)?))
    };
    let (export_rva, export_size) = read_dir(DIR_INDEX_EXPORT)?;
    let (import_rva, import_size) = read_dir(DIR_INDEX_IMPORT)?;
    let (delay_import_rva, delay_import_size) = read_dir(DIR_INDEX_DELAY_IMPORT)?;

    let sec_table_off = opt_off + size_of_opt_header;
    let sec_count = num_sections.min(256);
    if sec_table_off.saturating_add(sec_count * 40) > hdr.len() {
        // Fallback if headers exceed 64 KiB.
        let mut bytes = Vec::with_capacity(file_len.min(64 * 1024 * 1024) as usize);
        file.seek(SeekFrom::Start(0))
            .map_err(|e| PeError(format!("seek error: {e}")))?;
        file.read_to_end(&mut bytes)
            .map_err(|e| PeError(format!("read error: {e}")))?;
        return parse_pe(&bytes);
    }

    let mut sections = Vec::with_capacity(sec_count);
    for i in 0..sec_count {
        let s_off = sec_table_off + i * 40;
        let raw_name = hdr
            .get(s_off..s_off + 8)
            .ok_or_else(|| PeError(format!("truncated section header {i}")))?;
        let name_end = raw_name.iter().position(|&b| b == 0).unwrap_or(8);
        sections.push(SectionInfo {
            name: String::from_utf8_lossy(&raw_name[..name_end]).into_owned(),
            virtual_size: read_u32(&hdr, s_off + 8)?,
            virtual_address: read_u32(&hdr, s_off + 12)?,
            raw_data_size: read_u32(&hdr, s_off + 16)?,
            raw_data_offset: read_u32(&hdr, s_off + 20)?,
            characteristics: read_u32(&hdr, s_off + 36)?,
        });
    }

    // Build a compact remapped buffer containing only headers + directory sections.
    let mut remapped_sections = sections.clone();
    let keep_hdr_len = hdr
        .len()
        .min(size_of_headers.max(hdr.len() as u32) as usize);
    let mut compact = hdr[..keep_hdr_len].to_vec();
    for (idx, sec) in sections.iter().enumerate() {
        let needed = rva_in_section(sec, export_rva)
            || rva_in_section(sec, import_rva)
            || rva_in_section(sec, delay_import_rva);
        if !needed || sec.raw_data_size == 0 {
            remapped_sections[idx].raw_data_offset = 0;
            remapped_sections[idx].raw_data_size = 0;
            continue;
        }
        let raw_start = u64::from(sec.raw_data_offset);
        let raw_len = u64::from(sec.raw_data_size);
        if raw_start >= file_len || raw_len > 64 * 1024 * 1024 {
            remapped_sections[idx].raw_data_offset = 0;
            remapped_sections[idx].raw_data_size = 0;
            continue;
        }
        let read_len = raw_len.min(file_len - raw_start) as usize;
        let new_off = compact.len();
        if new_off.saturating_add(read_len) > u32::MAX as usize {
            remapped_sections[idx].raw_data_offset = 0;
            remapped_sections[idx].raw_data_size = 0;
            continue;
        }
        file.seek(SeekFrom::Start(raw_start))
            .map_err(|e| PeError(format!("seek error: {e}")))?;
        let mut buf = vec![0u8; read_len];
        file.read_exact(&mut buf)
            .map_err(|e| PeError(format!("section read error: {e}")))?;
        remapped_sections[idx].raw_data_offset = new_off as u32;
        remapped_sections[idx].raw_data_size = read_len as u32;
        compact.extend_from_slice(&buf);
    }

    let imports = parse_imports(
        &compact,
        &remapped_sections,
        size_of_headers,
        is_pe32_plus,
        import_rva,
        import_size,
    )?;
    let delay_imports = parse_delay_imports(
        &compact,
        &remapped_sections,
        size_of_headers,
        is_pe32_plus,
        image_base,
        delay_import_rva,
        delay_import_size,
    )?;
    let exports = parse_exports(
        &compact,
        &remapped_sections,
        size_of_headers,
        export_rva,
        export_size,
    )?;

    Ok(PeReport {
        machine,
        machine_name: machine_name(machine).to_owned(),
        characteristics,
        is_pe32_plus,
        entry_point_rva,
        image_base,
        subsystem,
        subsystem_name: subsystem_name(subsystem).to_owned(),
        sections,
        imports,
        delay_imports,
        exports,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(buf: &mut [u8], off: usize, v: u16) {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn put_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn put_u64(buf: &mut [u8], off: usize, v: u64) {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }

    fn build_synthetic_xbox_pe() -> Vec<u8> {
        let mut buf = vec![0u8; 0x600];
        buf[0..2].copy_from_slice(b"MZ");
        put_u32(&mut buf, 0x3c, 0x80);

        let pe = 0x80;
        buf[pe..pe + 4].copy_from_slice(b"PE\0\0");
        let coff = pe + 4;
        put_u16(&mut buf, coff, IMAGE_FILE_MACHINE_AMD64);
        put_u16(&mut buf, coff + 2, 1);
        put_u16(&mut buf, coff + 16, 0xF0);
        put_u16(&mut buf, coff + 18, 0x0022);

        let opt = coff + 20;
        put_u16(&mut buf, opt, PE32_PLUS_MAGIC);
        put_u32(&mut buf, opt + 16, 0x1000);
        put_u64(&mut buf, opt + 24, 0x140000000);
        put_u32(&mut buf, opt + 60, 0x200);
        put_u16(&mut buf, opt + 68, IMAGE_SUBSYSTEM_XBOX);
        put_u32(&mut buf, opt + 108, 16);
        put_u32(&mut buf, opt + 112 + DIR_INDEX_IMPORT * 8, 0x2000);
        put_u32(&mut buf, opt + 112 + DIR_INDEX_IMPORT * 8 + 4, 40);

        let sec = opt + 0xF0;
        buf[sec..sec + 6].copy_from_slice(b".idata");
        put_u32(&mut buf, sec + 8, 0x200);
        put_u32(&mut buf, sec + 12, 0x2000);
        put_u32(&mut buf, sec + 16, 0x200);
        put_u32(&mut buf, sec + 20, 0x200);

        let base = 0x200;
        put_u32(&mut buf, base, 0x2040);
        put_u32(&mut buf, base + 12, 0x2060);
        put_u32(&mut buf, base + 16, 0x2040);

        put_u64(&mut buf, base + 0x40, 0x2080);
        put_u64(&mut buf, base + 0x48, (1u64 << 63) | 42);
        put_u64(&mut buf, base + 0x50, 0);

        buf[base + 0x60..base + 0x60 + 12].copy_from_slice(b"kernelx.dll\0");
        put_u16(&mut buf, base + 0x80, 7);
        buf[base + 0x82..base + 0x82 + 17].copy_from_slice(b"XMemVirtualAlloc\0");

        buf
    }

    #[test]
    fn parses_synthetic_xbox_pe32_plus() {
        let data = build_synthetic_xbox_pe();
        let report = parse_pe(&data).expect("valid PE32+");
        assert_eq!(report.machine, IMAGE_FILE_MACHINE_AMD64);
        assert_eq!(report.machine_name, "AMD64");
        assert!(report.is_pe32_plus);
        assert_eq!(report.subsystem, IMAGE_SUBSYSTEM_XBOX);
        assert_eq!(report.subsystem_name, "IMAGE_SUBSYSTEM_XBOX");
        assert_eq!(report.imports.len(), 1);
        assert_eq!(report.imports[0].name, "kernelx.dll");
        assert_eq!(
            report.imports[0].symbols,
            vec![
                ImportSymbol::Named {
                    hint: 7,
                    name: "XMemVirtualAlloc".into(),
                },
                ImportSymbol::Ordinal(42),
            ]
        );
    }

    #[test]
    fn rejects_invalid_signature() {
        let err = parse_pe(&[0u8; 128]).unwrap_err();
        assert!(err.0.contains("MZ"));
    }

    #[test]
    fn rva_to_offset_skips_zero_and_overflowing_sections() {
        let sections = vec![
            SectionInfo {
                name: ".bad".into(),
                virtual_address: u32::MAX - 4,
                virtual_size: 16,
                raw_data_offset: 0x200,
                raw_data_size: 16,
                characteristics: 0,
            },
            SectionInfo {
                name: ".ok".into(),
                virtual_address: 0x2000,
                virtual_size: 0x100,
                raw_data_offset: 0x400,
                raw_data_size: 0x100,
                characteristics: 0,
            },
        ];
        assert_eq!(rva_to_offset(&sections, 0, 0x200), None);
        assert_eq!(rva_to_offset(&sections, 0x2010, 0x200), Some(0x410));
    }

    #[test]
    fn parses_aliased_exports() {
        let mut buf = vec![0u8; 0x600];
        let sections = vec![SectionInfo {
            name: ".edata".into(),
            virtual_address: 0x1000,
            virtual_size: 0x400,
            raw_data_offset: 0x100,
            raw_data_size: 0x400,
            characteristics: 0,
        }];
        let base = 0x100;
        put_u32(&mut buf, base + 16, 1); // ordinal base
        put_u32(&mut buf, base + 20, 1); // num_functions
        put_u32(&mut buf, base + 24, 2); // num_names
        put_u32(&mut buf, base + 28, 0x1040); // addr_of_functions
        put_u32(&mut buf, base + 32, 0x1050); // addr_of_names
        put_u32(&mut buf, base + 36, 0x1060); // addr_of_ordinals
        put_u32(&mut buf, base + 0x40, 0x2000); // func 0 rva
        put_u32(&mut buf, base + 0x50, 0x1070); // name 0
        put_u32(&mut buf, base + 0x54, 0x1080); // name 1
        put_u16(&mut buf, base + 0x60, 0); // name 0 -> func 0
        put_u16(&mut buf, base + 0x62, 0); // name 1 -> func 0
        buf[base + 0x70..base + 0x76].copy_from_slice(b"AliasA");
        buf[base + 0x80..base + 0x86].copy_from_slice(b"AliasB");

        let exps = parse_exports(&buf, &sections, 0x100, 0x1000, 0x100).unwrap();
        assert_eq!(exps.len(), 2);
        assert_eq!(exps[0].name.as_deref(), Some("AliasA"));
        assert_eq!(exps[1].name.as_deref(), Some("AliasB"));
        assert_eq!(exps[0].ordinal, 1);
        assert_eq!(exps[1].ordinal, 1);
    }

    #[test]
    fn rejects_short_optional_header_and_unterminated_cstr() {
        let mut buf = vec![0u8; 0x100];
        buf[0..2].copy_from_slice(b"MZ");
        put_u32(&mut buf, 0x3c, 0x40);
        buf[0x40..0x44].copy_from_slice(b"PE\0\0");
        put_u16(&mut buf, 0x44, IMAGE_FILE_MACHINE_AMD64);
        put_u16(&mut buf, 0x44 + 16, 40); // < 70
        assert!(parse_pe(&buf).is_err());

        let no_nul = vec![b'A'; 5000];
        assert!(read_cstr(&no_nul, 0).is_err());
    }

    #[test]
    fn parses_delay_imports_forwarded_exports_and_large_pe_file() {
        let mut buf = build_synthetic_xbox_pe();
        let opt = 0x80 + 4 + 20;
        // Add delay-import directory (index 13) pointing into .idata at RVA 0x2100.
        put_u32(&mut buf, opt + 112 + DIR_INDEX_DELAY_IMPORT * 8, 0x2100);
        put_u32(&mut buf, opt + 112 + DIR_INDEX_DELAY_IMPORT * 8 + 4, 64);
        let dbase = 0x300;
        put_u32(&mut buf, dbase, 1); // grAttrs: RVA-based
        put_u32(&mut buf, dbase + 4, 0x2140); // szName
        put_u32(&mut buf, dbase + 16, 0x2160); // pINT
        buf[0x340..0x340 + 17].copy_from_slice(b"xgameruntime.dll\0");
        put_u64(&mut buf, 0x360, 0x2180);
        put_u64(&mut buf, 0x368, (1u64 << 63) | 7);
        put_u16(&mut buf, 0x380, 1);
        buf[0x382..0x382 + 23].copy_from_slice(b"XGameRuntimeInitialize\0");

        let report = parse_pe(&buf).expect("valid PE with delay imports");
        assert_eq!(report.delay_imports.len(), 1);
        assert_eq!(report.delay_imports[0].name, "xgameruntime.dll");
        assert_eq!(
            report.delay_imports[0].symbols,
            vec![
                ImportSymbol::Named {
                    hint: 1,
                    name: "XGameRuntimeInitialize".into(),
                },
                ImportSymbol::Ordinal(7),
            ]
        );

        // Forwarded export detection.
        let mut ebuf = vec![0u8; 0x600];
        let sections = vec![SectionInfo {
            name: ".edata".into(),
            virtual_address: 0x1000,
            virtual_size: 0x400,
            raw_data_offset: 0x100,
            raw_data_size: 0x400,
            characteristics: 0,
        }];
        let base = 0x100;
        put_u32(&mut ebuf, base + 16, 1);
        put_u32(&mut ebuf, base + 20, 1);
        put_u32(&mut ebuf, base + 24, 1);
        put_u32(&mut ebuf, base + 28, 0x1040);
        put_u32(&mut ebuf, base + 32, 0x1050);
        put_u32(&mut ebuf, base + 36, 0x1060);
        put_u32(&mut ebuf, base + 0x40, 0x1080); // inside [0x1000, 0x1100) -> forwarder
        put_u32(&mut ebuf, base + 0x50, 0x1070);
        put_u16(&mut ebuf, base + 0x60, 0);
        ebuf[base + 0x70..base + 0x79].copy_from_slice(b"HeapAlloc");
        ebuf[base + 0x80..base + 0x95].copy_from_slice(b"NTDLL.RtlAllocateHeap");
        let exps = parse_exports(&ebuf, &sections, 0x100, 0x1000, 0x100).unwrap();
        assert_eq!(exps.len(), 1);
        assert_eq!(exps[0].forwarder.as_deref(), Some("NTDLL.RtlAllocateHeap"));

        // parse_pe_file targeted path on a PE padded past 4 MiB.
        let tmp = std::env::temp_dir().join(format!("krait_large_pe_{}.exe", std::process::id()));
        let mut padded = buf;
        padded.resize(5 * 1024 * 1024, 0);
        std::fs::write(&tmp, &padded).unwrap();
        let file_rep = parse_pe_file(&tmp).expect("targeted parse_pe_file");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(file_rep.imports, report.imports);
        assert_eq!(file_rep.delay_imports, report.delay_imports);
    }
}
