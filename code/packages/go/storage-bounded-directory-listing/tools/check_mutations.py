#!/usr/bin/env python3
"""Kill bounded directory-stream admission and publication regressions."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "listing.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="bounded-directory-listing-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "listing.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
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
    "read-dir-request-remains-positive-and-bounded",
    "request := readDirBatchSize",
    "request := -1",
    "TestCollectZeroBudgetAndMaxUint64",
    "MaxUint64 cap=",
)
mutation(
    "overflow-entry-is-not-inspected-or-published",
    "if count == maxEntries {",
    "if false {",
    "TestCollectExactCapAndOverflowDoNotInspectExtraEntry",
    "overflow=",
)
mutation(
    "withhold-names-after-close-error",
    "if closeErr != nil {\n\t\t\tnames = nil\n\t\t\terr = closeErr",
    "if false {\n\t\t\tnames = nil\n\t\t\terr = closeErr",
    "TestCollectOpenReadAndCloseErrorPrecedence",
    "close failure=",
)
mutation(
    "oversized-read-dir-batch-refuses-before-raw-error",
    "if len(entries) > request {",
    "if false {",
    "TestCollectReadProtocolNoProgressAndNilEntry",
    "oversized raw-error result=",
)
