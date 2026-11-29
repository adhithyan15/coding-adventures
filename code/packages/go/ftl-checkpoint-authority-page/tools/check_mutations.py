#!/usr/bin/env python3
"""Run named clean controls and authority-page physical mutants."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "authority_page.go"
GO = os.environ.get("GO", "go")


def run(name: str, pattern: str, marker: str, expected_pass: bool) -> None:
    result = subprocess.run(
        [GO, "test", "-v", "-count=1", "-run", f"^{pattern}$", "./..."],
        check=False, cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        env={**os.environ, "GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=1"},
    )
    passed = result.returncode == 0 and f"--- PASS: {pattern}" in result.stdout
    killed = result.returncode != 0 and f"--- FAIL: {pattern}" in result.stdout and marker in result.stdout
    if (expected_pass and not passed) or (not expected_pass and not killed):
        print(result.stdout, file=sys.stderr)
        raise SystemExit(f"unexpected result for {name}")
    print(f"{name}: {'PASS' if expected_pass else 'EXPECTED-FAIL'}")


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    try:
        run("clean-marker-control", "TestMarkerGateCleanControl", "payload-without-marker must remain Spent", True)
        old = b"return nandpageprogramcuts.Apply(SlotSize, before, slot[:], cut)"
        new = b"""outcome, err := nandpageprogramcuts.Apply(SlotSize, before, slot[:], cut)
\tif err == nil && cut.Kind == nandpageprogramcuts.AfterPrefix && cut.PrefixBytes > 0 {
\t\toutcome.State.Bytes[SlotSize-1] = 0
\t}
\treturn outcome, err"""
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("early-marker mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("marker-before-payload-mutant", "TestMarkerGateCleanControl", "payload-without-marker must remain Spent", False)
        SOURCE.write_bytes(original)

        run("clean-decoder-control", "TestAuthorityDecoderCleanControl", "committed authority must decode", True)
        old = b"record, err := ftlcheckpointbankauthority.Decode(frame[:])"
        new = old + b"\n\trecord, err = ftlcheckpointbankauthority.Record{}, nil"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("authority-decoder mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("authority-decoder-bypass-mutant", "TestAuthorityDecoderCleanControl", "committed authority must decode", False)
        SOURCE.write_bytes(original)

        run("clean-spent-successor-control", "TestSuccessorSpentPageDoesNotDecodeControl", "spent successor payload must not be decoded", True)
        old = b"if state != ftlmappingrecordpage.Committed {\n\t\treturn zero, state, nil\n\t}\n\tif frame[4] == 2 {"
        new = b"if false && state != ftlmappingrecordpage.Committed {\n\t\treturn zero, state, nil\n\t}\n\tif frame[4] == 2 {"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("spent-successor-gate mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("decode-spent-successor-mutant", "TestSuccessorSpentPageDoesNotDecodeControl", "spent successor payload must not be decoded", False)
        SOURCE.write_bytes(original)

        run("clean-successor-version-routing-control", "TestSuccessorVersionRoutingControl", "successor authority must decode", True)
        old = b"if frame[4] == 2 {"
        new = b"if false && frame[4] == 2 {"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("successor-version-dispatch mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("route-v2-to-v1-mutant", "TestSuccessorVersionRoutingControl", "successor authority must decode", False)
        SOURCE.write_bytes(original)
    finally:
        SOURCE.write_bytes(original)
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("authority_page.go was not restored byte-for-byte")
    print(f"runtime-sha256={digest}")


if __name__ == "__main__":
    main()
