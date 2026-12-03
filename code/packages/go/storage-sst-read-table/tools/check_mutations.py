#!/usr/bin/env python3
"""Verify missing candidates do not read and the zero table stays unopened."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "read_table.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-read-table-mutant-") as temporary:
        directory = Path(temporary)
        mutated = directory / "read_table.go"
        overlay = directory / "overlay.json"
        mutated.write_text(original.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated)}}),
            encoding="utf-8",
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


run_mutation(
    "read-even-without-candidate",
    "if !found {\n\t\treturn storagesstrestartblock.Block{}, false, nil\n\t}",
    "if false && !found {\n\t\treturn storagesstrestartblock.Block{}, false, nil\n\t}",
    "TestOpenAndSeekRealFileCandidateOrder",
	"index out of range",
)
run_mutation(
    "allow-zero-table-seek",
    "func (table Table) SeekBlock(key []byte) (storagesstrestartblock.Block, bool, error) {\n\tif table.reader == nil {",
    "func (table Table) SeekBlock(key []byte) (storagesstrestartblock.Block, bool, error) {\n\tif false && table.reader == nil {",
    "TestOpenRefusesMissingComparatorBeforeIOAndZeroTableIsTyped",
    "zero table seek",
)
run_mutation(
    "return-greater-lower-bound-candidate-as-record",
    "if order != 0 {\n\t\treturn nil, false, nil\n\t}",
    "if false && order != 0 {\n\t\treturn nil, false, nil\n\t}",
    "TestGetExactRecordsAcrossCandidateBlocks",
    'Get("b")',
)

run_mutation(
    "read-the-successor-after-a-covered-separator-gap",
    "position++\n\tif position >= len(table.handles) {",
    "position = len(table.handles)\n\tif position >= len(table.handles) {",
    "TestTableLowerBoundCrossesCoveredSeparatorGap",
    'LowerBound("d")',
)
