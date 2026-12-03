#!/usr/bin/env python3
"""Protect WAL point ordering and same-sequence kind precedence by overlay."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "point.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-wal-point-mutant-") as temporary:
        root = Path(temporary)
        mutant = root / "point.go"
        overlay = root / "overlay.json"
        mutant.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutant)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", test, "."],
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
    "same-sequence-value-over-deletion",
    "if candidate == storagelsmversionedmemtable.ReadValue && selected == storagelsmversionedmemtable.ReadDeleted {\n\t\treturn true\n\t}",
    "if false {\n\t\treturn true\n\t}",
    "^TestLookupFoldsRunsBySequenceKindAndLog/same-sequence$",
	"want kind=1 seq=5 log=12",
)
mutation(
    "strictly-increasing-positive-log-order",
    "if number == 0 || (index > 0 && number <= runs[index-1].Log.Number) {",
    "if number == 1 || (index > 0 && number <= runs[index-1].Log.Number) {",
    "^TestLookupValidatesOrderBeforeKeyAndSnapshot$",
    "zero log",
)
