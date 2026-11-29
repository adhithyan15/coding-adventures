"""Run clean-controlled named mutations for fixed metadata reservations."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
FILES = ("go.mod", "layout.go", "layout_test.go")
MUTATIONS = (
    (
        "accept-duplicate-metadata-block",
        "TestValidationOrderAndSignedBoundaries",
        "assignments [1 1]",
        "block <= metadataBlocks[index-1]",
        "block < metadataBlocks[index-1]",
    ),
    (
        "omit-copied-reservation-list",
        "TestReservationsAreCopiedAndMasksDetached",
        "block mask =",
        "append([]int64(nil), metadataBlocks...)",
        "metadataBlocks",
    ),
    (
        "shift-page-reservation-range",
        "TestReservationsAreCopiedAndMasksDetached",
        "page mask =",
        "last := first + int(layout.pagesPerBlock)",
        "last := first + int(layout.pagesPerBlock) - 1",
    ),
)


def run(go: str, directory: Path, test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test:
        command.extend(("-run", f"^{test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(command, cwd=directory, env=environment, text=True, capture_output=True, check=False)


def replace_one(path: Path, old: str, new: str) -> None:
    source = path.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise RuntimeError(f"expected one mutation anchor in {path.name}: {old!r}")
    path.write_text(source.replace(old, new, 1), encoding="utf-8")


def materialize(destination: Path) -> Path:
    destination.mkdir(parents=True)
    for name in FILES:
        shutil.copy2(PACKAGE / name, destination / name)
    return destination


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-metadata-layout-mutations-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError("clean control failed:\n" + baseline.stdout + baseline.stderr)
        print("clean control passed")
        for name, test, witness, old, new in MUTATIONS:
            variant = materialize(root / name)
            replace_one(variant / "layout.go", old, new)
            result = run(go, variant, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} missed its intended test witness:\n{output}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
