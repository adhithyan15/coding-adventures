#!/usr/bin/env python3
"""Keep canonical creation and exact observed-WAL removal behavior visible."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO = os.environ.get("GO", "go")

MUTATIONS = [
    {
        "name": "open-refuses-final-symlink",
        "source": "../storage-leveldb-retained-directory/owner_linux.go",
        "package": "../storage-leveldb-retained-directory",
        "old": "flags := syscall.O_CLOEXEC | syscall.O_NOFOLLOW | syscall.O_NONBLOCK",
        "new": "flags := syscall.O_CLOEXEC | syscall.O_NONBLOCK",
        "test": "TestOpenRegularRejectsFinalSymlinkFIFOAndDirectory",
        "witness": 'OpenRegular("link")=',
    },
    {
        "name": "remove-preserves-parsed-alias",
        "source": "adapter_linux.go",
        "package": ".",
        "old": "if !positiveWAL(name) {",
        "new": "if !canonicalWAL(name) {",
        "test": "TestRemoveWALPreservesObservedAliasAndRetainedIdentity",
        "witness": "RemoveWAL alias:",
    },
    {
        "name": "forward-raw-lower-removal-error",
        "source": "adapter_linux.go",
        "package": ".",
        "old": "return adapter.directory.UnlinkRegular(name)",
        "new": "return nil",
        "test": "TestRemoveWALPreservesLowerMissingError",
        "witness": "RemoveWAL missing error=",
    },
    {
        "name": "cold-removal-accepts-zero-alias",
        "source": "adapter_linux.go",
        "package": ".",
        "old": "_, valid := parseObservedWAL(name)\n\treturn valid",
        "new": "file, valid := parseObservedWAL(name)\n\treturn valid && file.Number != 0",
        "test": "TestRemoveObservedWALAcceptsZeroAndAliasesAcrossRename",
        "witness": 'RemoveObservedWAL("000000000000000000000.log"):',
    },
    {
        "name": "cold-removal-refuses-wrong-kind",
        "source": "adapter_linux.go",
        "package": ".",
        "old": "if err != nil || file.Kind != storageleveldbfilename.Log {",
        "new": "if err != nil {",
        "test": "TestRemoveObservedWALRejectsNonregularZeroAndWrongNames",
        "witness": 'RemoveObservedWAL("000004.sst")=',
    },
]

for mutation in MUTATIONS:
    source = (PACKAGE / mutation["source"]).resolve()
    test_package = (PACKAGE / mutation["package"]).resolve()
    source_text = source.read_text(encoding="utf-8")
    if source_text.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="leveldb-wal-adapter-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / source.name
        overlay = root / "overlay.json"
        mutated.write_text(source_text.replace(mutation["old"], mutation["new"], 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutated)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{mutation['test']}$", "./..."],
            cwd=test_package,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: expected behavioral witness did not kill mutant")
    print(f"PASS {mutation['name']}")
