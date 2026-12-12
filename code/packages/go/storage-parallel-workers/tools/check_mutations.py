#!/usr/bin/env python3
"""Run overlap and outcome controls against isolated worker-batch mutants."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "parallel.go"
GO = os.environ.get("GO", "go")


def sha(data: bytes) -> str:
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


def mutant(name: str, replacements: list[tuple[str, str]], test: str) -> None:
    original = SOURCE.read_bytes()
    text = original.decode("utf-8")
    for old, new in replacements:
        if text.count(old) != 1:
            raise SystemExit(f"{name}: expected one source anchor, found {text.count(old)} for {old!r}")
        text = text.replace(old, new, 1)
    with tempfile.NamedTemporaryFile(prefix="db14c2-source-", dir="/tmp", delete=False) as backup:
        backup.write(original)
        saved = Path(backup.name)
    try:
        SOURCE.write_text(text, encoding="utf-8")
        run(test, passed=False, marker=f"--- FAIL: {test}")
    finally:
        SOURCE.write_bytes(saved.read_bytes())
        saved.unlink()
    if sha(SOURCE.read_bytes()) != sha(original):
        raise SystemExit(f"{name}: source was not restored")
    print(f"RESTORED {name}: sha256={sha(original)}")


def main() -> None:
    baseline = SOURCE.read_bytes()
    run(
        "TestWorkersOverlapAtSharedGate",
        passed=True,
        marker="--- PASS: TestWorkersOverlapAtSharedGate",
    )
    run(
        "TestExecuteRunsAllWorkersAfterPeerFailureAndSelectsFirstInputError",
        passed=True,
        marker="--- PASS: TestExecuteRunsAllWorkersAfterPeerFailureAndSelectsFirstInputError",
    )
    mutant(
        "serialize-callback-lifetimes",
        [
            ("gate := make(chan struct{})", "gate := make(chan struct{})\n\tserial := make(chan struct{}, 1)"),
            ("if run {\n\t\t\t\toutcomes[index] = worker(ctx)\n\t\t\t}", "if run {\n\t\t\t\tserial <- struct{}{}\n\t\t\t\toutcomes[index] = worker(ctx)\n\t\t\t\t<-serial\n\t\t\t}"),
        ],
        "TestWorkersOverlapAtSharedGate",
    )
    mutant(
        "hide-worker-error",
        [("if cause != nil {", "if cause != nil && false {")],
        "TestExecuteRunsAllWorkersAfterPeerFailureAndSelectsFirstInputError",
    )
    if sha(SOURCE.read_bytes()) != sha(baseline):
        raise SystemExit("final production source hash differs")
    print(f"FINAL SOURCE sha256={sha(baseline)}")


if __name__ == "__main__":
    main()
