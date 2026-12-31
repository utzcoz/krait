# 03 — Dual-Path RDNA2 (GFX10.3) Shader & PSO Pipeline

> **Back to:** [Design Index](./README.md)
> **Modules:** `crates/krait-shader/`, `vkd3d-patches/` (**LGPL-2.1-or-later**), `crates/krait-console-os/`
> **License Boundary:** Core shader modules are `GPL-3.0-only`. `vkd3d-patches/` stays `LGPL-2.1-or-later`. Zero code may be copied from GPL-2.0-only `shadPS4`.

---

## 1. Three-Lane PSO & Shader Dispatch Architecture

```mermaid
flowchart LR
    PSO["Game PSO / SODB / D3D12_SHADER_BYTECODE"]
    Parse["Container Parser & SHA-256 Hasher"]
    Cache["Disk Shader Cache (shaders/TitleId/cache_v1.bin)"]

    PSO --> Parse
    Parse -->|"Lane 1: Embedded DXIL"| Strip["Strip Xbox Metadata Chunks"]
    Strip --> DxilSpirv["vkd3d-proton (dxil-spirv)"]

    Parse -->|"Lane 2/3: Precompiled GFX10.3 ISA"| Cache
    Cache -->|"Cache Hit"| Vkd3d["vkd3d-proton-xs (Vulkan 1.3 Pipeline)"]
    Cache -->|"Cache Miss (spirv, default)"| S2["Direct GFX10.3 -> SSA IR -> SPIR-V 1.6"]
    Cache -->|"Cache Miss (hlsl)"| S1["RDNA2-to-HLSL Lifter"]
    S1 --> DXC["libdxcompiler.so / glslangValidator"]
    DXC --> Cache

    S2 --> SpirvVal["spirv-val --target-env vulkan1.3"]
    SpirvVal --> Cache

    DxilSpirv --> Vkd3d
    Vkd3d --> Vulkan["Host Vulkan 1.3 Driver"]
```

---

## 2. Container Parsing & Keying

1. **Container Inspection:** Recognizes embedded-DXIL `DXBC` containers (stripping Xbox metadata chunks for `vkd3d-proton`) and precompiled `KRSH`/`SODB` RDNA2 ISA bundles. `dxcompiler_xs` (`crates/krait-console-os/`) additionally provides `IDxcContainerReflection` parsing over `DXBC` part tables.
2. **Cache Key Computation:** Computes **SHA-256** keys (via the `sha2` crate) over the shader ISA/container bytes, root-signature metadata, shader stage, recompiler version, and backend flags.

---

## 3. Direct SPIR-V 1.6 Emitter (`KRAIT_SHADER_BACKEND=spirv`, Default)

Translates GFX10.3 microcode directly into validated Vulkan 1.3 **SPIR-V 1.6** without double compilation:

1. **GFX10.3 Instruction Decoder:** Covers scalar ALU/flow (`SOP1`, `SOP2`, `SOPC`, `SOPK`, `SOPP`), vector ALU (`VOP1`, `VOP2`, `VOP3`, **`VOP3P`** packed FP16/dot ops), memory/image ops (`SMEM`, `MUBUF`, `MTBUF`, `MIMG`, `FLAT`), LDS barriers (`DS`), and exports (`EXP`).
2. **Root-Signature & ABI Recovery:** Maps Xbox user-data SGPRs to push constants, BDA pointers, and descriptor heap lookups.
3. **Wave32 / Wave64 & EXEC-Mask CFG Structurizer:** Reconstructs `OpSelectionMerge`/`OpLoopMerge` structured control flow from EXEC-mask branches and preserves Wave32/Wave64 subgroup semantics.
4. **SSA IR Emitter & Validation:** Produces SSA virtual registers and emits SPIR-V 1.6 verified against `spirv-val --target-env vulkan1.3`.

---

## 4. HLSL Lifter (`KRAIT_SHADER_BACKEND=hlsl`) & AOT Baking

- **HLSL Lifter (`src/hlsl_lifter.rs`):** Lifts RDNA2 ISA into HLSL compiled via `libdxcompiler.so` or `glslangValidator` (`KRAIT_DXC_MODE=auto|spirv|dxil|glslang`).
- **Persistent Disk Cache (`src/disk_cache.rs`):** Append-only, CRC32-checked `cache_v1.bin` stored under `~/.local/share/krait/shaders/<TitleId>/`.
- **Ahead-of-Time Baking (`krait-shader-bake` / `krait-run bake`):** Multi-threaded scanner translating all shader blobs in a title directory into `cache_v1.bin` ahead of first launch.

---

## 5. `vkd3d-proton-xs` Injection Interface (`vkd3d-patches/`, `LGPL-2.1-or-later`)

`vkd3d-patches/include/vkd3d_proton_xs.h` defines the ABI for direct SPIR-V PSO creation, UMA host-memory import, and `PresentX` swapchain configuration:

```c
struct vkd3d_xs_spirv_stage {
    uint32_t        stage;          /* VK_SHADER_STAGE_*_BIT */
    const uint32_t *spirv_words;
    size_t          spirv_word_count;
    const char     *entry_point;    /* Typically "main" */
    uint32_t        subgroup_size;  /* 32, 64, or 0 (unspecified) */
};
```

---

## 6. Advanced RDNA2 Features

| Console Feature | Vulkan 1.3 Extension / Lowering |
| :--- | :--- |
| **Amplification & Mesh Shaders** | `SPV_EXT_mesh_shader` (`VK_EXT_mesh_shader`) |
| **Variable Rate Shading (Tier 2)** | `SPV_KHR_fragment_shading_rate` (`VK_KHR_fragment_shading_rate`) |
| **Sampler Feedback Streaming** | Emulated min-mip feedback SSBO with `OpAtomicUMin` UAV updates |
| **DXR 1.1 Ray Query** | `SPV_KHR_ray_query` (`VK_KHR_ray_query`) |
