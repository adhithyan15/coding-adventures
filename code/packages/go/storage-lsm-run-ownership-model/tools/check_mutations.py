#!/usr/bin/env python3
"""Kill ownership-model mutations with exact transition witnesses."""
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
    {"name": "reject-cleanup-for-no-effect-and-unknown", "old": "if record.CreateOutcome != CreateCreated {", "new": "if false {", "test": "TestNoEffectAndUnknownNeverAcceptCleanup", "witness": "cleanup non-created"},
    {"name": "bind-cleanup-to-exact-namespace", "old": "if identity.NamespaceToken != model.state.namespaceToken {", "new": "if false {", "test": "TestIdentityValidationAndWrongNamespaceDoNotChangeState", "witness": "foreign create="},
    {"name": "refuse-create-id-gaps", "old": "if identity.RunID != state.highWater+1 {", "new": "if false {", "test": "TestCreateOutcomesConsumeContiguousIDsAndRefusalsAreAtomic", "witness": "create gap="},
    {"name": "keep-cleanup-acknowledgment-tombstone", "old": "if record.CleanupOutcome == CleanupAcknowledged {", "new": "if false {", "test": "TestCleanupRefusalUncertaintyAcknowledgmentAndStaleRefusal", "witness": "stale cleanup outcome"},
    {"name": "enforce-record-capacity", "old": "if len(state.records) >= state.limits.MaxRecords {", "new": "if false {", "test": "TestConstructorNilValuesAndZeroRecordCap", "witness": "zero-cap create="},
]

selected = set(sys.argv[1:])
if selected:
    unknown = selected - {mutation["name"] for mutation in MUTATIONS}
    if unknown:
        raise SystemExit(f"unknown mutation(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

source = PACKAGE / "model.go"
original = source.read_text(encoding="utf-8")
for mutation in MUTATIONS:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="lsm-ownership-model-mutant-") as temporary:
        root = Path(temporary)
        mutant, overlay = root / "model.go", root / "overlay.json"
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
