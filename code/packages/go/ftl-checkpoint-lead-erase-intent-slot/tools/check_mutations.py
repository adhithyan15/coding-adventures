#!/usr/bin/env python3
"""Run isolated named controls for the FTLR one-page slot boundary."""
from __future__ import annotations

import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "slot.go"
GO = os.environ.get("GO", "go")
CASES = (
    (
        "early-commit-marker",
        "TestEncodeSlotMarkerIsLastByte",
        "commit marker at terminal byte",
        "slot[SlotSize-1] = 0",
        "slot[SlotSize-2] = 0\n\tslot[SlotSize-1] = 0xff",
    ),
    (
        "ignore-envelope-classification",
        "TestInspectEnvelopeClassificationPrecedesDecode",
        "want zero record",
        "if state != ftlmappingrecordpage.Committed {",
        "if false && state != ftlmappingrecordpage.Committed {",
    ),
    (
        "invent-acknowledgement",
        "TestProgramPhysicalCutMatrix",
        "ack=true",
        "return nandpageprogramcuts.Apply(SlotSize, before, payload[:], cut)",
        "outcome, err := nandpageprogramcuts.Apply(SlotSize, before, payload[:], cut)\n"
        "if err == nil && cut.Kind != nandpageprogramcuts.Complete {\n"
        "outcome.Acknowledged = true\n"
        "}\nreturn outcome, err",
    ),
)


def run(test: str, marker: str, overlay: Path | None) -> str:
    command = [GO, "test", "-count=1", "-v", "-run", f"^{test}$"]
    if overlay is not None:
        command = [GO, "test", "-overlay", str(overlay), "-count=1", "-v", "-run", f"^{test}$"]
    env = os.environ.copy()
    env.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off", "GOFLAGS": "-p=1"})
    result = subprocess.run(command, cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False, env=env)
    if overlay is None:
        if result.returncode or f"--- PASS: {test}" not in result.stdout:
            raise SystemExit(f"clean {test} failed:\n{result.stdout}")
    elif result.returncode == 0 or f"--- FAIL: {test}" not in result.stdout or marker not in result.stdout:
        raise SystemExit(f"mutant missed {test} / {marker}:\n{result.stdout}")
    return result.stdout


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    for name, test, marker, old, new in CASES:
        run(test, marker, None)
        mutated = original.replace(old.encode(), new.encode(), 1)
        if mutated == original:
            raise SystemExit(f"{name}: source anchor not found")
        with tempfile.TemporaryDirectory(prefix="ftlr-slot-mutant-") as tmp:
            directory = Path(tmp)
            mutant = directory / "slot.go"
            mutant.write_bytes(mutated)
            overlay = directory / "overlay.json"
            overlay.write_text(json.dumps({"Replace": {str(SOURCE.resolve()): str(mutant.resolve())}}))
            output = run(test, marker, overlay)
            print(f"{name}: clean PASS; mutant EXPECTED-FAIL")
            print(output.strip().splitlines()[-1])
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("production source changed during overlay controls")
    print(f"slot.go sha256 {digest}")


if __name__ == "__main__":
    main()
