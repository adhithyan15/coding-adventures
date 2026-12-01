#!/usr/bin/env python3
"""Run deliberate bugs in the independent history oracle."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "history_test.go"
GO = os.environ.get("GO") or "go"


def run_control(name: str, anchor: str, replacement: str, test_name: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(anchor) != 1:
        raise RuntimeError(f"{name}: expected exactly one source anchor")
    with tempfile.TemporaryDirectory(prefix=f"nand-history-{name}-") as temporary:
        directory = Path(temporary)
        mutant = directory / "history_test.go"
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
        "consumed-all-ones-as-free",
        "model.markers[op.page] = true",
        "model.markers[op.page] = op.payload != 0xff",
        "TestLongerReorderedHistoryAndConsumedAllOnesMarker",
        "marker model=false block=true DB01=true",
    )
    run_control(
        "missing-erase-count",
        "model.wear++",
        "model.wear += 0",
        "TestLongerReorderedHistoryAndConsumedAllOnesMarker",
        "block shape/wear=",
    )


if __name__ == "__main__":
    main()
