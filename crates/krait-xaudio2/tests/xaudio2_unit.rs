// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::c_void;
use std::ptr;

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_SUPPORTED, KRAIT_STATUS_SUCCESS};
use krait_xaudio2::*;

const OPUS_OK: i32 = 0;
const OPUS_APPLICATION_AUDIO: i32 = 2049;

extern "C" {
    fn opus_encoder_create(
        fs: i32,
        channels: libc::c_int,
        application: libc::c_int,
        error: *mut libc::c_int,
    ) -> *mut c_void;
    fn opus_encoder_destroy(st: *mut c_void);
    fn opus_encode_float(
        st: *mut c_void,
        pcm: *const f32,
        frame_size: libc::c_int,
        data: *mut u8,
        max_data_bytes: i32,
    ) -> i32;
}

fn encode_opus_sine_stream(
    rate: u32,
    channels: usize,
    frame_len: usize,
    num_frames: usize,
) -> (Vec<f32>, Vec<u8>) {
    let mut err: libc::c_int = OPUS_OK;
    let enc = unsafe {
        opus_encoder_create(
            rate as i32,
            channels as libc::c_int,
            OPUS_APPLICATION_AUDIO,
            &mut err,
        )
    };
    assert!(!enc.is_null() && err == OPUS_OK);

    let mut orig = vec![0.0f32; frame_len * num_frames * channels];
    let mut framed = Vec::new();
    let mut chunk = vec![0.0f32; frame_len * channels];
    let mut pkt = [0u8; 4000];

    for f in 0..num_frames {
        for i in 0..frame_len {
            let t = ((f * frame_len + i) as f64) / (rate as f64);
            let s = (0.5 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()) as f32;
            chunk[i * channels] = s;
            chunk[i * channels + 1] = -s;
            let base = (f * frame_len + i) * channels;
            orig[base] = s;
            orig[base + 1] = -s;
        }
        let bytes = unsafe {
            opus_encode_float(
                enc,
                chunk.as_ptr(),
                frame_len as libc::c_int,
                pkt.as_mut_ptr(),
                pkt.len() as i32,
            )
        };
        assert!(bytes > 0);
        let len_le = (bytes as u32).to_le_bytes();
        framed.extend_from_slice(&len_le);
        framed.extend_from_slice(&pkt[..bytes as usize]);
    }
    unsafe {
        opus_encoder_destroy(enc);
    }
    (orig, framed)
}

#[test]
fn xbox_opus_encode_decode_snr_above_30db() {
    const RATE: u32 = 48_000;
    const CH: usize = 2;
    const FRAME: usize = 960;
    const NUM_FRAMES: usize = 5;
    let (orig, framed) = encode_opus_sine_stream(RATE, CH, FRAME, NUM_FRAMES);

    unsafe {
        let mut engine: KraitXAudio2Handle = ptr::null_mut();
        let mut master: KraitXAudio2VoiceHandle = ptr::null_mut();
        let mut opus_voice: KraitXAudio2VoiceHandle = ptr::null_mut();
        assert_eq!(XAudio2Create(&mut engine, 0), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            XAudio2CreateMasteringVoice(engine, CH as u32, RATE, &mut master),
            KRAIT_STATUS_SUCCESS
        );

        let opus_fmt = KraitWaveFormatEx {
            format_tag: KRAIT_WAVE_FORMAT_XBOX_OPUS,
            channels: CH as u16,
            samples_per_sec: RATE,
            ..Default::default()
        };
        assert_eq!(
            XAudio2CreateSourceVoice(engine, &opus_fmt, ptr::null(), 0, &mut opus_voice),
            KRAIT_STATUS_SUCCESS
        );

        let ab = KraitAudioBuffer {
            audio_data: framed.as_ptr(),
            audio_bytes: framed.len() as u32,
            ..Default::default()
        };
        assert_eq!(
            XAudio2SubmitSourceBuffer(opus_voice, &ab),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(XAudio2StartVoice(opus_voice), KRAIT_STATUS_SUCCESS);

        let total_frames = (FRAME * NUM_FRAMES) as u64;
        let mut rendered = vec![0.0f32; orig.len()];
        assert_eq!(
            XAudio2RenderFrames(engine, rendered.as_mut_ptr(), total_frames),
            total_frames
        );

        let mut best_snr = -100.0f64;
        let cmp_n = FRAME * (NUM_FRAMES - 1);
        for lag in 0..=600 {
            let mut sig = 0.0f64;
            let mut noise = 0.0f64;
            for i in 0..cmp_n {
                let reference = orig[i * 2] as f64;
                let decoded = rendered[(i + lag) * 2] as f64;
                sig += reference * reference;
                noise += (reference - decoded) * (reference - decoded);
            }
            if noise > 0.0 {
                let snr = 10.0 * (sig / noise).log10();
                if snr > best_snr {
                    best_snr = snr;
                }
            }
        }
        assert!(best_snr > 30.0, "expected SNR > 30 dB, got {best_snr}");

        XAudio2DestroyVoice(opus_voice);
        XAudio2DestroyVoice(master);
        XAudio2Release(engine);
    }
}

#[test]
fn play_and_loop_window_exact_and_clamped() {
    assert_eq!(core::mem::size_of::<KraitWaveFormatEx>(), 18);
    assert_eq!(core::mem::size_of::<KraitXma2WaveFormatEx>(), 52);

    let mut ramp = vec![0.0f32; 200];
    for i in 0..100 {
        ramp[i * 2] = i as f32;
        ramp[i * 2 + 1] = i as f32;
    }

    let win = apply_play_and_loop_window(&ramp, 100, 2, 10, 40, 20, 10, 2);
    assert_eq!(win.len(), 120);
    assert_eq!(win[0], 10.0);
    assert_eq!(win[40], 20.0);
    assert_eq!(win[60], 20.0);
    assert_eq!(win[80], 30.0);

    let win_clamped = apply_play_and_loop_window(&ramp, 100, 2, 40, 20, 0, 10, 3);
    assert_eq!(win_clamped.len(), 40);
    assert_eq!(win_clamped[0], 40.0);
    assert_eq!(win_clamped[38], 59.0);

    let win_inf = apply_play_and_loop_window(&ramp, 100, 2, 0, 100, 0, 100, 255);
    assert!(!win_inf.is_empty());
}

#[test]
fn xma2_decoder_available_and_voice_lifecycle() {
    assert!(Xma2Decoder::codec_available());
    unsafe {
        let mut engine: KraitXAudio2Handle = ptr::null_mut();
        let mut xma_voice: KraitXAudio2VoiceHandle = ptr::null_mut();
        assert_eq!(XAudio2Create(&mut engine, 0), KRAIT_STATUS_SUCCESS);

        let xma_fmt = KraitWaveFormatEx {
            format_tag: KRAIT_WAVE_FORMAT_XMA2,
            channels: 2,
            samples_per_sec: 48_000,
            block_align: 2048,
            ..Default::default()
        };
        let mut extradata = [0u8; 34];
        extradata[0] = 1;
        assert_eq!(
            XAudio2CreateSourceVoice(
                engine,
                &xma_fmt,
                extradata.as_ptr(),
                extradata.len() as u32,
                &mut xma_voice,
            ),
            KRAIT_STATUS_SUCCESS
        );
        XAudio2DestroyVoice(xma_voice);
        XAudio2Release(engine);
    }
}

#[test]
fn surround_downmix_51_71_and_714() {
    let f51 = [1.0f32, 0.0, 1.0, 0.5, 1.0, 0.0];
    let (dl, dr) = downmix_frame_to_stereo(&f51, 6);
    assert!(dl > 2.4 && dr > 0.7 && dl > dr);

    let f71 = [0.0f32, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0];
    let (dl, dr) = downmix_frame_to_stereo(&f71, 8);
    assert!(dr > 3.1 && dr > dl);

    let f714 = [
        0.5f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0,
    ];
    let (dl, dr) = downmix_frame_to_stereo(&f714, 12);
    assert!(dl > 1.6 && dr < 0.01);
}

unsafe extern "win64" fn custom_half_gain_fx(ctx: *mut c_void, pcm: *mut f32, frames: u64) {
    let counter = &mut *ctx.cast::<u32>();
    *counter += 1;
    let slice = std::slice::from_raw_parts_mut(pcm, (frames as usize) * 2);
    for s in slice {
        *s *= 0.5;
    }
}

#[test]
fn async_opus_decode_submix_routing_and_xapo_chain() {
    const RATE: u32 = 48_000;
    const CH: usize = 2;
    const FRAME: usize = 960;
    const NUM_FRAMES: usize = 5;
    let (orig, framed) = encode_opus_sine_stream(RATE, CH, FRAME, NUM_FRAMES);

    unsafe {
        let mut engine: KraitXAudio2Handle = ptr::null_mut();
        let mut master: KraitXAudio2VoiceHandle = ptr::null_mut();
        let mut submix: KraitXAudio2VoiceHandle = ptr::null_mut();
        let mut async_voice: KraitXAudio2VoiceHandle = ptr::null_mut();

        assert_eq!(XAudio2Create(&mut engine, 0), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            XAudio2CreateMasteringVoice(engine, 2, RATE, &mut master),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            XAudio2CreateSubmixVoice(engine, 2, RATE, &mut submix),
            KRAIT_STATUS_SUCCESS
        );

        let opus_fmt = KraitWaveFormatEx {
            format_tag: KRAIT_WAVE_FORMAT_XBOX_OPUS,
            channels: CH as u16,
            samples_per_sec: RATE,
            ..Default::default()
        };
        assert_eq!(
            XAudio2CreateSourceVoice(engine, &opus_fmt, ptr::null(), 0, &mut async_voice),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            XAudio2SetOutputVoice(async_voice, submix),
            KRAIT_STATUS_SUCCESS
        );

        let ab = KraitAudioBuffer {
            audio_data: framed.as_ptr(),
            audio_bytes: framed.len() as u32,
            ..Default::default()
        };
        assert_eq!(
            XAudio2SubmitSourceBufferAsync(async_voice, &ab),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(XAudio2FlushAsyncDecode(engine), KRAIT_STATUS_SUCCESS);
        assert_eq!(XAudio2StartVoice(async_voice), KRAIT_STATUS_SUCCESS);

        let mut custom_calls = 0u32;
        let chain = [
            KraitXapoDesc {
                kind: KRAIT_XAPO_GAIN,
                enabled: 1,
                param0: 1.5,
                param1: 0.0,
                ..Default::default()
            },
            KraitXapoDesc {
                kind: KRAIT_XAPO_REVERB,
                enabled: 1,
                param0: 0.25,
                param1: 0.45,
                ..Default::default()
            },
            KraitXapoDesc {
                kind: KRAIT_XAPO_CUSTOM,
                enabled: 1,
                custom_cb: Some(custom_half_gain_fx),
                custom_ctx: (&mut custom_calls as *mut u32).cast::<c_void>(),
                ..Default::default()
            },
            KraitXapoDesc {
                kind: KRAIT_XAPO_VOLUME_METER,
                enabled: 1,
                ..Default::default()
            },
        ];
        assert_eq!(
            XAudio2SetEffectChain(submix, chain.as_ptr(), chain.len() as u32),
            KRAIT_STATUS_SUCCESS
        );

        let mut fx_out = vec![0.0f32; orig.len()];
        let expected_frames = (FRAME * NUM_FRAMES) as u64;
        assert_eq!(
            XAudio2RenderFrames(engine, fx_out.as_mut_ptr(), expected_frames),
            expected_frames
        );
        assert_eq!(custom_calls, 1);

        let (mut rms_l, mut rms_r) = (0.0f32, 0.0f32);
        assert_eq!(
            XAudio2GetLastVolumeMeterRms(submix, &mut rms_l, &mut rms_r),
            KRAIT_STATUS_SUCCESS
        );
        assert!(rms_l > 0.05 && rms_r > 0.05);

        XAudio2DestroyVoice(async_voice);
        XAudio2DestroyVoice(submix);
        XAudio2DestroyVoice(master);
        XAudio2Release(engine);
    }
}

#[test]
fn x3daudio_stereo_51_panning_attenuation_doppler_and_nan_guard() {
    unsafe {
        let mut bad_x3d: KraitX3DHandle = ptr::null_mut();
        assert_eq!(
            X3DAudioInitialize(0x3, f32::NAN, &mut bad_x3d),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        let mut x3d_st: KraitX3DHandle = ptr::null_mut();
        assert_eq!(
            X3DAudioInitialize(0x3, 343.5, &mut x3d_st),
            KRAIT_STATUS_SUCCESS
        );

        let listener = KraitX3DListener {
            orient_front: KraitVec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            orient_top: KraitVec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            position: KraitVec3::default(),
            velocity: KraitVec3::default(),
        };
        let right_near = KraitX3DEmitter {
            orient_front: KraitVec3 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            },
            orient_top: KraitVec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            position: KraitVec3 {
                x: 5.0,
                y: 0.0,
                z: 0.0,
            },
            velocity: KraitVec3 {
                x: -20.0,
                y: 0.0,
                z: 0.0,
            },
            inner_radius: 0.0,
            curve_distance_scaler: 10.0,
            doppler_scaler: 1.0,
            channel_count: 1,
        };
        let mut dsp_near = KraitX3DDspSettings::default();
        assert_eq!(
            X3DAudioCalculate(x3d_st, &listener, &right_near, 0, &mut dsp_near),
            KRAIT_STATUS_SUCCESS
        );
        assert!(dsp_near.matrix_coefficients[1] > dsp_near.matrix_coefficients[0]);
        assert!(dsp_near.doppler_factor > 1.0);

        let mut right_far = right_near;
        right_far.position = KraitVec3 {
            x: 25.0,
            y: 0.0,
            z: 0.0,
        };
        right_far.velocity = KraitVec3::default();
        let mut dsp_far = KraitX3DDspSettings::default();
        assert_eq!(
            X3DAudioCalculate(x3d_st, &listener, &right_far, 0, &mut dsp_far),
            KRAIT_STATUS_SUCCESS
        );
        assert!(dsp_far.matrix_coefficients[1] < dsp_near.matrix_coefficients[1]);
        X3DAudioRelease(x3d_st);

        let mut x3d_51: KraitX3DHandle = ptr::null_mut();
        assert_eq!(
            X3DAudioInitialize(0x3F, 343.5, &mut x3d_51),
            KRAIT_STATUS_SUCCESS
        );
        let front_emit = KraitX3DEmitter {
            orient_front: KraitVec3 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            },
            orient_top: KraitVec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            position: KraitVec3 {
                x: 0.0,
                y: 0.0,
                z: 5.0,
            },
            velocity: KraitVec3::default(),
            inner_radius: 0.0,
            curve_distance_scaler: 10.0,
            doppler_scaler: 1.0,
            channel_count: 1,
        };
        let mut dsp_51 = KraitX3DDspSettings::default();
        assert_eq!(
            X3DAudioCalculate(x3d_51, &listener, &front_emit, 0, &mut dsp_51),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(dsp_51.dst_channel_count, 6);
        assert!(dsp_51.matrix_coefficients[2] > 0.5);
        X3DAudioRelease(x3d_51);
    }
}

struct ReentrantCtx {
    voice: KraitXAudio2VoiceHandle,
    calls: u32,
}

unsafe extern "win64" fn reentrant_volume_fx(ctx: *mut c_void, _pcm: *mut f32, _frames: u64) {
    let rc = &mut *ctx.cast::<ReentrantCtx>();
    rc.calls += 1;
    let _ = XAudio2SetVoiceVolume(rc.voice, 0.75);
}

#[test]
fn infinite_loop_reentrant_xapo_and_24k_to_48k_resampling() {
    unsafe {
        let mut eng: KraitXAudio2Handle = ptr::null_mut();
        let mut mst: KraitXAudio2VoiceHandle = ptr::null_mut();
        let mut loop_v: KraitXAudio2VoiceHandle = ptr::null_mut();
        let mut rs_v: KraitXAudio2VoiceHandle = ptr::null_mut();

        assert_eq!(XAudio2Create(&mut eng, 0), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            XAudio2CreateMasteringVoice(eng, 2, 48_000, &mut mst),
            KRAIT_STATUS_SUCCESS
        );

        let f32_48k = KraitWaveFormatEx {
            format_tag: KRAIT_WAVE_FORMAT_IEEE_FLOAT,
            channels: 2,
            samples_per_sec: 48_000,
            avg_bytes_per_sec: 384_000,
            block_align: 8,
            bits_per_sample: 32,
            cb_size: 0,
        };
        assert_eq!(
            XAudio2CreateSourceVoice(eng, &f32_48k, ptr::null(), 0, &mut loop_v),
            KRAIT_STATUS_SUCCESS
        );

        let pulse = [0.5f32; 16 * 2];
        let inf_buf = KraitAudioBuffer {
            audio_data: pulse.as_ptr().cast::<u8>(),
            audio_bytes: (pulse.len() * core::mem::size_of::<f32>()) as u32,
            loop_begin: 0,
            loop_length: 16,
            loop_count: 255,
            ..Default::default()
        };
        assert_eq!(
            XAudio2SubmitSourceBuffer(loop_v, &inf_buf),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(XAudio2StartVoice(loop_v), KRAIT_STATUS_SUCCESS);

        let mut rctx = ReentrantCtx {
            voice: loop_v,
            calls: 0,
        };
        let rchain = [KraitXapoDesc {
            kind: KRAIT_XAPO_CUSTOM,
            enabled: 1,
            custom_cb: Some(reentrant_volume_fx),
            custom_ctx: (&mut rctx as *mut ReentrantCtx).cast::<c_void>(),
            ..Default::default()
        }];
        assert_eq!(
            XAudio2SetEffectChain(loop_v, rchain.as_ptr(), 1),
            KRAIT_STATUS_SUCCESS
        );

        let mut lout = vec![0.0f32; 64 * 2];
        assert_eq!(XAudio2RenderFrames(eng, lout.as_mut_ptr(), 64), 64);
        assert_eq!(rctx.calls, 1);
        assert!(lout[63 * 2] > 0.1);
        XAudio2DestroyVoice(loop_v);

        let f32_24k = KraitWaveFormatEx {
            format_tag: KRAIT_WAVE_FORMAT_IEEE_FLOAT,
            channels: 1,
            samples_per_sec: 24_000,
            avg_bytes_per_sec: 96_000,
            block_align: 4,
            bits_per_sample: 32,
            cb_size: 0,
        };
        assert_eq!(
            XAudio2CreateSourceVoice(eng, &f32_24k, ptr::null(), 0, &mut rs_v),
            KRAIT_STATUS_SUCCESS
        );
        let src24 = vec![0.5f32; 100];
        let b24 = KraitAudioBuffer {
            audio_data: src24.as_ptr().cast::<u8>(),
            audio_bytes: (src24.len() * core::mem::size_of::<f32>()) as u32,
            ..Default::default()
        };
        assert_eq!(XAudio2SubmitSourceBuffer(rs_v, &b24), KRAIT_STATUS_SUCCESS);
        assert_eq!(XAudio2StartVoice(rs_v), KRAIT_STATUS_SUCCESS);

        let mut rout = vec![0.0f32; 256 * 2];
        let rframes = XAudio2RenderFrames(eng, rout.as_mut_ptr(), 256);
        assert!((190..=210).contains(&rframes), "got rframes={rframes}");

        XAudio2DestroyVoice(rs_v);
        XAudio2DestroyVoice(mst);
        XAudio2Release(eng);
    }
}

#[test]
fn spatial_audio_714_binaural_itd_eos_and_nan_sanitization() {
    unsafe {
        let mut sa_client: KraitSpatialAudioClientHandle = ptr::null_mut();
        assert_eq!(
            KraitSpatialAudioClientCreate(&mut sa_client),
            KRAIT_STATUS_SUCCESS
        );

        let (mut max_dyn, mut native_mask) = (0u32, 0u32);
        assert_eq!(
            KraitSpatialAudioGetMaxDynamicObjectCount(sa_client, &mut max_dyn),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(max_dyn, 128);
        assert_eq!(
            KraitSpatialAudioGetNativeStaticMask(sa_client, &mut native_mask),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(native_mask, KRAIT_AUDIO_OBJECT_TYPE_MASK_7_1_4);

        let sa_fmt = KraitWaveFormatEx {
            format_tag: KRAIT_WAVE_FORMAT_IEEE_FLOAT,
            channels: 1,
            samples_per_sec: 48_000,
            avg_bytes_per_sec: 192_000,
            block_align: 4,
            bits_per_sample: 32,
            cb_size: 0,
        };
        assert_eq!(
            KraitSpatialAudioIsFormatSupported(sa_client, &sa_fmt),
            KRAIT_STATUS_SUCCESS
        );

        let mut sa_stream: KraitSpatialAudioStreamHandle = ptr::null_mut();
        assert_eq!(
            KraitSpatialAudioActivateStream(sa_client, 48_000, 16, native_mask, &mut sa_stream),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            KraitSpatialAudioStreamStart(sa_stream),
            KRAIT_STATUS_SUCCESS
        );

        let (mut avail_dyn, mut block_frames) = (0u32, 0u32);
        assert_eq!(
            KraitSpatialAudioStreamBeginUpdatingObjects(
                sa_stream,
                &mut avail_dyn,
                &mut block_frames
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(avail_dyn, 16);
        assert_eq!(block_frames, 480);

        let mut obj_left: KraitSpatialAudioObjectHandle = ptr::null_mut();
        assert_eq!(
            KraitSpatialAudioActivateObject(
                sa_stream,
                KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC,
                &mut obj_left
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            KraitSpatialAudioObjectSetPosition(obj_left, -4.0, 0.5, 0.0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            KraitSpatialAudioObjectSetVolume(obj_left, 1.0),
            KRAIT_STATUS_SUCCESS
        );

        let mut buf_l: *mut f32 = ptr::null_mut();
        let mut len_l = 0u32;
        assert_eq!(
            KraitSpatialAudioObjectGetBuffer(obj_left, &mut buf_l, &mut len_l),
            KRAIT_STATUS_SUCCESS
        );
        *buf_l = 1.0;
        assert_eq!(
            KraitSpatialAudioStreamEndUpdatingObjects(sa_stream),
            KRAIT_STATUS_SUCCESS
        );

        let mut sa_pcm = vec![0.0f32; 480 * 2];
        assert_eq!(
            KraitSpatialAudioStreamRenderStereo(sa_stream, sa_pcm.as_mut_ptr(), 480),
            480
        );

        let (mut energy_l, mut energy_r) = (0.0f32, 0.0f32);
        let (mut peak_l, mut peak_r) = (0usize, 0usize);
        for i in 0..480 {
            energy_l += sa_pcm[i * 2].abs();
            energy_r += sa_pcm[i * 2 + 1].abs();
            if sa_pcm[i * 2].abs() > sa_pcm[peak_l * 2].abs() {
                peak_l = i;
            }
            if sa_pcm[i * 2 + 1].abs() > sa_pcm[peak_r * 2 + 1].abs() {
                peak_r = i;
            }
        }
        assert!(energy_l > energy_r * 5.0 && peak_l <= peak_r);

        let mut obj_right: KraitSpatialAudioObjectHandle = ptr::null_mut();
        assert_eq!(
            KraitSpatialAudioActivateObject(
                sa_stream,
                KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC,
                &mut obj_right
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            KraitSpatialAudioObjectSetPosition(obj_right, 8.0, 0.0, 0.0),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            KraitSpatialAudioObjectSetEndOfStream(obj_right, 16),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            KraitSpatialAudioObjectSetEndOfStream(obj_left, 16),
            KRAIT_STATUS_SUCCESS
        );

        let mut buf_r: *mut f32 = ptr::null_mut();
        let mut len_r = 0u32;
        assert_eq!(
            KraitSpatialAudioObjectGetBuffer(obj_right, &mut buf_r, &mut len_r),
            KRAIT_STATUS_SUCCESS
        );
        std::slice::from_raw_parts_mut(buf_r, 16).fill(0.5);
        assert_eq!(
            KraitSpatialAudioStreamRenderStereo(sa_stream, sa_pcm.as_mut_ptr(), 480),
            480
        );
        assert_eq!(
            KraitSpatialAudioStreamBeginUpdatingObjects(
                sa_stream,
                &mut avail_dyn,
                &mut block_frames
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(avail_dyn, 16);
        assert_eq!(
            KraitSpatialAudioStreamEndUpdatingObjects(sa_stream),
            KRAIT_STATUS_SUCCESS
        );

        let mut obj_nan: KraitSpatialAudioObjectHandle = ptr::null_mut();
        assert_eq!(
            KraitSpatialAudioActivateObject(
                sa_stream,
                KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC,
                &mut obj_nan
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            KraitSpatialAudioObjectSetPosition(obj_nan, f32::INFINITY, f32::NAN, 1.0),
            KRAIT_STATUS_SUCCESS
        );
        let mut buf_nan: *mut f32 = ptr::null_mut();
        let mut len_nan = 0u32;
        assert_eq!(
            KraitSpatialAudioObjectGetBuffer(obj_nan, &mut buf_nan, &mut len_nan),
            KRAIT_STATUS_SUCCESS
        );
        let nan_slice = std::slice::from_raw_parts_mut(buf_nan, 2);
        nan_slice[0] = f32::NAN;
        nan_slice[1] = 0.5;
        assert_eq!(
            KraitSpatialAudioStreamRenderStereo(sa_stream, sa_pcm.as_mut_ptr(), 64),
            64
        );
        for s in &sa_pcm[..64 * 2] {
            assert!(s.is_finite());
        }

        KraitSpatialAudioObjectRelease(obj_nan);
        KraitSpatialAudioObjectRelease(obj_right);
        KraitSpatialAudioObjectRelease(obj_left);
        assert_eq!(KraitSpatialAudioStreamStop(sa_stream), KRAIT_STATUS_SUCCESS);
        KraitSpatialAudioStreamRelease(sa_stream);
        KraitSpatialAudioClientRelease(sa_client);
    }
}

#[test]
fn voice_submix_teardown_and_stream_before_object_release_safety() {
    unsafe {
        let mut engine: KraitXAudio2Handle = ptr::null_mut();
        let mut submix: KraitXAudio2VoiceHandle = ptr::null_mut();
        let mut src: KraitXAudio2VoiceHandle = ptr::null_mut();
        assert_eq!(XAudio2Create(&mut engine, 0), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            XAudio2CreateSubmixVoice(engine, 2, 48_000, &mut submix),
            KRAIT_STATUS_SUCCESS
        );

        let bad_fmt = KraitWaveFormatEx {
            format_tag: 0x9999,
            channels: 2,
            samples_per_sec: 48_000,
            ..Default::default()
        };
        assert_eq!(
            XAudio2CreateSourceVoice(engine, &bad_fmt, ptr::null(), 0, &mut src),
            KRAIT_STATUS_NOT_SUPPORTED
        );
        assert_eq!(
            XAudio2CreateSourceVoice(engine, ptr::null(), ptr::null(), 0, &mut src),
            KRAIT_STATUS_INVALID_PARAMETER
        );

        let pcm_fmt = KraitWaveFormatEx {
            format_tag: KRAIT_WAVE_FORMAT_PCM,
            channels: 1,
            samples_per_sec: 48_000,
            bits_per_sample: 16,
            ..Default::default()
        };
        assert_eq!(
            XAudio2CreateSourceVoice(engine, &pcm_fmt, ptr::null(), 0, &mut src),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(XAudio2SetOutputVoice(src, submix), KRAIT_STATUS_SUCCESS);

        // Destroying the target submix must clear routing safely and double-destroy must be a no-op.
        XAudio2DestroyVoice(submix);
        XAudio2DestroyVoice(submix);
        let samples = [16_384i16; 32];
        let buf = KraitAudioBuffer {
            audio_data: samples.as_ptr().cast::<u8>(),
            audio_bytes: (samples.len() * 2) as u32,
            ..Default::default()
        };
        assert_eq!(XAudio2SubmitSourceBuffer(src, &buf), KRAIT_STATUS_SUCCESS);
        assert_eq!(XAudio2StartVoice(src), KRAIT_STATUS_SUCCESS);
        let mut out = vec![0.0f32; 32 * 2];
        assert_eq!(XAudio2RenderFrames(engine, out.as_mut_ptr(), 32), 32);
        assert!(out[0] > 0.4);
        XAudio2DestroyVoice(src);
        XAudio2DestroyVoice(src);
        XAudio2Release(engine);

        // Releasing a SpatialAudioStream before its objects must remain safe.
        let mut client: KraitSpatialAudioClientHandle = ptr::null_mut();
        let mut stream: KraitSpatialAudioStreamHandle = ptr::null_mut();
        let mut obj: KraitSpatialAudioObjectHandle = ptr::null_mut();
        assert_eq!(
            KraitSpatialAudioClientCreate(&mut client),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            KraitSpatialAudioActivateStream(
                client,
                48_000,
                4,
                KRAIT_AUDIO_OBJECT_TYPE_MASK_7_1_4,
                &mut stream
            ),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(
            KraitSpatialAudioActivateObject(stream, KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC, &mut obj),
            KRAIT_STATUS_SUCCESS
        );
        KraitSpatialAudioStreamRelease(stream);
        assert_eq!(
            KraitSpatialAudioObjectSetPosition(obj, 1.0, 2.0, 3.0),
            KRAIT_STATUS_SUCCESS
        );
        KraitSpatialAudioObjectRelease(obj);
        KraitSpatialAudioClientRelease(client);
    }
}

#[test]
fn linux_audio_sink_null_fallback_and_engine_toggle() {
    let mut null_sink = LinuxAudioSink::open_null(48_000, 2);
    assert_eq!(null_sink.backend(), AudioSinkBackend::Null);
    assert_eq!(null_sink.write_interleaved_f32(&[0.0; 128]).unwrap(), 64);
    assert_eq!(null_sink.frames_written(), 64);

    unsafe {
        std::env::set_var("KRAIT_AUDIO_SINK", "null");
        let mut eng: KraitXAudio2Handle = ptr::null_mut();
        assert_eq!(XAudio2Create(&mut eng, 0), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            XAudio2GetAudioSinkBackend(eng),
            AudioSinkBackend::Null as u32
        );
        assert_eq!(XAudio2SetAudioOutputEnabled(eng, 1), KRAIT_STATUS_SUCCESS);
        assert_eq!(
            XAudio2GetAudioSinkBackend(eng),
            AudioSinkBackend::Null as u32
        );
        assert_eq!(XAudio2SetAudioOutputEnabled(eng, 0), KRAIT_STATUS_SUCCESS);
        XAudio2Release(eng);
        std::env::remove_var("KRAIT_AUDIO_SINK");
    }
}
