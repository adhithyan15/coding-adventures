#!/usr/bin/env python3
"""Run clean named witnesses and two isolated WAL/tree-fence mutants."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "reuse_plan.go"
GO = os.environ.get("GO", "go")


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(test: str, *, expect_pass: bool, marker: str) -> None:
    process = subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test}$", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    okay = process.returncode == 0 if expect_pass else process.returncode != 0
    if not okay or marker not in process.stdout:
        raise SystemExit(f"{test}: exit={process.returncode}, expected marker {marker!r}\n{process.stdout}")
    print(f"{'PASS' if expect_pass else 'KILLED'} {test}: {marker}")


def mutant(name: str, old: str, new: str, test: str, failure: str) -> None:
    original = SOURCE.read_bytes()
    text = original.decode("utf-8")
    if text.count(old) != 1:
        raise SystemExit(f"{name}: expected one source anchor, found {text.count(old)}")
    with tempfile.NamedTemporaryFile(prefix="db13e4b3c2-source-", dir="/tmp", delete=False) as backup:
        backup.write(original)
        backup_path = Path(backup.name)
    try:
        SOURCE.write_text(text.replace(old, new, 1), encoding="utf-8")
        run(test, expect_pass=False, marker=failure)
    finally:
        SOURCE.write_bytes(backup_path.read_bytes())
        backup_path.unlink()
    if digest(SOURCE.read_bytes()) != digest(original):
        raise SystemExit(f"{name}: production source was not restored")
    print(f"RESTORED {name}: sha256={digest(original)}")


def main() -> None:
    baseline = SOURCE.read_bytes()
    run(
        "TestPrepareRejectsEveryWALImageReferenceIncludingOpenTransaction",
        expect_pass=True,
        marker="--- PASS: TestPrepareRejectsEveryWALImageReferenceIncludingOpenTransaction",
    )
    run(
        "TestPrepareChecksPageThenCellAndCapacityBeforePlacement",
        expect_pass=True,
        marker="--- PASS: TestPrepareChecksPageThenCellAndCapacityBeforePlacement",
    )
    mutant(
        "unfinished-wal-image-reference-omitted",
        "if walReferencesPage(ready.Scan.Records, request.PageID, cellID) {",
        "if false {",
        "TestPrepareRejectsEveryWALImageReferenceIncludingOpenTransaction",
        "--- FAIL: TestPrepareRejectsEveryWALImageReferenceIncludingOpenTransaction",
    )
    mutant(
        "protected-cell-check-skipped",
        "if cellReport.Protected {",
        "if false && cellReport.Protected {",
        "TestPrepareChecksPageThenCellAndCapacityBeforePlacement",
        "--- FAIL: TestPrepareChecksPageThenCellAndCapacityBeforePlacement",
    )
    if digest(SOURCE.read_bytes()) != digest(baseline):
        raise SystemExit("final source digest differs from original")
    print(f"FINAL SOURCE sha256={digest(baseline)}")


if __name__ == "__main__":
    main()
