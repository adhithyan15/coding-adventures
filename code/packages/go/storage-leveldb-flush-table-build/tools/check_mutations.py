#!/usr/bin/env python3
"""Check the sealed-run merge and no-file empty-input contracts."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "build.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, replacements: list[tuple[str, str]], test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    for before, _ in replacements:
        if source.count(before) != 1:
            raise SystemExit(f"{name}: source anchor is not unique: {before!r}")
    for before, after in replacements:
        source = source.replace(before, after, 1)
    with tempfile.TemporaryDirectory(prefix="leveldb-flush-table-build-") as temporary:
        root = Path(temporary)
        mutant = root / "build.go"
        overlay = root / "overlay.json"
        mutant.write_text(source, encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutant)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "./..."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
            timeout=90,
        )
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation(
    "preserve-earliest-run-exact-key-tie",
    [(
        "cursor, err := storagelsmmergefrozenruns.NewCursor(input.Runs)",
        "runs := append([]storagelsmversionedmemtable.FrozenRun(nil), input.Runs...)\n\tfor left, right := 0, len(runs)-1; left < right; left, right = left+1, right-1 {\n\t\truns[left], runs[right] = runs[right], runs[left]\n\t}\n\tcursor, err := storagelsmmergefrozenruns.NewCursor(runs)",
    )],
    "TestBuildMergesOrderedRunsAndReturnsExactBoundsAndDetachedTable",
    "LowerBound(",
)
mutation(
    "retain-empty-sealed-input-without-sst",
    [(
        "if receipt.EntryCount == 0 {\n\t\treturn Result{}, nil\n\t}",
        "if receipt.EntryCount == 0 {\n\t\treturn Result{HasTable: true, Data: data, Receipt: receipt}, nil\n\t}",
    )],
    "TestBuildEmptyHasNoSSTButStillValidatesAssemblerLimitsAndCutoff",
    "empty result=",
)
mutation(
    "retain-tombstones-in-table-stream",
    [
        ('import (\n\t"bytes"', 'import (\n\t"bytes"\n\t"encoding/binary"'),
        (
            "if !ok {\n\t\treturn storagelsmversionedmemtable.Entry{}, false, nil\n\t}\n\tif source.first == nil {",
            "if !ok {\n\t\treturn storagelsmversionedmemtable.Entry{}, false, nil\n\t}\n\tif binary.LittleEndian.Uint64(entry.InternalKey[len(entry.InternalKey)-8:])&0xff == 0 {\n\t\treturn source.Next()\n\t}\n\tif source.first == nil {",
        ),
    ],
    "TestBuildMergesOrderedRunsAndReturnsExactBoundsAndDetachedTable",
    "result=",
)
mutation(
    "report-exact-largest-key-bound",
    [("LargestInternalKey:  bytes.Clone(source.last),", "LargestInternalKey:  bytes.Clone(source.first),")],
    "TestBuildMergesOrderedRunsAndReturnsExactBoundsAndDetachedTable",
    "result=",
)
