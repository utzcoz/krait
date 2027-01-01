<p align="center">
  <img src="assets/krait-icon.png" alt="Krait" width="144" height="144" />
</p>

<h1 align="center">Krait</h1>

<p align="center">
  <strong>Experimental Linux compatibility launcher for Xbox PC (GDK / MSIXVC) software via Valve Proton,<br />
  paired with a clean-room native Vulkan 1.3 testbed for Xbox Series X|S (Scarlett / GameCore) API research.</strong>
</p>

<p align="center">
  <a href="./LICENSE"><img alt="License: GPL-3.0-only" src="https://img.shields.io/badge/license-GPL--3.0--only-2ECC71.svg" /></a>
  <img alt="Vulkan 1.3" src="https://img.shields.io/badge/Vulkan-1.3-D93829.svg" />
  <img alt="Rust &amp; C11" src="https://img.shields.io/badge/Rust%20%26%20C11-Linux%20x86--64-22303F.svg" />
</p>

---

## Overview

**Krait** is an experimental (pre-alpha) open-source Linux project with two distinct execution paths:

1. **Xbox PC (GDK / MSIXVC) via Proton (`--runtime=proton`):** Launches user-owned Xbox PC titles on Valve Proton with DXVK/`vkd3d-proton`, isolated copy-on-write and ephemeral RAM overlays, freestanding GDK PE32+ overrides, a 20-decoder host-FFmpeg GStreamer audio/video decoder plugin, host-side Xbox Live Connected Storage / Achievements v2 / Social sync, a native GPUI desktop launcher (`krait-gui`), and zero-permission gameplay automation (`krait-play`).
2. **Clean-Room Native Testbed (`--runtime=native` / `krait-host`):** An experimental headless Vulkan 1.3, `io_uring`, audio, shader, and PE32+ prototype suite under `crates/` validated exclusively against Krait's synthetic C/PE32+ harnesses under `tests/`.

Krait operates strictly within clean-room boundaries: it contains **zero** Microsoft SDK headers, copyrighted DLLs, firmware blobs, retail keys, or game assets, and does not decrypt retail `.xvc` console hypervisor packages.

## Project Status & Compatibility Matrix

| Tier | Runtime / Scope | Current Status |
| :--- | :--- | :--- |
| **Working today** | **Xbox PC (GDK / MSIXVC) via `--runtime=proton`** | Runs unpacked or Xodus-encrypted Xbox PC GDK titles through Valve Proton + DXVK/`vkd3d-proton`. Includes CoW/symlink overlays, ephemeral Xodus RAM decryption overlays, recursive bundled-DLL preservation, `libgstkraitavdec.so` (20-decoder host-FFmpeg GStreamer audio/video plugin) + MP4 Decodebin routing, host-side `krait-cloud` (Connected Storage, Policy v1 ECDSA P-256 signing, Achievements v2, Social/PeopleHub/Presence, NSAL, WebDAV, notifications), freestanding PE32+ GDK shims (`xgameruntime_pe.c` atomic `XGameSave`/`XUser`/auth broker/`XTaskQueue`/`XAsync`, `xsapi_xal_pe.c` `events.spool`/achievements/profile, WinHTTP-backed online `XCurl`/`libHttpClient`, GameInput v0–v4 physical controller + keyboard/mouse bridge, DirectStorage 1.2/1.3 `dstorage_pe.c` with 32-stream GDeflate/Zlib + D3D12 upload-buffer copies + custom decompression queue), `krait-gui`, `krait-inspect`, and `krait-play`. Console, ML, audio, and OS PE shims staged in Proton (`d3d12_xs`, `xg_xs`, `xaudio2_x`, `DirectML`, `console_os`) are offline or no-op stubs; normal launches preserve game-bundled DLLs by default. |
| **Experimental R&D testbed** | **Native host `--runtime=native` / `krait-host` + Rust console crates** | In-process Vulkan 1.3, `io_uring`, audio, shader, and PE32+ prototypes under `crates/` validated exclusively against Krait's synthetic C/PE32+ suites (`tests/*`). Not bridged to Proton/Wine (no `__wine_unix_call` bridge exists) and cannot boot retail Scarlett or Xbox One console titles because `krait-host` registers only Krait/console symbols rather than the standard Win32 API surface. |
| **Unsupported** | **Retail console packages & live multiplayer** | Retail encrypted `.xvc` console hypervisor packages, retail Xbox Series X\|S or Xbox One (ERA) console title execution, and live Xbox Live multiplayer, voice chat, or PlayFab backend services inside Proton PE shims. |

## Runtime Showcase

Both captures below were recorded live on Linux under `--runtime=proton --online` with read-only Xbox Live Connected Storage pull enabled. All images are cropped to the game viewport and stripped of PNG metadata chunks; no account identifiers or desktop chrome are shown.

<table>
  <tr>
    <td align="center" width="50%">
      <img src="assets/screenshots/showcase-2d-action-cloud-save.png" alt="Brotato with synced cloud save loaded" width="100%" />
      <br />
      <sub><strong>Brotato</strong> — synced cloud save progress (unlocked roster and saved options) loaded live via <code>XGameSave</code></sub>
    </td>
    <td align="center" width="50%">
      <img src="assets/screenshots/showcase-3d-survival-cloud-save.png" alt="Palworld with synced cloud save worlds loaded" width="100%" />
      <br />
      <sub><strong>Palworld</strong> — multi-container cloud-synced save worlds (world names masked) loaded live through Proton and Connected Storage</sub>
    </td>
  </tr>
</table>

## Key Capabilities

### Xbox PC (GDK / MSIXVC) Proton Runtime, Cloud, GUI & Tooling
- **Launcher & Prefix Isolation (`launcher/`):** Parses `MicrosoftGame.config` (case-insensitively on Linux) with `AppxManifest.xml` fallback and exports `KRAIT_PACKAGE_*` identity metadata, isolates writes via `fuse-overlayfs` or symlink overlays (`G:\`, `T:\`, `D:\`), transparently bridges Xodus-encrypted MSIXVC executables through RAM-only ephemeral overlays (`$XDG_RUNTIME_DIR/krait-mem-*` or `/dev/shm/krait-mem-*`, cleaned up on exit), recursively scans the game directory to preserve nested game-bundled plugin DLLs in both the game root and Wine/Proton `system32` (removing stale prefix copies and omitting them from `WINEDLLOVERRIDES`; always updating `xgameruntime.dll`, plus `libHttpClient.GDK.dll`/`libHttpClient.dll` in offline mode so bundled Xbox Live thunks never stall on unreachable endpoints; opt into replacing bundled DLLs with `--override-bundled` / `KRAIT_OVERRIDE_BUNDLED=1`), snapshots/restores saves, achievements, and profiles via `krait-run checkpoint`, inspects `.xvd`/`.msixvc` headers, audits unpacked directories (`krait-run audit`) including override readiness on bundled GDK DLLs, and generates drop-in **Steam** (`Proton-Krait`), **Heroic**, and **Lutris** runners with `--gamescope`, `--hdr`, and `--mangohud` presets.
- **Host-FFmpeg GStreamer Audio/Video Plugin (`runtime/gst_codec/`):** Injects `libgstkraitavdec.so` (20 decoders: 10 video — `H.264`, `HEVC`, `MPEG-1/2/4`, `WMV/VC-1`, `VP8`, `VP9`, `Theora`, `AV1`, `MJPEG` — and 10 audio — `AAC`, `MP1/2/3`, `WMAv1/v2/Pro/Lossless`, `AC-3`, `E-AC-3`, `Opus`, `Vorbis`, `FLAC`, `ALAC`, `MS/IMA ADPCM`, emitting interleaved `F32LE`) into Proton sessions via `GST_PLUGIN_PATH_1_0` and routes MP4-family Media Foundation byte streams through Wine's `Generic Decodebin Byte Stream Handler` when Proton ships stripped codec builds (opt out with `--no-media-codec` / `KRAIT_NO_MEDIA_CODEC=1`).
- **Cloud Save Sync, Achievements & Social (`crates/krait-cloud/`):** Implements three-way save synchronization with conflict backups (`.krait_conflicts/`) and automatic pre-push recovery snapshots (`.krait_backups/pre_push_*`) across **Xbox Live Connected Storage** (`titlestorage.xboxlive.com` using cached device-bound `xodus-cli xsts --device-bound` tokens stored in `xodus_device_session.json`, cached TitleHub SCID/PFN lookups in `cache/title_metadata.json`, `x-xbl-pfn`, paginated atom manifests with parallel container queries and blob downloads, ETag incremental read-only pull automatically run in `--online` mode unless `KRAIT_CLOUD_SYNC=0`, and opt-in atom push with `If-Match` optimistic concurrency enabled only via `--allow-cloud-write` or `KRAIT_CLOUD_ALLOW_WRITE=1`), local directories (`file://`), and **WebDAV** (`http://`/`https://`/`dav://`/`davs://`). Includes Policy v1 ECDSA P-256 HTTP request signing, cached Xbox profile and gamerpic (`profile.json` and `gamerpic.png`), **Social**, **PeopleHub**, and **User Presence** REST clients (`krait-xsapi` and `krait-run social`), **NSAL** relying-party endpoint resolution, a persistent `AchievementStore` with **Xbox Live Achievements v2** pagination/push sync, an incremental PE32+ `events.spool` bridge, and non-blocking Linux desktop unlock notifications (`notify-send` / `gdbus`).
- **Freestanding PE32+ Override DLLs (`dlls/pe_shims/`):** Cross-compiled `kernel32`-only AMD64 overrides (**131** `.dll` shims). `xgameruntime_pe.c` (`xgameruntime.dll`, 367 exports) provides functional `XGameSave`, `XUser` + auth broker IPC, `XTaskQueue`, and `XAsync` semantics; `xsapi_xal_pe.c` writes `events.spool` and exposes cached profile/achievement data (plus `141`/`142`/`143` toolset and Win32/GDK aliases); `xcurl_http_pe.c` (`XCurl.dll` 72 exports, `libHttpClient*.dll` 112 exports across `141`/`142`/`143` GDK/Win32 variants) executes live HTTP/HTTPS/WebSocket requests via dynamically loaded `winhttp.dll` when `KRAIT_OFFLINE=0` (keeping fast offline `200 {}` stubs when `KRAIT_OFFLINE=1`); `gameinput_pe.c` (`GameInput*.dll`, GameInput v0–v4 incl. v3.1/v4 IIDs with `DllGetClassObject`/`DllCanUnloadNow`, `GetSystemButtonState`, `GetPnpPath`) bridges `KPG1` virtual gamepads as well as physical XInput controllers, rumble, keyboard, mouse, and UI navigation via dynamically loaded `xinput1_4.dll`/`user32.dll`; `dstorage_pe.c` (`dstorage*.dll`, DirectStorage 1.2/1.3) implements `IDStorageFactory`, `IDStorageQueue`/`1`/`2`/`3` (`GetCompressionSupport`, `EnqueueRequests`), `IDStorageCustomDecompressionQueue`/`1` (`GetRequests1`), `IDStorageCompressionCodec`, D3D12 upload-buffer copies (`BUFFER`, `TEXTURE_REGION`, `MULTIPLE_SUBRESOURCES`, `MULTIPLE_SUBRESOURCES_RANGE`), and freestanding 32-stream GDeflate 1.0 + RFC 1950 Zlib decoding via `krait_gdeflate_pe.h`; `appmodel_winrt_pe.c` covers Win32 AppModel Package Identity (`api-ms-win-appmodel-runtime-l1-1-{0,1,2}.dll`, 28 exports backed by `KRAIT_PACKAGE_*` manifest metadata), Windows App SDK Bootstrap (`Microsoft.WindowsAppRuntime.Bootstrap.dll`), Gaming API-sets (`gamingtcui.dll`, `api-ms-win-gaming-tcui-l1-1-{0..4}.dll`, `api-ms-win-gaming-deviceinformation-l1-1-0.dll`, `api-ms-win-gaming-expandedresources-l1-1-0.dll`, `gamemode.dll`), `XAudio2_9Redist.dll` (dynamic `xaudio2_9.dll` forwarding with silent COM fallback), and WinRT COM activation for `Windows.Services.Store`, `Windows.ApplicationModel.Store`, `Windows.Gaming.UI`, `Windows.Gaming.Preview.GamesEnumeration`, `Windows.ApplicationModel`, `Windows.Storage`, `Windows.System.UserProfile`, `Windows.Security.Authentication.Web.Core`, `Windows.UI.ViewManagement`, and `Windows.Networking.Connectivity`; and `gamingservices_pe.c` equips `Windows.Gaming.XboxLive.Storage.dll` with WinRT `IGameSaveProvider`/`IGameSaveContainer` COM vtables backed by `KRAIT_SAVE_DIR`. Proton/Wine launches also idempotently seed GamingServices/AppModel/WinRT `ActivatableClassId` registry keys and stage a host TLS CA bundle (`ca-bundle.crt`, `CURL_CA_BUNDLE`). The remaining console, ML, audio, and OS PE shims staged in Proton (`d3d12_xs`, `xg_xs`, `xaudio2_x`, `DirectML`, and `console_os`) are offline or no-op stubs.
- **Native Desktop Launcher (`gui/`):** Pure-Rust **GPUI `0.3.0`** desktop application (`krait-gui`, Wayland default with optional `--features x11`, zero webviews) featuring an Xbox Series X\|S-style console dashboard (top floating pill navigation bar, dynamic Home hero and recent tile strip, slide-over Xbox Guide), EN/`zh-CN`/`zh-TW` i18n, Linux `evdev`/`jsdev`/`KPG1` game controller support, app icon and XDG desktop integration, local and synced Xbox account libraries, DisplayCatalog Store lookup, parallel downloads (`scripts/download_game.sh` with Pause/Resume/Retry), `xodus-cli` login/refresh/`xsts` management, automatic online defaults when signed in, per-game settings (including NVIDIA NVAPI and Xbox Live request signing toggles), cloud sync, checkpoints, achievements, audit/verify/bake/uninstall lifecycle controls, and Steam/Heroic/Lutris runner installation; see [docs/07-gpui-launcher.md](./docs/07-gpui-launcher.md).
- **Static Inspection (`tools/krait-inspect/`):** Pure-Rust PE32/PE32+ analyzer (including delay-load imports and forwarded exports), case-insensitive `MicrosoftGame.config` parser, XVD/XVC/MSIXVC/`MSIXVC2` header inspector (`--inspect-pkg`), recursive directory export auditor (`--audit`), JSON export diffing, and C++20 tracing stub generator.
- **Zero-Permission Gameplay Automation (`tools/krait-play/`):** File-backed virtual XInput, `Windows.Gaming.Input`, and GameInput shims (`build/pe_play_dlls/xinput{1_4,1_3,9_1_0}.dll`, `build/pe_play_dlls/windows.gaming.input.dll`) and an in-prefix Win32 input bridge (`krait-input-bridge.exe`) driven over a local `0600` Unix socket without opening any host input device nodes. Supports active-window screenshots, fast uncompressed `P6` PPM capture with downscaling (`--format=ppm --max-width`), normalized coordinate grid overlays (`--grid`), JSON playbooks, and closed-loop auto-play policies (`arena-kite`, `story-advance`, `policy-exec`); see [docs/06-gameplay-automation.md](./docs/06-gameplay-automation.md).

### Experimental Clean-Room Console R&D Crates (`--runtime=native` / `krait-host`)
These Rust crates under `crates/` execute only in the standalone `krait-host` testbed against Krait's synthetic C/PE32+ test harnesses (`tests/*`) and are not wired into Proton/Wine:
- **PE32+ Host Loader, KernelX & UMA Registry:** `crates/krait-pe-loader/` (`krait-host`) loads synthetic `IMAGE_SUBSYSTEM_XBOX` (`14`) PE32+ images with GameCore API-set redirections, console DLL alias resolution, ordinal `#42`, structured `unimplemented_imports.json` reporting, and a chained `SIGSEGV`/`SIGBUS` crash handler emitting faulting RIP/VA, `UmaRegionRegistry` annotations, and active PIX event breadcrumbs. `crates/krait-kernelx/`, `crates/krait-xmem/`, and `crates/krait-telemetry/` expose Series X / Series S hardware profiles, 7C/14T Zen 2 affinity mapping, QPC timers, events, fibers, TLS slots, `XMemVirtual*` / allocation hooks, page-level dirty tracking, and ETW/PIX telemetry (`VK_EXT_debug_utils` labels via `KRAIT_PIX_LABELS=1`).
- **Headless Vulkan 1.3 D3D12.X Prototype (`crates/krait-d3d12/`):** Creates an independent headless `ash` Vulkan 1.3 device with Krait-defined flat C exports (`D3D12X*`) and Krait GUIDs (`4B524101-...`), rather than wrapping `vkd3d-proton`. Includes a two-tier UMA manager (`VK_EXT_external_memory_host` fast path with `mprotect`/`SIGSEGV` or optional `UFFD_USER_MODE_ONLY` shadow fallback), `CreatePlacedResourceX` aliasing, `WriteBufferImmediate`, runtime stats (`KraitRuntimeStats`), and an off-screen `VkImage` `PresentX` target (no WSI `VkSwapchainKHR` surface or `vkSetHdrMetadataEXT` call).
- **GFX10.3 Texture Tiling (`crates/krait-xg/`):** Clean-room `LINEAR`, `4KB`/`64KB` `S`/`D`/`R`, and `_T`/`_X` pipe-XOR swizzle layout calculation, CMASK/HTILE/FMASK metadata sizing, CPU LUT conversion, and a `spirv-val`-verified Vulkan 1.3 compute detiler exposed through flat C exports with custom `KRAIT_XG_FMT_*` enum IDs (`1..18`).
- **RDNA2 Shader Prototype & Cache (`crates/krait-shader/`):** Strips Xbox metadata chunks from embedded-DXIL `DXBC` containers and keys caches with SHA-256 (`sha2`) into an append-only CRC32-checked `cache_v1.bin` paired with `krait-shader-bake` / `krait-run bake`. `Gfx10Decoder::decode_raw_rdna2()` decodes basic `SOPP`/`SOP1`/`SOP2`/`VOP1`/`VOP2`, 9 `VOP3`, and 5 `MUBUF` encodings; extended instruction families (`SOPC`, `SOPK`, `VOP3P`, `SMEM`, `MIMG`, `DS`, `EXP`) operate on Krait's synthetic 24-byte `GFX1` / `KRSH` test container format (not retail Scarlett `SODB`). Provides a direct `SSA IR -> SPIR-V 1.6` emitter (default) and an HLSL lifter (`KRAIT_SHADER_BACKEND=spirv|hlsl`). Mesh Shader (`SPV_EXT_mesh_shader`), VRS Tier 2 (`SPV_KHR_fragment_shading_rate`), Sampler Feedback (`OpAtomicUMin`), and Ray Query (`SPV_KHR_ray_query`) are standalone `spirv-val`-verified validation emitters in `spirv_emit.rs` (not lowered from RDNA2 ISA).
- **Velocity I/O Prototype (`crates/krait-dstorage/`):** Direct Linux `io_uring` async reads (`O_DIRECT` negotiation with buffered/`pread` fallback), mandatory `MarkCpuRangeWritableBeforeKernelIo` UMA hook, weighted priority scheduling with anti-starvation aging, tag cancellation, RFC 1950 `zlib` (`flate2`), wire-compatible **32-stream bit-interleaved GDeflate 1.0** (`TileStream` `{0x04, 0xFB}` container, `BTYPE=00/01/10` + DEFLATE64 extensions, multi-threaded CPU + core Vulkan 1.3 shared-memory compute shader `gdeflate_decode.comp`), and a synthetic `"BCPK"` byte-level rANS Vulkan 1.3 compute decoder chained with GFX10.3 detiling (not retail Xbox BC-block BCPack).
- **Audio Mixer (`crates/krait-xaudio2/`):** Float32 PCM mixing (`XAudio2RenderFrames` / `KraitSpatialAudioStreamRenderStereo`) with FFmpeg `AV_CODEC_ID_XMA2` (`0x0166`, via the minimal C11 ABI bridge `src/xma2_ffi.c`), `libopus` Xbox Opus (`0x704F`), sample-accurate `PlayBegin`/`PlayLength`/`LoopBegin`/`LoopLength`/`LoopCount` windowing, 5.1/7.1/`7.1.4` bed downmix to stereo, up to 128 3D binaural objects (distance attenuation, equal-power ILD panning, fractional ITD delay, elevation shelving), and an optional runtime-loaded `dlopen` PulseAudio/ALSA playback sink (`output_sink.rs`, enabled via `XAudio2SetAudioOutputEnabled` or `KRAIT_AUDIO_OUTPUT=1`, with headless null fallback).
- **DirectML, GDK, Live, PlayFab & Console OS Crates:** `krait-directml` implements 26 operators on CPU fallback with Vulkan 1.3 SPIR-V compute acceleration across 14 operator modes (`ReLU`, `LeakyReLU`, `Add`, `Mul`, `Clip`, `Subtract`, `Divide`, `Sigmoid`, `Tanh`, `GELU`, `Softmax`, `GEMM`, `Reduce`, and `Cast` for `F32`/`F16`/`I32`), plus WinML runtime primitives. `krait-gameinput` implements GameInput v0–v4 COM vtables (`GetSystemButtonState`, `GetPnpPath`, `DllGetClassObject`/`DllCanUnloadNow`), 16 legacy C exports, and Linux `evdev` gamepad polling (`GameInputPollEvdev` / `EvdevGamepadMapper`). The remaining crates implement host-side API surfaces and synthetic tests for `krait-xgameruntime` (379 crate exports vs 377 in `xgameruntime.dll`, incl. `XGameRuntimeInitializeWithOptions`, `XStoreShowGiftingUI*`, `XSystemAllowFullDownloadBandwidth`, `XGameGetClientId`, `XDisplayGetHdrMode`, `XUserFindUserByDevice`, `XUserGetMsaTokenSilently*`, and real local DLC enumeration/mounting), `krait-xcurl` (83 crate exports with live `rustls` HTTPS vs 72 WinHTTP-backed/offline exports in `XCurl.dll`), `krait-libhttpclient` (112 exports with loopback RFC 6455 WebSockets), `krait-xsapi` (411 exports incl. `XblAchievementsManager*` and `XblNotification*` wired to `krait-cloud` and optional RTA WebSocket upgrade), `krait-xal` (42 exports), `krait-playfab` (428 exports across `PlayFabCore`/`Services`/`GameSave`/`Multiplayer`, `Party*`, and the 72-export WinGDK GameChat2 C ABI plus 22 aliases with in-process loopback), `krait-gamingservices`, and `krait-console-os` (`acp.dll`, `combase_x.dll`, `ws2_32_x.dll`, `toolhelpx.dll`, `dbghelpx.dll`, `dxcompiler_xs.dll`/`dxc_xs.dll`, and CPU/state-tracking `d3d11_x.dll`).

## Architecture

```mermaid
flowchart TD
    subgraph PathA["Path A — Xbox PC (GDK / MSIXVC) via Proton"]
        User["User / Steam / Heroic / Lutris"] --> GUI["krait-gui (GPUI Dashboard, Accounts, Downloads)"]
        GUI --> RunA["krait-run --runtime=proton (CoW / Xodus RAM Overlays, Auth Broker)"]
        User --> RunA
        Play["krait-play (Zero-Permission KPG1 / Win32 Bridge, PNG/PPM)"] --> RunA
        RunA <--> Cloud["krait-cloud (Connected Storage, Policy v1, Achievements v2, Social)"]
        RunA --> Proton["Valve Proton (DXVK / vkd3d-proton)"]
        Proton --> Media["runtime/gst_codec (20-Decoder FFmpeg GStreamer Plugin)"]
        Proton --> Shims["dlls/pe_shims (xgameruntime, xsapi, offline/virtual stubs)"]
        Media --> HostA["Host Vulkan 1.3 & Linux"]
        Shims --> HostA
    end

    subgraph PathB["Path B — Experimental Clean-Room Native Testbed (--runtime=native)"]
        RunB["krait-run --runtime=native"] --> HostBin["krait-host (krait-pe-loader)"]
        Tests["Synthetic PE32+ Suites (tests/*)"] --> HostBin
        HostBin --> Core["krait-kernelx / krait-xmem / krait-telemetry / krait-console-os"]
        HostBin --> Gfx["krait-d3d12 (off-screen) / krait-xg / krait-shader / krait-directml"]
        HostBin --> IO["krait-dstorage (io_uring, 32-stream GDeflate CPU/GPU, BCPK rANS)"]
        HostBin --> Audio["krait-xaudio2 (offline PCM, XMA2, Opus) / krait-gameinput"]
        Gfx --> HostB["Headless Vulkan 1.3 & Linux io_uring / SIGSEGV"]
        IO --> HostB
    end
```

## Prerequisites

### Build Prerequisites

Install the system build dependencies on Ubuntu/Debian (matching `.github/workflows/ci.yml`), plus a recent Rust toolchain (`rustc` / `cargo`):

```bash
sudo apt-get update
sudo apt-get install -y \
  cmake ninja-build python3 \
  clang llvm lld clang-format pkg-config \
  libvulkan-dev spirv-tools glslang-tools libssl-dev \
  libwayland-dev libxkbcommon-dev libfontconfig-dev libfreetype-dev libxcb1-dev \
  libavcodec-dev libavutil-dev libopus-dev \
  mesa-vulkan-drivers
```

Building `krait-gui` with the optional X11 backend (`cargo build -p krait-gui --features x11`) additionally requires `libxkbcommon-x11-dev`.

### Optional Runtime Tools

- **Valve Proton / Steam** (`Proton - Experimental`, `Proton*`, or `GE-Proton*`) — required for `--runtime=proton` (override path with `KRAIT_PROTON_DIR`).
- **`fuse-overlayfs`** — preferred unprivileged copy-on-write overlay backend (falls back to symlink trees if unavailable).
- **`axel`** — optional multi-connection downloader used by `scripts/download_game.sh`.
- **`spectacle` (Wayland) or `import` (X11/XWayland)** — screenshot capture for `krait-play` and visual verification.
- **`notify-send` / `gdbus`** — desktop notifications for achievement unlocks.

## Building & Testing

```bash
# 1. Verify formatting, lints, and hygiene (use --fix to auto-format Rust and C)
bash scripts/check_format.sh
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/check_hygiene.sh

# 2. Build and test Rust workspace (crates/*, krait-inspect, krait-play, krait-run, krait-gui)
cargo build --workspace
cargo test --workspace

# 3. Configure, build, and run CTest suite (PE32+ shims, GStreamer plugin, PE32+ harnesses)
cmake -B build -G Ninja \
  -DKRAIT_INSPECT_BIN="$PWD/target/debug/krait-inspect" \
  -DKRAIT_RUN_BIN="$PWD/target/debug/krait-run" \
  -DKRAIT_HOST_BIN="$PWD/target/debug/krait-host" \
  -DKRAIT_BAKE_BIN="$PWD/target/debug/krait-shader-bake"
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

### Quickstart (Xbox PC GDK Titles)

1. Build the Rust workspace and CMake targets (PE32+ shims under `build/pe_dlls/` and `libgstkraitavdec.so` under `build/gst_plugins/`) using the commands in [Building & Testing](#building--testing).
2. *(Optional, for encrypted `MSIXVC` packages or Xbox account sync)* Initialize the submodule and build the patched `xodus-cli`:
   ```bash
   git submodule update --init --recursive
   bash scripts/build_xodus.sh --cli-only
   ```
3. Launch via the native desktop GUI (`krait-gui`, defaults to `proton`), or directly from the CLI with `--runtime=proton`:
   ```bash
   ./target/debug/krait-gui
   # or:
   ./target/debug/krait-run /path/to/unpacked-title --runtime=proton --offline
   ```
4. **Runtime default note:** `krait-gui` defaults to `proton`, while `krait-run` defaults to `--runtime=native` (the experimental clean-room PE32+ testbed for synthetic harnesses in `tests/`). Always pass `--runtime=proton` when launching real Xbox PC GDK games from the CLI.

### Launching, Baking & Installing Runners (`krait-run`)

```bash
# Launch an Xbox PC GDK title through Proton (auto-detects Proton - Experimental, bridges encrypted MSIXVC executables in RAM, and stages PE32+ shims into game dir + system32; add --nvapi on NVIDIA GPUs for DLSS/Reflex)
./target/debug/krait-run /path/to/unpacked-title --runtime=proton --market US --proton-log --offline

# Execute a synthetic clean-room IMAGE_SUBSYSTEM_XBOX (14) PE32+ test binary via krait-host
./target/debug/krait-run /path/to/synthetic-test.exe --runtime=native --profile=series-x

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

# Import/export Windows Connected Storage (SystemAppData/wgs/containers.index) saves
./target/debug/krait-run wgs-import /path/to/wgs-user-dir /path/to/unpacked-title --json
./target/debug/krait-run wgs-export /path/to/unpacked-title /path/to/wgs-out-dir --json
./target/debug/krait-run checkpoint /path/to/unpacked-title --restore --name boss_gate

# Wrapper script: auto-uses axel with host CPU threads (auto-selects .msixvc with patched xodus-cli) into ~/.local/share/krait-games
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

# Optional X11 backend build (requires libxkbcommon-x11-dev)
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
./target/debug/krait-inspect /path/to/package.msixvc2 --inspect-pkg --json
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
| `KRAIT_ALLOW_XODUS_LOG` | `0` (default) / `1` | Preserve `XODUS_LOG` when `krait-run` or `krait-gui` invokes `xodus-cli` (stripped by default to avoid leaking tokens in trace logs) |
| `XODUS_KEYRING_BACKEND` | `auto` (default) / `kwallet` / `secret-service` | Select Linux keyring backend for patched `xodus-cli` (auto-detects KDE KWallet or GNOME Secret Service; fails on unsupported desktops) |
| `XODUS_KEYRING_WALLET` | *(auto: `xodus` or `networkWallet`)* | Target a specific KDE KWallet wallet for patched `xodus-cli` (entries are restricted to folder `"Xodus Service"` and four Xodus keys) |
| `XODUS_KEYRING_COLLECTION` | *(default collection)* | Target a specific Secret Service collection for patched `xodus-cli` on GNOME |
| `KRAIT_PROTON_DIR` | *(optional)* | Explicit Proton directory containing `proton` (otherwise searches Steam `Proton - Experimental`, `Proton*`, and `GE-Proton*`) |
| `KRAIT_ENABLE_NVAPI` | `0` (default) / `1` | Enable Proton/DXVK NVAPI, DLSS, and Reflex passthrough (`PROTON_ENABLE_NVAPI=1`, `DXVK_ENABLE_NVAPI=1`, `PROTON_HIDE_NVIDIA_GPU=0`; same as `--nvapi`) |
| `KRAIT_SHADER_CACHE_DIR` | `~/.local/share/krait/shaders/<TitleId>` | Persistent per-title shader cache root (`dxvk/`, `vkd3d/`, and `mesa/` subdirectories are created automatically; explicit `DXVK_STATE_CACHE_PATH`, `VKD3D_SHADER_CACHE_PATH`, and `MESA_SHADER_CACHE_DIR` host overrides are preserved) |
| `KRAIT_CLOUD_SYNC` | auto-pull on `--online` | Set `0`/`false` to disable automatic read-only Xbox Connected Storage pull on `--online` launches, or `1`/`true` to enable `--cloud-sync` (pre-launch pull and post-exit sync) |
| `KRAIT_CLOUD_ALLOW_WRITE` | `0` (default) / `1` | Opt into Xbox Connected Storage atom uploads/deletes with `If-Match` concurrency checks and automatic `.krait_backups/pre_push_*` snapshots (same as `--allow-cloud-write`) |
| `KRAIT_GAMERPIC_FILE` | `~/.local/share/krait/profiles/default/gamerpic.png` | Cached Xbox Live gamerpic PNG returned by `XUserGetGamerPictureResult` (falls back to a minimal PNG if absent) |
| `KRAIT_PE_SHIMS_DIR` | *(optional)* | Directory containing freestanding PE32+ `.dll` overrides (defaults to `build/pe_dlls`) |
| `KRAIT_EXTRA_PE_SHIMS_DIR` | *(optional)* | Directory containing opt-in PE32+ override DLLs staged into the prefix and game overlay (same as `--extra-pe-shims-dir`) |
| `KRAIT_GAMEPAD_STATE_FILE` | *(unset)* | Path to a 64-byte `KPG1` virtual gamepad state file read by opt-in XInput/`Windows.Gaming.Input`/GameInput shims and `krait-gui` (alongside Linux `evdev`/`jsdev` controllers) |
| `KRAIT_PLAY_DIR` | `$XDG_STATE_HOME/krait-play` | Default state directory for `krait-play` sessions and captures (override with `--state-dir`) |
| `KRAIT_PLAY_SHIMS_DIR` | *(optional)* | Directory containing `xinput{1_4,1_3,9_1_0}.dll`, `windows.gaming.input.dll`, and `krait-input-bridge.exe` (defaults to `build/pe_play_dlls`) |
| `KRAIT_LAUNCH_READY_FILE` | *(optional)* | Optional handshake file written by `krait-run` after prefix setup so automation tooling can launch `krait-input-bridge.exe` without racing `wineserver -w` |
| `KRAIT_OVERRIDE_BUNDLED` | `0` (default) / `1` | Overwrite game-bundled DLLs when staging PE32+ shims into the game overlay directory (same as `--override-bundled`) |
| `KRAIT_GST_PLUGINS_DIR` | *(optional)* | Directory containing `libgstkraitavdec.so` (defaults to `build/gst_plugins`; same as `--gst-plugins-dir`) |
| `KRAIT_NO_MEDIA_CODEC` | `0` (default) / `1` | Disable automatic GStreamer FFmpeg video decoder plugin injection for Proton (same as `--no-media-codec`) |
| `KRAIT_NO_ASF_DECODEBIN` | `0` (default) / `1` | Skip rewriting `.asf`/`.wma`/`.wmv` Media Foundation byte-stream handlers to Wine's Decodebin handler (applied only when the Proton build bundles `libgstasf.so`) |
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
| `KRAIT_AUDIO_OUTPUT` | `0` (default) / `1` | Enable optional runtime-loaded (`dlopen`) PulseAudio/ALSA playback sink in `krait-xaudio2` |
| `KRAIT_AUDIO_SINK` | `auto` (default) / `pulse` / `alsa` / `null` | Select playback sink backend in `krait-xaudio2` (`output_sink.rs`) |
| `KRAIT_PACKAGE_NAME` | *(manifest)* | Package name propagated from `MicrosoftGame.config` or `AppxManifest.xml` |
| `KRAIT_PACKAGE_FAMILY_NAME` | *(manifest)* | Package Family Name (`PFN`) propagated to AppModel shims and Connected Storage |
| `KRAIT_PACKAGE_FULL_NAME` | *(manifest)* | Package Full Name propagated to AppModel Package Identity shims |
| `KRAIT_PACKAGE_PUBLISHER` | *(manifest)* | Package publisher distinguished name propagated to AppModel shims |
| `KRAIT_PACKAGE_PUBLISHER_ID` | *(manifest)* | Package publisher hash ID propagated to AppModel shims |
| `KRAIT_PACKAGE_VERSION` | *(manifest)* | Package version string propagated to AppModel shims |
| `KRAIT_PACKAGE_PATH` | *(game dir)* | Mapped Windows package root path (`Z:\...`) exposed to AppModel shims |
| `KRAIT_PLAYFAB_ONLINE` | `0` (default) / `1` | Enable optional dynamic WinHTTP REST transport inside `playfab_pe.c` |
| `KRAIT_PLAYFAB_ENDPOINT` | *(optional)* | Custom PlayFab endpoint URL used when `KRAIT_PLAYFAB_ONLINE=1` |
| `KRAIT_PARTY_LAN_PORT` | *(unset)* | Optional UDP port enabling `KPF1` LAN framing via `ws2_32.dll` inside `playfab_pe.c` |
| `KRAIT_GUI_START_VIEW` | `home` | Optional initial view for `krait-gui` (`home`, `guide`, `library`, `store`, `downloads`, `accounts`, `settings`, `logs`) |
| `KRAIT_GUI_SKIP_DESKTOP_INSTALL` | *(unset)* | Set to `1` to skip auto-installing the user XDG desktop entry and hicolor icon on `krait-gui` startup |
| `KRAIT_GUI_LANG` | *(auto)* | Override `krait-gui` UI language (`auto`, `en`, `zh-CN`, `zh-TW`) |

## Repository Layout

| Path | Description |
| :--- | :--- |
| `assets/` | Project emblem (`krait-icon.png`, `krait-icon.svg`) and metadata-stripped runtime showcase captures (`assets/screenshots/`) |
| `crates/` | Rust compatibility crates: `krait-abi`, `krait-xmem`, `krait-telemetry`, `krait-kernelx`, `krait-xgameruntime`, `krait-gameinput`, `krait-xcurl`, `krait-libhttpclient`, `krait-xsapi`, `krait-xal`, `krait-playfab`, `krait-gamingservices`, `krait-directml`, `krait-console-os`, `krait-cloud`, `krait-xg`, `krait-d3d12`, `krait-xaudio2` (with minimal C11 FFmpeg ABI bridge `src/xma2_ffi.c`), `krait-dstorage`, `krait-shader` (`krait-shader-bake`), and `krait-pe-loader` (`krait-host`) |
| `tools/krait-inspect/` | Pure-Rust PE32/PE32+ analyzer, manifest parser, export diffing, and stub generator |
| `tools/krait-play/` | Zero-device-permission gameplay automation CLI, daemon, PNG/`P6` PPM capture and downscaling, and playbook runner |
| `launcher/` | `krait-run` CLI, overlay prefix manager, `MSIXVC` inspector, and Steam/Heroic/Lutris installers |
| `gui/` | Native GPUI `0.3.0` Xbox Series X\|S-style console dashboard (`krait-gui`) with Linux game controller support (`evdev`/`jsdev`/`KPG1`), app icon/desktop integration, EN/`zh-CN`/`zh-TW` i18n, Home hero/tile strip, slide-over Guide, library, Xbox account sync, downloads, and lifecycle management |
| `runtime/gst_codec/` | 20-decoder GStreamer 1.x audio/video decoder plugin (`libgstkraitavdec.so`) backed by host FFmpeg libraries (10 video + 10 audio decoders) |
| `dlls/pe_shims/` | Cross-compiled freestanding C PE32+ overrides (131 `.dll` shims) and opt-in playtest PE binaries |
| `xodus-patches/` | `GPL-3.0-only` patches applied when building `third_party/xodus` via `scripts/build_xodus.sh` (non-interactive downloads and `xsts` token subcommand) |
| `third_party/xodus/` | Optional `GPL-3.0` git submodule (`xodus-gaming/xodus`, initialize with `git submodule update --init --recursive`) |
| `tests/` | Clean-room C11 GStreamer plugin test, C11 DirectStorage 1.2/1.3 & 32-stream GDeflate unit/COM test, C11 AppModel/WinRT/XAudio2_9Redist/XboxLive.Storage COM tests, and synthetic `IMAGE_SUBSYSTEM_XBOX` PE32+ suites (`gst_codec_unit`, `dstorage_gdeflate_unit`, `appmodel_winrt_unit`, `pe_subsystem`, `gdk_unit`, `d3d12x_smoke`, `dstorage_bench`, `scarlett_e2e`) |
| `scripts/` | PE subsystem tool, `build_xodus.sh`, `download_game.sh`, `package_release.sh`, `check_format.sh`, and `check_hygiene.sh` |
| `packaging/` | Freedesktop desktop entry (`io.github.krait.Krait.desktop`) bundled into Linux release archives |
| `.github/` | CI/release workflows (`ci.yml`, `release.yml`), issue templates (`bug_report.yml`, `game_compat.yml`), and pull request template |
| `docs/` | Subsystem design specifications ([docs/README.md](./docs/README.md)) |

## Release Packaging & Installation

Bundle a self-contained Linux x86-64 release archive (`dist/krait-<version>-linux-x86_64.tar.gz` and matching `.sha256` checksum) containing `krait-run`, `krait-gui`, `krait-inspect`, `krait-play`, `krait-host`, `krait-shader-bake`, all 131 PE32+ overrides, playtest shims, `libgstkraitavdec.so`, icons, desktop entry, and helper scripts:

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

> **Portability Note:** Prebuilt Linux release archives are built on Ubuntu 24.04 (`glibc >= 2.39`) against FFmpeg 6 (`libavcodec.so.60`). On distributions with older `glibc` or a different FFmpeg SONAME (`libavcodec.so.61`/`62`), build from source or pass `--no-media-codec` if `libgstkraitavdec.so` cannot resolve host `libavcodec`.

## Documentation & Contributing

- **Design Specs:** [docs/README.md](./docs/README.md)
- **Contributing Guide:** [CONTRIBUTING.md](./CONTRIBUTING.md)
- **Security Policy:** [SECURITY.md](./SECURITY.md)
- **Code of Conduct:** [CODE_OF_CONDUCT.md](./CODE_OF_CONDUCT.md)
- **Agent & Repository Rules:** [AGENTS.md](./AGENTS.md)
- **Third-Party Notices & License Boundaries:** [THIRD-PARTY.md](./THIRD-PARTY.md)

## License

- The Krait repository (`crates/`, `tools/`, `launcher/`, `gui/`, `runtime/`, `dlls/`, `xodus-patches/`, `tests/`, `scripts/`, `packaging/`, `assets/`) is licensed under **[GPL-3.0-only](./LICENSE)**.
- **No-copy boundary:** No code is copied, translated, or adapted from GPL-2.0-only `shadPS4` or closed-source `XWine1`.
