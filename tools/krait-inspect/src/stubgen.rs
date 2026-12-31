// SPDX-License-Identifier: GPL-3.0-only

use crate::pe::{ImportSymbol, ImportedDll};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;

fn is_cpp_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "alignas"
            | "alignof"
            | "and"
            | "and_eq"
            | "asm"
            | "auto"
            | "bitand"
            | "bitor"
            | "bool"
            | "break"
            | "case"
            | "catch"
            | "char"
            | "class"
            | "compl"
            | "const"
            | "constexpr"
            | "const_cast"
            | "continue"
            | "decltype"
            | "default"
            | "delete"
            | "do"
            | "double"
            | "dynamic_cast"
            | "else"
            | "enum"
            | "explicit"
            | "export"
            | "extern"
            | "false"
            | "float"
            | "for"
            | "friend"
            | "goto"
            | "if"
            | "inline"
            | "int"
            | "long"
            | "mutable"
            | "namespace"
            | "new"
            | "noexcept"
            | "not"
            | "not_eq"
            | "nullptr"
            | "operator"
            | "or"
            | "or_eq"
            | "private"
            | "protected"
            | "public"
            | "register"
            | "reinterpret_cast"
            | "return"
            | "short"
            | "signed"
            | "sizeof"
            | "static"
            | "static_assert"
            | "static_cast"
            | "struct"
            | "switch"
            | "template"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typedef"
            | "typeid"
            | "typename"
            | "union"
            | "unsigned"
            | "using"
            | "virtual"
            | "void"
            | "volatile"
            | "while"
            | "xor"
            | "xor_eq"
    )
}

fn sanitize_ident(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for (i, ch) in raw.chars().enumerate() {
        let valid = ch.is_ascii_alphanumeric() || ch == '_';
        if i == 0 && ch.is_ascii_digit() {
            out.push('_');
        }
        out.push(if valid { ch } else { '_' });
    }
    if out.is_empty() {
        "unnamed".to_owned()
    } else if is_cpp_keyword(&out) {
        format!("{out}_")
    } else {
        out
    }
}

fn alloc_unique_ident(base: &str, used: &mut HashSet<String>) -> String {
    let sanitized = sanitize_ident(base);
    if used.insert(sanitized.clone()) {
        return sanitized;
    }
    let mut suffix = 1usize;
    loop {
        let cand = format!("{sanitized}_{suffix}");
        if used.insert(cand.clone()) {
            return cand;
        }
        suffix += 1;
    }
}

fn escape_c_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            other => out.push_str(&format!("\\{other:03o}")),
        }
    }
    out
}

fn sanitize_def_token(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control() && *c != '"')
        .collect()
}

fn stem_for_dll(dll_name: &str) -> String {
    let lower = dll_name.to_ascii_lowercase();
    let stripped = lower.strip_suffix(".dll").unwrap_or(&lower);
    sanitize_ident(stripped)
}

pub fn generate_stub_sources(dll: &ImportedDll) -> (String, String) {
    let stem = stem_for_dll(&dll.name);
    let lib_name = sanitize_def_token(&dll.name);
    let esc_dll = escape_c_string(&dll.name);
    let mut cpp = String::new();
    let mut def = String::new();
    let mut used = HashSet::<String>::new();

    cpp.push_str("// SPDX-License-Identifier: GPL-3.0-only\n");
    cpp.push_str("#include <cstdint>\n");
    cpp.push_str("#include <cstdio>\n\n");
    cpp.push_str("extern \"C\" {\n\n");

    def.push_str("; SPDX-License-Identifier: GPL-3.0-only\n");
    if lib_name
        .bytes()
        .any(|b| b.is_ascii_whitespace() || b == b';')
    {
        def.push_str(&format!("LIBRARY \"{lib_name}\"\n"));
    } else {
        def.push_str(&format!("LIBRARY {lib_name}\n"));
    }
    def.push_str("EXPORTS\n");

    for sym in &dll.symbols {
        match sym {
            ImportSymbol::Named { name, .. } => {
                let fn_name = alloc_unique_ident(name, &mut used);
                let esc_name = escape_c_string(name);
                cpp.push_str(&format!(
                    "int64_t {fn_name}(void) {{\n    std::fprintf(stderr, \"[krait-stub] %s::%s\\n\", \"{esc_dll}\", \"{esc_name}\");\n    return 0;\n}}\n\n"
                ));
                if fn_name != *name {
                    let def_raw = sanitize_def_token(name);
                    def.push_str(&format!("    \"{def_raw}\"={fn_name}\n"));
                } else {
                    def.push_str(&format!("    {fn_name}\n"));
                }
            }
            ImportSymbol::Ordinal(ord) => {
                let fn_name = alloc_unique_ident(&format!("krait_{stem}_ord_{ord}"), &mut used);
                cpp.push_str(&format!(
                    "int64_t {fn_name}(void) {{\n    std::fprintf(stderr, \"[krait-stub] %s::#{ord}\\n\", \"{esc_dll}\");\n    return 0;\n}}\n\n"
                ));
                def.push_str(&format!("    {fn_name} @{ord} NONAME\n"));
            }
        }
    }

    cpp.push_str("} // extern \"C\"\n");
    (cpp, def)
}

pub fn write_stubs(imports: &[ImportedDll], out_dir: &Path) -> io::Result<Vec<String>> {
    fs::create_dir_all(out_dir)?;
    let mut merged = BTreeMap::<String, (ImportedDll, HashSet<(bool, String)>)>::new();
    for dll in imports {
        let key = dll.name.to_ascii_lowercase();
        let (entry, seen) = merged.entry(key).or_insert_with(|| {
            (
                ImportedDll {
                    name: dll.name.clone(),
                    symbols: Vec::new(),
                },
                HashSet::new(),
            )
        });
        for sym in &dll.symbols {
            let sym_key = match sym {
                ImportSymbol::Named { name, .. } => (true, name.clone()),
                ImportSymbol::Ordinal(ord) => (false, ord.to_string()),
            };
            if seen.insert(sym_key) {
                entry.symbols.push(sym.clone());
            }
        }
    }
    let mut used_stems = HashSet::<String>::new();
    let mut written = Vec::new();
    for (dll, _) in merged.values() {
        let base_stem = stem_for_dll(&dll.name);
        let stem = if used_stems.insert(base_stem.clone()) {
            base_stem
        } else {
            let mut n = 1usize;
            loop {
                let cand = format!("{base_stem}_{n}");
                if used_stems.insert(cand.clone()) {
                    break cand;
                }
                n += 1;
            }
        };
        let (cpp, def) = generate_stub_sources(dll);
        let cpp_path = out_dir.join(format!("{stem}_stub.cpp"));
        let def_path = out_dir.join(format!("{stem}_stub.def"));
        fs::write(&cpp_path, cpp)?;
        fs::write(&def_path, def)?;
        written.push(cpp_path.display().to_string());
        written.push(def_path.display().to_string());
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_named_and_ordinal_stubs() {
        let dll = ImportedDll {
            name: "kernelx.dll".into(),
            symbols: vec![
                ImportSymbol::Named {
                    hint: 0,
                    name: "XMemVirtualAlloc".into(),
                },
                ImportSymbol::Ordinal(42),
            ],
        };
        let (cpp, def) = generate_stub_sources(&dll);
        assert!(cpp.contains("SPDX-License-Identifier: GPL-3.0-only"));
        assert!(cpp.contains("int64_t XMemVirtualAlloc(void)"));
        assert!(cpp.contains("int64_t krait_kernelx_ord_42(void)"));
        assert!(def.contains("LIBRARY kernelx.dll"));
        assert!(def.contains("krait_kernelx_ord_42 @42 NONAME"));
        assert!(cpp.contains("\"[krait-stub] %s::%s\\n\", \"kernelx.dll\", \"XMemVirtualAlloc\""));
    }

    #[test]
    fn escapes_literals_disambiguates_collisions_and_merges_dlls() {
        let dll = ImportedDll {
            name: "bad\n\"lib\".dll".into(),
            symbols: vec![
                ImportSymbol::Named {
                    hint: 0,
                    name: "foo@bar%s\"x".into(),
                },
                ImportSymbol::Named {
                    hint: 1,
                    name: "foo$bar%s\"x".into(),
                },
                ImportSymbol::Named {
                    hint: 2,
                    name: "class".into(),
                },
            ],
        };
        let (cpp, def) = generate_stub_sources(&dll);
        assert!(def.contains("LIBRARY badlib.dll\n"));
        assert!(def.contains("\"foo@bar%s\"=foo_bar_s_x") || def.contains("=foo_bar_s_x\n"));
        assert!(def.contains("=foo_bar_s_x_1\n"));
        assert!(def.contains("\"class\"=class_\n"));
        assert!(cpp.contains("%s::%s\\n"));
        assert!(cpp.contains("foo_bar_s_x(void)"));
        assert!(cpp.contains("foo_bar_s_x_1(void)"));
        assert!(cpp.contains("class_(void)"));

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("krait_stub_merge_{stamp}"));
        let imports = vec![
            ImportedDll {
                name: "Dup.dll".into(),
                symbols: vec![ImportSymbol::Named {
                    hint: 0,
                    name: "Alpha".into(),
                }],
            },
            ImportedDll {
                name: "dup.dll".into(),
                symbols: vec![ImportSymbol::Named {
                    hint: 0,
                    name: "Beta".into(),
                }],
            },
        ];
        let written = write_stubs(&imports, &dir).unwrap();
        assert_eq!(written.len(), 2);
        let cpp_out = fs::read_to_string(dir.join("dup_stub.cpp")).unwrap();
        assert!(cpp_out.contains("Alpha(void)"));
        assert!(cpp_out.contains("Beta(void)"));

        // Distinct DLLs with colliding sanitized stems must emit separate stub files.
        let collide = vec![
            ImportedDll {
                name: "foo-bar.dll".into(),
                symbols: vec![
                    ImportSymbol::Named {
                        hint: 1,
                        name: "Shared".into(),
                    },
                    ImportSymbol::Named {
                        hint: 99,
                        name: "Shared".into(),
                    },
                ],
            },
            ImportedDll {
                name: "foo_bar.dll".into(),
                symbols: vec![ImportSymbol::Named {
                    hint: 0,
                    name: "Other".into(),
                }],
            },
        ];
        let c_written = write_stubs(&collide, &dir).unwrap();
        assert_eq!(c_written.len(), 4);
        assert_eq!(escape_c_string("\x01A"), "\\001A");
        let first_cpp = fs::read_to_string(dir.join("foo_bar_stub.cpp")).unwrap();
        assert_eq!(first_cpp.matches("Shared(void)").count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
