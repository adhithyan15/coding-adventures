#!/usr/bin/env python3
"""Run the medical extraction contract checks in lightweight portfolio CI.

This explicitly selects model-free/pure contract tests. The full native
integration suite remains a separate check requiring the built ADJ binaries;
missing binaries never silently skip those integration tests.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    tests = root / "code/specs/data/medical-shorthand/test_medical_adj.py"
    return subprocess.run(
        [sys.executable, str(tests), "CoreTests", "ModelAdapterTests"],
        cwd=root, check=False,
    ).returncode


if __name__ == "__main__":
    raise SystemExit(main())
