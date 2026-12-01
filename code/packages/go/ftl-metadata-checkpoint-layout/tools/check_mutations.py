#!/usr/bin/env python3
"""Run exact clean witnesses and controlled checkpoint-layout mutants."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "layout.go"
GO = os.environ.get("GO", "go")
MUTATIONS = [
    (
        "authority-slot-dropped",
        "TestAuthorityConsumesOneReservedSlot",
        "single page cannot hold",
        "baseSlots := fragments + 1",
        "baseSlots := fragments",
    ),
    (
        "overlap-accepted",
        "TestOverlappingBanksAreRejectedBeforeMissingAssignments",
        "overlapping banks",
        "if assigned[int(block)] {\n\t\t\treturn Layout{}, ErrRepeatedBlock\n\t\t}",
        "if false {\n\t\t\treturn Layout{}, ErrRepeatedBlock\n\t\t}",
    ),
    (
        "suffix-authority-omitted",
        "TestCleanSuffixCapacityIncludesAuthority",
        "authority slot must be counted",
        "func (layout Layout) SuffixCapacity(bank Bank, frameBytes int64) (int64, error) {\n\t_, fragments, bankCapacity, err := layout.reservationWidth(bank, frameBytes)\n\tif err != nil {\n\t\treturn 0, err\n\t}\n\tbaseSlots := fragments + 1",
        "func (layout Layout) SuffixCapacity(bank Bank, frameBytes int64) (int64, error) {\n\t_, fragments, bankCapacity, err := layout.reservationWidth(bank, frameBytes)\n\tif err != nil {\n\t\treturn 0, err\n\t}\n\tbaseSlots := fragments",
    ),
    (
        "suffix-other-bank-counted",
        "TestCleanSuffixCapacityUsesSelectedBank",
        "selected bank capacities",
        "blocks := layout.banks[bank]",
        "blocks := layout.banks[BankA]",
    ),
]


def run(label: str, test: str, marker: str, expected_pass: bool) -> None:
    result = subprocess.run(
        [GO, "test", "-v", "-count=1", "-run", f"^{test}$", "./..."],
        check=False, cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        env={**os.environ, "GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=1"},
    )
    passed = result.returncode == 0 and f"--- PASS: {test}" in result.stdout
    failed = result.returncode != 0 and f"--- FAIL: {test}" in result.stdout and marker in result.stdout
    if (expected_pass and not passed) or (not expected_pass and not failed):
        print(f"{label}: unexpected result\n{result.stdout}", file=sys.stderr)
        raise SystemExit(1)
    print(f"{label}: {'PASS' if expected_pass else 'EXPECTED-FAIL'} ({test})")


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    try:
        for label, test, marker, old, new in MUTATIONS:
            run(f"clean-{label}", test, marker, True)
            changed = original.replace(old.encode(), new.encode(), 1)
            if changed == original:
                raise SystemExit(f"{label}: mutation anchor missing")
            SOURCE.write_bytes(changed)
            run(label, test, marker, False)
            SOURCE.write_bytes(original)
    finally:
        SOURCE.write_bytes(original)
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("layout.go did not restore byte-for-byte")
    print(f"production-sha256={digest}")


if __name__ == "__main__":
    main()
