#!/usr/bin/env python3
"""Kill focused mutations to live-table admission and owner lifetime."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "set.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-live-set-mutant-") as temporary:
        root = Path(temporary)
        mutant = root / "set.go"
        overlay = root / "overlay.json"
        mutant.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutant)}}), encoding="utf-8")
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
    "skip-number-and-size-bound-before-read",
    "if file.FileSize != entry.binding.DeclaredSize {",
    "if false && file.FileSize != entry.binding.DeclaredSize {",
    "TestOpenAndLookupUseHeldOwnersAndCheckExtentBeforeReads",
    "extent error=",
)
mutation(
    "close-forward-instead-of-reverse",
    "func closeReverse(ordered []heldTable) error {\n\tvar first error\n\tfor index := len(ordered) - 1; index >= 0; index-- {\n\t\tif err := ordered[index].table.Close(); err != nil && first == nil {\n\t\t\tfirst = err\n\t\t}\n\t}\n\treturn first\n}",
    "func closeReverse(ordered []heldTable) error {\n\tvar first error\n\tfor index := 0; index < len(ordered); index++ {\n\t\tif err := ordered[index].table.Close(); err != nil && first == nil {\n\t\t\tfirst = err\n\t\t}\n\t}\n\treturn first\n}",
    "TestCloseContinuesAndMemoizesFirstReverseError",
    "first close result=",
)
mutation(
    "admit-lookups-after-set-close",
    "if state.closed {",
    "if false && state.closed {",
    "TestOpenAndLookupUseHeldOwnersAndCheckExtentBeforeReads",
    "closed lookup error=",
)
