#!/usr/bin/env python3
"""Run separate named clean witnesses and exact history-check mutations."""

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
    marker = f"--- PASS: {name}"
    if result.returncode != 0 or marker not in result.stdout:
        raise RuntimeError(f"clean witness {name} failed:\n{result.stdout}")
    print(f"CLEAN PASS {name}")


def killed(name: str, source: Path, replacement_text: str, marker: str) -> None:
    with tempfile.TemporaryDirectory(prefix="db14c3b2-mutant-") as scratch:
        destination = Path(scratch) / source.name
        destination.write_text(replacement_text, encoding="utf-8")
        overlay = Path(scratch) / "overlay.json"
        overlay.write_text(json.dumps({"Replace": {str(source): str(destination)}}), encoding="utf-8")
        result = run(name, overlay)
        if result.returncode == 0 or marker not in result.stdout:
            raise RuntimeError(f"mutant {name} survived or missed {marker!r}:\n{result.stdout}")
        print(f"MUTANT KILLED {name}: {marker}")


def main() -> None:
    lower = PACKAGE.parent / "storage-register-history" / "history.go"
    lower_text = lower.read_text(encoding="utf-8")
    stale_anchor = "if operation.Value != current {"
    if lower_text.count(stale_anchor) != 1:
        raise RuntimeError("stale-read mutation anchor is not unique")
    clean("TestRejectsStaleSuccessfulReadControl")
    killed(
        "TestRejectsStaleSuccessfulReadControl",
        lower,
        lower_text.replace(stale_anchor, "if false {", 1),
        "stale successful read was admitted",
    )

    history = PACKAGE / "history_test.go"
    history_text = history.read_text(encoding="utf-8")
    order_anchor = "if prior.Interval.End < operation.Interval.Begin && !used[predecessor] {"
    if history_text.count(order_anchor) != 1:
        raise RuntimeError("real-time-order mutation anchor is not unique")
    clean("TestRejectsWitnessWithoutRealTimeConstraints")
    killed(
        "TestRejectsWitnessWithoutRealTimeConstraints",
        history,
        history_text.replace(order_anchor, "if false && prior.Interval.End < operation.Interval.Begin && !used[predecessor] {", 1),
        "witness without real-time predecessor was accepted",
    )


if __name__ == "__main__":
    main()
