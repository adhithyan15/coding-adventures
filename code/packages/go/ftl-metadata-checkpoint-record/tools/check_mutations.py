#!/usr/bin/env python3
"""Run clean, named controls for FTLC checksum and publication-owner admission."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "checkpoint.go"
GO = os.environ.get("GO", "go")
CHECKSUM_OLD = "if binary.LittleEndian.Uint32(frame[checksumAt:]) != crc32.Checksum(frame[:checksumAt], castagnoli) {"
PUBLISH_OLD = "if owner.Physical != last.Mapping.Physical || owner.PublicationSequence != sequence || owner.CompletedErases != last.Mapping.CompletedErases {"
OPTIONAL_FRAME_OLD = "if hasLast {\n\t\tdeclared += ftlmappingrecord.FrameSize\n\t}"
MAX_WIDTH_OLD = "if declared > MaxFrameSize {"


def run(name: str, pattern: str, expected_pass: bool, marker: str) -> None:
    result = subprocess.run(
        [GO, "test", "-v", "-count=1", "-run", f"^{pattern}$", "./..."],
        check=False, cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        env={**os.environ, "GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=1"},
    )
    passed = result.returncode == 0 and f"--- PASS: {pattern}" in result.stdout
    failed = result.returncode != 0 and f"--- FAIL: {pattern}" in result.stdout and marker in result.stdout
    if (expected_pass and not passed) or (not expected_pass and not failed):
        print(f"{name}: unexpected result\n{result.stdout}", file=sys.stderr)
        raise SystemExit(1)
    print(f"{name}: {'PASS' if expected_pass else 'EXPECTED-FAIL'} ({pattern})")


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    try:
        run("clean-checksum-control", "TestDecodePrecedenceAndZeroResults", True, "")
        mutated = original.replace(CHECKSUM_OLD.encode(), b"if binary.LittleEndian.Uint32(frame[checksumAt:]) != crc32.Checksum(frame[:checksumAt], castagnoli) && false {")
        if mutated == original:
            raise SystemExit("checksum mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("outer-crc-bypass-mutant", "TestDecodePrecedenceAndZeroResults", False, "checksum_before_geometry")
        SOURCE.write_bytes(original)

        run("clean-publication-control", "TestRecomputedChecksumStillChecksGeometryAndConsistency", True, "")
        mutated = original.replace(PUBLISH_OLD.encode(), b"if owner.Physical != last.Mapping.Physical && false {")
        if mutated == original:
            raise SystemExit("publication mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("publication-consistency-mutant", "TestRecomputedChecksumStillChecksGeometryAndConsistency", False, "publish mismatch")
        SOURCE.write_bytes(original)

        run("clean-optional-frame-control", "TestDeclaredLengthAccountsForOptionalFrame", True, "")
        mutated = original.replace(OPTIONAL_FRAME_OLD.encode(), b"if false && hasLast {\n\t\tdeclared += ftlmappingrecord.FrameSize\n\t}")
        if mutated == original:
            raise SystemExit("optional-frame mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("optional-frame-omitted-mutant", "TestDeclaredLengthAccountsForOptionalFrame", False, "optional frame length")
        SOURCE.write_bytes(original)

        run("clean-maximum-width-control", "TestDeclaredLengthRejectsWidthAboveMaximum", True, "")
        mutated = original.replace(MAX_WIDTH_OLD.encode(), b"if false && declared > MaxFrameSize {")
        if mutated == original:
            raise SystemExit("maximum-width mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("oversized-declared-width-mutant", "TestDeclaredLengthRejectsWidthAboveMaximum", False, "oversized declared width")
    finally:
        SOURCE.write_bytes(original)
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("runtime source was not restored byte-for-byte")
    print(f"production-sha256={digest}")


if __name__ == "__main__":
    main()
