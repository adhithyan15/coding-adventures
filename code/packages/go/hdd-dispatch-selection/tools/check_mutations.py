#!/usr/bin/env python3
"""Run clean selection controls and two exact dispatch-policy mutations."""

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile


PACKAGE = Path(__file__).resolve().parents[1]
GO = "/workspace/scratch/db-go.09H7UF/go/bin/go"


def run(name: str, overlay: Path | None = None) -> subprocess.CompletedProcess[str]:
    command = [GO, "test", "-count=1", "-v", "-run", f"^{name}$"]
    if overlay is not None:
        command.extend(["-overlay", str(overlay)])
    return subprocess.run(
        command,
        cwd=PACKAGE,
        env={
            **os.environ,
            "GOTOOLCHAIN": "local",
            "GOWORK": "off",
            "GOPROXY": "off",
            "GOMAXPROCS": "2",
            "GOFLAGS": "-p=1",
            "GOTMPDIR": "/tmp",
        },
        text=True,
        errors="replace",
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def clean(name: str) -> None:
    result = run(name)
    if result.returncode != 0 or f"--- PASS: {name}" not in result.stdout:
        raise RuntimeError(f"clean witness {name} failed:\n{result.stdout}")
    print(f"CLEAN PASS {name}")


def killed(name: str, source: Path, changed: str, marker: str) -> None:
    with tempfile.TemporaryDirectory(prefix="db07b1-mutant-") as scratch:
        replacement = Path(scratch) / source.name
        replacement.write_text(changed, encoding="utf-8")
        overlay = Path(scratch) / "overlay.json"
        overlay.write_text(json.dumps({"Replace": {str(source): str(replacement)}}), encoding="utf-8")
        result = run(name, overlay)
        if result.returncode == 0 or marker not in result.stdout:
            raise RuntimeError(f"mutant survived or missed {marker!r}:\n{result.stdout}")
        print(f"MUTANT KILLED {name}: {marker}")


def main() -> None:
    source = PACKAGE / "selection.go"
    contents = source.read_text(encoding="utf-8")
    tie = "plan.TotalTicks < selected.Timing.TotalTicks"
    if contents.count(tie) != 1:
        raise RuntimeError("oldest-tie mutation anchor is not unique")
    clean("TestShortestTieKeepsOldestCandidateControl")
    killed(
        "TestShortestTieKeepsOldestCandidateControl",
        source,
        contents.replace(tie, "plan.TotalTicks <= selected.Timing.TotalTicks", 1),
        "equal-service tie selected index",
    )

    rotational = "plan.TotalTicks < selected.Timing.TotalTicks"
    if contents.count(rotational) != 1:
        raise RuntimeError("rotational-cost mutation anchor is not unique")
    clean("TestShortestServiceIncludesRotationalCostControl")
    killed(
        "TestShortestServiceIncludesRotationalCostControl",
        source,
        contents.replace(
            rotational,
            "plan.SeekTicks+plan.TransferTicks < selected.Timing.SeekTicks+selected.Timing.TransferTicks",
            1,
        ),
        "selection omitted rotational service cost",
    )


if __name__ == "__main__":
    main()
