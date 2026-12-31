// SPDX-License-Identifier: GPL-3.0-only
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};

use crate::abi::{
    KraitVec3, KraitX3DDspSettings, KraitX3DEmitter, KraitX3DHandle, KraitX3DListener,
};

const MAX_WINDOWED_SAMPLES: usize = 64 * 1024 * 1024;
const INV_SQRT2: f32 = 0.707_106_77;
const TOP_WEIGHT: f32 = 0.58;

#[allow(clippy::too_many_arguments)]
pub fn apply_play_and_loop_window(
    interleaved: &[f32],
    total_frames: u64,
    channels: u32,
    play_begin: u32,
    play_length: u32,
    loop_begin: u32,
    loop_length: u32,
    loop_count: u32,
) -> Vec<f32> {
    let mut out = Vec::new();
    if interleaved.is_empty() || total_frames == 0 || channels == 0 {
        return out;
    }
    let ch = channels as usize;
    let available_frames = (interleaved.len() / ch) as u64;
    let clamped_total = total_frames.min(available_frames);
    let play_begin_u64 = play_begin as u64;
    if play_begin_u64 >= clamped_total {
        return out;
    }

    let play_end = if play_length > 0 {
        clamped_total.min(play_begin_u64.saturating_add(play_length as u64))
    } else {
        clamped_total
    };
    if play_end <= play_begin_u64 {
        return out;
    }

    let append_range = |out: &mut Vec<f32>, begin_f: u64, end_f: u64| {
        if end_f <= begin_f || begin_f >= clamped_total {
            return;
        }
        let end_f = end_f.min(clamped_total);
        let frames = end_f - begin_f;
        if frames > (MAX_WINDOWED_SAMPLES / ch) as u64 {
            return;
        }
        let add_samples = (frames as usize) * ch;
        if add_samples > MAX_WINDOWED_SAMPLES.saturating_sub(out.len()) {
            return;
        }
        let start_idx = (begin_f as usize) * ch;
        out.extend_from_slice(&interleaved[start_idx..start_idx + add_samples]);
    };

    let loop_begin_u64 = loop_begin as u64;
    if loop_count == 0 || loop_length == 0 || loop_begin_u64 >= clamped_total {
        append_range(&mut out, play_begin_u64, play_end);
        return out;
    }

    let raw_loop_end = clamped_total.min(loop_begin_u64.saturating_add(loop_length as u64));
    let eff_loop_begin = loop_begin_u64.max(play_begin_u64);
    let eff_loop_end = raw_loop_end.min(play_end);
    if eff_loop_begin >= eff_loop_end {
        append_range(&mut out, play_begin_u64, play_end);
        return out;
    }

    append_range(&mut out, play_begin_u64, eff_loop_end);
    let loop_frames = eff_loop_end - eff_loop_begin;
    let loop_samples = loop_frames.saturating_mul(channels as u64);
    let budget = MAX_WINDOWED_SAMPLES.saturating_sub(out.len()) as u64;
    let max_reps = budget.checked_div(loop_samples).unwrap_or(0);
    let reps = (loop_count as u64).min(max_reps);
    for _ in 0..reps {
        append_range(&mut out, eff_loop_begin, eff_loop_end);
    }
    if eff_loop_end < play_end {
        append_range(&mut out, eff_loop_end, play_end);
    }
    out
}

pub fn downmix_frame_to_stereo(in_frame: &[f32], in_channels: u32) -> (f32, f32) {
    let ch = in_channels as usize;
    if in_frame.is_empty() || ch == 0 || in_frame.len() < ch {
        return (0.0, 0.0);
    }
    match ch {
        1 => (in_frame[0], in_frame[0]),
        2 => (in_frame[0], in_frame[1]),
        6 => {
            // 5.1 layout: FL, FR, FC, LFE, BL, BR
            let (fl, fr, fc, bl, br) = (
                in_frame[0],
                in_frame[1],
                in_frame[2],
                in_frame[4],
                in_frame[5],
            );
            (fl + INV_SQRT2 * (fc + bl), fr + INV_SQRT2 * (fc + br))
        }
        n if n >= 12 => {
            // 7.1.4 layout: FL, FR, FC, LFE, BL, BR, SL, SR, TFL, TFR, TBL, TBR
            let (fl, fr, fc, bl, br, sl, sr) = (
                in_frame[0],
                in_frame[1],
                in_frame[2],
                in_frame[4],
                in_frame[5],
                in_frame[6],
                in_frame[7],
            );
            let (tfl, tfr, tbl, tbr) = (in_frame[8], in_frame[9], in_frame[10], in_frame[11]);
            (
                fl + INV_SQRT2 * (fc + bl + sl) + TOP_WEIGHT * (tfl + tbl),
                fr + INV_SQRT2 * (fc + br + sr) + TOP_WEIGHT * (tfr + tbr),
            )
        }
        n if n >= 8 => {
            // 7.1 layout: FL, FR, FC, LFE, BL, BR, SL, SR
            let (fl, fr, fc, bl, br, sl, sr) = (
                in_frame[0],
                in_frame[1],
                in_frame[2],
                in_frame[4],
                in_frame[5],
                in_frame[6],
                in_frame[7],
            );
            (
                fl + INV_SQRT2 * (fc + bl + sl),
                fr + INV_SQRT2 * (fc + br + sr),
            )
        }
        _ => (in_frame[0], in_frame[1]),
    }
}

struct X3DAudioObj {
    dst_channels: u32,
    speed_of_sound: f32,
}

fn count_mask_channels(mask: u32) -> u32 {
    let c = mask.count_ones();
    if c >= 8 {
        8
    } else if c >= 6 {
        6
    } else {
        2
    }
}

fn sub3(a: KraitVec3, b: KraitVec3) -> KraitVec3 {
    KraitVec3 {
        x: a.x - b.x,
        y: a.y - b.y,
        z: a.z - b.z,
    }
}

fn dot3(a: KraitVec3, b: KraitVec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

fn cross3(a: KraitVec3, b: KraitVec3) -> KraitVec3 {
    KraitVec3 {
        x: a.y * b.z - a.z * b.y,
        y: a.z * b.x - a.x * b.z,
        z: a.x * b.y - a.y * b.x,
    }
}

fn len3(v: KraitVec3) -> f32 {
    dot3(v, v).sqrt()
}

fn norm3(v: KraitVec3) -> KraitVec3 {
    if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
        return KraitVec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        };
    }
    let l = len3(v);
    if !l.is_finite() || l < 1e-6 {
        return KraitVec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        };
    }
    KraitVec3 {
        x: v.x / l,
        y: v.y / l,
        z: v.z / l,
    }
}

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

#[no_mangle]
pub unsafe extern "win64" fn X3DAudioInitialize(
    speaker_channel_mask: u32,
    speed_of_sound: f32,
    out_handle: *mut KraitX3DHandle,
) -> i32 {
    if out_handle.is_null() || !speed_of_sound.is_finite() || speed_of_sound <= 0.0 {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let obj = Box::new(X3DAudioObj {
        dst_channels: count_mask_channels(speaker_channel_mask),
        speed_of_sound,
    });
    *out_handle = Box::into_raw(obj).cast();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn X3DAudioRelease(handle: KraitX3DHandle) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<X3DAudioObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn X3DAudioCalculate(
    handle: KraitX3DHandle,
    listener: *const KraitX3DListener,
    emitter: *const KraitX3DEmitter,
    _flags: u32,
    out_dsp: *mut KraitX3DDspSettings,
) -> i32 {
    if handle.is_null() || listener.is_null() || emitter.is_null() || out_dsp.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let obj = &*handle.cast::<X3DAudioObj>();
    let listener = &*listener;
    let emitter = &*emitter;
    let out = &mut *out_dsp;
    *out = KraitX3DDspSettings::default();

    out.src_channel_count = if emitter.channel_count > 0 {
        emitter.channel_count
    } else {
        1
    };
    out.dst_channel_count = obj.dst_channels;

    let emit_pos = KraitVec3 {
        x: finite_or(emitter.position.x, 0.0),
        y: finite_or(emitter.position.y, 0.0),
        z: finite_or(emitter.position.z, 0.0),
    };
    let list_pos = KraitVec3 {
        x: finite_or(listener.position.x, 0.0),
        y: finite_or(listener.position.y, 0.0),
        z: finite_or(listener.position.z, 0.0),
    };
    let emit_vel = KraitVec3 {
        x: finite_or(emitter.velocity.x, 0.0),
        y: finite_or(emitter.velocity.y, 0.0),
        z: finite_or(emitter.velocity.z, 0.0),
    };
    let list_vel = KraitVec3 {
        x: finite_or(listener.velocity.x, 0.0),
        y: finite_or(listener.velocity.y, 0.0),
        z: finite_or(listener.velocity.z, 0.0),
    };

    let to_emit = sub3(emit_pos, list_pos);
    let raw_dist = len3(to_emit);
    let dist = if raw_dist.is_finite() { raw_dist } else { 0.0 };
    out.emitter_to_listener_distance = dist;

    let scaler = if emitter.curve_distance_scaler.is_finite() && emitter.curve_distance_scaler > 0.0
    {
        emitter.curve_distance_scaler
    } else {
        10.0
    };
    let inner_r = if emitter.inner_radius.is_finite() {
        emitter.inner_radius.max(0.0)
    } else {
        0.0
    };
    let eff_dist = (dist - inner_r).max(0.0);
    let atten = 1.0 / (1.0 + eff_dist / scaler);
    out.lpf_direct_coefficient = atten.clamp(0.05, 1.0);

    let front = norm3(listener.orient_front);
    let top = norm3(listener.orient_top);
    let right = norm3(cross3(top, front));
    let dir = if dist > 1e-6 {
        KraitVec3 {
            x: to_emit.x / dist,
            y: to_emit.y / dist,
            z: to_emit.z / dist,
        }
    } else {
        front
    };

    let pan_raw = dot3(dir, right);
    let fdot_raw = dot3(dir, front);
    let pan = if pan_raw.is_finite() {
        pan_raw.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let fdot = if fdot_raw.is_finite() {
        fdot_raw.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let gain_r = atten * (0.5 * (1.0 + pan)).sqrt();
    let gain_l = atten * (0.5 * (1.0 - pan)).sqrt();

    if obj.dst_channels == 2 {
        out.matrix_coefficients[0] = gain_l;
        out.matrix_coefficients[1] = gain_r;
    } else if obj.dst_channels == 6 {
        let front_w = 0.5 * (1.0 + fdot);
        let rear_w = 0.5 * (1.0 - fdot);
        out.matrix_coefficients[0] = gain_l * front_w;
        out.matrix_coefficients[1] = gain_r * front_w;
        out.matrix_coefficients[2] = atten * fdot.max(0.0) * (1.0 - pan.abs());
        out.matrix_coefficients[3] = 0.0;
        out.matrix_coefficients[4] = gain_l * rear_w;
        out.matrix_coefficients[5] = gain_r * rear_w;
    } else {
        let front_w = 0.5 * (1.0 + fdot);
        let rear_w = 0.5 * (1.0 - fdot);
        let side_w = pan.abs();
        out.matrix_coefficients[0] = gain_l * front_w;
        out.matrix_coefficients[1] = gain_r * front_w;
        out.matrix_coefficients[2] = atten * fdot.max(0.0) * (1.0 - side_w);
        out.matrix_coefficients[3] = 0.0;
        out.matrix_coefficients[4] = gain_l * rear_w;
        out.matrix_coefficients[5] = gain_r * rear_w;
        out.matrix_coefficients[6] = gain_l * side_w;
        out.matrix_coefficients[7] = gain_r * side_w;
    }

    let doppler_scale = if emitter.doppler_scaler.is_finite() && emitter.doppler_scaler >= 0.0 {
        emitter.doppler_scaler
    } else {
        1.0
    };
    if dist > 1e-6 && doppler_scale > 0.0 {
        let v_l = dot3(list_vel, dir);
        let v_e = dot3(emit_vel, dir);
        let c = obj.speed_of_sound;
        let denom = (c + v_e * doppler_scale).max(1.0);
        let num = (c + v_l * doppler_scale).max(1.0);
        let doppler = num / denom;
        out.doppler_factor = if doppler.is_finite() {
            doppler.clamp(0.5, 2.0)
        } else {
            1.0
        };
    } else {
        out.doppler_factor = 1.0;
    }

    KRAIT_STATUS_SUCCESS
}
