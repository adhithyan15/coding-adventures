"""Run clean-controlled, named metadata-slot observation mutations."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO_ROOT = PACKAGE.parent
DEPENDENCIES = (
    "ftl-mapping-record",
    "ftl-mapping-record-page",
    "nand-block-erase-cuts",
    "nand-in-service-read-faults",
    "nand-page-program-cuts",
)
PACKAGE_FILES = ("go.mod", "slot_reader.go", "slot_reader_test.go")
MUTATIONS = (
    (
        "accept-unreadable-block",
        "TestObserveSlotValidationPrecedence",
        "unreadable block leaked valid metadata",
        "if err := profile.CheckRead(int(blockIndex), int(pageIndex)); err != nil {",
        "if err := profile.CheckRead(int(blockIndex), int(pageIndex)); err != nil && !errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) {",
    ),
    (
        "raw-accept-unreadable-block",
        "TestObserveRawSlotPreservesPhysicalRefusalOrder",
        "unreadable raw block leaked through protected read",
        "if err := profile.CheckRead(int(blockIndex), int(pageIndex)); err != nil {",
        "if err := profile.CheckRead(int(blockIndex), int(pageIndex)); err != nil && !errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) {",
    ),
    (
        "allow-incomplete-suffix-record",
        "TestObserveIncompleteEraseHidesValidSuffixMetadata",
        "valid suffix leaked from incomplete generation",
        "if block.IncompleteErase {",
        "if false && block.IncompleteErase {",
    ),
    (
        "inspect-page-zero-instead-of-selected-page",
        "TestObserveSlotClassifiesOnlySelectedPage",
        "page 2 observation=",
        "page := block.Pages[int(pageIndex)]",
        "page := block.Pages[0]",
    ),
    (
        "ignore-portable-erase-generation-bound",
        "TestObserveSlotMaximumGeometryAndSignedBounds",
        "generation above portable maximum",
        "if block.CompletedErases > ftlmappingrecord.MaxCompletedErases {",
        "if false && block.CompletedErases > ftlmappingrecord.MaxCompletedErases {",
    ),
)


def copy_module(source: Path, destination: Path) -> None:
    destination.mkdir(parents=True)
    shutil.copy2(source / "go.mod", destination / "go.mod")
    for path in source.glob("*.go"):
        if not path.name.endswith("_test.go"):
            shutil.copy2(path, destination / path.name)


def materialize(destination: Path) -> Path:
    destination.mkdir(parents=True)
    for dependency in DEPENDENCIES:
        copy_module(GO_ROOT / dependency, destination / dependency)
    package = destination / PACKAGE.name
    package.mkdir()
    for name in PACKAGE_FILES:
        shutil.copy2(PACKAGE / name, package / name)
    return package


def run(
    go: str, package: Path, test: str | None = None
) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test:
        command.extend(("-run", f"^{test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(
        command,
        cwd=package,
        env=environment,
        text=True,
        capture_output=True,
        check=False,
        timeout=60,
    )


def mutate(path: Path, old: str, replacement: str) -> None:
    source = path.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise RuntimeError(f"expected one exact source anchor: {old!r}")
    path.write_text(source.replace(old, replacement, 1), encoding="utf-8")


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(
        prefix="ftl-metadata-slot-reader-mutations-"
    ) as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError(
                "clean control failed:\n" + baseline.stdout + baseline.stderr
            )
        print("clean control passed")
        for name, test, witness, old, replacement in MUTATIONS:
            package = materialize(root / name)
            mutate(package / "slot_reader.go", old, replacement)
            result = run(go, package, test)
            output = result.stdout + result.stderr
            if (
                result.returncode != 1
                or f"--- FAIL: {test}" not in output
                or witness not in output
            ):
                raise RuntimeError(
                    f"{name} did not fail at its exact assertion:\n{output}"
                )
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
