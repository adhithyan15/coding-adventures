#!/usr/bin/env python3
"""Run named clean-controlled WAL reservation mutations."""

from __future__ import annotations

import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "reservation.go"


def run_mutation(name: str, old: str, new: str, test_name: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{name}: source anchor missing")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        result = subprocess.run(
            ["go", "test", "-count=1", "-v", "-run", f"^{test_name}$", "."],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        marker = f"--- FAIL: {test_name}"
        if result.returncode == 0 or marker not in result.stdout:
            raise SystemExit(f"{name}: expected named failure {marker!r}\n{result.stdout}")
        print(f"{name}: rejected by named test {test_name}")
        print(result.stdout.rstrip())
    finally:
        SOURCE.write_text(original, encoding="utf-8")


def main() -> int:
    if len(sys.argv) != 1:
        raise SystemExit("usage: python3 tools/check_mutations.py")
    clean_cases = (
        "TestCaptureRejectsBlockWidthAndPreservesHardScanErrors",
        "TestCaptureReadsFullReservationInOrderAtNonzeroOffset",
        "TestCapturePagesReadOrderIsExactlyOnce",
        "TestCapturePagesReturnsNoPartialOnEachReadFailure",
    )
    for test_name in clean_cases:
        result = subprocess.run(
            ["go", "test", "-count=1", "-v", "-run", f"^{test_name}$", "."],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        marker = f"--- PASS: {test_name}"
        if result.returncode != 0 or marker not in result.stdout:
            raise SystemExit(f"clean witness missing {marker!r}\n{result.stdout}")
        print(f"clean witness: observed {marker}")

    loop = "for page := int64(0); page < layout.PageCount; page++ {"
    run_mutation(
        "stop-at-first-vacant-page",
        loop,
        "for page := int64(0); page < 1; page++ {",
        "TestCaptureRejectsBlockWidthAndPreservesHardScanErrors",
    )
    run_mutation(
        "read-beyond-reservation",
        "\treturn pager, pages, nil",
        "\tif _, err := pager.ReadPage(layout.PageCount); err != nil {\n\t\treturn storagepageio.Pager{}, nil, err\n\t}\n\treturn pager, pages, nil",
        "TestCaptureReadsFullReservationInOrderAtNonzeroOffset",
    )
    run_mutation(
        "stop-before-complete-raw-reservation",
        loop,
        "for page := int64(0); page < 1; page++ {",
        "TestCapturePagesReadOrderIsExactlyOnce",
    )
    run_mutation(
        "expose-partial-pages-on-read-failure",
        "\t\tpages[int(page)], err = pager.ReadPage(page)\n\t\tif err != nil {\n\t\t\treturn storagepageio.Pager{}, nil, err",
        "\t\tpages[int(page)], err = pager.ReadPage(page)\n\t\tif err != nil {\n\t\t\treturn pager, pages, err",
        "TestCapturePagesReturnsNoPartialOnEachReadFailure",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
