#!/usr/bin/env python3
"""Run clean-controlled WAL witness-prepare mutations."""

from __future__ import annotations

import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "prepare.go"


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
        "^TestMixedWitnessSlotsReduceCapacity$",
        "--- PASS: TestMixedWitnessSlotsReduceCapacity",
        False,
        "clean physical-capacity witness",
    )
    witness(
        "^TestLegacyOnlyAndMixedPrefixesRestorePhysicalRanks$",
        "--- PASS: TestLegacyOnlyAndMixedPrefixesRestorePhysicalRanks",
        False,
        "clean witness-rank witness",
    )
    mutate(
        "count-only-ordinary-records-for-capacity",
        "physicalCount := uint64(len(prefix))",
        "var physicalCount uint64\n\tfor _, entry := range prefix {\n\t\tif entry.Witness == (storagewalcommitwitness.Witness{}) {\n\t\t\tphysicalCount++\n\t\t}\n\t}",
        "^TestMixedWitnessSlotsReduceCapacity$",
        "--- FAIL: TestMixedWitnessSlotsReduceCapacity",
    )
    mutate(
        "place-witness-at-commit-rank",
        "LSN:       commitLSN + 1,",
        "LSN:       commitLSN,",
        "^TestLegacyOnlyAndMixedPrefixesRestorePhysicalRanks$",
        "--- FAIL: TestLegacyOnlyAndMixedPrefixesRestorePhysicalRanks",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
