#!/usr/bin/env python3
"""Run named bootstrap controls against the clean source and two mutants."""

from __future__ import annotations

import hashlib
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "initialize.go"
ORIGINAL = SOURCE.read_bytes()


def digest() -> str:
    return hashlib.sha256(SOURCE.read_bytes()).hexdigest()


def run(test_name: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["go", "test", "-count=1", "-run", f"^{test_name}$", "-v", "./..."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def assert_clean(test_name: str) -> None:
    result = run(test_name)
    marker = f"--- PASS: {test_name}"
    if result.returncode != 0 or marker not in result.stdout:
        raise SystemExit(f"clean {test_name} did not pass by name:\n{result.stdout}")
    print(f"clean {test_name}: observed {marker}")


def assert_mutant(test_name: str, mutation: bytes, anchor: bytes, name: str) -> None:
    if SOURCE.read_bytes() != ORIGINAL:
        raise SystemExit("source was not restored before mutation")
    if ORIGINAL.count(anchor) != 1:
        raise SystemExit(f"{name}: expected one source anchor")
    SOURCE.write_bytes(ORIGINAL.replace(anchor, mutation, 1))
    try:
        result = run(test_name)
        marker = f"--- FAIL: {test_name}"
        if result.returncode == 0 or marker not in result.stdout:
            raise SystemExit(f"{name} did not fail at named witness:\n{result.stdout}")
        print(f"{name}: observed {marker}")
    finally:
        SOURCE.write_bytes(ORIGINAL)
    if digest() != hashlib.sha256(ORIGINAL).hexdigest():
        raise SystemExit(f"{name}: source restoration failed")


def main() -> None:
    zero_anchor = b"""\t\t\tif value != 0 {
\t\t\t\treturn ErrInitialFrontierNonempty
\t\t\t}
"""
    zero_mutant = b"""\t\t\tif false && value != 0 {
\t\t\t\treturn ErrInitialFrontierNonempty
\t\t\t}
"""
    ready_anchor = b"""\treport.Prepared, err = storagewalfrontierresetting.Prepare(device, log, data, checkpoint, frontier, 1)
\tif err != nil {
\t\treturn report, err
\t}
"""
    ready_mutant = b"""\treport.Prepared, err = storagewalfrontierresetting.Prepare(device, log, data, checkpoint, frontier, 1)
"""
    assert_clean("TestInitialFrontierMustBeZero")
    assert_clean("TestReadyRequiresAllFrontierCopies")
    assert_mutant("TestInitialFrontierMustBeZero", zero_mutant, zero_anchor, "overwrite-nonempty-frontier")
    assert_mutant("TestReadyRequiresAllFrontierCopies", ready_mutant, ready_anchor, "publish-ready-before-frontier-prepared")


if __name__ == "__main__":
    main()
