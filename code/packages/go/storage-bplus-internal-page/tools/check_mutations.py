#!/usr/bin/env python3
"""Run two exact, clean-controlled internal-page mutations."""

from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "bplus_internal_page.go"
MUTANTS = (
    (
        "TestZeroChildWireRejected",
        "zero child wire accepted: expected zero Internal and ErrChildPage",
        "if wire == 0 || wire > maximumPortableChildWire",
        "if wire > maximumPortableChildWire",
    ),
    (
        "TestDecodeReadsRightChildFromEntrySlot",
        "wrong right child slot:",
        "range slots[1:]",
        "range slots[:len(slots)-1]",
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
        pass_marker = f"--- PASS: {test_name}"
        if clean.returncode or pass_marker not in clean.stdout:
            raise SystemExit(f"clean control did not pass {test_name}\n{clean.stdout}")
        print(f"CLEAN PASS {test_name}")
        anchor = before.encode()
        if original.count(anchor) != 1:
            raise SystemExit(f"expected one mutation anchor for {test_name}")
        try:
            SOURCE.write_bytes(original.replace(anchor, after.encode(), 1))
            mutated = run(test_name)
            fail_marker = f"--- FAIL: {test_name}"
            if mutated.returncode == 0 or fail_marker not in mutated.stdout or witness not in mutated.stdout:
                raise SystemExit(f"mutant survived or failed outside its witness: {test_name}\n{mutated.stdout}")
            print(f"MUTANT KILLED {test_name}")
        finally:
            SOURCE.write_bytes(original)
        if sha(SOURCE.read_bytes()) != original_sha:
            raise SystemExit("runtime source was not restored exactly")
    print(f"RESTORED SHA256 {original_sha}")


if __name__ == "__main__":
    main()
