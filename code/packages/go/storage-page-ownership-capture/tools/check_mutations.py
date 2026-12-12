#!/usr/bin/env python3
"""Check that capture reads the mapped cell and verifies its page identity."""

from __future__ import annotations

import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "capture.go"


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
    run("TestCaptureReadsExactlyTheMappedCellAcrossBlockWidths", fail=False)
    run("TestCaptureRejectsMalformedOrAliasedCellWithZeroSnapshot", fail=False)
    run("TestCaptureFromRequiresExactAdmittedDataPageWidth", fail=False)
    mutate(
        "accept-valid-size-cell-with-wrong-layout-width",
        "\tif int64(len(page)) != pageWidth {\n\t\treturn Snapshot{}, storagepageownershipcell.ErrWidth\n\t}",
        "",
        "TestCaptureFromRequiresExactAdmittedDataPageWidth",
    )
    mutate(
        "read-managed-page-instead-of-cell",
        "page, err := read(cellID)",
        "page, err := read(pageID)",
        "TestCaptureFromResolvesBeforeReaderAndReadsExactlyOneCell",
    )
    mutate(
        "accept-neighbor-page-identity",
        "storagepageownershipcell.DecodePage(page, pageID)",
        "storagepageownershipcell.DecodePage(page, pageID+1)",
        "TestCaptureRejectsMalformedOrAliasedCellWithZeroSnapshot",
    )


if __name__ == "__main__":
    main()
