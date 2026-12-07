#!/usr/bin/env python3
"""Run named held-manifest refusal and ownership mutations with overlays."""

from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "recover.go"
MUTATIONS = {
    "manifest-identity-preflight": (
		"if pointer.Name == \"\" {",
        "if false {",
        "TestNoManifestAndConstructorRefusalPrecedence",
    ),
    "do-not-close-held-manifest": (
        "return Recovered{Pointer: pointer, Snapshot: snapshot}, nil",
        "_ = manifest.Close()\n\treturn Recovered{Pointer: pointer, Snapshot: snapshot}, nil",
        "TestRecoverBindsExactHeldPointerAndSnapshot",
    ),
    "apply-refusal-drops-result": (
        "state, err = state.Apply(record.Edit)\n\t\tif err != nil {\n\t\t\treturn Recovered{}, err\n\t\t}",
        "state, err = state.Apply(record.Edit)\n\t\tif err != nil {\n\t\t\treturn Recovered{Pointer: pointer}, err\n\t\t}",
        "TestEarlyRefusingEditStopsBeforeLaterPhysicalBlockAndKeepsOwnership",
    ),
}


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="db22zj-mutation-") as temporary:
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
