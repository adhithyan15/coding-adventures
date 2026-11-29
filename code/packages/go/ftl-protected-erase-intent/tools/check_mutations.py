#!/usr/bin/env python3
"""Verify the two h2a provenance fields with clean-controlled source edits."""

from __future__ import annotations

import os
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "protected_erase_intent.go"
ENV = os.environ | {
    "PATH": "/workspace/scratch/db-go.09H7UF/go/bin:" + os.environ.get("PATH", ""),
    "GOTOOLCHAIN": "local",
    "GOPROXY": "off",
    "GOCACHE": "/workspace/scratch/db05d2a-go-cache",
    "GOTMPDIR": "/tmp/db05e3b3h2a-go",
    "GOMAXPROCS": "2",
    "GOFLAGS": "-p=1",
}


def main() -> None:
    original = SOURCE.read_text(encoding="utf-8")
    controls = [
        (
            "expected-sequence",
            "Qualify(geometry, sequence, record.Slot.EraseIntent, target)",
            "Qualify(geometry, record.Slot.EraseIntent.Sequence, record.Slot.EraseIntent, target)",
            "TestBindForwardsQualifierErrorsAndZeroValue/intent_sequence",
            "want zero binding and erase intent sequence does not match",
        ),
        (
            "metadata-generation",
            "MetadataCompletedErases: record.CompletedErases,",
            "MetadataCompletedErases: record.Slot.EraseIntent.CompletedErases,",
            "TestBindKeepsMetadataGenerationSeparate",
            "metadata provenance generation was substituted",
        ),
        (
            "target-generation",
            "if intent.CompletedErases != capture.CompletedErases {",
            "if intent.CompletedErases == capture.CompletedErases {",
            "TestCheckCapturedIntentRejectsTargetGenerationDrift",
            "target generation mismatch not detected",
        ),
        (
            "stale-bit-comparison",
            "if stale != capture.Stale[page] {",
            "if stale != intent.Stale[page] {",
            "TestCheckCapturedIntentRejectsStaleRoleDrift",
            "stale role mismatch not detected",
        ),
    ]
    try:
        for name, old, new, selected_test, witness in controls:
            if original.count(old) != 1:
                raise SystemExit(f"{name}: expected exactly one source anchor")
            SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
            completed = subprocess.run(
                ["go", "test", "-count=1", "-run", f"^{selected_test}$", "./..."],
                cwd=ROOT,
                env=ENV,
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                check=False,
            )
            output = completed.stdout
            if completed.returncode == 0 or f"--- FAIL: {selected_test}" not in output or witness not in output:
                raise SystemExit(f"{name}: mutant did not fail its named witness\n{output}")
            print(f"KILLED {name}: {selected_test}: {witness}")
            SOURCE.write_text(original, encoding="utf-8")
    finally:
        SOURCE.write_text(original, encoding="utf-8")

    completed = subprocess.run(
        ["go", "test", "-count=1", "./..."],
        cwd=ROOT,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    if completed.returncode != 0:
        raise SystemExit(f"clean control failed\n{completed.stdout}")
    print("PASS clean package control")


if __name__ == "__main__":
    main()
