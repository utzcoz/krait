# 01 — Launcher, Wine / Proton Runtime & Native PE32+ Testbed

> **Back to:** [Design Index](./README.md)
> **Modules:** `launcher/`, `tools/krait-inspect/`, `crates/krait-pe-loader/`, `runtime/gst_codec/`, `xodus-patches/` (**GPL-3.0-only**), `crates/krait-*`, `dlls/pe_shims/`

---

## 1. End-to-End Launch Flow

```mermaid
sequenceDiagram
    participant User as "User / Steam / Heroic / Lutris"
    participant Run as "krait-run (Rust CLI)"
    participant FS as "OverlayFS / RAM Overlay"
    participant Wine as "Wine / Proton (or krait-host)"
    participant Shims as "131 PE32+ Shims & Native Modules"
    participant Cloud as "krait-cloud (Saves & Achievements)"
    participant Game as "Game Executable (x86-64 PE)"

    User->>Run: "krait-run /path/to/game [--runtime=proton --cloud-sync]"
    Run->>Run: "Parse MicrosoftGame.config (case-insensitive XML)"
    Run->>FS: "Mount CoW overlay (or Xodus RAM overlay for encrypted MSIXVC)"
    Run->>Run: "Recursively scan nested bundled DLLs; stage PE32+ shims"
    Run->>Run: "Inject libgstkraitavdec.so (GST_PLUGIN_PATH_1_0) & redirect MP4 handlers"
    Run->>Cloud: "Pre-launch save pull & achievement sync (if enabled)"
    Run->>Wine: "Spawn process with WINEDLLOVERRIDES & KRAIT_* env"
    Wine->>Shims: "Load xgameruntime, kernelx, d3d12_xs, PlayFab, XSAPI, etc."
    Wine->>Game: "Transfer control to native x86-64 EntryPoint"
    Game->>Shims: "XMem / XTaskQueue / XUser / XGameSave / Xbl* / DirectML"
    Shims-->>Cloud: "Append events.spool entries consumed by SessionMonitor"
    Run->>Cloud: "Post-exit save push & achievement sync; cleanup RAM overlay"
```

---

## 2. `MicrosoftGame.config` Parser (`tools/krait-inspect/src/manifest.rs`)

Xbox Series X|S (GameCore) and Xbox PC (GDK) titles ship a `MicrosoftGame.config` XML manifest (matched case-insensitively on Linux, including `MicrosoftGame.Config`). `krait-inspect` parses it with a pure-Rust, zero-dependency XML scanner without executing any code.

### 2.1 Extracted Elements

| XML Element / Attribute | Purpose in `krait-run` & `krait-inspect` |
| :--- | :--- |
| `<Identity Name Publisher Version />` | Package identifier & version metadata |
| `<TitleId>` (8 hex chars) | Primary key for prefix, overlay, saves, achievements, checkpoints, shader cache, and logs |
| `<ExtendedAttribute Name="Scid" Value="..." />` | Xbox Live Service Configuration ID extraction (with deterministic TitleId fallback via `krait_cloud::derive_scid`) |
| `<ExecutableList>` → `<Executable Name TargetDeviceFamily Id />` | Candidate entry-point binaries (`Scarlett`, `XboxOne`, or `PC`) |
| `<ShellVisuals DefaultDisplayName Square150x150Logo SplashScreenImage />` | Display name, icon metadata, and launcher integration |
| `<StoreId>` / `<MSAAppId>` *(optional)* | Forwarded to runtime env (`KRAIT_STORE_ID`, `KRAIT_MSA_APP_ID`) |

### 2.2 Smart Delivery Target Selection Precedence

When a package lists multiple `<Executable>` entries:
1. Explicit CLI flag (`--target=scarlett`, `--target=pc`, or `--target=xboxone`).
2. Default precedence: **`Scarlett` → `PC` → `XboxOne`**.
3. Within the selected family, prefer `Id="Game"`, otherwise the first declared entry.

---

## 3. Copy-on-Write Isolation, RAM Overlays & Prefix Layout

Source game directories are **never mutated**. Persistent state lives under `$XDG_DATA_HOME/krait` (default `~/.local/share/krait/`):

```text
~/.local/share/krait/
├── prefixes/<TitleId>/             # Wine / Proton prefix (WINEPREFIX / STEAM_COMPAT_DATA_PATH)
│   └── dosdevices/
│       ├── g: -> ../../overlays/<TitleId>/merged   # Game root (G:\)
│       ├── t: -> ../../temp/<TitleId>              # Scratch/temp (T:\)
│       └── d: -> ../../saves/<TitleId>             # Persistent data/saves (D:\)
├── overlays/<TitleId>/             # upper/, work/, merged/ (fuse-overlayfs, kernel, or symlink)
├── temp/<TitleId>/                 # Cleared optionally on clean exit (--clean-temp)
├── saves/<TitleId>/                # XGameSave blobs + D:\ persistent storage
├── achievements/<TitleId>/         # AchievementStore JSON + incremental events.spool
├── checkpoints/<TitleId>/<label>/  # krait-run checkpoint snapshots (saves, achievements, profile)
├── shaders/<TitleId>/              # Persistent shader caches (cache_v1.bin, dxvk/, vkd3d/, mesa/)
├── profiles/default/               # Offline virtual gamertag & profile JSON
└── logs/<TitleId>/                 # Session logs & unimplemented_imports.json
```

### Overlay & Bundled-DLL Preservation
- **Filesystem Overlays (`--overlay=auto|fuse|kernel|symlink|none`):** Prefers unprivileged `fuse-overlayfs`, with optional kernel userns `overlayfs`, symlink tree fallback, or explicit `--unsafe-rw-game-dir`.
- **Ephemeral RAM Overlays:** Xodus-encrypted `MSIXVC` executables are bridged transparently through `$XDG_RUNTIME_DIR/krait-mem-*` (or `/dev/shm/krait-mem-*`) and cleaned up on normal exit.
- **Recursive Bundled-DLL Preservation (`launcher/src/proton.rs`):** Before staging PE32+ shims, `collect_bundled_dll_names_recursive` scans the entire game directory tree (including nested engine folders such as `*_Data/Plugins/x86_64/`). By default, matching shims are skipped in both the game root and Wine/Proton `system32`, stale prefix copies are removed via `remove_skipped_shims`, and skipped DLLs are omitted from `WINEDLLOVERRIDES`. `xgameruntime.dll` is always updated (and `libHttpClient.GDK.dll`/`libHttpClient.dll` are also staged in offline mode so bundled Xbox Live thunks return HTTP `200 {}` immediately rather than stalling on unreachable endpoints); pass `--override-bundled` (or `KRAIT_OVERRIDE_BUNDLED=1`) to force replacement of bundled DLLs.
- **Proton Video Codec Injection (`runtime/gst_codec/`, `launcher/src/proton.rs`):** Stock Proton builds can ship stripped `libavcodec` builds that substitute `blank.mkv` placeholder video for H.264 streams. When `build/gst_plugins/libgstkraitavdec.so` is present (override with `--gst-plugins-dir` / `KRAIT_GST_PLUGINS_DIR`, disable with `--no-media-codec` / `KRAIT_NO_MEDIA_CODEC=1`), `krait-run` prepends it to `GST_PLUGIN_PATH_1_0`, invalidates stale prefix GStreamer registries (while preserving up-to-date caches across repeat runs), waits for bootstrap `wineserver` flushes via `wait_proton_wineserver` (`wineserver -w`), and updates MP4-family Media Foundation `ByteStreamHandlers` in `pfx/system.reg` to use Wine's `Generic Decodebin Byte Stream Handler` (`{317df618-5e5a-468a-9f15-d827a9a08162}`); `.asf`/`.wma`/`.wmv` handlers are rewritten the same way only when the Proton build bundles `libgstasf.so` (opt out with `KRAIT_NO_ASF_DECODEBIN=1`). The plugin registers up to 20 decoders — 10 video (`H.264`, `HEVC`, `MPEG-4`, `MPEG-1/2`, `WMV/VC-1`, `VP8`, `VP9`, `Theora`, `AV1` when present, and `MJPEG`, emitting `NV12`) and 10 audio (`AAC`/`AAC-LATM`, `MP1/MP2/MP3`, `WMAv1/v2/Pro/Lossless`, `AC-3`, `E-AC-3`, `Opus`, `Vorbis`, `FLAC`, `ALAC`, and `MS`/`IMA WAV ADPCM`, emitting interleaved `F32LE` with channel masks) — packs Theora/Vorbis `streamheader` arrays into FFmpeg Xiph extradata format (and Opus `OpusHead` / FLAC `STREAMINFO` extradata), resolves GStreamer/GObject symbols via `RTLD_NOLOAD`, and dynamically loads host `libavutil`/`libavcodec` by absolute library directory so Steam's `LD_LIBRARY_PATH` entries cannot shadow host codecs.

---

## 4. Wine / Proton Runtime & Native PE32+ Testbed

Real Xbox PC (GDK / MSIXVC) titles execute through Valve Proton (`--runtime=proton`) with freestanding PE32+ overrides (`dlls/pe_shims/`) and DXVK/`vkd3d-proton`. The Rust compatibility crates under `crates/` and the native `krait-host` loader execute separately under `--runtime=native` against synthetic `IMAGE_SUBSYSTEM_XBOX` (`14` / `0x0E`) PE32+ test binaries under `tests/`. There is currently no `__wine_unix_call` bridge connecting Proton PE32+ shims to the Rust compatibility crates.

- **`crates/krait-pe-loader/` (`krait-host`):** Native Rust PE32+ loader linking all 21 compatibility crates directly, with GameCore API-set redirection, ordinal resolution (`#42`), structured `unimplemented_imports.json` reporting, and an async-signal-safe chained `SIGSEGV`/`SIGBUS` crash handler emitting faulting RIP/VA, `UmaRegionRegistry` lookups, and active PIX event breadcrumbs. Because `krait-host` registers only Krait/console symbols (212 exports, aliasing `kernel32.dll`/`kernelbase.dll` to `kernelx.dll` without standard Win32 APIs), it executes only synthetic clean-room test harnesses rather than retail console or Windows games.

---

## 5. Compatibility Crates (`crates/`) & PE32+ Shims (`dlls/pe_shims/`)

### 5.1 Rust Workspace Crates (21 Compatibility Crates)

| Crate | Coverage Summary |
| :--- | :--- |
| `krait-abi` | Shared ABI constants, status codes, flags, and struct layouts |
| `krait-kernelx` | Zen 2 7C/14T topology mapping, QPC timers, events, fibers, TLS, `WaitOnAddress`, affinity |
| `krait-xmem` | `XMemVirtualAlloc`/`Free`/`Protect`/`Query`, allocation hooks, page-level dirty-range registry |
| `krait-telemetry` | `etwplus` (14 ETW exports) and `pixevt` / `WinPixEventRuntime` (20 PIX exports) |
| `krait-xgameruntime` | 379 crate exports (377 in `xgameruntime.dll`): `XTaskQueue`, `XAsync`, `XUser` (incl. 16 KiB async per-URL auth broker client, `XUserFindUserByDevice`, `XUserGetMsaTokenSilently*`), `XGameSave` (atomic staged updates via temp-file replace, chunked 16 MiB I/O, recursive quota accounting, and safe slash-delimited nested containers), `XStore` (incl. `XStoreShowGiftingUI*` and real DLC add-on licenses), `XPackage` (real `KRAIT_DLC_DIR`/`DLC/` discovery, enumeration, and mount resolution), `XNetworking`, `XGameUi`, `XGameInvite`/`XGameProtocol` URI callbacks, capture/streaming, speech, `XGameRuntimeInitializeWithOptions`, `XSystemAllowFullDownloadBandwidth`, `XGameGetClientId`, `XDisplayGetHdrMode`, plus **PLM state machine** (`Running`/`Constrained`/`Suspending`/`Suspended`/`Resuming`) with callback and deferral tracking |
| `krait-gameinput` | GameInput v0–v4 COM ABI (`IGameInput`, `IGameInputDevice` incl. `GetPnpPath`, `IGameInputReading` incl. `GetSystemButtonState`, `IGameInputDispatcher`, `IGameInputMapper`, `DllGetClassObject`/`DllCanUnloadNow`) + 16 legacy C exports + Linux `evdev` polling (`GameInputPollEvdev` / `EvdevGamepadMapper`) |
| `krait-xcurl` | 83 `curl_*` crate exports with live `rustls` HTTPS (72 WinHTTP-backed/offline exports in `XCurl.dll`) |
| `krait-libhttpclient` | 112 exports: HTTP calls, mock engine, and RFC 6455 loopback WebSockets |
| `krait-xsapi` | 411 exports matching `Microsoft.Xbox.Services.GDK.C.Thunks.dll`; integrated with `krait-cloud` for achievements, Gamerscore profiles, event rules, `XblAchievementsManager*`, `XblNotification*`, and `XblRealTimeActivity` callbacks, event injection, and optional WebSocket upgrade (`KRAIT_XBL_RTA_URL`) |
| `krait-xal` | 42 XAL exports |
| `krait-playfab` | 428 exports across PlayFab Core, Services, GameSave, Multiplayer, Party, PartyXboxLive, and the full 72-export WinGDK GameChat2 C ABI plus 22 legacy aliases, with in-process loopback plus optional `KRAIT_PLAYFAB_ONLINE` WinHTTP REST and `KRAIT_PARTY_LAN_PORT` `KPF1` UDP framing in `playfab_pe.c` |
| `krait-gamingservices` | `GamingServicesProxy`, `GamingServices`, `GamingServicesNet`, `GamingTcuiHelpers`, `XStore`, `XGamePlatform`, `Windows.Gaming.XboxLive.Storage`, `XboxLiveInProc`, `EraAdapter`, and `Microsoft.Gaming.XboxGameBar` |
| `krait-directml` | DirectML `IDMLDevice`/`IDMLCommandRecorder` with Vulkan 1.3 SPIR-V compute backend (`ash`, 14 operator modes), CPU fallback (26 operators), and WinML runtime primitives |
| `krait-console-os` | `acp.dll`, `combase_x.dll`, `ws2_32_x.dll`, `toolhelpx.dll`, `dbghelpx.dll`, `dxcompiler_xs.dll`/`dxc_xs.dll`, and CPU/state-tracking `d3d11_x.dll` |
| `krait-cloud` | Three-way cloud save sync (Xbox Connected Storage, local dir, WebDAV), Policy v1 ECDSA P-256 request signing, `AchievementStore`, Xbox Achievements v2 client, Social/PeopleHub/Presence clients, NSAL endpoint resolution, `events.spool` reader, and desktop notifications |
| `krait-xg` | GFX10.3 texture layout (`KRAIT_XG_FMT_*` custom IDs), CPU LUT detiling, and Vulkan 1.3 compute detiler |
| `krait-d3d12` | Headless `ash` Vulkan 1.3 prototype with flat C exports (`D3D12X*`), UMA memory manager, and off-screen `VkImage` `PresentX` |
| `krait-xaudio2` | Float32 PCM mixer (`XAudio2`, `X3DAudio`, and 3D Spatial Audio, 37 `extern "win64"` exports) with `libopus`, minimal C11 FFmpeg `AV_CODEC_ID_XMA2` ABI bridge (`src/xma2_ffi.c`), and optional `dlopen` PulseAudio/ALSA sink (`output_sink.rs`) |
| `krait-dstorage` | Velocity I/O (24 `extern "win64"` exports): `io_uring` backend, `flate2` Zlib / 32-stream bit-interleaved GDeflate 1.0 CPU/GPU compute, and synthetic `"BCPK"` rANS Vulkan 1.3 compute |
| `krait-shader` | Container parser (`DXBC` strip + synthetic `KRSH`/`SODB`), partial raw RDNA2 / synthetic `GFX1` decoder, SSA IR, direct SPIR-V 1.6 emitter, HLSL lifter, SHA-256/CRC32 disk cache, and `krait-shader-bake` |
| `krait-pe-loader` | Native PE32+ host loader (`krait-host`) linking all 212 `extern "win64"` exports, ordinal `#42`, 14 DLL aliases, and chained `SIGSEGV`/`SIGBUS` crash handler |

### 5.2 Freestanding PE32+ Override DLLs (`dlls/pe_shims/`)

Cross-compiled with system LLVM (`clang`, `llvm-dlltool`, `lld-link`) into **131** `kernel32.dll`-only AMD64 PE32+ shims, verified by `verify_pe_shims.sh`:

- **Core & Console:** `xgameruntime`, `xruntime`, `xgameruntime.thunks`, `XGamingRuntimeThunks`, `kernelx` (41 exports incl. ordinal `#42` via `KraitOrdinal42`), `xmem`, `d3d12_xs`, `d3d12_x`, `d3d11_x`, `xg_xs`, `xg_x`, `xaudio2_x` (37 exports incl. Spatial Audio), `XAudio2_9Redist` (6 exports dynamically forwarding to `xaudio2_9.dll` with silent COM fallback), `dxcompiler_xs`, `dxc_xs`, `acp`, `combase_x`, `ws2_32_x`, `toolhelpx`, `dbghelpx`
- **Storage & Telemetry:** `dstorage`, `dstoragecore`, `dstorage_xs`, `dstorage_x`, `etwplus`, `pixevt`, `pix_x`, `WinPixEventRuntime`
- **Input, AppModel, Gaming API-Sets & WinRT Store/UI:** `GameInput`, `GameInputRedist`, `Microsoft.WindowsAppRuntime.Bootstrap`, `gamingtcui`, `api-ms-win-gaming-tcui-l1-1-{0..4}`, `api-ms-win-gaming-deviceinformation-l1-1-0`, `api-ms-win-gaming-expandedresources-l1-1-0`, `gamemode`, `GamingServicesProxy`, `GamingServices`, `GamingServicesNet`, `GamingTcuiHelpers`, `XStore`, `XGamePlatform`, `Windows.Services.Store`, `Windows.ApplicationModel.Store`, `Windows.Gaming.UI`, `Windows.Gaming.Preview.GamesEnumeration`, `Windows.Gaming.XboxLive.Storage` (WinRT `IGameSaveProvider`/`IGameSaveContainer` COM vtables), `XboxLiveInProc`, `EraAdapter`, `Microsoft.Gaming.XboxGameBar`
- **ML & Networking:** `DirectML`, `dml_xs`, `Windows.AI.MachineLearning`, `Microsoft.AI.MachineLearning`, `XCurl`, `libHttpClient.GDK`, `libHttpClient`, `libHttpClient.{141,142,143}.{GDK,Win32}.C`
- **Xbox Live, XAL & PlayFab:** `Microsoft.Xbox.Services`, `Microsoft.Xbox.Services.GDK.C.Thunks`, `Microsoft.Xbox.Services.{141,142,143}.GDK.C.Thunks`, `Microsoft.Xbox.Services.C.Thunks`, `Microsoft.Xbox.Services.API.C`, `xsapi`, `Xal`, `Xal.GDK`, `Xal.Win32`, `Xal.{141,142,143}.Win32`, `PlayFabCore`, `PlayFabCore.GDK`, `PlayFabCore.Win32`, `libPlayFabCore`, `PlayFabServices`, `PlayFabServices.GDK`, `PlayFabServices.Win32`, `PlayFabGameSave`, `PlayFabGameSaveGDK`, `PlayFabGameSaveWin`, `PlayFabMultiplayer`, `PlayFabMultiplayerWin`, `PlayFabMultiplayerGDK`, `PartyWin`, `Party`, `PartyGDK`, `PartyWin7`, `PartyXboxLive`, `PartyXboxLiveWin`, `PartyXboxLiveGDK`, `GameChat2`, `Microsoft.Xbox.GameChat`

> **Functional vs Stubbed Proton Shims:** Under `--runtime=proton`, `xgameruntime_pe.c` (`XGameSave`, `XUser` + auth broker IPC, `XTaskQueue`, `XAsync`), `xsapi_xal_pe.c` (`events.spool` and cached profile/achievement data), `xcurl_http_pe.c` (real `winhttp.dll` HTTP/HTTPS/WebSocket transport when `KRAIT_OFFLINE=0`; fast offline `200 {}` stubs when `KRAIT_OFFLINE=1`), `gameinput_pe.c` (GameInput v0–v4 incl. v3.1/v4 IIDs bridging `KPG1` virtual gamepads, physical XInput controllers, rumble, keyboard, mouse, and UI navigation), `dstorage_pe.c` (DirectStorage 1.2/1.3 with 32-stream GDeflate/Zlib + D3D12 upload-buffer copies + custom decompression queue), `appmodel_winrt_pe.c` (Win32 AppModel Package Identity API-sets `l1-1-{0,1,2}`, App SDK Bootstrap, TCUI, `XAudio2_9Redist` dynamic forwarding, and WinRT Store/UI/GamesEnumeration/ApplicationModel/Storage/UserProfile/WebAuth/ViewManagement/Connectivity COM activation), `Windows.Gaming.XboxLive.Storage.dll` (WinRT `IGameSaveProvider`/`IGameSaveContainer` COM vtables), and the opt-in playtest shims provide active runtime behavior. Proton/Wine launches also idempotently seed `GamingServices`/`AppModel`/WinRT `ActivatableClassId` registry keys and stage a host TLS CA bundle (`ca-bundle.crt`, `CURL_CA_BUNDLE`). The remaining PE shims (`d3d12_xs`/`d3d12_x`, `xg_xs`/`xg_x`, `xaudio2_x`, `DirectML`/`dml_xs`, and `console_os` DLLs) are silent or no-op stubs. Game-bundled DLLs are preserved by default unless `--override-bundled` is passed (except `xgameruntime.dll` and offline `libHttpClient*.dll`).

All `*Async` / `*Result` / `*ResultSize` / `*ResultCount` exports across `xsapi_xal_pe.c`, `playfab_pe.c`, and `xcurl_http_pe.c` match the exact Win64 parameter positions of the Rust crates, unify the `XAsyncBlock.internal` completion layout so `XAsyncGetStatus` observes `S_OK`, invoke `async->callback(async)`, and populate valid result handles or buffers (including refcounted offline `KraitHcCall` HTTP `200 {}` responses with write callbacks in `xcurl_http_pe.c` and 16-byte `isAllowed=1` privacy permission results). `xgameruntime_pe.c` mirrors safe slash-delimited nested `XGameSave` container paths with recursive directory creation, deletion, and enumeration.

For automated playtesting, separate opt-in PE32+ binaries build under `build/pe_play_dlls/` (`xinput1_4.dll`, `xinput1_3.dll`, `xinput9_1_0.dll`, `windows.gaming.input.dll`, and `krait-input-bridge.exe`). Normal launches keep Wine/Proton's physical-controller DLLs unless `--extra-pe-shims-dir` (or `KRAIT_EXTRA_PE_SHIMS_DIR`) is passed; `krait-run` also forwards `KRAIT_GAMEPAD_STATE_FILE` (read by virtual XInput, `Windows.Gaming.Input`, and `gameinput_pe.c` shims using the 64-byte `KPG1` format) and writes `KRAIT_LAUNCH_READY_FILE` after prefix setup completes. See [06-gameplay-automation.md](./06-gameplay-automation.md).

---

## 6. Cloud Save Sync, Achievements, Checkpoints & Xodus

- **Cloud Save Sync (`krait-run sync`, `--cloud-sync`):** Three-way synchronization with conflict backups (`.krait_conflicts/`) across Xbox Live Connected Storage (`titlestorage.xboxlive.com`), local directories (`file://`), and WebDAV (`http://`/`https://`/`dav://`/`davs://`). Supports `--conflict=newest|local|remote|both`.
- **Achievements (`krait-run achievements`):** Monotonic `AchievementStore`, event-driven unlock rules, Xbox Live Achievements v2 pagination/push sync, incremental `events.spool` tailing via `SessionMonitor`, and non-blocking desktop notifications (`notify-send` / `gdbus`, disable with `--no-notifications`).
- **State Checkpoints (`krait-run checkpoint`):** Snapshots, lists (`--json`), and restores `saves/<TitleId>`, `achievements/<TitleId>`, and `profile/` under `checkpoints/<TitleId>/<label>/` with path-safe label validation.
- **Xodus Integration (`xodus-patches/`, `GPL-3.0-only`):** Adds non-interactive `--all`/`--msixvc-only` download flags and the `xodus-cli xsts` subcommand (`krait-run xodus-token`). `krait-run` scrubs `XODUS_LOG` by default unless `KRAIT_ALLOW_XODUS_LOG=1` and refuses to extract packages inside the repository tree.

---

## 7. `krait-inspect` & Desktop Runner Integrations

- **`krait-inspect` (`tools/krait-inspect/`):** PE32/PE32+ analyzer, `MicrosoftGame.config` parser, XVD/XVC/MSIXVC/`MSIXVC2` header inspector (`--inspect-pkg [--json]`), recursive directory export auditor (`--audit [--json]`), matrix diffing (`--diff-matrix`), and C++20 tracing stub generation (`--emit-stubs`).
- **`krait-run` subcommands:** `audit`, `sync`, `achievements`, `social`, `checkpoint`, `wgs-import`, `wgs-export`, `bake`, `inspect-pkg`, `unpack-pkg`, `xodus-status`, `xodus-auth`, `xodus-token`, `xodus-logout`, `xodus-download`, `xodus-streaming`, `xodus-extract`, `install-steam-tool`, `install-heroic-tool`, and `install-lutris-runner` (supporting `--gamescope`, `--hdr`, and `--mangohud`).
