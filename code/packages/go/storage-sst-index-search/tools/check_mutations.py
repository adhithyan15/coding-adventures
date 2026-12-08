#!/usr/bin/env python3
"""Verify separator order and query-domain checks reject mutants."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "index.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-index-search-mutant-") as temporary:
        directory = Path(temporary)
        mutated = directory / "index.go"
        overlay = directory / "overlay.json"
        mutated.write_text(original.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated)}}),
            encoding="utf-8",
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


run_mutation(
    "admit-equal-adjacent-keys",
    "if order >= 0 {",
    "if false && order >= 0 {",
    "TestNewBoundsComparatorAndOrderRefusals",
    "unordered input",
)
run_mutation(
    "skip-query-reflexivity",
    "order, err := index.comparator(target, target)",
    "order, err := index.comparator(target, target); order = 0",
    "TestNewBoundsComparatorAndOrderRefusals",
    "nonreflexive query",
)
