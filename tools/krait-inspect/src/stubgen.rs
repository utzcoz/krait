// SPDX-License-Identifier: GPL-3.0-only

use crate::pe::{ImportSymbol, ImportedDll};
use std::fs;
use std::io;
use std::path::Path;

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
    } else {
        out
    }
}

fn stem_for_dll(dll_name: &str) -> String {
    let lower = dll_name.to_ascii_lowercase();
    let stripped = lower.strip_suffix(".dll").unwrap_or(&lower);
    sanitize_ident(stripped)
}

pub fn generate_stub_sources(dll: &ImportedDll) -> (String, String) {
    let stem = stem_for_dll(&dll.name);
    let mut cpp = String::new();
    let mut def = String::new();

    cpp.push_str("// SPDX-License-Identifier: GPL-3.0-only\n");
    cpp.push_str("#include <cstdint>\n");
    cpp.push_str("#include <cstdio>\n\n");
    cpp.push_str("extern \"C\" {\n\n");

    def.push_str("; SPDX-License-Identifier: GPL-3.0-only\n");
    def.push_str(&format!("LIBRARY {}\n", dll.name));
    def.push_str("EXPORTS\n");

    for (idx, sym) in dll.symbols.iter().enumerate() {
        match sym {
            ImportSymbol::Named { name, .. } => {
                let fn_name = sanitize_ident(name);
                cpp.push_str(&format!(
                    "int64_t {fn_name}(void) {{\n    std::fprintf(stderr, \"[krait-stub] {}::{}\\n\");\n    return 0;\n}}\n\n",
                    dll.name, name
                ));
                def.push_str(&format!("    {fn_name}\n"));
            }
            ImportSymbol::Ordinal(ord) => {
                let fn_name = format!("krait_{stem}_ord_{ord}");
                cpp.push_str(&format!(
                    "int64_t {fn_name}(void) {{\n    std::fprintf(stderr, \"[krait-stub] {}::#{ord}\\n\");\n    return 0;\n}}\n\n",
                    dll.name
                ));
                def.push_str(&format!("    {fn_name} @{ord} NONAME\n"));
            }
        }
        let _ = idx;
    }

    cpp.push_str("} // extern \"C\"\n");
    (cpp, def)
}

pub fn write_stubs(imports: &[ImportedDll], out_dir: &Path) -> io::Result<Vec<String>> {
    fs::create_dir_all(out_dir)?;
    let mut written = Vec::new();
    for dll in imports {
        let stem = stem_for_dll(&dll.name);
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
    }
}
