#!/usr/bin/env python3
"""Run two exact placement controls and their named implementation mutants."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "placement.go"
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
            "TestOverlapRefused",
            "overlap admission",
            b"if managed.First < cellsEnd && cells.First < managedEnd {",
            b"if false && managed.First < cellsEnd && cells.First < managedEnd {",
            "ErrOverlap",
        ),
        (
            "TestCellOrdinalMatchesManagedOffset",
            "cell ordinal",
            b"return cells.First + (pageID - managed.First), nil",
            b"return cells.First + (pageID-managed.First) + 1, nil",
            "mapped to",
        ),
    )
    for test, label, anchor, replacement, witness in cases:
        clean = run(test)
        marker = f"--- PASS: {test}"
        if clean.returncode != 0 or marker not in clean.stdout:
            raise SystemExit(f"clean control failed: {test}\n{clean.stdout}")
        print(f"clean control PASS: {marker}")
        if original.count(anchor) != 1:
            raise SystemExit(f"mutation anchor is not unique: {label}")
        try:
            SOURCE.write_bytes(original.replace(anchor, replacement, 1))
            mutant = run(test)
            failed = f"--- FAIL: {test}"
            if mutant.returncode == 0 or failed not in mutant.stdout or witness not in mutant.stdout:
                raise SystemExit(f"mutation survived or witness missing: {label}\n{mutant.stdout}")
            print(f"mutant killed: {label}; {failed}; assertion={witness}")
        finally:
            SOURCE.write_bytes(original)
        if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
            raise SystemExit(f"runtime source failed to restore after {label}")
    print(f"DB13e4b3b3a controls passed; runtime sha256={digest}")


if __name__ == "__main__":
    main()
