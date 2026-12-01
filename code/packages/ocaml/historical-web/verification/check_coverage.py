"""Require fresh native Bisect exports and the HWEB20 95% source gate."""

from __future__ import annotations

import glob
import re
import subprocess
import sys
from pathlib import Path


def coverage_counts(summary: str) -> tuple[int, int] | None:
    match = re.search(
        r"^\s*[0-9]+(?:\.[0-9]+)?\s+%\s+(\d+)/(\d+)\s+src/coding_adventures_historical_web\.ml\s*$",
        summary,
        re.MULTILINE,
    )
    return None if match is None else (int(match.group(1)), int(match.group(2)))


def passes_gate(covered: int, total: int) -> bool:
    return (
        total > 0 and covered >= 0 and covered <= total and covered * 100 >= total * 95
    )


def main() -> int:
    unit = glob.glob("bisect-unit*.coverage")
    fuzz = glob.glob("bisect-fuzz*.coverage")
    if not unit or not fuzz:
        print(
            "coverage gate: missing fresh unit or fuzz coverage export", file=sys.stderr
        )
        return 1
    if any(Path(path).stat().st_size == 0 for path in unit + fuzz):
        print("coverage gate: empty Bisect export", file=sys.stderr)
        return 1

    try:
        coverage_files = sorted(unit + fuzz)
        report = subprocess.run(
            [
                "bisect-ppx-report",
                "summary",
                "--per-file",
                "--expect",
                "src/coding_adventures_historical_web.ml",
            ]
            + coverage_files,
            check=True,
            capture_output=True,
            text=True,
        )
    except (OSError, subprocess.CalledProcessError) as error:
        print(f"coverage gate: fresh Bisect report failed: {error}", file=sys.stderr)
        return 1
    counts = coverage_counts(report.stdout)
    if counts is None or counts[1] == 0:
        print(
            "coverage gate: expected native parser source is absent from report",
            file=sys.stderr,
        )
        return 1
    covered, total = counts
    percent = 100.0 * covered / total
    if not passes_gate(covered, total):
        print(
            f"coverage gate: {covered}/{total} ({percent:.2f}%) is below required 95.00%",
            file=sys.stderr,
        )
        return 1
    print(f"coverage gate: {percent:.2f}% native parser coverage (required 95.00%)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
