#!/usr/bin/env python3
"""Prove ApplyRoot releases its retained LevelDB directory lease."""

import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
go = os.environ.get("GO", "go")
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=readonly", "GOMAXPROCS": "2"})
source = package / "apply_root.go"
original = source.read_text()
needle = "first = firstError(first, session.Close())"
if original.count(needle) != 1:
    raise SystemExit("expected exactly one session close in cleanup")

with tempfile.TemporaryDirectory(prefix="bootstrap-linux-retry-mutant-") as tmp:
    mutant = Path(tmp) / "apply_root.go"
    overlay = Path(tmp) / "overlay.json"
    mutant.write_text(original.replace(needle, "first = firstError(first, nil)", 1))
    overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
    command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", "^TestApplyRootPublishesWhileHoldingOneDirectoryLease$", "."]
    result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if result.returncode == 0 or "already held" not in result.stdout or "build failed" in result.stdout:
        raise SystemExit(f"apply-root-releases-lock survived its witness:\n{result.stdout}")
print("PASS apply-root-releases-lock")
