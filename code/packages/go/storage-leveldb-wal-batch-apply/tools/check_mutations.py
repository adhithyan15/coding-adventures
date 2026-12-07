#!/usr/bin/env python3
"""Check WAL batch sequence admission and atomic publication controls."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "apply.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(
        prefix="leveldb-wal-batch-apply-mutant-"
    ) as temporary:
        root = Path(temporary)
        mutated = root / "apply.go"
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
    "span-refusal-before-memtable-mutation",
    "if err != nil {\n\t\treturn storageleveldbsequencespan.Span{}, err\n\t}\n\tif !span.Present {",
    "if false {\n\t\treturn storageleveldbsequencespan.Span{}, err\n\t}\n\tif !span.Present {",
    "TestApplyRefusalOrderAndAtomicLateMemtableFailure",
    "sequence refusal=",
)
mutation(
    "atomic-late-key-refusal",
    "if err := memtable.ApplyBatch(mutations); err != nil {\n\t\treturn storageleveldbsequencespan.Span{}, err\n\t}",
    "for _, mutation := range mutations {\n\t\tvar err error\n\t\tif mutation.Kind == storagelsminternalkey.KindDeletion {\n\t\t\terr = memtable.Delete(mutation.UserKey, mutation.Sequence)\n\t\t} else {\n\t\t\terr = memtable.Put(mutation.UserKey, mutation.Value, mutation.Sequence)\n\t\t}\n\t\tif err != nil {\n\t\t\treturn storageleveldbsequencespan.Span{}, err\n\t\t}\n\t}",
    "TestApplyRefusalOrderAndAtomicLateMemtableFailure",
    "late key refusal partially published",
)
