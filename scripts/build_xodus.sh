#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SUBMODULE_DIR="${ROOT_DIR}/third_party/xodus"
PATCH_DIR="${ROOT_DIR}/xodus-patches"
BUILDER_IMAGE="krait-xodus-builder:24.04"

MODE="auto"
CLI_ONLY=0
REBUILD_IMAGE=0
DEST_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"

usage() {
    cat <<EOF
Usage:
  bash scripts/build_xodus.sh [OPTIONS]

Build third_party/xodus in an isolated temporary copy with xodus-patches/*.patch
applied (never modifying third_party/xodus directly) and install the binary(ies).

Options:
      --docker                 Build inside cached ${BUILDER_IMAGE} Docker image
      --native                 Build on host with local cargo (requires GTK3/WebKit2GTK -dev)
      --cli-only               Build only xodus-cli (skip xodus-service)
      --rebuild-image          Force rebuilding the ${BUILDER_IMAGE} Docker image
      --dest <DIR>             Install directory (default: ${DEST_DIR})
  -h, --help                   Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --docker)
            MODE="docker"
            shift
            ;;
        --native)
            MODE="native"
            shift
            ;;
        --cli-only)
            CLI_ONLY=1
            shift
            ;;
        --rebuild-image)
            REBUILD_IMAGE=1
            shift
            ;;
        --dest)
            [[ $# -ge 2 ]] || { echo "error: $1 requires a directory path" >&2; exit 1; }
            DEST_DIR="$2"
            shift 2
            ;;
        --dest=*)
            DEST_DIR="${1#*=}"
            shift
            ;;
        *)
            echo "error: unknown option '$1'" >&2
            usage >&2
            exit 1
            ;;
    esac
done

if [[ ! -f "${SUBMODULE_DIR}/Cargo.toml" ]]; then
    echo "error: third_party/xodus is not available at ${SUBMODULE_DIR}." >&2
    echo "       scripts/build_xodus.sh requires a full Krait git checkout:" >&2
    echo "       git submodule update --init third_party/xodus" >&2
    exit 1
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
DEST_REAL="$(resolve_abs "$DEST_DIR")"
if [[ "$DEST_REAL" == "$REPO_REAL" || "$DEST_REAL" == "$REPO_REAL"/* ]]; then
    echo "error: refusing to install binaries inside repository ($DEST_REAL)" >&2
    exit 1
fi

if [[ "$MODE" == "auto" ]]; then
    if command -v pkg-config >/dev/null 2>&1 \
       && pkg-config --exists gtk+-3.0 webkit2gtk-4.1 libsoup-3.0 2>/dev/null \
       && command -v cargo >/dev/null 2>&1; then
        MODE="native"
    elif command -v docker >/dev/null 2>&1; then
        MODE="docker"
    else
        echo "error: neither GTK3/WebKit2GTK -dev packages nor docker are available" >&2
        exit 1
    fi
fi

mkdir -p "$DEST_REAL"

if [[ "$MODE" == "native" ]]; then
    TMP_BUILD="$(mktemp -d)"
    trap 'rm -rf "$TMP_BUILD"' EXIT INT TERM
    tar --exclude=.git --exclude=target -cf - -C "${SUBMODULE_DIR}" . | tar -xf - -C "${TMP_BUILD}"
    git -C "$TMP_BUILD" init -q
    for p in "${PATCH_DIR}"/*.patch; do
        [[ -f "$p" ]] || continue
        echo "Applying $(basename "$p")..."
        git -C "$TMP_BUILD" apply "$p"
    done
    if [[ "$CLI_ONLY" -eq 1 ]]; then
        (cd "$TMP_BUILD" && cargo build --release --bin xodus-cli)
        tmp_dst="${DEST_REAL}/.xodus-cli.tmp.$$"
        install -m 755 "${TMP_BUILD}/target/release/xodus-cli" "$tmp_dst"
        mv -f "$tmp_dst" "${DEST_REAL}/xodus-cli"
        echo "Installed ${DEST_REAL}/xodus-cli"
    else
        (cd "$TMP_BUILD" && cargo build --release --workspace)
        for bin in xodus-cli xodus-service; do
            if [[ -f "${TMP_BUILD}/target/release/${bin}" ]]; then
                tmp_dst="${DEST_REAL}/.${bin}.tmp.$$"
                install -m 755 "${TMP_BUILD}/target/release/${bin}" "$tmp_dst"
                mv -f "$tmp_dst" "${DEST_REAL}/${bin}"
                echo "Installed ${DEST_REAL}/${bin}"
            fi
        done
    fi
else
    if ! command -v docker >/dev/null 2>&1; then
        echo "error: --docker requested, but docker is not installed" >&2
        exit 1
    fi

    if [[ "$REBUILD_IMAGE" -eq 1 ]] || ! docker image inspect "$BUILDER_IMAGE" >/dev/null 2>&1; then
        echo "Building cached Docker image ${BUILDER_IMAGE}..."
        docker build -t "$BUILDER_IMAGE" - <<'DOCKERFILE'
FROM ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq \
    && apt-get install -y -qq --no-install-recommends \
        build-essential cmake pkg-config git ca-certificates curl \
        libssl-dev protobuf-compiler \
        libgtk-3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev \
        libxdo-dev libdbus-1-dev \
    && rm -rf /var/lib/apt/lists/*
RUN curl --proto =https --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --default-toolchain stable --profile minimal
ENV PATH="/root/.cargo/bin:${PATH}"
DOCKERFILE
    fi

    docker run --rm \
        -e HOST_UID="$(id -u)" \
        -e HOST_GID="$(id -g)" \
        -e CLI_ONLY="$CLI_ONLY" \
        -v "${SUBMODULE_DIR}:/src:ro" \
        -v "${PATCH_DIR}:/patches:ro" \
        -v "${DEST_REAL}:/out" \
        -v krait-xodus-cargo:/root/.cargo/registry \
        -v krait-xodus-cargo-git:/root/.cargo/git \
        "$BUILDER_IMAGE" bash -euo pipefail -c '
mkdir -p /tmp/xodus
tar --exclude=.git --exclude=target -cf - -C /src . | tar -xf - -C /tmp/xodus
cd /tmp/xodus
git init -q
for p in /patches/*.patch; do
  [ -f "$p" ] || continue
  echo "Applying $(basename "$p")..."
  git apply "$p"
done
rustc --version
if [ "$CLI_ONLY" = "1" ]; then
  cargo build --release --bin xodus-cli
  cp target/release/xodus-cli "/out/.xodus-cli.tmp.$$"
  chmod 755 "/out/.xodus-cli.tmp.$$"
  chown "$HOST_UID:$HOST_GID" "/out/.xodus-cli.tmp.$$"
  mv -f "/out/.xodus-cli.tmp.$$" /out/xodus-cli
  echo "Installed /out/xodus-cli"
else
  cargo build --release --workspace
  for bin in xodus-cli xodus-service; do
    if [ -f "target/release/$bin" ]; then
      cp "target/release/$bin" "/out/.$bin.tmp.$$"
      chmod 755 "/out/.$bin.tmp.$$"
      chown "$HOST_UID:$HOST_GID" "/out/.$bin.tmp.$$"
      mv -f "/out/.$bin.tmp.$$" "/out/$bin"
      echo "Installed /out/$bin"
    fi
  done
fi
'
fi
