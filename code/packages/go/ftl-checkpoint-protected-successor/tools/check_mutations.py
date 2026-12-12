#!/usr/bin/env python3
"""Run isolated clean and mutated E233 lower-receipt witnesses."""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "publish.go"
GO = os.environ.get("GO") or shutil.which("go")

CASES = (
    (
        "drop-latest-device",
        "TestPublishReturnsPhysicalStateAfterLostAckControl",
        "returned device omitted lower media effect",
        "latest = next",
        "_ = next",
    ),
    (
        "invent-lost-ack",
        "TestPublishPreservesLostAuthorityAcknowledgementControl",
        "authority lost acknowledgement was invented",
        "return receipt.Acknowledged, programErr",
        "return true, programErr",
    ),
)


def run(pattern: str, marker: str, *, expected_pass: bool, overlay: Path | None = None) -> None:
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
    killed = result.returncode != 0 and f"--- FAIL: {pattern}" in result.stdout and marker in result.stdout
    if (expected_pass and not passed) or (not expected_pass and not killed):
        print(result.stdout, file=sys.stderr)
        raise SystemExit(f"unexpected result for {pattern}")
    print(f"{pattern}: {'PASS' if expected_pass else 'EXPECTED-FAIL'}")


def main() -> None:
    original = SOURCE.read_bytes()
    source_path = str(SOURCE.resolve())
    with tempfile.TemporaryDirectory(prefix="e233-mutation-overlay-") as temporary:
        temp = Path(temporary)
        for name, pattern, marker, old, new in CASES:
            run(pattern, marker, expected_pass=True)
            mutated = original.replace(old.encode(), new.encode(), 1)
            if mutated == original:
                raise SystemExit(f"{name}: source mutation anchor missing")
            mutated_path = temp / f"{name}.go"
            mutated_path.write_bytes(mutated)
            overlay_path = temp / f"{name}.json"
            overlay_path.write_text(json.dumps({"Replace": {source_path: str(mutated_path)}}), encoding="utf-8")
            run(pattern, marker, expected_pass=False, overlay=overlay_path)
    if SOURCE.read_bytes() != original:
        raise SystemExit("publish.go changed during mutation controls")
    print("publish.go unchanged")


if __name__ == "__main__":
    main()
