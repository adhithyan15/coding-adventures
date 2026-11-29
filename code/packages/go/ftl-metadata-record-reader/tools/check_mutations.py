"""Run clean-controlled protected-read and generation mutations."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO_ROOT = PACKAGE.parent
FILES = ("go.mod", "metadata_record_reader.go", "metadata_record_reader_test.go")
DEPENDENCIES = (
    "ftl-erase-intent-record",
    "ftl-erase-role-evidence",
    "ftl-mapping-record",
    "ftl-mapping-record-page",
    "ftl-metadata-record-slot",
    "ftl-metadata-slot-reader",
    "ftl-page-map",
    "nand-block-erase-cuts",
    "nand-in-service-read-faults",
    "nand-page-program-cuts",
)
MUTATIONS = (
    (
        "skip-protected-read-refusal",
        "TestUnreadableValidRecordDoesNotEscape",
        "protected read was skipped or leaked record",
        "if err != nil {\n\t\treturn Observation{}, err\n\t}\n\tslot, err := ftlmetadatarecordslot.Inspect",
        (
            "if err != nil && err.Error() == \"block is permanently unavailable for reads\" {\n"
            "\t\tpage := block.Pages[int(pageIndex)]\n"
            "\t\traw = ftlmetadataslotreader.RawSlot{Block: blockIndex, Page: pageIndex, CompletedErases: block.CompletedErases, Programmed: page.Programmed}\n"
            "\t\tcopy(raw.Bytes[:], page.Bytes)\n"
            "\t\terr = nil\n"
            "\t}\n"
            "\tif err != nil {\n\t\treturn Observation{}, err\n\t}\n"
            "\tslot, err := ftlmetadatarecordslot.Inspect"
        ),
    ),
    (
        "return-record-generation-as-physical",
        "TestPhysicalAndEncodedGenerationsRemainSeparate",
        "outer physical generation=5; want 37",
        "CompletedErases: raw.CompletedErases,",
        "CompletedErases: slot.Mapping.CompletedErases,",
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
    for name in FILES:
        shutil.copy2(PACKAGE / name, package / name)
    return package


def run(go: str, package: Path, test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test:
        command.extend(("-run", f"^{test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(
        command, cwd=package, env=environment, text=True, capture_output=True,
        check=False, timeout=60,
    )


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-metadata-record-reader-mutations-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError("clean control failed:\n" + baseline.stdout + baseline.stderr)
        print("clean control passed")
        for name, test, witness, old, replacement in MUTATIONS:
            package = materialize(root / name)
            source_path = package / "metadata_record_reader.go"
            source = source_path.read_text(encoding="utf-8")
            if source.count(old) != 1:
                raise RuntimeError(f"expected one exact mutation anchor: {old!r}")
            source_path.write_text(source.replace(old, replacement, 1), encoding="utf-8")
            result = run(go, package, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} missed intended assertion:\n{output}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
