#!/usr/bin/env python3
"""Protect identity preflight and regular-file admission with overlays."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "file.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="leveldb-data-file-open-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "file.go"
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
    "reject-requested-identity-mismatch-before-open",
    "parsed.Number != number {",
    "parsed.Number == number {",
    "TestOpenAliasesUseExactNameAndDoNotReadDuringOpen",
    "identity does not match basename",
)
mutation(
    "require-regular-file-before-readerat",
    "if !info.Mode().IsRegular() {",
    "if false {",
    "TestOpenChecksInfoModeReaderAtAndSizeInOrder",
    "does not support ReaderAt",
)
