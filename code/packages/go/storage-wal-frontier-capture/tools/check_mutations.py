#!/usr/bin/env python3
"""Run clean named controls for frontier padding and overlap admission."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "capture.go"


def witness(selector: str, marker: str, failure: bool, label: str) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", selector, "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    expected = "FAIL" if failure else "PASS"
    if (result.returncode != 0) != failure or marker not in result.stdout:
        raise SystemExit(f"{label}: expected named {expected} witness\n{result.stdout}")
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
    witness("^TestNonzeroPaddingIsNonvote$", "--- PASS: TestNonzeroPaddingIsNonvote", False, "clean padding gate")
    witness("^TestValidatePreservesLayoutShapeGeometryAndOverlapOrder$", "--- PASS: TestValidatePreservesLayoutShapeGeometryAndOverlapOrder", False, "clean overlap gate")
    witness("^TestValidateBankDetectsFourthPageOnlyOverlap$", "--- PASS: TestValidateBankDetectsFourthPageOnlyOverlap", False, "clean four-page overlap gate")
    witness("^TestCaptureBankPaddingIsNonvote$", "--- PASS: TestCaptureBankPaddingIsNonvote", False, "clean padded bank gate")
    mutate(
        "admit-nonzero-padding",
        "if hasNonzeroPadding(page[storagewalfrontierrecord.FrameBytes:]) {",
        "if false {",
        "^TestNonzeroPaddingIsNonvote$",
        "--- FAIL: TestNonzeroPaddingIsNonvote",
    )
    mutate(
        "ignore-frontier-overlap",
        "if overlaps(frontier, log) || overlaps(frontier, data) || overlaps(frontier, checkpoint) {",
        "if false {",
        "^TestValidatePreservesLayoutShapeGeometryAndOverlapOrder$",
        "--- FAIL: TestValidatePreservesLayoutShapeGeometryAndOverlapOrder",
    )
    mutate(
        "ignore-fourth-page-data-overlap",
        "if overlaps(frontier, log) || overlaps(frontier, data) || overlaps(frontier, checkpoint) {",
        "if overlaps(frontier, log) || false || overlaps(frontier, checkpoint) {",
        "^TestValidateBankDetectsFourthPageOnlyOverlap$",
        "--- FAIL: TestValidateBankDetectsFourthPageOnlyOverlap",
    )
    mutate(
        "admit-padded-bank-vote",
        "if hasNonzeroPadding(page[storagewalfrontierrecord.FrameBytes:]) {",
        "if false {",
        "^TestCaptureBankPaddingIsNonvote$",
        "--- FAIL: TestCaptureBankPaddingIsNonvote",
    )


if __name__ == "__main__":
    main()
