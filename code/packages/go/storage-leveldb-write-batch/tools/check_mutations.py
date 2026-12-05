#!/usr/bin/env python3
"""Check WriteBatch count precedence and detached field ownership."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "write_batch.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-write-batch-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "write_batch.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8"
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


mutation(
    "declared-count-refused-before-tag",
    "if uint64(declaredCount) > uint64(maxOperations) {\n\t\treturn Batch{}, ErrTooManyOperations\n\t}",
    "if uint64(declaredCount) > uint64(maxOperations) {\n\t\treturn Batch{}, ErrCountMismatch\n\t}",
    "TestDecodeHeaderAndCountPrecedence",
    "declared count before tag",
)
mutation(
    "copy-operation-fields",
    "operations[index].Key = bytes.Clone(operations[index].Key)",
    "operations[index].Key = operations[index].Key",
    "TestDecodePreservesFullSequenceAndOrderedDetachedOperations",
    "result aliases input",
)
mutation(
    "encoder-count-limit-precedes-operation-kind",
    "if count > uint64(maxOperations) || count > uint64(^uint32(0)) {",
    "if false || count > uint64(^uint32(0)) {",
    "TestEncodeAdmissionAndFieldRefusalOrder",
    "count_limit_before_kind",
)
mutation(
    "encoder-rejects-nonempty-delete-value",
    "if operation.Kind == Delete && len(operation.Value) != 0 {",
    "if false {",
    "TestEncodeAdmissionAndFieldRefusalOrder",
    "delete_nonempty_value",
)
mutation(
    "encoder-preflights-before-result-allocation",
    "totalBytes := headerBytes",
    "totalBytes := headerBytes\n\tbatch.Operations[0].Value = make([]byte, 1<<20)",
    "TestEncodeLateRefusalDoesNotAllocatePartialWire",
    "late preflight refusal allocated",
)
