#!/usr/bin/env python3
"""Run separate named clean controls and two image-validation mutations."""
from __future__ import annotations
import hashlib
import os
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "image.go"
CONTROLS = (
    (
        "TestSharedChildMutantWitness",
        "shared child alias witness",
        "if _, exists := state.visited[id]; exists {",
        "if false && state.visited[id] != (struct{}{}) {",
    ),
    (
        "TestBrokenLeafLinkMutantWitness",
        "broken leaf link witness",
        "if state.previousNext != id {",
        "if false && state.previousNext != id {",
    ),
    (
        "TestReaderAliasMutantWitness",
        "reader alias callback witness",
        "if _, exists := state.visited[id]; exists {",
        "if false && state.visited[id] != (struct{}{}) {",
    ),
    (
        "TestReaderErrorMutantWitness",
        "reader error identity witness",
        "if err != nil {\n\t\treturn err\n\t}\n\tif len(image) != state.width {",
        "if false {\n\t\treturn err\n\t}\n\tif len(image) != state.width {",
    ),
)

def run(name: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["go", "test", "-count=1", "-v", "-run", f"^{name}$", "./..."],
        cwd=ROOT,
        env=os.environ.copy(),
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )

def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    for name, witness, before, after in CONTROLS:
        clean = run(name)
        if clean.returncode or f"--- PASS: {name}" not in clean.stdout:
            raise SystemExit(f"clean control failed: {name}\n{clean.stdout}")
        print(f"CLEAN PASS {name}")
        anchor = before.encode()
        if original.count(anchor) != 1:
            raise SystemExit(f"mutation anchor is not unique: {name}")
        try:
            SOURCE.write_bytes(original.replace(anchor, after.encode(), 1))
            mutant = run(name)
            if mutant.returncode == 0 or f"--- FAIL: {name}" not in mutant.stdout or witness not in mutant.stdout:
                raise SystemExit(f"intended mutation escaped: {name}\n{mutant.stdout}")
            print(f"MUTANT KILLED {name}")
        finally:
            SOURCE.write_bytes(original)
        if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
            raise SystemExit("runtime source was not restored byte-identically")
    print(f"RESTORED SHA256 {digest}")

if __name__ == "__main__":
    main()
