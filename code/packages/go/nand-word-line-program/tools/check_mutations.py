#!/usr/bin/env python3
"""Run focused mutation controls against the production Go source."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "word_line_program.go"
GO = os.environ.get("GO") or "go"


def run_control(name: str, anchor: str, replacement: str, test_name: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(anchor) != 1:
        raise RuntimeError(f"{name}: expected one source anchor")
    with tempfile.TemporaryDirectory(prefix=f"nand-word-line-{name}-") as temporary:
        directory = Path(temporary)
        mutant = directory / "word_line_program.go"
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
                f"{name}: expected a failing witness containing {marker!r}; "
                f"exit={result.returncode}\n{output}"
            )
        print(f"{name}: killed by {test_name} ({marker})")


def main() -> None:
    run_control(
        "all-ones-marker",
        "next.programmed = true",
        "next.programmed = payload != 0xff",
        "TestAllOnesConsumesMarkerAndLeavesAllCellsErased",
        "marker=false, want true",
    )
    run_control(
        "reversed-bit-order",
        "payload&(byte(1)<<uint(index)) != 0",
        "payload&(byte(1)<<uint(bitLines-1-index)) != 0",
        "TestEveryFirstPayloadMatchesCellModelAndDB01",
        "cell 0 state=1, want 0",
    )
    run_control(
        "second-program-accepted",
        "if line.programmed {",
        "if false {",
        "TestAllOnesConsumesMarkerAndLeavesAllCellsErased",
        "second all-ones payload returned",
    )


if __name__ == "__main__":
    main()
