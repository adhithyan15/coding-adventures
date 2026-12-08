#!/usr/bin/env python3
"""Compile and run behavioral controls for WAL rotation planning."""
from __future__ import annotations

import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "rotation.go"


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
        "change-preserved-sequence-cutoff",
        "candidate := State{\n\t\tActiveWAL:    newNumber,\n\t\tLastSequence: state.LastSequence,",
        "candidate := State{\n\t\tActiveWAL:    newNumber,\n\t\tLastSequence: 0,",
        "TestFirstThreeObservedRotations/phase_one_to_two",
        "candidate state",
    )
    run_mutation(
        "allow-rotation-with-pending-immutable",
        "if state.HasPending {",
        "if false {",
        "TestCandidatePendingRunMustDrainBeforeNextRotation",
        "second rotation error = <nil>",
    )
    run_mutation(
        "lose-pending-source-wal-identity",
        "WAL:            state.ActiveWAL,",
        "WAL:            state.ActiveWAL + 1,",
        "TestFirstThreeObservedRotations/phase_zero_to_one",
        "candidate state",
    )


if __name__ == "__main__":
    main()
