#!/usr/bin/env python3
"""Use Go overlays to ensure frozen snapshot lookup witnesses reject defects."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "memtable.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="frozen-get-mutant-") as temporary:
        temporary_path = Path(temporary)
        mutated_source = temporary_path / "memtable.go"
        overlay = temporary_path / "overlay.json"
        mutated_source.write_text(original.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated_source)}}),
            encoding="utf-8",
        )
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
            raise SystemExit(f"{name}: focused witness did not kill the mutant")
        print(f"PASS {name}")


run_mutation(
    "frozen-get-search-direction",
    "if order <= 0 {\n\t\t\thigh = middle",
    "if order >= 0 {\n\t\t\thigh = middle",
    "^TestFrozenRunGetMatchesEverySnapshotInVersionModel$",
    "seed=",
)
run_mutation(
    "frozen-get-value-alias",
    "Value:    bytes.Clone(entry.value),",
    "Value:    entry.value,",
    "^TestFrozenRunGetDetachesReturnedValuesAndKeepsGenerations$",
    "mutating returned bytes changed frozen run",
)
