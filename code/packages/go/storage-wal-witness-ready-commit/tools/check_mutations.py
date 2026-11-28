#!/usr/bin/env python3
"""Require two named ready-commit safety witnesses to catch semantic mutants."""

from __future__ import annotations

import os
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "ready_commit.go"
PROOF = ROOT.parents[3] / "proof"


def run(test_name: str, label: str) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", f"^{test_name}$", "-v"],
        cwd=ROOT,
        env=os.environ.copy(),
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    (PROOF / f"mutation-{label}.log").write_text(result.stdout, encoding="utf-8")
    return result


def require_clean(test_name: str, label: str) -> None:
    result = run(test_name, label)
    marker = f"--- PASS: {test_name}"
    if result.returncode != 0 or marker not in result.stdout:
        raise SystemExit(f"clean witness {test_name} did not pass by name:\n{result.stdout}")


def require_mutant(test_name: str, label: str, before: bytes, after: bytes) -> None:
    original = SOURCE.read_bytes()
    if before not in original:
        raise SystemExit(f"{label} anchor not found")
    try:
        SOURCE.write_bytes(original.replace(before, after, 1))
        result = run(test_name, label)
        marker = f"--- FAIL: {test_name}"
        if result.returncode == 0 or marker not in result.stdout:
            raise SystemExit(f"mutant {label} escaped named witness:\n{result.stdout}")
    finally:
        SOURCE.write_bytes(original)
    if SOURCE.read_bytes() != original:
        raise SystemExit(f"{label} did not restore exact source")


def main() -> None:
    PROOF.mkdir(parents=True, exist_ok=True)
    clean = SOURCE.read_bytes()
    gate = b"\tpublication, err := storagewalwitnesspublication.Publish(device, log, data, txID, images)"
    early = (
        b"\tif len(images) > 0 {\n"
        b"\t\t_ = device.WriteBlock(data.FirstBlock+images[0].PageID, images[0].Image)\n"
        b"\t}\n"
        + gate
    )
    require_clean("TestWitnessAckGatesEveryDataWrite", "clean-witness-gate")
    require_mutant("TestWitnessAckGatesEveryDataWrite", "before-witness-data-write", gate, early)

    retain = b"\tresult.Data = dataReceipt\n\treturn result, err"
    drop = b"\tresult.Data = dataReceipt\n\tif err != nil { result.Publication = storagewalwitnesspublication.Result{} }\n\treturn result, err"
    if SOURCE.read_bytes() != clean:
        raise SystemExit("source changed before receipt mutant")
    require_clean("TestDataFailureRetainsAcknowledgedPublicationReceipt", "clean-witness-receipt")
    require_mutant("TestDataFailureRetainsAcknowledgedPublicationReceipt", "drop-publication-receipt", retain, drop)


if __name__ == "__main__":
    main()
