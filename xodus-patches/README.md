# Xodus Patchset (`GPL-3.0-only`)

Patches in this directory target the `third_party/xodus` submodule (`xodus-gaming/xodus`) without modifying files inside `third_party/` directly. All patches are licensed under **GPL-3.0-only** to match upstream `xodus`.

## Patches

| Patch | Target Modules | Purpose |
| :--- | :--- | :--- |
| `0001-xodus-cli-add-non-interactive-download-flags.patch` | `crates/xodus-cli/src/main.rs`, `crates/xodus-cli/src/commands/download.rs` | Add `--all` and `--msixvc-only` flags to `xodus-cli download` for non-interactive batch selection |
| `0002-xodus-cli-add-xsts-token-subcommand.patch` | `crates/xodus/src/models/xbox.rs`, `crates/xodus-cli/src/main.rs`, `crates/xodus-cli/src/commands.rs`, `crates/xodus-cli/src/commands/xsts.rs` | Add `gamertag`/`xuid` accessors on `XstsResponse` and `xodus-cli xsts [--relying-party] [--json]` |
| `0003-xodus-cli-title-scoped-sisu-xsts.patch` | `crates/xodus/src/auth.rs`, `crates/xodus-cli/src/main.rs`, `crates/xodus-cli/src/commands/xsts.rs` | Improve SISU diagnostics, add Windows title-token fallback via `get_title_token_win`, and add `--msa-app-id`, `--title-id`, and `--device-bound` to `xodus-cli xsts` |
| `0004-xodus-desktop-aware-scoped-keyring.patch` | `crates/xodus/Cargo.toml`, `crates/xodus/src/secrets.rs` | Remove `key-chain-file` / `.xodus-keyring.ron`, require KDE KWallet (`kwalletd6`/`kwalletd5`) or GNOME Secret Service (`org.freedesktop.secrets`), return an error on unsupported desktops or unavailable keyrings, restrict access to `"Xodus Service"` and the four Xodus keys, and disable wildcard `search()` |
| `0005-xodus-cli-add-collection-subcommand.patch` | `crates/xodus-cli/src/commands.rs`, `crates/xodus-cli/src/commands/collection.rs`, `crates/xodus-cli/src/main.rs` | Add `xodus-cli collection [--market <CODE>] [--json]` using the MSA Store token flow (`service::www.microsoft.com::mbi_ssl`) to list owned Microsoft Store games and applications |
| `0006-xodus-cli-streaming-propagate-exit-code.patch` | `crates/xodus-cli/src/commands/streaming.rs` | Validate the license before opening streaming HTTP downloads (when given a product ID or content UUID) and return `ExitCode::FAILURE` from `xodus-cli streaming` when license lookup, content key unpacking, or disk-space checks fail |

## Building Patched `xodus-cli`

Use the repository build helper (builds in an isolated temporary copy and installs into `~/.local/bin/`):

```bash
bash scripts/build_xodus.sh --cli-only
```

### Linux Keyring Selection and Scoping

The Linux build requires either KDE KWallet or GNOME Secret Service and returns an error when running on an unsupported desktop or when the selected keyring daemon is unavailable. File-based `.xodus-keyring.ron` storage is disabled. All keyring access is restricted to the `"Xodus Service"` service/folder and four known keys (`dev_license`, `device-tokens`, `user-tokens`, `user-DA`), with wildcard `search()` disabled:

- **KDE Plasma (`XDG_CURRENT_DESKTOP=KDE`, `DESKTOP_SESSION=plasma`, or `KDE_FULL_SESSION=true`):** Uses `org.kde.kwalletd6` (falling back to `org.kde.kwalletd5`) with `appid = "xodus-cli"`. If a wallet named `xodus` exists, it is selected automatically; otherwise the KDE network wallet (`kdewallet`) is used under folder `"Xodus Service"`.
- **GNOME (`XDG_CURRENT_DESKTOP=GNOME`, `DESKTOP_SESSION=gnome`, or `GNOME_DESKTOP_SESSION_ID`):** Uses `org.freedesktop.secrets` via `dbus-secret-service-keyring-store` wrapped with the same key/service allowlist.
- **Other desktops:** Fail with an explicit error unless `XODUS_KEYRING_BACKEND` explicitly selects `kwallet` or `secret-service`.
- **Environment overrides:**
  - `XODUS_KEYRING_BACKEND=auto|kwallet|secret-service` — override desktop auto-detection (`kde` and `gnome` aliases accepted).
  - `XODUS_KEYRING_WALLET=<name>` — target a specific KDE wallet instead of auto-selecting `xodus` or `networkWallet`.
  - `XODUS_KEYRING_COLLECTION=<name>` — target a specific Secret Service collection instead of the default collection.

To build manually against an external clone of `xodus`:

```bash
cd /path/to/xodus
for p in /path/to/krait/xodus-patches/*.patch; do
    git apply "$p"
done
cargo build --release --workspace
```
