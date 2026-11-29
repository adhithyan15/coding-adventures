#!/usr/bin/env python3
"""Run named clean queue controls and two exact state-transition mutants."""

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


def killed(name: str, source: Path, replacement_text: str, marker: str) -> None:
    with tempfile.TemporaryDirectory(prefix="db07a-mutant-") as scratch:
        replacement = Path(scratch) / source.name
        replacement.write_text(replacement_text, encoding="utf-8")
        overlay = Path(scratch) / "overlay.json"
        overlay.write_text(json.dumps({"Replace": {str(source): str(replacement)}}), encoding="utf-8")
        result = run(name, overlay)
        if result.returncode == 0 or marker not in result.stdout:
            raise RuntimeError(f"mutant survived or missed {marker!r}:\n{result.stdout}")
        print(f"MUTANT KILLED {name}: {marker}")


def main() -> None:
    source = PACKAGE / "queue.go"
    contents = source.read_text(encoding="utf-8")

    selected = "id := state.pending[index]\n\tcopy(next.pending[index:], state.pending[index+1:int(state.pendingCount)])"
    if contents.count(selected) != 1:
        raise RuntimeError("selected-dispatch mutation anchor is not unique")
    clean("TestDispatchesOldestPendingRequestControl")
    killed(
        "TestDispatchesOldestPendingRequestControl",
        source,
        contents.replace(selected, "id := state.pending[int(state.pendingCount)-1]\n\tcopy(next.pending[index:], state.pending[index+1:int(state.pendingCount)])", 1),
        "dispatch selected ID",
    )

    capacity = "if int(state.pendingCount)+int(state.activeCount) >= int(state.depth) {"
    if contents.count(capacity) != 1:
        raise RuntimeError("active-capacity mutation anchor is not unique")
    clean("TestCapacityIncludesActiveRequestsControl")
    killed(
        "TestCapacityIncludesActiveRequestsControl",
        source,
        contents.replace(capacity, "if int(state.pendingCount) >= int(state.depth) {", 1),
        "submit while active returned state",
    )

    clean("TestDispatchAtActivatesSelectedControl")
    killed(
        "TestDispatchAtActivatesSelectedControl",
        source,
        contents.replace(selected, "id := state.pending[0]\n\tcopy(next.pending[index:], state.pending[index+1:int(state.pendingCount)])", 1),
        "selected pending ID",
    )

    remaining = "copy(next.pending[index:], state.pending[index+1:int(state.pendingCount)])"
    if contents.count(remaining) != 1:
        raise RuntimeError("remaining-order mutation anchor is not unique")
    clean("TestDispatchAtPreservesArrivalOrderControl")
    killed(
        "TestDispatchAtPreservesArrivalOrderControl",
        source,
        contents.replace(remaining, "copy(next.pending[index:], state.pending[:int(state.pendingCount)-1])", 1),
        "remaining pending order changed",
    )


if __name__ == "__main__":
    main()
