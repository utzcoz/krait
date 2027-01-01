#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${REPO_ROOT}/dist"
CMAKE_BUILD_DIR="${REPO_ROOT}/build-release"
SKIP_BUILD=0
WITH_X11=0
VERSION=""

usage() {
  cat << 'EOF'
Usage: scripts/package_release.sh [options]

Options:
  --version <ver>          Package version string (defaults to launcher/Cargo.toml version)
  --out-dir <dir>          Output directory for tarball and .sha256 (default: dist)
  --cmake-build-dir <dir>  CMake release build directory (default: build-release)
  --with-x11               Build krait-gui with X11 support in addition to Wayland
  --skip-build             Reuse existing target/release and CMake release build artifacts
  -h, --help               Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version)
      VERSION="${2:?--version requires a value}"
      shift 2
      ;;
    --version=*)
      VERSION="${1#--version=}"
      shift
      ;;
    --out-dir)
      OUT_DIR="${2:?--out-dir requires a directory}"
      shift 2
      ;;
    --out-dir=*)
      OUT_DIR="${1#--out-dir=}"
      shift
      ;;
    --cmake-build-dir)
      CMAKE_BUILD_DIR="${2:?--cmake-build-dir requires a directory}"
      shift 2
      ;;
    --cmake-build-dir=*)
      CMAKE_BUILD_DIR="${1#--cmake-build-dir=}"
      shift
      ;;
    --with-x11)
      WITH_X11=1
      shift
      ;;
    --skip-build)
      SKIP_BUILD=1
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

if [[ -z "$VERSION" ]]; then
  VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "${REPO_ROOT}/launcher/Cargo.toml" | head -n 1)"
  VERSION="${VERSION:-0.1.0}"
fi
if [[ "$VERSION" == *".."* || ! "$VERSION" =~ ^[A-Za-z0-9][A-Za-z0-9.+_-]*$ ]]; then
  echo "error: invalid version string '${VERSION}'" >&2
  exit 1
fi

PKG_NAME="krait-${VERSION}-linux-x86_64"
TARBALL_NAME="${PKG_NAME}.tar.gz"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  cargo build --release --workspace --manifest-path "${REPO_ROOT}/Cargo.toml"
  if [[ "$WITH_X11" -eq 1 ]] || { command -v pkg-config >/dev/null 2>&1 && pkg-config --exists xkbcommon-x11; }; then
    cargo build --release -p krait-gui --features x11 --manifest-path "${REPO_ROOT}/Cargo.toml"
  fi
  cmake -S "${REPO_ROOT}" -B "$CMAKE_BUILD_DIR" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DKRAIT_INSPECT_BIN="${REPO_ROOT}/target/release/krait-inspect" \
    -DKRAIT_RUN_BIN="${REPO_ROOT}/target/release/krait-run" \
    -DKRAIT_HOST_BIN="${REPO_ROOT}/target/release/krait-host" \
    -DKRAIT_BAKE_BIN="${REPO_ROOT}/target/release/krait-shader-bake"
  cmake --build "$CMAKE_BUILD_DIR"
fi

STAGE_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/krait-release.XXXXXX")"
trap 'rm -rf "$STAGE_ROOT"' EXIT
PKG_DIR="${STAGE_ROOT}/${PKG_NAME}"

mkdir -p \
  "${PKG_DIR}/bin" \
  "${PKG_DIR}/lib/krait/pe-shims" \
  "${PKG_DIR}/lib/krait/pe-play-shims" \
  "${PKG_DIR}/lib/krait/gstreamer-1.0" \
  "${PKG_DIR}/share/applications" \
  "${PKG_DIR}/share/metainfo" \
  "${PKG_DIR}/share/icons/hicolor/scalable/apps" \
  "${PKG_DIR}/share/icons/hicolor/512x512/apps" \
  "${PKG_DIR}/share/krait/scripts"

for bin in krait-run krait-gui krait-inspect krait-play krait-host krait-shader-bake; do
  src="${REPO_ROOT}/target/release/${bin}"
  if [[ ! -f "$src" ]]; then
    echo "error: missing Rust release binary: $src" >&2
    exit 1
  fi
  install -m 0755 "$src" "${PKG_DIR}/bin/${bin}"
done

shopt -s nullglob
pe_dlls=("${CMAKE_BUILD_DIR}/pe_dlls/"*.dll)
if [[ "${#pe_dlls[@]}" -eq 0 ]]; then
  echo "error: no PE32+ shim DLLs found under ${CMAKE_BUILD_DIR}/pe_dlls/" >&2
  exit 1
fi
for dll in "${pe_dlls[@]}"; do
  install -m 0644 "$dll" "${PKG_DIR}/lib/krait/pe-shims/$(basename "$dll")"
done

pe_play_files=("${CMAKE_BUILD_DIR}/pe_play_dlls/"*.dll "${CMAKE_BUILD_DIR}/pe_play_dlls/krait-input-bridge.exe")
pe_play_copied=0
for f in "${pe_play_files[@]}"; do
  if [[ -f "$f" ]]; then
    install -m 0644 "$f" "${PKG_DIR}/lib/krait/pe-play-shims/$(basename "$f")"
    pe_play_copied=$((pe_play_copied + 1))
  fi
done
if [[ "$pe_play_copied" -eq 0 ]]; then
  echo "error: no playtest PE shim files found under ${CMAKE_BUILD_DIR}/pe_play_dlls/" >&2
  exit 1
fi
shopt -u nullglob

gst_so="${CMAKE_BUILD_DIR}/gst_plugins/libgstkraitavdec.so"
if [[ ! -f "$gst_so" ]]; then
  echo "error: missing GStreamer plugin: $gst_so" >&2
  exit 1
fi
install -m 0755 "$gst_so" "${PKG_DIR}/lib/krait/gstreamer-1.0/libgstkraitavdec.so"

install -m 0644 "${REPO_ROOT}/packaging/io.github.krait.Krait.desktop" \
  "${PKG_DIR}/share/applications/io.github.krait.Krait.desktop"
install -m 0644 "${REPO_ROOT}/packaging/io.github.krait.Krait.appdata.xml" \
  "${PKG_DIR}/share/metainfo/io.github.krait.Krait.appdata.xml"
install -m 0644 "${REPO_ROOT}/assets/krait-icon.svg" \
  "${PKG_DIR}/share/icons/hicolor/scalable/apps/krait-icon.svg"
install -m 0644 "${REPO_ROOT}/assets/krait-icon.png" \
  "${PKG_DIR}/share/icons/hicolor/512x512/apps/krait-icon.png"
install -m 0755 "${REPO_ROOT}/scripts/download_game.sh" \
  "${PKG_DIR}/share/krait/scripts/download_game.sh"
install -m 0755 "${REPO_ROOT}/scripts/build_xodus.sh" \
  "${PKG_DIR}/share/krait/scripts/build_xodus.sh"
install -m 0644 "${REPO_ROOT}/LICENSE" "${PKG_DIR}/LICENSE"
install -m 0644 "${REPO_ROOT}/README.md" "${PKG_DIR}/README.md"

cat << 'INSTALL_EOF' > "${PKG_DIR}/install.sh"
#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

BUNDLE_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${HOME}/.local"
UNINSTALL=0

usage() {
  cat << 'EOF'
Usage: ./install.sh [--prefix <dir>] [--uninstall]

Options:
  --prefix <dir>  Installation prefix (default: ~/.local)
  --uninstall     Remove installed Krait binaries, libraries, desktop entry, and icons
  -h, --help      Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --prefix)
      PREFIX="${2:?--prefix requires a directory}"
      shift 2
      ;;
    --prefix=*)
      PREFIX="${1#--prefix=}"
      shift
      ;;
    --uninstall)
      UNINSTALL=1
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

PREFIX="${PREFIX%/}"
if [[ -z "$PREFIX" ]]; then
  echo "error: invalid empty --prefix" >&2
  exit 1
fi
if [[ -d "${PREFIX}/.git" && -f "${PREFIX}/Cargo.toml" ]]; then
  echo "error: refusing to install into a source repository checkout: ${PREFIX}" >&2
  exit 1
fi
mkdir -p "$PREFIX"
PREFIX="$(cd "$PREFIX" && pwd)"

BINS=(krait-run krait-gui krait-inspect krait-play krait-host krait-shader-bake)

if [[ "$UNINSTALL" -eq 1 ]]; then
  for bin in "${BINS[@]}"; do
    rm -f "${PREFIX}/bin/${bin}"
  done
  rm -rf "${PREFIX}/lib/krait" "${PREFIX}/share/krait"
  rm -f "${PREFIX}/share/applications/io.github.krait.Krait.desktop"
  rm -f "${PREFIX}/share/metainfo/io.github.krait.Krait.appdata.xml"
  rm -f "${PREFIX}/share/icons/hicolor/scalable/apps/krait-icon.svg"
  rm -f "${PREFIX}/share/icons/hicolor/512x512/apps/krait-icon.png"
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "${PREFIX}/share/applications" 2>/dev/null || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "${PREFIX}/share/icons/hicolor" 2>/dev/null || true
  fi
  echo "Uninstalled Krait from ${PREFIX} (user saves and profiles were preserved)."
  exit 0
fi

mkdir -p \
  "${PREFIX}/bin" \
  "${PREFIX}/lib/krait/pe-shims" \
  "${PREFIX}/lib/krait/pe-play-shims" \
  "${PREFIX}/lib/krait/gstreamer-1.0" \
  "${PREFIX}/share/applications" \
  "${PREFIX}/share/metainfo" \
  "${PREFIX}/share/icons/hicolor/scalable/apps" \
  "${PREFIX}/share/icons/hicolor/512x512/apps" \
  "${PREFIX}/share/krait/scripts"

for bin in "${BINS[@]}"; do
  install -m 0755 "${BUNDLE_ROOT}/bin/${bin}" "${PREFIX}/bin/${bin}"
done

rm -rf "${PREFIX}/lib/krait/pe-shims" "${PREFIX}/lib/krait/pe-play-shims"
mkdir -p "${PREFIX}/lib/krait/pe-shims" "${PREFIX}/lib/krait/pe-play-shims"
cp -a "${BUNDLE_ROOT}/lib/krait/." "${PREFIX}/lib/krait/"
cp -a "${BUNDLE_ROOT}/share/krait/." "${PREFIX}/share/krait/"
install -m 0644 "${BUNDLE_ROOT}/share/metainfo/io.github.krait.Krait.appdata.xml" \
  "${PREFIX}/share/metainfo/io.github.krait.Krait.appdata.xml"
install -m 0644 "${BUNDLE_ROOT}/share/icons/hicolor/scalable/apps/krait-icon.svg" \
  "${PREFIX}/share/icons/hicolor/scalable/apps/krait-icon.svg"
install -m 0644 "${BUNDLE_ROOT}/share/icons/hicolor/512x512/apps/krait-icon.png" \
  "${PREFIX}/share/icons/hicolor/512x512/apps/krait-icon.png"

desktop_dst="${PREFIX}/share/applications/io.github.krait.Krait.desktop"
if [[ "$PREFIX" == "/usr" || "$PREFIX" == "/usr/local" ]]; then
  install -m 0644 "${BUNDLE_ROOT}/share/applications/io.github.krait.Krait.desktop" "$desktop_dst"
else
  exec_bin="${PREFIX}/bin/krait-gui"
  if [[ "$exec_bin" =~ [[:space:]\"\`\$\\\'\&\|\;\<\>\(\)\*\?\[\#] ]]; then
    # Freedesktop Exec= double-escapes backslashes, quotes, backticks, and dollar signs inside quotes.
    escaped_exec="${exec_bin//\\/\\\\\\\\}"
    escaped_exec="${escaped_exec//\"/\\\\\\\"}"
    escaped_exec="${escaped_exec//\`/\\\\\\\`}"
    escaped_exec="${escaped_exec//\$/\\\\\\\$}"
    escaped_exec="${escaped_exec//%/%%}"
    exec_line="Exec=\"${escaped_exec}\""
  else
    exec_line="Exec=${exec_bin//%/%%}"
  fi
  while IFS= read -r line || [[ -n "$line" ]]; do
    if [[ "$line" == "Exec=krait-gui" ]]; then
      printf '%s\n' "$exec_line"
    else
      printf '%s\n' "$line"
    fi
  done < "${BUNDLE_ROOT}/share/applications/io.github.krait.Krait.desktop" > "$desktop_dst"
  chmod 0644 "$desktop_dst"
fi

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q "${PREFIX}/share/applications" 2>/dev/null || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f "${PREFIX}/share/icons/hicolor" 2>/dev/null || true
fi

echo "Installed Krait to ${PREFIX}."
echo "Run '${PREFIX}/bin/krait-gui' or '${PREFIX}/bin/krait-run --help' to get started."
INSTALL_EOF
chmod 0755 "${PKG_DIR}/install.sh"

mkdir -p "$OUT_DIR"
tar -C "$STAGE_ROOT" -czf "${OUT_DIR}/${TARBALL_NAME}" "$PKG_NAME"
(cd "$OUT_DIR" && sha256sum "$TARBALL_NAME" > "${TARBALL_NAME}.sha256")
echo "Created ${OUT_DIR}/${TARBALL_NAME} (${#pe_dlls[@]} PE32+ shims)"
