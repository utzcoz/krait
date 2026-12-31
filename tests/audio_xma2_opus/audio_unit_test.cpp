// SPDX-License-Identifier: GPL-3.0-only
#include "krait_test_assert.hpp"
#include <opus/opus.h>

#include <cmath>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <vector>

#include "krait/xaudio2_x.hpp"

int main() {
    /* 1. Opus encode -> XboxOpusDecoder decode SNR + PlayBegin/Loop window check. */
    constexpr uint32_t kRate = 48000;
    constexpr uint32_t kCh = 2;
    constexpr int kFrame = 960; /* 20 ms */
    constexpr int kNumFrames = 5;

    int err = OPUS_OK;
    OpusEncoder* enc = opus_encoder_create(kRate, kCh, OPUS_APPLICATION_AUDIO, &err);
    KRAIT_CHECK(enc && err == OPUS_OK);

    std::vector<float> orig(kFrame * kNumFrames * kCh);
    std::vector<uint8_t> framed;
    constexpr double kPi = 3.14159265358979323846;

    for (int f = 0; f < kNumFrames; ++f) {
        std::vector<float> chunk(kFrame * kCh);
        for (int i = 0; i < kFrame; ++i) {
            const double t = static_cast<double>(f * kFrame + i) / kRate;
            const float s = static_cast<float>(0.5 * std::sin(2.0 * kPi * 440.0 * t));
            chunk[i * 2 + 0] = s;
            chunk[i * 2 + 1] = -s;
            orig[(f * kFrame + i) * 2 + 0] = s;
            orig[(f * kFrame + i) * 2 + 1] = -s;
        }
        uint8_t pkt[4000]{};
        const int bytes = opus_encode_float(enc, chunk.data(), kFrame, pkt, sizeof(pkt));
        KRAIT_CHECK(bytes > 0);
        const uint32_t len = static_cast<uint32_t>(bytes);
        const uint8_t* lb = reinterpret_cast<const uint8_t*>(&len);
        framed.insert(framed.end(), lb, lb + 4);
        framed.insert(framed.end(), pkt, pkt + bytes);
    }
    opus_encoder_destroy(enc);

    KraitXAudio2Handle engine = nullptr;
    KraitXAudio2VoiceHandle master = nullptr;
    KraitXAudio2VoiceHandle submix = nullptr;
    KraitXAudio2VoiceHandle opus_voice = nullptr;
    KRAIT_CHECK(XAudio2Create(&engine, 0) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XAudio2CreateMasteringVoice(engine, 2, kRate, &master) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XAudio2CreateSubmixVoice(engine, 2, kRate, &submix) == KRAIT_STATUS_SUCCESS);

    KraitWaveFormatEx opus_fmt{};
    opus_fmt.format_tag = KRAIT_WAVE_FORMAT_XBOX_OPUS;
    opus_fmt.channels = kCh;
    opus_fmt.samples_per_sec = kRate;
    KRAIT_CHECK(XAudio2CreateSourceVoice(engine, &opus_fmt, nullptr, 0, &opus_voice) == KRAIT_STATUS_SUCCESS);

    KraitAudioBuffer ab{};
    ab.audio_data = framed.data();
    ab.audio_bytes = static_cast<uint32_t>(framed.size());
    KRAIT_CHECK(XAudio2SubmitSourceBuffer(opus_voice, &ab) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XAudio2StartVoice(opus_voice) == KRAIT_STATUS_SUCCESS);

    std::vector<float> rendered(orig.size(), 0.0f);
    const uint64_t got = XAudio2RenderFrames(engine, rendered.data(), kFrame * kNumFrames);
    KRAIT_CHECK(got == static_cast<uint64_t>(kFrame * kNumFrames));

    /* Find best Opus codec delay alignment (typically 312 samples at 48 kHz) and verify SNR. */
    double best_snr = -100.0;
    for (int lag = 0; lag <= 600; ++lag) {
        double sig = 0.0, noise = 0.0;
        const size_t n = static_cast<size_t>(kFrame * (kNumFrames - 1));
        for (size_t i = 0; i < n; ++i) {
            const double ref = orig[i * 2];
            const double dec = rendered[(i + lag) * 2];
            sig += ref * ref;
            noise += (ref - dec) * (ref - dec);
        }
        if (noise > 0.0) {
            const double snr = 10.0 * std::log10(sig / noise);
            if (snr > best_snr)
                best_snr = snr;
        }
    }
    KRAIT_CHECK(best_snr > 30.0);
    std::cout << "[OK] Xbox Opus (0x704F) decode SNR=" << best_snr << " dB\n";

    /* 2. Exact PlayBegin/PlayLength/LoopBegin/LoopLength/LoopCount sample counts. */
    std::vector<float> ramp(200);
    for (size_t i = 0; i < 100; ++i) {
        ramp[i * 2 + 0] = static_cast<float>(i);
        ramp[i * 2 + 1] = static_cast<float>(i);
    }
    const auto win = krait::audio::ApplyPlayAndLoopWindow(ramp.data(), 100, 2, 10, 40, 20, 10, 2);
    /* Expect [10..30) (20) + 2*[20..30) (20) + [30..50) (20) = 60 frames = 120 floats. */
    KRAIT_CHECK(win.size() == 120);
    KRAIT_CHECK(win[0] == 10.0f && win[40] == 20.0f && win[60] == 20.0f && win[80] == 30.0f);
    /* play_begin >= loop_end must never emit frames before play_begin. */
    const auto win_clamped = krait::audio::ApplyPlayAndLoopWindow(ramp.data(), 100, 2, 40, 20, 0, 10, 3);
    KRAIT_CHECK(win_clamped.size() == 40 && win_clamped[0] == 40.0f && win_clamped[38] == 59.0f);
    /* Infinite loop count constants must remain bounded without OOM. */
    const auto win_inf = krait::audio::ApplyPlayAndLoopWindow(ramp.data(), 100, 2, 0, 100, 0, 100, 255u);
    KRAIT_CHECK(!win_inf.empty());
    static_assert(sizeof(KraitWaveFormatEx) == 18, "packed WAVEFORMATEX");
    static_assert(sizeof(KraitXma2WaveFormatEx) == 52, "packed XMA2WAVEFORMATEX");
    std::cout << "[OK] Exact PlayBegin/PlayLength/LoopBegin/LoopLength/LoopCount windowing\n";

    /* 3. WAVE_FORMAT_XMA2 (0x0166) libavcodec decoder availability and lifecycle. */
    KRAIT_CHECK(krait::audio::Xma2Decoder::CodecAvailable());
    KraitWaveFormatEx xma_fmt{};
    xma_fmt.format_tag = KRAIT_WAVE_FORMAT_XMA2;
    xma_fmt.channels = 2;
    xma_fmt.samples_per_sec = 48000;
    xma_fmt.block_align = 2048;
    std::vector<uint8_t> extradata(34, 0);
    extradata[0] = 1; /* num_streams = 1 (little-endian uint16_t) */
    extradata[1] = 0;
    KraitXAudio2VoiceHandle xma_voice = nullptr;
    KRAIT_CHECK(XAudio2CreateSourceVoice(engine, &xma_fmt, extradata.data(), static_cast<uint32_t>(extradata.size()),
                                         &xma_voice) == KRAIT_STATUS_SUCCESS);
    XAudio2DestroyVoice(xma_voice);
    std::cout << "[OK] WAVE_FORMAT_XMA2 (0x0166) libavcodec decoder initialized cleanly\n";

    /* 4. 5.1 / 7.1 spatial downmix to stereo. */
    const float f51[6] = {1.0f, 0.0f, 1.0f, 0.5f, 1.0f, 0.0f};
    float dl = 0.0f, dr = 0.0f;
    krait::audio::DownmixFrameToStereo(f51, 6, dl, dr);
    KRAIT_CHECK(dl > 2.4f && dr > 0.7f && dl > dr);
    const float f71[8] = {0.0f, 1.0f, 1.0f, 0.0f, 0.0f, 1.0f, 0.0f, 1.0f};
    krait::audio::DownmixFrameToStereo(f71, 8, dl, dr);
    KRAIT_CHECK(dr > 3.1f && dr > dl);
    std::cout << "[OK] 5.1 and 7.1 spatial downmix to stereo\n";

    XAudio2DestroyVoice(opus_voice);

    /* 5. Async Opus decode + submix routing + XAPO effect chain (Gain, Reverb, Volume Meter, Custom). */
    KraitXAudio2VoiceHandle async_voice = nullptr;
    KRAIT_CHECK(XAudio2CreateSourceVoice(engine, &opus_fmt, nullptr, 0, &async_voice) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XAudio2SetOutputVoice(async_voice, submix) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XAudio2SubmitSourceBufferAsync(async_voice, &ab) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XAudio2FlushAsyncDecode(engine) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XAudio2StartVoice(async_voice) == KRAIT_STATUS_SUCCESS);

    uint32_t custom_calls = 0;
    auto custom_fx = [](void* ctx, float* pcm, uint64_t frames) KRAIT_MS_ABI {
        *static_cast<uint32_t*>(ctx) += 1u;
        for (uint64_t i = 0; i < frames * 2u; ++i) {
            pcm[i] *= 0.5f;
        }
    };
    KraitXapoDesc chain[4]{};
    chain[0] = {KRAIT_XAPO_GAIN, 1u, 1.5f, 0.0f, nullptr, nullptr};
    chain[1] = {KRAIT_XAPO_REVERB, 1u, 0.25f, 0.45f, nullptr, nullptr};
    chain[2] = {KRAIT_XAPO_CUSTOM, 1u, 0.0f, 0.0f, +custom_fx, &custom_calls};
    chain[3] = {KRAIT_XAPO_VOLUME_METER, 1u, 0.0f, 0.0f, nullptr, nullptr};
    KRAIT_CHECK(XAudio2SetEffectChain(submix, chain, 4u) == KRAIT_STATUS_SUCCESS);

    std::vector<float> fx_out(orig.size(), 0.0f);
    const uint64_t fx_frames = XAudio2RenderFrames(engine, fx_out.data(), kFrame * kNumFrames);
    KRAIT_CHECK(fx_frames == static_cast<uint64_t>(kFrame * kNumFrames));
    KRAIT_CHECK(custom_calls == 1u);
    float rms_l = 0.0f, rms_r = 0.0f;
    KRAIT_CHECK(XAudio2GetLastVolumeMeterRms(submix, &rms_l, &rms_r) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(rms_l > 0.05f && rms_r > 0.05f);
    XAudio2DestroyVoice(async_voice);
    std::cout << "[OK] Async Opus decode, submix routing, and XAPO chain (RMS=" << rms_l << ")\n";

    /* 6. X3DAudio attenuation, stereo/5.1 panning, and Doppler shift. */
    KraitX3DHandle x3d_st = nullptr;
    KRAIT_CHECK(X3DAudioInitialize(0x3u, 343.5f, &x3d_st) == KRAIT_STATUS_SUCCESS);
    KraitX3DListener listener{{0.0f, 0.0f, 1.0f}, {0.0f, 1.0f, 0.0f}, {0.0f, 0.0f, 0.0f}, {0.0f, 0.0f, 0.0f}};
    KraitX3DEmitter right_near{
        {0.0f, 0.0f, -1.0f}, {0.0f, 1.0f, 0.0f}, {5.0f, 0.0f, 0.0f}, {-20.0f, 0.0f, 0.0f}, 0.0f, 10.0f, 1.0f, 1u};
    KraitX3DDspSettings dsp_near{};
    KRAIT_CHECK(X3DAudioCalculate(x3d_st, &listener, &right_near, 0u, &dsp_near) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(dsp_near.matrix_coefficients[1] > dsp_near.matrix_coefficients[0]);
    KRAIT_CHECK(dsp_near.doppler_factor > 1.0f);

    KraitX3DEmitter right_far = right_near;
    right_far.position = {25.0f, 0.0f, 0.0f};
    right_far.velocity = {0.0f, 0.0f, 0.0f};
    KraitX3DDspSettings dsp_far{};
    KRAIT_CHECK(X3DAudioCalculate(x3d_st, &listener, &right_far, 0u, &dsp_far) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(dsp_far.matrix_coefficients[1] < dsp_near.matrix_coefficients[1]);
    X3DAudioRelease(x3d_st);

    KraitX3DHandle x3d_51 = nullptr;
    KRAIT_CHECK(X3DAudioInitialize(0x3Fu, 343.5f, &x3d_51) == KRAIT_STATUS_SUCCESS);
    KraitX3DEmitter front_emit{
        {0.0f, 0.0f, -1.0f}, {0.0f, 1.0f, 0.0f}, {0.0f, 0.0f, 5.0f}, {0.0f, 0.0f, 0.0f}, 0.0f, 10.0f, 1.0f, 1u};
    KraitX3DDspSettings dsp_51{};
    KRAIT_CHECK(X3DAudioCalculate(x3d_51, &listener, &front_emit, 0u, &dsp_51) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(dsp_51.dst_channel_count == 6u && dsp_51.matrix_coefficients[2] > 0.5f);
    X3DAudioRelease(x3d_51);
    std::cout << "[OK] X3DAudio stereo/5.1 panning, distance attenuation, and Doppler verified\n";

    XAudio2DestroyVoice(submix);
    XAudio2DestroyVoice(master);
    XAudio2Release(engine);

    /* 6b. Infinite loop playback, 24 kHz -> 48 kHz resampling, re-entrant XAPO, and X3D NaN rejection. */
    {
        KraitX3DHandle bad_x3d = nullptr;
        KRAIT_CHECK(X3DAudioInitialize(0x3u, NAN, &bad_x3d) == KRAIT_STATUS_INVALID_PARAMETER);

        KraitXAudio2Handle eng2 = nullptr;
        KraitXAudio2VoiceHandle mst2 = nullptr;
        KraitXAudio2VoiceHandle loop_v = nullptr;
        KraitXAudio2VoiceHandle rs_v = nullptr;
        KRAIT_CHECK(XAudio2Create(&eng2, 0) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(XAudio2CreateMasteringVoice(eng2, 2, 48000u, &mst2) == KRAIT_STATUS_SUCCESS);

        KraitWaveFormatEx f32_48k{KRAIT_WAVE_FORMAT_IEEE_FLOAT, 2u, 48000u, 384000u, 8u, 32u, 0u};
        KRAIT_CHECK(XAudio2CreateSourceVoice(eng2, &f32_48k, nullptr, 0, &loop_v) == KRAIT_STATUS_SUCCESS);
        std::vector<float> pulse(16 * 2, 0.5f);
        KraitAudioBuffer inf_buf{};
        inf_buf.audio_data = reinterpret_cast<const uint8_t*>(pulse.data());
        inf_buf.audio_bytes = static_cast<uint32_t>(pulse.size() * sizeof(float));
        inf_buf.loop_begin = 0u;
        inf_buf.loop_length = 16u;
        inf_buf.loop_count = 255u; /* XAUDIO2_LOOP_INFINITE */
        KRAIT_CHECK(XAudio2SubmitSourceBuffer(loop_v, &inf_buf) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(XAudio2StartVoice(loop_v) == KRAIT_STATUS_SUCCESS);

        struct ReentrantCtx {
            KraitXAudio2VoiceHandle voice = nullptr;
            uint32_t calls = 0;
        } rctx{loop_v, 0};
        auto reentrant_fx = [](void* ctx, float*, uint64_t) KRAIT_MS_ABI {
            auto* rc = static_cast<ReentrantCtx*>(ctx);
            rc->calls += 1u;
            (void)XAudio2SetVoiceVolume(rc->voice, 0.75f);
        };
        KraitXapoDesc rchain[1]{{KRAIT_XAPO_CUSTOM, 1u, 0.0f, 0.0f, +reentrant_fx, &rctx}};
        KRAIT_CHECK(XAudio2SetEffectChain(loop_v, rchain, 1u) == KRAIT_STATUS_SUCCESS);

        std::vector<float> lout(64 * 2, 0.0f);
        KRAIT_CHECK(XAudio2RenderFrames(eng2, lout.data(), 64) == 64u);
        KRAIT_CHECK(rctx.calls == 1u && lout[63 * 2] > 0.1f);
        XAudio2DestroyVoice(loop_v);

        /* 24 kHz -> 48 kHz linear resampling doubles rendered frame count. */
        KraitWaveFormatEx f32_24k{KRAIT_WAVE_FORMAT_IEEE_FLOAT, 1u, 24000u, 96000u, 4u, 32u, 0u};
        KRAIT_CHECK(XAudio2CreateSourceVoice(eng2, &f32_24k, nullptr, 0, &rs_v) == KRAIT_STATUS_SUCCESS);
        std::vector<float> src24(100, 0.5f);
        KraitAudioBuffer b24{};
        b24.audio_data = reinterpret_cast<const uint8_t*>(src24.data());
        b24.audio_bytes = static_cast<uint32_t>(src24.size() * sizeof(float));
        KRAIT_CHECK(XAudio2SubmitSourceBuffer(rs_v, &b24) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(XAudio2StartVoice(rs_v) == KRAIT_STATUS_SUCCESS);
        std::vector<float> rout(256 * 2, 0.0f);
        const uint64_t rframes = XAudio2RenderFrames(eng2, rout.data(), 256);
        KRAIT_CHECK(rframes >= 190u && rframes <= 210u);
        XAudio2DestroyVoice(rs_v);
        XAudio2DestroyVoice(mst2);
        XAudio2Release(eng2);
        std::cout << "[OK] Infinite loop, re-entrant XAPO, 24k->48k resampling, and X3D NaN guard\n";
    }

    /* 7. 7.1.4 bed downmix and 3D dynamic Spatial Audio binaural object rendering. */
    const float f714[12] = {0.5f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f, 1.0f, 0.0f};
    krait::audio::DownmixFrameToStereo(f714, 12, dl, dr);
    KRAIT_CHECK(dl > 1.6f && dr < 0.01f);

    KraitSpatialAudioClientHandle sa_client = nullptr;
    KRAIT_CHECK(KraitSpatialAudioClientCreate(&sa_client) == KRAIT_STATUS_SUCCESS);
    uint32_t max_dyn = 0u, native_mask = 0u;
    KRAIT_CHECK(KraitSpatialAudioGetMaxDynamicObjectCount(sa_client, &max_dyn) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(max_dyn == 128u);
    KRAIT_CHECK(KraitSpatialAudioGetNativeStaticMask(sa_client, &native_mask) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(native_mask == KRAIT_AUDIO_OBJECT_TYPE_MASK_7_1_4);
    KraitWaveFormatEx sa_fmt{KRAIT_WAVE_FORMAT_IEEE_FLOAT, 1u, 48000u, 192000u, 4u, 32u, 0u};
    KRAIT_CHECK(KraitSpatialAudioIsFormatSupported(sa_client, &sa_fmt) == KRAIT_STATUS_SUCCESS);

    KraitSpatialAudioStreamHandle sa_stream = nullptr;
    KRAIT_CHECK(KraitSpatialAudioActivateStream(sa_client, 48000u, 16u, native_mask, &sa_stream) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(KraitSpatialAudioStreamStart(sa_stream) == KRAIT_STATUS_SUCCESS);

    uint32_t avail_dyn = 0u, block_frames = 0u;
    KRAIT_CHECK(KraitSpatialAudioStreamBeginUpdatingObjects(sa_stream, &avail_dyn, &block_frames) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(avail_dyn == 16u && block_frames == 480u);

    KraitSpatialAudioObjectHandle obj_left = nullptr, obj_right = nullptr;
    KRAIT_CHECK(KraitSpatialAudioActivateObject(sa_stream, KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC, &obj_left) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(KraitSpatialAudioObjectSetPosition(obj_left, -4.0f, 0.5f, 0.0f) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(KraitSpatialAudioObjectSetVolume(obj_left, 1.0f) == KRAIT_STATUS_SUCCESS);

    float* buf_l = nullptr;
    uint32_t len_l = 0u;
    KRAIT_CHECK(KraitSpatialAudioObjectGetBuffer(obj_left, &buf_l, &len_l) == KRAIT_STATUS_SUCCESS);
    buf_l[0] = 1.0f;
    KRAIT_CHECK(KraitSpatialAudioStreamEndUpdatingObjects(sa_stream) == KRAIT_STATUS_SUCCESS);

    std::vector<float> sa_pcm(480u * 2u, 0.0f);
    KRAIT_CHECK(KraitSpatialAudioStreamRenderStereo(sa_stream, sa_pcm.data(), 480u) == 480u);
    float energy_l = 0.0f, energy_r = 0.0f;
    size_t peak_l = 0u, peak_r = 0u;
    for (size_t i = 0; i < 480u; ++i) {
        energy_l += std::abs(sa_pcm[i * 2u]);
        energy_r += std::abs(sa_pcm[i * 2u + 1u]);
        if (std::abs(sa_pcm[i * 2u]) > std::abs(sa_pcm[peak_l * 2u]))
            peak_l = i;
        if (std::abs(sa_pcm[i * 2u + 1u]) > std::abs(sa_pcm[peak_r * 2u + 1u]))
            peak_r = i;
    }
    KRAIT_CHECK(energy_l > energy_r * 5.0f && peak_l <= peak_r);

    /* Right-side dynamic object + EndOfStream auto-release. */
    KRAIT_CHECK(KraitSpatialAudioActivateObject(sa_stream, KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC, &obj_right) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(KraitSpatialAudioObjectSetPosition(obj_right, 8.0f, 0.0f, 0.0f) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(KraitSpatialAudioObjectSetEndOfStream(obj_right, 16u) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(KraitSpatialAudioObjectSetEndOfStream(obj_left, 16u) == KRAIT_STATUS_SUCCESS);
    float* buf_r = nullptr;
    uint32_t len_r = 0u;
    KRAIT_CHECK(KraitSpatialAudioObjectGetBuffer(obj_right, &buf_r, &len_r) == KRAIT_STATUS_SUCCESS);
    std::fill_n(buf_r, 16u, 0.5f);
    KRAIT_CHECK(KraitSpatialAudioStreamRenderStereo(sa_stream, sa_pcm.data(), 480u) == 480u);
    KRAIT_CHECK(KraitSpatialAudioStreamBeginUpdatingObjects(sa_stream, &avail_dyn, &block_frames) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(avail_dyn == 16u);
    KRAIT_CHECK(KraitSpatialAudioStreamEndUpdatingObjects(sa_stream) == KRAIT_STATUS_SUCCESS);

    /* Non-finite position/sample inputs must yield finite output and never poison later blocks. */
    KraitSpatialAudioObjectHandle obj_nan = nullptr;
    KRAIT_CHECK(KraitSpatialAudioActivateObject(sa_stream, KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC, &obj_nan) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(KraitSpatialAudioObjectSetPosition(obj_nan, INFINITY, NAN, 1.0f) == KRAIT_STATUS_SUCCESS);
    float* buf_nan = nullptr;
    uint32_t len_nan = 0u;
    KRAIT_CHECK(KraitSpatialAudioObjectGetBuffer(obj_nan, &buf_nan, &len_nan) == KRAIT_STATUS_SUCCESS);
    buf_nan[0] = NAN;
    buf_nan[1] = 0.5f;
    KRAIT_CHECK(KraitSpatialAudioStreamRenderStereo(sa_stream, sa_pcm.data(), 64u) == 64u);
    for (size_t i = 0; i < 64u * 2u; ++i) {
        KRAIT_CHECK(std::isfinite(sa_pcm[i]));
    }
    KraitSpatialAudioObjectRelease(obj_nan);

    KRAIT_CHECK(KraitSpatialAudioStreamStop(sa_stream) == KRAIT_STATUS_SUCCESS);
    KraitSpatialAudioStreamRelease(sa_stream);
    KraitSpatialAudioClientRelease(sa_client);
    std::cout << "[OK] Spatial Audio 7.1.4 bed downmix and 3D binaural dynamic objects verified\n";
    return 0;
}
