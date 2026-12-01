#!/usr/bin/env python3
"""Run exact clean controls and root-transaction safety mutations."""

from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "transaction.go"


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
    controls = (
        (
            "TestOccupiedSplitAllocationTargetNeverOverwritten",
            "ASSERT: occupied split target was overwritten",
            b"if !allZero(page) {",
            b"if len(page) == 0 {",
        ),
        (
            "TestSplitTransactionIncludesCatalogSwitch",
            "ASSERT: split transaction omitted catalog switch",
            b"storagewalreadycommit.Commit(device, log, data, checkpoint, epoch, txID, plan.Images)",
            b"storagewalreadycommit.Commit(device, log, data, checkpoint, epoch, txID, plan.Images[:len(plan.Images)-1])",
        ),
    )
    for test_name, witness, before, after in controls:
        clean = run(test_name)
        if clean.returncode or f"--- PASS: {test_name}" not in clean.stdout:
            raise SystemExit(f"clean control did not pass {test_name}\n{clean.stdout}")
        print(f"CLEAN PASS {test_name}")
        if original.count(before) != 1 and test_name == controls[0][0]:
            raise SystemExit(f"expected one mutation anchor for {test_name}")
        try:
            mutated = original
            if test_name == "TestSplitTransactionIncludesCatalogSwitch":
                index = original.rfind(before)
                if index < 0 or original.count(before) != 2:
                    raise SystemExit("expected two commit calls before catalog mutation")
                mutated = original[:index] + after + original[index + len(before):]
            else:
                mutated = original.replace(before, after, 1)
            SOURCE.write_bytes(mutated)
            mutant = run(test_name)
            if mutant.returncode == 0 or f"--- FAIL: {test_name}" not in mutant.stdout or witness not in mutant.stdout:
                raise SystemExit(f"mutant survived or missed witness: {test_name}\n{mutant.stdout}")
            print(f"MUTANT KILLED {test_name}")
        finally:
            SOURCE.write_bytes(original)
        if sha(SOURCE.read_bytes()) != original_sha:
            raise SystemExit("runtime source was not restored exactly")
    print(f"RESTORED SHA256 {original_sha}")


if __name__ == "__main__":
    main()
