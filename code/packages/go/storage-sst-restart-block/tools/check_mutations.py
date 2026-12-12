#!/usr/bin/env python3
"""Verify that restart-block fixtures reject omitted prefix data and offsets."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "restart_block.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-restart-mutant-") as temporary:
        directory = Path(temporary)
        mutated_source = directory / "restart_block.go"
        overlay = directory / "overlay.json"
        mutated_source.write_text(original.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated_source)}}),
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
            raise SystemExit(f"{name}: focused witness did not kill the mutant")
        print(f"PASS {name}")


run_mutation(
    "omit-nonrestart-prefix-compression",
    "if index%restartInterval != 0 {\n\t\t\tshared = commonPrefix(entries[index-1].Key, entry.Key)\n\t\t}\n\t\tunshared := len(entry.Key) - shared\n\t\tposition += binary.PutUvarint",
    "if index%restartInterval != 0 {\n\t\t\tshared = 0\n\t\t}\n\t\tunshared := len(entry.Key) - shared\n\t\tposition += binary.PutUvarint",
    "TestIndependentLevelDBGoldenVector",
    "Encode =",
)
run_mutation(
    "write-zero-restart-offsets",
    "binary.LittleEndian.PutUint32(block[footerStart+restartIndex*4:], uint32(position))",
    "binary.LittleEndian.PutUint32(block[footerStart+restartIndex*4:], 0)",
    "TestChangingPrefixesAndInputOrderMatchIndependentModel",
    "interval 2 output differs",
)
