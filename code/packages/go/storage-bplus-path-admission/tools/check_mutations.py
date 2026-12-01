#!/usr/bin/env python3
"""Run exact clean controls for captured route links and leaf ranges."""

from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "path_admission.go"
CONTROLS = (
    (
        "TestPathAdmissionErrorOrderAndExactLowerErrors",
        "link before range:",
        "if selectedPageID != nextPageID {",
        "if false && selectedPageID != nextPageID {",
    ),
    (
        "TestPathAdmissionChecksEveryLeafKey",
        "leaf entry outside selected range accepted:",
        "if !insideRange(entry.Key, lower, hasLower, upper, hasUpper) {",
        "if false && !insideRange(entry.Key, lower, hasLower, upper, hasUpper) {",
    ),
)


def digest(data: bytes) -> str:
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
    original_sha = digest(original)
    for test_name, witness, before, after in CONTROLS:
        clean = run(test_name)
        if clean.returncode or f"--- PASS: {test_name}" not in clean.stdout:
            raise SystemExit(f"clean control failed: {test_name}\n{clean.stdout}")
        print(f"CLEAN PASS {test_name}")
        anchor = before.encode()
        if original.count(anchor) != 1:
            raise SystemExit(f"mutation anchor is not unique: {test_name}")
        try:
            SOURCE.write_bytes(original.replace(anchor, after.encode(), 1))
            mutant = run(test_name)
            if mutant.returncode == 0 or f"--- FAIL: {test_name}" not in mutant.stdout or witness not in mutant.stdout:
                raise SystemExit(f"mutant escaped intended witness: {test_name}\n{mutant.stdout}")
            print(f"MUTANT KILLED {test_name}")
        finally:
            SOURCE.write_bytes(original)
        if digest(SOURCE.read_bytes()) != original_sha:
            raise SystemExit("runtime source did not restore byte-identically")
    print(f"RESTORED SHA256 {original_sha}")


if __name__ == "__main__":
    main()
