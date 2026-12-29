#!/usr/bin/env python3
"""Kill pass-composition mutations using the package's own Go witnesses."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=1", "GOMAXPROCS": "2"})
MUTATIONS = [
    {"name": "flatten-batch-reader-close-evidence", "old": "for _, item := range receipt.Cleanup {", "new": "for _, item := range []batch.CleanupFailure{} {", "test": "TestExecuteFlattensFailedAdmissionCloseEvidenceExactlyOnce", "witness": "result="},
    {"name": "keep-caller-originals", "old": "if _, isOwned := owned[inputID]; !isOwned {", "new": "if _, isOwned := owned[inputID]; !isOwned && inputID == 0 {", "test": "TestExecuteAllPassesPreserveTiesTombstonesAndOriginals", "witness": "original "},
    {"name": "advance-through-every-scheduled-pass", "old": "current = outputs", "new": "current = current", "test": "TestExecuteAllPassesPreserveTiesTombstonesAndOriginals", "witness": "backend contract violation"},
    {"name": "remove-over-budget-output", "old": "return fail(ErrEntryBudget)", "new": "return result, ErrEntryBudget", "test": "TestExecuteAggregateRefusalCleansOnlyOutput", "witness": "output "},
]
selected = set(sys.argv[1:])
if selected:
    unknown = selected - {item["name"] for item in MUTATIONS}
    if unknown:
        raise SystemExit(f"unknown mutation(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [item for item in MUTATIONS if item["name"] in selected]
source = PACKAGE / "merge.go"
original = source.read_text(encoding="utf-8")
for mutation in MUTATIONS:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="lsm-merge-passes-mutant-") as temporary:
        root = Path(temporary)
        mutant, overlay = root / "merge.go", root / "overlay.json"
        mutant.write_text(original.replace(mutation["old"], mutation["new"], 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}), encoding="utf-8")
        result = subprocess.run([GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{mutation['test']}$", "."], cwd=PACKAGE, env=ENV, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False)
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: expected behavioral witness missing")
    print(f"PASS {mutation['name']}")
