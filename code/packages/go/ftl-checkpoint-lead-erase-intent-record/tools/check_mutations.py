#!/usr/bin/env python3
"""Run clean-controlled mutations for the checkpoint-lead intent codec."""
from __future__ import annotations

import hashlib
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO = os.environ.get("GO", "go")

MUTATIONS = (
    (
        "accept-empty-stale-mask",
        "TestDecodeRejectsEmptyStaleMask",
        "empty stale mask marker",
        "if !hasStale {\n\t\treturn Record{}, ErrNoStalePages\n\t}",
        "if false && !hasStale {\n\t\treturn Record{}, ErrNoStalePages\n\t}",
    ),
    (
        "skip-checksum-validation",
        "TestChecksumMismatchMarker",
        "checksum mismatch marker",
        "if binary.LittleEndian.Uint32(frame[48:52]) != crc32.Checksum(frame[:48], castagnoli) {",
        "if false && binary.LittleEndian.Uint32(frame[48:52]) != crc32.Checksum(frame[:48], castagnoli) {",
    ),
)


def run(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command,
        cwd=cwd,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
        env={
            **os.environ,
            "GOWORK": "off",
            "GOTOOLCHAIN": "local",
            "GOPROXY": "off",
            "GOFLAGS": "-p=1",
        },
    )


def copy_package(destination: Path) -> Path:
    shutil.copytree(PACKAGE, destination, ignore=shutil.ignore_patterns(".ruff_cache", "__pycache__"))
    return destination


def mutate(source: Path, old: str, new: str) -> None:
    content = source.read_text(encoding="utf-8")
    if content.count(old) != 1:
        raise RuntimeError(f"{source.name}: mutation anchor occurs {content.count(old)} times")
    source.write_text(content.replace(old, new, 1), encoding="utf-8")


def main() -> int:
    source_hash = hashlib.sha256((PACKAGE / "record.go").read_bytes()).hexdigest()
    with tempfile.TemporaryDirectory(prefix="ftl-checkpoint-lead-intent-mutations-") as temporary:
        root = Path(temporary)
        clean = copy_package(root / "clean")
        result = run([GO, "test", "-count=1", "./..."], clean)
        if result.returncode:
            print(result.stdout, end="")
            raise RuntimeError("clean control failed")
        print("clean control: pass")

        for name, test_name, marker, old, new in MUTATIONS:
            package = copy_package(root / name)
            mutate(package / "record.go", old, new)
            result = run([GO, "test", "-v", "-count=1", "-run", f"^{test_name}$", "."], package)
            if result.returncode == 0 or f"--- FAIL: {test_name}" not in result.stdout or marker not in result.stdout:
                print(result.stdout, end="")
                raise RuntimeError(f"mutation missed its named witness: {name}")
            print(f"killed {name}: {marker}")
    current_hash = hashlib.sha256((PACKAGE / "record.go").read_bytes()).hexdigest()
    if current_hash != source_hash:
        raise RuntimeError("original record.go changed during isolated mutation controls")
    print(f"record.go sha256 unchanged: {source_hash}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
