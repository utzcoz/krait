# 05 — Synthetic Test Suite, Headless CI, Diagnostics & Title Bring-Up

> **Back to:** [Design Index](./README.md) | [Master Plan](../PLAN.md)
> **Modules:** `tests/`, CI workflows, diagnostics hooks in `launcher/` and `dlls/`
> **Target Phases:** Phases 0–6 (continuous verification)

---

## 1. Clean-Room Synthetic Test Suite (`tests/`)

Because retail `.xvc` console titles cannot be redistributed or tested in public CI, **every subsystem must have a self-contained, clean-room test executable or unit suite** compiled directly from source in this repository.

| Test Suite | Toolchain | What It Validates | Exit Gate |
| :--- | :--- | :--- | :--- |
| **`tests/pe_subsystem/`** | `x86_64-w64-mingw32-g++` / `clang` with `-Wl,--subsystem,14` | Wine `ntdll` loads `IMAGE_SUBSYSTEM_XBOX (14)`, resolves GameCore API-sets, `kernelx` `XMemVirtualAlloc`/`Protect`, Zen 2 affinity mapping, `XSystemGetDeviceType`, and CoW OverlayFS write isolation | Process exits `0`; source dir hash unchanged |
| **`tests/d3d12x_smoke/`** | `mingw-w64` + DXIL shaders (`libdxcompiler.so`) | `D3D12XboxCreateDevice`, `xg_xs` swizzled texture layout & detiling (`SW_64KB_S/R_X`), `CreatePlacedResourceX` aliasing, `WriteBufferImmediate`, `PresentX` frame pacing | Readback framebuffer matches golden SHA-256; **0 Vulkan validation errors** |
| **`tests/shader_corpus/`** | Native Linux C++20 + `spirv-val` + headless Vulkan | Synthetic GFX10.3 microcode blobs (SOP/VOP/VOP3P, EXEC-mask branching/loops, SMEM/VMEM, MIMG, DS/LDS, Wave32 & Wave64) compiled via HLSL and Direct SPIR-V | 100% pass `spirv-val --target-env vulkan1.3`; golden SSBO/image hashes match |
| **`tests/dstorage_bench/`** | Native Linux + `mingw-w64` PE driver | `io_uring` async reads (`O_DIRECT` + buffered OverlayFS fallback), priority queue ordering, `zlib-ng` decompression, Vulkan BCPack compute output (BC1/BC3/BC4/BC5/BC6H/BC7) | Bit-exact match vs reference textures; UMA `PreKernelIo` hook verified under `UFFD_USER_MODE_ONLY` |
| **`tests/audio_xma2_opus/`** | Native Linux C++20 + `FAudio` null driver | `WAVE_FORMAT_XMA2` (`0x0166`) and `Opus` packet decoding, sample-accurate `PlayBegin`/`LoopBegin`/`LoopLength` transitions | RMS/SNR delta within tolerance; exact loop sample counts |

---

## 2. Headless CI Matrix

| CI Lane | Environment | Checks Executed |
| :--- | :--- | :--- |
| **Linux Host Build & Tools** | Ubuntu runner (CPU-only) | `cargo test` (`krait-run`, `krait-inspect`), CMake/Ninja build, license header check, clean-room path lint |
| **Headless Runtime (Software Vulkan)** | Ubuntu + patched Wine + Mesa **`lavapipe`** + **`VK_LAYER_KHRONOS_validation`** + **`spirv-val`** | `pe_subsystem`, `d3d12x_smoke`, `shader_corpus`, `dstorage_bench`, `audio_xma2_opus` |
| **GPU Matrix *(self-hosted / nightly)*** | **AMD RADV**, **NVIDIA**, **Intel ANV** | Full shader corpus + `d3d12x_smoke` + Tier 1 (`VK_EXT_external_memory_host`/ReBAR) & Tier 2 (`mprotect`/`UFFD_USER_MODE_ONLY`) UMA modes |

---

## 3. Diagnostics & Profiling Toolkit

### 3.1 Structured Logging (`KRAIT_LOG`)
```bash
KRAIT_LOG=loader=info,kernelx=debug,d3d12xs=trace,uma=warn,shader=debug krait-run /path/to/game
```
Available channels: `loader`, `kernelx`, `uma`, `d3d12xs`, `xg`, `shader`, `dstorage`, `gdk`, `audio`, `input`.
Set `KRAIT_LOG_FORMAT=json` for machine-parseable output written to `~/.local/share/krait/logs/<TitleId>/<timestamp>.log`.

### 3.2 Automatic Missing-Import & Stub-Call Summary
On process exit (or crash), the runtime emits `unimplemented_imports.json` alongside the session log:
- Every missing DLL/export/ordinal encountered at load time.
- Every invoked stub function, call count, and first caller RIP offset.

### 3.3 Crash Handler
- Intercepts unhandled Linux `SIGSEGV`/`SIGBUS` (outside valid Tier 2 UMA write-fault pages) and Wine VEH exceptions.
- Emits register state, resolved PE/Unix mixed backtrace, offending virtual address (with `UmaRegionRegistry` lookup annotation), and the **last executed `d3d12_xs` command list breadcrumb / PIX event stack**.

### 3.4 Graphics & Performance Profiling
- **`KRAIT_PIX_LABELS=1`:** Forwards `pixevt.dll` markers into `VK_EXT_debug_utils` labels for **RenderDoc** and **AMD Radeon GPU Profiler (RGP)**.
- **Per-frame Counters** (printed periodically with `KRAIT_STATS=1` and exportable to **MangoHud**):
  - FPS & frame time (p50 / p99)
  - Shader cache hit rate & HLSL / Direct SPIR-V compile stall count/ms
  - UMA Tier 2 dirty-page upload & GPU→CPU readback MB/s
  - `dstorage_xs` queue depth, `io_uring` & BCPack compute throughput MB/s

---

## 4. Title Bring-Up Runbook

Standard triage workflow when testing a user-supplied unpacked GameCore title:

1. **Static Inspection**
   ```bash
   krait-inspect /path/to/unpacked-title --emit-stubs /tmp/stubs
   ```
   Review `MicrosoftGame.config` target family, subsystem value (`14`), and list of missing imports/ordinals.

2. **First Offline Boot**
   ```bash
   KRAIT_LOG=loader=info,kernelx=debug,d3d12xs=info krait-run --offline /path/to/unpacked-title
   ```
   Confirm `ntdll` accepts the binary, `kernelx` completes CRT initialization, and CoW OverlayFS isolates writes.

3. **Triage First Fatal Error (One Layer at a Time)**
   - **Crash before `main()`:** Check `loader` log for missing DLLs/API-sets or TLS/PEB assumptions.
   - **Hang during init:** Check `gdk` log for unimplemented `XUser`/`XStore`/`XTaskQueue` async callbacks.
   - **Graphics device/PSO failure:** Enable `VK_LAYER_KHRONOS_validation`, check `d3d12xs` for missing `QueryInterface` GUIDs or `CreatePlacedResourceX` alignment issues.
   - **Corrupted/missing rendering:** Run `krait-run bake /path/to/unpacked-title`, inspect failed shader hashes in `shader` log, and capture a single frame in **RenderDoc** with `KRAIT_PIX_LABELS=1`.
   - **Loading stall / silent audio:** Check `dstorage` (BCPack / `O_DIRECT` fallback) and `audio` (`XMA2` `0x0166` / `Opus` decode logs).

4. **Record Compatibility Status**
   Log every tested title using the standardized compatibility rubric:

| Status | Definition |
| :--- | :--- |
| **`Nothing`** | Crashes or hangs before creating a graphics device or presenting a frame |
| **`Boots`** | Creates D3D12.X device and calls `PresentX` (blank/corrupted frames allowed) |
| **`Intro`** | Renders publisher/engine logos or opening cutscene |
| **`Menu`** | Reaches interactive main menu with working input |
| **`In-Game`** | Loads playable level/world with significant graphical, audio, or stability issues |
| **`Playable`** | Completable / stable gameplay with acceptable frame pacing and working saves/audio/input |
