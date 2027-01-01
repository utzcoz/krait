#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAG=""
PREV_TAG=""
DIST_DIR="${REPO_ROOT}/dist"
OUTPUT=""
REPO_SLUG=""
INCLUDE_COMPARE=0

usage() {
  cat << 'EOF'
Usage: scripts/generate_release_notes.sh --tag <tag> [options]

Options:
  --tag <tag>              Target release tag (e.g. v0.1.0)
  --prev-tag <tag>         Previous release tag (auto-detected from git history if omitted)
  --dist-dir <dir>         Directory containing built release artifacts and .sha256 files (default: dist)
  --output <file>          Output markdown file path (defaults to stdout)
  --repo <owner/repo>      GitHub repository slug for compare links
  --include-compare-link   Append a Full Changelog compare link
  -h, --help               Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tag)
      TAG="${2:?--tag requires a value}"
      shift 2
      ;;
    --tag=*)
      TAG="${1#--tag=}"
      shift
      ;;
    --prev-tag)
      PREV_TAG="${2:?--prev-tag requires a value}"
      shift 2
      ;;
    --prev-tag=*)
      PREV_TAG="${1#--prev-tag=}"
      shift
      ;;
    --dist-dir)
      DIST_DIR="${2:?--dist-dir requires a directory}"
      shift 2
      ;;
    --dist-dir=*)
      DIST_DIR="${1#--dist-dir=}"
      shift
      ;;
    --output)
      OUTPUT="${2:?--output requires a file path}"
      shift 2
      ;;
    --output=*)
      OUTPUT="${1#--output=}"
      shift
      ;;
    --repo)
      REPO_SLUG="${2:?--repo requires owner/repo}"
      shift 2
      ;;
    --repo=*)
      REPO_SLUG="${1#--repo=}"
      shift
      ;;
    --include-compare-link)
      INCLUDE_COMPARE=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [[ -z "$TAG" ]]; then
  echo "error: --tag is required" >&2
  usage >&2
  exit 1
fi

VERSION="${TAG#v}"
if [[ "$VERSION" == *".."* || ! "$VERSION" =~ ^[A-Za-z0-9][A-Za-z0-9.+_-]*$ ]]; then
  echo "error: invalid tag version '${TAG}'" >&2
  exit 1
fi

TARGET_REF="HEAD"
if git -C "$REPO_ROOT" rev-parse --verify -q "refs/tags/${TAG}^{commit}" >/dev/null 2>&1; then
  TARGET_REF="refs/tags/${TAG}"
fi

if [[ -z "$PREV_TAG" ]]; then
  PREV_TAG="$(git -C "$REPO_ROOT" describe --tags --match 'v*' --abbrev=0 "${TARGET_REF}^" 2>/dev/null || true)"
fi

if [[ -n "$PREV_TAG" ]]; then
  RANGE="${PREV_TAG}..${TARGET_REF}"
else
  RANGE="${TARGET_REF}"
fi

FEAT_ITEMS=()
FIX_ITEMS=()
PERF_ITEMS=()
DOCS_ITEMS=()
BUILD_ITEMS=()
OTHER_ITEMS=()

FEAT_RE='^feat(\([^)]+\))?!?: '
FIX_RE='^fix(\([^)]+\))?!?: '
PERF_RE='^(perf|refactor)(\([^)]+\))?!?: '
DOCS_RE='^docs(\([^)]+\))?!?: '
BUILD_RE='^(build|ci)(\([^)]+\))?!?: '

while IFS=$'\x1f' read -r short_hash subject; do
  [[ -z "$short_hash" ]] && continue
  line="- ${subject} (\`${short_hash}\`)"
  if [[ "$subject" =~ $FEAT_RE ]]; then
    FEAT_ITEMS+=("$line")
  elif [[ "$subject" =~ $FIX_RE ]]; then
    FIX_ITEMS+=("$line")
  elif [[ "$subject" =~ $PERF_RE ]]; then
    PERF_ITEMS+=("$line")
  elif [[ "$subject" =~ $DOCS_RE ]]; then
    DOCS_ITEMS+=("$line")
  elif [[ "$subject" =~ $BUILD_RE ]]; then
    BUILD_ITEMS+=("$line")
  else
    OTHER_ITEMS+=("$line")
  fi
done < <(git -C "$REPO_ROOT" log --no-merges --format='%h%x1f%s' "$RANGE")

emit_section() {
  local title="$1"
  shift
  if [[ "$#" -gt 0 ]]; then
    printf '### %s\n\n' "$title"
    printf '%s\n' "$@"
    printf '\n'
  fi
}

generate_markdown() {
  cat << EOF
### Downloads

- **AppImage (Linux x86-64):** \`Krait-${VERSION}-x86_64.AppImage\`
  \`\`\`bash
  chmod +x Krait-${VERSION}-x86_64.AppImage
  ./Krait-${VERSION}-x86_64.AppImage                 # launch krait-gui
  ./Krait-${VERSION}-x86_64.AppImage krait-run --help  # invoke CLI tools
  \`\`\`
- **Archive (Linux x86-64):** \`krait-${VERSION}-linux-x86_64.tar.gz\`
  \`\`\`bash
  tar -xzf krait-${VERSION}-linux-x86_64.tar.gz
  ./krait-${VERSION}-linux-x86_64/install.sh --prefix "\$HOME/.local"
  \`\`\`

> Release binaries are built on Ubuntu 24.04 (\`glibc >= 2.39\`, FFmpeg 6).

EOF

  shopt -s nullglob
  local sha_files=("${DIST_DIR}/"*.sha256)
  shopt -u nullglob
  if [[ "${#sha_files[@]}" -gt 0 ]]; then
    printf '### SHA-256 Checksums\n\n```text\n'
    for sf in "${sha_files[@]}"; do
      cat "$sf"
    done
    printf '```\n\n'
  fi

  emit_section "Features" "${FEAT_ITEMS[@]}"
  emit_section "Fixes" "${FIX_ITEMS[@]}"
  emit_section "Performance & Refactoring" "${PERF_ITEMS[@]}"
  emit_section "Documentation" "${DOCS_ITEMS[@]}"
  emit_section "Build, Packaging & CI" "${BUILD_ITEMS[@]}"
  emit_section "Other Changes" "${OTHER_ITEMS[@]}"

  if [[ "$INCLUDE_COMPARE" -eq 1 && -n "$PREV_TAG" && -n "$REPO_SLUG" ]]; then
    printf '**Full Changelog**: https://github.com/%s/compare/%s...%s\n' "$REPO_SLUG" "$PREV_TAG" "$TAG"
  fi
}

if [[ -n "$OUTPUT" ]]; then
  mkdir -p "$(dirname "$OUTPUT")"
  generate_markdown > "$OUTPUT"
else
  generate_markdown
fi
