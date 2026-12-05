#!/usr/bin/env python3
"""Check that existing-file opens keep final symlinks refused."""

from __future__ import annotations

import subprocess
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "owner_linux.go"


def main() -> None:
    original = SOURCE.read_text(encoding="utf-8")
    before = "flags := syscall.O_CLOEXEC | syscall.O_NOFOLLOW | syscall.O_NONBLOCK"
    after = "flags := syscall.O_CLOEXEC | syscall.O_NONBLOCK"
    if original.count(before) != 1:
        raise SystemExit("reject-final-symlink: mutation anchor is not unique")
    try:
        SOURCE.write_text(original.replace(before, after, 1), encoding="utf-8")
        result = subprocess.run(
            ["go", "test", "-count=1", "-run", "^TestOpenRegularRejectsFinalSymlinkFIFOAndDirectory$", "./..."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or 'OpenRegular("link")=' not in result.stdout:
            raise SystemExit(f"reject-final-symlink: focused witness did not kill mutant:\n{result.stdout}")
        print("PASS reject-final-symlink: symlink refusal witness killed mutant")
    finally:
        SOURCE.write_text(original, encoding="utf-8")


if __name__ == "__main__":
    main()
