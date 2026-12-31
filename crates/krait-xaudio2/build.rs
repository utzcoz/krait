// SPDX-License-Identifier: GPL-3.0-only

fn main() {
    println!("cargo:rerun-if-changed=src/xma2_ffi.c");

    let avcodec_inc = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe("libavcodec")
        .expect("libavcodec development headers are required for krait-xaudio2");
    let avutil_inc = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe("libavutil")
        .expect("libavutil development headers are required for krait-xaudio2");
    let _opus_inc = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe("opus")
        .expect("libopus development headers are required for krait-xaudio2");

    let mut build = cc::Build::new();
    build
        .file("src/xma2_ffi.c")
        .std("c11")
        .warnings(true)
        .extra_warnings(true);

    for path in avcodec_inc
        .include_paths
        .iter()
        .chain(avutil_inc.include_paths.iter())
    {
        build.include(path);
    }

    build.compile("krait_xma2_ffi");

    // Emit system library link flags after krait_xma2_ffi so GNU ld resolves dependencies in order.
    pkg_config::Config::new()
        .probe("libavcodec")
        .expect("failed to probe libavcodec");
    pkg_config::Config::new()
        .probe("libavutil")
        .expect("failed to probe libavutil");
    pkg_config::Config::new()
        .probe("opus")
        .expect("failed to probe opus");
}
