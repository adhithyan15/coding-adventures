#!/usr/bin/env python3
"""Check that source-merge behavioral controls reject ordering regressions."""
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
        "name": "exact-ties-choose-earliest-source",
        "old": "if order < 0 {",
        "new": "if order <= 0 {",
        "test": "TestCursorPreservesEarliestExactKeyAndAllDistinctVersions",
        "witness": "Next 0=",
    },
    {
        "name": "advance-every-exact-tie-source",
        "old": "if order == 0 {\n\t\t\tif err := cursor.advance(index); err != nil {",
        "new": "if order == 0 && index == best {\n\t\t\tif err := cursor.advance(index); err != nil {",
        "test": "TestCursorPreservesEarliestExactKeyAndAllDistinctVersions",
        "witness": "Next 1=",
    },
    {
        "name": "reject-duplicate-or-descending-source-key",
        "old": "if order >= 0 {\n\t\treturn ErrSourceOrder",
        "new": "if order > 1 {\n\t\treturn ErrSourceOrder",
        "test": "TestSourceOrderAndMalformedKeysAreTerminal",
        "witness": "unordered Next=",
    },
    {
        "name": "enforce-replacement-head-byte-limit",
        "old": "if entryBytes > cursor.maxHead-retainedWithoutOld {",
        "new": "if entryBytes > ^uint64(0) {",
        "test": "TestHeadByteLimitAppliesAtPrimeAndReplacement",
        "witness": "replacement-limit Next=",
    },
]

selected = set(sys.argv[1:])
if selected:
    known = {mutation["name"] for mutation in MUTATIONS}
    unknown = selected - known
    if unknown:
        raise SystemExit(f"unknown mutation name(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

source = PACKAGE / "merge.go"
original = source.read_text(encoding="utf-8")
for mutation in MUTATIONS:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="lsm-entry-merge-mutant-") as temporary:
        root = Path(temporary)
        mutated, overlay = root / "merge.go", root / "overlay.json"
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
