#!/usr/bin/env python3
"""Run named scalar-recovery mutations through Go's read-only source overlay."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "scalars.go"

MUTATIONS = {
    "missing-field-precedence": (
        "if !accumulator.hasNextFileNumber {",
        "if !accumulator.hasLogNumber {",
    ),
    "comparator-mismatch-atomicity": (
        "if edit.Comparator.Present && string(edit.Comparator.Value) != accumulator.expectedComparator {",
        "if false {",
    ),
}


def main() -> int:
    env = os.environ.copy()
    with tempfile.TemporaryDirectory(prefix="db22z-mutation-") as temporary:
        temporary_path = Path(temporary)
        for name, (before, after) in MUTATIONS.items():
            original = SOURCE.read_text(encoding="utf-8")
            if original.count(before) != 1:
                raise SystemExit(f"{name}: expected exactly one mutation anchor")
            mutated = temporary_path / f"{name}.go"
            mutated.write_text(original.replace(before, after, 1), encoding="utf-8")
            overlay = temporary_path / f"{name}.json"
            overlay.write_text(
                json.dumps({"Replace": {str(SOURCE): str(mutated)}}),
                encoding="utf-8",
            )
            result = subprocess.run(
                ["go", "test", "-overlay", str(overlay), "-run", "TestZeroAccumulatorAndMissingFieldPrecedence|TestComparatorMismatchIsAtomicAndBranchesAreIndependent", "./..."],
                cwd=ROOT,
                env=env,
                check=False,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
            )
            if result.returncode == 0:
                raise SystemExit(f"{name}: mutation unexpectedly survived tests")
            print(f"{name}: rejected by retained tests")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
