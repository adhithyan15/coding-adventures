#!/usr/bin/env python3
"""Verify exclusive-create collisions remain explicit no-effect outcomes."""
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

MUTATION = {
    "name": "classify-exclusive-name-collision-as-no-effect",
    "old": "if knownNoEffect(err) {\n\t\treturn nil, storagelsmrunstore.CreateNoEffect, err",
    "new": "if false {\n\t\treturn nil, storagelsmrunstore.CreateNoEffect, err",
    "test": "TestCreatedCollisionExtentAndExactRemoval",
    "witness": "collision =",
}

if sys.argv[1:] and sys.argv[1:] != [MUTATION["name"]]:
    raise SystemExit(f"unknown mutation selection: {' '.join(sys.argv[1:])}")
source = PACKAGE / "adapter.go"
original = source.read_text(encoding="utf-8")
if original.count(MUTATION["old"]) != 1:
    raise SystemExit(f"{MUTATION['name']}: source anchor count changed")
with tempfile.TemporaryDirectory(prefix="lsm-run-directory-mutant-") as temporary:
    root = Path(temporary)
    mutated, overlay = root / "adapter.go", root / "overlay.json"
    mutated.write_text(original.replace(MUTATION["old"], MUTATION["new"], 1), encoding="utf-8")
    overlay.write_text(json.dumps({"Replace": {str(source): str(mutated)}}), encoding="utf-8")
    result = subprocess.run(
        [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{MUTATION['test']}$", "."],
        cwd=PACKAGE,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    if result.returncode == 0 or MUTATION["witness"] not in result.stdout or "build failed" in result.stdout:
        print(result.stdout, file=sys.stderr)
        raise SystemExit(f"{MUTATION['name']}: behavioral witness did not kill the mutant")
print(f"PASS {MUTATION['name']}")
