// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_XAUDIO2_X_HPP
#define KRAIT_XAUDIO2_X_HPP

#include <cstdint>
#include <vector>

#include "krait_pe_abi.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef void* KraitXAudio2Handle;
typedef void* KraitXAudio2VoiceHandle;

#define KRAIT_WAVE_FORMAT_PCM 0x0001u
#define KRAIT_WAVE_FORMAT_IEEE_FLOAT 0x0003u
#define KRAIT_WAVE_FORMAT_XMA2 0x0166u
#define KRAIT_WAVE_FORMAT_XBOX_OPUS 0x704Fu

struct KraitWaveFormatEx {
    uint16_t format_tag;
    uint16_t channels;
    uint32_t samples_per_sec;
    uint32_t avg_bytes_per_sec;
    uint16_t block_align;
    uint16_t bits_per_sample;
    uint16_t cb_size;
};

struct KraitXma2WaveFormatEx {
    struct KraitWaveFormatEx wfx;
    uint16_t num_streams;
    uint32_t channel_mask;
    uint32_t samples_encoded;
    uint32_t bytes_per_block;
    uint32_t play_begin;
    uint32_t play_length;
    uint32_t loop_begin;
    uint32_t loop_length;
    uint8_t loop_count;
    uint8_t encoder_version;
    uint16_t block_count;
};

struct KraitAudioBuffer {
    uint32_t flags;
    uint32_t audio_bytes;
    const uint8_t* audio_data;
    uint32_t play_begin;
    uint32_t play_length;
    uint32_t loop_begin;
    uint32_t loop_length;
    uint32_t loop_count;
    void* context;
};

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2Create(KraitXAudio2Handle* out_engine, uint32_t flags);
KRAIT_DLLEXPORT KRAIT_MS_ABI void XAudio2Release(KraitXAudio2Handle engine);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2CreateMasteringVoice(KraitXAudio2Handle engine, uint32_t input_channels,
                                                                 uint32_t sample_rate,
                                                                 KraitXAudio2VoiceHandle* out_voice);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2CreateSubmixVoice(KraitXAudio2Handle engine, uint32_t input_channels,
                                                              uint32_t sample_rate, KraitXAudio2VoiceHandle* out_voice);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2CreateSourceVoice(KraitXAudio2Handle engine,
                                                              const struct KraitWaveFormatEx* format,
                                                              const uint8_t* extradata, uint32_t extradata_size,
                                                              KraitXAudio2VoiceHandle* out_voice);
KRAIT_DLLEXPORT KRAIT_MS_ABI void XAudio2DestroyVoice(KraitXAudio2VoiceHandle voice);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2SubmitSourceBuffer(KraitXAudio2VoiceHandle voice,
                                                               const struct KraitAudioBuffer* buffer);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2StartVoice(KraitXAudio2VoiceHandle voice);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2StopVoice(KraitXAudio2VoiceHandle voice);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2SetVoiceVolume(KraitXAudio2VoiceHandle voice, float volume);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint64_t XAudio2RenderFrames(KraitXAudio2Handle engine, float* out_stereo_pcm,
                                                          uint64_t max_frames);

#ifdef __cplusplus
}

namespace krait::audio {

struct DecodedPcm {
    uint32_t sample_rate = 48000;
    uint32_t channels = 2;
    std::vector<float> samples; /* interleaved IEEE float32 */
    uint64_t FrameCount() const { return channels > 0 ? samples.size() / channels : 0; }
};

class Xma2Decoder {
  public:
    Xma2Decoder() = default;
    ~Xma2Decoder();

    Xma2Decoder(const Xma2Decoder&) = delete;
    Xma2Decoder& operator=(const Xma2Decoder&) = delete;

    bool Initialize(uint32_t sample_rate, uint32_t channels, uint32_t block_align, const uint8_t* extradata,
                    size_t extradata_size);
    bool DecodePacket(const uint8_t* data, size_t size, DecodedPcm& out);
    bool IsInitialized() const { return ctx_ != nullptr; }
    static bool CodecAvailable();

  private:
    void Shutdown();
    void* ctx_ = nullptr;
    uint32_t sample_rate_ = 48000;
    uint32_t channels_ = 2;
};

class XboxOpusDecoder {
  public:
    XboxOpusDecoder() = default;
    ~XboxOpusDecoder();

    XboxOpusDecoder(const XboxOpusDecoder&) = delete;
    XboxOpusDecoder& operator=(const XboxOpusDecoder&) = delete;

    bool Initialize(uint32_t sample_rate, uint32_t channels);
    /* Decodes length-prefixed ([uint32_t pkt_len][pkt_bytes]) Xbox Opus packets. */
    bool DecodeFramedStream(const uint8_t* data, size_t size, DecodedPcm& out);
    bool DecodeSinglePacket(const uint8_t* data, size_t size, int frame_size, std::vector<float>& out_interleaved);
    bool IsInitialized() const { return decoder_ != nullptr; }

  private:
    void Shutdown();
    void* decoder_ = nullptr;
    uint32_t sample_rate_ = 48000;
    uint32_t channels_ = 2;
};

/* Applies sample-accurate PlayBegin/PlayLength/LoopBegin/LoopLength/LoopCount trimming & looping. */
std::vector<float> ApplyPlayAndLoopWindow(const float* interleaved, uint64_t total_frames, uint32_t channels,
                                          uint32_t play_begin, uint32_t play_length, uint32_t loop_begin,
                                          uint32_t loop_length, uint32_t loop_count);

/* Spatial downmix of 1/2/6/8 channel frames to stereo L/R. */
void DownmixFrameToStereo(const float* in_frame, uint32_t in_channels, float& out_l, float& out_r);

} // namespace krait::audio
#endif

#endif // KRAIT_XAUDIO2_X_HPP
