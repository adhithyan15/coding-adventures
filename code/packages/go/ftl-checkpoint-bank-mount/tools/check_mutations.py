#!/usr/bin/env python3
"""Run exact named controls for owner projection and selected-bank isolation."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "mount.go"
GO = os.environ.get("GO", "go")
CASES = [
    (
        "drop-accepted-mapping",
        "TestCleanAcceptedMappingProjectionControl",
        "mounted state=",
        "if observation.Family == ftlmetadatarecordslot.Mapping {",
        "if false && observation.Family == ftlmetadatarecordslot.Mapping {",
    ),
    (
        "read-nonselected-suffix",
        "TestCleanAcceptedMappingProjectionControl",
        "mount must not read the nonselected suffix",
        "bank := ftlcheckpointlayout.Bank(candidate.Authority.Bank)",
        "bank := ftlcheckpointlayout.Bank(candidate.Authority.Bank ^ 1)",
    ),
    (
        "count-checkpoint-intent-as-new-suffix",
        "TestCleanExactRetryIsNotCountedAgainControl",
        "exact retry must not be counted twice",
        "\tvar suffixIntents []ftleraseroleevidence.RetainedIntent",
        "\tsuffixIntents := make([]ftleraseroleevidence.RetainedIntent, 0)\n\tif candidate.Checkpoint.HasLast && candidate.Checkpoint.Last.Family == ftlmetadatarecordslot.EraseIntent {\n\t\tsuffixIntents = append(suffixIntents, detachIntent(candidate.Checkpoint.Last.EraseIntent))\n\t}",
    ),
    (
        "drop-intent-before-later-mapping",
        "TestCleanIntentAfterMappingControl",
        "intent after later mapping was dropped",
        "\t\tif observation.Family == ftlmetadatarecordslot.Mapping {\n\t\t\tmappings = append(mappings, observation.Mapping)",
        "\t\tif observation.Family == ftlmetadatarecordslot.Mapping {\n\t\t\tsuffixIntents = nil\n\t\t\tmappings = append(mappings, observation.Mapping)",
    ),
    (
        "scan-predecessor-suffix",
        "TestCleanVersionedMountDoesNotScanPredecessorControl",
        "predecessor bank was scanned",
        "bank := ftlcheckpointlayout.Bank(candidate.Authority.Bank)",
        "bank := ftlcheckpointlayout.Bank(candidate.Authority.Bank ^ 1)",
    ),
    (
        "return-partial-versioned-mount",
        "TestCleanVersionedMountNoPartialOnSuffixFaultControl",
        "suffix fault =",
        "if err != nil {\n\t\treturn zero, err\n\t}\n\treturn VersionedState{",
        "if err != nil {\n\t\treturn VersionedState{PredecessorGeneration: candidate.PredecessorGeneration, PredecessorLeadErases: candidate.PredecessorLeadErases}, err\n\t}\n\treturn VersionedState{",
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
        raise SystemExit(f"unexpected mutation result for {test}")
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
        raise SystemExit("mount.go was not restored byte-for-byte")
    print(f"runtime-sha256={digest}")


if __name__ == "__main__":
    main()
