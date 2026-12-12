#!/usr/bin/env python3
"""Check the two read-only capture guards with exact tests and mutations."""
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
SOURCE = PACKAGE / "capture.go"
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update({"GOPROXY": "off", "GOFLAGS": "-p=1", "GOMAXPROCS": "2"})


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(package: Path, test: str, assertion: str, clean: bool) -> None:
    result = subprocess.run(
        [GO, "test", "-count=1", "-run", f"^{test}$", "-v", "./..."],
        cwd=package,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    marker = f"--- {'PASS' if clean else 'FAIL'}: {test}"
    if clean:
        if result.returncode != 0 or marker not in result.stdout:
            raise RuntimeError(f"clean witness failed/missing marker {test}:\n{result.stdout}")
    elif result.returncode == 0 or marker not in result.stdout or assertion not in result.stdout:
        raise RuntimeError(f"mutation survived/missing witness {test}:\n{result.stdout}")


def copy_package(root: Path) -> Path:
    dest = root / "code" / "packages" / "go" / PACKAGE.name
    dest.parent.mkdir(parents=True)
    shutil.copytree(PACKAGE, dest, ignore=shutil.ignore_patterns("__pycache__"))
    text = (dest / "go.mod").read_text()
    for _, rel in re.findall(r"^replace (\S+) => (\S+)$", text, re.M):
        name = Path(rel).name
        sibling = dest.parent / name
        if not sibling.exists() and not sibling.is_symlink():
            sibling.symlink_to((GO_ROOT / name).resolve(), target_is_directory=True)
    return dest


def main() -> None:
    original_hash = digest(SOURCE)
    with tempfile.TemporaryDirectory(prefix="db13e4b1-mutations-") as temp:
        root = Path(temp)
        clean = copy_package(root / "clean")
        controls = (
            "TestPlanCapturesPrecedingSiblingAfterWholeTreeValidation",
            "TestWholeTreeCorruptionWinsBeforeSelectedCapture",
        )
        for test in controls:
            run(clean, test, "", True)
            print(f"clean control PASS: --- PASS: {test}")
        cases = (
            (
                "bypass-whole-tree-admission",
                "TestWholeTreeCorruptionWinsBeforeSelectedCapture",
                "corruption=",
				"if _, err := storagebplusdevicevalidation.Validate(device, data, catalogID); err != nil {",
				"if _, err := storagebplusdevicevalidation.Validate(device, data, catalogID); err == nil {",
            ),
            (
                "read-selected-instead-of-preceding-sibling",
                "TestPlanCapturesPrecedingSiblingAfterWholeTreeValidation",
                "Plan refused valid selected right leaf",
                "parent.Separators[ordinal-2].RightPage",
                "parent.Separators[ordinal-1].RightPage",
            ),
        )
        for name, test, assertion, anchor, replacement in cases:
            work = copy_package(root / name)
            mutant_source = work / "capture.go"
            text = mutant_source.read_text()
            if anchor not in text:
                raise RuntimeError(f"mutation anchor not found: {name}")
            mutant_source.write_text(text.replace(anchor, replacement, 1))
            run(work, test, assertion, False)
            print(f"mutant killed: {name}; --- FAIL: {test}; assertion={assertion}")
            mutant_source.write_text(SOURCE.read_text())
            if digest(mutant_source) != original_hash:
                raise RuntimeError(f"production source restore failed: {name}")
    if digest(SOURCE) != original_hash:
        raise RuntimeError("production source changed during mutation run")
    print(f"DB13e4b1 mutations passed; runtime sha256={original_hash}")


if __name__ == "__main__":
    main()
