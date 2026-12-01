#!/usr/bin/env python3
"""Run exact clean controls and ordered-publication mutants."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "publish.go"
GO = os.environ.get("GO", "go")
CASES = [
    (
        "program-before-preflight",
        "TestCleanPreflightBeforeProgramControl",
        "programmed before complete bank scan",
        "\tfor _, slot := range reservation.Fragments {",
        "\t_, _ = program(plan.Writes[0].Slot, plan.Writes[0].Payload)\n\tfor _, slot := range reservation.Fragments {",
    ),
    (
        "advance-after-lost-ack",
        "TestCleanLostAckStopsControl",
        "advanced after lost ack",
        "\t\tif !acknowledged {\n\t\t\treturn receipt, ErrProgramUnacknowledged\n\t\t}",
        "\t\tif !acknowledged {\n\t\t\tcontinue\n\t\t}",
    ),
    (
        "successor-skip-unused-suffix-preflight",
        "TestCleanSuccessorScansUnusedSuffixControl",
        "dirty unused suffix accepted",
        "\tfor _, slot := range reservation.Suffix {",
        "\tfor _, slot := range reservation.Suffix[:0] {",
    ),
    (
        "successor-authority-before-fragments",
        "TestCleanSuccessorAuthorityLastControl",
        "successor authority was not programmed after fragments",
        "\tfor _, write := range plan.Writes {",
        "\twrites := append([]ftlcheckpointbankpublicationplan.Write(nil), plan.Writes...)\n\tfor left, right := 0, len(writes)-1; left < right; left, right = left+1, right-1 {\n\t\twrites[left], writes[right] = writes[right], writes[left]\n\t}\n\tfor _, write := range writes {",
    ),
    (
        "framed-successor-skip-unused-suffix-preflight",
        "TestCleanFramedSuccessorScansUnusedSuffixControl",
        "framed dirty suffix",
        "\tfor _, slot := range reservation.Suffix {",
        "\tfor _, slot := range reservation.Suffix[:0] {",
    ),
    (
        "framed-successor-authority-before-fragments",
        "TestCleanFramedSuccessorAuthorityLastControl",
        "framed authority order",
        "\tfor _, write := range plan.Writes {",
        "\twrites := append([]ftlcheckpointbankpublicationplan.Write(nil), plan.Writes...)\n\tfor left, right := 0, len(writes)-1; left < right; left, right = left+1, right-1 {\n\t\twrites[left], writes[right] = writes[right], writes[left]\n\t}\n\tfor _, write := range writes {",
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
        raise SystemExit("publish.go was not restored byte-for-byte")
    print(f"runtime-sha256={digest}")


if __name__ == "__main__":
    main()
