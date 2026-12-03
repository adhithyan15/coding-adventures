#!/usr/bin/env python3
"""Prove the point-read fixtures reject three memtable ordering defects."""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "memtable.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        result = subprocess.run(
            [GO, "test", "-count=1", "-run", f"^{test}$", "."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill the mutant")
        print(f"PASS {name}")
    finally:
        SOURCE.write_text(original, encoding="utf-8")


run_mutation(
    "probe-uses-deletion-kind-instead-of-highest-kind",
    "snapshotSequence, internalkey.KindValue)",
    "snapshotSequence, internalkey.KindDeletion)",
    "TestSnapshotReadsReplacementDeletionAndKindOrder",
    "Get(snapshot=",
)
run_mutation(
    "accept-next-user-without-exact-user-key-check",
    "if !bytes.Equal(decoded.UserKey, userKey) {",
    "if false {",
    "TestEmptyPrefixAndArbitraryBinaryKeys",
    "Get(missing",
)
run_mutation(
    "ignore-deletion-marker-and-reveal-older-value",
    "decoded.Kind == internalkey.KindDeletion",
    "decoded.Kind == 255",
    "TestSnapshotReadsReplacementDeletionAndKindOrder",
    "Get(snapshot=2)",
)
