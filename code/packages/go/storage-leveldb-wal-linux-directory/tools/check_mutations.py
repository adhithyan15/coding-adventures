#!/usr/bin/env python3
"""Compile and run behavioral controls for the held Linux WAL directory."""
from __future__ import annotations

import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "adapter_linux.go"
CORE_SOURCE = ROOT.parent / "storage-leveldb-retained-directory" / "owner_linux.go"


def run_mutation(name: str, source: Path, before: str, after: str, test: str, witness: str) -> None:
    original = source.read_text()
    if original.count(before) != 1:
        raise SystemExit(f"{name}: expected one mutation anchor, found {original.count(before)}")
    try:
        source.write_text(original.replace(before, after, 1))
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
        source.write_text(original)


def main() -> None:
    run_mutation(
        "open-existing-instead-of-exclusive",
        CORE_SOURCE,
        "directory.root.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_RDWR, perm)",
        "directory.root.OpenFile(name, os.O_CREATE|os.O_RDWR, perm)",
        "TestCreateExclusiveReturnsExactEEXISTPathErrorAndNilInterface",
        "want literal nil and EEXIST",
    )
    run_mutation(
        "accept-noncanonical-wal-alias",
        SOURCE,
        "return err == nil && canonical == name",
        "return err == nil && len(canonical) > 0",
        "TestInvalidAndNoncanonicalNamesHaveNoEffects",
        "0000004.log",
    )
    run_mutation(
        "borrow-instead-of-retain-root",
        CORE_SOURCE,
        "owned, err := root.OpenRoot(\".\")",
        "owned := root\n\tvar err error",
        "TestRetainedDirectoryIdentitySurvivesBorrowerCloseAndRename",
        "file already closed",
    )


if __name__ == "__main__":
    main()
