# 03 — Dual-Path RDNA2 (GFX10.3) Shader & PSO Translation Pipeline

> **Back to:** [Design Index](./README.md) | [Master Plan](../PLAN.md)
> **Modules:** `shaders/rdna2-spirv/`, `vkd3d-patches/` (**LGPL-2.1+**)
> **Target Phases:** Phase 4 (HLSL), Phase 6 (Direct SPIR-V)
> **License Boundary:** HLSL may adapt **GPL-3.0** code from `xvalkyrie` / `OpenEra`. Direct SPIR-V uses **MIT Mesa ACO / Apache-2.0 LLVM AMDGPU** GFX10.3 ISA definitions. **Zero code may be copied from GPL-2.0-only `shadPS4`.**

---

## 1. Three-Lane PSO & Shader Dispatch Architecture

```mermaid
flowchart LR
    PSO["Game PSO / SODB / D3D12_SHADER_BYTECODE"]
    Parse["Container Parser & SHA-256 Hasher"]
    Cache["Disk Shader Cache (shaders/TitleId/cache_vN.bin)"]

    PSO --> Parse
    Parse -->|"Lane 1: Embedded DXIL"| Strip["Strip Xbox Metadata Chunks"]
    Strip --> DxilSpirv["vkd3d-proton (dxil-spirv)"]

    Parse -->|"Lane 2/3: Precompiled GFX10.3 ISA"| Cache
    Cache -->|"Cache Hit"| Vkd3d["vkd3d-proton-xs (Vulkan 1.3 Pipeline)"]
    Cache -->|"Cache Miss (HLSL)"| S1["GPL-3.0 RDNA2-to-HLSL Lifter"]
    S1 --> DXC["Native Linux libdxcompiler.so (DXIL or -spirv)"]
    DXC --> Cache

    Cache -->|"Cache Miss (Direct SPIR-V)"| S2["Direct GFX10.3 -> SSA IR -> SPIR-V"]
    S2 --> SpirvVal["spirv-val (Debug/CI Gate)"]
    SpirvVal --> Cache

    DxilSpirv --> Vkd3d
    Vkd3d --> Vulkan["Host Vulkan 1.3 Driver"]
```

---

## 2. Container Parsing & Classification

When a title invokes `CreateGraphicsPipelineState`, `CreateComputePipelineState`, `CreatePipelineState` (pipeline state streams), or `CreateStateObject`:

1. **Container Inspection:** Check magic bytes and chunk headers inside `D3D12_SHADER_BYTECODE` / Xbox precompiled PSO blobs / State Object Databases (SODBs):
   - **Lane 1 — Embedded DXIL (`DXBC` containing `DXIL` chunk):** Some GameCore/early titles embed standard DXIL alongside console metadata. Strip Xbox-only chunks, verify container checksum, and pass directly into `vkd3d-proton`.
   - **Lane 2/3 — Precompiled RDNA2 (GFX10.3) ISA:** Extract raw microcode binary, shader stage (VS/HS/DS/GS/PS/CS/AS/MS/RT), user-data SGPR layout, wave-size hint (Wave32/Wave64), and serialized root signature metadata.
2. **Cache Key Computation:**
   ```text
   key = SHA256(isa_blob || root_signature_blob || shader_stage || recompiler_version || backend_flags)
   ```
   *(Pipeline-driver binary caching stays separate under Vulkan's own `driverUUID` so recompiled SPIR-V/DXIL remains portable across driver updates.)*

---

## 3. HLSL Lifter Pipeline (Phase 4 — Fast Bring-Up via GPL-3.0 Reuse)

**Goal:** Reach playable 2D/indie Series X\|S titles quickly without waiting for a full native SSA compiler.

- **Lifter Base:** Port and unify the GPL-3.0 **RDNA2 → HLSL** translators from `sammwyy/xvalkyrie` and `PlutonusDev/OpenEra` to build natively on Linux (`shaders/rdna2-spirv/src/hlsl_lifter.cpp`).
- **Compiler Backend:** Invoke native Linux **`libdxcompiler.so`** (DirectX Shader Compiler, Apache-2.0 / NCSA) in-process (avoiding subprocess fork overhead):
  - **Compatibility mode (default):** `HLSL → DXIL → vkd3d-proton (dxil-spirv) → SPIR-V`.
  - **Fast-bridge experiment:** `HLSL → dxc -spirv → SPIR-V` injected directly into `vkd3d-proton-xs`, bypassing `dxil-spirv` early.
- **Persistent Disk Cache:** Append-only indexed file `~/.local/share/krait/shaders/<TitleId>/cache_v<N>.bin` with CRC32 integrity verification per entry.
- **Ahead-of-Time Pre-Translation:** **`krait-run bake <game_dir>`** scans all SODB/PSO/shader containers in a title package, compiles every unique shader across all CPU cores, and populates `cache_v<N>.bin` before first launch (inspired by `OpenEra`'s `bake`).

---

## 4. Direct SPIR-V Pipeline (Phase 6 — Direct Native GFX10.3 → SSA IR → SPIR-V)

**Goal:** Eliminate the `HLSL → DXIL → dxil-spirv → SPIR-V` double-compilation bottleneck, cut shader stutter dramatically, and accurately model low-level RDNA2 semantics that HLSL cannot express directly.

### 4.1 Five-Pass Compiler Architecture

1. **GFX10.3 Instruction Decoder**
   - Table-driven decoder generated from **MIT Mesa ACO / Apache-2.0 LLVM AMDGPU** GFX10.3 encodings.
   - Covered instruction classes:
     - Scalar ALU/Flow: `SOP1`, `SOP2`, `SOPC`, `SOPK`, `SOPP`
     - Vector ALU: `VOP1`, `VOP2`, `VOP3`, **`VOP3P`** (packed FP16/INT16/dot-product)
     - Memory & Images: `SMEM`, `VMEM` (`MUBUF`, `MTBUF`), `MIMG`, `FLAT`
     - Local/Shared & Exports: `DS` (LDS/GDS atomics, swizzles), `EXP` (color/depth/position/param exports)

2. **ABI & Root Signature Recovery**
   - Decode Xbox root-signature → **user-data SGPRs (`s[0..15]`)**:
     - Root 32-bit constants → SPIR-V push constants / inline uniform block.
     - Root CBV/SRV/UAV → 64-bit **`VK_KHR_buffer_device_address`** (BDA) pointers.
     - Descriptor tables & SM 6.6 `ResourceDescriptorHeap` / `SamplerDescriptorHeap` → **`VK_EXT_descriptor_buffer`** bindless heap lookups (matching `vkd3d-proton`'s descriptor layout).

3. **Wave32 / Wave64 & EXEC-Mask CFG Structurizer**
   - Reconstruct structured control flow (`OpSelectionMerge`, `OpLoopMerge`) required by SPIR-V from raw branch targets and `EXEC` / `EXEC_LO` predication (`S_AND_SAVEEXEC`, `S_OR_B32/B64`, `S_XOR`, `S_CBRANCH_EXECZ`, `V_CMP_*`).
   - Preserve native **Wave32** or **Wave64** execution width using **`VK_EXT_subgroup_size_control`** when supported by the host driver; emulate Wave64 transparently on Wave32-only GPUs (e.g., NVIDIA) via explicit lane-mask lowering or warning fallback.
   - Map cross-lane operations (`V_READLANE`, `V_READFIRSTLANE`, `V_PERMLANE16`, `V_SWIZZLE`, `V_MBCNT`) to `VK_KHR_shader_subgroup_ballot`, `vote`, `shuffle`, `arithmetic`, and `quad`.

4. **SSA IR Optimization Passes**
   - Convert SGPR/VGPR/SCC/VCC machine state into typed SSA virtual registers.
   - Dead `SCC`/`VCC` flag elimination and constant folding.
   - Uniform scalarization & address-pattern folding (`SMEM`/`MUBUF` pointer chasing → clean BDA/SSBO loads).
   - `MIMG` resource+sampler pairing.
   - RDNA2 floating-point fidelity: preserve denormal flush/preserve modes (`VK_KHR_shader_float_controls`) and legacy math (`V_RCP_LEGACY`, `V_MUL_LEGACY`) where games rely on NaN/zero behavior.

5. **SPIR-V Codegen & `vkd3d-proton-xs` Injection (`vkd3d-patches/`, LGPL-2.1+)**
   - Internal extension interface between `d3d12_xs.dll` and `vkd3d-proton-xs`:
     ```c
     /* Internal LGPL-2.1+ interface in vkd3d-patches/ */
     struct vkd3d_xs_spirv_stage {
         uint32_t        stage;          /* VK_SHADER_STAGE_*_BIT */
         const uint32_t *spirv_words;
         size_t          spirv_word_count;
         const char     *entry_point;    /* Typically "main" */
         uint32_t        subgroup_size;  /* 32, 64, or 0 (unspecified) */
     };

     HRESULT STDMETHODCALLTYPE IVkd3dProtonXsDevice_CreateGraphicsPipelineStateSpirv(
         IVkd3dProtonXsDevice *iface,
         const D3D12_GRAPHICS_PIPELINE_STATE_DESC *base_desc,
         uint32_t stage_count,
         const struct vkd3d_xs_spirv_stage *stages,
         REFIID riid,
         void **ppv_pipeline);

     HRESULT STDMETHODCALLTYPE IVkd3dProtonXsDevice_CreateComputePipelineStateSpirv(
         IVkd3dProtonXsDevice *iface,
         const D3D12_COMPUTE_PIPELINE_STATE_DESC *base_desc,
         const struct vkd3d_xs_spirv_stage *stage,
         REFIID riid,
         void **ppv_pipeline);
     ```
   - Keeps `vkd3d-proton` responsible for Vulkan render-pass/dynamic-rendering state, root-signature layouts, and driver pipeline caching, while bypassing `dxil-spirv` completely.

---

## 5. Advanced RDNA2 Features (Incremental Enablement)

| Console Feature | Vulkan 1.3 Target Extension | Translation Notes |
| :--- | :--- | :--- |
| **Amplification & Mesh Shaders** | `VK_EXT_mesh_shader` | Map `EXP` primitive/vertex outputs + LDS workgroup payloads to `OpEmitMeshTasksEXT` / `OpSetMeshOutputsEXT` |
| **Variable Rate Shading (Tier 2)** | `VK_KHR_fragment_shading_rate` | Translate shading-rate attachment images and per-primitive rate exports |
| **Sampler Feedback Streaming** | Emulated min-mip feedback SSBO | Lower feedback sample writes to atomic min-mip updates in a paired UAV buffer |
| **DXR 1.1 Ray Tracing** | `VK_KHR_ray_tracing_pipeline` / `VK_KHR_ray_query` | Lift Xbox **`image_bvh_intersect_ray`** / BVH traversal sequences directly to `OpRayQueryProceedKHR` (long-tail Phase 6+ milestone) |

---

## 6. Shader Validation & Regression Gates

- **`spirv-val` Gate:** Every emitted shader in debug builds and CI runs through `spirv-val --target-env vulkan1.3`. Zero validation errors allowed to merge.
- **Opcode Unit Corpus (`tests/shader_corpus/`):** Standalone GFX10.3 microcode snippets covering every implemented instruction group, executed headlessly on Vulkan with exact golden output buffer comparisons.
- **Cross-Vendor Testing:** Golden frame checksums validated across **AMD RADV**, **NVIDIA**, **Intel ANV**, and Mesa **`lavapipe`** (CI software baseline).
