#!/usr/bin/env python3
"""Kill SST table index and bounded all-or-nothing mutations."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "assemble.go"
GO = os.environ.get("GO", "go")


def run(test: str, replacement: str | None = None) -> subprocess.CompletedProcess[str]:
    with tempfile.TemporaryDirectory(prefix="sst-assemble-mutant-") as temporary:
        command = [GO, "test", "-count=1", "-run", f"^{test}$"]
        if replacement is not None:
            overlay_source = Path(temporary) / SOURCE.name
            overlay_source.write_text(replacement, encoding="utf-8")
            overlay = Path(temporary) / "overlay.json"
            overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(overlay_source)}}), encoding="utf-8")
            command.append(f"-overlay={overlay}")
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


def kill(name: str, test: str, before: str, after: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(before) != 1:
        raise SystemExit(f"{name}: mutation anchor is not unique")
    clean = run(test)
    if clean.returncode != 0:
        raise SystemExit(f"{name}: clean witness failed:\n{clean.stdout}")
    mutant = run(test, source.replace(before, after, 1))
    if mutant.returncode == 0 or marker not in mutant.stdout:
        raise SystemExit(f"{name}: mutant survived or missed {marker!r}:\n{mutant.stdout}")
    print(f"PASS {name}")


kill(
    "index-separator-is-exact-block-last-key",
    "TestAssembleRetainsVersionsTombstonesAndExactLastKeySeparators",
    "Key: previousKey, Value: handleBytes",
    "Key: previousKey[:len(previousKey)-1], Value: handleBytes",
    "coverage verification:",
)
kill(
    "index-handle-excludes-block-trailer",
    "TestAssembleRetainsVersionsTombstonesAndExactLastKeySeparators",
    "handle := storagesstblockhandle.Handle{Offset: totalBytes, Size: uint64(len(payload))}",
    "handle := storagesstblockhandle.Handle{Offset: totalBytes, Size: uint64(len(payload)) + 5}",
    "coverage verification:",
)
kill(
    "table-byte-cap-withholds-partial-file",
    "TestAssembleRefusesWrongKindInvalidLimitsOversizeAndTableCap",
    "if uint64(len(chunk)) > limits.MaxTableBytes-totalBytes {\n\t\t\treturn ErrTableTooLarge\n\t\t}",
    "if false {\n\t\t\treturn ErrTableTooLarge\n\t\t}",
    "post-data table cap",
)
