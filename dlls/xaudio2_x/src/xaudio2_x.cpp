// SPDX-License-Identifier: GPL-3.0-only
#include "krait/xaudio2_x.hpp"

#include <algorithm>
#include <cmath>
#include <condition_variable>
#include <cstring>
#include <memory>
#include <mutex>
#include <queue>
#include <thread>
#include <unordered_map>
#include <unordered_set>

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
    XAudio2Voice* output_voice = nullptr;

    std::unique_ptr<Xma2Decoder> xma2;
    std::unique_ptr<XboxOpusDecoder> opus;

    std::vector<float> queued_pcm;
    uint64_t read_cursor_frame = 0;

    std::vector<KraitXapoDesc> effects;
    std::vector<float> reverb_buf_l = std::vector<float>(1024, 0.0f);
    std::vector<float> reverb_buf_r = std::vector<float>(1337, 0.0f);
    size_t reverb_pos_l = 0;
    size_t reverb_pos_r = 0;
    float last_rms_l = 0.0f;
    float last_rms_r = 0.0f;
};

struct AsyncDecodeTask {
    XAudio2Voice* voice = nullptr;
    std::vector<uint8_t> bytes;
    uint32_t play_begin = 0;
    uint32_t play_length = 0;
    uint32_t loop_begin = 0;
    uint32_t loop_length = 0;
    uint32_t loop_count = 0;
};

struct X3DAudioObj {
    uint32_t channel_mask = 0x3u;
    uint32_t dst_channels = 2;
    float speed_of_sound = 343.5f;
};

int32_t DecodeAndAppendBuffer(XAudio2Voice* v, const uint8_t* data, uint32_t data_bytes, uint32_t play_begin,
                              uint32_t play_length, uint32_t loop_begin, uint32_t loop_length, uint32_t loop_count);

struct XAudio2Engine {
    std::mutex mutex;
    uint32_t master_channels = 2;
    uint32_t master_sample_rate = 48000;
    XAudio2Voice* master_voice = nullptr;
    std::vector<XAudio2Voice*> submix_voices;
    std::vector<XAudio2Voice*> source_voices;
    std::unordered_set<XAudio2Voice*> live_voices;

    std::mutex decode_mu;
    std::condition_variable decode_cv;
    std::condition_variable decode_done_cv;
    std::queue<AsyncDecodeTask> decode_queue;
    size_t decode_inflight = 0;
    bool decode_stop = false;
    std::thread decode_thread;

    XAudio2Engine() {
        decode_thread = std::thread([this]() { WorkerLoop(); });
    }

    ~XAudio2Engine() {
        {
            std::lock_guard<std::mutex> lock(decode_mu);
            decode_stop = true;
        }
        decode_cv.notify_all();
        if (decode_thread.joinable()) {
            decode_thread.join();
        }
    }

    void WorkerLoop() {
        for (;;) {
            AsyncDecodeTask task{};
            {
                std::unique_lock<std::mutex> lock(decode_mu);
                decode_cv.wait(lock, [this]() { return decode_stop || !decode_queue.empty(); });
                if (decode_stop && decode_queue.empty()) {
                    return;
                }
                task = std::move(decode_queue.front());
                decode_queue.pop();
            }
            bool alive = false;
            {
                std::lock_guard<std::mutex> lock(mutex);
                alive = live_voices.count(task.voice) > 0;
            }
            if (alive) {
                (void)DecodeAndAppendBuffer(task.voice, task.bytes.data(), static_cast<uint32_t>(task.bytes.size()),
                                            task.play_begin, task.play_length, task.loop_begin, task.loop_length,
                                            task.loop_count);
            }
            {
                std::lock_guard<std::mutex> lock(decode_mu);
                if (--decode_inflight == 0) {
                    decode_done_cv.notify_all();
                }
            }
        }
    }

    void FlushAsyncDecode() {
        std::unique_lock<std::mutex> lock(decode_mu);
        decode_done_cv.wait(lock, [this]() { return decode_inflight == 0; });
    }
};

int32_t DecodeAndAppendBuffer(XAudio2Voice* v, const uint8_t* data, uint32_t data_bytes, uint32_t play_begin,
                              uint32_t play_length, uint32_t loop_begin, uint32_t loop_length, uint32_t loop_count) {
    if (!v || !data || data_bytes == 0) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::vector<float> raw_pcm;
    if (v->format_tag == KRAIT_WAVE_FORMAT_PCM) {
        if (v->bits_per_sample == 16) {
            const size_t n = data_bytes / sizeof(int16_t);
            const auto* s16 = reinterpret_cast<const int16_t*>(data);
            raw_pcm.resize(n);
            for (size_t i = 0; i < n; ++i) {
                raw_pcm[i] = static_cast<float>(s16[i]) / 32768.0f;
            }
        } else {
            return KRAIT_STATUS_NOT_SUPPORTED;
        }
    } else if (v->format_tag == KRAIT_WAVE_FORMAT_IEEE_FLOAT) {
        const size_t n = data_bytes / sizeof(float);
        raw_pcm.resize(n);
        std::memcpy(raw_pcm.data(), data, n * sizeof(float));
    } else if (v->format_tag == KRAIT_WAVE_FORMAT_XMA2 && v->xma2) {
        DecodedPcm dec{};
        if (!v->xma2->DecodePacket(data, data_bytes, dec)) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        raw_pcm = std::move(dec.samples);
    } else if (v->format_tag == KRAIT_WAVE_FORMAT_XBOX_OPUS && v->opus) {
        DecodedPcm dec{};
        if (!v->opus->DecodeFramedStream(data, data_bytes, dec)) {
            return KRAIT_STATUS_INVALID_PARAMETER;
        }
        raw_pcm = std::move(dec.samples);
    } else {
        return KRAIT_STATUS_NOT_SUPPORTED;
    }

    const uint64_t frames = raw_pcm.size() / v->channels;
    const std::vector<float> windowed = ApplyPlayAndLoopWindow(raw_pcm.data(), frames, v->channels, play_begin,
                                                               play_length, loop_begin, loop_length, loop_count);
    std::lock_guard<std::mutex> lock(v->engine->mutex);
    if (v->engine->live_voices.count(v) == 0) {
        return KRAIT_STATUS_NOT_FOUND;
    }
    v->queued_pcm.insert(v->queued_pcm.end(), windowed.begin(), windowed.end());
    return KRAIT_STATUS_SUCCESS;
}

void ApplyEffectChain(XAudio2Voice* v, float* stereo, uint64_t frames) {
    if (!v || !stereo || frames == 0) {
        return;
    }
    for (const auto& fx : v->effects) {
        if (!fx.enabled) {
            continue;
        }
        switch (fx.kind) {
        case KRAIT_XAPO_GAIN: {
            const float g = fx.param0;
            for (uint64_t i = 0; i < frames * 2u; ++i) {
                stereo[i] *= g;
            }
            break;
        }
        case KRAIT_XAPO_REVERB: {
            const float wet = std::clamp(fx.param0 > 0.0f ? fx.param0 : 0.25f, 0.0f, 1.0f);
            const float fb = std::clamp(fx.param1 > 0.0f ? fx.param1 : 0.45f, 0.0f, 0.9f);
            for (uint64_t f = 0; f < frames; ++f) {
                const float in_l = stereo[f * 2u + 0u];
                const float in_r = stereo[f * 2u + 1u];
                const float d_l = v->reverb_buf_l[v->reverb_pos_l];
                const float d_r = v->reverb_buf_r[v->reverb_pos_r];
                v->reverb_buf_l[v->reverb_pos_l] = in_l + d_l * fb;
                v->reverb_buf_r[v->reverb_pos_r] = in_r + d_r * fb;
                v->reverb_pos_l = (v->reverb_pos_l + 1u) % v->reverb_buf_l.size();
                v->reverb_pos_r = (v->reverb_pos_r + 1u) % v->reverb_buf_r.size();
                stereo[f * 2u + 0u] = in_l * (1.0f - wet) + d_l * wet;
                stereo[f * 2u + 1u] = in_r * (1.0f - wet) + d_r * wet;
            }
            break;
        }
        case KRAIT_XAPO_VOLUME_METER: {
            double sum_l = 0.0;
            double sum_r = 0.0;
            for (uint64_t f = 0; f < frames; ++f) {
                const double l = stereo[f * 2u + 0u];
                const double r = stereo[f * 2u + 1u];
                sum_l += l * l;
                sum_r += r * r;
            }
            v->last_rms_l = static_cast<float>(std::sqrt(sum_l / static_cast<double>(frames)));
            v->last_rms_r = static_cast<float>(std::sqrt(sum_r / static_cast<double>(frames)));
            break;
        }
        case KRAIT_XAPO_CUSTOM:
            if (fx.custom_cb) {
                fx.custom_cb(fx.custom_ctx, stereo, frames);
            }
            break;
        default:
            break;
        }
    }
}

uint32_t CountMaskChannels(uint32_t mask) {
    uint32_t c = 0;
    for (uint32_t i = 0; i < 32; ++i) {
        if (mask & (1u << i)) {
            ++c;
        }
    }
    if (c >= 8)
        return 8u;
    if (c >= 6)
        return 6u;
    return 2u;
}

KraitVec3 Sub3(KraitVec3 a, KraitVec3 b) {
    return {a.x - b.x, a.y - b.y, a.z - b.z};
}

float Dot3(KraitVec3 a, KraitVec3 b) {
    return a.x * b.x + a.y * b.y + a.z * b.z;
}

KraitVec3 Cross3(KraitVec3 a, KraitVec3 b) {
    return {a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x};
}

float Len3(KraitVec3 v) {
    return std::sqrt(Dot3(v, v));
}

KraitVec3 Norm3(KraitVec3 v) {
    const float l = Len3(v);
    if (l < 1e-6f) {
        return {0.0f, 0.0f, 1.0f};
    }
    return {v.x / l, v.y / l, v.z / l};
}

[[gnu::noinline]] int32_t SubmitAsyncImpl(XAudio2Voice* v, const KraitAudioBuffer* buffer) {
    if (!v || !v->engine || !buffer || !buffer->audio_data || buffer->audio_bytes == 0) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    AsyncDecodeTask task{};
    task.voice = v;
    task.bytes.assign(buffer->audio_data, buffer->audio_data + buffer->audio_bytes);
    task.play_begin = buffer->play_begin;
    task.play_length = buffer->play_length;
    task.loop_begin = buffer->loop_begin;
    task.loop_length = buffer->loop_length;
    task.loop_count = buffer->loop_count;
    {
        std::lock_guard<std::mutex> lock(v->engine->decode_mu);
        v->engine->decode_queue.push(std::move(task));
        v->engine->decode_inflight += 1;
    }
    v->engine->decode_cv.notify_one();
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] int32_t SetOutputVoiceImpl(XAudio2Voice* v, XAudio2Voice* target) {
    if (!v || !v->engine) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard<std::mutex> lock(v->engine->mutex);
    v->output_voice = target;
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] int32_t SetEffectChainImpl(XAudio2Voice* v, const KraitXapoDesc* effects, uint32_t effect_count) {
    if (!v || !v->engine || (effect_count > 0 && !effects)) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard<std::mutex> lock(v->engine->mutex);
    v->effects.clear();
    if (effects && effect_count > 0) {
        v->effects.assign(effects, effects + effect_count);
    }
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] int32_t GetVolumeMeterRmsImpl(XAudio2Voice* v, float* out_l, float* out_r) {
    if (!v || !v->engine || !out_l || !out_r) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::lock_guard<std::mutex> lock(v->engine->mutex);
    *out_l = v->last_rms_l;
    *out_r = v->last_rms_r;
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] int32_t X3DInitImpl(uint32_t mask, float sos, KraitX3DHandle* out_handle) {
    if (!out_handle || sos <= 0.0f) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* obj = new X3DAudioObj();
    obj->channel_mask = mask;
    obj->dst_channels = CountMaskChannels(mask);
    obj->speed_of_sound = sos;
    *out_handle = obj;
    return KRAIT_STATUS_SUCCESS;
}

[[gnu::noinline]] int32_t X3DCalcImpl(X3DAudioObj* obj, const KraitX3DListener* listener,
                                      const KraitX3DEmitter* emitter, uint32_t flags, KraitX3DDspSettings* out_dsp) {
    (void)flags;
    if (!obj || !listener || !emitter || !out_dsp) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    std::memset(out_dsp, 0, sizeof(*out_dsp));
    out_dsp->src_channel_count = emitter->channel_count > 0 ? emitter->channel_count : 1u;
    out_dsp->dst_channel_count = obj->dst_channels;

    const KraitVec3 to_emit = Sub3(emitter->position, listener->position);
    const float dist = Len3(to_emit);
    out_dsp->emitter_to_listener_distance = dist;

    const float scaler = emitter->curve_distance_scaler > 0.0f ? emitter->curve_distance_scaler : 10.0f;
    const float eff_dist = std::max(0.0f, dist - std::max(0.0f, emitter->inner_radius));
    const float atten = 1.0f / (1.0f + eff_dist / scaler);
    out_dsp->lpf_direct_coefficient = std::clamp(atten, 0.05f, 1.0f);

    const KraitVec3 front = Norm3(listener->orient_front);
    const KraitVec3 top = Norm3(listener->orient_top);
    const KraitVec3 right = Norm3(Cross3(top, front));
    const KraitVec3 dir = dist > 1e-6f ? KraitVec3{to_emit.x / dist, to_emit.y / dist, to_emit.z / dist} : front;

    const float pan = std::clamp(Dot3(dir, right), -1.0f, 1.0f);
    const float fdot = std::clamp(Dot3(dir, front), -1.0f, 1.0f);
    const float gain_r = atten * std::sqrt(0.5f * (1.0f + pan));
    const float gain_l = atten * std::sqrt(0.5f * (1.0f - pan));

    if (obj->dst_channels == 2u) {
        out_dsp->matrix_coefficients[0] = gain_l;
        out_dsp->matrix_coefficients[1] = gain_r;
    } else if (obj->dst_channels == 6u) {
        const float front_w = 0.5f * (1.0f + fdot);
        const float rear_w = 0.5f * (1.0f - fdot);
        out_dsp->matrix_coefficients[0] = gain_l * front_w;
        out_dsp->matrix_coefficients[1] = gain_r * front_w;
        out_dsp->matrix_coefficients[2] = atten * std::max(0.0f, fdot) * (1.0f - std::fabs(pan));
        out_dsp->matrix_coefficients[3] = 0.0f;
        out_dsp->matrix_coefficients[4] = gain_l * rear_w;
        out_dsp->matrix_coefficients[5] = gain_r * rear_w;
    } else {
        const float front_w = 0.5f * (1.0f + fdot);
        const float rear_w = 0.5f * (1.0f - fdot);
        const float side_w = std::fabs(pan);
        out_dsp->matrix_coefficients[0] = gain_l * front_w;
        out_dsp->matrix_coefficients[1] = gain_r * front_w;
        out_dsp->matrix_coefficients[2] = atten * std::max(0.0f, fdot) * (1.0f - side_w);
        out_dsp->matrix_coefficients[3] = 0.0f;
        out_dsp->matrix_coefficients[4] = gain_l * rear_w;
        out_dsp->matrix_coefficients[5] = gain_r * rear_w;
        out_dsp->matrix_coefficients[6] = gain_l * side_w;
        out_dsp->matrix_coefficients[7] = gain_r * side_w;
    }

    const float doppler_scale = emitter->doppler_scaler >= 0.0f ? emitter->doppler_scaler : 1.0f;
    if (dist > 1e-6f && doppler_scale > 0.0f) {
        const float v_l = Dot3(listener->velocity, dir);
        const float v_e = Dot3(emitter->velocity, dir);
        const float c = obj->speed_of_sound;
        const float denom = std::max(1.0f, c + v_e * doppler_scale);
        const float num = std::max(1.0f, c + v_l * doppler_scale);
        out_dsp->doppler_factor = std::clamp(num / denom, 0.5f, 2.0f);
    } else {
        out_dsp->doppler_factor = 1.0f;
    }
    return KRAIT_STATUS_SUCCESS;
}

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
    {
        std::lock_guard<std::mutex> lock(eng->mutex);
        eng->master_voice = v;
        eng->live_voices.insert(v);
    }
    *out_voice = v;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XAudio2CreateSubmixVoice(KraitXAudio2Handle engine, uint32_t input_channels, uint32_t sample_rate,
                                              KraitXAudio2VoiceHandle* out_voice) {
    if (!engine || !out_voice)
        return KRAIT_STATUS_INVALID_PARAMETER;
    auto* eng = static_cast<krait::audio::XAudio2Engine*>(engine);
    auto* v = new krait::audio::XAudio2Voice();
    v->engine = eng;
    v->kind = krait::audio::VoiceKind::Submix;
    v->channels = input_channels > 0 ? input_channels : 2u;
    v->sample_rate = sample_rate > 0 ? sample_rate : 48000u;
    {
        std::lock_guard<std::mutex> lock(eng->mutex);
        eng->submix_voices.push_back(v);
        eng->live_voices.insert(v);
    }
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
        eng->live_voices.insert(raw);
    }
    *out_voice = raw;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI void XAudio2DestroyVoice(KraitXAudio2VoiceHandle voice) {
    auto* v = static_cast<krait::audio::XAudio2Voice*>(voice);
    if (!v)
        return;
    if (v->engine) {
        std::lock_guard<std::mutex> lock(v->engine->mutex);
        v->engine->live_voices.erase(v);
        if (v->kind == krait::audio::VoiceKind::Source) {
            auto& sv = v->engine->source_voices;
            sv.erase(std::remove(sv.begin(), sv.end(), v), sv.end());
        } else if (v->kind == krait::audio::VoiceKind::Submix) {
            auto& sm = v->engine->submix_voices;
            sm.erase(std::remove(sm.begin(), sm.end(), v), sm.end());
            for (auto* src : v->engine->source_voices) {
                if (src->output_voice == v) {
                    src->output_voice = nullptr;
                }
            }
        } else if (v->kind == krait::audio::VoiceKind::Mastering && v->engine->master_voice == v) {
            v->engine->master_voice = nullptr;
        }
    }
    delete v;
}

KRAIT_MS_ABI int32_t XAudio2SubmitSourceBuffer(KraitXAudio2VoiceHandle voice, const struct KraitAudioBuffer* buffer) {
    if (!voice || !buffer || !buffer->audio_data || buffer->audio_bytes == 0) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    return krait::audio::DecodeAndAppendBuffer(static_cast<krait::audio::XAudio2Voice*>(voice), buffer->audio_data,
                                               buffer->audio_bytes, buffer->play_begin, buffer->play_length,
                                               buffer->loop_begin, buffer->loop_length, buffer->loop_count);
}

KRAIT_MS_ABI int32_t XAudio2SubmitSourceBufferAsync(KraitXAudio2VoiceHandle voice,
                                                    const struct KraitAudioBuffer* buffer) {
    return krait::audio::SubmitAsyncImpl(static_cast<krait::audio::XAudio2Voice*>(voice), buffer);
}

KRAIT_MS_ABI int32_t XAudio2FlushAsyncDecode(KraitXAudio2Handle engine) {
    if (!engine) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    static_cast<krait::audio::XAudio2Engine*>(engine)->FlushAsyncDecode();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t XAudio2SetOutputVoice(KraitXAudio2VoiceHandle voice, KraitXAudio2VoiceHandle target_voice) {
    return krait::audio::SetOutputVoiceImpl(static_cast<krait::audio::XAudio2Voice*>(voice),
                                            static_cast<krait::audio::XAudio2Voice*>(target_voice));
}

KRAIT_MS_ABI int32_t XAudio2SetEffectChain(KraitXAudio2VoiceHandle voice, const struct KraitXapoDesc* effects,
                                           uint32_t effect_count) {
    return krait::audio::SetEffectChainImpl(static_cast<krait::audio::XAudio2Voice*>(voice), effects, effect_count);
}

KRAIT_MS_ABI int32_t XAudio2GetLastVolumeMeterRms(KraitXAudio2VoiceHandle voice, float* out_left_rms,
                                                  float* out_right_rms) {
    return krait::audio::GetVolumeMeterRmsImpl(static_cast<krait::audio::XAudio2Voice*>(voice), out_left_rms,
                                               out_right_rms);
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
    std::unordered_map<krait::audio::XAudio2Voice*, std::vector<float>> submix_bufs;
    std::unordered_map<krait::audio::XAudio2Voice*, uint64_t> submix_frames;
    uint64_t mixed = 0;

    for (auto* v : eng->source_voices) {
        if (!v->running)
            continue;
        const uint64_t avail_frames = v->queued_pcm.size() / v->channels;
        if (v->read_cursor_frame >= avail_frames)
            continue;
        const uint64_t take = std::min(max_frames, avail_frames - v->read_cursor_frame);
        std::vector<float> tmp(static_cast<size_t>(take) * 2u, 0.0f);
        for (uint64_t f = 0; f < take; ++f) {
            const float* src = v->queued_pcm.data() + (v->read_cursor_frame + f) * v->channels;
            float l = 0.0f, r = 0.0f;
            krait::audio::DownmixFrameToStereo(src, v->channels, l, r);
            tmp[f * 2u + 0u] = l * v->volume;
            tmp[f * 2u + 1u] = r * v->volume;
        }
        v->read_cursor_frame += take;
        krait::audio::ApplyEffectChain(v, tmp.data(), take);

        if (v->output_voice && v->output_voice->kind == krait::audio::VoiceKind::Submix) {
            auto& sb = submix_bufs[v->output_voice];
            if (sb.empty()) {
                sb.resize(static_cast<size_t>(max_frames) * 2u, 0.0f);
            }
            for (uint64_t i = 0; i < take * 2u; ++i) {
                sb[i] += tmp[i];
            }
            submix_frames[v->output_voice] = std::max(submix_frames[v->output_voice], take);
        } else {
            for (uint64_t i = 0; i < take * 2u; ++i) {
                out_stereo_pcm[i] += tmp[i];
            }
            mixed = std::max(mixed, take);
        }
    }

    for (auto* sm : eng->submix_voices) {
        auto it = submix_bufs.find(sm);
        if (it == submix_bufs.end()) {
            continue;
        }
        const uint64_t frames = submix_frames[sm];
        auto& sb = it->second;
        for (uint64_t i = 0; i < frames * 2u; ++i) {
            sb[i] *= sm->volume;
        }
        krait::audio::ApplyEffectChain(sm, sb.data(), frames);
        for (uint64_t i = 0; i < frames * 2u; ++i) {
            out_stereo_pcm[i] += sb[i];
        }
        mixed = std::max(mixed, frames);
    }

    if (eng->master_voice && mixed > 0) {
        for (uint64_t i = 0; i < mixed * 2u; ++i) {
            out_stereo_pcm[i] *= eng->master_voice->volume;
        }
        krait::audio::ApplyEffectChain(eng->master_voice, out_stereo_pcm, mixed);
    }
    return mixed;
}

KRAIT_MS_ABI int32_t X3DAudioInitialize(uint32_t speaker_channel_mask, float speed_of_sound,
                                        KraitX3DHandle* out_handle) {
    return krait::audio::X3DInitImpl(speaker_channel_mask, speed_of_sound, out_handle);
}

KRAIT_MS_ABI void X3DAudioRelease(KraitX3DHandle handle) {
    delete static_cast<krait::audio::X3DAudioObj*>(handle);
}

KRAIT_MS_ABI int32_t X3DAudioCalculate(KraitX3DHandle handle, const struct KraitX3DListener* listener,
                                       const struct KraitX3DEmitter* emitter, uint32_t flags,
                                       struct KraitX3DDspSettings* out_dsp) {
    return krait::audio::X3DCalcImpl(static_cast<krait::audio::X3DAudioObj*>(handle), listener, emitter, flags,
                                     out_dsp);
}

} // extern "C"
