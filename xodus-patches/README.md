# Xodus Patchset (`GPL-3.0-only`)

Patches in this directory target the `third_party/xodus` submodule (`xodus-gaming/xodus`) without modifying files inside `third_party/` directly. All patches are licensed under **GPL-3.0-only** to match upstream `xodus`.

## Patches

| Patch | Target Modules | Purpose |
| :--- | :--- | :--- |
| `0001-xodus-cli-add-non-interactive-download-flags.patch` | `crates/xodus-cli/src/main.rs`, `crates/xodus-cli/src/commands/download.rs` | Add `--all` and `--msixvc-only` flags to `xodus-cli download` for non-interactive batch selection |
| `0002-xodus-cli-add-xsts-token-subcommand.patch` | `crates/xodus/src/models/xbox.rs`, `crates/xodus-cli/src/main.rs`, `crates/xodus-cli/src/commands.rs`, `crates/xodus-cli/src/commands/xsts.rs` | Add `gamertag`/`xuid` accessors on `XstsResponse` and `xodus-cli xsts [--relying-party] [--json]` |
| `0003-xodus-cli-title-scoped-sisu-xsts.patch` | `crates/xodus/src/auth.rs`, `crates/xodus-cli/src/main.rs`, `crates/xodus-cli/src/commands/xsts.rs` | Improve SISU diagnostics, add Windows title-token fallback via `get_title_token_win`, and add `--msa-app-id`, `--title-id`, and `--device-bound` to `xodus-cli xsts` |

## Building Patched `xodus-cli`

Use the repository build helper (builds in an isolated temporary copy and installs into `~/.local/bin/`):

```bash
bash scripts/build_xodus.sh --cli-only
```

To build manually against an external clone of `xodus`:

```bash
cd /path/to/xodus
for p in /path/to/krait/xodus-patches/*.patch; do
    git apply "$p"
done
cargo build --release --workspace
```
