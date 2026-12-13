#!/usr/bin/env python3
"""Kill durable-table ordering, cursor, and first-error mutations."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "write.go"
GO = os.environ.get("GO", "go")


def run(test: str, replacement: str | None = None) -> subprocess.CompletedProcess[str]:
    with tempfile.TemporaryDirectory(prefix="leveldb-durable-table-mutant-") as temporary:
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
    "advance-number-after-create-attempt",
    "TestWritePreservesCreateErrorAndClosesAnyTransferredFile",
    "NextCursor:       next,",
    "NextCursor:       cursor,",
    "create failure receipt=",
)
kill(
    "preserve-first-error-over-cleanup-close",
    "TestWriteKeepsWriteAndSyncErrorsAheadOfCleanupClose",
    "return receipt, first",
    "if receipt.CleanupCloseError != nil { return receipt, receipt.CleanupCloseError }; return receipt, first",
    "write failure receipt=",
)
kill(
    "do-not-acknowledge-without-directory-sync",
    "TestWritePublishesCanonicalTableOnlyAfterFileAndDirectorySync",
    "if err := directory.Sync(); err != nil {\n\t\treceipt.FailureStage = StageDirectorySyncAttempted\n\t\treturn receipt, err\n\t}",
    "if false {\n\t\treceipt.FailureStage = StageDirectorySyncAttempted\n\t\treturn receipt, nil\n\t}",
    "directory=&",
)
kill(
    "close-once-and-stop-before-directory-sync",
    "TestWriteCloseFailureStopsBeforeDirectorySyncAndIsNotRetried",
    "if closeErr != nil {\n\t\treceipt.FailureStage = StageCloseAttempted\n\t\treturn receipt, closeErr\n\t}",
    "if false {\n\t\treceipt.FailureStage = StageCloseAttempted\n\t\treturn receipt, closeErr\n\t}",
    "close failure receipt=",
)
