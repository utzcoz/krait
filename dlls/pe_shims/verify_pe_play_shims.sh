#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail

INSPECT_BIN="$1"
PE_PLAY_DIR="$2"

for spec in \
    "xinput1_4.dll:XInputGetState:XInputSetState:XInputGetCapabilities:XInputEnable:XInputGetBatteryInformation:XInputGetKeystroke:XInputGetAudioDeviceIds:XInputGetStateEx:XInputGetCapabilitiesEx" \
    "xinput1_3.dll:XInputGetState:XInputSetState:XInputGetCapabilities:XInputEnable:XInputGetDSoundAudioDeviceGuids:XInputGetBatteryInformation:XInputGetKeystroke:XInputGetStateEx" \
    "xinput9_1_0.dll:XInputGetCapabilities:XInputGetDSoundAudioDeviceGuids:XInputSetState:XInputGetState"; do
    IFS=':' read -r dll_name syms <<< "$spec"
    dll_path="${PE_PLAY_DIR}/${dll_name}"
    if [[ ! -f "$dll_path" ]]; then
        echo "error: missing playtest PE shim: $dll_path" >&2
        exit 1
    fi
    json="$("$INSPECT_BIN" "$dll_path" --json)"
    python3 - "$dll_name" "$json" "$syms" <<'PY'
import json, sys

dll_name = sys.argv[1]
data = json.loads(sys.argv[2])
required = sys.argv[3].split(":")

assert data["pe32_plus"] is True, f"{dll_name}: expected PE32+"
assert data["machine_id"] == 0x8664, f"{dll_name}: expected AMD64"

imports = {d["dll"].lower() for d in data["imports"]}
assert imports <= {"kernel32.dll"}, f"{dll_name}: unexpected imports {imports}"

exports = {e["name"] for e in data["exports"] if e["name"]}
for sym in required:
    assert sym in exports, f"{dll_name}: missing export {sym}"

print(f"Verified {dll_name}: PE32+ AMD64, {len(exports)} exports, imports={sorted(imports)}")
PY
done

wgi_path="${PE_PLAY_DIR}/windows.gaming.input.dll"
if [[ ! -f "$wgi_path" ]]; then
    echo "error: missing playtest WGI PE shim: $wgi_path" >&2
    exit 1
fi
json="$("$INSPECT_BIN" "$wgi_path" --json)"
python3 - "$json" <<'PY'
import json, sys
data = json.loads(sys.argv[1])
assert data["pe32_plus"] is True, "windows.gaming.input.dll: expected PE32+"
assert data["machine_id"] == 0x8664, "windows.gaming.input.dll: expected AMD64"
imports = {d["dll"].lower() for d in data["imports"]}
assert imports <= {"kernel32.dll", "combase.dll"}, f"unexpected imports: {imports}"
exports = {e["name"] for e in data["exports"] if e["name"]}
for sym in ("DllCanUnloadNow", "DllGetActivationFactory", "DllGetClassObject"):
    assert sym in exports, f"windows.gaming.input.dll: missing export {sym}"
print(f"Verified windows.gaming.input.dll: PE32+ AMD64, {len(exports)} exports, imports={sorted(imports)}")
PY

bridge_path="${PE_PLAY_DIR}/krait-input-bridge.exe"
if [[ ! -f "$bridge_path" ]]; then
    echo "error: missing playtest bridge executable: $bridge_path" >&2
    exit 1
fi
json="$("$INSPECT_BIN" "$bridge_path" --json)"
python3 - "$json" <<'PY'
import json, sys
data = json.loads(sys.argv[1])
assert data["pe32_plus"] is True, "krait-input-bridge.exe: expected PE32+"
assert data["machine_id"] == 0x8664, "krait-input-bridge.exe: expected AMD64"
imports = {d["dll"].lower() for d in data["imports"]}
assert imports <= {"kernel32.dll", "user32.dll"}, f"unexpected imports: {imports}"
print(f"Verified krait-input-bridge.exe: PE32+ AMD64, imports={sorted(imports)}")
PY
