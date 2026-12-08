#!/usr/bin/env python3
"""Run focused controls for tail repair effect order and acknowledgements."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "repair.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-tail-repair-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "repair.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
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
    "require-sync-after-admitted-replay",
    "receipt.Stage = StageSyncUncertain\n\tif err := device.Sync(); err != nil {\n\t\treturn receipt, err\n\t}",
    "receipt.Stage = StageReady",
    "TestRepairSyncsUnchangedExtentExactlyOnce",
    "effects=[]",
)
mutation(
    "never-sync-after-truncate-refusal",
    "if err := device.Truncate(admittedEnd); err != nil {\n\t\t\treturn receipt, err\n\t\t}",
    "if err := device.Truncate(admittedEnd); err != nil {\n\t\t\t_ = device.Sync()\n\t\t\treturn receipt, err\n\t\t}",
    "TestRepairTruncateErrorStopsBeforeSyncAndPreservesRawError",
    "effects=[truncate sync]",
)
mutation(
    "truncate-only-when-tail-exists",
    "if admittedEnd < fileSize {",
    "if false {",
    "TestRepairTruncatesThenSyncsOnce",
    "repair=(",
)
