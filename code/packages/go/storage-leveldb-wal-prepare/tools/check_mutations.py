#!/usr/bin/env python3
"""Compile and run behavioral controls for ordered WAL preparation."""
from __future__ import annotations

import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "prepare.go"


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
        "skip-created-file-sync",
        "if syncErr := file.Sync(); syncErr != nil {",
        "syncErr := file.Sync()\n\tif false && syncErr != nil {",
        "TestFileSyncFailureClosesAndSkipsDirectorySync",
        "error = <nil>, want exact file sync error",
    )
    run_mutation(
        "replace-first-error-with-close-error",
        "return Prepared{Receipt: receipt}, first",
        "return Prepared{Receipt: receipt}, receipt.CleanupCloseError",
        "TestFileSyncFailureClosesAndSkipsDirectorySync",
        "want exact file sync error",
    )
    run_mutation(
        "reuse-number-after-create-error",
        "NextCursor:       plan.NextCursor,",
        "NextCursor:       cursor,",
        "TestCreateFailureClosesReturnedHandleAndConsumesCandidate",
        "failed create reused number",
    )
    run_mutation(
        "hide-possible-entry-after-create",
        "receipt.EntryMayExist = true",
        "receipt.EntryMayExist = false",
        "TestExistingNameFailureStaysExcluded",
        "existing WAL not excluded",
    )


if __name__ == "__main__":
    main()
