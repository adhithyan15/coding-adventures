#!/usr/bin/env python3
"""Behavioral controls for the held manifest append owner."""
from __future__ import annotations

import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "writer.go"


def run(name: str, before: str, after: str, test: str, witness: str) -> None:
    original = SOURCE.read_text()
    if original.count(before) != 1:
        raise SystemExit(f"{name}: expected one mutation anchor, found {original.count(before)}")
    try:
        SOURCE.write_text(original.replace(before, after, 1))
        result = subprocess.run(
            ["go", "test", "-count=1", "-run", test, "./..."],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0:
            raise SystemExit(f"{name}: mutant unexpectedly passed")
        if test not in result.stdout or witness not in result.stdout:
            raise SystemExit(f"{name}: failed unexpectedly:\n{result.stdout}")
        print(f"PASS {name}: {test} observed {witness}")
    finally:
        SOURCE.write_text(original)


def main() -> None:
    run(
        "advance-on-lost-sync-acknowledgement",
        "\t\treturn receipt, err\n\t}\n\tstate.end = progress.End",
        "\t\tstate.end = progress.End\n\t\treturn receipt, err\n\t}\n\tstate.end = progress.End",
        "TestLostSyncAcknowledgementPoisonsWithoutAdvancingEnd",
        "acknowledged end=",
    )
    run(
        "allow-retry-after-partial-write",
        "if progress.Stage != storageleveldblogdurableappend.StageNoEffects {",
        "if progress.Stage == storageleveldblogdurableappend.StageSyncUncertain {",
        "TestPartialWritePoisonsAndNeverRetries",
        "partial append=",
    )


if __name__ == "__main__":
    main()
