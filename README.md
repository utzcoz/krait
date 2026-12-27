# Krait

**Krait** is a GPL-3.0 Linux compatibility layer for running **Xbox Series X|S (Scarlett / GameCore)** and **Xbox PC (GDK / MSIXVC)** games on Linux without CPU emulation—built on Wine/Proton, Vulkan 1.3, and clean-room system modules.

- **License:** [GPL-3.0](./LICENSE) (upstream Wine/vkd3d patches under **LGPL-2.1+**)
- **Engineering Plan:** [PLAN.md](./PLAN.md)
- **Design Docs:** [docs/README.md](./docs/README.md)
- **Contributor & Agent Rules:** [CONTRIBUTING.md](./CONTRIBUTING.md) | [AGENTS.md](./AGENTS.md)
- **Third-Party Inventory:** [THIRD-PARTY.md](./THIRD-PARTY.md)

## Quickstart Build & Verification

```bash
# Build and test Rust tools (krait-inspect)
cargo build --workspace
cargo test --workspace

# Configure, build, and run CTest suite (synthetic IMAGE_SUBSYSTEM_XBOX PE harness)
cmake -B build -G Ninja -DKRAIT_INSPECT_BIN="$PWD/target/debug/krait-inspect"
cmake --build build
ctest --test-dir build --output-on-failure

# Run clean-room and comment hygiene checks
bash scripts/check_hygiene.sh
```

## Current Components

| Path | Description |
| :--- | :--- |
| `include/` | Shared C/C++ ABI headers (`krait_unix_abi.h`, `krait_pe_abi.h`) |
| `tools/krait-inspect/` | PE32/PE32+ analyzer, `MicrosoftGame.config` parser, export diffing, and C++20 tracing stub generator |
| `tests/pe_subsystem/` | Freestanding `IMAGE_SUBSYSTEM_XBOX` (`14`) PE32+ verification harness |
| `scripts/check_hygiene.sh` | Clean-room file and source comment hygiene checker |
