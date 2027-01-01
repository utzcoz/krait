# AGENTS.md — Krait Repository Guidelines

Krait is a GPL-3.0 Linux compatibility layer for Xbox Series X|S (Scarlett / GameCore) and Xbox PC (GDK / MSIXVC) software, executing native x86-64 code on top of Wine/Proton and Vulkan 1.3 without CPU emulation.

## Code & Comment Policy (Mandatory)

- **Do not mention phases, milestones, roadmap steps, sprint labels, numbered/pipeline stage labels, or future/planned work anywhere in source code, code comments, documentation, or commit messages.**
- Do not write `TODO`, `FIXME`, `XXX`, or similar deferred-work markers in code or comments.
- Do not mention commercial game titles, game executable names, or store product IDs anywhere in source code, comments, test fixtures, documentation, or commit messages. Use generic placeholders such as `SampleTitle`, `SampleGame.exe`, and `12345678`. (Exception: `README.md` runtime showcase captions beneath curated, redacted, metadata-stripped PNGs under `assets/screenshots/` may display the title name.)
- Comments must describe only current behavior, ABI contracts, and technical invariants.
- This rule applies to all `.rs`, `.c`, `.cpp`, `.h`, `.hpp`, `.def`, `.sh`, `CMakeLists.txt`, and `Cargo.toml` files.
- Enforce automatically with `bash scripts/check_hygiene.sh`.

## License & Clean-Room Boundaries

- Core project code is licensed under **GNU General Public License v3.0 (`GPL-3.0-only`)**. Include an SPDX header (`SPDX-License-Identifier: GPL-3.0-only`) in every source file.
- **Strict no-copy rule:** Do not copy, translate, or adapt source code from GPL-2.0-only `shadPS4` or closed-source `XWine1`.
- **Clean-room rule:** Never commit Microsoft SDK headers, copyrighted DLLs, firmware blobs, retail keys, `.xvc`, `.xvd`, `.msixvc`, `.msixvc2`, or game assets.
- **Third-party submodule rule:** Never modify files inside `third_party/` submodules directly; isolate any upstream changes as patches in dedicated `*-patches/` directories.

## Privacy & No Local/Personal Information Policy (Mandatory)

- **Never expose local or personal information in any tracked file or commit message.**
  - Do not commit absolute local home paths (`/home/<user>`, `/Users/<user>`, `C:\Users\<user>`), home-relative workspace/user directory paths (e.g., workspace, projects, repos, src, code, dev, Desktop, Documents, or Downloads under tilde or `$HOME`), local usernames, or hostnames. Use repository-relative paths, standard XDG runtime paths (`~/.local/share/...`, `~/.config/...`), or generic placeholders (`/path/to/...`).
  - Do not commit personal email addresses in tracked files, patch headers, or commit messages. Use `krait@example.org` in patches and documentation.
  - Do not commit private network IP addresses (outside RFC 5737 documentation ranges or loopback examples).
  - Do not commit API tokens, credentials, `.env` files, or private keys (`BEGIN ... PRIVATE KEY`, `*.cik`, `.xodus-keyring.ron`, `xodus_session.json`, `*.pem`, `*.p12`, `*.pfx`, `id_rsa`, `id_ed25519`, `*.kdbx`).
- Enforce automatically with `bash scripts/check_hygiene.sh` (supports `--staged` and `--commit-msg <file>`) and the repository Git hooks in `.githooks/`.
- Enable hooks once per clone with:
  ```bash
  git config core.hooksPath .githooks
  ```

## Release-Ready Documentation Policy (Mandatory)

- Keep [README.md](./README.md) accurate, complete, and release-ready on every commit.
- Whenever a change adds, removes, or alters subsystems, CLI flags/subcommands, environment variables, build dependencies, test suites, or repository layout, update `README.md` in the **same commit**.
- Never place draft banners, `TODO`/`FIXME` notes, schedule wording, or placeholder sections in `README.md`.

## Toolchain & Commands

PE32+ cross-compilation uses the system LLVM toolchain (`clang` 18+, `llvm-dlltool`, `lld-link`). Host Rust builds use `cargo` and C builds (PE32+ shims, PE32+ test binaries, and `libgstkraitavdec.so`) use `cmake` + `ninja`.

```bash
# Formatting & lint checks (mandatory before every commit)
bash scripts/check_format.sh          # use --fix to auto-format Rust and C
cargo clippy --workspace --all-targets -- -D warnings

# Rust workspace
cargo build --workspace
cargo test --workspace
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json \
  cargo test --workspace

# CMake + CTest (host Vulkan and headless Mesa lavapipe)
cmake -B build -G Ninja \
  -DKRAIT_INSPECT_BIN="$PWD/target/debug/krait-inspect" \
  -DKRAIT_RUN_BIN="$PWD/target/debug/krait-run" \
  -DKRAIT_HOST_BIN="$PWD/target/debug/krait-host" \
  -DKRAIT_BAKE_BIN="$PWD/target/debug/krait-shader-bake"
cmake --build build
ctest --test-dir build --output-on-failure
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json \
  ctest --test-dir build --output-on-failure

# Clean-room & comment hygiene check
bash scripts/check_hygiene.sh
```

## Architecture Quick Reference

- `assets/` — Project icon assets (`krait-icon.png`, `krait-icon.svg`).
- `crates/` — Rust compatibility crates (`krait-abi`, `krait-xmem`, `krait-telemetry`, `krait-kernelx`, `krait-xgameruntime`, `krait-gameinput`, `krait-xcurl`, `krait-libhttpclient`, `krait-xsapi`, `krait-xal`, `krait-playfab`, `krait-gamingservices`, `krait-directml`, `krait-console-os`, `krait-cloud`, `krait-xg`, `krait-d3d12`, `krait-xaudio2`, `krait-dstorage`, `krait-shader`, `krait-pe-loader`).
- `tools/krait-inspect/` — Pure-Rust PE32/PE32+ analyzer, `MicrosoftGame.config` parser, recursive export auditor, import matrix diffing, and C++20 tracing stub generator.
- `tools/krait-play/` — Zero-device-permission gameplay automation CLI/daemon, virtual gamepad/bridge controller, PNG/`P6` PPM capture and downscaling, and playbook runner.
- `runtime/gst_codec/` — 20-decoder host-FFmpeg GStreamer audio/video decoder plugin (`libgstkraitavdec.so`).
- `dlls/pe_shims/` — Freestanding C PE32+ override DLLs (131 shims) and opt-in playtest PE binaries.
- `launcher/`, `gui/`, `xodus-patches/`, `third_party/xodus/` — Compatibility runtime components (see [docs/README.md](./docs/README.md)).

## CI Parity Policy (Mandatory)

- `rust-toolchain.toml` pins the exact Rust toolchain (`rustc`, `rustfmt`, `clippy`) shared across local development, `.githooks/pre-commit`, and GitHub Actions `ubuntu-latest`.
- Keep the local Rust `stable` toolchain up to date (`rustup update stable`) when bumping the pin so `rustfmt` and `cargo clippy --workspace --all-targets -- -D warnings` match GitHub Actions `ubuntu-latest`.
- Keep C/C++ formatting compatible with both CI's Ubuntu `clang-format 18` and newer local `clang-format` versions.
- Every commit and push must pass every CI gate:
  - `bash scripts/check_hygiene.sh` (and `--commit-msg <file>` on the commit message)
  - `bash scripts/check_format.sh`
  - `cargo clippy --workspace --all-targets -- -D warnings` (plus newest installed Rust toolchain when newer than default)
  - `cargo build --workspace` and `cargo test --workspace`
  - CMake/CTest on both host Vulkan and headless Mesa `lavapipe` (`VK_ICD_FILENAMES` and `VK_DRIVER_FILES`)
- When local compiler or formatter versions differ from Ubuntu CI (`ubuntu-latest`), run a clean `ubuntu:24.04` Docker verification mirroring `.github/workflows/ci.yml` before pushing.

## Game Rendering Verification Policy (Mandatory)

- Whenever a change affects runtime launch, PE shims, graphics/Vulkan/D3D12 translation, or real-title bringup, verification must not stop at process exit codes or unit tests alone.
- Terminate any previously running test game instances (and their Wine/Proton `wineserver` processes) before launching a new test instance, and terminate the test instance immediately after verification completes so no lingering windows or processes remain.
- Launch an available unpacked title through `krait-run` and confirm the process stays alive past graphics, swapchain, and audio initialization with zero unhandled exceptions or missing GDK/Win32 exports.
- Confirm the title creates a visible window and renders valid, non-blank, non-corrupted frames by capturing a live screenshot to a temporary path outside the repository (for example, `spectacle` on Wayland or `import`/`xwd` on X11/XWayland) and visually inspecting the captured image to confirm real game UI and graphics are rendered.
- Confirm ephemeral RAM overlays (`$XDG_RUNTIME_DIR/krait-mem-*` or `/dev/shm/krait-mem-*`) are removed after exit, and never commit raw unredacted captures, runtime logs, or game assets into the repository (curated, personally-redacted, metadata-stripped showcase PNGs under `assets/screenshots/` are permitted and enforced by `scripts/check_hygiene.sh`; their `README.md` captions may display the title name, while code, tests, design docs, filenames, and commit messages stay generic).
- Whenever an Xbox session is active, check `krait-run sync <game-dir> --status` and launch title verification with `--online --cloud-sync`; never dismiss `E_GS_BLOB_NOT_FOUND` (`0x80830008`) as an expected first-run save without confirming whether remote cloud save containers exist and match the container names opened by the title.

## Library Coverage Policy (Mandatory)

- Whenever auditing or title bringup identifies a game runtime library (such as `xgameruntime.dll`, `XCurl.dll`, `libHttpClient.GDK.dll`, `GameInput`, `dstorage`, `XAudio2`, `etwplus.dll`, or `pixevt.dll`), implement high or full API coverage of that library's documented surface (all COM classes, interface versions, C exports, async/wait semantics, and struct ABI layouts) first, rather than patching only individual calls hit by a single title.
- Validate full export tables, ABI layouts, and edge cases with automated tests before relying on the library for title bringup.

## Commit Discipline

- Commit one clean, self-contained unit of work per logical change.
- Write clear Conventional Commits (`type(scope): concise imperative summary`, no trailing period), followed by a blank line and a concise, informative body summarizing what changed, key technical decisions, and verification. Never mention commercial game titles, game executable names, or store product IDs in commit messages.
- Keep commit messages compact with no unnecessary empty lines: use a single blank line only between the subject and body and between distinct logical paragraphs or sections; never insert blank lines between wrapped lines of the same paragraph or between consecutive bullet items, and never include consecutive blank lines. When committing from the CLI, pass a single multi-line message (such as `git commit -F - <<'EOF'` or `-F <file>`) rather than passing multiple `-m` flags per wrapped line.
- Enforce a **110-character maximum line length** on every line of every commit message (subject and body), validated automatically by `.githooks/commit-msg` via `bash scripts/check_hygiene.sh --commit-msg <file>`.
- Enable repository hooks (`git config core.hooksPath .githooks`) so `pre-commit` and `commit-msg` automatically run hygiene, formatting, Clippy, Rust tests, CMake/CTest, and commit-message checks on every commit.
- Every commit **must** pass `bash scripts/check_hygiene.sh`, `bash scripts/check_format.sh`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and CMake/CTest (matching CI, including headless `lavapipe`) with zero warnings and zero privacy or local-path exposure.
- Keep `target/` and `build/` out of git (covered by `.gitignore`).
