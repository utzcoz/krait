// SPDX-License-Identifier: GPL-3.0-only
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread::{self, JoinHandle};

use krait_abi::{
    KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_NOT_SUPPORTED,
    KRAIT_STATUS_SUCCESS,
};

use crate::abi::{
    KraitAudioBuffer, KraitWaveFormatEx, KraitXAudio2Handle, KraitXAudio2VoiceHandle,
    KraitXapoDesc, KRAIT_WAVE_FORMAT_IEEE_FLOAT, KRAIT_WAVE_FORMAT_PCM,
    KRAIT_WAVE_FORMAT_XBOX_OPUS, KRAIT_WAVE_FORMAT_XMA2, KRAIT_XAPO_CUSTOM, KRAIT_XAPO_GAIN,
    KRAIT_XAPO_REVERB, KRAIT_XAPO_VOLUME_METER,
};
use crate::decoders::{DecodedPcm, XboxOpusDecoder, Xma2Decoder};
use crate::dsp::downmix_frame_to_stereo;
use crate::output_sink::{AudioSinkBackend, LinuxAudioSink};

fn lock_unpoisoned<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn voice_registry() -> &'static Mutex<HashMap<usize, Weak<XAudio2Engine>>> {
    static REG: OnceLock<Mutex<HashMap<usize, Weak<XAudio2Engine>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

fn register_voice_owner(voice_key: usize, engine: &Arc<XAudio2Engine>) {
    lock_unpoisoned(voice_registry()).insert(voice_key, Arc::downgrade(engine));
}

fn unregister_voice_owner(voice_key: usize) {
    lock_unpoisoned(voice_registry()).remove(&voice_key);
}

fn lookup_voice(
    handle: KraitXAudio2VoiceHandle,
) -> Option<(Arc<XAudio2Engine>, Arc<XAudio2Voice>)> {
    if handle.is_null() {
        return None;
    }
    let key = handle as usize;
    let eng_weak = lock_unpoisoned(voice_registry()).get(&key).cloned()?;
    let eng = eng_weak.upgrade()?;
    let voice = lock_unpoisoned(&eng.state).live_voices.get(&key).cloned()?;
    Some((eng, voice))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VoiceKind {
    Mastering,
    Submix,
    Source,
}

struct SubmittedBuffer {
    pcm: Vec<f32>,
    total_frames: u64,
    cursor_frame: u64,
    loop_begin: u64,
    loop_end: u64,
    loops_remaining: u32,
    infinite_loop: bool,
    resample_frac: f64,
}

struct VoiceDecoders {
    xma2: Option<Xma2Decoder>,
    opus: Option<XboxOpusDecoder>,
}

struct VoiceMutableState {
    volume: f32,
    running: bool,
    output_voice: Option<usize>,
    buffers: VecDeque<SubmittedBuffer>,
    effects: Vec<KraitXapoDesc>,
    reverb_buf_l: Vec<f32>,
    reverb_buf_r: Vec<f32>,
    reverb_pos_l: usize,
    reverb_pos_r: usize,
    last_rms_l: f32,
    last_rms_r: f32,
}

struct XAudio2Voice {
    kind: VoiceKind,
    format_tag: u16,
    channels: u32,
    sample_rate: u32,
    bits_per_sample: u16,
    decoders: Mutex<VoiceDecoders>,
    state: Mutex<VoiceMutableState>,
}

struct AsyncDecodeTask {
    voice: Arc<XAudio2Voice>,
    bytes: Vec<u8>,
    play_begin: u32,
    play_length: u32,
    loop_begin: u32,
    loop_length: u32,
    loop_count: u32,
}

struct EngineState {
    master_channels: u32,
    master_sample_rate: u32,
    master_voice: Option<usize>,
    submix_voices: Vec<usize>,
    source_voices: Vec<usize>,
    live_voices: HashMap<usize, Arc<XAudio2Voice>>,
    sink: Option<LinuxAudioSink>,
}

struct DecodeQueueState {
    queue: VecDeque<AsyncDecodeTask>,
    inflight: usize,
    stop: bool,
}

struct DecodeWorkerShared {
    mu: Mutex<DecodeQueueState>,
    work_cv: Condvar,
    done_cv: Condvar,
}

struct XAudio2Engine {
    state: Mutex<EngineState>,
    decode: Arc<DecodeWorkerShared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl XAudio2Engine {
    fn new() -> Arc<Self> {
        let decode = Arc::new(DecodeWorkerShared {
            mu: Mutex::new(DecodeQueueState {
                queue: VecDeque::new(),
                inflight: 0,
                stop: false,
            }),
            work_cv: Condvar::new(),
            done_cv: Condvar::new(),
        });
        let auto_sink = if std::env::var("KRAIT_AUDIO_OUTPUT").as_deref() == Ok("1") {
            Some(LinuxAudioSink::open(48_000, 2))
        } else {
            None
        };
        let engine = Arc::new(Self {
            state: Mutex::new(EngineState {
                master_channels: 2,
                master_sample_rate: 48_000,
                master_voice: None,
                submix_voices: Vec::new(),
                source_voices: Vec::new(),
                live_voices: HashMap::new(),
                sink: auto_sink,
            }),
            decode: Arc::clone(&decode),
            worker: Mutex::new(None),
        });
        let engine_weak = Arc::downgrade(&engine);
        let worker_decode = Arc::clone(&decode);
        let handle = thread::spawn(move || worker_loop(engine_weak, worker_decode));
        *lock_unpoisoned(&engine.worker) = Some(handle);
        engine
    }

    fn flush_async_decode(&self) {
        let mut guard = lock_unpoisoned(&self.decode.mu);
        while guard.inflight > 0 {
            guard = self
                .decode
                .done_cv
                .wait(guard)
                .unwrap_or_else(|e| e.into_inner());
        }
    }

    fn shutdown(&self) {
        {
            let mut guard = lock_unpoisoned(&self.decode.mu);
            guard.stop = true;
            self.decode.work_cv.notify_all();
        }
        let handle = lock_unpoisoned(&self.worker).take();
        if let Some(h) = handle {
            let _ = h.join();
        }
        let keys: Vec<usize> = {
            let mut st = lock_unpoisoned(&self.state);
            let k: Vec<usize> = st.live_voices.keys().copied().collect();
            st.live_voices.clear();
            st.source_voices.clear();
            st.submix_voices.clear();
            st.master_voice = None;
            k
        };
        if !keys.is_empty() {
            let mut reg = lock_unpoisoned(voice_registry());
            for k in keys {
                reg.remove(&k);
            }
        }
    }
}

impl Drop for XAudio2Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker_loop(engine_weak: Weak<XAudio2Engine>, decode: Arc<DecodeWorkerShared>) {
    loop {
        let task = {
            let mut guard = lock_unpoisoned(&decode.mu);
            while !guard.stop && guard.queue.is_empty() {
                guard = decode
                    .work_cv
                    .wait(guard)
                    .unwrap_or_else(|e| e.into_inner());
            }
            if guard.stop && guard.queue.is_empty() {
                return;
            }
            guard.queue.pop_front()
        };

        if let Some(task) = task {
            if let Some(engine) = engine_weak.upgrade() {
                let key = Arc::as_ptr(&task.voice) as usize;
                let alive = lock_unpoisoned(&engine.state)
                    .live_voices
                    .contains_key(&key);
                if alive {
                    let _ = decode_and_append_buffer(
                        &engine,
                        &task.voice,
                        &task.bytes,
                        task.play_begin,
                        task.play_length,
                        task.loop_begin,
                        task.loop_length,
                        task.loop_count,
                    );
                }
            }
            let mut guard = lock_unpoisoned(&decode.mu);
            guard.inflight = guard.inflight.saturating_sub(1);
            if guard.inflight == 0 {
                decode.done_cv.notify_all();
            }
        }
    }
}

fn adapt_channel_stride(src: Vec<f32>, src_ch: u32, dst_ch: u32) -> Vec<f32> {
    if src_ch == dst_ch || src_ch == 0 || dst_ch == 0 {
        return src;
    }
    let sc = src_ch as usize;
    let dc = dst_ch as usize;
    let frames = src.len() / sc;
    let mut out = vec![0.0f32; frames * dc];
    for f in 0..frames {
        if sc == 1 {
            let s = src[f];
            for c in 0..dc {
                out[f * dc + c] = s;
            }
        } else {
            let copy_ch = sc.min(dc);
            for c in 0..copy_ch {
                out[f * dc + c] = src[f * sc + c];
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn decode_and_append_buffer(
    engine: &Arc<XAudio2Engine>,
    voice: &Arc<XAudio2Voice>,
    data: &[u8],
    play_begin: u32,
    play_length: u32,
    loop_begin: u32,
    loop_length: u32,
    loop_count: u32,
) -> i32 {
    if data.is_empty() || voice.channels == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }

    let raw_pcm = match voice.format_tag {
        KRAIT_WAVE_FORMAT_PCM => {
            if voice.bits_per_sample != 16 {
                return KRAIT_STATUS_NOT_SUPPORTED;
            }
            let n = data.len() / 2;
            let mut pcm = Vec::with_capacity(n);
            for chunk in data.as_chunks::<2>().0 {
                let sample = i16::from_le_bytes(*chunk);
                pcm.push((sample as f32) / 32768.0);
            }
            pcm
        }
        KRAIT_WAVE_FORMAT_IEEE_FLOAT => {
            if voice.bits_per_sample != 32 {
                return KRAIT_STATUS_NOT_SUPPORTED;
            }
            let n = data.len() / 4;
            let mut pcm = Vec::with_capacity(n);
            for chunk in data.as_chunks::<4>().0 {
                pcm.push(f32::from_le_bytes(*chunk));
            }
            pcm
        }
        KRAIT_WAVE_FORMAT_XMA2 => {
            let mut dec = lock_unpoisoned(&voice.decoders);
            let Some(xma2) = dec.xma2.as_mut() else {
                return KRAIT_STATUS_NOT_SUPPORTED;
            };
            let mut decoded = DecodedPcm::default();
            if !xma2.decode_packet(data, &mut decoded) || decoded.channels == 0 {
                return KRAIT_STATUS_INVALID_PARAMETER;
            }
            adapt_channel_stride(decoded.samples, decoded.channels, voice.channels)
        }
        KRAIT_WAVE_FORMAT_XBOX_OPUS => {
            let mut dec = lock_unpoisoned(&voice.decoders);
            let Some(opus) = dec.opus.as_mut() else {
                return KRAIT_STATUS_NOT_SUPPORTED;
            };
            let mut decoded = DecodedPcm::default();
            if !opus.decode_framed_stream(data, &mut decoded) || decoded.channels == 0 {
                return KRAIT_STATUS_INVALID_PARAMETER;
            }
            adapt_channel_stride(decoded.samples, decoded.channels, voice.channels)
        }
        _ => return KRAIT_STATUS_NOT_SUPPORTED,
    };

    let ch = voice.channels as usize;
    let total_frames = (raw_pcm.len() / ch) as u64;
    let play_begin_u64 = play_begin as u64;
    if play_begin_u64 >= total_frames {
        return KRAIT_STATUS_SUCCESS;
    }
    let play_end = if play_length > 0 {
        total_frames.min(play_begin_u64.saturating_add(play_length as u64))
    } else {
        total_frames
    };
    if play_end <= play_begin_u64 {
        return KRAIT_STATUS_SUCCESS;
    }

    let start_idx = (play_begin_u64 as usize) * ch;
    let end_idx = (play_end as usize) * ch;
    let mut sb = SubmittedBuffer {
        pcm: raw_pcm[start_idx..end_idx].to_vec(),
        total_frames: play_end - play_begin_u64,
        cursor_frame: 0,
        loop_begin: 0,
        loop_end: 0,
        loops_remaining: 0,
        infinite_loop: false,
        resample_frac: 0.0,
    };

    let loop_begin_u64 = loop_begin as u64;
    if loop_count > 0 && loop_length > 0 && loop_begin_u64 < total_frames {
        let raw_loop_end = total_frames.min(loop_begin_u64.saturating_add(loop_length as u64));
        let eff_loop_begin = loop_begin_u64.max(play_begin_u64);
        let eff_loop_end = raw_loop_end.min(play_end);
        if eff_loop_begin < eff_loop_end {
            sb.loop_begin = eff_loop_begin - play_begin_u64;
            sb.loop_end = eff_loop_end - play_begin_u64;
            sb.infinite_loop = loop_count == 255 || loop_count == u32::MAX;
            sb.loops_remaining = if sb.infinite_loop { 0 } else { loop_count };
        }
    }

    let key = Arc::as_ptr(voice) as usize;
    if !lock_unpoisoned(&engine.state)
        .live_voices
        .contains_key(&key)
    {
        return KRAIT_STATUS_NOT_FOUND;
    }
    lock_unpoisoned(&voice.state).buffers.push_back(sb);
    KRAIT_STATUS_SUCCESS
}

fn apply_effect_chain(voice: &Arc<XAudio2Voice>, stereo: &mut [f32], frames: u64) {
    if stereo.is_empty() || frames == 0 {
        return;
    }
    let fx_snapshot = lock_unpoisoned(&voice.state).effects.clone();
    let sample_count = (frames as usize) * 2;
    for fx in fx_snapshot {
        if fx.enabled == 0 {
            continue;
        }
        match fx.kind {
            KRAIT_XAPO_GAIN => {
                let g = if fx.param0.is_finite() {
                    fx.param0
                } else {
                    1.0
                };
                for s in &mut stereo[..sample_count] {
                    let v = if s.is_finite() { *s * g } else { 0.0 };
                    *s = if v.is_finite() { v } else { 0.0 };
                }
            }
            KRAIT_XAPO_REVERB => {
                let p0 = if fx.param0.is_finite() && fx.param0 > 0.0 {
                    fx.param0
                } else {
                    0.25
                };
                let p1 = if fx.param1.is_finite() && fx.param1 > 0.0 {
                    fx.param1
                } else {
                    0.45
                };
                let wet = p0.clamp(0.0, 1.0);
                let fb = p1.clamp(0.0, 0.9);
                let mut vst = lock_unpoisoned(&voice.state);
                for f in 0..(frames as usize) {
                    let in_l = if stereo[f * 2].is_finite() {
                        stereo[f * 2]
                    } else {
                        0.0
                    };
                    let in_r = if stereo[f * 2 + 1].is_finite() {
                        stereo[f * 2 + 1]
                    } else {
                        0.0
                    };
                    let pos_l = vst.reverb_pos_l;
                    let pos_r = vst.reverb_pos_r;
                    let d_l = if vst.reverb_buf_l[pos_l].is_finite() {
                        vst.reverb_buf_l[pos_l]
                    } else {
                        0.0
                    };
                    let d_r = if vst.reverb_buf_r[pos_r].is_finite() {
                        vst.reverb_buf_r[pos_r]
                    } else {
                        0.0
                    };
                    let next_l = in_l + d_l * fb;
                    let next_r = in_r + d_r * fb;
                    vst.reverb_buf_l[pos_l] = if next_l.is_finite() { next_l } else { 0.0 };
                    vst.reverb_buf_r[pos_r] = if next_r.is_finite() { next_r } else { 0.0 };
                    vst.reverb_pos_l = (pos_l + 1) % vst.reverb_buf_l.len();
                    vst.reverb_pos_r = (pos_r + 1) % vst.reverb_buf_r.len();
                    stereo[f * 2] = in_l * (1.0 - wet) + d_l * wet;
                    stereo[f * 2 + 1] = in_r * (1.0 - wet) + d_r * wet;
                }
            }
            KRAIT_XAPO_VOLUME_METER => {
                let mut sum_l = 0.0f64;
                let mut sum_r = 0.0f64;
                for f in 0..(frames as usize) {
                    let l = if stereo[f * 2].is_finite() {
                        stereo[f * 2] as f64
                    } else {
                        0.0
                    };
                    let r = if stereo[f * 2 + 1].is_finite() {
                        stereo[f * 2 + 1] as f64
                    } else {
                        0.0
                    };
                    sum_l += l * l;
                    sum_r += r * r;
                }
                let mut vst = lock_unpoisoned(&voice.state);
                vst.last_rms_l = (sum_l / (frames as f64)).sqrt() as f32;
                vst.last_rms_r = (sum_r / (frames as f64)).sqrt() as f32;
            }
            KRAIT_XAPO_CUSTOM => {
                // Invoked without holding either engine or voice locks to allow re-entrant calls.
                if let Some(cb) = fx.custom_cb {
                    unsafe {
                        cb(fx.custom_ctx, stereo.as_mut_ptr(), frames);
                    }
                }
            }
            _ => {}
        }
    }
}

fn new_voice_state() -> VoiceMutableState {
    VoiceMutableState {
        volume: 1.0,
        running: false,
        output_voice: None,
        buffers: VecDeque::new(),
        effects: Vec::new(),
        reverb_buf_l: vec![0.0f32; 1024],
        reverb_buf_r: vec![0.0f32; 1337],
        reverb_pos_l: 0,
        reverb_pos_r: 0,
        last_rms_l: 0.0,
        last_rms_r: 0.0,
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2Create(
    out_engine: *mut KraitXAudio2Handle,
    _flags: u32,
) -> i32 {
    if out_engine.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let engine = XAudio2Engine::new();
    *out_engine = Arc::into_raw(engine) as KraitXAudio2Handle;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2Release(engine: KraitXAudio2Handle) {
    if engine.is_null() {
        return;
    }
    let eng = Arc::from_raw(engine.cast::<XAudio2Engine>());
    eng.shutdown();
    drop(eng);
}

unsafe fn borrow_engine(handle: KraitXAudio2Handle) -> Option<Arc<XAudio2Engine>> {
    if handle.is_null() {
        return None;
    }
    let ptr = handle.cast::<XAudio2Engine>();
    Arc::increment_strong_count(ptr);
    Some(Arc::from_raw(ptr))
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2CreateMasteringVoice(
    engine: KraitXAudio2Handle,
    input_channels: u32,
    sample_rate: u32,
    out_voice: *mut KraitXAudio2VoiceHandle,
) -> i32 {
    if out_voice.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(eng) = borrow_engine(engine) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let channels = if input_channels > 0 {
        input_channels
    } else {
        2
    };
    let rate = if sample_rate > 0 { sample_rate } else { 48_000 };
    let voice = Arc::new(XAudio2Voice {
        kind: VoiceKind::Mastering,
        format_tag: KRAIT_WAVE_FORMAT_IEEE_FLOAT,
        channels,
        sample_rate: rate,
        bits_per_sample: 32,
        decoders: Mutex::new(VoiceDecoders {
            xma2: None,
            opus: None,
        }),
        state: Mutex::new(new_voice_state()),
    });
    let key = Arc::as_ptr(&voice) as usize;
    register_voice_owner(key, &eng);
    {
        let mut st = lock_unpoisoned(&eng.state);
        st.master_channels = channels;
        st.master_sample_rate = rate;
        st.master_voice = Some(key);
        st.live_voices.insert(key, voice);
    }
    *out_voice = key as KraitXAudio2VoiceHandle;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2CreateSubmixVoice(
    engine: KraitXAudio2Handle,
    input_channels: u32,
    sample_rate: u32,
    out_voice: *mut KraitXAudio2VoiceHandle,
) -> i32 {
    if out_voice.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(eng) = borrow_engine(engine) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let channels = if input_channels > 0 {
        input_channels
    } else {
        2
    };
    let rate = if sample_rate > 0 { sample_rate } else { 48_000 };
    let voice = Arc::new(XAudio2Voice {
        kind: VoiceKind::Submix,
        format_tag: KRAIT_WAVE_FORMAT_IEEE_FLOAT,
        channels,
        sample_rate: rate,
        bits_per_sample: 32,
        decoders: Mutex::new(VoiceDecoders {
            xma2: None,
            opus: None,
        }),
        state: Mutex::new(new_voice_state()),
    });
    let key = Arc::as_ptr(&voice) as usize;
    register_voice_owner(key, &eng);
    {
        let mut st = lock_unpoisoned(&eng.state);
        st.submix_voices.push(key);
        st.live_voices.insert(key, voice);
    }
    *out_voice = key as KraitXAudio2VoiceHandle;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2CreateSourceVoice(
    engine: KraitXAudio2Handle,
    format: *const KraitWaveFormatEx,
    extradata: *const u8,
    extradata_size: u32,
    out_voice: *mut KraitXAudio2VoiceHandle,
) -> i32 {
    if format.is_null() || out_voice.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(eng) = borrow_engine(engine) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let fmt = format.read_unaligned();
    let format_tag = fmt.format_tag;
    let channels = fmt.channels as u32;
    let sample_rate = fmt.samples_per_sec;
    let block_align = fmt.block_align as u32;
    let bits_per_sample = fmt.bits_per_sample;

    if channels == 0 || sample_rate == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }

    let mut xma2_dec = None;
    let mut opus_dec = None;
    match format_tag {
        KRAIT_WAVE_FORMAT_XMA2 => {
            let mut dec = Xma2Decoder::new();
            let extra = if !extradata.is_null() && extradata_size > 0 {
                Some(std::slice::from_raw_parts(
                    extradata,
                    extradata_size as usize,
                ))
            } else {
                None
            };
            if !dec.initialize(sample_rate, channels, block_align, extra) {
                return KRAIT_STATUS_NOT_SUPPORTED;
            }
            xma2_dec = Some(dec);
        }
        KRAIT_WAVE_FORMAT_XBOX_OPUS => {
            let mut dec = XboxOpusDecoder::new();
            if !dec.initialize(sample_rate, channels) {
                return KRAIT_STATUS_NOT_SUPPORTED;
            }
            opus_dec = Some(dec);
        }
        KRAIT_WAVE_FORMAT_PCM => {
            if bits_per_sample != 16 {
                return KRAIT_STATUS_NOT_SUPPORTED;
            }
        }
        KRAIT_WAVE_FORMAT_IEEE_FLOAT => {
            if bits_per_sample != 32 {
                return KRAIT_STATUS_NOT_SUPPORTED;
            }
        }
        _ => return KRAIT_STATUS_NOT_SUPPORTED,
    }

    let voice = Arc::new(XAudio2Voice {
        kind: VoiceKind::Source,
        format_tag,
        channels,
        sample_rate,
        bits_per_sample,
        decoders: Mutex::new(VoiceDecoders {
            xma2: xma2_dec,
            opus: opus_dec,
        }),
        state: Mutex::new(new_voice_state()),
    });
    let key = Arc::as_ptr(&voice) as usize;
    register_voice_owner(key, &eng);
    {
        let mut st = lock_unpoisoned(&eng.state);
        st.source_voices.push(key);
        st.live_voices.insert(key, voice);
    }
    *out_voice = key as KraitXAudio2VoiceHandle;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2DestroyVoice(voice: KraitXAudio2VoiceHandle) {
    let Some((eng, v)) = lookup_voice(voice) else {
        return;
    };
    let key = voice as usize;
    unregister_voice_owner(key);

    let to_clear_outputs: Vec<Arc<XAudio2Voice>> = {
        let mut st = lock_unpoisoned(&eng.state);
        if st.live_voices.remove(&key).is_none() {
            return;
        }
        match v.kind {
            VoiceKind::Source => {
                st.source_voices.retain(|&k| k != key);
                Vec::new()
            }
            VoiceKind::Submix => {
                st.submix_voices.retain(|&k| k != key);
                st.source_voices
                    .iter()
                    .chain(st.submix_voices.iter())
                    .filter_map(|k| st.live_voices.get(k).cloned())
                    .collect()
            }
            VoiceKind::Mastering => {
                if st.master_voice == Some(key) {
                    st.master_voice = None;
                }
                Vec::new()
            }
        }
    };

    for other in to_clear_outputs {
        let mut ost = lock_unpoisoned(&other.state);
        if ost.output_voice == Some(key) {
            ost.output_voice = None;
        }
    }
    drop(v);
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2SubmitSourceBuffer(
    voice: KraitXAudio2VoiceHandle,
    buffer: *const KraitAudioBuffer,
) -> i32 {
    if buffer.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let buf = &*buffer;
    if buf.audio_data.is_null() || buf.audio_bytes == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some((eng, v)) = lookup_voice(voice) else {
        return if voice.is_null() {
            KRAIT_STATUS_INVALID_PARAMETER
        } else {
            KRAIT_STATUS_NOT_FOUND
        };
    };
    let bytes = std::slice::from_raw_parts(buf.audio_data, buf.audio_bytes as usize);
    decode_and_append_buffer(
        &eng,
        &v,
        bytes,
        buf.play_begin,
        buf.play_length,
        buf.loop_begin,
        buf.loop_length,
        buf.loop_count,
    )
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2SubmitSourceBufferAsync(
    voice: KraitXAudio2VoiceHandle,
    buffer: *const KraitAudioBuffer,
) -> i32 {
    if buffer.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let buf = &*buffer;
    if buf.audio_data.is_null() || buf.audio_bytes == 0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some((eng, v)) = lookup_voice(voice) else {
        return if voice.is_null() {
            KRAIT_STATUS_INVALID_PARAMETER
        } else {
            KRAIT_STATUS_NOT_FOUND
        };
    };
    let bytes = std::slice::from_raw_parts(buf.audio_data, buf.audio_bytes as usize).to_vec();
    let task = AsyncDecodeTask {
        voice: v,
        bytes,
        play_begin: buf.play_begin,
        play_length: buf.play_length,
        loop_begin: buf.loop_begin,
        loop_length: buf.loop_length,
        loop_count: buf.loop_count,
    };
    {
        let mut guard = lock_unpoisoned(&eng.decode.mu);
        guard.queue.push_back(task);
        guard.inflight += 1;
        eng.decode.work_cv.notify_one();
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2FlushAsyncDecode(engine: KraitXAudio2Handle) -> i32 {
    let Some(eng) = borrow_engine(engine) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    eng.flush_async_decode();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2SetOutputVoice(
    voice: KraitXAudio2VoiceHandle,
    target_voice: KraitXAudio2VoiceHandle,
) -> i32 {
    let Some((eng, v)) = lookup_voice(voice) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let target_key = if target_voice.is_null() {
        None
    } else {
        let tk = target_voice as usize;
        let vk = voice as usize;
        if tk == vk || !lock_unpoisoned(&eng.state).live_voices.contains_key(&tk) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        Some(tk)
    };
    lock_unpoisoned(&v.state).output_voice = target_key;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2SetEffectChain(
    voice: KraitXAudio2VoiceHandle,
    effects: *const KraitXapoDesc,
    effect_count: u32,
) -> i32 {
    if effect_count > 0 && effects.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some((_eng, v)) = lookup_voice(voice) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut vst = lock_unpoisoned(&v.state);
    vst.effects.clear();
    if effect_count > 0 {
        let slice = std::slice::from_raw_parts(effects, effect_count as usize);
        vst.effects.extend_from_slice(slice);
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2GetLastVolumeMeterRms(
    voice: KraitXAudio2VoiceHandle,
    out_left_rms: *mut f32,
    out_right_rms: *mut f32,
) -> i32 {
    if out_left_rms.is_null() || out_right_rms.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some((_eng, v)) = lookup_voice(voice) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let vst = lock_unpoisoned(&v.state);
    *out_left_rms = vst.last_rms_l;
    *out_right_rms = vst.last_rms_r;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2StartVoice(voice: KraitXAudio2VoiceHandle) -> i32 {
    let Some((_eng, v)) = lookup_voice(voice) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    lock_unpoisoned(&v.state).running = true;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2StopVoice(voice: KraitXAudio2VoiceHandle) -> i32 {
    let Some((_eng, v)) = lookup_voice(voice) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    lock_unpoisoned(&v.state).running = false;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2SetVoiceVolume(
    voice: KraitXAudio2VoiceHandle,
    volume: f32,
) -> i32 {
    if !volume.is_finite() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some((_eng, v)) = lookup_voice(voice) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    lock_unpoisoned(&v.state).volume = volume;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2RenderFrames(
    engine: KraitXAudio2Handle,
    out_stereo_pcm: *mut f32,
    max_frames: u64,
) -> u64 {
    if out_stereo_pcm.is_null() || max_frames == 0 {
        return 0;
    }
    let Some(sample_count) = usize::try_from(max_frames)
        .ok()
        .and_then(|f| f.checked_mul(2))
        .filter(|s| *s <= (isize::MAX as usize) / core::mem::size_of::<f32>())
    else {
        return 0;
    };
    let Some(eng) = borrow_engine(engine) else {
        return 0;
    };
    let out = std::slice::from_raw_parts_mut(out_stereo_pcm, sample_count);
    out.fill(0.0);

    let (master_rate, sources, submixes, master) = {
        let st = lock_unpoisoned(&eng.state);
        let rate = if st.master_sample_rate > 0 {
            st.master_sample_rate
        } else {
            48_000
        };
        let srcs: Vec<(usize, Arc<XAudio2Voice>)> = st
            .source_voices
            .iter()
            .filter_map(|&k| st.live_voices.get(&k).map(|v| (k, Arc::clone(v))))
            .collect();
        let sms: Vec<(usize, Arc<XAudio2Voice>)> = st
            .submix_voices
            .iter()
            .filter_map(|&k| st.live_voices.get(&k).map(|v| (k, Arc::clone(v))))
            .collect();
        let mst = st
            .master_voice
            .and_then(|k| st.live_voices.get(&k).cloned());
        (rate, srcs, sms, mst)
    };

    let mut submix_bufs: HashMap<usize, Vec<f32>> = HashMap::new();
    let mut submix_frames: HashMap<usize, u64> = HashMap::new();
    let mut tmp: Vec<f32> = Vec::new();
    let mut mixed = 0u64;

    for (src_key, v) in sources {
        if !lock_unpoisoned(&eng.state)
            .live_voices
            .contains_key(&src_key)
            || v.channels == 0
        {
            continue;
        }
        let rate_ratio = if v.sample_rate > 0 && v.sample_rate != master_rate {
            (v.sample_rate as f64) / (master_rate as f64)
        } else {
            1.0
        };

        let (out_f, output_voice_key) = {
            let mut vst = lock_unpoisoned(&v.state);
            if !vst.running || vst.buffers.is_empty() {
                continue;
            }
            if tmp.len() < sample_count {
                tmp.resize(sample_count, 0.0);
            }
            let vol = vst.volume;
            let ch = v.channels as usize;
            let mut produced = 0u64;
            while produced < max_frames {
                let Some(buf) = vst.buffers.front_mut() else {
                    break;
                };
                let looping =
                    buf.loop_end > buf.loop_begin && (buf.infinite_loop || buf.loops_remaining > 0);
                let active_end = if looping {
                    buf.loop_end
                } else {
                    buf.total_frames
                };
                if buf.cursor_frame >= active_end {
                    if looping {
                        if !buf.infinite_loop {
                            buf.loops_remaining -= 1;
                        }
                        buf.cursor_frame = buf.loop_begin;
                        continue;
                    }
                    vst.buffers.pop_front();
                    continue;
                }

                if rate_ratio == 1.0 {
                    let take = (max_frames - produced).min(active_end - buf.cursor_frame);
                    for f in 0..take {
                        let start = ((buf.cursor_frame + f) as usize) * ch;
                        let (l, r) =
                            downmix_frame_to_stereo(&buf.pcm[start..start + ch], v.channels);
                        let dst = ((produced + f) as usize) * 2;
                        tmp[dst] = l * vol;
                        tmp[dst + 1] = r * vol;
                    }
                    buf.cursor_frame += take;
                    produced += take;
                } else {
                    let i0 = buf.cursor_frame;
                    let i1 = if i0 + 1 < active_end { i0 + 1 } else { i0 };
                    let s0 = (i0 as usize) * ch;
                    let s1 = (i1 as usize) * ch;
                    let (l0, r0) = downmix_frame_to_stereo(&buf.pcm[s0..s0 + ch], v.channels);
                    let (l1, r1) = downmix_frame_to_stereo(&buf.pcm[s1..s1 + ch], v.channels);
                    let frac = buf.resample_frac as f32;
                    let dst = (produced as usize) * 2;
                    tmp[dst] = (l0 + (l1 - l0) * frac) * vol;
                    tmp[dst + 1] = (r0 + (r1 - r0) * frac) * vol;
                    produced += 1;

                    let next_pos = buf.resample_frac + rate_ratio;
                    let advance = next_pos as u64;
                    buf.resample_frac = next_pos - (advance as f64);
                    buf.cursor_frame = if advance > active_end - buf.cursor_frame {
                        active_end
                    } else {
                        buf.cursor_frame + advance
                    };
                }
            }
            (produced, vst.output_voice)
        };

        if out_f == 0 {
            continue;
        }
        let need = (out_f as usize) * 2;
        apply_effect_chain(&v, &mut tmp[..need], out_f);

        let dst_submix = {
            let st = lock_unpoisoned(&eng.state);
            if st.live_voices.contains_key(&src_key) {
                output_voice_key.filter(|tk| {
                    st.live_voices
                        .get(tk)
                        .is_some_and(|tv| tv.kind == VoiceKind::Submix)
                })
            } else {
                None
            }
        };

        if let Some(sm_key) = dst_submix {
            let sb = submix_bufs.entry(sm_key).or_default();
            if sb.len() < need {
                sb.resize(need, 0.0);
            }
            for i in 0..need {
                sb[i] += tmp[i];
            }
            let entry = submix_frames.entry(sm_key).or_insert(0);
            *entry = (*entry).max(out_f);
        } else {
            for i in 0..need {
                out[i] += tmp[i];
            }
            mixed = mixed.max(out_f);
        }
    }

    for (sm_key, sm) in submixes {
        if !lock_unpoisoned(&eng.state)
            .live_voices
            .contains_key(&sm_key)
        {
            continue;
        }
        let Some(mut sb) = submix_bufs.remove(&sm_key) else {
            continue;
        };
        let frames = submix_frames.get(&sm_key).copied().unwrap_or(0);
        if frames == 0 {
            continue;
        }
        let vol = lock_unpoisoned(&sm.state).volume;
        let need = (frames as usize) * 2;
        for s in &mut sb[..need] {
            *s *= vol;
        }
        apply_effect_chain(&sm, &mut sb, frames);
        for i in 0..need {
            out[i] += sb[i];
        }
        mixed = mixed.max(frames);
    }

    if let Some(mst) = master {
        let mkey = Arc::as_ptr(&mst) as usize;
        if mixed > 0 && lock_unpoisoned(&eng.state).live_voices.contains_key(&mkey) {
            let vol = lock_unpoisoned(&mst.state).volume;
            let need = (mixed as usize) * 2;
            for s in &mut out[..need] {
                *s *= vol;
            }
            apply_effect_chain(&mst, out, mixed);
        }
    }

    if mixed > 0 {
        let mut st = lock_unpoisoned(&eng.state);
        if let Some(sink) = st.sink.as_mut() {
            let need = (mixed as usize) * 2;
            let _ = sink.write_interleaved_f32(&out[..need]);
        }
    }

    mixed
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2SetAudioOutputEnabled(
    engine: KraitXAudio2Handle,
    enable: i32,
) -> i32 {
    let Some(eng) = borrow_engine(engine) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut st = lock_unpoisoned(&eng.state);
    if enable != 0 {
        if st.sink.is_none() {
            let rate = if st.master_sample_rate > 0 {
                st.master_sample_rate
            } else {
                48_000
            };
            st.sink = Some(LinuxAudioSink::open(rate, 2));
        }
    } else {
        st.sink = None;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XAudio2GetAudioSinkBackend(engine: KraitXAudio2Handle) -> u32 {
    let Some(eng) = borrow_engine(engine) else {
        return AudioSinkBackend::Null as u32;
    };
    let st = lock_unpoisoned(&eng.state);
    st.sink
        .as_ref()
        .map_or(AudioSinkBackend::Null as u32, |s| s.backend() as u32)
}
