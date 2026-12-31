# Krait — Design Documentation Index

> **Project License:** GNU General Public License v3.0 (`GPL-3.0-only`, [LICENSE](../LICENSE))
> **Upstream Patch Exception:** `wine-patches/` and `vkd3d-patches/` are isolated under **`LGPL-2.1-or-later`**.
> **Clean-Room Rule:** Zero Microsoft SDK headers, copyrighted DLLs, firmware blobs, retail keys, or game assets are permitted anywhere in this repository.

This directory contains the subsystem architecture documentation for **Krait**—a GPL-3.0 compatibility layer that runs **Xbox Series X|S (Scarlett / GameCore)**, **Xbox One (ERA)**, and **Xbox PC (GDK / MSIXVC)** software on Linux without CPU emulation.

---

## Document Index

| Document | Scope | Primary Modules |
| :--- | :--- | :--- |
| [01-loader-and-runtime.md](./01-loader-and-runtime.md) | `krait-run` launcher (`--nvapi` NVAPI/DLSS/Reflex opt-in), `MicrosoftGame.config` parsing, CoW/RAM overlays, recursive bundled-DLL preservation, offline `libHttpClient` staging, 10-codec host-FFmpeg Proton GStreamer video decoder plugin, `IMAGE_SUBSYSTEM_XBOX (14)` loader patch, `__wine_unix_call` ABI, `kernelx`/`xmem` UMA registry, `xgameruntime` (incl. atomic `XGameSave`, invite/protocol URI callbacks, per-URL auth broker, PLM state machine), cloud save sync & Policy v1 ECDSA signing, achievements, XSAPI/XAL/PlayFab (72-export GameChat2)/GamingServices/Console OS crates, 63 PE32+ shims, `krait-inspect`, runner installers | `launcher/`, `tools/krait-inspect/`, `crates/krait-pe-loader/`, `runtime/gst_codec/`, `wine-patches/`, `xodus-patches/`, `crates/krait-*`, `dlls/pe_shims/` |
| [02-graphics-d3d12xs-uma.md](./02-graphics-d3d12xs-uma.md) | Pure COM proxy `d3d12_xs`, `D3D12XboxCreateDevice`, `CreatePlacedResourceX`, two-tier UMA Memory Manager (host-mem fast path + `mprotect`/`UFFD_USER_MODE_ONLY` fallback), `PresentX` swapchain, `ID3D12GraphicsCommandListX`, `xg_xs` GFX10.3 tiling & Vulkan compute detiler, DirectML Vulkan 1.3 compute backend & WinML, Xbox One `d3d11_x` | `crates/krait-d3d12/`, `crates/krait-xg/`, `crates/krait-directml/`, `crates/krait-console-os/` |
| [03-shader-pipeline-rdna2.md](./03-shader-pipeline-rdna2.md) | Three-lane PSO/SODB shader dispatch, direct GFX10.3→SSA IR→SPIR-V 1.6 emitter (default), HLSL lifter (`libdxcompiler.so` / `glslangValidator`), SHA-256 CRC32 disk cache (`cache_v1.bin`) + `krait-run bake`, `vkd3d-proton-xs` injection hooks, Mesh Shaders / VRS Tier 2 / Sampler Feedback / DXR 1.1 Ray Query, `dxcompiler_xs` reflection | `crates/krait-shader/`, `vkd3d-patches/`, `crates/krait-console-os/` |
| [04-storage-audio-input.md](./04-storage-audio-input.md) | Velocity I/O (`krait-dstorage` via `io_uring`, `flate2` `zlib`/multi-tile GDeflate, Vulkan 1.3 compute BCPack), console audio (`krait-xaudio2`, `XMA2` via `xma2_ffi.c`, `libopus`, 7.1.4 bed + 3D Spatial Audio binaural engine, `acp.dll`), input (`krait-gameinput` v0–v3 COM ABI) | `crates/krait-dstorage/`, `crates/krait-xaudio2/`, `crates/krait-gameinput/`, `crates/krait-console-os/` |
| [05-testing-ci-and-bringup.md](./05-testing-ci-and-bringup.md) | Rust workspace tests (366 tests across 25 workspace crates), CMake/CTest suite (11 tests incl. C11 `gst_codec_unit_test`, 63-DLL `pe_shims_verify`, and `pe_play_shims_verify`), headless `lavapipe` CI parity, release packaging (`packaging/`, `scripts/package_release.sh`, `.github/workflows/release.yml`), diagnostics (`KRAIT_LOG`, `unimplemented_imports.json`, crash handler), title bring-up runbook & live visual verification | `tests/`, `.github/workflows/`, `.githooks/`, `packaging/`, `scripts/` |
| [06-gameplay-automation.md](./06-gameplay-automation.md) | Zero-device-permission gameplay automation (`krait-play`), `KPG1` virtual XInput, `Windows.Gaming.Input` (`windows.gaming.input.dll`), and GameInput shims, in-prefix Win32 input bridge, active-window PNG & fast uncompressed `P6` PPM capture with downscaling (`--format=ppm --max-width`) and grid overlay, JSON playbooks, and closed-loop auto-play policies | `tools/krait-play/`, `dlls/pe_shims/` |
| [07-gpui-launcher.md](./07-gpui-launcher.md) | Native GPUI `0.3.0` desktop launcher (`krait-gui`) with Wayland/X11 backends, Xbox/Xodus account sync, parallel downloads, per-game lifecycle management, and runner installation | `gui/` |

---

## Core Architectural Principles

1. **Reuse Wine / Proton — Never Reinvent NT:** Inherit x86-64 execution, `ntdll`, TEB/PEB, SEH, `ntsync`, WinSock, BCrypt, and Wayland/X11 integration from Wine/Proton. Isolate console loader additions in `wine-patches/`.
2. **Rust + Minimal C11 + Freestanding PE32+ Stack:** Implement the launcher, native GPUI desktop client (`gui/`), PE/manifest auditor, zero-permission gameplay automation daemon (`tools/krait-play/`), cloud/achievement engine, host PE32+ loader (`krait-pe-loader`), shader compiler (`krait-shader`), Velocity I/O (`krait-dstorage`), audio engine (`krait-xaudio2`), and all 21 compatibility crates in Rust (`crates/`). Keep only the host-FFmpeg GStreamer video decoder plugin (`runtime/gst_codec/`), the minimal cross-version FFmpeg ABI bridge (`crates/krait-xaudio2/src/xma2_ffi.c`), and the C11 GStreamer plugin unit test in ISO C11, and cross-compile 63 `kernel32`-only PE32+ override DLLs plus opt-in playtest PE binaries (`build/pe_play_dlls/`) in freestanding C (`dlls/pe_shims/`).
3. **Pure COM Proxying — Zero Vtable Patching:** Wrap `vkd3d-proton` objects behind COM proxy classes (`D3D12DeviceXProxy`, `D3D12CommandQueueXProxy`, etc.) with exact `QueryInterface` GUID routing and unknown-GUID diagnostics.
4. **Zero-Copy UMA First, Safe Fallback Second:** Use `VK_EXT_external_memory_host` / coherent `DEVICE_LOCAL | HOST_VISIBLE` memory on AMD APUs and ReBAR-enabled discrete GPUs, with a lock-free `mprotect`/`SIGSEGV` dirty-page shadow fallback (and optional `UFFD_USER_MODE_ONLY` tracker) on discrete GPUs without full ReBAR.
5. **Dual-Path Shader Pipeline:** Emit direct `GFX10.3 -> SSA IR -> SPIR-V 1.6` by default (`KRAIT_SHADER_BACKEND=spirv`), paired with an RDNA2-to-HLSL lifter (`KRAIT_SHADER_BACKEND=hlsl`) and persistent SHA-256 disk caching (`cache_v1.bin` + `krait-run bake`).
6. **Strict License & Clean-Room Hygiene:** Core code is `GPL-3.0-only`, upstreamable Wine/`vkd3d-proton` patches remain `LGPL-2.1-or-later`, and `shadPS4` (`GPL-2.0-only`) / `XWine1` (closed-source) are strictly excluded from code copying.

---

## Architectural Defaults

| Topic | Default Behavior | Override |
| :--- | :--- | :--- |
| **Smart Delivery target selection** | `Scarlett` → `PC` → `XboxOne` | `krait-run --target=scarlett\|pc\|xboxone` |
| **Console hardware profile** | **Series X** (16 GiB total: 10 GiB GPU-optimal + 6 GiB standard) | `krait-run --profile=series-s` or `KRAIT_PROFILE=series-s` |
| **Implementation language split** | **Rust** (`launcher/`, `gui/`, `tools/krait-inspect/`, `tools/krait-play/`, `crates/krait-*`), **C11** (`runtime/gst_codec/`, `crates/krait-xaudio2/src/xma2_ffi.c`, `tests/gst_codec_unit/`), **freestanding C** (`dlls/pe_shims/`) | — |
| **Shader translation backend** | Direct `GFX10.3 → SPIR-V 1.6` | `KRAIT_SHADER_BACKEND=hlsl`, `KRAIT_DXC_MODE=auto\|spirv\|dxil\|glslang` |
| **UMA fallback tracker** | `mprotect(PROT_READ)` + chained `SIGSEGV` handler | `KRAIT_UMA_TRACKER=uffd` (`UFFD_USER_MODE_ONLY`) |
| **`XGameRuntime` profile mode** | Offline-first local profile, saves, and achievements | `--online`, `--cloud-sync`, `--cloud-remote <spec>` |
| **Bundled game DLL staging** | Preserve nested game-bundled DLLs (always update `xgameruntime.dll`, plus `libHttpClient.GDK.dll`/`libHttpClient.dll` in offline mode) | `--override-bundled` or `KRAIT_OVERRIDE_BUNDLED=1` |
| **Proton video codec decoding** | Host-FFmpeg GStreamer plugin (`libgstkraitavdec.so`, 10 decoders) + Decodebin MP4 handler redirect | `--no-media-codec` or `KRAIT_NO_MEDIA_CODEC=1` |
