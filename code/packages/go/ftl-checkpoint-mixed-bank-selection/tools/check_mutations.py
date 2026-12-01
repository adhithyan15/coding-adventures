#!/usr/bin/env python3
"""Run exact clean witnesses and controlled mixed-selection mutants."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "selection.go"
GO = os.environ.get("GO", "go")

READ_A_THEN_B = '''a, hasA, err := ftlcheckpointmixedbankreader.Read(area, ftlmetadatacheckpointlayout.BankA, read)
	if err != nil {
		return zero, err
	}
	b, hasB, err := ftlcheckpointmixedbankreader.Read(area, ftlmetadatacheckpointlayout.BankB, read)
	if err != nil {
		return zero, err
	}'''
READ_B_THEN_A = '''b, hasB, err := ftlcheckpointmixedbankreader.Read(area, ftlmetadatacheckpointlayout.BankB, read)
	if err != nil {
		return zero, err
	}
	a, hasA, err := ftlcheckpointmixedbankreader.Read(area, ftlmetadatacheckpointlayout.BankA, read)
	if err != nil {
		return zero, err
	}'''
READ_B = '''b, hasB, err := ftlcheckpointmixedbankreader.Read(area, ftlmetadatacheckpointlayout.BankB, read)
	if err != nil {
		return zero, err
	}'''

CASES = [
    (
        "reverse-bank-observation-order",
        "TestCleanSelectPreservesFirstBankErrorControl",
        "first bank error must stop before B",
        READ_A_THEN_B,
        READ_B_THEN_A,
    ),
    (
        "choose-before-second-bank-admission",
        "TestCleanSelectWaitsForSecondBankBeforeChoosingControl",
        "expected A fully before B",
        READ_B,
        "b, hasB := ftlcheckpointmixedbankreader.Candidate{}, false\n\treturn a, nil",
    ),
]


def run(pattern: str, marker: str, expected: bool) -> None:
    result = subprocess.run(
        [GO, "test", "-v", "-count=1", "-run", f"^{pattern}$", "./..."],
        check=False,
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        env={**os.environ, "GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=1"},
    )
    passed = result.returncode == 0 and f"--- PASS: {pattern}" in result.stdout
    killed = result.returncode != 0 and f"--- FAIL: {pattern}" in result.stdout and marker in result.stdout
    if (expected and not passed) or (not expected and not killed):
        print(result.stdout, file=sys.stderr)
        raise SystemExit(f"unexpected control result for {pattern}")
    print(f"{pattern}: {'PASS' if expected else 'EXPECTED-FAIL'}")


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    try:
        for name, pattern, marker, old, new in CASES:
            run(pattern, marker, True)
            mutated = original.replace(old.encode(), new.encode(), 1)
            if mutated == original:
                raise SystemExit(f"{name} mutation anchor not found")
            SOURCE.write_bytes(mutated)
            run(pattern, marker, False)
            SOURCE.write_bytes(original)
    finally:
        SOURCE.write_bytes(original)
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("selection.go was not restored byte-for-byte")
    print(f"selection.go-sha256={digest}")


if __name__ == "__main__":
    main()
