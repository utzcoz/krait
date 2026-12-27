#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

detect_threads() {
    if command -v nproc >/dev/null 2>&1; then
        nproc
    elif command -v getconf >/dev/null 2>&1; then
        getconf _NPROCESSORS_ONLN
    else
        echo 4
    fi
}

DEFAULT_THREADS="$(detect_threads)"
if ! [[ "$DEFAULT_THREADS" =~ ^[1-9][0-9]*$ ]]; then
    DEFAULT_THREADS=4
fi
DEFAULT_OUT="${XDG_DATA_HOME:-$HOME/.local/share}/krait-games"

usage() {
    cat <<EOF
Usage:
  bash scripts/download_game.sh <PRODUCT_ID> [MARKET] [OPTIONS]

Arguments:
  <PRODUCT_ID>                 Microsoft Store product ID (e.g. 9XXXXXXXXXXX)
  [MARKET]                     Store market/region code (default: US)

Options:
  -m, --market <CODE>          Store market/region code (default: US)
  -t, --threads <N>            Parallel connections/threads (default: ${DEFAULT_THREADS})
  -o, --out <DIR>              Base output directory (default: ${DEFAULT_OUT})
      --name <DIRNAME>         Subfolder name under output dir (default: <PRODUCT_ID>)
      --method <auto|axel|streaming>
                               Download mode (default: auto)
      --keep-pkg               Keep downloaded .msixvc archive after extraction
  -h, --help                   Show this help message
EOF
}

PRODUCT_ID=""
MARKET="US"
MARKET_SET=0
THREADS="$DEFAULT_THREADS"
OUT_BASE="$DEFAULT_OUT"
GAME_NAME=""
METHOD="auto"
KEEP_PKG=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        -m|--market)
            [[ $# -ge 2 ]] || { echo "error: $1 requires a market code" >&2; exit 1; }
            MARKET="$2"
            MARKET_SET=1
            shift 2
            ;;
        --market=*)
            MARKET="${1#*=}"
            MARKET_SET=1
            shift
            ;;
        -t|--threads)
            [[ $# -ge 2 ]] || { echo "error: $1 requires a positive integer" >&2; exit 1; }
            THREADS="$2"
            shift 2
            ;;
        --threads=*)
            THREADS="${1#*=}"
            shift
            ;;
        -o|--out)
            [[ $# -ge 2 ]] || { echo "error: $1 requires a directory path" >&2; exit 1; }
            OUT_BASE="$2"
            shift 2
            ;;
        --out=*)
            OUT_BASE="${1#*=}"
            shift
            ;;
        --name)
            [[ $# -ge 2 ]] || { echo "error: $1 requires a directory name" >&2; exit 1; }
            GAME_NAME="$2"
            shift 2
            ;;
        --name=*)
            GAME_NAME="${1#*=}"
            shift
            ;;
        --method)
            [[ $# -ge 2 ]] || { echo "error: $1 requires auto, axel, or streaming" >&2; exit 1; }
            METHOD="$2"
            shift 2
            ;;
        --method=*)
            METHOD="${1#*=}"
            shift
            ;;
        --keep-pkg)
            KEEP_PKG=1
            shift
            ;;
        -*)
            echo "error: unknown option '$1'" >&2
            usage >&2
            exit 1
            ;;
        *)
            if [[ -z "$PRODUCT_ID" ]]; then
                PRODUCT_ID="$1"
            elif [[ "$MARKET_SET" -eq 0 ]]; then
                MARKET="$1"
                MARKET_SET=1
            else
                echo "error: unexpected argument '$1'" >&2
                usage >&2
                exit 1
            fi
            shift
            ;;
    esac
done

if [[ -z "$PRODUCT_ID" ]]; then
    echo "error: <PRODUCT_ID> is required" >&2
    usage >&2
    exit 1
fi

if [[ "$PRODUCT_ID" == */* || "$PRODUCT_ID" == *\\* || "$PRODUCT_ID" == *".."* ]]; then
    echo "error: invalid product ID '$PRODUCT_ID'" >&2
    exit 1
fi

if ! [[ "$THREADS" =~ ^[1-9][0-9]*$ ]]; then
    echo "error: invalid thread count '$THREADS' (expected positive integer)" >&2
    exit 1
fi

case "$METHOD" in
    auto|axel|streaming) ;;
    *)
        echo "error: invalid method '$METHOD' (expected auto, axel, or streaming)" >&2
        exit 1
        ;;
esac

if [[ -z "$GAME_NAME" ]]; then
    GAME_NAME="$PRODUCT_ID"
fi

if [[ "$GAME_NAME" == */* || "$GAME_NAME" == *\\* || "$GAME_NAME" == *".."* || "$GAME_NAME" == "." ]]; then
    echo "error: invalid directory name '$GAME_NAME'" >&2
    exit 1
fi

resolve_abs() {
    local target="$1"
    if command -v realpath >/dev/null 2>&1; then
        realpath -m "$target"
    else
        readlink -f -m "$target"
    fi
}

REPO_REAL="$(resolve_abs "$ROOT_DIR")"
OUT_REAL="$(resolve_abs "$OUT_BASE")"
DEST_DIR="${OUT_REAL}/${GAME_NAME}"
DEST_REAL="$(resolve_abs "$DEST_DIR")"

if [[ "$OUT_REAL" == "$REPO_REAL" || "$OUT_REAL" == "$REPO_REAL"/* || \
      "$DEST_REAL" == "$REPO_REAL" || "$DEST_REAL" == "$REPO_REAL"/* ]]; then
    echo "error: refusing to write game downloads inside repository ($DEST_REAL)" >&2
    echo "       choose an external directory such as ${DEFAULT_OUT}" >&2
    exit 1
fi

find_krait_run() {
    if [[ -n "${KRAIT_RUN_BIN:-}" && -x "$KRAIT_RUN_BIN" ]]; then
        echo "$KRAIT_RUN_BIN"
    elif [[ -x "$ROOT_DIR/target/release/krait-run" ]]; then
        echo "$ROOT_DIR/target/release/krait-run"
    elif [[ -x "$ROOT_DIR/target/debug/krait-run" ]]; then
        echo "$ROOT_DIR/target/debug/krait-run"
    elif command -v krait-run >/dev/null 2>&1; then
        command -v krait-run
    else
        return 1
    fi
}

if ! KRAIT_RUN="$(find_krait_run)"; then
    echo "error: krait-run binary not found; build it first with: cargo build -p krait-run" >&2
    exit 1
fi

find_krait_inspect() {
    if [[ -x "$ROOT_DIR/target/release/krait-inspect" ]]; then
        echo "$ROOT_DIR/target/release/krait-inspect"
    elif [[ -x "$ROOT_DIR/target/debug/krait-inspect" ]]; then
        echo "$ROOT_DIR/target/debug/krait-inspect"
    elif command -v krait-inspect >/dev/null 2>&1; then
        command -v krait-inspect
    else
        echo "./target/debug/krait-inspect"
    fi
}

# Scrub XODUS_LOG unless explicitly opted in.
if [[ "${KRAIT_ALLOW_XODUS_LOG:-0}" != "1" ]]; then
    unset XODUS_LOG
fi

USE_METHOD="$METHOD"
if [[ "$USE_METHOD" == "auto" ]]; then
    if command -v axel >/dev/null 2>&1 && command -v script >/dev/null 2>&1; then
        USE_METHOD="axel"
    else
        USE_METHOD="streaming"
    fi
fi

if [[ "$USE_METHOD" == "axel" ]]; then
    if ! command -v axel >/dev/null 2>&1; then
        echo "error: --method=axel requested, but 'axel' is not installed" >&2
        exit 1
    fi
    if ! command -v script >/dev/null 2>&1; then
        echo "error: --method=axel requested, but 'script' (util-linux) is not installed" >&2
        exit 1
    fi
fi

mkdir -p "$OUT_REAL" "$DEST_REAL"

echo "Product ID:  $PRODUCT_ID"
echo "Market:      $MARKET"
echo "Threads:     $THREADS"
echo "Method:      $USE_METHOD"
echo "Destination: $DEST_REAL"

DRY_LOG=""
cleanup() {
    if [[ -n "$DRY_LOG" && -f "$DRY_LOG" ]]; then
        rm -f "$DRY_LOG"
    fi
}
trap cleanup EXIT

if [[ "$USE_METHOD" == "axel" ]]; then
    DRY_LOG="$(mktemp)"
    CMD_STR=""
    for arg in "$KRAIT_RUN" xodus-download "$PRODUCT_ID" --market "$MARKET" --dry-run; do
        printf -v quoted '%q' "$arg"
        CMD_STR+="${quoted} "
    done

    echo "Resolving CDN download URL(s)..."
    script -q -e -c "$CMD_STR" "$DRY_LOG"

    CLEAN_URLS="$(sed -E $'s/\x1b\\[[0-9;?]*[ -/]*[@-~]//g; s/\r//g' "$DRY_LOG" \
        | grep -oE 'https?://[^[:space:]"<>]+' \
        | awk '!seen[$0]++' || true)"

    if [[ -z "$CLEAN_URLS" ]]; then
        echo "error: no download URLs captured (selection cancelled or package unavailable)" >&2
        exit 1
    fi

    mapfile -t MSIXVC_URLS < <(printf '%s\n' "$CLEAN_URLS" | grep -i '\.msixvc' || true)
    if [[ "${#MSIXVC_URLS[@]}" -gt 0 ]]; then
        URLS=("${MSIXVC_URLS[@]}")
    else
        mapfile -t URLS < <(printf '%s\n' "$CLEAN_URLS")
    fi

    TOTAL="${#URLS[@]}"
    for idx in "${!URLS[@]}"; do
        URL="${URLS[$idx]}"
        NUM=$((idx + 1))
        if [[ "$TOTAL" -eq 1 ]]; then
            PKG_PATH="${OUT_REAL}/${GAME_NAME}.msixvc"
        else
            PKG_PATH="${OUT_REAL}/${GAME_NAME}_${NUM}.msixvc"
        fi

        echo "Downloading package ${NUM}/${TOTAL} with ${THREADS} connection(s) -> ${PKG_PATH}"
        axel -a -n "$THREADS" -o "$PKG_PATH" "$URL"

        echo "Extracting package ${NUM}/${TOTAL} -> ${DEST_REAL}"
        "$KRAIT_RUN" xodus-extract "$PKG_PATH" "$DEST_REAL" --market "$MARKET"

        if [[ "$KEEP_PKG" -eq 0 ]]; then
            rm -f "$PKG_PATH"
        fi
    done
else
    "$KRAIT_RUN" xodus-streaming "$PRODUCT_ID" "$DEST_REAL" --market "$MARKET" --parallel "$THREADS"
fi

KRAIT_INSPECT="$(find_krait_inspect)"
echo "Done. Extracted game directory: $DEST_REAL"
echo "Inspect next with: $KRAIT_INSPECT \"$DEST_REAL\""
