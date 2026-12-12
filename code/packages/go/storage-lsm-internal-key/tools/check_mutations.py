#!/usr/bin/env python3
"""Check that focused ordering tests reject inverted internal-key ordering."""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "internal_key.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        result = subprocess.run(
            [GO, "test", "-count=1", "-run", f"^{test}$", "./..."],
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
    finally:
        SOURCE.write_text(original, encoding="utf-8")


run_mutation(
    "reverse-user-byte-order",
    "return order, nil",
    "return -order, nil",
    "TestCompareUsesAscendingUserAndDescendingNumericTag",
    "want -1",
)
run_mutation(
    "reverse-sequence-and-kind-tag-order",
    "if leftTag > rightTag {",
    "if leftTag < rightTag {",
    "TestCompareUsesAscendingUserAndDescendingNumericTag",
    "want -1",
)
