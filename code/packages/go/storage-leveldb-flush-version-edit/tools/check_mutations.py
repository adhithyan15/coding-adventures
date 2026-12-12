#!/usr/bin/env python3
"""Behavioral controls for flush VersionEdit scalar policies."""
from __future__ import annotations

import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "plan.go"


def run(name: str, before: str, after: str, test: str, witness: str) -> None:
    original = SOURCE.read_text()
    if original.count(before) != 1:
        raise SystemExit(f"{name}: expected one mutation anchor, found {original.count(before)}")
    try:
        SOURCE.write_text(original.replace(before, after, 1))
        result = subprocess.run(
            ["go", "test", "-count=1", "-run", test, "./..."],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0:
            raise SystemExit(f"{name}: mutant unexpectedly passed")
        if test not in result.stdout or witness not in result.stdout:
            raise SystemExit(f"{name}: failed unexpectedly:\n{result.stdout}")
        print(f"PASS {name}: {test} observed {witness}")
    finally:
        SOURCE.write_text(original)


def main() -> None:
    run(
        "persist-live-active-sequence",
        "Value: input.ActiveSequence},\n\t}\n\tif !input.HasTable",
        "Value: input.FlushCutoff},\n\t}\n\tif !input.HasTable",
        "TestComposeEmitsExactCanonicalEmptyFlushScalars",
        "LastSequence",
    )
    run(
        "clear-covered-previous-log",
        "Value: 0},\n\t\tNextFileNumber:",
        "Value: input.Prior.PrevLogNumber},\n\t\tNextFileNumber:",
        "TestComposeEmitsExactCanonicalEmptyFlushScalars",
        "PrevLogNumber",
    )


if __name__ == "__main__":
    main()
