#!/usr/bin/env python3
"""Run named clean controls and bank-reader refusal mutations."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "bank_reader.go"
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
        run("clean-bank-identity-control", "TestBankAndDeclaredWidthAreCheckedBeforeFragments", "wrong bank authority", True)
        old = b"if binding.Authority.Bank != uint8(bank) {"
        new = b"if false && binding.Authority.Bank != uint8(bank) {"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("bank identity mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("bank-check-bypass-mutant", "TestBankAndDeclaredWidthAreCheckedBeforeFragments", "wrong bank authority", False)
        SOURCE.write_bytes(original)

        run("clean-checksum-binding-control", "TestTrailerAndMixedSequenceBinding", "equal-width trailer substitution", True)
        old = b"if trailer != binding.Authority.CheckpointChecksum {"
        new = b"if false && trailer != binding.Authority.CheckpointChecksum {"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("checkpoint checksum mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("checkpoint-checksum-bypass-mutant", "TestTrailerAndMixedSequenceBinding", "equal-width trailer substitution", False)
        SOURCE.write_bytes(original)

        run("clean-predecessor-evidence-control", "TestVersionedCandidateIncludesPredecessorEvidence", "versioned candidate =", True)
        old = b"Candidate:             Candidate{Authority: authority, Checkpoint: checkpoint},\n\t\tPredecessorGeneration: binding.PredecessorGeneration,"
        new = b"Candidate:             Candidate{Authority: authority, Checkpoint: checkpoint},\n\t\tPredecessorGeneration: 0,"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("predecessor evidence mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("drop-predecessor-evidence-mutant", "TestVersionedCandidateIncludesPredecessorEvidence", "versioned candidate =", False)
        SOURCE.write_bytes(original)

        run("clean-v2-decode-refusal-control", "TestVersionedReaderPropagatesAuthorityDecodeRefusal", "invalid v2 predecessor", True)
        old = b"binding, authorityState, err = ftlcheckpointauthoritypage.InspectVersioned(page)"
        new = b"binding.Authority, authorityState, err = ftlcheckpointauthoritypage.Inspect(page)"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("versioned authority dispatch mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("ignore-v2-authority-refusal-mutant", "TestVersionedReaderPropagatesAuthorityDecodeRefusal", "invalid v2 predecessor", False)
        SOURCE.write_bytes(original)

        run("clean-no-read-after-declaration-refusal", "TestReadVersionedFrameStopsAfterEarlierFragmentError", "first refusal consulted later coordinate", True)
        old = b"if err != nil {\n\t\treturn zero, nil, false, err\n\t}\n\treservation, err := layout.Reserve(bank, declared, 0)"
        new = b"if err != nil {\n\t\t_, _ = read(initial.Fragments[0])\n\t\treturn zero, nil, false, err\n\t}\n\treservation, err := layout.Reserve(bank, declared, 0)"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("post-declaration read mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("read-after-declaration-refusal-mutant", "TestReadVersionedFrameStopsAfterEarlierFragmentError", "first refusal consulted later coordinate", False)
        SOURCE.write_bytes(original)

        run("clean-raw-trailer-refusal", "TestReadVersionedFrameChecksAuthorityBeforeRemainingFragments", "wrong_trailer", True)
        old = b"if trailer != binding.Authority.CheckpointChecksum {"
        new = b"if false && trailer != binding.Authority.CheckpointChecksum {"
        mutated = original.replace(old, new, 1)
        if mutated == original:
            raise SystemExit("raw authority trailer mutation anchor not found")
        SOURCE.write_bytes(mutated)
        run("raw-trailer-bypass-mutant", "TestReadVersionedFrameChecksAuthorityBeforeRemainingFragments", "wrong_trailer", False)
        SOURCE.write_bytes(original)
    finally:
        SOURCE.write_bytes(original)
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("bank_reader.go was not restored byte-for-byte")
    print(f"runtime-sha256={digest}")


if __name__ == "__main__":
    main()
