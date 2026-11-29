#!/usr/bin/env python3
"""Run exact clean and mutated phase-control tests in disposable copies."""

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


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run_test(package: Path, test_name: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test_name}$", "./..."],
        cwd=package,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def require_clean(package: Path, name: str) -> None:
    result = run_test(package, name)
    marker = f"--- PASS: {name}"
    if result.returncode != 0 or marker not in result.stdout:
        raise SystemExit(f"clean control {name} failed\n{result.stdout}")
    print(f"CLEAN PASS {name}")


def require_kill(source: Path, mutant: str, name: str, original: str, replacement: str) -> None:
    with tempfile.TemporaryDirectory(prefix="db07c1-mutation-") as scratch:
        package = Path(scratch) / "pkg"
        package.mkdir()
        for filename in ("ring.go", "ring_test.go", "go.mod"):
            shutil.copyfile(ROOT / filename, package / filename)
        text = (package / "ring.go").read_text()
        if text.count(original) != 1:
            raise SystemExit(f"mutation anchor {mutant} matched {text.count(original)} times")
        (package / "ring.go").write_text(text.replace(original, replacement, 1))
        result = run_test(package, name)
        fail_marker = f"--- FAIL: {name}"
        if result.returncode == 0 or fail_marker not in result.stdout:
            raise SystemExit(f"mutant {mutant} survived {name}\n{result.stdout}")
        print(f"MUTATION KILLED {mutant} by {name}")


before = digest(ROOT / "ring.go")
require_clean(ROOT, "TestPollRejectsStaleSlotPhaseControl")
require_clean(ROOT, "TestProducerPhaseTogglesOnWrapControl")
require_kill(
    ROOT / "ring.go",
    "ignore-consumer-phase",
    "TestPollRejectsStaleSlotPhaseControl",
    "if entry.Phase != state.consumerPhase {",
    "if false && entry.Phase != state.consumerPhase {",
)
require_kill(
    ROOT / "ring.go",
    "omit-producer-phase-toggle",
    "TestProducerPhaseTogglesOnWrapControl",
    "next.producerPhase = !next.producerPhase",
    "next.producerPhase = next.producerPhase",
)
if digest(ROOT / "ring.go") != before:
    raise SystemExit("production runtime changed during mutation checks")
print("RESTORED runtime SHA-256 " + before)
