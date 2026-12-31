// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::c_void;
use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::ptr;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

use krait_abi::{
    KRAIT_MEM_COMMIT, KRAIT_MEM_GRAPHICS, KRAIT_MEM_RELEASE, KRAIT_MEM_RESERVE,
    KRAIT_PAGE_READWRITE,
};
use krait_pe_loader::{
    format_crash_report, install_crash_handler, register_core_symbols, set_crash_image_range,
    CrashContext, LoadedPe, PeLoader, SymbolTable, UnresolvedImport,
};
use krait_telemetry::{PIXBeginEvent, PIXEndEvent};
use krait_xmem::{XMemVirtualAlloc, XMemVirtualFree};

fn write_u16(buf: &mut [u8], off: usize, val: u16) {
    buf[off..off + 2].copy_from_slice(&val.to_le_bytes());
}

fn write_u32(buf: &mut [u8], off: usize, val: u32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

fn write_u64(buf: &mut [u8], off: usize, val: u64) {
    buf[off..off + 8].copy_from_slice(&val.to_le_bytes());
}

fn write_bytes(buf: &mut [u8], off: usize, src: &[u8]) {
    buf[off..off + src.len()].copy_from_slice(src);
}

fn build_synthetic_pe_with_tls_and_missing_import() -> Vec<u8> {
    const IMAGE_BASE: u64 = 0x1_4000_0000;
    const TEXT_RVA: u32 = 0x1000;
    const DATA_RVA: u32 = 0x2000;
    const RELOC_RVA: u32 = 0x3000;
    const IMAGE_SIZE: usize = 0x4000;

    let mut pe = vec![0u8; IMAGE_SIZE];
    pe[0] = b'M';
    pe[1] = b'Z';
    write_u32(&mut pe, 0x3C, 0x40);
    let pe_off = 0x40usize;
    write_bytes(&mut pe, pe_off, b"PE\0\0");

    let coff = pe_off + 4;
    write_u16(&mut pe, coff, 0x8664);
    write_u16(&mut pe, coff + 2, 3);
    write_u16(&mut pe, coff + 16, 240);

    let opt = coff + 20;
    write_u16(&mut pe, opt, 0x020B);
    write_u32(&mut pe, opt + 16, TEXT_RVA);
    write_u64(&mut pe, opt + 24, IMAGE_BASE);
    write_u32(&mut pe, opt + 56, IMAGE_SIZE as u32);
    write_u32(&mut pe, opt + 60, 0x400);
    write_u16(&mut pe, opt + 68, 14);
    write_u32(&mut pe, opt + 108, 16);

    write_u32(&mut pe, opt + 112 + 8, DATA_RVA);
    write_u32(&mut pe, opt + 112 + 12, 40);
    write_u32(&mut pe, opt + 112 + 5 * 8, RELOC_RVA);
    write_u32(&mut pe, opt + 112 + 5 * 8 + 4, 12);
    write_u32(&mut pe, opt + 112 + 9 * 8, DATA_RVA + 0x100);
    write_u32(&mut pe, opt + 112 + 9 * 8 + 4, 40);

    let write_sec = |pe: &mut [u8], idx: usize, name: &[u8], rva: u32, sz: u32, ch: u32| {
        let s = opt + 240 + idx * 40;
        write_bytes(pe, s, name);
        write_u32(pe, s + 8, sz);
        write_u32(pe, s + 12, rva);
        write_u32(pe, s + 16, sz);
        write_u32(pe, s + 20, rva);
        write_u32(pe, s + 36, ch);
    };
    write_sec(&mut pe, 0, b".text", TEXT_RVA, 0x1000, 0x6000_0020);
    write_sec(&mut pe, 1, b".rdata", DATA_RVA, 0x1000, 0xC000_0040);
    write_sec(&mut pe, 2, b".reloc", RELOC_RVA, 0x1000, 0x4000_0040);

    let d = DATA_RVA as usize;
    write_u32(&mut pe, d, DATA_RVA + 0x40);
    write_u32(&mut pe, d + 12, DATA_RVA + 0x80);
    write_u32(&mut pe, d + 16, DATA_RVA + 0x50);
    write_u64(&mut pe, d + 0x40, u64::from(DATA_RVA + 0x60));
    write_u64(&mut pe, d + 0x50, u64::from(DATA_RVA + 0x60));
    write_bytes(&mut pe, d + 0x62, b"MissingStubFunc\0");
    write_bytes(&mut pe, d + 0x80, b"missing.dll\0");

    write_u64(
        &mut pe,
        d + 0x100 + 24,
        IMAGE_BASE + u64::from(DATA_RVA + 0x140),
    );
    write_u64(&mut pe, d + 0x140, IMAGE_BASE + u64::from(TEXT_RVA + 0x40));
    write_u64(&mut pe, d + 0x148, 0);

    let r = RELOC_RVA as usize;
    write_u32(&mut pe, r, DATA_RVA);
    write_u32(&mut pe, r + 4, 12);
    write_u16(&mut pe, r + 8, (10u16 << 12) | 0x118);
    write_u16(&mut pe, r + 10, (10u16 << 12) | 0x140);

    let mut p = TEXT_RVA as usize;
    for b in [0xF3u8, 0x0F, 0x1E, 0xFA, 0x48, 0x83, 0xEC, 0x28] {
        pe[p] = b;
        p += 1;
    }
    let emit_call_rip = |pe: &mut [u8], p: &mut usize, target_rva: u32| {
        pe[*p] = 0xFF;
        pe[*p + 1] = 0x15;
        *p += 2;
        let disp = target_rva as i32 - (*p as i32 + 4);
        write_bytes(pe, *p, &disp.to_le_bytes());
        *p += 4;
    };
    emit_call_rip(&mut pe, &mut p, DATA_RVA + 0x50);
    emit_call_rip(&mut pe, &mut p, DATA_RVA + 0x50);
    pe[p] = 0x8B;
    pe[p + 1] = 0x05;
    p += 2;
    let flag_disp = (DATA_RVA + 0x200) as i32 - (p as i32 + 4);
    write_bytes(&mut pe, p, &flag_disp.to_le_bytes());
    p += 4;
    for b in [0x48u8, 0x83, 0xC4, 0x28, 0xC3] {
        pe[p] = b;
        p += 1;
    }

    let mut t = (TEXT_RVA + 0x40) as usize;
    for b in [0xF3u8, 0x0F, 0x1E, 0xFA, 0xC7, 0x05] {
        pe[t] = b;
        t += 1;
    }
    let tls_flag_disp = (DATA_RVA + 0x200) as i32 - (t as i32 + 8);
    write_bytes(&mut pe, t, &tls_flag_disp.to_le_bytes());
    t += 4;
    write_u32(&mut pe, t, 0x77);
    t += 4;
    pe[t] = 0xC3;

    pe
}

fn get_map_perm(addr: usize) -> String {
    let maps = fs::read_to_string("/proc/self/maps").expect("read /proc/self/maps");
    for line in maps.lines() {
        let mut parts = line.split_whitespace();
        let (Some(range), Some(perms)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Some((lo_s, hi_s)) = range.split_once('-') else {
            continue;
        };
        let (Ok(lo), Ok(hi)) = (
            usize::from_str_radix(lo_s, 16),
            usize::from_str_radix(hi_s, 16),
        ) else {
            continue;
        };
        if addr >= lo && addr < hi {
            return perms.chars().take(3).collect();
        }
    }
    String::new()
}

#[test]
fn pe_loader_tls_missing_import_delay_aliases_and_hardening() {
    let pe_bytes = build_synthetic_pe_with_tls_and_missing_import();
    let symbols = SymbolTable::new();
    let mut image = PeLoader::load_buffer(&pe_bytes, &symbols).expect("load synthetic PE");
    assert_eq!(image.tls_callbacks.len(), 1);
    assert_eq!(image.unresolved_imports.len(), 1);

    let rc = PeLoader::execute(&image);
    assert_eq!(rc, 0x77);

    let report_path = std::env::temp_dir().join(format!(
        "krait_pe_loader_rs_report_{}.json",
        std::process::id()
    ));
    let report_str = report_path.to_str().unwrap();
    assert!(PeLoader::write_import_report(&mut image, report_str));
    assert_eq!(image.unresolved_imports[0].call_count, 2);
    assert!(
        image.unresolved_imports[0].first_caller_rva > 0x1000
            && image.unresolved_imports[0].first_caller_rva < 0x1040
    );
    let json = fs::read_to_string(&report_path).unwrap();
    assert!(json.contains("\"call_count\": 2"));
    assert!(json.contains("\"first_caller_rva\":"));
    let _ = fs::remove_file(&report_path);

    // Crash report formatter with registers, UMA region, PIX breadcrumbs, and backtrace.
    set_crash_image_range(image.mapped_base as u64, image.image_size as u64);
    unsafe {
        let mem = XMemVirtualAlloc(
            ptr::null_mut(),
            65536,
            KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
            KRAIT_PAGE_READWRITE,
        );
        assert!(!mem.is_null());

        PIXBeginEvent(ptr::null_mut(), 0xFF00_00FF, c"LoaderTest".as_ptr());
        let ctx = CrashContext {
            signal_number: libc::SIGSEGV,
            fault_va: mem as u64 + 64,
            instruction_ptr: image.mapped_base as u64 + 0x1000,
            rsp: 0x1000,
            rbp: 0x2000,
            rax: 0x33,
            rcx: 0,
            rdx: 0,
            backtrace_addrs: vec![image.mapped_base as u64 + 0x1010],
        };
        let report = format_crash_report(&ctx);
        PIXEndEvent(ptr::null_mut());
        assert!(report.contains("regs: rsp=0x1000"));
        assert!(report.contains("uma_region=base:"));
        assert!(report.contains("pix_breadcrumb=LoaderTest"));
        assert!(report.contains("<pe_image>+0x1010"));

        PIXBeginEvent(ptr::null_mut(), 0xFF00_00FF, c"ShadowPass".as_ptr());
        let shadow_ctx = CrashContext {
            signal_number: libc::SIGSEGV,
            fault_va: mem as u64 + 128,
            instruction_ptr: 0x401000,
            ..CrashContext::default()
        };
        let shadow_report = format_crash_report(&shadow_ctx);
        PIXEndEvent(ptr::null_mut());
        XMemVirtualFree(mem, 0, KRAIT_MEM_RELEASE);
        assert!(shadow_report.contains("uma_region=base:"));
        assert!(shadow_report.contains("pix_breadcrumb=ShadowPass"));
    }

    // Console DLL aliases and GameCore API-set fallback.
    let mut alias_syms = SymbolTable::new();
    let mut dummy_d3d = 1i32;
    let mut dummy_xa = 2i32;
    let mut dummy_kx = 3i32;
    let mut dummy_xm = 4i32;
    alias_syms.register_named(
        "d3d12_xs.dll",
        "D3D12XboxCreateDevice",
        (&mut dummy_d3d as *mut i32).cast::<c_void>(),
    );
    alias_syms.register_named(
        "xaudio2_9.dll",
        "XAudio2Create",
        (&mut dummy_xa as *mut i32).cast::<c_void>(),
    );
    alias_syms.register_named(
        "kernelx.dll",
        "KraitQueryPerformanceCounter",
        (&mut dummy_kx as *mut i32).cast::<c_void>(),
    );
    alias_syms.register_named(
        "xmem.dll",
        "XMemVirtualAlloc",
        (&mut dummy_xm as *mut i32).cast::<c_void>(),
    );
    alias_syms.register_alias("d3d12_x.dll", "d3d12_xs.dll");
    alias_syms.register_alias("xaudio2_x.dll", "xaudio2_9.dll");
    assert_eq!(
        alias_syms.lookup_named("d3d12_x.dll", "D3D12XboxCreateDevice"),
        (&mut dummy_d3d as *mut i32).cast::<c_void>()
    );
    assert_eq!(
        alias_syms.lookup_named("XAUDIO2_X.DLL", "XAudio2Create"),
        (&mut dummy_xa as *mut i32).cast::<c_void>()
    );
    assert_eq!(
        alias_syms.lookup_named("api-ms-win-core-memory-l1-1-0.dll", "XMemVirtualAlloc"),
        (&mut dummy_xm as *mut i32).cast::<c_void>()
    );
    assert_eq!(
        alias_syms.lookup_named(
            "api-ms-win-core-profile-l1-1-0.dll",
            "KraitQueryPerformanceCounter"
        ),
        (&mut dummy_kx as *mut i32).cast::<c_void>()
    );

    // Core symbol registration covers all 11 DLLs, ordinal #42, and all 14 aliases.
    let mut core_syms = SymbolTable::new();
    register_core_symbols(&mut core_syms);
    for (dll, sym) in [
        ("kernelx.dll", "XSystemGetDeviceType"),
        ("xmem.dll", "KraitVirtualAlloc"),
        ("etwplus.dll", "EtwEventRegister"),
        ("pixevt.dll", "PIXBeginEvent"),
        ("xgameruntime.dll", "XGameRuntimeInitialize"),
        ("XCurl.dll", "KraitCurlGlobalInit"),
        ("gameinput.dll", "GameInputCreate"),
        ("xg_xs.dll", "XGGetFormatInfo"),
        ("d3d12_xs.dll", "D3D12XboxCreateDevice"),
        ("dstorage_xs.dll", "DStorageGetFactory"),
        ("xaudio2_9.dll", "XAudio2Create"),
        ("d3d12_x.dll", "D3D12XboxCreateDevice"),
        ("d3d12.dll", "D3D12XboxCreateDevice"),
        ("xg_x.dll", "XGGetFormatInfo"),
        ("xg.dll", "XGGetFormatInfo"),
        ("dstorage_x.dll", "DStorageGetFactory"),
        ("dstorage.dll", "DStorageGetFactory"),
        ("dstoragecore.dll", "DStorageGetFactory"),
        ("xaudio2_x.dll", "XAudio2Create"),
        ("xaudio2_9redist.dll", "XAudio2Create"),
        ("xaudio2_8.dll", "XAudio2Create"),
        ("winpixeventruntime.dll", "PIXBeginEvent"),
        ("gameinputredist.dll", "GameInputCreate"),
        ("kernelbase.dll", "KraitQueryPerformanceCounter"),
        ("kernel32.dll", "KraitQueryPerformanceCounter"),
    ] {
        assert!(
            !core_syms.lookup_named(dll, sym).is_null(),
            "missing core symbol {dll}::{sym}"
        );
    }
    assert!(!core_syms.lookup_ordinal("kernelx.dll", 42).is_null());
    assert_eq!(
        core_syms.lookup_named("kernelx.dll", "XSystemGetDeviceType"),
        krait_kernelx::XSystemGetDeviceType as *const () as *mut c_void
    );

    // Delay-load imports (RVA-based) + .pdata exception directory.
    let mut delay_pe = build_synthetic_pe_with_tls_and_missing_import();
    const DATA_RVA: u32 = 0x2000;
    const TEXT_RVA: u32 = 0x1000;
    const OPT_OFF: usize = 0x40 + 4 + 20;
    write_u32(&mut delay_pe, OPT_OFF + 112 + 3 * 8, DATA_RVA + 0x300);
    write_u32(&mut delay_pe, OPT_OFF + 112 + 3 * 8 + 4, 12);
    let d = DATA_RVA as usize;
    write_u32(&mut delay_pe, d + 0x300, TEXT_RVA);
    write_u32(&mut delay_pe, d + 0x304, TEXT_RVA + 0x20);
    write_u32(&mut delay_pe, d + 0x308, DATA_RVA + 0x320);

    write_u32(&mut delay_pe, OPT_OFF + 112 + 13 * 8, DATA_RVA + 0x400);
    write_u32(&mut delay_pe, OPT_OFF + 112 + 13 * 8 + 4, 64);
    write_u32(&mut delay_pe, d + 0x400, 1);
    write_u32(&mut delay_pe, d + 0x400 + 4, DATA_RVA + 0x480);
    write_u32(&mut delay_pe, d + 0x400 + 12, DATA_RVA + 0x460);
    write_u32(&mut delay_pe, d + 0x400 + 16, DATA_RVA + 0x440);
    write_u64(&mut delay_pe, d + 0x440, u64::from(DATA_RVA + 0x4B0));
    write_u64(&mut delay_pe, d + 0x448, u64::from(DATA_RVA + 0x4D0));
    write_u64(&mut delay_pe, d + 0x460, u64::from(DATA_RVA + 0x4B0));
    write_u64(&mut delay_pe, d + 0x468, u64::from(DATA_RVA + 0x4D0));
    write_bytes(
        &mut delay_pe,
        d + 0x480,
        b"api-ms-win-core-profile-l1-1-0.dll\0",
    );
    write_bytes(&mut delay_pe, d + 0x4B2, b"KraitQueryPerformanceCounter\0");
    write_bytes(&mut delay_pe, d + 0x4D2, b"MissingDelayFunc\0");

    let mut delay_img = PeLoader::load_buffer(&delay_pe, &alias_syms).expect("load delay PE");
    assert_eq!(delay_img.delay_import_count, 1);
    assert_eq!(delay_img.exception_entry_count, 1);
    assert_eq!(delay_img.unresolved_imports.len(), 2);
    let delay_report = std::env::temp_dir().join(format!(
        "krait_pe_loader_rs_delay_{}.json",
        std::process::id()
    ));
    assert!(PeLoader::write_import_report(
        &mut delay_img,
        delay_report.to_str().unwrap()
    ));
    let delay_json = fs::read_to_string(&delay_report).unwrap();
    assert!(delay_json.contains("\"delay_import_count\": 1"));
    assert!(delay_json.contains("\"exception_entry_count\": 1"));
    let _ = fs::remove_file(&delay_report);

    // Empty LoadedPe execute returns -1.
    let empty_img = LoadedPe::default();
    assert_eq!(PeLoader::execute(&empty_img), -1);

    // Reject OOB .bss section.
    {
        let mut bad = build_synthetic_pe_with_tls_and_missing_import();
        let sec0 = OPT_OFF + 240;
        write_u32(&mut bad, sec0 + 40 * 2 + 8, 0x5000);
        write_u32(&mut bad, sec0 + 40 * 2 + 12, 0x3000);
        write_u32(&mut bad, sec0 + 40 * 2 + 16, 0);
        assert!(PeLoader::load_buffer(&bad, &symbols).is_err());
    }

    // Reject entry_point_rva == 0 or >= size_of_image.
    {
        let mut bad = build_synthetic_pe_with_tls_and_missing_import();
        write_u32(&mut bad, OPT_OFF + 16, 0);
        assert!(PeLoader::load_buffer(&bad, &symbols).is_err());
        write_u32(&mut bad, OPT_OFF + 16, 0x4000);
        assert!(PeLoader::load_buffer(&bad, &symbols).is_err());
    }

    // Reject TLS callback array wraparound and OOB TLS directory.
    {
        let mut bad = build_synthetic_pe_with_tls_and_missing_import();
        write_u64(&mut bad, 0x2000 + 0x100 + 24, 0xFFFF_FFFF_FFFF_FFFC);
        write_u32(&mut bad, 0x3000 + 4, 8);
        write_u32(&mut bad, OPT_OFF + 112 + 5 * 8 + 4, 8);
        assert!(PeLoader::load_buffer(&bad, &symbols).is_err());

        let mut bad_dir = build_synthetic_pe_with_tls_and_missing_import();
        write_u32(&mut bad_dir, OPT_OFF + 112 + 9 * 8, 0x3FF0);
        write_u32(&mut bad_dir, OPT_OFF + 112 + 9 * 8 + 4, 40);
        assert!(PeLoader::load_buffer(&bad_dir, &symbols).is_err());
    }

    // Reject stripped relocations on relocated image and unknown reloc type.
    {
        let mut stripped = build_synthetic_pe_with_tls_and_missing_import();
        write_u16(&mut stripped, 0x40 + 4 + 18, 0x0001);
        write_u64(&mut stripped, OPT_OFF + 24, 0x7FFF_0000_0000);
        assert!(PeLoader::load_buffer(&stripped, &symbols).is_err());

        let mut bad_reloc = build_synthetic_pe_with_tls_and_missing_import();
        write_u64(&mut bad_reloc, OPT_OFF + 24, 0x7FFF_0000_0000);
        write_u16(&mut bad_reloc, 0x3000 + 8, (9u16 << 12) | 0x10);
        assert!(PeLoader::load_buffer(&bad_reloc, &symbols).is_err());
    }

    // Reject iat_rva == 0 and upper bits set in import-by-name thunk.
    {
        let mut bad_iat = build_synthetic_pe_with_tls_and_missing_import();
        write_u32(&mut bad_iat, 0x2000 + 16, 0);
        assert!(PeLoader::load_buffer(&bad_iat, &symbols).is_err());

        let mut bad_ibn = build_synthetic_pe_with_tls_and_missing_import();
        write_u64(&mut bad_ibn, 0x2000 + 0x40, (1u64 << 33) | (0x2000 + 0x60));
        assert!(PeLoader::load_buffer(&bad_ibn, &symbols).is_err());
    }

    // json_escape handles control characters in write_import_report.
    {
        let mut esc_img = LoadedPe::default();
        esc_img.unresolved_imports.push(UnresolvedImport {
            dll: "bad\ndll".to_owned(),
            symbol: "sym\x01name".to_owned(),
            call_count: 0,
            first_caller_rva: 0,
        });
        let esc_path = std::env::temp_dir().join(format!(
            "krait_pe_loader_rs_esc_{}.json",
            std::process::id()
        ));
        assert!(PeLoader::write_import_report(
            &mut esc_img,
            esc_path.to_str().unwrap()
        ));
        let esc_json = fs::read_to_string(&esc_path).unwrap();
        assert!(esc_json.contains("bad\\ndll"));
        assert!(esc_json.contains("sym\\u0001name"));
        let _ = fs::remove_file(&esc_path);
    }

    // Idempotent install_crash_handler and wraparound-safe format_crash_report.
    install_crash_handler();
    install_crash_handler();
    set_crash_image_range(u64::MAX - 0x10, 0x100);
    let wrap_ctx = CrashContext {
        signal_number: libc::SIGSEGV,
        backtrace_addrs: vec![0x10],
        ..CrashContext::default()
    };
    assert!(!format_crash_report(&wrap_ctx).contains("<pe_image>"));

    // Reject num_sections == 0.
    {
        let mut bad = build_synthetic_pe_with_tls_and_missing_import();
        write_u16(&mut bad, 0x40 + 4 + 2, 0);
        assert!(PeLoader::load_buffer(&bad, &symbols).is_err());
    }

    // Reject non-executable and OOB TLS callback targets.
    {
        let mut bad_nonexec = build_synthetic_pe_with_tls_and_missing_import();
        write_u64(&mut bad_nonexec, 0x2000 + 0x140, 0x1_4000_0000 + 0x2200);
        assert!(PeLoader::load_buffer(&bad_nonexec, &symbols).is_err());

        let mut bad_oob = build_synthetic_pe_with_tls_and_missing_import();
        write_u64(&mut bad_oob, 0x2000 + 0x140, 0x1_4000_0000 + 0x5000);
        assert!(PeLoader::load_buffer(&bad_oob, &symbols).is_err());
    }

    // Reject W|X section and merged W+X page.
    {
        let mut bad_wx = build_synthetic_pe_with_tls_and_missing_import();
        let sec0 = OPT_OFF + 240;
        write_u32(&mut bad_wx, sec0 + 36, 0xE000_0020);
        assert!(PeLoader::load_buffer(&bad_wx, &symbols).is_err());

        let mut bad_merge = build_synthetic_pe_with_tls_and_missing_import();
        write_u32(&mut bad_merge, sec0 + 40 * 2 + 8, 0x100);
        write_u32(&mut bad_merge, sec0 + 40 * 2 + 12, 0x1800);
        write_u32(&mut bad_merge, sec0 + 40 * 2 + 16, 0x100);
        write_u32(&mut bad_merge, sec0 + 40 * 2 + 20, 0x3000);
        write_u32(&mut bad_merge, sec0 + 40 * 2 + 36, 0xC000_0040);
        assert!(PeLoader::load_buffer(&bad_merge, &symbols).is_err());
    }

    // Verify PE header (r--), .text (r-x), gap (---), and .data (rw-) protections.
    {
        let mut pe = vec![0u8; 0x4000];
        pe[0] = b'M';
        pe[1] = b'Z';
        write_u32(&mut pe, 0x3C, 0x40);
        write_bytes(&mut pe, 0x40, b"PE\0\0");
        let coff = 0x44;
        write_u16(&mut pe, coff, 0x8664);
        write_u16(&mut pe, coff + 2, 2);
        write_u16(&mut pe, coff + 16, 240);
        let opt = coff + 20;
        write_u16(&mut pe, opt, 0x020B);
        write_u32(&mut pe, opt + 16, 0x1000);
        write_u64(&mut pe, opt + 24, 0x1_4000_0000);
        write_u32(&mut pe, opt + 56, 0x4000);
        write_u32(&mut pe, opt + 60, 0x400);
        write_u16(&mut pe, opt + 68, 14);
        write_u32(&mut pe, opt + 108, 16);
        let wsec = |pe: &mut [u8], idx: usize, name: &[u8], rva: u32, sz: u32, ch: u32| {
            let s = opt + 240 + idx * 40;
            write_bytes(pe, s, name);
            write_u32(pe, s + 8, sz);
            write_u32(pe, s + 12, rva);
            write_u32(pe, s + 16, sz);
            write_u32(pe, s + 20, rva);
            write_u32(pe, s + 36, ch);
        };
        wsec(&mut pe, 0, b".text", 0x1000, 0x1000, 0x6000_0020);
        wsec(&mut pe, 1, b".data", 0x3000, 0x1000, 0xC000_0040);
        pe[0x1000] = 0xC3;

        let prot_img = PeLoader::load_buffer(&pe, &symbols).expect("load prot PE");
        let base = prot_img.mapped_base as usize;
        assert_eq!(get_map_perm(base), "r--");
        assert_eq!(get_map_perm(base + 0x1000), "r-x");
        assert_eq!(get_map_perm(base + 0x2000), "---");
        assert_eq!(get_map_perm(base + 0x3000), "rw-");
    }

    // Legacy VA delay-import (grAttrs = 0) rejects mismatched preferred-base VA when relocated.
    {
        let mut va_pe = build_synthetic_pe_with_tls_and_missing_import();
        write_u64(&mut va_pe, OPT_OFF + 24, 0x7FFF_0000_0000);
        write_u32(&mut va_pe, OPT_OFF + 112 + 13 * 8, DATA_RVA + 0x400);
        write_u32(&mut va_pe, OPT_OFF + 112 + 13 * 8 + 4, 64);
        write_u32(&mut va_pe, d + 0x400, 0);
        write_u32(&mut va_pe, d + 0x400 + 4, 0x4000_2480);
        write_u32(&mut va_pe, d + 0x400 + 12, 0x4000_2460);
        write_u32(&mut va_pe, d + 0x400 + 16, 0x4000_2440);
        assert!(PeLoader::load_buffer(&va_pe, &alias_syms).is_err());
    }
}

static REC_COUNT: AtomicI32 = AtomicI32::new(0);
static GUARD_PAGE: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn recover_sigsegv(
    _sig: libc::c_int,
    info: *mut libc::siginfo_t,
    _uctx: *mut c_void,
) {
    let addr = if !info.is_null() {
        (*info).si_addr() as usize
    } else {
        0
    };
    let page = GUARD_PAGE.load(Ordering::Acquire);
    if page != 0 && addr >= page && addr < page + 4096 {
        libc::mprotect(
            page as *mut c_void,
            4096,
            libc::PROT_READ | libc::PROT_WRITE,
        );
        REC_COUNT.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let mut dfl: libc::sigaction = std::mem::MaybeUninit::zeroed().assume_init();
    dfl.sa_sigaction = libc::SIG_DFL;
    libc::sigemptyset(&mut dfl.sa_mask);
    libc::sigaction(libc::SIGSEGV, &dfl, ptr::null_mut());
}

#[test]
fn crash_handler_child_entrypoint() {
    let Ok(mode) = std::env::var("KRAIT_CRASH_CHILD_MODE") else {
        return;
    };
    match mode.as_str() {
        "recover" => unsafe {
            let page = libc::mmap(
                ptr::null_mut(),
                4096,
                libc::PROT_READ,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            );
            assert_ne!(page, libc::MAP_FAILED);
            GUARD_PAGE.store(page as usize, Ordering::Release);
            let mut rec: libc::sigaction = std::mem::MaybeUninit::zeroed().assume_init();
            rec.sa_flags = libc::SA_SIGINFO | libc::SA_NODEFER;
            libc::sigemptyset(&mut rec.sa_mask);
            rec.sa_sigaction = recover_sigsegv as *const () as usize;
            libc::sigaction(libc::SIGSEGV, &rec, ptr::null_mut());
            install_crash_handler();

            let p_addr = page as usize;
            let t1 = std::thread::spawn(move || {
                ptr::write_volatile(p_addr as *mut u8, 1);
            });
            let t2 = std::thread::spawn(move || {
                ptr::write_volatile((p_addr + 1) as *mut u8, 2);
            });
            t1.join().unwrap();
            t2.join().unwrap();
            assert!(REC_COUNT.load(Ordering::Relaxed) >= 1);
            assert_eq!(ptr::read_volatile(p_addr as *const u8), 1);
            assert_eq!(ptr::read_volatile((p_addr + 1) as *const u8), 2);
        },
        "fatal" => unsafe {
            install_crash_handler();
            let bad: *mut i32 = ptr::null_mut();
            ptr::write_volatile(bad, 1);
            std::process::exit(92);
        },
        other => panic!("unknown crash child mode: {other}"),
    }
}

#[test]
fn crash_handler_chains_recoverable_and_reports_fatal() {
    let exe = std::env::current_exe().expect("current_exe");

    let rec = std::process::Command::new(&exe)
        .env("KRAIT_CRASH_CHILD_MODE", "recover")
        .args([
            "--exact",
            "crash_handler_child_entrypoint",
            "--test-threads=1",
        ])
        .output()
        .expect("spawn recover child");
    assert!(
        rec.status.success(),
        "recover child failed: {} {}",
        rec.status,
        String::from_utf8_lossy(&rec.stderr)
    );
    assert!(!String::from_utf8_lossy(&rec.stderr).contains("=== Krait Crash ==="));

    let fatal = std::process::Command::new(&exe)
        .env("KRAIT_CRASH_CHILD_MODE", "fatal")
        .args([
            "--exact",
            "crash_handler_child_entrypoint",
            "--test-threads=1",
        ])
        .output()
        .expect("spawn fatal child");
    assert_eq!(
        fatal.status.signal(),
        Some(libc::SIGSEGV),
        "expected SIGSEGV, got {:?} stderr={}",
        fatal.status,
        String::from_utf8_lossy(&fatal.stderr)
    );
    assert!(String::from_utf8_lossy(&fatal.stderr).contains("=== Krait Crash ==="));
}
