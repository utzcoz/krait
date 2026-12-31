// SPDX-License-Identifier: GPL-3.0-only
#include "krait/xaudio2_x.hpp"

extern "C" {
#include <libavcodec/avcodec.h>
#include <libavutil/channel_layout.h>
#include <libavutil/samplefmt.h>
}

#include <climits>
#include <cstring>

namespace krait::audio {

Xma2Decoder::~Xma2Decoder() {
    Shutdown();
}

void Xma2Decoder::Shutdown() {
    if (ctx_) {
        auto* avctx = static_cast<AVCodecContext*>(ctx_);
        avcodec_free_context(&avctx);
        ctx_ = nullptr;
    }
}

bool Xma2Decoder::CodecAvailable() {
    return avcodec_find_decoder(AV_CODEC_ID_XMA2) != nullptr;
}

bool Xma2Decoder::Initialize(uint32_t sample_rate, uint32_t channels, uint32_t block_align, const uint8_t* extradata,
                             size_t extradata_size) {
    Shutdown();
    const AVCodec* codec = avcodec_find_decoder(AV_CODEC_ID_XMA2);
    if (!codec || sample_rate == 0 || sample_rate > static_cast<uint32_t>(INT_MAX) || channels == 0 || channels > 64u) {
        return false;
    }
    AVCodecContext* avctx = avcodec_alloc_context3(codec);
    if (!avctx) {
        return false;
    }
    avctx->sample_rate = static_cast<int>(sample_rate);
    av_channel_layout_default(&avctx->ch_layout, static_cast<int>(channels));
    avctx->block_align = static_cast<int>(block_align > 0 ? block_align : 2048u);
    avctx->request_sample_fmt = AV_SAMPLE_FMT_FLTP;

    if (extradata && extradata_size > 0) {
        if (extradata_size > static_cast<size_t>(INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE)) {
            avcodec_free_context(&avctx);
            return false;
        }
        avctx->extradata_size = static_cast<int>(extradata_size);
        avctx->extradata = static_cast<uint8_t*>(av_mallocz(extradata_size + AV_INPUT_BUFFER_PADDING_SIZE));
        if (!avctx->extradata) {
            avcodec_free_context(&avctx);
            return false;
        }
        std::memcpy(avctx->extradata, extradata, extradata_size);
    }

    if (avcodec_open2(avctx, codec, nullptr) < 0) {
        avcodec_free_context(&avctx);
        return false;
    }

    ctx_ = avctx;
    sample_rate_ = sample_rate;
    channels_ = channels;
    return true;
}

bool Xma2Decoder::DecodePacket(const uint8_t* data, size_t size, DecodedPcm& out) {
    if (!ctx_ || !data || size == 0 || size > static_cast<size_t>(INT_MAX)) {
        return false;
    }
    auto* avctx = static_cast<AVCodecContext*>(ctx_);
    AVPacket* pkt = av_packet_alloc();
    AVFrame* frame = av_frame_alloc();
    if (!pkt || !frame) {
        if (pkt)
            av_packet_free(&pkt);
        if (frame)
            av_frame_free(&frame);
        return false;
    }

    if (av_new_packet(pkt, static_cast<int>(size)) < 0) {
        av_packet_free(&pkt);
        av_frame_free(&frame);
        return false;
    }
    std::memcpy(pkt->data, data, size);

    out.sample_rate = sample_rate_;
    out.channels = channels_;
    out.samples.clear();

    auto drain_frames = [&]() -> bool {
        while (avcodec_receive_frame(avctx, frame) >= 0) {
            const int ch =
                frame->ch_layout.nb_channels > 0 ? frame->ch_layout.nb_channels : static_cast<int>(channels_);
            const int nb = frame->nb_samples;
            if (ch <= 0 || nb <= 0) {
                av_frame_unref(frame);
                continue;
            }
            const size_t ch_sz = static_cast<size_t>(ch);
            const size_t nb_sz = static_cast<size_t>(nb);
            if (nb_sz > SIZE_MAX / ch_sz) {
                av_frame_unref(frame);
                return false;
            }
            const size_t add_samples = nb_sz * ch_sz;
            const size_t base = out.samples.size();
            if (add_samples > SIZE_MAX - base) {
                av_frame_unref(frame);
                return false;
            }
            out.channels = static_cast<uint32_t>(ch);
            out.samples.resize(base + add_samples, 0.0f);
            if (frame->format == AV_SAMPLE_FMT_FLTP && frame->extended_data) {
                for (size_t i = 0; i < nb_sz; ++i) {
                    for (size_t c = 0; c < ch_sz; ++c) {
                        const float* plane = reinterpret_cast<const float*>(frame->extended_data[c]);
                        out.samples[base + i * ch_sz + c] = plane ? plane[i] : 0.0f;
                    }
                }
            } else if (frame->format == AV_SAMPLE_FMT_S16P && frame->extended_data) {
                for (size_t i = 0; i < nb_sz; ++i) {
                    for (size_t c = 0; c < ch_sz; ++c) {
                        const int16_t* plane = reinterpret_cast<const int16_t*>(frame->extended_data[c]);
                        out.samples[base + i * ch_sz + c] = plane ? (static_cast<float>(plane[i]) / 32768.0f) : 0.0f;
                    }
                }
            } else if (frame->format == AV_SAMPLE_FMT_FLT) {
                const float* src = reinterpret_cast<const float*>(frame->data[0]);
                if (src) {
                    std::memcpy(out.samples.data() + base, src, add_samples * sizeof(float));
                }
            }
            av_frame_unref(frame);
        }
        return true;
    };

    int send_rc = avcodec_send_packet(avctx, pkt);
    bool drain_ok = true;
    if (send_rc == AVERROR(EAGAIN)) {
        drain_ok = drain_frames();
        if (drain_ok) {
            send_rc = avcodec_send_packet(avctx, pkt);
        }
    }
    if (drain_ok && send_rc >= 0) {
        drain_ok = drain_frames();
    }

    av_packet_free(&pkt);
    av_frame_free(&frame);
    return drain_ok && send_rc >= 0;
}

} // namespace krait::audio
