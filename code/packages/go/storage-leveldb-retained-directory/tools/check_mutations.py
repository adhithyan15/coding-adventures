#!/usr/bin/env python3
"""Keep no-follow opens and retained regular-basename unlink observable."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "owner_linux.go"
GO = os.environ.get("GO", "go")

MUTATIONS = [
    {
        "name": "open-refuses-final-symlink",
        "old": "flags := syscall.O_CLOEXEC | syscall.O_NOFOLLOW | syscall.O_NONBLOCK",
        "new": "flags := syscall.O_CLOEXEC | syscall.O_NONBLOCK",
        "test": "TestOpenRegularRejectsFinalSymlinkFIFOAndDirectory",
        "witness": 'OpenRegular("link")=',
    },
    {
        "name": "unlink-refuses-final-symlink",
        "old": "info, err := directory.root.Lstat(name)",
        "new": "info, err := directory.root.Stat(name)",
        "test": "TestUnlinkRegularRejectsSymlinkFIFOAndDirectory",
        "witness": 'UnlinkRegular("link")=',
    },
    {
        "name": "unlink-through-retained-directory",
        "old": "return syscall.Unlinkat(int(directory.dir.Fd()), name)",
        "new": "return syscall.Unlink(name)",
        "test": "TestUnlinkRegularUsesRetainedIdentityAndExactObservedName",
        "witness": "no such file or directory",
    },
]

for mutation in MUTATIONS:
    source_text = SOURCE.read_text(encoding="utf-8")
    if source_text.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="retained-directory-unlink-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "owner_linux.go"
        overlay = root / "overlay.json"
        mutated.write_text(source_text.replace(mutation["old"], mutation["new"], 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{mutation['test']}$", "./..."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: expected behavioral witness did not kill mutant")
    print(f"PASS {mutation['name']}")
