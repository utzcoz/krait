## Summary

<!-- Briefly describe what this PR changes and why. -->

## Type of Change

- [ ] Bug fix
- [ ] Feature / compatibility improvement
- [ ] Performance improvement
- [ ] Documentation / tooling / CI

## Checklist

- [ ] Every new source file includes an `SPDX-License-Identifier: GPL-3.0-only` header.
- [ ] Zero copyrighted assets, SDK headers, retail keys, `.xvc`/`.xvd`/`.msixvc` files, or personal/local paths.
- [ ] No code copied from GPL-2.0-only `shadPS4` or closed-source `XWine1`.
- [ ] `README.md` / `docs/` updated accurately if behavior, CLI flags, env vars, or support claims changed.
- [ ] Passed locally:
  - [ ] `bash scripts/check_hygiene.sh`
  - [ ] `bash scripts/check_format.sh`
  - [ ] `cargo clippy --workspace --all-targets -- -D warnings`
  - [ ] `cargo test --workspace` (host and headless `lavapipe`)
  - [ ] `ctest --test-dir build --output-on-failure` (host and headless `lavapipe`)
