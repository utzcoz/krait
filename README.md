<p align="center">
  <img src="assets/krait-icon.png" alt="Krait" width="144" height="144" />
</p>

<h1 align="center">Krait</h1>

<p align="center">
  <strong>Native Linux compatibility layer for Xbox Series X|S (Scarlett / GameCore) and Xbox PC (GDK / MSIXVC) software.</strong><br />
  Built on Wine/Proton and Vulkan 1.3 without CPU emulation.
</p>

<p align="center">
  <a href="./LICENSE"><img alt="License: GPL-3.0-only" src="https://img.shields.io/badge/license-GPL--3.0--only-2ECC71.svg" /></a>
  <a href="./wine-patches/README.md"><img alt="Patches: LGPL-2.1-or-later" src="https://img.shields.io/badge/patches-LGPL--2.1--or--later-107C10.svg" /></a>
  <img alt="Vulkan 1.3" src="https://img.shields.io/badge/Vulkan-1.3-D93829.svg" />
  <img alt="C++20 &amp; Rust" src="https://img.shields.io/badge/C%2B%2B20%20%26%20Rust-Linux%20x86--64-22303F.svg" />
</p>

---

## Overview

**Krait** executes native x86-64 Xbox Series X|S and Xbox PC binaries on Linux directly on top of Wine/Proton, Vulkan 1.3, and clean-room compatibility libraries—eliminating full CPU emulation overhead.

Krait operates strictly within clean-room boundaries: it contains **zero** Microsoft SDK headers, copyrighted DLLs, firmware blobs, retail keys, or game assets, and does not decrypt retail `.xvc` hypervisor packages. Console compatibility targets user-supplied unpacked/decrypted titles, Dev Mode/homebrew builds, and synthetic clean-room test suites; Xbox PC (`MSIXVC`) integration targets user-owned packages.

## Key Capabilities

### Loader, KernelX & Unified Memory
- **`IMAGE_SUBSYSTEM_XBOX` (`14`) PE32+ Loading:** Native host loader (`runtime/pe_loader/`) and upstreamable Wine patchset (`wine-patches/`) supporting GameCore API-set redirections, console DLL alias resolution (`d3d12_x`, `xg_x`, `dstorage_x`, `xaudio2_x`, `WinPixEventRuntime`, `GameInputRedist`), import/delay-load/ordinal resolution, `.pdata` exception-table validation, and structured import-gap reporting (`unimplemented_imports.json`).
- **Zen 2 Topology & UMA Registry:** `crates/krait-kernelx/` (`dlls/kernelx/`) and `crates/krait-xmem/` (`dlls/xmem/`) expose selectable Series X / Series S hardware profiles, 7-core / 14-thread affinity mapping, high-resolution QPC timing, events, TLS slots, `XMemVirtualAlloc`/`Free`/`Protect`/`Query`, allocation hooks (`XMemAllocDefault`/`XMemFreeDefault`/`XMemSetAllocationHooks`/`XMemGetAllocationSize`), and page-level dirty-range tracking.
- **Telemetry & Crash Diagnostics:** `crates/krait-telemetry/` (`dlls/etwplus/`, `dlls/pixevt/`), freestanding PE32+ shims (`etwplus.dll` with 14 ETW exports, `pixevt.dll` and `WinPixEventRuntime.dll` with 20 PIX exports), and the chained `SIGSEGV`/`SIGBUS` crash handler emit faulting RIP/VA, `UmaRegionRegistry` annotations, and active PIX event breadcrumbs (with optional `VK_EXT_debug_utils` labels via `KRAIT_PIX_LABELS=1`).

### D3D12.X Graphics, UMA Manager & Texture Tiling
- **Pure COM Proxies (`crates/krait-d3d12/`, `dlls/d3d12_xs/`):** Wraps `DeviceX`, `CommandQueueX`, `CommandListX`, `ResourceX`, and `FenceX` with unknown-GUID diagnostics, `CreatePlacedResourceX` aliasing, `WriteBufferImmediate`, dynamic-rendering `PresentX` with HDR10 metadata and VRR frame-event pacing, and runtime telemetry (`KraitRuntimeStats`).
- **Two-Tier UMA Memory Manager:** Uses zero-copy `VK_EXT_external_memory_host` mappings where available, with a lock-free `mprotect`/`SIGSEGV` dirty-page shadow fallback (and optional `UFFD_USER_MODE_ONLY` tracking) for discrete GPUs.
- **GFX10.3 Texture Tiling (`crates/krait-xg/`, `dlls/xg_xs/`):** Clean-room `LINEAR`, `4KB`/`64KB` `S`/`D`/`R`, and `_T`/`_X` pipe-XOR swizzle layout computation for 1D/2D/3D textures and CMASK/HTILE/FMASK metadata on Series X and Series S across 18 formats (`R8`–`R32G32B32A32`, `D32`/`D24S8`, `R10G10B10A2`, `R11G11B10`, and `BC1`–`BC7`), backed by CPU LUT conversion and a `spirv-val`-verified Vulkan 1.3 compute detiler.
- **Upstream `vkd3d-proton` Hooks (`vkd3d-patches/`):** Isolated `LGPL-2.1-or-later` ABI header (`vkd3d_proton_xs.h`) and patches for direct SPIR-V PSO injection, UMA host-memory import, and `PresentX` swapchain configuration.

### RDNA2 (GFX10.3) Shader Recompiler & Cache
- **3-Lane Container Parser (`shaders/rdna2-spirv/`):** Strips Xbox metadata chunks from embedded-DXIL `DXBC` containers and parses precompiled `KRSH`/`SODB` RDNA2 ISA bundles with OpenSSL EVP SHA-256 cache keying.
- **Dual-Path GFX10.3 Translation:** Ships a fast direct `GFX10.3 -> SSA IR -> SPIR-V 1.6` emitter (default) alongside an RDNA2-to-HLSL lifter (`KRAIT_SHADER_BACKEND=spirv|hlsl`), supporting ALU/FMA/VOP3P packed FP16 & dot ops, structured EXEC-mask CFG, LDS barriers, and Wave32/Wave64 subgroup operations.
- **Advanced RDNA2 Features:** Emits Vulkan 1.3 SPIR-V 1.6 for Mesh Shaders (`SPV_EXT_mesh_shader`), VRS Tier 2 (`SPV_KHR_fragment_shading_rate`), Sampler Feedback Streaming (`OpAtomicUMin` feedback UAVs), and DXR 1.1 Ray Query (`SPV_KHR_ray_query`).
- **Persistent Disk Cache & AOT Baking:** Append-only CRC32-checked `cache_v1.bin` paired with the multi-threaded `krait-shader-bake` tool and `krait-run bake`.

### Velocity I/O & Console Audio
- **Velocity I/O (`dlls/dstorage_xs/`):** Direct Linux `io_uring` async reads (`O_DIRECT` negotiation with buffered/`pread` fallback), mandatory `MarkCpuRangeWritableBeforeKernelIo` UMA hook, weighted priority scheduling with anti-starvation aging, tag cancellation, RFC 1950 `zlib`, a clean-room multi-tile **GDeflate** container codec (`DStorageSetConfiguration`/`1`, `DStorageCreateCompressionCodec`, parallel tile decompression), and a multi-stream 12-bit rANS BCPack Vulkan 1.3 compute decoder (`BC1`/`BC3`/`BC4`/`BC5`/`BC6H`/`BC7`) chained with GFX10.3 detiling.
- **Console Audio & Spatial Audio (`dlls/xaudio2_x/`):** `XAudio2` mastering/submix/source voice mixing with FFmpeg `AV_CODEC_ID_XMA2` (`0x0166`), `libopus` Xbox Opus (`0x704F`), sample-accurate `PlayBegin`/`PlayLength`/`LoopBegin`/`LoopLength`/`LoopCount` windowing, 5.1/7.1/**7.1.4** bed downmix to stereo, and a Spatial Audio client/stream/object binaural engine supporting up to 128 3D dynamic objects with distance attenuation, equal-power ILD panning, fractional ITD delay, and elevation shelving.

### Xbox Services, Input & Linux Runner UX
- **Cloud Save Sync & Achievement System (`crates/krait-cloud/`):** Implements three-way save synchronization with conflict backups (`.krait_conflicts/`) and automatic pre-push recovery snapshots (`.krait_backups/pre_push_*`) across **Xbox Live Connected Storage** (`titlestorage.xboxlive.com` using cached device-bound `xodus-cli xsts --device-bound` tokens stored in `xodus_device_session.json`, cached TitleHub SCID/PFN lookups in `cache/title_metadata.json`, `x-xbl-pfn`, paginated atom manifests with parallel container queries and blob downloads, ETag incremental read-only pull automatically run in `--online` mode unless `KRAIT_CLOUD_SYNC=0`, and opt-in atom push with `If-Match` optimistic concurrency enabled only via `--allow-cloud-write` or `KRAIT_CLOUD_ALLOW_WRITE=1`), local directories (`file://`), and **WebDAV** (`http://`/`https://`/`dav://`/`davs://`). Includes Xbox profile and gamerpic caching (`profile.json` and `gamerpic.png`, reused in both online and offline launches), Xbox Live **Social**, **PeopleHub**, and **User Presence** REST clients (`social.xboxlive.com`, `peoplehub.xboxlive.com`, `userpresence.xboxlive.com`) wired into `krait-xsapi` and `krait-run social`, Xbox Live **NSAL** relying-party endpoint resolution (`titles/{titleId}/endpoints` and `titles/default/endpoints?type=1`), a persistent `AchievementStore` with monotonic progress tracking, event-driven unlock rules, **Xbox Live Achievements v2** pagination/push sync, an incremental PE32+ event spool bridge (`events.spool`), and non-blocking Linux desktop unlock notifications (`notify-send` / `gdbus`).
- **Shared GDK, Networking, Live, PlayFab, Store & ML Stack:** Pure-Rust compatibility crates under `crates/` provide `krait-xgameruntime` (369 exports covering `XTaskQueue`, `XAsync`, `XUser` with a 16 KiB async per-URL auth broker client, atomic `XGameSave` with chunked 16 MiB I/O and recursive quota accounting, `XStore`, `XPackage`, `XNetworking`, `XGameUi`, `XGameInvite`/`XGameProtocol` URI callbacks, capture/streaming, speech, and a PLM state machine with deferral tracking), `krait-gameinput` (full GameInput v0–v3 COM ABI with `IGameInputMapper` and 16 legacy C exports), `krait-xcurl` (72 exports), `krait-libhttpclient` (112 exports including HTTP calls, mocks, and RFC 6455 loopback WebSockets), `krait-xsapi` (397 exports matching `Microsoft.Xbox.Services.GDK.C.Thunks.dll`, wired to `krait-cloud` for achievements, Gamerscore profiles, event rules, and RealTimeActivity callbacks/event injection with optional loopback WebSocket upgrade via `KRAIT_XBL_RTA_URL`), `krait-xal` (42 exports), `krait-playfab` (303 exports across PlayFab Core, Services, GameSave, Multiplayer, Party, PartyXboxLive, and the full 72-export WinGDK GameChat2 C ABI plus 22 legacy aliases with in-process message, stream, and frame loopback delivery), `krait-gamingservices` (`GamingServicesProxy`, `GamingServices`, `GamingServicesNet`, `GamingTcuiHelpers`, `XStore`, `XGamePlatform`, `Windows.Gaming.XboxLive.Storage`, `XboxLiveInProc`, `EraAdapter`, and `Microsoft.Gaming.XboxGameBar`), `krait-directml` (DirectML `IDMLDevice`/`IDMLCommandRecorder` with a Vulkan 1.3 SPIR-V compute backend for `FLOAT32` elementwise ops, CPU fallback, and 26 operators including GELU, pooling, normalization, join, slice, and transpose, plus WinML runtime), and `krait-console-os` (`acp.dll`, `combase_x.dll`, `ws2_32_x.dll`, `toolhelpx.dll`, `dbghelpx.dll`, `dxcompiler_xs.dll`/`dxc_xs.dll`, and expanded `d3d11_x.dll` with textures, shaders, deferred contexts, command lists, DMA copy, and device stats). Freestanding cross-compiled Wine/Proton PE32+ overrides in `dlls/pe_shims/` build **63** `kernel32`-only `.dll` shims (including console core libraries, alias DLLs, and async callback dispatch across XSAPI/XAL/PlayFab/libHttpClient) covering every classified Xbox GDK, PlayFab, ML, DirectStorage, telemetry, and console OS library.
- **Launcher & Prefix Isolation (`launcher/`):** Parses `MicrosoftGame.config` (case-insensitively on Linux), isolates writes via `fuse-overlayfs` or symlink overlays (`G:\`, `T:\`, `D:\`), transparently bridges Xodus-encrypted MSIXVC executables through RAM-only ephemeral overlays (`$XDG_RUNTIME_DIR/krait-mem-*` or `/dev/shm/krait-mem-*`, cleaned up on exit), recursively scans the game directory to preserve nested game-bundled plugin DLLs in both the game root and Wine/Proton `system32` (removing stale prefix copies and omitting them from `WINEDLLOVERRIDES`; always updating `xgameruntime.dll`, plus `libHttpClient.GDK.dll`/`libHttpClient.dll` in offline mode so bundled Xbox Live thunks never block on unreachable endpoints; opt into replacing bundled DLLs with `--override-bundled` / `KRAIT_OVERRIDE_BUNDLED=1`), injects the host-FFmpeg GStreamer video decoder plugin (`runtime/gst_codec/libgstkraitavdec.so`) into Proton sessions via `GST_PLUGIN_PATH_1_0` and routes MP4-family Media Foundation byte streams through Wine's `Generic Decodebin Byte Stream Handler` when Proton uses `mediaconv` placeholders (opt out with `--no-media-codec` / `KRAIT_NO_MEDIA_CODEC=1`), snapshots/restores saves, achievements, and profiles via `krait-run checkpoint`, inspects `.xvd`/`.msixvc` headers, audits unpacked directories (`krait-run audit`) including override readiness on bundled GDK DLLs, and generates drop-in **Steam** (`Proton-Krait`), **Heroic**, and **Lutris** runners with `--gamescope`, `--hdr`, and `--mangohud` presets.
- **Static Inspection (`tools/krait-inspect/`):** Pure-Rust PE32/PE32+ analyzer, case-insensitive `MicrosoftGame.config` parser, recursive directory export auditor (`--audit`), JSON export diffing, and C++20 tracing stub generator.
- **Zero-Permission Gameplay Automation (`tools/krait-play/`):** File-backed virtual XInput, `Windows.Gaming.Input`, and GameInput shims (`build/pe_play_dlls/xinput{1_4,1_3,9_1_0}.dll`, `build/pe_play_dlls/windows.gaming.input.dll`) and an in-prefix Win32 input bridge (`krait-input-bridge.exe`) driven over a local `0600` Unix socket without opening any host input device nodes. Supports active-window screenshots, fast uncompressed `P6` PPM capture with downscaling (`--format=ppm --max-width`), normalized coordinate grid overlays (`--grid`), JSON playbooks, and closed-loop auto-play policies (`arena-kite`, `story-advance`, `policy-exec`); see [docs/06-gameplay-automation.md](./docs/06-gameplay-automation.md).
- **Native Desktop Launcher (`gui/`):** Pure-Rust **GPUI `0.3.0`** desktop application (`krait-gui`, Wayland default with optional `--features x11`, zero webviews) featuring a dark sidebar UI, local and synced Xbox account libraries, DisplayCatalog Store lookup, parallel downloads (`scripts/download_game.sh` with Pause/Resume/Retry), `xodus-cli` login/refresh/`xsts` management, automatic online defaults when signed in, per-game settings (including NVIDIA NVAPI and Xbox Live request signing toggles), cloud sync, checkpoints, achievements, audit/verify/bake/uninstall lifecycle controls, and Steam/Heroic/Lutris runner installation; see [docs/07-gpui-launcher.md](./docs/07-gpui-launcher.md).

## Architecture

```mermaid
flowchart TD
    User["User / Steam / Heroic / Lutris"] --> GUI["krait-gui (Native GPUI Launcher, Library, Accounts, Downloads)"]
    GUI --> Launcher["krait-run (Config, Overlays, Checkpoints, Cloud Sync, Bake)"]
    User --> Launcher
    Play["krait-play (Zero-Permission Automation, WGI/XInput, PNG/PPM)"] --> Launcher
    Launcher --> Loader["PE32+ Loader / Proton (SUBSYSTEM_XBOX 14 & 63 PE Shims)"]
    Loader --> Media["runtime/gst_codec (10-Codec FFmpeg GStreamer Plugin)"]
    Loader --> KernelX["kernelx / xmem / etwplus / pixevt (UMA Registry & Zen 2)"]
    Loader --> GDK["xgameruntime (PLM) / GameInput / GamingServices"]
    Loader --> Live["krait-xsapi (RTA) / krait-xal / PlayFab / XCurl / libHttpClient"]
    Live --> Cloud["krait-cloud (Connected Storage, WebDAV, Achievements v2)"]
    Loader --> D3D12XS["d3d12_xs / d3d11_x (COM Proxies, UMA Manager, PresentX)"]
    Loader --> XGXS["xg_xs (GFX10.3 Tiling & Vulkan Compute Detiler)"]
    Loader --> DML["krait-directml (Vulkan 1.3 Compute & 26 Ops / WinML)"]
    Loader --> DSXS["dstorage_xs (io_uring, zlib, GDeflate, BCPack Compute)"]
    Loader --> Audio["xaudio2_x / acp (XMA2, Opus, 7.1.4 & 3D Spatial Audio)"]
    D3D12XS --> Shaders["shaders/rdna2-spirv (DXIL Strip, SPIR-V 1.6, HLSL, Cache)"]
    Shaders --> Vulkan["Vulkan 1.3 (RADV / NVIDIA / Intel ANV / lavapipe)"]
    D3D12XS --> Vulkan
    XGXS --> Vulkan
    DML --> Vulkan
    DSXS --> Vulkan
    KernelX --> Linux["Linux Kernel (io_uring, userfaultfd, SIGSEGV/SIGBUS)"]
    Audio --> Linux
```

## Prerequisites

Install the system build dependencies on Ubuntu/Debian (matching `.github/workflows/ci.yml`), plus a recent Rust toolchain (`rustc` / `cargo`):

```bash
sudo apt-get update
sudo apt-get install -y \
  cmake ninja-build python3 \
  clang llvm lld clang-format pkg-config \
  libvulkan-dev spirv-tools glslang-tools libssl-dev \
  libwayland-dev libxkbcommon-dev libfontconfig-dev libfreetype-dev libxcb1-dev \
  zlib1g-dev libavcodec-dev libavutil-dev libopus-dev \
  mesa-vulkan-drivers
```

## Building & Testing

```bash
# 1. Verify formatting, lints, and hygiene (use --fix to auto-format Rust and C/C++)
bash scripts/check_format.sh
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/check_hygiene.sh

# 2. Build and test Rust workspace (crates/*, krait-inspect, krait-play, krait-run)
cargo build --workspace
cargo test --workspace

# 3. Configure, build, and run CTest suite (native host + PE32+ harnesses)
cmake -B build -G Ninja \
  -DKRAIT_INSPECT_BIN="$PWD/target/debug/krait-inspect" \
  -DKRAIT_RUN_BIN="$PWD/target/debug/krait-run"
cmake --build build
ctest --test-dir build --output-on-failure

# 4. Run headless software Vulkan verification via Mesa lavapipe
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json \
  cargo test --workspace
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json \
  ctest --test-dir build --output-on-failure
```

Enable repository Git hooks once per clone so hygiene, formatting, Clippy, build/test, and commit-message checks run automatically on every commit (matching CI):

```bash
git config core.hooksPath .githooks
```

## Usage

### Launching, Baking & Installing Runners (`krait-run`)

```bash
# Launch an unpacked GameCore title directory or PE32+ executable
./target/debug/krait-run /path/to/unpacked-title --profile=series-x --offline

# Launch an Xbox PC GDK title through Proton (auto-detects Proton - Experimental, bridges encrypted MSIXVC executables in RAM, and stages PE32+ shims into game dir + system32; add --nvapi on NVIDIA GPUs for DLSS/Reflex)
./target/debug/krait-run /path/to/unpacked-title --runtime=proton --market US --proton-log --offline

# Recursively audit an unpacked title directory (supports encrypted MSIXVC titles via Xodus RAM bridge)
./target/debug/krait-run audit /path/to/unpacked-title --market US
./target/debug/krait-run audit /path/to/unpacked-title --json

# Ahead-of-time shader pre-translation into the persistent SHA-256 disk cache
./target/debug/krait-run bake /path/to/unpacked-title --backend=spirv

# Inspect or extract .xvd / .xvc / .msixvc packages (unencrypted, or with a user-supplied .cik key/dir)
./target/debug/krait-run inspect-pkg /path/to/package.xvc
./target/debug/krait-run unpack-pkg /path/to/package.xvc --out /path/to/unpacked
./target/debug/krait-run unpack-pkg /path/to/package.xvc --out /path/to/unpacked --cik /path/to/title.cik

# Check, authenticate, refresh XSTS token, stream-extract (recommended: decrypts in memory without writing .cik files), or revoke via Xodus
./target/debug/krait-run xodus-status
./target/debug/krait-run xodus-auth
./target/debug/krait-run xodus-token --relying-party http://xboxlive.com
./target/debug/krait-run xodus-streaming <product-id> ~/.local/share/krait-games/<game-name>
./target/debug/krait-run xodus-logout --device
./target/debug/krait-run xodus-download <product-id>
./target/debug/krait-run xodus-extract /path/to/package.msixvc ~/.local/share/krait-games/<game-name>

# Synchronize cloud saves (Xbox Live Connected Storage, local directory, or WebDAV)
./target/debug/krait-run sync /path/to/unpacked-title --status --remote /path/to/cloud-dir
./target/debug/krait-run sync /path/to/unpacked-title --pull --remote https://dav.example.org/saves
./target/debug/krait-run sync /path/to/unpacked-title --push --remote xbox --conflict=newest
./target/debug/krait-run /path/to/unpacked-title --runtime=proton --cloud-sync --cloud-remote /path/to/cloud-dir

# Manage achievements and desktop unlock notifications
./target/debug/krait-run achievements /path/to/unpacked-title --list
./target/debug/krait-run achievements /path/to/unpacked-title --unlock ach_first --name "First Step" --gamerscore 25
./target/debug/krait-run achievements /path/to/unpacked-title --progress ach_veteran 50
./target/debug/krait-run achievements /path/to/unpacked-title --sync --remote /path/to/cloud-dir

# Query Xbox Live social summary, friends list, and presence
./target/debug/krait-run social --friends --presence
./target/debug/krait-run social --presence --json

# Save, list, and restore title state checkpoints (saves, achievements, profile)
./target/debug/krait-run checkpoint /path/to/unpacked-title --save --name boss_gate
./target/debug/krait-run checkpoint /path/to/unpacked-title --list --json
./target/debug/krait-run checkpoint /path/to/unpacked-title --restore --name boss_gate

# Wrapper script: auto-uses axel with host CPU threads (auto-selects .msixvc with patched xodus-cli) into ~/.local/share/krait-games
bash scripts/build_xodus.sh --cli-only
bash scripts/download_game.sh <product-id> [US] [--threads N] [--all-files|--interactive]
bash scripts/download_game.sh <id1> <id2> --market US
bash scripts/download_game.sh --list /path/to/products.txt [--threads N]

# Install desktop runner integrations (with optional Gamescope, HDR, and MangoHud)
./target/debug/krait-run install-steam-tool --gamescope --hdr --mangohud
./target/debug/krait-run install-heroic-tool --gamescope --hdr --mangohud
./target/debug/krait-run install-lutris-runner --mangohud
```

> **Privacy & Isolation Notes:** `krait-run` scrubs `XODUS_LOG` before invoking `xodus-cli` (unless `KRAIT_ALLOW_XODUS_LOG=1`), refuses to extract packages inside the repository root (`~/.local/share/krait-games/` is recommended), and prefers `xodus-streaming` so `.cik` keys are not written to disk. On initial device provisioning, `xodus-cli` may show a `pkexec` prompt to read SMBIOS data for Microsoft's device registration; cancelling it falls back to zeroed SMBIOS fields.

### Desktop GUI Launcher (`krait-gui`)

```bash
# Build and launch the native GPUI desktop client (Wayland default)
cargo build -p krait-gui
./target/debug/krait-gui

# Optional X11 backend build
cargo build -p krait-gui --features x11
```

### Automated Playtesting & Capture (`krait-play`)

```bash
# Start a session with zero-permission virtual XInput/WGI/GameInput shims and Win32 input bridge
./target/debug/krait-play start /path/to/unpacked-title --runtime=proton --state-dir .krait-play --wait-ready 15

# Capture active-window PNG with normalized grid overlay or fast downscaled P6 PPM
./target/debug/krait-play capture --name menu --grid --state-dir .krait-play
./target/debug/krait-play capture --name frame --format=ppm --max-width 320 --state-dir .krait-play

# Send virtual gamepad or mouse input, run a closed-loop policy or JSON playbook, then stop
./target/debug/krait-play pad-tap a --state-dir .krait-play
./target/debug/krait-play mouse-click 0.50 0.82 --state-dir .krait-play
./target/debug/krait-play auto-play --policy=arena-kite --duration 5 --state-dir .krait-play
./target/debug/krait-play run-playbook .krait-play/sample.json --state-dir .krait-play
./target/debug/krait-play stop --all --state-dir .krait-play
```

### Inspecting PE Binaries (`krait-inspect`)

```bash
# Print PE32/PE32+ headers, subsystem, imports, exports, and MicrosoftGame.config
./target/debug/krait-inspect /path/to/game.exe

# Recursively audit an unpacked game directory against Krait's Xbox GDK/console export matrix
./target/debug/krait-inspect /path/to/unpacked-title --audit
./target/debug/krait-inspect /path/to/unpacked-title --audit --json

# Emit JSON report, C++20 tracing stubs, or diff against an exported symbol matrix
./target/debug/krait-inspect /path/to/unpacked-title --json
./target/debug/krait-inspect /path/to/game.exe --emit-stubs /path/to/stubs
./target/debug/krait-inspect /path/to/game.exe --diff-matrix /path/to/exports.json
```

## Environment Variables

| Variable | Values / Default | Purpose |
| :--- | :--- | :--- |
| `KRAIT_LOG` | `channel=level,...` (e.g. `d3d12xs=info,uma=warn`) | Per-channel structured logging (`loader`, `kernelx`, `uma`, `d3d12xs`, `xg`, `shader`, `dstorage`, `gdk`, `audio`, `input`) |
| `KRAIT_LOG_FORMAT` | `text` / `json` | Switch log formatting |
| `KRAIT_LOG_FILE` | `/path/to/session.log` | Mirror structured logs to a file in addition to `stderr` |
| `KRAIT_TOPOLOGY` | `console` (default) / `host` | Report 7C/14T Zen 2 topology or actual host logical CPU count |
| `KRAIT_PROFILE` | `series-x` (default) / `series-s` | Console hardware profile and memory budget |
| `KRAIT_GPU_INDEX` | `0` (default) | Select Vulkan physical device index |
| `KRAIT_UMA_MODE` | `auto` (default) / `tier1` / `tier2` | Force zero-copy host-import or shadow dirty-page UMA tracking |
| `KRAIT_UMA_TRACKER` | `mprotect` (default) / `uffd` | Select dirty-page fault tracker (`mprotect` + `SIGSEGV` or `UFFD_USER_MODE_ONLY`) |
| `KRAIT_SHADER_BACKEND` | `spirv` (default) / `hlsl` | Choose direct `GFX10.3 -> SPIR-V 1.6` emission or HLSL lifter compilation |
| `KRAIT_DXC_MODE` | `auto` (default) / `spirv` / `dxil` / `glslang` | Control `libdxcompiler.so` vs `glslangValidator` in HLSL lifter mode |
| `KRAIT_VK_VALIDATION` | `0` (default) / `1` | Enable `VK_LAYER_KHRONOS_validation` when installed |
| `KRAIT_PIX_LABELS` | `0` (default) / `1` | Forward `pixevt` markers to `VK_EXT_debug_utils` command-buffer labels |
| `KRAIT_FRAME_PACING` | `0` (default) / `1` | Pace `D3D12XWaitFrameEvent` VSync waits to target refresh interval |
| `KRAIT_STATS` | `0` (default) / `1` | Print frame-time, shader, UMA, and storage counters |
| `KRAIT_STATS_FILE` | `/path/to/stats.json` or `.csv` | Export runtime statistics snapshot |
| `KRAIT_DSTORAGE_MAX_INFLIGHT_MB` | `256` (default) | In-flight memory cap for Velocity I/O scheduling |
| `KRAIT_OFFLINE` | `1` (default) / `0` | Control offline-first `xgameruntime` profile mode |
| `KRAIT_TITLE_ID` | *(optional)* | Title ID propagated from `MicrosoftGame.config` |
| `KRAIT_STORE_ID` | *(optional)* | Store product ID propagated from `MicrosoftGame.config` |
| `KRAIT_MSA_APP_ID` | *(optional)* | Microsoft account app ID propagated from `MicrosoftGame.config` |
| `KRAIT_GDK_TRACE` | `0` (default) / `1` | Enable verbose `OutputDebugStringA` tracing inside the PE32+ `xgameruntime.dll` shim |
| `KRAIT_INVITE_URI` | *(optional)* | Invite URI delivered to registered `XGameInvite` event and pending-event callbacks |
| `KRAIT_LAUNCH_URI` | *(optional)* | Protocol activation URI delivered to registered `XGameProtocol` activation callbacks |
| `KRAIT_XODUS_TOKEN` | *(optional)* | Online session token supplied by `xodus` when running with `--online` |
| `KRAIT_AUTH_DIR` | *(optional)* | Ephemeral `0700` IPC directory created by the host per-URL XSTS auth broker when running with `--online` |
| `KRAIT_AUTH_SIGN` | `0` (default) / `1` | Enable Xbox Live Policy v1 ECDSA P-256 HTTP request signing in the auth broker for proof-key-bound sessions |
| `KRAIT_XODUS_BIN` | *(optional)* | Explicit path to `xodus-cli` (otherwise searches `PATH`, `~/.local/bin/xodus-cli`, and `third_party/xodus/target/`) |
| `KRAIT_ALLOW_XODUS_LOG` | `0` (default) / `1` | Preserve `XODUS_LOG` when invoking `xodus-cli` (stripped by default to avoid leaking tokens in trace logs) |
| `KRAIT_PROTON_DIR` | *(optional)* | Explicit Proton directory containing `proton` (otherwise searches Steam `Proton - Experimental`, `Proton*`, and `GE-Proton*`) |
| `KRAIT_ENABLE_NVAPI` | `0` (default) / `1` | Enable Proton/DXVK NVAPI, DLSS, and Reflex passthrough (`PROTON_ENABLE_NVAPI=1`, `DXVK_ENABLE_NVAPI=1`, `PROTON_HIDE_NVIDIA_GPU=0`; same as `--nvapi`) |
| `KRAIT_SHADER_CACHE_DIR` | `~/.local/share/krait/shaders/<TitleId>` | Persistent per-title shader cache root (`dxvk/`, `vkd3d/`, and `mesa/` subdirectories are created automatically; explicit `DXVK_STATE_CACHE_PATH`, `VKD3D_SHADER_CACHE_PATH`, and `MESA_SHADER_CACHE_DIR` host overrides are preserved) |
| `KRAIT_CLOUD_SYNC` | auto-pull on `--online` | Set `0`/`false` to disable automatic read-only Xbox Connected Storage pull on `--online` launches, or `1`/`true` to enable `--cloud-sync` (pre-launch pull and post-exit sync) |
| `KRAIT_CLOUD_ALLOW_WRITE` | `0` (default) / `1` | Opt into Xbox Connected Storage atom uploads/deletes with `If-Match` concurrency checks and automatic `.krait_backups/pre_push_*` snapshots (same as `--allow-cloud-write`) |
| `KRAIT_GAMERPIC_FILE` | `~/.local/share/krait/profiles/default/gamerpic.png` | Cached Xbox Live gamerpic PNG returned by `XUserGetGamerPictureResult` (falls back to a minimal PNG if absent) |
| `KRAIT_PE_SHIMS_DIR` | *(optional)* | Directory containing freestanding PE32+ `.dll` overrides (defaults to `build/pe_dlls`) |
| `KRAIT_EXTRA_PE_SHIMS_DIR` | *(optional)* | Directory containing opt-in PE32+ override DLLs staged into the prefix and game overlay (same as `--extra-pe-shims-dir`) |
| `KRAIT_GAMEPAD_STATE_FILE` | *(optional)* | Path to a 64-byte `KPG1` virtual gamepad state file read by opt-in XInput/GameInput shims |
| `KRAIT_PLAY_DIR` | `$XDG_STATE_HOME/krait-play` | Default state directory for `krait-play` sessions and captures (override with `--state-dir`) |
| `KRAIT_PLAY_SHIMS_DIR` | *(optional)* | Directory containing `xinput{1_4,1_3,9_1_0}.dll`, `windows.gaming.input.dll`, and `krait-input-bridge.exe` (defaults to `build/pe_play_dlls`) |
| `KRAIT_LAUNCH_READY_FILE` | *(optional)* | Optional handshake file written by `krait-run` after prefix setup so automation tooling can launch `krait-input-bridge.exe` without racing `wineserver -w` |
| `KRAIT_OVERRIDE_BUNDLED` | `0` (default) / `1` | Overwrite game-bundled DLLs when staging PE32+ shims into the game overlay directory (same as `--override-bundled`) |
| `KRAIT_GST_PLUGINS_DIR` | *(optional)* | Directory containing `libgstkraitavdec.so` (defaults to `build/gst_plugins`; same as `--gst-plugins-dir`) |
| `KRAIT_NO_MEDIA_CODEC` | `0` (default) / `1` | Disable automatic GStreamer FFmpeg video decoder plugin injection for Proton (same as `--no-media-codec`) |
| `KRAIT_XODUS_SERVICE_BIN` | *(optional)* | Explicit path to `xodus-service` used with `--start-xodus-service` |
| `KRAIT_CLOUD_REMOTE` | *(optional)* | Default cloud remote (`xbox`, local directory/`file://`, or WebDAV URL) |
| `KRAIT_CLOUD_USER` | *(optional)* | Username for WebDAV Basic authentication |
| `KRAIT_CLOUD_PASS` | *(optional)* | Password for WebDAV Basic authentication |
| `KRAIT_CLOUD_TOKEN` | *(optional)* | Bearer token for WebDAV authentication |
| `KRAIT_SCID` | *(optional)* | Explicit Xbox Live Service Configuration ID (overrides `MicrosoftGame.config` and TitleId derivation) |
| `KRAIT_GAMERTAG` | *(optional)* | Override classic gamertag exposed by `xgameruntime`, `krait-xsapi`, and PE32+ shims |
| `KRAIT_MODERN_GAMERTAG` | *(optional)* | Override modern gamertag component exposed by `XUserGetGamertag` |
| `KRAIT_MODERN_GAMERTAG_SUFFIX` | *(optional)* | Override modern gamertag numeric suffix exposed by `XUserGetGamertag` |
| `KRAIT_UNIQUE_MODERN_GAMERTAG` | *(optional)* | Override unique modern gamertag (`Name#Suffix`) exposed by `XUserGetGamertag` |
| `KRAIT_XUID` | *(optional)* | Override decimal XUID exposed by `xgameruntime`, `krait-xsapi`, and PE32+ shims |
| `KRAIT_ACHIEVEMENTS_DIR` | *(optional)* | Override per-title achievement store directory |
| `KRAIT_EVENT_SPOOL` | *(optional)* | Path to incremental `events.spool` file tailed by `krait-run` during gameplay |
| `KRAIT_NOTIFICATIONS` | `1` (default) / `0` | Enable or disable desktop achievement unlock notifications (`--no-notifications` sets `0`) |
| `KRAIT_XBL_TITLESTORAGE_URL` | `https://titlestorage.xboxlive.com` | Override Xbox Live Connected Storage / Title Storage endpoint |
| `KRAIT_XBL_ACHIEVEMENTS_URL` | `https://achievements.xboxlive.com` | Override Xbox Live Achievements v2 endpoint |
| `KRAIT_XBL_SOCIAL_URL` | `https://social.xboxlive.com` | Override Xbox Live Social summary endpoint |
| `KRAIT_XBL_PEOPLEHUB_URL` | `https://peoplehub.xboxlive.com` | Override Xbox Live PeopleHub friends endpoint |
| `KRAIT_XBL_PRESENCE_URL` | `https://userpresence.xboxlive.com` | Override Xbox Live User Presence endpoint |
| `KRAIT_XBL_RTA_URL` | *(optional)* | Optional WebSocket endpoint (`ws://` or `wss://`) for `XblRealTimeActivityActivate` |
| `KRAIT_WS_HANDSHAKE_TIMEOUT_MS` | `5000` | WebSocket handshake timeout in milliseconds for `krait-libhttpclient` |
| `KRAIT_ALLOW_XODUS_LOG` | *(unset)* | Set to `1` to allow `krait-gui` to forward `XODUS_LOG` when invoking `xodus-cli` |
| `KRAIT_GUI_START_VIEW` | `home` | Optional initial view for `krait-gui` (`home`, `guide`, `library`, `store`, `downloads`, `accounts`, `settings`, `logs`) |
| `KRAIT_GUI_SKIP_DESKTOP_INSTALL` | *(unset)* | Set to `1` to skip auto-installing the user XDG desktop entry and hicolor icon on `krait-gui` startup |
| `KRAIT_GUI_LANG` | *(auto)* | Override `krait-gui` UI language (`auto`, `en`, `zh-CN`, `zh-TW`) |
| `KRAIT_GAMEPAD_STATE_FILE` | *(unset)* | Optional `KPG1` 64-byte virtual gamepad state file read by `krait-gui` alongside Linux `evdev`/`jsdev` controllers |

## Repository Layout

| Path | Description |
| :--- | :--- |
| `assets/` | Project emblem (`krait-icon.png`, `krait-icon.svg`) |
| `include/` | Shared versioned C/C++ ABI headers (`krait_unix_abi.h`, `krait_pe_abi.h`) |
| `crates/` | Pure-Rust compatibility crates: `krait-abi`, `krait-xmem`, `krait-telemetry`, `krait-kernelx`, `krait-xgameruntime`, `krait-gameinput`, `krait-xcurl`, `krait-libhttpclient`, `krait-xsapi`, `krait-xal`, `krait-playfab`, `krait-gamingservices`, `krait-directml`, `krait-console-os`, `krait-cloud`, `krait-xg`, and `krait-d3d12` |
| `tools/krait-inspect/` | Pure-Rust PE32/PE32+ analyzer, manifest parser, export diffing, and stub generator |
| `tools/krait-play/` | Zero-device-permission gameplay automation CLI, daemon, PNG/`P6` PPM capture and downscaling, and playbook runner |
| `launcher/` | `krait-run` CLI, overlay prefix manager, `MSIXVC` inspector, and Steam/Heroic/Lutris installers |
| `gui/` | Native GPUI `0.3.0` Xbox Series X|S-style console dashboard (`krait-gui`) with Linux game controller support (`evdev`/`jsdev`/`KPG1`), app icon/desktop integration, EN/zh-CN/zh-TW i18n, Home hero/tile strip, slide-over Guide, library, Xbox account sync, downloads, and lifecycle management |
| `runtime/pe_loader/` | Native PE32+ host loader (`krait-host`) and chained `SIGSEGV`/`SIGBUS` crash handler |
| `runtime/gst_codec/` | GStreamer 1.x video decoder plugin (`libgstkraitavdec.so`) backed by host FFmpeg libraries (`H.264`, `HEVC`, `MPEG-1/2/4`, `WMV/VC-1`, `VP8`, `VP9`, `Theora`, `AV1`, `MJPEG`) |
| `dlls/` | Compatibility modules: `kernelx`, `xmem`, `d3d12_xs`, `xg_xs`, `dstorage_xs`, `xaudio2_x`, `xgameruntime`, `xcurl`, `gameinput_x`, `etwplus`, `pixevt`, and freestanding PE32+ overrides in `pe_shims/` |
| `shaders/rdna2-spirv/` | Container parser, GFX10.3 ISA decoder/assembler, SSA IR, direct SPIR-V 1.6 emitter, HLSL lifter, disk cache, and `krait-shader-bake` |
| `wine-patches/` | Upstreamable `LGPL-2.1-or-later` Wine/Proton loader and API-set patches |
| `vkd3d-patches/` | Upstreamable `LGPL-2.1-or-later` `vkd3d-proton` header (`vkd3d_proton_xs.h`) and patches |
| `xodus-patches/` | `GPL-3.0-only` patches applied when building `third_party/xodus` via `scripts/build_xodus.sh` (non-interactive downloads and `xsts` token subcommand) |
| `third_party/xodus/` | Optional `GPL-3.0` git submodule (`xodus-gaming/xodus`, initialize with `git submodule update --init --recursive`) |
| `tests/` | Clean-room unit and `IMAGE_SUBSYSTEM_XBOX` PE32+ suites (`gst_codec_unit`, `pe_subsystem`, `pe_loader_unit`, `kernelx_unit`, `gdk_unit`, `d3d12x_smoke`, `shader_corpus`, `dstorage_bench`, `audio_xma2_opus`, `scarlett_e2e`) |
| `scripts/` | Build-time SPIR-V header generator, PE subsystem tool, `build_xodus.sh`, `download_game.sh`, `package_release.sh`, `check_format.sh`, and `check_hygiene.sh` |
| `packaging/` | Freedesktop desktop entry (`io.github.krait.Krait.desktop`) bundled into Linux release archives |
| `docs/` | Subsystem design specifications ([docs/README.md](./docs/README.md)) |

## Release Packaging & Installation

Bundle a self-contained Linux x86-64 release archive (`dist/krait-<version>-linux-x86_64.tar.gz` and matching `.sha256` checksum) containing `krait-run`, `krait-gui`, `krait-inspect`, `krait-play`, `krait-host`, `krait-shader-bake`, all 63 PE32+ overrides, playtest shims, `libgstkraitavdec.so`, icons, desktop entry, and helper scripts:

```bash
bash scripts/package_release.sh --version 0.1.0
(cd dist && sha256sum -c krait-0.1.0-linux-x86_64.tar.gz.sha256)

tar -xzf dist/krait-0.1.0-linux-x86_64.tar.gz
./krait-0.1.0-linux-x86_64/install.sh --prefix "$HOME/.local"
```

Uninstall without touching saves, achievements, or profiles under `~/.local/share/krait` or `~/.local/share/krait-games`:

```bash
./krait-0.1.0-linux-x86_64/install.sh --prefix "$HOME/.local" --uninstall
```

## Documentation & Contributing

- **Design Specs:** [docs/README.md](./docs/README.md)
- **Contributing Guide:** [CONTRIBUTING.md](./CONTRIBUTING.md)
- **Agent & Repository Rules:** [AGENTS.md](./AGENTS.md)
- **Third-Party Notices & License Boundaries:** [THIRD-PARTY.md](./THIRD-PARTY.md)

## License

- Core Krait code (`include/`, `tools/`, `launcher/`, `runtime/`, `dlls/`, `shaders/`, `tests/`, `scripts/`, `assets/`) is licensed under **[GPL-3.0-only](./LICENSE)**.
- Upstreamable patches under `wine-patches/` and `vkd3d-patches/` are isolated under **`LGPL-2.1-or-later`**.
- **No-copy boundary:** No code is copied, translated, or adapted from GPL-2.0-only `shadPS4` or closed-source `XWine1`.
