#!/usr/bin/env python3
"""Require named publication witnesses and targeted negative controls."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "publish.go"


def witness(selector: str, marker: str, fails: bool, label: str) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", selector, "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    expected_code = result.returncode != 0
    if expected_code != fails or marker not in result.stdout:
        raise SystemExit(f"{label}: expected named {'FAIL' if fails else 'PASS'} witness\n{result.stdout}")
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
    witness(
        "^TestPublishCompletesFirstBankBeforeSecond$",
        "--- PASS: TestPublishCompletesFirstBankBeforeSecond",
        False,
        "clean bank order",
    )
    witness(
        "^TestPublishOnlyConfirmsAfterFourthBarrier$",
        "--- PASS: TestPublishOnlyConfirmsAfterFourthBarrier",
        False,
        "clean final acknowledgement",
    )
    mutate(
        "interleave-bank-pages",
        "for slot := int64(0); slot < 4; slot++ {",
        "for _, slot := range []int64{0, 2, 1, 3} {",
        "^TestPublishCompletesFirstBankBeforeSecond$",
        "--- FAIL: TestPublishCompletesFirstBankBeforeSecond",
    )
    mutate(
        "publish-after-two-copies",
        "report.ConfirmedCopies++\n\t}\n\treport.Published = true",
        "report.ConfirmedCopies++\n\t\tif report.ConfirmedCopies == 2 { report.Published = true }\n\t}\n\treport.Published = true",
        "^TestPublishOnlyConfirmsAfterFourthBarrier$",
        "--- FAIL: TestPublishOnlyConfirmsAfterFourthBarrier",
    )


if __name__ == "__main__":
    main()
