#!/usr/bin/env python3
"""Run two separately anchored clean controls and exact insertion mutants."""

from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "insert.go"
MUTANTS = (
    (
        "TestDuplicateSeparatorIsTypedAndPrecedesBadChild",
        "duplicate was not refused with its typed error:",
        "if comparison == 0 {",
        "if false {",
    ),
    (
        "TestTiedRouteInsertionKeepsExistingLeftmost",
        "leftmost child changed:",
        "return decoded, separators, nil",
        "decoded.LeftPage = rightPage\n\treturn decoded, separators, nil",
    ),
    (
        "TestPlanInsertPromotesSeparatorAndPartitionsRoutes",
        "left unary child=",
        "LeftPage: leftmost, Separators: separators[:bestOrdinal],",
        "LeftPage: leftmost, Separators: separators[:bestOrdinal+1],",
    ),
    (
        "TestPlanInsertPromotesSeparatorAndPartitionsRoutes",
        "right routes=",
        "LeftPage: promoted.RightPage, Separators: separators[bestOrdinal+1:],",
        "LeftPage: promoted.RightPage + 1, Separators: separators[bestOrdinal+1:],",
    ),
)


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(test_name: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["go", "test", "-count=1", "-v", "-run", f"^{test_name}$", "./..."],
        cwd=ROOT,
        env=os.environ.copy(),
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def main() -> None:
    original = SOURCE.read_bytes()
    original_sha = sha(original)
    for test_name, witness, before, after in MUTANTS:
        clean = run(test_name)
        if clean.returncode or f"--- PASS: {test_name}" not in clean.stdout:
            raise SystemExit(f"clean control did not pass {test_name}\n{clean.stdout}")
        print(f"CLEAN PASS {test_name}")
        anchor = before.encode()
        if original.count(anchor) != 1:
            raise SystemExit(f"expected one mutation anchor for {test_name}")
        try:
            SOURCE.write_bytes(original.replace(anchor, after.encode(), 1))
            mutant = run(test_name)
            if (mutant.returncode == 0 or f"--- FAIL: {test_name}" not in mutant.stdout
                    or witness not in mutant.stdout):
                raise SystemExit(f"mutant survived or missed witness: {test_name}\n{mutant.stdout}")
            print(f"MUTANT KILLED {test_name}")
        finally:
            SOURCE.write_bytes(original)
        if sha(SOURCE.read_bytes()) != original_sha:
            raise SystemExit("runtime source was not restored exactly")
    print(f"RESTORED SHA256 {original_sha}")


if __name__ == "__main__":
    main()
