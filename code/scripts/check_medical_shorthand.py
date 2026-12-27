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
    base = root / "code/specs/data/medical-shorthand"
    commands = [
        [sys.executable, str(base / "test_medical_adj.py"), "CoreTests", "ModelAdapterTests"],
        [sys.executable, "-m", "unittest", "pointer.test_contract", "pointer.test_assets.RulebookTests",
         "pointer.test_assets.StoreTests", "pointer.test_shards", "pointer.test_binding", "pointer.test_runner",
         "pointer.test_prepare", "pointer.test_collect"],
        [sys.executable, "-m", "unittest", "clinical_review.test_review"],
        [sys.executable, "-m", "unittest", "model_knowledge.test_knowledge.KnowledgeTests"],
        [sys.executable, "-m", "unittest", "synthetic_reader.test_data"],
        [sys.executable, "-m", "unittest", "synthetic_reader.test_normalization"],
        [sys.executable, "-m", "unittest", "source_curriculum.test_data", "layout_repair.test_data"],
    ]
    failed = False
    for command in commands:
        failed |= subprocess.run(command, cwd=base, check=False).returncode != 0
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
