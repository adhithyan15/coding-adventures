#!/usr/bin/env python3
"""Require exact clean witnesses and kill two schedule-replay mutants."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "replay.go"
GO = os.environ.get("GO", "go")


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(test: str, *, expect_pass: bool, marker: str) -> None:
    result = subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test}$", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    okay = result.returncode == 0 if expect_pass else result.returncode != 0
    if not okay or marker not in result.stdout:
        raise SystemExit(f"{test}: exit={result.returncode}, missing {marker!r}\n{result.stdout}")
    print(f"{'PASS' if expect_pass else 'KILLED'} {test}: {marker}")


def mutant(name: str, old: str, new: str, test: str) -> None:
    original = SOURCE.read_bytes()
    text = original.decode("utf-8")
    if text.count(old) != 1:
        raise SystemExit(f"{name}: expected one anchor, found {text.count(old)}")
    with tempfile.NamedTemporaryFile(prefix="db14b-source-", dir="/tmp", delete=False) as backup:
        backup.write(original)
        saved = Path(backup.name)
    try:
        SOURCE.write_text(text.replace(old, new, 1), encoding="utf-8")
        run(test, expect_pass=False, marker=f"--- FAIL: {test}")
    finally:
        SOURCE.write_bytes(saved.read_bytes())
        saved.unlink()
    if sha(SOURCE.read_bytes()) != sha(original):
        raise SystemExit(f"{name}: source was not restored")
    print(f"RESTORED {name}: sha256={sha(original)}")


def main() -> None:
    baseline = SOURCE.read_bytes()
    run(
        "TestReplayStopsAtBlockedStateAndPreservesSuffix",
        expect_pass=True,
        marker="--- PASS: TestReplayStopsAtBlockedStateAndPreservesSuffix",
    )
    run(
        "TestReplayReturnsFirstRefusalWithExactIndexAndCause",
        expect_pass=True,
        marker="--- PASS: TestReplayReturnsFirstRefusalWithExactIndexAndCause",
    )
    mutant(
        "consume-after-blocked-state",
        "if runnable == 0 && parked > 0 {",
        "if runnable == 0 && parked > 0 && false {",
        "TestReplayStopsAtBlockedStateAndPreservesSuffix",
    )
    mutant(
        "hide-first-refusal",
        "return result, &TurnError{Index: index, Cause: err}",
        "return result, &TurnError{Index: index, Cause: nil}",
        "TestReplayReturnsFirstRefusalWithExactIndexAndCause",
    )
    if sha(SOURCE.read_bytes()) != sha(baseline):
        raise SystemExit("final runtime source hash differs")
    print(f"FINAL SOURCE sha256={sha(baseline)}")


if __name__ == "__main__":
    main()
