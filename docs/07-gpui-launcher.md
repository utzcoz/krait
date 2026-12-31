# 07 — Native GPUI Desktop Launcher (`krait-gui`)

> **Back to:** [Design Index](./README.md)
> **Modules:** `gui/` (`krait-gui`)

---

## 1. Architecture

**`krait-gui`** is a pure-Rust native desktop launcher built directly on **GPUI `0.3.0`** with zero webviews, Electron, Tauri, HTML, or JavaScript.

- **Display Backends:** Defaults to **Wayland** (`default = ["wayland"]`), with optional X11 support via `--features x11`.
- **App Icon & Desktop Integration:** Sets Wayland `app_id` and X11 `WM_CLASS` to `io.github.krait.Krait`, supplies an embedded 128x128 RGBA window icon for X11 `_NET_WM_ICON`, displays the Krait icon in the top console bar, Guide pill, and Guide header, and automatically installs `~/.local/share/icons/hicolor/{512x512,scalable}/apps/krait-icon.*` and `~/.local/share/applications/io.github.krait.Krait.desktop` on startup (skipped when `KRAIT_GUI_SKIP_DESKTOP_INSTALL=1`) so Wayland compositors resolve the window and taskbar icon immediately.
- **Game Controller Support:** Built-in zero-permission Linux controller monitor (`gui/src/controller.rs`) supporting hot-plugging `evdev` (`/dev/input/event*`), `jsdev` fallback (`/dev/input/js*`), and optional `KPG1` virtual gamepad files (`KRAIT_GAMEPAD_STATE_FILE`). Provides analog stick/D-pad deadzone, hysteresis, and directional repeat across Home, Xbox Guide, My Games & Apps, Game Card, and Settings, plus automatic GUI pause while a game is running.
- **Internationalization (`i18n`):** Built-in pure-Rust string tables (`gui/src/i18n.rs`) supporting **English (`en`)**, **Simplified Chinese (`zh-CN` / `简体中文`)**, and **Traditional Chinese (`zh-TW` / `繁體中文`)**, with `Auto` system locale detection (`LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, `LANG`), optional `KRAIT_GUI_LANG` override, live switching from **Settings** or **Guide -> System** (updating window title and text input placeholders immediately), and localized Microsoft Store DisplayCatalog metadata language requests.
- **Rendering:** Hardware-accelerated GPUI renderer (`gpui_platform` + `font-kit`) with embedded Krait project icon (`assets/krait-icon.png`), Xbox Series X|S dark obsidian and Xbox Green console palette (`gui/src/theme.rs`), crisp white focus highlights, and native focusable text inputs (`gui/src/text_input.rs`).
- **Console Shell:** Top console status and floating pill navigation bar, dynamic **Home** hero stage with horizontal recent tile strip, slide-over **Xbox Guide** overlay (`Home`, `People`, `Achievements`, `Queue`, `System`), keyboard/controller-style navigation (`Left`/`Right`, `Enter`, `X`, `Y`, `G`/`F1`, `[`/`]`, `Esc`), and bottom button-prompt bar. Optional `KRAIT_GUI_START_VIEW` (`home`, `guide`, `library`, `store`, `downloads`, `accounts`, `settings`, `logs`) selects the initial view.
- **Concurrency:** Startup desktop-icon installation, account probing, logout, library/partial scanning, game detail loading, network sync, cover downloads, `xodus-cli` authentication, package downloads, game launches, and lifecycle tools run on background threads communicating with the UI over an `std::sync::mpsc` channel with adaptive UI polling (33 ms when active / 150 ms when idle) and throttled library cache persistence.

---

## 2. Backend Modules

The non-UI backend has zero GPUI dependency and is covered by standalone unit tests:

| Module | Responsibility |
| :--- | :--- |
| `gui/src/controller.rs` | Pure-Rust Linux `evdev` + `jsdev` + `KPG1` virtual gamepad monitor with hot-plugging, axis normalization, deadzone hysteresis, directional repeat, and semantic console actions |
| `gui/src/i18n.rs` | `Language` (`Auto`, `En`, `ZhCn`, `ZhTw`), `ResolvedLanguage` locale parser/resolver (`KRAIT_GUI_LANG` + POSIX env vars), DisplayCatalog language tags, and full `EN`/`ZH_CN`/`ZH_TW` `Strings` tables and enum/playtime formatters |
| `gui/src/models.rs` | Core data types (`GameEntry`, `PerGameConfig`, `GlobalSettings` with persisted `language`, `AccountState` with modern gamertag, gamerpic path, and social/presence fields, `LocalSaveSummary`, `DownloadJob`, `DownloadState`, `NavTab` with `Home` and wrap-around cycling, `GuideTab`, `DetailTab`, `FilterMode`, `SortMode`, `ViewMode`, `PlaytimeRecord`, `CheckpointInfo`, `AchievementView`) and formatting helpers |
| `gui/src/storage.rs` | XDG JSON persistence under `~/.config/krait-gui/` (`settings.json`, `favorites.json`, `playtime.json`, `library_cache.json`, `games/<id>.json`) and cover cache path under `~/.cache/krait-gui/covers/` |
| `gui/src/library.rs` | Local unpacked package scanner (`MicrosoftGame.config` parsing via `krait-inspect`, executable selection via `krait-run`, cover discovery, disk usage, partial `.msixvc.st` detection), account library merge, filtering, sorting, Series X|S Home recent-strip ordering (`build_home_recent_strip`), and library Gamerscore totals (`total_library_gamerscore`) |
| `gui/src/xbox_api.rs` | Pure-Rust HTTPS client backed by `krait_cloud::http::send` for TitleHub history, Store Inventory, DisplayCatalog metadata lookups, and atomic cached cover artwork downloads (reusing `.png`/`.jpg`/`.webp`/`.img` before fetching) |
| `gui/src/lifecycle.rs` | `xodus-cli` account probing (merging cached `profile.json` and `gamerpic.png`), `xsts` token acquisition, `XODUS_LOG` scrubbing unless `KRAIT_ALLOW_XODUS_LOG=1`, login/refresh/logout, social/presence/friends fetching (`fetch_account_social`), local save summarization (`LocalSaveSummary`), parallel download spawning (`scripts/download_game.sh`) with `axel` progress parsing, process-group pause/kill, `krait-run` launch arg assembly, stale RAM overlay cleanup, audit/verify/bake/prefix/uninstall actions, recursive checkpoint size listing, collision-safe pre-restore snapshots, local achievement loading, and file-manager launch |

---

## 3. Views & Workflows

| View | Capabilities |
| :--- | :--- |
| **Home (Console Dashboard)** | Full-bleed dynamic Hero Stage synced to the focused tile (cover art or Xbox Green backdrop, status badge, metadata, `Play`/`Stop`/`Install`, `Game Card`, `Saves & Cloud`, `Pin`), horizontal recent titles strip with crisp white focus outline and `My games & apps` utility tile, active download queue banner, pinned favorites row, and quick console hub tiles |
| **Xbox Guide (Slide-Over)** | Floating translucent left-docked panel (`G` / `F1` or top-bar `Guide` / avatar pill) with 5 tabs: `Home` (quick jumps, active game control, quick launch), `People` (live presence, following/followers, friends list), `Achievements` (total Gamerscore and per-game progress bars), `Queue` (active/paused downloads), and `System` (Sign In/Out, Hardware Profile switcher, Settings, Logs) |
| **My Games & Apps (Library)** | Grid/List toggle, live search (`Y`), filter chips (`All`, `Installed`, `Owned`, `Favorites`, `Running`), sort modes (`Title A–Z`, `Recently Played`, `Disk Size`), favorite toggles, quick `Play`/`Stop`/`Download`, manual `+ Add Game` modal, and refresh |
| **Game Detail** | Hero artwork banner, action bar (`Play`/`Stop`/`Download`, `Pull Cloud Saves`, favorite, open folder), tabs for `Overview`, `Settings` (per-game runtime, profile, target family, offline/online mode defaulting to online when signed in, cloud sync, NVIDIA NVAPI, Xbox Live request signing, extra args), `Saves` (local save summary, `Pull Cloud Saves`, `Check Cloud Status`, 2-step confirmed `Push Local Saves` using `--allow-cloud-write` with `.krait_backups/pre_push_*` snapshots, checkpoint create/restore, `.krait_backups`/`.krait_conflicts` one-click restore with automatic pre-restore backup, `Open Saves Folder`, and live status output), `Achievements` (Xbox Live Achievements v2 sync, cached achievement icons, earned/total Gamerscore summary), `Audit` (`krait-run audit`, verify files, shader bake, clear prefix), and `Live Log`, plus uninstall confirmation |
| **Store & Owned** | Sync owned Xbox account titles (using XSTS tokens from `xodus-cli xsts`), look up Store Product IDs via DisplayCatalog, and queue downloads directly |
| **Queue (Downloads)** | Parallel download queue backed by `scripts/download_game.sh` with real-time progress bars, speed/ETA parsing, `Pause`/`Resume`/`Retry`/`Remove`, and per-job log lines |
| **Accounts** | Displays cached Xbox gamerpic avatar, classic and unique modern gamertags, `xodus-cli` path and `xsts` availability badges, XUID status, `Sign In`, `Refresh`, `Sync Library`, `Build / Update xodus-cli`, and `Sign Out` actions, plus a live **Social & Presence** card (presence state, following/followers counts, active/last-seen title, up to 20 friends, and `Refresh Social`) |
| **Settings** | Global games directory, data/profile directory, default runtime (`proton`/`wine`/`native`), hardware profile, default NVIDIA NVAPI toggle, download thread count, store market, Proton auto-detection, and drop-in **Steam**, **Heroic**, and **Lutris** runner installers |
| **Logs** | Rolling application log viewer for account sync, downloads, launched titles, and lifecycle operations |

---

## 4. Building & Running

Install the Wayland, font, and XCB development packages (in addition to core Krait prerequisites):

```bash
sudo apt-get install -y \
  libwayland-dev libxkbcommon-dev libfontconfig-dev libfreetype-dev libxcb1-dev pkg-config
```

Build, test, and run:

```bash
cargo test -p krait-gui --lib
cargo build -p krait-gui
./target/debug/krait-gui

# Optional X11 backend (additionally requires libxkbcommon-x11-dev)
cargo build -p krait-gui --features x11
```
