#!/usr/bin/env python3
"""Run three clean-controlled faults in isolated frame-codec copies."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO_ROOT = PACKAGE.parent
MODULES = ("ftl-erase-intent-record", "ftl-erase-role-evidence", "ftl-page-map")

MUTATIONS = (
    (
        "reverse-mask-bit-order",
        "TestReferenceFramesAndBitOrder",
        "page 7/8 bit order",
        "record.go",
        "frame[32+page/8] |= byte(1 << uint(page%8))",
        "frame[32+page/8] |= byte(1 << uint(7-page%8))",
    ),
    (
        "accept-unused-tail-bits",
        "TestUnusedMaskBitsMustBeRefused",
        "unused mask bits must be refused",
        "record.go",
        "if pageCount%8 != 0 && mask[byteCount-1]&byte(0xff<<uint(pageCount%8)) != 0 {",
        "if false && pageCount%8 != 0 && mask[byteCount-1]&byte(0xff<<uint(pageCount%8)) != 0 {",
    ),
    (
        "skip-checksum-validation",
        "TestDecodeFramingAndChecksumPrecedence",
        "checksum mismatch must precede payload",
        "record.go",
        "if binary.LittleEndian.Uint32(frame[48:52]) != crc32.Checksum(frame[:48], castagnoli) {",
        "if false && binary.LittleEndian.Uint32(frame[48:52]) != crc32.Checksum(frame[:48], castagnoli) {",
    ),
)


def run(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(command, cwd=cwd, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False)


def materialize(destination: Path) -> Path:
    package_dir = destination / "code" / "packages" / "go" / MODULES[0]
    package_dir.parent.mkdir(parents=True)
    for name in MODULES:
        shutil.copytree(GO_ROOT / name, destination / "code" / "packages" / "go" / name)
    return package_dir


def mutate(package: Path, relative_file: str, old: str, new: str) -> None:
    source = package / relative_file
    content = source.read_text(encoding="utf-8")
    if content.count(old) != 1:
        raise RuntimeError(f"{relative_file}: mutation anchor occurs {content.count(old)} times")
    source.write_text(content.replace(old, new, 1), encoding="utf-8")


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-erase-intent-record-mutations-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        result = run([go, "test", "-count=1", "./..."], clean)
        if result.returncode:
            print(result.stdout, end="")
            raise RuntimeError("clean control failed")
        print("clean control: pass")

        for name, test_name, witness, relative_file, old, new in MUTATIONS:
            package = materialize(root / name)
            mutate(package, relative_file, old, new)
            result = run([go, "test", "-count=1", "-run", f"^{test_name}$", "."], package)
            if result.returncode == 0:
                raise RuntimeError(f"mutant unexpectedly passed: {name}")
            if f"--- FAIL: {test_name}" not in result.stdout or witness not in result.stdout:
                print(result.stdout, end="")
                raise RuntimeError(f"mutant missed intended witness: {name}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
