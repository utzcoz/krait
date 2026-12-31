// SPDX-License-Identifier: GPL-3.0-only
//! Optional runtime-loaded Linux audio output sink (PulseAudio / ALSA / Null fallback).

use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CString};
use std::ptr;

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioSinkBackend {
    Null = 0,
    PulseAudio = 1,
    Alsa = 2,
}

#[repr(C)]
struct PaSampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

const PA_STREAM_PLAYBACK: c_int = 1;
const PA_SAMPLE_FLOAT32LE: c_int = 5;

const SND_PCM_STREAM_PLAYBACK: c_int = 0;
const SND_PCM_FORMAT_FLOAT_LE: c_int = 14;
const SND_PCM_ACCESS_RW_INTERLEAVED: c_int = 3;

type PaSimpleNewFn = unsafe extern "C" fn(
    server: *const c_char,
    name: *const c_char,
    dir: c_int,
    dev: *const c_char,
    stream_name: *const c_char,
    ss: *const PaSampleSpec,
    map: *const c_void,
    attr: *const c_void,
    error: *mut c_int,
) -> *mut c_void;
type PaSimpleWriteFn = unsafe extern "C" fn(
    s: *mut c_void,
    data: *const c_void,
    bytes: usize,
    error: *mut c_int,
) -> c_int;
type PaSimpleDrainFn = unsafe extern "C" fn(s: *mut c_void, error: *mut c_int) -> c_int;
type PaSimpleFreeFn = unsafe extern "C" fn(s: *mut c_void);

type SndPcmOpenFn = unsafe extern "C" fn(
    pcm: *mut *mut c_void,
    name: *const c_char,
    stream: c_int,
    mode: c_int,
) -> c_int;
type SndPcmSetParamsFn = unsafe extern "C" fn(
    pcm: *mut c_void,
    format: c_int,
    access: c_int,
    channels: c_uint,
    rate: c_uint,
    soft_resample: c_int,
    latency: c_uint,
) -> c_int;
type SndPcmWriteiFn =
    unsafe extern "C" fn(pcm: *mut c_void, buffer: *const c_void, size: c_ulong) -> isize;
type SndPcmPrepareFn = unsafe extern "C" fn(pcm: *mut c_void) -> c_int;
type SndPcmCloseFn = unsafe extern "C" fn(pcm: *mut c_void) -> c_int;

struct PulseState {
    lib: *mut c_void,
    handle: *mut c_void,
    write: PaSimpleWriteFn,
    drain: PaSimpleDrainFn,
    free: PaSimpleFreeFn,
}

unsafe impl Send for PulseState {}

impl Drop for PulseState {
    fn drop(&mut self) {
        unsafe {
            let mut err = 0;
            let _ = (self.drain)(self.handle, &mut err);
            (self.free)(self.handle);
            libc::dlclose(self.lib);
        }
    }
}

struct AlsaState {
    lib: *mut c_void,
    handle: *mut c_void,
    writei: SndPcmWriteiFn,
    prepare: SndPcmPrepareFn,
    close: SndPcmCloseFn,
}

unsafe impl Send for AlsaState {}

impl Drop for AlsaState {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.close)(self.handle);
            libc::dlclose(self.lib);
        }
    }
}

enum SinkInner {
    Null,
    Pulse(PulseState),
    Alsa(AlsaState),
}

pub struct LinuxAudioSink {
    sample_rate: u32,
    channels: u32,
    frames_written: u64,
    inner: SinkInner,
}

impl LinuxAudioSink {
    pub fn open_null(sample_rate: u32, channels: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            channels: channels.max(1),
            frames_written: 0,
            inner: SinkInner::Null,
        }
    }

    pub fn open(sample_rate: u32, channels: u32) -> Self {
        let rate = sample_rate.max(1);
        let ch = channels.clamp(1, 8);
        let pref = std::env::var("KRAIT_AUDIO_SINK")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if pref == "null" || pref == "none" {
            return Self::open_null(rate, ch);
        }
        if pref != "alsa" {
            if let Some(pa) = try_open_pulse(rate, ch) {
                return Self {
                    sample_rate: rate,
                    channels: ch,
                    frames_written: 0,
                    inner: SinkInner::Pulse(pa),
                };
            }
        }
        if pref != "pulse" {
            if let Some(alsa) = try_open_alsa(rate, ch) {
                return Self {
                    sample_rate: rate,
                    channels: ch,
                    frames_written: 0,
                    inner: SinkInner::Alsa(alsa),
                };
            }
        }
        Self::open_null(rate, ch)
    }

    pub fn backend(&self) -> AudioSinkBackend {
        match self.inner {
            SinkInner::Null => AudioSinkBackend::Null,
            SinkInner::Pulse(_) => AudioSinkBackend::PulseAudio,
            SinkInner::Alsa(_) => AudioSinkBackend::Alsa,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> u32 {
        self.channels
    }

    pub fn frames_written(&self) -> u64 {
        self.frames_written
    }

    pub fn write_interleaved_f32(&mut self, samples: &[f32]) -> Result<usize, String> {
        let ch = self.channels as usize;
        if samples.is_empty() || ch == 0 {
            return Ok(0);
        }
        let frames = samples.len() / ch;
        if frames == 0 {
            return Ok(0);
        }
        let usable = frames * ch;
        match &mut self.inner {
            SinkInner::Null => {
                self.frames_written = self.frames_written.saturating_add(frames as u64);
                Ok(frames)
            }
            SinkInner::Pulse(pa) => {
                let mut err = 0;
                let rc = unsafe {
                    (pa.write)(
                        pa.handle,
                        samples[..usable].as_ptr().cast(),
                        usable * core::mem::size_of::<f32>(),
                        &mut err,
                    )
                };
                if rc < 0 {
                    return Err(format!("PulseAudio pa_simple_write failed (error={err})"));
                }
                self.frames_written = self.frames_written.saturating_add(frames as u64);
                Ok(frames)
            }
            SinkInner::Alsa(alsa) => {
                let mut rc = unsafe {
                    (alsa.writei)(
                        alsa.handle,
                        samples[..usable].as_ptr().cast(),
                        frames as c_ulong,
                    )
                };
                if rc < 0 {
                    unsafe {
                        let _ = (alsa.prepare)(alsa.handle);
                    }
                    rc = unsafe {
                        (alsa.writei)(
                            alsa.handle,
                            samples[..usable].as_ptr().cast(),
                            frames as c_ulong,
                        )
                    };
                }
                if rc < 0 {
                    return Err(format!("ALSA snd_pcm_writei failed (rc={rc})"));
                }
                let written = rc as usize;
                self.frames_written = self.frames_written.saturating_add(written as u64);
                Ok(written)
            }
        }
    }
}

unsafe fn load_sym<T: Copy>(lib: *mut c_void, name: &str) -> Option<T> {
    let cname = CString::new(name).ok()?;
    let ptr = libc::dlsym(lib, cname.as_ptr());
    if ptr.is_null() {
        return None;
    }
    Some(core::mem::transmute_copy(&ptr))
}

fn try_open_pulse(rate: u32, channels: u32) -> Option<PulseState> {
    let soname = CString::new("libpulse-simple.so.0").ok()?;
    let lib = unsafe { libc::dlopen(soname.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    if lib.is_null() {
        return None;
    }
    let (Some(pa_new), Some(pa_write), Some(pa_drain), Some(pa_free)) = (unsafe {
        (
            load_sym::<PaSimpleNewFn>(lib, "pa_simple_new"),
            load_sym::<PaSimpleWriteFn>(lib, "pa_simple_write"),
            load_sym::<PaSimpleDrainFn>(lib, "pa_simple_drain"),
            load_sym::<PaSimpleFreeFn>(lib, "pa_simple_free"),
        )
    }) else {
        unsafe {
            libc::dlclose(lib);
        }
        return None;
    };
    let app_name = CString::new("Krait").ok()?;
    let stream_name = CString::new("XAudio2").ok()?;
    let ss = PaSampleSpec {
        format: PA_SAMPLE_FLOAT32LE,
        rate,
        channels: channels as u8,
    };
    let mut err = 0;
    let handle = unsafe {
        pa_new(
            ptr::null(),
            app_name.as_ptr(),
            PA_STREAM_PLAYBACK,
            ptr::null(),
            stream_name.as_ptr(),
            &ss,
            ptr::null(),
            ptr::null(),
            &mut err,
        )
    };
    if handle.is_null() {
        unsafe {
            libc::dlclose(lib);
        }
        return None;
    }
    Some(PulseState {
        lib,
        handle,
        write: pa_write,
        drain: pa_drain,
        free: pa_free,
    })
}

fn try_open_alsa(rate: u32, channels: u32) -> Option<AlsaState> {
    let soname = CString::new("libasound.so.2").ok()?;
    let lib = unsafe { libc::dlopen(soname.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    if lib.is_null() {
        return None;
    }
    let (Some(open), Some(set_params), Some(writei), Some(prepare), Some(close)) = (unsafe {
        (
            load_sym::<SndPcmOpenFn>(lib, "snd_pcm_open"),
            load_sym::<SndPcmSetParamsFn>(lib, "snd_pcm_set_params"),
            load_sym::<SndPcmWriteiFn>(lib, "snd_pcm_writei"),
            load_sym::<SndPcmPrepareFn>(lib, "snd_pcm_prepare"),
            load_sym::<SndPcmCloseFn>(lib, "snd_pcm_close"),
        )
    }) else {
        unsafe {
            libc::dlclose(lib);
        }
        return None;
    };
    let dev = CString::new("default").ok()?;
    let mut handle: *mut c_void = ptr::null_mut();
    let rc = unsafe { open(&mut handle, dev.as_ptr(), SND_PCM_STREAM_PLAYBACK, 0) };
    if rc < 0 || handle.is_null() {
        unsafe {
            libc::dlclose(lib);
        }
        return None;
    }
    let prc = unsafe {
        set_params(
            handle,
            SND_PCM_FORMAT_FLOAT_LE,
            SND_PCM_ACCESS_RW_INTERLEAVED,
            channels,
            rate,
            1,
            50_000,
        )
    };
    if prc < 0 {
        unsafe {
            let _ = close(handle);
            libc::dlclose(lib);
        }
        return None;
    }
    Some(AlsaState {
        lib,
        handle,
        writei,
        prepare,
        close,
    })
}
