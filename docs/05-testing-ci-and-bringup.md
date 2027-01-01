# 05 — Testing, Headless CI, Diagnostics & Title Bring-Up

> **Back to:** [Design Index](./README.md)
> **Modules:** `tests/`, `.github/workflows/ci.yml`, `.githooks/`, `scripts/`

---

## 1. Automated Test Suites

### 1.1 Rust Workspace (`402` Tests Across 25 Workspace Crates)
Executed on both host Vulkan and headless Mesa `lavapipe` (`VK_ICD_FILENAMES` + `VK_DRIVER_FILES`):
- Core ABI, memory, loader & topology: `krait-abi`, `krait-xmem`, `krait-kernelx`, `krait-telemetry`, `krait-pe-loader` (PE32+ loader, TLS callbacks, relocations, delay-load imports, W^X protections, symbol table, and chained `SIGSEGV`/`SIGBUS` crash handler)
- GDK, input, networking & live: `krait-xgameruntime` (incl. atomic `XGameSave`, recursive quota accounting, invite/protocol URI dispatch, nested slash-delimited containers, PLM state machine & deferrals, and offline connectivity hints), `krait-gameinput`, `krait-xcurl`, `krait-libhttpclient`, `krait-xsapi` (incl. online Social/Presence hydration, RealTimeActivity callbacks, event injection, and loopback WebSocket handshake), `krait-xal`
- PlayFab, platform & cloud: `krait-playfab` (incl. full 72-export GameChat2 C ABI, Party & loopback message/stream/frame delivery), `krait-gamingservices`, `krait-cloud` (Xbox Connected Storage, Policy v1 ECDSA P-256 request signing, Social/PeopleHub/Presence REST clients, local dir, WebDAV, Achievements v2, spool, notifications)
- Graphics, shader, storage, audio, ML & console OS: `krait-xg`, `krait-d3d12`, `krait-shader` (DXBC stripping, GFX10.3 microcode decoding, direct SPIR-V 1.6 / HLSL translation, `spirv-val`, SHA-256/CRC32 cache recovery, and `krait-shader-bake` CLI), `krait-dstorage` (`io_uring`, `flate2` `zlib`, 32-stream bit-interleaved GDeflate 1.0 CPU + Vulkan 1.3 compute, and BCPack Vulkan compute), `krait-xaudio2` (`XAudio2`, `XMA2`, `Opus`, `7.1.4` downmix, and 3D Spatial Audio binaural panning/ITD/EOS), `krait-directml` (26 ops + Vulkan 1.3 compute parity on host & `lavapipe`), `krait-console-os` (incl. expanded `d3d11_x`, `acp`, `combase_x`, `ws2_32_x`, `toolhelpx`, `dbghelpx`, `dxcompiler_xs`)
- **Tooling & launcher:**
  - `krait-inspect`: manifest `<ExtendedAttribute Name="Scid" ... />`, delay-load imports, forwarded exports, and 131-shim parity test (`pe_shims_def_files_match_audit_registry_and_classification`).
  - `krait-play`: `KPG1` virtual gamepad, Win32 bridge protocol, PNG/`P6` PPM capture/downscaling, playbooks, and auto-play policies.
  - `krait-run`: `social`, `checkpoint`, `wgs-import`/`wgs-export`, bundled-DLL preservation, offline `libHttpClient` staging, registry/CA seeding, and GStreamer handler patching.
  - `krait-gui`: XDG storage, `evdev`/`jsdev`/`KPG1` controller mapping, EN/`zh-CN`/`zh-TW` i18n, `TextInput`, icon/desktop installer, library merge/sorting, Xbox API parsing, `axel` progress, and checkpoint safety.

### 1.2 CMake / CTest Suite (`14` Tests)

Cross-compiled with system LLVM (`clang`, `llvm-dlltool`, `lld-link`) and executed on both host Vulkan and Mesa `lavapipe`:

| CTest Target | Coverage |
| :--- | :--- |
| `gst_codec_unit_test` | C11 test for `libgstkraitavdec.so`: FFmpeg loading, NV12 packing, audio decoders, `F32LE` output, FLAC round trip, Theora extradata, and H.264/VP8 keyframes |
| `dstorage_gdeflate_unit_test` | C11 test for `krait_gdeflate_pe.h` (32-stream GDeflate, Zlib, Adler-32) and `dstorage_pe.c` COM ABI |
| `appmodel_winrt_unit_test` | C11 test for `appmodel_winrt_pe.c`: 28 AppModel exports, Bootstrap, TCUI, GameMode, WinRT COM vtables, and `XAudio2_9Redist` |
| `xblstorage_winrt_unit_test` | C11 test verifying `Windows.Gaming.XboxLive.Storage.dll` WinRT `IGameSaveProviderStatics`/`IGameSaveProvider`/`IGameSaveContainer` COM vtables and zero-leak heap balance |
| `pe_shims_verify` | Verifies all **131** freestanding PE32+ AMD64 shims import only `kernel32.dll` and expose required exports & minimum counts |
| `pe_play_shims_verify` | Verifies the 4 opt-in playtest PE32+ DLLs (`xinput1_4.dll`, `xinput1_3.dll`, `xinput9_1_0.dll`, `windows.gaming.input.dll`) and `krait-input-bridge.exe` exports and minimal imports |
| `pe_subsystem_verify` | Validates synthetic `IMAGE_SUBSYSTEM_XBOX (14)` PE32+ header & metadata (`--runtime=native` testbed) |
| `pe_subsystem_execute` | Executes synthetic `SUBSYSTEM_XBOX` PE32+ binary via Rust `krait-host` (`--runtime=native` testbed) |
| `gdk_pe_execute` | Executes synthetic `xgameruntime` + `GameInput` PE32+ test via Rust `krait-host` |
| `d3d12x_pe_execute` | Executes synthetic `d3d12_xs` + `xg_xs` PE32+ test via Rust `krait-host` |
| `dstorage_pe_execute` | Executes synthetic `dstorage_xs` PE32+ test via Rust `krait-host` |
| `scarlett_e2e_verify` / `scarlett_e2e_series_x` / `scarlett_e2e_series_s` | Synthetic end-to-end `IMAGE_SUBSYSTEM_XBOX (14)` PE32+ suite executed via `krait-run --runtime=native` across `kernelx`, `WinPixEventRuntime`, `xg_x`, `d3d12_x`, `dstorage_x` 32-stream GDeflate, `xaudio2_x` + Spatial Audio, and `xgameruntime` on Series X and Series S profiles |

---

## 2. CI Parity & Git Hooks

`.github/workflows/ci.yml` and `.githooks/` (`git config core.hooksPath .githooks`) enforce the same gates on every commit and push, using the pinned toolchain in `rust-toolchain.toml`:

| Gate | Command / Check |
| :--- | :--- |
| **Clean-room, privacy & comment hygiene** | `bash scripts/check_hygiene.sh` (and `--commit-msg <file>` enforcing Conventional Commits and 110-char line max; `--staged` also blocks local playtest directories `.krait-play/`, `playtest/`, `playbooks/`, `captures/`, `screenshots/`, `recordings/` and media captures outside `assets/`) |
| **Formatting parity** | `bash scripts/check_format.sh` (`rustfmt` + `clang-format 18` compatible C formatting) |
| **Linting** | `cargo clippy --workspace --all-targets -- -D warnings` |
| **Rust workspace (`lavapipe`)** | `VK_ICD_FILENAMES="$LVP_ICD" VK_DRIVER_FILES="$LVP_ICD" cargo test --workspace` |
| **CMake + CTest (`lavapipe`)** | `cmake --build build` + `VK_ICD_FILENAMES="$LVP_ICD" VK_DRIVER_FILES="$LVP_ICD" ctest --test-dir build --output-on-failure` |

When local compiler or formatter versions differ from Ubuntu CI (`ubuntu-latest`), verify inside a clean `ubuntu:24.04` Docker container mirroring `.github/workflows/ci.yml` before pushing.

---

## 3. Diagnostics & Profiling Toolkit

- **Structured Logging (`KRAIT_LOG`):** Channels `loader`, `kernelx`, `uma`, `d3d12xs`, `xg`, `shader`, `dstorage`, `gdk`, `audio`, `input`. Set `KRAIT_LOG_FORMAT=json` or `KRAIT_LOG_FILE=/path/to/session.log`.
- **Missing-Import Report:** Emits `unimplemented_imports.json` on exit/crash with missing DLLs/exports/ordinals and stub call counts.
- **Crash Handler:** Chained `SIGSEGV`/`SIGBUS` handler reporting faulting RIP/VA, `UmaRegionRegistry` annotations, and active PIX event breadcrumbs.
- **Graphics Markers & Counters:** `KRAIT_PIX_LABELS=1` forwards `pixevt` markers to `VK_EXT_debug_utils`; `KRAIT_STATS=1` / `KRAIT_STATS_FILE=...` reports frame time, shader cache hit rate, UMA bandwidth, and storage throughput.

---

## 4. Title Bring-Up & Live Rendering Verification Runbook

1. **Recursive Audit**
   ```bash
   ./target/debug/krait-run audit /path/to/unpacked-title --market US
   ```
   Inspect `MicrosoftGame.config`, subsystem, imported DLLs, bundled plugin DLLs, and override readiness.

2. **Proton Launch with Logging & Cloud Sync**
   ```bash
   ./target/debug/krait-run /path/to/unpacked-title \
     --runtime=proton --proton-log --cloud-sync --cloud-remote /path/to/remote --offline
   ```
   Nested bundled plugin DLLs (e.g., `*_Data/Plugins/x86_64/*.dll`) are preserved automatically by default; pass `--override-bundled` only when testing explicit replacement. Use `krait-run checkpoint` to snapshot/restore saves, achievements, and profiles between runs.

3. **Live Visual Verification**
   - Terminate any previously running test game instances (and their Wine/Proton `wineserver` processes) before launching a new test instance, and terminate the test instance immediately after verification completes.
   - Confirm the process stays alive past graphics, swapchain, and audio init with zero unhandled exceptions or missing GDK/Win32 exports.
   - Capture the live game window to a temporary path outside the repository (e.g., `import -window <wid> /tmp/shot.png` on X11/XWayland, `spectacle` on Wayland, or `krait-play` — see [06-gameplay-automation.md](./06-gameplay-automation.md) for zero-permission scripted input and active-window capture) and visually inspect it to confirm real, non-blank, uncorrupted UI and frames.
   - Remove temporary screenshots, test data directories, and verify zero leftover `$XDG_RUNTIME_DIR/krait-mem-*` or `/dev/shm/krait-mem-*` RAM overlays after exit.

4. **Compatibility Rubric**

| Status | Definition |
| :--- | :--- |
| **`Nothing`** | Crashes or hangs before creating a graphics device or presenting a frame |
| **`Boots`** | Creates graphics device and presents frames (blank/corrupted allowed) |
| **`Intro`** | Renders publisher/engine logos or opening cutscene |
| **`Menu`** | Reaches interactive main menu with working input |
| **`In-Game`** | Loads playable level/world with significant graphical, audio, or stability issues |
| **`Playable`** | Stable gameplay with acceptable frame pacing and working saves/audio/input |
