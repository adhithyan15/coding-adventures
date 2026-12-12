#!/usr/bin/env python3
"""Run focused controls for WAL truncate and durability-barrier mistakes."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "restore.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-wal-tail-restore-") as temporary:
        root = Path(temporary)
        mutated = root / "restore.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8"
        )
        command = [
            GO,
            "test",
            f"-overlay={overlay}",
            "-count=1",
            "-run",
            f"^{test}$",
            ".",
        ]
        result = subprocess.run(
            command,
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
    "truncate-required-for-incomplete-tail",
    "if appendOffset < fileSize {",
    "if false {",
    "TestRestoreShrinksTornMultiBlockTailThenSyncs",
    "receipt=",
)
mutation(
    "sync-required-for-clean-ready-result",
    "receipt.Stage = StageSyncUncertain\n\tif err := device.Sync(); err != nil {\n\t\treturn storageleveldbwalfilerecovery.Recovered{}, receipt, err\n\t}",
    "receipt.Stage = StageSyncUncertain",
    "TestRestoreCleanAndEmptyStillSyncExactlyOnce",
    "last effect is not one sync",
)
mutation(
    "truncate-success-receipt-must-be-exact",
    "receipt.Truncated = true",
    "receipt.Truncated = false",
    "TestSyncFailurePreservesTruncateReceiptAndRetrySyncs",
    "first receipt=",
)
mutation(
    "per-file-operation-budget-refuses-before-truncate",
    "storageleveldbwalfilerecovery.RecoverForAppendWithEntryLimit(\n\t\tdevice, fileSize, limits, budget.MaxOperationsPerFile,\n\t)",
    "storageleveldbwalfilerecovery.RecoverForAppend(device, fileSize, limits)",
    "TestRestoreWithBudgetRefusalsHaveNoMutationEffects",
    "operation_count",
)
mutation(
    "remaining-retained-entry-budget-refuses-before-truncate",
    "if uint64(recovered.Run.Len()) > budget.MaxRetainedEntries {",
    "if false {",
    "TestRestoreWithBudgetRefusalsHaveNoMutationEffects",
    "retained_entries",
)
