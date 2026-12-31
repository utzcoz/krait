#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

MODE="full"
COMMIT_MSG_FILE=""

if [[ "${1:-}" == "--staged" ]]; then
    MODE="staged"
elif [[ "${1:-}" == "--commit-msg" ]]; then
    MODE="commit-msg"
    COMMIT_MSG_FILE="${2:-}"
    if [[ -z "$COMMIT_MSG_FILE" || ! -f "$COMMIT_MSG_FILE" ]]; then
        echo "error: --commit-msg requires an existing file path" >&2
        exit 1
    fi
elif [[ "${1:-}" != "" ]]; then
    echo "error: unknown option '$1' (expected --staged or --commit-msg <file>)" >&2
    exit 1
fi

FAIL=0

LOCAL_PATH_RE='(/[h]ome/[A-Za-z0-9._-]+|/[U]sers/[A-Za-z0-9._-]+|[A-Za-z]:\\[U]sers\\[A-Za-z0-9._-]+)'
HOME_DIR_PATH_RE='((~|\$HOME|\$\{HOME\})/([w]orkspace|[p]rojects?|[r]epos?|[s]rc|[c]ode|[d]ev|[d]esktop|[d]ocuments|[d]ownloads)(/|$|[[:space:]`'\''")]))'
PRIV_KEY_RE='[B]EGIN (RSA |DSA |EC |OPENSSH |PGP )?PRIVATE KEY'
SECRET_RE='([g]hp_[A-Za-z0-9]{20,}|[g]ho_[A-Za-z0-9]{20,}|[g]ithub_pat_[A-Za-z0-9_]{20,}|[A]KIA[0-9A-Z]{16}|[s]k-[A-Za-z0-9]{20,}|[x]ox[baprs]-[A-Za-z0-9-]{10,}|[A]Iza[0-9A-Za-z_-]{35})'
EMAIL_RE='[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}'
ALLOW_EMAIL_RE='(@[e]xample\.(org|com|net)|@[u]sers\.noreply\.github\.com)$'
MARKER_RE='\b(TODO|FIXME|XXX|phase[[:space:]]*[0-9]|milestone[[:space:]]*[0-9]|roadmap|sprint[[:space:]]*[0-9]|will be implemented|planned for)\b'
STAGE_WORD_RE='([s]tage[[:space:]_-]*[0-9]|two[- ][s]tage|five[- ][s]tage|multi[- ][s]tage)'

scan_privacy_stream() {
    local label="$1"
    local content
    content="$(cat)"
    local matches
    matches=$(printf '%s\n' "$content" | grep -nIE "$LOCAL_PATH_RE" || true)
    if [[ -n "$matches" ]]; then
        echo "error: local home path found in $label:" >&2
        echo "$matches" >&2
        FAIL=1
    fi
    matches=$(printf '%s\n' "$content" | grep -niIE "$HOME_DIR_PATH_RE" || true)
    if [[ -n "$matches" ]]; then
        echo "error: home-relative workspace/user directory path found in $label:" >&2
        echo "$matches" >&2
        FAIL=1
    fi
    matches=$(printf '%s\n' "$content" | grep -nIE "$PRIV_KEY_RE" || true)
    if [[ -n "$matches" ]]; then
        echo "error: private key header found in $label:" >&2
        echo "$matches" >&2
        FAIL=1
    fi
    matches=$(printf '%s\n' "$content" | grep -nIE "$SECRET_RE" || true)
    if [[ -n "$matches" ]]; then
        echo "error: potential credential/token found in $label:" >&2
        echo "$matches" >&2
        FAIL=1
    fi
    matches=$(printf '%s\n' "$content" | grep -noIE "$EMAIL_RE" | grep -vE "$ALLOW_EMAIL_RE" || true)
    if [[ -n "$matches" ]]; then
        echo "error: personal email address found in $label:" >&2
        echo "$matches" >&2
        FAIL=1
    fi
}

scan_privacy_text_file() {
    local file="$1"
    if [[ ! -f "$file" ]]; then
        return 0
    fi
    scan_privacy_stream "$file" < "$file"
}

if [[ "$MODE" == "commit-msg" ]]; then
    CLEAN_MSG="$(mktemp)"
    trap 'rm -f "$CLEAN_MSG"' EXIT
    awk '
        /^# -+ >8 -+$/ { exit }
        /^[[:space:]]*#/ { next }
        { print }
    ' "$COMMIT_MSG_FILE" > "$CLEAN_MSG"

    # Trim trailing blank lines for structural checks
    mapfile -t LINES < "$CLEAN_MSG"
    while [[ "${#LINES[@]}" -gt 0 && -z "${LINES[-1]//[[:space:]]/}" ]]; do
        unset 'LINES[-1]'
    done

    if [[ "${#LINES[@]}" -eq 0 ]]; then
        echo "error: commit message is empty" >&2
        exit 1
    fi

    MAX_LINE_LEN=110
    for idx in "${!LINES[@]}"; do
        line="${LINES[$idx]}"
        # Strip trailing carriage return if present
        line="${line%$'\r'}"
        line_num=$((idx + 1))
        line_len=${#line}
        if (( line_len > MAX_LINE_LEN )); then
            echo "error: commit message line $line_num exceeds $MAX_LINE_LEN chars ($line_len chars):" >&2
            echo "  $line" >&2
            FAIL=1
        fi
    done

    SUBJECT="${LINES[0]%$'\r'}"
    CONV_RE='^(feat|fix|docs|chore|refactor|test|perf|ci|build|style)(\([a-z0-9_./-]+\))?: .{3,}$'
    MERGE_RE='^(Merge |Revert )'
    if [[ ! "$SUBJECT" =~ $CONV_RE && ! "$SUBJECT" =~ $MERGE_RE ]]; then
        echo "error: commit subject must follow Conventional Commits ('type(scope): summary'):" >&2
        echo "  $SUBJECT" >&2
        FAIL=1
    fi
    if [[ "$SUBJECT" == *. ]]; then
        echo "error: commit subject must not end with a period:" >&2
        echo "  $SUBJECT" >&2
        FAIL=1
    fi
    if [[ "${#LINES[@]}" -gt 1 ]]; then
        LINE2="${LINES[1]%$'\r'}"
        if [[ -n "$LINE2" ]]; then
            echo "error: line 2 of commit message must be blank to separate subject from body" >&2
            FAIL=1
        fi
    fi

    PREV_BLANK=0
    for idx in "${!LINES[@]}"; do
        line="${LINES[$idx]%$'\r'}"
        if [[ -z "${line//[[:space:]]/}" ]]; then
            if (( PREV_BLANK == 1 )); then
                echo "error: commit message contains consecutive blank lines at line $((idx + 1))" >&2
                FAIL=1
            fi
            PREV_BLANK=1
        else
            PREV_BLANK=0
        fi
    done

    scan_privacy_text_file "$CLEAN_MSG"
    STAGE_HITS=$(grep -niIE "$STAGE_WORD_RE" "$CLEAN_MSG" || true)
    if [[ -n "$STAGE_HITS" ]]; then
        echo "error: disallowed numbered/pipeline stage wording found in commit message:" >&2
        echo "$STAGE_HITS" >&2
        FAIL=1
    fi
    MARKER_HITS=$(grep -nIE "$MARKER_RE" "$CLEAN_MSG" || true)
    if [[ -n "$MARKER_HITS" ]]; then
        echo "error: disallowed marker or schedule wording found in commit message:" >&2
        echo "$MARKER_HITS" >&2
        FAIL=1
    fi
    MISSING_SPDX=()
while IFS= read -r src_file; do
    if [[ -f "$src_file" ]] && ! head -n 5 "$src_file" | grep -q 'SPDX-License-Identifier:'; then
        MISSING_SPDX+=("$src_file")
    fi
done < <(git ls-files -- 'crates/*.rs' 'crates/*.c' 'crates/*.h' 'dlls/*.c' 'dlls/*.h' \
    'gui/*.rs' 'launcher/*.rs' 'runtime/*.c' 'runtime/*.h' 'scripts/*.sh' \
    'tests/*.c' 'tests/*.h' 'tests/*.sh' 'tools/*.rs')
if [[ "${#MISSING_SPDX[@]}" -gt 0 ]]; then
    echo "error: missing SPDX-License-Identifier header in:" >&2
    printf '  %s\n' "${MISSING_SPDX[@]}" >&2
    FAIL=1
fi

if [[ "$FAIL" -ne 0 ]]; then
        exit 1
    fi
    exit 0
fi

check_forbidden_name() {
    local name="$1"
    local base="${name##*/}"
    case "$name" in
        .krait-play/*|playtest/*|playbooks/*|captures/*|screenshots/*|recordings/*)
            echo "error: forbidden local playtest artifact: $name" >&2
            FAIL=1
            ;;
    esac
    case "$base" in
        *.xvc|*.xvd|*.msixvc|*.msixvc2|*.xblk|*.key|*.cik|*.pem|*.p12|*.pfx|id_rsa|id_ed25519|*.kdbx|.xodus-keyring.ron|xodus_session.json|xodus_device_session.json)
            echo "error: forbidden proprietary or secret file: $name" >&2
            FAIL=1
            ;;
        *.png|*.jpg|*.jpeg|*.webp|*.mp4|*.mkv)
            if [[ "$name" != assets/* ]]; then
                echo "error: forbidden media capture outside assets/: $name" >&2
                FAIL=1
            fi
            ;;
        .env|.env.*)
            if [[ "$base" != ".env.example" ]]; then
                echo "error: forbidden environment secret file: $name" >&2
                FAIL=1
            fi
            ;;
    esac
}

if [[ "$MODE" == "staged" ]]; then
    while IFS= read -r -d '' file; do
        check_forbidden_name "$file"
        case "$file" in
            *.exe|*.lib|*.obj|*.o|*.spv|*.a|*.so|*.png|*.jpg|*.jpeg|*.webp|*.bin|Cargo.lock)
                continue
                ;;
        esac
        if git cat-file -e ":$file" 2>/dev/null; then
            git show ":$file" | tr '\0' ' ' | scan_privacy_stream "$file"
        fi
    done < <(git diff --cached --name-only --diff-filter=ACMR -z)
fi

FORBIDDEN=$(find . -path ./.git -prune -o -path ./target -prune -o -path ./build -prune -o \
    -path ./build-release -prune -o -path ./dist -prune -o \
    -path ./.krait-play -prune -o -path ./playtest -prune -o -path ./playbooks -prune -o \
    -path ./captures -prune -o -path ./screenshots -prune -o -path ./recordings -prune -o \
    -path './third_party/*/target' -prune -o \
    \( -name '*.xvc' -o -name '*.xvd' -o -name '*.msixvc' -o -name '*.msixvc2' -o -name '*.xblk' -o -name '*.key' \
       -o -name '.env' -o \( -name '.env.*' ! -name '.env.example' \) \
       -o -name '*.pem' -o -name '*.p12' -o -name '*.pfx' \
       -o -name '*.cik' -o -name '.xodus-keyring.ron' -o -name 'xodus_session.json' \
       -o -name 'xodus_device_session.json' \
       -o -name 'id_rsa' -o -name 'id_ed25519' -o -name '*.kdbx' \) -print)
if [[ -n "$FORBIDDEN" ]]; then
    echo "error: forbidden proprietary or secret files found:" >&2
    echo "$FORBIDDEN" >&2
    FAIL=1
fi

SCAN_TARGETS=()
for path in README.md crates tools launcher gui packaging dlls runtime tests xodus-patches CMakeLists.txt Cargo.toml rust-toolchain.toml; do
    if [[ -e "$path" ]]; then
        SCAN_TARGETS+=("$path")
    fi
done

if [[ "${#SCAN_TARGETS[@]}" -gt 0 ]]; then
    MATCHES=$(grep -rnIE --exclude='*.exe' --exclude='*.lib' --exclude='*.obj' --exclude='*.o' --exclude='*.spv' \
        "$MARKER_RE" "${SCAN_TARGETS[@]}" || true)
    if [[ -n "$MATCHES" ]]; then
        echo "error: disallowed marker or schedule wording found in code/comments:" >&2
        echo "$MATCHES" >&2
        FAIL=1
    fi
fi

STAGE_TARGETS=()
for path in README.md AGENTS.md CONTRIBUTING.md THIRD-PARTY.md SECURITY.md CODE_OF_CONDUCT.md docs \
            crates tools launcher gui packaging dlls runtime tests xodus-patches CMakeLists.txt Cargo.toml rust-toolchain.toml; do
    if [[ -e "$path" ]]; then
        STAGE_TARGETS+=("$path")
    fi
done

if [[ "${#STAGE_TARGETS[@]}" -gt 0 ]]; then
    MATCHES=$(grep -rniIE --exclude='*.exe' --exclude='*.lib' --exclude='*.obj' --exclude='*.o' --exclude='*.spv' \
        "$STAGE_WORD_RE" "${STAGE_TARGETS[@]}" || true)
    if [[ -n "$MATCHES" ]]; then
        echo "error: disallowed numbered/pipeline stage wording found:" >&2
        echo "$MATCHES" >&2
        FAIL=1
    fi
fi

PRIVACY_TARGETS=()
for path in README.md AGENTS.md CONTRIBUTING.md THIRD-PARTY.md SECURITY.md CODE_OF_CONDUCT.md docs scripts .github .githooks \
            crates tools launcher gui packaging dlls runtime tests xodus-patches CMakeLists.txt Cargo.toml rust-toolchain.toml; do
    if [[ -e "$path" ]]; then
        PRIVACY_TARGETS+=("$path")
    fi
done

if [[ "${#PRIVACY_TARGETS[@]}" -gt 0 ]]; then
    EXCLUDE_ARGS=(
        --exclude='*.exe' --exclude='*.lib' --exclude='*.obj' --exclude='*.o'
        --exclude='*.spv' --exclude='*.a' --exclude='*.so' --exclude='*.png'
        --exclude='*.jpg' --exclude='*.jpeg' --exclude='*.webp' --exclude='*.mp4'
        --exclude='*.mkv' --exclude='*.bin' --exclude='Cargo.lock'
    )
    MATCHES=$(grep -rnIE "${EXCLUDE_ARGS[@]}" "$LOCAL_PATH_RE" "${PRIVACY_TARGETS[@]}" || true)
    if [[ -n "$MATCHES" ]]; then
        echo "error: local home path found:" >&2
        echo "$MATCHES" >&2
        FAIL=1
    fi
    MATCHES=$(grep -rniIE "${EXCLUDE_ARGS[@]}" "$HOME_DIR_PATH_RE" "${PRIVACY_TARGETS[@]}" || true)
    if [[ -n "$MATCHES" ]]; then
        echo "error: home-relative workspace/user directory path found:" >&2
        echo "$MATCHES" >&2
        FAIL=1
    fi
    MATCHES=$(grep -rnIE "${EXCLUDE_ARGS[@]}" "$PRIV_KEY_RE" "${PRIVACY_TARGETS[@]}" || true)
    if [[ -n "$MATCHES" ]]; then
        echo "error: private key header found:" >&2
        echo "$MATCHES" >&2
        FAIL=1
    fi
    MATCHES=$(grep -rnIE "${EXCLUDE_ARGS[@]}" "$SECRET_RE" "${PRIVACY_TARGETS[@]}" || true)
    if [[ -n "$MATCHES" ]]; then
        echo "error: potential credential/token found:" >&2
        echo "$MATCHES" >&2
        FAIL=1
    fi
    MATCHES=$(grep -rnoIE "${EXCLUDE_ARGS[@]}" "$EMAIL_RE" "${PRIVACY_TARGETS[@]}" | grep -vE "$ALLOW_EMAIL_RE" || true)
    if [[ -n "$MATCHES" ]]; then
        echo "error: personal email address found:" >&2
        echo "$MATCHES" >&2
        FAIL=1
    fi
fi

MISSING_SPDX=()
while IFS= read -r src_file; do
    if [[ -f "$src_file" ]] && ! head -n 5 "$src_file" | grep -q 'SPDX-License-Identifier:'; then
        MISSING_SPDX+=("$src_file")
    fi
done < <(git ls-files -- 'crates/*.rs' 'crates/*.c' 'crates/*.h' 'dlls/*.c' 'dlls/*.h' \
    'gui/*.rs' 'launcher/*.rs' 'runtime/*.c' 'runtime/*.h' 'scripts/*.sh' \
    'tests/*.c' 'tests/*.h' 'tests/*.sh' 'tools/*.rs')
if [[ "${#MISSING_SPDX[@]}" -gt 0 ]]; then
    echo "error: missing SPDX-License-Identifier header in:" >&2
    printf '  %s\n' "${MISSING_SPDX[@]}" >&2
    FAIL=1
fi

if [[ "$FAIL" -ne 0 ]]; then
    exit 1
fi

echo "Hygiene check passed."
