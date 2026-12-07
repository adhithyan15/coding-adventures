#!/usr/bin/env python3
"""Check admitted boundary reads and exact offset-zero behavior."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "current_read.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-current-read-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "current_read.go"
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
    "admit-exact-maximum-size",
    "if fileSize > storageleveldbcurrentpointer.MaxPointerBytes {",
    "if fileSize >= storageleveldbcurrentpointer.MaxPointerBytes {",
    "TestReadPreservesSpellingAndOwnsName",
    "pointer: too large",
)
mutation(
    "read-at-offset-zero",
    "storageexactreadat.Read(reader, view, 0)",
    "storageexactreadat.Read(reader, view, 1)",
    "TestReadValidatesBeforeIOAndUsesOneExactRead",
    "read trace offset=1",
)
