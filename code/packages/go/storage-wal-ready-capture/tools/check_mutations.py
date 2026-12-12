#!/usr/bin/env python3
"""Check Ready epoch read ordering and damaged-tail refusal."""
from __future__ import annotations
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "ready_capture.go"


def run(name: str, *, fail: bool) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", f"^{name}$", "-v", "."],
        cwd=ROOT, text=True, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, check=False,
    )
    marker = f"--- {'FAIL' if fail else 'PASS'}: {name}"
    if (result.returncode != 0) != fail or marker not in result.stdout:
        raise SystemExit(f"expected named {marker}\n{result.stdout}")
    print(f"observed {marker}")


def mutate(label: str, old: str, new: str, witness: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{label}: source anchor missing")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        run(witness, fail=True)
    finally:
        SOURCE.write_text(original, encoding="utf-8")
    print(f"restored {label}")


def main() -> None:
    run("TestCaptureValidatesEpochAndCheckpointBeforeReadingWAL", fail=False)
    run("TestCaptureReturnsExactDamagedTailError", fail=False)
    mutate(
        "read-wal-before-epoch-mismatch-refusal",
        "if selected.Epoch != epoch {\n\t\treturn Snapshot{}, storagewalreadycommit.ErrCheckpointEpoch\n\t}",
        "if selected.Epoch != epoch {\n\t\t_, _, _ = storagewalreservation.Capture(device, log)\n\t\treturn Snapshot{}, storagewalreadycommit.ErrCheckpointEpoch\n\t}",
        "TestCaptureValidatesEpochAndCheckpointBeforeReadingWAL",
    )
    mutate(
        "accept-damaged-tail",
        "if scan.Tail == storagewalscan.Damaged {\n\t\treturn Snapshot{}, &storagewalappend.DamagedTailError{Page: scan.TailPage, Cause: scan.Cause}\n\t}",
        "if scan.Tail == storagewalscan.Full {\n\t\treturn Snapshot{}, &storagewalappend.DamagedTailError{Page: scan.TailPage, Cause: scan.Cause}\n\t}",
        "TestCaptureReturnsExactDamagedTailError",
    )


if __name__ == "__main__":
    main()
