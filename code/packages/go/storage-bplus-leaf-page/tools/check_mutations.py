#!/usr/bin/env python3
"""Run clean-controlled, named B+ leaf mutation witnesses."""

from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "bplus_leaf_page.go"
MUTANTS = (
    (
        "TestDuplicateKeyRejected",
        "duplicate key accepted: expected nil page and ErrKeyOrder",
        "bytes.Compare(leaf.Entries[i-1].Key, entry.Key) >= 0",
        "bytes.Compare(leaf.Entries[i-1].Key, entry.Key) > 0",
    ),
    (
        "TestLinkUsesHeaderBytesEightThroughFifteen",
        "link bytes [8:16] =",
        "header[8:16], uint64(leaf.NextPage)+1",
        "header[7:15], uint64(leaf.NextPage)+1",
    ),
)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(test_name: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["go", "test", "-count=1", "-v", "-run", f"^{test_name}$", "./..."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
        env=os.environ.copy(),
    )


def require_clean(test_name: str) -> None:
    result = run(test_name)
    marker = f"--- PASS: {test_name}"
    if result.returncode or marker not in result.stdout:
        raise SystemExit(f"clean control failed: {test_name}\n{result.stdout}")
    print(f"CLEAN PASS {test_name}")


def main() -> None:
    original = SOURCE.read_bytes()
    original_hash = digest(original)
    for test_name, witness, before, after in MUTANTS:
        require_clean(test_name)
        old = before.encode()
        if original.count(old) != 1:
            raise SystemExit(f"mutation anchor is not unique for {test_name}")
        try:
            SOURCE.write_bytes(original.replace(old, after.encode(), 1))
            result = run(test_name)
            expected_failure = f"--- FAIL: {test_name}"
            if result.returncode == 0 or expected_failure not in result.stdout or witness not in result.stdout:
                raise SystemExit(f"mutant escaped intended witness: {test_name}\n{result.stdout}")
            print(f"MUTANT KILLED {test_name}")
        finally:
            SOURCE.write_bytes(original)
        if digest(SOURCE.read_bytes()) != original_hash:
            raise SystemExit("runtime source was not restored byte-identically")
    print(f"RESTORED SHA256 {original_hash}")


if __name__ == "__main__":
    main()
