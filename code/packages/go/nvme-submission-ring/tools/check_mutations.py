#!/usr/bin/env python3
"""Run named clean controls and kill two submission-ring mutants."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
GO = shutil.which("go")
if not GO:
    raise SystemExit("go executable not found")
ENV = os.environ.copy()
ENV.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOMAXPROCS": "2", "GOFLAGS": "-p=1"})


def run_test(package: Path, name: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{name}$", "./..."],
        cwd=package,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def clean(name: str) -> None:
    result = run_test(ROOT, name)
    if result.returncode != 0 or f"--- PASS: {name}" not in result.stdout:
        raise SystemExit(f"clean control {name} failed\n{result.stdout}")
    print(f"CLEAN PASS {name}")


def kill(mutant: str, name: str, old: str, new: str) -> None:
    with tempfile.TemporaryDirectory(prefix="db07c2-mutation-") as scratch:
        package = Path(scratch) / "pkg"
        package.mkdir()
        for filename in ("ring.go", "ring_test.go", "go.mod"):
            shutil.copyfile(ROOT / filename, package / filename)
        source = (package / "ring.go").read_text()
        if source.count(old) != 1:
            raise SystemExit(f"mutation anchor {mutant} matched {source.count(old)} times")
        (package / "ring.go").write_text(source.replace(old, new, 1))
        result = run_test(package, name)
        if result.returncode == 0 or f"--- FAIL: {name}" not in result.stdout:
            raise SystemExit(f"mutant {mutant} survived {name}\n{result.stdout}")
        print(f"MUTATION KILLED {mutant} by {name}")


before = hashlib.sha256((ROOT / "ring.go").read_bytes()).hexdigest()
clean("TestDeviceCannotFetchStagedWorkControl")
clean("TestHostWriteReservesOneSlotControl")
kill(
    "fetch-staged-work",
    "TestDeviceCannotFetchStagedWorkControl",
    "if state.doorbellTail == state.deviceHead {",
    "if false && state.doorbellTail == state.deviceHead {",
)
kill(
    "overbook-reserved-slot",
    "TestHostWriteReservesOneSlotControl",
    "if newTail == state.deviceHead {",
    "if false && newTail == state.deviceHead {",
)
after = hashlib.sha256((ROOT / "ring.go").read_bytes()).hexdigest()
if after != before:
    raise SystemExit("production runtime changed during mutation checks")
print(f"RESTORED runtime SHA-256 {after}")
