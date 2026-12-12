"""Check that extent boundary tests reject out-of-region ranges."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "extent.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test_name: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-extent-mutant-") as temporary:
        directory = Path(temporary)
        mutated = directory / "extent.go"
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
    "accept-offset-after-region",
    "if handle.Offset > end {",
    "if false {",
    "TestResolveRefusalOrderAndZeroResult/offset_beyond_region",
    "error = <nil>",
)
run_mutation(
    "accept-trailer-crossing-region",
    "if length > room {",
    "if false && length > room {",
    "TestResolveRefusalOrderAndZeroResult/trailer_crosses_region",
    "error = <nil>",
)
