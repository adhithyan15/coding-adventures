#!/usr/bin/env python3
"""Check the pinned fragment vectors and exact block-end acceptance."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "fragment.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-fragment-mutant-") as temporary:
        directory = Path(temporary)
        mutated = directory / "fragment.go"
        overlay = directory / "overlay.json"
        mutated.write_text(original.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


run_mutation(
    "omit-type-from-encode-checksum",
    "storagecrc32c.Checksum(frame[6:])",
    "storagecrc32c.Checksum(frame[HeaderBytes:])",
    "TestPinnedLevelDBPhysicalVectors",
    "Encode(",
)
run_mutation(
    "reject-exact-header-at-block-end",
    "offset <= BlockBytes-HeaderBytes",
    "offset < BlockBytes-HeaderBytes",
    "TestEncodeBlockBoundaries",
    "seven-byte remainder Encode",
)

run_mutation(
    "raw-frame-checksum-before-type-classification",
    "if requireKnownType && !validType(typ) {",
    "if !validType(typ) {",
    "TestDecodeFrameChecksUnknownRawChecksumBeforeStrictTypeError",
    "raw bad checksum=",
)
run_mutation(
    "strict-type-refusal-before-checksum",
    "if requireKnownType && !validType(typ) {",
    "if requireKnownType && false && !validType(typ) {",
    "TestDecodeFrameChecksUnknownRawChecksumBeforeStrictTypeError",
    "strict bad checksum=",
)
