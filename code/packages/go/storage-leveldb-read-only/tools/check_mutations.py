#!/usr/bin/env python3
"""Kill focused mutations to recovered point and owner admission."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "engine.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-read-only-mutant-") as temporary:
        root = Path(temporary)
        mutant = root / "engine.go"
        overlay = root / "overlay.json"
        mutant.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutant)}}), encoding="utf-8")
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
    "use-non-leveldb-comparator",
    "storageleveldbdirectoryrecovery.Recover(directory, bytewiseComparator, limits)",
    'storageleveldbdirectoryrecovery.Recover(directory, "wrong.Comparator", limits)',
    "TestOpenGetAndLastSequenceRetainRecoveredWALAfterDirectoryWithdrawal",
    "comparator mismatch",
)
mutation(
    "skip-recovered-wal-and-table-lookup",
    "return storageleveldbrecoveredpoint.Lookup(state.recovered, state.tables.Lookup, user, snapshot)",
    "return storageleveldbrecoveredpoint.Result{}, nil",
    "TestOpenGetAndLastSequenceRetainRecoveredWALAfterDirectoryWithdrawal",
    "empty WAL value=",
)
mutation(
    "allow-Get-after-Close",
    "if state.closed {",
    "if false && state.closed {",
    "TestOpenGetAndLastSequenceRetainRecoveredWALAfterDirectoryWithdrawal",
    "closed get=",
)
