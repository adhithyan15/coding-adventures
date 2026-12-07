#!/usr/bin/env python3
"""Check memtable point lookup and batch atomicity mutation controls."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO = os.environ.get("GO", "go")


def run_mutation(
    name: str, source_path: Path, old: str, new: str, test: str, marker: str
) -> None:
    original = source_path.read_text(encoding="utf-8")
    if original.count(old) < 1:
        raise SystemExit(f"{name}: source anchor is missing")
    with tempfile.TemporaryDirectory(prefix="versioned-memtable-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / source_path.name
        overlay = root / "overlay.json"
        mutated.write_text(original.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(source_path): str(mutated)}}), encoding="utf-8"
        )
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


memtable = PACKAGE / "memtable.go"
run_mutation(
    "probe-uses-deletion-kind-instead-of-highest-kind",
    memtable,
    "snapshotSequence, internalkey.KindValue)",
    "snapshotSequence, internalkey.KindDeletion)",
    "TestSnapshotReadsReplacementDeletionAndKindOrder",
    "Get(snapshot=",
)
run_mutation(
    "accept-next-user-without-exact-user-key-check",
    memtable,
    "if !bytes.Equal(decoded.UserKey, userKey) {",
    "if false {",
    "TestEmptyPrefixAndArbitraryBinaryKeys",
    "Get(missing",
)
run_mutation(
    "ignore-deletion-marker-and-reveal-older-value",
    memtable,
    "decoded.Kind == internalkey.KindDeletion",
    "decoded.Kind == 255",
    "TestSnapshotReadsReplacementDeletionAndKindOrder",
    "Get(snapshot=2)",
)

batch = PACKAGE / "memtable.go"
run_mutation(
    "late-batch-refusal-remains-atomic",
    batch,
    "if err != nil {\n\t\t\treturn PreparedBatch{}, err\n\t\t}\n\t\tprepared = append(prepared, record{internalKey: encoded, value: mutation.Value})",
    "if err != nil {\n\t\t\tcontinue\n\t\t}\n\t\tprepared = append(prepared, record{internalKey: encoded, value: mutation.Value})",
    "TestPrepareBatchLateRefusalIsAtomicAndEmptyInstallationIsANoop",
    "late preparation error=",
)
run_mutation(
    "prepared-values-are-detached-before-installation",
    batch,
    "prepared[index].value = bytes.Clone(prepared[index].value)",
    "prepared[index].value = prepared[index].value",
    "TestPrepareBatchDetachesInputsAndCanBeInstalledMoreThanOnce",
    "prepared value was not detached",
)
run_mutation(
    "empty-batch-does-not-configure-zero-value",
    batch,
    "if len(mutations) == 0 {\n\t\treturn nil\n\t}",
    "if len(mutations) == 0 {\n\t\tif m.entries == nil {\n\t\t\tm.entries = newEntryIndex()\n\t\t}\n\t\treturn nil\n\t}",
    "TestApplyBatchNilAndEmptyBehavior",
    "configured=true",
)
