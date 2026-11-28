#!/usr/bin/env python3
"""Run named register-history controls against isolated semantic mutants."""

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
    with tempfile.NamedTemporaryFile(prefix="db14d2-source-", dir="/tmp", delete=False) as backup:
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
    run("TestCheckRejectsStaleReadAfterPut", passed=True, marker="--- PASS: TestCheckRejectsStaleReadAfterPut")
    run(
        "TestCheckHonorsRealTimePredecessorWhenInputOrderDisagrees",
        passed=True,
        marker="--- PASS: TestCheckHonorsRealTimePredecessorWhenInputOrderDisagrees",
    )
    mutant(
        "permit-stale-read",
        "if operation.Value != current {",
        "if false {",
        "TestCheckRejectsStaleReadAfterPut",
    )
    mutant(
        "ignore-real-time-predecessor",
        "if done&bit != 0 || predecessors[index]&^uint64(done) != 0 {",
        "if done&bit != 0 || predecessors[index]&0 != 0 {",
        "TestCheckHonorsRealTimePredecessorWhenInputOrderDisagrees",
    )
    if digest(SOURCE.read_bytes()) != digest(baseline):
        raise SystemExit("final production source hash differs")
    print(f"FINAL SOURCE sha256={digest(baseline)}")


if __name__ == "__main__":
    main()
