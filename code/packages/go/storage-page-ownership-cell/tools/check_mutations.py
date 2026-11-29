#!/usr/bin/env python3
"""Run two exact ownership-cell refusal controls and named mutations."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "ownership_cell.go"
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update({"GOPROXY": "off", "GOFLAGS": "-p=1", "GOMAXPROCS": "2"})


def run(test: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test}$", "./..."],
        cwd=PACKAGE,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    cases = (
        (
            "TestAliasedCellIdentityRefused",
            "relative page identity",
            b"if binary.LittleEndian.Uint64(payload[8:16]) != uint64(pageID)+1 {",
            b"if false {",
            "ErrCellPageID",
        ),
        (
            "TestInvalidLifecycleBoundaryRefused",
            "lifecycle boundary",
            b"if err := storagepagelifecycle.Validate(state); err != nil {\n\t\treturn nil, err\n\t}",
            b"if err := error(nil); err != nil {\n\t\treturn nil, err\n\t}",
            "ErrState",
        ),
    )
    for test, label, anchor, replacement, witness in cases:
        clean = run(test)
        marker = f"--- PASS: {test}"
        if clean.returncode != 0 or marker not in clean.stdout:
            raise SystemExit(f"clean control failed: {test}\n{clean.stdout}")
        print(f"clean control PASS: {marker}")
        if original.count(anchor) != 1:
            raise SystemExit(f"mutation anchor is not unique: {label}")
        try:
            SOURCE.write_bytes(original.replace(anchor, replacement, 1))
            mutant = run(test)
            failed = f"--- FAIL: {test}"
            if mutant.returncode == 0 or failed not in mutant.stdout or witness not in mutant.stdout:
                raise SystemExit(f"mutation survived or witness missing: {label}\n{mutant.stdout}")
            print(f"mutant killed: {label}; {failed}; assertion={witness}")
        finally:
            SOURCE.write_bytes(original)
        if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
            raise SystemExit(f"runtime source failed to restore after {label}")
    print(f"DB13e4b3b2 controls passed; runtime sha256={digest}")


if __name__ == "__main__":
    main()
