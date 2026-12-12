#!/usr/bin/env python3
"""Require named clean witnesses and the two intended bank-selection mutants."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "select.go"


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
    witness("^TestCrossBankVotesDoNotFormBank$", "--- PASS: TestCrossBankVotesDoNotFormBank", False, "clean bank boundary")
    witness("^TestNewerBankWins$", "--- PASS: TestNewerBankWins", False, "clean generation choice")
    mutate(
        "accept-cross-bank-pair",
        "bank0, bank0Agrees := agreeingBank(records, valid, 0)",
        "bank0, bank0Agrees := agreeingBank(records, valid, 1)",
        "^TestCrossBankVotesDoNotFormBank$",
        "--- FAIL: TestCrossBankVotesDoNotFormBank",
    )
    mutate(
        "choose-older-bank",
        "if bank1.Generation > bank0.Generation {",
        "if bank1.Generation < bank0.Generation {",
        "^TestNewerBankWins$",
        "--- FAIL: TestNewerBankWins",
    )


if __name__ == "__main__":
    main()
