# 07 — Native GPUI Desktop Launcher (`krait-gui`)

> **Back to:** [Design Index](./README.md) · [Interactive HTML Mock](./gui-design-mock.html)
> **Modules:** `gui/` (`krait-gui`), `crates/krait-cloud/src/multiplayer.rs`

## 1. Architecture

`krait-gui` is a pure-Rust desktop launcher built on **GPUI `0.3.0`** with no webviews, Electron, Tauri, HTML, or JavaScript.

- **Display backends:** Wayland by default (`default = ["wayland"]`); optional X11 with `--features x11`.
- **Icons & desktop entry:** Uses `io.github.krait.Krait` as Wayland `app_id` and X11 `WM_CLASS` with an embedded 128×128 RGBA icon. On startup, installs hicolor icons and `~/.local/share/applications/io.github.krait.Krait.desktop` unless `KRAIT_GUI_SKIP_DESKTOP_INSTALL=1`.
- **Controllers (`gui/src/controller.rs`):** Zero-permission Linux monitor reading `evdev`, `jsdev` fallback, and optional `KPG1` files (`KRAIT_GAMEPAD_STATE_FILE`). Handles hot-plugging, deadzone hysteresis, directional repeat, and auto-pause during gameplay.
- **Localization (`gui/src/i18n.rs`):** Supports **English (`en`)**, **Simplified Chinese (`zh-CN`)**, and **Traditional Chinese (`zh-TW`)**, with system-locale `Auto` mode and `KRAIT_GUI_LANG` override.
- **Console shell:** Top pill bar, dynamic Home hero and recent strip, slide-over Xbox Guide (`G`/`F1`), keyboard/controller navigation, and optional `KRAIT_GUI_START_VIEW`.
- **Support classification:** Replaces unconditional `PC` assumptions with deterministic badges (`Supported`, `Console · Ready`, `Console · Needs CIK`, `Not Supported`) and filters (`All`, `Supported`, `Installed`, `Owned`, `Games`, `Apps`, `Console`, `Favorites`, `Running`).
- **Retail console packages:** Imports user-owned `.xvc`/`.xvd` images using user-supplied `.cik` keys via `krait-run inspect-pkg`/`unpack-pkg` and routes console packages to `--target=scarlett`. Keys stay outside the repository.
- **Live multiplayer:** Integrates MPSD, SmartMatch, RTA reachability checks, ES256 request signing, incoming invites, active session management, and joinable friends inside the Guide `People` tab.
- **Background work:** Silent startup XSTS refresh (KDE KWallet / GNOME Secret Service), library scans, persistent downloads (`~/.config/krait-gui/downloads.json`), cover fetches, launches, and lifecycle tasks run on worker threads communicating via `std::sync::mpsc`.

## 2. Backend Modules

All non-UI modules compile and test without GPUI:

| Module | Responsibility |
| :--- | :--- |
| `controller.rs` | `evdev`, `jsdev`, and `KPG1` virtual gamepad monitor and action mapping |
| `i18n.rs` | Locale resolution, DisplayCatalog language tags, and `en`/`zh-CN`/`zh-TW` string tables |
| `models.rs` | Core state structs (`GameEntry`, `ItemKind`, `PackageKind`, `SupportStatus`, `PersistedDownloadJob`, `PerGameConfig`, `GlobalSettings`, `AccountState`, `DownloadJob`, UI tabs/filters) |
| `storage.rs` | XDG JSON persistence under `~/.config/krait-gui/` (`settings.json`, `favorites.json`, `playtime.json`, `downloads.json`, per-game configs) and cover cache under `~/.cache/krait-gui/covers/` |
| `library.rs` | Local package scanner (`MicrosoftGame.config` and `AppxManifest.xml`), `.cik` counter, account merge, sorting/filtering, Home strip ordering, Gamerscore totals |
| `xbox_api.rs` | HTTPS client for TitleHub (`detail.availabilities[].ProductId`), paginated Store Inventory (`itemType=Game`), Collections v7, PC Game Pass SIGL catalog, DisplayCatalog platform enrichment (deterministic `BoxArt` / `TitledHeroArt` / `Poster` cover selection), support classification, and Xbox Store Image API resized HTTPS thumbnails (`store-images.s-microsoft.com`, `images-eds-ssl.xboxlive.com`) |
| `lifecycle.rs` | `xodus-cli` auth & silent startup refresh (`XODUS_LOG` scrubbed), social/presence/multiplayer fetches, console package inspection/unpacking, `axel` download runner, `krait-run` launcher, checkpoints, achievements, and cleanup |

## 3. Views

| View | Capabilities |
| :--- | :--- |
| **Home** | Hero panel synced to focused tile with kind/support/multiplayer badges, recent titles strip, active download banner, favorites row, and hub tiles |
| **Xbox Guide** | Left-docked overlay (`Home`, `People` with RTA status/invites/active session, `Achievements`, `Queue`, `System`) toggled via `G` / `F1` |
| **My Games & Apps** | Grid/list toggle, search (`Y`), filters (`All`, `Supported`, `Installed`, `Owned`, `Games`, `Apps`, `Console`, `Favorites`, `Running`), sorting, and `+ Add Game` modal (Store ID, local folder, or `.xvc`/`.xvd` + `.cik` import) |
| **Game Detail** | Tabs for `Overview` (package kind & support reason), `Settings` (runtime, profile, Smart Delivery target, CIK key path, live multiplayer, online/offline, NVAPI, request signing), `Saves` (pull, status, 2-step confirmed push, checkpoints, backup/conflict restore), `Achievements`, `Audit`, and `Live Log` |
| **Store & Owned** | Owned games sync (`TitleHub` + `xodus-cli collection` MSA Store game entitlements, excluding common Store apps), DisplayCatalog lookup, **PC Game Pass** catalog browsing with `Load More`, uncropped cover thumbnails, support badges, and inline download queue progress buttons (`Queued` / `Resolving` / `Downloading % · speed` / `Extracting` / `Resume` / `Retry`) |
| **Queue** | Persistent parallel `scripts/download_game.sh` jobs (`downloads.json`) with streaming PTY-backed `axel` progress (`\r`/`\n` parsing, `MM:SS` / `HH:MM:SS` / `XhYY` / `XdYY` ETAs), speed, `Pause`/`Resume`/`Retry`/`Play`/`Remove`, resolve timeouts, and logs |
| **Accounts** | Gamerpic, gamertags, `xodus-cli` / `xsts` status, sign-in/refresh/sign-out, and Social/Presence summary |
| **Settings** | Default dirs, runtime, profile, NVAPI, Retail Console Packages (CIK dir, count, default target), Live Multiplayer (RTA + MPSD), download threads, market, Proton detection, and Steam/Heroic/Lutris installers |
| **Logs** | Rolling log viewer for sync, downloads, launches, and lifecycle tasks |

## 4. Building & Running

Prerequisites (in addition to core Krait dependencies):

```bash
sudo apt-get install -y \
  libwayland-dev libxkbcommon-dev libfontconfig-dev libfreetype-dev libxcb1-dev pkg-config
```

```bash
cargo test -p krait-gui --lib
cargo build -p krait-gui
./target/debug/krait-gui

# Optional X11 backend (requires libxkbcommon-x11-dev)
cargo build -p krait-gui --features x11
```
