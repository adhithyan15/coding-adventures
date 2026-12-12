#!/usr/bin/env python3
"""Check WAL report refusal and empty-batch sequence controls."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "recover.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(
        prefix="leveldb-wal-file-recovery-mutant-"
    ) as temporary:
        root = Path(temporary)
        mutated = root / "recover.go"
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
    "return-typed-corruption-to-replay-policy",
    "return &CorruptionError{Report: report}",
    "return nil",
    "TestRecoverReportAndRecordRefusalsReturnZeroAndStopReads",
    "corruption recovery=",
)
mutation(
    "empty-batch-does-not-set-high-water",
    "if span.Present && (!hasSequence || span.Last > lastSequence) {",
    "if !hasSequence || span.Last > lastSequence {",
    "TestRecoverEmptyBatchDoesNotAdvanceSequence",
    "empty batch recovery=",
)

mutation(
    "append-position-is-last-admitted-record-end-not-file-size",
    "lastRecordEnd, _ := stream.LastRecordEnd()\n\treturn Recovered{Run: memtable.Freeze(), LastSequence: lastSequence, HasSequence: hasSequence}, lastRecordEnd, nil",
    "lastRecordEnd := fileSize\n\treturn Recovered{Run: memtable.Freeze(), LastSequence: lastSequence, HasSequence: hasSequence}, lastRecordEnd, nil",
    "TestRecoverForAppendKeepsAdmittedPrefixBeforeQuietTornTail",
    "torn-tail recovery=",
)

mutation(
    "semantic-refusal-withholds-physical-position",
    "prepared, err := storageleveldbwalbatchapply.Prepare(record.Bytes, limits.MaxOperations, limits.MaxFieldBytes)\n\t\tif err != nil {\n\t\t\treturn Recovered{}, 0, err\n\t\t}",
    "prepared, err := storageleveldbwalbatchapply.Prepare(record.Bytes, limits.MaxOperations, limits.MaxFieldBytes)\n\t\tif err != nil {\n\t\t\treturn Recovered{}, record.Offset, err\n\t\t}",
    "TestRecoverReportAndRecordRefusalsReturnZeroAndStopReads",
    "late semantic refusal=",
)

mutation(
    "entry-budget-refuses-before-install",
    "if batchEntries > remainingEntries {",
    "if false {",
    "TestRecoverWithEntryLimitRejectsOversizedBatchWithoutPrefix",
    "oversized batch=",
)
