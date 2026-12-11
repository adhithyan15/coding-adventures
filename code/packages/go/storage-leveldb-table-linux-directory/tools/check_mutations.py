#!/usr/bin/env python3
"""Compile and run behavioral controls for canonical `.ldb` admission."""
from __future__ import annotations

import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "adapter_linux.go"


def main() -> None:
    original = SOURCE.read_text()
    before = "Number: parsed.Number,\n\t})"
    after = "Number: parsed.Number,\n\t\tVariant: storageleveldbfilename.LegacyTable,\n\t})"
    if original.count(before) != 1:
        raise SystemExit(f"expected one canonical format anchor, found {original.count(before)}")
    try:
        SOURCE.write_text(original.replace(before, after, 1))
        result = subprocess.run(
            ["go", "test", "-count=1", "-run", "^TestLegacySSTAliasRefusedWithoutEffects$", "./..."],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0:
            raise SystemExit("accept-legacy-sst-alias: mutant unexpectedly passed")
        if "TestLegacySSTAliasRefusedWithoutEffects" not in result.stdout or "want invalid name/no handle" not in result.stdout:
            raise SystemExit(f"mutant failed for an unexpected reason:\n{result.stdout}")
        print("PASS reject-legacy-sst-alias: TestLegacySSTAliasRefusedWithoutEffects observed invalid name/no handle")
    finally:
        SOURCE.write_text(original)


if __name__ == "__main__":
    main()
