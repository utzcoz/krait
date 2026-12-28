# 06 — Zero-Permission Gameplay Automation (`krait-play`)

> **Back to:** [Design Index](./README.md)
> **Modules:** `tools/krait-play/`, `dlls/pe_shims/xinput_virtual_pe.c`, `dlls/pe_shims/wgi_virtual_pe.c`, `dlls/pe_shims/krait_input_bridge_pe.c`, `dlls/pe_shims/gameinput_pe.c`

---

## 1. Architecture Overview

`krait-play` provides scripted and closed-loop gameplay automation for titles running under Wine/Proton **without requesting any host device permissions** (no `/dev/uinput`, `/dev/input/*`, or `/dev/hidraw*` access).

All input injection stays isolated inside the Wine/Proton session prefix:

```text
krait-play CLI
  └── Unix domain socket (control.sock, 0600)
        └── krait-play daemon
              ├── gamepad_state.bin (64-byte KPG1, 0600)
              │     ├── build/pe_play_dlls/xinput{1_4,1_3,9_1_0}.dll
              │     ├── build/pe_play_dlls/windows.gaming.input.dll
              │     └── dlls/pe_shims/gameinput_pe.c
              ├── bridge_cmd.txt / bridge_ack.txt (0600)
              │     └── build/pe_play_dlls/krait-input-bridge.exe (user32.dll)
              └── capture (spectacle -b -n -a -e -S, pure-Rust PNG & P6 PPM stats, downscaling, grid overlay)
```

Opt-in playtest PE binaries build into a dedicated `${CMAKE_BINARY_DIR}/pe_play_dlls` directory so normal `krait-run` launches continue using Wine/Proton's native physical-controller `xinput*.dll` and `windows.gaming.input.dll`. `wgi_virtual_pe.c` implements WinRT activation factories, `IGamepad`/`IGamepad2`, `IGameController`, `IGameControllerBatteryInfo`, `IRawGameController`/`IRawGameController2`, and parameterized `IVectorView`/`IIterable`/`IIterator` collections over `KPG1` so titles using `Windows.Gaming.Input` receive virtual controller events and readings identically to XInput titles.

---

## 2. Virtual Gamepad State Format (`KPG1`)

`gamepad_state.bin` is a fixed 64-byte little-endian file updated atomically with `pwrite(fd, buf, 64, 0)`:

| Offset | Type | Field | Description |
| ---: | :--- | :--- | :--- |
| `0` | `u32` | `magic` | `0x4B504731` (`KPG1`) |
| `4` | `u32` | `version` | `1` |
| `8` | `u32` | `packet_number` | Monotonic counter incremented on every input change |
| `12` | `u32` | `connected_mask` | Bit `n` indicates controller slot `n` is connected |
| `16` | `u16` | `buttons` | Standard XInput button bitmask |
| `18` | `u8` | `left_trigger` | Left trigger (`0..255`) |
| `19` | `u8` | `right_trigger` | Right trigger (`0..255`) |
| `20` | `i16` | `thumb_lx` | Left thumbstick X (`-32767..32767`) |
| `22` | `i16` | `thumb_ly` | Left thumbstick Y (`-32767..32767`) |
| `24` | `i16` | `thumb_rx` | Right thumbstick X (`-32767..32767`) |
| `26` | `i16` | `thumb_ry` | Right thumbstick Y (`-32767..32767`) |
| `28..64` | `u8[36]` | `reserved` | Zero-filled |

`krait-run` forwards `KRAIT_GAMEPAD_STATE_FILE` (as a Wine `Z:\...` path) when `--extra-pe-shims-dir` is supplied, and signals `KRAIT_LAUNCH_READY_FILE` right after prefix setup completes so `krait-play` starts `krait-input-bridge.exe` without blocking bootstrap `wineserver -w`.

---

## 3. In-Prefix Win32 Input Bridge (`krait-input-bridge.exe`)

`krait-input-bridge.exe` runs inside the same Wine/Proton prefix as the game and polls newline-delimited ASCII commands from `KRAIT_BRIDGE_CMD_FILE`, appending ack lines to `KRAIT_BRIDGE_ACK_FILE`:

- `FOCUS` — enumerates visible top-level windows, focuses the largest non-utility window, and reports its bounding rect.
- `KEY_DOWN <vk>` / `KEY_UP <vk>` / `KEY_TAP <vk> <hold_ms>` — dispatches `SendInput` and `PostMessageA` keyboard events.
- `MOUSE_MOVE <nx_10000> <ny_10000>` — maps normalized `0..10000` coordinates into the target window's client rect.
- `MOUSE_CLICK <nx_10000> <ny_10000> <btn> <hold_ms>` — moves and clicks left (`0`), right (`1`), or middle (`2`) mouse button.
- `QUIT` — acknowledges and exits cleanly.

---

## 4. Capture, Grid Overlay & Privacy

- Captures default to **active-window mode** (`spectacle -b -n -a -e -S`) so unrelated desktop windows are excluded; pass `--mode=fullscreen` to capture the full display.
- Pure-Rust image analysis supports both PNG (default, with `--grid` companion overlay) and fast uncompressed `P6` PPM (`--format=ppm --max-width 320`, used automatically by closed-loop policies and polling steps to avoid PNG encode/decode overhead), reporting dimensions, mean luma, luma standard deviation, `is_near_black`, thumbnail hash, and `motion_delta` relative to the previous frame.
- `--grid` writes a companion `*_grid.png` with normalized `0.1..0.9` guide lines and coordinate labels for targeting UI buttons.
- Local session state defaults to `$XDG_STATE_HOME/krait-play` (or `~/.local/state/krait-play`, override with `KRAIT_PLAY_DIR` or `--state-dir`). Repository-local `.krait-play/`, `playtest/`, `playbooks/`, `captures/`, `screenshots/`, and `recordings/` are gitignored and blocked from staging by `scripts/check_hygiene.sh --staged`.

---

## 5. CLI & Playbook Usage

```bash
# Start a session (kills any prior session in the same state dir first)
krait-play start /path/to/unpacked-title --runtime=proton --state-dir .krait-play --wait-ready 15
krait-play status --state-dir .krait-play --json

# Capture frame with normalized coordinate grid or fast downscaled P6 PPM
krait-play capture --name menu --grid --state-dir .krait-play
krait-play capture --name frame --format=ppm --max-width 320 --state-dir .krait-play

# Send virtual gamepad, keyboard, or mouse inputs
krait-play pad-tap a --state-dir .krait-play
krait-play pad-hold b --state-dir .krait-play
krait-play pad-release b --state-dir .krait-play
krait-play pad-stick left 0.8 0.0 --state-dir .krait-play
krait-play pad-trigger right 255 --state-dir .krait-play
krait-play key-tap enter --state-dir .krait-play
krait-play key-hold shift --state-dir .krait-play
krait-play key-release shift --state-dir .krait-play
krait-play mouse-move 0.50 0.50 --state-dir .krait-play
krait-play mouse-click 0.50 0.82 --state-dir .krait-play

# Run a closed-loop policy or JSON playbook
krait-play auto-play --policy=arena-kite --duration 5 --state-dir .krait-play
krait-play auto-play --policy=story-advance --duration 10 --state-dir .krait-play
krait-play auto-play --policy=policy-exec --exec /path/to/agent-policy --duration 10 --state-dir .krait-play
krait-play run-playbook .krait-play/sample.json --state-dir .krait-play

# Stop and clean up (terminates process groups, wineserver, and stale overlays)
krait-play stop --all --state-dir .krait-play
krait-play clean --state-dir .krait-play
```

Example playbook JSON:

```json
{
  "name": "SampleTitle Smoke",
  "steps": [
    { "action": "focus" },
    { "action": "wait_non_black", "timeout_ms": 15000 },
    { "action": "capture", "name": "title", "grid": true },
    { "action": "pad_tap", "button": "a", "hold_ms": 100 },
    { "action": "wait", "ms": 1500 },
    { "action": "assert_alive" },
    { "action": "pad_reset" }
  ]
}
```
