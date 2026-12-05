#!/usr/bin/env python3
"""Run named codec-precedence and mixed-rank publication controls."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "publication_plan.go"
GO = os.environ.get("GO", "go")
CASES = [
    (
        "ignore-mixed-codec-refusal",
        "TestComposeSuccessorCodecRefusalPrecedesLayoutAndAuthority",
        "codec refusal precedes",
        "\tif err != nil {\n\t\treturn ftlcheckpointbankpublicationplan.Plan{}, err\n\t}",
        "\tif false && err != nil {\n\t\treturn ftlcheckpointbankpublicationplan.Plan{}, err\n\t}",
    ),
    (
        "bind-wrong-mixed-sequence",
        "TestCleanMixedSequenceControl",
        "successor authority sequence must match decoded frame",
        "checkpoint.MixedSequence,",
        "checkpoint.MixedSequence + 1,",
    ),
]


def run(test: str, marker: str, clean: bool) -> None:
    result = subprocess.run(
        [GO, "test", "-v", "-count=1", "-run", f"^{test}$", "./..."],
        check=False,
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        env={**os.environ, "GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off", "GOFLAGS": "-p=1"},
    )
    passed = result.returncode == 0 and f"--- PASS: {test}" in result.stdout
    killed = result.returncode != 0 and f"--- FAIL: {test}" in result.stdout and marker in result.stdout
    if (clean and not passed) or (not clean and not killed):
        print(result.stdout, file=sys.stderr)
        raise SystemExit(f"unexpected result for {test}")
    print(f"{test}: {'PASS' if clean else 'EXPECTED-FAIL'}")


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    try:
        for name, test, marker, old, new in CASES:
            run(test, marker, True)
            mutated = original.replace(old.encode(), new.encode(), 1)
            if mutated == original:
                raise SystemExit(f"{name}: mutation anchor not found")
            SOURCE.write_bytes(mutated)
            run(test, marker, False)
            SOURCE.write_bytes(original)
    finally:
        SOURCE.write_bytes(original)
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("publication_plan.go was not restored byte-for-byte")
    print(f"runtime-sha256={digest}")


if __name__ == "__main__":
    main()
