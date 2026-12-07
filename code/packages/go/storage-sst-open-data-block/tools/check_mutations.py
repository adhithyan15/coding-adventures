#!/usr/bin/env python3
"""Verify opener tests enforce both lower read and restart validation."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "open.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-open-data-mutant-") as temporary:
        directory = Path(temporary)
        mutated = directory / "open.go"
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
    "discard-bounded-read-error",
    "payload, err := storagesstboundedblockread.Read(reader, handle, regionEnd)\n\tif err != nil {\n\t\treturn storagesstrestartblock.Block{}, err\n\t}",
    "payload, err := storagesstboundedblockread.Read(reader, handle, regionEnd)\n\tif false && err != nil {\n\t\treturn storagesstrestartblock.Block{}, err\n\t}",
    "TestOpenPreservesReadAndTrailerErrors",
	"typed_read_fault",
)
run_mutation(
    "skip-restart-structure-validation",
    "return storagesstrestartblock.Open(payload)",
    "if len(payload) == 3 { return storagesstrestartblock.Block{}, nil }; return storagesstrestartblock.Open(payload)",
    "TestOpenRejectsMalformedRestartPayloadAfterValidFrame",
    "Open() =",
)
