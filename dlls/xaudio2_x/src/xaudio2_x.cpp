// SPDX-License-Identifier: GPL-3.0-only
#include "krait/xaudio2_x.hpp"

#include <algorithm>
#include <cstring>
#include <memory>
#include <mutex>

namespace krait::audio {

std::vector<float> ApplyPlayAndLoopWindow(const float* interleaved, uint64_t total_frames, uint32_t channels,
                                          uint32_t play_begin, uint32_t play_length, uint32_t loop_begin,
                                          uint32_t loop_length, uint32_t loop_count) {
    std::vector<float> out;
    if (!interleaved || total_frames == 0 || channels == 0 || play_begin >= total_frames) {
        return out;
    }

    const uint64_t play_end = (play_length > 0)
                                  ? std::min<uint64_t>(total_frames, static_cast<uint64_t>(play_begin) + play_length)
                                  : total_frames;

    auto append_range = [&](uint64_t begin_f, uint64_t end_f) {
        if (end_f <= begin_f || begin_f >= total_frames)
            return;
        end_f = std::min(end_f, total_frames);
        const float* src = interleaved + begin_f * channels;
        out.insert(out.end(), src, src + (end_f - begin_f) * channels);
    };

    if (loop_count == 0 || loop_length == 0 || loop_begin >= total_frames) {
        append_range(play_begin, play_end);
        return out;
    }

    const uint64_t loop_end = std::min<uint64_t>(total_frames, static_cast<uint64_t>(loop_begin) + loop_length);
    const uint64_t first_end = std::min(play_end, loop_end);
    append_range(play_begin, first_end);

    for (uint32_t i = 0; i < loop_count; ++i) {
        append_range(loop_begin, loop_end);
    }
    if (loop_end < play_end) {
        append_range(loop_end, play_end);
    }
    return out;
}

void DownmixFrameToStereo(const float* in_frame, uint32_t in_channels, float& out_l, float& out_r) {
    constexpr float kInvSqrt2 = 0.70710678f;
    if (!in_frame || in_channels == 0) {
        out_l = 0.0f;
        out_r = 0.0f;
        return;
    }
    if (in_channels == 1) {
        out_l = in_frame[0];
        out_r = in_frame[0];
        return;
    }
    if (in_channels == 2) {
        out_l = in_frame[0];
        out_r = in_frame[1];
        return;
    }
    if (in_channels == 6) {
        /* 5.1 layout: FL, FR, FC, LFE, BL, BR */
        const float fl = in_frame[0], fr = in_frame[1], fc = in_frame[2];
        const float bl = in_frame[4], br = in_frame[5];
        out_l = fl + kInvSqrt2 * (fc + bl);
        out_r = fr + kInvSqrt2 * (fc + br);
        return;
    }
    if (in_channels >= 8) {
        /* 7.1 layout: FL, FR, FC, LFE, BL, BR, SL, SR */
        const float fl = in_frame[0], fr = in_frame[1], fc = in_frame[2];
        const float bl = in_frame[4], br = in_frame[5];
        const float sl = in_frame[6], sr = in_frame[7];
        out_l = fl + kInvSqrt2 * (fc + bl + sl);
        out_r = fr + kInvSqrt2 * (fc + br + sr);
        return;
    }
    out_l = in_frame[0];
    out_r = in_frame[1];
}

namespace {

enum class VoiceKind {
    Mastering,
    Submix,
    Source,
};

struct XAudio2Engine;

struct XAudio2Voice {
    XAudio2Engine* engine = nullptr;
    VoiceKind kind = VoiceKind::Source;
    uint16_t format_tag = KRAIT_WAVE_FORMAT_IEEE_FLOAT;
    uint32_t channels = 2;
    uint32_t sample_rate = 48000;
    uint16_t bits_per_sample = 32;
    float volume = 1.0f;
    bool running = false;

    std::unique_ptr<Xma2Decoder> xma2;
    std::unique_ptr<XboxOpusDecoder> opus;

    std::vector<float> queued_pcm;
    uint64_t read_cursor_frame = 0;
};

struct XAudio2Engine {
    std::mutex mutex;
    uint32_t master_channels = 2;
    uint32_t master_sample_rate = 48000;
    std::vector<XAudio2Voice*> source_voices;
};

} // namespace

} // namespace krait::audio

extern "C" {

KRAIT_MS_ABI int32_t XAudio2Create(KraitXAudio2Handle* out_engine, uint32_t flags) {
    (void)flags;
    if (!out_engine)
        return KRAIT_STATUS_INVALID_PARAMETER;
    *out_engine = new krait::audio::XAudio2Engine();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void XAudio2Release(KraitXAudio2Handle engine) {
    delete static_cast<krait::audio::XAudio2Engine*>(engine);
}

KRAIT_MS_ABI int32_t XAudio2CreateMasteringVoice(KraitXAudio2Handle engine, uint32_t input_channels,
                                                 uint32_t sample_rate, KraitXAudio2VoiceHandle* out_voice) {
    if (!engine || !out_voice)
        return KRAIT_STATUS_INVALID_PARAMETER;
    auto* eng = static_cast<krait::audio::XAudio2Engine*>(engine);
    eng->master_channels = input_channels > 0 ? input_channels : 2u;
    eng->master_sample_rate = sample_rate > 0 ? sample_rate : 48000u;
    auto* v = new krait::audio::XAudio2Voice();
    v->engine = eng;
    v->kind = krait::audio::VoiceKind::Mastering;
    v->channels = eng->master_channels;
    v->sample_rate = eng->master_sample_rate;
    *out_voice = v;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XAudio2CreateSubmixVoice(KraitXAudio2Handle engine, uint32_t input_channels, uint32_t sample_rate,
                                              KraitXAudio2VoiceHandle* out_voice) {
    if (!engine || !out_voice)
        return KRAIT_STATUS_INVALID_PARAMETER;
    auto* v = new krait::audio::XAudio2Voice();
    v->engine = static_cast<krait::audio::XAudio2Engine*>(engine);
    v->kind = krait::audio::VoiceKind::Submix;
    v->channels = input_channels > 0 ? input_channels : 2u;
    v->sample_rate = sample_rate > 0 ? sample_rate : 48000u;
    *out_voice = v;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XAudio2CreateSourceVoice(KraitXAudio2Handle engine, const struct KraitWaveFormatEx* format,
                                              const uint8_t* extradata, uint32_t extradata_size,
                                              KraitXAudio2VoiceHandle* out_voice) {
    if (!engine || !format || !out_voice || format->channels == 0 || format->samples_per_sec == 0) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* eng = static_cast<krait::audio::XAudio2Engine*>(engine);
    auto v = std::make_unique<krait::audio::XAudio2Voice>();
    v->engine = eng;
    v->kind = krait::audio::VoiceKind::Source;
    v->format_tag = format->format_tag;
    v->channels = format->channels;
    v->sample_rate = format->samples_per_sec;
    v->bits_per_sample = format->bits_per_sample;

    if (format->format_tag == KRAIT_WAVE_FORMAT_XMA2) {
        v->xma2 = std::make_unique<krait::audio::Xma2Decoder>();
        if (!v->xma2->Initialize(format->samples_per_sec, format->channels, format->block_align, extradata,
                                 extradata_size)) {
            return KRAIT_STATUS_NOT_SUPPORTED;
        }
    } else if (format->format_tag == KRAIT_WAVE_FORMAT_XBOX_OPUS) {
        v->opus = std::make_unique<krait::audio::XboxOpusDecoder>();
        if (!v->opus->Initialize(format->samples_per_sec, format->channels)) {
            return KRAIT_STATUS_NOT_SUPPORTED;
        }
    } else if (format->format_tag != KRAIT_WAVE_FORMAT_PCM && format->format_tag != KRAIT_WAVE_FORMAT_IEEE_FLOAT) {
        return KRAIT_STATUS_NOT_SUPPORTED;
    }

    auto* raw = v.release();
    {
        std::lock_guard<std::mutex> lock(eng->mutex);
        eng->source_voices.push_back(raw);
    }
    *out_voice = raw;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void XAudio2DestroyVoice(KraitXAudio2VoiceHandle voice) {
    auto* v = static_cast<krait::audio::XAudio2Voice*>(voice);
    if (!v)
        return;
    if (v->engine && v->kind == krait::audio::VoiceKind::Source) {
        std::lock_guard<std::mutex> lock(v->engine->mutex);
        auto& sv = v->engine->source_voices;
        sv.erase(std::remove(sv.begin(), sv.end(), v), sv.end());
    }
    delete v;
}

KRAIT_MS_ABI int32_t XAudio2SubmitSourceBuffer(KraitXAudio2VoiceHandle voice, const struct KraitAudioBuffer* buffer) {
    if (!voice || !buffer || !buffer->audio_data || buffer->audio_bytes == 0) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* v = static_cast<krait::audio::XAudio2Voice*>(voice);
    std::vector<float> raw_pcm;

    if (v->format_tag == KRAIT_WAVE_FORMAT_PCM) {
        if (v->bits_per_sample == 16) {
            const size_t n = buffer->audio_bytes / sizeof(int16_t);
            const auto* s16 = reinterpret_cast<const int16_t*>(buffer->audio_data);
            raw_pcm.resize(n);
            for (size_t i = 0; i < n; ++i) {
                raw_pcm[i] = static_cast<float>(s16[i]) / 32768.0f;
            }
        } else {
            return KRAIT_STATUS_NOT_SUPPORTED;
        }
    } else if (v->format_tag == KRAIT_WAVE_FORMAT_IEEE_FLOAT) {
        const size_t n = buffer->audio_bytes / sizeof(float);
        raw_pcm.resize(n);
        std::memcpy(raw_pcm.data(), buffer->audio_data, n * sizeof(float));
    } else if (v->format_tag == KRAIT_WAVE_FORMAT_XMA2 && v->xma2) {
        krait::audio::DecodedPcm dec{};
        if (!v->xma2->DecodePacket(buffer->audio_data, buffer->audio_bytes, dec)) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        raw_pcm = std::move(dec.samples);
    } else if (v->format_tag == KRAIT_WAVE_FORMAT_XBOX_OPUS && v->opus) {
        krait::audio::DecodedPcm dec{};
        if (!v->opus->DecodeFramedStream(buffer->audio_data, buffer->audio_bytes, dec)) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        raw_pcm = std::move(dec.samples);
    } else {
        return KRAIT_STATUS_NOT_SUPPORTED;
    }

    const uint64_t frames = raw_pcm.size() / v->channels;
    const std::vector<float> windowed = krait::audio::ApplyPlayAndLoopWindow(
        raw_pcm.data(), frames, v->channels, buffer->play_begin, buffer->play_length, buffer->loop_begin,
        buffer->loop_length, buffer->loop_count);

    std::lock_guard<std::mutex> lock(v->engine->mutex);
    v->queued_pcm.insert(v->queued_pcm.end(), windowed.begin(), windowed.end());
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XAudio2StartVoice(KraitXAudio2VoiceHandle voice) {
    if (!voice)
        return KRAIT_STATUS_INVALID_PARAMETER;
    static_cast<krait::audio::XAudio2Voice*>(voice)->running = true;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XAudio2StopVoice(KraitXAudio2VoiceHandle voice) {
    if (!voice)
        return KRAIT_STATUS_INVALID_PARAMETER;
    static_cast<krait::audio::XAudio2Voice*>(voice)->running = false;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XAudio2SetVoiceVolume(KraitXAudio2VoiceHandle voice, float volume) {
    if (!voice)
        return KRAIT_STATUS_INVALID_PARAMETER;
    static_cast<krait::audio::XAudio2Voice*>(voice)->volume = volume;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI uint64_t XAudio2RenderFrames(KraitXAudio2Handle engine, float* out_stereo_pcm, uint64_t max_frames) {
    if (!engine || !out_stereo_pcm || max_frames == 0) {
        return 0;
    }
    auto* eng = static_cast<krait::audio::XAudio2Engine*>(engine);
    std::memset(out_stereo_pcm, 0, static_cast<size_t>(max_frames) * 2u * sizeof(float));

    std::lock_guard<std::mutex> lock(eng->mutex);
    uint64_t mixed = 0;
    for (auto* v : eng->source_voices) {
        if (!v->running)
            continue;
        const uint64_t avail_frames = v->queued_pcm.size() / v->channels;
        if (v->read_cursor_frame >= avail_frames)
            continue;
        const uint64_t take = std::min(max_frames, avail_frames - v->read_cursor_frame);
        for (uint64_t f = 0; f < take; ++f) {
            const float* src = v->queued_pcm.data() + (v->read_cursor_frame + f) * v->channels;
            float l = 0.0f, r = 0.0f;
            krait::audio::DownmixFrameToStereo(src, v->channels, l, r);
            out_stereo_pcm[f * 2u + 0u] += l * v->volume;
            out_stereo_pcm[f * 2u + 1u] += r * v->volume;
        }
        v->read_cursor_frame += take;
        mixed = std::max(mixed, take);
    }
    return mixed;
}

} // extern "C"
