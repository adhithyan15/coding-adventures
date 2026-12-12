#!/usr/bin/env python3
"""Require named clean read-boundary witnesses and targeted mutants."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "read.go"


def witness(selector: str, marker: str, fails: bool, label: str) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", selector, "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    if (result.returncode != 0) != fails or marker not in result.stdout:
        raise SystemExit(f"{label}: expected named {'FAIL' if fails else 'PASS'} witness\n{result.stdout}")
    print(f"{label}: observed {marker}")


def mutate(label: str, old: str, new: str, selector: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{label}: source anchor missing")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        witness(selector, marker, True, label)
    finally:
        SOURCE.write_text(original, encoding="utf-8")


def main() -> None:
    witness(
        "^TestReadCommittedPrefixAndStopsAtFrontier$",
        "--- PASS: TestReadCommittedPrefixAndStopsAtFrontier",
        False,
        "clean committed read bound",
    )
    witness(
        "^TestReadRequiresCommitAtLastBeginOrPageImage$",
        "--- PASS: TestReadRequiresCommitAtLastBeginOrPageImage",
        False,
        "clean commit anchor",
    )
    mutate(
        "read-past-frontier",
        "pageID < int64(lastCommitLSN)",
        "pageID <= int64(lastCommitLSN)",
        "^TestReadCommittedPrefixAndStopsAtFrontier$",
        "--- FAIL: TestReadCommittedPrefixAndStopsAtFrontier",
    )
    mutate(
        "admit-non-commit-anchor",
        "record.Kind != storagewalrecord.CommitTransaction",
        "record.Kind == storagewalrecord.CommitTransaction",
        "^TestReadRequiresCommitAtLastBeginOrPageImage$",
        "--- FAIL: TestReadRequiresCommitAtLastBeginOrPageImage",
    )


if __name__ == "__main__":
    main()
