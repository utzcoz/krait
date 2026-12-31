// SPDX-License-Identifier: GPL-3.0-only

use krait_inspect::audit::{audit_game_dir, format_audit_json, format_audit_text};
use krait_inspect::manifest::{find_game_manifest, parse_game_manifest, GameManifest};
use krait_inspect::pe::{parse_pe_file, ImportSymbol, ImportedDll, PeReport};
use krait_inspect::pkg::{format_pkg_json, format_pkg_text, inspect_pkg_file};
use krait_inspect::stubgen::write_stubs;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn format_json(exe_path: &Path, report: &PeReport, manifest: Option<&GameManifest>) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!(
        "  \"path\": \"{}\",\n",
        json_escape(&exe_path.display().to_string())
    ));
    out.push_str(&format!(
        "  \"machine\": \"{}\",\n",
        json_escape(&report.machine_name)
    ));
    out.push_str(&format!("  \"machine_id\": {},\n", report.machine));
    out.push_str(&format!("  \"pe32_plus\": {},\n", report.is_pe32_plus));
    out.push_str(&format!(
        "  \"entry_point_rva\": {},\n",
        report.entry_point_rva
    ));
    out.push_str(&format!("  \"image_base\": {},\n", report.image_base));
    out.push_str(&format!("  \"subsystem\": {},\n", report.subsystem));
    out.push_str(&format!(
        "  \"subsystem_name\": \"{}\",\n",
        json_escape(&report.subsystem_name)
    ));

    if let Some(m) = manifest {
        out.push_str("  \"manifest\": {\n");
        match &m.title_id {
            Some(id) => out.push_str(&format!("    \"title_id\": \"{}\",\n", json_escape(id))),
            None => out.push_str("    \"title_id\": null,\n"),
        }
        match &m.display_name {
            Some(dn) => out.push_str(&format!("    \"display_name\": \"{}\",\n", json_escape(dn))),
            None => out.push_str("    \"display_name\": null,\n"),
        }
        match &m.square_150_logo {
            Some(v) => out.push_str(&format!(
                "    \"square_150_logo\": \"{}\",\n",
                json_escape(v)
            )),
            None => out.push_str("    \"square_150_logo\": null,\n"),
        }
        match &m.splash_screen_image {
            Some(v) => out.push_str(&format!(
                "    \"splash_screen_image\": \"{}\",\n",
                json_escape(v)
            )),
            None => out.push_str("    \"splash_screen_image\": null,\n"),
        }
        match &m.store_id {
            Some(v) => out.push_str(&format!("    \"store_id\": \"{}\",\n", json_escape(v))),
            None => out.push_str("    \"store_id\": null,\n"),
        }
        match &m.msa_app_id {
            Some(v) => out.push_str(&format!("    \"msa_app_id\": \"{}\",\n", json_escape(v))),
            None => out.push_str("    \"msa_app_id\": null,\n"),
        }
        out.push_str("    \"executables\": [");
        for (i, exe) in m.executables.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "\n      {{\"name\": \"{}\", \"target_device_family\": \"{}\", \"id\": \"{}\"}}",
                json_escape(&exe.name),
                json_escape(&exe.target_device_family),
                json_escape(&exe.id)
            ));
        }
        if !m.executables.is_empty() {
            out.push_str("\n    ");
        }
        out.push_str("]\n  },\n");
    }

    out.push_str("  \"imports\": [");
    for (i, dll) in report.imports.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "\n    {{\n      \"dll\": \"{}\",\n      \"symbols\": [",
            json_escape(&dll.name)
        ));
        for (j, sym) in dll.symbols.iter().enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            match sym {
                ImportSymbol::Named { hint, name } => {
                    out.push_str(&format!(
                        "{{\"kind\": \"named\", \"hint\": {hint}, \"name\": \"{}\"}}",
                        json_escape(name)
                    ));
                }
                ImportSymbol::Ordinal(ord) => {
                    out.push_str(&format!("{{\"kind\": \"ordinal\", \"ordinal\": {ord}}}"));
                }
            }
        }
        out.push_str("]\n    }");
    }
    if !report.imports.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("],\n");

    out.push_str("  \"delay_imports\": [");
    for (i, dll) in report.delay_imports.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "\n    {{\n      \"dll\": \"{}\",\n      \"symbols\": [",
            json_escape(&dll.name)
        ));
        for (j, sym) in dll.symbols.iter().enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            match sym {
                ImportSymbol::Named { hint, name } => {
                    out.push_str(&format!(
                        "{{\"kind\": \"named\", \"hint\": {hint}, \"name\": \"{}\"}}",
                        json_escape(name)
                    ));
                }
                ImportSymbol::Ordinal(ord) => {
                    out.push_str(&format!("{{\"kind\": \"ordinal\", \"ordinal\": {ord}}}"));
                }
            }
        }
        out.push_str("]\n    }");
    }
    if !report.delay_imports.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("],\n");

    out.push_str("  \"exports\": [");
    for (i, exp) in report.exports.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let name_json = match &exp.name {
            Some(n) => format!("\"{}\"", json_escape(n)),
            None => "null".into(),
        };
        let fwd_json = match &exp.forwarder {
            Some(f) => format!(", \"forwarder\": \"{}\"", json_escape(f)),
            None => String::new(),
        };
        out.push_str(&format!(
            "\n    {{\"ordinal\": {}, \"name\": {}, \"rva\": {}{fwd_json}}}",
            exp.ordinal, name_json, exp.rva
        ));
    }
    if !report.exports.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("]\n}\n");
    out
}

fn format_text(exe_path: &Path, report: &PeReport, manifest: Option<&GameManifest>) -> String {
    let mut out = String::new();
    out.push_str(&format!("Path:      {}\n", exe_path.display()));
    out.push_str(&format!(
        "Format:    {} ({})\n",
        if report.is_pe32_plus { "PE32+" } else { "PE32" },
        report.machine_name
    ));
    out.push_str(&format!(
        "Subsystem: {} ({})\n",
        report.subsystem_name, report.subsystem
    ));
    out.push_str(&format!(
        "Entry RVA: 0x{:x}  ImageBase: 0x{:x}\n",
        report.entry_point_rva, report.image_base
    ));
    if let Some(m) = manifest {
        out.push_str("Manifest:  MicrosoftGame.config\n");
        if let Some(id) = &m.title_id {
            out.push_str(&format!("  TitleId: {id}\n"));
        }
        if let Some(dn) = &m.display_name {
            out.push_str(&format!("  Name:    {dn}\n"));
        }
        if let Some(logo) = &m.square_150_logo {
            out.push_str(&format!("  Logo:    {logo}\n"));
        }
        if let Some(splash) = &m.splash_screen_image {
            out.push_str(&format!("  Splash:  {splash}\n"));
        }
        if let Some(sid) = &m.store_id {
            out.push_str(&format!("  StoreId: {sid}\n"));
        }
        if let Some(app_id) = &m.msa_app_id {
            out.push_str(&format!("  MSAApp:  {app_id}\n"));
        }
        for exe in &m.executables {
            out.push_str(&format!(
                "  Exec:    {} (TargetDeviceFamily={}, Id={})\n",
                exe.name, exe.target_device_family, exe.id
            ));
        }
    }
    out.push_str(&format!("Imports ({} DLLs):\n", report.imports.len()));
    for dll in report.imports.iter().chain(report.delay_imports.iter()) {
        out.push_str(&format!("  {} ({} symbols)\n", dll.name, dll.symbols.len()));
        for sym in &dll.symbols {
            match sym {
                ImportSymbol::Named { hint, name } => {
                    out.push_str(&format!("    [hint {hint}] {name}\n"));
                }
                ImportSymbol::Ordinal(ord) => {
                    out.push_str(&format!("    #{ord}\n"));
                }
            }
        }
    }
    if !report.delay_imports.is_empty() {
        out.push_str(&format!(
            "Delay Imports ({} DLLs):\n",
            report.delay_imports.len()
        ));
        for dll in &report.delay_imports {
            out.push_str(&format!("  {} ({} symbols)\n", dll.name, dll.symbols.len()));
            for sym in &dll.symbols {
                match sym {
                    ImportSymbol::Named { hint, name } => {
                        out.push_str(&format!("    [hint {hint}] {name}\n"));
                    }
                    ImportSymbol::Ordinal(ord) => {
                        out.push_str(&format!("    #{ord}\n"));
                    }
                }
            }
        }
    }
    if !report.exports.is_empty() {
        out.push_str(&format!("Exports ({} symbols):\n", report.exports.len()));
        for exp in &report.exports {
            let name = exp.name.as_deref().unwrap_or("<noname>");
            if let Some(ref fwd) = exp.forwarder {
                out.push_str(&format!(
                    "  @{} {name} -> {fwd} (0x{:x})\n",
                    exp.ordinal, exp.rva
                ));
            } else {
                out.push_str(&format!("  @{} {name} (0x{:x})\n", exp.ordinal, exp.rva));
            }
        }
    }
    out
}

fn parse_json_string(chars: &[char], idx: &mut usize) -> Option<String> {
    while *idx < chars.len() && chars[*idx].is_whitespace() {
        *idx += 1;
    }
    if chars.get(*idx) != Some(&'"') {
        return None;
    }
    *idx += 1;
    let mut s = String::new();
    while *idx < chars.len() {
        let ch = chars[*idx];
        *idx += 1;
        if ch == '"' {
            return Some(s);
        }
        if ch == '\\' && *idx < chars.len() {
            let esc = chars[*idx];
            *idx += 1;
            match esc {
                '"' => s.push('"'),
                '\\' => s.push('\\'),
                '/' => s.push('/'),
                'b' => s.push('\u{0008}'),
                'f' => s.push('\u{000C}'),
                'n' => s.push('\n'),
                'r' => s.push('\r'),
                't' => s.push('\t'),
                'u' => {
                    if *idx + 4 <= chars.len() {
                        let hex: String = chars[*idx..*idx + 4].iter().collect();
                        if let Ok(code) = u32::from_str_radix(&hex, 16) {
                            if let Some(decoded) = char::from_u32(code) {
                                s.push(decoded);
                                *idx += 4;
                                continue;
                            }
                        }
                    }
                    return None;
                }
                other => s.push(other),
            }
        } else {
            s.push(ch);
        }
    }
    None
}

fn parse_exports_matrix(json: &str) -> Result<HashMap<String, HashSet<String>>, String> {
    let chars: Vec<char> = json.chars().collect();
    let mut i = 0;
    let skip_ws = |idx: &mut usize| {
        while *idx < chars.len() && chars[*idx].is_whitespace() {
            *idx += 1;
        }
    };

    skip_ws(&mut i);
    if chars.get(i) != Some(&'{') {
        return Err("expected '{' in exports matrix JSON".into());
    }
    i += 1;

    let mut map = HashMap::new();
    loop {
        skip_ws(&mut i);
        if chars.get(i) == Some(&'}') {
            break;
        }
        let key = parse_json_string(&chars, &mut i)
            .ok_or_else(|| "expected DLL name key string".to_owned())?
            .to_ascii_lowercase();
        skip_ws(&mut i);
        if chars.get(i) != Some(&':') {
            return Err("expected ':' after DLL name key".into());
        }
        i += 1;
        skip_ws(&mut i);
        if chars.get(i) != Some(&'[') {
            return Err("expected '[' for export list".into());
        }
        i += 1;
        let mut syms = HashSet::new();
        loop {
            skip_ws(&mut i);
            if chars.get(i) == Some(&']') {
                i += 1;
                break;
            }
            let sym = parse_json_string(&chars, &mut i)
                .ok_or_else(|| "expected symbol string in export list".to_owned())?;
            syms.insert(sym);
            skip_ws(&mut i);
            match chars.get(i) {
                Some(',') => i += 1,
                Some(']') => {
                    i += 1;
                    break;
                }
                _ => return Err("expected ',' or ']' in export list".into()),
            }
        }
        map.insert(key, syms);
        skip_ws(&mut i);
        match chars.get(i) {
            Some(',') => i += 1,
            Some('}') => break,
            _ => return Err("expected ',' or '}' in exports matrix JSON".into()),
        }
    }
    Ok(map)
}

fn print_diff_matrix(report: &PeReport, matrix_path: &Path) -> Result<(), String> {
    let text = fs::read_to_string(matrix_path)
        .map_err(|e| format!("failed to read {}: {e}", matrix_path.display()))?;
    let matrix = parse_exports_matrix(&text)?;

    let mut implemented = 0usize;
    let mut missing = 0usize;
    println!("Import Matrix Diff ({}):", matrix_path.display());
    for dll in report.imports.iter().chain(report.delay_imports.iter()) {
        let key = dll.name.to_ascii_lowercase();
        let avail = matrix.get(&key);
        for sym in &dll.symbols {
            let label = match sym {
                ImportSymbol::Named { name, .. } => name.clone(),
                ImportSymbol::Ordinal(ord) => format!("#{ord}"),
            };
            let present = avail.is_some_and(|set| set.contains(&label));
            if present {
                implemented += 1;
            } else {
                missing += 1;
                println!("  MISSING {}::{}", dll.name, label);
            }
        }
    }
    println!("Summary: {implemented} implemented, {missing} missing");
    Ok(())
}

fn resolve_target(path: &Path) -> Result<(PathBuf, Option<GameManifest>), String> {
    if path.is_file() {
        let manifest = path
            .parent()
            .and_then(find_game_manifest)
            .and_then(|(p, kind)| {
                fs::read_to_string(p)
                    .ok()
                    .map(|xml| parse_game_manifest(kind, &xml))
            });
        return Ok((path.to_path_buf(), manifest));
    }
    if path.is_dir() {
        if let Some((manifest_path, kind)) = find_game_manifest(path) {
            let xml = fs::read_to_string(&manifest_path)
                .map_err(|e| format!("failed to read {}: {e}", manifest_path.display()))?;
            let manifest = parse_game_manifest(kind, &xml);
            let preferred = manifest
                .executables
                .iter()
                .find(|e| e.target_device_family.eq_ignore_ascii_case("Scarlett"))
                .or_else(|| {
                    manifest
                        .executables
                        .iter()
                        .find(|e| e.target_device_family.eq_ignore_ascii_case("PC"))
                })
                .or_else(|| manifest.executables.first());
            if let Some(entry) = preferred {
                let normalized = entry.name.replace('\\', "/");
                if normalized.is_empty()
                    || normalized.starts_with('/')
                    || normalized.contains('\0')
                    || Path::new(&normalized).components().any(|c| {
                        matches!(
                            c,
                            std::path::Component::ParentDir
                                | std::path::Component::RootDir
                                | std::path::Component::Prefix(_)
                        )
                    })
                {
                    return Err(format!(
                        "unsafe executable path in manifest: {}",
                        entry.name
                    ));
                }
                let exe_path = path.join(&normalized);
                if exe_path.is_file() {
                    let canon_root = fs::canonicalize(path)
                        .map_err(|e| format!("failed to canonicalize {}: {e}", path.display()))?;
                    let canon_exe = fs::canonicalize(&exe_path).map_err(|e| {
                        format!("failed to canonicalize {}: {e}", exe_path.display())
                    })?;
                    if !canon_exe.starts_with(&canon_root) {
                        return Err(format!(
                            "manifest executable escapes game directory: {}",
                            entry.name
                        ));
                    }
                    return Ok((exe_path, Some(manifest)));
                }
                return Err(format!(
                    "manifest executable not found: {}",
                    exe_path.display()
                ));
            }
            return Err("manifest contains no Executable entries".into());
        }
        return Err(format!(
            "no MicrosoftGame.config or AppxManifest.xml found in {}",
            path.display()
        ));
    }
    Err(format!("path does not exist: {}", path.display()))
}

fn usage() -> &'static str {
    "Usage: krait-inspect <exe-or-dir> [--audit] [--inspect-pkg] [--json] [--emit-stubs <out-dir>] [--diff-matrix <exports-json>]"
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{}", usage());
        return Ok(());
    }

    let mut target: Option<PathBuf> = None;
    let mut audit_mode = false;
    let mut inspect_pkg_mode = false;
    let mut json_mode = false;
    let mut emit_stubs_dir: Option<PathBuf> = None;
    let mut diff_matrix_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--audit" => audit_mode = true,
            "--inspect-pkg" => inspect_pkg_mode = true,
            "--json" => json_mode = true,
            "--emit-stubs" => {
                i += 1;
                let dir = args.get(i).ok_or("--emit-stubs requires a directory")?;
                emit_stubs_dir = Some(PathBuf::from(dir));
            }
            "--diff-matrix" => {
                i += 1;
                let file = args.get(i).ok_or("--diff-matrix requires a JSON file")?;
                diff_matrix_path = Some(PathBuf::from(file));
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown flag: {flag}\n{}", usage()));
            }
            pos => {
                if target.is_some() {
                    return Err(format!("unexpected extra argument: {pos}\n{}", usage()));
                }
                target = Some(PathBuf::from(pos));
            }
        }
        i += 1;
    }

    let target_path = target.ok_or_else(|| usage().to_owned())?;
    if inspect_pkg_mode {
        let summary = inspect_pkg_file(&target_path)?;
        if json_mode {
            print!("{}", format_pkg_json(&summary));
        } else {
            print!("{}", format_pkg_text(&summary));
        }
        return Ok(());
    }
    if audit_mode {
        let audit = audit_game_dir(&target_path)?;
        if json_mode {
            print!("{}", format_audit_json(&audit));
        } else {
            print!("{}", format_audit_text(&audit));
        }
        if let Some(out_dir) = emit_stubs_dir {
            let missing_imports: Vec<ImportedDll> = audit
                .dlls
                .iter()
                .filter(|d| !d.missing_symbols.is_empty())
                .map(|d| ImportedDll {
                    name: d.name.clone(),
                    symbols: d
                        .missing_symbols
                        .iter()
                        .map(|s| {
                            if let Some(ord) = s.strip_prefix('#').and_then(|v| v.parse().ok()) {
                                ImportSymbol::Ordinal(ord)
                            } else {
                                ImportSymbol::Named {
                                    hint: 0,
                                    name: s.clone(),
                                }
                            }
                        })
                        .collect(),
                })
                .collect();
            let written = write_stubs(&missing_imports, &out_dir)
                .map_err(|e| format!("failed to emit stubs: {e}"))?;
            if !json_mode {
                println!(
                    "Generated {} stub files for missing Xbox imports in {}",
                    written.len(),
                    out_dir.display()
                );
            }
        }
        return Ok(());
    }

    let (exe_path, manifest) = resolve_target(&target_path)?;
    let report = parse_pe_file(&exe_path).map_err(|e| format!("PE parse error: {e}"))?;

    if json_mode {
        print!("{}", format_json(&exe_path, &report, manifest.as_ref()));
    } else {
        print!("{}", format_text(&exe_path, &report, manifest.as_ref()));
    }

    if let Some(out_dir) = emit_stubs_dir {
        let written = write_stubs(&report.imports, &out_dir)
            .map_err(|e| format!("failed to emit stubs: {e}"))?;
        if !json_mode {
            println!(
                "Generated {} stub files in {}",
                written.len(),
                out_dir.display()
            );
        }
    }

    if let Some(matrix_path) = diff_matrix_path {
        print_diff_matrix(&report, &matrix_path)?;
    }

    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}
