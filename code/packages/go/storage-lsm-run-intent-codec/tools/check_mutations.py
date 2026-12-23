#!/usr/bin/env python3
"""Kill typed-envelope validation mutations with deterministic wire witnesses."""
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
    {"name": "enforce-inner-domain-tag", "old": "if string(payload[:4]) != transcriptInnerMagic {", "new": "if false {", "test": "TestRejectsOuterAndInnerCorruption", "witness": "inner-tag"},
    {"name": "enforce-exact-inner-record-length", "old": "if expectedPayloadSize != uint64(len(payload)) {", "new": "if expectedPayloadSize != uint64(len(payload)) && false {", "test": "TestRejectsOuterAndInnerCorruption", "witness": "wrong-count"},
    {"name": "enforce-record-reserved-zeroes", "old": "if source[3] != 0 || source[28] != 0 || source[29] != 0 || source[30] != 0 || source[31] != 0 {", "new": "if false {", "test": "TestRejectsOuterAndInnerCorruption", "witness": "event-reserved"},
    {"name": "enforce-operation-outcome-shape", "old": "if event.Outcome != storagelsmrunintentreplay.OutcomeUnknown && event.Outcome != storagelsmrunintentreplay.OutcomeCreated && event.Outcome != storagelsmrunintentreplay.OutcomeNoEffect {", "new": "if false {", "test": "TestRejectsOuterAndInnerCorruption", "witness": "event-outcome"},
    {"name": "enforce-event-cap", "old": "if count > MaxEvents || count > limits.MaxEvents {", "new": "if count > MaxEvents {", "test": "TestMaximumAndLimitRefusalsAreAtomic", "witness": "event-cap"},
    {"name": "enforce-operation-cap", "old": "if operations > limits.MaxOperations {", "new": "if false {", "test": "TestMaximumAndLimitRefusalsAreAtomic", "witness": "operation-cap"},
]

selected = set(sys.argv[1:])
if selected:
    unknown = selected - {m["name"] for m in MUTATIONS}
    if unknown:
        raise SystemExit(f"unknown mutation(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [m for m in MUTATIONS if m["name"] in selected]

source = PACKAGE / "codec.go"
original = source.read_text(encoding="utf-8")
for mutation in MUTATIONS:
    if original.count(mutation["old"]) < 1:
        raise SystemExit(f"{mutation['name']}: source anchor missing")
    with tempfile.TemporaryDirectory(prefix="lsm-run-intent-codec-mutant-") as temporary:
        root = Path(temporary)
        mutant, overlay = root / "codec.go", root / "overlay.json"
        mutant.write_text(original.replace(mutation["old"], mutation["new"], 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{mutation['test']}$", "."],
            cwd=PACKAGE, env=ENV, text=True, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, check=False,
        )
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: expected wire witness missing")
    print(f"PASS {mutation['name']}")
