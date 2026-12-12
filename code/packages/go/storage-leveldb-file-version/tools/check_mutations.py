#!/usr/bin/env python3
"""Run named duplicate-level and live-file-number mutations through overlays."""

from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "version.go"
MUTATIONS = {
    "duplicate-level": (
        "if seenLevels[level] {",
        "if false {",
        "TestInputRefusalPrecedenceAndZeroVersion",
    ),
    "duplicate-live-number": (
        "if _, exists := version.byNumber[number]; exists {",
        "if exists := false; exists {",
        "TestInputRefusalPrecedenceAndZeroVersion",
    ),
}


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="db22ze-mutation-") as temporary:
        temporary_path = Path(temporary)
        for name, (before, after, test_name) in MUTATIONS.items():
            source = SOURCE.read_text(encoding="utf-8")
            if source.count(before) != 1:
                raise SystemExit(f"{name}: expected exactly one source anchor")
            mutated = temporary_path / f"{name}.go"
            mutated.write_text(source.replace(before, after, 1), encoding="utf-8")
            overlay = temporary_path / f"{name}.json"
            overlay.write_text(
                json.dumps({"Replace": {str(SOURCE): str(mutated)}}),
                encoding="utf-8",
            )
            result = subprocess.run(
                ["go", "test", "-overlay", str(overlay), "-run", f"^{test_name}$", "./..."],
                cwd=ROOT,
                check=False,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
            )
            if result.returncode == 0:
                raise SystemExit(f"{name}: mutation unexpectedly survived")
            print(f"{name}: rejected by {test_name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
