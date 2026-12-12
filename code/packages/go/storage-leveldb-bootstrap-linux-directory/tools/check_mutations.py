#!/usr/bin/env python3
"""Kill no-replace and descriptor-identity regressions with named tests."""

import json
import os
import subprocess
import tempfile
from pathlib import Path

package = Path(__file__).resolve().parents[1]
go = os.environ.get("GO", "go")
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=readonly", "GOMAXPROCS": "2"})

mutations = [
    {
        "name": "publish-current-without-replacement",
        "file": "adapter_linux.go",
        "old": "unix.RENAME_NOREPLACE)",
        "new": "0)",
        "test": "^TestPublishNoReplaceRefusesExistingSymlink$",
        "witness": "rename over symlink error=<nil>",
    },
    {
        "name": "reject-different-opened-inode",
        "file": "adapter_linux.go",
        "old": "return left != nil && right != nil && left.Dev == right.Dev && left.Ino == right.Ino",
        "new": "return left != nil && right != nil",
        "test": "^TestSameIdentityDistinguishesActualInodes$",
        "witness": "distinct inodes compared equal",
    },
]

for mutation in mutations:
    source = package / mutation["file"]
    original = source.read_text()
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: expected one source anchor")
    with tempfile.TemporaryDirectory(prefix="bootstrap-linux-directory-mutant-") as tmp:
        mutant = Path(tmp) / mutation["file"]
        overlay = Path(tmp) / "overlay.json"
        mutant.write_text(original.replace(mutation["old"], mutation["new"], 1))
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutant)}}))
        command = [go, "test", f"-overlay={overlay}", "-count=1", "-run", mutation["test"], "."]
        result = subprocess.run(command, cwd=package, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            raise SystemExit(f"{mutation['name']} survived its witness:\n{result.stdout}")
    print(f"PASS {mutation['name']}")
