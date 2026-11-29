#!/usr/bin/env python3
"""Run exact clean controls for boundary and separator mutations."""

from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "split.go"
MUTANTS = (
    (
        "TestTiedSplitPrefersSmallerLeft",
        "tie chose too many entries on left:",
        "if bestBoundary == 0 || difference < bestDifference {",
        "if bestBoundary == 0 || difference <= bestDifference {",
    ),
    (
        "TestSeparatorIsFirstRightKey",
        "separator is not the first right key",
        "Separator: append([]byte(nil), right.Entries[0].Key...)",
        "Separator: append([]byte(nil), leaf.Entries[bestBoundary-1].Key...)",
    ),
)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(test: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["go", "test", "-count=1", "-v", "-run", f"^{test}$", "./..."],
        cwd=ROOT,
        env=os.environ.copy(),
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def main() -> None:
    original = SOURCE.read_bytes()
    original_sha = digest(original)
    for test, witness, before, after in MUTANTS:
        clean = run(test)
        if clean.returncode or f"--- PASS: {test}" not in clean.stdout:
            raise SystemExit(f"clean control failed: {test}\n{clean.stdout}")
        print(f"CLEAN PASS {test}")
        anchor = before.encode()
        if original.count(anchor) != 1:
            raise SystemExit(f"mutation anchor is not unique: {test}")
        try:
            SOURCE.write_bytes(original.replace(anchor, after.encode(), 1))
            mutant = run(test)
            if mutant.returncode == 0 or f"--- FAIL: {test}" not in mutant.stdout or witness not in mutant.stdout:
                raise SystemExit(f"mutant escaped intended assertion: {test}\n{mutant.stdout}")
            print(f"MUTANT KILLED {test}")
        finally:
            SOURCE.write_bytes(original)
        if digest(SOURCE.read_bytes()) != original_sha:
            raise SystemExit("runtime source restoration mismatch")
    print(f"RESTORED SHA256 {original_sha}")


if __name__ == "__main__":
    main()
