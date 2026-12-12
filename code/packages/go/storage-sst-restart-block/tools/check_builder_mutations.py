"""Check that builder tests reject non-atomic size checks and borrowed keys."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "restart_builder.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-builder-mutant-") as temporary:
        directory = Path(temporary)
        mutated = directory / "restart_builder.go"
        overlay = directory / "overlay.json"
        mutated.write_text(original.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated)}}),
            encoding="utf-8",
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
            raise SystemExit(f"{name}: focused witness did not kill the mutant")
        print(f"PASS {name}")


run_mutation(
    "skip-projected-footer-size-check",
    "if entrySize > MaxBlockBytes-footerSize-len(builder.data) {",
    "if false && entrySize > MaxBlockBytes-footerSize-len(builder.data) {",
    "TestBuilderRefusalAccountsForFooterGrowthAndKeepsSnapshot",
    "footer-growth Add error",
)
run_mutation(
    "retain-borrowed-previous-key",
    "builder.previousKey = bytes.Clone(entry.Key)",
	"builder.previousKey = entry.Key\n\t_ = bytes.Clone(entry.Key)",
    "TestBuilderOwnsInputsAndPreservesStateAfterRefusal",
	"earlier source mutation changed builder encoding",
)
