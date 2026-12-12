#!/usr/bin/env python3
"""Run named mixed-suffix scanner mutation witnesses."""

from __future__ import annotations

import hashlib
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "scan.go"


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(go: str, test_name: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [go, "test", "-count=1", "-run", f"^{test_name}$", "./..."],
        cwd=ROOT,
        env=os.environ.copy(),
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def main() -> int:
    go = os.environ.get("GO", shutil.which("go"))
    if not go:
        print("go executable was not found", file=sys.stderr)
        return 2
    original = SOURCE.read_bytes()
    original_hash = hashlib.sha256(original).hexdigest()
    cases = [
        (
            "erased-hole",
            "TestCleanErasedHoleControl",
            "erased hole must stop committed suffix",
            "\t\tprogress = next\n\t\tswitch outcome {",
            "\t\tif outcome != ftlmetadataappendprefix.FirstErased {\n\t\t\tprogress = next\n\t\t}\n\t\tswitch outcome {",
        ),
        (
            "exact-duplicate",
            "TestCleanExactDuplicateControl",
            "exact duplicate was retained as new acceptance",
            "\t\tcase ftlmetadataappendprefix.Duplicate, ftlmetadataappendprefix.ErasedTail, ftlmetadataappendprefix.Spent:\n\t\t\t// These states add no newly accepted record.",
            "\t\tcase ftlmetadataappendprefix.Duplicate:\n\t\t\tresult.Accepted = append(result.Accepted, observation)\n\t\tcase ftlmetadataappendprefix.ErasedTail, ftlmetadataappendprefix.Spent:\n\t\t\t// These states add no newly accepted record.",
        ),
        (
            "accepted-lead",
            "TestCleanAcceptedLeadRecordControl",
            "accepted lead observation was dropped",
            "\t\tcase ftlmetadataappendprefix.Accepted:\n\t\t\tresult.Accepted = append(result.Accepted, observation)",
            "\t\tcase ftlmetadataappendprefix.Accepted:\n\t\t\tif observation.Family != ftlcheckpointsuffixrecordslot.LeadEraseIntent {\n\t\t\t\tresult.Accepted = append(result.Accepted, observation)\n\t\t\t}",
        ),
    ]
    try:
        for name, test_name, marker, before, after in cases:
            clean = run(go, test_name)
            if clean.returncode != 0:
                print(f"{name}: clean witness failed\n{clean.stdout}", file=sys.stderr)
                return 1
            text = SOURCE.read_text()
            if text.count(before) != 1:
                print(f"{name}: mutation anchor count was {text.count(before)}", file=sys.stderr)
                return 1
            SOURCE.write_text(text.replace(before, after, 1))
            mutated = run(go, test_name)
            if mutated.returncode == 0 or marker not in mutated.stdout:
                print(f"{name}: mutant was not killed by its named assertion\n{mutated.stdout}", file=sys.stderr)
                return 1
            print(f"PASS {name}: {marker}")
            SOURCE.write_bytes(original)
    finally:
        SOURCE.write_bytes(original)
    if digest(SOURCE) != original_hash:
        print("scan.go was not restored byte-for-byte", file=sys.stderr)
        return 1
    print(f"PASS source restored sha256={original_hash}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
