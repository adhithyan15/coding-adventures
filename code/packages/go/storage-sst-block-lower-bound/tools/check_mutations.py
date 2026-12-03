#!/usr/bin/env python3
"""Verify candidate selection and post-candidate full validation controls."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "lower_bound.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-block-lower-bound-mutant-") as temporary:
        directory = Path(temporary)
        mutated = directory / "lower_bound.go"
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
    "skip-adjacent-validation-after-candidate",
    "if order >= 0 {\n\t\t\t\treturn ErrKeyOrder",
    "if false && order >= 0 {\n\t\t\t\treturn ErrKeyOrder",
    "TestFindChecksEntriesAfterCandidate",
    "late key-order error",
)
run_mutation(
    "miss-a-lower-bound-candidate",
    "if order >= 0 {\n\t\t\tcandidate = entry",
    "if false && order >= 0 {\n\t\t\tcandidate = entry",
    "TestFindLowerBoundCandidatesAndEmpty",
    "LowerBound(\"0\")",
)
run_mutation(
    "share-singleton-bound-storage",
    "first = bytes.Clone(first)",
    "first = bytes.Clone(first)\n\t\tlast = first",
    "TestKeyBoundsAscendingDescendingSingletonAndEmpty",
    "singleton outputs share storage",
)
