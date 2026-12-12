#!/usr/bin/env python3
"""Run two exact clean controls for checkpoint-gated page reuse."""

from __future__ import annotations

import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "reuse.go"


def run(test_name: str, case_name: str, want_pass: bool, label: str) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", f"^{test_name}$/^{case_name}$", "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    marker = f"--- {'PASS' if want_pass else 'FAIL'}: {test_name}/{case_name}"
    if (result.returncode == 0) != want_pass or marker not in result.stdout:
        raise SystemExit(f"{label}: expected {marker}, exit={result.returncode}\n{result.stdout}")
    print(f"{label}: {marker}")


def mutate(label: str, old: str, new: str, test_name: str, case_name: str, assertion: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{label}: expected one source anchor")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        result = subprocess.run(
            ["go", "test", "-count=1", "-run", f"^{test_name}$/^{case_name}$", "-v", "."],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or f"--- FAIL: {test_name}/{case_name}" not in result.stdout or assertion not in result.stdout:
            raise SystemExit(f"{label}: intended witness did not fail\n{result.stdout}")
        print(f"{label}: killed by {test_name}/{case_name}")
    finally:
        SOURCE.write_text(original, encoding="utf-8")


def main() -> None:
    run("TestPrepareRejectsSameEpoch", "same_epoch", True, "clean same-epoch witness")
    run("TestPrepareRequiresImmediateRetirementRank", "previous_before", True, "clean rank witness")
    mutate(
        "allow-same-retirement-epoch",
        "if checkpoint.Epoch <= current.Epoch {",
        "if checkpoint.Epoch < current.Epoch {",
        "TestPrepareRejectsSameEpoch",
        "same_epoch",
        "want zero and ErrRetirementEpoch",
    )
    mutate(
        "skip-immediate-previous-lsn-check",
        "if checkpoint.Epoch == current.Epoch+1 && checkpoint.PreviousLSN < current.CommitLSN {",
        "if checkpoint.Epoch == current.Epoch+1 && false {",
        "TestPrepareRequiresImmediateRetirementRank",
        "previous_before",
        "want zero and ErrRetirementRank",
    )


if __name__ == "__main__":
    main()
