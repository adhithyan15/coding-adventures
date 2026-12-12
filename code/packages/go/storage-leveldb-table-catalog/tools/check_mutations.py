#!/usr/bin/env python3
"""Protect exact table classification and ambiguity refusal with overlays."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "catalog.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-table-catalog-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "catalog.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation(
    "reject-dbtmp-as-table-evidence",
    "file.Kind != storageleveldbfilename.Table",
    "file.Kind != storageleveldbfilename.Table && file.Kind != storageleveldbfilename.Temp",
    "TestDBTMPDoesNotMaskMissingLiveTable",
    "temporary-file Bind()",
)
mutation(
    "deduplicate-exact-directory-repetitions",
    "if live[index].Name != name {",
    "if false {",
    "TestBindRefusalPrecedenceUsesIncreasingExpectedNumbers",
    "expected alias refusal at 90",
)
