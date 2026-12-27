# Krait — Design Documentation Index & Review Guide

> **Master Plan:** [PLAN.md](../PLAN.md)
> **Project License:** GNU General Public License v3.0 ([LICENSE](../LICENSE))
> **Upstream Patch Exception:** `wine-patches/`, `vkd3d-patches/`, and upstream contributions to `xodus-gaming/xgameruntime` are isolated under **LGPL-2.1+**.
> **Clean-Room Rule:** Zero Microsoft SDK headers, copyrighted DLLs, firmware blobs, retail keys, or game assets are permitted anywhere in this repository.

This directory contains the detailed subsystem design specifications for **Krait**—a GPL-3.0 compatibility layer that runs **Xbox Series X|S (Scarlett / GameCore)** and **Xbox PC (GDK / MSIXVC)** games on Linux without CPU emulation.

---

## Document Index

| Document | Scope | Primary Modules | Target Phases |
| :--- | :--- | :--- | :--- |
| [01-loader-and-runtime.md](./01-loader-and-runtime.md) | `krait-run` launcher, `MicrosoftGame.config` parsing, CoW OverlayFS, Wine `ntdll` `IMAGE_SUBSYSTEM_XBOX (14)` patch, `__wine_unix_call` ABI, `kernelx`/`xmem` UMA registry, `xgameruntime`/`XCurl`, `krait-inspect`, Steam `compatibilitytools.d` | `launcher/`, `tools/krait-inspect/`, `wine-patches/`, `dlls/kernelx/`, `dlls/xmem/`, `dlls/etwplus/`, `dlls/pixevt/` | Phases 0, 1, 2 |
| [02-graphics-d3d12xs-uma.md](./02-graphics-d3d12xs-uma.md) | Pure COM proxy `d3d12_xs.dll`, `D3D12XboxCreateDevice`, `CreatePlacedResourceX`, two-tier UMA Memory Manager (ReBAR/host-mem fast path + `mprotect`/`UFFD_USER_MODE_ONLY` fallback), `PresentX` swapchain, `ID3D12GraphicsCommandListX`, `xg_xs.dll` over Mesa `addrlib` (GFX10.3) | `dlls/d3d12_xs/`, `dlls/xg_xs/` | Phase 3 |
| [03-shader-pipeline-rdna2.md](./03-shader-pipeline-rdna2.md) | 3-lane PSO/SODB shader dispatch, HLSL GPL-3.0 RDNA2→HLSL→DXC lifting + SHA-256 disk cache + `bake`, direct GFX10.3→SSA IR→SPIR-V recompiler, `vkd3d-proton-xs` injection hook, Mesh Shaders / VRS / Sampler Feedback / DXR 1.1 | `shaders/rdna2-spirv/`, `vkd3d-patches/` | Phases 4, 6 |
| [04-storage-audio-input.md](./04-storage-audio-input.md) | Velocity I/O (`dstorage_xs.dll` via `io_uring`, `zlib-ng`, Vulkan 1.3 compute BCPack kernels), audio (`FAudio` + `FFmpeg` `XMA2` + `libopus` XAPU), input (`gameinput_x` over Proton `GameInput` + SDL3) | `dlls/dstorage_xs/`, `dlls/xaudio2_x/`, `dlls/gameinput_x/` | Phases 2, 5 |
| [05-testing-ci-and-bringup.md](./05-testing-ci-and-bringup.md) | Clean-room synthetic test suite (`SUBSYSTEM_XBOX` PE, D3D12.X smoke, shader corpus, DirectStorage/audio tests), headless CI on `lavapipe` + validation layers, diagnostics (`KRAIT_LOG`, crash dump, RenderDoc/RGP), title bring-up runbook | `tests/`, CI workflows, `docs/` | Phases 0–6 |

---

## Core Architectural Principles

1. **Reuse Wine / Proton — Never Reinvent NT:** Inherit x86-64 execution, `ntdll`, TEB/PEB, SEH, `ntsync`, WinSock, BCrypt, Wayland/X11, and baseline `FAudio`/`GameInput` from Wine/Proton. Only add the minimal `IMAGE_SUBSYSTEM_XBOX (14)` loader patch and GameCore-specific DLLs.
2. **Pure COM Proxying — Zero Vtable Patching:** Wrap `vkd3d-proton` objects behind clean COM proxy classes (`D3D12DeviceXProxy`, `D3D12CommandQueueXProxy`, etc.) rather than patching upstream vtables. This survives `vkd3d-proton` updates cleanly and provides exact `QueryInterface` GUID routing for Xbox `*X` extensions.
3. **Zero-Copy UMA First, Safe Fallback Second:** Exploit `VK_EXT_external_memory_host` / coherent `DEVICE_LOCAL | HOST_VISIBLE` memory on AMD APUs (Steam Deck, Ryzen AI) and ReBAR-enabled discrete GPUs. Fall back safely to shadow Vulkan buffers with page-granularity dirty tracking on non-ReBAR GPUs.
4. **Dual-Path Shader Pipeline:** Ship fast bring-up in Phase 4 by adapting GPL-3.0 RDNA2→HLSL lifting (`xvalkyrie` / `OpenEra`) compiled through native Linux `libdxcompiler.so` with a SHA-256 disk cache, then eliminate double compilation in Phase 6 via direct GFX10.3 ISA→SSA IR→SPIR-V emission into `vkd3d-proton-xs`.
5. **Strict License & Clean-Room Hygiene:**
   - Core project code is **GPL-3.0**, enabling direct porting/adaptation from `xvalkyrie` (GPL-3.0), `OpenEra` (GPL-3.0), `WinDurango` (LGPL-3.0), and `xodus` (GPL-3.0).
   - `wine-patches/` and `vkd3d-patches/` stay **LGPL-2.1+** for upstreamability.
   - **`shadPS4` is GPL-2.0-only — strictly NO source code copying.** Conceptual architecture study only.
   - `XWine1` core is closed-source — no dependency (only public `SlimEra` concepts).

---

## Reviewer Sign-Off Checklist (Open Decisions)

Please review the 6 architectural choices below and confirm (or request changes) before Phase 0 implementation begins:

| # | Decision Topic | Proposed Default | Alternative(s) | Status |
| :---: | :--- | :--- | :--- | :---: |
| **1** | **Smart Delivery target selection priority** when `MicrosoftGame.config` lists multiple `<Executable>` targets | Prefer `Scarlett` → fallback `PC` → fallback `XboxOne` (overridable via `krait-run --target=scarlett\|pc\|xboxone`) | Prefer `PC` first when available (faster compatibility today, less Track A coverage) | `[ ] Pending` |
| **2** | **Default console hardware profile** reported by `XSystemGetDeviceType` & memory budgets | **Series X** (16 GiB total: 10 GiB GPU-optimal + 6 GiB standard) with `--profile=series-s` override | Default to **Series S** (10 GiB total: 8 GiB GPU-optimal + 2 GiB standard) to lower VRAM pressure on 8–12 GB GPUs | `[ ] Pending` |
| **3** | **Primary language split** across repository components | **Rust** for `launcher/` (`krait-run`), `tools/krait-inspect`, and `xodus` glue; **C++20** for Wine PE DLLs (`dlls/`), Unix `.so` bridges, and `shaders/rdna2-spirv/` | Write `shaders/rdna2-spirv/` in **Rust** instead of C++20 for memory safety and algebraic enum matching | `[ ] Pending` |
| **4** | **HLSL lifter → Direct SPIR-V shader cutover trigger** | Start direct GFX10.3→SPIR-V once HLSL passes the core VS/PS/CS corpus and boots ≥ 2 indie GameCore titles; bridge briefly with `dxc -spirv` | Skip `dxc -spirv` bridge and jump directly from `HLSL → DXIL` to native GFX10.3→SSA IR→SPIR-V | `[ ] Pending` |
| **5** | **Default UMA fallback tracker** on non-ReBAR discrete GPUs | **`mprotect(PROT_READ)` + chained `SIGSEGV` handler** as zero-privilege default; optional **`UFFD_USER_MODE_ONLY`** mode gated behind explicit I/O pre-unprotect hooks | Require `UFFD_USER_MODE_ONLY` exclusively (higher risk of `SIGBUS` if any unhooked syscall writes to `MEM_GRAPHICS`) | `[ ] Pending` |
| **6** | **Default `XGameRuntime` profile mode** | **Offline-first console profile** by default for Track A (local gamertag, local `XGameSave`, mocked entitlements); opt-in `xodus` SISU auth for Track B / online titles | Always prompt for Xbox Live / `xodus` authentication on launch | `[ ] Pending` |

> **How to review:** Comment on each doc section (especially the tables and state machines) and reply with your answers to items **1–6** (e.g., *"Approve defaults 1–6"* or *"Change #2 to Series S and #3 shader recompiler to Rust"*).
