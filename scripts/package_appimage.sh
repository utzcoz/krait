#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${REPO_ROOT}/dist"
CMAKE_BUILD_DIR="${REPO_ROOT}/build-release"
SKIP_BUILD=0
WITH_X11=0
VERSION=""
APPIMAGETOOL_BIN="${APPIMAGETOOL:-}"
FETCH_APPIMAGETOOL=0

APPIMAGETOOL_VERSION="1.9.1"
APPIMAGETOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
APPIMAGETOOL_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"

usage() {
  cat << 'EOF'
Usage: scripts/package_appimage.sh [options]

Options:
  --version <ver>          Package version string (defaults to launcher/Cargo.toml version)
  --out-dir <dir>          Output directory for AppImage and .sha256 (default: dist)
  --cmake-build-dir <dir>  CMake release build directory (default: build-release)
  --with-x11               Build krait-gui with X11 support in addition to Wayland
  --skip-build             Reuse existing target/release and CMake release build artifacts
  --appimagetool <path>    Path to appimagetool binary (or set APPIMAGETOOL env var)
  --fetch-appimagetool     Download and SHA-256 verify pinned appimagetool if missing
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
    --appimagetool)
      APPIMAGETOOL_BIN="${2:?--appimagetool requires a path}"
      shift 2
      ;;
    --appimagetool=*)
      APPIMAGETOOL_BIN="${1#--appimagetool=}"
      shift
      ;;
    --fetch-appimagetool)
      FETCH_APPIMAGETOOL=1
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

resolve_appimagetool() {
  if [[ -n "$APPIMAGETOOL_BIN" ]]; then
    if [[ ! -x "$APPIMAGETOOL_BIN" ]]; then
      echo "error: appimagetool path is not executable: ${APPIMAGETOOL_BIN}" >&2
      exit 1
    fi
    return 0
  fi

  if command -v appimagetool >/dev/null 2>&1; then
    APPIMAGETOOL_BIN="$(command -v appimagetool)"
    return 0
  fi
  if command -v appimagetool-x86_64.AppImage >/dev/null 2>&1; then
    APPIMAGETOOL_BIN="$(command -v appimagetool-x86_64.AppImage)"
    return 0
  fi

  local cache_dir="${XDG_CACHE_HOME:-${HOME}/.cache}/krait/tools"
  local cached="${cache_dir}/appimagetool-${APPIMAGETOOL_VERSION}-x86_64.AppImage"
  if [[ -x "$cached" ]]; then
    local actual_sha
    actual_sha="$(sha256sum "$cached" | awk '{print $1}')"
    if [[ "$actual_sha" == "$APPIMAGETOOL_SHA256" ]]; then
      APPIMAGETOOL_BIN="$cached"
      return 0
    fi
    echo "warning: cached appimagetool checksum mismatch; re-fetching" >&2
    rm -f "$cached"
  fi

  if [[ "$FETCH_APPIMAGETOOL" -ne 1 ]]; then
    echo "error: appimagetool not found; install it, pass --appimagetool <path>, or pass --fetch-appimagetool" >&2
    exit 1
  fi

  if ! command -v curl >/dev/null 2>&1; then
    echo "error: curl is required for --fetch-appimagetool" >&2
    exit 1
  fi

  mkdir -p "$cache_dir"
  local tmp_tool="${cached}.tmp.$$"
  trap 'rm -f "$tmp_tool"' RETURN
  echo "Downloading appimagetool ${APPIMAGETOOL_VERSION}..."
  curl -fsSL "$APPIMAGETOOL_URL" -o "$tmp_tool"
  local dl_sha
  dl_sha="$(sha256sum "$tmp_tool" | awk '{print $1}')"
  if [[ "$dl_sha" != "$APPIMAGETOOL_SHA256" ]]; then
    echo "error: appimagetool SHA-256 mismatch (expected ${APPIMAGETOOL_SHA256}, got ${dl_sha})" >&2
    rm -f "$tmp_tool"
    exit 1
  fi
  chmod 0755 "$tmp_tool"
  mv "$tmp_tool" "$cached"
  APPIMAGETOOL_BIN="$cached"
}

resolve_appimagetool

APPIMAGE_NAME="Krait-${VERSION}-x86_64.AppImage"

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

STAGE_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/krait-appimage.XXXXXX")"
trap 'rm -rf "$STAGE_ROOT"' EXIT
APPDIR="${STAGE_ROOT}/Krait.AppDir"

mkdir -p \
  "${APPDIR}/usr/bin" \
  "${APPDIR}/usr/lib/krait/pe-shims" \
  "${APPDIR}/usr/lib/krait/pe-play-shims" \
  "${APPDIR}/usr/lib/krait/gstreamer-1.0" \
  "${APPDIR}/usr/share/applications" \
  "${APPDIR}/usr/share/metainfo" \
  "${APPDIR}/usr/share/icons/hicolor/scalable/apps" \
  "${APPDIR}/usr/share/icons/hicolor/512x512/apps" \
  "${APPDIR}/usr/share/krait/scripts"

for bin in krait-gui krait-run krait-inspect krait-play krait-host krait-shader-bake; do
  src="${REPO_ROOT}/target/release/${bin}"
  if [[ ! -f "$src" ]]; then
    echo "error: missing Rust release binary: $src" >&2
    exit 1
  fi
  install -m 0755 "$src" "${APPDIR}/usr/bin/${bin}"
done

shopt -s nullglob
pe_dlls=("${CMAKE_BUILD_DIR}/pe_dlls/"*.dll)
if [[ "${#pe_dlls[@]}" -eq 0 ]]; then
  echo "error: no PE32+ shim DLLs found under ${CMAKE_BUILD_DIR}/pe_dlls/" >&2
  exit 1
fi
for dll in "${pe_dlls[@]}"; do
  install -m 0644 "$dll" "${APPDIR}/usr/lib/krait/pe-shims/$(basename "$dll")"
done

pe_play_files=("${CMAKE_BUILD_DIR}/pe_play_dlls/"*.dll "${CMAKE_BUILD_DIR}/pe_play_dlls/krait-input-bridge.exe")
pe_play_copied=0
for f in "${pe_play_files[@]}"; do
  if [[ -f "$f" ]]; then
    install -m 0644 "$f" "${APPDIR}/usr/lib/krait/pe-play-shims/$(basename "$f")"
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
install -m 0755 "$gst_so" "${APPDIR}/usr/lib/krait/gstreamer-1.0/libgstkraitavdec.so"

install -m 0644 "${REPO_ROOT}/packaging/io.github.krait.Krait.desktop" \
  "${APPDIR}/usr/share/applications/io.github.krait.Krait.desktop"
install -m 0644 "${REPO_ROOT}/packaging/io.github.krait.Krait.appdata.xml" \
  "${APPDIR}/usr/share/metainfo/io.github.krait.Krait.appdata.xml"
install -m 0644 "${REPO_ROOT}/assets/krait-icon.svg" \
  "${APPDIR}/usr/share/icons/hicolor/scalable/apps/krait-icon.svg"
install -m 0644 "${REPO_ROOT}/assets/krait-icon.png" \
  "${APPDIR}/usr/share/icons/hicolor/512x512/apps/krait-icon.png"
install -m 0755 "${REPO_ROOT}/scripts/download_game.sh" \
  "${APPDIR}/usr/share/krait/scripts/download_game.sh"
install -m 0755 "${REPO_ROOT}/scripts/build_xodus.sh" \
  "${APPDIR}/usr/share/krait/scripts/build_xodus.sh"
install -m 0644 "${REPO_ROOT}/LICENSE" "${APPDIR}/usr/share/krait/LICENSE"
install -m 0644 "${REPO_ROOT}/README.md" "${APPDIR}/usr/share/krait/README.md"

install -m 0644 "${REPO_ROOT}/packaging/io.github.krait.Krait.desktop" \
  "${APPDIR}/io.github.krait.Krait.desktop"
install -m 0644 "${REPO_ROOT}/assets/krait-icon.png" "${APPDIR}/krait-icon.png"
install -m 0644 "${REPO_ROOT}/assets/krait-icon.svg" "${APPDIR}/krait-icon.svg"
ln -sfn krait-icon.png "${APPDIR}/.DirIcon"

cat << 'APPRUN_EOF' > "${APPDIR}/AppRun"
#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

HERE="$(dirname "$(readlink -f "${0}")")"
export PATH="${HERE}/usr/bin:${PATH}"
export KRAIT_GUI_SKIP_DESKTOP_INSTALL="${KRAIT_GUI_SKIP_DESKTOP_INSTALL:-1}"

is_bundled_bin() {
  case "$1" in
    krait-gui|krait-run|krait-inspect|krait-play|krait-host|krait-shader-bake)
      return 0
      ;;
    *)
      return 1
      ;;
  esac
}

invoked_name="$(basename "${ARGV0:-$0}")"
if is_bundled_bin "$invoked_name"; then
  exec "${HERE}/usr/bin/${invoked_name}" "$@"
fi

if [[ $# -ge 1 ]]; then
  if is_bundled_bin "$1"; then
    cmd="$1"
    shift
    exec "${HERE}/usr/bin/${cmd}" "$@"
  fi
  case "$1" in
    --steam-compat)
      exec "${HERE}/usr/bin/krait-run" "$@"
      ;;
    --help|-h)
      cat << 'USAGE_EOF'
Usage: Krait-<version>-x86_64.AppImage [tool] [args...]

Runs krait-gui when invoked without a tool name.
Available tools:
  krait-gui          Launch the desktop GUI (default)
  krait-run          Launch titles, manage overlays, sync saves, and install runners
  krait-inspect      Inspect PE images, manifests, and packages
  krait-play         Gameplay automation CLI and daemon
  krait-host         Experimental native testbed host
  krait-shader-bake  Offline shader cache compiler

Examples:
  ./Krait-0.1.0-x86_64.AppImage
  ./Krait-0.1.0-x86_64.AppImage krait-run --help
  ./Krait-0.1.0-x86_64.AppImage krait-inspect --help
USAGE_EOF
      exit 0
      ;;
  esac
fi

exec "${HERE}/usr/bin/krait-gui" "$@"
APPRUN_EOF
chmod 0755 "${APPDIR}/AppRun"

if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "${APPDIR}/io.github.krait.Krait.desktop"
fi
if command -v appstreamcli >/dev/null 2>&1; then
  appstreamcli validate --no-net "${APPDIR}/usr/share/metainfo/io.github.krait.Krait.appdata.xml"
fi

mkdir -p "$OUT_DIR"
OUT_APPIMAGE="${OUT_DIR}/${APPIMAGE_NAME}"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$APPIMAGETOOL_BIN" --no-appstream "$APPDIR" "$OUT_APPIMAGE"
chmod 0755 "$OUT_APPIMAGE"
(cd "$OUT_DIR" && sha256sum "$APPIMAGE_NAME" > "${APPIMAGE_NAME}.sha256")
echo "Created ${OUT_APPIMAGE} (${#pe_dlls[@]} PE32+ shims)"
