#!/usr/bin/env python3
"""Run named controls for DB03b series-path cut and voltage behavior."""
from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "string.go"
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update({"GOPROXY": "off", "GOWORK": "off", "GOFLAGS": "-p=1", "GOMAXPROCS": "2"})

SELECTED_BRANCH = b"""if int64(index) == selected {
			bit, err := cell.ReadBit()
			if err != nil {
				return Observation{}, err
			}
			selectedBit = bit
			continue
		}"""
SELECTED_PASS_MUTANT = b"""if int64(index) == selected {
			threshold, err := cell.ThresholdMilliVolts()
			if err != nil {
				return Observation{}, err
			}
			bit := byte(0)
			if conductsAtThreshold(passGate, threshold) {
				bit = 1
			}
			selectedBit = bit
			continue
		}"""


def run(test: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test}$", "./..."],
        cwd=PACKAGE,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    cases = (
        (
            "TestFirstOfSeveralPassCutoffs",
            "unselected cutoff bypassed",
            b"if !conducts && !hasPassBlock {",
            b"if false && !conducts && !hasPassBlock {",
            "HasPassBlock:false",
        ),
        (
            "TestPassThresholdEqualityConducts",
            "strict pass equality",
            b"return passTransistor.IsConducting(gateVolts)",
            b"return passTransistor.IsConducting(gateVolts) && gateVolts != float64(thresholdMilliVolts)/1000.0",
            "HasPassBlock:true",
        ),
        (
            "TestSelectedCellUsesItsReadGate",
            "pass voltage applied to selected cell",
            SELECTED_BRANCH,
            SELECTED_PASS_MUTANT,
            "SelectedBit:1 Bit:1",
        ),
    )
    for test, label, anchor, replacement, witness in cases:
        clean = run(test)
        pass_marker = f"--- PASS: {test}"
        if clean.returncode != 0 or pass_marker not in clean.stdout:
            raise SystemExit(f"clean control failed: {label}\n{clean.stdout}")
        print(f"clean control PASS: {pass_marker}")
        if original.count(anchor) != 1:
            raise SystemExit(f"mutation anchor is not unique: {label}")
        try:
            SOURCE.write_bytes(original.replace(anchor, replacement, 1))
            mutant = run(test)
            fail_marker = f"--- FAIL: {test}"
            if mutant.returncode == 0 or fail_marker not in mutant.stdout or witness not in mutant.stdout:
                raise SystemExit(f"mutation survived or exact witness missing: {label}\n{mutant.stdout}")
            print(f"mutant killed: {label}; {fail_marker}; witness={witness}")
        finally:
            SOURCE.write_bytes(original)
        if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
            raise SystemExit(f"runtime source failed to restore after {label}")
    print(f"DB03b mutation controls passed; string.go sha256={digest}")


if __name__ == "__main__":
    main()
