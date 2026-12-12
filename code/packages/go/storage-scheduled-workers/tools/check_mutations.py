#!/usr/bin/env python3
"""Run named clean worker controls and kill two dispatch-order mutants."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "workers.go"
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
    with tempfile.NamedTemporaryFile(prefix="db14c-source-", dir="/tmp", delete=False) as backup:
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
        "TestExecuteDispatchesOrderedObservationsToActorWorkers",
        expect_pass=True,
        marker="--- PASS: TestExecuteDispatchesOrderedObservationsToActorWorkers",
    )
    run(
        "TestExecuteReturnsFirstCallbackFailureAndJoinsWorkers",
        expect_pass=True,
        marker="--- PASS: TestExecuteReturnsFirstCallbackFailureAndJoinsWorkers",
    )
    mutant(
        "dispatch-to-wrong-worker",
        "workerIndex := int(observation.Command.Actor - 1)",
        "workerIndex := int(observation.Command.Actor % uint8(len(workers)))",
        "TestExecuteDispatchesOrderedObservationsToActorWorkers",
    )
    mutant(
        "continue-after-callback-refusal",
        "if err := <-current.done; err != nil {\n\t\t\treturn report, &WorkerError{Index: index, Cause: err}\n\t\t}",
        "if err := <-current.done; err != nil {\n\t\t\treport.Acknowledged = index + 1\n\t\t\tcontinue\n\t\t}",
        "TestExecuteReturnsFirstCallbackFailureAndJoinsWorkers",
    )
    if sha(SOURCE.read_bytes()) != sha(baseline):
        raise SystemExit("final production source hash differs")
    print(f"FINAL SOURCE sha256={sha(baseline)}")


if __name__ == "__main__":
    main()
