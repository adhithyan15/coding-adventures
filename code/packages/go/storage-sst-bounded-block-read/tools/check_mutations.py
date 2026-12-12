"""Check that shared read errors and trailer validation are preserved."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "read.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test_name: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-bounded-read-mutant-") as temporary:
        directory = Path(temporary)
        mutated = directory / "read.go"
        overlay = directory / "overlay.json"
        mutated.write_text(original.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated)}}),
            encoding="utf-8",
        )
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test_name}$", "."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill the mutant")
        print(f"PASS {name}")


run_mutation(
    "ignore-shared-short-read-error",
    "if err := storageexactreadat.Read(reader, framed, extent.Offset); err != nil {",
    "if err := storageexactreadat.Read(reader, framed, extent.Offset); false && err != nil {",
    "TestReadFaultsReturnNoPartialBytes/short_nil",
    "want exact error",
)
run_mutation(
    "skip-trailer-validation",
    "return storagesstblocktrailer.Decode(framed)",
    "_ = storagesstblocktrailer.CompressionTypeUncompressed\n\treturn framed[:len(framed)-5], nil",
    "TestReadPreflightAndDecodeErrors/bad_checksum",
    "decode =",
)
