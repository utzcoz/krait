#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Set the PE optional header Subsystem field and update checksum when non-zero."""

import os
import struct
import sys
import tempfile
from pathlib import Path


def compute_pe_checksum(data: bytearray, checksum_offset: int) -> int:
    buf = bytearray(data)
    buf[checksum_offset : checksum_offset + 4] = b"\x00\x00\x00\x00"
    total = 0
    length = len(buf)
    limit = length & ~1
    for off in range(0, limit, 2):
        total += buf[off] | (buf[off + 1] << 8)
        total = (total & 0xFFFF) + (total >> 16)
    if length & 1:
        total += buf[length - 1]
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
    if pe_off + 24 > len(data) or data[pe_off : pe_off + 4] != b"PE\0\0":
        raise ValueError(f"{path}: invalid PE signature or truncated header")

    size_of_opt_header = struct.unpack_from("<H", data, pe_off + 4 + 16)[0]
    opt_off = pe_off + 24
    if size_of_opt_header < 70 or opt_off + size_of_opt_header > len(data):
        raise ValueError(
            f"{path}: invalid or truncated PE optional header ({size_of_opt_header} bytes)"
        )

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

    fd, tmp_name = tempfile.mkstemp(dir=str(path.parent), prefix=f".{path.name}.", suffix=".tmp")
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data)
        os.replace(tmp_name, path)
    except BaseException:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise


def main() -> int:
    if len(sys.argv) != 3:
        print(f"Usage: {sys.argv[0]} <pe_file> <subsystem_int>", file=sys.stderr)
        return 1
    patch_subsystem(Path(sys.argv[1]), int(sys.argv[2], 0))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
