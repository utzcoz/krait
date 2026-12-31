// SPDX-License-Identifier: GPL-3.0-only
#include "krait/xaudio2_x.hpp"

#include <opus/opus.h>

#include <climits>
#include <cstring>

namespace krait::audio {

XboxOpusDecoder::~XboxOpusDecoder() {
    Shutdown();
}

void XboxOpusDecoder::Shutdown() {
    if (decoder_) {
        opus_decoder_destroy(static_cast<OpusDecoder*>(decoder_));
        decoder_ = nullptr;
    }
}

bool XboxOpusDecoder::Initialize(uint32_t sample_rate, uint32_t channels) {
    Shutdown();
    if (channels == 0 || channels > 2) {
        return false;
    }
    int err = OPUS_OK;
    OpusDecoder* dec = opus_decoder_create(static_cast<opus_int32>(sample_rate), static_cast<int>(channels), &err);
    if (!dec || err != OPUS_OK) {
        if (dec) {
            opus_decoder_destroy(dec);
        }
        return false;
    }
    decoder_ = dec;
    sample_rate_ = sample_rate;
    channels_ = channels;
    return true;
}

bool XboxOpusDecoder::DecodeSinglePacket(const uint8_t* data, size_t size, int frame_size,
                                         std::vector<float>& out_interleaved) {
    if (!decoder_ || !data || size == 0 || size > static_cast<size_t>(INT32_MAX) || frame_size <= 0) {
        return false;
    }
    out_interleaved.resize(static_cast<size_t>(frame_size) * channels_);
    const int decoded = opus_decode_float(static_cast<OpusDecoder*>(decoder_), data, static_cast<opus_int32>(size),
                                          out_interleaved.data(), frame_size, 0);
    if (decoded < 0) {
        out_interleaved.clear();
        return false;
    }
    out_interleaved.resize(static_cast<size_t>(decoded) * channels_);
    return true;
}

bool XboxOpusDecoder::DecodeFramedStream(const uint8_t* data, size_t size, DecodedPcm& out) {
    if (!decoder_ || !data) {
        return false;
    }
    out.sample_rate = sample_rate_;
    out.channels = channels_;
    out.samples.clear();

    const int max_frame = static_cast<int>((sample_rate_ * 120u) / 1000u); /* 120 ms max Opus frame */
    std::vector<float> tmp;
    size_t pos = 0;
    while (pos + 4 <= size) {
        uint32_t pkt_len = 0;
        std::memcpy(&pkt_len, data + pos, 4);
        pos += 4;
        if (pkt_len == 0 || pkt_len > size - pos) {
            return false;
        }
        if (!DecodeSinglePacket(data + pos, pkt_len, max_frame, tmp)) {
            return false;
        }
        out.samples.insert(out.samples.end(), tmp.begin(), tmp.end());
        pos += pkt_len;
    }
    return pos == size && !out.samples.empty();
}

} // namespace krait::audio
