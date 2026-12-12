#!/usr/bin/env python3
"""Protect point-result validation and LevelDB terminal-hit ordering."""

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
    with tempfile.TemporaryDirectory(prefix="leveldb-version-point-mutant-") as temporary:
        root = Path(temporary)
        mutant = root / "point.go"
        overlay = root / "overlay.json"
        mutant.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutant)}}), encoding="utf-8")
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
    "deletion-is-terminal-and-masks-older-files",
    "if point.Kind != storageleveldbtablepoint.Missing {",
    "if point.Kind == storageleveldbtablepoint.Value {",
    "TestLookupVisitsLevelZeroNewestFirstAndStopsOnValueOrDeletion",
    "newest L0 tombstone=",
)
mutation(
    "reject-missing-result-with-payload-or-sequence",
    "if point.Sequence != 0 || point.Value != nil {",
    "if false && (point.Sequence != 0 || point.Value != nil) {",
    "TestLookupRefusalPrecedenceAndCallbackResultValidation",
    "calls=3",
)
mutation(
    "reject-hit-newer-than-snapshot",
    "case storageleveldbtablepoint.Value:\n\t\tif point.Sequence > snapshot {",
    "case storageleveldbtablepoint.Value:\n\t\tif false && point.Sequence > snapshot {",
    "TestLookupRefusalPrecedenceAndCallbackResultValidation",
    "want LevelDB version point: callback result exceeds snapshot",
)
