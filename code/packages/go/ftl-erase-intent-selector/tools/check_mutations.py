#!/usr/bin/env python3
"""Require the target-generation and ambiguity guards to kill their witnesses."""

from __future__ import annotations

import os
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
ENV = os.environ.copy()
ENV.update({"GOTOOLCHAIN": "local", "GOPROXY": "off", "GOMAXPROCS": "2", "GOFLAGS": "-p=1"})

CONTROLS = [
    (
        "ignore-target-generation",
        "selector.go",
        "if intent.Block != targetBlock || intent.CompletedErases != targetCompletedErases {",
        "if intent.Block != targetBlock {",
        "^TestSelectUniquePreservesObservationAndDetachesMask$",
        "--- FAIL: TestSelectUniquePreservesObservationAndDetachesMask",
        "H3B_WITNESS_UNIQUE",
    ),
    (
        "accept-later-exact-after-ambiguity",
        "selector.go",
        "return ftleraseintentset.Selection{}, ErrAmbiguousIntent",
        "selectedIndex = index",
        "^TestSelectUniqueMissingAndAmbiguousReturnZero$",
        "--- FAIL: TestSelectUniqueMissingAndAmbiguousReturnZero/different_masks",
        "H3B_WITNESS_AMBIGUITY",
    ),
    (
        "skip-future-generation-check",
        "bind_window.go",
        "if intent.CompletedErases > blocks[int(intent.Block)].CompletedErases {",
        "if false {",
        "^TestBindWindowPreservesGeometryTargetAndFuturePrecedence$",
        "--- FAIL: TestBindWindowPreservesGeometryTargetAndFuturePrecedence",
        "H3D1_WITNESS_FUTURE",
    ),
    (
        "bind-older-generation-candidate",
        "bind_window.go",
        "selection, err := SelectUnique(int64(blockIndex), block.CompletedErases, accepted)",
        "selection, err := SelectUnique(int64(blockIndex), block.CompletedErases-1, accepted)",
        "^TestBindWindowSelectsEveryIncompleteBlockBeforeBinding$",
        "--- FAIL: TestBindWindowSelectsEveryIncompleteBlockBeforeBinding",
        "H3D1_WITNESS_OLDER",
    ),
]


def run(args: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        args,
        cwd=ROOT,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def main() -> None:
    originals = {relative: (ROOT / relative).read_text(encoding="utf-8") for _, relative, *_ in CONTROLS}
    try:
        for name, relative, old, new, test_name, failure_line, witness in CONTROLS:
            source = ROOT / relative
            original = originals[relative]
            if original.count(old) != 1:
                raise SystemExit(f"{name}: {relative} anchor count is {original.count(old)}, expected 1")
            source.write_text(original.replace(old, new, 1), encoding="utf-8")
            completed = run(["go", "test", "-count=1", "-run", test_name, "./..."])
            if completed.returncode == 0 or failure_line not in completed.stdout or witness not in completed.stdout:
                raise SystemExit(f"{name}: selected witness did not fail as intended\n{completed.stdout}")
            print(f"KILLED {name}: {failure_line}: {witness}")
    finally:
        for relative, original in originals.items():
            (ROOT / relative).write_text(original, encoding="utf-8")

    completed = run(["go", "test", "-count=1", "./..."])
    if completed.returncode != 0:
        raise SystemExit(f"clean package control failed\n{completed.stdout}")
    print("PASS clean package control")


if __name__ == "__main__":
    main()
