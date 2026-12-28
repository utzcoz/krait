# 02 — Graphics (`d3d12_xs`), UMA Manager, Texture Tiling (`xg_xs`), DirectML & D3D11.X

> **Back to:** [Design Index](./README.md)
> **Modules:** `crates/krait-d3d12/`, `crates/krait-xg/`, `crates/krait-directml/`, `crates/krait-console-os/`, `dlls/d3d12_xs/`, `dlls/xg_xs/`

---

## 1. Graphics & UMA Data Path

```mermaid
flowchart TD
    Game["Game Engine (D3D12.X / D3D11.X / XG / DirectML)"]
    D3D12XS["d3d12_xs (Pure COM Proxy Layer)"]
    D3D11X["d3d11_x (krait-console-os)"]
    XGXS["xg_xs (GFX10.3 Tiling & Detiler)"]
    DML["krait-directml (Vulkan 1.3 Compute + CPU Fallback)"]
    UMA["Two-Tier UMA Memory Manager (UmaRegionRegistry)"]

    Game --> D3D12XS
    Game --> D3D11X
    Game --> XGXS
    Game --> DML

    D3D12XS -->|"CreatePlacedResourceX(GPU VA)"| UMA
    D3D12XS -->|"DXIL / Direct SPIR-V PSOs"| VKD3D["vkd3d-proton-xs (D3D12 to Vulkan 1.3)"]
    D3D12XS -->|"PresentX / FrameEvents"| Swap["Managed DXGI / Vulkan Swapchain"]

    UMA -->|"Tier 1: APU / ReBAR"| Fast["VK_EXT_external_memory_host / Coherent Pool"]
    UMA -->|"Tier 2: Non-ReBAR dGPU"| Fallback["Shadow VkBuffer + mprotect/SIGSEGV or UFFD_WP"]

    XGXS -->|"Small (<256 KiB)"| CpuDetile["CPU LUT Detile"]
    XGXS -->|"Large / Streamed"| GpuDetile["Vulkan 1.3 Compute Detiler"]

    Fast --> Vulkan["Vulkan 1.3 Driver (RADV / NVIDIA / ANV / lavapipe)"]
    Fallback --> Vulkan
    VKD3D --> Vulkan
    Swap --> Vulkan
    GpuDetile --> Vulkan
    DML --> Vulkan
```

---

## 2. Pure COM Proxy Architecture (`crates/krait-d3d12/`, `dlls/d3d12_xs/`)

`d3d12_xs` wraps underlying D3D12/Vulkan objects behind pure COM proxy classes rather than patching upstream `vkd3d-proton` vtables:

| Proxy Class | Wraps | Xbox-Specific Responsibilities |
| :--- | :--- | :--- |
| `D3D12DeviceXProxy` | `ID3D12Device*` | `CreatePlacedResourceX`, `D3D12XConfigureVirtualMemory`, Series X\|S caps, `QueryInterface` GUID routing |
| `D3D12CommandQueueXProxy` | `ID3D12CommandQueue` | `PresentX`, `RegisterFrameEventsX`, `WaitFrameEventX`, `ExecuteCommandLists` UMA flush barrier |
| `D3D12GraphicsCommandListXProxy` | `ID3D12GraphicsCommandList*` | `WriteBufferImmediate`, root constants/buffer views, `KickOff`, `InsertWaitUntilIdle`, `FlushCpuCache`, `Suspend`/`Resume` |
| `D3D12ResourceXProxy` | `ID3D12Resource*` | Guest UMA VA, `XG` swizzle metadata, aliasing range tracking, shadow-buffer link |
| `D3D12FenceXProxy` | `ID3D12Fence1` | GPU→CPU readback sync notifications on fence completion |

Unknown `QueryInterface` GUIDs are logged via `KRAIT_LOG=d3d12xs=warn` and return `E_NOINTERFACE` cleanly. `D3D12XGetRuntimeStats` exposes runtime counters (frame presents, UMA uploads, shader hits).

---

## 3. `CreatePlacedResourceX` & Two-Tier UMA Memory Manager

Xbox Series X|S titles allocate raw virtual memory via `XMemVirtualAlloc` and pass the GPU virtual address directly into `CreatePlacedResourceX`, often aliasing multiple resources over the same range.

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
  - **Default tracker (`KRAIT_UMA_TRACKER=mprotect`):** Write-protects clean pages with `mprotect(PROT_READ)` and chains a `SIGSEGV` handler with Wine's VEH/SEH dispatch.
  - **Optional tracker (`KRAIT_UMA_TRACKER=uffd`):** Uses `UFFD_USER_MODE_ONLY` (Linux 5.11+). Because kernel writes to write-protected pages under `UFFD_USER_MODE_ONLY` emit `SIGBUS` instead of a UFFD fault, every kernel I/O path (`dstorage_xs`, hooked `NtReadFile`) calls `MarkCpuRangeWritableBeforeKernelIo(va, size)` before issuing the read.

---

## 4. `PresentX` Presentation Pipeline

`PresentX` drives a managed swapchain without requiring console titles to construct a desktop `IDXGISwapChain`:
- Supports swap intervals mapping to `IMMEDIATE`/`MAILBOX` (VRR/tear) and `FIFO`/`FIFO_RELAXED` (VSync).
- Propagates HDR10 mastering metadata (`PQ` / `ST.2084` / `BT.2020`) via `VK_EXT_hdr_metadata`.
- Paces `D3D12XWaitFrameEvent` waits when `KRAIT_FRAME_PACING=1`.

---

## 5. GFX10.3 Texture Tiling (`crates/krait-xg/`, `dlls/xg_xs/`)

Implements clean-room `LINEAR`, `4KB`/`64KB` `S`/`D`/`R`, and `_T`/`_X` pipe-XOR swizzle layout calculation for Series X and Series S across **18 formats** (`R8`–`R32G32B32A32`, `D32`/`D24S8`, `R10G10B10A2`, `R11G11B10`, and `BC1`–`BC7`):
- 1D/2D/3D layout computers (`XGCreateTexture{1,2,3}DComputer`, `XGComputeTexture{1,2,3}DLayout`, `XGSuggestSwizzleMode`).
- Metadata sizing (`XGComputeCmaskSize`, `XGComputeHtileSize`, `XGComputeFmaskSize`).
- Linear ↔ tiled conversion via CPU lookup tables for small textures and a `spirv-val`-verified **Vulkan 1.3 compute detiler** for large or streamed textures (also chained after `dstorage_xs` BCPack decompression).

---

## 6. DirectML Vulkan 1.3 Compute & WinML (`crates/krait-directml/`)

- Implements `IDMLDevice`, `IDMLDevice1`, `IDMLOperator`, `IDMLCompiledOperator`, `IDMLOperatorInitializer`, `IDMLBindingTable`, `IDMLCommandRecorder`, and the WinML runtime (`MLCreateOperatorRegistry`, `LearningModel*`, `TensorFloat*`).
- **Vulkan 1.3 Compute Backend (`src/vulkan_compute.rs`):** Uses `ash` 0.38 with an embedded, `spirv-val`-verified SPIR-V 1.3 compute shader (`local_size_x = 64`, push constants, `std430` storage buffers) respecting `KRAIT_GPU_INDEX`. Executes `FLOAT32` `ReLU`, `LeakyReLU`, `Add`, `Mul`, and `Clip` on the GPU (host Vulkan or Mesa `lavapipe`), falling back seamlessly to CPU when unavailable or ineligible.
- Exports `DMLGetLastDispatchBackend()` (`0` = none, `1` = CPU, `2` = Vulkan compute) for telemetry and parity testing.
- Supports **26 operators** including elementwise ops, activations (`ReLU`, `LeakyReLU`, `Sigmoid`, `Tanh`, `Clip`, `Softmax`, `GELU`), `GEMM`, `Convolution`, `MaxPooling`, `AveragePooling`, `BatchNormalization`, `LayerNormalization`, `Reduce`, `Cast`, `Resample`, `Join`, `Slice`, and `Transpose`.

---

## 7. Xbox One D3D11.X (`crates/krait-console-os/src/d3d11_x.rs`)

Provides COM vtables for `ID3D11DeviceX`, `ID3D11DeviceContextX`, `IDXGISwapChainX`, resources, shaders, and command lists:
- Device creation (`D3D11XCreateDeviceX`, `D3D11XCreateDeviceXAndSwapChain`, `D3D11XCreateFastSemanticsDevice`), compute/DMA/graphics/performance context factories, and 32 MiB eSRAM budget reporting (`GetEsramBudget`).
- Resource and pipeline methods: `CreateBuffer`, `CreatePlacementBuffer`, `CreateTexture2D`, `CreateShaderObject`, `CreateDeferredContext`.
- Context methods: `MapResource`, `UnmapResource`, `CopyResource`, `DmaFill`, `DmaCopy`, `FinishCommandList`, `ExecuteCommandList`, `InsertWaitUntilIdle`, `FlushCpuCacheRange`, `SetFastSemantics`.
- Telemetry via `D3D11XGetDeviceStats` reporting created textures, shaders, deferred contexts, executed command lists, DMA copies, waits, and cache flushes.
