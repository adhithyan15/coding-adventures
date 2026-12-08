#!/usr/bin/env python3
"""Run named recovery-precedence and atomic-publication mutations."""

from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "recovery.go"
MUTATIONS = {
    "scalar-precedence": (
        "scalars, err := state.scalars.Apply(edit)\n\tif err != nil {\n\t\treturn state, err\n\t}",
        "scalars, err := state.scalars.Apply(edit)\n\tif false {\n\t\treturn state, err\n\t}",
        "TestMixedFailurePrecedenceAcrossRecoveryStages",
    ),
    "late-pointer-atomicity": (
        "pointers, err := state.pointers.Apply(edit)\n\tif err != nil {\n\t\treturn state, err\n\t}",
        "pointers, err := state.pointers.Apply(edit)\n\tif err != nil {\n\t\treturn State{}, err\n\t}",
        "TestLatePointerRefusalDoesNotPublishEarlierLocalChanges",
    ),
    "finish-zero-refusal": (
        "if err != nil {\n\t\treturn Snapshot{}, err\n\t}\n\treturn Snapshot{Counters: counters, Files: state.files, CompactionPointers: state.pointers}, nil",
        "if err != nil {\n\t\treturn Snapshot{Counters: counters, Files: state.files, CompactionPointers: state.pointers}, err\n\t}\n\treturn Snapshot{Counters: counters, Files: state.files, CompactionPointers: state.pointers}, nil",
        "TestFinishDelegatesMissingFieldPrecedenceAndIsNonConsuming",
    ),
}


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="db22zi-mutation-") as temporary:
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
