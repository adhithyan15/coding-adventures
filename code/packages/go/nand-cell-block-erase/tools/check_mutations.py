#!/usr/bin/env python3
"""Run named, package-local Go mutation controls through source overlays."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "block.go"
GO = os.environ.get("GO") or "go"


def run_control(name: str, anchor: str, replacement: str, test_name: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(anchor) != 1:
        raise RuntimeError(f"{name}: expected exactly one source anchor")
    with tempfile.TemporaryDirectory(prefix=f"nand-cell-erase-{name}-") as temporary:
        directory = Path(temporary)
        mutant = directory / "block.go"
        overlay = directory / "overlay.json"
        mutant.write_text(source.replace(anchor, replacement, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutant)}}), encoding="utf-8"
        )
        result = subprocess.run(
            [GO, "test", "-count=1", f"-overlay={overlay}", "-run", f"^{test_name}$", "./..."],
            cwd=ROOT,
            check=False,
            capture_output=True,
            text=True,
        )
        output = result.stdout + result.stderr
        if result.returncode == 0 or marker not in output:
            raise RuntimeError(
                f"{name}: expected failing witness containing {marker!r}; "
                f"exit={result.returncode}\n{output}"
            )
        print(f"{name}: killed by {test_name} ({marker})")


def main() -> None:
    run_control(
        "partial-block-erase",
        "for lineIndex, line := range block.lines {",
        "for lineIndex, line := range block.lines[:1] {",
        "TestAllBytePatternsEraseAsOneAtomicDB01Block",
        "line 1 inspect: word line is not configured",
    )
    run_control(
        "retain-program-marker",
        "lines[lineIndex], err = nandwordlineprogram.New(erased)",
        "lines[lineIndex], err = line, nil",
        "TestAllBytePatternsEraseAsOneAtomicDB01Block",
        "marker=true, DB01=false",
    )
    run_control(
        "spend-wear-on-refusal",
        "return block, ErrEraseLimit",
        "block.completedErases++; return block, ErrEraseLimit",
        "TestShapeWearAndLowerRefusalPrecedence",
        "max refusal",
    )


if __name__ == "__main__":
    main()
