#!/usr/bin/env python3
"""Check legacy table recognition and canonical filename padding."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "filename.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-file-name-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "filename.go"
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
    "retain-legacy-table-variant",
    'return File{Kind: Table, Number: number, Variant: LegacyTable}, nil',
    'return File{Kind: Table, Number: number}, nil',
    "TestParseAllLevelDBBasenameKindsAndVariants",
    "Parse(\"7.sst\")",
)
mutation(
    "pad-numbered-names-to-six-digits",
    'return strings.Repeat("0", 6-len(text)) + text',
    'return strings.Repeat("0", 5-len(text)) + text',
    "TestFormatCanonicalPaddingAndLegacyVariants",
    "Format(",
)
