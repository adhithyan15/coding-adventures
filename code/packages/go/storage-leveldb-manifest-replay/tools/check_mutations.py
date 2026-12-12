#!/usr/bin/env python3
"""Check corruption precedence and sticky VersionEdit failures."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "manifest.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(
        prefix="leveldb-manifest-replay-mutant-"
    ) as temporary:
        root = Path(temporary)
        mutated = root / "manifest.go"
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
    "corruption-report-precedes-following-record",
    "return &CorruptionError{Report: report}",
    "return nil",
    "TestCorruptionReportPrecedesRecordAndBecomesSticky",
    "want typed corruption",
)
mutation(
    "retain-sticky-version-edit-error",
    "if state.sticky != nil {",
    "if false {",
    "TestSourceAndEditErrorsAreExactAndSticky",
    "sticky edit failure",
)
mutation(
    "validate-version-edit-before-advancing-safe-end",
    "edit, err := storageleveldbversionedit.Decode(lowerRecord.Bytes, state.maxEntries, state.maxField)",
    "state.lastRecordEnd, state.hasLastRecordEnd = state.lower.LastRecordEnd()\n\tedit, err := storageleveldbversionedit.Decode(lowerRecord.Bytes, state.maxEntries, state.maxField)",
    "TestLastRecordEndDoesNotCrossCompleteInvalidVersionEdit",
    "invalid edit advanced safe end",
)
