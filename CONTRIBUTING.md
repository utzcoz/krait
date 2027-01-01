# Contributing to Krait

Thank you for contributing to Krait. Before submitting a patch, review the clean-room, licensing, and engineering standards below, as well as [SECURITY.md](./SECURITY.md) and [CODE_OF_CONDUCT.md](./CODE_OF_CONDUCT.md).

## Clean-Room & Legal Rules

1. **No proprietary files:** Never commit Microsoft SDK headers, copyrighted DLLs, firmware images, encryption keys, `.xvc`/`.xvd`/`.msixvc`/`.msixvc2` packages, or extracted game assets. `scripts/check_hygiene.sh --staged` also blocks local playtest directories (`.krait-play/`, `playtest/`, `playbooks/`, `captures/`, `screenshots/`, `recordings/`) and media captures outside `assets/` (curated, personally-redacted, metadata-stripped showcase PNGs under `assets/screenshots/` are permitted, and their `README.md` captions may display the title name).
2. **License separation:**
   - The Krait repository (`crates/`, `tools/`, `launcher/`, `gui/`, `dlls/`, `runtime/`, `tests/`, `scripts/`, `packaging/`, `xodus-patches/`): **`GPL-3.0-only`**.
   - Every new source file must begin with the `SPDX-License-Identifier: GPL-3.0-only` header.
3. **Incompatible projects:** Do not copy, translate, or port source code from **GPL-2.0-only `shadPS4`** or closed-source **`XWine1`**. Record any adapted code from GPL-3.0/LGPL-3.0/permissive projects in [THIRD-PARTY.md](./THIRD-PARTY.md).

## Code Style & Comment Hygiene

- **Rust:** Follow standard `rustfmt` conventions; prefer minimal external dependencies and clean error handling without unwrapping untrusted binary input.
- **C:** ISO C11 compiled with `-Wall -Wextra -Wpedantic` (and freestanding C for `dlls/pe_shims/`); fixed-width integers (`uint32_t`, `uint64_t`) across PE/Unix ABI boundaries.
- **Comments:** Describe only current behavior, ABI contracts, and technical invariants. Do not put phase numbers, milestones, roadmap items, `TODO`, `FIXME`, or speculative future work in source files or comments.
- **No commercial title names:** Never mention commercial game titles, game executable names, or store product IDs in source code, comments, test fixtures, documentation, or commit messages; use generic placeholders such as `SampleTitle`, `SampleGame.exe`, and `12345678`. (Exception: `README.md` runtime showcase captions beneath curated, redacted, metadata-stripped PNGs under `assets/screenshots/` may display the title name.)

## Verification Checklist

Enable repository hooks once per clone (`git config core.hooksPath .githooks`) so formatting, Clippy, tests, hygiene, and Conventional Commit checks (110-character max line length) run automatically on every commit.

Run the full local suite before opening a PR or committing, and keep [README.md](./README.md) release-ready and synchronized with any CLI, build, dependency, or subsystem changes:

```bash
bash scripts/check_format.sh
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace
cargo test --workspace
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json \
  cargo test --workspace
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
bash scripts/check_hygiene.sh
```

Run `bash scripts/check_format.sh --fix` to apply `rustfmt` and `.clang-format` rules automatically before committing.
