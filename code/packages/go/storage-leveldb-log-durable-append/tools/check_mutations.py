#!/usr/bin/env python3
"""Check append-stage reporting, sync acknowledgement and refusal order."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "durable_append.go"
GO = os.environ.get("GO", "go")


def run(test: str, overlay: Path | None = None) -> subprocess.CompletedProcess[str]:
    command = [GO, "test", "-count=1", "-run", f"^{test}$"]
    if overlay is not None:
        command.insert(2, f"-overlay={overlay}")
    command.append(".")
    return subprocess.run(
        command,
        cwd=PACKAGE,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
        timeout=30,
    )


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    baseline = run(test)
    if baseline.returncode != 0:
        print(baseline.stdout, file=sys.stderr)
        raise SystemExit(f"{name}: clean focused test failed")

    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-durable-append-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "durable_append.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
        result = run(test, overlay)
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation(
    "write-attempt-reflected-in-receipt",
    "if tracked.attempted {",
    "if false {",
    "TestAppendStopsAtEachWriteRefusalAndPreservesCause",
    "write refusal=(",
)
mutation(
    "sync-acknowledged-only-after-sync-call",
    "if err := writer.Sync(); err != nil {",
    "if err := error(nil); err != nil {",
    "TestAppendSuccessfulEmptyAndSplitRecordsSyncOnce",
    "sync calls=",
)
mutation(
    "write-refusal-stops-before-sync",
    "if err != nil {\n\t\tstage := StageNoEffects",
    "if false {\n\t\tstage := StageNoEffects",
    "TestAppendStopsAtEachWriteRefusalAndPreservesCause",
    "write refusal=(",
)
