#!/usr/bin/env python3
"""Run named clean controls and two lifecycle-boundary mutations."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "lifecycle.go"
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update({"GOPROXY": "off", "GOFLAGS": "-p=1", "GOMAXPROCS": "2"})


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
            "TestStaleGenerationCannotReserveAcrossReuse",
            "stale generation",
            "if command.ExpectedGeneration != current.Generation {\n\t\treturn current, ErrGeneration\n\t}",
            "if command.ExpectedGeneration != current.Generation && command.Action != Reserve {\n\t\treturn current, ErrGeneration\n\t}",
            "ErrGeneration",
        ),
        (
            "TestReserveAtPortableCeilingRefusesWithoutChangingState",
            "generation ceiling",
            "current.Generation == maxPortableGeneration",
            "current.Generation > maxPortableGeneration",
            "ErrGenerationExhausted",
        ),
    )
    for test, label, anchor, replacement, witness in cases:
        clean = run(test)
        pass_marker = f"--- PASS: {test}"
        if clean.returncode != 0 or pass_marker not in clean.stdout:
            raise SystemExit(f"clean control failed: {test}\n{clean.stdout}")
        print(f"clean control PASS: {pass_marker}")
        if original.count(anchor.encode()) != 1:
            raise SystemExit(f"mutation anchor is not unique: {label}")
        try:
            SOURCE.write_bytes(original.replace(anchor.encode(), replacement.encode(), 1))
            mutant = run(test)
            fail_marker = f"--- FAIL: {test}"
            if mutant.returncode == 0 or fail_marker not in mutant.stdout or witness not in mutant.stdout:
                raise SystemExit(f"mutation survived or witness missing: {label}\n{mutant.stdout}")
            print(f"mutant killed: {label}; {fail_marker}; assertion={witness}")
        finally:
            SOURCE.write_bytes(original)
        if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
            raise SystemExit(f"runtime source failed to restore after {label}")
    print(f"DB13e4b3b1 controls passed; runtime sha256={digest}")


if __name__ == "__main__":
    main()
