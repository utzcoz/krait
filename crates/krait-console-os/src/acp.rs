// SPDX-License-Identifier: GPL-3.0-only

use crate::{E_INVALIDARG, E_POINTER, S_OK};
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

const MAX_QUEUED_PACKETS: usize = 64;

struct AcpContext {
    kind: u32,
    sample_rate: u32,
    channels: u32,
    mem_bytes: u64,
    position_samples: u64,
    gain: f32,
    packets: VecDeque<Vec<u8>>,
    connected_to: Vec<u64>,
}

struct AcpState {
    initialized: bool,
    pool_bytes: u64,
    used_bytes: u64,
    contexts: HashMap<u64, AcpContext>,
    submitted_commands: u64,
    completed_commands: u64,
}

fn state() -> &'static Mutex<AcpState> {
    static STATE: OnceLock<Mutex<AcpState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(AcpState {
            initialized: false,
            pool_bytes: 16 * 1024 * 1024,
            used_bytes: 0,
            contexts: HashMap::new(),
            submitted_commands: 0,
            completed_commands: 0,
        })
    })
}

static NEXT_CTX: AtomicU64 = AtomicU64::new(1);

fn alloc_ctx(kind: u32, sample_rate: u32, channels: u32, mem_bytes: u64) -> u64 {
    let id = NEXT_CTX.fetch_add(1, Ordering::Relaxed);
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    st.used_bytes = st.used_bytes.saturating_add(mem_bytes);
    st.contexts.insert(
        id,
        AcpContext {
            kind,
            sample_rate: sample_rate.max(1),
            channels: channels.max(1),
            mem_bytes,
            position_samples: 0,
            gain: 1.0,
            packets: VecDeque::new(),
            connected_to: Vec::new(),
        },
    );
    id
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalCreate(out_hal: *mut *mut c_void) -> i32 {
    if out_hal.is_null() {
        return E_POINTER;
    }
    state()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .initialized = true;
    *out_hal = std::ptr::dangling_mut::<c_void>();
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalRelease(hal: *mut c_void) -> i32 {
    if hal.is_null() {
        return E_INVALIDARG;
    }
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    st.initialized = false;
    st.contexts.clear();
    st.used_bytes = 0;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalAllocateShapeContexts(
    _hal: *mut c_void,
    pool_bytes: u64,
) -> i32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    st.pool_bytes = pool_bytes.max(64 * 1024);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalReleaseShapeContexts(_hal: *mut c_void) -> i32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    st.contexts.clear();
    st.used_bytes = 0;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalGetMemoryUsage(
    out_used_bytes: *mut u64,
    out_pool_bytes: *mut u64,
) -> i32 {
    if out_used_bytes.is_null() || out_pool_bytes.is_null() {
        return E_POINTER;
    }
    let st = state().lock().unwrap_or_else(PoisonError::into_inner);
    *out_used_bytes = st.used_bytes;
    *out_pool_bytes = st.pool_bytes;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalCreateXmaContext(
    sample_rate: u32,
    channels: u32,
    out_ctx: *mut u64,
) -> i32 {
    if out_ctx.is_null() {
        return E_POINTER;
    }
    *out_ctx = alloc_ctx(1, sample_rate, channels, 4096);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalDestroyXmaContext(ctx: u64) -> i32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(removed) = st.contexts.remove(&ctx) {
        st.used_bytes = st.used_bytes.saturating_sub(removed.mem_bytes);
        S_OK
    } else {
        E_INVALIDARG
    }
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalSubmitXmaPacket(ctx: u64, data: *const u8, size: u32) -> i32 {
    if size > 0 && data.is_null() {
        return E_INVALIDARG;
    }
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(c) = st.contexts.get_mut(&ctx) else {
        return E_INVALIDARG;
    };
    let bytes = if size == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(data, size as usize).to_vec()
    };
    while c.packets.len() >= MAX_QUEUED_PACKETS {
        c.packets.pop_front();
    }
    c.packets.push_back(bytes);
    c.position_samples = c.position_samples.saturating_add(512);
    st.submitted_commands += 1;
    st.completed_commands += 1;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalGetXmaPosition(ctx: u64, out_samples: *mut u64) -> i32 {
    if out_samples.is_null() {
        return E_POINTER;
    }
    let st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(c) = st.contexts.get(&ctx) else {
        return E_INVALIDARG;
    };
    *out_samples = c.position_samples;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalCreateOpusContext(
    sample_rate: u32,
    channels: u32,
    out_ctx: *mut u64,
) -> i32 {
    if out_ctx.is_null() {
        return E_POINTER;
    }
    *out_ctx = alloc_ctx(2, sample_rate, channels, 4096);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalDestroyOpusContext(ctx: u64) -> i32 {
    AcpHalDestroyXmaContext(ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalDecodeOpusPacket(
    ctx: u64,
    packet: *const u8,
    packet_size: u32,
    pcm_out: *mut f32,
    max_samples: u32,
    out_samples: *mut u32,
) -> i32 {
    if out_samples.is_null() || (packet_size > 0 && packet.is_null()) {
        return E_INVALIDARG;
    }
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(c) = st.contexts.get_mut(&ctx) else {
        return E_INVALIDARG;
    };
    let n = (max_samples as usize).min(960 * c.channels as usize);
    if !pcm_out.is_null() {
        for i in 0..n {
            *pcm_out.add(i) = 0.0;
        }
    }
    *out_samples = (n / c.channels as usize) as u32;
    c.position_samples = c.position_samples.saturating_add(u64::from(*out_samples));
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalCreateSrcContext(out_ctx: *mut u64) -> i32 {
    if out_ctx.is_null() {
        return E_POINTER;
    }
    *out_ctx = alloc_ctx(3, 48_000, 1, 1024);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalDestroySrcContext(ctx: u64) -> i32 {
    AcpHalDestroyXmaContext(ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalProcessSrc(
    ctx: u64,
    input: *const f32,
    in_frames: u32,
    output: *mut f32,
    out_frames: u32,
) -> i32 {
    if input.is_null() || output.is_null() || in_frames == 0 || out_frames == 0 {
        return E_INVALIDARG;
    }
    if !(in_frames as usize)
        .checked_mul(core::mem::size_of::<f32>())
        .is_some_and(|b| b <= isize::MAX as usize)
        || !(out_frames as usize)
            .checked_mul(core::mem::size_of::<f32>())
            .is_some_and(|b| b <= isize::MAX as usize)
    {
        return E_INVALIDARG;
    }
    if !state()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contexts
        .contains_key(&ctx)
    {
        return E_INVALIDARG;
    }
    // Snapshot input before creating the mutable output slice so overlapping/in-place buffers are safe.
    let src = std::slice::from_raw_parts(input, in_frames as usize).to_vec();
    let dst = std::slice::from_raw_parts_mut(output, out_frames as usize);
    if in_frames == 1 {
        dst.fill(src[0]);
        return S_OK;
    }
    if out_frames == 1 {
        dst[0] = src[0];
        return S_OK;
    }
    let scale = (in_frames - 1) as f32 / (out_frames - 1) as f32;
    for (i, slot) in dst.iter_mut().enumerate() {
        let pos = (i as f32) * scale;
        let lo = (pos.floor() as usize).min(src.len() - 1);
        let hi = (lo + 1).min(src.len() - 1);
        let frac = pos - (lo as f32);
        *slot = src[lo] * (1.0 - frac) + src[hi] * frac;
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalCreateEqContext(out_ctx: *mut u64) -> i32 {
    if out_ctx.is_null() {
        return E_POINTER;
    }
    *out_ctx = alloc_ctx(4, 48_000, 2, 1024);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalDestroyEqContext(ctx: u64) -> i32 {
    AcpHalDestroyXmaContext(ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalCreateMixerContext(out_ctx: *mut u64) -> i32 {
    if out_ctx.is_null() {
        return E_POINTER;
    }
    *out_ctx = alloc_ctx(5, 48_000, 2, 2048);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalDestroyMixerContext(ctx: u64) -> i32 {
    AcpHalDestroyXmaContext(ctx)
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalSetMixerGain(ctx: u64, gain: f32) -> i32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(c) = st.contexts.get_mut(&ctx) else {
        return E_INVALIDARG;
    };
    c.gain = gain;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalMixBuffers(
    ctx: u64,
    in_a: *const f32,
    in_b: *const f32,
    out: *mut f32,
    count: u32,
) -> i32 {
    if in_a.is_null() || in_b.is_null() || out.is_null() {
        return E_INVALIDARG;
    }
    let gain = {
        let st = state().lock().unwrap_or_else(PoisonError::into_inner);
        let Some(c) = st.contexts.get(&ctx) else {
            return E_INVALIDARG;
        };
        c.gain
    };
    for i in 0..count as usize {
        *out.add(i) = (*in_a.add(i) + *in_b.add(i)) * gain;
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalConnectNodes(src_ctx: u64, dst_ctx: u64) -> i32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    if !st.contexts.contains_key(&dst_ctx) {
        return E_INVALIDARG;
    }
    let Some(src) = st.contexts.get_mut(&src_ctx) else {
        return E_INVALIDARG;
    };
    if !src.connected_to.contains(&dst_ctx) {
        src.connected_to.push(dst_ctx);
    }
    let _ = (src.kind, src.sample_rate);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalDisconnectNodes(src_ctx: u64, dst_ctx: u64) -> i32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    let Some(src) = st.contexts.get_mut(&src_ctx) else {
        return E_INVALIDARG;
    };
    src.connected_to.retain(|&id| id != dst_ctx);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalSubmitCommands(count: u32) -> i32 {
    let mut st = state().lock().unwrap_or_else(PoisonError::into_inner);
    st.submitted_commands = st.submitted_commands.saturating_add(u64::from(count));
    st.completed_commands = st.completed_commands.saturating_add(u64::from(count));
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalQueryQueueStatus(
    out_submitted: *mut u64,
    out_completed: *mut u64,
) -> i32 {
    if out_submitted.is_null() || out_completed.is_null() {
        return E_POINTER;
    }
    let st = state().lock().unwrap_or_else(PoisonError::into_inner);
    *out_submitted = st.submitted_commands;
    *out_completed = st.completed_commands;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalWaitForApuInterrupt(_timeout_ms: u32) -> i32 {
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn AcpHalGetApuStatus(out_active: *mut u32) -> i32 {
    if out_active.is_null() {
        return E_POINTER;
    }
    *out_active = u32::from(
        state()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .initialized,
    );
    S_OK
}
