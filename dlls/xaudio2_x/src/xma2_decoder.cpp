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
    if (!codec || sample_rate == 0 || channels == 0) {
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

    const int send_rc = avcodec_send_packet(avctx, pkt);
    if (send_rc >= 0) {
        while (avcodec_receive_frame(avctx, frame) >= 0) {
            const int ch =
                frame->ch_layout.nb_channels > 0 ? frame->ch_layout.nb_channels : static_cast<int>(channels_);
            out.channels = static_cast<uint32_t>(ch);
            const int nb = frame->nb_samples;
            const size_t base = out.samples.size();
            out.samples.resize(base + static_cast<size_t>(nb) * static_cast<size_t>(ch));
            if (frame->format == AV_SAMPLE_FMT_FLTP && frame->extended_data) {
                for (int i = 0; i < nb; ++i) {
                    for (int c = 0; c < ch; ++c) {
                        const float* plane = reinterpret_cast<const float*>(frame->extended_data[c]);
                        out.samples[base + static_cast<size_t>(i * ch + c)] = plane ? plane[i] : 0.0f;
                    }
                }
            } else if (frame->format == AV_SAMPLE_FMT_S16P && frame->extended_data) {
                for (int i = 0; i < nb; ++i) {
                    for (int c = 0; c < ch; ++c) {
                        const int16_t* plane = reinterpret_cast<const int16_t*>(frame->extended_data[c]);
                        out.samples[base + static_cast<size_t>(i * ch + c)] =
                            plane ? (static_cast<float>(plane[i]) / 32768.0f) : 0.0f;
                    }
                }
            } else if (frame->format == AV_SAMPLE_FMT_FLT) {
                const float* src = reinterpret_cast<const float*>(frame->data[0]);
                if (src) {
                    std::memcpy(out.samples.data() + base, src, static_cast<size_t>(nb * ch) * sizeof(float));
                }
            }
            av_frame_unref(frame);
        }
    }

    av_packet_free(&pkt);
    av_frame_free(&frame);
    return send_rc >= 0;
}

} // namespace krait::audio
