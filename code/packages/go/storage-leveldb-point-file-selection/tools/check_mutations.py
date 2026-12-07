#!/usr/bin/env python3
"""Exercise point-file ordering and binary-search boundary mutations."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "selection.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-point-select-mutant-") as temporary:
        root = Path(temporary)
        mutant = root / "selection.go"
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
    "level-zero-newest-first",
    "if left.Number > right.Number {",
    "if left.Number < right.Number {",
    "TestSelectLevelZeroNewestFirstThenHigherLevels",
    "L0 order =",
)
mutation(
    "internal-largest-binary-search-direction",
    "if order < 0 {",
    "if order > 0 {",
    "TestSelectBinarySearchBoundariesAndDetachedMetadata",
    'query "key-0000"',
)
mutation(
    "inclusive-level-zero-user-bound",
    "if toSmallest >= 0 && toLargest <= 0 {",
    "if toSmallest > 0 && toLargest <= 0 {",
    "TestSelectLevelZeroNewestFirstThenHigherLevels",
    "L0 order =",
)
mutation(
    "higher-level-smallest-user-criterion",
    "if toSmallest < 0 {",
    "if toSmallest > 0 {",
    "TestSelectRejectsHigherLevelGap",
    "gap candidate was admitted",
)
