#!/usr/bin/env python3
"""Run named exact-delete, move-policy, and atomic-refusal mutations via overlays."""

from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "apply.go"
MUTATIONS = {
    "exact-deletion-level-match": (
        "if metadata.Level != deletion.Level {",
        "if false {",
        "TestDuplicateLiveAndRepeatedAdditionsRefuse",
    ),
    "same-level-reuse-refusal": (
        "if metadata.Level == previousMetadata.Level {",
        "if false {",
        "TestSameLevelReuseAndChangedMovesRefuseAtomically",
    ),
    "atomic-refusal-returns-base": (
		"if _, exists := acceptedAdditions[metadata.Number]; exists {\n\t\t\treturn base, ErrDuplicateLiveFile\n\t\t}",
		"if _, exists := acceptedAdditions[metadata.Number]; exists {\n\t\t\treturn storageleveldbfileversion.Version{}, ErrDuplicateLiveFile\n\t\t}",
        "TestDuplicateLiveAndRepeatedAdditionsRefuse",
    ),
}


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="db22zg-mutation-") as temporary:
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
