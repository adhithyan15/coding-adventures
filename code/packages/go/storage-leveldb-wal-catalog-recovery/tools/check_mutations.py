#!/usr/bin/env python3
"""Protect whole-catalog ordering and close-error reporting with overlays."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "recovery.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-wal-catalog-recovery-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "recovery.go"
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
    "refuse-duplicate-log-numbers-before-opening",
    "log.Number <= logs[index-1].Number",
    "log.Number < logs[index-1].Number",
    "TestRecoverNilEmptyAndInputOrderPreflight",
    "bad log order =",
)
mutation(
    "preserve-close-refusal-after-successful-replay",
    "if closeErr != nil {",
    "if false {",
    "TestRecoverOpenAndCloseTypedFailures",
    "stage 3",
)

mutation(
    "enforce-opened-file-byte-budget-before-replay",
    "if size > budget.MaxFileBytes {",
    "if false {",
    "TestRecoverWithBudgetFileAndTotalBytesRefuseBeforeReplay",
    "FileError =",
)
mutation(
    "enforce-cumulative-descriptor-byte-budget",
    "if size > budget.MaxTotalBytes-admittedBytes {",
    "if false {",
    "TestRecoverWithBudgetFileAndTotalBytesRefuseBeforeReplay",
    "FileError =",
)
mutation(
    "enforce-per-file-operation-guard",
    "storageleveldbwalfilerecovery.RecoverWithEntryLimit(file, fileSize, limits, budget.MaxOperationsPerFile)",
    "storageleveldbwalfilerecovery.Recover(file, fileSize, limits)",
    "TestRecoverWithBudgetUsesPerFileOperationGuardAndValidatesBeforeIt",
    "FileError =",
)
mutation(
    "enforce-exact-aggregate-retained-entry-bound",
    "if entries > budget.MaxRetainedEntries-retainedEntries {",
    "if false {",
    "TestRecoverWithBudgetCountsActualRetainedEntriesAcrossRuns",
    "FileError =",
)
mutation(
    "enforce-selected-file-count-before-order-and-effects",
    "if budget != nil && uint64(len(logs)) > budget.MaxSelectedFiles {",
    "if false {",
    "TestRecoverWithBudgetSelectedFileCountPreflight",
    "strict zero selected-file cap=",
)
mutation(
    "report-exact-captured-descriptor-bytes",
    "DescriptorBytes: admittedBytes,",
    "DescriptorBytes: 0,",
    "TestRecoverWithBudgetAndUsageReportsExactCapturedTotals",
    "bounded usage result=",
)
mutation(
    "withhold-partial-usage-on-later-open-refusal",
    "return Recovered{}, Usage{}, &FileError{Log: log, Stage: StageOpen, Err: err}",
    "return Recovered{}, Usage{SelectedFiles: uint64(len(logs))}, &FileError{Log: log, Stage: StageOpen, Err: err}",
    "TestRecoverWithBudgetAndUsageReturnsZeroOnRefusalAfterPrefix",
    "second-file open refusal=",
)
