#!/usr/bin/env python3
"""Verify durable Resetting authorization and physical WAL rank transfer."""

from __future__ import annotations

import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "advance.go"
WITNESS = "TestWitnessedDamagedCommitAdvancesOnlyAfterAdmission"


def run(*, fail: bool) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", f"^{WITNESS}$", "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    marker = f"--- {'FAIL' if fail else 'PASS'}: {WITNESS}"
    if (result.returncode != 0) != fail or marker not in result.stdout:
        raise SystemExit(f"expected named {marker}\n{result.stdout}")
    print(f"observed {marker}")


def mutate(label: str, old: str, new: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{label}: source anchor missing")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        run(fail=True)
    finally:
        SOURCE.write_text(original, encoding="utf-8")
    print(f"restored {label}")


def main() -> None:
    run(fail=False)
    mutate(
        "clear-before-durable-resetting",
        """\t\treport.Resetting, err = storagewalcheckpointpublication.Publish(device, log, data, checkpoint, resetting)
\t\tif err != nil {
\t\t\treturn report, err
\t\t}""",
        """\t\treport.Clear, err = storagewalcheckpointclear.Clear(device, log, data, checkpoint)
\t\tif err != nil {
\t\t\treturn report, err
\t\t}
\t\treport.Resetting, err = storagewalcheckpointpublication.Publish(device, log, data, checkpoint, resetting)
\t\tif err != nil {
\t\t\treturn report, err
\t\t}""",
    )
    mutate(
        "lose-last-physical-rank",
        "PreviousLSN: opened.Replay.LastLSN,",
        "PreviousLSN: opened.Replay.LastLSN - 1,",
    )


if __name__ == "__main__":
    main()
