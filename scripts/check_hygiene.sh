#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

FAIL=0

FORBIDDEN=$(find . -path ./.git -prune -o -path ./target -prune -o -path ./build -prune -o \
    \( -name '*.xvc' -o -name '*.xvd' -o -name '*.msixvc' -o -name '*.msixvc2' -o -name '*.xblk' -o -name '*.key' \) -print)
if [[ -n "$FORBIDDEN" ]]; then
    echo "error: forbidden proprietary/binary files found:" >&2
    echo "$FORBIDDEN" >&2
    FAIL=1
fi

SCAN_TARGETS=()
for path in include tools launcher dlls runtime shaders tests wine-patches vkd3d-patches CMakeLists.txt Cargo.toml; do
    if [[ -e "$path" ]]; then
        SCAN_TARGETS+=("$path")
    fi
done

if [[ "${#SCAN_TARGETS[@]}" -gt 0 ]]; then
    MATCHES=$(grep -rnIE --exclude='*.exe' --exclude='*.lib' --exclude='*.obj' --exclude='*.o' \
        '\b(TODO|FIXME|XXX|phase[[:space:]]*[0-9]|milestone[[:space:]]*[0-9]|roadmap|sprint[[:space:]]*[0-9]|will be implemented|planned for)\b' \
        "${SCAN_TARGETS[@]}" || true)
    if [[ -n "$MATCHES" ]]; then
        echo "error: disallowed marker or schedule wording found in code/comments:" >&2
        echo "$MATCHES" >&2
        FAIL=1
    fi
fi

if [[ "$FAIL" -ne 0 ]]; then
    exit 1
fi

echo "Hygiene check passed."
