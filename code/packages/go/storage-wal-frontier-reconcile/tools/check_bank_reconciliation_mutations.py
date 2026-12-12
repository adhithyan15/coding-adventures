#!/usr/bin/env python3
"""Require named clean receipts and intended bank-repair mutants."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "reconcile.go"


def witness(selector: str, marker: str, failure: bool, label: str) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", selector, "-v", "."],
        cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False,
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
    witness("^TestReconcileBankRepairsOnlyUnmatchedSlots$", "--- PASS: TestReconcileBankRepairsOnlyUnmatchedSlots", False, "clean repair selection")
    witness("^TestReconcileBankFlushFailurePreservesAcknowledgedPrefix$", "--- PASS: TestReconcileBankFlushFailurePreservesAcknowledgedPrefix", False, "clean partial-repair receipt")
    mutate(
        "rewrite-an-agreeing-bank-slot",
        "if matches {\n\t\t\tcontinue\n\t\t}",
        "if matches && slot == -1 {\n\t\t\tcontinue\n\t\t}",
        "^TestReconcileBankRepairsOnlyUnmatchedSlots$",
        "--- FAIL: TestReconcileBankRepairsOnlyUnmatchedSlots",
    )
    mutate(
        "confirm-after-failed-bank-barrier",
        "if err := pager.Flush(); err != nil {\n\t\t\treturn report, err\n\t\t}\n\t\treport.ConfirmedRepairs++",
        "if err := pager.Flush(); err != nil {\n\t\t\treport.Confirmed = true\n\t\t\treturn report, err\n\t\t}\n\t\treport.ConfirmedRepairs++",
        "^TestReconcileBankFlushFailurePreservesAcknowledgedPrefix$",
        "--- FAIL: TestReconcileBankFlushFailurePreservesAcknowledgedPrefix",
    )


if __name__ == "__main__":
    main()
