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
typedef void* KraitX3DHandle;
typedef void* KraitSpatialAudioClientHandle;
typedef void* KraitSpatialAudioStreamHandle;
typedef void* KraitSpatialAudioObjectHandle;

#define KRAIT_WAVE_FORMAT_PCM 0x0001u
#define KRAIT_WAVE_FORMAT_IEEE_FLOAT 0x0003u
#define KRAIT_WAVE_FORMAT_XMA2 0x0166u
#define KRAIT_WAVE_FORMAT_XBOX_OPUS 0x704Fu

#define KRAIT_AUDIO_OBJECT_TYPE_NONE 0x00000000u
#define KRAIT_AUDIO_OBJECT_TYPE_DYNAMIC 0x00000001u
#define KRAIT_AUDIO_OBJECT_TYPE_FRONT_LEFT 0x00000002u
#define KRAIT_AUDIO_OBJECT_TYPE_FRONT_RIGHT 0x00000004u
#define KRAIT_AUDIO_OBJECT_TYPE_FRONT_CENTER 0x00000008u
#define KRAIT_AUDIO_OBJECT_TYPE_LOW_FREQUENCY 0x00000010u
#define KRAIT_AUDIO_OBJECT_TYPE_BACK_LEFT 0x00000020u
#define KRAIT_AUDIO_OBJECT_TYPE_BACK_RIGHT 0x00000040u
#define KRAIT_AUDIO_OBJECT_TYPE_SIDE_LEFT 0x00000080u
#define KRAIT_AUDIO_OBJECT_TYPE_SIDE_RIGHT 0x00000100u
#define KRAIT_AUDIO_OBJECT_TYPE_TOP_FRONT_LEFT 0x00000200u
#define KRAIT_AUDIO_OBJECT_TYPE_TOP_FRONT_RIGHT 0x00000400u
#define KRAIT_AUDIO_OBJECT_TYPE_TOP_BACK_LEFT 0x00000800u
#define KRAIT_AUDIO_OBJECT_TYPE_TOP_BACK_RIGHT 0x00001000u
#define KRAIT_AUDIO_OBJECT_TYPE_MASK_7_1_4 0x00001FFEu

enum KraitXapoKind : uint32_t {
    KRAIT_XAPO_NONE = 0u,
    KRAIT_XAPO_GAIN = 1u,
    KRAIT_XAPO_REVERB = 2u,
    KRAIT_XAPO_VOLUME_METER = 3u,
    KRAIT_XAPO_CUSTOM = 4u,
};

typedef void(KRAIT_MS_ABI* KraitXapoProcessCallback)(void* context, float* stereo_interleaved, uint64_t frame_count);

struct KraitXapoDesc {
    uint32_t kind;
    uint32_t enabled;
    float param0;
    float param1;
    KraitXapoProcessCallback custom_cb;
    void* custom_ctx;
};

struct KraitVec3 {
    float x;
    float y;
    float z;
};

struct KraitX3DListener {
    struct KraitVec3 orient_front;
    struct KraitVec3 orient_top;
    struct KraitVec3 position;
    struct KraitVec3 velocity;
};

struct KraitX3DEmitter {
    struct KraitVec3 orient_front;
    struct KraitVec3 orient_top;
    struct KraitVec3 position;
    struct KraitVec3 velocity;
    float inner_radius;
    float curve_distance_scaler;
    float doppler_scaler;
    uint32_t channel_count;
};

struct KraitX3DDspSettings {
    uint32_t src_channel_count;
    uint32_t dst_channel_count;
    float matrix_coefficients[8];
    float doppler_factor;
    float emitter_to_listener_distance;
    float lpf_direct_coefficient;
};

#pragma pack(push, 1)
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
#pragma pack(pop)

#ifdef __cplusplus
static_assert(sizeof(KraitWaveFormatEx) == 18, "KraitWaveFormatEx must match packed WAVEFORMATEX size");
static_assert(sizeof(KraitXma2WaveFormatEx) == 52, "KraitXma2WaveFormatEx must match packed XMA2WAVEFORMATEX size");
#endif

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
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2SubmitSourceBufferAsync(KraitXAudio2VoiceHandle voice,
                                                                    const struct KraitAudioBuffer* buffer);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2FlushAsyncDecode(KraitXAudio2Handle engine);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2SetOutputVoice(KraitXAudio2VoiceHandle voice,
                                                           KraitXAudio2VoiceHandle target_voice);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2SetEffectChain(KraitXAudio2VoiceHandle voice,
                                                           const struct KraitXapoDesc* effects, uint32_t effect_count);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2GetLastVolumeMeterRms(KraitXAudio2VoiceHandle voice, float* out_left_rms,
                                                                  float* out_right_rms);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2StartVoice(KraitXAudio2VoiceHandle voice);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2StopVoice(KraitXAudio2VoiceHandle voice);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAudio2SetVoiceVolume(KraitXAudio2VoiceHandle voice, float volume);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint64_t XAudio2RenderFrames(KraitXAudio2Handle engine, float* out_stereo_pcm,
                                                          uint64_t max_frames);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t X3DAudioInitialize(uint32_t speaker_channel_mask, float speed_of_sound,
                                                        KraitX3DHandle* out_handle);
KRAIT_DLLEXPORT KRAIT_MS_ABI void X3DAudioRelease(KraitX3DHandle handle);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t X3DAudioCalculate(KraitX3DHandle handle, const struct KraitX3DListener* listener,
                                                       const struct KraitX3DEmitter* emitter, uint32_t flags,
                                                       struct KraitX3DDspSettings* out_dsp);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioClientCreate(KraitSpatialAudioClientHandle* out_client);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitSpatialAudioClientRelease(KraitSpatialAudioClientHandle client);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioGetMaxDynamicObjectCount(KraitSpatialAudioClientHandle client,
                                                                               uint32_t* out_count);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioIsFormatSupported(KraitSpatialAudioClientHandle client,
                                                                        const struct KraitWaveFormatEx* format);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioGetNativeStaticMask(KraitSpatialAudioClientHandle client,
                                                                          uint32_t* out_mask);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioActivateStream(KraitSpatialAudioClientHandle client,
                                                                     uint32_t sample_rate, uint32_t max_dynamic_objects,
                                                                     uint32_t static_object_mask,
                                                                     KraitSpatialAudioStreamHandle* out_stream);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitSpatialAudioStreamRelease(KraitSpatialAudioStreamHandle stream);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioStreamStart(KraitSpatialAudioStreamHandle stream);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioStreamStop(KraitSpatialAudioStreamHandle stream);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioStreamBeginUpdatingObjects(KraitSpatialAudioStreamHandle stream,
                                                                                 uint32_t* out_available_dynamic,
                                                                                 uint32_t* out_frame_count);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioStreamEndUpdatingObjects(KraitSpatialAudioStreamHandle stream);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioActivateObject(KraitSpatialAudioStreamHandle stream,
                                                                     uint32_t object_type,
                                                                     KraitSpatialAudioObjectHandle* out_object);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitSpatialAudioObjectRelease(KraitSpatialAudioObjectHandle object);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioObjectSetPosition(KraitSpatialAudioObjectHandle object, float x,
                                                                        float y, float z);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioObjectSetVolume(KraitSpatialAudioObjectHandle object,
                                                                      float volume);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioObjectSetEndOfStream(KraitSpatialAudioObjectHandle object,
                                                                           uint32_t frame_count);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitSpatialAudioObjectGetBuffer(KraitSpatialAudioObjectHandle object,
                                                                      float** out_buffer, uint32_t* out_frame_count);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint64_t KraitSpatialAudioStreamRenderStereo(KraitSpatialAudioStreamHandle stream,
                                                                          float* out_stereo_pcm, uint64_t max_frames);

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
