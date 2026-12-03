#!/usr/bin/env python3
"""Check that zero-slot and physical trailer rules have focused witnesses."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "cursor.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="log-block-cursor-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "cursor.go"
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
    "ignore-zero-type-preallocated-slot",
    "if storageleveldblogfragment.Type(remaining[6]) == 0 && binary.LittleEndian.Uint16(remaining[4:6]) == 0 {",
    "if false && storageleveldblogfragment.Type(remaining[6]) == 0 && binary.LittleEndian.Uint16(remaining[4:6]) == 0 {",
    "TestShortObservationsAndZeroTypeSlot",
    "zero type slot=",
)
mutation(
    "reject-zero-trailer-accept-nonzero",
    "if value != 0 {",
    "if value == 0 {",
    "TestFullBlockConsumesZeroTrailerAndRejectsNonzero",
    "zero trailer",
)

mutation(
    "replay-uses-raw-checksum-decoder",
    "decode = storageleveldblogfragment.DecodeFrame",
    "decode = storageleveldblogfragment.Decode",
    "TestReplayCursorWalksAllRawTypesAndContinuesAfterUnknown",
    "raw type 0=",
)
mutation(
    "replay-consumes-nonzero-short-trailer",
    "if !cursor.replay {",
    "if true {",
    "TestReplayCursorConsumesAnyShortTrailerButStrictRequiresZero",
    "replay trailer=1 nonzero=true",
)
