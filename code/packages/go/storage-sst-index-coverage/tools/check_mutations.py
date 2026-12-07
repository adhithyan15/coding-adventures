#!/usr/bin/env python3
"""Check that both separator coverage rules stop verification."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "coverage.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-index-coverage-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "coverage.go"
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
    "separator-not-before-own-last-key",
    "if order > 0 {\n\t\t\treturn ErrSeparatorBeforeBlock\n\t\t}",
    "if false {\n\t\t\treturn ErrSeparatorBeforeBlock\n\t\t}",
    "TestVerifyExactFirstSeparatorRefusalsAndReadCutoff",
    "separator precedes its block's last key",
)
mutation(
    "prior-separator-strictly-before-next-first-key",
    "if order >= 0 {\n\t\t\t\treturn ErrSeparatorCoversNextBlock\n\t\t\t}",
    "if false {\n\t\t\t\treturn ErrSeparatorCoversNextBlock\n\t\t\t}",
    "TestVerifyExactFirstSeparatorRefusalsAndReadCutoff",
    "separator covers the next block",
)
