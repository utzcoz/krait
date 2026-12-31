// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::c_char;

use krait_d3d12::KraitRuntimeStats;

use crate::container::{
    compute_shader_cache_key, parse_shader_container, ContainerLane, ParsedShaderContainer,
    ShaderCacheKey, ShaderStage,
};
use crate::disk_cache::ShaderDiskCache;
use crate::gfx10_isa::Gfx10Decoder;
use crate::hlsl_lifter::HlslLifterCompiler;
use crate::spirv_emit::DirectSpirvEmitter;
use crate::ssa_ir::SsaIrBuilder;

pub const VKD3D_PROTON_XS_ABI_VERSION: u32 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Vkd3dXsSpirvStage {
    pub stage: u32,
    pub spirv_words: *const u32,
    pub spirv_word_count: usize,
    pub entry_point: *const c_char,
    pub subgroup_size: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ShaderBackend {
    Hlsl = 1,
    DirectSpirv = 2,
}

#[derive(Debug, Clone)]
pub struct ShaderCompileOutput {
    pub ok: bool,
    pub lane: ContainerLane,
    pub stage: ShaderStage,
    pub backend_used: ShaderBackend,
    pub wave_size: u32,
    pub cache_hit: bool,
    pub compile_ms: f64,
    pub cache_key: ShaderCacheKey,
    pub dxil_bytes: Vec<u8>,
    pub spirv_words: Vec<u32>,
    pub hlsl_debug: String,
    pub error: String,
}

impl Default for ShaderCompileOutput {
    fn default() -> Self {
        Self {
            ok: false,
            lane: ContainerLane::Unknown,
            stage: ShaderStage::Compute,
            backend_used: ShaderBackend::Hlsl,
            wave_size: 32,
            cache_hit: false,
            compile_ms: 0.0,
            cache_key: ShaderCacheKey::default(),
            dxil_bytes: Vec::new(),
            spirv_words: Vec::new(),
            hlsl_debug: String::new(),
            error: String::new(),
        }
    }
}

pub struct ShaderPipeline {
    preferred_backend: ShaderBackend,
    cache: ShaderDiskCache,
    cache_open: bool,
}

impl Default for ShaderPipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl ShaderPipeline {
    pub const RECOMPILER_VERSION: u32 = 1;

    pub fn new() -> Self {
        let backend = match std::env::var("KRAIT_SHADER_BACKEND").ok().as_deref() {
            Some("hlsl") => ShaderBackend::Hlsl,
            _ => ShaderBackend::DirectSpirv,
        };
        Self {
            preferred_backend: backend,
            cache: ShaderDiskCache::new(),
            cache_open: false,
        }
    }

    pub fn open_cache(&mut self, cache_file_path: &str) -> bool {
        self.cache_open = self.cache.open(cache_file_path);
        self.cache_open
    }

    pub fn set_preferred_backend(&mut self, backend: ShaderBackend) {
        self.preferred_backend = backend;
    }

    pub fn preferred_backend(&self) -> ShaderBackend {
        self.preferred_backend
    }

    pub fn cache(&self) -> &ShaderDiskCache {
        &self.cache
    }

    pub fn translate_container(
        &self,
        data: &[u8],
        validate_with_spirv_val: bool,
    ) -> ShaderCompileOutput {
        let parsed = match parse_shader_container(data) {
            Ok(p) => p,
            Err(e) => {
                return ShaderCompileOutput {
                    error: e,
                    ..Default::default()
                };
            }
        };
        self.translate_parsed(&parsed, validate_with_spirv_val)
    }

    pub fn translate_parsed(
        &self,
        parsed: &ParsedShaderContainer,
        validate_with_spirv_val: bool,
    ) -> ShaderCompileOutput {
        let mut out = ShaderCompileOutput {
            lane: parsed.lane,
            stage: parsed.stage,
            wave_size: parsed.wave_size,
            ..Default::default()
        };

        if parsed.lane == ContainerLane::DxilStrip {
            out.dxil_bytes = parsed.payload_bytes.clone();
            out.ok = true;
            return out;
        }
        if parsed.lane != ContainerLane::Rdna2Isa {
            out.error = "unsupported or unknown shader container lane".to_owned();
            return out;
        }

        let backend_flags = self.preferred_backend as u32;
        out.backend_used = self.preferred_backend;
        out.cache_key = compute_shader_cache_key(
            &parsed.payload_bytes,
            &parsed.root_sig_bytes,
            parsed.stage,
            Self::RECOMPILER_VERSION,
            backend_flags,
            Some(parsed.workgroup_size),
            parsed.wave_size,
        );

        if self.cache_open {
            if let Some(entry) = self.cache.lookup(&out.cache_key) {
                if !entry.bytes.is_empty() && (entry.bytes.len() % 4) == 0 {
                    out.spirv_words = entry
                        .bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|&c| u32::from_le_bytes(c))
                        .collect();
                    out.cache_hit = true;
                    out.ok = true;
                    KraitRuntimeStats::instance().record_shader_cache_hit();
                    return out;
                }
            }
            KraitRuntimeStats::instance().record_shader_cache_miss();
        }

        let insts = match Gfx10Decoder::decode(&parsed.payload_bytes) {
            Ok(v) => v,
            Err(e) => {
                out.error = e;
                return out;
            }
        };

        if self.preferred_backend == ShaderBackend::DirectSpirv {
            let ir = match SsaIrBuilder::build(parsed, &insts) {
                Ok(m) => m,
                Err(e) => {
                    out.error = e;
                    return out;
                }
            };
            let res = DirectSpirvEmitter::emit_from_module(&ir);
            out.compile_ms = res.compile_ms;
            KraitRuntimeStats::instance().record_spirv_compile_ms(res.compile_ms);
            if !res.ok {
                out.error = res.error;
                return out;
            }
            if validate_with_spirv_val {
                if let Err(e) = HlslLifterCompiler::validate_spirv(&res.spirv_words) {
                    out.error = e;
                    return out;
                }
            }
            out.spirv_words = res.spirv_words;
        } else {
            let res = HlslLifterCompiler::compile_to_spirv(parsed, &insts, validate_with_spirv_val);
            out.hlsl_debug = res.hlsl_source;
            out.compile_ms = res.compile_ms;
            KraitRuntimeStats::instance().record_hlsl_compile_ms(res.compile_ms);
            if !res.ok {
                out.error = res.error;
                return out;
            }
            out.spirv_words = res.spirv_words;
        }

        if self.cache_open {
            let mut raw = Vec::with_capacity(out.spirv_words.len() * 4);
            for &w in &out.spirv_words {
                raw.extend_from_slice(&w.to_le_bytes());
            }
            let _ = self
                .cache
                .store(out.cache_key, parsed.stage, backend_flags, &raw);
        }
        out.ok = true;
        out
    }
}
