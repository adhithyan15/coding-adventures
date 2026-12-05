#!/usr/bin/env python3
"""Compile and run three targeted behavioral mutations for cursor invariants."""
from __future__ import annotations

import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "reservation.go"


def run_mutation(name: str, before: str, after: str, test: str, witness: str) -> None:
    original = SOURCE.read_text()
    if original.count(before) != 1:
        raise SystemExit(f"{name}: expected one mutation anchor, found {original.count(before)}")
    try:
        SOURCE.write_text(original.replace(before, after, 1))
        result = subprocess.run(
            ["go", "test", "-count=1", "-run", test, "./..."],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0:
            raise SystemExit(f"{name}: mutant unexpectedly passed")
        if test not in result.stdout or witness not in result.stdout:
            raise SystemExit(f"{name}: failed for an unexpected reason:\n{result.stdout}")
        print(f"PASS {name}: {test} observed {witness}")
    finally:
        SOURCE.write_text(original)


def main() -> None:
    run_mutation(
        "drop-recovered-plus-one",
        "return advancePastNamed(manifestNext+1, named)",
        "return advancePastNamed(manifestNext, named)",
        "TestRecoveryFloorAndNamedFileNumbers/initial_persisted_zero",
        "Next() = 0, want 1",
    )
    run_mutation(
        "ignore-named-current-file",
        "if candidate := number + 1; candidate > next {",
        "if candidate := number + 1; false && candidate > next {",
        "TestRecoveryFloorAndNamedFileNumbers/initial_log_is_excluded",
        "Next() = 3, want 4",
    )
    run_mutation(
        "hand-out-unrepresentable-successor",
        "if cursor.next == math.MaxUint64 {",
        "if false && cursor.next == math.MaxUint64 {",
        "TestCursorBoundaries/maximum_live_cursor_is_exhausted",
        "next:0x0",
    )


if __name__ == "__main__":
    main()
