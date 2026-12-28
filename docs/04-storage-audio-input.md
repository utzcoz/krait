# 04 — Velocity I/O (`dstorage_xs`), Audio (`xaudio2_x` / Spatial / `acp`) & Input (`GameInput`)

> **Back to:** [Design Index](./README.md)
> **Modules:** `dlls/dstorage_xs/`, `dlls/xaudio2_x/`, `dlls/gameinput_x/`, `crates/krait-gameinput/`, `crates/krait-console-os/`

---

## 1. Velocity I/O (`dlls/dstorage_xs/`, `dlls/pe_shims/dstorage_pe.c`)

### 1.1 Pipeline Overview

```mermaid
flowchart LR
    Game["Game (IDStorageQueueX::EnqueueRequest)"]
    Sched["Priority Scheduler (REALTIME / HIGH / NORMAL / LOW / SCRATCH)"]
    IoUring["Linux io_uring Worker Ring (O_DIRECT or Buffered Fallback)"]
    Router{"Compression Format"}
    Raw["NONE: Direct Staging Copy"]
    Zlib["ZLIB (RFC 1950): zlib"]
    GDeflate["GDEFLATE (0x04, 0xFB): Parallel 64 KiB Tiles"]
    BCPack["BCPACK: Vulkan 1.3 Async Compute"]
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

| Format | Execution Path | Implementation |
| :--- | :--- | :--- |
| **`NONE`** | Direct copy into CPU or GPU destination buffer | Builtin |
| **`ZLIB` (RFC 1950)** | Multi-threaded inflation | System `zlib` |
| **`GDEFLATE`** (`KRAIT_DSTORAGE_COMPRESSION_GDEFLATE = 3`) | Clean-room multi-tile container (`{0x04, 0xFB}` magic, 64 KiB tiles, raw RFC 1951 inflate/deflate via `zlib -MAX_WBITS`, parallel tile decode capped at 4 threads) wired into both CPU and GPU queue execution | `dlls/dstorage_xs/src/dstorage_xs.cpp` |
| **`BCPACK`** | Vulkan 1.3 compute shader decoding multi-stream 12-bit rANS entropy streams into **BC1, BC3, BC4, BC5, BC6H, BC7**, chained with GFX10.3 detiling | `dlls/dstorage_xs/` |

---

## 2. Audio Pipeline (`dlls/xaudio2_x/`, `crates/krait-console-os/src/acp.rs`)

### 2.1 `XAudio2`, `XMA2` & `Opus`
- Mastering, submix, and source voice mixing with `X3DAudio` spatial calculation and volume metering (`XAudio2GetLastVolumeMeterRms`).
- **`XMA2` (`0x0166`):** Decoded via FFmpeg `libavcodec` (`AV_CODEC_ID_XMA2`) into float32 PCM.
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

## 3. Input Pipeline (`crates/krait-gameinput/`, `dlls/gameinput_x/`)

- **Full GameInput v0–v3 COM ABI:** Implements `IGameInput`, `IGameInputDevice`, `IGameInputReading`, `IGameInputDispatcher`, and `IGameInputMapper`, plus **16 legacy C exports**.
- **PE32+ Overrides:** Cross-compiled freestanding `GameInput.dll` and `GameInputRedist.dll` shims in `dlls/pe_shims/`.
- **Controller Feature Parity:** Analog sticks with deadzones, D-pad, ABXY, bumpers, View/Menu/Share, dual rumble motors, impulse triggers, keyboard/mouse snapshots, and hot-plug device callbacks compatible with Steam Input and Gamescope.
