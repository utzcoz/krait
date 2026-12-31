// SPDX-License-Identifier: GPL-3.0-only
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use krait_shader::{
    parse_shader_container, parse_sodb_bundle, ContainerLane, ParsedShaderContainer, ShaderBackend,
    ShaderPipeline,
};

fn collect_shader_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            collect_shader_files(&path, out);
        } else if ft.is_file() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            if matches!(ext, "krsh" | "sodb" | "pso" | "dxbc") {
                out.push(path);
            }
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!(
            "Usage: krait-shader-bake <game-dir> --cache <path> [--backend=hlsl|spirv] [--threads N]"
        );
        return ExitCode::from(1);
    }

    let game_dir = PathBuf::from(&args[1]);
    let mut cache_path = String::new();
    let mut backend_name = "spirv".to_owned();
    let mut threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .max(1);

    let mut i = 2usize;
    while i < args.len() {
        let a = &args[i];
        if a == "--cache" && i + 1 < args.len() {
            i += 1;
            cache_path = args[i].clone();
        } else if let Some(rest) = a.strip_prefix("--cache=") {
            cache_path = rest.to_owned();
        } else if let Some(rest) = a.strip_prefix("--backend=") {
            backend_name = rest.to_owned();
        } else if a == "--threads" && i + 1 < args.len() {
            i += 1;
            if let Ok(n) = args[i].parse::<usize>() {
                threads = n.max(1);
            }
        } else if let Some(rest) = a.strip_prefix("--threads=") {
            if let Ok(n) = rest.parse::<usize>() {
                threads = n.max(1);
            }
        }
        i += 1;
    }

    if cache_path.is_empty() {
        cache_path = game_dir.join("cache_v1.bin").to_string_lossy().into_owned();
    }

    let mut pipeline = ShaderPipeline::new();
    pipeline.set_preferred_backend(if backend_name == "spirv" {
        ShaderBackend::DirectSpirv
    } else {
        ShaderBackend::Hlsl
    });
    if !pipeline.open_cache(&cache_path) {
        eprintln!("error: failed to open shader cache: {cache_path}");
        return ExitCode::from(2);
    }

    if !game_dir.is_dir() {
        eprintln!(
            "error: game directory not accessible: {}",
            game_dir.display()
        );
        return ExitCode::from(2);
    }

    let mut files = Vec::new();
    collect_shader_files(&game_dir, &mut files);
    files.sort();

    let mut work: Vec<ParsedShaderContainer> = Vec::new();
    for path in files {
        let bytes = match fs::read(&path) {
            Ok(b) if !b.is_empty() => b,
            Ok(_) => continue,
            Err(_) => {
                eprintln!("warning: failed to read shader file: {}", path.display());
                continue;
            }
        };
        if bytes.len() >= 4 && &bytes[0..4] == b"SODB" {
            if let Ok(bundle) = parse_sodb_bundle(&bytes) {
                work.extend(bundle);
            }
        } else if let Ok(parsed) = parse_shader_container(&bytes) {
            work.push(parsed);
        }
    }

    let next_idx = AtomicUsize::new(0);
    let compiled = AtomicU32::new(0);
    let cached = AtomicU32::new(0);
    let stripped = AtomicU32::new(0);
    let failed = AtomicU32::new(0);

    let n_workers = threads.min(work.len().max(1));
    let work_ref = &work;
    let pipe_ref = &pipeline;
    std::thread::scope(|scope| {
        for _ in 0..n_workers {
            let next_ref = &next_idx;
            let comp_ref = &compiled;
            let cach_ref = &cached;
            let strp_ref = &stripped;
            let fail_ref = &failed;
            scope.spawn(move || loop {
                let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                if idx >= work_ref.len() {
                    break;
                }
                let res = pipe_ref.translate_parsed(&work_ref[idx], true);
                if !res.ok {
                    fail_ref.fetch_add(1, Ordering::Relaxed);
                    eprintln!("bake error: {}", res.error);
                } else if res.lane == ContainerLane::DxilStrip {
                    strp_ref.fetch_add(1, Ordering::Relaxed);
                } else if res.cache_hit {
                    cach_ref.fetch_add(1, Ordering::Relaxed);
                } else {
                    comp_ref.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });

    println!(
        "Baked {} shaders: compiled={} cache_hit={} dxil_stripped={} failed={} cache={}",
        work.len(),
        compiled.load(Ordering::Relaxed),
        cached.load(Ordering::Relaxed),
        stripped.load(Ordering::Relaxed),
        failed.load(Ordering::Relaxed),
        cache_path
    );
    if failed.load(Ordering::Relaxed) == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    }
}
