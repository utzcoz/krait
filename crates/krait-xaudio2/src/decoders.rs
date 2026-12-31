// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::c_void;

const OPUS_OK: i32 = 0;

type KraitFfEmitFn =
    Option<unsafe extern "C" fn(*mut c_void, *const f32, usize, u32) -> libc::c_int>;

extern "C" {
    fn krait_ff_xma2_available() -> libc::c_int;
    fn krait_ff_xma2_open(
        sample_rate: u32,
        channels: u32,
        block_align: u32,
        extradata: *const u8,
        extradata_size: usize,
    ) -> *mut c_void;
    fn krait_ff_xma2_close(ctx: *mut c_void);
    fn krait_ff_xma2_decode_packet(
        ctx: *mut c_void,
        data: *const u8,
        size: usize,
        default_channels: u32,
        emit_cb: KraitFfEmitFn,
        ud: *mut c_void,
    ) -> libc::c_int;

    fn opus_decoder_create(fs: i32, channels: libc::c_int, error: *mut libc::c_int) -> *mut c_void;
    fn opus_decoder_destroy(st: *mut c_void);
    fn opus_decode_float(
        st: *mut c_void,
        data: *const u8,
        len: i32,
        pcm: *mut f32,
        frame_size: libc::c_int,
        decode_fec: libc::c_int,
    ) -> libc::c_int;
}

#[derive(Debug, Clone)]
pub struct DecodedPcm {
    pub sample_rate: u32,
    pub channels: u32,
    pub samples: Vec<f32>,
}

impl Default for DecodedPcm {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            channels: 2,
            samples: Vec::new(),
        }
    }
}

impl DecodedPcm {
    pub fn frame_count(&self) -> u64 {
        if self.channels > 0 {
            (self.samples.len() as u64) / (self.channels as u64)
        } else {
            0
        }
    }
}

pub struct Xma2Decoder {
    ctx: *mut c_void,
    sample_rate: u32,
    channels: u32,
}

unsafe impl Send for Xma2Decoder {}

impl Default for Xma2Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Xma2Decoder {
    fn drop(&mut self) {
        self.shutdown();
    }
}

unsafe extern "C" fn collect_ff_pcm(
    ud: *mut c_void,
    interleaved: *const f32,
    sample_count: usize,
    channels: u32,
) -> libc::c_int {
    if ud.is_null() || interleaved.is_null() {
        return 0;
    }
    let out = &mut *(ud as *mut DecodedPcm);
    if out.samples.len().checked_add(sample_count).is_none() {
        return 0;
    }
    out.channels = channels;
    let slice = std::slice::from_raw_parts(interleaved, sample_count);
    out.samples.extend_from_slice(slice);
    1
}

impl Xma2Decoder {
    pub fn new() -> Self {
        Self {
            ctx: std::ptr::null_mut(),
            sample_rate: 48_000,
            channels: 2,
        }
    }

    pub fn codec_available() -> bool {
        unsafe { krait_ff_xma2_available() != 0 }
    }

    pub fn is_initialized(&self) -> bool {
        !self.ctx.is_null()
    }

    fn shutdown(&mut self) {
        if !self.ctx.is_null() {
            unsafe {
                krait_ff_xma2_close(self.ctx);
            }
            self.ctx = std::ptr::null_mut();
        }
    }

    pub fn initialize(
        &mut self,
        sample_rate: u32,
        channels: u32,
        block_align: u32,
        extradata: Option<&[u8]>,
    ) -> bool {
        self.shutdown();
        let (extra_ptr, extra_len) = match extradata {
            Some(bytes) if !bytes.is_empty() => (bytes.as_ptr(), bytes.len()),
            _ => (std::ptr::null(), 0),
        };
        let ctx =
            unsafe { krait_ff_xma2_open(sample_rate, channels, block_align, extra_ptr, extra_len) };
        if ctx.is_null() {
            return false;
        }
        self.ctx = ctx;
        self.sample_rate = sample_rate;
        self.channels = channels;
        true
    }

    pub fn decode_packet(&mut self, data: &[u8], out: &mut DecodedPcm) -> bool {
        if self.ctx.is_null() || data.is_empty() || data.len() > i32::MAX as usize {
            return false;
        }
        out.sample_rate = self.sample_rate;
        out.channels = self.channels;
        out.samples.clear();

        let ok = unsafe {
            krait_ff_xma2_decode_packet(
                self.ctx,
                data.as_ptr(),
                data.len(),
                self.channels,
                Some(collect_ff_pcm),
                (out as *mut DecodedPcm).cast::<c_void>(),
            )
        };
        ok != 0
    }
}

pub struct XboxOpusDecoder {
    decoder: *mut c_void,
    sample_rate: u32,
    channels: u32,
}

unsafe impl Send for XboxOpusDecoder {}

impl Default for XboxOpusDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for XboxOpusDecoder {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl XboxOpusDecoder {
    pub fn new() -> Self {
        Self {
            decoder: std::ptr::null_mut(),
            sample_rate: 48_000,
            channels: 2,
        }
    }

    pub fn is_initialized(&self) -> bool {
        !self.decoder.is_null()
    }

    fn shutdown(&mut self) {
        if !self.decoder.is_null() {
            unsafe {
                opus_decoder_destroy(self.decoder);
            }
            self.decoder = std::ptr::null_mut();
        }
    }

    pub fn initialize(&mut self, sample_rate: u32, channels: u32) -> bool {
        self.shutdown();
        if channels == 0 || channels > 2 || sample_rate == 0 || sample_rate > i32::MAX as u32 {
            return false;
        }
        let mut err: libc::c_int = OPUS_OK;
        let dec = unsafe { opus_decoder_create(sample_rate as i32, channels as i32, &mut err) };
        if dec.is_null() || err != OPUS_OK {
            if !dec.is_null() {
                unsafe {
                    opus_decoder_destroy(dec);
                }
            }
            return false;
        }
        self.decoder = dec;
        self.sample_rate = sample_rate;
        self.channels = channels;
        true
    }

    pub fn decode_single_packet(
        &mut self,
        data: &[u8],
        frame_size: i32,
        out_interleaved: &mut Vec<f32>,
    ) -> bool {
        if self.decoder.is_null()
            || data.is_empty()
            || data.len() > i32::MAX as usize
            || frame_size <= 0
        {
            return false;
        }
        let Some(cap) = (frame_size as usize).checked_mul(self.channels as usize) else {
            return false;
        };
        out_interleaved.resize(cap, 0.0);
        let decoded = unsafe {
            opus_decode_float(
                self.decoder,
                data.as_ptr(),
                data.len() as i32,
                out_interleaved.as_mut_ptr(),
                frame_size,
                0,
            )
        };
        if decoded < 0 {
            out_interleaved.clear();
            return false;
        }
        out_interleaved.truncate((decoded as usize) * (self.channels as usize));
        true
    }

    pub fn decode_framed_stream(&mut self, data: &[u8], out: &mut DecodedPcm) -> bool {
        if self.decoder.is_null() {
            return false;
        }
        out.sample_rate = self.sample_rate;
        out.channels = self.channels;
        out.samples.clear();

        // 120 ms is the maximum valid Opus packet duration.
        let Some(max_frame_u64) = (self.sample_rate as u64).checked_mul(120).map(|v| v / 1000)
        else {
            return false;
        };
        let Ok(max_frame) = i32::try_from(max_frame_u64) else {
            return false;
        };

        let mut tmp = Vec::new();
        let mut pos = 0usize;
        while pos + 4 <= data.len() {
            let pkt_len =
                u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]])
                    as usize;
            pos += 4;
            if pkt_len == 0 || pkt_len > data.len() - pos {
                return false;
            }
            if !self.decode_single_packet(&data[pos..pos + pkt_len], max_frame, &mut tmp) {
                return false;
            }
            out.samples.extend_from_slice(&tmp);
            pos += pkt_len;
        }
        pos == data.len() && !out.samples.is_empty()
    }
}
