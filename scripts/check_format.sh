#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

MODE="check"
if [[ "${1:-}" == "--fix" ]]; then
    MODE="fix"
elif [[ "${1:-}" != "" ]]; then
    echo "error: unknown option '$1' (expected --fix or no arguments)" >&2
    exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
    echo "error: cargo not found on PATH" >&2
    exit 1
fi

if ! command -v clang-format >/dev/null 2>&1; then
    echo "error: clang-format not found on PATH" >&2
    exit 1
fi

CPP_FILES=()
for dir in include dlls runtime shaders tests vkd3d-patches/include; do
    if [[ -d "$dir" ]]; then
        while IFS= read -r -d '' file; do
            CPP_FILES+=("$file")
        done < <(find "$dir" -type f \( -name '*.c' -o -name '*.cpp' -o -name '*.h' -o -name '*.hpp' \) -print0 | sort -z)
    fi
done

if [[ "$MODE" == "fix" ]]; then
    cargo fmt --all
    if [[ "${#CPP_FILES[@]}" -gt 0 ]]; then
        clang-format -i "${CPP_FILES[@]}"
    fi
    echo "Formatting applied."
else
    cargo fmt --all -- --check
    if [[ "${#CPP_FILES[@]}" -gt 0 ]]; then
        clang-format --dry-run --Werror "${CPP_FILES[@]}"
    fi
    echo "Format check passed."
fi
