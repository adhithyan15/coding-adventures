#!/usr/bin/env python3
"""Kill missing-target and partial-result defects with their named tests."""

from __future__ import annotations

import os
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "erase_intent_set.go"
ENV = os.environ | {
    "PATH": "/workspace/scratch/db-go.09H7UF/go/bin:" + os.environ.get("PATH", ""),
    "GOTOOLCHAIN": "local",
    "GOPROXY": "off",
    "GOCACHE": "/workspace/scratch/db05d2a-go-cache",
    "GOTMPDIR": "/tmp/db05e3b3h2b2-go",
    "GOMAXPROCS": "2",
    "GOFLAGS": "-p=1",
}


def main() -> None:
    original = SOURCE.read_text(encoding="utf-8")
    controls = [
        (
            "accept-missing-target",
            "if block.IncompleteErase && !selected[blockIndex] {",
            "if block.IncompleteErase && !selected[blockIndex] && false {",
            "TestBindSelectedSetImageAndSelectionPrecedence/missing_lowest_target",
            "want nil and erase intent set: incomplete block has no selection",
        ),
        (
            "return-partial-bindings",
            "if err != nil {\n\t\t\treturn nil, err\n\t\t}\n\t\tbindings = append(bindings, binding)",
            "if err != nil {\n\t\t\treturn bindings, err\n\t\t}\n\t\tbindings = append(bindings, binding)",
            "TestBindSelectedSetReportsLowestMissingAndNoPartialResult",
            "late refusal returned partial result",
        ),
    ]
    try:
        for name, old, new, selected_test, witness in controls:
            if original.count(old) != 1:
                raise SystemExit(f"{name}: expected exactly one source anchor")
            mutant = original.replace(old, new, 1)
            if name == "accept-missing-target":
                skip_guard = "if !block.IncompleteErase {"
                if mutant.count(skip_guard) != 1:
                    raise SystemExit(f"{name}: expected exactly one bind-loop anchor")
                # Model the defect as omitting absent targets from a successful
                # result after also bypassing the required missing check.
                mutant = mutant.replace(skip_guard, "if !block.IncompleteErase || !selected[blockIndex] {", 1)
            SOURCE.write_text(mutant, encoding="utf-8")
            completed = subprocess.run(
                ["go", "test", "-count=1", "-run", f"^{selected_test}$", "./..."],
                cwd=ROOT,
                env=ENV,
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                check=False,
            )
            output = completed.stdout
            if completed.returncode == 0 or f"--- FAIL: {selected_test}" not in output or witness not in output:
                raise SystemExit(f"{name}: mutant did not fail its selected assertion\n{output}")
            print(f"KILLED {name}: {selected_test}: {witness}")
            SOURCE.write_text(original, encoding="utf-8")
    finally:
        SOURCE.write_text(original, encoding="utf-8")

    completed = subprocess.run(
        ["go", "test", "-count=1", "./..."],
        cwd=ROOT,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    if completed.returncode != 0:
        raise SystemExit(f"clean control failed\n{completed.stdout}")
    print("PASS clean package control")


if __name__ == "__main__":
    main()
