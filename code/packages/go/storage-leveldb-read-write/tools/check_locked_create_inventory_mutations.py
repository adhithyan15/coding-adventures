#!/usr/bin/env python3
"""Kill bounded locked-create inventory regressions through focused tests."""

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
ENV.update(
    {
        "GOWORK": "off",
        "GOTOOLCHAIN": "local",
        "GOPROXY": "off",
        "GOFLAGS": "-p=1 -mod=readonly",
        "GOMAXPROCS": "2",
    }
)
MUTATIONS = [
    {
        "name": "budgeted-api-uses-bounded-freshness",
        "file": "locked_create_receipt.go",
        "old": "return checkFreshCreateDirectoryBounded(root, maxDirectoryEntries)",
        "new": "return checkFreshCreateDirectory(root)",
        "test": "TestCreateLockedRootWithDirectoryBudgetReceiptCountsLockAndStopsBeforeBootstrap",
        "witness": "zero cap refusal=",
    },
    {
        "name": "collector-receives-the-caller-cap",
        "file": "read_write.go",
        "old": "storageboundeddirectorylisting.Collect(open, maxEntries)",
        "new": "storageboundeddirectorylisting.Collect(open, ^uint64(0))",
        "test": "TestFreshCreateBoundedInventoryCapBoundariesAndDuplicates",
        "witness": "zero overflow=",
    },
    {
        "name": "inventory-refusal-stops-the-create-pipeline",
        "file": "locked_create_receipt.go",
        "old": "if err := lifecycle.checkFresh(root); err != nil {\n\t\tcloseLease()\n\t\treturn DB{}, receipt, err\n\t}",
        "new": "if err := lifecycle.checkFresh(root); err != nil { closeLease() }",
        "test": "TestCreateLockedRootWithDirectoryBudgetReceiptCountsLockAndStopsBeforeBootstrap",
        "witness": "zero cap refusal=",
    },
    {
        "name": "within-cap-foreign-name-still-refuses",
        "file": "read_write.go",
        "old": "return &ExistingDirectoryEntryError{Name: name}",
        "new": "return nil",
        "test": "TestFreshCreateBoundedInventorySortedValidationAndErrorPrecedence",
        "witness": "sorted foreign refusal=",
    },
]

selected = set(sys.argv[1:])
if selected:
    unknown = selected - {mutation["name"] for mutation in MUTATIONS}
    if unknown:
        raise SystemExit(f"unknown mutation(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

for mutation in MUTATIONS:
    source = PACKAGE / mutation["file"]
    original = source.read_text(encoding="utf-8")
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(
        prefix="locked-create-inventory-mutant-"
    ) as temporary:
        root = Path(temporary)
        mutant, overlay = root / source.name, root / "overlay.json"
        mutant.write_text(
            original.replace(mutation["old"], mutation["new"], 1), encoding="utf-8"
        )
        overlay.write_text(
            json.dumps({"Replace": {str(source): str(mutant)}}), encoding="utf-8"
        )
        result = subprocess.run(
            [
                GO,
                "test",
                f"-overlay={overlay}",
                "-count=1",
                "-run",
                f"^{mutation['test']}$",
                ".",
            ],
            cwd=PACKAGE,
            env=ENV,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if (
            result.returncode == 0
            or mutation["witness"] not in result.stdout
            or "build failed" in result.stdout
        ):
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: expected inventory witness missing")
    print(f"PASS {mutation['name']}")
