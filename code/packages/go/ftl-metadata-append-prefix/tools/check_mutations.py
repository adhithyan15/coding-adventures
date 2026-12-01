#!/usr/bin/env python3
"""Run exact clean witnesses and controlled append-prefix mutants."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "append_prefix.go"
GO = os.environ.get("GO", "go")

CASES = [
    (
        "spent-page-advances",
        "TestCleanSpentPrefixControl",
        "spent page must not advance cursor",
        "return before, Spent, nil",
        "return before, Accepted, nil",
    ),
    (
        "programmed-after-hole-accepted",
        "TestCleanProgrammedAfterHoleControl",
        "programmed slot after first erased must be refused",
        "case ftlmappingrecordpage.Committed:\n\t\tif before.SeenErased {\n\t\t\treturn before, 0, ErrAppendPosition\n\t\t}",
        "case ftlmappingrecordpage.Committed:\n\t\tif false && before.SeenErased {\n\t\t\treturn before, 0, ErrAppendPosition\n\t\t}",
    ),
    (
        "validated-committed-after-hole-accepted",
        "TestCleanValidatedCommittedAfterHoleControl",
        "validated programmed slot after first erased must be refused",
        "case ftlmappingrecordpage.Committed:\n\t\tif before.SeenErased {\n\t\t\treturn before, 0, ErrAppendPosition\n\t\t}",
        "case ftlmappingrecordpage.Committed:\n\t\tif false && before.SeenErased {\n\t\t\treturn before, 0, ErrAppendPosition\n\t\t}",
    ),
    (
        "spent-frame-advances-cursor",
        "TestCleanValidatedSpentFrameControl",
        "spent slot advanced replay cursor",
        "return before, Spent, nil",
        "next, _, err := admitCommitted(before.Cursor)\n\t\tif err != nil {\n\t\t\treturn before, 0, err\n\t\t}\n\t\tafter := before\n\t\tafter.Cursor = next\n\t\treturn after, Accepted, nil",
    ),
]


def run(test: str, marker: str, expected_pass: bool) -> None:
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
    killed = (
        result.returncode != 0
        and f"--- FAIL: {test}" in result.stdout
        and marker in result.stdout
    )
    if (expected_pass and not passed) or (not expected_pass and not killed):
        print(result.stdout, file=sys.stderr)
        raise SystemExit(f"unexpected mutation result for {test}")
    print(f"{test}: {'PASS' if expected_pass else 'EXPECTED-FAIL'}")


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
        raise SystemExit("append_prefix.go was not restored byte-for-byte")
    print(f"runtime-sha256={digest}")


if __name__ == "__main__":
    main()
