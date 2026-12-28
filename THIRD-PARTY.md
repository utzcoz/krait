# Third-Party Projects & License Inventory

Krait is licensed under **GPL-3.0-only** ([LICENSE](./LICENSE)), with upstreamable patch sets under **LGPL-2.1-or-later**. Below is the inventory of upstream dependencies, compatible open-source references, and explicitly excluded projects.

## Compatible Infrastructure & References

| Project | License | Role / Compatibility |
| :--- | :--- | :--- |
| [Wine](https://www.winehq.org/) / [Valve Proton](https://github.com/ValveSoftware/Proton) | LGPL-2.1-or-later | Base NT/Win32 runtime, PE execution, `ntsync`, Wayland/X11 integration |
| [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton) | LGPL-2.1-or-later | Direct3D 12 + DXIL (`dxil-spirv`) translation to Vulkan 1.3 |
| [Mesa `amd/addrlib`](https://gitlab.freedesktop.org/mesa/mesa) | MIT | GFX10.3 (RDNA2) texture swizzling and tiling equations |
| [Mesa ACO](https://gitlab.freedesktop.org/mesa/mesa) | MIT | GFX10.3 ISA definitions and encoding reference |
| [LLVM](https://github.com/llvm/llvm-project) | Apache-2.0 WITH LLVM-exception | Build toolchain (`clang`, `llvm-dlltool`, `lld-link`, `llvm-mc`) and AMDGPU ISA reference |
| [DirectXShaderCompiler (DXC)](https://github.com/microsoft/DirectXShaderCompiler) | NCSA / Apache-2.0 | HLSL compilation to DXIL and SPIR-V |
| [POMXARK/bcpack-gpu-sdk](https://github.com/POMXARK/bcpack-gpu-sdk) | MIT OR Apache-2.0 | Clean-room BCPack (rANS + BC1–BC7) Vulkan 1.3 compute kernels |
| [xodus-gaming/xodus](https://github.com/xodus-gaming/xodus) | GPL-3.0 | Xbox PC SISU authentication (`xal-rs`) and `MSIXVC` package handling (git submodule at `third_party/xodus/`) |
| [xodus-gaming/xgameruntime](https://github.com/xodus-gaming/xgameruntime) | LGPL-2.1 | Wine/Proton `xgameruntime.dll` implementation |
| [sammwyy/xvalkyrie](https://github.com/sammwyy/xvalkyrie) | GPL-3.0 | Scarlett/Durango compatibility layer and shader translation reference |
| [PlutonusDev/OpenEra](https://github.com/PlutonusDev/OpenEra) | GPL-3.0 | Clean-room GameCore compatibility layer and shader cache reference |
| [WinDurango/WinDurango](https://github.com/WinDurango/WinDurango) | LGPL-3.0 | Xbox One ERA `KernelX` / `D3D12.X` ABI reference |
| [emoose/xvdtool](https://github.com/emoose/xvdtool) | MIT | Unencrypted `.xvd`/`.xvc` inspection tooling reference |
| [FAudio](https://github.com/FNA-XNA/FAudio) | zlib | `XAudio2` / `X3DAudio` / `XAPO` implementation |
| [FFmpeg (`libavcodec`)](https://ffmpeg.org/) | LGPL-2.1-or-later | `XMA2` (`AV_CODEC_ID_XMA2`) audio decoding and host-FFmpeg Proton GStreamer video decoding (`runtime/gst_codec/`) |
| [GStreamer 1.x](https://gstreamer.freedesktop.org/) | LGPL-2.1-or-later | Dynamic `RTLD_NOLOAD` plugin ABI interoperability with Proton's `winegstreamer` (`runtime/gst_codec/`) |
| [Opus (`libopus`)](https://opus-codec.org/) | BSD-3-Clause | Opus audio stream decoding |
| [zlib](https://zlib.net/) | zlib | RFC 1950 Zlib and raw RFC 1951 GDeflate tile decompression |
| [ash](https://github.com/ash-rs/ash) | MIT OR Apache-2.0 | Rust Vulkan 1.3 bindings (`krait-d3d12`, `krait-xg`, `krait-directml`) |
| [rustls](https://github.com/rustls/rustls) / [ring](https://github.com/briansmith/ring) | Apache-2.0 OR ISC OR MIT | TLS/HTTPS client transport for cloud save sync and Xbox Live REST APIs (`krait-cloud`) |
| [SDL3](https://github.com/libsdl-org/SDL) | zlib | Gamepad, impulse-trigger, keyboard, and mouse input abstraction |

## Explicitly Excluded Projects (Do Not Copy Code)

| Project | License | Reason |
| :--- | :--- | :--- |
| `shadps4-emu/shadPS4` | **GPL-2.0-only** | Legally incompatible with GPL-3.0. Conceptual architecture reference only; zero code copying permitted. |
| `XWine1` core | **Closed-source** | Not open source; no code or binary dependency permitted. |
