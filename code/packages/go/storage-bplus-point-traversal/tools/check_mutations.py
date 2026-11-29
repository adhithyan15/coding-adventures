#!/usr/bin/env python3
"""Run clean-controlled path ordinal, refusal, cycle, and routing mutants."""

from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "traversal.go"
MUTANTS = (
    (
        "TestCapturePathRetainsOrdinalAndDetachedImages",
        'query "a": path=',
        "ChildOrdinal: child.Ordinal,",
        "ChildOrdinal:       child.Ordinal + 1,",
    ),
    (
        "TestCapturePathFailureReturnsZero",
        "partial path escaped refusal",
        "if err != nil {\n\t\treturn Path{}, err\n\t}\n\treturn path, nil",
        "if err != nil {\n\t\treturn path, err\n\t}\n\treturn path, nil",
    ),
    (
        "TestCycleStopsBeforeRepeatedRead",
        "cycle did not stop before repeat read:",
        "if previous == child.PageID {",
        "if false && previous == child.PageID {",
    ),
    (
        "TestLookupUsesSelectedChild",
        "wrong child selected:",
        "pageID = child.PageID",
        "pageID = child.PageID - 1",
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
            raise SystemExit(f"expected one anchored mutation site for {test}")
        try:
            SOURCE.write_bytes(original.replace(anchor, after.encode(), 1))
            mutated = run(test)
            if mutated.returncode == 0 or f"--- FAIL: {test}" not in mutated.stdout or witness not in mutated.stdout:
                raise SystemExit(f"mutant escaped intended assertion: {test}\n{mutated.stdout}")
            print(f"MUTANT KILLED {test}")
        finally:
            SOURCE.write_bytes(original)
        if digest(SOURCE.read_bytes()) != original_sha:
            raise SystemExit("runtime source failed exact restoration")
    print(f"RESTORED SHA256 {original_sha}")


if __name__ == "__main__":
    main()
