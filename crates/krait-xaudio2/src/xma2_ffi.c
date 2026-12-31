/* SPDX-License-Identifier: GPL-3.0-only */
#include <errno.h>
#include <limits.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavutil/channel_layout.h>
#include <libavutil/mem.h>
#include <libavutil/samplefmt.h>

typedef int (*krait_ff_emit_fn)(void* ud, const float* interleaved, size_t sample_count, uint32_t channels);

int krait_ff_xma2_available(void) {
    return avcodec_find_decoder(AV_CODEC_ID_XMA2) != NULL ? 1 : 0;
}

void* krait_ff_xma2_open(uint32_t sample_rate, uint32_t channels, uint32_t block_align, const uint8_t* extradata,
                         size_t extradata_size) {
    const AVCodec* codec = avcodec_find_decoder(AV_CODEC_ID_XMA2);
    if (!codec || sample_rate == 0u || sample_rate > (uint32_t)INT_MAX || channels == 0u || channels > 64u) {
        return NULL;
    }
    AVCodecContext* avctx = avcodec_alloc_context3(codec);
    if (!avctx) {
        return NULL;
    }
    avctx->sample_rate = (int)sample_rate;
    av_channel_layout_default(&avctx->ch_layout, (int)channels);
    avctx->block_align = (int)(block_align > 0u ? block_align : 2048u);
    avctx->request_sample_fmt = AV_SAMPLE_FMT_FLTP;

    if (extradata && extradata_size > 0u) {
        if (extradata_size > (size_t)(INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE)) {
            avcodec_free_context(&avctx);
            return NULL;
        }
        avctx->extradata_size = (int)extradata_size;
        avctx->extradata = (uint8_t*)av_mallocz(extradata_size + AV_INPUT_BUFFER_PADDING_SIZE);
        if (!avctx->extradata) {
            avcodec_free_context(&avctx);
            return NULL;
        }
        memcpy(avctx->extradata, extradata, extradata_size);
    }

    if (avcodec_open2(avctx, codec, NULL) < 0) {
        avcodec_free_context(&avctx);
        return NULL;
    }
    return avctx;
}

void krait_ff_xma2_close(void* ctx) {
    if (!ctx) {
        return;
    }
    AVCodecContext* avctx = (AVCodecContext*)ctx;
    avcodec_free_context(&avctx);
}

static int drain_frames(AVCodecContext* avctx, AVFrame* frame, uint32_t default_channels, krait_ff_emit_fn emit_cb,
                        void* ud) {
    float* tmp = NULL;
    size_t tmp_cap = 0u;
    int ok = 1;

    while (avcodec_receive_frame(avctx, frame) >= 0) {
        const int ch = frame->ch_layout.nb_channels > 0 ? frame->ch_layout.nb_channels : (int)default_channels;
        const int nb = frame->nb_samples;
        if (ch <= 0 || nb <= 0) {
            av_frame_unref(frame);
            continue;
        }
        const size_t ch_sz = (size_t)ch;
        const size_t nb_sz = (size_t)nb;
        if (nb_sz > SIZE_MAX / ch_sz) {
            av_frame_unref(frame);
            ok = 0;
            break;
        }
        const size_t total = nb_sz * ch_sz;
        if (total > SIZE_MAX / sizeof(float)) {
            av_frame_unref(frame);
            ok = 0;
            break;
        }
        if (total > tmp_cap) {
            float* next = (float*)realloc(tmp, total * sizeof(float));
            if (!next) {
                av_frame_unref(frame);
                ok = 0;
                break;
            }
            tmp = next;
            tmp_cap = total;
        }

        if (frame->format == AV_SAMPLE_FMT_FLTP && frame->extended_data) {
            for (size_t i = 0u; i < nb_sz; ++i) {
                for (size_t c = 0u; c < ch_sz; ++c) {
                    const float* plane = (const float*)frame->extended_data[c];
                    tmp[i * ch_sz + c] = plane ? plane[i] : 0.0f;
                }
            }
        } else if (frame->format == AV_SAMPLE_FMT_S16P && frame->extended_data) {
            for (size_t i = 0u; i < nb_sz; ++i) {
                for (size_t c = 0u; c < ch_sz; ++c) {
                    const int16_t* plane = (const int16_t*)frame->extended_data[c];
                    tmp[i * ch_sz + c] = plane ? ((float)plane[i] / 32768.0f) : 0.0f;
                }
            }
        } else if (frame->format == AV_SAMPLE_FMT_FLT && frame->data[0]) {
            memcpy(tmp, frame->data[0], total * sizeof(float));
        } else {
            memset(tmp, 0, total * sizeof(float));
        }

        if (!emit_cb(ud, tmp, total, (uint32_t)ch)) {
            av_frame_unref(frame);
            ok = 0;
            break;
        }
        av_frame_unref(frame);
    }

    free(tmp);
    return ok;
}

int krait_ff_xma2_decode_packet(void* ctx, const uint8_t* data, size_t size, uint32_t default_channels,
                                krait_ff_emit_fn emit_cb, void* ud) {
    if (!ctx || !data || !emit_cb || size == 0u || size > (size_t)INT_MAX) {
        return 0;
    }
    AVCodecContext* avctx = (AVCodecContext*)ctx;
    AVPacket* pkt = av_packet_alloc();
    AVFrame* frame = av_frame_alloc();
    if (!pkt || !frame) {
        if (pkt) {
            av_packet_free(&pkt);
        }
        if (frame) {
            av_frame_free(&frame);
        }
        return 0;
    }

    if (av_new_packet(pkt, (int)size) < 0) {
        av_packet_free(&pkt);
        av_frame_free(&frame);
        return 0;
    }
    memcpy(pkt->data, data, size);

    int send_rc = avcodec_send_packet(avctx, pkt);
    int drain_ok = 1;
    if (send_rc == AVERROR(EAGAIN)) {
        drain_ok = drain_frames(avctx, frame, default_channels, emit_cb, ud);
        if (drain_ok) {
            send_rc = avcodec_send_packet(avctx, pkt);
        }
    }
    if (drain_ok && send_rc >= 0) {
        drain_ok = drain_frames(avctx, frame, default_channels, emit_cb, ud);
    }

    av_packet_free(&pkt);
    av_frame_free(&frame);
    return (drain_ok && send_rc >= 0) ? 1 : 0;
}
