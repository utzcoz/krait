#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

KRAIT_RUN="$1"
KRAIT_HOST="$2"
TEST_EXE="$3"
MANIFEST="$4"

TMP_ROOT="$(mktemp -d -t krait_exec_test.XXXXXX)"
cleanup() {
    if [[ -d "$TMP_ROOT/ro_game" ]]; then
        chmod -R u+w "$TMP_ROOT/ro_game" || true
    fi
    rm -rf "$TMP_ROOT"
}
trap cleanup EXIT

RO_DIR="$TMP_ROOT/ro_game"
DATA_DIR="$TMP_ROOT/data"
STEAM_DIR="$TMP_ROOT/steam"

mkdir -p "$RO_DIR"
cp "$TEST_EXE" "$RO_DIR/subsystem_xbox_test.exe"
cp "$MANIFEST" "$RO_DIR/MicrosoftGame.config"
chmod -R a-w "$RO_DIR"

HASH_BEFORE="$(cd "$RO_DIR" && sha256sum MicrosoftGame.config subsystem_xbox_test.exe)"

"$KRAIT_RUN" "$RO_DIR" \
    --runtime=native \
    --profile=series-x \
    --host-bin "$KRAIT_HOST" \
    --data-dir "$DATA_DIR" \
    --overlay=symlink

"$KRAIT_RUN" "$RO_DIR" \
    --runtime=native \
    --profile=series-s \
    --host-bin "$KRAIT_HOST" \
    --data-dir "$DATA_DIR" \
    --overlay=symlink

HASH_AFTER="$(cd "$RO_DIR" && sha256sum MicrosoftGame.config subsystem_xbox_test.exe)"
if [[ "$HASH_BEFORE" != "$HASH_AFTER" ]]; then
    echo "error: read-only source game directory was mutated" >&2
    exit 1
fi

for link in g: t: d:; do
    test -L "$DATA_DIR/prefixes/4B524149/dosdevices/$link"
done
test -f "$DATA_DIR/logs/4B524149/unimplemented_imports.json"

"$KRAIT_RUN" install-steam-tool --dest "$STEAM_DIR" >/dev/null
grep -q "Proton-Krait" "$STEAM_DIR/Proton-Krait/compatibilitytool.vdf"
test -f "$STEAM_DIR/Proton-Krait/toolmanifest.vdf"
test -x "$STEAM_DIR/Proton-Krait/proton-krait"

echo "Live IMAGE_SUBSYSTEM_XBOX execution and launcher isolation verified."
