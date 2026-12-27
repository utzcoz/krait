#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
import struct
import sys
from pathlib import Path


def main() -> int:
    if len(sys.argv) != 4:
        print("Usage: bin_to_header.py <input.spv> <output.hpp> <symbol_name>", file=sys.stderr)
        return 1
    src = Path(sys.argv[1])
    dst = Path(sys.argv[2])
    sym = sys.argv[3]
    data = src.read_bytes()
    if len(data) == 0 or (len(data) % 4) != 0:
        print(f"error: invalid SPIR-V byte length {len(data)} in {src}", file=sys.stderr)
        return 1
    words = struct.unpack(f"<{len(data) // 4}I", data)
    guard = f"KRAIT_GEN_{sym.upper()}_HPP"
    lines = [
        "// SPDX-License-Identifier: GPL-3.0-only",
        f"#ifndef {guard}",
        f"#define {guard}",
        "",
        "#include <cstdint>",
        "",
        "namespace krait {",
        f"constexpr uint32_t {sym}[] = {{",
    ]
    for i in range(0, len(words), 8):
        chunk = ", ".join(f"0x{w:08x}u" for w in words[i : i + 8])
        lines.append(f"    {chunk},")
    lines.extend([
        "};",
        "} // namespace krait",
        "",
        f"#endif // {guard}",
        "",
    ])
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_text("\n".join(lines), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
