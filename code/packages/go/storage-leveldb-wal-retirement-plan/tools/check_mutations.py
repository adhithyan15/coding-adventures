#!/usr/bin/env python3
"""Keep WAL selection, active-file refusal, and identity partition observable."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "plan.go"
GO = os.environ.get("GO", "go")

MUTATIONS = [
    {
        "name": "retain-committed-previous-wal",
        "old": "selected, err := storageleveldbwalcatalog.Select(names, input.Committed.LogNumber, input.Committed.PrevLogNumber)",
        "new": "selected, err := storageleveldbwalcatalog.Select(names, input.Committed.LogNumber, 0)",
        "test": "TestComposeRetiresOnlyLogsOutsideCommittedSelection",
        "witness": "plan=",
    },
    {
        "name": "refuse-active-wal-in-retirement-capture",
        "old": "if log.Number == input.ActiveWAL {",
        "new": "if false {",
        "test": "TestComposeRequiresCommittedInstalledOwnerEvidence",
        "witness": "want WAL retirement plan: active WAL was included",
    },
    {
        "name": "partition-selected-logs-to-keep",
        "old": "if _, keep := selectedByNumber[log.Number]; keep {",
        "new": "if false {",
        "test": "TestComposeRetiresOnlyLogsOutsideCommittedSelection",
        "witness": "plan=",
    },
]

for mutation in MUTATIONS:
    source_text = SOURCE.read_text(encoding="utf-8")
    if source_text.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="leveldb-wal-retirement-mutant-") as temp:
        root = Path(temp)
        mutant = root / "plan.go"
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
