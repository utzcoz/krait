#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

INSPECT_BIN="$1"
TEST_EXE="$2"
WORK_DIR="$3"
HOST_CXX="$4"

if [[ ! -x "$INSPECT_BIN" ]]; then
    echo "error: krait-inspect binary not executable: $INSPECT_BIN" >&2
    exit 1
fi

if [[ ! -f "$TEST_EXE" ]]; then
    echo "error: test PE not found: $TEST_EXE" >&2
    exit 1
fi

JSON_OUT="$WORK_DIR/inspect.json"
"$INSPECT_BIN" "$TEST_EXE" --json > "$JSON_OUT"

python3 - "$JSON_OUT" <<'PY'
import json, sys
with open(sys.argv[1], "r", encoding="utf-8") as f:
    data = json.load(f)
assert data["machine"] == "AMD64", f"unexpected machine: {data['machine']}"
assert data["pe32_plus"] is True, "expected PE32+"
assert data["subsystem"] == 14, f"expected subsystem 14, got {data['subsystem']}"
assert data["subsystem_name"] == "IMAGE_SUBSYSTEM_XBOX", f"unexpected subsystem_name: {data['subsystem_name']}"
imports = {d["dll"].lower(): d["symbols"] for d in data["imports"]}
assert "kernelx.dll" in imports, f"missing kernelx.dll in imports: {list(imports)}"
syms = imports["kernelx.dll"]
names = {s["name"] for s in syms if s["kind"] == "named"}
ords = {s["ordinal"] for s in syms if s["kind"] == "ordinal"}
assert names == {"XMemVirtualAlloc", "XMemVirtualFree", "XSystemGetDeviceType", "KraitTestReport"}, f"unexpected names: {names}"
assert ords == {42}, f"unexpected ordinals: {ords}"
print("JSON PE inspection verified successfully.")
PY

DIR_OUT="$("$INSPECT_BIN" "$WORK_DIR")"
grep -q "TitleId: 4B524149" <<< "$DIR_OUT"
grep -q "TargetDeviceFamily=Scarlett" <<< "$DIR_OUT"
echo "Directory manifest inspection verified successfully."

STUB_DIR="$WORK_DIR/generated_stubs"
rm -rf "$STUB_DIR"
"$INSPECT_BIN" "$TEST_EXE" --emit-stubs "$STUB_DIR" > /dev/null
"$HOST_CXX" -std=c++20 -Wall -Wextra -Werror -c "$STUB_DIR/kernelx_stub.cpp" -o "$STUB_DIR/kernelx_stub.o"
echo "Generated stub compilation verified successfully."

MATRIX_FILE="$WORK_DIR/mock_exports.json"
cat > "$MATRIX_FILE" <<'JSON'
{
  "kernelx.dll": ["XMemVirtualAlloc", "XMemVirtualFree", "#42"]
}
JSON
DIFF_OUT="$("$INSPECT_BIN" "$TEST_EXE" --diff-matrix "$MATRIX_FILE")"
grep -q "Summary: 3 implemented, 2 missing" <<< "$DIFF_OUT"
echo "Import matrix diff verified successfully."

if command -v wine >/dev/null 2>&1; then
    WINE_TMP_PFX="$(mktemp -d "${WORK_DIR}/wine_neg_pfx.XXXXXX")"
    trap 'rm -rf "$WINE_TMP_PFX"' EXIT
    if timeout 5 env WINEPREFIX="$WINE_TMP_PFX" WINEDEBUG=-all wine "$TEST_EXE" >/dev/null 2>&1; then
        echo "error: unpatched wine unexpectedly succeeded executing IMAGE_SUBSYSTEM_XBOX PE" >&2
        exit 1
    fi
    rm -rf "$WINE_TMP_PFX"
    echo "Negative unpatched wine rejection verified."
fi
