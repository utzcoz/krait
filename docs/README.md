# Krait — Design Documentation Index

> **Project License:** GNU General Public License v3.0 (`GPL-3.0-only`, [LICENSE](../LICENSE))
> **Clean-Room Rule:** Zero Microsoft SDK headers, copyrighted DLLs, firmware blobs, retail keys, or game assets are permitted anywhere in this repository.

This directory contains the subsystem architecture documentation for **Krait**—an experimental GPL-3.0 Linux launcher for **Xbox PC (GDK / MSIXVC)** software via Valve Proton, paired with an experimental clean-room native Vulkan 1.3 / PE32+ host testbed for **Xbox Series X|S (Scarlett / GameCore)** API research. Retail encrypted `.xvc` console hypervisor packages and retail Xbox Series X|S / Xbox One (ERA) console title execution are not supported.

---

## Document Index

| Document | Scope | Primary Modules |
| :--- | :--- | :--- |
| [01-loader-and-runtime.md](./01-loader-and-runtime.md) | `krait-run` launcher (`--nvapi` NVAPI/DLSS/Reflex opt-in), `MicrosoftGame.config` parsing, CoW/RAM overlays, recursive bundled-DLL preservation, offline `libHttpClient` staging, GamingServices/AppModel/WinRT registry seeding & CA bundle staging, 20-decoder host-FFmpeg Proton GStreamer audio/video decoder plugin, native `krait-host` testbed (`IMAGE_SUBSYSTEM_XBOX (14)`), `kernelx`/`xmem` UMA registry, `xgameruntime` (incl. atomic `XGameSave`, invite/protocol URI callbacks, per-URL auth broker, PLM state machine), cloud save sync, Windows `wgs/containers.index` import/export & Policy v1 ECDSA signing, achievements, XSAPI/XAL/PlayFab (72-export GameChat2, optional `KRAIT_PLAYFAB_ONLINE` WinHTTP REST & `KRAIT_PARTY_LAN_PORT` `KPF1` UDP framing)/GamingServices/Console OS crates, 131 PE32+ shims (incl. Console/ERA `dxgi_x*`, `mmdevapi_x`, `mf*_x`, `bcrypt_x`, `crypt32_x`, `winhttp_x`, `sechost_x`, `xinputuap`, `acphal`, `*_app` CRT, AppModel Package Identity `l1-1-{0,1,2}`, core UWP/WinRT DLLs, Gaming API-sets, WinRT Store/Storage COM, `XAudio2_9Redist`, and `141`/`142`/`143` aliases), `krait-inspect`, runner installers | `launcher/`, `tools/krait-inspect/`, `crates/krait-pe-loader/`, `runtime/gst_codec/`, `xodus-patches/`, `crates/krait-*`, `dlls/pe_shims/` |
| [02-graphics-d3d12xs-uma.md](./02-graphics-d3d12xs-uma.md) | **Experimental native testbed (`--runtime=native`):** headless `ash` Vulkan 1.3 `krait-d3d12` prototype with flat C exports (`D3D12X*`), `CreatePlacedResourceX`, two-tier UMA Memory Manager (host-mem fast path + `mprotect`/`UFFD_USER_MODE_ONLY` fallback), off-screen `VkImage` `PresentX`, `xg_xs` GFX10.3 tiling & Vulkan compute detiler, DirectML Vulkan 1.3 compute backend (14 operator modes) & CPU fallback (26 ops), CPU/state-tracking `d3d11_x` | `crates/krait-d3d12/`, `crates/krait-xg/`, `crates/krait-directml/`, `crates/krait-console-os/` |
| [03-shader-pipeline-rdna2.md](./03-shader-pipeline-rdna2.md) | **Experimental shader prototype:** DXBC Xbox metadata stripping, synthetic `KRSH`/`SODB`/`GFX1` test containers, partial raw RDNA2 decoder, direct `SSA IR -> SPIR-V 1.6` emitter (default), HLSL lifter (`libdxcompiler.so` / `glslangValidator`), SHA-256 CRC32 disk cache (`cache_v1.bin`) + `krait-run bake`, standalone Mesh/VRS/Sampler Feedback/Ray Query SPIR-V 1.6 validation emitters, `dxcompiler_xs` reflection | `crates/krait-shader/`, `crates/krait-console-os/` |
| [04-storage-audio-input.md](./04-storage-audio-input.md) | **Experimental native crates & Proton shim differences:** Velocity I/O (`krait-dstorage` via `io_uring`, `flate2` `zlib`, 32-stream bit-interleaved GDeflate 1.0 CPU/GPU compute, synthetic `"BCPK"` rANS Vulkan 1.3 compute; DirectStorage 1.2/1.3 PE32+ shim with D3D12 upload-buffer copies and freestanding GDeflate/Zlib), offline console audio mixer (`krait-xaudio2`, `XMA2` via `xma2_ffi.c`, `libopus`, 7.1.4 bed + 3D Spatial Audio binaural engine, `acp.dll`), GameInput v0–v4 (`evdev` polling + Proton physical controller/KB/M bridge) | `crates/krait-dstorage/`, `crates/krait-xaudio2/`, `crates/krait-gameinput/`, `crates/krait-console-os/` |
| [05-testing-ci-and-bringup.md](./05-testing-ci-and-bringup.md) | Rust workspace tests (402 tests across 25 workspace crates), CMake/CTest suite (14 tests incl. C11 `gst_codec_unit_test`, `dstorage_gdeflate_unit_test`, `appmodel_winrt_unit_test`, `xblstorage_winrt_unit_test`, 131-DLL `pe_shims_verify`, and `pe_play_shims_verify`), headless `lavapipe` CI parity, release packaging (`packaging/`, `scripts/package_release.sh`, `.github/workflows/release.yml`), diagnostics (`KRAIT_LOG`, `unimplemented_imports.json`, crash handler), title bring-up runbook & live visual verification | `tests/`, `.github/workflows/`, `.githooks/`, `packaging/`, `scripts/` |
| [06-gameplay-automation.md](./06-gameplay-automation.md) | Zero-device-permission gameplay automation (`krait-play`), `KPG1` virtual XInput, `Windows.Gaming.Input` (`windows.gaming.input.dll`), and GameInput shims, in-prefix Win32 input bridge, active-window PNG & fast uncompressed `P6` PPM capture with downscaling (`--format=ppm --max-width`) and grid overlay, JSON playbooks, and closed-loop auto-play policies | `tools/krait-play/`, `dlls/pe_shims/` |
| [07-gpui-launcher.md](./07-gpui-launcher.md) | Native GPUI `0.3.0` desktop launcher (`krait-gui`) with Wayland/X11 backends, Xbox/Xodus account sync, parallel downloads, per-game lifecycle management, and runner installation | `gui/` |

---

## Core Architectural Principles

1. **Reuse Wine / Proton — Never Reinvent NT:** Real Xbox PC (GDK / MSIXVC) titles execute under Valve Proton (`--runtime=proton`), inheriting x86-64 execution, `ntdll`, TEB/PEB, SEH, `ntsync`, WinSock, BCrypt, DXVK/`vkd3d-proton`, and Wayland/X11 integration.
2. **Rust + Minimal C11 + Freestanding PE32+ Stack:** Implement the launcher, native GPUI desktop client (`gui/`), PE/manifest auditor, zero-permission gameplay automation daemon (`tools/krait-play/`), cloud/achievement engine, host PE32+ loader (`krait-pe-loader`), shader compiler (`krait-shader`), Velocity I/O (`krait-dstorage`), audio engine (`krait-xaudio2`), and all 21 compatibility crates in Rust (`crates/`). Keep only the host-FFmpeg GStreamer video decoder plugin (`runtime/gst_codec/`), the minimal cross-version FFmpeg ABI bridge (`crates/krait-xaudio2/src/xma2_ffi.c`), and the C11 GStreamer plugin unit test in ISO C11, and cross-compile 131 `kernel32`-only PE32+ override DLLs plus opt-in playtest PE binaries (`build/pe_play_dlls/`) in freestanding C (`dlls/pe_shims/`).
3. **Standalone Headless Vulkan 1.3 Prototype:** The experimental `krait-d3d12` crate creates its own headless `ash` Vulkan 1.3 device and exposes Krait-defined flat C exports (`D3D12X*`) and Krait GUIDs (`4B524101-...`) rather than wrapping `vkd3d-proton` objects; there is currently no `__wine_unix_call` bridge between Proton PE32+ shims and the Rust console crates.
4. **Zero-Copy UMA First, Safe Fallback Second:** In the native testbed, use `VK_EXT_external_memory_host` / coherent `DEVICE_LOCAL | HOST_VISIBLE` memory on AMD APUs and ReBAR-enabled discrete GPUs, with a lock-free `mprotect`/`SIGSEGV` dirty-page shadow fallback (and optional `UFFD_USER_MODE_ONLY` tracker) on discrete GPUs without full ReBAR.
5. **Dual-Path Shader Prototype:** Emit direct `SSA IR -> SPIR-V 1.6` by default (`KRAIT_SHADER_BACKEND=spirv`), paired with an HLSL lifter (`KRAIT_SHADER_BACKEND=hlsl`) and persistent SHA-256 disk caching (`cache_v1.bin` + `krait-run bake`).
6. **Strict License & Clean-Room Hygiene:** The entire repository is `GPL-3.0-only`, and `shadPS4` (`GPL-2.0-only`) / `XWine1` (closed-source) are strictly excluded from code copying.

---

## Architectural Defaults

| Topic | Default Behavior | Override |
| :--- | :--- | :--- |
| **Runtime backend** | `krait-gui` defaults to **`proton`**; `krait-run` CLI defaults to **`native`** (synthetic testbed) | `krait-run --runtime=proton\|wine\|native` |
| **Smart Delivery target selection** | `Scarlett` → `PC` → `XboxOne` | `krait-run --target=scarlett\|pc\|xboxone` |
| **Console hardware profile** | **Series X** (16 GiB total: 10 GiB GPU-optimal + 6 GiB standard) | `krait-run --profile=series-s` or `KRAIT_PROFILE=series-s` |
| **Implementation language split** | **Rust** (`launcher/`, `gui/`, `tools/krait-inspect/`, `tools/krait-play/`, `crates/krait-*`), **C11** (`runtime/gst_codec/`, `crates/krait-xaudio2/src/xma2_ffi.c`, `tests/gst_codec_unit/`), **freestanding C** (`dlls/pe_shims/`) | — |
| **Shader translation backend** | Direct `SSA IR → SPIR-V 1.6` | `KRAIT_SHADER_BACKEND=hlsl`, `KRAIT_DXC_MODE=auto\|spirv\|dxil\|glslang` |
| **UMA fallback tracker** | `mprotect(PROT_READ)` + chained `SIGSEGV` handler | `KRAIT_UMA_TRACKER=uffd` (`UFFD_USER_MODE_ONLY`) |
| **`XGameRuntime` profile mode** | Offline-first local profile, saves, and achievements | `--online`, `--cloud-sync`, `--cloud-remote <spec>` |
| **Bundled game DLL staging** | Preserve nested game-bundled DLLs (always update `xgameruntime.dll`, plus `libHttpClient.GDK.dll`/`libHttpClient.dll` in offline mode) | `--override-bundled` or `KRAIT_OVERRIDE_BUNDLED=1` |
| **Proton video codec decoding** | Host-FFmpeg GStreamer plugin (`libgstkraitavdec.so`, 20 decoders: 10 video + 10 audio) + Decodebin MP4 handler redirect (and ASF/WMV/WMA when the Proton build bundles `libgstasf.so`) | `--no-media-codec` or `KRAIT_NO_MEDIA_CODEC=1` (ASF routing: `KRAIT_NO_ASF_DECODEBIN=1`) |
