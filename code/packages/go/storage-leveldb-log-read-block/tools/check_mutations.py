#!/usr/bin/env python3
"""Check nil-reader precedence and one-block request bounds via overlays."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "read.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="log-read-block-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "read.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8"
        )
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


mutation(
    "preserve-nil-reader-before-size",
    "if reader == nil {",
    "if false && reader == nil {",
    "TestOpenPreflightOrderAndExactEOF",
    "nil precedence=",
)
mutation(
    "cap-read-to-one-physical-block",
    "if readLength > int64(storageleveldblogfragment.BlockBytes) {",
    "if false && readLength > int64(storageleveldblogfragment.BlockBytes) {",
    "TestOpenReadsOneByteFullBlockAndLateShortBlock",
    "caps-multi-block-file",
)

mutation(
    "replay-opener-selects-replay-cursor",
    "return open(reader, fileSize, blockStart, storageleveldblogblockcursor.NewForReplay)",
    "return open(reader, fileSize, blockStart, storageleveldblogblockcursor.New)",
    "TestOpenForReplayKeepsRawTypeAndContinuesThroughOneCheckedRead",
    "raw frame=",
)

mutation(
    "strict-opener-retains-strict-cursor",
    "return open(reader, fileSize, blockStart, storageleveldblogblockcursor.New)",
    "return open(reader, fileSize, blockStart, storageleveldblogblockcursor.NewForReplay)",
    "TestOpenForReplayKeepsRawTypeAndContinuesThroughOneCheckedRead",
    "strict raw frame=",
)
