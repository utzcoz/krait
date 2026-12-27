# AGENTS.md — Krait Repository Guidelines

Krait is a GPL-3.0 Linux compatibility layer for Xbox Series X|S (Scarlett / GameCore) and Xbox PC (GDK / MSIXVC) software, executing native x86-64 code on top of Wine/Proton and Vulkan 1.3 without CPU emulation.

## Code & Comment Policy (Mandatory)

- **Do not mention phases, milestones, roadmap steps, sprint labels, or future/planned work anywhere in source code or code comments.**
- Do not write `TODO`, `FIXME`, `XXX`, or similar deferred-work markers in code or comments.
- Comments must describe only current behavior, ABI contracts, and technical invariants.
- This rule applies to all `.rs`, `.c`, `.cpp`, `.h`, `.hpp`, `.def`, `.sh`, `CMakeLists.txt`, and `Cargo.toml` files.
- Enforce automatically with `bash scripts/check_hygiene.sh`.

## License & Clean-Room Boundaries

- Core project code is licensed under **GNU General Public License v3.0 (`GPL-3.0-only`)**. Include an SPDX header (`SPDX-License-Identifier: GPL-3.0-only`) in every source file.
- Patches targeting upstream Wine/Proton (`wine-patches/`) and `vkd3d-proton` (`vkd3d-patches/`) must remain isolated under **`LGPL-2.1-or-later`**.
- **Strict no-copy rule:** Do not copy, translate, or adapt source code from GPL-2.0-only `shadPS4` or closed-source `XWine1`.
- **Clean-room rule:** Never commit Microsoft SDK headers, copyrighted DLLs, firmware blobs, retail keys, `.xvc`, `.xvd`, `.msixvc`, `.msixvc2`, or game assets.

## Toolchain & Commands

PE32+ cross-compilation uses the system LLVM toolchain (`/usr/bin/clang-22`, `/usr/bin/llvm-dlltool-22`, `/usr/bin/lld-link-22`). Host Rust builds use `cargo` and C/C++ builds use `cmake` + `ninja`.

```bash
# Rust workspace
cargo build --workspace
cargo test --workspace

# CMake + CTest
cmake -B build -G Ninja -DKRAIT_INSPECT_BIN="$PWD/target/debug/krait-inspect"
cmake --build build
ctest --test-dir build --output-on-failure

# Clean-room & comment hygiene check
bash scripts/check_hygiene.sh
```

## Architecture Quick Reference

- `include/` — Shared versioned C/C++ ABI headers (`krait_unix_abi.h`, `krait_pe_abi.h`).
- `tools/krait-inspect/` — Pure-Rust PE32/PE32+ analyzer, `MicrosoftGame.config` parser, import matrix diffing, and C++20 tracing stub generator.
- `tests/pe_subsystem/` — Synthetic `IMAGE_SUBSYSTEM_XBOX` (`14`) PE32+ verification harness.
- `launcher/`, `wine-patches/`, `vkd3d-patches/`, `dlls/`, `shaders/`, `runtime/` — Compatibility runtime components (see [PLAN.md](./PLAN.md) and [docs/README.md](./docs/README.md)).

## Commit Discipline

- Commit one clean, self-contained unit of work per completed phase.
- Every commit must build cleanly, pass all Rust and CTest checks, and pass `bash scripts/check_hygiene.sh`.
- Keep `target/` and `build/` out of git (covered by `.gitignore`).
