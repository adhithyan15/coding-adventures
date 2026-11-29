#!/usr/bin/env python3
"""Run clean-controlled WAL witness-entry dispatch mutations."""

from __future__ import annotations

import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "entry.go"


def witness(selector: str, marker: str, failure: bool, label: str) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", selector, "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    expected = "FAIL" if failure else "PASS"
    if (result.returncode != 0) != failure or marker not in result.stdout:
        raise SystemExit(f"{label}: expected named {expected} witness not observed\n{result.stdout}")
    print(f"{label}: observed {marker}")


def mutate(label: str, old: str, new: str, selector: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{label}: source anchor missing")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        witness(selector, marker, True, label)
    finally:
        SOURCE.write_text(original, encoding="utf-8")


def main() -> int:
    if len(sys.argv) != 1:
        raise SystemExit("usage: python3 tools/check_mutations.py")
    witness(
        "^TestWitnessDispatchOnlyForSupportedKind$",
        "--- PASS: TestWitnessDispatchOnlyForSupportedKind",
        False,
        "clean unknown-kind witness",
    )
    witness(
        "^TestWitnessRefusalsAndLowerPrecedence$/^witness_reserved_byte$",
        "--- PASS: TestWitnessRefusalsAndLowerPrecedence/witness_reserved_byte",
        False,
        "clean witness-validation witness",
    )
    mutate(
        "dispatch-all-legacy-kind-errors",
        "if err != storagewalrecord.ErrKind || page[16] != 4 {",
        "if err != storagewalrecord.ErrKind {",
        "^TestWitnessDispatchOnlyForSupportedKind$",
        "--- FAIL: TestWitnessDispatchOnlyForSupportedKind",
    )
    mutate(
        "bypass-witness-page-decoder",
        "storagewalwitnesspage.DecodePage(page)",
        "storagewalwitnesspage.DecodePage(make([]byte, len(page)))",
        "^TestWitnessDispatchOnlyForSupportedKind$",
        "--- FAIL: TestWitnessDispatchOnlyForSupportedKind",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
