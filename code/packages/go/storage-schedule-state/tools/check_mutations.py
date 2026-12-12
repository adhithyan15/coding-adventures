#!/usr/bin/env python3
"""Run exact replay witnesses against two isolated scheduler mutants."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "state.go"
GO = os.environ.get("GO", "go")


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(test: str, passed: bool, marker: str) -> None:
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
        raise SystemExit(f"{test}: exit={result.returncode}; missing {marker!r}\n{result.stdout}")
    print(f"{'PASS' if passed else 'KILLED'} {test}: {marker}")


def mutant(name: str, old: str, new: str, test: str) -> None:
    original = SOURCE.read_bytes()
    text = original.decode("utf-8")
    if text.count(old) != 1:
        raise SystemExit(f"{name}: expected one anchor, found {text.count(old)}")
    with tempfile.NamedTemporaryFile(prefix="db14a-state-", dir="/tmp", delete=False) as backup:
        backup.write(original)
        saved = Path(backup.name)
    try:
        SOURCE.write_text(text.replace(old, new, 1), encoding="utf-8")
        run(test, False, f"--- FAIL: {test}")
    finally:
        SOURCE.write_bytes(saved.read_bytes())
        saved.unlink()
    if sha(SOURCE.read_bytes()) != sha(original):
        raise SystemExit(f"{name}: source was not restored")
    print(f"RESTORED {name}: sha256={sha(original)}")


def main() -> None:
    original = SOURCE.read_bytes()
    run(
        "TestApplyRejectsNonRunnableActors",
        True,
        "--- PASS: TestApplyRejectsNonRunnableActors",
    )
    run(
        "TestWakeRequiresParkedTarget",
        True,
        "--- PASS: TestWakeRequiresParkedTarget",
    )
    mutant(
        "schedule-parked-actor",
        "if state.phases[actorIndex] != Runnable {",
        "if false {",
        "TestApplyRejectsNonRunnableActors",
    )
    mutant(
        "wake-unparked-target",
        "if state.phases[targetIndex] != Parked {",
        "if false {",
        "TestWakeRequiresParkedTarget",
    )
    if sha(SOURCE.read_bytes()) != sha(original):
        raise SystemExit("final production source was not restored")
    print(f"FINAL SOURCE sha256={sha(original)}")


if __name__ == "__main__":
    main()
