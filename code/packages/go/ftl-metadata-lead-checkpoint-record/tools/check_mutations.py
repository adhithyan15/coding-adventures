#!/usr/bin/env python3
"""Run the named FTLC v2 checksum and watermark controls."""

from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "lead_checkpoint.go"
GO = os.environ.get("GO", "go")
CRC_ANCHOR = "if binary.LittleEndian.Uint32(frame[checksumAt:]) != crc32.Checksum(frame[:checksumAt], castagnoli) {"
WATERMARK_ANCHOR = "if ownerAtWatermark(owners, record.Last.Sequence) {"


def run(name: str, test_name: str, expected_pass: bool, marker: str) -> None:
    result = subprocess.run(
        [GO, "test", "-v", "-count=1", "-run", f"^{test_name}$", "./..."],
        check=False,
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        env={
            **os.environ,
            "GOWORK": "off",
            "GOTOOLCHAIN": "local",
            "GOPROXY": "off",
            "GOFLAGS": "-p=1",
        },
    )
    passed = result.returncode == 0 and f"--- PASS: {test_name}" in result.stdout
    failed = result.returncode != 0 and f"--- FAIL: {test_name}" in result.stdout and marker in result.stdout
    if (expected_pass and not passed) or (not expected_pass and not failed):
        print(f"{name}: unexpected result\n{result.stdout}", file=sys.stderr)
        raise SystemExit(1)
    print(f"{name}: {'PASS' if expected_pass else 'EXPECTED-FAIL'} ({test_name})")


def main() -> None:
    original = SOURCE.read_bytes()
    source_hash = hashlib.sha256(original).hexdigest()
    try:
        run("clean outer checksum", "TestNamedOuterChecksumControl", True, "")
        mutated = original.replace(CRC_ANCHOR.encode(), b"if false && binary.LittleEndian.Uint32(frame[checksumAt:]) != crc32.Checksum(frame[:checksumAt], castagnoli) {")
        if mutated == original:
            raise SystemExit("outer checksum mutation anchor missing")
        SOURCE.write_bytes(mutated)
        run("outer checksum bypass mutant", "TestNamedOuterChecksumControl", False, "outer checksum must be checked before contents")
        SOURCE.write_bytes(original)

        run("clean terminal watermark", "TestNamedOwnerWatermarkControl", True, "")
        mutated = original.replace(WATERMARK_ANCHOR.encode(), b"if false {", 1)
        if mutated == original:
            raise SystemExit("watermark mutation anchor missing")
        SOURCE.write_bytes(mutated)
        run("equal watermark owner mutant", "TestNamedOwnerWatermarkControl", False, "owner at terminal watermark must refuse")
    finally:
        SOURCE.write_bytes(original)
    restored = hashlib.sha256(SOURCE.read_bytes()).hexdigest()
    if restored != source_hash:
        raise SystemExit("production source was not restored byte-for-byte")
    print(f"production-sha256={source_hash}")


if __name__ == "__main__":
    main()
