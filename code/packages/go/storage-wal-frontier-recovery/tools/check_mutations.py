#!/usr/bin/env python3
"""Run named phase-dispatch witnesses against the clean source and mutants."""

from __future__ import annotations

import hashlib
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "recover.go"
ORIGINAL = SOURCE.read_bytes()


def run(name: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["go", "test", "-count=1", "-run", f"^{name}$", "-v", "./..."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def check_clean(name: str) -> None:
    result = run(name)
    marker = f"--- PASS: {name}"
    if result.returncode != 0 or marker not in result.stdout:
        raise SystemExit(f"clean {name} did not pass by name:\n{result.stdout}")
    print(f"clean {name}: observed {marker}")


def check_mutant(name: str, mutant: bytes, anchor: bytes, label: str) -> None:
    if SOURCE.read_bytes() != ORIGINAL or ORIGINAL.count(anchor) != 1:
        raise SystemExit(f"{label}: source drift or ambiguous anchor")
    SOURCE.write_bytes(ORIGINAL.replace(anchor, mutant, 1))
    try:
        result = run(name)
        marker = f"--- FAIL: {name}"
        if result.returncode == 0 or marker not in result.stdout:
            raise SystemExit(f"{label} did not fail at its named witness:\n{result.stdout}")
        print(f"{label}: observed {marker}")
    finally:
        SOURCE.write_bytes(ORIGINAL)
    if hashlib.sha256(SOURCE.read_bytes()).digest() != hashlib.sha256(ORIGINAL).digest():
        raise SystemExit(f"{label}: source restoration failed")


def main() -> None:
    ready_anchor = b"\t\treport.Reopen, err = storagewalfrontierreopen.ReopenReady(device, log, data, checkpoint, frontier)"
    ready_skip = b"\t\treport.Reopen = storagewalfrontierreopen.Result{}\n\t\terr = nil"
    resetting_anchor = b"\t\treport.Advance, err = storagewalfrontierepochadvance.Advance(device, log, data, checkpoint, frontier, selected.Record.Epoch)"
    resetting_wrong_route = b"\t\treport.Reopen, err = storagewalfrontierreopen.ReopenReady(device, log, data, checkpoint, frontier)"
    check_clean("TestRecoverRoutesReadyToReopen")
    check_clean("TestRecoverRoutesResettingToAdvance")
    check_mutant("TestRecoverRoutesReadyToReopen", ready_skip, ready_anchor, "skip-ready-recovery")
    check_mutant("TestRecoverRoutesResettingToAdvance", resetting_wrong_route, resetting_anchor, "route-resetting-through-ready-replay")


if __name__ == "__main__":
    main()
