#!/usr/bin/env python3
"""Run exact controls for DB03a polarity, erase, and admission boundaries."""
from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "cell.go"
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update({"GOPROXY": "off", "GOWORK": "off", "GOFLAGS": "-p=1", "GOMAXPROCS": "2"})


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
            "TestSensePolarity",
            "wrong binary-sense polarity",
            b"if transistor.IsConducting(readGate) {",
            b"if !transistor.IsConducting(readGate) {",
            "erased cell bit=0, want 1",
        ),
        (
            "TestEraseResetsCharge",
            "erase retains programmed charge",
            b"cell.state = Erased",
            b"cell.state = Programmed",
            "threshold after erase=3200, want 1800",
        ),
        (
            "TestReadGateAtEitherBandBoundaryIsRefused",
            "read gate admitted on erased-band boundary",
            b"config.ErasedBand.MaxMilliVolts < config.ReadGateMilliVolts",
            b"config.ErasedBand.MaxMilliVolts <= config.ReadGateMilliVolts",
            "band-boundary config returned cell=",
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
    print(f"DB03a mutation controls passed; cell.go sha256={digest}")


if __name__ == "__main__":
    main()
