#!/usr/bin/env python3
"""Run named E236b clean and source-overlay mutation witnesses."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
GO = os.environ.get("GO") or shutil.which("go")
CASES = (
    (
        "wrong-lead",
        "TestResumeBothOrientationsNestedCuts",
        "resume returned a receipt for the wrong block",
        "device.EraseBlock(qualification.LeadBlock, cut)",
        "device.EraseBlock(qualification.LeadBlock^1, cut)",
        "resume.go",
    ),
    (
        "drop-latest-device",
        "TestResumeBothOrientationsNestedCuts",
        "resume changed wrong state",
        "return latest, Result{",
        "_ = latest\n\treturn device, Result{",
        "resume.go",
    ),
    (
        "invent-after-media-ack",
        "TestResumeBothOrientationsNestedCuts",
        "erase acknowledgement was invented",
        "Erase: receipt}",
        "Erase: ftlnandrelocation.EraseReceipt{Block: qualification.LeadBlock, Released: receipt.Released, Acknowledged: true}}",
        "resume.go",
    ),
    (
        "bypass-warm-qualification",
        "TestResumeQualificationRefusalIsAtomic",
        "warm qualification refusal was bypassed",
        "if err != nil {\n\t\treturn device, Result{}, err\n\t}",
        "if false && err != nil {\n\t\treturn device, Result{}, err\n\t}",
        "resume.go",
    ),
)


def run(
    pattern: str, marker: str, *, expected_pass: bool, overlay: Path | None = None
) -> None:
    if GO is None:
        raise SystemExit("Go executable not found; set GO or PATH")
    command = [GO, "test", "-v", "-count=1", "-run", f"^{pattern}$"]
    if overlay is not None:
        command.extend(("-overlay", str(overlay)))
    command.append("./...")
    environment = {
        **os.environ,
        "GOWORK": "off",
        "GOTOOLCHAIN": "local",
        "GOPROXY": "off",
        "GOFLAGS": "-p=1",
    }
    result = subprocess.run(
        command,
        check=False,
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        env=environment,
    )
    passed = result.returncode == 0 and f"--- PASS: {pattern}" in result.stdout
    killed = (
        result.returncode != 0
        and f"--- FAIL: {pattern}" in result.stdout
        and marker in result.stdout
    )
    if (expected_pass and not passed) or (not expected_pass and not killed):
        print(result.stdout, file=sys.stderr)
        raise SystemExit(f"unexpected result for {pattern}")
    print(f"{pattern}: {'PASS' if expected_pass else 'EXPECTED-FAIL'}")


def main() -> None:
    originals = {name: (ROOT / name).read_bytes() for *_, name in CASES}
    with tempfile.TemporaryDirectory(prefix="e236b-mutation-overlay-") as temporary:
        temp = Path(temporary)
        for name, pattern, marker, old, new, filename in CASES:
            run(pattern, marker, expected_pass=True)
            original = originals[filename]
            mutated = original.replace(old.encode(), new.encode(), 1)
            if mutated == original:
                raise SystemExit(f"{name}: source mutation anchor missing")
            source = ROOT / filename
            mutated_path = temp / f"{name}.go"
            mutated_path.write_bytes(mutated)
            overlay_path = temp / f"{name}.json"
            overlay_path.write_text(
                json.dumps({"Replace": {str(source.resolve()): str(mutated_path)}}),
                encoding="utf-8",
            )
            run(pattern, marker, expected_pass=False, overlay=overlay_path)
    if any(
        (ROOT / name).read_bytes() != original for name, original in originals.items()
    ):
        raise SystemExit("production source changed during mutation controls")
    print("resume.go unchanged")


if __name__ == "__main__":
    main()
