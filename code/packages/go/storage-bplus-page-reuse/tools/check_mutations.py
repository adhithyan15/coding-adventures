#!/usr/bin/env python3
"""Run clean acknowledgement witnesses and two isolated publication mutants."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "reuse.go"
GO = os.environ.get("GO", "go")


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(test: str, *, expect_pass: bool, marker: str) -> None:
    process = subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test}$", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    okay = process.returncode == 0 if expect_pass else process.returncode != 0
    if not okay or marker not in process.stdout:
        raise SystemExit(f"{test}: exit={process.returncode}, expected marker {marker!r}\n{process.stdout}")
    print(f"{'PASS' if expect_pass else 'KILLED'} {test}: {marker}")


def mutant(name: str, old: str, new: str, test: str, failure: str) -> None:
    original = SOURCE.read_bytes()
    text = original.decode("utf-8")
    if text.count(old) != 1:
        raise SystemExit(f"{name}: expected one source anchor, found {text.count(old)}")
    with tempfile.NamedTemporaryFile(prefix="db13e4b3c3-source-", dir="/tmp", delete=False) as backup:
        backup.write(original)
        backup_path = Path(backup.name)
    try:
        SOURCE.write_text(text.replace(old, new, 1), encoding="utf-8")
        run(test, expect_pass=False, marker=failure)
    finally:
        SOURCE.write_bytes(backup_path.read_bytes())
        backup_path.unlink()
    if digest(SOURCE.read_bytes()) != digest(original):
        raise SystemExit(f"{name}: source was not restored")
    print(f"RESTORED {name}: sha256={digest(original)}")


def main() -> None:
    baseline = SOURCE.read_bytes()
    run(
        "TestReuseClearWritePrefixAndBarrierCutsKeepRetiredOwner",
        expect_pass=True,
        marker="--- PASS: TestReuseClearWritePrefixAndBarrierCutsKeepRetiredOwner",
    )
    run(
        "TestReuseWALAndOwnershipBarrierCutsRetainRecoveryReceipts",
        expect_pass=True,
        marker="--- PASS: TestReuseWALAndOwnershipBarrierCutsRetainRecoveryReceipts",
    )
    mutant(
        "publish-without-clear-barrier-ack",
        "if err := pager.Flush(); err != nil {",
        "if err := pager.Flush(); false {",
        "TestReuseClearWritePrefixAndBarrierCutsKeepRetiredOwner",
        "--- FAIL: TestReuseClearWritePrefixAndBarrierCutsKeepRetiredOwner",
    )
    mutant(
        "report-reusable-before-ownership-barrier",
        "if replayErr != nil {\n\t\treturn result, replayErr\n\t}\n\tresult.Reusable = true",
        "result.Reusable = true\n\tif replayErr != nil {\n\t\treturn result, replayErr\n\t}",
        "TestReuseWALAndOwnershipBarrierCutsRetainRecoveryReceipts",
        "--- FAIL: TestReuseWALAndOwnershipBarrierCutsRetainRecoveryReceipts",
    )
    if digest(SOURCE.read_bytes()) != digest(baseline):
        raise SystemExit("final runtime source hash differs from original")
    print(f"FINAL SOURCE sha256={digest(baseline)}")


if __name__ == "__main__":
    main()
