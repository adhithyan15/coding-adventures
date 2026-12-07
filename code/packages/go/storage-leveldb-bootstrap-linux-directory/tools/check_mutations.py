#!/usr/bin/env python3
"""Kill the no-replace regression with its maintained filesystem witness."""

from pathlib import Path
import subprocess
import tempfile

source = Path(__file__).resolve().parents[1] / "adapter_linux.go"
original = source.read_text()
needle = "unix.RENAME_NOREPLACE)"
mutant = "0)"
if original.count(needle) != 1:
    raise SystemExit("expected exactly one RENAME_NOREPLACE call")

try:
    source.write_text(original.replace(needle, mutant))
    with tempfile.TemporaryDirectory(prefix="bootstrap-linux-directory-mutation-"):
        result = subprocess.run(
            ["go", "test", "-count=1", "-run", "^TestPublishNoReplaceRefusesExistingSymlink$", "./..."],
            cwd=source.parent,
            check=False,
        )
    if result.returncode == 0:
        raise SystemExit("no-replace mutant survived symlink-preservation witness")
finally:
    source.write_text(original)

print("PASS: no-replace mutation killed by symlink-preservation witness")
