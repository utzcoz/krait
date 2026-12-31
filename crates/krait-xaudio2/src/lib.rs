// SPDX-License-Identifier: GPL-3.0-only
#![allow(clippy::missing_safety_doc)]

pub mod abi;
pub mod decoders;
pub mod dsp;
pub mod engine;
pub mod output_sink;
pub mod spatial;

pub use abi::*;
pub use decoders::{DecodedPcm, XboxOpusDecoder, Xma2Decoder};
pub use dsp::{
    apply_play_and_loop_window, downmix_frame_to_stereo, X3DAudioCalculate, X3DAudioInitialize,
    X3DAudioRelease,
};
pub use engine::{
    XAudio2Create, XAudio2CreateMasteringVoice, XAudio2CreateSourceVoice, XAudio2CreateSubmixVoice,
    XAudio2DestroyVoice, XAudio2FlushAsyncDecode, XAudio2GetAudioSinkBackend,
    XAudio2GetLastVolumeMeterRms, XAudio2Release, XAudio2RenderFrames,
    XAudio2SetAudioOutputEnabled, XAudio2SetEffectChain, XAudio2SetOutputVoice,
    XAudio2SetVoiceVolume, XAudio2StartVoice, XAudio2StopVoice, XAudio2SubmitSourceBuffer,
    XAudio2SubmitSourceBufferAsync,
};
pub use output_sink::{AudioSinkBackend, LinuxAudioSink};
pub use spatial::{
    KraitSpatialAudioActivateObject, KraitSpatialAudioActivateStream,
    KraitSpatialAudioClientCreate, KraitSpatialAudioClientRelease,
    KraitSpatialAudioGetMaxDynamicObjectCount, KraitSpatialAudioGetNativeStaticMask,
    KraitSpatialAudioIsFormatSupported, KraitSpatialAudioObjectGetBuffer,
    KraitSpatialAudioObjectRelease, KraitSpatialAudioObjectSetEndOfStream,
    KraitSpatialAudioObjectSetPosition, KraitSpatialAudioObjectSetVolume,
    KraitSpatialAudioStreamBeginUpdatingObjects, KraitSpatialAudioStreamEndUpdatingObjects,
    KraitSpatialAudioStreamRelease, KraitSpatialAudioStreamRenderStereo,
    KraitSpatialAudioStreamStart, KraitSpatialAudioStreamStop,
};
