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
mutations = [
    {
        "name": "apply-root-releases-lock",
        "old": "return receipt, session.Close()",
        "new": "_ = session\n\treturn receipt, nil",
        "test": "^TestApplyRootPublishesWhileHoldingOneDirectoryLease$",
        "witness": "already held",
    },
    {
        "name": "retained-variant-returns-session",
        "old": "return receipt, session, nil",
        "new": "_ = session\n\treturn receipt, nil, nil",
        "test": "^TestApplyRootWithSessionKeepsLeaseOnMovedDirectoryUntilClose$",
        "witness": "session=0x0",
    },
]

for mutation in mutations:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: expected exactly one source anchor")
    with tempfile.TemporaryDirectory(prefix="bootstrap-linux-retry-mutant-") as tmp:
        mutant = Path(tmp) / "apply_root.go"
        overlay = Path(tmp) / "overlay.json"
        mutant.write_text(original.replace(mutation["old"], mutation["new"], 1))
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
        command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", mutation["test"], "."]
        result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            raise SystemExit(f"{mutation['name']} survived its witness:\n{result.stdout}")
    print(f"PASS {mutation['name']}")
