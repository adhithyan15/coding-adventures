#!/usr/bin/env python3
"""Run exact clean controls and kill two queue-pair lifecycle mutants."""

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
LOWERS = ("nvme-completion-ring", "nvme-submission-ring")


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


def copy_sources(destination: Path) -> Path:
    root = destination / "code/packages/go"
    package = root / "nvme-queue-pair"
    package.mkdir(parents=True)
    for filename in ("queue_pair.go", "queue_pair_test.go", "go.mod"):
        shutil.copyfile(ROOT / filename, package / filename)
    for lower in LOWERS:
        lower_root = root / lower
        lower_root.mkdir()
        source_root = ROOT.parent / lower
        for filename in ("go.mod", "ring.go"):
            shutil.copyfile(source_root / filename, lower_root / filename)
    return package


def clean(name: str) -> None:
    result = run_test(ROOT, name)
    if result.returncode != 0 or f"--- PASS: {name}" not in result.stdout:
        raise SystemExit(f"clean control {name} failed\n{result.stdout}")
    print(f"CLEAN PASS {name}")


def kill(mutant: str, name: str, old: str, new: str) -> None:
    with tempfile.TemporaryDirectory(prefix="db07c3-mutation-") as scratch:
        package = copy_sources(Path(scratch))
        source = (package / "queue_pair.go").read_text()
        if source.count(old) != 1:
            raise SystemExit(f"mutation anchor {mutant} matched {source.count(old)} times")
        (package / "queue_pair.go").write_text(source.replace(old, new, 1))
        result = run_test(package, name)
        if result.returncode == 0 or f"--- FAIL: {name}" not in result.stdout:
            raise SystemExit(f"mutant {mutant} survived {name}\n{result.stdout}")
        print(f"MUTATION KILLED {mutant} by {name}")


before = hashlib.sha256((ROOT / "queue_pair.go").read_bytes()).hexdigest()
clean("TestRetainIDUntilPollControl")
clean("TestRejectCompletionBeforeFetchControl")
kill(
    "release-id-at-post",
    "TestRetainIDUntilPollControl",
    "next.owned[index].Stage = CompletionPosted",
    "next.removeOwner(index)",
)
kill(
    "complete-before-fetch",
    "TestRejectCompletionBeforeFetchControl",
    "if state.owned[index].Stage != Fetched {",
    "if false && state.owned[index].Stage != Fetched {",
)
after = hashlib.sha256((ROOT / "queue_pair.go").read_bytes()).hexdigest()
if after != before:
    raise SystemExit("production runtime changed during mutation checks")
print(f"RESTORED runtime SHA-256 {after}")
