#!/usr/bin/env python3
"""Check sequence-boundary and refusal-priority guards."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "span.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(
        prefix="leveldb-sequence-span-mutant-"
    ) as temporary:
        root = Path(temporary)
        mutated = root / "span.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8"
        )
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
    "first-sequence-before-zero-count",
    "if first > storageleveldbinternalkey.MaxSequence {\n\t\treturn Span{}, ErrFirstSequence\n\t}\n\tif operations == 0 {\n\t\treturn Span{}, nil\n\t}",
    "if operations == 0 {\n\t\treturn Span{}, nil\n\t}\n\tif first > storageleveldbinternalkey.MaxSequence {\n\t\treturn Span{}, ErrFirstSequence\n\t}",
    "TestAdmitBoundariesAndRefusalPrecedence",
    "Admit(72057594037927936,0)",
)
mutation(
    "inclusive-maximum-endpoint",
    "if additional > storageleveldbinternalkey.MaxSequence-first {",
    "if additional >= storageleveldbinternalkey.MaxSequence-first {",
    "TestAdmitBoundariesAndRefusalPrecedence",
    "operation range exceeds maximum",
)
