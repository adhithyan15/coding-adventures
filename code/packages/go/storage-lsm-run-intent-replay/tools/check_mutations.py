#!/usr/bin/env python3
"""Kill protocol mutations with public transition and crash-tail witnesses."""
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
ENV.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=1 -mod=readonly", "GOMAXPROCS": "2"})
MUTATIONS = [
    {
        "name": "require-contiguous-operation-ids",
        "old": "identity.OperationID != lastOperationID+1",
        "new": "false",
        "test": "TestReplayRefusesMalformedHistoriesAtomically",
        "witness": "operation_gap",
    },
    {
        "name": "require-contiguous-create-run-ids",
        "old": "identity.RunID != lastCreateRunID+1",
        "new": "false",
        "test": "TestReplayRefusesMalformedHistoriesAtomically",
        "witness": "run_gap",
    },
    {
        "name": "bind-result-to-exact-operation-tuple",
        "old": "case PhaseResult:\n\t\t\tif pending == nil {\n\t\t\t\treturn ReplayResult{}, ErrNoPendingIntent\n\t\t\t}\n\t\t\tif identity != *pending {",
        "new": "case PhaseResult:\n\t\t\tif pending == nil {\n\t\t\t\treturn ReplayResult{}, ErrNoPendingIntent\n\t\t\t}\n\t\t\tif false {",
        "test": "TestReplayRefusesMalformedHistoriesAtomically",
        "witness": "wrong_result_tuple",
    },
    {
        "name": "keep-finalized-cleanup-unresolved",
        "old": "if identity.Kind == OperationCleanup {\n\t\t\t\toutcome = OutcomeUncertain\n\t\t\t}",
        "new": "if identity.Kind == OperationCleanup {\n\t\t\t\toutcome = OutcomeAcknowledged\n\t\t\t}",
        "test": "TestCleanupTailFinalizationKeepsRunRetryable",
        "witness": "cleanup continuation=",
    },
    {
        "name": "refuse-cleanup-of-unknown-run",
        "old": "if !found || record.CreateOutcome != storagelsmrunownershipmodel.CreateCreated {",
        "new": "if !found || false {",
        "test": "TestReplayRefusesMalformedHistoriesAtomically",
        "witness": "cleanup_unknown",
    },
    {
        "name": "reject-positive-finalizer-classification",
        "old": "case PhaseFinalizeUnknown:\n\t\t\tif event.Outcome != OutcomeUnknown {",
        "new": "case PhaseFinalizeUnknown:\n\t\t\tif false {",
        "test": "TestReplayRefusesMalformedHistoriesAtomically",
        "witness": "positive_finalizer_outcome",
    },
]

selected = set(sys.argv[1:])
if selected:
    unknown = selected - {mutation["name"] for mutation in MUTATIONS}
    if unknown:
        raise SystemExit(f"unknown mutation(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

source = PACKAGE / "replay.go"
original = source.read_text(encoding="utf-8")
for mutation in MUTATIONS:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="lsm-run-intent-mutant-") as temporary:
        root = Path(temporary)
        mutant, overlay = root / "replay.go", root / "overlay.json"
        mutant.write_text(original.replace(mutation["old"], mutation["new"], 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{mutation['test']}$", "."],
            cwd=PACKAGE, env=ENV, text=True, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, check=False,
        )
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: expected transition witness missing")
    print(f"PASS {mutation['name']}")
