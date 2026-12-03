#!/usr/bin/env python3
"""Run exact clean witnesses and controlled checkpoint-selection mutants."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "selection.go"
GO = os.environ.get("GO", "go")

CASES = [
    (
        "older-generation",
        "TestCleanSummaryChoosesHigherGenerationControl",
        "higher unsigned generation must be selected",
        [("if b.Generation > a.Generation {", "if b.Generation < a.Generation {")],
    ),
    (
        "mixed-sequence-regression",
        "TestCleanSummaryRejectsMixedSequenceRegressionControl",
        "newer summary must not regress mixed sequence",
        [("if newer.MixedSequence < older.MixedSequence {", "if newer.MixedSequence > older.MixedSequence {")],
    ),
    (
        "bank-read-error",
        "TestCleanReadErrorControl",
        "bank B read failure was not preserved",
        [(
            "b, hasB, err := ftlcheckpointbankreader.Read(layout, ftlmetadatacheckpointlayout.BankB, read)\n\tif err != nil {\n\t\treturn zero, err\n\t}",
            "b, hasB, err := ftlcheckpointbankreader.Read(layout, ftlmetadatacheckpointlayout.BankB, read)\n\tif err != nil {\n\t\treturn a, nil\n\t}",
        )],
    ),
    (
        "later-slot-incomplete",
        "TestSelectVersionedDefersOnlyExactLeadingIncompleteRefusal",
        "later incomplete refusal was deferred",
        [(
            "return attempt.err == ftlmetadataslotreader.ErrIncompleteErase &&\n\t\tattempt.readFirst && attempt.firstErr == ftlmetadataslotreader.ErrIncompleteErase",
            "return attempt.err == ftlmetadataslotreader.ErrIncompleteErase",
        )],
    ),
    (
        "predecessor-generation",
        "TestSelectVersionedRejectsV1AsEraseSuccessor",
        "v1 must not authorize predecessor erase",
        [(
            "return generation != 0 && summary.PredecessorGeneration != 0 && summary.PredecessorGeneration == generation-1",
            "return generation != 0",
        )],
    ),
    (
        "observed-wear",
        "TestSelectVersionedRejectsMismatchedLeadEraseCount",
        "wrong erase count refusal",
        [(
            "return err == nil && actual.IncompleteErase && actual.CompletedErases == expected",
            "return err == nil && actual.IncompleteErase",
        )],
    ),
    (
        "bank-read-reordering",
        "TestSelectVersionedAfterEveryPredecessorLeadErasePrefix",
        " read=",
        [
            (
                "a := readCandidateAttempt(area, ftlmetadatacheckpointlayout.BankA, read, readCandidate)",
                "a := readCandidateAttempt(area, ftlmetadatacheckpointlayout.BankB, read, readCandidate)",
            ),
            (
                "b := readCandidateAttempt(area, ftlmetadatacheckpointlayout.BankB, read, readCandidate)",
                "b := readCandidateAttempt(area, ftlmetadatacheckpointlayout.BankA, read, readCandidate)",
            ),
        ],
    ),
]


def mutate(original: bytes, replacements: list[tuple[str, str]]) -> bytes:
    result = original
    placeholders: list[tuple[bytes, bytes]] = []
    for index, (old, new) in enumerate(replacements):
        old_bytes = old.encode()
        if old_bytes not in result:
            raise SystemExit(f"mutation anchor not found: {old!r}")
        placeholder = f"__MUTATION_ANCHOR_{index}_7E09A8__".encode()
        result = result.replace(old_bytes, placeholder, 1)
        placeholders.append((placeholder, new.encode()))
    for placeholder, new in placeholders:
        result = result.replace(placeholder, new, 1)
    return result


def run(pattern: str, marker: str, expected: bool) -> None:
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
    killed = result.returncode != 0 and f"--- FAIL: {pattern}" in result.stdout and marker in result.stdout
    if (expected and not passed) or (not expected and not killed):
        print(result.stdout, file=sys.stderr)
        raise SystemExit(f"unexpected control result for {pattern}")
    print(f"{pattern}: {'PASS' if expected else 'EXPECTED-FAIL'}")


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    try:
        for name, pattern, marker, replacements in CASES:
            run(pattern, marker, True)
            SOURCE.write_bytes(mutate(original, replacements))
            run(pattern, marker, False)
            SOURCE.write_bytes(original)
    finally:
        SOURCE.write_bytes(original)
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("selection.go was not restored byte-for-byte")
    print(f"selection.go-sha256={digest}")


if __name__ == "__main__":
    main()
