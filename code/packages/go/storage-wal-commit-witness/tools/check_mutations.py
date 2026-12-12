#!/usr/bin/env python3
"""Run clean-controlled commit-witness codec mutations."""

from __future__ import annotations

import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "witness.go"


def witness(test_name: str, case_name: str, failure: bool, label: str) -> None:
    selector = f"^{test_name}$/^{case_name}$"
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", selector, "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    marker = f"--- {'FAIL' if failure else 'PASS'}: {test_name}/{case_name}"
    if (result.returncode == 0) == failure or marker not in result.stdout:
        state = "survived" if failure and result.returncode == 0 else "did not show intended witness"
        raise SystemExit(f"{label}: mutant {state}\n{result.stdout}")
    print(f"{label}: observed {marker}")


def mutation(label: str, old: str, new: str, test_name: str, case_name: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{label}: source anchor missing")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        witness(test_name, case_name, True, label)
    finally:
        SOURCE.write_text(original, encoding="utf-8")


def main() -> int:
    if len(sys.argv) != 1:
        raise SystemExit("usage: python3 tools/check_mutations.py")
    witness("TestEncodeFieldPrecedence", "commit_rank_adjacent", False, "clean commit-rank witness")
    witness("TestDecodeStructureAndFieldPrecedence", "reserved", False, "clean reserved-byte witness")
    mutation(
        "ignore-adjacent-commit-rank",
        "witness.CommitLSN+1 != witness.LSN",
        "false",
        "TestEncodeFieldPrecedence",
        "commit_rank_adjacent",
    )
    mutation(
        "admit-nonzero-reserved-byte",
        "if payload[1] != 0 || payload[2] != 0 || payload[3] != 0 {",
        "if false {",
        "TestDecodeStructureAndFieldPrecedence",
        "reserved",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
