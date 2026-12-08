#!/usr/bin/env python3
"""Check that physical failures never publish a recovered manifest snapshot."""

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


def mutation(name: str, test: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    before = "return storageleveldbversionrecovery.Snapshot{}, receipt, err"
    after = "return snapshot, receipt, err"
    if source.count(before) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-manifest-tail-restore-") as temporary:
        root = Path(temporary)
        mutated = root / "restore.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(before, after, 1), encoding="utf-8")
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
        if result.returncode == 0 or "want zero result and" not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation("withhold-snapshot-after-truncate-refusal", "TestRestoreTruncateFailureWithholdsSnapshotAndStopsBeforeSync")
mutation("withhold-snapshot-after-sync-refusal", "TestRestoreSyncFailureWithholdsSnapshotAndPreservesReceipt")
