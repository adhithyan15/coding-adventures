#!/usr/bin/env python3
"""Kill WAL-seal input ordering, identity-retention and cutoff mutants."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "seal.go"
GO = os.environ.get("GO", "go")


def run(test: str, replacement: str | None = None) -> subprocess.CompletedProcess[str]:
    with tempfile.TemporaryDirectory(prefix="leveldb-wal-seal-mutant-") as temporary:
        command = [GO, "test", "-count=1", "-run", f"^{test}$"]
        if replacement is not None:
            overlay_source = Path(temporary) / SOURCE.name
            overlay_source.write_text(replacement, encoding="utf-8")
            overlay = Path(temporary) / "overlay.json"
            overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(overlay_source)}}), encoding="utf-8")
            command.append(f"-overlay={overlay}")
        command.append(".")
        return subprocess.run(
            command,
            cwd=PACKAGE,
            env={
                **os.environ,
                "GOTOOLCHAIN": "local",
                "GOWORK": "off",
                "GOPROXY": "off",
                "GOMAXPROCS": "2",
                "GOFLAGS": "-p=1",
            },
            text=True,
            errors="replace",
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )


def kill(name: str, test: str, before: str, after: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(before) != 1:
        raise SystemExit(f"{name}: mutation anchor is not unique")
    clean = run(test)
    if clean.returncode != 0:
        raise SystemExit(f"{name}: clean witness failed:\n{clean.stdout}")
    mutant = run(test, source.replace(before, after, 1))
    if mutant.returncode == 0 or marker not in mutant.stdout:
        raise SystemExit(f"{name}: mutant survived or missed {marker!r}:\n{mutant.stdout}")
    print(f"PASS {name}")


kill(
    "older-wal-newest-wins-exact-key",
    "TestComposePreservesActiveFirstAndNewestWALTiePrecedence",
    "for index := len(older.Runs) - 1; index >= 0; index-- {",
    "for index := 0; index < len(older.Runs); index++ {",
    'run[2]="old"',
)
kill(
    "retain-empty-physical-wal-identities",
    "TestComposeRetainsEmptyPhysicalLogsAndDetachedIdentitySlice",
    "for _, run := range older.Runs {\n\t\tretirementLogs = append(retirementLogs, run.Log)\n\t}",
    "for _, run := range older.Runs {\n\t\tif run.File.HasSequence { retirementLogs = append(retirementLogs, run.Log) }\n\t}",
    "empty identities lost:",
)
kill(
    "refuse-older-high-water-beyond-cutoff",
    "TestComposeRejectsRecoveredHighWaterAbovePairedPendingCutoff",
    "if run.File.LastSequence > snapshot.LastSequence {\n\t\t\t\treturn Input{}, ErrOlderSequenceBeyondCutoff\n\t\t\t}",
    "if run.File.LastSequence > snapshot.LastSequence {\n\t\t\t\t_ = ErrOlderSequenceBeyondCutoff\n\t\t\t}",
    "want paired-cutoff refusal",
)
kill(
    "standalone-64-run-limit-inclusive",
    "TestComposeCountsEmptyRunsAtStandaloneCursorCap",
    "if len(older.Runs)+2 > storagelsmmergefrozenruns.MaxRuns {",
    "if len(older.Runs)+2 >= storagelsmmergefrozenruns.MaxRuns {",
    "exact cap:",
)
