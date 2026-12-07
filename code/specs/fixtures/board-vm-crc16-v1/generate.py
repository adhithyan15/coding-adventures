#!/usr/bin/env python3
"""Generate/check the complete singleton-byte CRC-16 TFV table.

The expected values come from Python's standard-library binascii implementation,
not from the Board VM crate. The published CRC-16/CCITT-FALSE check value is
asserted independently as a guard on the producer's parameters.
"""
from __future__ import annotations

import argparse
import binascii
import hashlib
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
TABLE = HERE / "crc16-singletons.tfv"


def render() -> bytes:
    if binascii.crc_hqx(b"123456789", 0xFFFF) != 0x29B1:
        raise RuntimeError("Python crc_hqx parameters failed the published check vector")
    lines = [
        "tfv 1",
        "# CRC-16/CCITT-FALSE singleton domain; expected values from binascii.crc_hqx",
    ]
    for value in range(256):
        byte = bytes((value,))
        crc = binascii.crc_hqx(byte, 0xFFFF)
        lines.append(f"byte-{value:02x} R2 Kdata X{byte.hex()} Kcrc I{crc}")
    return ("\n".join(lines) + "\n").encode("ascii")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    expected = render()
    digest = hashlib.sha256(expected).hexdigest()
    if args.check:
        try:
            actual = TABLE.read_bytes()
        except OSError as error:
            print(f"{TABLE.name}: cannot read pinned fixture: {error}", file=sys.stderr)
            return 1
        if actual != expected:
            print(f"{TABLE.name}: drifted from independent generator", file=sys.stderr)
            return 1
        print(f"{TABLE.name}: current (256 rows, sha256 {digest})")
    else:
        TABLE.write_bytes(expected)
        print(f"{TABLE.name}: wrote 256 rows (sha256 {digest})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
