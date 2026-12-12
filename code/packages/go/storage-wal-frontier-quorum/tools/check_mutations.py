#!/usr/bin/env python3
"""Verify the one-vote and commit-rank quorum controls."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "quorum.go"


def witness(selector: str, marker: str, failure: bool, label: str) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", selector, "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    wanted = "FAIL" if failure else "PASS"
    if (result.returncode != 0) != failure or marker not in result.stdout:
        raise SystemExit(f"{label}: expected named {wanted} witness\n{result.stdout}")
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
    witness("^TestSelectRequiresTwoVotes$", "--- PASS: TestSelectRequiresTwoVotes", False, "clean quorum count")
    witness("^TestSelectRequiresMonotoneRank$", "--- PASS: TestSelectRequiresMonotoneRank", False, "clean rank ordering")
    mutate(
        "accept-one-vote",
        "if votes >= 2 {",
        "if votes >= 1 {",
        "^TestSelectRequiresTwoVotes$",
        "--- FAIL: TestSelectRequiresTwoVotes",
    )
    mutate(
        "ignore-commit-rank-order",
        "return quorum.Generation-minority.Generation == 1 && minority.LastCommitLSN < quorum.LastCommitLSN",
        "return quorum.Generation-minority.Generation == 1",
        "^TestSelectRequiresMonotoneRank$",
        "--- FAIL: TestSelectRequiresMonotoneRank",
    )


if __name__ == "__main__":
    main()
