#!/usr/bin/env python3
"""Kill overflow, ordering, bounds, and source-span schedule mutants."""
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
        "name": "ceil-division-does-not-overflow",
        "old": "func ceilDiv(count, divisor uint64) uint64 {\n\tquotient := count / divisor\n\tif count%divisor != 0 {\n\t\tquotient++\n\t}\n\treturn quotient\n}",
        "new": "func ceilDiv(count, divisor uint64) uint64 { return (count + divisor - 1) / divisor }",
        "test": "TestUint64MaximumCountsDoNotOverflow",
        "witness": "pass count=",
    },
    {
        "name": "groups-preserve-left-to-right-order",
        "old": "start := outputIndex * pass.fanIn",
        "new": "start := pass.inputCount - (outputIndex+1)*pass.fanIn",
        "test": "TestPassBatchesAreLeftToRightContiguous",
        "witness": "group 0=",
    },
    {
        "name": "batch-refuses-out-of-range-index",
        "old": "outputIndex >= pass.outputCount",
        "new": "outputIndex > pass.outputCount",
        "test": "TestOutOfRangeLookupsReturnFalse",
        "witness": "out-of-range batch=",
    },
    {
        "name": "source-span-expands-through-every-pass",
        "old": "depth <= passIndex",
        "new": "depth < passIndex",
        "test": "TestContiguousGroupsPreserveLeftToRightPrecedence",
        "witness": "pass 1 source span",
    },
]

selected = set(sys.argv[1:])
if selected:
    names = {mutation["name"] for mutation in MUTATIONS}
    unknown = selected - names
    if unknown:
        raise SystemExit(f"unknown mutation name(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

source = PACKAGE / "schedule.go"
original = source.read_text(encoding="utf-8")
for mutation in MUTATIONS:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="lsm-run-batch-mutant-") as temporary:
        root = Path(temporary)
        mutated, overlay = root / "schedule.go", root / "overlay.json"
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
