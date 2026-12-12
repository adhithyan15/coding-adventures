#!/usr/bin/env python3
"""Run clean witnesses and named mixed-codec dispatch mutants."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "mixed_checkpoint.go"
GO = os.environ.get("GO", "go")


def run(name: str, pattern: str, marker: str, expected_pass: bool) -> None:
    result = subprocess.run(
        [GO, "test", "-v", "-count=1", "-run", f"^{pattern}$", "./..."],
        check=False,
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        env={**os.environ, "GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=1"},
    )
    passed = result.returncode == 0 and f"--- PASS: {pattern}" in result.stdout
    killed = result.returncode != 0 and marker in result.stdout
    if (expected_pass and not passed) or (not expected_pass and not killed):
        print(result.stdout, file=sys.stderr)
        raise SystemExit(f"unexpected result for {name}")
    print(f"{name}: {'PASS' if expected_pass else 'EXPECTED-FAIL'}")


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    try:
        run("clean-version-selection", "TestEveryVersionByteUsesExactlyOneLowerCodec", "version=1 DeclaredLength=", True)
        old = b"prefix[4] == byte(LeadIntent)"
        new = b"true"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("declared-length selection anchor not found")
        SOURCE.write_bytes(mutated)
        run("declared-length-version-bypass-mutant", "TestEveryVersionByteUsesExactlyOneLowerCodec", "version=1 DeclaredLength=", False)
        SOURCE.write_bytes(original)

        run("clean-terminal-rank", "TestPortableCheckpointProjectionsAndRanks", "lead-empty-owners-bank-a", True)
        old = b"MixedSequence: record.Last.Sequence,"
        new = b"MixedSequence: 0,"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("lead sequence projection anchor not found")
        SOURCE.write_bytes(mutated)
        run("lead-terminal-rank-bypass-mutant", "TestPortableCheckpointProjectionsAndRanks", "lead-empty-owners-bank-a", False)
        SOURCE.write_bytes(original)
    finally:
        SOURCE.write_bytes(original)
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("mixed_checkpoint.go was not restored byte-for-byte")
    print(f"runtime-sha256={digest}")


if __name__ == "__main__":
    main()
