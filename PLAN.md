# Krait — Engineering Plan: Running Xbox Series X|S & Xbox PC Games on Linux

> **Project License:** GNU General Public License v3.0 ([`LICENSE`](./LICENSE))
> **Design Docs:** See [docs/README.md](./docs/README.md) for detailed subsystem design specifications.
> **Upstream Patch Exception:** Patches targeting Wine/Proton (`wine-patches/`), `vkd3d-proton` (`vkd3d-patches/`), and upstream contributions to `xodus-gaming/xgameruntime` are isolated under **LGPL-2.1+** so they remain upstreamable without license friction.
> **Clean-Room Policy:** Zero Microsoft SDK headers, copyrighted DLLs, firmware blobs, retail keys, or game assets are ever committed to this repository.

---

## 1. Executive Summary & Vision

The goal of this project is to run **Xbox Series X|S (Scarlett / GameCore)** console titles and **Xbox PC (GDK / MSIXVC)** games on Linux with a seamless, Proton-like experience—installable in Steam (`compatibilitytools.d`), Heroic, and Lutris, and tuned for desktop Linux and Steam Deck / Gamescope.

Because Xbox Series X|S uses an **x86-64 AMD Zen 2 CPU**, an **AMD RDNA 2 (GFX10.3) GPU**, and a stripped-down **Windows NT–derived OS (GameCore)**, full CPU hardware emulation is unnecessary. Instead, this project builds a **GPL-3.0 compatibility/translation layer** anchored on:

- **Native x86-64 execution** through a patched **Wine / Valve Proton** runtime (`ntdll`, TEB/PEB, SEH, `ntsync`, WinSock, BCrypt, Wayland/X11).
- **Vulkan 1.3 graphics** via **`vkd3d-proton`** extended with console-specific D3D12.X shims (`d3d12_xs.dll`), UMA memory tracking, GFX10.3 texture tiling (`xg_xs.dll` over Mesa `addrlib`), and a dual-path RDNA2 shader pipeline.
- **Direct reuse/porting of GPL-3.0/LGPL-3.0/permissive open-source work**—avoiding reinventing solved problems while strictly respecting incompatible licenses (notably **no code copying from GPL-2.0-only `shadPS4`**).

---

## 2. Dual-Track Scope Strategy

A single Linux runtime can serve two distinct Xbox binary formats that share the same core service layer (`xgameruntime.dll`, `gameinput.dll`, `XCurl.dll`, `xaudio2_9.dll`):

| Dimension | Track A (Primary Target): Xbox Series X\|S Console | Track B (Immediate Usability + Shared Services): Xbox PC / Game Pass |
| :--- | :--- | :--- |
| **Platform / Model** | Scarlett / GameCore / GDKX | PC GDK / Play Anywhere (`.msixvc` / `.msixvc2`) |
| **Executable Format** | x86-64 PE, `IMAGE_SUBSYSTEM_XBOX` (`14` / `0x0E`), `MicrosoftGame.config` | x86-64 PE, standard Win32 GUI (`2`) + GDK |
| **Core DLL Surface** | `kernelx.dll`, `xmem.dll`, `d3d12_xs.dll`, `xg_xs.dll`, `dstorage_xs.dll`, `xgameruntime.dll`, `gameinput.dll`, `XCurl.dll`, `xaudio2_9.dll`, `etwplus.dll`, `pixevt.dll` | Standard `kernel32.dll`, `d3d12.dll` + `xgameruntime.dll`, `gameinput.dll`, `XCurl.dll`, `xaudio2_9.dll` |
| **Shaders** | Often **precompiled AMD RDNA2 (GFX10.3) ISA** + serialized PSOs / SODBs (sometimes embedded DXIL) | Standard **DXIL** (already handled by `vkd3d-proton`) |
| **Memory Model** | 10/16 GB Unified Memory Architecture (UMA), `XMemVirtualAlloc`, `CreatePlacedResourceX` | Standard split CPU RAM / GPU VRAM heaps |
| **Storage / Compression** | Velocity I/O (`dstorage_xs.dll`), Zlib + **BCPack** GPU texture compression | Standard Win32 / PC DirectStorage |
| **Legal Content Availability** | **Severely limited** — retail `.xvc` hypervisor encryption remains unbroken; Track A operates strictly on user-supplied unpacked/decrypted titles, Dev Mode / homebrew builds, and synthetic clean-room test suites | **Available today** — legal downloads via the user's Microsoft/Xbox account using `xodus-gaming/xodus` |

**Why dual-track wins:** Track B delivers working retail Xbox PC / Game Pass titles on Linux early while stress-testing the exact `XGameRuntime`, `XUser`, `XGameSave`, `XCurl`, and `GameInput` stack required by Track A.

---

## 3. Open-Source Ecosystem Analysis & GPL-3.0 License Compatibility Matrix

Adopting **GPL-3.0** unlocks direct code reuse and porting from the strongest existing open-source Xbox Series X|S compatibility layers (`xvalkyrie`, `OpenEra`, `WinDurango`, and `xodus`).

### 3.1 Direct GPL-3.0 / LGPL-3.0 Reuse & Porting Candidates

| Project | Target | Language / License | Current Linux Support | Role & Reuse Strategy |
| :--- | :--- | :--- | :--- | :--- |
| **`sammwyy/xvalkyrie`** | Xbox One (Durango) & **Series X\|S (Scarlett)** | C++20 / Python, **GPL-3.0** | CLI/inspection on Linux; runtime is Windows-only | Active (~255 stars). Implements `xvboot` runner architecture, `src/analysis/` PE import inspection, `kernelx`/`d3d12_xs`/`dstorage` shims, and RDNA2→HLSL shader translator (early Series X\|S playables). **Primary reference and GPL-3.0 porting source** for Scarlett shims and HLSL shader lifting. |
| **`PlutonusDev/OpenEra`** | **Series X\|S (GameCore)** & Xbox One (ERA) | C++20, **GPL-3.0** | Windows-only (native D3D12) | Active clean-room runtime (~237 stars, v0.1.x). Well-structured `src/Core/`, `src/Loader/`, `src/Kernel/` (`ShimModule` framework), `src/Graphics/` (`d3d12_xs`), SHA-256 shader cache, ahead-of-time `bake`, and CoW filesystem overlay. **Reusable patterns and GPL-3.0 code** for `ShimModule`, caching, and CoW isolation. |
| **`WinDurango/WinDurango`** | Xbox One (Durango ERA) | C++ / C#, **LGPL-3.0** | No (tightly coupled to Windows UWP/WinRT) | Most mature open-source Xbox One compatibility layer (boots several retail Xbox One titles). UWP coupling prevents direct Linux porting, but **`KernelX`/`D3D12.X` ABI logic is GPL-3.0-compatible** reference/code. |
| **`xodus-gaming/xodus`** | Xbox PC / Game Pass (`MSIXVC`) | Rust, **GPL-3.0** | **Yes** (Linux & macOS) | Solves Microsoft/Xbox Live SISU auth (`xal-rs`), license acquisition, and `MSIXVC` container parsing/decryption. **Core Track B dependency.** |
| **`xodus-gaming/xgameruntime`** | PC GDK (`xgameruntime.dll`) | C++, **LGPL-2.1** | **Yes** (Wine/Proton) | Open-source Wine/Proton implementation of `xgameruntime.dll` (plus clean-room `xgameruntime-docs`). **Shared GDK runtime base** for both Track A and Track B. |

### 3.2 Permissive & LGPL-2.1+ Core Infrastructure (100% GPL-3.0 Compatible)

| Component | License | Role in Krait |
| :--- | :--- | :--- |
| **Wine / Valve Proton** | **LGPL-2.1+** | Provides ~80% of GameCore OS: x86-64 PE execution, `ntdll`, TEB/PEB, SEH, `ntsync`, WinSock, BCrypt, Wayland/X11, baseline `gameinput.dll`. |
| **`vkd3d-proton`** | **LGPL-2.1+** | D3D12 + DXIL (`dxil-spirv`) → Vulkan 1.3 (DXR 1.1, Mesh Shaders, VRS Tier 2, Sampler Feedback, SM 6.6 bindless descriptors). |
| **Mesa `amd/addrlib` & Mesa ACO** | **MIT** | Canonical AMD GFX10.3 (RDNA2) texture swizzling/tiling math (`SW_4KB_S`, `SW_64KB_S/D/R_X`, pipe-XOR `_T`/`_X` modes) and RDNA2 ISA tables. |
| **LLVM AMDGPU & DirectXShaderCompiler (DXC)** | **Apache-2.0 WITH LLVM-exception / NCSA** | RDNA2 ISA decoding reference and native Linux `libdxcompiler.so` supporting both `HLSL → DXIL` and `HLSL → SPIR-V` (`-spirv`). |
| **`POMXARK/bcpack-gpu-sdk`** | **MIT OR Apache-2.0** | Clean-room Xbox Series BCPack (multi-mode rANS + BC1–BC7) **Vulkan 1.3 SPIR-V compute kernels** and Gfx10 detiler. |
| **`emoose/xvdtool`** | **MIT** | Inspecting and unpacking unencrypted/dev `.xvd` and `.xvc` packages. |
| **`FAudio`** | **zlib** | Mature `XAudio2` / `X3DAudio` / `XAPO` reimplementation (already shipped in Proton). |
| **`FFmpeg` (`libavcodec`)** | **LGPL-2.1+** | Software decoding for Xbox `XMA2` audio streams. |
| **`libopus`** | **BSD-3-Clause** | Software decoding for Series X\|S hardware-offloaded `Opus` (XAPU) audio streams. |
| **`zlib-ng`** | **zlib** | High-throughput multi-threaded RFC 1950 Zlib decompression for `dstorage_xs.dll`. |
| **`SDL3`** | **zlib** | Cross-platform controller input, rumble, and impulse-trigger routing for `gameinput.dll`. |
| **`Weather-OS/WineGDK` / `GDK-Proton`** | Reference (evolved into Xodus) | Packaging patterns for Proton GDK prefixes, `XCurl.dll`, and WinRT shims. |

### 3.3 Explicit License Boundaries & Do-Not-Copy Rules

> [!WARNING]
> **GPL-2.0-only Incompatibility (`shadPS4`):** `shadps4-emu/shadPS4` is licensed under **GPL-2.0-only**, which is **legally incompatible with GPL-3.0**. **DO NOT copy, adapt, or translate any source code from `shadPS4`.** Treat it strictly as a high-level architectural reference for AMD GPU ISA→SPIR-V pipelines and GPU memory synchronization strategies.

- **`XWine1` core is closed-source:** Do not depend on it. Only `XWine1/SlimEra` is open-source, serving as proof-of-concept that non-UWP Win32 ERA DLL shimming works under Wine on Linux.
- **Upstreamable Patch Isolation:** Any modifications inside `wine-patches/` and `vkd3d-patches/`, plus upstream contributions to `xodus-gaming/xgameruntime`, must carry **LGPL-2.1+** headers and remain cleanly separated from GPL-3.0 code in `dlls/`, `launcher/`, and `shaders/`.
- **Notice Preservation:** Every file adapted from `xvalkyrie`, `OpenEra`, `WinDurango`, or `xodus` must preserve original copyright notices, license headers, and be cataloged in `THIRD-PARTY.md`.

---

## 4. Target System Architecture

```mermaid
flowchart TD
    User["User / Steam / Heroic / Lutris"]
    Launcher["krait-run Launcher (MicrosoftGame.config + CoW OverlayFS)"]
    Xodus["xodus-gaming/xodus (Track B MSIXVC + SISU Auth)"]
    Game["Xbox Game Binary (x86-64 PE: SUBSYSTEM_XBOX 14 or PC GDK)"]

    User --> Launcher
    Launcher --> Xodus
    Launcher --> Game

    Game --> WineNT["Patched Wine / Proton (ntdll SUBSYSTEM_XBOX + API-sets + ntsync)"]
    Game --> KernelX["kernelx.dll / xmem.dll (UMA VA Registry, Zen 2 Affinity, QPC)"]
    Game --> GDK["xgameruntime.dll / XCurl.dll (Offline Profile + Local XGameSave + Optional SISU)"]
    Game --> D3D12XS["d3d12_xs.dll (D3D12XboxCreateDevice, CreatePlacedResourceX, PresentX)"]
    Game --> XGXS["xg_xs.dll (Mesa addrlib GFX10.3 Tiling & Swizzling)"]
    Game --> DSXS["dstorage_xs.dll (io_uring + zlib-ng + Vulkan BCPack Compute)"]
    Game --> Media["gameinput.dll (SDL3/Proton) & XAudio2 (FAudio + FFmpeg XMA2 + libopus)"]

    D3D12XS -->|"Embedded DXIL"| VKD3D["vkd3d-proton-xs (D3D12 to Vulkan 1.3)"]
    D3D12XS -->|"Precompiled RDNA2 ISA"| ShaderPipe["Dual-Path Shader Pipeline (HLSL: HLSL+DXC / Direct SPIR-V: Direct SPIR-V + Cache)"]
    ShaderPipe --> VKD3D
    KernelX -.->|"UMA Page/Dirty Tracking"| VKD3D
    DSXS -.->|"Async Compute Zero-Copy Upload"| VKD3D

    VKD3D --> Vulkan["Linux Vulkan 1.3 Drivers (RADV / NVIDIA / Intel ANV / lavapipe CI)"]
    WineNT --> Linux["Linux Kernel (io_uring, ntsync, Wayland/X11, PipeWire)"]
    Media --> Linux
```

### 4.1 Subsystem Breakdown

1. **`krait-run` Launcher & Container UX (`launcher/`, `tools/`)**
   - Parses `MicrosoftGame.config` (executable entry point, title ID, identity, logo/splash, supported device family).
   - Mounts the game directory read-only and layers an **OverlayFS / FUSE copy-on-write** writable directory (modeled on `OpenEra`) so original game files are never modified.
   - Manages isolated Wine/Proton prefixes, virtual drive mappings (`G:\` game, `T:\` temp, `D:\` persistent data), and `KRAIT_LOG` channel filtering.
   - Bundles **`krait-inspect`**: PE analyzer that inspects imports/ordinals/subsystem flags of unpacked GameCore binaries, compares against implemented exports, and emits tracing stubs for unknown/telemetry APIs.
   - Exports a drop-in Steam **`compatibilitytools.d/Proton-Krait`** manifest plus Heroic/Lutris runner metadata.
   - Integrates `xodus` for Track B `MSIXVC` download, license acquisition, and launching.

2. **Patched Wine / Proton Loader (`wine-patches/`, LGPL-2.1+)**
   - Extends `ntdll` PE loader (`loader.c` / `virtual.c`) to accept **`IMAGE_SUBSYSTEM_XBOX` (`14` / `0x0E`)** without failing subsystem validation.
   - Initializes GameCore-compatible PEB/TEB expectations and routes GameCore API-set DLL redirections.
   - Exposes a minimal Wine Unix-call bridge (`__wine_unix_call`) so PE compatibility DLLs (`dstorage_xs`, `kernelx`, `d3d12_xs`) can invoke native Linux `io_uring`, `userfaultfd`, `zlib-ng`, `libdxcompiler.so`, and Vulkan interop directly.

3. **`kernelx.dll` & `xmem.dll` (`dlls/kernelx/`, `dlls/xmem/`)**
   - Centralized **Unified Memory Registry**: implements `XMemVirtualAlloc`, `XMemVirtualFree`, `XMemProtect`, tracking virtual address ranges, `MEM_GRAPHICS` / `PAGE_GPU_COHERENT` attributes, and 64 KiB / 2 MiB page metadata.
   - **Zen 2 CPU topology spoofing**: reports 7 title cores / 14 hardware threads with deterministic affinity masks, plus `XSystemGetDeviceType` (selectable Series X vs. Series S profile).
   - High-resolution QPC/RDTSC timing compatibility, fibers/synchronization forwarding onto Wine/`ntsync`, and title/temp/persistent storage path mapping.
   - Tracing no-op shims for `etwplus.dll` and `pixevt.dll` telemetry imports.

4. **`d3d12_xs.dll` & `vkd3d-proton-xs` (`dlls/d3d12_xs/`, `vkd3d-patches/`)**
   - **`D3D12XboxCreateDevice`**: selects the target Vulkan adapter via `vkd3d-proton`, exposes Series X|S D3D12 Ultimate feature caps, and initializes the UMA Memory Manager.
   - **`CreatePlacedResourceX` + UMA Memory Manager**:
     - *Fast path (AMD APUs such as Steam Deck / Ryzen AI, and ReBAR-enabled discrete GPUs):* maps host VA ranges using `VK_EXT_external_memory_host` or coherent `DEVICE_LOCAL | HOST_VISIBLE` allocations for near-zero-copy CPU↔GPU coherence.
     - *Fallback path (non-ReBAR discrete GPUs):* maintains shadow Vulkan GPU buffers paired with **`userfaultfd` / `mprotect` dirty-page tracking**, flushing modified pages on `ExecuteCommandLists`, `FlushCpuCache`, and `InsertWaitUntilIdle`.
   - **`PresentX` / `RegisterFrameEventsX` / `WaitFrameEventX`**: backed by a managed DXGI/Vulkan swapchain supporting Wayland/X11, VRR, frame-pacing events, and HDR10 metadata.
   - **`ID3D12GraphicsCommandListX`**: shims `WriteBufferImmediate`, inline root/resource bindings, hardware fence/kickoff semantics, and suspend/resume stubs.

5. **`xg_xs.dll` — Texture Tiling & Swizzling (`dlls/xg_xs/`)**
   - Vendors MIT-licensed **Mesa `amd/addrlib`** (GFX10.3 tables).
   - Implements `XGCreateTextureComputer`, `XGSuggestSwizzleMode`, and CPU/compute linear↔tiled conversion covering `SW_4KB_S`, `SW_64KB_S`, `SW_64KB_D`, `SW_64KB_R_X`, and `_T`/`_X` pipe-XOR swizzle modes.

6. **Dual-Path RDNA2 (GFX10.3) Shader Pipeline (`shaders/rdna2-spirv/`)**
   - Parses `D3D12_SHADER_BYTECODE`, Xbox PSO blobs, and State Object Databases (SODBs):
     - Embedded **DXIL** → strip console-only metadata chunks → pass directly to `vkd3d-proton` (`dxil-spirv`).
     - Precompiled **RDNA2 (GFX10.3) ISA** → route through the dual-path pipeline:
   - **HLSL Lifter (Fast Bring-Up — Phase 4):** Port/adapt GPL-3.0 **RDNA2 → HLSL** lifting from `xvalkyrie` / `OpenEra`. Compile emitted HLSL with native Linux **`libdxcompiler.so`** → DXIL → `vkd3d-proton`. Persist results in a **SHA-256 disk shader cache** and support ahead-of-time pre-translation via `krait-run bake`.
   - **Direct SPIR-V (Native Linux Performance Path — Phase 6):** Eliminate the `HLSL → DXIL → dxil-spirv → SPIR-V` double-compilation bottleneck by first targeting `dxc -spirv` directly and then evolving into a **direct GFX10.3 ISA → SSA IR → SPIR-V recompiler** built on MIT/Apache-2.0 Mesa/LLVM ISA tables, injected straight into `vkd3d-proton-xs` Vulkan pipeline creation.
   - **Hard Shader Requirements:**
     - Accurate **Wave32 and Wave64** subgroup semantics (`VK_KHR_shader_subgroup_*`).
     - **EXEC-mask CFG structurization** (`S_AND_SAVEEXEC`, `S_CBRANCH_EXECZ`, loop/merge reconstruction).
     - **Root-signature & user-data SGPR ABI** recovery → `VK_EXT_descriptor_buffer` / SM 6.6 bindless descriptor heaps + `VK_KHR_buffer_device_address`.
     - Progressive feature enablement: VS/PS/CS → Geometry/Tessellation → **Mesh Shaders**, **VRS Tier 2**, **Sampler Feedback Streaming**, and **DXR 1.1** ray tracing.

7. **`dstorage_xs.dll` — Velocity I/O (`dlls/dstorage_xs/`)**
   - Implements `IDStorageFactoryX`, `IDStorageQueueX`, and real-time priority queues backed by Linux **`io_uring`** async NVMe reads.
   - General decompression (`ZLIB`): multi-threaded **`zlib-ng`** (RFC 1950).
   - GPU texture decompression (**BCPack**): async **Vulkan 1.3 compute shaders** adapted from `POMXARK/bcpack-gpu-sdk` (multi-mode rANS + BC1–BC7) chained with `addrlib` Gfx10 detiling for zero-copy texture upload.

8. **`xgameruntime.dll` & `XCurl.dll` (`dlls/xgameruntime/`, `third_party/xgameruntime`)**
   - Built on **`xodus-gaming/xgameruntime`** (LGPL-2.1).
   - **Offline-first console profile mode (default for Track A):** local virtual gamertag, local file-backed `XGameSave` provider, mocked entitlements/licensing so console titles never deadlock waiting on Xbox Live.
   - **Optional online mode (Track B / supported titles):** delegates token exchange and licensing to `xodus` SISU auth (`xal-rs`) and routes HTTPS via OpenSSL-backed `XCurl.dll`.

9. **Input & Audio (`dlls/gameinput_x/`, `dlls/xaudio2_x/`)**
   - **`gameinput.dll`**: wired to Proton `GameInput` + **SDL3** for Xbox controllers, rumble, impulse triggers, and keyboard/mouse.
   - **Audio**: `XAudio2` / `X3DAudio` → **`FAudio`**; intercept **`XMA2`** compressed buffers → **`FFmpeg` (`libavcodec`)** PCM decode; intercept hardware **`Opus`** (XAPU) → **`libopus`** decode.

---

## 5. Repository Layout & Build Toolchain

### 5.1 Directory Structure

```text
krait/
├── LICENSE                     # GPL-3.0 (project-wide license)
├── PLAN.md                     # This engineering plan
├── THIRD-PARTY.md              # Attributions, upstream commits & license table
├── CONTRIBUTING.md             # Clean-room rules & LGPL-2.1+ patch guidelines
├── Cargo.toml                  # Rust workspace (launcher, tools, xodus glue)
├── CMakeLists.txt              # Top-level C++20 / Wine PE / shader build
├── launcher/                   # krait-run CLI, MicrosoftGame.config, OverlayFS, Steam tool manifest
├── tools/
│   └── krait-inspect/          # PE subsystem/import analyzer & tracing stub generator
├── wine-patches/               # LGPL-2.1+ Wine/Proton patchset (SUBSYSTEM_XBOX, API-sets, Unix calls)
├── vkd3d-patches/              # LGPL-2.1+ vkd3d-proton-xs hooks (direct SPIR-V, UMA, PresentX)
├── dlls/
│   ├── kernelx/                # XMemVirtualAlloc, Zen 2 topology, title APIs
│   ├── xmem/                   # Unified Memory Registry & page metadata
│   ├── d3d12_xs/               # D3D12.X COM proxies, UMA manager, PresentX
│   ├── xg_xs/                  # GFX10.3 texture tiling/swizzling over Mesa addrlib
│   ├── dstorage_xs/            # io_uring + zlib-ng + Vulkan BCPack compute queues
│   ├── gameinput_x/            # SDL3 / Proton GameInput bridge
│   ├── xaudio2_x/              # FAudio + FFmpeg XMA2 + libopus XAPU hooks
│   ├── etwplus/                # Telemetry tracing stubs
│   └── pixevt/                 # PIX event marker stubs (optional RenderDoc hook)
├── shaders/
│   └── rdna2-spirv/            # HLSL (RDNA2->HLSL->DXC) & Direct SPIR-V (GFX10.3->SSA IR->SPIR-V)
├── third_party/                # Submodules: vkd3d-proton, mesa-addrlib, xgameruntime, bcpack-gpu-sdk, zlib-ng
├── tests/
│   ├── pe_subsystem/           # Synthetic IMAGE_SUBSYSTEM_XBOX (14) test binaries
│   ├── d3d12x_smoke/           # DXIL + CreatePlacedResourceX + xg_xs + PresentX test app
│   ├── shader_corpus/          # Synthetic RDNA2 GFX10.3 ISA -> golden SPIR-V / pixel hashes
│   └── dstorage_bench/         # io_uring + Zlib + BCPack validation tests
└── docs/                       # ABI notes, UMA design, shader ABI specs, compatibility tracker
```

### 5.2 Linux Build Toolchain

| Tool / Library | Purpose | Current Host Status |
| :--- | :--- | :--- |
| `git`, `cmake`, `meson`, `ninja`, `clang`, `g++` | Build orchestration & C++20 host/Unix compilation | Installed |
| `rustc`, `cargo` | `krait-run`, `krait-inspect`, and `xodus` integration | Installed |
| `wine`, `vulkaninfo` | Baseline runtime verification & Vulkan inspection | Installed |
| `mingw-w64` (`x86_64-w64-mingw32-gcc` / `clang` PE target) | Cross-compiling Wine PE DLLs & synthetic `SUBSYSTEM_XBOX` tests | **To install** |
| `vulkan-headers`, `libvulkan-dev`, `spirv-tools` (`spirv-val`) | Vulkan 1.3 headers, validation layers & SPIR-V validation | **To install** |
| `libdxcompiler` (DXC for Linux) | Native `HLSL → DXIL` and `HLSL → SPIR-V` compilation | **To install** |
| `liburing-dev`, `libavcodec-dev`, `libopus-dev`, `libsdl3-dev` | `dstorage_xs`, `XMA2`, `Opus`, `GameInput` native libs | **To install** |
| `mesa-vulkan-drivers` (`lavapipe` + `RADV`) | Headless CI software Vulkan & AMD GPU testing | **To install / verify** |

*(Equivalents are available on Ubuntu/Debian via `apt`, Arch via `pacman`, and Fedora via `dnf`.)*

---

## 6. Phased Roadmap

### Phase 0 — Clean-Room Foundation, Build System & Synthetic Test Harness (Weeks 1–2)
- **Objectives:** Establish legal hygiene, reproducible cross-compilation, and automated testing before porting any runtime code.
- **Deliverables:**
  - `git init`, GPL-3.0 `LICENSE`, `THIRD-PARTY.md`, `CONTRIBUTING.md`, `CMakeLists.txt`, `Cargo.toml`.
  - `tools/krait-inspect`: scans any unpacked GameCore PE executable, dumps subsystem/imports/ordinals, and emits C++ tracing stubs.
  - `tests/pe_subsystem/`: clean-room `x86_64-w64-mingw32` / `clang` test binaries linked with `--subsystem=14` (`IMAGE_SUBSYSTEM_XBOX`).
- **Dependencies:** `mingw-w64` toolchain installed.
- **Exit Criterion:** Clean CI/local build produces `krait-inspect` and synthetic `IMAGE_SUBSYSTEM_XBOX` test PEs; `krait-inspect` accurately reports all test imports and generates compilable stub DLLs.

### Phase 1 — Wine Loader Patch, `krait-run` Launcher & `kernelx` Bring-Up (Weeks 3–6)
- **Objectives:** Boot `IMAGE_SUBSYSTEM_XBOX (14)` executables natively inside patched Wine on Linux.
- **Deliverables:**
  - `wine-patches/` (LGPL-2.1+): `ntdll` accepts subsystem `14`, GameCore API-set forwards, drive mapping (`G:\`, `T:\`, `D:\`), `__wine_unix_call` bridge.
  - `launcher/` (`krait-run`): parses `MicrosoftGame.config`, creates CoW OverlayFS over read-only game dir, manages Wine prefix and `KRAIT_LOG`.
  - `dlls/kernelx/`, `dlls/xmem/`, `dlls/etwplus/`, `dlls/pixevt/`: UMA registry (`XMemVirtualAlloc`/`Free`/`Protect`), Zen 2 topology (7C/14T), Series X/S device profile, QPC timers, telemetry stubs.
- **Dependencies:** Phase 0.
- **Exit Criterion:** Synthetic `IMAGE_SUBSYSTEM_XBOX` PE binary launches via `krait-run` on Linux, allocates/protects tracked graphics memory, spawns affinitized threads, writes to CoW storage without mutating the source dir, and passes headless CI.

### Phase 2 — Track B PC GDK Integration (`xodus` + `xgameruntime`) (Months 2–3)
- **Objectives:** Deliver real retail Xbox PC / Game Pass usability early while validating the shared GDK service stack.
- **Deliverables:**
  - Submodule/integrate `xodus-gaming/xodus` (GPL-3.0) and `xodus-gaming/xgameruntime` (LGPL-2.1) + OpenSSL-backed `XCurl.dll`.
  - Add **offline-first console profile mode** (local gamertag, local `XGameSave`, mocked entitlements) alongside optional SISU online auth.
  - Wire Proton `gameinput.dll` / SDL3 controller support into custom Proton build.
- **Dependencies:** Phase 1 prefix manager (can run in parallel with Phase 3).
- **Exit Criterion:** Launch and play a user-owned retail Xbox PC GDK (`MSIXVC`) title on Linux via `krait-run` with working audio, controller input, and persistent saves.

### Phase 3 — Graphics v1: `d3d12_xs` over `vkd3d-proton` + `xg_xs` (`addrlib`) (Months 2–5)
- **Objectives:** Stand up full console D3D12.X API surface on top of Vulkan 1.3 via `vkd3d-proton`.
- **Deliverables:**
  - Port/adapt GPL-3.0 `d3d12_xs` COM proxy logic (`xvalkyrie` / `OpenEra` / `WinDurango`) covering `D3D12XboxCreateDevice`, `CreatePlacedResourceX`, `PresentX`, `RegisterFrameEventsX`, `WaitFrameEventX`, and `ID3D12GraphicsCommandListX` (`WriteBufferImmediate`, inline bindings, fences).
  - Build the **UMA Memory Manager** (ReBAR/`VK_EXT_external_memory_host` fast path + `userfaultfd`/`mprotect` dirty-page shadow fallback).
  - Implement `dlls/xg_xs/` over vendored MIT Mesa `amd/addrlib` (GFX10.3 `SW_4KB_S`, `SW_64KB_S/D/R_X`, `_X`/`_T` pipe-XOR modes).
- **Dependencies:** Phase 1 (`xmem` UMA registry).
- **Exit Criterion:** Clean-room `SUBSYSTEM_XBOX` D3D12.X test app (`tests/d3d12x_smoke`) renders `xg_xs`-swizzled textures via `CreatePlacedResourceX` + `PresentX` with zero Vulkan validation errors on AMD RADV, NVIDIA, and headless `lavapipe` in CI.

### Phase 4 — HLSL RDNA2 Shader Lifting & First Console Titles Booting (Months 4–8)
- **Objectives:** Run real GameCore titles shipping precompiled RDNA2 (GFX10.3) ISA shaders.
- **Deliverables:**
  - Shader/PSO/SODB container parser (fast-path embedded DXIL → `vkd3d-proton`).
  - Port/adapt GPL-3.0 RDNA2→HLSL translator (`xvalkyrie` / `OpenEra`) targeting native Linux `libdxcompiler.so` → DXIL → `vkd3d-proton`.
  - Persistent SHA-256 disk shader cache + `krait-run bake` ahead-of-time shader pre-translation CLI.
- **Dependencies:** Phase 3.
- **Exit Criterion:** Automated GFX10.3 VS/PS/CS shader corpus passes `spirv-val` and golden-image comparison; initial unpacked 2D/indie Series X\|S titles boot to menu/gameplay on Linux.

### Phase 5 — Velocity I/O (`dstorage_xs` + BCPack) & Console Audio (`XMA2` / `Opus`) (Months 6–10)
- **Objectives:** Support Series X\|S streaming compression and proprietary console audio codecs.
- **Deliverables:**
  - `dlls/dstorage_xs/`: `IDStorageFactoryX` / `IDStorageQueueX` / priority queues over Linux `io_uring`, multi-threaded `zlib-ng`, and Vulkan 1.3 async compute **BCPack** kernels adapted from `POMXARK/bcpack-gpu-sdk` + `addrlib` detiling.
  - `dlls/xaudio2_x/`: `FAudio` routing plus `FFmpeg` (`libavcodec`) `XMA2` decoder and `libopus` hardware-`Opus` (XAPU) decoder.
- **Dependencies:** Phase 3 (`d3d12_xs` Vulkan compute queue interop).
- **Exit Criterion:** End-to-end streaming test (`tests/dstorage_bench`) decodes Zlib and BCPack textures directly into GPU memory without CPU stalls; `XMA2` and `Opus` streams decode cleanly alongside `FAudio` spatial output.

### Phase 6 — Direct RDNA2→SPIR-V (`vkd3d-proton-xs`), Advanced RDNA2 & Linux Gaming UX (Months 9–15+)
- **Objectives:** Achieve high-performance AAA shader execution and turnkey Linux desktop / Steam Deck usability.
- **Deliverables:**
  - `vkd3d-patches/` (LGPL-2.1+): direct SPIR-V pipeline injection hook bypassing DXIL round-tripping.
  - Direct **GFX10.3 ISA → SSA IR → SPIR-V** recompiler (built on MIT/Apache-2.0 Mesa/LLVM ISA tables) with full Wave32/Wave64, EXEC-mask structurization, and SM 6.6 bindless descriptor buffer support (bridged incrementally via `dxc -spirv`).
  - Advanced RDNA2 GPU features: **Mesh Shaders**, **VRS Tier 2**, **Sampler Feedback Streaming**, **DXR 1.1**.
  - Turnkey packaging: Steam `compatibilitytools.d/Proton-Krait`, Heroic/Lutris runner integration, Gamescope/Steam Deck HDR & controller presets, and `MangoHud` overlay compatibility.
- **Dependencies:** Phases 2, 4, and 5.
- **Exit Criterion:** Measurable reduction in shader compile latency and frame-time stutter vs. HLSL; drop-in install into Steam/Heroic runs both Track B retail PC GDK games and supported Track A unpacked titles like standard Windows games.

---

## 7. Verification, CI & Debugging Strategy

- **Headless CI Matrix:** GitHub Actions / local runner executing synthetic `IMAGE_SUBSYSTEM_XBOX (14)` PEs under patched Wine + Mesa **`lavapipe`** software Vulkan + **Vulkan Validation Layers** + **`spirv-val`**.
- **Shader Regression Corpus:** Curated synthetic GFX10.3 microcode binaries tested automatically for valid SPIR-V emission and deterministic golden-image checksums across **AMD RADV**, **NVIDIA**, and **Intel ANV**.
- **Built-In Diagnostics:**
  - Structured `KRAIT_LOG=<channels>` tracing (`loader`, `kernelx`, `uma`, `d3d12xs`, `xg`, `shader`, `dstorage`, `gdk`, `audio`, `input`).
  - Automatic missing-import / stub-call summary printed at exit for rapid title bring-up.
  - RenderDoc / AMD Radeon GPU Profiler (RGP) capture hooks via `pixevt.dll` markers.
  - Per-frame UMA transfer, dirty-page flush, and shader cache hit-rate counters.

---

## 8. Risks, Legal Hygiene & Mitigations

| Risk | Impact | Mitigation |
| :--- | :--- | :--- |
| **Retail `.xvc` encryption unbroken** | Limits testable Track A commercial console library today | Dual-track strategy (Track B `MSIXVC` works today), synthetic `SUBSYSTEM_XBOX` test suite, Dev Mode / homebrew samples, user-supplied unpacked builds only. |
| **RDNA2 ISA recompiler long-tail complexity** | Multi-person-year effort for divergent CFG, mesh shaders, ray tracing, compiler quirks | Dual-path pipeline: port working GPL-3.0 RDNA2→HLSL lifting first (Phase 4) for fast title bring-up, then build direct GFX10.3→SPIR-V (Phase 6) incrementally with a strict regression corpus. |
| **UMA coherency overhead on non-ReBAR GPUs** | Frame stutters on discrete GPUs abusing shared CPU↔GPU pointers | Optimize fast path for AMD APUs (Steam Deck / Ryzen AI) and ReBAR GPUs (`VK_EXT_external_memory_host`); use 4 KiB/64 KiB page-granularity dirty tracking and explicit fence flush batching on fallback path. |
| **GPL-2.0-only vs. GPL-3.0 contamination** | Legal risk if mixing incompatible copyleft code | Strict **no-copy policy** for `shadPS4` (GPL-2.0-only); preserve GPL-3.0/LGPL-3.0 headers from `xvalkyrie`, `OpenEra`, `WinDurango`, and `xodus`; isolate `wine-patches/` and `vkd3d-patches/` under **LGPL-2.1+**. |
| **Copyright / NDA / Clean-Room violations** | Repository takedown risk | Zero Microsoft binaries, SDK headers, firmware, keys, or game assets anywhere in git history; document clean-room derivations in `docs/` and third-party notices in `THIRD-PARTY.md`. |

---

## 9. Immediate Phase 0 Action Checklist

When ready to begin implementation:

1. Initialize git repository in the project root directory with GPL-3.0 `LICENSE` and `PLAN.md` committed.
2. Install missing build dependencies (`mingw-w64`, `vulkan-headers`, `spirv-tools`, `libdxcompiler`, `liburing-dev`, `libavcodec-dev`, `libopus-dev`, `libsdl3-dev`, Mesa `lavapipe`).
3. Create `THIRD-PARTY.md`, `CONTRIBUTING.md` (clean-room + LGPL-2.1+ patch boundary rules), and `.gitignore`.
4. Scaffold `Cargo.toml` and `CMakeLists.txt` with directory structure matching Section 5.1.
5. Implement `tools/krait-inspect` (PE header/subsystem/import inspector + tracing stub generator) in Rust.
6. Create `tests/pe_subsystem/` with a minimal clean-room `x86_64` PE linked with `--subsystem=14` (`IMAGE_SUBSYSTEM_XBOX`).
7. Verify cross-compilation + `krait-inspect` output against the synthetic `SUBSYSTEM_XBOX` binary.
8. Add headless CI workflow covering Phase 0 build and inspection checks.
