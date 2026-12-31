# 03 — Experimental RDNA2 (GFX10.3) Shader Prototype & Cache

> **Back to:** [Design Index](./README.md)
> **Modules:** `crates/krait-shader/`, `crates/krait-console-os/`
> **Scope:** Experimental clean-room shader compiler crate validated against synthetic test containers and `spirv-val`. Real Xbox PC (GDK / MSIXVC) titles launched via `--runtime=proton` compile shaders through Proton's DXVK / `vkd3d-proton` (`dxil-spirv`).
> **License Boundary:** All shader modules are `GPL-3.0-only`. Zero code may be copied from GPL-2.0-only `shadPS4`.

---

## 1. Shader Translation & Cache Flow (`crates/krait-shader/`)

```mermaid
flowchart LR
    Input["DXBC / Synthetic KRSH / SODB Test Bundle"]
    Parse["Container Parser & SHA-256 Hasher"]
    Cache["Disk Shader Cache (shaders/TitleId/cache_v1.bin)"]

    Input --> Parse
    Parse -->|"Embedded DXIL"| Strip["Strip Xbox Metadata Chunks"]
    Strip --> OutDxil["Clean DXIL Bytecode"]

    Parse -->|"Raw RDNA2 Subset / Synthetic GFX1"| Cache
    Cache -->|"Cache Miss (spirv, default)"| S2["SSA IR -> SPIR-V 1.6 Emitter"]
    Cache -->|"Cache Miss (hlsl)"| S1["RDNA2-to-HLSL Lifter"]
    S1 --> DXC["libdxcompiler.so / glslangValidator"]
    DXC --> Cache

    S2 --> SpirvVal["spirv-val --target-env vulkan1.3"]
    SpirvVal --> Cache
```

---

## 2. Container Parsing & Keying

1. **Container Inspection:** Recognizes embedded-DXIL `DXBC` containers (stripping Xbox metadata chunks) and Krait's synthetic length-prefixed `KRSH`/`SODB` test container formats (not retail Scarlett `SODB` shader databases). `dxcompiler_xs` (`crates/krait-console-os/`) provides `IDxcContainerReflection` parsing over `DXBC` part tables.
2. **Cache Key Computation:** Computes **SHA-256** keys (via the `sha2` crate) over the shader container bytes, root-signature metadata, shader stage, recompiler version, and backend flags.

---

## 3. Direct SPIR-V 1.6 Emitter (`KRAIT_SHADER_BACKEND=spirv`, Default)

Translates decoded shader instructions into validated Vulkan 1.3 **SPIR-V 1.6**:

1. **Instruction Decoder (`src/gfx10_isa.rs`):**
   - `Gfx10Decoder::decode_raw_rdna2()` decodes basic raw RDNA2 encodings: `SOPP`, `SOP1`, `SOP2`, `VOP1`, `VOP2`, 9 `VOP3` opcodes, and 5 `MUBUF` opcodes.
   - Extended instruction families (`SOPC`, `SOPK`, `VOP3P` packed FP16/dot ops, `SMEM`, `MIMG`, `DS`, `EXP`) operate on Krait's synthetic 24-byte-per-instruction `GFX1` binary format (`ISA_MAGIC = 0x3158_4647`).
2. **Root-Signature & ABI Recovery:** Maps user-data SGPRs to push constants, BDA pointers, and descriptor heap lookups.
3. **Wave32 / Wave64 & EXEC-Mask CFG Structurizer:** Reconstructs `OpSelectionMerge`/`OpLoopMerge` structured control flow from EXEC-mask branches and preserves Wave32/Wave64 subgroup semantics.
4. **SSA IR Emitter & Validation:** Produces SSA virtual registers and emits SPIR-V 1.6 verified against `spirv-val --target-env vulkan1.3`.

---

## 4. HLSL Lifter (`KRAIT_SHADER_BACKEND=hlsl`) & AOT Baking

- **HLSL Lifter (`src/hlsl_lifter.rs`):** Lifts decoded IR into HLSL compiled via `libdxcompiler.so` or `glslangValidator` (`KRAIT_DXC_MODE=auto|spirv|dxil|glslang`).
- **Persistent Disk Cache (`src/disk_cache.rs`):** Append-only, CRC32-checked `cache_v1.bin` stored under `~/.local/share/krait/shaders/<TitleId>/`.
- **Ahead-of-Time Baking (`krait-shader-bake` / `krait-run bake`):** Multi-threaded scanner translating shader blobs into `cache_v1.bin`.

---

## 5. Standalone Advanced SPIR-V 1.6 Validation Emitters

`src/spirv_emit.rs` includes four standalone `spirv-val`-verified helper emitters exercised by `crates/krait-shader/tests/shader_corpus.rs`. They emit minimal fixed validation modules and are not yet lowered from RDNA2 ISA:

| Feature | Emitter / Extension |
| :--- | :--- |
| **Amplification & Mesh Shaders** | `emit_mesh_shader_triangle_ext()` (`SPV_EXT_mesh_shader`) |
| **Variable Rate Shading (Tier 2)** | `emit_vrs_tier2_vertex_shader()` (`SPV_KHR_fragment_shading_rate`) |
| **Sampler Feedback Streaming** | `emit_sampler_feedback_compute()` (`OpAtomicUMin` UAV update) |
| **DXR 1.1 Ray Query** | `emit_ray_query_intersect_compute()` (`SPV_KHR_ray_query`) |
