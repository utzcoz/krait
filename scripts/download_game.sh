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
  bash scripts/download_game.sh <ID1> <ID2> ... [--market <CODE>] [OPTIONS]
  bash scripts/download_game.sh <ID1,ID2,...> [MARKET] [OPTIONS]
  bash scripts/download_game.sh --list <FILE> [--market <CODE>] [OPTIONS]

Arguments:
  <PRODUCT_ID>...              One or more Microsoft Store product IDs (comma- or space-separated)
  [MARKET]                     Optional 2-letter market/region code or 'neutral' (default: US)

Options:
  -m, --market <CODE>          Store market/region code (default: US)
  -f, --file, --list <FILE>    Read product IDs from a file (repeatable; one '<ID> [MARKET]' per line)
  -t, --threads <N>            Parallel connections/threads (default: ${DEFAULT_THREADS})
  -o, --out <DIR>              Base output directory (default: ${DEFAULT_OUT})
      --name <DIRNAME>         Subfolder name under output dir (single product only)
      --method <auto|axel|streaming>
                               Download mode (default: auto)
      --keep-pkg               Keep downloaded .msixvc archive(s) after extraction
      --all-files              Auto-select all package files (requires patched xodus-cli)
      --interactive            Prompt interactively to pick files instead of auto-selecting
      --fail-fast              Stop immediately on the first failed product
  -h, --help                   Show this help message
EOF
}

MARKET="US"
MARKET_SET=0
THREADS="$DEFAULT_THREADS"
OUT_BASE="$DEFAULT_OUT"
GAME_NAME=""
METHOD="auto"
KEEP_PKG=0
ALL_FILES=0
INTERACTIVE=0
FAIL_FAST=0
POSITIONALS=()
LIST_FILES=()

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
        -f|--file|--list)
            [[ $# -ge 2 ]] || { echo "error: $1 requires a file path" >&2; exit 1; }
            LIST_FILES+=("$2")
            shift 2
            ;;
        --file=*|--list=*)
            LIST_FILES+=("${1#*=}")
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
        --all-files)
            ALL_FILES=1
            shift
            ;;
        --interactive)
            INTERACTIVE=1
            shift
            ;;
        --fail-fast)
            FAIL_FAST=1
            shift
            ;;
        -*)
            echo "error: unknown option '$1'" >&2
            usage >&2
            exit 1
            ;;
        *)
            POSITIONALS+=("$1")
            shift
            ;;
    esac
done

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

QUEUE_PIDS=()
QUEUE_MARKETS=()
declare -A SEEN_PAIRS=()

validate_id() {
    local val="$1"
    local label="$2"
    if [[ -z "$val" || "$val" == "." || "$val" == ".." || "$val" == -* || "$val" == *".."* \
        || ! "$val" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]]; then
        echo "error: invalid ${label} '$val'" >&2
        exit 1
    fi
}

validate_market() {
    local mkt="$1"
    local lower="${mkt,,}"
    if [[ ! "$lower" =~ ^[a-z]{2}(-[a-z]{2})?$ && "$lower" != "neutral" ]]; then
        echo "error: invalid market code '$mkt'" >&2
        exit 1
    fi
}

posix_quote() {
    local s="$1"
    printf "'%s'" "${s//\'/\'\\\'\'}"
}

enqueue_product() {
    local pid="$1"
    local mkt="$2"
    validate_id "$pid" "product ID"
    if [[ -z "$mkt" ]]; then
        mkt="$MARKET"
    fi
    validate_market "$mkt"
    local key="${pid,,}"
    if [[ -n "${SEEN_PAIRS[$key]+x}" ]]; then
        echo "warning: skipping duplicate product ID '${pid}' (already queued)" >&2
        return 0
    fi
    SEEN_PAIRS[$key]=1
    QUEUE_PIDS+=("$pid")
    QUEUE_MARKETS+=("$mkt")
}

split_and_enqueue() {
    local raw="$1"
    local mkt="$2"
    local IFS=','
    local parts=()
    read -r -a parts <<< "$raw"
    for part in "${parts[@]}"; do
        part="${part#"${part%%[![:space:]]*}"}"
        part="${part%"${part##*[![:space:]]}"}"
        if [[ -n "$part" ]]; then
            enqueue_product "$part" "$mkt"
        fi
    done
}

# Preserve '<ID> [MARKET]' shorthand when -m/--market is omitted and 2 args are supplied.
is_market_token() {
    local tok="$1"
    local lower="${tok,,}"
    [[ "$lower" =~ ^[a-z]{2}(-[a-z]{2})?$ || "$lower" == "neutral" ]]
}

if [[ "$MARKET_SET" -eq 1 ]]; then
    validate_market "$MARKET"
fi

if [[ "$MARKET_SET" -eq 0 && "${#POSITIONALS[@]}" -eq 2 ]] && is_market_token "${POSITIONALS[1]}"; then
    MARKET="${POSITIONALS[1]}"
    split_and_enqueue "${POSITIONALS[0]}" "$MARKET"
else
    for pos in "${POSITIONALS[@]}"; do
        split_and_enqueue "$pos" "$MARKET"
    done
fi

for list_file in "${LIST_FILES[@]}"; do
    if [[ ! -f "$list_file" ]]; then
        echo "error: product list file not found: $list_file" >&2
        exit 1
    fi
    while IFS= read -r raw_line || [[ -n "$raw_line" ]]; do
        line="${raw_line%$'\r'}"
        line="${line#"${line%%[![:space:]]*}"}"
        line="${line%"${line##*[![:space:]]}"}"
        if [[ -z "$line" || "$line" == \#* ]]; then
            continue
        fi
        # Strip inline comments preceded by whitespace.
        line="${line%%[[:space:]]#*}"
        line="${line%"${line##*[![:space:]]}"}"
        pid=""
        line_mkt=""
        extra=""
        read -r pid line_mkt extra <<< "$line"
        if [[ -n "$extra" ]]; then
            echo "error: invalid line in $list_file: '$raw_line' (expected '<PRODUCT_ID> [MARKET]')" >&2
            exit 1
        fi
        split_and_enqueue "$pid" "${line_mkt:-$MARKET}"
    done < "$list_file"
done

if [[ "${#QUEUE_PIDS[@]}" -eq 0 ]]; then
    echo "error: at least one <PRODUCT_ID> or --list <FILE> is required" >&2
    usage >&2
    exit 1
fi

if [[ -n "$GAME_NAME" ]]; then
    if [[ "${#QUEUE_PIDS[@]}" -gt 1 ]]; then
        echo "error: --name can only be used with a single product; multi-product runs use <OUT>/<PRODUCT_ID>" >&2
        exit 1
    fi
    validate_id "$GAME_NAME" "directory name"
fi

resolve_abs() {
    local target="$1"
    if command -v realpath >/dev/null 2>&1; then
        realpath -m -- "$target"
    else
        readlink -f -m -- "$target"
    fi
}

REPO_REAL="$(resolve_abs "$ROOT_DIR")"
OUT_REAL="$(resolve_abs "$OUT_BASE")"

if [[ "$OUT_REAL" == "$REPO_REAL" || "$OUT_REAL" == "$REPO_REAL"/* ]]; then
    echo "error: refusing to write game downloads inside repository ($OUT_REAL)" >&2
    echo "       choose an external directory such as ${DEFAULT_OUT}" >&2
    exit 1
fi

for idx in "${!QUEUE_PIDS[@]}"; do
    folder_name="${GAME_NAME:-${QUEUE_PIDS[$idx]}}"
    dest_check="$(resolve_abs "${OUT_REAL}/${folder_name}")"
    if [[ "$dest_check" == "$REPO_REAL" || "$dest_check" == "$REPO_REAL"/* ]]; then
        echo "error: refusing to write game downloads inside repository ($dest_check)" >&2
        echo "       choose an external directory such as ${DEFAULT_OUT}" >&2
        exit 1
    fi
done

find_krait_run() {
    if [[ -n "${KRAIT_RUN_BIN:-}" && -x "$KRAIT_RUN_BIN" ]]; then
        echo "$KRAIT_RUN_BIN"
    elif [[ -x "$ROOT_DIR/target/release/krait-run" ]]; then
        echo "$ROOT_DIR/target/release/krait-run"
    elif [[ -x "$ROOT_DIR/target/debug/krait-run" ]]; then
        echo "$ROOT_DIR/target/debug/krait-run"
    elif [[ -x "$ROOT_DIR/../../bin/krait-run" ]]; then
        echo "$ROOT_DIR/../../bin/krait-run"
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

find_xodus_cli() {
    if [[ -n "${KRAIT_XODUS_BIN:-}" && -x "$KRAIT_XODUS_BIN" ]]; then
        echo "$KRAIT_XODUS_BIN"
    elif command -v xodus-cli >/dev/null 2>&1; then
        command -v xodus-cli
    elif [[ -x "$HOME/.local/bin/xodus-cli" ]]; then
        echo "$HOME/.local/bin/xodus-cli"
    elif [[ -x "$ROOT_DIR/third_party/xodus/target/release/xodus-cli" ]]; then
        echo "$ROOT_DIR/third_party/xodus/target/release/xodus-cli"
    elif [[ -x "$ROOT_DIR/third_party/xodus/target/debug/xodus-cli" ]]; then
        echo "$ROOT_DIR/third_party/xodus/target/debug/xodus-cli"
    else
        return 1
    fi
}

xodus_supports_download_flag() {
    local flag="$1"
    local xbin
    if ! xbin="$(find_xodus_cli)"; then
        return 1
    fi
    "$xbin" download --help 2>/dev/null | grep -q -- "$flag"
}

find_krait_inspect() {
    if [[ -n "${KRAIT_INSPECT_BIN:-}" && -x "$KRAIT_INSPECT_BIN" ]]; then
        echo "$KRAIT_INSPECT_BIN"
    elif [[ -x "$ROOT_DIR/target/release/krait-inspect" ]]; then
        echo "$ROOT_DIR/target/release/krait-inspect"
    elif [[ -x "$ROOT_DIR/target/debug/krait-inspect" ]]; then
        echo "$ROOT_DIR/target/debug/krait-inspect"
    elif [[ -x "$ROOT_DIR/../../bin/krait-inspect" ]]; then
        echo "$ROOT_DIR/../../bin/krait-inspect"
    elif command -v krait-inspect >/dev/null 2>&1; then
        command -v krait-inspect
    else
        return 1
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

mkdir -p "$OUT_REAL"

DRY_LOG=""
cleanup() {
    if [[ -n "$DRY_LOG" && -f "$DRY_LOG" ]]; then
        rm -f "$DRY_LOG"
    fi
}
trap cleanup EXIT INT TERM

run_axel() {
    local out_path="$1"
    local url="$2"
    if [[ -t 1 ]] || ! command -v script >/dev/null 2>&1; then
        axel -a -n "$THREADS" -o "$out_path" "$url"
    else
        # Run axel inside a fixed-width PTY so piped stdout streams compact \r frames
        # instead of buffering massive pipe-width padded lines.
        local axel_cmd
        axel_cmd="stty columns 100 2>/dev/null || true; axel -a -n $(posix_quote "$THREADS") -o $(posix_quote "$out_path") $(posix_quote "$url")"
        COLUMNS=100 SHELL=/bin/sh script -q -e -c "$axel_cmd" /dev/null < /dev/null
    fi
}

has_extracted_files() {
    local dir="$1"
    [[ -d "$dir" ]] || return 1
    local entry base lower
    for entry in "$dir"/* "$dir"/.[!.]* "$dir"/..?*; do
        [[ -e "$entry" || -L "$entry" ]] || continue
        base="${entry##*/}"
        lower="${base,,}"
        case "$lower" in
            .xodus-streaming-tmp.msixvc|.xodus-streaming.msixvc|*.msixvc.st)
                continue
                ;;
        esac
        return 0
    done
    return 1
}

download_one_product() {
    local product_id="$1"
    local market="$2"
    local folder_name="$3"
    local item_num="$4"
    local item_total="$5"
    local dest_dir="${OUT_REAL}/${folder_name}"

    echo ""
    echo "=== [${item_num}/${item_total}] Product: ${product_id} (market: ${market}) ==="
    echo "Threads:     $THREADS"
    echo "Method:      $USE_METHOD"
    echo "Destination: $dest_dir"

    mkdir -p "$dest_dir"

    if [[ "$USE_METHOD" == "axel" ]]; then
        DRY_LOG="$(mktemp)"
        local cmd_args=("$KRAIT_RUN" xodus-download "$product_id" --market "$market" --dry-run)
        if [[ "$INTERACTIVE" -eq 0 ]]; then
            if [[ "$ALL_FILES" -eq 1 ]]; then
                if xodus_supports_download_flag "--all"; then
                    cmd_args+=(--all)
                fi
            elif xodus_supports_download_flag "--msixvc-only"; then
                cmd_args+=(--msixvc-only)
            fi
        fi
        local cmd_str=""
        local arg quoted
        for arg in "${cmd_args[@]}"; do
            quoted="$(posix_quote "$arg")"
            cmd_str+="${quoted} "
        done

        echo "Resolving CDN download URL(s)..."
        local resolve_timeout="${KRAIT_RESOLVE_TIMEOUT_SECS:-120}"
        local resolve_cmd=(script -q -e -c "stty columns 1000 2>/dev/null || true; ${cmd_str}" "$DRY_LOG")
        if command -v timeout >/dev/null 2>&1; then
            resolve_cmd=(timeout "$resolve_timeout" "${resolve_cmd[@]}")
        fi
        if ! COLUMNS=1000 SHELL=/bin/sh "${resolve_cmd[@]}" < /dev/null; then
            rm -f "$DRY_LOG"
            DRY_LOG=""
            echo "error: failed to resolve download URLs for ${product_id}" >&2
            return 1
        fi

        local clean_urls
        clean_urls="$(sed -E $'s/\x1b\\[[0-9;?]*[ -/]*[@-~]//g; s/\r//g' "$DRY_LOG" \
            | grep -oE 'https?://[^[:space:]"<>]+' \
            | awk '!seen[$0]++' || true)"
        rm -f "$DRY_LOG"
        DRY_LOG=""

        if [[ -z "$clean_urls" ]]; then
            echo "error: no download URLs captured for ${product_id} (selection cancelled or unavailable)" >&2
            return 1
        fi

        local msixvc_urls=()
        local urls=()
        if [[ "$ALL_FILES" -eq 1 ]]; then
            mapfile -t urls < <(printf '%s\n' "$clean_urls")
        else
            mapfile -t msixvc_urls < <(printf '%s\n' "$clean_urls" | grep -i '\.msixvc' || true)
            if [[ "${#msixvc_urls[@]}" -gt 0 ]]; then
                urls=("${msixvc_urls[@]}")
            else
                mapfile -t urls < <(printf '%s\n' "$clean_urls")
            fi
        fi

        local total="${#urls[@]}"
        local idx url url_lower clean_url num pkg_path base_name
        for idx in "${!urls[@]}"; do
            url="${urls[$idx]}"
            url_lower="${url,,}"
            num=$((idx + 1))
            if [[ "$url_lower" == *".msixvc"* ]]; then
                if [[ "$total" -eq 1 ]]; then
                    pkg_path="${OUT_REAL}/${folder_name}.msixvc"
                else
                    pkg_path="${OUT_REAL}/${folder_name}_${num}.msixvc"
                fi
                echo "Downloading package ${num}/${total} with ${THREADS} connection(s) -> ${pkg_path}"
                if ! run_axel "$pkg_path" "$url"; then
                    echo "error: axel download failed for ${product_id} (${pkg_path})" >&2
                    return 1
                fi

                echo "Extracting package ${num}/${total} -> ${dest_dir}"
                if ! "$KRAIT_RUN" xodus-extract "$pkg_path" "$dest_dir" --market "$market"; then
                    echo "error: extraction failed for ${product_id} (${pkg_path})" >&2
                    return 1
                fi
                if ! has_extracted_files "$dest_dir"; then
                    echo "error: no game files were extracted into ${dest_dir} (missing license/entitlement or extraction error)" >&2
                    return 1
                fi

                if [[ "$KEEP_PKG" -eq 0 ]]; then
                    rm -f "$pkg_path"
                fi
            else
                clean_url="${url%%[#?]*}"
                base_name="$(basename -- "$clean_url")"
                if [[ -z "$base_name" || "$base_name" == "." || "$base_name" == ".." || "$base_name" == "/" || "$base_name" == -* ]]; then
                    base_name="${folder_name}_${num}.bin"
                fi
                pkg_path="${dest_dir}/${base_name}"
                echo "Downloading asset ${num}/${total} with ${THREADS} connection(s) -> ${pkg_path}"
                if ! run_axel "$pkg_path" "$url"; then
                    echo "error: axel download failed for ${product_id} (${pkg_path})" >&2
                    return 1
                fi
            fi
        done
    else
        if ! "$KRAIT_RUN" xodus-streaming "$product_id" "$dest_dir" --market "$market" --parallel "$THREADS"; then
            echo "error: streaming download failed for ${product_id}" >&2
            return 1
        fi
        if ! has_extracted_files "$dest_dir"; then
            echo "error: no game files were extracted into ${dest_dir} (missing license/entitlement or extraction error)" >&2
            return 1
        fi
    fi

    return 0
}

TOTAL_ITEMS="${#QUEUE_PIDS[@]}"
SUCCEEDED_DIRS=()
FAILED_IDS=()

echo "Queued ${TOTAL_ITEMS} product(s) -> ${OUT_REAL} (threads: ${THREADS}, method: ${USE_METHOD})"

for idx in "${!QUEUE_PIDS[@]}"; do
    pid="${QUEUE_PIDS[$idx]}"
    mkt="${QUEUE_MARKETS[$idx]}"
    folder_name="${GAME_NAME:-$pid}"
    num=$((idx + 1))

    if download_one_product "$pid" "$mkt" "$folder_name" "$num" "$TOTAL_ITEMS"; then
        SUCCEEDED_DIRS+=("${OUT_REAL}/${folder_name}")
    else
        FAILED_IDS+=("${pid} (${mkt})")
        if [[ "$FAIL_FAST" -eq 1 ]]; then
            echo "error: stopping early due to --fail-fast" >&2
            break
        fi
    fi
done

KRAIT_INSPECT="$(find_krait_inspect)"
echo ""
echo "=== Summary: ${#SUCCEEDED_DIRS[@]} succeeded, ${#FAILED_IDS[@]} failed ==="
for dir in "${SUCCEEDED_DIRS[@]}"; do
    echo "  OK:   $dir"
    echo "        $KRAIT_INSPECT \"$dir\""
done
for fid in "${FAILED_IDS[@]}"; do
    echo "  FAIL: $fid"
done

if [[ "${#FAILED_IDS[@]}" -gt 0 ]]; then
    exit 1
fi
