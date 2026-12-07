#!/usr/bin/env python3
"""Protect source precedence and checked table fallback using overlays."""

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
    if source.count(old) < 1:
        raise SystemExit(f"{name}: source anchor is missing")
    with tempfile.TemporaryDirectory(prefix="leveldb-recovered-point-mutant-") as temporary:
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
    "wal-source-retains-exact-winning-log",
    "Source: SourceWAL, FileNumber: wal.LogNumber,",
    "Source: SourceTable, FileNumber: wal.LogNumber,",
    "^TestLookupWALValueAndDeletionShortCircuitTable$",
    "Source:2",
)
mutation(
    "complete-wal-miss-reaches-table-traversal",
    "// Only a complete WAL miss falls through to manifest file candidates.",
    "return Result{}, nil",
    "^TestLookupFallsBackToTableOnlyAfterCompleteWALMiss$",
    "table fallback",
)
mutation(
    "active-fold-retains-older-wal-winner",
    "wal = storageleveldbwalpoint.Choose(wal, active)",
    "wal = active",
    "^TestLookupWithActiveFoldsOlderAndActiveCandidates$",
    "older WAL winner",
)
