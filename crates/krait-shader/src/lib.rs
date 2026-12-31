// SPDX-License-Identifier: GPL-3.0-only

pub mod container;
pub mod disk_cache;
pub mod gfx10_isa;
pub mod hlsl_lifter;
pub mod pipeline;
pub mod spirv_emit;
pub mod ssa_ir;

pub use container::{
    compute_shader_cache_key, is_xbox_metadata_chunk, parse_shader_container, parse_sodb_bundle,
    serialize_dxbc_container, serialize_krsh_container, serialize_sodb_bundle, shader_stage_name,
    strip_xbox_dxbc_chunks, ContainerLane, ParsedShaderContainer, ShaderCacheKey, ShaderStage,
};
pub use disk_cache::{ShaderCacheEntry, ShaderCacheStats, ShaderDiskCache};
pub use gfx10_isa::{
    Gfx10Assembler, Gfx10Decoder, Gfx10Format, Gfx10Instruction, Gfx10Opcode, Gfx10Operand,
    OperandKind,
};
pub use hlsl_lifter::{HlslCompileResult, HlslLifterCompiler};
pub use pipeline::{
    ShaderBackend, ShaderCompileOutput, ShaderPipeline, Vkd3dXsSpirvStage,
    VKD3D_PROTON_XS_ABI_VERSION,
};
pub use spirv_emit::{DirectSpirvEmitter, SpirvEmitResult};
pub use ssa_ir::{
    IrLoopRegion, IrModule, IrOptStats, IrRegion, IrRootSignature, IrType, SsaIrBuilder,
};
