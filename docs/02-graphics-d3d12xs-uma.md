# 02 — Graphics (`d3d12_xs`), UMA Manager, Texture Tiling (`xg_xs`), DirectML & D3D11.X

> **Back to:** [Design Index](./README.md)
> **Modules:** `crates/krait-d3d12/`, `crates/krait-xg/`, `crates/krait-directml/`, `crates/krait-console-os/`
> **Scope:** This document describes Krait's **experimental headless clean-room prototypes** executed under `--runtime=native` (`krait-host` / CTest). Real Xbox PC (GDK / MSIXVC) titles launched via `--runtime=proton` render through Valve Proton's DXVK / `vkd3d-proton` stack; Proton PE32+ graphics shims (`d3d12_xs.dll`, `xg_xs.dll`, `DirectML.dll`, `d3d11_x.dll`) are no-op stubs.

---

## 1. Graphics & UMA Data Path (`--runtime=native`)

```mermaid
flowchart TD
    Game["Synthetic PE32+ Test Harness (D3D12X / D3D11X / XG / DirectML)"]
    D3D12XS["krait-d3d12 (Flat C Exports, Headless ash Device)"]
    D3D11X["d3d11_x (CPU/State Tracking in krait-console-os)"]
    XGXS["krait-xg (GFX10.3 Tiling & Detiler)"]
    DML["krait-directml (14-Mode Vulkan 1.3 Compute + 26-Op CPU Fallback)"]
    UMA["Two-Tier UMA Memory Manager (UmaRegionRegistry)"]

    Game --> D3D12XS
    Game --> D3D11X
    Game --> XGXS
    Game --> DML

    D3D12XS -->|"CreatePlacedResourceX(GPU VA)"| UMA
    D3D12XS -->|"PresentX"| Offscreen["Off-Screen VkImage Target (No WSI Swapchain)"]

    UMA -->|"Tier 1: APU / ReBAR"| Fast["VK_EXT_external_memory_host / Coherent Pool"]
    UMA -->|"Tier 2: Non-ReBAR dGPU"| Fallback["Shadow VkBuffer + mprotect/SIGSEGV or UFFD_WP"]

    XGXS -->|"Small (<256 KiB)"| CpuDetile["CPU LUT Detile"]
    XGXS -->|"Large / Streamed"| GpuDetile["Vulkan 1.3 Compute Detiler"]

    Fast --> Vulkan["Headless Vulkan 1.3 Driver (RADV / NVIDIA / ANV / lavapipe)"]
    Fallback --> Vulkan
    D3D12XS --> Vulkan
    Offscreen --> Vulkan
    GpuDetile --> Vulkan
    DML --> Vulkan
```

---

## 2. Headless Vulkan 1.3 Prototype (`crates/krait-d3d12/`)

`krait-d3d12` creates its own independent headless `ash` Vulkan 1.3 device rather than wrapping `vkd3d-proton`. It exposes Krait-defined flat C exports (`D3D12XboxCreateDevice`, `D3D12XQueryInterface`, `D3D12XAddRef`, `D3D12XRelease`, `D3D12XCreatePlacedResource`, `D3D12XPresentX`, etc.) and Krait-defined GUIDs (`4B524101-...`) rather than retail `IUnknown` COM vtables:

| Handle / Object | Responsibilities in Testbed |
| :--- | :--- |
| `DeviceX` | `CreatePlacedResourceX`, `D3D12XConfigureVirtualMemory`, Series X\|S caps, Krait GUID query routing |
| `CommandQueueX` | `PresentX`, `RegisterFrameEventsX`, `WaitFrameEventX`, `ExecuteCommandLists` UMA flush barrier |
| `CommandListX` | `WriteBufferImmediate`, root constants/buffer views, `KickOff`, `InsertWaitUntilIdle`, `FlushCpuCache`, `Suspend`/`Resume` |
| `ResourceX` | Guest UMA VA, `XG` swizzle metadata, aliasing range tracking, shadow-buffer link |
| `FenceX` | GPU→CPU readback sync notifications on fence completion |

Unknown `QueryInterface` GUIDs are logged via `KRAIT_LOG=d3d12xs=warn` and return `E_NOINTERFACE` cleanly. `D3D12XGetRuntimeStats` exposes runtime counters (frame presents, UMA uploads, shader hits).

---

## 3. `CreatePlacedResourceX` & Two-Tier UMA Memory Manager

The native prototype tracks raw virtual memory allocated via `XMemVirtualAlloc` and passed into `CreatePlacedResourceX`, including aliased ranges:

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

- **Tier 1 (Zero-Copy Fast Path):** Used when unified APU memory or discrete ReBAR + `VK_EXT_external_memory_host` is available. Forced via `KRAIT_UMA_MODE=tier1`.
- **Tier 2 (Shadow Dirty-Page Fallback):** Pairs each `UmaRegion` with a device-local shadow `VkBuffer` and a page-granularity dirty bitmap.
  - **Default tracker (`KRAIT_UMA_TRACKER=mprotect`):** Write-protects clean pages with `mprotect(PROT_READ)` and chains a `SIGSEGV` handler.
  - **Optional tracker (`KRAIT_UMA_TRACKER=uffd`):** Uses `UFFD_USER_MODE_ONLY` (Linux 5.11+). Because kernel writes to write-protected pages under `UFFD_USER_MODE_ONLY` emit `SIGBUS` instead of a UFFD fault, every kernel I/O path (`krait-dstorage`) calls `MarkCpuRangeWritableBeforeKernelIo(va, size)` before issuing the read.

---

## 4. `PresentX` Off-Screen Presentation Target

`present_x()` composites onto an **off-screen `VkImage`** (`ensure_swapchain_target`); there is no Wayland/X11 `VkSwapchainKHR` WSI surface:
- Records present mode intent (`IMMEDIATE`/`MAILBOX` vs `FIFO`/`FIFO_RELAXED`) and HDR10 metadata fields inside Rust state without calling `vkSetHdrMetadataEXT`.
- Paces `D3D12XWaitFrameEvent` waits when `KRAIT_FRAME_PACING=1`.

---

## 5. GFX10.3 Texture Tiling (`crates/krait-xg/`)

Implements clean-room `LINEAR`, `4KB`/`64KB` `S`/`D`/`R`, and `_T`/`_X` pipe-XOR swizzle layout calculation for Series X and Series S across **18 custom format IDs (`KRAIT_XG_FMT_*`, `1..18`)** covering `R8`–`R32G32B32A32`, `D32`/`D24S8`, `R10G10B10A2`, `R11G11B10`, and `BC1`–`BC7`, exposed via flat C exports rather than `IXGTextureAddressComputer` COM / `DXGI_FORMAT`:
- 1D/2D/3D layout computers (`XGCreateTexture{1,2,3}DComputer`, `XGComputeTexture{1,2,3}DLayout`, `XGSuggestSwizzleMode`).
- Metadata sizing (`XGComputeCmaskSize`, `XGComputeHtileSize`, `XGComputeFmaskSize`).
- Linear ↔ tiled conversion via CPU lookup tables for small textures and a `spirv-val`-verified **Vulkan 1.3 compute detiler** for large or streamed textures (also chained after `krait-dstorage` `"BCPK"` decompression).

---

## 6. DirectML Vulkan 1.3 Compute & WinML (`crates/krait-directml/`)

- Implements `IDMLDevice`, `IDMLDevice1`, `IDMLOperator`, `IDMLCompiledOperator`, `IDMLOperatorInitializer`, `IDMLBindingTable`, `IDMLCommandRecorder`, and WinML runtime primitives (`MLCreateOperatorRegistry`, `LearningModel*`, `TensorFloat*`).
- **Vulkan 1.3 Compute Backend (`src/vulkan_compute.rs`):** Uses `ash` 0.38 with a build-time `glslangValidator` + `spirv-val`-verified SPIR-V 1.3 compute shader (`shaders/dml_ops.comp`, `local_size_x = 64`, 32-byte push constants, `std430` storage buffers) respecting `KRAIT_GPU_INDEX`. Executes **14 operator modes** (`ReLU`, `LeakyReLU`, `Add`, `Mul`, `Clip`, `Subtract`, `Divide`, `Sigmoid`, `Tanh`, `GELU`, `Softmax`, `GEMM`, `Reduce`, and `Cast` for `F32`/`F16`/`I32`) on the GPU (host Vulkan or Mesa `lavapipe`), falling back seamlessly to CPU when unavailable or ineligible.
- Exports `DMLGetLastDispatchBackend()` (`0` = none, `1` = CPU, `2` = Vulkan compute) for telemetry and parity testing.
- Supports **26 operators** on the CPU fallback path including elementwise ops, activations (`ReLU`, `LeakyReLU`, `Sigmoid`, `Tanh`, `Clip`, `Softmax`, `GELU`), `GEMM`, `Convolution`, `MaxPooling`, `AveragePooling`, `BatchNormalization`, `LayerNormalization`, `Reduce`, `Cast`, `Resample`, `Join`, `Slice`, and `Transpose`.

---

## 7. `d3d11_x` State-Tracking COM Prototype (`crates/krait-console-os/src/d3d11_x.rs`)

Provides clean-room CPU/state-tracking COM vtables for `ID3D11DeviceX`, `ID3D11DeviceContextX`, `IDXGISwapChainX`, resources, shaders, and command lists:
- Device creation (`D3D11XCreateDeviceX`, `D3D11XCreateDeviceXAndSwapChain`, `D3D11XCreateFastSemanticsDevice`), compute/DMA/graphics/performance context factories, and 32 MiB eSRAM budget reporting (`GetEsramBudget`).
- Resource and pipeline methods: `CreateBuffer`, `CreatePlacementBuffer`, `CreateTexture2D`, `CreateShaderObject`, `CreateDeferredContext`.
- Context methods: `MapResource`, `UnmapResource`, `CopyResource`, `DmaFill`, `DmaCopy`, `FinishCommandList`, `ExecuteCommandList`, `InsertWaitUntilIdle`, `FlushCpuCacheRange`, `SetFastSemantics`.
- Telemetry via `D3D11XGetDeviceStats` reporting created textures, shaders, deferred contexts, executed command lists, DMA copies, waits, and cache flushes.
