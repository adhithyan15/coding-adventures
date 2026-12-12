#!/usr/bin/env python3
"""Run named file-range ordering mutations against the focused Go tests."""

from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "file_range.go"
MUTATIONS = {
    "file-number-tie-break": (
        "if left.number < right.number {",
        "if left.number > right.number {",
        "TestCompareSmallestUsesInternalOrderThenAscendingNumber",
    ),
    "inclusive-overlap-boundary": (
        "return rightStartToLeftEnd <= 0, nil",
        "return rightStartToLeftEnd < 0, nil",
        "TestOverlapsInclusivePointAndSeparatedRanges",
    ),
    "user-bound-ascending-comparison": (
        "bytes.Compare(user, smallest.UserKey)",
        "bytes.Compare(smallest.UserKey, user)",
        "TestCompareUserBoundsUsesOnlyUserKeyBytes",
    ),
    "largest-bound-internal-order": (
        "storageleveldbinternalkey.Compare(file.largest, probe)",
        "storageleveldbinternalkey.Compare(probe, file.largest)",
        "TestCompareLargestKeyUsesInternalOrderAndExactErrors",
    ),
}


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="db22zb-mutation-") as temporary:
        temporary_path = Path(temporary)
        for name, (before, after, test_name) in MUTATIONS.items():
            source = SOURCE.read_text(encoding="utf-8")
            if source.count(before) != 1:
                raise SystemExit(f"{name}: expected exactly one mutation anchor")
            mutated = temporary_path / f"{name}.go"
            mutated.write_text(source.replace(before, after, 1), encoding="utf-8")
            overlay = temporary_path / f"{name}.json"
            overlay.write_text(
                json.dumps({"Replace": {str(SOURCE): str(mutated)}}),
                encoding="utf-8",
            )
            result = subprocess.run(
                ["go", "test", "-overlay", str(overlay), "-run", f"^{test_name}$", "./..."],
                cwd=ROOT,
                check=False,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
            )
            if result.returncode == 0:
                raise SystemExit(f"{name}: mutation unexpectedly survived")
            print(f"{name}: rejected by {test_name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
