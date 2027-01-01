# 04 — Velocity I/O (`dstorage_xs`), Audio (`xaudio2_x` / Spatial / `acp`) & Input (`GameInput`)

> **Back to:** [Design Index](./README.md)
> **Modules:** `crates/krait-dstorage/`, `crates/krait-xaudio2/`, `crates/krait-gameinput/`, `crates/krait-console-os/`
> **Scope:** This document describes Krait's **experimental native Rust crates** executed under `--runtime=native` (`krait-host` / CTest) alongside the **freestanding PE32+ shims** staged under `--runtime=proton`. Under `--runtime=proton`, `dstorage_pe.c` implements DirectStorage 1.2/1.3 (`IDStorageFactory`, `IDStorageQueue`/`1`/`2`/`3`, `IDStorageCustomDecompressionQueue`/`1`, `IDStorageCompressionCodec`), D3D12 upload-buffer GPU copies (`BUFFER`, `TEXTURE_REGION`, `MULTIPLE_SUBRESOURCES`, `MULTIPLE_SUBRESOURCES_RANGE`), and freestanding 32-stream bit-interleaved GDeflate 1.0 + RFC 1950 Zlib decompression via `krait_gdeflate_pe.h`; `xaudio2_x.dll` is a silent stub; and `GameInput*.dll` reads `KPG1` virtual gamepad files or falls back to physical XInput controllers, rumble, keyboard, and mouse via `xinput1_4.dll`/`user32.dll`.

---

## 1. Velocity I/O (`crates/krait-dstorage/`)

### 1.1 Pipeline Overview

```mermaid
flowchart LR
    Game["Synthetic Test (IDStorageQueueX::EnqueueRequest)"]
    Sched["Priority Scheduler (REALTIME / HIGH / NORMAL / LOW / SCRATCH)"]
    IoUring["Linux io_uring Worker Ring (O_DIRECT or Buffered Fallback)"]
    Router{"Compression Format"}
    Raw["NONE: Direct Staging Copy"]
    Zlib["ZLIB (RFC 1950): flate2"]
    GDeflate["GDEFLATE 1.0 (0x04, 0xFB): 32-Stream Bit-Interleaved (CPU / Vulkan Compute)"]
    BCPack["Synthetic BCPK rANS: Vulkan 1.3 Compute"]
    Detile["GFX10.3 Detile Compute Pass"]
    Dest["Destination VkBuffer / VkImage + Fence Signal"]

    Game --> Sched
    Sched --> IoUring
    IoUring --> Router
    Router --> Raw
    Router --> Zlib
    Router --> GDeflate
    Router --> BCPack
    Raw --> Dest
    Zlib --> Dest
    GDeflate --> Dest
    BCPack --> Detile
    Detile --> Dest
```

### 1.2 Queue, Configuration & Codec API
- **Factory & Queues:** `DStorageGetFactory`, `DStorageOpenFile`, `DStorageCreateQueue`, `DStorageCreateStatusArray`, `DStorageEnqueueRequest`, `DStorageEnqueueStatus`, `DStorageEnqueueSignal`, `DStorageCancelRequestsWithTag`, `DStorageSubmit`, and `DStorageRetrieveErrorRecord`.
- **Configuration & Compression Codec API:** `DStorageSetConfiguration`, `DStorageSetConfiguration1`, `DStorageCreateCompressionCodec`, `DStorageReleaseCodec`, `DStorageCodecCompressBufferBound`, `DStorageCodecCompressBuffer`, and `DStorageCodecDecompressBuffer`.
- **Priority Scheduler:** Services queues in weighted priority order with anti-starvation aging and a configurable in-flight cap (`KRAIT_DSTORAGE_MAX_INFLIGHT_MB`, default `256` MiB).

### 1.3 Linux `io_uring` Backend & UMA Safety
- Negotiates `O_DIRECT` when alignment and filesystem support allow, falling back cleanly to buffered reads/`pread` over `fuse-overlayfs` or unsupported filesystems.
- Calls `MarkCpuRangeWritableBeforeKernelIo(dest_va, dest_size)` prior to kernel writes targeting CPU-visible `MEM_GRAPHICS` regions, preventing `SIGBUS` under `UFFD_USER_MODE_ONLY`.

### 1.4 Compression Router

| Format | Execution Path & Compatibility | Implementation |
| :--- | :--- | :--- |
| **`NONE`** | Direct copy into CPU or GPU destination buffer | Builtin |
| **`ZLIB` (RFC 1950)** | Multi-threaded inflation | `flate2` (pure-Rust `miniz_oxide`) |
| **`GDEFLATE`** (`KRAIT_DSTORAGE_COMPRESSION_GDEFLATE = 3` in native crate; `1` in DirectStorage PE32+) | Microsoft `TileStream` `{0x04, 0xFB}` 64 KiB tiles (`tile_size_idx = 1`, `tile_offsets[0]` = last tile compressed size) with **32-stream bit-interleaved** `BTYPE=00/01/10` + DEFLATE64 extensions. Decoded via core Vulkan 1.3 compute shader `shaders/gdeflate_decode.comp` (with multi-threaded CPU fallback) in `krait-dstorage`, and via freestanding C11 `dlls/pe_shims/krait_gdeflate_pe.h` in `dstorage_pe.c`. | `crates/krait-dstorage/src/gdeflate.rs`, `shaders/gdeflate_decode.comp`, `dlls/pe_shims/krait_gdeflate_pe.h` |
| **`BCPACK`** | Synthetic `"BCPK"` v1 container decoded via Vulkan 1.3 byte-level rANS compute shader into **BC1, BC3, BC4, BC5, BC6H, BC7** output buffers, chained with GFX10.3 detiling. Not wire-compatible with retail Xbox BC-block BCPack. | `crates/krait-dstorage/src/bcpack.rs` |

---

## 2. Offline Audio Mixer (`crates/krait-xaudio2/`, `crates/krait-console-os/src/acp.rs`)

### 2.1 `XAudio2`, `XMA2` & `Opus`
- Float32 PCM mastering, submix, and source voice mixing (`XAudio2RenderFrames` / `KraitSpatialAudioStreamRenderStereo`) with `X3DAudio` spatial calculation, volume metering (`XAudio2GetLastVolumeMeterRms`), and an optional runtime-loaded `dlopen` PulseAudio/ALSA playback sink (`output_sink.rs`, enabled via `XAudio2SetAudioOutputEnabled` or `KRAIT_AUDIO_OUTPUT=1`, backend selectable via `KRAIT_AUDIO_SINK=auto|pulse|alsa|null` with headless null fallback).
- **`XMA2` (`0x0166`):** Decoded via FFmpeg `libavcodec` (`AV_CODEC_ID_XMA2`, through the minimal C11 ABI bridge `src/xma2_ffi.c`) into float32 PCM.
- **Xbox `Opus` (`0x704F`):** Decoded via `libopus` into float32 PCM.
- Preserves sample-accurate **`PlayBegin`, `PlayLength`, `LoopBegin`, `LoopLength`, and `LoopCount`** windowing.

### 2.2 `7.1.4` Bed Downmix & 3D Spatial Audio Engine
- **`DownmixFrameToStereo`:** Supports stereo, `5.1`, `7.1`, and 12-channel **`7.1.4`** (`KRAIT_AUDIO_OBJECT_TYPE_MASK_7_1_4 = 0x00001FFEu`) beds downmixed cleanly to stereo.
- **Spatial Audio Client / Stream / Object Engine (18 `KraitSpatialAudio*` C exports; 37 total `xaudio2_x` exports):**
  - Up to **128** concurrent dynamic 3D objects (`KraitSpatialAudioGetMaxDynamicObjectCount`).
  - Distance attenuation, equal-power ILD panning, fractional ITD delay line (up to 32 samples), elevation shelving, and end-of-stream (`EOS`) auto-release.

### 2.3 Console Audio Co-Processor (`acp.dll`)
`crates/krait-console-os/src/acp.rs` implements the `AcpHal*` API surface covering SHAPE context allocation, XMA/Opus packet submission, sample-rate conversion (`AcpHalProcessSrc`), EQ/mixer graph routing (`AcpHalConnectNodes`, `AcpHalMixBuffers`), queue/interrupt waits, and memory usage queries.

---

## 3. Input ABI (`crates/krait-gameinput/`)

- **GameInput v0–v4 COM ABI:** Implements `IGameInput`, `IGameInputDevice` (including `GetPnpPath`), `IGameInputReading` (including `GetSystemButtonState`), `IGameInputDispatcher`, `IGameInputMapper`, `DllGetClassObject`/`DllCanUnloadNow`, and **16 legacy C exports** operating on virtual/injected or live `evdev` reading snapshots and callbacks.
- **Linux `evdev` Polling (`src/evdev.rs`):** `GameInputPollEvdev` scans readable `/dev/input/event*` gamepads non-blockingly and normalizes axes, triggers, D-pad/HAT0, buttons, and Guide/Share system buttons through `EvdevGamepadMapper`.
- **PE32+ Overrides:** Cross-compiled freestanding `GameInput.dll` and `GameInputRedist.dll` shims in `dlls/pe_shims/` support GameInput v0–v4 (including v3.1/v4 IIDs), read Krait's 64-byte `KPG1` virtual gamepad state file (`KRAIT_GAMEPAD_STATE_FILE`) when active, and otherwise bridge live physical XInput controllers, rumble, keyboard, mouse, and UI navigation via dynamically loaded `xinput1_4.dll` (fallback `xinput1_3.dll`/`xinput9_1_0.dll`) and `user32.dll`.
