// SPDX-License-Identifier: GPL-3.0-only

use crate::lock_or_recover;
use std::fs::File;
use std::io::Write;
use std::sync::{Mutex, OnceLock};

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KraitRuntimeStatsSnapshot {
    pub frames_presented: u64,
    pub frame_time_p50_ms: f64,
    pub frame_time_p99_ms: f64,
    pub shader_cache_hits: u64,
    pub shader_cache_misses: u64,
    pub hlsl_compile_ms: f64,
    pub spirv_compile_ms: f64,
    pub uma_upload_bytes: u64,
    pub uma_readback_bytes: u64,
    pub uma_fault_count: u64,
    pub dstorage_bytes_read: u64,
    pub validation_error_count: u64,
}

#[derive(Default)]
struct StatsInner {
    frame_times_ms: Vec<f64>,
    frames_presented: u64,
    shader_cache_hits: u64,
    shader_cache_misses: u64,
    hlsl_compile_ms: f64,
    spirv_compile_ms: f64,
    uma_upload_bytes: u64,
    uma_readback_bytes: u64,
    uma_fault_count: u64,
    dstorage_bytes_read: u64,
    validation_error_count: u64,
}

pub struct KraitRuntimeStats {
    inner: Mutex<StatsInner>,
}

impl KraitRuntimeStats {
    pub fn instance() -> &'static Self {
        static INSTANCE: OnceLock<KraitRuntimeStats> = OnceLock::new();
        INSTANCE.get_or_init(|| Self {
            inner: Mutex::new(StatsInner::default()),
        })
    }

    pub fn record_frame_time_ms(&self, ms: f64) {
        let mut s = lock_or_recover(&self.inner);
        s.frames_presented += 1;
        if s.frame_times_ms.len() < 4096 {
            s.frame_times_ms.push(ms);
        } else {
            let idx = (s.frames_presented as usize) % 4096;
            s.frame_times_ms[idx] = ms;
        }
    }

    pub fn record_shader_cache_hit(&self) {
        lock_or_recover(&self.inner).shader_cache_hits += 1;
    }

    pub fn record_shader_cache_miss(&self) {
        lock_or_recover(&self.inner).shader_cache_misses += 1;
    }

    pub fn record_hlsl_compile_ms(&self, ms: f64) {
        lock_or_recover(&self.inner).hlsl_compile_ms += ms;
    }

    pub fn record_spirv_compile_ms(&self, ms: f64) {
        lock_or_recover(&self.inner).spirv_compile_ms += ms;
    }

    pub fn record_dstorage_bytes(&self, bytes: u64) {
        lock_or_recover(&self.inner).dstorage_bytes_read += bytes;
    }

    pub fn set_uma_snapshot(&self, upload_bytes: u64, readback_bytes: u64, fault_count: u64) {
        let mut s = lock_or_recover(&self.inner);
        s.uma_upload_bytes = upload_bytes;
        s.uma_readback_bytes = readback_bytes;
        s.uma_fault_count = fault_count;
    }

    pub fn set_validation_errors(&self, errors: u64) {
        lock_or_recover(&self.inner).validation_error_count = errors;
    }

    pub fn reset(&self) {
        *lock_or_recover(&self.inner) = StatsInner::default();
    }

    pub fn snapshot(&self) -> KraitRuntimeStatsSnapshot {
        let s = lock_or_recover(&self.inner);
        let mut out = KraitRuntimeStatsSnapshot {
            frames_presented: s.frames_presented,
            frame_time_p50_ms: 0.0,
            frame_time_p99_ms: 0.0,
            shader_cache_hits: s.shader_cache_hits,
            shader_cache_misses: s.shader_cache_misses,
            hlsl_compile_ms: s.hlsl_compile_ms,
            spirv_compile_ms: s.spirv_compile_ms,
            uma_upload_bytes: s.uma_upload_bytes,
            uma_readback_bytes: s.uma_readback_bytes,
            uma_fault_count: s.uma_fault_count,
            dstorage_bytes_read: s.dstorage_bytes_read,
            validation_error_count: s.validation_error_count,
        };
        if !s.frame_times_ms.is_empty() {
            let mut sorted = s.frame_times_ms.clone();
            sorted.sort_by(|a, b| a.total_cmp(b));
            out.frame_time_p50_ms = sorted[sorted.len() / 2];
            let idx99 = ((sorted.len() * 99) / 100).min(sorted.len() - 1);
            out.frame_time_p99_ms = sorted[idx99];
        }
        out
    }

    pub fn export_to_file(&self, path: &str) -> bool {
        let s = self.snapshot();
        let Ok(mut file) = File::create(path) else {
            return false;
        };
        let res = if path.ends_with(".csv") {
            writeln!(
                file,
                "frames_presented,frame_time_p50_ms,frame_time_p99_ms,shader_cache_hits,shader_cache_misses,\
hlsl_compile_ms,spirv_compile_ms,uma_upload_bytes,uma_readback_bytes,uma_fault_count,\
dstorage_bytes_read,validation_error_count"
            )
            .and_then(|()| {
                writeln!(
                    file,
                    "{},{},{},{},{},{},{},{},{},{},{},{}",
                    s.frames_presented,
                    s.frame_time_p50_ms,
                    s.frame_time_p99_ms,
                    s.shader_cache_hits,
                    s.shader_cache_misses,
                    s.hlsl_compile_ms,
                    s.spirv_compile_ms,
                    s.uma_upload_bytes,
                    s.uma_readback_bytes,
                    s.uma_fault_count,
                    s.dstorage_bytes_read,
                    s.validation_error_count
                )
            })
        } else {
            write!(
                file,
                "{{\n\
  \"frames_presented\": {},\n\
  \"frame_time_p50_ms\": {},\n\
  \"frame_time_p99_ms\": {},\n\
  \"shader_cache_hits\": {},\n\
  \"shader_cache_misses\": {},\n\
  \"hlsl_compile_ms\": {},\n\
  \"spirv_compile_ms\": {},\n\
  \"uma_upload_bytes\": {},\n\
  \"uma_readback_bytes\": {},\n\
  \"uma_fault_count\": {},\n\
  \"dstorage_bytes_read\": {},\n\
  \"validation_error_count\": {}\n\
}}\n",
                s.frames_presented,
                s.frame_time_p50_ms,
                s.frame_time_p99_ms,
                s.shader_cache_hits,
                s.shader_cache_misses,
                s.hlsl_compile_ms,
                s.spirv_compile_ms,
                s.uma_upload_bytes,
                s.uma_readback_bytes,
                s.uma_fault_count,
                s.dstorage_bytes_read,
                s.validation_error_count
            )
        };
        res.is_ok()
    }

    pub fn log_summary_if_enabled(&self) {
        if let Ok(path) = std::env::var("KRAIT_STATS_FILE") {
            if !path.is_empty() {
                let _ = self.export_to_file(&path);
            }
        }
        if std::env::var("KRAIT_STATS").as_deref() == Ok("1") {
            let s = self.snapshot();
            eprintln!(
                "[krait-stats] frames={} p50={:.3}ms p99={:.3}ms cache_hit={} cache_miss={} \
hlsl={:.3}ms spirv={:.3}ms uma_up={}B uma_rb={}B faults={} dstorage={}B val_err={}",
                s.frames_presented,
                s.frame_time_p50_ms,
                s.frame_time_p99_ms,
                s.shader_cache_hits,
                s.shader_cache_misses,
                s.hlsl_compile_ms,
                s.spirv_compile_ms,
                s.uma_upload_bytes,
                s.uma_readback_bytes,
                s.uma_fault_count,
                s.dstorage_bytes_read,
                s.validation_error_count
            );
        }
    }
}
