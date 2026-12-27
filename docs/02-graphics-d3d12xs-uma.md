# 02 — Graphics Subsystem (`d3d12_xs`), UMA Memory Manager & Texture Tiling (`xg_xs`)

> **Back to:** [Design Index](./README.md) | [Master Plan](../PLAN.md)
> **Modules:** `dlls/d3d12_xs/`, `dlls/xg_xs/`
> **Target Phase:** Phase 3 (with Direct SPIR-V shader injection hook added in Phase 6)

---

## 1. Graphics & UMA Data Path

```mermaid
flowchart TD
    Game["Game Engine (D3D12.X / XG_XS Calls)"]
    D3D12XS["d3d12_xs.dll (Pure COM Proxy Layer)"]
    XGXS["xg_xs.dll (Mesa addrlib GFX10.3)"]
    UMA["UMA Memory Manager (backed by UmaRegionRegistry)"]

    Game --> D3D12XS
    Game --> XGXS

    D3D12XS -->|"CreatePlacedResourceX(GPU VA)"| UMA
    D3D12XS -->|"DXIL / Translated PSOs"| VKD3D["vkd3d-proton-xs (D3D12 to Vulkan 1.3)"]
    D3D12XS -->|"PresentX / FrameEvents"| Swap["Managed DXGI / Vulkan Swapchain"]

    UMA -->|"Tier 1: APU / ReBAR"| Fast["VK_EXT_external_memory_host / Coherent Pool"]
    UMA -->|"Tier 2: Non-ReBAR dGPU"| Fallback["Shadow VkBuffer + mprotect/SIGSEGV or UFFD_WP"]

    XGXS -->|"Small (<256 KiB)"| CpuDetile["CPU LUT Detile (ox ^ oy)"]
    XGXS -->|"Large / Streamed"| GpuDetile["Async Vulkan Compute Detile"]

    Fast --> Vulkan["Vulkan 1.3 Driver (RADV / NVIDIA / ANV / lavapipe)"]
    Fallback --> Vulkan
    VKD3D --> Vulkan
    Swap --> Vulkan
    GpuDetile --> Vulkan
```

---

## 2. Pure COM Proxy Architecture (`d3d12_xs.dll`)

Rather than patching vtable entries inside upstream `vkd3d-proton` (which is fragile across releases and complicates debugging), `d3d12_xs.dll` implements **pure COM wrapper classes** that aggregate/wrap real `vkd3d-proton` objects:

| Proxy Class | Wraps | Xbox-Specific Responsibilities |
| :--- | :--- | :--- |
| `D3D12DeviceXProxy` | `ID3D12Device*` (`vkd3d-proton`) | `CreatePlacedResourceX`, `D3D12ConfigureVirtualMemoryX`, Series X\|S caps, `QueryInterface` GUID routing |
| `D3D12CommandQueueXProxy` | `ID3D12CommandQueue` | `PresentX`, `RegisterFrameEventsX`, `WaitFrameEventX`, `ExecuteCommandLists` UMA flush barrier |
| `D3D12GraphicsCommandListXProxy` | `ID3D12GraphicsCommandList*` | `WriteBufferImmediate`, inline root/resource bindings, `KickOff`, `InsertWaitUntilIdle`, `FlushCpuCache`, `Suspend`/`Resume` |
| `D3D12ResourceXProxy` | `ID3D12Resource*` | Stores guest UMA VA, `XG` swizzle metadata, aliasing range reference, shadow-buffer link |
| `D3D12FenceXProxy` | `ID3D12Fence1` | Triggers GPU→CPU readback sync notifications upon fence signal completion |

**`QueryInterface` discipline:** Unknown `IID_ID3D12*X` GUIDs are logged with their exact GUID string via `KRAIT_LOG=d3d12xs=warn` and return `E_NOINTERFACE` cleanly rather than crashing or returning an unaligned interface pointer.

### 2.1 `D3D12XboxCreateDevice`
1. Selects target physical device (default primary Vulkan 1.3 discrete/APU GPU, overridable via `KRAIT_GPU_INDEX=<N>`).
2. Creates underlying `vkd3d-proton` `ID3D12Device` requesting **`D3D_FEATURE_LEVEL_12_2`** (gracefully downgrading capabilities when running on `lavapipe` in CI).
3. Advertises Series X\|S D3D12 Ultimate capabilities matched to actual Vulkan driver features:
   - Resource Binding Tier 3 + **SM 6.6 dynamic resources** (`VK_EXT_descriptor_buffer` / descriptor indexing).
   - **Mesh Shaders** (`VK_EXT_mesh_shader`), **VRS Tier 2** (`VK_KHR_fragment_shading_rate`), **Sampler Feedback**, and **DXR 1.1** (`VK_KHR_ray_tracing_pipeline` / `VK_KHR_ray_query`).
4. Queries host GPU capabilities to pick **Tier 1 (Zero-Copy Fast Path)** vs **Tier 2 (Shadow Dirty-Page Fallback)** in the UMA Memory Manager.

---

## 3. `CreatePlacedResourceX` & UMA Memory Manager

On Xbox Series X\|S, CPU and GPU share a single physical GDDR6 pool. Console titles routinely:
- Allocate raw virtual memory via `XMemVirtualAlloc` (flags `MEM_GRAPHICS`, `PAGE_GPU_COHERENT`, etc.).
- Pass the raw **`D3D12_GPU_VIRTUAL_ADDRESS`** directly into `CreatePlacedResourceX` **without** creating an `ID3D12Heap`.
- Create **multiple aliased resources** overlapping the exact same virtual address range.
- Write vertices, constants, or texture data from the CPU straight into that address and expect the GPU to observe it immediately.

### 3.1 UMA Page Coherency State Machine

```mermaid
stateDiagram-v2
    [*] --> CoherentHostMapped: "Tier 1 APU / ReBAR (Zero-Copy)"
    [*] --> Clean: "Tier 2 Non-ReBAR Shadow Buffer"

    CoherentHostMapped --> CoherentHostMapped: "CPU & GPU share physical mapping"

    Clean --> CpuDirty: "CPU write fault (mprotect SIGSEGV or UFFD_WP)"
    Clean --> GpuDirty: "GPU command writes resource"
    CpuDirty --> Clean: "ExecuteCommandLists / FlushCpuCache upload"
    GpuDirty --> Clean: "Fence signaled / readback copy to host VA"
    CpuDirty --> CpuDirty: "Additional CPU writes batched"
    GpuDirty --> CpuDirty: "Wait idle then CPU write"
```

### 3.2 Tier 1 — Fast Path (AMD APUs & ReBAR-Enabled GPUs)
Used when **either**:
- Unified APU memory (`DEVICE_LOCAL | HOST_VISIBLE | HOST_COHERENT` covers required budget, e.g., Steam Deck, Ryzen AI), **or**
- Discrete GPU with **Resizable BAR** + **`VK_EXT_external_memory_host`** (`VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT`).

Implementation:
- Backing memory is imported/mapped 1:1 with the `XMemVirtualAlloc` address range (aligned to `minImportedHostPointerAlignment`, typically 4 KiB).
- Stable `VkDeviceAddress` (`VK_KHR_buffer_device_address`) allows aliased buffers to reuse the exact same underlying `VkBuffer` + byte offset.
- Zero staging copies are required for buffers; only lightweight Vulkan memory barriers are emitted at command-list boundaries for non-coherent pools.

### 3.3 Tier 2 — Fallback Path (Non-ReBAR Discrete GPUs)
When the full `MEM_GRAPHICS` working set cannot be exposed directly in `HOST_VISIBLE | DEVICE_LOCAL` VRAM:
- Each registered `UmaRegion` gets a **shadow `VkBuffer`** in device-local VRAM paired with a **per-page dirty bitmap** (4 KiB or 64 KiB granularity).
- **Default Tracker (`mprotect` + Chained `SIGSEGV`):**
  1. Write-protect clean pages with `mprotect(PROT_READ)`.
  2. Install a chained `SIGSEGV` signal handler cooperating cleanly with Wine `ntdll`'s VEH/SEH dispatch.
  3. On fault inside a registered `UmaRegion`: set the page bit in `dirty_bitmap`, unprotect the page (or coalesced cluster) to `PROT_READ | PROT_WRITE`, and resume.
  4. Require **zero elevated privileges** and survive arbitrary syscalls safely when combined with our I/O hooks.
- **Optional Fast Tracker (`UFFD_USER_MODE_ONLY`):**

> [!WARNING]
> **Critical Linux Kernel Caveat (`vm.unprivileged_userfaultfd = 0`):**
> On Ubuntu and most modern Linux distributions, unprivileged `userfaultfd()` requires **`UFFD_USER_MODE_ONLY`** (Linux 5.11+) paired with `UFFDIO_REGISTER_MODE_WP` / `UFFDIO_WRITEPROTECT`.
> **Trap:** If a **kernel-mode write** (e.g., `read()`, `io_uring`, or Wine `ReadFile`) touches a page write-protected under `UFFD_USER_MODE_ONLY`, the kernel **does NOT emit a UFFD notification** — it immediately delivers **`SIGBUS`** to the process.
> **Required Safeguard:** Enable `KRAIT_UMA_TRACKER=uffd` only when all file/I/O paths (`dstorage_xs`, hooked `NtReadFile`) call `UmaRegionRegistry::MarkCpuRangeWritableBeforeKernelIo(va, size)` **before** issuing the kernel write.

- **Synchronization Boundaries (Both Trackers):**
  - **Upload (CPU → GPU):** On `ExecuteCommandLists`, `FlushCpuCache`, or `KickOff`, coalesce contiguous dirty pages into intervals and submit batched staging-buffer `vkCmdCopyBuffer` commands prior to game draw/dispatch commands; re-protect pages only after copy capture.
  - **Readback (GPU → CPU):** Track resources bound as UAV / `COPY_DEST` / render target with CPU-read hints; copy back into host VA on `ID3D12Fence` completion or `InsertWaitUntilIdle`.

---

## 4. `PresentX` Presentation Pipeline

Console titles do not create a Win32 `HWND` or `IDXGISwapChain`; they submit backbuffers directly to the display compositor using `PresentX`.

- **Hidden Managed Window:** `d3d12_xs.dll` creates (or binds to the launcher-provided) borderless Win32 window backed by Wine Wayland/X11 + `vkd3d-proton` DXGI/Vulkan swapchain.
- **API Mapping:**
  - `PresentX(UINT planeCount, const D3D12XBOX_PRESENT_PLANE_PARAMETERS* planes, ...)`: blits/presents the game's primary color plane (and optional overlay plane composited via lightweight shader pass) to the swapchain.
  - `RegisterFrameEventsX` / `WaitFrameEventX`: implements frame-origin, VSync, and presentation-complete timing using high-resolution host monotonic timers + Vulkan `VK_KHR_present_wait` (when available).
- **Display Features:**
  - **VRR / Tear Control:** Maps swap interval `0` → `IMMEDIATE`/`MAILBOX`, interval `1` → `FIFO`/`FIFO_RELAXED`.
  - **HDR10:** Propagates PQ / ST.2084 / BT.2020 mastering metadata via `VK_EXT_hdr_metadata` (Gamescope & HDR Wayland compositors).
  - **Latency:** Integrates seamlessly with Gamescope frame pacing and `MangoHud`.

---

## 5. Console Command List Extensions (`ID3D12GraphicsCommandListX`)

Key methods translated in `D3D12GraphicsCommandListXProxy`:
- **`WriteBufferImmediate`:** Emits `vkCmdFillBuffer` / small inline update (or `VK_EXT_buffer_device_address` GPU write via tiny helper compute/copy) preserving pipeline-stage ordering.
- **Inline Root / Descriptor Bindings:** Shadow-tracks root constants and CBV/SRV/UAV addresses so HLSL / Direct SPIR-V shaders can inspect exact root-signature ABI state.
- **`KickOff` / `InsertWaitUntilIdle`:** Flush pending command list segments and insert conservative full-pipeline barriers while maintaining correctness during early bring-up; tighten barrier scope in Phase 6 using resource-usage profiling.
- **`FlushCpuCache`:** Triggers immediate UMA dirty-range upload batching in Tier 2 fallback mode.
- **`Suspend` / `Resume`:** Safe no-op logging stubs (GameOS Quick Resume is out of scope on desktop Linux).

---

## 6. `xg_xs.dll` over Mesa `amd/addrlib` (MIT)

Console textures reside in GPU-tiled **GFX10.3 (RDNA2)** layouts that cannot be sampled linearly on desktop GPUs without swizzle translation.

- **Vendored Library:** Pin MIT-licensed **Mesa `src/amd/addrlib`** (specifically GFX10/GFX10.3 swizzle pattern tables matching Series X **Anaconda** and Series S **Lockhart** RB+ configurations).
- **Swizzle Mode Mapping (`XG_SWIZZLE_MODE` → `AddrSwizzleMode`):**
  - `SW_LINEAR` (pass-through)
  - `SW_4KB_S`, `SW_4KB_S_X`
  - `SW_64KB_S`, `SW_64KB_D`, `SW_64KB_R_X`, `SW_64KB_S_X`, `SW_64KB_D_X` (and `_T` / pipe-XOR variants)
- **Layout Computation APIs:** `XGCreateTextureComputer`, `XGSuggestSwizzleMode`, and mip/slice pitch/alignment queries computed directly via `AddrLib::ComputeSurfaceInfo` using the GF(2) XOR coordinate equations (`ox[x] ^ oy[y]`).
- **Linear ↔ Tiled Conversion Policy:**
  - **Small textures (< 256 KiB):** CPU conversion using precomputed `addrlib` lookup tables.
  - **Large / streamed textures (≥ 256 KiB & BC1–BC7 mip chains):** Async **Vulkan 1.3 compute shader** performing parallel detiling directly on the GPU (shared with `dstorage_xs` BCPack output).
- **Console Metadata Surfaces (DCC / HTILE / CMASK):** Xbox hardware compression metadata blocks are **not** portable across GPU vendors. For CPU-uploaded textures with DCC/CMASK hints, allocate standard Vulkan images (`OPTIMAL` tiling) and let the host GPU driver manage its own lossless compression transparently.
