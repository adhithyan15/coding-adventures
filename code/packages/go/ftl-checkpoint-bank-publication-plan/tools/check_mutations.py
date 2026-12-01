#!/usr/bin/env python3
"""Run named clean controls and bounded publication-plan mutants."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "plan.go"
GO = os.environ.get("GO", "go")
CASES = [
    (
        "authority-written-before-fragments",
        "TestCleanAuthorityLastControl",
        "authority must be last",
        "\tfor index, payload := range fragments {\n\t\twrites = append(writes, Write{Slot: reservation.Fragments[index], Payload: payload})\n\t}\n\twrites = append(writes, Write{Slot: reservation.Authority, Payload: authority})",
        "\twrites = append(writes, Write{Slot: reservation.Authority, Payload: authority})\n\tfor index, payload := range fragments {\n\t\twrites = append(writes, Write{Slot: reservation.Fragments[index], Payload: payload})\n\t}",
    ),
    (
        "authority-binds-full-frame-prefix",
        "TestCleanTrailingChecksumControl",
        "authority must bind trailing FTLC checksum",
        "binary.LittleEndian.Uint32(frame[len(frame)-ftlcheckpointrecord.ChecksumSize:])",
        "binary.LittleEndian.Uint32(frame[:4])",
    ),
    (
        "successor-authority-written-before-fragments",
        "TestCleanSuccessorAuthorityLastControl",
        "successor authority must be final write",
        "\tfor index, payload := range fragments {\n\t\twrites = append(writes, Write{Slot: reservation.Fragments[index], Payload: payload})\n\t}\n\twrites = append(writes, Write{Slot: reservation.Authority, Payload: authority})",
        "\twrites = append(writes, Write{Slot: reservation.Authority, Payload: authority})\n\tfor index, payload := range fragments {\n\t\twrites = append(writes, Write{Slot: reservation.Fragments[index], Payload: payload})\n\t}",
    ),
    (
        "drop-predecessor-lead-erase-count",
        "TestCleanSuccessorAuthorityRetainsPredecessorWearControl",
        "successor authority lost predecessor wear",
        "PredecessorLeadErases: predecessor.LeadErases",
        "PredecessorLeadErases: 0",
    ),
    (
        "framed-authority-written-before-fragments",
        "TestCleanFramedAuthorityLastControl",
        "framed authority must be final write",
        "\tfor index, payload := range fragments {\n\t\twrites = append(writes, Write{Slot: reservation.Fragments[index], Payload: payload})\n\t}\n\twrites = append(writes, Write{Slot: reservation.Authority, Payload: authority})",
        "\twrites = append(writes, Write{Slot: reservation.Authority, Payload: authority})\n\tfor index, payload := range fragments {\n\t\twrites = append(writes, Write{Slot: reservation.Fragments[index], Payload: payload})\n\t}",
    ),
    (
        "framed-authority-binds-checksum",
        "TestCleanFramedTrailingChecksumControl",
        "framed authority must bind trailing checkpoint checksum",
        "binary.LittleEndian.Uint32(frame[len(frame)-ftlcheckpointrecord.ChecksumSize:])",
        "binary.LittleEndian.Uint32(frame[:4])",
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
        raise SystemExit("plan.go was not restored byte-for-byte")
    print(f"runtime-sha256={digest}")


if __name__ == "__main__":
    main()
