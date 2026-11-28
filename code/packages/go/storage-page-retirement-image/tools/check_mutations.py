#!/usr/bin/env python3
"""Prove mapped identity and generation checks with named semantic mutants."""
from __future__ import annotations
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "retirement_image.go"


def run(name: str, *, fail: bool) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", f"^{name}$", "-v", "."],
        cwd=ROOT, text=True, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, check=False,
    )
    marker = f"--- {'FAIL' if fail else 'PASS'}: {name}"
    if (result.returncode != 0) != fail or marker not in result.stdout:
        raise SystemExit(f"expected named {marker}\n{result.stdout}")
    print(f"observed {marker}")


def mutate(label: str, old: str, new: str, witness: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{label}: source anchor missing")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        run(witness, fail=True)
    finally:
        SOURCE.write_text(original, encoding="utf-8")
    print(f"restored {label}")


def main() -> None:
    run("TestPrepareEncodesRetiredStateAtMappedCellWithManagedIdentity", fail=False)
    run("TestPrepareRejectsStaleGenerationBeforeEncoding", fail=False)
    mutate(
        "encode-cell-id-instead-of-managed-id",
        "data.BlocksPerPage*data.Geometry.BytesPerBlock, pageID, state",
        "data.BlocksPerPage*data.Geometry.BytesPerBlock, cellID, state",
        "TestPrepareEncodesRetiredStateAtMappedCellWithManagedIdentity",
    )
    mutate(
        "bypass-expected-generation",
        "ExpectedGeneration: expectedGeneration,",
        "ExpectedGeneration: current.Generation,",
        "TestPrepareRejectsStaleGenerationBeforeEncoding",
    )


if __name__ == "__main__":
    main()
