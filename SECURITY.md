# Security Policy

## Reporting a Vulnerability

If you discover a security vulnerability in Krait, please report it **privately** using GitHub Security Advisories rather than opening a public issue:

- <https://github.com/utzcoz/krait/security/advisories/new>

Please include:

- A clear description of the issue and its potential impact.
- Exact steps to reproduce (or a minimal clean-room test input).
- The commit hash or release version, Linux distribution, and runtime mode (`--runtime=proton` or `--runtime=native`).

Never include personal credentials, OAuth/XSTS tokens, `.cik` keys, private keys, or copyrighted game assets in reports.

## Scope

In scope for security reports:

- Handling and scrubbing of authentication tokens, `KRAIT_AUTH_DIR` IPC broker directories, ECDSA P-256 request signing keys, and `XODUS_LOG` sanitization.
- Path traversal or unsafe file handling in overlays, `XGameSave` containers, cloud sync, checkpoints, `krait-run`, and `krait-gui`.
- Memory safety, out-of-bounds reads/writes, or untrusted input handling in PE32+, `MicrosoftGame.config`, `.xvc`/`.xvd`/`.msixvc`, shader container, and media parsers.
- Release packaging and `install.sh` safety checks.

Out of scope:

- Requests for or bypasses of retail Xbox `.xvc` hypervisor encryption or DRM.
- Vulnerabilities in upstream Wine, Proton, `vkd3d-proton`, FFmpeg, or `xodus` (please report those to their respective upstream maintainers).

## Supported Versions

Only the latest commit on `main` and the most recent tagged release receive security fixes.
