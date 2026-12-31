// SPDX-License-Identifier: GPL-3.0-only
use std::collections::HashMap;
use std::ffi::c_void;
use std::fmt::Write as _;
use std::fs;
use std::ptr;
use std::sync::Mutex;

use krait_abi::KRAIT_IMAGE_SUBSYSTEM_XBOX;

const MACHINE_AMD64: u16 = 0x8664;
const PE32PLUS_MAGIC: u16 = 0x020B;
const SUBSYSTEM_GUI: u16 = 2;
const SUBSYSTEM_CUI: u16 = 3;

const DIR_IMPORT: usize = 1;
const DIR_EXCEPTION: usize = 3;
const DIR_BASE_RELOC: usize = 5;
const DIR_TLS: usize = 9;
const DIR_DELAY_IMPORT: usize = 13;
const STUB_SLOT_SIZE: usize = 64;

const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const SCN_MEM_READ: u32 = 0x4000_0000;
const SCN_MEM_WRITE: u32 = 0x8000_0000;

const FILE_RELOCS_STRIPPED: u16 = 0x0001;

const REL_BASED_ABSOLUTE: u16 = 0;
const REL_BASED_HIGHLOW: u16 = 3;
const REL_BASED_DIR64: u16 = 10;

#[derive(Debug, Clone, Default)]
pub struct UnresolvedImport {
    pub dll: String,
    pub symbol: String,
    pub call_count: u64,
    pub first_caller_rva: u64,
}

pub struct StubTableState {
    pub image_base: u64,
    pub image_size: u64,
    pub entries: Mutex<Vec<UnresolvedImport>>,
}

pub struct LoadedPe {
    pub mapped_base: *mut u8,
    pub image_size: usize,
    pub preferred_image_base: u64,
    pub entry_point_rva: u32,
    pub subsystem: u16,
    pub unresolved_imports: Vec<UnresolvedImport>,
    pub resolved_import_count: usize,
    pub delay_import_count: usize,
    pub exception_entry_count: usize,
    pub tls_callbacks: Vec<u64>,
    pub stub_page: *mut u8,
    pub stub_page_size: usize,
    pub stub_state: *mut StubTableState,
}

impl Default for LoadedPe {
    fn default() -> Self {
        Self {
            mapped_base: ptr::null_mut(),
            image_size: 0,
            preferred_image_base: 0,
            entry_point_rva: 0,
            subsystem: 0,
            unresolved_imports: Vec::new(),
            resolved_import_count: 0,
            delay_import_count: 0,
            exception_entry_count: 0,
            tls_callbacks: Vec::new(),
            stub_page: ptr::null_mut(),
            stub_page_size: 0,
            stub_state: ptr::null_mut(),
        }
    }
}

impl Drop for LoadedPe {
    fn drop(&mut self) {
        unsafe {
            if !self.stub_page.is_null() && self.stub_page_size > 0 {
                libc::munmap(self.stub_page.cast::<c_void>(), self.stub_page_size);
            }
            if !self.stub_state.is_null() {
                drop(Box::from_raw(self.stub_state));
            }
            if !self.mapped_base.is_null() && self.image_size > 0 {
                libc::munmap(self.mapped_base.cast::<c_void>(), self.image_size);
            }
        }
    }
}

#[derive(Default)]
pub struct SymbolTable {
    named: HashMap<String, *mut c_void>,
    ordinals: HashMap<String, *mut c_void>,
    aliases: HashMap<String, String>,
}

impl SymbolTable {
    pub fn new() -> Self {
        Self::default()
    }

    fn normalize_dll(dll: &str) -> String {
        dll.to_ascii_lowercase()
    }

    fn resolve_candidate_dlls(&self, dll: &str) -> Vec<String> {
        let norm = Self::normalize_dll(dll);
        let mut candidates = Vec::new();
        let push_unique = |list: &mut Vec<String>, name: String| {
            if !list.iter().any(|c| c == &name) {
                list.push(name);
            }
        };
        push_unique(&mut candidates, norm.clone());
        if let Some(target) = self.aliases.get(&norm) {
            push_unique(&mut candidates, target.clone());
        }
        if norm.starts_with("api-ms-win-core-") || norm.starts_with("ext-ms-win-") {
            push_unique(&mut candidates, "kernelx.dll".to_owned());
            push_unique(&mut candidates, "xmem.dll".to_owned());
        }
        if candidates.iter().any(|c| c == "kernelx.dll") {
            push_unique(&mut candidates, "xmem.dll".to_owned());
        }
        candidates
    }

    pub fn register_named(&mut self, dll: &str, symbol: &str, addr: *mut c_void) {
        self.named
            .insert(format!("{}::{symbol}", Self::normalize_dll(dll)), addr);
    }

    pub fn register_ordinal(&mut self, dll: &str, ordinal: u16, addr: *mut c_void) {
        self.ordinals
            .insert(format!("{}::#{ordinal}", Self::normalize_dll(dll)), addr);
    }

    pub fn register_alias(&mut self, alias_dll: &str, target_dll: &str) {
        self.aliases.insert(
            Self::normalize_dll(alias_dll),
            Self::normalize_dll(target_dll),
        );
    }

    pub fn lookup_named(&self, dll: &str, symbol: &str) -> *mut c_void {
        for candidate in self.resolve_candidate_dlls(dll) {
            if let Some(&addr) = self.named.get(&format!("{candidate}::{symbol}")) {
                return addr;
            }
        }
        ptr::null_mut()
    }

    pub fn lookup_ordinal(&self, dll: &str, ordinal: u16) -> *mut c_void {
        for candidate in self.resolve_candidate_dlls(dll) {
            if let Some(&addr) = self.ordinals.get(&format!("{candidate}::#{ordinal}")) {
                return addr;
            }
        }
        ptr::null_mut()
    }
}

#[inline(never)]
unsafe extern "win64" fn krait_record_missing_import_call(
    state_ptr: *mut c_void,
    slot_idx: u32,
    caller_rip: u64,
) {
    if state_ptr.is_null() {
        return;
    }
    let state = &*(state_ptr.cast::<StubTableState>());
    let mut entries = match state.entries.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let Some(entry) = entries.get_mut(slot_idx as usize) else {
        return;
    };
    entry.call_count += 1;
    if entry.first_caller_rva == 0 && caller_rip != 0 {
        if caller_rip >= state.image_base && (caller_rip - state.image_base) < state.image_size {
            entry.first_caller_rva = caller_rip - state.image_base;
        } else {
            entry.first_caller_rva = caller_rip;
        }
    }
}

#[cfg(target_arch = "x86_64")]
unsafe fn emit_ms_abi_stub(dst: *mut u8, state_ptr: *mut c_void, slot_idx: u32, helper_fn: usize) {
    let mut pos = 0usize;
    let mut push_bytes = |bytes: &[u8]| {
        ptr::copy_nonoverlapping(bytes.as_ptr(), dst.add(pos), bytes.len());
        pos += bytes.len();
    };
    // endbr64
    push_bytes(&[0xF3, 0x0F, 0x1E, 0xFA]);
    // mov r8, [rsp]
    push_bytes(&[0x4C, 0x8B, 0x04, 0x24]);
    // mov rcx, imm64(state_ptr)
    push_bytes(&[0x48, 0xB9]);
    push_bytes(&(state_ptr as u64).to_le_bytes());
    // mov edx, imm32(slot_idx)
    push_bytes(&[0xBA]);
    push_bytes(&slot_idx.to_le_bytes());
    // mov rax, imm64(helper_fn)
    push_bytes(&[0x48, 0xB8]);
    push_bytes(&(helper_fn as u64).to_le_bytes());
    // sub rsp, 0x28
    push_bytes(&[0x48, 0x83, 0xEC, 0x28]);
    // call rax
    push_bytes(&[0xFF, 0xD0]);
    // add rsp, 0x28
    push_bytes(&[0x48, 0x83, 0xC4, 0x28]);
    // xor eax, eax
    push_bytes(&[0x31, 0xC0]);
    // ret
    push_bytes(&[0xC3]);
    debug_assert!(pos <= STUB_SLOT_SIZE);
}

unsafe extern "win64" fn missing_import_stub() -> i64 {
    0
}

fn read_u16(slice: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([slice[off], slice[off + 1]])
}

fn read_u32(slice: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([slice[off], slice[off + 1], slice[off + 2], slice[off + 3]])
}

fn read_u64(slice: &[u8], off: usize) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&slice[off..off + 8]);
    u64::from_le_bytes(b)
}

unsafe fn read_u16_ptr(base: *const u8, off: usize) -> u16 {
    let mut b = [0u8; 2];
    ptr::copy_nonoverlapping(base.add(off), b.as_mut_ptr(), 2);
    u16::from_le_bytes(b)
}

unsafe fn read_u32_ptr(base: *const u8, off: usize) -> u32 {
    let mut b = [0u8; 4];
    ptr::copy_nonoverlapping(base.add(off), b.as_mut_ptr(), 4);
    u32::from_le_bytes(b)
}

unsafe fn read_u64_ptr(base: *const u8, off: usize) -> u64 {
    let mut b = [0u8; 8];
    ptr::copy_nonoverlapping(base.add(off), b.as_mut_ptr(), 8);
    u64::from_le_bytes(b)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

unsafe fn read_c_string_bounded(base: *const u8, image_size: usize, rva: u32) -> Option<String> {
    let start = rva as usize;
    if base.is_null() || start >= image_size {
        return None;
    }
    let slice = std::slice::from_raw_parts(base.add(start), image_size - start);
    let nul = slice.iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&slice[..nul]).into_owned())
}

#[derive(Clone, Copy)]
struct ImageDataDirectory {
    rva: u32,
    size: u32,
}

#[derive(Clone, Copy)]
struct SectionHeader {
    virtual_size: u32,
    virtual_address: u32,
    raw_size: u32,
    raw_offset: u32,
    characteristics: u32,
}

pub struct PeLoader;

impl PeLoader {
    pub fn load_file(path: &str, symbols: &SymbolTable) -> Result<LoadedPe, String> {
        let bytes = fs::read(path).map_err(|_| format!("failed to open PE file: {path}"))?;
        if bytes.is_empty() {
            return Err(format!("PE file is empty: {path}"));
        }
        Self::load_buffer(&bytes, symbols)
    }

    pub fn load_buffer(data: &[u8], symbols: &SymbolTable) -> Result<LoadedPe, String> {
        let size = data.len();
        if size < 64 || data[0] != b'M' || data[1] != b'Z' {
            return Err("invalid DOS header".to_owned());
        }
        let pe_off = read_u32(data, 0x3C) as usize;
        if pe_off.checked_add(24).is_none_or(|end| end > size)
            || &data[pe_off..pe_off + 4] != b"PE\0\0"
        {
            return Err("invalid PE signature".to_owned());
        }

        let coff = pe_off + 4;
        let machine = read_u16(data, coff);
        let num_sections = read_u16(data, coff + 2);
        let opt_size = read_u16(data, coff + 16) as usize;
        let characteristics = read_u16(data, coff + 18);
        if machine != MACHINE_AMD64 {
            return Err("only AMD64 PE32+ binaries are supported".to_owned());
        }

        let opt = coff + 20;
        if pe_off
            .checked_add(24)
            .and_then(|v| v.checked_add(opt_size))
            .is_none_or(|end| end > size)
            || opt_size < 112
        {
            return Err("truncated PE32+ optional header".to_owned());
        }
        if read_u16(data, opt) != PE32PLUS_MAGIC {
            return Err("expected PE32+ optional header magic".to_owned());
        }

        let entry_rva = read_u32(data, opt + 16);
        let image_base = read_u64(data, opt + 24);
        let size_of_image = read_u32(data, opt + 56);
        let size_of_headers = read_u32(data, opt + 60);
        let subsystem = read_u16(data, opt + 68);
        let num_dirs = read_u32(data, opt + 108) as usize;

        if u32::from(subsystem) != KRAIT_IMAGE_SUBSYSTEM_XBOX
            && subsystem != SUBSYSTEM_GUI
            && subsystem != SUBSYSTEM_CUI
        {
            return Err(format!("unsupported PE subsystem: {subsystem}"));
        }
        if size_of_image == 0
            || (size_of_headers as usize) > size
            || size_of_headers > size_of_image
        {
            return Err("invalid image or header size".to_owned());
        }
        if entry_rva == 0 || entry_rva >= size_of_image {
            return Err("entry point RVA out of bounds".to_owned());
        }

        let get_dir = |idx: usize| -> ImageDataDirectory {
            if idx >= num_dirs || 112 + (idx + 1) * 8 > opt_size {
                return ImageDataDirectory { rva: 0, size: 0 };
            }
            ImageDataDirectory {
                rva: read_u32(data, opt + 112 + idx * 8),
                size: read_u32(data, opt + 112 + idx * 8 + 4),
            }
        };

        let sec_table = opt + opt_size;
        if sec_table
            .checked_add((num_sections as usize) * 40)
            .is_none_or(|end| end > size)
        {
            return Err("truncated section header table".to_owned());
        }
        if num_sections == 0 {
            return Err("PE image has no sections".to_owned());
        }

        let mut sections = Vec::with_capacity(num_sections as usize);
        let mut entry_in_exec_section = false;
        for i in 0..(num_sections as usize) {
            let s = sec_table + i * 40;
            let sec = SectionHeader {
                virtual_size: read_u32(data, s + 8),
                virtual_address: read_u32(data, s + 12),
                raw_size: read_u32(data, s + 16),
                raw_offset: read_u32(data, s + 20),
                characteristics: read_u32(data, s + 36),
            };
            let span = u64::from(sec.virtual_size.max(sec.raw_size));
            if span > 0 {
                if sec.virtual_address < size_of_headers
                    || u64::from(sec.virtual_address) + span > u64::from(size_of_image)
                {
                    return Err("section exceeds image bounds".to_owned());
                }
                if (sec.characteristics & SCN_MEM_EXECUTE) != 0
                    && entry_rva >= sec.virtual_address
                    && u64::from(entry_rva) < u64::from(sec.virtual_address) + span
                {
                    entry_in_exec_section = true;
                }
            }
            if sec.raw_size > 0 && u64::from(sec.raw_offset) + u64::from(sec.raw_size) > size as u64
            {
                return Err("section exceeds file bounds".to_owned());
            }
            sections.push(sec);
        }
        if !entry_in_exec_section {
            return Err("entry point RVA is not within an executable section".to_owned());
        }

        let size_of_image_usize = size_of_image as usize;
        let mut mapping = unsafe {
            libc::mmap(
                image_base as usize as *mut c_void,
                size_of_image_usize,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if mapping == libc::MAP_FAILED {
            mapping = unsafe {
                libc::mmap(
                    ptr::null_mut(),
                    size_of_image_usize,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                    -1,
                    0,
                )
            };
        }
        if mapping == libc::MAP_FAILED {
            return Err("mmap failed for PE image".to_owned());
        }

        let mut image = LoadedPe {
            mapped_base: mapping.cast::<u8>(),
            image_size: size_of_image_usize,
            preferred_image_base: image_base,
            entry_point_rva: entry_rva,
            subsystem,
            unresolved_imports: Vec::new(),
            resolved_import_count: 0,
            delay_import_count: 0,
            exception_entry_count: 0,
            tls_callbacks: Vec::new(),
            stub_page: ptr::null_mut(),
            stub_page_size: 0,
            stub_state: ptr::null_mut(),
        };

        unsafe {
            ptr::copy_nonoverlapping(data.as_ptr(), image.mapped_base, size_of_headers as usize);
            for s in &sections {
                if s.raw_size == 0 {
                    continue;
                }
                let copy_len = if s.virtual_size > 0 {
                    s.raw_size.min(s.virtual_size) as usize
                } else {
                    s.raw_size as usize
                };
                ptr::copy_nonoverlapping(
                    data.as_ptr().add(s.raw_offset as usize),
                    image.mapped_base.add(s.virtual_address as usize),
                    copy_len,
                );
            }
        }

        let mapped_base_u64 = image.mapped_base as u64;
        let reloc_delta = mapped_base_u64.wrapping_sub(image_base);
        let reloc_dir = get_dir(DIR_BASE_RELOC);
        if reloc_delta != 0 && (characteristics & FILE_RELOCS_STRIPPED) != 0 {
            return Err("relocations stripped on relocated image".to_owned());
        }
        if reloc_dir.rva != 0
            && (reloc_dir.size < 8
                || u64::from(reloc_dir.rva) + u64::from(reloc_dir.size) > u64::from(size_of_image))
        {
            return Err("relocation directory out of bounds".to_owned());
        }
        if reloc_delta != 0 && reloc_dir.rva != 0 {
            let mut pos = 0usize;
            let reloc_size = reloc_dir.size as usize;
            while pos < reloc_size {
                if pos + 8 > reloc_size {
                    return Err("truncated relocation block header".to_owned());
                }
                let block_off = reloc_dir.rva as usize + pos;
                let page_rva = unsafe { read_u32_ptr(image.mapped_base, block_off) };
                let block_size = unsafe { read_u32_ptr(image.mapped_base, block_off + 4) } as usize;
                if block_size < 8 || (block_size & 1) != 0 || pos + block_size > reloc_size {
                    return Err("invalid relocation block size".to_owned());
                }
                let entries = (block_size - 8) / 2;
                for i in 0..entries {
                    let entry = unsafe { read_u16_ptr(image.mapped_base, block_off + 8 + i * 2) };
                    let rtype = entry >> 12;
                    let offset = entry & 0x0FFF;
                    let target_rva = u64::from(page_rva) + u64::from(offset);
                    match rtype {
                        REL_BASED_ABSOLUTE => {}
                        REL_BASED_DIR64 => {
                            if target_rva + 8 > u64::from(size_of_image) {
                                return Err("DIR64 relocation target out of bounds".to_owned());
                            }
                            let val =
                                unsafe { read_u64_ptr(image.mapped_base, target_rva as usize) }
                                    .wrapping_add(reloc_delta);
                            unsafe {
                                ptr::copy_nonoverlapping(
                                    val.to_le_bytes().as_ptr(),
                                    image.mapped_base.add(target_rva as usize),
                                    8,
                                );
                            }
                        }
                        REL_BASED_HIGHLOW => {
                            if target_rva + 4 > u64::from(size_of_image) {
                                return Err("HIGHLOW relocation target out of bounds".to_owned());
                            }
                            let val =
                                unsafe { read_u32_ptr(image.mapped_base, target_rva as usize) };
                            let updated = u64::from(val).wrapping_add(reloc_delta);
                            if updated > u64::from(u32::MAX) {
                                return Err("HIGHLOW relocation overflows 32-bit range".to_owned());
                            }
                            unsafe {
                                ptr::copy_nonoverlapping(
                                    (updated as u32).to_le_bytes().as_ptr(),
                                    image.mapped_base.add(target_rva as usize),
                                    4,
                                );
                            }
                        }
                        _ => return Err(format!("unsupported relocation type: {rtype}")),
                    }
                }
                pos += block_size;
            }
        }

        let mut pending_stubs: Vec<(u32, u32)> = Vec::new();
        let mut resolve_import_table = |dll_name: &str,
                                        lookup_rva: u32,
                                        iat_rva: u32,
                                        is_delay: bool,
                                        entry_is_va: bool|
         -> Result<(), String> {
            let mut idx = 0u64;
            let mut terminated = false;
            while u64::from(lookup_rva) + (idx + 1) * 8 <= u64::from(size_of_image)
                && u64::from(iat_rva) + (idx + 1) * 8 <= u64::from(size_of_image)
            {
                let entry = unsafe {
                    read_u64_ptr(
                        image.mapped_base,
                        (u64::from(lookup_rva) + idx * 8) as usize,
                    )
                };
                if entry == 0 {
                    terminated = true;
                    break;
                }
                let mut resolved: *mut c_void;
                if (entry & (1u64 << 63)) != 0 {
                    let ordinal = (entry & 0xFFFF) as u16;
                    resolved = symbols.lookup_ordinal(dll_name, ordinal);
                    if resolved.is_null() {
                        let slot = image.unresolved_imports.len() as u32;
                        image.unresolved_imports.push(UnresolvedImport {
                            dll: dll_name.to_owned(),
                            symbol: format!("#{ordinal}"),
                            call_count: 0,
                            first_caller_rva: 0,
                        });
                        pending_stubs.push(((u64::from(iat_rva) + idx * 8) as u32, slot));
                    }
                } else {
                    let ibn_rva: u32 = if entry_is_va {
                        if entry < mapped_base_u64
                            || (entry - mapped_base_u64) >= u64::from(size_of_image)
                            || (u64::from(size_of_image) - (entry - mapped_base_u64)) <= 2
                        {
                            return Err("import-by-name VA out of bounds".to_owned());
                        }
                        (entry - mapped_base_u64) as u32
                    } else {
                        if (entry >> 32) != 0 || entry + 2 >= u64::from(size_of_image) {
                            return Err("import-by-name RVA out of bounds".to_owned());
                        }
                        entry as u32
                    };
                    let Some(sym_name) = (unsafe {
                        read_c_string_bounded(image.mapped_base, size_of_image_usize, ibn_rva + 2)
                    }) else {
                        return Err("unterminated import symbol name".to_owned());
                    };
                    resolved = symbols.lookup_named(dll_name, &sym_name);
                    if resolved.is_null() {
                        let slot = image.unresolved_imports.len() as u32;
                        image.unresolved_imports.push(UnresolvedImport {
                            dll: dll_name.to_owned(),
                            symbol: sym_name,
                            call_count: 0,
                            first_caller_rva: 0,
                        });
                        pending_stubs.push(((u64::from(iat_rva) + idx * 8) as u32, slot));
                    }
                }
                if !resolved.is_null() {
                    image.resolved_import_count += 1;
                    if is_delay {
                        image.delay_import_count += 1;
                    }
                } else {
                    resolved = missing_import_stub as *const () as *mut c_void;
                }
                let ptr_val = resolved as u64;
                unsafe {
                    ptr::copy_nonoverlapping(
                        ptr_val.to_le_bytes().as_ptr(),
                        image
                            .mapped_base
                            .add((u64::from(iat_rva) + idx * 8) as usize),
                        8,
                    );
                }
                idx += 1;
            }
            if !terminated {
                return Err("unterminated import thunk table".to_owned());
            }
            Ok(())
        };

        let imp_dir = get_dir(DIR_IMPORT);
        if imp_dir.rva != 0 && imp_dir.size >= 20 {
            if u64::from(imp_dir.rva) + u64::from(imp_dir.size) > u64::from(size_of_image) {
                return Err("import directory out of bounds".to_owned());
            }
            let mut pos = 0u32;
            while pos + 20 <= imp_dir.size {
                let desc = (imp_dir.rva + pos) as usize;
                let orig_thunk_rva = unsafe { read_u32_ptr(image.mapped_base, desc) };
                let name_rva = unsafe { read_u32_ptr(image.mapped_base, desc + 12) };
                let iat_rva = unsafe { read_u32_ptr(image.mapped_base, desc + 16) };
                pos += 20;
                if orig_thunk_rva == 0 && name_rva == 0 && iat_rva == 0 {
                    break;
                }
                if name_rva == 0
                    || iat_rva == 0
                    || name_rva >= size_of_image
                    || iat_rva >= size_of_image
                    || (orig_thunk_rva != 0 && orig_thunk_rva >= size_of_image)
                {
                    return Err("import descriptor RVA out of bounds".to_owned());
                }
                let Some(dll_name) = (unsafe {
                    read_c_string_bounded(image.mapped_base, size_of_image_usize, name_rva)
                }) else {
                    return Err("unterminated import DLL name".to_owned());
                };
                let lookup_rva = if orig_thunk_rva != 0 {
                    orig_thunk_rva
                } else {
                    iat_rva
                };
                resolve_import_table(&dll_name, lookup_rva, iat_rva, false, false)?;
            }
        }

        let delay_dir = get_dir(DIR_DELAY_IMPORT);
        if delay_dir.rva != 0 && delay_dir.size >= 32 {
            if u64::from(delay_dir.rva) + u64::from(delay_dir.size) > u64::from(size_of_image) {
                return Err("delay-import directory out of bounds".to_owned());
            }
            let mut pos = 0u32;
            while pos + 32 <= delay_dir.size {
                let desc = (delay_dir.rva + pos) as usize;
                let attrs = unsafe { read_u32_ptr(image.mapped_base, desc) };
                let raw_name = unsafe { read_u32_ptr(image.mapped_base, desc + 4) };
                let raw_iat = unsafe { read_u32_ptr(image.mapped_base, desc + 12) };
                let raw_int = unsafe { read_u32_ptr(image.mapped_base, desc + 16) };
                pos += 32;
                if raw_name == 0 && raw_iat == 0 && raw_int == 0 {
                    break;
                }
                let entry_is_va = (attrs & 1) == 0;
                let to_rva = |field: u32| -> Option<u32> {
                    if field == 0 {
                        return Some(0);
                    }
                    if !entry_is_va {
                        return Some(field);
                    }
                    let field_va = u64::from(field);
                    if field_va >= mapped_base_u64
                        && (field_va - mapped_base_u64) < u64::from(size_of_image)
                    {
                        Some((field_va - mapped_base_u64) as u32)
                    } else if field_va >= image_base
                        && (field_va - image_base) < u64::from(size_of_image)
                    {
                        Some((field_va - image_base) as u32)
                    } else {
                        None
                    }
                };
                let (Some(dll_rva), Some(iat_rva), Some(int_rva)) =
                    (to_rva(raw_name), to_rva(raw_iat), to_rva(raw_int))
                else {
                    return Err("invalid legacy VA in delay-import descriptor".to_owned());
                };
                if dll_rva == 0
                    || iat_rva == 0
                    || dll_rva >= size_of_image
                    || iat_rva >= size_of_image
                    || (int_rva != 0 && int_rva >= size_of_image)
                {
                    return Err("delay-import descriptor RVA out of bounds".to_owned());
                }
                let Some(dll_name) = (unsafe {
                    read_c_string_bounded(image.mapped_base, size_of_image_usize, dll_rva)
                }) else {
                    return Err("unterminated delay-import DLL name".to_owned());
                };
                let lookup_rva = if int_rva != 0 { int_rva } else { iat_rva };
                resolve_import_table(&dll_name, lookup_rva, iat_rva, true, entry_is_va)?;
            }
        }

        let exc_dir = get_dir(DIR_EXCEPTION);
        if exc_dir.rva != 0 && exc_dir.size >= 12 {
            if u64::from(exc_dir.rva) + u64::from(exc_dir.size) > u64::from(size_of_image) {
                return Err("exception (.pdata) directory out of bounds".to_owned());
            }
            image.exception_entry_count = (exc_dir.size / 12) as usize;
        }

        #[cfg(target_arch = "x86_64")]
        if !pending_stubs.is_empty() {
            let raw_sz = pending_stubs.len() * STUB_SLOT_SIZE;
            let page_sz = (raw_sz + 4095) & !4095;
            let stub_mem = unsafe {
                libc::mmap(
                    ptr::null_mut(),
                    page_sz,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                    -1,
                    0,
                )
            };
            if stub_mem != libc::MAP_FAILED {
                image.stub_page = stub_mem.cast::<u8>();
                image.stub_page_size = page_sz;
                let state = Box::new(StubTableState {
                    image_base: mapped_base_u64,
                    image_size: image.image_size as u64,
                    entries: Mutex::new(image.unresolved_imports.clone()),
                });
                image.stub_state = Box::into_raw(state);
                let helper = krait_record_missing_import_call as *const () as usize;
                for &(iat_off, slot) in &pending_stubs {
                    unsafe {
                        let slot_ptr = image.stub_page.add((slot as usize) * STUB_SLOT_SIZE);
                        emit_ms_abi_stub(slot_ptr, image.stub_state.cast::<c_void>(), slot, helper);
                        let ptr_val = slot_ptr as u64;
                        ptr::copy_nonoverlapping(
                            ptr_val.to_le_bytes().as_ptr(),
                            image.mapped_base.add(iat_off as usize),
                            8,
                        );
                    }
                }
                if unsafe {
                    libc::mprotect(
                        image.stub_page.cast::<c_void>(),
                        image.stub_page_size,
                        libc::PROT_READ | libc::PROT_EXEC,
                    )
                } != 0
                {
                    let fallback = missing_import_stub as *const () as u64;
                    for &(iat_off, _) in &pending_stubs {
                        unsafe {
                            ptr::copy_nonoverlapping(
                                fallback.to_le_bytes().as_ptr(),
                                image.mapped_base.add(iat_off as usize),
                                8,
                            );
                        }
                    }
                    unsafe {
                        libc::munmap(image.stub_page.cast::<c_void>(), image.stub_page_size);
                        drop(Box::from_raw(image.stub_state));
                    }
                    image.stub_page = ptr::null_mut();
                    image.stub_page_size = 0;
                    image.stub_state = ptr::null_mut();
                }
            }
        }

        let is_in_exec_section = |rva: u64| -> bool {
            for s in &sections {
                let span = u64::from(s.virtual_size.max(s.raw_size));
                if span > 0
                    && (s.characteristics & SCN_MEM_EXECUTE) != 0
                    && rva >= u64::from(s.virtual_address)
                    && rva < u64::from(s.virtual_address) + span
                {
                    return true;
                }
            }
            false
        };

        let tls_dir = get_dir(DIR_TLS);
        if tls_dir.rva != 0 {
            if tls_dir.size < 40
                || u64::from(tls_dir.rva) + u64::from(tls_dir.size) > u64::from(size_of_image)
            {
                return Err("TLS directory out of bounds".to_owned());
            }
            let cb_array_va = unsafe { read_u64_ptr(image.mapped_base, tls_dir.rva as usize + 24) };
            let img_lo = mapped_base_u64;
            let img_hi = img_lo.saturating_add(size_of_image as u64);
            if cb_array_va != 0 {
                if cb_array_va < img_lo || cb_array_va >= img_hi || (img_hi - cb_array_va) < 8 {
                    return Err("TLS callback array out of bounds".to_owned());
                }
                let max_cbs = 64u64.min((img_hi - cb_array_va) / 8);
                for i in 0..max_cbs {
                    let fn_va =
                        unsafe { read_u64_ptr((cb_array_va + i * 8) as usize as *const u8, 0) };
                    if fn_va == 0 {
                        break;
                    }
                    if fn_va < img_lo || fn_va >= img_hi {
                        return Err("TLS callback pointer out of bounds".to_owned());
                    }
                    let fn_rva = fn_va - img_lo;
                    if !is_in_exec_section(fn_rva) {
                        return Err(
                            "TLS callback pointer is not within an executable section".to_owned()
                        );
                    }
                    image.tls_callbacks.push(fn_va);
                }
            }
        }

        let sys_page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        let page_size = if sys_page_size > 0 {
            sys_page_size as usize
        } else {
            4096
        };
        let page_count = size_of_image_usize.div_ceil(page_size);
        let mut page_prots = vec![libc::PROT_NONE; page_count];
        let header_pages = page_count.min((size_of_headers as usize).div_ceil(page_size));
        for p in page_prots.iter_mut().take(header_pages) {
            *p = libc::PROT_READ;
        }
        for s in &sections {
            let span = u64::from(s.virtual_size.max(s.raw_size));
            if span == 0 {
                continue;
            }
            let mut prot = 0;
            if (s.characteristics & SCN_MEM_READ) != 0 {
                prot |= libc::PROT_READ;
            }
            if (s.characteristics & SCN_MEM_WRITE) != 0 {
                prot |= libc::PROT_WRITE;
            }
            if (s.characteristics & SCN_MEM_EXECUTE) != 0 {
                prot |= libc::PROT_EXEC;
            }
            if prot == 0 {
                prot = libc::PROT_READ;
            }
            if (prot & libc::PROT_WRITE) != 0 && (prot & libc::PROT_EXEC) != 0 {
                return Err(
                    "PE section requests simultaneous write and execute permissions".to_owned(),
                );
            }
            let first_page = (s.virtual_address as usize) / page_size;
            let end_off = size_of_image_usize.min((u64::from(s.virtual_address) + span) as usize);
            let last_page = page_count.min(end_off.div_ceil(page_size));
            for slot in page_prots.iter_mut().take(last_page).skip(first_page) {
                let merged = *slot | prot;
                if (merged & libc::PROT_WRITE) != 0 && (merged & libc::PROT_EXEC) != 0 {
                    return Err(
                        "PE sections merge write and execute permissions on the same page"
                            .to_owned(),
                    );
                }
                *slot = merged;
            }
        }

        let mut p = 0usize;
        while p < page_count {
            let run_prot = page_prots[p];
            let mut q = p + 1;
            while q < page_count && page_prots[q] == run_prot {
                q += 1;
            }
            let rc = unsafe {
                libc::mprotect(
                    image.mapped_base.add(p * page_size).cast::<c_void>(),
                    (q - p) * page_size,
                    run_prot,
                )
            };
            if rc != 0 {
                return Err("mprotect failed for PE section pages".to_owned());
            }
            p = q;
        }

        Ok(image)
    }

    pub fn execute(image: &LoadedPe) -> i32 {
        if image.mapped_base.is_null()
            || image.entry_point_rva == 0
            || (image.entry_point_rva as usize) >= image.image_size
        {
            return -1;
        }
        for &cb_va in &image.tls_callbacks {
            let cb: unsafe extern "win64" fn(*mut c_void, u32, *mut c_void) =
                unsafe { std::mem::transmute(cb_va as usize) };
            unsafe { cb(image.mapped_base.cast::<c_void>(), 1, ptr::null_mut()) };
        }
        let entry: unsafe extern "win64" fn() -> i32 = unsafe {
            std::mem::transmute(image.mapped_base.add(image.entry_point_rva as usize) as usize)
        };
        unsafe { entry() }
    }

    pub fn sync_unresolved_stats(image: &mut LoadedPe) {
        if image.stub_state.is_null() {
            return;
        }
        let state = unsafe { &*image.stub_state };
        let guard = match state.entries.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        image.unresolved_imports = guard.clone();
    }

    pub fn write_import_report(image: &mut LoadedPe, output_path: &str) -> bool {
        Self::sync_unresolved_stats(image);
        let mut out = String::new();
        let _ = writeln!(out, "{{");
        let _ = writeln!(out, "  \"subsystem\": {},", image.subsystem);
        let _ = writeln!(
            out,
            "  \"resolved_count\": {},",
            image.resolved_import_count
        );
        let _ = writeln!(
            out,
            "  \"delay_import_count\": {},",
            image.delay_import_count
        );
        let _ = writeln!(
            out,
            "  \"exception_entry_count\": {},",
            image.exception_entry_count
        );
        let _ = write!(out, "  \"unresolved\": [");
        for (i, u) in image.unresolved_imports.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(
                out,
                "{{\"dll\": \"{}\", \"symbol\": \"{}\", \"call_count\": {}, \"first_caller_rva\": {}}}",
                json_escape(&u.dll),
                json_escape(&u.symbol),
                u.call_count,
                u.first_caller_rva
            );
        }
        out.push_str("]\n}\n");
        fs::write(output_path, out).is_ok()
    }

    pub fn log_missing_import_summary(image: &mut LoadedPe) {
        Self::sync_unresolved_stats(image);
        let mut called = 0usize;
        for u in &image.unresolved_imports {
            if u.call_count > 0 {
                called += 1;
                eprintln!(
                    "[krait:loader] missing import called: {}::{} count={} first_caller_rva=0x{:x}",
                    u.dll, u.symbol, u.call_count, u.first_caller_rva
                );
            }
        }
        if called > 0 {
            eprintln!(
                "[krait:loader] total missing imports invoked: {} / {}",
                called,
                image.unresolved_imports.len()
            );
        }
    }
}
