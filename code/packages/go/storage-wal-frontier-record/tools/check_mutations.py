#!/usr/bin/env python3
"""Check two named WAL frontier semantic mutants against focused tests."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "frontier.go"


def run(selector: str, marker: str, should_fail: bool, label: str) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", selector, "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    expected = "FAIL" if should_fail else "PASS"
    if (result.returncode != 0) != should_fail or marker not in result.stdout:
        raise SystemExit(f"{label}: expected named {expected} witness\n{result.stdout}")
    print(f"{label}: observed {marker}")


def mutate(label: str, old: str, new: str, selector: str, marker: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{label}: source anchor not found")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        run(selector, marker, True, label)
    finally:
        SOURCE.write_text(original, encoding="utf-8")


def main() -> None:
    run("^TestDecodeRejectsStagedGuard$", "--- PASS: TestDecodeRejectsStagedGuard", False, "clean guard control")
    run("^TestDecodeRejectsBaselineRankOne$", "--- PASS: TestDecodeRejectsBaselineRankOne", False, "clean rank control")
    mutate(
        "admit-staged-guard",
        "if payload[5] != 0 {",
        "if false {",
        "^TestDecodeRejectsStagedGuard$",
        "--- FAIL: TestDecodeRejectsStagedGuard",
    )
    mutate(
        "admit-baseline-rank-one",
        "if record.LastCommitLSN != 0 {",
        "if record.LastCommitLSN > maxPortable {",
        "^TestDecodeRejectsBaselineRankOne$",
        "--- FAIL: TestDecodeRejectsBaselineRankOne",
    )


if __name__ == "__main__":
    main()
