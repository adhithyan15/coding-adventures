#!/usr/bin/env python3
"""Use Go overlays to verify the table-index wire decisions."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "table_index.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-table-index-mutant-") as temporary:
        directory = Path(temporary)
        mutated_source = directory / "table_index.go"
        overlay = directory / "overlay.json"
        mutated_source.write_text(original.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated_source)}}), encoding="utf-8")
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
            raise SystemExit(f"{name}: focused witness did not detect the mutant")
        print(f"PASS {name}")


run_mutation(
    "drop-handle-value",
	"builder.Add(storagesstrestartblock.Entry{Key: entry.Key, Value: value})",
	"builder.Add(storagesstrestartblock.Entry{Key: entry.Key, Value: value[:0]})",
    "TestEncodePreservesOpaqueOrderAndEveryRestart",
    "decode handle",
)
run_mutation(
    "omit-per-entry-restart",
    "NewBuilder(1)",
    "NewBuilder(2)",
    "TestEncodePreservesOpaqueOrderAndEveryRestart",
    "restart count does not equal entry count",
)

run_mutation(
    "accept-restart-spacing",
    "if restartCount != entryCount {",
    "if restartCount == 0 {",
    "TestDecodeRejectsRestartMismatchBeforeWalkingEntries",
    "mismatched restart count",
)
run_mutation(
    "accept-trailing-handle-bytes",
    "if consumed != len(decoded.Value) {",
    "if consumed != len(decoded.Value) && false {",
    "TestDecodeRequiresExactlyOneCanonicalHandle",
    "trailing",
)
