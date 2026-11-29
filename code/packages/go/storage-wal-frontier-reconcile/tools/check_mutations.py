#!/usr/bin/env python3
"""Require named clean witnesses and both intended frontier repair mutants."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "reconcile.go"


def witness(selector: str, marker: str, failure: bool, label: str) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", selector, "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    if (result.returncode != 0) != failure or marker not in result.stdout:
        raise SystemExit(f"{label}: expected named {'FAIL' if failure else 'PASS'} witness\n{result.stdout}")
    print(f"{label}: observed {marker}")


def mutate(label: str, old: str, new: str, selector: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{label}: source anchor missing")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        witness(selector, marker, True, label)
    finally:
        SOURCE.write_text(original, encoding="utf-8")


def main() -> None:
    witness("^TestReconcileWritesOnlyDissentingSlot$", "--- PASS: TestReconcileWritesOnlyDissentingSlot", False, "clean dissent selection")
    witness("^TestReconcileBarrierFailurePreservesExactReceipt$", "--- PASS: TestReconcileBarrierFailurePreservesExactReceipt", False, "clean barrier receipt")
    mutate(
        "write-an-agreeing-slot",
        "slot := int64(0)",
        "slot := int64(1)",
        "^TestReconcileWritesOnlyDissentingSlot$",
        "--- FAIL: TestReconcileWritesOnlyDissentingSlot",
    )
    mutate(
        "confirm-before-barrier-ack",
        "if err := pager.Flush(); err != nil {",
        "report.Confirmed = true\n\tif err := pager.Flush(); err != nil {",
        "^TestReconcileBarrierFailurePreservesExactReceipt$",
        "--- FAIL: TestReconcileBarrierFailurePreservesExactReceipt",
    )


if __name__ == "__main__":
    main()
