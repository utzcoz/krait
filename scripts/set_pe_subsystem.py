#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Set the PE optional header Subsystem field and update checksum when non-zero."""

import struct
import sys
from pathlib import Path


def compute_pe_checksum(data: bytearray, checksum_offset: int) -> int:
    total = 0
    length = len(data)
    limit = length & ~1
    for off in range(0, limit, 2):
        if off == checksum_offset or off == checksum_offset + 2:
            continue
        word = struct.unpack_from("<H", data, off)[0]
        total += word
        total = (total & 0xFFFF) + (total >> 16)
    if length & 1:
        total += data[length - 1]
        total = (total & 0xFFFF) + (total >> 16)
    total = (total & 0xFFFF) + (total >> 16)
    return (total + length) & 0xFFFFFFFF


def patch_subsystem(path: Path, subsystem: int) -> None:
    if not (0 <= subsystem <= 0xFFFF):
        raise ValueError(f"subsystem out of uint16 range: {subsystem}")

    data = bytearray(path.read_bytes())
    if len(data) < 64 or data[0:2] != b"MZ":
        raise ValueError(f"{path}: missing MZ DOS signature")

    pe_off = struct.unpack_from("<I", data, 0x3C)[0]
    if pe_off + 24 + 70 > len(data) or data[pe_off : pe_off + 4] != b"PE\0\0":
        raise ValueError(f"{path}: invalid PE signature or truncated header")

    opt_off = pe_off + 24
    magic = struct.unpack_from("<H", data, opt_off)[0]
    if magic not in (0x010B, 0x020B):
        raise ValueError(f"{path}: unsupported PE optional header magic 0x{magic:04x}")

    checksum_off = opt_off + 64
    subsystem_off = opt_off + 68
    existing_checksum = struct.unpack_from("<I", data, checksum_off)[0]
    struct.pack_into("<H", data, subsystem_off, subsystem)

    if existing_checksum != 0:
        new_checksum = compute_pe_checksum(data, checksum_off)
        struct.pack_into("<I", data, checksum_off, new_checksum)

    path.write_bytes(data)


def main() -> int:
    if len(sys.argv) != 3:
        print(f"Usage: {sys.argv[0]} <pe_file> <subsystem_int>", file=sys.stderr)
        return 1
    patch_subsystem(Path(sys.argv[1]), int(sys.argv[2], 0))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
