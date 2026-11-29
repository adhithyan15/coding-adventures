"""Run clean-controlled metadata slot dispatch and encoder mutations."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
ROOT = PACKAGE.parent
FILES = ("go.mod", "metadata_record_slot.go", "metadata_record_slot_test.go")
DEPENDENCIES = {
    "ftl-erase-intent-record": ("go.mod", "record.go"),
    "ftl-erase-role-evidence": ("go.mod", "role_evidence.go"),
    "ftl-mapping-record": ("go.mod", "record.go"),
    "ftl-mapping-record-page": ("go.mod", "record_page.go"),
    "ftl-page-map": ("go.mod", "page_map.go"),
    "nand-page-program-cuts": ("go.mod", "program.go"),
}
MUTATIONS = (
    (
        "dispatch-before-terminal-commit",
        "TestProgramCutsBothRecordFamilies",
        "dispatch requires committed terminal",
        (
            "if state != ftlmappingrecordpage.Committed {\n"
            "\t\treturn observation, nil\n"
            "\t}\n"
        ),
        "",
        "metadata_record_slot.go",
    ),
    (
        "erase-intent-slot-missing-terminal-marker",
        "TestEncodeEraseIntentSlotMatchesPortableFramesAndCuts",
        "terminal marker = ff, want 00",
        "slot[ftleraseintentrecord.FrameSize] = 0",
        "slot[ftleraseintentrecord.FrameSize] = 0xff",
        "metadata_record_slot.go",
    ),
    (
        "erase-intent-slot-dropped-frame-byte",
        "TestEncodeEraseIntentSlotMatchesPortableFramesAndCuts",
        "encoded frame bytes mismatch",
        "copy(slot[:ftleraseintentrecord.FrameSize], frame[:])",
        "copy(slot[:ftleraseintentrecord.FrameSize-1], frame[:ftleraseintentrecord.FrameSize-1])",
        "metadata_record_slot.go",
    ),
)


def run(go: str, directory: Path, test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test:
        command.extend(("-run", f"^{test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(
        command, cwd=directory, env=environment, text=True, capture_output=True,
        check=False, timeout=60,
    )


def materialize(destination: Path) -> Path:
    destination.mkdir(parents=True)
    for dependency, files in DEPENDENCIES.items():
        target = destination / dependency
        target.mkdir()
        for name in files:
            shutil.copy2(ROOT / dependency / name, target / name)
    package = destination / PACKAGE.name
    package.mkdir()
    for name in FILES:
        shutil.copy2(PACKAGE / name, package / name)
    return package


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-metadata-record-slot-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError("clean control failed:\n" + baseline.stdout + baseline.stderr)
        print("clean control passed")
        for name, test, witness, old, new, source_name in MUTATIONS:
            mutant = materialize(root / name)
            source_path = mutant / source_name
            source = source_path.read_text(encoding="utf-8")
            if source.count(old) != 1:
                raise RuntimeError(f"expected one mutation anchor for {name}")
            source_path.write_text(source.replace(old, new, 1), encoding="utf-8")
            result = run(go, mutant, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} missed its intended assertion:\n{output}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
