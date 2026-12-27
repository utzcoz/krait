# 01 — Launcher, Patched Wine Loader & Core Runtime

> **Back to:** [Design Index](./README.md) | [Master Plan](../PLAN.md)
> **Modules:** `launcher/`, `tools/krait-inspect/`, `wine-patches/` (**LGPL-2.1+**), `dlls/kernelx/`, `dlls/xmem/`, `dlls/etwplus/`, `dlls/pixevt/`, `dlls/xgameruntime/`
> **Target Phases:** Phases 0, 1, and 2

---

## 1. End-to-End Launch Flow

```mermaid
sequenceDiagram
    participant User as "User / Steam / Heroic"
    participant Run as "krait-run (Rust CLI)"
    participant FS as "CoW OverlayFS (fuse-overlayfs)"
    participant Wine as "Patched Wine ntdll (SUBSYSTEM_XBOX 14)"
    participant Kx as "kernelx.dll / xmem.dll"
    participant GDK as "xgameruntime.dll / XCurl.dll"
    participant Game as "Game Executable (x86-64 PE)"

    User->>Run: "krait-run /path/to/game [--target=... --profile=...]"
    Run->>Run: "Parse MicrosoftGame.config (TitleId, Identity, Executables)"
    Run->>FS: "Mount game dir read-only + upper/work CoW layer"
    Run->>Run: "Ensure prefix, virtual drives (G:, T:, D:), KRAIT_LOG env"
    Run->>Wine: "Spawn wineserver + wine G:\\MyGame.exe"
    Wine->>Wine: "Validate PE header (accept IMAGE_SUBSYSTEM_XBOX = 14)"
    Wine->>Wine: "Resolve GameCore API-sets & load builtin DLLs"
    Wine->>Kx: "DllMain + initialize UmaRegionRegistry & Zen 2 topology"
    Wine->>GDK: "DllMain + select offline console profile or Xodus SISU"
    Wine->>Game: "Transfer control to EntryPoint (native x86-64)"
    Game->>Kx: "XMemVirtualAlloc / threading / timers"
    Game->>GDK: "XGameRuntimeInitialize / XUserAddAsync / XGameSave"
```

---

## 2. `MicrosoftGame.config` Parser (`launcher/`)

Xbox Series X|S (GameCore) and Xbox PC (GDK) titles ship a `MicrosoftGame.config` XML manifest at the package root. `krait-run` parses `<Game configVersion="1">` strictly using a memory-safe Rust XML parser (`quick-xml`) without executing anything.

### 2.1 Extracted Elements

| XML Element / Attribute | Purpose in `krait-run` |
| :--- | :--- |
| `<Identity Name Publisher Version />` | Fallback package identifier & version check; logged in diagnostics |
| `<TitleId>` (8 hex chars, e.g., `12345678`) | Primary key for prefix, CoW overlay, save directory, shader cache, and logs |
| `<ExecutableList>` → `<Executable Name TargetDeviceFamily Id />` | Candidate entry-point binaries; `TargetDeviceFamily` identifies **`Scarlett`** (Series X\|S), **`XboxOne`** (Durango), or **`PC`** (Win32 GDK) |
| `<ShellVisuals DefaultDisplayName Square150x150Logo SplashScreenImage />` | Window title, Steam/Heroic shortcut metadata, and optional loading splash |
| `<StoreId>` / `<MSAAppId>` *(optional)* | Passed to `xodus` when running in Track B / online authentication mode |

### 2.2 Smart Delivery Target Selection Precedence

When a package lists multiple `<Executable>` entries:
1. Explicit CLI flag (`--target=scarlett`, `--target=pc`, or `--target=xboxone`).
2. Default precedence *(pending reviewer decision #1 in [README.md](./README.md))*: **`Scarlett` → `PC` → `XboxOne`**.
3. If multiple executables share the selected `TargetDeviceFamily`, select `Id="Game"`, otherwise the first declared entry and warn.

---

## 3. Copy-on-Write Isolation & Prefix Layout

Source game directories are **never mutated**. All writable state lives under `$XDG_DATA_HOME/krait` (default `~/.local/share/krait/`):

```text
~/.local/share/krait/
├── prefixes/<TitleId>/             # Wine prefix (WINEPREFIX)
│   └── dosdevices/
│       ├── g: -> ../../overlays/<TitleId>/merged   # Game root (G:\)
│       ├── t: -> ../../temp/<TitleId>              # Scratch/temp (T:\)
│       └── d: -> ../../saves/<TitleId>             # Persistent data/saves (D:\)
├── overlays/<TitleId>/
│   ├── upper/                      # Writable CoW delta over game dir
│   ├── work/                       # OverlayFS internal work dir
│   └── merged/                     # Unified view presented as G:\
├── temp/<TitleId>/                 # Cleared optionally on clean exit
├── saves/<TitleId>/                # XGameSave blobs + D:\ persistent storage
├── shaders/<TitleId>/              # SHA-256 disk shader/PSO cache
├── profiles/default/               # Offline virtual gamertag & config JSON
└── logs/<TitleId>/<timestamp>.log  # Structured diagnostics & import report
```

### Overlay Strategy
- **Default (unprivileged):** `fuse-overlayfs -o lowerdir=<game_ro>,upperdir=<upper>,workdir=<work> <merged>`. Works on any desktop Linux distro and Steam Deck without root privileges.
- **Fast path (optional):** Kernel `overlayfs` inside an unprivileged user/mount namespace when supported by kernel and distro policy (`--overlay=kernel`).
- **Fallback:** If neither FUSE nor userns overlay is available, refuse to run in writable mode unless user explicitly passes `--unsafe-rw-game-dir`.

---

## 4. Patched Wine / Proton Loader (`wine-patches/`, LGPL-2.1+)

GameCore executables are standard 64-bit x86-64 PE32+ images with two key differences from desktop Win32:
1. Optional header `Subsystem` is **`IMAGE_SUBSYSTEM_XBOX` (`14` / `0x0E`)** instead of `WINDOWS_GUI` (`2`) or `WINDOWS_CUI` (`3`).
2. Import tables reference GameCore system DLLs and API-sets instead of desktop-only DLLs.

### 4.1 Minimal Wine Patch Points
1. **`server/mapping.c` & `dlls/ntdll/unix/virtual.c`:** Recognize `IMAGE_SUBSYSTEM_XBOX` (`14`) during PE section mapping instead of rejecting with `STATUS_INVALID_IMAGE_FORMAT`. Record a process flag (`PROCESS_IS_XBOX_GAMECORE`) in the wineserver/ntdll image info struct.
2. **`dlls/ntdll/loader.c`:** Bypass desktop GUI/CUI subsystem restrictions for `IMAGE_SUBSYSTEM_XBOX`; preserve console stack/TLS/entry semantics and resolve side-by-side DLLs from `G:\` before builtin system paths where appropriate.
3. **`dlls/apisetschema/` / Wine loader redirects:** Extend API-set resolution so GameCore `api-ms-win-core-*` contracts resolve cleanly to Wine `kernelbase.dll` / `ntdll.dll`.
4. **PEB / TEB Initialization:** Populate expected fields (process parameters, image path `G:\...`, command line, current directory `G:\`) so CRT startup and `GetModuleFileNameW` behave identically to GameCore.

### 4.2 GameCore DLL Routing Table

| Imported DLL | Resolution | License |
| :--- | :--- | :--- |
| `kernelx.dll` | Builtin PE/Unix DLL (`dlls/kernelx/`) | GPL-3.0 |
| `xmem.dll` | Builtin PE/Unix DLL (`dlls/xmem/`) | GPL-3.0 |
| `d3d12_xs.dll` / `d3d12_x.dll` | Builtin PE/Unix COM proxy (`dlls/d3d12_xs/`) | GPL-3.0 |
| `xg_xs.dll` / `xg.dll` | Builtin PE/Unix tiling lib (`dlls/xg_xs/` + Mesa `addrlib`) | GPL-3.0 / MIT |
| `dstorage_xs.dll` | Builtin PE/Unix Velocity I/O (`dlls/dstorage_xs/`) | GPL-3.0 |
| `xgameruntime.dll` | `xodus-gaming/xgameruntime` + offline mode extension | LGPL-2.1 |
| `XCurl.dll` | OpenSSL-backed Wine builtin (from Xodus / GDK-Proton) | LGPL-2.1+ |
| `gameinput.dll` | Builtin `dlls/gameinput_x/` over Proton `GameInput` + SDL3 | GPL-3.0 / zlib |
| `xaudio2_9.dll` / `xaudio2_8.dll` | `dlls/xaudio2_x/` over `FAudio` + `FFmpeg` + `libopus` | GPL-3.0 / zlib / LGPL-2.1+ |
| `etwplus.dll` / `pixevt.dll` | Zero-overhead stubs (`pixevt` optional Vulkan debug labels) | GPL-3.0 |
| `ntdll.dll`, `kernelbase.dll`, `ucrtbase.dll`, `ws2_32.dll`, `bcrypt.dll` | Upstream Wine/Proton | LGPL-2.1+ |

### 4.3 `__wine_unix_call` ABI Contract

PE compatibility DLLs cannot directly link Linux shared libraries (`liburing.so`, `libdxcompiler.so`, `libavcodec.so`, `libopus.so`, `libvulkan.so`). Each PE DLL pairs with a native Unix `.so` library (e.g., `dstorage_xs.dll` ↔ `dstorage_xs.so`) using Wine's standard `__wine_unix_call` dispatcher:

```c
/* Shared ABI header: include/krait_unix_abi.h (versioned!) */
#define KRAIT_UNIX_ABI_VERSION 1

enum krait_kernelx_op {
    KRAIT_KX_INIT = 0,
    KRAIT_KX_UMA_REGISTER,
    KRAIT_KX_UMA_UNREGISTER,
    KRAIT_KX_UMA_PROTECT,
    KRAIT_KX_UMA_QUERY,
    KRAIT_KX_UMA_PRE_KERNEL_IO,   /* Mark range writable before read()/io_uring */
    KRAIT_KX_UFFD_ENABLE,         /* Optional UFFD_USER_MODE_ONLY tracker */
};

struct krait_uma_register_params {
    uint32_t abi_version;         /* Must equal KRAIT_UNIX_ABI_VERSION */
    uint32_t flags;               /* UmaRegionFlags bitmask */
    uint64_t base_va;             /* Page-aligned guest virtual address */
    uint64_t size;                /* Byte length (multiple of page_granularity) */
    uint32_t page_size_bytes;     /* 4096, 65536, or 2097152 */
    uint32_t win_protect;         /* Win32 PAGE_* protection flags */
    int32_t  out_status;          /* NTSTATUS / errno-mapped result */
    int32_t  reserved;
};
```

**Design rules:**
- Every struct is fixed-width, naturally aligned, and carries `abi_version` (fail fast on mismatch).
- Zero C++ types, STL containers, or pointers to PE heap objects cross the Unix boundary except explicitly pinned raw guest buffers.
- Long-running native operations (e.g., `io_uring` completions, DXC compilation) never hold global PE loader locks.

---

## 5. `kernelx.dll` & `xmem.dll` Design

### 5.1 Unified Memory Registry (`UmaRegionRegistry`)

Both `kernelx.dll`/`xmem.dll` and `d3d12_xs.dll` share a single authoritative registry of console-allocated memory ranges:

```cpp
enum class UmaRegionFlags : uint32_t {
    None            = 0,
    MemGraphics     = 1u << 0,  // Allocated for GPU resource placement
    PageGpuCoherent = 1u << 1,  // CPU writes visible to GPU without manual cache flush
    PageGpuReadOnly = 1u << 2,  // GPU read-only mapping hint
    PageGpuOptimal  = 1u << 3,  // Hint: fast VRAM/ReBAR pool preferred
    Page64K         = 1u << 4,  // 64 KiB logical page size
    Page2M          = 1u << 5,  // 2 MiB large page hint
    PageWriteComb   = 1u << 6,  // Write-combined CPU access pattern
};

struct UmaRegion {
    uint64_t base_va;           // Guest virtual address returned to title
    uint64_t size;              // Region size in bytes
    uint32_t page_size;         // 4 KiB, 64 KiB, or 2 MiB
    uint32_t win_protect;       // Current PAGE_* protection
    UmaRegionFlags flags;
    uint64_t vk_buffer;         // Opaque VkBuffer handle (0 if not yet bound)
    uint64_t vk_device_addr;    // VkDeviceAddress (Tier 1 fast path)
    int32_t  dmabuf_or_fd;      // Optional backing fd (-1 if anonymous host VA)
    std::vector<uint64_t> dirty_bitmap; // 1 bit per tracked page (Tier 2 fallback)
};

class UmaRegionRegistry {
public:
    bool Register(const UmaRegion& region);
    bool Unregister(uint64_t base_va);
    std::optional<UmaRegionSnapshot> Lookup(uint64_t va) const;
    void MarkCpuDirtyRange(uint64_t va, uint64_t size);
    void MarkCpuRangeWritableBeforeKernelIo(uint64_t va, uint64_t size);
    void DrainDirtyRanges(uint64_t base_va, std::vector<PageRange>& out);
private:
    // Lock-striped sorted interval table (read-heavy: shared_mutex per shard)
};
```

**Supported APIs:** `XMemVirtualAlloc`, `XMemVirtualFree`, `XMemVirtualProtect`, `XMemVirtualQuery`, `XMemAlloc`/`XMemFree` (layered over virtual allocator with attribute tags), and `VirtualAlloc`/`VirtualFree` forwarding with legacy `MEM_GRAPHICS` flag interception for Xbox One ERA compatibility.

### 5.2 Zen 2 CPU Topology Spoofing
- Series X\|S exposes **7 title cores / 14 hardware threads** (1 core reserved conceptually for GameOS).
- `GetLogicalProcessorInformationEx` and `GetSystemInfo` report a configurable topology matching **7C/14T** (or host thread count clamped cleanly when `KRAIT_TOPOLOGY=host`).
- **`SetThreadAffinityMask` / `SetThreadIdealProcessor` translation:** Rather than pinning multiple title threads onto invalid core indices or starving core 0 on smaller hosts (e.g., 4C/8T Steam Deck), build a deterministic modulo/round-robin mask map from console logical IDs `0..13` to actual host logical processors.

### 5.3 Hardware Profile (`XSystemGetDeviceType`)
Selectable via `--profile=series-x` or `--profile=series-s`:

| Profile | Total Memory | GPU-Optimal Pool | Standard Pool | Reported Device Type |
| :--- | :--- | :--- | :--- | :--- |
| **`series-x`** *(default)* | 16 GiB | 10 GiB | 6 GiB | Xbox Series X |
| **`series-s`** | 10 GiB | 8 GiB | 2 GiB | Xbox Series S |

### 5.4 Telemetry & Debug Marker Modules
- **`etwplus.dll`:** Zero-cost no-op stubs counting invocations for exit diagnostics.
- **`pixevt.dll`:** Zero-cost no-op by default; when `KRAIT_PIX_LABELS=1` (e.g., under RenderDoc or AMD RGP), forwards `PIXBeginEvent`/`PIXEndEvent`/`PIXSetMarker` to `vkCmdBeginDebugUtilsLabelEXT` / `vkCmdEndDebugUtilsLabelEXT` / `vkCmdInsertDebugUtilsLabelEXT`.

---

## 6. `xgameruntime.dll` & `XCurl.dll` Dual-Mode Design

Built directly on **`xodus-gaming/xgameruntime`** (LGPL-2.1) and **`xodus-gaming/xodus`** (GPL-3.0).

### 6.1 Offline-First Console Profile Mode *(Default for Track A)*
Prevents console titles from blocking or crashing when no Xbox Live session exists:
- **`XTaskQueue`:** Full async/manual/thread-pool dispatch queue implementation.
- **`XUser`:** `XUserAddAsync` immediately resolves with a synthetic local `XUserHandle` (configurable gamertag, XUID, and locale from `~/.local/share/krait/profiles/default/profile.json`).
- **`XGameSave`:** Versioned local blob store under `saves/<TitleId>/xgamesave/<container>/<blob>` supporting atomic writes, quota queries, and `XGameSaveSubmitUpdate`.
- **`XStore` / Licensing:** Returns owned license status for the base title (`XStoreQueryGameLicenseAsync`) and local DLC manifests placed in `G:\DLC\`.
- **`XNetworking`:** Reports connected local interface with configurable offline hint so titles skip mandatory online retries gracefully.

### 6.2 Online / Track B Mode *(Opt-In & `MSIXVC` Titles)*
- Uses `xodus` (**Rust, GPL-3.0**) for Microsoft/Xbox Live **SISU authentication (`xal-rs`)**, token refresh, license acquisition, and `MSIXVC`/`MSIXVC2` package decryption/mounting.
- Routes **`XCurl.dll`** HTTPS requests through Linux OpenSSL + Wine/system CA trust store.

---

## 7. `krait-inspect` CLI & Linux Launcher Integration

### 7.1 `tools/krait-inspect` (Rust CLI)
```text
krait-inspect <path-to-exe-or-game-dir>
    --json                     # Emit machine-readable report
    --emit-stubs <out-dir>     # Generate C++20 tracing stub DLLs for missing imports
    --diff-matrix <exports>    # Compare required imports vs implemented DLL export lists
```
Reports: PE machine type, subsystem (`14` = `IMAGE_SUBSYSTEM_XBOX`, `2` = `WINDOWS_GUI`), imported DLLs, named & ordinal imports, embedded `MicrosoftGame.config` summary, and counts of implemented vs stubbed vs missing symbols.

### 7.2 Steam `compatibilitytools.d` Packaging
Installing `Proton-Krait` into `~/.local/share/Steam/compatibilitytools.d/Proton-Krait/` provides a drop-in runner alongside Proton-GE:

```vdf
"compatibilitytools"
{
  "compat_tools"
  {
    "Proton-Krait"
    {
      "install_path" "."
      "display_name" "Proton-Krait (Scarlett / GDK)"
      "from_oslist"  "windows"
      "to_oslist"    "linux"
    }
  }
}
```
The same bundle directory exposes a `toolmanifest.vdf` and entrypoint wrapper invoking `krait-run --steam-compat`. Heroic and Lutris consume the identical Wine/Proton prefix + runner binary.
