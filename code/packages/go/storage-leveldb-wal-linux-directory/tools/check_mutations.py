#!/usr/bin/env python3
"""Compile and run behavioral controls for the held Linux WAL directory."""
from __future__ import annotations

import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "adapter_linux.go"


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
        "open-existing-instead-of-exclusive",
        "os.O_CREATE|os.O_EXCL|os.O_RDWR",
        "os.O_CREATE|os.O_RDWR",
        "TestCreateExclusiveReturnsExactEEXISTPathErrorAndNilInterface",
        "want literal nil and EEXIST",
    )
    run_mutation(
        "accept-noncanonical-wal-alias",
        "return err == nil && canonical == name",
        "return err == nil && len(canonical) > 0",
        "TestInvalidAndNoncanonicalNamesHaveNoEffects",
        "0000004.log",
    )
    run_mutation(
        "borrow-instead-of-retain-root",
        "owned, err := root.OpenRoot(\".\")",
        "owned := root\n\tvar err error",
        "TestRetainedDirectoryIdentitySurvivesBorrowerCloseAndRename",
        "file already closed",
    )


if __name__ == "__main__":
    main()
