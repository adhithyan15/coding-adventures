#!/usr/bin/env python3
"""Check entry-cap enforcement and last-singleton-wins behavior."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "edit.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="version-edit-record-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "edit.go"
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
    "enforce-cap-before-next-entry",
    "if entries >= maxEntries {",
    "if entries > maxEntries {",
    "TestDecodeBoundsEachEntryAndReturnsZeroOnLateRefusal",
    "entry cap not applied",
)
mutation(
    "last-singleton-value-wins",
    "edit.LogNumber = OptionalNumber{Present: true, Value: entry.Number}",
    "if !edit.LogNumber.Present {\n\t\t\tedit.LogNumber = OptionalNumber{Present: true, Value: entry.Number}\n\t\t}",
    "TestDecodeSingletonPresenceAndLastAppearanceWins",
    "log presence/last-wins",
)
