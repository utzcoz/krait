// SPDX-License-Identifier: GPL-3.0-only
#include <opus/opus.h>

#include <cassert>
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
    assert(enc && err == OPUS_OK);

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
        assert(bytes > 0);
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
    assert(XAudio2Create(&engine, 0) == KRAIT_STATUS_SUCCESS);
    assert(XAudio2CreateMasteringVoice(engine, 2, kRate, &master) == KRAIT_STATUS_SUCCESS);
    assert(XAudio2CreateSubmixVoice(engine, 2, kRate, &submix) == KRAIT_STATUS_SUCCESS);

    KraitWaveFormatEx opus_fmt{};
    opus_fmt.format_tag = KRAIT_WAVE_FORMAT_XBOX_OPUS;
    opus_fmt.channels = kCh;
    opus_fmt.samples_per_sec = kRate;
    assert(XAudio2CreateSourceVoice(engine, &opus_fmt, nullptr, 0, &opus_voice) == KRAIT_STATUS_SUCCESS);

    KraitAudioBuffer ab{};
    ab.audio_data = framed.data();
    ab.audio_bytes = static_cast<uint32_t>(framed.size());
    assert(XAudio2SubmitSourceBuffer(opus_voice, &ab) == KRAIT_STATUS_SUCCESS);
    assert(XAudio2StartVoice(opus_voice) == KRAIT_STATUS_SUCCESS);

    std::vector<float> rendered(orig.size(), 0.0f);
    const uint64_t got = XAudio2RenderFrames(engine, rendered.data(), kFrame * kNumFrames);
    assert(got == static_cast<uint64_t>(kFrame * kNumFrames));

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
    assert(best_snr > 30.0);
    std::cout << "[OK] Xbox Opus (0x704F) decode SNR=" << best_snr << " dB\n";

    /* 2. Exact PlayBegin/PlayLength/LoopBegin/LoopLength/LoopCount sample counts. */
    std::vector<float> ramp(200);
    for (size_t i = 0; i < 100; ++i) {
        ramp[i * 2 + 0] = static_cast<float>(i);
        ramp[i * 2 + 1] = static_cast<float>(i);
    }
    const auto win = krait::audio::ApplyPlayAndLoopWindow(ramp.data(), 100, 2, 10, 40, 20, 10, 2);
    /* Expect [10..30) (20) + 2*[20..30) (20) + [30..50) (20) = 60 frames = 120 floats. */
    assert(win.size() == 120);
    assert(win[0] == 10.0f && win[40] == 20.0f && win[60] == 20.0f && win[80] == 30.0f);
    std::cout << "[OK] Exact PlayBegin/PlayLength/LoopBegin/LoopLength/LoopCount windowing\n";

    /* 3. WAVE_FORMAT_XMA2 (0x0166) libavcodec decoder availability and lifecycle. */
    assert(krait::audio::Xma2Decoder::CodecAvailable());
    KraitWaveFormatEx xma_fmt{};
    xma_fmt.format_tag = KRAIT_WAVE_FORMAT_XMA2;
    xma_fmt.channels = 2;
    xma_fmt.samples_per_sec = 48000;
    xma_fmt.block_align = 2048;
    std::vector<uint8_t> extradata(34, 0);
    extradata[0] = 1; /* num_streams = 1 (little-endian uint16_t) */
    extradata[1] = 0;
    KraitXAudio2VoiceHandle xma_voice = nullptr;
    assert(XAudio2CreateSourceVoice(engine, &xma_fmt, extradata.data(), static_cast<uint32_t>(extradata.size()),
                                    &xma_voice) == KRAIT_STATUS_SUCCESS);
    XAudio2DestroyVoice(xma_voice);
    std::cout << "[OK] WAVE_FORMAT_XMA2 (0x0166) libavcodec decoder initialized cleanly\n";

    /* 4. 5.1 / 7.1 spatial downmix to stereo. */
    const float f51[6] = {1.0f, 0.0f, 1.0f, 0.5f, 1.0f, 0.0f};
    float dl = 0.0f, dr = 0.0f;
    krait::audio::DownmixFrameToStereo(f51, 6, dl, dr);
    assert(dl > 2.4f && dr > 0.7f && dl > dr);
    const float f71[8] = {0.0f, 1.0f, 1.0f, 0.0f, 0.0f, 1.0f, 0.0f, 1.0f};
    krait::audio::DownmixFrameToStereo(f71, 8, dl, dr);
    assert(dr > 3.1f && dr > dl);
    std::cout << "[OK] 5.1 and 7.1 spatial downmix to stereo\n";

    XAudio2DestroyVoice(opus_voice);
    XAudio2DestroyVoice(submix);
    XAudio2DestroyVoice(master);
    XAudio2Release(engine);
    return 0;
}
