#!/usr/bin/env python3
"""Run exact clean controls and two named leaf-chain mutations."""

from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "leaf_chain_scan.go"
MUTANTS = (
    (
        "TestCycleRefusalBeforeRepeatedRead",
        "cycle not stopped before repeat read:",
        "if prior == pageID {",
        "if false && prior == pageID {",
    ),
    (
        "TestChainOrderAcrossEmptyLeaves",
        "boundary not rejected atomically:",
        "bytes.Compare(previousLast, leaf.Entries[0].Key) >= 0",
        "bytes.Compare(previousLast, leaf.Entries[0].Key) > 0",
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
            raise SystemExit(f"clean witness failed: {test}\n{clean.stdout}")
        print(f"CLEAN PASS {test}")
        anchor = before.encode()
        if original.count(anchor) != 1:
            raise SystemExit(f"expected one anchored mutation site for {test}")
        try:
            SOURCE.write_bytes(original.replace(anchor, after.encode(), 1))
            mutated = run(test)
            if mutated.returncode == 0 or f"--- FAIL: {test}" not in mutated.stdout or witness not in mutated.stdout:
                raise SystemExit(f"mutant escaped its intended assertion: {test}\n{mutated.stdout}")
            print(f"MUTANT KILLED {test}")
        finally:
            SOURCE.write_bytes(original)
        if digest(SOURCE.read_bytes()) != original_sha:
            raise SystemExit("runtime source was not restored exactly")
    print(f"RESTORED SHA256 {original_sha}")


if __name__ == "__main__":
    main()
