// SPDX-License-Identifier: GPL-3.0-only
use std::env;
use std::path::PathBuf;
use std::process::Command;

fn compile_and_validate(src: &str, stage: &str, out_name: &str) {
    println!("cargo:rerun-if-changed={src}");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let out_path = out_dir.join(out_name);

    let compile = Command::new("glslangValidator")
        .args(["-V", "--target-env", "vulkan1.3", "-S", stage, src, "-o"])
        .arg(&out_path)
        .output()
        .expect("failed to execute glslangValidator");
    if !compile.status.success() {
        panic!(
            "glslangValidator failed for {src}:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&compile.stdout),
            String::from_utf8_lossy(&compile.stderr)
        );
    }

    let validate = Command::new("spirv-val")
        .args(["--target-env", "vulkan1.3"])
        .arg(&out_path)
        .output()
        .expect("failed to execute spirv-val");
    if !validate.status.success() {
        panic!(
            "spirv-val failed for {out_name}:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&validate.stdout),
            String::from_utf8_lossy(&validate.stderr)
        );
    }
}

fn main() {
    compile_and_validate("shaders/bcpack_decode.comp", "comp", "bcpack_decode.spv");
    compile_and_validate(
        "shaders/gdeflate_decode.comp",
        "comp",
        "gdeflate_decode.spv",
    );
}
