#!/usr/bin/env python3
"""Run named clean controls and interval-order mutants in isolation."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "history.go"
GO = os.environ.get("GO", "go")


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(test: str, *, passed: bool, marker: str) -> None:
    result = subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test}$", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    okay = result.returncode == 0 if passed else result.returncode != 0
    if not okay or marker not in result.stdout:
        raise SystemExit(f"{test}: exit={result.returncode}, missing {marker!r}\n{result.stdout}")
    print(f"{'PASS' if passed else 'KILLED'} {test}: {marker}")


def mutant(name: str, old: str, new: str, test: str) -> None:
    original = SOURCE.read_bytes()
    text = original.decode("utf-8")
    if text.count(old) != 1:
        raise SystemExit(f"{name}: expected one source anchor, found {text.count(old)}")
    text = text.replace(old, new, 1)
    with tempfile.NamedTemporaryFile(prefix="db14d1-source-", dir="/tmp", delete=False) as backup:
        backup.write(original)
        saved = Path(backup.name)
    try:
        SOURCE.write_text(text, encoding="utf-8")
        run(test, passed=False, marker=f"--- FAIL: {test}")
    finally:
        SOURCE.write_bytes(saved.read_bytes())
        saved.unlink()
    if digest(SOURCE.read_bytes()) != digest(original):
        raise SystemExit(f"{name}: source was not restored")
    print(f"RESTORED {name}: sha256={digest(original)}")


def main() -> None:
    baseline = SOURCE.read_bytes()
    run("TestOverlappingIntervalsHaveNoOrder", passed=True, marker="--- PASS: TestOverlappingIntervalsHaveNoOrder")
    run(
        "TestPredecessorsMarksAllSixtyFourOperationBitsAndOwnsResult",
        passed=True,
        marker="--- PASS: TestPredecessorsMarksAllSixtyFourOperationBitsAndOwnsResult",
    )
    mutant(
        "force-input-order-for-overlap",
        "if candidate.End < interval.Begin {",
        "if candidate.End < interval.Begin || predecessor < index {",
        "TestOverlappingIntervalsHaveNoOrder",
    )
    mutant(
        "drop-operation-bit-63",
        "if candidate.End < interval.Begin {",
        "if candidate.End < interval.Begin && predecessor < 63 {",
        "TestPredecessorsMarksAllSixtyFourOperationBitsAndOwnsResult",
    )
    if digest(SOURCE.read_bytes()) != digest(baseline):
        raise SystemExit("final production source hash differs")
    print(f"FINAL SOURCE sha256={digest(baseline)}")


if __name__ == "__main__":
    main()
