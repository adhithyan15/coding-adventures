#!/usr/bin/env python3
"""Run clean bank-reader witnesses and named composition mutants."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "reader.go"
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
        run("clean-sequence-authority-control", "TestReadRejectsWrongMixedSequence", "mixed sequence mismatch", True)
        old = b"if checkpoint.MixedSequence != frame.Authority.MixedSequence {"
        new = b"if false && checkpoint.MixedSequence != frame.Authority.MixedSequence {"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("mixed sequence comparison anchor not found")
        SOURCE.write_bytes(mutated)
        run("omit-sequence-comparison-mutant", "TestReadRejectsWrongMixedSequence", "mixed sequence mismatch", False)
        SOURCE.write_bytes(original)

        run("clean-version-two-codec-control", "TestReadUsesLeadCodecForVersionTwo", "version-two candidate", True)
        old = b"checkpoint, err := ftlmetadatamixedcheckpoint.Decode(frame.Bytes)"
        new = b"frame.Bytes[4] = 1\n\tcheckpoint, err := ftlmetadatamixedcheckpoint.Decode(frame.Bytes)"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("mixed codec selection anchor not found")
        SOURCE.write_bytes(mutated)
        run("force-legacy-codec-for-v2-mutant", "TestReadUsesLeadCodecForVersionTwo", "version-two candidate", False)
        SOURCE.write_bytes(original)
    finally:
        SOURCE.write_bytes(original)
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("reader.go was not restored byte-for-byte")
    print(f"runtime-sha256={digest}")


if __name__ == "__main__":
    main()
