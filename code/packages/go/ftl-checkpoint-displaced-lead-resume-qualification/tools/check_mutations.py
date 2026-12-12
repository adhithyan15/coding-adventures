#!/usr/bin/env python3
"""Run isolated source-overlay controls for warm lead qualification."""
from __future__ import annotations

import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "qualification.go"
GO = os.environ.get("GO", "go")

CASES = [
    (
        "wrong-bank",
        "TestQualifyWarmEveryPrefixBothOrientations",
        "QualifyWarm prefix",
        "displaced = ftlcheckpointlayout.BankB",
        "displaced = ftlcheckpointlayout.BankA",
    ),
    (
        "accept-stable-lead",
        "TestWarmStableCompleteAndAdvancedLeadRefusals",
        "stable warm qualification",
        "if !block.IncompleteErase {",
        "if false && !block.IncompleteErase {",
    ),
    (
        "drop-stale-witness",
        "TestQualifyWarmEveryPrefixBothOrientations",
        "QualifyWarm prefix",
        "case ftlpagemap.Stale:\n\t\t\tstale = true",
        "case ftlpagemap.Stale:\n\t\t\tstale = false",
    ),
    (
        "omit-live-owner-check",
        "TestWarmPreservesDurableAndLiveOwnerAndRetirementRefusalOrder",
        "live reserved owner",
        "if roles.PhysicalStatus[int(physical)] == ftlpagemap.Live {",
        "if false && roles.PhysicalStatus[int(physical)] == ftlpagemap.Live {",
    ),
    (
        "skip-retirement-fence",
        "TestWarmPreservesDurableAndLiveOwnerAndRetirementRefusalOrder",
        "retirement fence",
        (
            "if err != nil {\n\t\treturn zero, err\n\t}\n"
            "\troles, err := device.ObserveReclamation()"
        ),
        (
            "if false && err != nil {\n\t\treturn zero, err\n\t}\n"
            "\troles, err := device.ObserveReclamation()"
        ),
    ),
]


def run(test: str, marker: str, overlay: Path | None) -> str:
    command = [GO, "test", "-count=1", "-v", "-run", f"^{test}$"]
    if overlay is not None:
        command = [
            GO,
            "test",
            "-overlay",
            str(overlay),
            "-count=1",
            "-v",
            "-run",
            f"^{test}$",
        ]
    env = os.environ.copy()
    env.update(
        {
            "GOTOOLCHAIN": "local",
            "GOWORK": "off",
            "GOPROXY": "off",
            "GOFLAGS": "-p=1",
        }
    )
    result = subprocess.run(
        command,
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
        env=env,
    )
    if overlay is None:
        if result.returncode != 0 or f"--- PASS: {test}" not in result.stdout:
            raise SystemExit(f"clean {test} failed:\n{result.stdout}")
    elif (
        result.returncode == 0
        or f"--- FAIL: {test}" not in result.stdout
        or marker not in result.stdout
    ):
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
        with tempfile.TemporaryDirectory(prefix="ftl-e236a-mutant-") as tmp:
            directory = Path(tmp)
            mutant = directory / "qualification.go"
            mutant.write_bytes(mutated)
            overlay = directory / "overlay.json"
            overlay.write_text(
                json.dumps({"Replace": {str(SOURCE.resolve()): str(mutant.resolve())}})
            )
            run(test, marker, overlay)
        print(f"{name}: clean PASS; mutant EXPECTED-FAIL")
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("production source changed during overlay controls")
    print(f"qualification.go sha256 {digest}")


if __name__ == "__main__":
    main()
