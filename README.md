<p align="center">
  <img src="assets/krait-icon.png" alt="Krait" width="144" height="144" />
</p>

<h1 align="center">Krait</h1>

<p align="center">
  <strong>Linux compatibility launcher for Xbox PC (GDK / MSIXVC) software via Valve Proton,<br />
  plus a clean-room Vulkan 1.3 testbed for Xbox Series X|S API research.</strong>
</p>

<p align="center">
  <a href="./LICENSE"><img alt="License: GPL-3.0-only" src="https://img.shields.io/badge/license-GPL--3.0--only-2ECC71.svg" /></a>
  <img alt="Vulkan 1.3" src="https://img.shields.io/badge/Vulkan-1.3-D93829.svg" />
  <img alt="Rust &amp; C11" src="https://img.shields.io/badge/Rust%20%26%20C11-Linux%20x86--64-22303F.svg" />
</p>

---

## Overview

Krait is an experimental (pre-alpha) Linux project with two separate runtimes:

- **Proton runtime (`--runtime=proton`):** Runs user-owned Xbox PC (GDK / MSIXVC) titles on Valve Proton with isolated overlays, PE32+ GDK shims, cloud save sync, and host-FFmpeg video/audio decoding.
- **Native testbed (`--runtime=native` / `krait-host`):** Runs Krait's synthetic C/PE32+ harnesses against clean-room Vulkan 1.3, `io_uring`, shader, and audio crates.

Krait contains no Microsoft SDK headers, copyrighted DLLs, firmware blobs, retail keys, or game assets.

## Status

| Status | Scope | Notes |
| :--- | :--- | :--- |
| **Working** | Xbox PC (GDK / MSIXVC) via `--runtime=proton` | Unpacked and Xodus-encrypted titles on Valve Proton (DXVK/`vkd3d-proton`). Supports CoW/RAM overlays, 20-decoder media plugin, cloud saves, achievements, social sync, `krait-gui`, `krait-inspect`, and `krait-play`. |
| **Experimental** | Native testbed via `--runtime=native` | Headless Vulkan 1.3 crates tested against `tests/*` only. Not bridged to Proton/Wine (no `__wine_unix_call`). |
| **Unsupported** | Retail console packages & live multiplayer | Encrypted `.xvc` console images, retail Series X\|S / Xbox One execution, and live Xbox Live multiplayer, voice chat, or PlayFab backends inside Proton shims. |

## Runtime Showcase

Captured live on Linux with `--runtime=proton --online` and read-only Xbox Live Connected Storage pull enabled. Images are cropped to the game viewport with PNG metadata stripped.

<table>
  <tr>
    <td align="center" width="33%">
      <img src="assets/screenshots/showcase-2d-action-cloud-save.png" alt="Brotato with synced cloud save loaded" width="100%" />
      <br />
      <sub><strong>Brotato</strong> — synced cloud save loaded live via <code>XGameSave</code></sub>
    </td>
    <td align="center" width="33%">
      <img src="assets/screenshots/showcase-3d-survival-cloud-save.png" alt="Palworld with synced cloud save worlds loaded" width="100%" />
      <br />
      <sub><strong>Palworld</strong> — cloud-synced save worlds (world names masked) loaded via Connected Storage</sub>
    </td>
    <td align="center" width="33%">
      <img src="assets/screenshots/showcase-puzzle-cloud-save.png" alt="Not Not 2 - A Brain Challenge with synced cloud save loaded" width="100%" />
      <br />
      <sub><strong>Not Not 2 - A Brain Challenge</strong> — synced cloud save loaded live via <code>XGameSave</code></sub>
    </td>
  </tr>
</table>

## Features

### Xbox PC Runtime (Proton)

- **Launcher & overlays (`launcher/`):** Parses `MicrosoftGame.config` (with `AppxManifest.xml` fallback) and runs games inside `fuse-overlayfs` or symlink overlays (`G:\`, `T:\`, `D:\`). Xodus-encrypted executables decrypt into ephemeral RAM overlays (`krait-mem-*`) removed on exit.
- **Bundled-DLL safety:** Preserves nested game-bundled DLLs by default (always updates `xgameruntime.dll`, plus `libHttpClient*.dll` when offline). Pass `--override-bundled` to replace bundled copies.
- **Media codecs (`runtime/gst_codec/`):** Ships `libgstkraitavdec.so` (10 video + 10 audio decoders via host FFmpeg) and routes MP4/ASF Media Foundation handlers through Wine Decodebin.
- **Cloud saves & Xbox Live (`crates/krait-cloud/`):** Three-way sync across Xbox Connected Storage (read-only pull by default; opt-in push with `If-Match` and pre-push backups), local directories, and WebDAV. Includes Policy v1 ECDSA P-256 signing, Achievements v2, Social/PeopleHub/Presence, NSAL, and desktop notifications.
- **PE32+ shims (`dlls/pe_shims/`):** 131 freestanding `kernel32`-only AMD64 DLLs. Functional Proton shims cover `xgameruntime`, `xsapi`, `XCurl`/`libHttpClient`, `GameInput` (v0–v4), `DirectStorage` 1.2/1.3 (GDeflate/Zlib), AppModel/WinRT, and `Windows.Gaming.XboxLive.Storage`; console graphics/audio/ML shims remain stubs.
- **Desktop GUI (`gui/`):** Native GPUI `0.3.0` console-style launcher (`krait-gui`, Wayland default, optional `--features x11`, zero webviews) with EN/`zh-CN`/`zh-TW` i18n, game controller navigation, account sync, parallel downloads, checkpoints, and runner installers.
- **Static analyzer (`tools/krait-inspect/`):** Pure-Rust PE32/PE32+ inspector, manifest parser, `.xvd`/`.xvc`/`.msixvc` header reader, export auditor, matrix diffing, and C++20 stub generator.
- **Gameplay automation (`tools/krait-play/`):** Zero-device-permission virtual XInput/`Windows.Gaming.Input`/GameInput shims and Win32 input bridge over a `0600` Unix socket, with PNG/`P6` PPM capture, grid overlays, playbooks, and auto-play policies.

### Experimental Native Testbed (`--runtime=native`)

See [docs/README.md](./docs/README.md) for subsystem details:

- **Loader & OS (`krait-pe-loader`, `krait-kernelx`, `krait-xmem`, `krait-telemetry`):** Loads synthetic `IMAGE_SUBSYSTEM_XBOX (14)` images with Series X/S profiles, 7C/14T affinity mapping, UMA dirty tracking, PIX/ETW telemetry, and a `SIGSEGV`/`SIGBUS` crash handler.
- **Graphics & ML (`krait-d3d12`, `krait-xg`, `krait-directml`):** Headless Vulkan 1.3 `D3D12X*` prototype with two-tier UMA memory and off-screen `PresentX`, GFX10.3 texture detiler, and DirectML (14 Vulkan compute modes, 26 CPU ops).
- **Shaders (`krait-shader`):** DXBC Xbox metadata stripping, SHA-256 disk cache (`cache_v1.bin` + `krait-shader-bake`), raw RDNA2 subset decoder, direct `SSA IR -> SPIR-V 1.6` emitter, and optional HLSL lifter.
- **Storage (`krait-dstorage`):** `io_uring` async reads, RFC 1950 Zlib, 32-stream GDeflate 1.0 (CPU + Vulkan compute), and synthetic `"BCPK"` rANS compute.
- **Audio, input & API crates:** `krait-xaudio2` (XMA2 via `xma2_ffi.c`, Opus, 7.1.4/3D Spatial Audio, optional PulseAudio/ALSA sink), `krait-gameinput` (`evdev`), `krait-xsapi` (411 exports), `krait-xal` (42), `krait-playfab` (428), `krait-gamingservices`, `krait-xcurl`, `krait-libhttpclient`, and `krait-console-os`.

## Architecture

```mermaid
flowchart TD
    subgraph PathA["Xbox PC (GDK / MSIXVC) via Proton"]
        User["User / Steam / Heroic / Lutris"] --> GUI["krait-gui (GPUI)"]
        GUI --> RunA["krait-run --runtime=proton"]
        User --> RunA
        Play["krait-play (KPG1 / Win32 Bridge)"] --> RunA
        RunA <--> Cloud["krait-cloud (Saves, Achievements, Social)"]
        RunA --> Proton["Valve Proton (DXVK / vkd3d-proton)"]
        Proton --> Media["runtime/gst_codec (20 FFmpeg Decoders)"]
        Proton --> Shims["dlls/pe_shims (131 PE32+ Shims)"]
    end

    subgraph PathB["Native Testbed (--runtime=native)"]
        RunB["krait-run --runtime=native"] --> HostBin["krait-host"]
        Tests["Synthetic Tests (tests/*)"] --> HostBin
        HostBin --> Core["kernelx / xmem / telemetry / console-os"]
        HostBin --> Gfx["d3d12 / xg / shader / directml"]
        HostBin --> IO["dstorage / xaudio2 / gameinput"]
    end
```

## Prerequisites

Ubuntu/Debian build dependencies (matching `.github/workflows/ci.yml`), plus Rust (`rustc`/`cargo`):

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

Add `libxkbcommon-x11-dev` when building `krait-gui` with `--features x11`.

Optional runtime tools:

- **Valve Proton / Steam** (`Proton - Experimental`, `Proton*`, or `GE-Proton*`) — required for `--runtime=proton`.
- **`fuse-overlayfs`** — unprivileged copy-on-write overlays (falls back to symlinks).
- **`axel`** — parallel downloads for `scripts/download_game.sh`.
- **`spectacle` (Wayland) or `import` (X11/XWayland)** — screenshot capture for `krait-play`.
- **`notify-send` / `gdbus`** — desktop achievement notifications.

## Building & Testing

```bash
# Formatting, lints, and hygiene (pass --fix to auto-format)
bash scripts/check_format.sh
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/check_hygiene.sh

# Rust workspace
cargo build --workspace
cargo test --workspace

# CMake + CTest (PE32+ shims, GStreamer plugin, synthetic test suites)
cmake -B build -G Ninja \
  -DKRAIT_INSPECT_BIN="$PWD/target/debug/krait-inspect" \
  -DKRAIT_RUN_BIN="$PWD/target/debug/krait-run" \
  -DKRAIT_HOST_BIN="$PWD/target/debug/krait-host" \
  -DKRAIT_BAKE_BIN="$PWD/target/debug/krait-shader-bake"
cmake --build build
ctest --test-dir build --output-on-failure

# Headless Mesa lavapipe verification
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json \
  cargo test --workspace
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json \
  ctest --test-dir build --output-on-failure
```

Enable repository Git hooks once per clone:

```bash
git config core.hooksPath .githooks
```

## Usage

### Quickstart

1. Build the Rust workspace and CMake targets above (`build/pe_dlls/` and `build/gst_plugins/`).
2. *(Optional, for encrypted `MSIXVC` titles or Xbox login)* Build patched `xodus-cli`:
   ```bash
   git submodule update --init --recursive
   bash scripts/build_xodus.sh --cli-only
   ```
3. Launch via `krait-gui` (defaults to `proton`) or `krait-run --runtime=proton`:
   ```bash
   ./target/debug/krait-gui
   ./target/debug/krait-run /path/to/unpacked-title --runtime=proton --offline
   ```

> `krait-run` defaults to `--runtime=native` (synthetic testbed). Always pass `--runtime=proton` for Xbox PC GDK titles.

### `krait-run`

```bash
# Launch an Xbox PC GDK title (add --nvapi for NVIDIA DLSS/Reflex, --online for Xbox Live/cloud pull)
./target/debug/krait-run /path/to/unpacked-title --runtime=proton --market US --proton-log --offline

# Run a synthetic IMAGE_SUBSYSTEM_XBOX (14) binary on krait-host
./target/debug/krait-run /path/to/synthetic-test.exe --runtime=native --profile=series-x

# Audit title imports or pre-bake shaders
./target/debug/krait-run audit /path/to/unpacked-title --market US [--json]
./target/debug/krait-run bake /path/to/unpacked-title --backend=spirv

# Inspect or extract .xvd / .xvc / .msixvc packages
./target/debug/krait-run inspect-pkg /path/to/package.xvc
./target/debug/krait-run unpack-pkg /path/to/package.xvc --out /path/to/unpacked [--cik /path/to/title.cik]

# Xodus authentication, downloads, and streaming extraction (no .cik written to disk)
./target/debug/krait-run xodus-status
./target/debug/krait-run xodus-auth
./target/debug/krait-run xodus-token --relying-party http://xboxlive.com
./target/debug/krait-run xodus-streaming <product-id> ~/.local/share/krait-games/<game-name>
./target/debug/krait-run xodus-download <product-id>
./target/debug/krait-run xodus-extract /path/to/package.msixvc ~/.local/share/krait-games/<game-name>
./target/debug/krait-run xodus-logout --device

# Cloud saves, achievements, social, checkpoints, and Windows wgs import/export
./target/debug/krait-run sync /path/to/unpacked-title --status --remote /path/to/cloud-dir
./target/debug/krait-run sync /path/to/unpacked-title --pull --remote https://dav.example.org/saves
./target/debug/krait-run sync /path/to/unpacked-title --push --remote xbox --conflict=newest
./target/debug/krait-run /path/to/unpacked-title --runtime=proton --cloud-sync --cloud-remote /path/to/cloud-dir
./target/debug/krait-run achievements /path/to/unpacked-title --list
./target/debug/krait-run achievements /path/to/unpacked-title --unlock ach_first --name "First Step" --gamerscore 25
./target/debug/krait-run achievements /path/to/unpacked-title --progress ach_veteran 50
./target/debug/krait-run achievements /path/to/unpacked-title --sync --remote /path/to/cloud-dir
./target/debug/krait-run social --friends --presence [--json]
./target/debug/krait-run checkpoint /path/to/unpacked-title --save --name boss_gate
./target/debug/krait-run checkpoint /path/to/unpacked-title --list --json
./target/debug/krait-run checkpoint /path/to/unpacked-title --restore --name boss_gate
./target/debug/krait-run wgs-import /path/to/wgs-user-dir /path/to/unpacked-title --json
./target/debug/krait-run wgs-export /path/to/unpacked-title /path/to/wgs-out-dir --json

# Batch download helper (defaults to ~/.local/share/krait-games)
bash scripts/download_game.sh <product-id> [US] [--threads N] [--all-files|--interactive]
bash scripts/download_game.sh --list /path/to/products.txt [--threads N]

# Desktop runner integrations
./target/debug/krait-run install-steam-tool --gamescope --hdr --mangohud
./target/debug/krait-run install-heroic-tool --gamescope --hdr --mangohud
./target/debug/krait-run install-lutris-runner --mangohud
```

> **Privacy:** `krait-run` strips `XODUS_LOG` before invoking `xodus-cli` (unless `KRAIT_ALLOW_XODUS_LOG=1`) and refuses to extract packages inside the repository tree.

### `krait-gui`

Native GPUI launcher with silent KDE KWallet / GNOME Secret Service sign-in, owned games sync (`TitleHub` + `xodus-cli collection` MSA Store game entitlements, excluding common Store apps), **PC Game Pass** catalog browsing, uncropped cover thumbnails, inline download queue progress buttons, support badges (`Supported`, `Console · Ready`, `Console · Needs CIK`, `Not Supported`), persistent download queue (`downloads.json`), retail `.xvc`/`.xvd` + user `.cik` import, and live Xbox Live multiplayer (MPSD, SmartMatch, RTA). See [07-gpui-launcher.md](./docs/07-gpui-launcher.md) and the [interactive HTML mock](./docs/gui-design-mock.html).

```bash
cargo build -p krait-gui            # Wayland (default)
cargo build -p krait-gui --features x11
./target/debug/krait-gui
```

### `krait-play`

```bash
./target/debug/krait-play start /path/to/unpacked-title --runtime=proton --state-dir .krait-play --wait-ready 15
./target/debug/krait-play capture --name menu --grid --state-dir .krait-play
./target/debug/krait-play capture --name frame --format=ppm --max-width 320 --state-dir .krait-play
./target/debug/krait-play pad-tap a --state-dir .krait-play
./target/debug/krait-play mouse-click 0.50 0.82 --state-dir .krait-play
./target/debug/krait-play auto-play --policy=arena-kite --duration 5 --state-dir .krait-play
./target/debug/krait-play run-playbook .krait-play/sample.json --state-dir .krait-play
./target/debug/krait-play stop --all --state-dir .krait-play
```

### `krait-inspect`

```bash
./target/debug/krait-inspect /path/to/game.exe
./target/debug/krait-inspect /path/to/unpacked-title --audit [--json]
./target/debug/krait-inspect /path/to/game.exe --emit-stubs /path/to/stubs
./target/debug/krait-inspect /path/to/game.exe --diff-matrix /path/to/exports.json
./target/debug/krait-inspect /path/to/package.msixvc2 --inspect-pkg --json
```

## Environment Variables

| Variable | Values / Default | Purpose |
| :--- | :--- | :--- |
| `KRAIT_LOG` | `channel=level,...` | Per-channel logs (`loader`, `kernelx`, `uma`, `d3d12xs`, `xg`, `shader`, `dstorage`, `gdk`, `audio`, `input`) |
| `KRAIT_LOG_FORMAT` | `text` / `json` | Log format |
| `KRAIT_LOG_FILE` | `/path/to/session.log` | Mirror logs to a file |
| `KRAIT_TOPOLOGY` | `console` / `host` | Report 7C/14T Zen 2 or host CPU count |
| `KRAIT_PROFILE` | `series-x` / `series-s` | Console hardware profile and memory budget |
| `KRAIT_GPU_INDEX` | `0` | Vulkan physical device index |
| `KRAIT_UMA_MODE` | `auto` / `tier1` / `tier2` | Force host-import or shadow UMA mode |
| `KRAIT_UMA_TRACKER` | `mprotect` / `uffd` | Dirty-page tracker backend |
| `KRAIT_SHADER_BACKEND` | `spirv` / `hlsl` | Direct SPIR-V 1.6 emitter or HLSL lifter |
| `KRAIT_DXC_MODE` | `auto` / `spirv` / `dxil` / `glslang` | Compiler used in HLSL lifter mode |
| `KRAIT_VK_VALIDATION` | `0` / `1` | Enable `VK_LAYER_KHRONOS_validation` |
| `KRAIT_PIX_LABELS` | `0` / `1` | Forward `pixevt` markers to `VK_EXT_debug_utils` |
| `KRAIT_FRAME_PACING` | `0` / `1` | Pace `D3D12XWaitFrameEvent` waits |
| `KRAIT_STATS` | `0` / `1` | Print frame-time, shader, UMA, and storage counters |
| `KRAIT_STATS_FILE` | `/path/to/stats.json` | Export statistics as JSON or CSV |
| `KRAIT_DSTORAGE_MAX_INFLIGHT_MB` | `256` | In-flight memory cap for `krait-dstorage` |
| `KRAIT_OFFLINE` | `1` / `0` | Offline-first mode for `xgameruntime` and HTTP shims |
| `KRAIT_TITLE_ID` | *(manifest)* | Title ID from `MicrosoftGame.config` |
| `KRAIT_STORE_ID` | *(manifest)* | Store product ID |
| `KRAIT_MSA_APP_ID` | *(manifest)* | Microsoft account app ID |
| `KRAIT_SCID` | *(manifest)* | Xbox Live Service Configuration ID |
| `KRAIT_GDK_TRACE` | `0` / `1` | Verbose `OutputDebugStringA` traces in `xgameruntime.dll` |
| `KRAIT_NO_WINHTTP_DECOMPRESS` | `0` / `1` | Disable transparent WinHTTP gzip/deflate decompression bridge |
| `KRAIT_INVITE_URI` | *(unset)* | URI delivered to `XGameInvite` callbacks |
| `KRAIT_LAUNCH_URI` | *(unset)* | URI delivered to `XGameProtocol` callbacks |
| `KRAIT_XODUS_TOKEN` | *(unset)* | Online session token from `xodus-cli` |
| `KRAIT_AUTH_DIR` | *(ephemeral)* | `0700` IPC dir for the per-URL XSTS auth broker |
| `KRAIT_AUTH_SIGN` | `0` / `1` | Enable Policy v1 ECDSA P-256 request signing |
| `KRAIT_LIVE_MULTIPLAYER` | `0` / `1` | Enable live multiplayer session and RTA flags when launching from `krait-gui` |
| `KRAIT_CIK_PATH` | *(unset)* | Optional user-supplied `.cik` file or directory passed when launching console packages |
| `KRAIT_XBL_MPSD_URL` | `https://sessiondirectory.xboxlive.com` | Override MPSD endpoint base URL |
| `KRAIT_XBL_SMARTMATCH_URL` | `https://smartmatch.xboxlive.com` | Override SmartMatch endpoint base URL |
| `KRAIT_XBL_RTA_URL` | `wss://rta.xboxlive.com/connect` | Override Xbox Live RTA WebSocket URL |
| `KRAIT_XODUS_BIN` | *(auto)* | Path to `xodus-cli` |
| `KRAIT_XODUS_SERVICE_BIN` | *(auto)* | Path to `xodus-service` for `--start-xodus-service` |
| `KRAIT_ALLOW_XODUS_LOG` | `0` / `1` | Preserve `XODUS_LOG` when calling `xodus-cli` |
| `XODUS_KEYRING_BACKEND` | `auto` / `kwallet` / `secret-service` | Linux keyring backend for patched `xodus-cli` (KDE or GNOME only) |
| `XODUS_KEYRING_WALLET` | *(auto)* | Target KDE wallet (auto-picks `xodus` or `networkWallet`) |
| `XODUS_KEYRING_COLLECTION` | *(default)* | Target Secret Service collection on GNOME |
| `KRAIT_PROTON_DIR` | *(auto)* | Path to Proton directory containing `proton` |
| `KRAIT_ENABLE_NVAPI` | `0` / `1` | Enable NVAPI, DLSS, and Reflex passthrough (`--nvapi`) |
| `KRAIT_SHADER_CACHE_DIR` | `~/.local/share/krait/shaders/<TitleId>` | Per-title shader cache directory |
| `KRAIT_CLOUD_SYNC` | auto-pull on `--online` | `0` disables auto-pull; `1` enables pre/post sync |
| `KRAIT_CLOUD_ALLOW_WRITE` | `0` / `1` | Opt in to Connected Storage uploads/deletes (`--allow-cloud-write`) |
| `KRAIT_CLOUD_REMOTE` | *(unset)* | Cloud remote (`xbox`, local path/`file://`, or WebDAV URL) |
| `KRAIT_CLOUD_USER` | *(unset)* | WebDAV Basic auth username |
| `KRAIT_CLOUD_PASS` | *(unset)* | WebDAV Basic auth password |
| `KRAIT_CLOUD_TOKEN` | *(unset)* | WebDAV Bearer token |
| `KRAIT_SAVE_DIR` | `~/.local/share/krait/saves/<TitleId>` | Override per-title save directory |
| `KRAIT_GAMERPIC_FILE` | `~/.local/share/krait/profiles/default/gamerpic.png` | Cached gamerpic PNG path |
| `KRAIT_GAMERTAG` | *(profile)* | Override classic gamertag |
| `KRAIT_MODERN_GAMERTAG` | *(profile)* | Override modern gamertag |
| `KRAIT_MODERN_GAMERTAG_SUFFIX` | *(profile)* | Override modern gamertag suffix |
| `KRAIT_UNIQUE_MODERN_GAMERTAG` | *(profile)* | Override unique modern gamertag (`Name#Suffix`) |
| `KRAIT_XUID` | *(profile)* | Override decimal XUID |
| `KRAIT_ACHIEVEMENTS_DIR` | *(auto)* | Override per-title achievements directory |
| `KRAIT_EVENT_SPOOL` | *(auto)* | Path to incremental `events.spool` file |
| `KRAIT_NOTIFICATIONS` | `1` / `0` | Enable desktop achievement notifications |
| `KRAIT_PE_SHIMS_DIR` | `build/pe_dlls` | Directory of PE32+ override DLLs |
| `KRAIT_EXTRA_PE_SHIMS_DIR` | *(unset)* | Opt-in extra PE32+ shims directory |
| `KRAIT_OVERRIDE_BUNDLED` | `0` / `1` | Replace game-bundled DLLs with Krait shims |
| `KRAIT_GAMEPAD_STATE_FILE` | *(unset)* | Path to 64-byte `KPG1` virtual gamepad state file |
| `KRAIT_PLAY_DIR` | `$XDG_STATE_HOME/krait-play` | Default `krait-play` state directory |
| `KRAIT_PLAY_SHIMS_DIR` | `build/pe_play_dlls` | Opt-in playtest PE shims directory |
| `KRAIT_LAUNCH_READY_FILE` | *(unset)* | Ready-handshake file written after prefix setup |
| `KRAIT_GST_PLUGINS_DIR` | `build/gst_plugins` | Directory containing `libgstkraitavdec.so` |
| `KRAIT_NO_MEDIA_CODEC` | `0` / `1` | Disable GStreamer FFmpeg plugin injection |
| `KRAIT_NO_ASF_DECODEBIN` | `0` / `1` | Skip rewriting `.asf`/`.wma`/`.wmv` handlers |
| `KRAIT_XBL_TITLESTORAGE_URL` | `https://titlestorage.xboxlive.com` | Connected Storage endpoint override |
| `KRAIT_XBL_ACHIEVEMENTS_URL` | `https://achievements.xboxlive.com` | Achievements v2 endpoint override |
| `KRAIT_XBL_SOCIAL_URL` | `https://social.xboxlive.com` | Social summary endpoint override |
| `KRAIT_XBL_PEOPLEHUB_URL` | `https://peoplehub.xboxlive.com` | PeopleHub endpoint override |
| `KRAIT_XBL_PRESENCE_URL` | `https://userpresence.xboxlive.com` | User Presence endpoint override |
| `KRAIT_XBL_RTA_URL` | *(unset)* | Optional `ws://`/`wss://` RTA endpoint |
| `KRAIT_WS_HANDSHAKE_TIMEOUT_MS` | `5000` | WebSocket handshake timeout (ms) |
| `KRAIT_AUDIO_OUTPUT` | `0` / `1` | Enable optional `dlopen` PulseAudio/ALSA sink |
| `KRAIT_AUDIO_SINK` | `auto` / `pulse` / `alsa` / `null` | Audio sink backend in `krait-xaudio2` |
| `KRAIT_PACKAGE_NAME` | *(manifest)* | Package name for AppModel shims |
| `KRAIT_PACKAGE_FAMILY_NAME` | *(manifest)* | Package Family Name (`PFN`) |
| `KRAIT_PACKAGE_FULL_NAME` | *(manifest)* | Package Full Name |
| `KRAIT_PACKAGE_PUBLISHER` | *(manifest)* | Package publisher DN |
| `KRAIT_PACKAGE_PUBLISHER_ID` | *(manifest)* | Package publisher ID |
| `KRAIT_PACKAGE_VERSION` | *(manifest)* | Package version string |
| `KRAIT_PACKAGE_PATH` | *(game dir)* | Mapped package root (`Z:\...`) |
| `KRAIT_PLAYFAB_ONLINE` | `0` / `1` | Enable dynamic WinHTTP REST in `playfab_pe.c` |
| `KRAIT_PLAYFAB_ENDPOINT` | *(unset)* | Custom PlayFab endpoint URL |
| `KRAIT_PARTY_LAN_PORT` | *(unset)* | UDP port for `KPF1` LAN framing in `playfab_pe.c` |
| `KRAIT_GUI_START_VIEW` | `home` | Initial `krait-gui` view |
| `KRAIT_GUI_SKIP_DESKTOP_INSTALL` | *(unset)* | `1` skips XDG desktop/icon auto-install |
| `KRAIT_GUI_LANG` | `auto` | `krait-gui` UI language (`auto`, `en`, `zh-CN`, `zh-TW`) |

## Repository Layout

| Path | Description |
| :--- | :--- |
| `assets/` | App icons and metadata-stripped showcase PNGs (`assets/screenshots/`) |
| `crates/` | 21 Rust compatibility crates (`krait-*`) |
| `launcher/` | `krait-run` CLI, overlay manager, and runner installers |
| `gui/` | Native GPUI `0.3.0` desktop launcher (`krait-gui`) |
| `tools/krait-inspect/` | PE analyzer, manifest parser, and export auditor |
| `tools/krait-play/` | Zero-permission gameplay automation CLI/daemon |
| `runtime/gst_codec/` | 20-decoder FFmpeg GStreamer plugin (`libgstkraitavdec.so`) |
| `dlls/pe_shims/` | 131 freestanding C PE32+ overrides and playtest shims |
| `xodus-patches/` | `GPL-3.0-only` patches for `third_party/xodus/` |
| `third_party/xodus/` | Optional `GPL-3.0` submodule (`xodus-gaming/xodus`) |
| `tests/` | C11 unit tests and synthetic `IMAGE_SUBSYSTEM_XBOX` PE32+ suites |
| `scripts/` | Build, download, packaging, formatting, and hygiene scripts |
| `packaging/` | Freedesktop desktop entry (`io.github.krait.Krait.desktop`) and AppStream metainfo (`io.github.krait.Krait.appdata.xml`) |
| `.github/` | CI/release workflows and issue/PR templates |
| `docs/` | Subsystem architecture docs ([docs/README.md](./docs/README.md)) |

## Release Packaging & Installation

Run the portable AppImage (GUI by default, or pass a bundled CLI tool name):

```bash
chmod +x Krait-0.1.0-x86_64.AppImage
./Krait-0.1.0-x86_64.AppImage                  # launch krait-gui
./Krait-0.1.0-x86_64.AppImage krait-run --help   # invoke krait-run, krait-inspect, krait-play, etc.
```

Build release artifacts locally:

```bash
bash scripts/package_release.sh --version 0.1.0
bash scripts/package_appimage.sh --version 0.1.0 --skip-build --fetch-appimagetool
(cd dist && sha256sum -c krait-0.1.0-linux-x86_64.tar.gz.sha256)
(cd dist && sha256sum -c Krait-0.1.0-x86_64.AppImage.sha256)
```

Install or uninstall from the tarball (uninstall preserves saves, achievements, and profiles):

```bash
tar -xzf dist/krait-0.1.0-linux-x86_64.tar.gz
./krait-0.1.0-linux-x86_64/install.sh --prefix "$HOME/.local"
./krait-0.1.0-linux-x86_64/install.sh --prefix "$HOME/.local" --uninstall
```

Pushing a `v*` tag triggers `.github/workflows/release.yml`, which builds and publishes `Krait-<ver>-x86_64.AppImage`, `krait-<ver>-linux-x86_64.tar.gz`, SHA-256 checksums, and auto-generated release notes (via `scripts/generate_release_notes.sh` and `.github/release.yml`).

> Release archives and AppImages are built on Ubuntu 24.04 (`glibc >= 2.39`, FFmpeg 6). On other FFmpeg SONAMEs, build from source or pass `--no-media-codec`.

## Documentation & License

- [docs/README.md](./docs/README.md) · [CONTRIBUTING.md](./CONTRIBUTING.md) · [SECURITY.md](./SECURITY.md) · [CODE_OF_CONDUCT.md](./CODE_OF_CONDUCT.md) · [AGENTS.md](./AGENTS.md) · [THIRD-PARTY.md](./THIRD-PARTY.md)
- Licensed under **[GPL-3.0-only](./LICENSE)**. No code is copied from GPL-2.0-only `shadPS4` or closed-source `XWine1`.
