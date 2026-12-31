// SPDX-License-Identifier: GPL-3.0-only
use std::sync::{Arc, Mutex, Weak};

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NO_MEMORY, KRAIT_STATUS_SUCCESS};

use crate::abi::{
    KraitSpatialAudioClientHandle, KraitSpatialAudioObjectHandle, KraitSpatialAudioStreamHandle,
    KraitWaveFormatEx, KRAIT_AUDIO_OBJECT_TYPE_BACK_LEFT, KRAIT_AUDIO_OBJECT_TYPE_BACK_RIGHT,
    KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC, KRAIT_AUDIO_OBJECT_TYPE_FRONT_CENTER,
    KRAIT_AUDIO_OBJECT_TYPE_FRONT_LEFT, KRAIT_AUDIO_OBJECT_TYPE_FRONT_RIGHT,
    KRAIT_AUDIO_OBJECT_TYPE_LOW_FREQUENCY, KRAIT_AUDIO_OBJECT_TYPE_MASK_7_1_4,
    KRAIT_AUDIO_OBJECT_TYPE_SIDE_LEFT, KRAIT_AUDIO_OBJECT_TYPE_SIDE_RIGHT,
    KRAIT_AUDIO_OBJECT_TYPE_TOP_BACK_LEFT, KRAIT_AUDIO_OBJECT_TYPE_TOP_BACK_RIGHT,
    KRAIT_AUDIO_OBJECT_TYPE_TOP_FRONT_LEFT, KRAIT_AUDIO_OBJECT_TYPE_TOP_FRONT_RIGHT,
    KRAIT_WAVE_FORMAT_IEEE_FLOAT, KRAIT_WAVE_FORMAT_PCM,
};

const MAX_DYNAMIC_SPATIAL_OBJECTS: u32 = 128;
const SPATIAL_BLOCK_FRAMES: u32 = 480;
const MAX_ITD_DELAY_SAMPLES: usize = 32;

fn lock_unpoisoned<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct SpatialAudioClient {
    max_dynamic_objects: u32,
}

struct SpatialObjectState {
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    volume: f32,
    eos: bool,
    eos_frame_count: u32,
    write_buf: Vec<f32>,
    render_buf: Vec<f32>,
    write_dirty: bool,
    delay_l: [f32; MAX_ITD_DELAY_SAMPLES],
    delay_r: [f32; MAX_ITD_DELAY_SAMPLES],
    delay_pos: usize,
    elev_lp_l: f32,
    elev_lp_r: f32,
}

struct SpatialAudioObject {
    stream: Mutex<Weak<SpatialAudioStream>>,
    object_type: u32,
    state: Mutex<SpatialObjectState>,
}

struct SpatialStreamState {
    running: bool,
    updating: bool,
    objects: Vec<Arc<SpatialAudioObject>>,
}

struct SpatialAudioStream {
    sample_rate: u32,
    max_dynamic_objects: u32,
    state: Mutex<SpatialStreamState>,
}

fn static_mask_gains(obj_type: u32) -> (f32, f32) {
    const CENTER: f32 = 0.707_106_77;
    const SURROUND: f32 = 0.707_106_77;
    const TOP: f32 = 0.58;
    match obj_type {
        KRAIT_AUDIO_OBJECT_TYPE_FRONT_LEFT => (1.0, 0.0),
        KRAIT_AUDIO_OBJECT_TYPE_FRONT_RIGHT => (0.0, 1.0),
        KRAIT_AUDIO_OBJECT_TYPE_FRONT_CENTER => (CENTER, CENTER),
        KRAIT_AUDIO_OBJECT_TYPE_LOW_FREQUENCY => (0.35, 0.35),
        KRAIT_AUDIO_OBJECT_TYPE_BACK_LEFT | KRAIT_AUDIO_OBJECT_TYPE_SIDE_LEFT => (SURROUND, 0.0),
        KRAIT_AUDIO_OBJECT_TYPE_BACK_RIGHT | KRAIT_AUDIO_OBJECT_TYPE_SIDE_RIGHT => (0.0, SURROUND),
        KRAIT_AUDIO_OBJECT_TYPE_TOP_FRONT_LEFT | KRAIT_AUDIO_OBJECT_TYPE_TOP_BACK_LEFT => {
            (TOP, 0.12)
        }
        KRAIT_AUDIO_OBJECT_TYPE_TOP_FRONT_RIGHT | KRAIT_AUDIO_OBJECT_TYPE_TOP_BACK_RIGHT => {
            (0.12, TOP)
        }
        _ => (CENTER, CENTER),
    }
}

fn read_delay_interp(
    ring: &[f32; MAX_ITD_DELAY_SAMPLES],
    write_pos: usize,
    delay_samples: f32,
) -> f32 {
    let safe_delay = if delay_samples.is_finite() {
        delay_samples
    } else {
        0.0
    };
    let clamped = safe_delay.clamp(0.0, (MAX_ITD_DELAY_SAMPLES - 2) as f32);
    let i0 = clamped as usize;
    let frac = clamped - (i0 as f32);
    let idx0 = (write_pos + MAX_ITD_DELAY_SAMPLES - i0) % MAX_ITD_DELAY_SAMPLES;
    let idx1 = (idx0 + MAX_ITD_DELAY_SAMPLES - 1) % MAX_ITD_DELAY_SAMPLES;
    ring[idx0] * (1.0 - frac) + ring[idx1] * frac
}

fn rotate_buffers_if_dirty(st: &mut SpatialObjectState) {
    if st.write_dirty {
        std::mem::swap(&mut st.render_buf, &mut st.write_buf);
        let target = SPATIAL_BLOCK_FRAMES as usize;
        if st.write_buf.len() < target {
            st.write_buf.resize(target, 0.0);
        }
        st.write_buf.fill(0.0);
        st.write_dirty = false;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioClientCreate(
    out_client: *mut KraitSpatialAudioClientHandle,
) -> i32 {
    if out_client.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let client = Box::new(SpatialAudioClient {
        max_dynamic_objects: MAX_DYNAMIC_SPATIAL_OBJECTS,
    });
    *out_client = Box::into_raw(client).cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioClientRelease(client: KraitSpatialAudioClientHandle) {
    if !client.is_null() {
        drop(Box::from_raw(client.cast::<SpatialAudioClient>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioGetMaxDynamicObjectCount(
    client: KraitSpatialAudioClientHandle,
    out_count: *mut u32,
) -> i32 {
    if client.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let c = &*client.cast::<SpatialAudioClient>();
    *out_count = c.max_dynamic_objects;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioIsFormatSupported(
    client: KraitSpatialAudioClientHandle,
    format: *const KraitWaveFormatEx,
) -> i32 {
    if client.is_null() || format.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let fmt = format.read_unaligned();
    let ok_tag =
        fmt.format_tag == KRAIT_WAVE_FORMAT_IEEE_FLOAT || fmt.format_tag == KRAIT_WAVE_FORMAT_PCM;
    let ok_rate = fmt.samples_per_sec == 48_000 || fmt.samples_per_sec == 44_100;
    if ok_tag && ok_rate && fmt.channels == 1 {
        KRAIT_STATUS_SUCCESS
    } else {
        krait_abi::KRAIT_STATUS_NOT_SUPPORTED
    }
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioGetNativeStaticMask(
    client: KraitSpatialAudioClientHandle,
    out_mask: *mut u32,
) -> i32 {
    if client.is_null() || out_mask.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_mask = KRAIT_AUDIO_OBJECT_TYPE_MASK_7_1_4;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioActivateStream(
    client: KraitSpatialAudioClientHandle,
    sample_rate: u32,
    max_dynamic_objects: u32,
    _static_object_mask: u32,
    out_stream: *mut KraitSpatialAudioStreamHandle,
) -> i32 {
    if client.is_null() || out_stream.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let c = &*client.cast::<SpatialAudioClient>();
    let stream = Arc::new(SpatialAudioStream {
        sample_rate: if sample_rate == 0 {
            48_000
        } else {
            sample_rate
        },
        max_dynamic_objects: max_dynamic_objects.min(c.max_dynamic_objects),
        state: Mutex::new(SpatialStreamState {
            running: false,
            updating: false,
            objects: Vec::new(),
        }),
    });
    *out_stream = Arc::into_raw(stream) as KraitSpatialAudioStreamHandle;
    KRAIT_STATUS_SUCCESS
}

unsafe fn borrow_stream(handle: KraitSpatialAudioStreamHandle) -> Option<Arc<SpatialAudioStream>> {
    if handle.is_null() {
        return None;
    }
    let ptr = handle.cast::<SpatialAudioStream>();
    Arc::increment_strong_count(ptr);
    Some(Arc::from_raw(ptr))
}

unsafe fn borrow_object(handle: KraitSpatialAudioObjectHandle) -> Option<Arc<SpatialAudioObject>> {
    if handle.is_null() {
        return None;
    }
    let ptr = handle.cast::<SpatialAudioObject>();
    Arc::increment_strong_count(ptr);
    Some(Arc::from_raw(ptr))
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioStreamRelease(stream: KraitSpatialAudioStreamHandle) {
    if stream.is_null() {
        return;
    }
    let s = Arc::from_raw(stream.cast::<SpatialAudioStream>());
    let objs: Vec<Arc<SpatialAudioObject>> = {
        let mut st = lock_unpoisoned(&s.state);
        std::mem::take(&mut st.objects)
    };
    for obj in objs {
        *lock_unpoisoned(&obj.stream) = Weak::new();
    }
    drop(s);
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioStreamStart(
    stream: KraitSpatialAudioStreamHandle,
) -> i32 {
    let Some(s) = borrow_stream(stream) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    lock_unpoisoned(&s.state).running = true;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioStreamStop(
    stream: KraitSpatialAudioStreamHandle,
) -> i32 {
    let Some(s) = borrow_stream(stream) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    lock_unpoisoned(&s.state).running = false;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioStreamBeginUpdatingObjects(
    stream: KraitSpatialAudioStreamHandle,
    out_available_dynamic: *mut u32,
    out_frame_count: *mut u32,
) -> i32 {
    if out_available_dynamic.is_null() || out_frame_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(s) = borrow_stream(stream) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut st = lock_unpoisoned(&s.state);
    let used_dyn = st
        .objects
        .iter()
        .filter(|obj| obj.object_type == KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC)
        .count() as u32;
    *out_available_dynamic = s.max_dynamic_objects.saturating_sub(used_dyn);
    *out_frame_count = SPATIAL_BLOCK_FRAMES;
    st.updating = true;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioStreamEndUpdatingObjects(
    stream: KraitSpatialAudioStreamHandle,
) -> i32 {
    let Some(s) = borrow_stream(stream) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut st = lock_unpoisoned(&s.state);
    for obj in &st.objects {
        let mut ost = lock_unpoisoned(&obj.state);
        rotate_buffers_if_dirty(&mut ost);
    }
    st.updating = false;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioActivateObject(
    stream: KraitSpatialAudioStreamHandle,
    object_type: u32,
    out_object: *mut KraitSpatialAudioObjectHandle,
) -> i32 {
    if out_object.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(s) = borrow_stream(stream) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut st = lock_unpoisoned(&s.state);
    if object_type == KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC {
        let used_dyn = st
            .objects
            .iter()
            .filter(|obj| obj.object_type == KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC)
            .count() as u32;
        if used_dyn >= s.max_dynamic_objects {
            return KRAIT_STATUS_NO_MEMORY;
        }
    }
    let obj = Arc::new(SpatialAudioObject {
        stream: Mutex::new(Arc::downgrade(&s)),
        object_type,
        state: Mutex::new(SpatialObjectState {
            pos_x: 0.0,
            pos_y: 0.0,
            pos_z: 1.0,
            volume: 1.0,
            eos: false,
            eos_frame_count: 0,
            write_buf: vec![0.0; SPATIAL_BLOCK_FRAMES as usize],
            render_buf: vec![0.0; SPATIAL_BLOCK_FRAMES as usize],
            write_dirty: false,
            delay_l: [0.0; MAX_ITD_DELAY_SAMPLES],
            delay_r: [0.0; MAX_ITD_DELAY_SAMPLES],
            delay_pos: 0,
            elev_lp_l: 0.0,
            elev_lp_r: 0.0,
        }),
    });
    st.objects.push(Arc::clone(&obj));
    *out_object = Arc::into_raw(obj) as KraitSpatialAudioObjectHandle;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioObjectRelease(object: KraitSpatialAudioObjectHandle) {
    if object.is_null() {
        return;
    }
    let obj = Arc::from_raw(object.cast::<SpatialAudioObject>());
    let weak_stream = std::mem::take(&mut *lock_unpoisoned(&obj.stream));
    if let Some(s) = weak_stream.upgrade() {
        let mut st = lock_unpoisoned(&s.state);
        st.objects.retain(|entry| !Arc::ptr_eq(entry, &obj));
    }
    drop(obj);
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioObjectSetPosition(
    object: KraitSpatialAudioObjectHandle,
    x: f32,
    y: f32,
    z: f32,
) -> i32 {
    let Some(obj) = borrow_object(object) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut ost = lock_unpoisoned(&obj.state);
    ost.pos_x = if x.is_finite() { x } else { 0.0 };
    ost.pos_y = if y.is_finite() { y } else { 0.0 };
    ost.pos_z = if z.is_finite() { z } else { 1.0 };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioObjectSetVolume(
    object: KraitSpatialAudioObjectHandle,
    volume: f32,
) -> i32 {
    let Some(obj) = borrow_object(object) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut ost = lock_unpoisoned(&obj.state);
    ost.volume = if volume.is_finite() {
        volume.max(0.0)
    } else {
        0.0
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioObjectSetEndOfStream(
    object: KraitSpatialAudioObjectHandle,
    frame_count: u32,
) -> i32 {
    let Some(obj) = borrow_object(object) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut ost = lock_unpoisoned(&obj.state);
    ost.eos = true;
    ost.eos_frame_count = frame_count;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioObjectGetBuffer(
    object: KraitSpatialAudioObjectHandle,
    out_buffer: *mut *mut f32,
    out_frame_count: *mut u32,
) -> i32 {
    if out_buffer.is_null() || out_frame_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let Some(obj) = borrow_object(object) else {
        return KRAIT_STATUS_INVALID_PARAMETER;
    };
    let mut ost = lock_unpoisoned(&obj.state);
    let target = SPATIAL_BLOCK_FRAMES as usize;
    if ost.write_buf.len() < target {
        ost.write_buf.resize(target, 0.0);
    }
    ost.write_dirty = true;
    *out_buffer = ost.write_buf.as_mut_ptr();
    *out_frame_count = ost.write_buf.len() as u32;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn KraitSpatialAudioStreamRenderStereo(
    stream: KraitSpatialAudioStreamHandle,
    out_stereo_pcm: *mut f32,
    max_frames: u64,
) -> u64 {
    if out_stereo_pcm.is_null() || max_frames == 0 {
        return 0;
    }
    let Some(s) = borrow_stream(stream) else {
        return 0;
    };
    let frames = max_frames.min(SPATIAL_BLOCK_FRAMES as u64);
    let sample_count = (frames as usize) * 2;
    let out = std::slice::from_raw_parts_mut(out_stereo_pcm, sample_count);
    out.fill(0.0);

    let mut eos_objs = Vec::new();
    {
        let mut st = lock_unpoisoned(&s.state);
        if !st.running {
            return 0;
        }
        let updating = st.updating;
        let mut idx = 0usize;
        while idx < st.objects.len() {
            let obj = Arc::clone(&st.objects[idx]);
            let is_eos = {
                let mut ost = lock_unpoisoned(&obj.state);
                if !updating {
                    rotate_buffers_if_dirty(&mut ost);
                }
                let eos = ost.eos;
                let obj_frames = if eos {
                    frames.min(ost.eos_frame_count as u64)
                } else {
                    frames
                };
                if obj.object_type == KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC {
                    let px = if ost.pos_x.is_finite() {
                        ost.pos_x
                    } else {
                        0.0
                    };
                    let py = if ost.pos_y.is_finite() {
                        ost.pos_y
                    } else {
                        0.0
                    };
                    let pz = if ost.pos_z.is_finite() {
                        ost.pos_z
                    } else {
                        1.0
                    };
                    let vol = if ost.volume.is_finite() {
                        ost.volume.max(0.0)
                    } else {
                        0.0
                    };
                    let dist_raw = (px * px + py * py + pz * pz).sqrt();
                    let dist = if dist_raw.is_finite() { dist_raw } else { 1.0 };
                    let atten = vol / dist.max(1.0);
                    let horiz_raw = (px * px + pz * pz).sqrt();
                    let horiz = if horiz_raw.is_finite() {
                        horiz_raw
                    } else {
                        0.0
                    };
                    let az_raw = if horiz > 1e-4 { px / horiz } else { 0.0 };
                    let elev_raw = if dist > 1e-4 { py / dist } else { 0.0 };
                    let az = if az_raw.is_finite() {
                        az_raw.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };
                    let elev = if elev_raw.is_finite() {
                        elev_raw.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };

                    // Equal-power ILD gain + fractional head-width ITD delay.
                    let angle = (az + 1.0) * 0.25 * std::f32::consts::PI;
                    let ild_l = angle.cos() * atten;
                    let ild_r = angle.sin() * atten;
                    let max_itd = ((s.sample_rate as f32) / 48_000.0) * 28.0;
                    let delay_l = if az > 0.0 { az * max_itd } else { 0.0 };
                    let delay_r = if az < 0.0 { -az * max_itd } else { 0.0 };
                    let shelf = (0.15 + 0.15 * elev.abs()).clamp(0.05, 0.35);

                    for f in 0..(obj_frames as usize) {
                        let raw_s = ost.render_buf.get(f).copied().unwrap_or(0.0);
                        let sample = if raw_s.is_finite() { raw_s } else { 0.0 };
                        let dpos = ost.delay_pos;
                        ost.delay_l[dpos] = sample;
                        ost.delay_r[dpos] = sample;
                        let dl = read_delay_interp(&ost.delay_l, dpos, delay_l);
                        let dr = read_delay_interp(&ost.delay_r, dpos, delay_r);
                        ost.delay_pos = (dpos + 1) % MAX_ITD_DELAY_SAMPLES;

                        if !ost.elev_lp_l.is_finite() {
                            ost.elev_lp_l = 0.0;
                        }
                        if !ost.elev_lp_r.is_finite() {
                            ost.elev_lp_r = 0.0;
                        }
                        let next_lp_l = ost.elev_lp_l + shelf * (dl - ost.elev_lp_l);
                        let next_lp_r = ost.elev_lp_r + shelf * (dr - ost.elev_lp_r);
                        ost.elev_lp_l = if next_lp_l.is_finite() {
                            next_lp_l
                        } else {
                            0.0
                        };
                        ost.elev_lp_r = if next_lp_r.is_finite() {
                            next_lp_r
                        } else {
                            0.0
                        };
                        let cue_l = if elev >= 0.0 {
                            dl - 0.25 * ost.elev_lp_l
                        } else {
                            ost.elev_lp_l
                        };
                        let cue_r = if elev >= 0.0 {
                            dr - 0.25 * ost.elev_lp_r
                        } else {
                            ost.elev_lp_r
                        };
                        out[f * 2] += cue_l * ild_l;
                        out[f * 2 + 1] += cue_r * ild_r;
                    }
                } else {
                    let (gl, gr) = static_mask_gains(obj.object_type);
                    let vol = if ost.volume.is_finite() {
                        ost.volume.max(0.0)
                    } else {
                        0.0
                    };
                    for f in 0..(obj_frames as usize) {
                        let raw_s = ost.render_buf.get(f).copied().unwrap_or(0.0);
                        let sample = (if raw_s.is_finite() { raw_s } else { 0.0 }) * vol;
                        out[f * 2] += sample * gl;
                        out[f * 2 + 1] += sample * gr;
                    }
                }
                ost.render_buf.fill(0.0);
                eos
            };

            if is_eos {
                let removed = st.objects.remove(idx);
                eos_objs.push(removed);
            } else {
                idx += 1;
            }
        }
    }

    for obj in eos_objs {
        *lock_unpoisoned(&obj.stream) = Weak::new();
    }

    frames
}
