# Third-Party Projects & License Inventory

Krait is licensed under **GPL-3.0-only** ([LICENSE](./LICENSE)). Below is the inventory of direct compiled/runtime dependencies and submodules, external runtime infrastructure and clean-room specification references, and explicitly excluded projects.

## Direct Dependencies & Submodules

| Project | License | Role in Krait |
| :--- | :--- | :--- |
| [gpui](https://github.com/zed-industries/zed) (`gpui` / `gpui_platform` `0.3.0`) | Apache-2.0 | Native desktop GUI framework (`krait-gui`) |
| [ash](https://github.com/ash-rs/ash) (`0.38`) | MIT OR Apache-2.0 | Rust Vulkan 1.3 bindings (`krait-d3d12`, `krait-xg`, `krait-directml`, `krait-dstorage`) |
| [rustls](https://github.com/rustls/rustls) (`0.23`) | Apache-2.0 OR ISC OR MIT | Pure-Rust TLS/HTTPS client transport (`krait-cloud`, `krait-xcurl`) |
| [ring](https://github.com/briansmith/ring) (`0.17`) | ISC-style / OpenSSL | TLS cryptography and Policy v1 ECDSA P-256 request signing (`krait-cloud`, `krait-xcurl`) |
| [webpki-roots](https://github.com/rustls/webpki-roots) (`0.26`) | CDLA-Permissive-2.0 / MPL-2.0 | Mozilla root CA bundle for `rustls` |
| [flate2](https://github.com/rust-lang/flate2-rs) (`1`) | MIT OR Apache-2.0 | Pure-Rust `miniz_oxide` RFC 1950 Zlib / raw RFC 1951 deflate (`krait-dstorage`, `krait-xcurl`) |
| [serde](https://github.com/serde-rs/serde) / [serde_json](https://github.com/serde-rs/json) (`1`) | MIT OR Apache-2.0 | JSON serialization and deserialization (`krait-gui`) |
| [sha2](https://github.com/RustCrypto/hashes) (`0.10`) | MIT OR Apache-2.0 | SHA-256 hashing (`krait-shader`, `krait-cloud`, `krait-libhttpclient`) |
| [image](https://github.com/image-rs/image) (`0.25`) / [png](https://github.com/image-rs/image-png) (`0.17`) | MIT OR Apache-2.0 | PNG encoding and decoding (`krait-gui`, `krait-play`) |
| [libc](https://github.com/rust-lang/libc) (`0.2`) | MIT OR Apache-2.0 | Linux syscall and C ABI bindings |
| [cc](https://github.com/rust-lang/cc-rs) (`1`) / [pkg-config](https://github.com/rust-lang/pkg-config-rs) (`0.3`) | MIT OR Apache-2.0 | Build-time C compilation and `pkg-config` discovery (`krait-xaudio2`) |
| [FFmpeg (`libavcodec`, `libavutil`)](https://ffmpeg.org/) | LGPL-2.1-or-later | `XMA2` (`AV_CODEC_ID_XMA2`) audio decoding (`krait-xaudio2`) and dynamic host-FFmpeg audio/video decoding (`runtime/gst_codec/`) |
| [Opus (`libopus`)](https://opus-codec.org/) | BSD-3-Clause | Xbox Opus audio stream decoding (`krait-xaudio2`) |
| [GStreamer 1.x](https://gstreamer.freedesktop.org/) | LGPL-2.1-or-later | Dynamic `RTLD_NOLOAD` plugin ABI interoperability with Proton's `winegstreamer` (`runtime/gst_codec/`) |
| [xodus-gaming/xodus](https://github.com/xodus-gaming/xodus) | GPL-3.0 | Optional git submodule (`third_party/xodus/`) with Krait patches in `xodus-patches/` for Xbox PC SISU auth and `MSIXVC` streaming/extraction |
| [LLVM (`clang`, `llvm-dlltool`, `lld-link`)](https://github.com/llvm/llvm-project) | Apache-2.0 WITH LLVM-exception | Build-time PE32+ cross-compilation toolchain |

## Clean-Room Runtime Infrastructure & Specification References

These external projects are either user-installed runtime tools invoked out-of-process or conceptual ABI/specification references. They are not linked into Krait's Rust or C binaries.

| Project | License | Role / Reference |
| :--- | :--- | :--- |
| [Wine](https://www.winehq.org/) / [Valve Proton](https://github.com/ValveSoftware/Proton) | LGPL-2.1-or-later | External user-installed runtime invoked by `--runtime=proton` |
| [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) | LGPL-2.1-or-later | Direct3D 12 + DXIL translation inside Proton |
| [Mesa `amd/addrlib`](https://gitlab.freedesktop.org/mesa/mesa) | MIT | GFX10.3 (RDNA2) texture swizzling and tiling equation reference |
| [Mesa ACO](https://gitlab.freedesktop.org/mesa/mesa) | MIT | GFX10.3 ISA definitions and encoding reference |
| [DirectXShaderCompiler (DXC)](https://github.com/microsoft/DirectXShaderCompiler) | NCSA / Apache-2.0 | Optional runtime `libdxcompiler.so` invoked in HLSL lifter mode |
| [POMXARK/bcpack-gpu-sdk](https://github.com/POMXARK/bcpack-gpu-sdk) | MIT OR Apache-2.0 | BCPack conceptual reference |
| [xodus-gaming/xgameruntime](https://github.com/xodus-gaming/xgameruntime) | LGPL-2.1 | Wine/Proton `xgameruntime.dll` ABI reference |
| [sammwyy/xvalkyrie](https://github.com/sammwyy/xvalkyrie) | GPL-3.0 | Scarlett/Durango compatibility layer and shader translation reference |
| [PlutonusDev/OpenEra](https://github.com/PlutonusDev/OpenEra) | GPL-3.0 | Clean-room GameCore compatibility layer and shader cache reference |
| [WinDurango/WinDurango](https://github.com/WinDurango/WinDurango) | LGPL-3.0 | Xbox One ERA `KernelX` / `D3D12.X` ABI reference |
| [emoose/xvdtool](https://github.com/emoose/xvdtool) | MIT | Unencrypted `.xvd`/`.xvc` inspection tooling reference |

## Explicitly Excluded Projects (Do Not Copy Code)

| Project | License | Reason |
| :--- | :--- | :--- |
| `shadps4-emu/shadPS4` | **GPL-2.0-only** | Legally incompatible with GPL-3.0. Conceptual architecture reference only; zero code copying permitted. |
| `XWine1` core | **Closed-source** | Not open source; no code or binary dependency permitted. |
