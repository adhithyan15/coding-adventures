#!/usr/bin/env python3
"""Check the two safety gates for witnessed damaged-commit recovery."""

from __future__ import annotations

import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "recovery_plan.go"


def run(name: str, *, fail: bool) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", f"^{name}$", "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    marker = f"--- {'FAIL' if fail else 'PASS'}: {name}"
    if (result.returncode != 0) != fail or marker not in result.stdout:
        raise SystemExit(f"expected {marker}\n{result.stdout}")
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
    run("TestVacantPredecessorCannotBeSynthesized", fail=False)
    run("TestFallbackRejectsBadPrefixAndEveryLaterGrammarError", fail=False)
    mutate(
        "allow-zero-damaged-predecessor",
        "!hasNonzero(pages[damagedPage])",
        "false",
        "TestVacantPredecessorCannotBeSynthesized",
    )
    mutate(
        "skip-complete-suffix-redo-preflight",
        "records := ordinaryRecords(completed.Entries)\n\tif _, err := storagewalredoplan.Plan(data, records); err != nil {\n\t\treturn Plan{}, strictErr\n\t}",
        "records := ordinaryRecords(completed.Entries)",
        "TestFallbackRejectsBadPrefixAndEveryLaterGrammarError",
    )


if __name__ == "__main__":
    main()
