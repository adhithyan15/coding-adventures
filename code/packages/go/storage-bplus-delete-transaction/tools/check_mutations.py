#!/usr/bin/env python3
"""Run named clean controls, then prove two delete-transaction mutations are caught."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

PACKAGE = Path(__file__).resolve().parents[1]
GO_ROOT = PACKAGE.parent
SOURCE = PACKAGE / "delete_transaction.go"
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update({"GOPROXY": "off", "GOFLAGS": "-p=1", "GOMAXPROCS": "2"})


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(package: Path, test: str, expected: str, must_pass: bool) -> str:
    result = subprocess.run(
        [GO, "test", "-count=1", "-run", f"^{test}$", "-v", "./..."],
        cwd=package,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    marker = f"--- {'PASS' if must_pass else 'FAIL'}: {test}"
    if must_pass:
        if result.returncode != 0 or marker not in result.stdout:
            raise RuntimeError(f"clean control {test} failed or marker missing:\n{result.stdout}")
    else:
        if result.returncode == 0 or marker not in result.stdout or expected not in result.stdout:
            raise RuntimeError(f"mutation survived or witness absent for {test}:\n{result.stdout}")
    return result.stdout


def copy_package(root: Path, name: str) -> Path:
    destination = root / "code" / "packages" / "go" / PACKAGE.name
    destination.parent.mkdir(parents=True)
    shutil.copytree(PACKAGE, destination, ignore=shutil.ignore_patterns("mutation-work", "__pycache__"))
    # Local replace directives must resolve at this isolated module path. Link each
    # declared sibling directly to the already frozen private dependency tree.
    text = (destination / "go.mod").read_text()
    for module, rel in re.findall(r"^replace (\S+) => (\S+)$", text, re.M):
        sibling_name = Path(rel).name
        target = destination.parent / sibling_name
        if not target.exists() and not target.is_symlink():
            target.symlink_to((GO_ROOT / sibling_name).resolve(), target_is_directory=True)
    return destination


def main() -> None:
    before = digest(SOURCE)
    with tempfile.TemporaryDirectory(prefix="db13e3-mutation-") as temp:
        root = Path(temp)
        clean = copy_package(root / "clean", "clean")
        for test in ("TestMissNoWALPublicationMutantWitness", "TestPlannedImageReachesWALMutantWitness"):
            run(clean, test, "", True)
            print(f"clean control PASS: --- PASS: {test}")

        cases = (
            (
                "miss-publishes-empty",
                "TestMissNoWALPublicationMutantWitness",
                "miss=(",
                "\tif !plan.Removed {\n\t\treturn Result{}, nil\n\t}\n",
                "",
            ),
            (
                "drop-leaf-image",
                "TestPlannedImageReachesWALMutantWitness",
                "Delete=",
                "plan.Images)",
                "nil)",
            ),
        )
        for name, test, marker, old, new in cases:
            work = copy_package(root / name, name)
            path = work / "delete_transaction.go"
            source = path.read_text()
            if old not in source:
                raise RuntimeError(f"mutation anchor not found: {name}")
            path.write_text(source.replace(old, new, 1))
            run(work, test, marker, False)
            print(f"mutant killed: {name}; --- FAIL: {test}; assertion={marker}")
            path.write_text(source)
            if digest(path) != digest(SOURCE):
                raise RuntimeError(f"failed to restore production source for {name}")
    if digest(SOURCE) != before:
        raise RuntimeError("production source changed during mutation checks")
    print(f"DB13e3 mutation controls passed; production sha256={before}")


if __name__ == "__main__":
    main()
