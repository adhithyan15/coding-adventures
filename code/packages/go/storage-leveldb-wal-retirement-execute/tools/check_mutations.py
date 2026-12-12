#!/usr/bin/env python3
"""Keep flush and cold WAL-removal ordering behavior visible."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "execute.go"
GO = os.environ.get("GO", "go")

MUTATIONS = [
    {
        "name": "recognize-wrapped-not-exist",
        "old": "case errors.Is(err, fs.ErrNotExist):",
        "new": "case err == fs.ErrNotExist:",
        "test": "TestExecuteRemovesInOrderThenSyncsOnce",
        "witness": "wrapped absence",
    },
    {
        "name": "stop-on-first-uncertain-removal",
        "old": "return receipt, err\n\t\t}\n\t\treceipt.Attempts = append(receipt.Attempts, attempt)",
        "new": "continue\n\t\t}\n\t\treceipt.Attempts = append(receipt.Attempts, attempt)",
        "test": "TestExecuteRemovalErrorStopsWithoutSyncAndPreservesError",
        "witness": "want exact injected error",
    },
    {
        "name": "sync-even-when-all-removals-were-absent",
        "old": "receipt.Stage = StageDirectorySyncUncertain\n\tif err := sync(); err != nil {",
        "new": "receipt.Stage = StageDirectorySyncUncertain\n\tif len(receipt.Attempts) > 0 { return receipt, nil }\n\tif err := sync(); err != nil {",
        "test": "TestExecuteAllAbsentStillSyncsAndEmptyRetireIsInert",
        "witness": "all-absent receipt=",
    },
    {
        "name": "compose-cold-plan-before-any-callback",
        "old": "plan, err := storageleveldbwalcoldcleanupplan.Compose(input)",
        "new": "plan, err := storageleveldbwalcoldcleanupplan.Compose(storageleveldbwalcoldcleanupplan.Input{})",
        "test": "TestExecuteColdSelectedAliasRefusalPrecedesCallbacks",
        "witness": "selected alias result=",
    },
    {
        "name": "sync-cold-all-absent-pass",
        "old": "return executeRemovals(plan.Obsolete, effects.RemoveObservedWAL, effects.Sync)",
        "new": "return executeRemovals(plan.Obsolete, effects.RemoveObservedWAL, func() error { return nil })",
        "test": "TestExecuteColdSyncsAnAllAbsentPassAndEmptyPlanSkipsNilEffects",
        "witness": "all absent=",
    },
]

for mutation in MUTATIONS:
    source_text = SOURCE.read_text(encoding="utf-8")
    if source_text.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="leveldb-wal-retirement-execute-mutant-") as temp:
        root = Path(temp)
        mutant = root / "execute.go"
        overlay = root / "overlay.json"
        mutant.write_text(source_text.replace(mutation["old"], mutation["new"], 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutant)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{mutation['test']}$", "."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: expected behavioral witness did not kill mutant")
    print(f"PASS {mutation['name']}")
