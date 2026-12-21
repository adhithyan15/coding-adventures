#!/usr/bin/env python3
"""Check batch cleanup and source-failure safety controls."""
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
ENV.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=readonly", "GOMAXPROCS": "2"})

MUTATIONS = [
    {
        "name": "retain-failed-admission-close-refusal",
        "file": "batch.go",
        "old": "if openReceipt.CloseAttempted && openReceipt.CloseError != nil {",
        "new": "if false {",
        "test": "TestExecuteRetainsFailedAdmissionCloseBeforeEarlierReaderSweep",
        "witness": "cleanup=",
    },
    {
        "name": "abort-partial-output-after-source-error",
        "file": "batch.go",
        "old": "_ = writer.Abort()",
        "new": "_, _ = writer.Finish()",
        "test": "TestExecuteLateFrameFailureAbortsAndRetainsExactCleanupID",
        "witness": "partial output Open()=",
    },
    {
        "name": "remove-only-created-output",
        "file": "batch.go",
        "old": "if attempt.Outcome != runstore.CreateCreated || attempt.ID == 0 {",
        "new": "if attempt.ID == 0 {",
        "test": "TestExecuteBeginOutcomeControlsOutputCleanup",
        "witness": "non-created outcome reported cleanup:",
    },
    {
        "name": "never-remove-input-during-output-cleanup",
        "file": "batch.go",
        "old": "if err := store.Remove(attempt.ID); err != nil {",
        "new": "if err := store.Remove(receipt.InputIDs[0]); err != nil {",
        "test": "TestExecuteLateFrameFailureAbortsAndRetainsExactCleanupID",
        "witness": "failed output cleanup removed an input run",
    },
]

selected = set(sys.argv[1:])
if selected:
    known = {mutation["name"] for mutation in MUTATIONS}
    unknown = selected - known
    if unknown:
        raise SystemExit(f"unknown mutation name(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

for mutation in MUTATIONS:
    source = PACKAGE / mutation["file"]
    original = source.read_text(encoding="utf-8")
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="lsm-run-batch-mutant-") as temporary:
        root = Path(temporary)
        mutated, overlay = root / mutation["file"], root / "overlay.json"
        mutated.write_text(original.replace(mutation["old"], mutation["new"], 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutated)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{mutation['test']}$", "."],
            cwd=PACKAGE,
            env=ENV,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: behavioral witness did not kill the mutant")
    print(f"PASS {mutation['name']}")
