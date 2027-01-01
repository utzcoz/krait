# Krait Design Documentation

> **License:** `GPL-3.0-only` ([LICENSE](../LICENSE)). Clean-room: no Microsoft SDK headers, copyrighted DLLs, firmware blobs, retail keys, or game assets.

Krait is an experimental Linux launcher for **Xbox PC (GDK / MSIXVC)** software on Valve Proton, paired with a headless Vulkan 1.3 testbed for **Xbox Series X|S (Scarlett / GameCore)** API research. Retail encrypted `.xvc` console packages and retail console titles are not supported.

## Document Index

| Document | Scope | Primary Modules |
| :--- | :--- | :--- |
| [01-loader-and-runtime.md](./01-loader-and-runtime.md) | `krait-run`, manifests, overlays, media plugin, `krait-host`, compatibility crates, 131 PE32+ shims, cloud sync, `krait-inspect` | `launcher/`, `tools/krait-inspect/`, `crates/krait-pe-loader/`, `runtime/gst_codec/`, `xodus-patches/`, `crates/krait-*`, `dlls/pe_shims/` |
| [02-graphics-d3d12xs-uma.md](./02-graphics-d3d12xs-uma.md) | Headless Vulkan 1.3 `D3D12X*`, two-tier UMA, `xg_xs` detiler, DirectML (14 Vulkan compute modes, 26 CPU ops), `d3d11_x` | `crates/krait-d3d12/`, `crates/krait-xg/`, `crates/krait-directml/`, `crates/krait-console-os/` |
| [03-shader-pipeline-rdna2.md](./03-shader-pipeline-rdna2.md) | DXBC stripping, synthetic `KRSH`/`SODB`/`GFX1` containers, raw RDNA2 subset decoder, SPIR-V 1.6 emitter, HLSL lifter, disk cache | `crates/krait-shader/`, `crates/krait-console-os/` |
| [04-storage-audio-input.md](./04-storage-audio-input.md) | `io_uring`, Zlib, 32-stream GDeflate 1.0, synthetic BCPack, `XAudio2` (`XMA2`/Opus/7.1.4/Spatial + optional sink), `GameInput` v0–v4 | `crates/krait-dstorage/`, `crates/krait-xaudio2/`, `crates/krait-gameinput/`, `crates/krait-console-os/` |
| [05-testing-ci-and-bringup.md](./05-testing-ci-and-bringup.md) | Rust and CTest suites, headless `lavapipe` CI parity, Git hooks, and runtime diagnostics | `tests/`, `.github/workflows/`, `.githooks/`, `scripts/` |
| [06-gameplay-automation.md](./06-gameplay-automation.md) | Zero-permission `KPG1` virtual input shims, Win32 input bridge, PNG/`P6` PPM capture, playbooks, auto-play policies | `tools/krait-play/`, `dlls/pe_shims/` |
| [07-gpui-launcher.md](./07-gpui-launcher.md) | Native GPUI `0.3.0` desktop launcher, controller input, i18n, Xbox account sync, downloads, lifecycle tools | `gui/` |

## Core Principles

1. **Reuse Wine / Proton:** Real Xbox PC GDK titles run on Valve Proton, inheriting `ntdll`, SEH, `ntsync`, WinSock, BCrypt, and DXVK/`vkd3d-proton`.
2. **Rust + minimal C:** Core crates, launcher, GUI, and tools are Rust. Only `runtime/gst_codec/`, `crates/krait-xaudio2/src/xma2_ffi.c`, and the GStreamer unit test use C11; `dlls/pe_shims/` uses freestanding C.
3. **Standalone native testbed:** `krait-d3d12` owns a headless `ash` Vulkan 1.3 device with Krait-defined `D3D12X*` exports and GUIDs. No `__wine_unix_call` bridge connects Proton shims to Rust crates.
4. **Zero-copy UMA first:** Use `VK_EXT_external_memory_host` / coherent memory when available, with `mprotect`/`SIGSEGV` (or `UFFD_USER_MODE_ONLY`) shadow fallback otherwise.
5. **Dual shader path:** Direct `SSA IR -> SPIR-V 1.6` is the default, paired with an optional HLSL lifter and CRC32-checked disk cache (`cache_v1.bin`).
6. **Clean-room hygiene:** `GPL-3.0-only` across the repo; zero code copying from `shadPS4` (`GPL-2.0-only`) or `XWine1`.

## Defaults

| Topic | Default | Override |
| :--- | :--- | :--- |
| Runtime backend | `krait-gui`: `proton`; `krait-run`: `native` | `krait-run --runtime=proton\|wine\|native` |
| Smart Delivery target | `Scarlett` → `PC` → `XboxOne` | `krait-run --target=scarlett\|pc\|xboxone` |
| Hardware profile | Series X (10 GiB GPU + 6 GiB standard) | `--profile=series-s` / `KRAIT_PROFILE=series-s` |
| Shader backend | Direct `SSA IR -> SPIR-V 1.6` | `KRAIT_SHADER_BACKEND=hlsl` |
| UMA tracker | `mprotect(PROT_READ)` + `SIGSEGV` | `KRAIT_UMA_TRACKER=uffd` |
| `XGameRuntime` mode | Offline-first local profile and saves | `--online`, `--cloud-sync`, `--cloud-remote` |
| Bundled DLL staging | Keep nested game-bundled DLLs (update `xgameruntime.dll`, plus `libHttpClient*.dll` offline) | `--override-bundled` / `KRAIT_OVERRIDE_BUNDLED=1` |
| Media codec plugin | `libgstkraitavdec.so` (20 decoders) + Decodebin routing | `--no-media-codec` / `KRAIT_NO_ASF_DECODEBIN=1` |
