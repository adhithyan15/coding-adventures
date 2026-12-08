#!/usr/bin/env python3
"""Kill run-tie precedence and exact-duplicate advancement mutations."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "merge.go"
GO = os.environ.get("GO", "go")
TEST = "TestPortableDecimalSequenceFixtureAndTiePrecedence"


def run(replacement: str | None = None) -> subprocess.CompletedProcess[str]:
    with tempfile.TemporaryDirectory(prefix="lsm-frozen-merge-mutant-") as temporary:
        command = [GO, "test", "-count=1", "-run", f"^{TEST}$"]
        if replacement is not None:
            overlay_source = Path(temporary) / SOURCE.name
            overlay_source.write_text(replacement, encoding="utf-8")
            overlay = Path(temporary) / "overlay.json"
            overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(overlay_source)}}), encoding="utf-8")
            command.extend([f"-overlay={overlay}"])
        command.append(".")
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
            },
            text=True,
            errors="replace",
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )


def kill(name: str, before: str, after: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(before) != 1:
        raise SystemExit(f"{name}: mutation anchor is not unique")
    clean = run()
    if clean.returncode != 0:
        raise SystemExit(f"{name}: clean witness failed:\n{clean.stdout}")
    mutant = run(source.replace(before, after, 1))
    if mutant.returncode == 0 or marker not in mutant.stdout:
        raise SystemExit(f"{name}: mutant survived or missed {marker!r}:\n{mutant.stdout}")
    print(f"PASS {name}")


kill(
    "later-run-wins-tie",
    "compare(cursor.runs[index].entry.InternalKey, cursor.runs[best].entry.InternalKey) < 0",
    "compare(cursor.runs[index].entry.InternalKey, cursor.runs[best].entry.InternalKey) <= 0",
    "exact duplicate selected",
)
kill(
    "older-copy-not-advanced",
    "compare(cursor.runs[index].entry.InternalKey, selectedKey) == 0",
    "compare(cursor.runs[index].entry.InternalKey, selectedKey) == 0 && index == best",
    "merged count=",
)
