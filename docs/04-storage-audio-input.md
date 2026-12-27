# 04 — Velocity I/O (`dstorage_xs`), Audio (`XMA2`/`Opus`) & Input (`GameInput`)

> **Back to:** [Design Index](./README.md) | [Master Plan](../PLAN.md)
> **Modules:** `dlls/dstorage_xs/`, `dlls/xaudio2_x/`, `dlls/gameinput_x/`
> **Target Phases:** Phase 2 (`GameInput` baseline), Phase 5 (`dstorage_xs` + BCPack + `XMA2`/`Opus`)

---

## 1. Velocity I/O (`dstorage_xs.dll`)

### 1.1 Pipeline Overview

```mermaid
flowchart LR
    Game["Game (IDStorageQueueX::EnqueueRequest)"]
    Sched["Priority Scheduler (REALTIME / HIGH / NORMAL / LOW / SCRATCH)"]
    IoUring["Linux io_uring Worker Ring (O_DIRECT or Buffered Fallback)"]
    Router{"Compression Format"}
    Raw["NONE: Direct Staging Copy"]
    Zlib["ZLIB (RFC 1950): zlib-ng Thread Pool"]
    BCPack["BCPACK: Vulkan 1.3 Async Compute (bcpack-gpu-sdk)"]
    Detile["addrlib GFX10.3 Detile Compute Pass"]
    Dest["Destination VkBuffer / VkImage + Fence Signal"]

    Game --> Sched
    Sched --> IoUring
    IoUring --> Router
    Router --> Raw
    Router --> Zlib
    Router --> BCPack
    Raw --> Dest
    Zlib --> Dest
    BCPack --> Detile
    Detile --> Dest
```

### 1.2 COM Interface Surface
- **`IDStorageFactoryX`:** Opens files (`IDStorageFileX`), constructs queues (`IDStorageQueueX`), configures staging buffer size, and reports error records.
- **`IDStorageQueueX`:** Supports `EnqueueRequest`, `EnqueueSignal` (D3D12 fence completion), `EnqueueStatus` (`IDStorageStatusArrayX`), `Submit`, and `CancelRequestsWithTag`.
- **Priority Scheduler:** Services queues in strict weighted priority order (`REALTIME` > `HIGH` > `NORMAL` > `LOW` > `SCRATCH`) with an aging quantum to prevent low-priority asset starvation and a configurable in-flight memory backpressure cap (`KRAIT_DSTORAGE_MAX_INFLIGHT_MB`, default 256 MiB).

### 1.3 Linux `io_uring` Backend (via `__wine_unix_call`)
- Opens guest paths mapped from `G:\` onto the underlying Linux file descriptor inside `dstorage_xs.so`.
- Submits asynchronous `IORING_OP_READ` requests using registered fixed staging buffers (zero-copy ring submission).
- **`O_DIRECT` negotiation:** Attempts `O_DIRECT` only when offset, length, and destination pointer satisfy filesystem alignment (typically 4 KiB) **and** the underlying filesystem supports it; **seamlessly falls back to buffered reads** when running over `fuse-overlayfs` or filesystems returning `EINVAL`.

### 1.4 Compression & GPU Decompression Router

| Compression Format | Execution Path | Library / Source |
| :--- | :--- | :--- |
| **`NONE`** | Direct DMA copy into target `VkBuffer`/`VkImage` or host UMA buffer | Builtin |
| **`ZLIB` (RFC 1950)** | Multi-threaded CPU worker pool feeding output buffer / Vulkan staging upload | **`zlib-ng`** (zlib license) |
| **`BCPACK`** | Async **Vulkan 1.3 compute queue** decoding multi-mode rANS entropy streams into **BC1, BC3, BC4, BC5, BC6H, BC7** blocks, chained with **`addrlib` GFX10.3 detiling** directly into destination texture memory | Adapted from **`POMXARK/bcpack-gpu-sdk`** (MIT OR Apache-2.0) |

### 1.5 Interaction with UMA Fallback Tracker
Whenever a `dstorage_xs` request targets a CPU-visible `MEM_GRAPHICS` destination buffer, `dstorage_xs.so` **must** invoke:
```c
UmaRegionRegistry_MarkCpuRangeWritableBeforeKernelIo(dest_va, dest_size);
```
before submitting the `io_uring` read. This guarantees `UFFD_USER_MODE_ONLY` never triggers `SIGBUS` on kernel writes and keeps Tier 2 dirty-page bitmaps coherent.

---

## 2. Audio Pipeline (`dlls/xaudio2_x/`)

### 2.1 Base Engine (`FAudio`)
- Routes `XAudio2` (`xaudio2_8.dll`, `xaudio2_9.dll`), `X3DAudio`, and `XAPO` effects directly to Proton's mature **`FAudio`** (zlib license) backed by Linux **PipeWire** / PulseAudio.
- Provides spatial downmixing, submix routing, mastering limiter, and low-latency callback timing out of the box.

### 2.2 `XMA2` Interception (`FFmpeg` / `libavcodec`)
Xbox titles use proprietary **`XMA2`** compressed audio blocks (`WAVE_FORMAT_XMA2 = 0x0166`) that standard `FAudio` does not decode natively.
- Intercept `IXAudio2::CreateSourceVoice` and inspect `pSourceFormat->wFormatTag`.
- If `wFormatTag == 0x0166`:
  1. Instantiate a per-voice **`libavcodec`** decoder (`AV_CODEC_ID_XMA2`) initialized from the extended `XMA2WAVEFORMATEX` header (sample rate, channel count, block size, stream count).
  2. Create the underlying `FAudio` source voice configured for **32-bit IEEE float PCM** at matching sample rate and channel count.
  3. On `SubmitSourceBuffer`, decode compressed XMA2 packets lazily on an audio worker ring and feed decoded float32 PCM chunks into `FAudio`.
  4. Preserve exact sample-accurate **`PlayBegin`, `PlayLength`, `LoopBegin`, `LoopLength`, and `LoopCount`** boundaries by trimming decoded PCM frame offsets at stream start and loop points.

### 2.3 Hardware `Opus` (XAPU / SHAPE) Interception (`libopus`)
Series X\|S offloads **Opus** decoding to the dedicated audio co-processor (XAPU).
- Intercept Xbox Opus voice creation / XAPU decode APIs.
- Decode frames using **`libopus`** (BSD-3-Clause) on a dedicated real-time-priority worker thread pool feeding float32 PCM directly into `FAudio`.
- Track CPU usage via `KRAIT_LOG=audio=debug` to catch malformed packet framing early.

### 2.4 Spatial Audio
- Microsoft Spatial Sound / Dolby Atmos object-bed requests map gracefully to multichannel (`5.1`/`7.1`) or stereo HRTF downmix via `FAudio` + PipeWire so titles never fail initialization when proprietary Atmos licenses are absent.

---

## 3. Input Pipeline (`dlls/gameinput_x/`)

Xbox Series X\|S titles use Microsoft's unified **`GameInput`** API rather than legacy XInput.

- **Implementation Strategy:** Build `dlls/gameinput_x/` over Proton's evolving `gameinput.dll` base paired directly with **SDL3** (`SDL_Gamepad`, `hidraw` backend).
- **COM Interfaces Implemented:**
  - `IGameInput` (`GameInputCreate`, `GetCurrentReading`, `RegisterDeviceCallback`, `RegisterReadingCallback`)
  - `IGameInputDevice` (device info, vendor/product IDs, battery status, haptic/rumble caps)
  - `IGameInputReading` (gamepad, keyboard, and mouse snapshots with monotonic timestamps matching QPC)
  - `IGameInputDispatcher` (event-loop dispatch for async callbacks)
- **Xbox Series Controller Feature Parity:**
  - Full analog sticks with configurable deadzones, D-pad, ABXY, bumpers, View, Menu, **Share button**.
  - Dual main rumble motors (`SDL_RumbleGamepad`).
  - **Independent left & right impulse triggers** (`SDL_RumbleGamepadTriggers`).
  - Dynamic hot-plug connect/disconnect callbacks.
  - Seamless compatibility with **Steam Input** and **Gamescope** virtual Xbox controllers on Steam Deck.
